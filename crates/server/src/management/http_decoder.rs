use super::http::{HTTP_1_0, HTTP_1_1, Request, Version, latin1};

const MAX_INITIAL_LINE: usize = 4096;
const MAX_HEADER_SIZE: usize = 8192;
const MAX_CHUNK_SIZE: usize = 8192;
const INVALID_URI: &str = "/bad-request";
const KNOWN_METHODS: [&str; 10] = ["OPTIONS", "GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "TRACE", "CONNECT", "QUERY"];
const TOKEN_CHARS_LOW: u64 = 288_068_722_172_624_896;
const TOKEN_CHARS_HIGH: u64 = 6_341_068_274_398_134_270;
const UNSET_LENGTH: i64 = i64::MIN;

pub enum Part {
    Head(Request),
    Invalid(Request),
    Content,
    Last { failed: bool },
}

pub struct Chunk {
    pub part: Part,
    pub bytes: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    SkipInitialLineChars,
    ReadInitial,
    ReadHeader,
    ReadFixedLengthContent,
    ReadChunkSize,
    ReadChunkedContent,
    ReadChunkDelimiter,
    ReadChunkFooter,
    BadMessage,
}

struct Malformed;

type Parsed<T> = Result<T, Malformed>;

pub struct Decoder {
    state: State,
    message: Option<Request>,
    header: Option<(String, String)>,
    trailer_started: bool,
    content_length: i64,
    chunk_size: i64,
    header_size: usize,
    reset_requested: bool,
}

impl Default for Decoder {
    fn default() -> Decoder {
        Decoder {
            state: State::SkipInitialLineChars,
            message: None,
            header: None,
            trailer_started: false,
            content_length: UNSET_LENGTH,
            chunk_size: 0,
            header_size: 0,
            reset_requested: false,
        }
    }
}

impl Decoder {
    pub fn decode(&mut self, buffer: &mut Vec<u8>) -> Vec<Chunk> {
        while !buffer.is_empty() {
            let before = buffer.len();
            let out = self.step(buffer);
            if !out.is_empty() {
                return out;
            }
            if buffer.len() == before {
                break;
            }
        }
        Vec::new()
    }

    pub fn expectation_failed(&mut self) {
        if matches!(self.state, State::ReadChunkSize | State::ReadFixedLengthContent) {
            self.reset_requested = true;
        }
    }

    fn reset_now(&mut self) {
        self.message = None;
        self.header = None;
        self.content_length = UNSET_LENGTH;
        self.header_size = 0;
        self.trailer_started = false;
        self.reset_requested = false;
        self.state = State::SkipInitialLineChars;
    }

    fn step(&mut self, buffer: &mut Vec<u8>) -> Vec<Chunk> {
        if self.reset_requested {
            self.reset_now();
        }
        let mut out = Vec::new();
        match self.state {
            State::ReadChunkSize | State::ReadChunkedContent | State::ReadChunkDelimiter => self.read_chunks(buffer, &mut out),
            State::SkipInitialLineChars | State::ReadInitial | State::ReadHeader => self.read_head(buffer, &mut out),
            State::ReadFixedLengthContent => {
                if buffer.is_empty() {
                    return out;
                }
                let read = buffer.len().min(MAX_CHUNK_SIZE).min(usize::try_from(self.chunk_size).unwrap_or(usize::MAX));
                buffer.drain(..read);
                self.chunk_size -= read as i64;
                if self.chunk_size == 0 {
                    out.push(Chunk { part: Part::Last { failed: false }, bytes: read });
                    self.reset_now();
                } else {
                    out.push(Chunk { part: Part::Content, bytes: read });
                }
            }
            State::ReadChunkFooter => match self.read_trailer(buffer) {
                Ok(None) => {}
                Ok(Some(())) => {
                    out.push(Chunk { part: Part::Last { failed: false }, bytes: 0 });
                    self.reset_now();
                }
                Err(Malformed) => out.push(self.invalid_chunk(buffer)),
            },
            State::BadMessage => buffer.clear(),
        }
        out
    }

    fn read_chunks(&mut self, buffer: &mut Vec<u8>, out: &mut Vec<Chunk>) {
        if self.state == State::ReadChunkSize {
            let line = match parse_line(buffer, &mut 0, MAX_INITIAL_LINE) {
                Ok(Some(line)) => line,
                Ok(None) => return,
                Err(Malformed) => return out.push(self.invalid_chunk(buffer)),
            };
            let Some(size) = chunk_size(&line) else {
                return out.push(self.invalid_chunk(buffer));
            };
            self.chunk_size = i64::from(size);
            if size == 0 {
                self.state = State::ReadChunkFooter;
                return;
            }
            self.state = State::ReadChunkedContent;
        }
        if self.state == State::ReadChunkedContent {
            let read = usize::try_from(self.chunk_size).unwrap_or(usize::MAX).min(MAX_CHUNK_SIZE).min(buffer.len());
            if read == 0 {
                return;
            }
            buffer.drain(..read);
            self.chunk_size -= read as i64;
            out.push(Chunk { part: Part::Content, bytes: read });
            if self.chunk_size != 0 {
                return;
            }
            self.state = State::ReadChunkDelimiter;
        }
        if buffer.len() >= 2 {
            if buffer[0] == b'\r' && buffer[1] == b'\n' {
                buffer.drain(..2);
                self.state = State::ReadChunkSize;
            } else {
                out.push(self.invalid_chunk(buffer));
            }
        }
    }

    fn read_head(&mut self, buffer: &mut Vec<u8>, out: &mut Vec<Chunk>) {
        if self.state != State::ReadHeader {
            match self.read_initial(buffer) {
                Ok(true) => {}
                Ok(false) => return,
                Err(Malformed) => return out.push(self.invalid_message(buffer)),
            }
        }
        match self.read_headers(buffer) {
            Ok(None) => {}
            Ok(Some(next)) => {
                self.state = next;
                let message = self.message.take().expect("headers belong to a message");
                out.push(Chunk { part: Part::Head(message), bytes: 0 });
                match next {
                    State::ReadChunkSize => {}
                    _ if self.content_length > 0 => self.chunk_size = self.content_length,
                    _ => {
                        out.push(Chunk { part: Part::Last { failed: false }, bytes: 0 });
                        self.reset_now();
                    }
                }
            }
            Err(Malformed) => out.push(self.invalid_message(buffer)),
        }
    }

    fn read_initial(&mut self, buffer: &mut Vec<u8>) -> Parsed<bool> {
        if buffer.is_empty() {
            return Ok(false);
        }
        if self.state == State::SkipInitialLineChars {
            let limit = MAX_INITIAL_LINE.min(buffer.len());
            let Some(first) = buffer[..limit].iter().position(|&byte| byte != b'\r' && byte != b'\n') else {
                let readable = buffer.len();
                buffer.drain(..limit);
                return if readable > MAX_INITIAL_LINE { Err(Malformed) } else { Ok(false) };
            };
            if is_iso_control(buffer[first]) {
                return Err(Malformed);
            }
            buffer.drain(..first);
            self.state = State::ReadInitial;
        }
        let Some(line) = parse_line(buffer, &mut 0, MAX_INITIAL_LINE)? else {
            return Ok(false);
        };
        let [method, uri, version] = split_initial_line(&line)?;
        self.message = Some(Request { version: parse_version(&version)?, method: parse_method(method)?, uri, headers: Vec::new(), failed: false });
        self.state = State::ReadHeader;
        Ok(true)
    }

    fn read_headers(&mut self, buffer: &mut Vec<u8>) -> Parsed<Option<State>> {
        loop {
            let Some(line) = parse_line(buffer, &mut self.header_size, MAX_HEADER_SIZE)? else {
                return Ok(None);
            };
            if line.is_empty() {
                break;
            }
            self.header_line(&line, false)?;
        }
        self.commit_header(false)?;
        let message = self.message.as_mut().expect("headers belong to a message");
        let lengths: Vec<String> = message.values("content-length").into_iter().map(str::to_owned).collect();
        if lengths.is_empty() {
            self.content_length = websocket_content_length(message);
        } else {
            self.content_length = normalized_content_length(&lengths)?;
            let first = java_string_trim(&lengths[0]);
            if lengths.len() > 1 || first.parse::<i64>().ok() != Some(self.content_length) {
                message.set("content-length", self.content_length.to_string());
            }
        }
        let has_transfer_encoding = message.has("transfer-encoding");
        if has_transfer_encoding && !message.version.canonical_1_1 {
            return Err(Malformed);
        }
        let chunked = message.has_token("transfer-encoding", "chunked");
        if has_transfer_encoding && !chunked {
            return Err(Malformed);
        }
        if chunked {
            if !last_coding_chunked(&message.values("transfer-encoding"))? || !lengths.is_empty() {
                return Err(Malformed);
            }
            return Ok(Some(State::ReadChunkSize));
        }
        Ok(Some(State::ReadFixedLengthContent))
    }

    fn header_line(&mut self, line: &[u8], trailer: bool) -> Parsed<()> {
        let folds = matches!(line[0], b' ' | b'\t');
        match &mut self.header {
            Some((_, value)) if folds => {
                value.push(' ');
                value.push_str(java_string_trim(&latin1(line)));
            }
            _ => {
                self.commit_header(trailer)?;
                self.header = Some(split_header(line)?);
            }
        }
        Ok(())
    }

    fn commit_header(&mut self, trailer: bool) -> Parsed<()> {
        let Some((name, value)) = self.header.take() else {
            return Ok(());
        };
        if trailer && ["content-length", "transfer-encoding", "trailer"].iter().any(|banned| name.eq_ignore_ascii_case(banned)) {
            return Ok(());
        }
        if name.is_empty() || !name.bytes().all(token_char) || !valid_header_value(&value) {
            return Err(Malformed);
        }
        if !trailer {
            self.message.as_mut().expect("headers belong to a message").headers.push((name, value));
        }
        Ok(())
    }

    fn read_trailer(&mut self, buffer: &mut Vec<u8>) -> Parsed<Option<()>> {
        loop {
            let Some(line) = parse_line(buffer, &mut self.header_size, MAX_HEADER_SIZE)? else {
                return Ok(None);
            };
            if line.is_empty() {
                if self.trailer_started {
                    self.commit_header(true)?;
                }
                self.header = None;
                return Ok(Some(()));
            }
            self.trailer_started = true;
            self.header_line(&line, true)?;
        }
    }

    fn invalid_message(&mut self, buffer: &mut Vec<u8>) -> Chunk {
        self.state = State::BadMessage;
        buffer.clear();
        match self.message.take() {
            Some(mut message) => {
                message.failed = true;
                Chunk { part: Part::Head(message), bytes: 0 }
            }
            None => Chunk {
                part: Part::Invalid(Request { method: "GET".to_owned(), uri: INVALID_URI.to_owned(), version: HTTP_1_0, headers: Vec::new(), failed: true }),
                bytes: 0,
            },
        }
    }

    fn invalid_chunk(&mut self, buffer: &mut Vec<u8>) -> Chunk {
        self.state = State::BadMessage;
        self.message = None;
        buffer.clear();
        Chunk { part: Part::Last { failed: true }, bytes: 0 }
    }
}

fn parse_line(buffer: &mut Vec<u8>, size: &mut usize, max: usize) -> Parsed<Option<Vec<u8>>> {
    let room = max - *size;
    let scanned = (room + 2).min(buffer.len());
    let Some(feed) = buffer[..scanned].iter().position(|&byte| byte == b'\n') else {
        return if buffer.len() > room { Err(Malformed) } else { Ok(None) };
    };
    if feed == 0 || buffer[feed - 1] != b'\r' {
        return Err(Malformed);
    }
    let end = feed - 1;
    if end > 0 {
        if *size + end > max {
            return Err(Malformed);
        }
        *size += end;
    }
    let line = buffer[..end].to_vec();
    buffer.drain(..=feed);
    Ok(Some(line))
}

fn split_initial_line(line: &[u8]) -> Parsed<[String; 3]> {
    let end = line.len();
    if is_control_or_whitespace(line[end - 1]) {
        return Err(Malformed);
    }
    let a_start = find_non_sp_lenient(line, 0)?;
    let a_end = find_sp_lenient(line, a_start);
    let b_start = find_non_sp_lenient(line, a_end)?;
    let b_end = find_sp_lenient(line, b_start);
    let c_start = find_non_sp_lenient(line, b_end)?;
    let c_end = find_end_of_string(line, c_start.saturating_sub(1), end);
    let third = if c_start < c_end { latin1(&line[c_start..c_end]) } else { String::new() };
    Ok([latin1(&line[a_start..a_end]), latin1(&line[b_start..b_end]), third])
}

fn parse_version(text: &str) -> Parsed<Version> {
    match text {
        "HTTP/1.1" => return Ok(HTTP_1_1),
        "HTTP/1.0" => return Ok(HTTP_1_0),
        "" => return Err(Malformed),
        _ => {}
    }
    let upper: Vec<char> = text.to_uppercase().chars().collect();
    if upper.len() != 8 || !upper.starts_with(&['H', 'T', 'T', 'P', '/']) || upper[6] != '.' {
        return Err(Malformed);
    }
    let digit = |character: char| character.is_ascii_digit().then(|| u32::from(character) - u32::from('0')).ok_or(Malformed);
    Ok(Version { major: digit(upper[5])?, minor: digit(upper[7])?, keep_alive_default: true, canonical_1_1: false })
}

fn parse_method(name: String) -> Parsed<String> {
    if KNOWN_METHODS.contains(&name.as_str()) {
        return Ok(name);
    }
    if name.is_empty() || !name.chars().all(|character| u8::try_from(character).is_ok_and(token_char)) {
        return Err(Malformed);
    }
    Ok(name)
}

fn split_header(line: &[u8]) -> Parsed<(String, String)> {
    let end = line.len();
    let Some(name_end) = line.iter().position(|&byte| byte == b':') else {
        return Err(Malformed);
    };
    let colon_end = name_end + 1;
    let name = latin1(&line[..name_end]);
    let mut value_start = colon_end;
    while value_start < end && is_whitespace(line[value_start]) {
        if !is_ows(line[value_start]) {
            return Err(Malformed);
        }
        value_start += 1;
    }
    if value_start == end {
        return Ok((name, String::new()));
    }
    let value_end = find_end_of_string(line, 0, end);
    Ok((name, latin1(&line[value_start..value_end])))
}

fn normalized_content_length(fields: &[String]) -> Parsed<i64> {
    if fields.len() > 1 || fields[0].contains(',') {
        return Err(Malformed);
    }
    let field = &fields[0];
    if !field.starts_with(|character: char| character.is_ascii_digit()) {
        return Err(Malformed);
    }
    field.parse::<i64>().map_err(|_| Malformed)
}

fn websocket_content_length(message: &Request) -> i64 {
    if message.method == "GET" && message.has("sec-websocket-key1") && message.has("sec-websocket-key2") { 8 } else { -1 }
}

fn last_coding_chunked(fields: &[&str]) -> Parsed<bool> {
    let (mut seen, mut last) = (false, false);
    for field in fields {
        for coding in field.split(',') {
            let coding = coding.trim_matches(|character| character == ' ' || character == '\t');
            if coding.is_empty() {
                continue;
            }
            last = coding.eq_ignore_ascii_case("chunked");
            if last {
                if seen {
                    return Err(Malformed);
                }
                seen = true;
            }
        }
    }
    Ok(last)
}

fn chunk_size(line: &[u8]) -> Option<i32> {
    if line.contains(&b';') && !valid_chunk_extensions(line) {
        return None;
    }
    let mut result: i64 = 0;
    for (index, &byte) in line.iter().enumerate() {
        let Some(digit) = char::from(byte).to_digit(16) else {
            let rest = &line[index..];
            let separator = rest.iter().position(|&next| next != b' ' && next != b'\t')?;
            return (rest[separator] == b';' && index > 0).then_some(result as i32);
        };
        result = result * 16 + i64::from(digit);
        if result > i64::from(i32::MAX) {
            return None;
        }
    }
    (!line.is_empty()).then_some(result as i32)
}

fn valid_chunk_extensions(line: &[u8]) -> bool {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Extension {
        Size,
        Name,
        ValueStart,
        Quoted,
        Escaped,
        QuotedEnd,
        Token,
    }
    let separator = |byte: u8, extra: &[u8]| b"(),/:<=>?@[\\]{}".contains(&byte) || extra.contains(&byte);
    let visible = |byte: u8| (33..=126).contains(&byte);
    let mut state = Extension::Size;
    for &byte in line {
        if byte >= 0x80 {
            return false;
        }
        state = match state {
            Extension::Size if byte.is_ascii_hexdigit() || byte == b' ' || byte == b'\t' => Extension::Size,
            Extension::Size | Extension::QuotedEnd | Extension::Token if byte == b';' => Extension::Name,
            Extension::Name if (visible(byte) && !separator(byte, b"")) || byte == b' ' || byte == b'\t' => Extension::Name,
            Extension::Name if byte == b'=' => Extension::ValueStart,
            Extension::ValueStart if byte == b' ' || byte == b'\t' => Extension::ValueStart,
            Extension::ValueStart if byte == b'"' => Extension::Quoted,
            Extension::ValueStart if visible(byte) && !separator(byte, b"\"") => Extension::Token,
            Extension::Quoted if byte == b'\\' => Extension::Escaped,
            Extension::Quoted if byte == b'"' => Extension::QuotedEnd,
            Extension::Quoted if byte == b'\t' || byte == b' ' || byte == b'!' || (35..=91).contains(&byte) || (93..=126).contains(&byte) => Extension::Quoted,
            Extension::Escaped if byte == b'\t' || byte == b' ' || visible(byte) => Extension::Quoted,
            Extension::QuotedEnd if byte == b'\t' || byte == b' ' => Extension::QuotedEnd,
            Extension::Token if visible(byte) && !separator(byte, b";") => Extension::Token,
            _ => return false,
        };
    }
    !matches!(state, Extension::Quoted | Extension::Escaped | Extension::ValueStart)
}

fn valid_header_value(value: &str) -> bool {
    let mut characters = value.chars();
    let Some(first) = characters.next() else {
        return true;
    };
    if u32::from(first) < 33 || first == '\u{7f}' {
        return false;
    }
    characters.all(|character| !((u32::from(character) < 32 && character != '\t') || character == '\u{7f}'))
}

fn token_char(byte: u8) -> bool {
    match byte {
        0..=63 => TOKEN_CHARS_LOW >> byte & 1 != 0,
        64..=127 => TOKEN_CHARS_HIGH >> (byte - 64) & 1 != 0,
        _ => false,
    }
}

fn find_non_sp_lenient(line: &[u8], from: usize) -> Parsed<usize> {
    for (index, &byte) in line.iter().enumerate().skip(from) {
        if !is_sp_lenient(byte) {
            if is_whitespace(byte) {
                return Err(Malformed);
            }
            return Ok(index);
        }
    }
    Ok(line.len())
}

fn find_sp_lenient(line: &[u8], from: usize) -> usize {
    line.iter().enumerate().skip(from).find(|(_, byte)| is_sp_lenient(**byte)).map_or(line.len(), |(index, _)| index)
}

fn find_end_of_string(line: &[u8], start: usize, end: usize) -> usize {
    (start + 1..end).rev().find(|&index| !is_ows(line[index])).map_or(0, |index| index + 1)
}

fn java_string_trim(text: &str) -> &str {
    text.trim_matches(|character: char| character <= ' ')
}

fn is_sp_lenient(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | 0x0b | 0x0c | b'\r')
}

fn is_whitespace(byte: u8) -> bool {
    matches!(byte, b'\t' | b'\n' | 0x0b | 0x0c | b'\r' | 0x1c..=0x1f | b' ')
}

fn is_ows(byte: u8) -> bool {
    byte == b' ' || byte == b'\t'
}

fn is_iso_control(byte: u8) -> bool {
    byte < 0x20 || (0x7f..=0x9f).contains(&byte)
}

fn is_control_or_whitespace(byte: u8) -> bool {
    byte <= b' '
}
