#[derive(Clone, Copy)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub keep_alive_default: bool,
    pub canonical_1_1: bool,
}

impl Version {
    pub fn at_least_1_1(&self) -> bool {
        (self.major, self.minor) >= (1, 1)
    }
}

pub const HTTP_1_0: Version = Version { major: 1, minor: 0, keep_alive_default: false, canonical_1_1: false };
pub const HTTP_1_1: Version = Version { major: 1, minor: 1, keep_alive_default: true, canonical_1_1: true };

pub struct Request {
    pub method: String,
    pub uri: String,
    pub version: Version,
    pub headers: Vec<(String, String)>,
    pub failed: bool,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    pub fn values(&self, name: &str) -> Vec<&str> {
        self.headers.iter().filter(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str()).collect()
    }

    pub fn has(&self, name: &str) -> bool {
        self.headers.iter().any(|(key, _)| key.eq_ignore_ascii_case(name))
    }

    pub fn has_token(&self, name: &str, token: &str) -> bool {
        self.headers
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .any(|(_, value)| value.split(',').any(|part| java_trim(part).eq_ignore_ascii_case(token)))
    }

    pub fn has_value(&self, name: &str, wanted: &str) -> bool {
        self.headers.iter().any(|(key, value)| key.eq_ignore_ascii_case(name) && value.eq_ignore_ascii_case(wanted))
    }

    pub fn remove(&mut self, name: &str) {
        self.headers.retain(|(key, _)| !key.eq_ignore_ascii_case(name));
    }

    pub fn set(&mut self, name: &str, value: String) {
        self.remove(name);
        self.headers.push((name.to_owned(), value));
    }

    pub fn names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = Vec::new();
        for (name, _) in &self.headers {
            if !names.contains(&name.as_str()) {
                names.push(name);
            }
        }
        names
    }

    pub fn keep_alive(&self) -> bool {
        !self.has_token("connection", "close") && (self.version.keep_alive_default || self.has_token("connection", "keep-alive"))
    }

    pub fn continue_expected(&self) -> bool {
        self.version.at_least_1_1() && self.has_value("expect", "100-continue")
    }

    pub fn unsupported_expectation(&self) -> bool {
        self.version.at_least_1_1() && self.header("expect").is_some_and(|value| !value.eq_ignore_ascii_case("100-continue"))
    }
}

pub fn java_trim(text: &str) -> &str {
    text.trim_matches(|character: char| character <= ' ')
}

pub fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&byte| char::from(byte)).collect()
}

pub fn response(status: &str, headers: &[(&str, String)], body: &[u8]) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status}\r\n");
    for (name, value) in headers {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    out.push_str("\r\n");
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}
