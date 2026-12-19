#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    EndOfData,
    VarIntTooBig,
    StringTooLong,
    NegativeLength,
    UnknownPacket(i32),
    UnknownIntent(i32),
    TrailingBytes(usize),
    TooLarge,
    BadIdentifier,
    BadEnum,
    BadNbt,
    BadPublicKey,
    Rejected,
}

pub const MAX_STRING: usize = 32767;

pub struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Reader<'a> {
        Reader { bytes }
    }

    pub fn remaining(&self) -> usize {
        self.bytes.len()
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], DecodeError> {
        let (taken, rest) = self
            .bytes
            .split_at_checked(count)
            .ok_or(DecodeError::EndOfData)?;
        self.bytes = rest;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        let bytes = self.take(N)?;
        Ok(bytes.try_into().expect("take returns exactly N bytes"))
    }

    pub fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.array::<1>()?[0])
    }

    pub fn i8(&mut self) -> Result<i8, DecodeError> {
        Ok(self.u8()? as i8)
    }

    pub fn bool(&mut self) -> Result<bool, DecodeError> {
        Ok(self.u8()? != 0)
    }

    pub fn i32(&mut self) -> Result<i32, DecodeError> {
        Ok(i32::from_be_bytes(self.array()?))
    }

    pub fn uuid(&mut self) -> Result<u128, DecodeError> {
        Ok(u128::from_be_bytes(self.array()?))
    }

    pub fn bytes(&mut self, count: usize) -> Result<&'a [u8], DecodeError> {
        self.take(count)
    }

    pub fn upcoming(&self) -> &'a [u8] {
        self.bytes
    }

    pub fn rest(&mut self) -> &'a [u8] {
        std::mem::take(&mut self.bytes)
    }

    pub fn length(&mut self, max: usize) -> Result<usize, DecodeError> {
        let length = self.varint()?;
        if i64::from(length) > max as i64 {
            return Err(DecodeError::TooLarge);
        }
        usize::try_from(length).map_err(|_| DecodeError::NegativeLength)
    }

    pub fn byte_array(&mut self, max: usize) -> Result<&'a [u8], DecodeError> {
        let length = self.length(max)?;
        self.take(length)
    }

    pub fn identifier(&mut self) -> Result<String, DecodeError> {
        self.identifier_within(MAX_STRING)
    }

    pub fn identifier_within(&mut self, max_chars: usize) -> Result<String, DecodeError> {
        calcite_data::identifier::parse(&self.utf(max_chars)?).ok_or(DecodeError::BadIdentifier)
    }

    pub fn u16(&mut self) -> Result<u16, DecodeError> {
        Ok(u16::from_be_bytes(self.array()?))
    }

    pub fn i64(&mut self) -> Result<i64, DecodeError> {
        Ok(i64::from_be_bytes(self.array()?))
    }

    pub fn f32(&mut self) -> Result<f32, DecodeError> {
        Ok(f32::from_bits(self.i32()? as u32))
    }

    pub fn f64(&mut self) -> Result<f64, DecodeError> {
        Ok(f64::from_bits(self.i64()? as u64))
    }

    pub fn varint(&mut self) -> Result<i32, DecodeError> {
        let mut value = 0u32;
        for index in 0..6 {
            let byte = self.u8()?;
            if index == 5 {
                return Err(DecodeError::VarIntTooBig);
            }
            value |= u32::from(byte & 0x7f) << (index * 7);
            if byte & 0x80 == 0 {
                return Ok(value as i32);
            }
        }
        unreachable!("the sixth byte always returns")
    }

    pub fn varlong(&mut self) -> Result<i64, DecodeError> {
        let mut value = 0u64;
        for index in 0..11 {
            let byte = self.u8()?;
            if index == 10 {
                return Err(DecodeError::VarIntTooBig);
            }
            value |= u64::from(byte & 0x7f) << (index * 7);
            if byte & 0x80 == 0 {
                return Ok(value as i64);
            }
        }
        unreachable!("the eleventh byte always returns")
    }

    pub fn utf(&mut self, max_chars: usize) -> Result<String, DecodeError> {
        let length = self.varint()?;
        let max_bytes = i64::try_from(max_chars).unwrap_or(i64::MAX).saturating_mul(3);
        if i64::from(length) > max_bytes {
            return Err(DecodeError::StringTooLong);
        }
        let length = usize::try_from(length).map_err(|_| DecodeError::NegativeLength)?;
        let text = String::from_utf8_lossy(self.take(length)?).into_owned();
        if text.encode_utf16().count() > max_chars {
            return Err(DecodeError::StringTooLong);
        }
        Ok(text)
    }

    pub fn finish(self) -> Result<(), DecodeError> {
        match self.bytes.len() {
            0 => Ok(()),
            extra => Err(DecodeError::TrailingBytes(extra)),
        }
    }
}
