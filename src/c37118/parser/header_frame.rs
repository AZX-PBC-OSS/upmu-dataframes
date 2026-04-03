//! Parser for IEEE C37.118.2 header frames (frame type 0x1).

use crate::c37118::error::C37Error;
use crate::c37118::parser::common::{parse_common_header, validate_crc};
use crate::c37118::types::protocol::FrameType;

/// Decoded contents of a header frame.
#[derive(Debug, Clone)]
pub struct ParsedHeaderFrame {
    pub text: String,
    pub idcode: u16,
    pub soc: u32,
    pub fracsec: u32,
}

/// Validates CRC and decodes a header frame from raw bytes.
pub fn parse_header_frame(data: &[u8]) -> Result<ParsedHeaderFrame, C37Error> {
    validate_crc(data)?;

    let (header, payload) = parse_common_header(data)?;

    if header.frame_type != FrameType::Header {
        return Err(C37Error::InvalidFrameType {
            expected: "Header",
            actual: format!("{:?}", header.frame_type),
        });
    }

    // payload is already the frame body between header and CRC
    // Trim trailing null bytes then lossily decode
    let trimmed = match payload.iter().rposition(|&b| b != 0) {
        Some(last) => &payload[..=last],
        None => &[],
    };
    let text = String::from_utf8_lossy(trimmed).into_owned();

    Ok(ParsedHeaderFrame {
        text,
        idcode: header.idcode,
        soc: header.soc,
        fracsec: header.fracsec.to_u32(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::c37118::header_frame::{HeaderFrame, write_header_frame};
    use crate::c37118::types::time::{FracSec, TimeQuality};

    fn make_fracsec() -> FracSec {
        FracSec::new(TimeQuality::new(0), 0)
    }

    #[test]
    fn test_roundtrip_text() {
        let hdr = HeaderFrame {
            text: "PMU Station Alpha".to_string(),
        };
        let buf = write_header_frame(&hdr, 1, 1_000_000_000, make_fracsec()).unwrap();
        let parsed = parse_header_frame(&buf).unwrap();
        assert_eq!(parsed.text, "PMU Station Alpha");
        assert_eq!(parsed.idcode, 1);
        assert_eq!(parsed.soc, 1_000_000_000);
    }

    #[test]
    fn test_roundtrip_empty_text() {
        let hdr = HeaderFrame {
            text: String::new(),
        };
        let buf = write_header_frame(&hdr, 42, 0, make_fracsec()).unwrap();
        let parsed = parse_header_frame(&buf).unwrap();
        assert_eq!(parsed.text, "");
        assert_eq!(parsed.idcode, 42);
    }

    #[test]
    fn test_wrong_frame_type_returns_error() {
        use crate::c37118::common::{CommonHeader, finalize_frame, write_header};

        // Build a Data frame (not Header)
        let common = CommonHeader::new(FrameType::Data, 1, 0, make_fracsec()).unwrap();
        let mut buf = Vec::new();
        write_header(&mut buf, &common);
        finalize_frame(&mut buf).unwrap();

        let result = parse_header_frame(&buf);
        assert!(
            matches!(
                result,
                Err(C37Error::InvalidFrameType {
                    expected: "Header",
                    ..
                })
            ),
            "expected InvalidFrameType, got {:?}",
            result
        );
    }

    #[test]
    fn test_invalid_crc_returns_error() {
        let hdr = HeaderFrame {
            text: "test".to_string(),
        };
        let mut buf = write_header_frame(&hdr, 1, 0, make_fracsec()).unwrap();

        // Corrupt the last CRC byte
        let last = buf.len() - 1;
        buf[last] ^= 0xFF;

        let result = parse_header_frame(&buf);
        assert!(
            matches!(result, Err(C37Error::CrcMismatch { .. })),
            "expected CrcMismatch, got {:?}",
            result
        );
    }
}
