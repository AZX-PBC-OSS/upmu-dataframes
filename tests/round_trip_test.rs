use upmu_dataframes::ConvertConfig;
use upmu_dataframes::c37118::parser::{parse_config_frame, parse_data_frame};
use upmu_dataframes::c37118::types::format::DataType;
use upmu_dataframes::c37118::types::phasor::PhasorData;
use upmu_dataframes::c37118::types::protocol::FrameType;
use upmu_dataframes::{convert_lbnl_to_c37118, test_helpers::test_csv_path};

fn get_cfg_frame_size(binary: &[u8]) -> usize {
    u16::from_be_bytes([binary[2], binary[3]]) as usize
}

fn compute_data_frame_size(phasor_count: usize, data_type: DataType) -> usize {
    let phasor_size = match data_type {
        DataType::Float32 => 8,
        DataType::Int16 => 4,
    };
    let freq_size = match data_type {
        DataType::Float32 => 4,
        DataType::Int16 => 2,
    };
    14 + 2 + (phasor_count * phasor_size) + freq_size + freq_size + 2
}

#[test]
fn test_round_trip_all_frames_parseable() {
    let config = ConvertConfig::default();
    let csv_path = test_csv_path();

    let binary = convert_lbnl_to_c37118(&csv_path, config.clone()).unwrap();

    let cfg_bin = &binary[..get_cfg_frame_size(&binary)];
    let parsed_cfg = parse_config_frame(cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

    let phasor_count = parsed_cfg.pmu_configs[0].phasor_names.len();
    let data_type = parsed_cfg.pmu_configs[0].format_flags.phasor_type;
    let frame_size = compute_data_frame_size(phasor_count, data_type);

    let cfg_size = get_cfg_frame_size(&binary);
    let mut offset = cfg_size;
    let mut frame_count = 0;

    while offset + frame_size <= binary.len() {
        let data_frame_bytes = &binary[offset..offset + frame_size];
        let result = parse_data_frame(data_frame_bytes, &parsed_cfg);
        assert!(
            result.is_ok(),
            "frame {} should parse successfully, error: {:?}",
            frame_count,
            result.err()
        );
        offset += frame_size;
        frame_count += 1;
    }

    assert!(
        frame_count > 0,
        "should have parsed at least one data frame"
    );
}

#[test]
fn test_round_trip_data_frame_crc_valid() {
    use upmu_dataframes::c37118::common::compute_crc;

    let config = ConvertConfig::default();
    let csv_path = test_csv_path();

    let binary = convert_lbnl_to_c37118(&csv_path, config.clone()).unwrap();

    let cfg_bin = &binary[..get_cfg_frame_size(&binary)];
    let parsed_cfg = parse_config_frame(cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

    let phasor_count = parsed_cfg.pmu_configs[0].phasor_names.len();
    let data_type = parsed_cfg.pmu_configs[0].format_flags.phasor_type;
    let frame_size = compute_data_frame_size(phasor_count, data_type);

    let cfg_size = get_cfg_frame_size(&binary);
    let mut offset = cfg_size;

    while offset + frame_size <= binary.len() {
        let frame = &binary[offset..offset + frame_size];
        let crc = compute_crc(frame);
        assert_eq!(crc, 0, "CRC should be valid for frame at offset {}", offset);
        offset += frame_size;
    }
}

#[test]
fn test_round_trip_8_phasors_per_frame() {
    let config = ConvertConfig::default();
    let csv_path = test_csv_path();

    let binary = convert_lbnl_to_c37118(&csv_path, config.clone()).unwrap();

    let cfg_bin = &binary[..get_cfg_frame_size(&binary)];
    let parsed_cfg = parse_config_frame(cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

    let phasor_count = parsed_cfg.pmu_configs[0].phasor_names.len();
    let data_type = parsed_cfg.pmu_configs[0].format_flags.phasor_type;
    let frame_size = compute_data_frame_size(phasor_count, data_type);

    let cfg_size = get_cfg_frame_size(&binary);
    let mut offset = cfg_size;

    while offset + frame_size <= binary.len() {
        let data_frame_bytes = &binary[offset..offset + frame_size];
        let parsed_df = parse_data_frame(data_frame_bytes, &parsed_cfg).unwrap();

        assert_eq!(
            parsed_df.pmu_data[0].phasors.len(),
            8,
            "should have 8 phasors per data frame"
        );

        offset += frame_size;
    }
}

#[test]
fn test_round_trip_phasor_values_finite() {
    let config = ConvertConfig::default();
    let csv_path = test_csv_path();

    let binary = convert_lbnl_to_c37118(&csv_path, config.clone()).unwrap();

    let cfg_bin = &binary[..get_cfg_frame_size(&binary)];
    let parsed_cfg = parse_config_frame(cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

    let phasor_count = parsed_cfg.pmu_configs[0].phasor_names.len();
    let data_type = parsed_cfg.pmu_configs[0].format_flags.phasor_type;
    let frame_size = compute_data_frame_size(phasor_count, data_type);

    let cfg_size = get_cfg_frame_size(&binary);
    let mut offset = cfg_size;

    while offset + frame_size <= binary.len() {
        let data_frame_bytes = &binary[offset..offset + frame_size];
        let parsed_df = parse_data_frame(data_frame_bytes, &parsed_cfg).unwrap();

        for phasor in &parsed_df.pmu_data[0].phasors {
            if let PhasorData::Polar(p) = phasor {
                assert!(p.magnitude.is_finite(), "phasor magnitude should be finite");
                assert!(p.angle_rad.is_finite(), "phasor angle should be finite");
            }
        }

        offset += frame_size;
    }
}

#[test]
fn test_round_trip_int16_format() {
    let config = ConvertConfig {
        data_type: DataType::Int16,
        ..Default::default()
    };
    let csv_path = test_csv_path();

    let binary = convert_lbnl_to_c37118(&csv_path, config.clone()).unwrap();

    let cfg_bin = &binary[..get_cfg_frame_size(&binary)];
    let parsed_cfg = parse_config_frame(cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

    assert_eq!(
        parsed_cfg.pmu_configs[0].format_flags.phasor_type,
        DataType::Int16,
        "phasor type should be Int16"
    );
    assert_eq!(
        parsed_cfg.pmu_configs[0].format_flags.freq_type,
        DataType::Int16,
        "freq type should be Int16"
    );

    let phasor_count = parsed_cfg.pmu_configs[0].phasor_names.len();
    let data_type = parsed_cfg.pmu_configs[0].format_flags.phasor_type;
    let frame_size = compute_data_frame_size(phasor_count, data_type);

    assert_eq!(
        frame_size, 54,
        "int16 frame with 8 phasors should be 54 bytes"
    );

    let cfg_size = get_cfg_frame_size(&binary);
    let mut offset = cfg_size;
    let mut frame_count = 0;

    while offset + frame_size <= binary.len() {
        let data_frame_bytes = &binary[offset..offset + frame_size];
        let result = parse_data_frame(data_frame_bytes, &parsed_cfg);
        assert!(
            result.is_ok(),
            "int16 frame {} should parse successfully, error: {:?}",
            frame_count,
            result.err()
        );

        let parsed_df = result.unwrap();
        assert_eq!(
            parsed_df.pmu_data[0].phasors.len(),
            8,
            "should have 8 phasors"
        );

        for phasor in &parsed_df.pmu_data[0].phasors {
            if let PhasorData::Polar(p) = phasor {
                assert!(p.magnitude > 0.0, "phasor magnitude should be positive");
                assert!(p.magnitude.is_finite(), "phasor magnitude should be finite");
            }
        }

        offset += frame_size;
        frame_count += 1;
    }

    assert!(
        frame_count > 0,
        "should have parsed at least one int16 data frame"
    );
}

#[test]
fn test_round_trip_int16_frame_size() {
    let config = ConvertConfig {
        data_type: DataType::Int16,
        ..Default::default()
    };
    let csv_path = test_csv_path();

    let binary = convert_lbnl_to_c37118(&csv_path, config.clone()).unwrap();

    let cfg_bin = &binary[..get_cfg_frame_size(&binary)];
    let parsed_cfg = parse_config_frame(cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

    let phasor_count = parsed_cfg.pmu_configs[0].phasor_names.len();
    let data_type = parsed_cfg.pmu_configs[0].format_flags.phasor_type;
    let frame_size = compute_data_frame_size(phasor_count, data_type);

    assert_eq!(frame_size, 54, "int16 frame should be 54 bytes");

    let cfg_size = get_cfg_frame_size(&binary);
    let data_frames_size = binary.len() - cfg_size;
    let expected_size = frame_size * (data_frames_size / frame_size);
    assert_eq!(
        data_frames_size, expected_size,
        "total data frames should be multiple of 54"
    );
}

#[test]
fn test_float32_vs_int16_frame_size_difference() {
    let csv_path = test_csv_path();

    let float_config = ConvertConfig {
        data_type: DataType::Float32,
        ..Default::default()
    };
    let float_binary = convert_lbnl_to_c37118(&csv_path, float_config).unwrap();

    let int_config = ConvertConfig {
        data_type: DataType::Int16,
        ..Default::default()
    };
    let int_binary = convert_lbnl_to_c37118(&csv_path, int_config).unwrap();

    let float_frame_size = compute_data_frame_size(8, DataType::Float32);
    let int_frame_size = compute_data_frame_size(8, DataType::Int16);

    assert_eq!(float_frame_size, 90);
    assert_eq!(int_frame_size, 54);

    let float_total = float_binary.len();
    let int_total = int_binary.len();

    assert!(
        int_total < float_total,
        "int16 should produce smaller files"
    );

    let reduction = 100.0 * (float_total as f64 - int_total as f64) / float_total as f64;
    assert!(reduction > 30.0, "int16 should reduce size by at least 30%");
}
