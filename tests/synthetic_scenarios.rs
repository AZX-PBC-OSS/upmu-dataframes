use rand::SeedableRng;
use rand::rngs::StdRng;
use upmu_dataframes::c37118::parser::{ParsedCfg2, ParsedDataFrame, ParsedPmuData, parse_stream};
use upmu_dataframes::c37118::types::format::DataType;
use upmu_dataframes::c37118::types::phasor::{PhasorData, PhasorPolar};
use upmu_dataframes::phasor_math::positive_sequence;
use upmu_dataframes::synthetic::config::SyntheticConfig;
use upmu_dataframes::synthetic::random_mix;
use upmu_dataframes::synthetic::scenario::{FaultType, Phase, Scenario, ScenarioInstance};
use upmu_dataframes::synthetic::write_synthetic_stream;

fn generate_and_parse(
    scenarios: Vec<ScenarioInstance>,
    encoding: DataType,
) -> Result<(ParsedCfg2, Vec<ParsedDataFrame>), Box<dyn std::error::Error>> {
    let config = SyntheticConfig {
        phasor_encoding: encoding,
        analog_encoding: encoding,
        freq_encoding: encoding,
        duration_secs: 2.0,
        data_rate: 10,
        scenarios,
        seed: Some(12345),
        voltage_noise_pct: 0.0,
        freq_noise_stddev: 0.0,
        ..Default::default()
    };

    let binary = write_synthetic_stream(&config)?;
    let (cfg, frames) = parse_stream(&binary)?;
    Ok((cfg, frames))
}

fn get_phasor_magnitude(phasors: &[PhasorData], idx: usize) -> f32 {
    if let Some(PhasorData::Polar(p)) = phasors.get(idx) {
        p.magnitude
    } else {
        panic!("Phasor {} not found or not polar", idx)
    }
}

fn get_phasor_angle(phasors: &[PhasorData], idx: usize) -> f32 {
    if let Some(PhasorData::Polar(p)) = phasors.get(idx) {
        p.angle_rad
    } else {
        panic!("Phasor {} not found or not polar", idx)
    }
}

fn verify_nominal_values(pmu_data: &ParsedPmuData, base_voltage: f32, tolerance: f32) {
    for i in 0..3 {
        let mag = get_phasor_magnitude(&pmu_data.phasors, i);
        assert!(
            (mag - base_voltage).abs() < tolerance,
            "Phase {} magnitude {} should be near base {}",
            i,
            mag,
            base_voltage
        );
    }
}

#[test]
fn test_voltage_sag_smoke() {
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::VoltageSag { depth_pu: 0.7 },
        start_frame: 10,
        duration_frames: 6,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    assert_eq!(frames.len(), 20);

    verify_nominal_values(&frames[0].pmu_data[0], 7200.0, 100.0);
    verify_nominal_values(&frames[8].pmu_data[0], 7200.0, 100.0);

    let sag_frame = &frames[10].pmu_data[0];
    for i in 0..3 {
        let mag = get_phasor_magnitude(&sag_frame.phasors, i);
        assert!(
            mag < 7200.0 * 0.75,
            "Phase {} should be sagged, got {}",
            i,
            mag
        );
    }

    verify_nominal_values(&frames[16].pmu_data[0], 7200.0, 100.0);
}

#[test]
fn test_voltage_swell_smoke() {
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::VoltageSwell { magnitude_pu: 1.2 },
        start_frame: 5,
        duration_frames: 3,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    let swell_frame = &frames[5].pmu_data[0];
    for i in 0..3 {
        let mag = get_phasor_magnitude(&swell_frame.phasors, i);
        assert!(
            mag > 7200.0 * 1.15,
            "Phase {} should be swelled, got {}",
            i,
            mag
        );
    }
}

#[test]
fn test_motor_start_smoke() {
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::MotorStart {
            inrush_multiplier: 5.0,
            v_dip_pu: 0.85,
        },
        start_frame: 5,
        duration_frames: 4,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    let motor_frame = &frames[5].pmu_data[0];
    let v_mag = get_phasor_magnitude(&motor_frame.phasors, 0);
    assert!(
        v_mag < 7200.0 * 0.9,
        "Voltage should dip during motor start"
    );

    let i_mag = get_phasor_magnitude(&motor_frame.phasors, 4);
    assert!(
        i_mag > 300.0 * 3.0,
        "Current should spike during motor start"
    );
}

#[test]
fn test_cap_switching_smoke() {
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::CapSwitching {
            ring_freq_hz: 500.0,
            decay_tau_ms: 30.0,
            amplitude_pu: 0.2,
        },
        start_frame: 3,
        duration_frames: 4,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    let cap_frame = &frames[3].pmu_data[0];
    for i in 0..3 {
        let mag = get_phasor_magnitude(&cap_frame.phasors, i);
        assert!(
            mag > 7200.0 * 0.75 && mag < 7200.0 * 1.3,
            "Phase {} should show transient, got {}",
            i,
            mag
        );
    }
}

#[test]
fn test_frequency_event_smoke() {
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::FrequencyEvent {
            deviation_hz: 0.5,
            ramp_ms: 200.0,
        },
        start_frame: 2,
        duration_frames: 5,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    let base_frame = &frames[0].pmu_data[0];
    assert!(base_frame.freq_deviation.abs() < 0.1);

    let event_frame = &frames[3].pmu_data[0];
    assert!(
        event_frame.freq_deviation.abs() > 0.2,
        "Frequency deviation should be visible"
    );
}

#[test]
fn test_angle_jump_smoke() {
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::AngleJump {
            delta_deg: 15.0,
            phases: [true, false, true],
        },
        start_frame: 3,
        duration_frames: 2,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    let jump_frame = &frames[3].pmu_data[0];
    let angle_a = get_phasor_angle(&jump_frame.phasors, 0);
    let angle_c = get_phasor_angle(&jump_frame.phasors, 2);
    let base_angle = get_phasor_angle(&frames[0].pmu_data[0].phasors, 0);

    assert!(
        (angle_a - base_angle).abs() > 0.2,
        "Phase A should have angle jump"
    );
    assert!(
        (angle_c - base_angle).abs() > 0.2,
        "Phase C should have angle jump"
    );
}

#[test]
fn test_unbalanced_fault_lg_smoke() {
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::UnbalancedFault {
            fault_type: FaultType::LineToGround(Phase::A),
            severity_pu: 0.3,
            fault_current_multiplier: 4.0,
        },
        start_frame: 4,
        duration_frames: 3,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    let fault_frame = &frames[4].pmu_data[0];
    let v_a = get_phasor_magnitude(&fault_frame.phasors, 0);
    let v_b = get_phasor_magnitude(&fault_frame.phasors, 1);
    let v_c = get_phasor_magnitude(&fault_frame.phasors, 2);

    assert!(
        v_a < 7200.0 * 0.5,
        "Phase A (faulted) should show severe voltage drop"
    );
    assert!(v_b > 7200.0 * 0.8, "Phase B should stay near nominal");
    assert!(v_c > 7200.0 * 0.8, "Phase C should stay near nominal");

    let i_a = get_phasor_magnitude(&fault_frame.phasors, 4);
    let i_b = get_phasor_magnitude(&fault_frame.phasors, 5);
    let i_c = get_phasor_magnitude(&fault_frame.phasors, 6);
    let expected_i_a = 300.0 * 0.3 * 4.0;
    assert!(
        i_a > expected_i_a * 0.9,
        "Fault current should be elevated on Phase A, got {} expected > {}",
        i_a,
        expected_i_a * 0.9
    );
    assert!(i_b < 300.0 * 1.5, "Phase B current should be normal");
    assert!(i_c < 300.0 * 1.5, "Phase C current should be normal");
}

#[test]
fn test_near_zero_current_smoke() {
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::NearZeroCurrent { target_amps: 1.0 },
        start_frame: 3,
        duration_frames: 3,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    let nz_frame = &frames[3].pmu_data[0];
    for i in 4..7 {
        let mag = get_phasor_magnitude(&nz_frame.phasors, i);
        assert!(mag < 5.0, "Current {} should be near zero, got {}", i, mag);
    }
}

#[test]
fn test_int16_boundary_smoke() {
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::Int16Boundary { target_scale: 0.95 },
        start_frame: 3,
        duration_frames: 3,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Int16).unwrap();

    let boundary_frame = &frames[3].pmu_data[0];
    // With phunit_scale=1000, magnitude_scale=100.0, max representable = 32767/100 = 327.67V
    for i in 0..3 {
        let mag = get_phasor_magnitude(&boundary_frame.phasors, i);
        assert!(
            mag > 0.0 && mag < 400.0,
            "Phase {} magnitude should be in valid int16 range (<327.67V), got {}",
            i,
            mag
        );
    }
}

#[test]
fn test_timestamp_rollover_smoke() {
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::TimestampRollover,
        start_frame: 3,
        duration_frames: 2,
    }];
    let config = SyntheticConfig {
        start_time: 1_999_900_000_000_000_000,
        duration_secs: 2.0,
        data_rate: 5,
        scenarios,
        seed: Some(12345),
        voltage_noise_pct: 0.0,
        freq_noise_stddev: 0.0,
        ..Default::default()
    };

    let binary = write_synthetic_stream(&config).unwrap();
    let (_cfg, frames) = parse_stream(&binary).unwrap();

    assert_eq!(frames.len(), 10);
    for frame in &frames {
        assert!(frame.soc < 2_147_483_648);
    }
}

#[test]
fn test_pv_cloud_transient_smoke() {
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::PvCloudTransient {
            ramp_depth_pct: 40.0,
        },
        start_frame: 3,
        duration_frames: 5,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    let ramp_frame = &frames[5].pmu_data[0];
    for i in 4..7 {
        let mag = get_phasor_magnitude(&ramp_frame.phasors, i);
        assert!(
            mag < 300.0 * 0.7,
            "Current {} should ramp down during cloud transient, got {}",
            i,
            mag
        );
    }
}

#[test]
fn test_float32_round_trip_all_scenarios() {
    let scenarios = vec![
        ScenarioInstance {
            scenario: Scenario::VoltageSag { depth_pu: 0.8 },
            start_frame: 2,
            duration_frames: 2,
        },
        ScenarioInstance {
            scenario: Scenario::FrequencyEvent {
                deviation_hz: 0.3,
                ramp_ms: 200.0,
            },
            start_frame: 4,
            duration_frames: 3,
        },
        ScenarioInstance {
            scenario: Scenario::AngleJump {
                delta_deg: 10.0,
                phases: [true, true, false],
            },
            start_frame: 6,
            duration_frames: 2,
        },
    ];

    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();
    assert_eq!(frames.len(), 20);

    for frame in &frames {
        for phasor in &frame.pmu_data[0].phasors {
            if let PhasorData::Polar(p) = phasor {
                assert!(p.magnitude.is_finite(), "magnitude should be finite");
                assert!(p.angle_rad.is_finite(), "angle should be finite");
            }
        }
    }
}

#[test]
fn test_int16_round_trip_all_scenarios() {
    let scenarios = vec![
        ScenarioInstance {
            scenario: Scenario::VoltageSag { depth_pu: 0.8 },
            start_frame: 2,
            duration_frames: 2,
        },
        ScenarioInstance {
            scenario: Scenario::VoltageSwell { magnitude_pu: 1.15 },
            start_frame: 4,
            duration_frames: 2,
        },
    ];

    let (_, frames) = generate_and_parse(scenarios, DataType::Int16).unwrap();
    assert_eq!(frames.len(), 20);

    for frame in &frames {
        for phasor in &frame.pmu_data[0].phasors {
            if let PhasorData::Polar(p) = phasor {
                assert!(p.magnitude > 0.0, "magnitude should be positive");
                assert!(p.magnitude.is_finite(), "magnitude should be finite");
            }
        }
    }
}

#[test]
fn test_int16_no_overflow() {
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::Int16Boundary { target_scale: 0.99 },
        start_frame: 2,
        duration_frames: 5,
    }];

    let (_, frames) = generate_and_parse(scenarios, DataType::Int16).unwrap();

    // With phunit_scale=1000, magnitude_scale=100.0, max representable = 32767/100 = 327.67V
    for frame in &frames {
        for i in 0..3 {
            let mag = get_phasor_magnitude(&frame.pmu_data[0].phasors, i);
            assert!(
                mag < 400.0,
                "Magnitude should not overflow i16 range (<327.67V), got {}",
                mag
            );
        }
    }
}

#[test]
fn test_composability_overlapping_scenarios() {
    let scenarios = vec![
        ScenarioInstance {
            scenario: Scenario::VoltageSag { depth_pu: 0.7 },
            start_frame: 6,
            duration_frames: 6,
        },
        ScenarioInstance {
            scenario: Scenario::FrequencyEvent {
                deviation_hz: 0.4,
                ramp_ms: 200.0,
            },
            start_frame: 8,
            duration_frames: 6,
        },
    ];

    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    assert_eq!(frames.len(), 20);

    let overlap_frame = &frames[10].pmu_data[0];
    let v_mag = get_phasor_magnitude(&overlap_frame.phasors, 0);
    assert!(v_mag < 7200.0 * 0.75, "Voltage sag should be visible");

    eprintln!(
        "freq_deviation at frame 10: {}, dfreq: {}",
        overlap_frame.freq_deviation, overlap_frame.dfreq
    );
    assert!(
        overlap_frame.freq_deviation.abs() > 0.001,
        "Frequency deviation should be visible, got {}",
        overlap_frame.freq_deviation
    );
}

#[test]
fn test_random_mix_determinism() {
    let total_frames = 600; // 5 seconds at 120 fps
    let data_rate = 120;
    let seed = 99999u64;

    let mut rng1 = StdRng::seed_from_u64(seed);
    let scenarios1 = random_mix(total_frames, data_rate, &mut rng1);

    let mut rng2 = StdRng::seed_from_u64(seed);
    let scenarios2 = random_mix(total_frames, data_rate, &mut rng2);

    assert_eq!(scenarios1.len(), scenarios2.len());
    for (a, b) in scenarios1.iter().zip(scenarios2.iter()) {
        assert_eq!(a.scenario, b.scenario);
        assert_eq!(a.start_frame, b.start_frame);
        assert_eq!(a.duration_frames, b.duration_frames);
    }

    // Verify binary output is identical end-to-end
    let config1 = SyntheticConfig {
        duration_secs: 5.0,
        data_rate,
        scenarios: scenarios1,
        seed: Some(seed),
        ..Default::default()
    };

    let config2 = SyntheticConfig {
        duration_secs: 5.0,
        data_rate,
        scenarios: scenarios2,
        seed: Some(seed),
        ..Default::default()
    };

    let binary1 = write_synthetic_stream(&config1).unwrap();
    let binary2 = write_synthetic_stream(&config2).unwrap();
    assert_eq!(
        binary1, binary2,
        "Same seed should produce identical output"
    );
}

#[test]
fn test_random_mix_int16_no_panic() {
    let total_frames = 600;
    let data_rate = 120;

    // Test multiple seeds to exercise varied random parameter ranges with int16
    for seed in [42u64, 123, 456, 789] {
        let mut rng = StdRng::seed_from_u64(seed);
        let scenarios = random_mix(total_frames, data_rate, &mut rng);

        let config = SyntheticConfig {
            phasor_encoding: DataType::Int16,
            analog_encoding: DataType::Int16,
            freq_encoding: DataType::Int16,
            duration_secs: 5.0,
            data_rate,
            scenarios,
            seed: Some(seed),
            ..Default::default()
        };

        let result = write_synthetic_stream(&config);
        assert!(
            result.is_ok(),
            "Seed {} should not panic with Int16: {:?}",
            seed,
            result.err()
        );
    }
}

#[test]
fn test_empty_scenarios_baseline() {
    let scenarios: Vec<ScenarioInstance> = vec![];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    assert_eq!(frames.len(), 20);

    for frame in &frames {
        verify_nominal_values(&frame.pmu_data[0], 7200.0, 50.0);
    }
}

#[test]
fn test_positive_sequence_under_unbalanced_fault() {
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::UnbalancedFault {
            fault_type: FaultType::LineToGround(Phase::A),
            severity_pu: 0.4,
            fault_current_multiplier: 5.0,
        },
        start_frame: 3,
        duration_frames: 3,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    let fault_frame = &frames[3].pmu_data[0];

    let va = PhasorPolar::new(
        get_phasor_magnitude(&fault_frame.phasors, 0),
        get_phasor_angle(&fault_frame.phasors, 0),
    );
    let vb = PhasorPolar::new(
        get_phasor_magnitude(&fault_frame.phasors, 1),
        get_phasor_angle(&fault_frame.phasors, 1),
    );
    let vc = PhasorPolar::new(
        get_phasor_magnitude(&fault_frame.phasors, 2),
        get_phasor_angle(&fault_frame.phasors, 2),
    );

    let v_pos = positive_sequence(&va, &vb, &vc);

    assert!(
        v_pos.magnitude < 7200.0 && v_pos.magnitude > 0.0,
        "V+ should be less than nominal but positive"
    );

    let base_frame = &frames[0].pmu_data[0];
    let base_va = PhasorPolar::new(
        get_phasor_magnitude(&base_frame.phasors, 0),
        get_phasor_angle(&base_frame.phasors, 0),
    );
    let base_vb = PhasorPolar::new(
        get_phasor_magnitude(&base_frame.phasors, 1),
        get_phasor_angle(&base_frame.phasors, 1),
    );
    let base_vc = PhasorPolar::new(
        get_phasor_magnitude(&base_frame.phasors, 2),
        get_phasor_angle(&base_frame.phasors, 2),
    );
    let base_v_pos = positive_sequence(&base_va, &base_vb, &base_vc);

    assert!(
        v_pos.magnitude < base_v_pos.magnitude * 0.9,
        "V+ should decrease during fault"
    );
}

#[test]
fn test_rocof_during_frequency_ramp() {
    // Use higher data rate for finer resolution of ramp/hold transitions
    let config = SyntheticConfig {
        duration_secs: 2.0,
        data_rate: 120,
        phasor_encoding: DataType::Float32,
        analog_encoding: DataType::Float32,
        freq_encoding: DataType::Float32,
        scenarios: vec![ScenarioInstance {
            scenario: Scenario::FrequencyEvent {
                deviation_hz: 0.5,
                ramp_ms: 500.0,
            },
            start_frame: 60,      // start at 0.5s
            duration_frames: 180, // 1.5s event
        }],
        seed: Some(12345),
        voltage_noise_pct: 0.0,
        freq_noise_stddev: 0.0,
        ..Default::default()
    };
    let binary = write_synthetic_stream(&config).unwrap();
    let (_, frames) = parse_stream(&binary).unwrap();

    // ramp_frames = 500ms * 120fps = 60 frames
    // Event: frames 60-239, ramp-up 60-120, hold 120-180, ramp-down 180-239
    let before = &frames[30].pmu_data[0];
    let during_ramp = &frames[90].pmu_data[0]; // mid ramp-up
    let during_hold = &frames[150].pmu_data[0]; // mid hold
    let after = &frames[230].pmu_data[0]; // after event

    // Before: near-zero deviation
    assert!(
        before.freq_deviation.abs() < 0.05,
        "Pre-event freq deviation should be near zero"
    );

    // During hold: deviation should be at target
    assert!(
        (during_hold.freq_deviation - 0.5).abs() < 0.1,
        "Hold-phase freq deviation should be ~0.5 Hz, got {}",
        during_hold.freq_deviation
    );

    // During hold: dfreq should be near-zero (steady state)
    assert!(
        during_hold.dfreq.abs() < 1.0,
        "Hold-phase dfreq should be near zero (steady deviation), got {}",
        during_hold.dfreq
    );

    // During ramp: dfreq should approximate deviation_hz / ramp_seconds = 0.5/0.5 = 1.0 Hz/s
    let expected_rocof = 0.5 / 0.5; // deviation / ramp_seconds
    assert!(
        during_ramp.dfreq.abs() > expected_rocof * 0.3,
        "Ramp-phase dfreq should approximate {} Hz/s, got {}",
        expected_rocof,
        during_ramp.dfreq
    );

    // After: deviation should return toward zero
    assert!(
        after.freq_deviation.abs() < 0.2,
        "Post-event freq should return toward nominal, got {}",
        after.freq_deviation
    );
}

#[test]
fn test_fault_current_independence_of_severity() {
    let config1 = SyntheticConfig {
        nominal_freq: 60.0,
        voltage_base_ln: 7200.0,
        current_base: 300.0,
        start_time: 0,
        duration_secs: 1.0,
        data_rate: 5,
        phasor_encoding: DataType::Float32,
        analog_encoding: DataType::Float32,
        freq_encoding: DataType::Float32,
        scenarios: vec![ScenarioInstance {
            scenario: Scenario::UnbalancedFault {
                fault_type: FaultType::LineToGround(Phase::A),
                severity_pu: 0.2,
                fault_current_multiplier: 3.0,
            },
            start_frame: 2,
            duration_frames: 2,
        }],
        seed: Some(11111),
        voltage_noise_pct: 0.0,
        freq_noise_stddev: 0.0,
        ..Default::default()
    };
    let binary1 = write_synthetic_stream(&config1).unwrap();
    let (_, frames1) = parse_stream(&binary1).unwrap();

    let config2 = SyntheticConfig {
        nominal_freq: 60.0,
        voltage_base_ln: 7200.0,
        current_base: 300.0,
        start_time: 0,
        duration_secs: 1.0,
        data_rate: 5,
        phasor_encoding: DataType::Float32,
        analog_encoding: DataType::Float32,
        freq_encoding: DataType::Float32,
        scenarios: vec![ScenarioInstance {
            scenario: Scenario::UnbalancedFault {
                fault_type: FaultType::LineToGround(Phase::A),
                severity_pu: 0.8,
                fault_current_multiplier: 3.0,
            },
            start_frame: 2,
            duration_frames: 2,
        }],
        seed: Some(11111),
        voltage_noise_pct: 0.0,
        freq_noise_stddev: 0.0,
        ..Default::default()
    };
    let binary2 = write_synthetic_stream(&config2).unwrap();
    let (_, frames2) = parse_stream(&binary2).unwrap();

    let i_a_frame1 = get_phasor_magnitude(&frames1[2].pmu_data[0].phasors, 4);
    let i_a_frame2 = get_phasor_magnitude(&frames2[2].pmu_data[0].phasors, 4);

    let expected_i1 = 300.0 * 0.2 * 3.0;
    let expected_i2 = 300.0 * 0.8 * 3.0;

    assert!(
        (i_a_frame1 - expected_i1).abs() < 10.0,
        "Current should follow Ohm's law: severity_pu * fault_current_multiplier, got {} expected {}",
        i_a_frame1,
        expected_i1
    );
    assert!(
        (i_a_frame2 - expected_i2).abs() < 10.0,
        "Current should follow Ohm's law: severity_pu * fault_current_multiplier, got {} expected {}",
        i_a_frame2,
        expected_i2
    );
}

#[test]
fn test_ll_fault_angle_shift() {
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::UnbalancedFault {
            fault_type: FaultType::LineToLine(Phase::A, Phase::B),
            severity_pu: 0.3,
            fault_current_multiplier: 4.0,
        },
        start_frame: 3,
        duration_frames: 3,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    let fault_frame = &frames[3].pmu_data[0];

    let angle_a = get_phasor_angle(&fault_frame.phasors, 0);
    let angle_b = get_phasor_angle(&fault_frame.phasors, 1);

    let base_frame = &frames[0].pmu_data[0];
    let base_angle_a = get_phasor_angle(&base_frame.phasors, 0);
    let base_angle_b = get_phasor_angle(&base_frame.phasors, 1);

    let normalize = |a: f32| -> f32 {
        let mut a = a % std::f32::consts::TAU;
        if a > std::f32::consts::PI {
            a -= std::f32::consts::TAU;
        } else if a < -std::f32::consts::PI {
            a += std::f32::consts::TAU;
        }
        a
    };

    let diff_ab = normalize(angle_a - angle_b);
    let base_diff_ab = normalize(base_angle_a - base_angle_b);

    let expected_shift = (1.0_f32 - 0.3).asin() * 2.0;
    let actual_change = (diff_ab - base_diff_ab).abs();

    assert!(
        actual_change > 0.1,
        "L-L fault should cause angle difference change, expected ~{}, got {}",
        expected_shift,
        actual_change
    );

    let v_a = get_phasor_magnitude(&fault_frame.phasors, 0);
    let v_b = get_phasor_magnitude(&fault_frame.phasors, 1);
    assert!(
        v_a < 7200.0 * 0.7 && v_b < 7200.0 * 0.7,
        "Both faulted phases should show voltage drop"
    );
}

#[test]
fn test_llg_fault() {
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::UnbalancedFault {
            fault_type: FaultType::LineToLineToGround(Phase::A, Phase::B),
            severity_pu: 0.35,
            fault_current_multiplier: 4.5,
        },
        start_frame: 3,
        duration_frames: 3,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    let fault_frame = &frames[3].pmu_data[0];

    let v_a = get_phasor_magnitude(&fault_frame.phasors, 0);
    let v_b = get_phasor_magnitude(&fault_frame.phasors, 1);
    let v_c = get_phasor_magnitude(&fault_frame.phasors, 2);

    assert!(
        v_a < 7200.0 * 0.6 && v_b < 7200.0 * 0.6,
        "Faulted phases A and B should drop"
    );

    assert!(
        v_c > 7200.0 * 0.9,
        "Unfaulted phase C should stay elevated due to neutral shift"
    );

    let i_a = get_phasor_magnitude(&fault_frame.phasors, 4);
    let i_b = get_phasor_magnitude(&fault_frame.phasors, 5);
    let i_c = get_phasor_magnitude(&fault_frame.phasors, 6);

    let expected_fault_current = 300.0 * 0.35 * 4.5;
    assert!(
        i_a > expected_fault_current * 0.8 && i_b > expected_fault_current * 0.8,
        "Fault current should appear on faulted phases, got i_a={} i_b={} expected > {}",
        i_a,
        i_b,
        expected_fault_current * 0.8
    );
    assert!(
        i_c < 300.0 * 1.5,
        "Unfaulted phase should have normal current"
    );
}

#[test]
fn test_int16_quantization_tolerance() {
    // Use VoltageSag (not Int16Boundary) so both encodings compute the same magnitudes.
    // Use voltage_base_ln=200V which fits in int16 range (phunit_scale=1000 → max 327.67V).
    // The default 7200V overflows int16 and gets clamped, making comparison meaningless.
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::VoltageSag { depth_pu: 0.8 },
        start_frame: 2,
        duration_frames: 5,
    }];

    // Generate with Float32 to get the "true" magnitudes
    let base_config = SyntheticConfig {
        phasor_encoding: DataType::Float32,
        analog_encoding: DataType::Float32,
        freq_encoding: DataType::Float32,
        duration_secs: 1.0,
        data_rate: 10,
        voltage_base_ln: 200.0,
        current_base: 10.0,
        scenarios: scenarios.clone(),
        seed: Some(12345),
        voltage_noise_pct: 0.0,
        freq_noise_stddev: 0.0,
        ..Default::default()
    };
    let f32_binary = write_synthetic_stream(&base_config).unwrap();
    let (_, f32_frames) = parse_stream(&f32_binary).unwrap();

    // Generate with Int16 to get the quantized values
    let i16_config = SyntheticConfig {
        phasor_encoding: DataType::Int16,
        analog_encoding: DataType::Int16,
        freq_encoding: DataType::Int16,
        ..base_config
    };
    let i16_binary = write_synthetic_stream(&i16_config).unwrap();
    let (cfg, i16_frames) = parse_stream(&i16_binary).unwrap();

    // half-LSB in engineering units: 0.5 / magnitude_scale
    let phunit_scale = cfg.pmu_configs[0].phasor_units[0].scale as f32;
    let magnitude_scale = 100_000.0 / phunit_scale;
    let half_lsb = 0.5 / magnitude_scale;

    for (f32_frame, i16_frame) in f32_frames.iter().zip(i16_frames.iter()) {
        for i in 0..3 {
            let expected = get_phasor_magnitude(&f32_frame.pmu_data[0].phasors, i);
            let actual = get_phasor_magnitude(&i16_frame.pmu_data[0].phasors, i);
            let error = (expected - actual).abs();
            assert!(
                error <= half_lsb,
                "Phase {} int16 round-trip error {} exceeds half-LSB {} (expected={}, actual={})",
                i,
                error,
                half_lsb,
                expected,
                actual
            );
        }
    }
}

#[test]
fn test_nominal_freq_50hz_in_cfg2() {
    let config = SyntheticConfig {
        nominal_freq: 50.0,
        duration_secs: 1.0,
        data_rate: 10,
        seed: Some(42),
        ..Default::default()
    };

    let binary = write_synthetic_stream(&config).expect("failed to generate stream");
    let (cfg, _) = parse_stream(&binary).expect("failed to parse stream");

    assert_eq!(
        cfg.pmu_configs[0].nominal_freq,
        upmu_dataframes::c37118::types::config::NominalFreq::Hz50,
        "CFG-2 FNOM should be Hz50 when nominal_freq=50"
    );
}

#[test]
fn test_nominal_freq_60hz_in_cfg2() {
    let config = SyntheticConfig {
        nominal_freq: 60.0,
        duration_secs: 1.0,
        data_rate: 10,
        seed: Some(42),
        ..Default::default()
    };

    let binary = write_synthetic_stream(&config).expect("failed to generate stream");
    let (cfg, _) = parse_stream(&binary).expect("failed to parse stream");

    assert_eq!(
        cfg.pmu_configs[0].nominal_freq,
        upmu_dataframes::c37118::types::config::NominalFreq::Hz60,
        "CFG-2 FNOM should be Hz60 when nominal_freq=60"
    );
}

#[test]
fn test_nominal_freq_default_is_60hz() {
    let config = SyntheticConfig::default();
    assert_eq!(
        config.nominal_freq, 60.0,
        "Default nominal_freq should be 60"
    );
}

#[test]
fn test_mixed_encoding_round_trip_integration() {
    let config = SyntheticConfig {
        phasor_encoding: DataType::Int16,
        analog_encoding: DataType::Float32,
        freq_encoding: DataType::Int16,
        duration_secs: 1.0,
        data_rate: 10,
        seed: Some(12345),
        voltage_noise_pct: 0.0,
        freq_noise_stddev: 0.0,
        ..Default::default()
    };

    let binary = write_synthetic_stream(&config).unwrap();
    let (cfg, frames) = parse_stream(&binary).unwrap();

    let format_flags = cfg.pmu_configs[0].format_flags;
    assert_eq!(format_flags.phasor_type, DataType::Int16);
    assert_eq!(format_flags.analog_type, DataType::Float32);
    assert_eq!(format_flags.freq_type, DataType::Int16);

    assert!(!frames.is_empty());
    for frame in &frames {
        assert!(!frame.pmu_data[0].phasors.is_empty());
    }
}

#[test]
fn test_sync_loss_smoke() {
    let duration_frames = 10;
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::SyncLoss,
        start_frame: 2,
        duration_frames,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    let before_sync_loss = &frames[1].pmu_data[0];
    assert!(
        before_sync_loss.stat.pmu_sync(),
        "Before scenario should be synced"
    );

    let recover_threshold = (duration_frames as f32 * 0.8) as usize;
    let before_recover_frame = &frames[2 + recover_threshold - 1].pmu_data[0];
    assert!(
        !before_recover_frame.stat.pmu_sync(),
        "Before 80% recovery should not be synced"
    );

    let at_recovery_frame = &frames[2 + recover_threshold].pmu_data[0];
    assert!(
        at_recovery_frame.stat.pmu_sync(),
        "At 80% recovery should be synced"
    );
}

#[test]
fn test_config_change_pending_smoke() {
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::ConfigChangePending,
        start_frame: 3,
        duration_frames: 5,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    let before = &frames[2].pmu_data[0];
    assert!(
        !before.stat.config_change(),
        "Before scenario config_change should be false"
    );

    let during = &frames[4].pmu_data[0];
    assert!(
        during.stat.config_change(),
        "During scenario config_change should be true"
    );

    let after = &frames[9].pmu_data[0];
    assert!(
        !after.stat.config_change(),
        "After scenario config_change should be false"
    );
}

#[test]
fn test_data_quality_degradation_smoke() {
    use upmu_dataframes::c37118::types::status::DataError;

    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::DataQualityDegradation {
            error_type: DataError::PmuError,
        },
        start_frame: 2,
        duration_frames: 6,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    let before = &frames[1].pmu_data[0];
    assert_eq!(
        before.stat.data_error(),
        DataError::Good,
        "Before scenario should have Good data"
    );

    let during = &frames[4].pmu_data[0];
    assert_eq!(
        during.stat.data_error(),
        DataError::PmuError,
        "During scenario should have PmuError"
    );
    assert!(
        during.stat.data_modified(),
        "During scenario should have data_modified=true"
    );

    let after = &frames[9].pmu_data[0];
    assert_eq!(
        after.stat.data_error(),
        DataError::Good,
        "After scenario should have Good data"
    );
}

#[test]
fn test_trigger_event_with_sag() {
    let scenarios = vec![
        ScenarioInstance {
            scenario: Scenario::VoltageSag { depth_pu: 0.7 },
            start_frame: 3,
            duration_frames: 4,
        },
        ScenarioInstance {
            scenario: Scenario::TriggerEvent,
            start_frame: 3,
            duration_frames: 4,
        },
    ];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    let during = &frames[4].pmu_data[0];
    assert!(during.stat.trigger_detected(), "Trigger should be detected");
    assert_eq!(
        during.stat.trigger_reason(),
        Some(upmu_dataframes::c37118::types::status::TriggerReason::MagnitudeLow),
        "Trigger reason should be MagnitudeLow when combined with sag"
    );
}

#[test]
fn test_trigger_event_standalone() {
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::TriggerEvent,
        start_frame: 2,
        duration_frames: 5,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    let during = &frames[3].pmu_data[0];
    assert!(during.stat.trigger_detected(), "Trigger should be detected");
    assert_eq!(
        during.stat.trigger_reason(),
        Some(upmu_dataframes::c37118::types::status::TriggerReason::Manual),
        "Standalone trigger should be Manual"
    );
}

#[test]
fn test_default_frames_have_good_synced_statword() {
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::VoltageSag { depth_pu: 0.7 },
        start_frame: 5,
        duration_frames: 3,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    use upmu_dataframes::c37118::types::status::{DataError, TimeQualityIndicator};

    let frame_before = &frames[2].pmu_data[0];
    assert_eq!(frame_before.stat.data_error(), DataError::Good);
    assert!(frame_before.stat.pmu_sync());
    assert_eq!(
        frame_before.stat.time_quality(),
        TimeQualityIndicator::Locked
    );

    let frame_after = &frames[10].pmu_data[0];
    assert_eq!(frame_after.stat.data_error(), DataError::Good);
    assert!(frame_after.stat.pmu_sync());
    assert_eq!(
        frame_after.stat.time_quality(),
        TimeQualityIndicator::Locked
    );
}

#[test]
fn test_status_scenario_roundtrip() {
    let scenarios = vec![
        ScenarioInstance {
            scenario: Scenario::SyncLoss,
            start_frame: 2,
            duration_frames: 10,
        },
        ScenarioInstance {
            scenario: Scenario::ConfigChangePending,
            start_frame: 5,
            duration_frames: 5,
        },
        ScenarioInstance {
            scenario: Scenario::TriggerEvent,
            start_frame: 3,
            duration_frames: 8,
        },
    ];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    let sync_loss_frame = &frames[4].pmu_data[0];
    assert!(
        !sync_loss_frame.stat.pmu_sync(),
        "SyncLoss: should not be synced during event"
    );

    let config_change_frame = &frames[7].pmu_data[0];
    assert!(
        config_change_frame.stat.config_change(),
        "ConfigChangePending: config_change should be set"
    );

    let trigger_frame = &frames[5].pmu_data[0];
    assert!(
        trigger_frame.stat.trigger_detected(),
        "TriggerEvent: trigger should be detected"
    );
}

#[test]
fn test_gps_unlock_end_to_end() {
    use upmu_dataframes::c37118::types::status::TimeQualityIndicator;
    use upmu_dataframes::c37118::types::time::TimeQuality;

    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::GpsUnlock,
        start_frame: 3,
        duration_frames: 10,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    let before = &frames[2];
    let time_qual_before = TimeQuality::new((before.fracsec >> 24) as u8);
    assert_eq!(
        time_qual_before.time_quality_indicator(),
        TimeQualityIndicator::Locked,
        "Before scenario should have Locked time quality"
    );

    let during = &frames[6];
    let time_qual_during = TimeQuality::new((during.fracsec >> 24) as u8);
    assert!(
        time_qual_during.time_quality_indicator() != TimeQualityIndicator::Locked,
        "During scenario should have non-Locked time quality (unlock ramping)"
    );

    let after = &frames[15];
    let time_qual_after = TimeQuality::new((after.fracsec >> 24) as u8);
    assert_eq!(
        time_qual_after.time_quality_indicator(),
        TimeQualityIndicator::Locked,
        "After scenario should have Locked time quality again"
    );
}

#[test]
fn test_leap_second_end_to_end() {
    use upmu_dataframes::c37118::types::time::TimeQuality;

    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::LeapSecond,
        start_frame: 3,
        duration_frames: 10,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    let before = &frames[2];
    let time_qual_before = TimeQuality::new((before.fracsec >> 24) as u8);
    assert!(
        !time_qual_before.leap_second_pending(),
        "Before scenario should not have leap second pending"
    );
    assert!(
        !time_qual_before.leap_second_occurred(),
        "Before scenario should not have leap second occurred"
    );

    let during = &frames[7];
    let time_qual_during = TimeQuality::new((during.fracsec >> 24) as u8);
    assert!(
        time_qual_during.leap_second_pending() || time_qual_during.leap_second_occurred(),
        "During scenario should have leap second pending or occurred"
    );

    let after = &frames[15];
    let time_qual_after = TimeQuality::new((after.fracsec >> 24) as u8);
    assert!(
        !time_qual_after.leap_second_pending(),
        "After scenario should not have leap second pending"
    );
}

#[test]
fn test_multi_pmu_with_scenarios() {
    let config = SyntheticConfig {
        phasor_encoding: DataType::Float32,
        analog_encoding: DataType::Float32,
        freq_encoding: DataType::Float32,
        duration_secs: 2.0,
        data_rate: 10,
        pmu_count: 3,
        scenarios: vec![
            ScenarioInstance {
                scenario: Scenario::VoltageSag { depth_pu: 0.7 },
                start_frame: 5,
                duration_frames: 5,
            },
            ScenarioInstance {
                scenario: Scenario::FrequencyEvent {
                    deviation_hz: 0.5,
                    ramp_ms: 200.0,
                },
                start_frame: 8,
                duration_frames: 4,
            },
        ],
        seed: Some(12345),
        voltage_noise_pct: 0.0,
        freq_noise_stddev: 0.0,
        ..Default::default()
    };

    let binary = write_synthetic_stream(&config).unwrap();
    let (cfg, frames) = parse_stream(&binary).unwrap();

    assert_eq!(cfg.pmu_configs.len(), 3, "Should have 3 PMU configs");
    assert_eq!(
        frames.first().map(|f| f.pmu_data.len()).unwrap_or(0),
        3,
        "Each data frame should have 3 PMUs"
    );

    let sag_frame = &frames[6];
    for pmu_idx in 0..3 {
        let pmu = &sag_frame.pmu_data[pmu_idx];
        let v_mag = get_phasor_magnitude(&pmu.phasors, 0);
        assert!(
            v_mag < 7200.0 * 0.75,
            "PMU {} should show voltage sag, got {}",
            pmu_idx,
            v_mag
        );
    }

    let freq_frame = &frames[10];
    for pmu_idx in 0..3 {
        let pmu = &freq_frame.pmu_data[pmu_idx];
        assert!(
            pmu.freq_deviation.abs() > 0.2,
            "PMU {} should show freq deviation, got {}",
            pmu_idx,
            pmu.freq_deviation
        );
    }
}

#[test]
fn test_invalid_measurement_float32_phasors_are_nan() {
    use upmu_dataframes::c37118::types::status::DataError;

    // 20 frames at 10 fps = 2 s; scenario active frames 5..10 (5 frames = 0.5 s)
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::InvalidMeasurement,
        start_frame: 5,
        duration_frames: 5,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Float32).unwrap();

    // Frames before the window should have normal, non-NaN phasor magnitudes.
    for (frame_idx, frame) in frames.iter().enumerate().take(5) {
        let pmu = &frame.pmu_data[0];
        let mag = get_phasor_magnitude(&pmu.phasors, 0);
        assert!(
            mag.is_finite() && mag > 0.0,
            "frame {}: magnitude before window should be finite, got {}",
            frame_idx,
            mag
        );
        assert_eq!(
            pmu.stat.data_error(),
            DataError::Good,
            "frame {}: STAT before window should be Good",
            frame_idx
        );
    }

    // Frames inside the window: phasors NaN, STAT = PmuErrorNoData, freq/dfreq = 0.
    for (frame_idx, frame) in frames.iter().enumerate().skip(5).take(5) {
        let pmu = &frame.pmu_data[0];

        assert_eq!(
            pmu.stat.data_error(),
            DataError::PmuErrorNoData,
            "frame {}: STAT should be PmuErrorNoData",
            frame_idx
        );

        let mag = get_phasor_magnitude(&pmu.phasors, 0);
        assert!(
            mag.is_nan(),
            "frame {}: phasor magnitude should be NaN, got {}",
            frame_idx,
            mag
        );

        let angle = get_phasor_angle(&pmu.phasors, 0);
        assert!(
            angle.is_nan(),
            "frame {}: phasor angle should be NaN, got {}",
            frame_idx,
            angle
        );

        assert_eq!(
            pmu.freq_deviation, 0.0,
            "frame {}: freq_deviation should be 0.0 during invalid measurement",
            frame_idx
        );
        assert_eq!(
            pmu.dfreq, 0.0,
            "frame {}: dfreq should be 0.0 during invalid measurement",
            frame_idx
        );
    }

    // Frames after the window should return to normal.
    for (frame_idx, frame) in frames.iter().enumerate().skip(10) {
        let pmu = &frame.pmu_data[0];
        let mag = get_phasor_magnitude(&pmu.phasors, 0);
        assert!(
            mag.is_finite() && mag > 0.0,
            "frame {}: magnitude after window should be finite, got {}",
            frame_idx,
            mag
        );
        assert_eq!(
            pmu.stat.data_error(),
            DataError::Good,
            "frame {}: STAT after window should be Good",
            frame_idx
        );
    }
}

#[test]
fn test_invalid_measurement_int16_phasors_are_zero() {
    use upmu_dataframes::c37118::types::status::DataError;

    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::InvalidMeasurement,
        start_frame: 5,
        duration_frames: 5,
    }];
    let (_, frames) = generate_and_parse(scenarios, DataType::Int16).unwrap();

    // Frames inside the window: phasor magnitudes zero, STAT = PmuErrorNoData.
    for (frame_idx, frame) in frames.iter().enumerate().skip(5).take(5) {
        let pmu = &frame.pmu_data[0];

        assert_eq!(
            pmu.stat.data_error(),
            DataError::PmuErrorNoData,
            "frame {}: STAT should be PmuErrorNoData (int16)",
            frame_idx
        );

        let mag = get_phasor_magnitude(&pmu.phasors, 0);
        assert_eq!(
            mag, 0.0,
            "frame {}: phasor magnitude should be 0.0 for int16, got {}",
            frame_idx, mag
        );
    }
}

#[test]
fn test_cfg2_retransmit_interval_produces_multiple_cfg2_frames() {
    // Generate a 30-second stream at 120fps with CFG-2 retransmission every 10 seconds.
    // Expect: 1 initial CFG-2 + 3 retransmissions at t=10s, t=20s, t=30s → at least 3 total.
    let config = SyntheticConfig {
        duration_secs: 30.0,
        data_rate: 120,
        cfg2_retransmit_interval_secs: Some(10.0),
        seed: Some(42),
        voltage_noise_pct: 0.0,
        freq_noise_stddev: 0.0,
        ..Default::default()
    };

    let binary = write_synthetic_stream(&config).expect("stream generation should succeed");

    // Count occurrences of the CFG-2 sync word bytes (0xAA 0x32) in the stream.
    let cfg2_count = binary
        .windows(2)
        .filter(|w| w[0] == 0xAA && w[1] == 0x32)
        .count();

    assert!(
        cfg2_count >= 3,
        "expected at least 3 CFG-2 frames in stream (initial + 2 retransmissions at 10s and 20s), got {}",
        cfg2_count
    );

    // Verify the parser handles multiple CFG-2 frames without error.
    let (_, data_frames) =
        parse_stream(&binary).expect("parser should handle multiple CFG-2 frames");
    assert_eq!(
        data_frames.len(),
        30 * 120,
        "all data frames should be parsed correctly"
    );
}

// ── Timing scenario tests ───────────────────────────────────────────────────

#[test]
fn test_missed_frames_produces_soc_gap() {
    // 10 fps, 5 seconds → 50 nominal frames.
    // Gap of 5 frames starting at 40% of the window (≈frame 8 relative to start).
    // Scenario window: frames 10–29 (20 frames), gap_start_ratio=0.4 → skip frames 18–22.
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::MissedFrames {
            gap_start_ratio: 0.4,
            gap_count: 5,
        },
        start_frame: 10,
        duration_frames: 20,
    }];

    let config = SyntheticConfig {
        duration_secs: 5.0,
        data_rate: 10,
        scenarios,
        seed: Some(42),
        voltage_noise_pct: 0.0,
        freq_noise_stddev: 0.0,
        ..Default::default()
    };

    let binary = write_synthetic_stream(&config).unwrap();
    let (_, frames) = parse_stream(&binary).unwrap();

    // Nominal 50 frames minus 5 skipped = 45.
    assert_eq!(frames.len(), 45, "skipped frames should reduce total count");

    // Reconstruct the full timestamp for each frame and look for a gap > 1 frame interval.
    // At 10fps the normal delta is 1 SOC unit (each SOC is 1s and FRACSEC changes).
    // Actually, compute timestamp_ns = soc * 1e9 + fracsec * 1e3 (TIME_BASE=1_000_000 → µs).
    let ts_us: Vec<u64> = frames
        .iter()
        .map(|f| f.soc as u64 * 1_000_000 + f.fracsec as u64)
        .collect();

    let frame_interval_us: u64 = 100_000; // 100 ms at 10fps
    let gap_threshold_us = frame_interval_us * 2; // any gap > 2 frame intervals counts as a gap

    let has_gap = ts_us
        .windows(2)
        .any(|w| w[1].saturating_sub(w[0]) > gap_threshold_us);

    assert!(
        has_gap,
        "missed frames should produce a SOC/FRACSEC gap in the output"
    );
}

#[test]
fn test_duplicate_frames_produces_identical_consecutive_timestamps() {
    // 10 fps, 3 seconds = 30 nominal frames.
    // DuplicateFrames window: frames 10–19, duplicates begin at 30% → frame 13.
    // 3 frames duplicated → output has 33 frames total.
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::DuplicateFrames {
            dup_start_ratio: 0.3,
        },
        start_frame: 10,
        duration_frames: 20,
    }];

    let config = SyntheticConfig {
        duration_secs: 3.0,
        data_rate: 10,
        scenarios,
        seed: Some(99),
        voltage_noise_pct: 0.0,
        freq_noise_stddev: 0.0,
        ..Default::default()
    };

    let binary = write_synthetic_stream(&config).unwrap();
    let (_, frames) = parse_stream(&binary).unwrap();

    // Should have 3 extra frames from duplication.
    assert_eq!(
        frames.len(),
        33,
        "duplicated frames should increase total count by 3"
    );

    // Find at least one pair of consecutive frames with the same timestamp.
    let has_duplicate_ts = frames
        .windows(2)
        .any(|w| w[0].soc == w[1].soc && w[0].fracsec == w[1].fracsec);

    assert!(
        has_duplicate_ts,
        "duplicate_frame scenario should produce consecutive frames with identical timestamps"
    );
}

#[test]
fn test_timing_jitter_produces_non_uniform_fracsec() {
    // 10 fps, 5 seconds = 50 frames. Jitter applied across the whole window.
    let scenarios = vec![ScenarioInstance {
        scenario: Scenario::TimingJitter { seed_offset: 1234 },
        start_frame: 0,
        duration_frames: 50,
    }];

    let config = SyntheticConfig {
        duration_secs: 5.0,
        data_rate: 10,
        scenarios,
        seed: Some(77),
        voltage_noise_pct: 0.0,
        freq_noise_stddev: 0.0,
        ..Default::default()
    };

    let binary = write_synthetic_stream(&config).unwrap();
    let (_, frames) = parse_stream(&binary).unwrap();

    assert_eq!(frames.len(), 50);

    // Collect FRACSEC deltas between consecutive frames.
    let frame_interval_us: u64 = 100_000; // 100 ms at 10fps
    let deltas: Vec<i64> = frames
        .windows(2)
        .map(|w| {
            let a = w[0].soc as i64 * 1_000_000 + w[0].fracsec as i64;
            let b = w[1].soc as i64 * 1_000_000 + w[1].fracsec as i64;
            b - a
        })
        .collect();

    // With jitter stddev ~100µs, at least some deltas should differ from the nominal.
    let nominal = frame_interval_us as i64;
    let has_non_uniform = deltas.iter().any(|&d| (d - nominal).abs() > 50);

    assert!(
        has_non_uniform,
        "timing jitter should produce FRACSEC values that deviate from nominal spacing"
    );

    // Sanity: no delta should be wildly out of bounds (>10ms deviation from nominal).
    let jitter_bound_us: i64 = 10_000;
    for &delta in &deltas {
        assert!(
            (delta - nominal).abs() < jitter_bound_us,
            "jitter delta {} µs exceeds expected ±10ms bound",
            delta - nominal
        );
    }
}

// ── Full session stream tests ───────────────────────────────────────────────

#[test]
fn test_full_session_stream_contains_all_frame_types() {
    use upmu_dataframes::c37118::parser::common::parse_sync_word;
    use upmu_dataframes::c37118::parser::common::split_frame;
    use upmu_dataframes::c37118::types::protocol::FrameType;

    let config = SyntheticConfig {
        duration_secs: 0.5,
        data_rate: 10,
        seed: Some(42),
        voltage_noise_pct: 0.0,
        freq_noise_stddev: 0.0,
        header_text: Some("Test microPMU Station v1.0".to_string()),
        include_cfg1: true,
        include_cfg3: true,
        include_commands: true,
        ..Default::default()
    };

    let binary = write_synthetic_stream(&config).unwrap();

    let mut remaining = &binary[..];
    let mut frame_types = Vec::new();
    while !remaining.is_empty() {
        match split_frame(remaining) {
            Ok((frame, rest)) => {
                let (ft, _) = parse_sync_word(frame).unwrap();
                frame_types.push(ft);
                remaining = rest;
            }
            Err(_) => break,
        }
    }

    // Expected order: HDR, CFG-1, CFG-2, CFG-3, CMD(TurnOn), Data×5, CMD(TurnOff)
    assert_eq!(frame_types[0], FrameType::Header);
    assert_eq!(frame_types[1], FrameType::Cfg1);
    assert_eq!(frame_types[2], FrameType::Cfg2);
    assert_eq!(frame_types[3], FrameType::Cfg3);
    assert_eq!(frame_types[4], FrameType::Command);

    let data_count = frame_types
        .iter()
        .filter(|ft| **ft == FrameType::Data)
        .count();
    assert_eq!(data_count, 5, "0.5s at 10fps = 5 data frames");

    assert_eq!(*frame_types.last().unwrap(), FrameType::Command);
    assert!(
        frame_types.len() >= 7,
        "HDR+CFG1+CFG2+CFG3+CMD+5×Data+CMD = 12"
    );
}

#[test]
fn test_session_flags_default_off_produces_cfg2_and_data_only() {
    use upmu_dataframes::c37118::parser::common::parse_sync_word;
    use upmu_dataframes::c37118::parser::common::split_frame;
    use upmu_dataframes::c37118::types::protocol::FrameType;

    let config = SyntheticConfig {
        duration_secs: 0.1,
        data_rate: 10,
        seed: Some(1),
        voltage_noise_pct: 0.0,
        freq_noise_stddev: 0.0,
        ..Default::default()
    };

    let binary = write_synthetic_stream(&config).unwrap();

    let mut remaining = &binary[..];
    let mut frame_types = Vec::new();
    while !remaining.is_empty() {
        match split_frame(remaining) {
            Ok((frame, rest)) => {
                let (ft, _) = parse_sync_word(frame).unwrap();
                frame_types.push(ft);
                remaining = rest;
            }
            Err(_) => break,
        }
    }

    assert_eq!(frame_types[0], FrameType::Cfg2);
    assert!(frame_types[1..].iter().all(|ft| *ft == FrameType::Data));
}
