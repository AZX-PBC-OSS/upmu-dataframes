pub mod archive;
pub mod c37118;
pub mod cli;
pub mod csv_input;
pub mod phasor_math;
pub mod synthetic;
pub mod verify;

pub mod test_helpers;

pub use c37118::config_frame::PmuConfig;
pub use c37118::config_frame::PmuConfigBuilder;
pub use c37118::types::config::{NominalFreq, PhUnit};
pub use c37118::types::format::{DataType, FormatFlags, PhasorNotation};

use c37118::config_frame::{ConfigFrame2, write_config_frame};
use c37118::data_frame::{DataFrame, PmuData, write_data_frame};
use c37118::types::phasor::{PhasorData, PhasorRectangular};
use c37118::types::protocol::FrameType;
use c37118::types::time::{FracSec, TimeQuality};
use csv_input::enrichment::{enrich_lbnl_records, enriched_to_pmu_data};
use csv_input::lbnl::read_lbnl_csv;
use std::path::Path;

pub const TIME_BASE: u32 = 1_000_000;
pub const DATA_RATE: i16 = 120;
pub const F_NOMINAL_60HZ: f32 = 60.0;

pub const CFG_FRAME_SYNC: u16 = 0xAA32;
pub const DATA_FRAME_SYNC: u16 = 0xAA02;
pub const DATA_FRAME_SIZE_8_PHASORS: usize = 90;

#[derive(Debug, thiserror::Error)]
pub enum ConvertError {
    #[error("CSV error: {0}")]
    Csv(#[from] csv::Error),
    #[error("LBNL CSV error: {0}")]
    Lbnl(#[from] csv_input::lbnl::LbnlError),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("C37.118 error: {0}")]
    C37(#[from] c37118::error::C37Error),
    #[error("Invalid configuration: {0}")]
    InvalidConfig(String),
}

#[derive(Debug, Clone)]
pub struct ConvertConfig {
    pub station_name: String,
    pub idcode: u16,
    pub phasor_notation: PhasorNotation,
    pub data_type: DataType,
    pub data_rate: i16,
}

impl ConvertConfig {
    pub fn validate(&self) -> Result<(), ConvertError> {
        if self.idcode == 0 || self.idcode > 65534 {
            return Err(ConvertError::InvalidConfig(
                "idcode must be between 1 and 65534".to_string(),
            ));
        }
        if self.data_rate <= 0 {
            return Err(ConvertError::InvalidConfig(
                "data_rate must be non-zero".to_string(),
            ));
        }
        Ok(())
    }
}

impl Default for ConvertConfig {
    fn default() -> Self {
        Self {
            station_name: "LBNL-uPMU".to_string(),
            idcode: 1,
            phasor_notation: PhasorNotation::Polar,
            data_type: DataType::Float32,
            data_rate: DATA_RATE,
        }
    }
}

pub fn convert_lbnl_to_c37118(
    csv_path: &Path,
    config: ConvertConfig,
) -> Result<Vec<u8>, ConvertError> {
    let records = read_lbnl_csv(csv_path).map_err(ConvertError::Lbnl)?;
    let enriched = enrich_lbnl_records(&records, F_NOMINAL_60HZ);

    let cfg = build_config_frame2_from_config(&config);

    let mut output_data = Vec::new();

    let cfg_bytes = write_config_frame(
        &cfg,
        FrameType::Cfg2,
        config.idcode,
        0,
        FracSec::new(TimeQuality::new(0), 0),
    )
    .map_err(ConvertError::C37)?;
    output_data.extend_from_slice(&cfg_bytes);

    for record in enriched.iter() {
        let mut pmu_data = enriched_to_pmu_data(record);
        if matches!(config.phasor_notation, PhasorNotation::Rectangular) {
            pmu_data = convert_to_rectangular(pmu_data);
        }
        let (soc, fracsec) =
            c37118::types::timestamp_to_soc_fracsec(record.timestamp_ns, TIME_BASE)
                .map_err(ConvertError::C37)?;

        let data_frame = DataFrame::new(vec![pmu_data]);
        let data_bytes = write_data_frame(&data_frame, &cfg, config.idcode, soc, fracsec)
            .map_err(ConvertError::C37)?;
        output_data.extend_from_slice(&data_bytes);
    }

    Ok(output_data)
}

pub fn build_config_frame2_from_config(config: &ConvertConfig) -> ConfigFrame2 {
    let format_flags = FormatFlags::new(
        config.phasor_notation,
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

    ConfigFrame2::new(TIME_BASE, vec![pmu_cfg], config.data_rate)
}

pub fn convert_to_rectangular(mut pmu_data: PmuData) -> PmuData {
    for phasor in &mut pmu_data.phasors {
        if let PhasorData::Polar(p) = phasor {
            let (sin, cos) = p.angle_rad.sin_cos();
            let real = p.magnitude * cos;
            let imag = p.magnitude * sin;
            *phasor = PhasorData::Rectangular(PhasorRectangular::new(real, imag));
        }
    }
    pmu_data
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::csv_input::lbnl_format::lbnl_data_frame_size;
    use c37118::types::format::PhasorNotation;
    use test_helpers::test_csv_path;

    #[test]
    fn test_convert_lbnl_to_c37118_produces_binary() {
        let config = ConvertConfig {
            station_name: "TEST".to_string(),
            idcode: 1,
            phasor_notation: PhasorNotation::Polar,
            data_type: DataType::Float32,
            data_rate: 120,
        };
        let result = convert_lbnl_to_c37118(&test_csv_path(), config);
        assert!(result.is_ok());
        let data = result.unwrap();
        assert!(data.len() > 16);
    }

    #[test]
    fn test_convert_lbnl_to_c37118_starts_with_cfg2() {
        let config = ConvertConfig::default();
        let result = convert_lbnl_to_c37118(&test_csv_path(), config);
        let data = result.unwrap();
        assert_eq!(&data[0..2], &[0xAA, 0x32]);
    }

    #[test]
    fn test_convert_lbnl_to_c37118_default_config() {
        let config = ConvertConfig::default();
        assert_eq!(config.idcode, 1);
        assert_eq!(config.station_name, "LBNL-uPMU");
        assert!(matches!(config.phasor_notation, PhasorNotation::Polar));
        assert_eq!(config.data_type, DataType::Float32);
        assert_eq!(config.data_rate, 120);
    }

    #[test]
    fn test_convert_lbnl_to_c37118_rectangular() {
        let config = ConvertConfig {
            station_name: "TEST".to_string(),
            idcode: 1,
            phasor_notation: PhasorNotation::Rectangular,
            data_type: DataType::Float32,
            data_rate: 120,
        };
        let result = convert_lbnl_to_c37118(&test_csv_path(), config);
        assert!(result.is_ok());
    }

    #[test]
    fn test_convert_config_validate() {
        let mut config = ConvertConfig::default();
        assert!(config.validate().is_ok());

        config.idcode = 0;
        assert!(config.validate().is_err());

        config.idcode = 65535;
        assert!(config.validate().is_err());

        config.idcode = 65534;
        assert!(config.validate().is_ok());
    }

    #[test]
    fn test_convert_lbnl_to_c37118_custom_data_rate() {
        let config = ConvertConfig {
            station_name: "TEST".to_string(),
            idcode: 1,
            phasor_notation: PhasorNotation::Polar,
            data_type: DataType::Float32,
            data_rate: 60,
        };
        let result = convert_lbnl_to_c37118(&test_csv_path(), config);
        assert!(result.is_ok());
    }

    #[test]
    fn test_convert_lbnl_to_c37118_data_frame_count() {
        let config = ConvertConfig::default();
        let result = convert_lbnl_to_c37118(&test_csv_path(), config).unwrap();
        let data_frame_size = lbnl_data_frame_size();
        let cfg_size = result.len() - (result.len() / data_frame_size) * data_frame_size;
        let frame_count = (result.len() - cfg_size) / data_frame_size;
        assert!(frame_count > 0, "should have at least one data frame");
    }

    #[test]
    fn test_convert_lbnl_to_c37118_data_frame_bytes_valid() {
        let config = ConvertConfig {
            data_type: DataType::Float32,
            ..Default::default()
        };
        let result = convert_lbnl_to_c37118(&test_csv_path(), config).unwrap();

        assert_eq!(&result[0..2], &[0xAA, 0x32], "CFG-2 sync word");

        let framesize = u16::from_be_bytes([result[2], result[3]]) as usize;
        assert_eq!(
            &result[framesize..framesize + 2],
            &[0xAA, 0x02],
            "Data frame sync word"
        );

        let cfg_framesize = u16::from_be_bytes([result[2], result[3]]);
        assert_eq!(
            cfg_framesize as usize, framesize,
            "CFG framesize matches actual"
        );

        let expected_size = lbnl_data_frame_size();
        let data_framesize = u16::from_be_bytes([result[framesize + 2], result[framesize + 3]]);
        assert_eq!(
            data_framesize as usize, expected_size,
            "Data frame should be {} bytes",
            expected_size
        );
    }

    #[test]
    fn test_convert_lbnl_to_c37118_timestamps_increment_correctly() {
        use c37118::parser::parse_stream;

        let config = ConvertConfig::default();
        let result = convert_lbnl_to_c37118(&test_csv_path(), config).unwrap();

        let (_cfg, data_frames) = parse_stream(&result).unwrap();
        assert!(!data_frames.is_empty());

        let mut prev_soc = 0u32;
        let mut prev_fracsec = 0u32;

        for df in &data_frames {
            if prev_soc > 0 {
                let time_increased =
                    df.soc > prev_soc || (df.soc == prev_soc && df.fracsec > prev_fracsec);
                assert!(
                    time_increased,
                    "timestamp should increase: prev={}.{}, curr={}.{}",
                    prev_soc, prev_fracsec, df.soc, df.fracsec
                );
            }

            prev_soc = df.soc;
            prev_fracsec = df.fracsec;
        }
    }
}
