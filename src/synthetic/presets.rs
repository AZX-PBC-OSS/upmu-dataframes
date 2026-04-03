use rand::Rng;
use rand::rngs::StdRng;
use rand::seq::IndexedRandom;
use rand::seq::SliceRandom;

use super::scenario::{FaultType, Phase, Scenario, ScenarioInstance, scenario_default_duration};

pub fn random_mix(total_frames: usize, data_rate: i16, rng: &mut StdRng) -> Vec<ScenarioInstance> {
    let count = rng.random_range(3..=6);
    let mut scenarios = Vec::with_capacity(count);

    let available: Vec<&str> = vec![
        "sag",
        "swell",
        "cap_switching",
        "motor_start",
        "pv_cloud",
        "freq_event",
        "angle_jump",
        "fault_lg",
        "fault_ll",
        "fault_llg",
        "near_zero_current",
        "missed_frames",
        "duplicate_frames",
        "timing_jitter",
        "invalid_measurement",
    ];

    let mut selected: Vec<&str> = available.choose_multiple(rng, count).copied().collect();
    selected.shuffle(rng);

    let slots = count + 1;
    let slot_size = total_frames / slots;

    for (i, name) in selected.iter().enumerate() {
        let scenario = match *name {
            "sag" => Scenario::VoltageSag {
                depth_pu: rng.random_range(0.7f32..0.9f32),
            },
            "swell" => Scenario::VoltageSwell {
                magnitude_pu: rng.random_range(1.05f32..1.2f32),
            },
            "cap_switching" => Scenario::CapSwitching {
                ring_freq_hz: rng.random_range(300f32..800f32),
                decay_tau_ms: rng.random_range(15f32..40f32),
                amplitude_pu: rng.random_range(0.20f32..0.45f32),
            },
            "motor_start" => Scenario::MotorStart {
                inrush_multiplier: rng.random_range(4f32..8f32),
                v_dip_pu: rng.random_range(0.82f32..0.92f32),
            },
            "pv_cloud" => Scenario::PvCloudTransient {
                ramp_depth_pct: rng.random_range(30f32..70f32),
            },
            "freq_event" => Scenario::FrequencyEvent {
                deviation_hz: rng.random_range(0.1f32..0.5f32),
                ramp_ms: rng.random_range(200f32..800f32),
            },
            "angle_jump" => {
                let phase_idx = rng.random_range(0..3);
                let mut phases = [false, false, false];
                phases[phase_idx] = true;
                Scenario::AngleJump {
                    delta_deg: rng.random_range(3f32..15f32),
                    phases,
                }
            }
            "fault_lg" => {
                let phase = match rng.random_range(0..3) {
                    0 => Phase::A,
                    1 => Phase::B,
                    _ => Phase::C,
                };
                Scenario::UnbalancedFault {
                    fault_type: FaultType::LineToGround(phase),
                    severity_pu: rng.random_range(0.2f32..0.6f32),
                    fault_current_multiplier: rng.random_range(3.0f32..8.0f32),
                }
            }
            "fault_ll" => {
                let (p1, p2) = match rng.random_range(0..3) {
                    0 => (Phase::A, Phase::B),
                    1 => (Phase::B, Phase::C),
                    _ => (Phase::A, Phase::C),
                };
                Scenario::UnbalancedFault {
                    fault_type: FaultType::LineToLine(p1, p2),
                    severity_pu: rng.random_range(0.2f32..0.6f32),
                    fault_current_multiplier: rng.random_range(3.0f32..8.0f32),
                }
            }
            "fault_llg" => {
                let (p1, p2) = match rng.random_range(0..3) {
                    0 => (Phase::A, Phase::B),
                    1 => (Phase::B, Phase::C),
                    _ => (Phase::A, Phase::C),
                };
                Scenario::UnbalancedFault {
                    fault_type: FaultType::LineToLineToGround(p1, p2),
                    severity_pu: rng.random_range(0.2f32..0.6f32),
                    fault_current_multiplier: rng.random_range(3.0f32..8.0f32),
                }
            }
            "near_zero_current" => Scenario::NearZeroCurrent {
                target_amps: rng.random_range(0.01f32..2.0f32),
            },
            "missed_frames" => Scenario::MissedFrames {
                gap_start_ratio: rng.random_range(0.2f32..0.6f32),
                gap_count: rng.random_range(3usize..=10usize),
            },
            "duplicate_frames" => Scenario::DuplicateFrames {
                dup_start_ratio: rng.random_range(0.2f32..0.6f32),
            },
            "timing_jitter" => Scenario::TimingJitter {
                seed_offset: rng.random_range(0u64..u64::MAX),
            },
            "invalid_measurement" => Scenario::InvalidMeasurement,
            "sync_loss" => Scenario::SyncLoss,
            "trigger" => Scenario::TriggerEvent,
            _ => continue,
        };

        let duration_frames = scenario_default_duration(&scenario, data_rate);
        let max_duration = slot_size.saturating_sub(10);
        let duration = duration_frames.min(max_duration).max(1);
        let start_frame = (i + 1) * slot_size;

        scenarios.push(ScenarioInstance {
            scenario,
            start_frame,
            duration_frames: duration,
        });
    }

    scenarios
}

pub fn all_scenarios(total_frames: usize, data_rate: i16) -> Vec<ScenarioInstance> {
    if total_frames < 10 {
        return Vec::new();
    }
    let gap_frames = ((0.5 * data_rate.abs() as f64) as usize)
        .max(1)
        .min(total_frames / 20);
    let mut current_frame = gap_frames;
    let mut scenarios = Vec::new();

    let scenario_types: Vec<Scenario> = vec![
        Scenario::VoltageSag { depth_pu: 0.8 },
        Scenario::VoltageSwell { magnitude_pu: 1.15 },
        Scenario::CapSwitching {
            ring_freq_hz: 500.0,
            decay_tau_ms: 20.0,
            amplitude_pu: 0.30,
        },
        Scenario::MotorStart {
            inrush_multiplier: 6.0,
            v_dip_pu: 0.88,
        },
        Scenario::PvCloudTransient {
            ramp_depth_pct: 50.0,
        },
        Scenario::FrequencyEvent {
            deviation_hz: 0.3,
            ramp_ms: 500.0,
        },
        Scenario::AngleJump {
            delta_deg: 10.0,
            phases: [true, false, false],
        },
        Scenario::UnbalancedFault {
            fault_type: FaultType::LineToGround(Phase::A),
            severity_pu: 0.4,
            fault_current_multiplier: 5.0,
        },
        Scenario::NearZeroCurrent { target_amps: 0.5 },
        Scenario::Int16Boundary { target_scale: 0.99 },
        Scenario::SyncLoss,
        Scenario::GpsUnlock,
        Scenario::LeapSecond,
        Scenario::ConfigChangePending,
        Scenario::DataQualityDegradation {
            error_type: crate::c37118::types::status::DataError::PmuError,
        },
        Scenario::TriggerEvent,
        Scenario::MissedFrames {
            gap_start_ratio: 0.3,
            gap_count: 5,
        },
        Scenario::DuplicateFrames {
            dup_start_ratio: 0.3,
        },
        Scenario::TimingJitter { seed_offset: 0 },
        Scenario::InvalidMeasurement,
    ];

    for scenario in scenario_types {
        let duration = scenario_default_duration(&scenario, data_rate);
        if current_frame + duration > total_frames {
            break;
        }
        scenarios.push(ScenarioInstance {
            scenario,
            start_frame: current_frame,
            duration_frames: duration,
        });
        current_frame += duration + gap_frames;
    }

    let rollover_duration = scenario_default_duration(&Scenario::TimestampRollover, data_rate);
    if current_frame + rollover_duration <= total_frames {
        scenarios.push(ScenarioInstance {
            scenario: Scenario::TimestampRollover,
            start_frame: current_frame,
            duration_frames: rollover_duration,
        });
    }

    scenarios
}

pub fn preset_from_name(
    name: &str,
    total_frames: usize,
    data_rate: i16,
    rng: &mut StdRng,
) -> Option<Vec<ScenarioInstance>> {
    match name {
        "random_mix" => Some(random_mix(total_frames, data_rate, rng)),
        "all" => Some(all_scenarios(total_frames, data_rate)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    #[test]
    fn test_random_mix_deterministic_with_seed() {
        let mut rng1 = StdRng::seed_from_u64(42);
        let result1 = random_mix(7200, 120, &mut rng1);
        let mut rng2 = StdRng::seed_from_u64(42);
        let result2 = random_mix(7200, 120, &mut rng2);
        assert_eq!(result1.len(), result2.len());
        for (a, b) in result1.iter().zip(result2.iter()) {
            assert_eq!(a.scenario, b.scenario);
            assert_eq!(a.start_frame, b.start_frame);
            assert_eq!(a.duration_frames, b.duration_frames);
        }
    }

    #[test]
    fn test_random_mix_produces_3_to_6_scenarios() {
        let mut rng = StdRng::seed_from_u64(123);
        let result = random_mix(7200, 120, &mut rng);
        assert!(result.len() >= 3);
        assert!(result.len() <= 6);
    }

    #[test]
    fn test_random_mix_no_overlapping_windows() {
        let mut rng = StdRng::seed_from_u64(456);
        let result = random_mix(7200, 120, &mut rng);
        for (i, a) in result.iter().enumerate() {
            for (j, b) in result.iter().enumerate() {
                if i != j {
                    let a_end = a.start_frame + a.duration_frames;
                    let b_end = b.start_frame + b.duration_frames;
                    assert!(
                        a_end <= b.start_frame || b_end <= a.start_frame,
                        "Scenarios {:?} and {:?} overlap",
                        a,
                        b
                    );
                }
            }
        }
    }

    #[test]
    fn test_all_scenarios_includes_all_types() {
        let result = all_scenarios(7200, 120);
        let has_sag = result
            .iter()
            .any(|s| matches!(s.scenario, Scenario::VoltageSag { .. }));
        let has_swell = result
            .iter()
            .any(|s| matches!(s.scenario, Scenario::VoltageSwell { .. }));
        let has_cap = result
            .iter()
            .any(|s| matches!(s.scenario, Scenario::CapSwitching { .. }));
        let has_motor = result
            .iter()
            .any(|s| matches!(s.scenario, Scenario::MotorStart { .. }));
        let has_pv = result
            .iter()
            .any(|s| matches!(s.scenario, Scenario::PvCloudTransient { .. }));
        let has_freq = result
            .iter()
            .any(|s| matches!(s.scenario, Scenario::FrequencyEvent { .. }));
        let has_angle = result
            .iter()
            .any(|s| matches!(s.scenario, Scenario::AngleJump { .. }));
        let has_fault = result
            .iter()
            .any(|s| matches!(s.scenario, Scenario::UnbalancedFault { .. }));
        let has_near_zero = result
            .iter()
            .any(|s| matches!(s.scenario, Scenario::NearZeroCurrent { .. }));
        let has_int16 = result
            .iter()
            .any(|s| matches!(s.scenario, Scenario::Int16Boundary { .. }));
        let has_rollover = result
            .iter()
            .any(|s| matches!(s.scenario, Scenario::TimestampRollover));
        let has_sync_loss = result
            .iter()
            .any(|s| matches!(s.scenario, Scenario::SyncLoss));
        let has_config_change = result
            .iter()
            .any(|s| matches!(s.scenario, Scenario::ConfigChangePending));
        let has_data_quality = result
            .iter()
            .any(|s| matches!(s.scenario, Scenario::DataQualityDegradation { .. }));
        let has_trigger = result
            .iter()
            .any(|s| matches!(s.scenario, Scenario::TriggerEvent));
        let has_gps_unlock = result
            .iter()
            .any(|s| matches!(s.scenario, Scenario::GpsUnlock));
        let has_leap_second = result
            .iter()
            .any(|s| matches!(s.scenario, Scenario::LeapSecond));
        let has_invalid_measurement = result
            .iter()
            .any(|s| matches!(s.scenario, Scenario::InvalidMeasurement));

        assert!(has_sag, "Missing VoltageSag");
        assert!(has_swell, "Missing VoltageSwell");
        assert!(has_cap, "Missing CapSwitching");
        assert!(has_motor, "Missing MotorStart");
        assert!(has_pv, "Missing PvCloudTransient");
        assert!(has_freq, "Missing FrequencyEvent");
        assert!(has_angle, "Missing AngleJump");
        assert!(has_fault, "Missing UnbalancedFault");
        assert!(has_near_zero, "Missing NearZeroCurrent");
        assert!(has_int16, "Missing Int16Boundary");
        assert!(has_rollover, "Missing TimestampRollover");
        assert!(has_sync_loss, "Missing SyncLoss");
        assert!(has_config_change, "Missing ConfigChangePending");
        assert!(has_data_quality, "Missing DataQualityDegradation");
        assert!(has_trigger, "Missing TriggerEvent");
        assert!(has_gps_unlock, "Missing GpsUnlock");
        assert!(has_leap_second, "Missing LeapSecond");
        assert!(has_invalid_measurement, "Missing InvalidMeasurement");
    }

    #[test]
    fn test_all_scenarios_no_overflow() {
        let result = all_scenarios(7200, 120);
        for instance in &result {
            let end = instance.start_frame + instance.duration_frames;
            assert!(end <= 7200, "Scenario extends beyond total_frames");
        }
    }

    #[test]
    fn test_random_mix_no_overflow() {
        let mut rng = StdRng::seed_from_u64(789);
        let result = random_mix(7200, 120, &mut rng);
        for instance in &result {
            let end = instance.start_frame + instance.duration_frames;
            assert!(end <= 7200, "Scenario extends beyond total_frames");
        }
    }

    #[test]
    fn test_preset_from_name_random_mix() {
        let mut rng = StdRng::seed_from_u64(111);
        let result = preset_from_name("random_mix", 7200, 120, &mut rng);
        assert!(result.is_some());
        assert!(!result.unwrap().is_empty());
    }

    #[test]
    fn test_preset_from_name_all() {
        let mut rng = StdRng::seed_from_u64(222);
        let result = preset_from_name("all", 7200, 120, &mut rng);
        assert!(result.is_some());
    }

    #[test]
    fn test_preset_from_name_unknown() {
        let mut rng = StdRng::seed_from_u64(333);
        let result = preset_from_name("unknown_preset", 7200, 120, &mut rng);
        assert!(result.is_none());
    }

    #[test]
    fn test_random_mix_excludes_encoding_scenarios() {
        for seed in [1, 42, 123, 456, 789, 1111, 2222, 3333] {
            let mut rng = StdRng::seed_from_u64(seed);
            let result = random_mix(7200, 120, &mut rng);
            assert!(
                !result
                    .iter()
                    .any(|s| matches!(s.scenario, Scenario::Int16Boundary { .. })),
                "Seed {}: Int16Boundary should be excluded",
                seed
            );
            assert!(
                !result
                    .iter()
                    .any(|s| matches!(s.scenario, Scenario::TimestampRollover)),
                "Seed {}: TimestampRollover should be excluded",
                seed
            );
        }
    }

    #[test]
    fn test_all_scenarios_includes_int16_boundary() {
        let result = all_scenarios(7200, 120);
        let has_int16 = result
            .iter()
            .any(|s| matches!(s.scenario, Scenario::Int16Boundary { .. }));
        assert!(has_int16, "Missing Int16Boundary in all_scenarios");
    }

    #[test]
    fn test_random_mix_parameters_within_spec_ranges() {
        let mut rng = StdRng::seed_from_u64(42);
        let result = random_mix(7200, 120, &mut rng);
        for inst in &result {
            match &inst.scenario {
                Scenario::VoltageSag { depth_pu } => {
                    assert!(
                        *depth_pu >= 0.7 && *depth_pu <= 0.9,
                        "VoltageSag depth_pu out of range"
                    );
                }
                Scenario::VoltageSwell { magnitude_pu } => {
                    assert!(
                        *magnitude_pu >= 1.05 && *magnitude_pu <= 1.2,
                        "VoltageSwell magnitude_pu out of range"
                    );
                }
                Scenario::CapSwitching {
                    ring_freq_hz,
                    decay_tau_ms,
                    amplitude_pu,
                } => {
                    assert!(
                        *ring_freq_hz >= 300.0 && *ring_freq_hz <= 800.0,
                        "CapSwitching ring_freq out of range"
                    );
                    assert!(
                        *decay_tau_ms >= 15.0 && *decay_tau_ms <= 40.0,
                        "CapSwitching decay_tau out of range"
                    );
                    assert!(
                        *amplitude_pu >= 0.20 && *amplitude_pu <= 0.45,
                        "CapSwitching amplitude out of range"
                    );
                }
                Scenario::MotorStart {
                    inrush_multiplier,
                    v_dip_pu,
                } => {
                    assert!(
                        *inrush_multiplier >= 4.0 && *inrush_multiplier <= 8.0,
                        "MotorStart inrush out of range"
                    );
                    assert!(
                        *v_dip_pu >= 0.82 && *v_dip_pu <= 0.92,
                        "MotorStart v_dip out of range"
                    );
                }
                Scenario::PvCloudTransient { ramp_depth_pct } => {
                    assert!(
                        *ramp_depth_pct >= 30.0 && *ramp_depth_pct <= 70.0,
                        "PvCloudTransient ramp_depth out of range"
                    );
                }
                Scenario::FrequencyEvent {
                    deviation_hz,
                    ramp_ms,
                } => {
                    assert!(
                        *deviation_hz >= 0.1 && *deviation_hz <= 0.5,
                        "FrequencyEvent deviation out of range"
                    );
                    assert!(
                        *ramp_ms >= 200.0 && *ramp_ms <= 800.0,
                        "FrequencyEvent ramp out of range"
                    );
                }
                Scenario::AngleJump { delta_deg, .. } => {
                    assert!(
                        *delta_deg >= 3.0 && *delta_deg <= 15.0,
                        "AngleJump delta out of range"
                    );
                }
                Scenario::UnbalancedFault {
                    severity_pu,
                    fault_current_multiplier,
                    ..
                } => {
                    assert!(
                        *severity_pu >= 0.2 && *severity_pu <= 0.6,
                        "UnbalancedFault severity out of range"
                    );
                    assert!(
                        *fault_current_multiplier >= 3.0 && *fault_current_multiplier <= 8.0,
                        "UnbalancedFault current multiplier out of range"
                    );
                }
                Scenario::NearZeroCurrent { target_amps } => {
                    assert!(
                        *target_amps >= 0.01 && *target_amps <= 2.0,
                        "NearZeroCurrent target out of range"
                    );
                }
                Scenario::Int16Boundary { .. } | Scenario::TimestampRollover => {
                    panic!("Encoding scenarios should not appear in random_mix");
                }
                _ => {}
            }
        }
    }
}
