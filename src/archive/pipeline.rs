use crate::archive::ArchiveError;
use crate::archive::mux::ChannelMux;
use crate::c37118::config_frame::{ConfigFrame2, PmuConfigBuilder, write_config_frame};
use crate::c37118::data_frame::{DataFrame, PmuData, write_data_frame};
use crate::c37118::error::C37Error;
use crate::c37118::types::config::{NominalFreq, PhUnit};
use crate::c37118::types::format::{DataType, FormatFlags, PhasorNotation};
use crate::c37118::types::phasor::{PhasorData, PhasorPolar};
use crate::c37118::types::protocol::FrameType;
use crate::c37118::types::time::{FracSec, TimeQuality};
use crate::phasor_math::{derive_frequency_sample, derive_rocof_sample, positive_sequence};
use crate::{DATA_RATE, F_NOMINAL_60HZ, TIME_BASE};

pub struct ArchivePipeline {
    mux: ChannelMux,
    config: ArchiveConvertConfig,
    cfg2: ConfigFrame2,
    prev_l1_angle_unwrapped: f32,
    prev_freq_dev: f32,
    sample_index: u64,
    frames_in_current_file: u64,
}

#[derive(Debug, Clone)]
pub struct ArchiveConvertConfig {
    pub station_name: String,
    pub idcode: u16,
    pub polar: bool,
    pub data_type: DataType,
    pub data_rate: i16,
    pub f_nominal: f32,
}

impl ArchivePipeline {
    pub fn new(mux: ChannelMux, config: ArchiveConvertConfig) -> Self {
        let format_flags = FormatFlags::new(
            if config.polar {
                PhasorNotation::Polar
            } else {
                PhasorNotation::Rectangular
            },
            config.data_type,
            config.data_type,
            config.data_type,
        );

        let phasor_names = vec![
            "L1".to_string(),
            "L2".to_string(),
            "L3".to_string(),
            "V+".to_string(),
            "C1".to_string(),
            "C2".to_string(),
            "C3".to_string(),
            "I+".to_string(),
        ];

        let phunit_scale = match config.data_type {
            DataType::Float32 => 0,
            DataType::Int16 => 1000,
        };

        let phasor_units = vec![
            PhUnit::new(false, phunit_scale),
            PhUnit::new(false, phunit_scale),
            PhUnit::new(false, phunit_scale),
            PhUnit::new(false, phunit_scale),
            PhUnit::new(true, phunit_scale),
            PhUnit::new(true, phunit_scale),
            PhUnit::new(true, phunit_scale),
            PhUnit::new(true, phunit_scale),
        ];

        let pmu_cfg = PmuConfigBuilder::new()
            .stn(&config.station_name)
            .idcode(config.idcode)
            .format_flags(format_flags)
            .phasors(phasor_names, phasor_units)
            .digital_count(0)
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .expect("failed to build PMU config");

        let cfg2 = ConfigFrame2::new(TIME_BASE, vec![pmu_cfg], config.data_rate);

        Self {
            mux,
            config,
            cfg2,
            prev_l1_angle_unwrapped: 0.0,
            prev_freq_dev: 0.0,
            sample_index: 0,
            frames_in_current_file: 0,
        }
    }

    pub fn config_frame_bytes(&self) -> Result<Vec<u8>, C37Error> {
        write_config_frame(
            &self.cfg2,
            FrameType::Cfg2,
            self.config.idcode,
            0,
            FracSec::new(TimeQuality::new(0), 0),
        )
    }

    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>, ArchiveError> {
        let sample = match self.mux.next_sample()? {
            Some(s) => s,
            None => return Ok(None),
        };

        let l1_angle_rad = sample.l1_ang.to_radians();
        let l2_angle_rad = sample.l2_ang.to_radians();
        let l3_angle_rad = sample.l3_ang.to_radians();
        let c1_angle_rad = sample.c1_ang.to_radians();
        let c2_angle_rad = sample.c2_ang.to_radians();
        let c3_angle_rad = sample.c3_ang.to_radians();

        let va = PhasorPolar::new(sample.l1_mag, l1_angle_rad);
        let vb = PhasorPolar::new(sample.l2_mag, l2_angle_rad);
        let vc = PhasorPolar::new(sample.l3_mag, l3_angle_rad);
        let ia = PhasorPolar::new(sample.c1_mag, c1_angle_rad);
        let ib = PhasorPolar::new(sample.c2_mag, c2_angle_rad);
        let ic = PhasorPolar::new(sample.c3_mag, c3_angle_rad);

        let v_pos = positive_sequence(&va, &vb, &vc);
        let i_pos = positive_sequence(&ia, &ib, &ic);

        let (freq_dev, unwrapped_l1) = if self.sample_index == 0 {
            (0.0, l1_angle_rad)
        } else {
            derive_frequency_sample(
                l1_angle_rad,
                self.prev_l1_angle_unwrapped,
                self.config.data_rate as f32,
                self.config.f_nominal,
            )
        };

        let rocof = if self.sample_index == 0 {
            0.0
        } else {
            derive_rocof_sample(freq_dev, self.prev_freq_dev, self.config.data_rate as f32)
        };

        self.prev_l1_angle_unwrapped = unwrapped_l1;
        self.prev_freq_dev = freq_dev;
        self.sample_index += 1;
        self.frames_in_current_file += 1;

        let phasors: Vec<PhasorData> = vec![
            PhasorData::Polar(va),
            PhasorData::Polar(vb),
            PhasorData::Polar(vc),
            PhasorData::Polar(v_pos),
            PhasorData::Polar(ia),
            PhasorData::Polar(ib),
            PhasorData::Polar(ic),
            PhasorData::Polar(i_pos),
        ];

        let mut pmu_data = PmuData::new(
            crate::c37118::types::status::StatWord::default(),
            phasors,
            freq_dev,
            rocof,
            vec![],
            vec![],
        );

        if !self.config.polar {
            pmu_data = crate::convert_to_rectangular(pmu_data);
        }

        let timestamp_ns = sample.timestamp_ns;
        let (soc, fracsec) =
            crate::c37118::types::timestamp_to_soc_fracsec(timestamp_ns, TIME_BASE).map_err(
                |e| ArchiveError::Parse {
                    channel: "timestamp".to_string(),
                    line: self.sample_index,
                    detail: e.to_string(),
                },
            )?;

        let data_frame = DataFrame::new(vec![pmu_data]);
        let data_bytes =
            write_data_frame(&data_frame, &self.cfg2, self.config.idcode, soc, fracsec).map_err(
                |e| ArchiveError::Parse {
                    channel: "write".to_string(),
                    line: self.sample_index,
                    detail: e.to_string(),
                },
            )?;

        Ok(Some(data_bytes))
    }

    pub fn sample_index(&self) -> u64 {
        self.sample_index
    }

    pub fn frames_in_file(&self) -> u64 {
        self.frames_in_current_file
    }

    pub fn reset_for_new_file(&mut self) {
        self.frames_in_current_file = 0;
    }
}

impl Default for ArchiveConvertConfig {
    fn default() -> Self {
        Self {
            station_name: "LBNL-ARCHIVE".to_string(),
            idcode: 1,
            polar: true,
            data_type: DataType::Float32,
            data_rate: DATA_RATE,
            f_nominal: F_NOMINAL_60HZ,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::Path;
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

    fn create_test_mux(dir: &Path, prefix: &str) -> ChannelMux {
        let base_ts = 1_000_000_000u64;
        for (i, suffix) in crate::archive::mux::CHANNEL_SUFFIXES.iter().enumerate() {
            let values: Vec<(u64, f32)> = (0..10)
                .map(|j| {
                    (
                        base_ts + j as u64 * 8_333_333,
                        100.0 + (i as f32) + j as f32,
                    )
                })
                .collect();
            create_test_gzip_file(dir, prefix, suffix, &values);
        }
        ChannelMux::open(dir, prefix).unwrap()
    }

    #[test]
    fn test_pipeline_basic() {
        let temp_dir = TempDir::new().unwrap();
        let prefix = "_LBNL_test_";
        let mux = create_test_mux(temp_dir.path(), prefix);

        let config = ArchiveConvertConfig::default();
        let mut pipeline = ArchivePipeline::new(mux, config);

        let cfg_bytes = pipeline.config_frame_bytes().unwrap();
        assert!(cfg_bytes.len() > 10);
        assert_eq!(&cfg_bytes[0..2], &[0xAA, 0x32]);

        let frame = pipeline.next_frame().unwrap();
        assert!(frame.is_some());
        let data = frame.unwrap();
        assert!(data.len() > 10);
        assert_eq!(&data[0..2], &[0xAA, 0x02]);
    }

    #[test]
    fn test_pipeline_multiple_samples() {
        let temp_dir = TempDir::new().unwrap();
        let prefix = "_LBNL_test_";
        let mux = create_test_mux(temp_dir.path(), prefix);

        let config = ArchiveConvertConfig::default();
        let mut pipeline = ArchivePipeline::new(mux, config);

        let mut frame_count = 0;
        while let Some(_frame) = pipeline.next_frame().unwrap() {
            frame_count += 1;
        }

        assert_eq!(frame_count, 10);
    }

    #[test]
    fn test_pipeline_sample_index() {
        let temp_dir = TempDir::new().unwrap();
        let prefix = "_LBNL_test_";
        let mux = create_test_mux(temp_dir.path(), prefix);

        let config = ArchiveConvertConfig::default();
        let mut pipeline = ArchivePipeline::new(mux, config);

        let _ = pipeline.next_frame().unwrap();
        assert_eq!(pipeline.sample_index(), 1);

        let _ = pipeline.next_frame().unwrap();
        assert_eq!(pipeline.sample_index(), 2);
    }

    #[test]
    fn test_pipeline_rectangular_mode() {
        let temp_dir = TempDir::new().unwrap();
        let prefix = "_LBNL_test_";
        let mux = create_test_mux(temp_dir.path(), prefix);

        let config = ArchiveConvertConfig {
            polar: false,
            ..Default::default()
        };
        let mut pipeline = ArchivePipeline::new(mux, config);

        let frame = pipeline.next_frame().unwrap();
        assert!(frame.is_some());
    }
}
