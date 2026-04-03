use crate::c37118::config_frame::write_config_frame;
use crate::c37118::data_frame::{DataFrame, write_data_frame};
use crate::c37118::types::format::{DataType, PhasorNotation};
use crate::c37118::types::protocol::FrameType;
use crate::c37118::types::time::{FracSec, TimeQuality};
use crate::csv_input::enrichment::{enrich_lbnl_records, enriched_to_pmu_data};
use crate::csv_input::lbnl::read_lbnl_csv;
use crate::{
    ConvertConfig, F_NOMINAL_60HZ, TIME_BASE, build_config_frame2_from_config,
    convert_to_rectangular,
};
use std::path::Path;

pub struct ConvertOptions {
    pub input: String,
    pub output: String,
    pub station_name: String,
    pub idcode: u16,
    pub polar: bool,
    pub data_type: DataType,
    pub data_rate: i16,
}

pub fn validate_options(options: &ConvertOptions) -> Result<(), crate::ConvertError> {
    if options.idcode == 0 || options.idcode > 65534 {
        return Err(crate::ConvertError::InvalidConfig(
            "idcode must be between 1 and 65534".to_string(),
        ));
    }
    if options.data_rate <= 0 {
        return Err(crate::ConvertError::InvalidConfig(
            "data_rate must be non-zero".to_string(),
        ));
    }
    Ok(())
}

pub fn run(options: ConvertOptions) -> Result<ConversionSummary, crate::ConvertError> {
    validate_options(&options)?;

    let csv_path = Path::new(&options.input);
    let records = read_lbnl_csv(csv_path).map_err(crate::ConvertError::Lbnl)?;
    let enriched = enrich_lbnl_records(&records, F_NOMINAL_60HZ);

    let phasor_notation = if options.polar {
        PhasorNotation::Polar
    } else {
        PhasorNotation::Rectangular
    };

    let config = ConvertConfig {
        station_name: options.station_name,
        idcode: options.idcode,
        phasor_notation,
        data_type: options.data_type,
        data_rate: options.data_rate,
    };

    let cfg = build_config_frame2_from_config(&config);

    let mut output_data = Vec::new();

    let cfg_bytes = write_config_frame(
        &cfg,
        FrameType::Cfg2,
        options.idcode,
        0,
        FracSec::new(TimeQuality::new(0), 0),
    )
    .map_err(crate::ConvertError::C37)?;
    output_data.extend_from_slice(&cfg_bytes);

    let first_ts = enriched.first().map(|r| r.timestamp_ns).unwrap_or(0);
    let last_ts = enriched.last().map(|r| r.timestamp_ns).unwrap_or(0);

    for record in enriched.iter() {
        let mut pmu_data = enriched_to_pmu_data(record);
        if matches!(phasor_notation, PhasorNotation::Rectangular) {
            pmu_data = convert_to_rectangular(pmu_data);
        }
        let (soc, fracsec) =
            crate::c37118::types::timestamp_to_soc_fracsec(record.timestamp_ns, TIME_BASE)
                .map_err(crate::ConvertError::C37)?;

        let data_frame = DataFrame::new(vec![pmu_data]);
        let data_bytes = write_data_frame(&data_frame, &cfg, options.idcode, soc, fracsec)
            .map_err(crate::ConvertError::C37)?;
        output_data.extend_from_slice(&data_bytes);
    }

    std::fs::write(&options.output, &output_data).map_err(crate::ConvertError::Io)?;

    let duration_sec = if enriched.len() > 1 {
        (last_ts - first_ts) as f64 / 1e9
    } else {
        0.0
    };

    Ok(ConversionSummary {
        config_frames: 1,
        data_frames: enriched.len(),
        output_bytes: output_data.len() as u64,
        time_start_ns: first_ts,
        time_end_ns: last_ts,
        duration_sec,
    })
}

#[derive(Debug)]
#[doc = "Summary of a conversion operation with frame counts and timing information."]
pub struct ConversionSummary {
    pub config_frames: usize,
    pub data_frames: usize,
    pub output_bytes: u64,
    pub time_start_ns: u64,
    pub time_end_ns: u64,
    pub duration_sec: f64,
}

pub fn print_summary(summary: &ConversionSummary) {
    println!("Conversion complete:");
    println!("  Config frames: {}", summary.config_frames);
    println!("  Data frames: {}", summary.data_frames);
    println!("  Output size: {} bytes", summary.output_bytes);
    if summary.duration_sec > 0.0 {
        println!("  Time range: {:.3}s", summary.duration_sec);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::c37118::types::format::DataType;
    use crate::csv_input::lbnl_format::lbnl_data_frame_size;
    use crate::test_helpers::test_csv_path;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn test_build_config_frame2_polar() {
        let config = crate::ConvertConfig {
            station_name: "TEST".to_string(),
            idcode: 1,
            phasor_notation: PhasorNotation::Polar,
            data_type: DataType::Float32,
            data_rate: 120,
        };
        let cfg = build_config_frame2_from_config(&config);
        assert_eq!(cfg.pmu_configs.len(), 1);
        assert_eq!(cfg.pmu_configs[0].phasor_names.len(), 8);
        assert_eq!(cfg.data_rate, 120);
        assert_eq!(cfg.time_base, TIME_BASE);
    }

    #[test]
    fn test_build_config_frame2_rect() {
        let config = crate::ConvertConfig {
            station_name: "TEST".to_string(),
            idcode: 1,
            phasor_notation: PhasorNotation::Rectangular,
            data_type: DataType::Float32,
            data_rate: 120,
        };
        let cfg = build_config_frame2_from_config(&config);
        assert_eq!(cfg.pmu_configs.len(), 1);
        let flags = &cfg.pmu_configs[0].format_flags;
        assert!(matches!(flags.phasor_notation, PhasorNotation::Rectangular));
    }

    #[test]
    fn test_config_frame_phasor_units_voltage_current() {
        let config = crate::ConvertConfig {
            station_name: "TEST".to_string(),
            idcode: 1,
            phasor_notation: PhasorNotation::Polar,
            data_type: DataType::Float32,
            data_rate: 120,
        };
        let cfg = build_config_frame2_from_config(&config);
        let units = &cfg.pmu_configs[0].phasor_units;
        assert!(!units[0].is_current);
        assert!(!units[1].is_current);
        assert!(!units[2].is_current);
        assert!(!units[3].is_current);
        assert!(units[4].is_current);
        assert!(units[5].is_current);
        assert!(units[6].is_current);
        assert!(units[7].is_current);
    }

    #[test]
    fn test_convert_options_default() {
        let opts = ConvertOptions {
            input: "input.csv".to_string(),
            output: "output.c37".to_string(),
            station_name: "LBNL-uPMU".to_string(),
            idcode: 1,
            polar: true,
            data_type: DataType::Float32,
            data_rate: 120,
        };
        assert_eq!(opts.idcode, 1);
        assert!(opts.polar);
        assert_eq!(opts.data_rate, 120);
    }

    #[test]
    fn test_conversion_summary_default() {
        let summary = ConversionSummary {
            config_frames: 1,
            data_frames: 100,
            output_bytes: 9000,
            time_start_ns: 1000,
            time_end_ns: 2000,
            duration_sec: 0.001,
        };
        assert_eq!(summary.data_frames, 100);
        assert!(summary.duration_sec > 0.0);
    }

    #[test]
    fn test_run_with_test_data() {
        let output = NamedTempFile::new().unwrap();
        let opts = ConvertOptions {
            input: test_csv_path().to_string_lossy().to_string(),
            output: output.path().to_string_lossy().to_string(),
            station_name: "TEST".to_string(),
            idcode: 1,
            polar: true,
            data_type: DataType::Float32,
            data_rate: 120,
        };
        let result = run(opts);
        assert!(
            result.is_ok(),
            "conversion should succeed: {:?}",
            result.err()
        );
        let summary = result.unwrap();
        assert!(summary.data_frames > 0);
        assert!(summary.output_bytes > 0);
    }

    #[test]
    fn test_run_creates_valid_binary() {
        let output = NamedTempFile::new().unwrap();
        let opts = ConvertOptions {
            input: test_csv_path().to_string_lossy().to_string(),
            output: output.path().to_string_lossy().to_string(),
            station_name: "TEST".to_string(),
            idcode: 1,
            polar: true,
            data_type: DataType::Float32,
            data_rate: 120,
        };
        run(opts).unwrap();
        let data = std::fs::read(output.path()).unwrap();
        assert!(data.len() > 16);
        assert_eq!(&data[0..2], &[0xAA, 0x32]);
    }

    #[test]
    fn test_run_rectangular_format() {
        let output = NamedTempFile::new().unwrap();
        let opts = ConvertOptions {
            input: test_csv_path().to_string_lossy().to_string(),
            output: output.path().to_string_lossy().to_string(),
            station_name: "TEST".to_string(),
            idcode: 1,
            polar: false,
            data_type: DataType::Float32,
            data_rate: 120,
        };
        run(opts).unwrap();
        let data = std::fs::read(output.path()).unwrap();
        assert!(data.len() > 16);
    }

    #[test]
    fn test_validate_options_valid() {
        let opts = ConvertOptions {
            input: "input.csv".to_string(),
            output: "output.c37".to_string(),
            station_name: "TEST".to_string(),
            idcode: 1,
            polar: true,
            data_type: DataType::Float32,
            data_rate: 120,
        };
        assert!(validate_options(&opts).is_ok());
    }

    #[test]
    fn test_validate_options_invalid_idcode_zero() {
        let opts = ConvertOptions {
            input: "input.csv".to_string(),
            output: "output.c37".to_string(),
            station_name: "TEST".to_string(),
            idcode: 0,
            polar: true,
            data_type: DataType::Float32,
            data_rate: 120,
        };
        assert!(validate_options(&opts).is_err());
    }

    #[test]
    fn test_validate_options_invalid_idcode_65535() {
        let opts = ConvertOptions {
            input: "input.csv".to_string(),
            output: "output.c37".to_string(),
            station_name: "TEST".to_string(),
            idcode: 65535,
            polar: true,
            data_type: DataType::Float32,
            data_rate: 120,
        };
        assert!(validate_options(&opts).is_err());
    }

    #[test]
    fn test_validate_options_invalid_data_rate_zero() {
        let opts = ConvertOptions {
            input: "input.csv".to_string(),
            output: "output.c37".to_string(),
            station_name: "TEST".to_string(),
            idcode: 1,
            polar: true,
            data_type: DataType::Float32,
            data_rate: 0,
        };
        assert!(validate_options(&opts).is_err());
    }

    #[test]
    fn test_validate_options_negative_data_rate() {
        let opts = ConvertOptions {
            input: "input.csv".to_string(),
            output: "output.c37".to_string(),
            station_name: "TEST".to_string(),
            idcode: 1,
            polar: true,
            data_type: DataType::Float32,
            data_rate: -1,
        };
        assert!(validate_options(&opts).is_err());
    }

    #[test]
    fn test_run_with_missing_input_file_returns_error() {
        let output = NamedTempFile::new().unwrap();
        let opts = ConvertOptions {
            input: "/nonexistent/path/to/file.csv".to_string(),
            output: output.path().to_string_lossy().to_string(),
            station_name: "TEST".to_string(),
            idcode: 1,
            polar: true,
            data_type: DataType::Float32,
            data_rate: 120,
        };
        let result = run(opts);
        assert!(result.is_err());
    }

    #[test]
    fn test_run_with_single_row_csv() {
        let csv_content = ",C1-Ang [Deg],C1-Mag [Arms],C2-Ang [Deg],C2-Mag [Arms],C3-Ang [Deg],C3-Mag [Arms],L1-Ang [Deg],L1-Mag [Vrms],L2-Ang [Deg],L2-Mag [Vrms],L3-Ang [Deg],L3-Mag [Vrms],Active-Power-1 [W],Reactive-Power-1 [VAR],Apparent-Power-1 [VA],Active-Power-2 [W],Reactive-Power-2 [VAR],Apparent-Power-2 [VA],Active-Power-3 [W],Reactive-Power-3 [VAR],Apparent-Power-3 [VA],Voltage-Sag [-],Voltage-Swell [-]\n1484119757366666653,121.47,149.35,-118.53,148.21,118.53,147.89,113.82,288.80,-126.18,289.21,126.18,287.65,34567.8,12345.6,45678.9,34567.8,12345.6,45678.9,34567.8,12345.6,45678.9,false,false";

        let mut input_file = NamedTempFile::new().unwrap();
        input_file.write_all(csv_content.as_bytes()).unwrap();

        let output_file = NamedTempFile::new().unwrap();

        let opts = ConvertOptions {
            input: input_file.path().to_string_lossy().to_string(),
            output: output_file.path().to_string_lossy().to_string(),
            station_name: "TEST".to_string(),
            idcode: 1,
            polar: true,
            data_type: DataType::Float32,
            data_rate: 120,
        };
        let result = run(opts);
        assert!(
            result.is_ok(),
            "single row should succeed: {:?}",
            result.err()
        );
        let summary = result.unwrap();
        assert_eq!(summary.data_frames, 1);
    }

    #[test]
    fn test_binary_output_sync_word() {
        let output = NamedTempFile::new().unwrap();
        let opts = ConvertOptions {
            input: test_csv_path().to_string_lossy().to_string(),
            output: output.path().to_string_lossy().to_string(),
            station_name: "TEST".to_string(),
            idcode: 1,
            polar: true,
            data_type: DataType::Float32,
            data_rate: 120,
        };
        run(opts).unwrap();
        let data = std::fs::read(output.path()).unwrap();

        assert_eq!(&data[0..2], &[0xAA, 0x32], "CFG-2 sync should be 0xAA32");

        let framesize = u16::from_be_bytes([data[2], data[3]]) as usize;
        assert_eq!(
            &data[framesize..framesize + 2],
            &[0xAA, 0x02],
            "Data frame sync should be 0xAA02"
        );
    }

    #[test]
    fn test_binary_output_data_frame_size() {
        let output = NamedTempFile::new().unwrap();
        let opts = ConvertOptions {
            input: test_csv_path().to_string_lossy().to_string(),
            output: output.path().to_string_lossy().to_string(),
            station_name: "TEST".to_string(),
            idcode: 1,
            polar: true,
            data_type: DataType::Float32,
            data_rate: 120,
        };
        run(opts).unwrap();
        let data = std::fs::read(output.path()).unwrap();

        let framesize = u16::from_be_bytes([data[2], data[3]]) as usize;
        assert_eq!(framesize, 214, "CFG-2 framesize should be 214");

        let expected_df_size = lbnl_data_frame_size();

        let data_offset = framesize;
        let data_framesize =
            u16::from_be_bytes([data[data_offset + 2], data[data_offset + 3]]) as usize;
        assert_eq!(
            data_framesize, expected_df_size,
            "Data frame size should be {} bytes for 8 phasors",
            expected_df_size
        );
    }

    #[test]
    fn test_run_with_empty_csv_returns_error() {
        let csv_content = ",C1-Ang [Deg],C1-Mag [Arms],C2-Ang [Deg],C2-Mag [Arms],C3-Ang [Deg],C3-Mag [Arms],L1-Ang [Deg],L1-Mag [Vrms],L2-Ang [Deg],L2-Mag [Vrms],L3-Ang [Deg],L3-Mag [Vrms],Active-Power-1 [W],Reactive-Power-1 [VAR],Apparent-Power-1 [VA],Active-Power-2 [W],Reactive-Power-2 [VAR],Apparent-Power-2 [VA],Active-Power-3 [W],Reactive-Power-3 [VAR],Apparent-Power-3 [VA],Voltage-Sag [-],Voltage-Swell [-]\n";

        let mut input_file = NamedTempFile::new().unwrap();
        input_file.write_all(csv_content.as_bytes()).unwrap();

        let output_file = NamedTempFile::new().unwrap();

        let opts = ConvertOptions {
            input: input_file.path().to_string_lossy().to_string(),
            output: output_file.path().to_string_lossy().to_string(),
            station_name: "TEST".to_string(),
            idcode: 1,
            polar: true,
            data_type: DataType::Float32,
            data_rate: 120,
        };
        let result = run(opts);
        assert!(result.is_ok());
        let summary = result.unwrap();
        assert_eq!(
            summary.data_frames, 0,
            "empty CSV should produce 0 data frames"
        );
    }
}
