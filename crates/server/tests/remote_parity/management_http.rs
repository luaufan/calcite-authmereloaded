use super::management::SECRET;
use super::ws::{connect, http_exchange, upgrade_request};

const OVERSIZED: &str = "70000";

fn exchanges(port: u16, name: &str, steps: &[String], lines: &mut Vec<String>) {
    let mut stream = connect(port);
    for (index, step) in steps.iter().enumerate() {
        lines.push(format!("{name} {index}: {:?}", http_exchange(&mut stream, step)));
    }
}

fn post(headers: &str) -> String {
    format!("POST / HTTP/1.1\r\nHost: x\r\n{headers}\r\n")
}

pub fn transcript(port: u16) -> Vec<String> {
    let bearer = format!("Authorization: Bearer {SECRET}\r\n");
    let authorized = [("Authorization", format!("Bearer {SECRET}"))];
    let authorized: Vec<(&str, &str)> = authorized.iter().map(|(name, value)| (*name, value.as_str())).collect();
    let upgrade = upgrade_request("/", &authorized);
    let with = |extra: &[(&str, &str)]| {
        let mut headers = authorized.clone();
        headers.extend_from_slice(extra);
        upgrade_request("/", &headers)
    };
    let chunked = with(&[("Transfer-Encoding", "chunked")]);
    let big_chunk = format!("{:x}\r\n{}\r\n0\r\n\r\n", 70_000, "a".repeat(70_000));
    let cases: Vec<(&str, Vec<String>)> = vec![
        ("unauthorized with a pending body", vec![post("Content-Length: 10\r\n")]),
        ("authorized with a pending body", vec![post(&format!("Content-Length: 10\r\n{bearer}")), "0123456789".to_owned()]),
        ("too large", vec![with(&[("Content-Length", OVERSIZED)])]),
        ("too large then upgrade", vec![with(&[("Content-Length", OVERSIZED)]), upgrade.clone()]),
        ("too large closing", vec![with(&[("Content-Length", OVERSIZED), ("Connection", "close")]).replace("Connection: Upgrade\r\n", "")]),
        ("too large http 1.0", vec![with(&[("Content-Length", OVERSIZED)]).replace("HTTP/1.1", "HTTP/1.0")]),
        ("continue", vec![post(&format!("Content-Length: 5\r\nExpect: 100-continue\r\n{bearer}")), "hello".to_owned()]),
        ("continue too large", vec![post(&format!("Content-Length: {OVERSIZED}\r\nExpect: 100-continue\r\n{bearer}")), upgrade.clone()]),
        ("other expectation", vec![post(&format!("Content-Length: 4\r\nExpect: tea\r\n{bearer}")), "BLAH".to_owned(), upgrade.clone()]),
        ("expectation unauthorized", vec![post("Content-Length: 4\r\nExpect: 100-continue\r\n")]),
        ("chunked upgrade", vec![chunked.clone(), "5\r\nhello\r\n0\r\n\r\n".to_owned()]),
        ("chunked too large", vec![chunked.clone(), big_chunk]),
        ("chunked bad size", vec![chunked.clone(), "zz\r\n".to_owned(), upgrade.clone()]),
        ("chunked with length", vec![with(&[("Transfer-Encoding", "chunked"), ("Content-Length", "5")])]),
        ("gzip encoding", vec![with(&[("Transfer-Encoding", "gzip")])]),
        ("two lengths", vec![with(&[("Content-Length", "0"), ("Content-Length", "0")])]),
        ("padded length", vec![with(&[("Content-Length", "000")])]),
        ("bad length", vec![with(&[("Content-Length", "five")])]),
        ("header without colon", vec![format!("GET / HTTP/1.1\r\n{bearer}Bad Header\r\n\r\n")]),
        ("header with bad name", vec![format!("GET / HTTP/1.1\r\n{bearer}Bad Name: 1\r\n\r\n")]),
        ("header with control value", vec![format!("GET / HTTP/1.1\r\n{bearer}X: a\u{1}b\r\n\r\n")]),
        ("folded header", vec![with(&[("X-Folded", "one")]).replace("X-Folded: one\r\n", "X-Folded: one\r\n\ttwo\r\n")]),
        ("bare line feeds", vec![upgrade.replace("\r\n", "\n")]),
        ("leading blank lines", vec![format!("\r\n\r\n{upgrade}")]),
        ("lowercase version", vec![upgrade.replace("HTTP/1.1", "http/1.1")]),
        ("version 2", vec![upgrade.replace("HTTP/1.1", "HTTP/2.0")]),
        ("bad version", vec![upgrade.replace("HTTP/1.1", "HTTP/1.x")]),
        ("odd method", vec![upgrade.replace("GET /", "G@T /")]),
        ("missing version", vec![upgrade.replace(" HTTP/1.1", "")]),
        ("hixie listing", vec![format!("GET / HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n{bearer}host: y\r\n\r\n")]),
        ("long line", vec![format!("GET /{} HTTP/1.1\r\n{bearer}\r\n", "a".repeat(5000))]),
        ("long headers", vec![format!("GET / HTTP/1.1\r\n{bearer}X-Long: {}\r\n\r\n", "a".repeat(9000))]),
    ];
    let mut lines = Vec::new();
    for (name, steps) in cases {
        exchanges(port, name, &steps, &mut lines);
    }
    lines
}
