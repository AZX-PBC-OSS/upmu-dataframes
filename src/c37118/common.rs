use crate::c37118::error::C37Error;
use crate::c37118::types::protocol::{FrameType, PROTOCOL_VERSION, SyncWord};
use crate::c37118::types::time::FracSec;
use byteorder::{BigEndian, WriteBytesExt};

pub const C37_CRC: crc::Crc<u16> = crc::Crc::<u16>::new(&crc::CRC_16_IBM_3740);

/// CRC-16/IBM-3740 (poly=0x1021, init=0xFFFF) as required by IEEE C37.118.2.
pub fn compute_crc(data: &[u8]) -> u16 {
    let mut digest = C37_CRC.digest();
    digest.update(data);
    digest.finalize()
}

/// The 14-byte common header present at the start of every IEEE C37.118.2 frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommonHeader {
    pub frame_type: FrameType,
    pub framesize: u16,
    pub idcode: u16,
    pub soc: u32,
    pub fracsec: FracSec,
}

impl CommonHeader {
    pub fn new(
        frame_type: FrameType,
        idcode: u16,
        soc: u32,
        fracsec: FracSec,
    ) -> Result<Self, C37Error> {
        if idcode == 0 || idcode == 65535 {
            return Err(C37Error::InvalidIdCode(idcode));
        }
        Ok(Self {
            frame_type,
            framesize: 0,
            idcode,
            soc,
            fracsec,
        })
    }

    pub fn sync_word(&self) -> u16 {
        SyncWord::new(self.frame_type, PROTOCOL_VERSION).to_u16()
    }
}

/// Serialize the 14-byte common header to the buffer. FRAMESIZE is initially 0
/// and must be patched by [`finalize_frame`] after the payload is written.
pub fn write_header(buf: &mut Vec<u8>, header: &CommonHeader) {
    let sync = header.sync_word();
    buf.write_u16::<BigEndian>(sync)
        .expect("writing to Vec<u8> cannot fail");
    buf.write_u16::<BigEndian>(header.framesize)
        .expect("writing to Vec<u8> cannot fail");
    buf.write_u16::<BigEndian>(header.idcode)
        .expect("writing to Vec<u8> cannot fail");
    buf.write_u32::<BigEndian>(header.soc)
        .expect("writing to Vec<u8> cannot fail");
    buf.write_u32::<BigEndian>(header.fracsec.to_u32())
        .expect("writing to Vec<u8> cannot fail");
}

/// Patch the FRAMESIZE field (bytes 2-3) and append the CRC-16 checksum.
/// Must be called after the complete frame payload has been written to `buf`.
pub fn finalize_frame(buf: &mut Vec<u8>) -> Result<(), C37Error> {
    let framesize: u16 = (buf.len() + 2)
        .try_into()
        .map_err(|_| C37Error::FrameTooLarge(buf.len()))?;
    buf[2..4].copy_from_slice(&framesize.to_be_bytes());
    let crc = compute_crc(buf);
    buf.write_u16::<BigEndian>(crc)
        .expect("writing to Vec<u8> cannot fail");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::c37118::types::time::TimeQuality;

    #[test]
    fn test_crc_canonical_vector() {
        let data = b"123456789";
        let crc = compute_crc(data);
        assert_eq!(crc, 0x29B1, "CRC-16/IBM-3740 canonical test vector");
    }

    #[test]
    fn test_header_serializes_14_bytes() {
        let mut buf = Vec::new();
        let header = CommonHeader::new(
            FrameType::Data,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        )
        .unwrap();
        write_header(&mut buf, &header);
        assert_eq!(buf.len(), 14, "Header must be exactly 14 bytes");
    }

    #[test]
    fn test_header_big_endian_layout() {
        let mut buf = Vec::new();
        let header = CommonHeader {
            frame_type: FrameType::Data,
            framesize: 0,
            idcode: 0x1234,
            soc: 0x56789ABC,
            fracsec: FracSec::new(TimeQuality::new(0xAB), 0xCDEF12),
        };
        write_header(&mut buf, &header);
        assert_eq!(&buf[0..2], &[0xAA, 0x02]);
        assert_eq!(&buf[2..4], &[0x00, 0x00]);
        assert_eq!(&buf[4..6], &[0x12, 0x34]);
        assert_eq!(&buf[6..10], &[0x56, 0x78, 0x9A, 0xBC]);
        assert_eq!(&buf[10..14], &[0xAB, 0xCD, 0xEF, 0x12]);
    }

    #[test]
    fn test_finalize_frame_patches_framesize() {
        let mut buf = Vec::new();
        let header =
            CommonHeader::new(FrameType::Data, 1, 0, FracSec::new(TimeQuality::new(0), 0)).unwrap();
        write_header(&mut buf, &header);
        finalize_frame(&mut buf).unwrap();
        let final_size = buf.len();
        let reported_size = u16::from_be_bytes([buf[2], buf[3]]);
        assert_eq!(
            reported_size as usize, final_size,
            "FRAMESIZE must match final size"
        );
    }

    #[test]
    fn test_finalize_frame_appends_chk() {
        let mut buf = Vec::new();
        let header =
            CommonHeader::new(FrameType::Data, 1, 0, FracSec::new(TimeQuality::new(0), 0)).unwrap();
        write_header(&mut buf, &header);
        finalize_frame(&mut buf).unwrap();
        assert!(buf.len() >= 16, "Finalized frame must have CHK bytes");
        let last_idx = buf.len() - 1;
        let chk = u16::from_be_bytes([buf[last_idx - 1], buf[last_idx]]);
        assert_ne!(chk, 0, "CHK should not be zero for non-empty data");
    }

    #[test]
    fn test_roundtrip_crc_residue() {
        let mut buf = Vec::new();
        let header =
            CommonHeader::new(FrameType::Data, 1, 0, FracSec::new(TimeQuality::new(0), 0)).unwrap();
        write_header(&mut buf, &header);
        finalize_frame(&mut buf).unwrap();
        let computed = compute_crc(&buf);
        assert_eq!(computed, 0x0000, "CRC residue must be zero for valid frame");
    }

    #[test]
    fn test_roundtrip_with_payload() {
        let mut buf = Vec::new();
        let header = CommonHeader::new(
            FrameType::Cfg2,
            42,
            1000000000,
            FracSec::new(TimeQuality::new(0x80), 0x123456),
        )
        .unwrap();
        write_header(&mut buf, &header);
        buf.extend_from_slice(b"some payload data here");
        finalize_frame(&mut buf).unwrap();
        let computed = compute_crc(&buf);
        assert_eq!(computed, 0x0000, "CRC residue must be zero with payload");
    }

    #[test]
    fn test_empty_payload_frame() {
        let mut buf = Vec::new();
        let header =
            CommonHeader::new(FrameType::Data, 1, 0, FracSec::new(TimeQuality::new(0), 0)).unwrap();
        write_header(&mut buf, &header);
        assert_eq!(buf.len(), 14);
        finalize_frame(&mut buf).unwrap();
        assert_eq!(buf.len(), 16);
    }

    #[test]
    fn test_idcode_boundary_values() {
        for idcode in [1, 65534] {
            let mut buf = Vec::new();
            let header = CommonHeader::new(
                FrameType::Data,
                idcode,
                0,
                FracSec::new(TimeQuality::new(0), 0),
            )
            .unwrap();
            write_header(&mut buf, &header);
            finalize_frame(&mut buf).unwrap();
            let computed = compute_crc(&buf);
            assert_eq!(
                computed, 0x0000,
                "CRC residue must be zero for idcode {}",
                idcode
            );
        }
    }

    #[test]
    fn test_invalid_idcode_reserved_values() {
        for idcode in [0, 65535] {
            let result = CommonHeader::new(
                FrameType::Data,
                idcode,
                0,
                FracSec::new(TimeQuality::new(0), 0),
            );
            assert!(result.is_err());
            assert!(matches!(result.unwrap_err(), C37Error::InvalidIdCode(v) if v == idcode));
        }
    }

    #[test]
    fn test_oversized_frame_error() {
        let mut buf = vec![0u8; 65534];
        let result = finalize_frame(&mut buf);
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), C37Error::FrameTooLarge(_)));
    }

    #[test]
    fn test_max_valid_frame_size() {
        let mut buf = vec![0u8; 65533];
        let result = finalize_frame(&mut buf);
        assert!(result.is_ok());
        assert_eq!(buf.len(), 65535);
    }
}
