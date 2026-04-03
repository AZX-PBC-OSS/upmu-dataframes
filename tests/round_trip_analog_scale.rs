use upmu_dataframes::c37118::config_frame::{ConfigFrame2, PmuConfigBuilder, write_config_frame};
use upmu_dataframes::c37118::data_frame::{DataFrame, PmuData, write_data_frame};
use upmu_dataframes::c37118::parser::{parse_config_frame, parse_data_frame};
use upmu_dataframes::c37118::types::config::{AnUnit, NominalFreq, PhUnit};
use upmu_dataframes::c37118::types::format::{DataType, FormatFlags, PhasorNotation};
use upmu_dataframes::c37118::types::phasor::{PhasorData, PhasorPolar};
use upmu_dataframes::c37118::types::protocol::FrameType;
use upmu_dataframes::c37118::types::status::StatWord;
use upmu_dataframes::c37118::types::time::FracSec;
use upmu_dataframes::c37118::types::time::TimeQuality;

fn test_fracsec() -> FracSec {
    FracSec::new(TimeQuality::new(0), 0)
}

fn tolerance_for_scale(scale: i32) -> f32 {
    1.0 / scale.abs().max(1) as f32 + 0.001
}

#[test]
fn test_round_trip_analog_scale_100() {
    let pmu_cfg = PmuConfigBuilder::new()
        .stn("TESTPMU")
        .idcode(1)
        .format_flags(FormatFlags::new(
            PhasorNotation::Polar,
            DataType::Float32,
            DataType::Int16,
            DataType::Float32,
        ))
        .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 0)])
        .analogs(vec!["ANA1".to_string()], vec![AnUnit::new(0, 100)])
        .digital_count(0)
        .nominal_freq(NominalFreq::Hz60)
        .config_count(1)
        .build()
        .unwrap();
    let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);

    let cfg_bin = write_config_frame(&cfg, FrameType::Cfg2, 1, 1234567890, test_fracsec()).unwrap();
    let parsed_cfg = parse_config_frame(&cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

    let phasors = vec![PhasorData::Polar(PhasorPolar::new(120.0, 0.0))];
    let pmu_data = PmuData::new(StatWord::new(), phasors, 60.0, 0.0, vec![1.5], vec![]);
    let df = DataFrame::new(vec![pmu_data]);
    let df_bin = write_data_frame(&df, &cfg, 1, 1234567891, test_fracsec()).unwrap();

    let parsed_df = parse_data_frame(&df_bin, &parsed_cfg).unwrap();

    let tolerance = tolerance_for_scale(100);
    assert!(
        (parsed_df.pmu_data[0].analogs[0] - 1.5).abs() < tolerance,
        "Expected ~1.5, got {} (tolerance: {})",
        parsed_df.pmu_data[0].analogs[0],
        tolerance
    );
}

#[test]
fn test_round_trip_analog_scale_5000() {
    let pmu_cfg = PmuConfigBuilder::new()
        .stn("TESTPMU")
        .idcode(1)
        .format_flags(FormatFlags::new(
            PhasorNotation::Polar,
            DataType::Float32,
            DataType::Int16,
            DataType::Float32,
        ))
        .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 0)])
        .analogs(vec!["ANA1".to_string()], vec![AnUnit::new(0, 5000)])
        .digital_count(0)
        .nominal_freq(NominalFreq::Hz60)
        .config_count(1)
        .build()
        .unwrap();
    let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);

    let cfg_bin = write_config_frame(&cfg, FrameType::Cfg2, 1, 1234567890, test_fracsec()).unwrap();
    let parsed_cfg = parse_config_frame(&cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

    let phasors = vec![PhasorData::Polar(PhasorPolar::new(120.0, 0.0))];
    let pmu_data = PmuData::new(StatWord::new(), phasors, 60.0, 0.0, vec![0.003], vec![]);
    let df = DataFrame::new(vec![pmu_data]);
    let df_bin = write_data_frame(&df, &cfg, 1, 1234567891, test_fracsec()).unwrap();

    let parsed_df = parse_data_frame(&df_bin, &parsed_cfg).unwrap();

    let tolerance = tolerance_for_scale(5000);
    assert!(
        (parsed_df.pmu_data[0].analogs[0] - 0.003).abs() < tolerance,
        "Expected ~0.003, got {} (tolerance: {})",
        parsed_df.pmu_data[0].analogs[0],
        tolerance
    );
}

#[test]
fn test_round_trip_analog_scale_zero_falls_back_to_1000() {
    let pmu_cfg = PmuConfigBuilder::new()
        .stn("TESTPMU")
        .idcode(1)
        .format_flags(FormatFlags::new(
            PhasorNotation::Polar,
            DataType::Float32,
            DataType::Int16,
            DataType::Float32,
        ))
        .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 0)])
        .analogs(vec!["ANA1".to_string()], vec![AnUnit::new(0, 0)])
        .digital_count(0)
        .nominal_freq(NominalFreq::Hz60)
        .config_count(1)
        .build()
        .unwrap();
    let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);

    let cfg_bin = write_config_frame(&cfg, FrameType::Cfg2, 1, 1234567890, test_fracsec()).unwrap();
    let parsed_cfg = parse_config_frame(&cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

    let phasors = vec![PhasorData::Polar(PhasorPolar::new(120.0, 0.0))];
    let pmu_data = PmuData::new(StatWord::new(), phasors, 60.0, 0.0, vec![1.5], vec![]);
    let df = DataFrame::new(vec![pmu_data]);
    let df_bin = write_data_frame(&df, &cfg, 1, 1234567891, test_fracsec()).unwrap();

    let parsed_df = parse_data_frame(&df_bin, &parsed_cfg).unwrap();

    assert!(
        (parsed_df.pmu_data[0].analogs[0] - 1.5).abs() < 0.002,
        "Scale=0 should fall back to 1000, got {}",
        parsed_df.pmu_data[0].analogs[0]
    );
}

#[test]
fn test_round_trip_analog_scale_heterogeneous() {
    let pmu_cfg = PmuConfigBuilder::new()
        .stn("TESTPMU")
        .idcode(1)
        .format_flags(FormatFlags::new(
            PhasorNotation::Polar,
            DataType::Float32,
            DataType::Int16,
            DataType::Float32,
        ))
        .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 0)])
        .analogs(
            vec!["ANA1".to_string(), "ANA2".to_string(), "ANA3".to_string()],
            vec![
                AnUnit::new(0, 100),
                AnUnit::new(0, 1000),
                AnUnit::new(0, 5000),
            ],
        )
        .digital_count(0)
        .nominal_freq(NominalFreq::Hz60)
        .config_count(1)
        .build()
        .unwrap();
    let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);

    let cfg_bin = write_config_frame(&cfg, FrameType::Cfg2, 1, 1234567890, test_fracsec()).unwrap();
    let parsed_cfg = parse_config_frame(&cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

    let phasors = vec![PhasorData::Polar(PhasorPolar::new(120.0, 0.0))];
    let pmu_data = PmuData::new(
        StatWord::new(),
        phasors,
        60.0,
        0.0,
        vec![1.5, 25.0, 0.003],
        vec![],
    );
    let df = DataFrame::new(vec![pmu_data]);
    let df_bin = write_data_frame(&df, &cfg, 1, 1234567891, test_fracsec()).unwrap();

    let parsed_df = parse_data_frame(&df_bin, &parsed_cfg).unwrap();

    let analogs = &parsed_df.pmu_data[0].analogs;
    assert!(
        (analogs[0] - 1.5).abs() < tolerance_for_scale(100),
        "ANA1: Expected ~1.5, got {}",
        analogs[0]
    );
    assert!(
        (analogs[1] - 25.0).abs() < tolerance_for_scale(1000),
        "ANA2: Expected ~25.0, got {}",
        analogs[1]
    );
    assert!(
        (analogs[2] - 0.003).abs() < tolerance_for_scale(5000),
        "ANA3: Expected ~0.003, got {}",
        analogs[2]
    );
}

#[test]
fn test_round_trip_analog_float32() {
    let pmu_cfg = PmuConfigBuilder::new()
        .stn("TESTPMU")
        .idcode(1)
        .format_flags(FormatFlags::new(
            PhasorNotation::Polar,
            DataType::Float32,
            DataType::Float32,
            DataType::Float32,
        ))
        .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 0)])
        .analogs(vec!["ANA1".to_string()], vec![AnUnit::new(0, 1000)])
        .digital_count(0)
        .nominal_freq(NominalFreq::Hz60)
        .config_count(1)
        .build()
        .unwrap();
    let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);

    let cfg_bin = write_config_frame(&cfg, FrameType::Cfg2, 1, 1234567890, test_fracsec()).unwrap();
    let parsed_cfg = parse_config_frame(&cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

    let phasors = vec![PhasorData::Polar(PhasorPolar::new(120.0, 0.0))];
    let pmu_data = PmuData::new(
        StatWord::new(),
        phasors,
        60.0,
        0.0,
        vec![std::f32::consts::PI],
        vec![],
    );
    let df = DataFrame::new(vec![pmu_data]);
    let df_bin = write_data_frame(&df, &cfg, 1, 1234567891, test_fracsec()).unwrap();

    let parsed_df = parse_data_frame(&df_bin, &parsed_cfg).unwrap();

    assert!(
        (parsed_df.pmu_data[0].analogs[0] - std::f32::consts::PI).abs() < 1e-4,
        "Float32 analog should round-trip exactly, got {}",
        parsed_df.pmu_data[0].analogs[0]
    );
}

#[test]
fn test_round_trip_analog_scale_negative() {
    let pmu_cfg = PmuConfigBuilder::new()
        .stn("TESTPMU")
        .idcode(1)
        .format_flags(FormatFlags::new(
            PhasorNotation::Polar,
            DataType::Float32,
            DataType::Int16,
            DataType::Float32,
        ))
        .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 0)])
        .analogs(vec!["ANA1".to_string()], vec![AnUnit::new(0, -100)])
        .digital_count(0)
        .nominal_freq(NominalFreq::Hz60)
        .config_count(1)
        .build()
        .unwrap();
    let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);

    let cfg_bin = write_config_frame(&cfg, FrameType::Cfg2, 1, 1234567890, test_fracsec()).unwrap();
    let parsed_cfg = parse_config_frame(&cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

    let phasors = vec![PhasorData::Polar(PhasorPolar::new(120.0, 0.0))];
    let pmu_data = PmuData::new(StatWord::new(), phasors, 60.0, 0.0, vec![1.5], vec![]);
    let df = DataFrame::new(vec![pmu_data]);
    let df_bin = write_data_frame(&df, &cfg, 1, 1234567891, test_fracsec()).unwrap();

    let parsed_df = parse_data_frame(&df_bin, &parsed_cfg).unwrap();

    assert!(
        (parsed_df.pmu_data[0].analogs[0] - 1.5).abs() < tolerance_for_scale(100),
        "Negative scale should use abs(), got {}",
        parsed_df.pmu_data[0].analogs[0]
    );
}
