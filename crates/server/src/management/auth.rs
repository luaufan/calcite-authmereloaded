use super::http::{Request, java_trim, response};

const BEARER_PREFIX: &str = "Bearer ";
const SUBPROTOCOL_PREFIX: &str = "minecraft-v1,";

pub struct Authentication {
    secret: String,
    allowed_origins: Vec<String>,
}

pub enum Check {
    Allowed { token_in_protocol: bool },
    Denied(&'static str),
}

impl Authentication {
    pub fn new(secret: &str, allowed_origins: &str) -> Authentication {
        Authentication { secret: secret.to_owned(), allowed_origins: java_split(allowed_origins) }
    }

    pub fn check(&self, request: &Request) -> Check {
        if let Some(token) = prefixed_token(request.header("authorization"), BEARER_PREFIX) {
            return if self.valid_key(&token) { Check::Allowed { token_in_protocol: false } } else { Check::Denied("Invalid API key") };
        }
        let Some(token) = prefixed_token(request.header("sec-websocket-protocol"), SUBPROTOCOL_PREFIX) else {
            return Check::Denied("Missing API key");
        };
        if !self.allowed_origin(request) {
            return Check::Denied("Origin Not Allowed");
        }
        if self.valid_key(&token) { Check::Allowed { token_in_protocol: true } } else { Check::Denied("Invalid API key") }
    }

    fn allowed_origin(&self, request: &Request) -> bool {
        request.header("origin").is_some_and(|origin| !origin.is_empty() && self.allowed_origins.iter().any(|allowed| allowed == origin))
    }

    fn valid_key(&self, supplied: &str) -> bool {
        !supplied.is_empty() && supplied == self.secret
    }
}

fn prefixed_token(header: Option<&str>, prefix: &str) -> Option<String> {
    header?.strip_prefix(prefix).map(|token| java_trim(token).to_owned())
}

fn java_split(text: &str) -> Vec<String> {
    let mut parts: Vec<String> = text.split(',').map(str::to_owned).collect();
    while parts.len() > 1 && parts.last().is_some_and(String::is_empty) {
        parts.pop();
    }
    parts
}

pub fn unauthorized(reason: &str) -> Vec<u8> {
    let body = format!("{{\"error\":\"Unauthorized\",\"message\":\"{reason}\"}}");
    response(
        "401 Unauthorized",
        &[("content-type", "application/json".to_owned()), ("content-length", body.len().to_string()), ("connection", "close".to_owned())],
        body.as_bytes(),
    )
}
