//! Bounds-checked binary reader and validation limits for C37.118.2 frame parsing.

use crate::c37118::error::C37Error;
use crate::c37118::parser::common::{CRC_SIZE, HEADER_SIZE};

/// Validation limits for untrusted input. Applied before any allocation.
/// Maximum number of phasor channels per PMU.
pub const MAX_PHASORS: usize = 256;
/// Maximum number of analog channels per PMU.
pub const MAX_ANALOGS: usize = 256;
/// Maximum number of digital status words per PMU.
pub const MAX_DIGITAL_WORDS: usize = 256;
/// Maximum number of PMUs in a single configuration frame.
pub const MAX_PMU_COUNT: usize = 256;
/// Maximum number of TLV fields in a CFG-3 frame.
pub const MAX_TLV_FIELDS: usize = 256;
/// Maximum byte length of a single TLV field value.
pub const MAX_TLV_FIELD_LEN: usize = 4096;
/// Maximum byte length of a CFG-3 string field.
pub const MAX_CFG3_STRING_LEN: usize = 256;

/// Command word is 2 bytes.
const CMD_WORD_SIZE: usize = 2;
/// Maximum extended command payload: u16::MAX frame - header - cmd word - CRC.
pub const MAX_EXTENDED_CMD_PAYLOAD: usize =
    u16::MAX as usize - HEADER_SIZE - CMD_WORD_SIZE - CRC_SIZE;

/// Bounds-checked reader for parsing untrusted C37.118.2 binary data.
///
/// All read operations validate sufficient remaining bytes before accessing
/// the buffer, returning `C37Error::IncompleteFrame` on underflow.
pub struct SafeReader<'a> {
    data: &'a [u8],
    offset: usize,
}

impl<'a> SafeReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, offset: 0 }
    }

    pub fn from_offset(data: &'a [u8], offset: usize) -> Self {
        Self { data, offset }
    }

    pub fn offset(&self) -> usize {
        self.offset
    }

    pub fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.offset)
    }

    /// Ensure at least `n` bytes remain, returning an error if not.
    pub fn require(&self, n: usize) -> Result<(), C37Error> {
        if self.remaining() < n {
            Err(C37Error::IncompleteFrame {
                expected: self.offset + n,
                actual: self.data.len(),
            })
        } else {
            Ok(())
        }
    }

    pub fn read_u8(&mut self) -> Result<u8, C37Error> {
        self.require(1)?;
        let val = self.data[self.offset];
        self.offset += 1;
        Ok(val)
    }

    pub fn read_u16_be(&mut self) -> Result<u16, C37Error> {
        self.require(2)?;
        let val = u16::from_be_bytes([self.data[self.offset], self.data[self.offset + 1]]);
        self.offset += 2;
        Ok(val)
    }

    pub fn read_i16_be(&mut self) -> Result<i16, C37Error> {
        self.require(2)?;
        let val = i16::from_be_bytes([self.data[self.offset], self.data[self.offset + 1]]);
        self.offset += 2;
        Ok(val)
    }

    pub fn read_u32_be(&mut self) -> Result<u32, C37Error> {
        self.require(4)?;
        let val = u32::from_be_bytes([
            self.data[self.offset],
            self.data[self.offset + 1],
            self.data[self.offset + 2],
            self.data[self.offset + 3],
        ]);
        self.offset += 4;
        Ok(val)
    }

    pub fn read_f32_be(&mut self) -> Result<f32, C37Error> {
        self.require(4)?;
        let val = f32::from_be_bytes([
            self.data[self.offset],
            self.data[self.offset + 1],
            self.data[self.offset + 2],
            self.data[self.offset + 3],
        ]);
        self.offset += 4;
        Ok(val)
    }

    pub fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], C37Error> {
        self.require(len)?;
        let slice = &self.data[self.offset..self.offset + len];
        self.offset += len;
        Ok(slice)
    }

    /// Skip `len` bytes without reading them.
    pub fn skip(&mut self, len: usize) -> Result<(), C37Error> {
        self.require(len)?;
        self.offset += len;
        Ok(())
    }

    /// Read a fixed-length string field, trimming at the first null byte.
    pub fn read_cstring(&mut self, len: usize) -> Result<String, C37Error> {
        let slice = self.read_bytes(len)?;
        let null_pos = slice.iter().position(|&b| b == 0).unwrap_or(len);
        Ok(String::from_utf8_lossy(&slice[..null_pos]).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_read_u16_be() {
        let data = [0x12, 0x34];
        let mut r = SafeReader::new(&data);
        assert_eq!(r.read_u16_be().unwrap(), 0x1234);
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn test_read_past_end() {
        let data = [0x12];
        let mut r = SafeReader::new(&data);
        assert!(r.read_u16_be().is_err());
    }

    #[test]
    fn test_read_cstring_null_terminated() {
        let data = [b'H', b'i', 0, 0, 0, 0];
        let mut r = SafeReader::new(&data);
        assert_eq!(r.read_cstring(6).unwrap(), "Hi");
    }

    #[test]
    fn test_read_cstring_no_null() {
        let data = [b'A', b'B', b'C', b'D'];
        let mut r = SafeReader::new(&data);
        assert_eq!(r.read_cstring(4).unwrap(), "ABCD");
    }

    #[test]
    fn test_read_cstring_insufficient_data() {
        let data = [b'A', b'B'];
        let mut r = SafeReader::new(&data);
        assert!(r.read_cstring(4).is_err());
    }

    #[test]
    fn test_read_f32_be() {
        let val: f32 = 1.5;
        let bytes = val.to_be_bytes();
        let mut r = SafeReader::new(&bytes);
        let result = r.read_f32_be().unwrap();
        assert!((result - 1.5).abs() < f32::EPSILON);
    }

    #[test]
    fn test_sequential_reads() {
        let data = [0x00, 0x01, 0x00, 0x02, 0xFF];
        let mut r = SafeReader::new(&data);
        assert_eq!(r.read_u16_be().unwrap(), 1);
        assert_eq!(r.read_u16_be().unwrap(), 2);
        assert_eq!(r.read_u8().unwrap(), 0xFF);
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn test_require() {
        let data = [0u8; 10];
        let r = SafeReader::new(&data);
        assert!(r.require(10).is_ok());
        assert!(r.require(11).is_err());
    }

    #[test]
    fn test_skip() {
        let data = [0x01, 0x02, 0x03, 0x04];
        let mut r = SafeReader::new(&data);
        r.skip(2).unwrap();
        assert_eq!(r.read_u8().unwrap(), 0x03);
    }

    #[test]
    fn test_skip_past_end() {
        let data = [0x01];
        let mut r = SafeReader::new(&data);
        assert!(r.skip(5).is_err());
    }

    #[test]
    fn test_from_offset() {
        let data = [0x01, 0x02, 0x03, 0x04];
        let mut r = SafeReader::from_offset(&data, 2);
        assert_eq!(r.read_u8().unwrap(), 0x03);
        assert_eq!(r.remaining(), 1);
    }

    #[test]
    fn test_empty_data() {
        let data: [u8; 0] = [];
        let r = SafeReader::new(&data);
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn test_read_bytes_zero() {
        let data = [0x01, 0x02];
        let mut r = SafeReader::new(&data);
        let bytes = r.read_bytes(0).unwrap();
        assert!(bytes.is_empty());
        assert_eq!(r.offset(), 0);
    }

    #[test]
    fn test_read_i16_be() {
        let data = [0xFF, 0xFE]; // -2 in big-endian
        let mut r = SafeReader::new(&data);
        assert_eq!(r.read_i16_be().unwrap(), -2);
    }

    #[test]
    fn test_read_cstring_all_null() {
        let data = [0x00; 4];
        let mut r = SafeReader::new(&data);
        assert_eq!(r.read_cstring(4).unwrap(), "");
    }
}
