use super::http_decoder::{Decoder, Part};
use super::http::{Request, response};

const MAX_CONTENT: usize = 65536;
const TOO_LARGE: &str = "413 Request Entity Too Large";

pub enum Outcome {
    Write(Vec<u8>),
    WriteAndClose(Vec<u8>),
    Request(Request),
}

#[derive(Default)]
pub struct Aggregator {
    current: Option<(Request, usize)>,
}

impl Aggregator {
    pub fn accept(&mut self, part: Part, bytes: usize, decoder: &mut Decoder) -> Vec<Outcome> {
        match part {
            Part::Invalid(request) => vec![Outcome::Request(request)],
            Part::Head(request) => self.start(request, decoder),
            Part::Content => self.append(bytes, false, false),
            Part::Last { failed } => self.append(bytes, true, failed),
        }
    }

    fn start(&mut self, mut request: Request, decoder: &mut Decoder) -> Vec<Outcome> {
        self.current = None;
        let mut out = Vec::new();
        if let Some((reply, rejected)) = continue_response(&request, decoder) {
            request.remove("expect");
            out.push(Outcome::Write(reply));
            if rejected {
                return out;
            }
        } else if content_length_invalid(&request) {
            out.push(oversized(&request, false));
            return out;
        }
        if request.failed {
            out.push(Outcome::Request(finished(request, 0)));
        } else {
            self.current = Some((request, 0));
        }
        out
    }

    fn append(&mut self, bytes: usize, last: bool, failed: bool) -> Vec<Outcome> {
        let Some((request, size)) = &mut self.current else {
            return Vec::new();
        };
        if *size + bytes > MAX_CONTENT {
            let outcome = oversized(request, true);
            self.current = None;
            return vec![outcome];
        }
        *size += bytes;
        if failed {
            request.failed = true;
        }
        if !last && !failed {
            return Vec::new();
        }
        let (request, size) = self.current.take().expect("a message is being aggregated");
        vec![Outcome::Request(finished(request, size))]
    }
}

fn continue_response(request: &Request, decoder: &mut Decoder) -> Option<(Vec<u8>, bool)> {
    if request.unsupported_expectation() {
        decoder.expectation_failed();
        return Some((empty_response("417 Expectation Failed", false), true));
    }
    if !request.continue_expected() {
        return None;
    }
    if !content_length_invalid(request) {
        return Some((response("100 Continue", &[], &[]), false));
    }
    decoder.expectation_failed();
    Some((empty_response(TOO_LARGE, false), true))
}

fn content_length_invalid(request: &Request) -> bool {
    let length = match request.header("content-length") {
        Some(value) => value.parse::<i64>().unwrap_or(-1),
        None if request.method == "GET" && request.has("sec-websocket-key1") && request.has("sec-websocket-key2") => 8,
        None => -1,
    };
    length > MAX_CONTENT as i64
}

fn oversized(request: &Request, aggregated: bool) -> Outcome {
    if !aggregated && (request.continue_expected() || request.keep_alive()) {
        Outcome::Write(empty_response(TOO_LARGE, false))
    } else {
        Outcome::WriteAndClose(empty_response(TOO_LARGE, true))
    }
}

fn empty_response(status: &str, closing: bool) -> Vec<u8> {
    let mut headers = vec![("content-length", "0".to_owned())];
    if closing {
        headers.push(("connection", "close".to_owned()));
    }
    response(status, &headers, &[])
}

fn finished(mut request: Request, size: usize) -> Request {
    let codings: Vec<String> = request.values("transfer-encoding").into_iter().map(str::to_owned).collect();
    if !codings.is_empty() {
        request.remove("transfer-encoding");
        for coding in codings.into_iter().filter(|coding| !coding.eq_ignore_ascii_case("chunked")) {
            request.headers.push(("transfer-encoding".to_owned(), coding));
        }
    }
    if !request.has("content-length") {
        request.headers.push(("content-length".to_owned(), size.to_string()));
    }
    request
}
