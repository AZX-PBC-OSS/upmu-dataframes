use upmu_dataframes::ConvertConfig;
use upmu_dataframes::c37118::parser::parse_stream;
use upmu_dataframes::c37118::types::phasor::PhasorData;
use upmu_dataframes::convert_lbnl_to_c37118;
use upmu_dataframes::test_helpers::test_csv_path;

#[test]
fn test_end_to_end_parse_lbnl_csv() {
    let config = ConvertConfig::default();
    let binary = convert_lbnl_to_c37118(&test_csv_path(), config).unwrap();

    let (cfg, data_frames) = parse_stream(&binary).unwrap();

    assert_eq!(cfg.idcode, 1);
    assert!(!cfg.pmu_configs.is_empty());
    assert!(!data_frames.is_empty());
}

#[test]
fn test_first_frame_is_cfg2() {
    let config = ConvertConfig::default();
    let binary = convert_lbnl_to_c37118(&test_csv_path(), config).unwrap();

    let (cfg, data_frames) = parse_stream(&binary).unwrap();

    assert_eq!(cfg.idcode, 1);
    assert_eq!(cfg.pmu_configs.len(), 1);
    assert!(!data_frames.is_empty());
}

#[test]
fn test_all_crcs_pass() {
    use upmu_dataframes::c37118::parser::parse_stream_with_stats;

    let config = ConvertConfig::default();
    let binary = convert_lbnl_to_c37118(&test_csv_path(), config).unwrap();

    let (_, _, stats) = parse_stream_with_stats(&binary).unwrap();

    assert_eq!(stats.cfg2_count, 1);
    assert!(stats.data_frame_count > 0);
}

#[test]
fn test_frame_count_matches_csv_rows() {
    use upmu_dataframes::csv_input::lbnl::read_lbnl_csv;

    let config = ConvertConfig::default();
    let csv_path = test_csv_path();
    let records = read_lbnl_csv(&csv_path).unwrap();
    let csv_row_count = records.len();

    let binary = convert_lbnl_to_c37118(&csv_path, config).unwrap();

    let (_cfg, data_frames) = parse_stream(&binary).unwrap();

    let expected_data_frames = csv_row_count;
    assert_eq!(
        data_frames.len(),
        expected_data_frames,
        "frame count should equal CSV row count"
    );
}

#[test]
fn test_timestamps_monotonically_increasing() {
    let config = ConvertConfig::default();
    let binary = convert_lbnl_to_c37118(&test_csv_path(), config).unwrap();

    let (_, data_frames) = parse_stream(&binary).unwrap();

    let mut prev_soc = 0u32;
    let mut prev_fracsec = 0u32;

    for df in &data_frames {
        let time_increased = df.soc > prev_soc || (df.soc == prev_soc && df.fracsec > prev_fracsec);
        assert!(
            time_increased,
            "timestamp should increase: prev={}.{}, curr={}.{}",
            prev_soc, prev_fracsec, df.soc, df.fracsec
        );
        prev_soc = df.soc;
        prev_fracsec = df.fracsec;
    }
}

#[test]
fn test_8_phasors_per_data_frame() {
    let config = ConvertConfig::default();
    let binary = convert_lbnl_to_c37118(&test_csv_path(), config).unwrap();

    let (_, data_frames) = parse_stream(&binary).unwrap();

    for df in &data_frames {
        assert_eq!(
            df.pmu_data[0].phasors.len(),
            8,
            "should have 8 phasors (4V + 4I including positive sequence)"
        );
    }
}

#[test]
fn test_physical_ranges_valid() {
    let config = ConvertConfig::default();
    let binary = convert_lbnl_to_c37118(&test_csv_path(), config).unwrap();

    let (_, data_frames) = parse_stream(&binary).unwrap();

    for df in &data_frames {
        for pmu in &df.pmu_data {
            for phasor in &pmu.phasors {
                match phasor {
                    PhasorData::Polar(p) => {
                        let is_voltage = matches!(
                            pmu.phasors.iter().position(|x| std::ptr::eq(x, phasor)),
                            Some(i) if i < 4
                        );
                        if is_voltage {
                            assert!(
                                p.magnitude >= 100.0 && p.magnitude <= 500.0,
                                "voltage magnitude should be 100-500 Vrms, got {}",
                                p.magnitude
                            );
                        } else {
                            assert!(
                                p.magnitude >= 0.0 && p.magnitude <= 1000.0,
                                "current magnitude should be 0-1000 Arms, got {}",
                                p.magnitude
                            );
                        }
                    }
                    PhasorData::Rectangular(_) => {}
                }
            }
        }
    }
}

#[test]
fn test_freq_and_dfreq_present_and_finite() {
    let config = ConvertConfig::default();
    let binary = convert_lbnl_to_c37118(&test_csv_path(), config).unwrap();

    let (_, data_frames) = parse_stream(&binary).unwrap();

    for df in &data_frames {
        let pmu = &df.pmu_data[0];
        assert!(pmu.freq_deviation.is_finite(), "FREQ should be finite");
        assert!(pmu.dfreq.is_finite(), "DFREQ should be finite");
    }
}
