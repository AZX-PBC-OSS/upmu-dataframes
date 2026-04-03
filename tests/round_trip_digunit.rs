use upmu_dataframes::c37118::config_frame::{ConfigFrame2, PmuConfigBuilder, write_config_frame};
use upmu_dataframes::c37118::parser::config_frame::parse_config_frame;
use upmu_dataframes::c37118::types::config::{DigUnit, NominalFreq, PhUnit};
use upmu_dataframes::c37118::types::format::{DataType, FormatFlags, PhasorNotation};
use upmu_dataframes::c37118::types::protocol::FrameType;
use upmu_dataframes::c37118::types::time::{FracSec, TimeQuality};

#[test]
fn test_digunit_roundtrip_explicit() {
    let pmu = PmuConfigBuilder::new()
        .stn("TEST")
        .idcode(1)
        .format_flags(FormatFlags::new(
            PhasorNotation::Polar,
            DataType::Float32,
            DataType::Float32,
            DataType::Float32,
        ))
        .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 0)])
        .digital_count(2)
        .digital_units(vec![
            DigUnit::new(0xFF00, 0x00FF),
            DigUnit::new(0x0001, 0xFFFE),
        ])
        .nominal_freq(NominalFreq::Hz60)
        .config_count(1)
        .build()
        .unwrap();

    let cfg = ConfigFrame2::new(1000000, vec![pmu], 120);
    let bin = write_config_frame(
        &cfg,
        FrameType::Cfg2,
        1,
        1234567890,
        FracSec::new(TimeQuality::new(0), 0),
    )
    .unwrap();

    let parsed = parse_config_frame(&bin, FrameType::Cfg2, "CFG-2").unwrap();

    assert_eq!(parsed.pmu_configs.len(), 1);
    let pmu = &parsed.pmu_configs[0];

    assert_eq!(pmu.digital_count, 2);
    assert_eq!(pmu.digital_units.len(), 2);

    assert_eq!(pmu.digital_units[0].normal_status, 0xFF00);
    assert_eq!(pmu.digital_units[0].valid_bits, 0x00FF);
    assert_eq!(pmu.digital_units[1].normal_status, 0x0001);
    assert_eq!(pmu.digital_units[1].valid_bits, 0xFFFE);
}

#[test]
fn test_digunit_backward_compatibility() {
    let pmu = PmuConfigBuilder::new()
        .stn("TEST")
        .idcode(1)
        .format_flags(FormatFlags::new(
            PhasorNotation::Polar,
            DataType::Float32,
            DataType::Float32,
            DataType::Float32,
        ))
        .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 0)])
        .digital_count(1)
        .nominal_freq(NominalFreq::Hz60)
        .config_count(1)
        .build()
        .unwrap();

    let cfg = ConfigFrame2::new(1000000, vec![pmu], 120);
    let bin = write_config_frame(
        &cfg,
        FrameType::Cfg2,
        1,
        1234567890,
        FracSec::new(TimeQuality::new(0), 0),
    )
    .unwrap();

    let parsed = parse_config_frame(&bin, FrameType::Cfg2, "CFG-2").unwrap();

    assert_eq!(parsed.pmu_configs.len(), 1);
    let pmu = &parsed.pmu_configs[0];

    assert_eq!(pmu.digital_count, 1);
    assert_eq!(pmu.digital_units.len(), 1);

    assert_eq!(pmu.digital_units[0].normal_status, 0x0000);
    assert_eq!(pmu.digital_units[0].valid_bits, 0xFFFF);
}

#[test]
fn test_digunit_zero_count() {
    let pmu = PmuConfigBuilder::new()
        .stn("TEST")
        .idcode(1)
        .format_flags(FormatFlags::new(
            PhasorNotation::Polar,
            DataType::Float32,
            DataType::Float32,
            DataType::Float32,
        ))
        .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 0)])
        .digital_count(0)
        .nominal_freq(NominalFreq::Hz60)
        .config_count(1)
        .build()
        .unwrap();

    let cfg = ConfigFrame2::new(1000000, vec![pmu], 120);
    let bin = write_config_frame(
        &cfg,
        FrameType::Cfg2,
        1,
        1234567890,
        FracSec::new(TimeQuality::new(0), 0),
    )
    .unwrap();

    let parsed = parse_config_frame(&bin, FrameType::Cfg2, "CFG-2").unwrap();

    assert_eq!(parsed.pmu_configs.len(), 1);
    let pmu = &parsed.pmu_configs[0];

    assert_eq!(pmu.digital_count, 0);
    assert!(pmu.digital_units.is_empty());
}

#[test]
fn test_digunit_mismatched_count_error() {
    let result = PmuConfigBuilder::new()
        .stn("TEST")
        .idcode(1)
        .format_flags(FormatFlags::new(
            PhasorNotation::Polar,
            DataType::Float32,
            DataType::Float32,
            DataType::Float32,
        ))
        .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 0)])
        .digital_count(2)
        .digital_units(vec![DigUnit::new(0x0000, 0xFFFF)])
        .nominal_freq(NominalFreq::Hz60)
        .config_count(1)
        .build();

    assert!(result.is_err());
}
