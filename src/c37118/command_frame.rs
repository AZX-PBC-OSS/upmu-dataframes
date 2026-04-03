//! Encoder for IEEE C37.118.2 command frames (frame type 0x4).

#[cfg(test)]
use crate::c37118::common::compute_crc;
use crate::c37118::common::{CommonHeader, finalize_frame, write_header};
use crate::c37118::error::C37Error;
use crate::c37118::types::protocol::FrameType;
use crate::c37118::types::time::FracSec;
use byteorder::{BigEndian, WriteBytesExt};

/// Standard command codes defined by IEEE C37.118.2 Table 14.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum CommandCode {
    TurnOffData = 0x0001,
    TurnOnData = 0x0002,
    SendHeader = 0x0003,
    SendCfg1 = 0x0004,
    SendCfg2 = 0x0005,
    SendCfg3 = 0x0006,
    ExtendedFrame = 0x0008,
}

impl CommandCode {
    pub fn from_u16(val: u16) -> Option<Self> {
        match val {
            0x0001 => Some(Self::TurnOffData),
            0x0002 => Some(Self::TurnOnData),
            0x0003 => Some(Self::SendHeader),
            0x0004 => Some(Self::SendCfg1),
            0x0005 => Some(Self::SendCfg2),
            0x0006 => Some(Self::SendCfg3),
            0x0008 => Some(Self::ExtendedFrame),
            _ => None,
        }
    }
}

/// Command frame payload, optionally carrying an extended data block.
pub struct CommandFrame {
    pub command: CommandCode,
    pub extended_payload: Option<Vec<u8>>,
}

/// Encodes a command frame to bytes, including sync word, FRAMESIZE, and CRC.
///
/// `extended_payload` must be `Some` for `ExtendedFrame` and `None` for all other codes.
pub fn write_command_frame(
    cmd: &CommandFrame,
    stream_idcode: u16,
    soc: u32,
    fracsec: FracSec,
) -> Result<Vec<u8>, C37Error> {
    match cmd.command {
        CommandCode::ExtendedFrame if cmd.extended_payload.is_none() => {
            return Err(C37Error::ParseError {
                offset: 0,
                message: "ExtendedFrame command requires extended_payload to be Some".to_string(),
            });
        }
        CommandCode::ExtendedFrame => {}
        _ if cmd.extended_payload.is_some() => {
            return Err(C37Error::ParseError {
                offset: 0,
                message: "extended_payload must be None for non-ExtendedFrame commands".to_string(),
            });
        }
        _ => {}
    }

    let header = CommonHeader::new(FrameType::Command, stream_idcode, soc, fracsec)?;
    let mut buf = Vec::new();
    write_header(&mut buf, &header);
    buf.write_u16::<BigEndian>(cmd.command as u16)
        .expect("writing to Vec<u8> cannot fail");
    if let Some(payload) = &cmd.extended_payload {
        buf.extend_from_slice(payload);
    }
    finalize_frame(&mut buf)?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::c37118::types::time::TimeQuality;

    fn make_fracsec() -> FracSec {
        FracSec::new(TimeQuality::new(0), 0)
    }

    fn crc_residue_is_zero(buf: &[u8]) -> bool {
        compute_crc(buf) == 0x0000
    }

    #[test]
    fn test_sync_word_is_command_frame() {
        let frame = write_command_frame(
            &CommandFrame {
                command: CommandCode::TurnOnData,
                extended_payload: None,
            },
            1,
            0,
            make_fracsec(),
        )
        .unwrap();
        assert_eq!(&frame[0..2], &[0xAA, 0x42]);
    }

    #[test]
    fn test_basic_command_frame_size() {
        for code in [
            CommandCode::TurnOffData,
            CommandCode::TurnOnData,
            CommandCode::SendHeader,
            CommandCode::SendCfg1,
            CommandCode::SendCfg2,
            CommandCode::SendCfg3,
        ] {
            let frame = write_command_frame(
                &CommandFrame {
                    command: code,
                    extended_payload: None,
                },
                1,
                0,
                make_fracsec(),
            )
            .unwrap();
            assert_eq!(
                frame.len(),
                18,
                "basic command frame must be 18 bytes for {code:?}"
            );
        }
    }

    #[test]
    fn test_roundtrip_crc_residue_all_standard_codes() {
        for code in [
            CommandCode::TurnOffData,
            CommandCode::TurnOnData,
            CommandCode::SendHeader,
            CommandCode::SendCfg1,
            CommandCode::SendCfg2,
            CommandCode::SendCfg3,
        ] {
            let frame = write_command_frame(
                &CommandFrame {
                    command: code,
                    extended_payload: None,
                },
                1,
                0,
                make_fracsec(),
            )
            .unwrap();
            assert!(
                crc_residue_is_zero(&frame),
                "CRC residue must be zero for {code:?}"
            );
        }
    }

    #[test]
    fn test_extended_frame_with_payload() {
        let payload = vec![0x01, 0x02, 0x03, 0x04];
        let frame = write_command_frame(
            &CommandFrame {
                command: CommandCode::ExtendedFrame,
                extended_payload: Some(payload.clone()),
            },
            1,
            0,
            make_fracsec(),
        )
        .unwrap();
        assert_eq!(frame.len(), 18 + payload.len());
        assert!(crc_residue_is_zero(&frame));
    }

    #[test]
    fn test_extended_frame_without_payload_returns_error() {
        let result = write_command_frame(
            &CommandFrame {
                command: CommandCode::ExtendedFrame,
                extended_payload: None,
            },
            1,
            0,
            make_fracsec(),
        );
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            C37Error::ParseError { offset: 0, .. }
        ));
    }

    #[test]
    fn test_non_extended_with_payload_returns_error() {
        let result = write_command_frame(
            &CommandFrame {
                command: CommandCode::TurnOnData,
                extended_payload: Some(vec![0xDE, 0xAD]),
            },
            1,
            0,
            make_fracsec(),
        );
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            C37Error::ParseError { offset: 0, .. }
        ));
    }

    #[test]
    fn test_framesize_field_matches_actual_length() {
        let frame = write_command_frame(
            &CommandFrame {
                command: CommandCode::SendCfg2,
                extended_payload: None,
            },
            42,
            1_000_000,
            make_fracsec(),
        )
        .unwrap();
        let reported = u16::from_be_bytes([frame[2], frame[3]]) as usize;
        assert_eq!(reported, frame.len());
    }

    #[test]
    fn test_extended_frame_size_includes_payload() {
        let payload = vec![0xAB; 10];
        let frame = write_command_frame(
            &CommandFrame {
                command: CommandCode::ExtendedFrame,
                extended_payload: Some(payload),
            },
            1,
            0,
            make_fracsec(),
        )
        .unwrap();
        assert_eq!(frame.len(), 28);
    }

    #[test]
    fn test_command_code_in_frame_payload() {
        let frame = write_command_frame(
            &CommandFrame {
                command: CommandCode::TurnOffData,
                extended_payload: None,
            },
            1,
            0,
            make_fracsec(),
        )
        .unwrap();
        // bytes 14-15 are the command word (after 14-byte header)
        let code_bytes = u16::from_be_bytes([frame[14], frame[15]]);
        assert_eq!(code_bytes, CommandCode::TurnOffData as u16);
    }

    #[test]
    fn test_invalid_idcode_propagates() {
        let result = write_command_frame(
            &CommandFrame {
                command: CommandCode::TurnOnData,
                extended_payload: None,
            },
            0,
            0,
            make_fracsec(),
        );
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), C37Error::InvalidIdCode(0)));
    }
}
