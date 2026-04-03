use std::io;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum C37Error {
    #[error("CRC mismatch: expected {expected:04x}, computed residue {actual:04x}")]
    CrcMismatch { expected: u16, actual: u16 },

    #[error("invalid sync byte: {0:02x}")]
    InvalidSyncByte(u8),

    #[error("IO error: {0}")]
    Io(#[from] io::Error),

    #[error("incomplete frame: expected {expected} bytes, got {actual}")]
    IncompleteFrame { expected: usize, actual: usize },

    #[error("unknown frame type: {0:02x}")]
    UnknownFrameType(u8),

    #[error("invalid frame type: expected {expected}, got {actual}")]
    InvalidFrameType {
        expected: &'static str,
        actual: String,
    },

    #[error("invalid frame size: {0}")]
    InvalidFrameSize(u16),

    #[error("parse error at byte {offset}: {message}")]
    ParseError { offset: usize, message: String },

    #[error("channel count mismatch in {field}: config={config}, data={data}")]
    ChannelCountMismatch {
        field: &'static str,
        config: usize,
        data: usize,
    },

    #[error("invalid ID code: {0} (0 and 65535 are reserved)")]
    InvalidIdCode(u16),

    #[error("timestamp out of range: {0}")]
    TimestampOutOfRange(u64),

    #[error("frame too large: {0} bytes (max 65535)")]
    FrameTooLarge(usize),

    #[error("missing required field: {0}")]
    MissingField(&'static str),

    #[error("phasor format mismatch: expected {expected} phasors, got {actual}")]
    PhasorFormatMismatch {
        expected: &'static str,
        actual: &'static str,
    },

    #[error("invalid command code: {0:#06x}")]
    InvalidCommandCode(u16),

    #[error("invalid field count in {frame_type}: expected at least {expected_min}, got {actual}")]
    InvalidFieldCount {
        frame_type: &'static str,
        expected_min: u16,
        actual: u16,
    },

    #[error("header frame text contains non-ASCII bytes")]
    NonAsciiHeaderText,
}
