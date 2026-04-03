pub mod channel_reader;
pub mod mux;
pub mod pipeline;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ArchiveError {
    #[error("IO error on channel {channel}: {source}")]
    Io {
        channel: String,
        #[source]
        source: std::io::Error,
    },
    #[error("parse error at line {line} in {channel}: {detail}")]
    Parse {
        channel: String,
        line: u64,
        detail: String,
    },
    #[error("timestamp mismatch at sample {sample}: {channel} has {actual}, expected {expected}")]
    TimestampMismatch {
        sample: u64,
        channel: String,
        expected: u64,
        actual: u64,
    },
    #[error("missing channel file: {0}")]
    MissingChannel(String),
    #[error("no samples in time range")]
    EmptyTimeRange,
}
