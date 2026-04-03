use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use flate2::read::GzDecoder;

use crate::archive::ArchiveError;

pub struct ChannelReader {
    reader: BufReader<GzDecoder<File>>,
    channel_name: String,
    line_buffer: String,
    line_number: u64,
}

impl std::fmt::Debug for ChannelReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChannelReader")
            .field("channel_name", &self.channel_name)
            .field("line_number", &self.line_number)
            .finish()
    }
}

impl ChannelReader {
    pub fn open(path: &Path, channel_name: &str) -> Result<Self, ArchiveError> {
        let file = File::open(path).map_err(|source| ArchiveError::Io {
            channel: channel_name.to_string(),
            source,
        })?;
        let decoder = GzDecoder::new(file);
        let reader = BufReader::new(decoder);
        Ok(Self {
            reader,
            channel_name: channel_name.to_string(),
            line_buffer: String::with_capacity(64),
            line_number: 0,
        })
    }

    pub fn next_sample(&mut self) -> Result<Option<(u64, f32)>, ArchiveError> {
        loop {
            self.line_buffer.clear();
            match self.reader.read_line(&mut self.line_buffer) {
                Ok(0) => return Ok(None),
                Ok(_) => {
                    self.line_number += 1;
                    let line = self.line_buffer.trim();
                    if line.is_empty() {
                        continue;
                    }

                    return match line.split_once(',') {
                        Some((ts_str, val_str)) => {
                            let timestamp: u64 =
                                ts_str.trim().parse().map_err(|_| ArchiveError::Parse {
                                    channel: self.channel_name.clone(),
                                    line: self.line_number,
                                    detail: format!("invalid timestamp: '{}'", ts_str.trim()),
                                })?;
                            let value: f32 =
                                val_str.trim().parse().map_err(|_| ArchiveError::Parse {
                                    channel: self.channel_name.clone(),
                                    line: self.line_number,
                                    detail: format!("invalid value: '{}'", val_str.trim()),
                                })?;
                            Ok(Some((timestamp, value)))
                        }
                        None => Err(ArchiveError::Parse {
                            channel: self.channel_name.clone(),
                            line: self.line_number,
                            detail: format!("line missing comma separator: '{}'", line),
                        }),
                    };
                }
                Err(e) => {
                    return Err(ArchiveError::Io {
                        channel: self.channel_name.clone(),
                        source: e,
                    });
                }
            }
        }
    }

    pub fn channel_name(&self) -> &str {
        &self.channel_name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;

    #[test]
    fn test_channel_reader_basic() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test_L1MAG.gz");

        let mut gz_file = flate2::write::GzEncoder::new(
            std::fs::File::create(&file_path).unwrap(),
            flate2::Compression::default(),
        );
        writeln!(gz_file, "1000000000,120.5").unwrap();
        writeln!(gz_file, "1000000001,121.0").unwrap();
        writeln!(gz_file, "1000000002,121.5").unwrap();
        gz_file.finish().unwrap();

        let mut reader = ChannelReader::open(&file_path, "L1MAG").unwrap();

        let sample = reader.next_sample().unwrap();
        assert!(sample.is_some());
        let (ts, val) = sample.unwrap();
        assert_eq!(ts, 1_000_000_000);
        assert!((val - 120.5).abs() < 0.001);

        let sample = reader.next_sample().unwrap();
        assert!(sample.is_some());
        let (ts, val) = sample.unwrap();
        assert_eq!(ts, 1_000_000_001);
        assert!((val - 121.0).abs() < 0.001);

        let sample = reader.next_sample().unwrap();
        assert!(sample.is_some());
        let (ts, val) = sample.unwrap();
        assert_eq!(ts, 1_000_000_002);
        assert!((val - 121.5).abs() < 0.001);

        let sample = reader.next_sample().unwrap();
        assert!(sample.is_none());
    }

    #[test]
    fn test_channel_reader_empty_lines() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test_L1MAG.gz");

        let mut gz_file = flate2::write::GzEncoder::new(
            std::fs::File::create(&file_path).unwrap(),
            flate2::Compression::default(),
        );
        writeln!(gz_file, "1000000000,120.5").unwrap();
        writeln!(gz_file).unwrap();
        writeln!(gz_file, "1000000001,121.0").unwrap();
        gz_file.finish().unwrap();

        let mut reader = ChannelReader::open(&file_path, "L1MAG").unwrap();

        let sample = reader.next_sample().unwrap();
        assert!(sample.is_some());
        let (ts, _) = sample.unwrap();
        assert_eq!(ts, 1_000_000_000);

        let sample = reader.next_sample().unwrap();
        assert!(sample.is_some());
        let (ts, _) = sample.unwrap();
        assert_eq!(ts, 1_000_000_001);

        let sample = reader.next_sample().unwrap();
        assert!(sample.is_none());
    }
}
