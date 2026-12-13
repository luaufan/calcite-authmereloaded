use sha1::{Digest, Sha1};
use calcite_java::base64;

use super::http::{Request, response};

const WEBSOCKET_PATH: &str = "/";
const ACCEPT_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const HYBI_VERSIONS: [&str; 3] = ["13", "8", "7"];
const SUBPROTOCOL: &str = "minecraft-v1";

pub enum Handshake {
    NotWebSocketPath,
    UnsupportedVersion(Vec<u8>),
    Failed(Vec<u8>),
    Upgraded(Vec<u8>),
}

pub fn answer(request: &Request, token_in_protocol: bool) -> Handshake {
    if request.uri != WEBSOCKET_PATH {
        return Handshake::NotWebSocketPath;
    }
    let result = match request.header("sec-websocket-version") {
        Some(version) if HYBI_VERSIONS.contains(&version) => hybi(request, token_in_protocol),
        Some(_) => return Handshake::UnsupportedVersion(unsupported_version()),
        None => hixie(request),
    };
    match result {
        Ok(upgrade) => Handshake::Upgraded(upgrade),
        Err(message) => Handshake::Failed(response("400 Bad Request", &[], message.as_bytes())),
    }
}

fn unsupported_version() -> Vec<u8> {
    response("426 Upgrade Required", &[("sec-websocket-version", "13".to_owned()), ("content-length", "0".to_owned())], &[])
}

fn hybi(request: &Request, token_in_protocol: bool) -> Result<Vec<u8>, String> {
    if request.method != "GET" {
        return Err(format!("Invalid WebSocket handshake method: {}", request.method));
    }
    if !request.has_token("connection", "upgrade") {
        return Err("not a WebSocket request: a |Connection| header must include a token 'Upgrade'".to_owned());
    }
    if !request.has_value("upgrade", "websocket") {
        return Err("not a WebSocket request: an |Upgrade| header must containing the value 'websocket'".to_owned());
    }
    let Some(key) = request.header("sec-websocket-key") else {
        return Err("not a WebSocket request: missing key".to_owned());
    };
    let mut digest = Sha1::new();
    digest.update(key.as_bytes());
    digest.update(ACCEPT_GUID.as_bytes());
    let mut headers = vec![
        ("upgrade", "websocket".to_owned()),
        ("connection", "upgrade".to_owned()),
        ("sec-websocket-accept", base64::encode(&digest.finalize())),
    ];
    if token_in_protocol {
        headers.push(("sec-websocket-protocol", SUBPROTOCOL.to_owned()));
    }
    Ok(response("101 Switching Protocols", &headers, &[]))
}

fn hixie(request: &Request) -> Result<Vec<u8>, String> {
    if request.method != "GET" {
        return Err(format!("Invalid WebSocket handshake method: {}", request.method));
    }
    if !request.has_token("connection", "upgrade") || !request.header("upgrade").is_some_and(|value| value.eq_ignore_ascii_case("websocket")) {
        return Err("not a WebSocket handshake request: missing upgrade".to_owned());
    }
    Err(format!("Missing origin header, got only [{}]", request.names().join(", ")))
}
