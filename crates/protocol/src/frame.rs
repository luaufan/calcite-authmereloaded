use crate::writer::{EncodeError, varint_size, write_varint};

pub const MAX_FRAME_BODY: usize = (1 << 21) - 1;
const DEFLATE_SLACK: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    LengthTooWide,
    EmptyFrame,
}

impl FrameError {
    pub fn java_message(&self) -> &'static str {
        match self {
            FrameError::LengthTooWide => {
                "io.netty.handler.codec.CorruptedFrameException: length wider than 21-bit"
            }
            FrameError::EmptyFrame => {
                "io.netty.handler.codec.CorruptedFrameException: Frame length cannot be zero"
            }
        }
    }
}

pub fn split_frame(buffer: &[u8]) -> Result<Option<(usize, usize)>, FrameError> {
    let mut length = 0usize;
    for (index, &byte) in buffer.iter().take(3).enumerate() {
        length |= usize::from(byte & 0x7f) << (index * 7);
        if byte & 0x80 == 0 {
            if length == 0 {
                return Err(FrameError::EmptyFrame);
            }
            let header = index + 1;
            return Ok((buffer.len() - header >= length).then_some((header, length)));
        }
    }
    if buffer.len() >= 3 {
        Err(FrameError::LengthTooWide)
    } else {
        Ok(None)
    }
}

pub fn fits_any_frame(packet_length: usize) -> bool {
    packet_length <= MAX_FRAME_BODY - DEFLATE_SLACK
}

pub fn frame_too_large(body_length: usize) -> String {
    format!("io.netty.handler.codec.EncoderException: Packet too large: size {body_length} is over 8")
}

pub fn frame(body: &[u8]) -> Result<Vec<u8>, EncodeError> {
    let mut out = Vec::with_capacity(varint_size(body.len() as i32) + body.len());
    frame_into(&mut out, body)?;
    Ok(out)
}

pub fn frame_header_into(out: &mut Vec<u8>, body_len: usize) -> Result<(), EncodeError> {
    if body_len > MAX_FRAME_BODY {
        return Err(EncodeError::FrameTooLarge);
    }
    write_varint(out, body_len as i32);
    Ok(())
}

pub fn frame_into(out: &mut Vec<u8>, body: &[u8]) -> Result<(), EncodeError> {
    frame_header_into(out, body.len())?;
    out.extend_from_slice(body);
    Ok(())
}

pub fn frame_uncompressed_into(out: &mut Vec<u8>, packet: &[u8]) -> Result<(), EncodeError> {
    let body_len = packet.len() + 1;
    if body_len > MAX_FRAME_BODY {
        return Err(EncodeError::FrameTooLarge);
    }
    write_varint(out, body_len as i32);
    out.push(0);
    out.extend_from_slice(packet);
    Ok(())
}
