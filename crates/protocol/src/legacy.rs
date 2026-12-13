use crate::reader::{DecodeError, Reader};

const GET_INFO: u8 = 0xfe;
const GET_INFO_VERSION_1: u8 = 1;
const CUSTOM_PAYLOAD: u8 = 0xfa;
const DISCONNECT: u8 = 0xff;
const PING_CHANNEL: &str = "MC|PingHost";
const MIN_PING_PROTOCOL: u8 = 73;
const FAKE_PROTOCOL_VERSION: i32 = 127;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegacyPing {
    Before1_3,
    Since1_4(Option<String>),
}

pub fn detect(first_read: &[u8]) -> Option<LegacyPing> {
    let (&id, rest) = first_read.split_first()?;
    if id != GET_INFO {
        return None;
    }
    let (&version, payload) = match rest.split_first() {
        None => return Some(LegacyPing::Before1_3),
        Some(split) => split,
    };
    if version != GET_INFO_VERSION_1 {
        return None;
    }
    if payload.is_empty() {
        return Some(LegacyPing::Since1_4(None));
    }
    ping_host(payload).ok().flatten().map(|host| LegacyPing::Since1_4(Some(host)))
}

fn ping_host(payload: &[u8]) -> Result<Option<String>, DecodeError> {
    let mut reader = Reader::new(payload);
    if reader.u8()? != CUSTOM_PAYLOAD {
        return Ok(None);
    }
    if read_string(&mut reader)? != PING_CHANNEL {
        return Ok(None);
    }
    let size = reader.u16()?;
    if reader.remaining() != usize::from(size) {
        return Ok(None);
    }
    if reader.u8()? < MIN_PING_PROTOCOL {
        return Ok(None);
    }
    let host = read_string(&mut reader)?;
    let port = i32::from_be_bytes([reader.u8()?, reader.u8()?, reader.u8()?, reader.u8()?]);
    Ok((port <= 65535).then_some(host))
}

fn read_string(reader: &mut Reader) -> Result<String, DecodeError> {
    let count = reader.u16()? as i16;
    let count = usize::try_from(count).map_err(|_| DecodeError::NegativeLength)?;
    let units = (0..count)
        .map(|_| reader.u16())
        .collect::<Result<Vec<u16>, DecodeError>>()?;
    Ok(String::from_utf16_lossy(&units))
}

pub fn before_1_3_text(motd: &str, players: i32, max_players: i32) -> String {
    format!("{motd}\u{a7}{players}\u{a7}{max_players}")
}

pub fn since_1_4_text(version: &str, motd: &str, players: i32, max_players: i32) -> String {
    format!("\u{a7}1\0{FAKE_PROTOCOL_VERSION}\0{version}\0{motd}\0{players}\0{max_players}")
}

pub fn response(text: &str) -> Vec<u8> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut out = Vec::with_capacity(3 + units.len() * 2);
    out.push(DISCONNECT);
    out.extend_from_slice(&(units.len() as u16).to_be_bytes());
    for unit in units {
        out.extend_from_slice(&unit.to_be_bytes());
    }
    out
}
