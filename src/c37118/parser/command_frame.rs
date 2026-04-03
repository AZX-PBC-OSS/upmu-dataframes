//! Parser for IEEE C37.118.2 command frames (frame type 0x4).

use crate::c37118::command_frame::CommandCode;
use crate::c37118::error::C37Error;
use crate::c37118::parser::common::{CRC_SIZE, HEADER_SIZE, parse_common_header, validate_crc};
use crate::c37118::parser::safe_read::{MAX_EXTENDED_CMD_PAYLOAD, SafeReader};
use crate::c37118::types::protocol::FrameType;

const CMD_WORD_SIZE: usize = 2;
const MIN_COMMAND_FRAME_SIZE: u16 = (HEADER_SIZE + CMD_WORD_SIZE + CRC_SIZE) as u16;

/// Decoded contents of a command frame.
#[derive(Debug, Clone)]
pub struct ParsedCommandFrame {
    pub command_code: u16,
    pub command: Option<CommandCode>,
    pub extended_payload: Option<Vec<u8>>,
    pub idcode: u16,
    pub soc: u32,
    pub fracsec: u32,
}

/// Validates CRC and decodes a command frame from raw bytes.
pub fn parse_command_frame(data: &[u8]) -> Result<ParsedCommandFrame, C37Error> {
    validate_crc(data)?;

    let (header, payload) = parse_common_header(data)?;

    if header.frame_type != FrameType::Command {
        return Err(C37Error::InvalidFrameType {
            expected: "Command",
            actual: format!("{:?}", header.frame_type),
        });
    }

    if header.framesize < MIN_COMMAND_FRAME_SIZE {
        return Err(C37Error::InvalidFrameSize(header.framesize));
    }

    let mut r = SafeReader::new(payload);
    let command_code = r.read_u16_be()?;

    // Remaining bytes after the command word are the extended payload
    let ext_len = r.remaining();

    let extended_payload = if ext_len > 0 && command_code == CommandCode::ExtendedFrame as u16 {
        if ext_len > MAX_EXTENDED_CMD_PAYLOAD {
            return Err(C37Error::InvalidFrameSize(header.framesize));
        }
        let bytes = r.read_bytes(ext_len)?;
        Some(bytes.to_vec())
    } else {
        None
    };

    let command = CommandCode::from_u16(command_code);

    Ok(ParsedCommandFrame {
        command_code,
        command,
        extended_payload,
        idcode: header.idcode,
        soc: header.soc,
        fracsec: header.fracsec.to_u32(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::c37118::command_frame::{CommandFrame, write_command_frame};
    use crate::c37118::common::{CommonHeader, finalize_frame, write_header};
    use crate::c37118::types::time::{FracSec, TimeQuality};

    fn make_fracsec() -> FracSec {
        FracSec::new(TimeQuality::new(0), 0)
    }

    fn write_cmd(code: CommandCode, payload: Option<Vec<u8>>) -> Vec<u8> {
        write_command_frame(
            &CommandFrame {
                command: code,
                extended_payload: payload,
            },
            1,
            1_000_000_000,
            make_fracsec(),
        )
        .unwrap()
    }

    #[test]
    fn test_roundtrip_turn_off_data() {
        let buf = write_cmd(CommandCode::TurnOffData, None);
        let parsed = parse_command_frame(&buf).unwrap();
        assert_eq!(parsed.command_code, CommandCode::TurnOffData as u16);
        assert!(matches!(parsed.command, Some(CommandCode::TurnOffData)));
        assert!(parsed.extended_payload.is_none());
        assert_eq!(parsed.idcode, 1);
        assert_eq!(parsed.soc, 1_000_000_000);
    }

    #[test]
    fn test_roundtrip_turn_on_data() {
        let buf = write_cmd(CommandCode::TurnOnData, None);
        let parsed = parse_command_frame(&buf).unwrap();
        assert_eq!(parsed.command_code, CommandCode::TurnOnData as u16);
        assert!(matches!(parsed.command, Some(CommandCode::TurnOnData)));
        assert!(parsed.extended_payload.is_none());
    }

    #[test]
    fn test_roundtrip_send_header() {
        let buf = write_cmd(CommandCode::SendHeader, None);
        let parsed = parse_command_frame(&buf).unwrap();
        assert_eq!(parsed.command_code, CommandCode::SendHeader as u16);
        assert!(matches!(parsed.command, Some(CommandCode::SendHeader)));
    }

    #[test]
    fn test_roundtrip_send_cfg1() {
        let buf = write_cmd(CommandCode::SendCfg1, None);
        let parsed = parse_command_frame(&buf).unwrap();
        assert_eq!(parsed.command_code, CommandCode::SendCfg1 as u16);
        assert!(matches!(parsed.command, Some(CommandCode::SendCfg1)));
    }

    #[test]
    fn test_roundtrip_send_cfg2() {
        let buf = write_cmd(CommandCode::SendCfg2, None);
        let parsed = parse_command_frame(&buf).unwrap();
        assert_eq!(parsed.command_code, CommandCode::SendCfg2 as u16);
        assert!(matches!(parsed.command, Some(CommandCode::SendCfg2)));
    }

    #[test]
    fn test_roundtrip_send_cfg3() {
        let buf = write_cmd(CommandCode::SendCfg3, None);
        let parsed = parse_command_frame(&buf).unwrap();
        assert_eq!(parsed.command_code, CommandCode::SendCfg3 as u16);
        assert!(matches!(parsed.command, Some(CommandCode::SendCfg3)));
    }

    #[test]
    fn test_roundtrip_extended_frame_with_payload() {
        let payload = vec![0xDE, 0xAD, 0xBE, 0xEF, 0x00, 0x11];
        let buf = write_cmd(CommandCode::ExtendedFrame, Some(payload.clone()));
        let parsed = parse_command_frame(&buf).unwrap();
        assert_eq!(parsed.command_code, CommandCode::ExtendedFrame as u16);
        assert!(matches!(parsed.command, Some(CommandCode::ExtendedFrame)));
        assert_eq!(parsed.extended_payload.as_deref(), Some(payload.as_slice()));
    }

    #[test]
    fn test_roundtrip_extended_frame_empty_payload() {
        // ExtendedFrame with an empty payload: ext_len == 0, so extended_payload is None
        // write_command_frame requires Some payload for ExtendedFrame, use a non-empty one
        let payload = vec![0x00];
        let buf = write_cmd(CommandCode::ExtendedFrame, Some(payload.clone()));
        let parsed = parse_command_frame(&buf).unwrap();
        assert_eq!(parsed.extended_payload.as_deref(), Some(payload.as_slice()));
    }

    #[test]
    fn test_fracsec_preserved() {
        let fracsec = FracSec::new(TimeQuality::new(0x80), 0x123456);
        let buf = write_command_frame(
            &CommandFrame {
                command: CommandCode::TurnOnData,
                extended_payload: None,
            },
            1,
            999,
            fracsec,
        )
        .unwrap();
        let parsed = parse_command_frame(&buf).unwrap();
        assert_eq!(parsed.soc, 999);
        assert_eq!(parsed.fracsec, fracsec.to_u32());
    }

    #[test]
    fn test_wrong_frame_type_returns_error() {
        // Build a Data frame (not Command)
        let common = CommonHeader::new(FrameType::Data, 1, 0, make_fracsec()).unwrap();
        let mut buf = Vec::new();
        write_header(&mut buf, &common);
        finalize_frame(&mut buf).unwrap();

        let result = parse_command_frame(&buf);
        assert!(
            matches!(
                result,
                Err(C37Error::InvalidFrameType {
                    expected: "Command",
                    ..
                })
            ),
            "expected InvalidFrameType, got {:?}",
            result
        );
    }

    #[test]
    fn test_invalid_crc_returns_error() {
        let mut buf = write_cmd(CommandCode::TurnOnData, None);
        let last = buf.len() - 1;
        buf[last] ^= 0xFF;

        let result = parse_command_frame(&buf);
        assert!(
            matches!(result, Err(C37Error::CrcMismatch { .. })),
            "expected CrcMismatch, got {:?}",
            result
        );
    }

    #[test]
    fn test_unknown_command_code_has_none_command() {
        // Manually craft a command frame with an unrecognized command code (0x00FF)
        let common = CommonHeader::new(FrameType::Command, 1, 0, make_fracsec()).unwrap();
        let mut buf = Vec::new();
        write_header(&mut buf, &common);
        // Write unknown command code
        buf.push(0x00);
        buf.push(0xFF);
        finalize_frame(&mut buf).unwrap();

        let parsed = parse_command_frame(&buf).unwrap();
        assert_eq!(parsed.command_code, 0x00FF);
        assert!(parsed.command.is_none());
        assert!(parsed.extended_payload.is_none());
    }

    #[test]
    fn test_max_extended_cmd_payload_constant() {
        // MAX_EXTENDED_CMD_PAYLOAD = u16::MAX - HEADER_SIZE - CMD_WORD_SIZE - CRC_SIZE
        use crate::c37118::parser::common::{CRC_SIZE, HEADER_SIZE};
        assert_eq!(
            MAX_EXTENDED_CMD_PAYLOAD,
            u16::MAX as usize - HEADER_SIZE - CMD_WORD_SIZE - CRC_SIZE,
        );
    }
}
