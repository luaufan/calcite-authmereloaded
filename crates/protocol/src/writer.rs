#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeError {
    StringTooLong,
    FrameTooLarge,
    TooManyEntries,
    UnregisteredHolder,
}

pub fn varint_size(value: i32) -> usize {
    let bits = 32 - (value as u32).leading_zeros() as usize;
    bits.div_ceil(7).clamp(1, 5)
}

pub fn write_varint(out: &mut Vec<u8>, value: i32) {
    let mut value = value as u32;
    while value & !0x7f != 0 {
        out.push((value & 0x7f) as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

pub fn write_utf(out: &mut Vec<u8>, value: &str, max_chars: usize) -> Result<(), EncodeError> {
    if value.encode_utf16().count() > max_chars {
        return Err(EncodeError::StringTooLong);
    }
    write_varint(out, value.len() as i32);
    out.extend_from_slice(value.as_bytes());
    Ok(())
}

pub fn write_varlong(out: &mut Vec<u8>, value: i64) {
    let mut value = value as u64;
    while value & !0x7f != 0 {
        out.push((value & 0x7f) as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

pub struct PacketWriter(Vec<u8>);

impl PacketWriter {
    pub fn new(id: i32) -> PacketWriter {
        PacketWriter::with_capacity(id, 32)
    }

    pub fn with_capacity(id: i32, capacity: usize) -> PacketWriter {
        let mut out = Vec::with_capacity(capacity);
        write_varint(&mut out, id);
        PacketWriter(out)
    }

    pub fn varint(&mut self, value: i32) -> &mut PacketWriter {
        write_varint(&mut self.0, value);
        self
    }

    pub fn varlong(&mut self, value: i64) -> &mut PacketWriter {
        write_varlong(&mut self.0, value);
        self
    }

    pub fn u8(&mut self, value: u8) -> &mut PacketWriter {
        self.0.push(value);
        self
    }

    pub fn bool(&mut self, value: bool) -> &mut PacketWriter {
        self.u8(u8::from(value))
    }

    pub fn i16(&mut self, value: i16) -> &mut PacketWriter {
        self.bytes(&value.to_be_bytes())
    }

    pub fn i32(&mut self, value: i32) -> &mut PacketWriter {
        self.bytes(&value.to_be_bytes())
    }

    pub fn i64(&mut self, value: i64) -> &mut PacketWriter {
        self.bytes(&value.to_be_bytes())
    }

    pub fn f32(&mut self, value: f32) -> &mut PacketWriter {
        self.bytes(&value.to_be_bytes())
    }

    pub fn f64(&mut self, value: f64) -> &mut PacketWriter {
        self.bytes(&value.to_be_bytes())
    }

    pub fn uuid(&mut self, value: u128) -> &mut PacketWriter {
        self.bytes(&value.to_be_bytes())
    }

    pub fn utf(&mut self, value: &str, max_chars: usize) -> Result<&mut PacketWriter, EncodeError> {
        write_utf(&mut self.0, value, max_chars)?;
        Ok(self)
    }

    pub fn bytes(&mut self, bytes: &[u8]) -> &mut PacketWriter {
        self.0.extend_from_slice(bytes);
        self
    }

    pub fn nbt(&mut self, tag: &calcite_nbt::Tag) -> &mut PacketWriter {
        calcite_nbt::write_any(Some(tag), &mut self.0);
        self
    }

    pub fn checked_nbt(&mut self, tag: &calcite_nbt::Tag) -> Result<&mut PacketWriter, EncodeError> {
        if !calcite_nbt::write_any_reporting(Some(tag), &mut self.0).is_empty() {
            return Err(EncodeError::StringTooLong);
        }
        Ok(self)
    }

    pub fn finish(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.0)
    }
}
