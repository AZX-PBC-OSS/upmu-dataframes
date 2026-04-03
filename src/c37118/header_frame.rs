//! Encoder for IEEE C37.118.2 header frames (frame type 0x1).

#[cfg(test)]
use crate::c37118::common::compute_crc;
use crate::c37118::common::{CommonHeader, finalize_frame, write_header};
use crate::c37118::error::C37Error;
use crate::c37118::types::protocol::FrameType;
use crate::c37118::types::time::FracSec;

/// ASCII text payload carried in a header frame.
pub struct HeaderFrame {
    pub text: String,
}

/// Encodes a header frame to bytes, including sync word, FRAMESIZE, and CRC.
///
/// Returns `C37Error::NonAsciiHeaderText` if `hdr.text` contains non-ASCII characters.
pub fn write_header_frame(
    hdr: &HeaderFrame,
    stream_idcode: u16,
    soc: u32,
    fracsec: FracSec,
) -> Result<Vec<u8>, C37Error> {
    if !hdr.text.is_ascii() {
        return Err(C37Error::NonAsciiHeaderText);
    }

    let header = CommonHeader::new(FrameType::Header, stream_idcode, soc, fracsec)?;
    let mut buf = Vec::new();
    write_header(&mut buf, &header);
    buf.extend_from_slice(hdr.text.as_bytes());
    finalize_frame(&mut buf)?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::c37118::types::time::TimeQuality;

    fn fracsec() -> FracSec {
        FracSec::new(TimeQuality::new(0), 0)
    }

    #[test]
    fn test_roundtrip_crc_residue_is_zero() {
        let hdr = HeaderFrame {
            text: "Hello PMU".to_string(),
        };
        let buf = write_header_frame(&hdr, 1, 1_000_000_000, fracsec()).unwrap();
        assert_eq!(
            compute_crc(&buf),
            0x0000,
            "CRC residue must be zero for valid frame"
        );
    }

    #[test]
    fn test_sync_word_is_header_frame_type() {
        let hdr = HeaderFrame {
            text: "test".to_string(),
        };
        let buf = write_header_frame(&hdr, 1, 0, fracsec()).unwrap();
        // FrameType::Header = 1, version = 2 → 0xAA, (1<<4)|2 = 0x12
        assert_eq!(&buf[0..2], &[0xAA, 0x12], "sync word must be [0xAA, 0x12]");
    }

    #[test]
    fn test_empty_text_produces_minimum_frame() {
        let hdr = HeaderFrame {
            text: String::new(),
        };
        let buf = write_header_frame(&hdr, 1, 0, fracsec()).unwrap();
        // 14-byte header + 0 payload bytes + 2 CRC bytes = 16
        assert_eq!(buf.len(), 16, "empty-text frame must be exactly 16 bytes");
    }

    #[test]
    fn test_non_ascii_text_returns_error() {
        let hdr = HeaderFrame {
            text: "caf\u{00E9}".to_string(),
        };
        let result = write_header_frame(&hdr, 1, 0, fracsec());
        assert!(
            matches!(result, Err(C37Error::NonAsciiHeaderText)),
            "non-ASCII text must return NonAsciiHeaderText"
        );
    }

    #[test]
    fn test_frame_size_field_matches_buf_len() {
        let hdr = HeaderFrame {
            text: "PMU station header data".to_string(),
        };
        let buf = write_header_frame(&hdr, 42, 1_234_567_890, fracsec()).unwrap();
        let reported = u16::from_be_bytes([buf[2], buf[3]]) as usize;
        assert_eq!(reported, buf.len(), "FRAMESIZE field must equal buf.len()");
    }
}
