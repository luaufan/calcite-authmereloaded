use std::cell::RefCell;
use std::io::ErrorKind;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use serde_json::Value;
use ureq::Agent;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::tls::{RootCerts, TlsConfig};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

use super::ordered_json::{Ordered, details, duplicate_key};
use crate::log;

const CLIENT_EXCEPTION: &str = "com.mojang.authlib.exceptions.MinecraftClientException";
const HTTP_EXCEPTION: &str = "MinecraftClientHttpException";
const NOT_MODIFIED: u16 = 304;
const FIRST_ERROR_STATUS: u16 = 400;
const FIRST_SERVER_ERROR: u16 = 500;
const NOT_UNAVAILABLE_ERRORS: [&str; 4] = [
    "ForbiddenOperationException",
    "multiplayer.access.banned",
    "FORCED_USERNAME_CHANGE",
    "InsufficientPrivilegesException",
];
const HTML: &str = "text/html";
const JSON_BODY: &str = "application/json; charset=utf-8";
const EXCEPTIONS: &str = "com.mojang.authlib.exceptions";
const UNAUTHORIZED: u16 = 401;
const GSON_SYNTAX: &str = "com.google.gson.JsonSyntaxException";
const END_OF_FILE: &str = "Unexpected end of file from server";
const BUFFER_BYTES: usize = 16 * 1024;
const HANGUPS: [ErrorKind; 4] = [ErrorKind::UnexpectedEof, ErrorKind::ConnectionReset, ErrorKind::ConnectionAborted, ErrorKind::BrokenPipe];

pub enum Failure {
    Unavailable(String),
    Http {
        status: u16,
        response: Option<ErrorResponse>,
    },
    Json(String),
}

pub struct ErrorResponse {
    path: Option<String>,
    error: Option<String>,
    error_message: Option<String>,
    details: Option<Ordered>,
}

impl Failure {
    pub fn unavailable(&self) -> bool {
        match self {
            Failure::Unavailable(_) => true,
            Failure::Json(_) => false,
            Failure::Http { status, response } => {
                let error = response.as_ref().and_then(|response| response.error.as_deref());
                let named = error.is_some_and(|error| {
                    NOT_UNAVAILABLE_ERRORS
                        .iter()
                        .any(|known| known.eq_ignore_ascii_case(error))
                });
                !named && *status >= FIRST_SERVER_ERROR
            }
        }
    }

    pub fn authentication_exception(&self) -> String {
        let caused = |kind: &str, message: &str| format!("{EXCEPTIONS}.{kind}: {message}\nCaused by: {}", self.exception());
        match self {
            Failure::Unavailable(_) => format!("{EXCEPTIONS}.AuthenticationUnavailableException"),
            Failure::Json(_) => caused("AuthenticationException", &self.exception()),
            Failure::Http { status, response } => {
                let response = response.as_ref();
                let filled = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
                let error = response.and_then(|response| filled(&response.error));
                let message = response
                    .and_then(|response| filled(&response.error_message))
                    .or_else(|| error.clone())
                    .unwrap_or_else(|| format!("Status: {status}"));
                let named = |known: &str| error.as_deref().is_some_and(|error| error.eq_ignore_ascii_case(known));
                if named(NOT_UNAVAILABLE_ERRORS[0]) {
                    format!("{EXCEPTIONS}.InvalidCredentialsException: {message}")
                } else if named(NOT_UNAVAILABLE_ERRORS[1]) {
                    format!("{EXCEPTIONS}.UserBannedException")
                } else if named(NOT_UNAVAILABLE_ERRORS[2]) {
                    format!("{EXCEPTIONS}.ForcedUsernameChangeException")
                } else if named(NOT_UNAVAILABLE_ERRORS[3]) {
                    caused("InsufficientPrivilegesException", &message)
                } else if *status == UNAUTHORIZED {
                    caused("InvalidCredentialsException", &message)
                } else if *status >= FIRST_SERVER_ERROR {
                    caused("AuthenticationUnavailableException", &message)
                } else {
                    caused("AuthenticationException", &message)
                }
            }
        }
    }

    pub fn exception(&self) -> String {
        match self {
            Failure::Unavailable(message) | Failure::Json(message) => {
                format!("{CLIENT_EXCEPTION}: {message}")
            }
            Failure::Http { status, response } => format!(
                "{HTTP_EXCEPTION}[type=HTTP_ERROR, status={status}, response={}]",
                response.as_ref().map_or_else(|| "null".to_owned(), ErrorResponse::java_string)
            ),
        }
    }
}

pub fn agent(connect_timeout: Duration, read_timeout: Duration) -> Agent {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(provider)
        .build();
    let config = Agent::config_builder()
        .http_status_as_error(false)
        .proxy(None)
        .timeout_connect(Some(connect_timeout))
        .timeout_recv_response(Some(read_timeout))
        .timeout_recv_body(Some(read_timeout))
        .tls_config(tls)
        .input_buffer_size(BUFFER_BYTES)
        .output_buffer_size(BUFFER_BYTES)
        .build();
    Agent::with_parts(config, DefaultConnector::new(), JavaAddressChoice::default())
}

#[derive(Debug, Default)]
struct JavaAddressChoice {
    resolver: DefaultResolver,
}

impl Resolver for JavaAddressChoice {
    fn resolve(&self, uri: &Uri, config: &Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let resolved = self.resolver.resolve(uri, config, timeout)?;
        let mut chosen = self.empty();
        if let Some(&address) = resolved.iter().find(|address| address.is_ipv4()).or_else(|| resolved.first()) {
            chosen.push(address);
        }
        Ok(chosen)
    }
}

#[derive(Clone)]
pub struct Http {
    agent: Agent,
}

impl Http {
    pub fn new(connect_timeout: Duration, read_timeout: Duration) -> Http {
        Http { agent: agent(connect_timeout, read_timeout) }
    }

    pub fn get(&self, url: &str) -> Result<Option<String>, Failure> {
        let response = match self.agent.get(url).call() {
            Err(error) if hung_up(&error) => self.agent.get(url).call(),
            response => response,
        };
        answer(url, response.map_err(|error| unread(url, &error))?)
    }

    pub fn post(&self, url: &str, body: &str) -> Result<Option<String>, Failure> {
        let sent = self.agent.post(url).header("Content-Type", JSON_BODY).send(body);
        answer(url, sent.map_err(|error| unread(url, &error))?)
    }
}

fn hung_up(error: &ureq::Error) -> bool {
    match error {
        ureq::Error::Io(error) => HANGUPS.contains(&error.kind()),
        ureq::Error::Protocol(_) => true,
        _ => false,
    }
}

fn unread(url: &str, error: &ureq::Error) -> Failure {
    let (class, message) = match error {
        _ if hung_up(error) => ("java.net.SocketException", END_OF_FILE.to_owned()),
        ureq::Error::Io(error) if error.kind() == ErrorKind::ConnectionRefused => ("java.net.ConnectException", "Connection refused".to_owned()),
        ureq::Error::ConnectionFailed => ("java.net.ConnectException", "Connection refused".to_owned()),
        ureq::Error::Timeout(ureq::Timeout::Connect) => ("java.net.SocketTimeoutException", "Connect timed out".to_owned()),
        ureq::Error::Timeout(_) => ("java.net.SocketTimeoutException", "Read timed out".to_owned()),
        other => ("java.io.IOException", other.to_string()),
    };
    Failure::Unavailable(format!("Failed to read from {url} due to {message}\nCaused by: {class}: {message}"))
}

fn answer(url: &str, mut response: ureq::http::Response<ureq::Body>) -> Result<Option<String>, Failure> {
    let unavailable = |error: ureq::Error| unread(url, &error);
    let status = response.status().as_u16();
    if status == NOT_MODIFIED {
        return Ok(None);
    }
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let body = response.body_mut().read_to_string().map_err(unavailable)?;
    if status < FIRST_ERROR_STATUS {
        return Ok((!body.is_empty()).then_some(body));
    }
    if content_type.is_some_and(|content_type| content_type.starts_with(HTML)) {
        log::error_from(
            &current_thread(),
            &format!("Got an error with a html body connecting to {url}: {body}"),
        );
        return Err(Failure::Http {
            status,
            response: None,
        });
    }
    Err(Failure::Http {
        status,
        response: ErrorResponse::parse(&body)?,
    })
}

impl ErrorResponse {
    fn parse(body: &str) -> Result<Option<ErrorResponse>, Failure> {
        if body.trim().is_empty() {
            return Ok(None);
        }
        let malformed = || Failure::Json(format!("Failed to read value {body}"));
        let Value::Object(object) = serde_json::from_str(body).map_err(|_| malformed())? else {
            return Err(malformed());
        };
        let text = |key: &str| match object.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            Some(Value::Number(number)) => Ok(Some(number.to_string())),
            Some(Value::Bool(flag)) => Ok(Some(flag.to_string())),
            Some(_) => Err(malformed()),
        };
        let details = match object.get("details") {
            None | Some(Value::Null) => None,
            Some(Value::Object(_)) => match details(body) {
                Ok(answer) => answer,
                Err(error) => {
                    let cause = duplicate_key(&error).ok_or_else(malformed)?;
                    return Err(Failure::Json(format!("Failed to read value {body}\nCaused by: {GSON_SYNTAX}: {cause}")));
                }
            },
            Some(_) => return Err(malformed()),
        };
        Ok(Some(ErrorResponse {
            path: text("path")?,
            error: text("error")?,
            error_message: text("errorMessage")?,
            details,
        }))
    }

    fn java_string(&self) -> String {
        let shown = |text: &Option<String>| text.clone().unwrap_or_else(|| "null".to_owned());
        format!(
            "ErrorResponse[path={}, error={}, errorMessage={}, details={}]",
            shown(&self.path),
            shown(&self.error),
            shown(&self.error_message),
            self.details.as_ref().map_or_else(|| "null".to_owned(), Ordered::java_string)
        )
    }
}

thread_local! {
    static STANDING_IN: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub fn standing_in_for<T>(thread_name: String, work: impl FnOnce() -> T) -> T {
    let before = STANDING_IN.replace(Some(thread_name));
    let done = work();
    STANDING_IN.set(before);
    done
}

pub fn current_thread() -> String {
    STANDING_IN.with_borrow(Clone::clone).unwrap_or_else(|| thread::current().name().unwrap_or("main").to_owned())
}
