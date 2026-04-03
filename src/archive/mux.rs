use std::path::Path;

use crate::archive::ArchiveError;
use crate::archive::channel_reader::ChannelReader;

pub const CHANNEL_SUFFIXES: [&str; 12] = [
    "L1MAG", "L1ANG", "L2MAG", "L2ANG", "L3MAG", "L3ANG", "C1MAG", "C1ANG", "C2MAG", "C2ANG",
    "C3MAG", "C3ANG",
];

pub const KNOWN_LOCATIONS: [(&str, &str); 3] = [
    ("a6_bus1", "_LBNL_a6_bus1_"),
    ("bank_514", "_LBNL_bank_514_"),
    ("grizzly_bus1_2", "_LBNL_grizzly_bus1_2_"),
];

#[derive(Debug, Clone)]
pub struct ArchiveSample {
    pub timestamp_ns: u64,
    pub l1_mag: f32,
    pub l1_ang: f32,
    pub l2_mag: f32,
    pub l2_ang: f32,
    pub l3_mag: f32,
    pub l3_ang: f32,
    pub c1_mag: f32,
    pub c1_ang: f32,
    pub c2_mag: f32,
    pub c2_ang: f32,
    pub c3_mag: f32,
    pub c3_ang: f32,
}

pub struct ChannelMux {
    readers: Vec<ChannelReader>,
    samples_read: u64,
}

impl std::fmt::Debug for ChannelMux {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChannelMux")
            .field("readers", &self.readers.len())
            .field("samples_read", &self.samples_read)
            .finish()
    }
}

impl ChannelMux {
    pub fn open(dir: &Path, location_prefix: &str) -> Result<Self, ArchiveError> {
        let mut readers = Vec::with_capacity(12);
        let mut missing_files = Vec::new();

        for suffix in &CHANNEL_SUFFIXES {
            let filename = format!("{}{}.gz", location_prefix, suffix);
            let file_path = dir.join(&filename);

            if !file_path.exists() {
                missing_files.push(filename);
                continue;
            }

            match ChannelReader::open(&file_path, suffix) {
                Ok(reader) => readers.push(reader),
                Err(e) => return Err(e),
            }
        }

        if !missing_files.is_empty() {
            return Err(ArchiveError::MissingChannel(missing_files.join(", ")));
        }

        Ok(Self {
            readers,
            samples_read: 0,
        })
    }

    pub fn next_sample(&mut self) -> Result<Option<ArchiveSample>, ArchiveError> {
        let mut timestamp: Option<u64> = None;
        let mut values = [0.0f32; 12];

        for (i, reader) in self.readers.iter_mut().enumerate() {
            match reader.next_sample()? {
                Some((ts, val)) => {
                    if let Some(expected_ts) = timestamp {
                        if ts != expected_ts {
                            return Err(ArchiveError::TimestampMismatch {
                                sample: self.samples_read + 1,
                                channel: reader.channel_name().to_string(),
                                expected: expected_ts,
                                actual: ts,
                            });
                        }
                    } else {
                        timestamp = Some(ts);
                    }
                    values[i] = val;
                }
                None => return Ok(None),
            }
        }

        let ts = timestamp.ok_or(ArchiveError::EmptyTimeRange)?;

        self.samples_read += 1;

        Ok(Some(ArchiveSample {
            timestamp_ns: ts,
            l1_mag: values[0],
            l1_ang: values[1],
            l2_mag: values[2],
            l2_ang: values[3],
            l3_mag: values[4],
            l3_ang: values[5],
            c1_mag: values[6],
            c1_ang: values[7],
            c2_mag: values[8],
            c2_ang: values[9],
            c3_mag: values[10],
            c3_ang: values[11],
        }))
    }

    pub fn samples_read(&self) -> u64 {
        self.samples_read
    }

    pub fn skip_samples(&mut self, count: u64) -> Result<u64, ArchiveError> {
        let mut skipped = 0u64;

        for _ in 0..count {
            if self.next_sample()?.is_none() {
                break;
            }
            skipped += 1;
        }

        Ok(skipped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;

    fn create_test_gzip_file(dir: &Path, prefix: &str, suffix: &str, values: &[(u64, f32)]) {
        let filename = format!("{}{}.gz", prefix, suffix);
        let file_path = dir.join(&filename);

        let mut gz_file = flate2::write::GzEncoder::new(
            std::fs::File::create(&file_path).unwrap(),
            flate2::Compression::default(),
        );

        for (ts, val) in values {
            writeln!(gz_file, "{},{}", ts, val).unwrap();
        }

        gz_file.finish().unwrap();
    }

    #[test]
    fn test_channel_mux_basic() {
        let temp_dir = TempDir::new().unwrap();
        let prefix = "_LBNL_a6_bus1_";

        let base_ts = 1_000_000_000u64;

        for (i, suffix) in CHANNEL_SUFFIXES.iter().enumerate() {
            let values: Vec<(u64, f32)> = (0..5)
                .map(|j| {
                    (
                        base_ts + j as u64 * 8_333_333,
                        100.0 + (i as f32) + j as f32,
                    )
                })
                .collect();
            create_test_gzip_file(temp_dir.path(), prefix, suffix, &values);
        }

        let mut mux = ChannelMux::open(temp_dir.path(), prefix).unwrap();

        let sample = mux.next_sample().unwrap();
        assert!(sample.is_some());
        let s = sample.unwrap();
        assert_eq!(s.timestamp_ns, base_ts);
        assert!((s.l1_mag - 100.0).abs() < 0.001);
        assert!((s.c3_ang - 111.0).abs() < 0.001);

        let sample = mux.next_sample().unwrap();
        assert!(sample.is_some());
        let s = sample.unwrap();
        assert_eq!(s.timestamp_ns, base_ts + 8_333_333);

        let sample = mux.next_sample().unwrap();
        assert!(sample.is_some());
        let s = sample.unwrap();
        assert_eq!(s.timestamp_ns, base_ts + 2 * 8_333_333);

        let sample = mux.next_sample().unwrap();
        assert!(sample.is_some());
        let s = sample.unwrap();
        assert_eq!(s.timestamp_ns, base_ts + 3 * 8_333_333);

        let sample = mux.next_sample().unwrap();
        assert!(sample.is_some());
        let s = sample.unwrap();
        assert_eq!(s.timestamp_ns, base_ts + 4 * 8_333_333);

        let sample = mux.next_sample().unwrap();
        assert!(
            sample.is_none(),
            "should be None after all samples consumed"
        );
    }

    #[test]
    fn test_channel_mux_missing_file() {
        let temp_dir = TempDir::new().unwrap();
        let prefix = "_LBNL_a6_bus1_";

        for (i, suffix) in CHANNEL_SUFFIXES.iter().enumerate() {
            if i == 5 {
                continue;
            }
            let values = [(1_000_000_000u64, 100.0f32)];
            create_test_gzip_file(temp_dir.path(), prefix, suffix, &values);
        }

        let result = ChannelMux::open(temp_dir.path(), prefix);
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(matches!(err, ArchiveError::MissingChannel(_)));
    }

    #[test]
    fn test_channel_mux_timestamp_mismatch() {
        let temp_dir = TempDir::new().unwrap();
        let prefix = "_LBNL_a6_bus1_";

        let values_l1 = [(1_000_000_000u64, 100.0f32), (1_000_000_008u64, 101.0f32)];
        create_test_gzip_file(temp_dir.path(), prefix, "L1MAG", &values_l1);

        let values_l2 = [(1_000_000_000u64, 100.0f32), (1_000_000_010u64, 101.0f32)];
        create_test_gzip_file(temp_dir.path(), prefix, "L2MAG", &values_l2);

        for suffix in CHANNEL_SUFFIXES.iter() {
            if suffix == &"L1MAG" || suffix == &"L2MAG" {
                continue;
            }
            let values = [(1_000_000_000u64, 100.0f32), (1_000_000_008u64, 100.0f32)];
            create_test_gzip_file(temp_dir.path(), prefix, suffix, &values);
        }

        let mut mux = ChannelMux::open(temp_dir.path(), prefix).unwrap();

        let _ = mux.next_sample().unwrap();

        let result = mux.next_sample();
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            ArchiveError::TimestampMismatch { .. }
        ));
    }

    #[test]
    fn test_channel_mux_skip_samples() {
        let temp_dir = TempDir::new().unwrap();
        let prefix = "_LBNL_a6_bus1_";

        for suffix in &CHANNEL_SUFFIXES {
            let values: Vec<(u64, f32)> = (0..20)
                .map(|j| (1_000_000_000u64 + j as u64 * 8_333_333, 100.0))
                .collect();
            create_test_gzip_file(temp_dir.path(), prefix, suffix, &values);
        }

        let mut mux = ChannelMux::open(temp_dir.path(), prefix).unwrap();

        let skipped = mux.skip_samples(5).unwrap();
        assert_eq!(skipped, 5);
        assert_eq!(mux.samples_read(), 5);

        let sample = mux.next_sample().unwrap();
        assert!(sample.is_some());
        assert_eq!(
            sample.unwrap().timestamp_ns,
            1_000_000_000u64 + 5u64 * 8_333_333
        );
    }

    #[test]
    fn test_resolve_location() {
        let (name, prefix) = KNOWN_LOCATIONS
            .iter()
            .find(|(n, _)| *n == "a6_bus1")
            .unwrap();
        assert_eq!(*name, "a6_bus1");
        assert_eq!(*prefix, "_LBNL_a6_bus1_");

        let (name, prefix) = KNOWN_LOCATIONS
            .iter()
            .find(|(n, _)| *n == "bank_514")
            .unwrap();
        assert_eq!(*name, "bank_514");
        assert_eq!(*prefix, "_LBNL_bank_514_");
    }
}
