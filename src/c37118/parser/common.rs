use crate::c37118::common::compute_crc;
use crate::c37118::error::C37Error;
use crate::c37118::types::format::DataType;
use crate::c37118::types::protocol::{FrameType, SyncWord};
use crate::c37118::types::time::FracSec;
use byteorder::{BigEndian, ReadBytesExt};

/// Byte length of the fixed C37.118.2 frame header (sync + size + idcode + SOC + FRACSEC).
pub const HEADER_SIZE: usize = 14;
/// Byte length of the STAT word present in every data frame PMU block.
pub const STAT_SIZE: usize = 2;
/// Byte length of the CRC-CCITT appended to every frame.
pub const CRC_SIZE: usize = 2;

#[derive(Debug, Clone)]
pub struct CommonHeader {
    pub frame_type: FrameType,
    pub framesize: u16,
    pub idcode: u16,
    pub soc: u32,
    pub fracsec: FracSec,
}

pub fn parse_common_header(data: &[u8]) -> Result<(CommonHeader, &[u8]), C37Error> {
    if data.len() < HEADER_SIZE {
        return Err(C37Error::IncompleteFrame {
            expected: HEADER_SIZE,
            actual: data.len(),
        });
    }

    let sync_byte1 = data[0];
    if sync_byte1 != 0xAA {
        return Err(C37Error::InvalidSyncByte(sync_byte1));
    }

    let sync_word = SyncWord(((data[0] as u16) << 8) | (data[1] as u16));
    let frame_type = sync_word
        .frame_type()
        .ok_or(C37Error::UnknownFrameType(data[1]))?;

    let mut rdr = &data[2..];
    let framesize = rdr.read_u16::<BigEndian>().map_err(C37Error::Io)?;
    let idcode = rdr.read_u16::<BigEndian>().map_err(C37Error::Io)?;
    let soc = rdr.read_u32::<BigEndian>().map_err(C37Error::Io)?;
    let fracsec_raw = rdr.read_u32::<BigEndian>().map_err(C37Error::Io)?;

    let framesize_usize = framesize as usize;
    if framesize_usize > data.len() {
        return Err(C37Error::IncompleteFrame {
            expected: framesize_usize,
            actual: data.len(),
        });
    }
    if framesize_usize < HEADER_SIZE + CRC_SIZE {
        return Err(C37Error::InvalidFrameSize(framesize));
    }

    let fracsec = FracSec::from_u32(fracsec_raw);

    let header = CommonHeader {
        frame_type,
        framesize,
        idcode,
        soc,
        fracsec,
    };

    // Return payload between header and CRC — excludes both
    Ok((header, &data[HEADER_SIZE..framesize_usize - CRC_SIZE]))
}

pub fn validate_crc(frame_bytes: &[u8]) -> Result<(), C37Error> {
    if frame_bytes.len() < HEADER_SIZE + CRC_SIZE {
        return Err(C37Error::IncompleteFrame {
            expected: HEADER_SIZE + CRC_SIZE,
            actual: frame_bytes.len(),
        });
    }

    let reported_crc = u16::from_be_bytes([
        frame_bytes[frame_bytes.len() - 2],
        frame_bytes[frame_bytes.len() - 1],
    ]);

    let computed = compute_crc(frame_bytes);

    if computed != 0 {
        return Err(C37Error::CrcMismatch {
            expected: reported_crc,
            actual: computed,
        });
    }

    Ok(())
}

/// Computes the expected data frame size based on PMU configuration.
///
/// Size = HEADER (14) + STAT (2) + phasors + freq + dfreq + analogs + digitals + CRC (2)
/// where sizes depend on format flags (float/int16).
///
/// Returns `None` if the computation overflows (malicious or corrupt counts).
pub fn compute_data_frame_size(
    phasor_count: usize,
    phasor_type: DataType,
    freq_type: DataType,
    analog_count: usize,
    analog_type: DataType,
    digital_count: usize,
) -> Option<usize> {
    let phasor_size: usize = match phasor_type {
        DataType::Float32 => 8,
        DataType::Int16 => 4,
    };
    let freq_size: usize = match freq_type {
        DataType::Float32 => 4,
        DataType::Int16 => 2,
    };
    let analog_size: usize = match analog_type {
        DataType::Float32 => 4,
        DataType::Int16 => 2,
    };

    let phasor_bytes = phasor_count.checked_mul(phasor_size)?;
    let analog_bytes = analog_count.checked_mul(analog_size)?;
    let digital_bytes = digital_count.checked_mul(2)?;

    HEADER_SIZE
        .checked_add(STAT_SIZE)?
        .checked_add(phasor_bytes)?
        .checked_add(freq_size)? // FREQ
        .checked_add(freq_size)? // DFREQ
        .checked_add(analog_bytes)?
        .checked_add(digital_bytes)?
        .checked_add(CRC_SIZE)
}

pub fn split_frame(data: &[u8]) -> Result<(&[u8], &[u8]), C37Error> {
    if data.len() < HEADER_SIZE {
        return Err(C37Error::IncompleteFrame {
            expected: HEADER_SIZE,
            actual: data.len(),
        });
    }

    let framesize = u16::from_be_bytes([data[2], data[3]]) as usize;

    if framesize < HEADER_SIZE + CRC_SIZE {
        return Err(C37Error::InvalidFrameSize(framesize as u16));
    }

    if data.len() < framesize {
        return Err(C37Error::IncompleteFrame {
            expected: framesize,
            actual: data.len(),
        });
    }

    let frame = &data[..framesize];
    let remainder = &data[framesize..];

    Ok((frame, remainder))
}

pub fn parse_sync_word(data: &[u8]) -> Result<(FrameType, u8), C37Error> {
    if data.len() < 2 {
        return Err(C37Error::IncompleteFrame {
            expected: 2,
            actual: data.len(),
        });
    }

    let sync_byte1 = data[0];
    if sync_byte1 != 0xAA {
        return Err(C37Error::InvalidSyncByte(sync_byte1));
    }

    let sync_word = SyncWord(((data[0] as u16) << 8) | (data[1] as u16));
    let frame_type = sync_word
        .frame_type()
        .ok_or(C37Error::UnknownFrameType(data[1]))?;

    Ok((frame_type, sync_word.version()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::c37118::common::{CommonHeader, finalize_frame, write_header};
    use crate::c37118::types::protocol::PROTOCOL_VERSION;
    use crate::c37118::types::time::TimeQuality;

    fn make_test_header(frame_type: FrameType) -> CommonHeader {
        CommonHeader::new(
            frame_type,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        )
        .unwrap()
    }

    #[test]
    fn test_parse_valid_data_frame_header() {
        let mut buf = Vec::new();
        let header = make_test_header(FrameType::Data);
        write_header(&mut buf, &header);
        buf.extend_from_slice(b"extra data");
        // finalize_frame patches FRAMESIZE and appends CRC so parse_common_header sees valid data
        finalize_frame(&mut buf).unwrap();

        let (parsed, rest) = parse_common_header(&buf).unwrap();
        assert_eq!(parsed.frame_type, FrameType::Data);
        assert_eq!(parsed.idcode, 1);
        assert_eq!(parsed.soc, 1234567890);
        // payload = frame[14..framesize-2]; "extra data" is 10 bytes, CRC is 2
        assert_eq!(rest.len(), 10);
    }

    #[test]
    fn test_parse_valid_cfg2_header() {
        let mut buf = Vec::new();
        let header = make_test_header(FrameType::Cfg2);
        write_header(&mut buf, &header);
        finalize_frame(&mut buf).unwrap();

        let (parsed, _) = parse_common_header(&buf).unwrap();
        assert_eq!(parsed.frame_type, FrameType::Cfg2);
    }

    #[test]
    fn test_parse_header_invalid_sync() {
        let data = [0xBB, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let result = parse_common_header(&data);
        assert!(matches!(result, Err(C37Error::InvalidSyncByte(0xBB))));
    }

    #[test]
    fn test_parse_header_truncated() {
        let data = [0xAA, 0x02, 0, 0, 0];
        let result = parse_common_header(&data);
        assert!(matches!(result, Err(C37Error::IncompleteFrame { .. })));
    }

    #[test]
    fn test_validate_crc_valid() {
        let mut buf = Vec::new();
        let header = make_test_header(FrameType::Data);
        write_header(&mut buf, &header);
        finalize_frame(&mut buf).unwrap();

        let result = validate_crc(&buf);
        assert!(result.is_ok());
    }

    #[test]
    fn test_validate_crc_invalid() {
        let mut buf = Vec::new();
        let header = make_test_header(FrameType::Data);
        write_header(&mut buf, &header);
        finalize_frame(&mut buf).unwrap();

        let last_idx = buf.len() - 1;
        buf[last_idx] ^= 0xFF;

        let result = validate_crc(&buf);
        assert!(matches!(result, Err(C37Error::CrcMismatch { .. })));
    }

    #[test]
    fn test_validate_crc_truncated() {
        let data = [0xAA, 0x02, 0, 0, 0, 0];
        let result = validate_crc(&data);
        assert!(matches!(result, Err(C37Error::IncompleteFrame { .. })));
    }

    #[test]
    fn test_split_frame() {
        let mut buf = Vec::new();
        let header = make_test_header(FrameType::Data);
        write_header(&mut buf, &header);
        finalize_frame(&mut buf).unwrap();
        buf.extend_from_slice(b"more data");

        let (frame, rest) = split_frame(&buf).unwrap();
        assert_eq!(frame.len(), 16);
        assert_eq!(rest.len(), 9);
    }

    #[test]
    fn test_split_frame_truncated() {
        let data = [0xAA, 0x02, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let result = split_frame(&data);
        assert!(matches!(result, Err(C37Error::IncompleteFrame { .. })));
    }

    #[test]
    fn test_parse_sync_word() {
        let data = [0xAA, 0x32];
        let (frame_type, version) = parse_sync_word(&data).unwrap();
        assert_eq!(frame_type, FrameType::Cfg2);
        assert_eq!(version, PROTOCOL_VERSION);
    }

    #[test]
    fn test_compute_data_frame_size_all_float32() {
        let size = compute_data_frame_size(
            8,                 // 8 phasors
            DataType::Float32, // phasor_type
            DataType::Float32, // freq_type
            0,                 // no analogs
            DataType::Float32, // analog_type (unused with 0 count)
            0,                 // no digitals
        );
        // 14 + 2 + (8 * 8) + 4 + 4 + 0 + 0 + 2 = 14 + 2 + 64 + 4 + 4 + 2 = 90
        assert_eq!(size.unwrap(), 90);
    }

    #[test]
    fn test_compute_data_frame_size_all_int16() {
        let size = compute_data_frame_size(
            8,               // 8 phasors
            DataType::Int16, // phasor_type
            DataType::Int16, // freq_type
            0,               // no analogs
            DataType::Int16, // analog_type (unused with 0 count)
            0,               // no digitals
        );
        // 14 + 2 + (8 * 4) + 2 + 2 + 0 + 0 + 2 = 14 + 2 + 32 + 2 + 2 + 2 = 54
        assert_eq!(size.unwrap(), 54);
    }

    #[test]
    fn test_compute_data_frame_size_mixed_types() {
        // Different types for phasor, freq, analog
        let size = compute_data_frame_size(
            4,                 // 4 phasors
            DataType::Float32, // phasor_type (8 bytes each)
            DataType::Int16,   // freq_type (2 bytes each)
            2,                 // 2 analogs
            DataType::Float32, // analog_type (4 bytes each)
            1,                 // 1 digital word (2 bytes)
        );
        // 14 + 2 + (4 * 8) + 2 + 2 + (2 * 4) + (1 * 2) + 2
        // = 14 + 2 + 32 + 2 + 2 + 8 + 2 + 2 = 64
        assert_eq!(size.unwrap(), 64);
    }

    #[test]
    fn test_compute_data_frame_size_with_digitals() {
        let size = compute_data_frame_size(
            2, // 2 phasors
            DataType::Float32,
            DataType::Float32,
            0,
            DataType::Float32,
            3, // 3 digital words
        );
        // 14 + 2 + (2 * 8) + 4 + 4 + 0 + (3 * 2) + 2
        // = 14 + 2 + 16 + 4 + 4 + 0 + 6 + 2 = 48
        assert_eq!(size.unwrap(), 48);
    }
}
