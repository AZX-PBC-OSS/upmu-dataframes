pub mod current;
pub mod encoding;
pub mod fault;
pub mod frequency;
pub mod status;
pub mod timing;
pub mod types;
pub mod voltage;

pub use types::{
    FaultType, FrameModifiers, Phase, PhasorOverride, ScenarioContext, ScenarioInstance,
    validate_fault_current_multiplier, validate_severity_pu,
};

#[derive(Debug, Clone, PartialEq)]
pub enum Scenario {
    VoltageSag {
        depth_pu: f32,
    },
    VoltageSwell {
        magnitude_pu: f32,
    },
    CapSwitching {
        ring_freq_hz: f32,
        decay_tau_ms: f32,
        amplitude_pu: f32,
    },
    MotorStart {
        inrush_multiplier: f32,
        v_dip_pu: f32,
    },
    PvCloudTransient {
        ramp_depth_pct: f32,
    },
    FrequencyEvent {
        deviation_hz: f32,
        ramp_ms: f32,
    },
    AngleJump {
        delta_deg: f32,
        phases: [bool; 3],
    },
    UnbalancedFault {
        fault_type: FaultType,
        severity_pu: f32,
        fault_current_multiplier: f32,
    },
    NearZeroCurrent {
        target_amps: f32,
    },
    Int16Boundary {
        target_scale: f32,
    },
    TimestampRollover,
    SyncLoss,
    ConfigChangePending,
    DataQualityDegradation {
        error_type: crate::c37118::types::status::DataError,
    },
    TriggerEvent,
    GpsUnlock,
    LeapSecond,
    /// Skips `gap_count` consecutive frames beginning at `gap_start_ratio` through the window.
    MissedFrames {
        /// Fraction of the window at which the gap begins (0.0–1.0).
        gap_start_ratio: f32,
        /// Number of frames to skip.
        gap_count: usize,
    },
    /// Emits a small run of frames twice with identical timestamps.
    DuplicateFrames {
        /// Fraction of the window at which duplication begins (0.0–1.0).
        dup_start_ratio: f32,
    },
    /// Adds Gaussian timing jitter to each frame's timestamp.
    TimingJitter {
        /// Seed offset for deterministic per-frame jitter.
        seed_offset: u64,
    },
    /// Sets phasor fields to NaN (float32) or zero (int16) and STAT to PmuErrorNoData,
    /// matching firmware behaviour during measurement unavailability.
    InvalidMeasurement,
}

impl Scenario {
    pub fn compute(
        &self,
        frame_offset: usize,
        duration_frames: usize,
        ctx: &ScenarioContext,
    ) -> FrameModifiers {
        match self {
            Self::VoltageSag { .. } | Self::VoltageSwell { .. } | Self::CapSwitching { .. } => {
                voltage::compute(self, frame_offset, duration_frames, ctx)
            }
            Self::MotorStart { .. }
            | Self::PvCloudTransient { .. }
            | Self::NearZeroCurrent { .. } => {
                current::compute(self, frame_offset, duration_frames, ctx)
            }
            Self::FrequencyEvent { .. } | Self::AngleJump { .. } => {
                frequency::compute(self, frame_offset, duration_frames, ctx)
            }
            Self::UnbalancedFault { .. } => {
                fault::compute(self, frame_offset, duration_frames, ctx)
            }
            Self::Int16Boundary { .. } | Self::TimestampRollover => {
                encoding::compute(self, frame_offset, duration_frames, ctx)
            }
            Self::SyncLoss => status::compute_sync_loss(self, frame_offset, duration_frames, ctx),
            Self::ConfigChangePending => {
                status::compute_config_change_pending(self, frame_offset, duration_frames, ctx)
            }
            Self::DataQualityDegradation { .. } => {
                status::compute_data_quality_degradation(self, frame_offset, duration_frames, ctx)
            }
            Self::TriggerEvent => {
                status::compute_trigger_event(self, frame_offset, duration_frames, ctx)
            }
            Self::GpsUnlock => status::compute_gps_unlock(self, frame_offset, duration_frames, ctx),
            Self::LeapSecond => {
                status::compute_leap_second(self, frame_offset, duration_frames, ctx)
            }
            Self::MissedFrames { .. } => {
                timing::compute_missed_frames(self, frame_offset, duration_frames, ctx)
            }
            Self::DuplicateFrames { .. } => {
                timing::compute_duplicate_frames(self, frame_offset, duration_frames, ctx)
            }
            Self::TimingJitter { .. } => {
                timing::compute_timing_jitter(self, frame_offset, duration_frames, ctx)
            }
            Self::InvalidMeasurement => {
                status::compute_invalid_measurement(self, frame_offset, duration_frames, ctx)
            }
        }
    }

    pub fn requires_time_adjustment(&self) -> bool {
        matches!(self, Self::TimestampRollover)
    }

    pub fn is_status_scenario(&self) -> bool {
        matches!(
            self,
            Self::SyncLoss
                | Self::ConfigChangePending
                | Self::DataQualityDegradation { .. }
                | Self::TriggerEvent
                | Self::GpsUnlock
                | Self::LeapSecond
        )
    }

    pub fn is_voltage_sag(&self) -> bool {
        matches!(self, Self::VoltageSag { .. })
    }

    pub fn is_voltage_swell(&self) -> bool {
        matches!(self, Self::VoltageSwell { .. })
    }

    pub fn is_freq_event(&self) -> bool {
        matches!(self, Self::FrequencyEvent { .. })
    }

    pub fn default_duration_frames(&self, data_rate: i16) -> usize {
        scenario_default_duration(self, data_rate)
    }
}

pub fn scenario_default_duration(scenario: &Scenario, data_rate: i16) -> usize {
    let frames_per_sec = if data_rate > 0 {
        data_rate as f64
    } else {
        1.0 / data_rate.unsigned_abs() as f64
    };
    match scenario {
        Scenario::VoltageSag { .. } | Scenario::VoltageSwell { .. } => {
            (0.2 * frames_per_sec) as usize
        }
        Scenario::CapSwitching { .. } => (0.1 * frames_per_sec) as usize,
        Scenario::MotorStart { .. } => (3.0 * frames_per_sec) as usize,
        Scenario::PvCloudTransient { .. } => (5.0 * frames_per_sec) as usize,
        Scenario::FrequencyEvent { .. } => (2.0 * frames_per_sec) as usize,
        Scenario::AngleJump { .. } => (0.5 * frames_per_sec) as usize,
        Scenario::UnbalancedFault { .. } => (0.5 * frames_per_sec) as usize,
        Scenario::NearZeroCurrent { .. } => (1.0 * frames_per_sec) as usize,
        Scenario::Int16Boundary { .. } => (1.0 * frames_per_sec) as usize,
        Scenario::TimestampRollover => (2.0 * frames_per_sec) as usize,
        Scenario::SyncLoss => (1.0 * frames_per_sec) as usize,
        Scenario::ConfigChangePending => (1.0 * frames_per_sec) as usize,
        Scenario::DataQualityDegradation { .. } => (1.0 * frames_per_sec) as usize,
        Scenario::TriggerEvent => (0.5 * frames_per_sec) as usize,
        Scenario::GpsUnlock => (10.0 * frames_per_sec) as usize,
        Scenario::LeapSecond => (2.0 * frames_per_sec) as usize,
        Scenario::MissedFrames { .. } => (1.0 * frames_per_sec) as usize,
        Scenario::DuplicateFrames { .. } => (0.5 * frames_per_sec) as usize,
        Scenario::TimingJitter { .. } => (5.0 * frames_per_sec) as usize,
        Scenario::InvalidMeasurement => (0.5 * frames_per_sec) as usize,
    }
}

pub fn scenario_from_name(name: &str) -> Result<Scenario, String> {
    match name {
        "sag" => Ok(Scenario::VoltageSag { depth_pu: 0.8 }),
        "swell" => Ok(Scenario::VoltageSwell { magnitude_pu: 1.15 }),
        "cap_switching" => Ok(Scenario::CapSwitching {
            ring_freq_hz: 500.0,
            decay_tau_ms: 20.0,
            amplitude_pu: 0.30,
        }),
        "motor_start" => Ok(Scenario::MotorStart {
            inrush_multiplier: 6.0,
            v_dip_pu: 0.88,
        }),
        "pv_cloud" => Ok(Scenario::PvCloudTransient {
            ramp_depth_pct: 50.0,
        }),
        "freq_event" => Ok(Scenario::FrequencyEvent {
            deviation_hz: 0.3,
            ramp_ms: 500.0,
        }),
        "angle_jump" => Ok(Scenario::AngleJump {
            delta_deg: 10.0,
            phases: [true, false, false],
        }),
        "fault_lg" => Ok(Scenario::UnbalancedFault {
            fault_type: FaultType::LineToGround(Phase::A),
            severity_pu: 0.4,
            fault_current_multiplier: 5.0,
        }),
        "fault_ll" => Ok(Scenario::UnbalancedFault {
            fault_type: FaultType::LineToLine(Phase::A, Phase::B),
            severity_pu: 0.4,
            fault_current_multiplier: 5.0,
        }),
        "fault_llg" => Ok(Scenario::UnbalancedFault {
            fault_type: FaultType::LineToLineToGround(Phase::A, Phase::B),
            severity_pu: 0.4,
            fault_current_multiplier: 5.0,
        }),
        "near_zero_current" => Ok(Scenario::NearZeroCurrent { target_amps: 0.5 }),
        "int16_boundary" => Ok(Scenario::Int16Boundary { target_scale: 0.99 }),
        "timestamp_rollover" => Ok(Scenario::TimestampRollover),
        "sync_loss" => Ok(Scenario::SyncLoss),
        "config_change" => Ok(Scenario::ConfigChangePending),
        "data_quality" => Ok(Scenario::DataQualityDegradation {
            error_type: crate::c37118::types::status::DataError::PmuError,
        }),
        "trigger" => Ok(Scenario::TriggerEvent),
        "gps_unlock" => Ok(Scenario::GpsUnlock),
        "leap_second" => Ok(Scenario::LeapSecond),
        "missed_frames" => Ok(Scenario::MissedFrames {
            gap_start_ratio: 0.3,
            gap_count: 5,
        }),
        "duplicate_frames" => Ok(Scenario::DuplicateFrames {
            dup_start_ratio: 0.3,
        }),
        "timing_jitter" => Ok(Scenario::TimingJitter { seed_offset: 0 }),
        "invalid_measurement" => Ok(Scenario::InvalidMeasurement),
        _ => Err(format!("Unknown scenario name: {}", name)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scenario_from_name_sag() {
        let scenario = scenario_from_name("sag").unwrap();
        assert_eq!(scenario, Scenario::VoltageSag { depth_pu: 0.8 });
    }

    #[test]
    fn test_scenario_from_name_swell() {
        let scenario = scenario_from_name("swell").unwrap();
        assert_eq!(scenario, Scenario::VoltageSwell { magnitude_pu: 1.15 });
    }

    #[test]
    fn test_scenario_from_name_cap_switching() {
        let scenario = scenario_from_name("cap_switching").unwrap();
        assert_eq!(
            scenario,
            Scenario::CapSwitching {
                ring_freq_hz: 500.0,
                decay_tau_ms: 20.0,
                amplitude_pu: 0.30,
            }
        );
    }

    #[test]
    fn test_scenario_from_name_motor_start() {
        let scenario = scenario_from_name("motor_start").unwrap();
        assert_eq!(
            scenario,
            Scenario::MotorStart {
                inrush_multiplier: 6.0,
                v_dip_pu: 0.88,
            }
        );
    }

    #[test]
    fn test_scenario_from_name_pv_cloud() {
        let scenario = scenario_from_name("pv_cloud").unwrap();
        assert_eq!(
            scenario,
            Scenario::PvCloudTransient {
                ramp_depth_pct: 50.0
            }
        );
    }

    #[test]
    fn test_scenario_from_name_freq_event() {
        let scenario = scenario_from_name("freq_event").unwrap();
        assert_eq!(
            scenario,
            Scenario::FrequencyEvent {
                deviation_hz: 0.3,
                ramp_ms: 500.0,
            }
        );
    }

    #[test]
    fn test_scenario_from_name_angle_jump() {
        let scenario = scenario_from_name("angle_jump").unwrap();
        assert_eq!(
            scenario,
            Scenario::AngleJump {
                delta_deg: 10.0,
                phases: [true, false, false],
            }
        );
    }

    #[test]
    fn test_scenario_from_name_fault_lg() {
        let scenario = scenario_from_name("fault_lg").unwrap();
        assert_eq!(
            scenario,
            Scenario::UnbalancedFault {
                fault_type: FaultType::LineToGround(Phase::A),
                severity_pu: 0.4,
                fault_current_multiplier: 5.0,
            }
        );
    }

    #[test]
    fn test_scenario_from_name_fault_ll() {
        let scenario = scenario_from_name("fault_ll").unwrap();
        assert_eq!(
            scenario,
            Scenario::UnbalancedFault {
                fault_type: FaultType::LineToLine(Phase::A, Phase::B),
                severity_pu: 0.4,
                fault_current_multiplier: 5.0,
            }
        );
    }

    #[test]
    fn test_scenario_from_name_fault_llg() {
        let scenario = scenario_from_name("fault_llg").unwrap();
        assert_eq!(
            scenario,
            Scenario::UnbalancedFault {
                fault_type: FaultType::LineToLineToGround(Phase::A, Phase::B),
                severity_pu: 0.4,
                fault_current_multiplier: 5.0,
            }
        );
    }

    #[test]
    fn test_scenario_from_name_near_zero_current() {
        let scenario = scenario_from_name("near_zero_current").unwrap();
        assert_eq!(scenario, Scenario::NearZeroCurrent { target_amps: 0.5 });
    }

    #[test]
    fn test_scenario_from_name_int16_boundary() {
        let scenario = scenario_from_name("int16_boundary").unwrap();
        assert_eq!(scenario, Scenario::Int16Boundary { target_scale: 0.99 });
    }

    #[test]
    fn test_scenario_from_name_timestamp_rollover() {
        let scenario = scenario_from_name("timestamp_rollover").unwrap();
        assert_eq!(scenario, Scenario::TimestampRollover);
    }

    #[test]
    fn test_scenario_from_name_sync_loss() {
        let scenario = scenario_from_name("sync_loss").unwrap();
        assert_eq!(scenario, Scenario::SyncLoss);
    }

    #[test]
    fn test_scenario_from_name_config_change() {
        let scenario = scenario_from_name("config_change").unwrap();
        assert_eq!(scenario, Scenario::ConfigChangePending);
    }

    #[test]
    fn test_scenario_from_name_data_quality() {
        let scenario = scenario_from_name("data_quality").unwrap();
        assert_eq!(
            scenario,
            Scenario::DataQualityDegradation {
                error_type: crate::c37118::types::status::DataError::PmuError
            }
        );
    }

    #[test]
    fn test_scenario_from_name_trigger() {
        let scenario = scenario_from_name("trigger").unwrap();
        assert_eq!(scenario, Scenario::TriggerEvent);
    }

    #[test]
    fn test_scenario_from_name_gps_unlock() {
        let scenario = scenario_from_name("gps_unlock").unwrap();
        assert_eq!(scenario, Scenario::GpsUnlock);
    }

    #[test]
    fn test_scenario_from_name_leap_second() {
        let scenario = scenario_from_name("leap_second").unwrap();
        assert_eq!(scenario, Scenario::LeapSecond);
    }

    #[test]
    fn test_scenario_from_name_unknown() {
        let result = scenario_from_name("unknown");
        assert!(result.is_err());
    }

    #[test]
    fn test_scenario_compute_returns_default_for_unimplemented() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);

        let ts = Scenario::TimestampRollover;
        assert_eq!(ts.compute(0, 100, &ctx), FrameModifiers::default());
    }

    #[test]
    fn test_scenario_compute_voltage_sag() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let sag = Scenario::VoltageSag { depth_pu: 0.8 };
        let result = sag.compute(0, 100, &ctx);
        assert_eq!(result.v_factor, [0.8, 0.8, 0.8]);
    }

    #[test]
    fn test_scenario_compute_voltage_swell() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let swell = Scenario::VoltageSwell { magnitude_pu: 1.15 };
        let result = swell.compute(0, 100, &ctx);
        assert_eq!(result.v_factor, [1.15, 1.15, 1.15]);
    }

    #[test]
    fn test_scenario_compute_voltage_variants() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);

        let cap = Scenario::CapSwitching {
            ring_freq_hz: 500.0,
            decay_tau_ms: 20.0,
            amplitude_pu: 0.30,
        };
        let result = cap.compute(0, 100, &ctx);
        let expected_ring: f32 = 7200.0 * 0.30;
        for i in 0..3 {
            assert!((result.v_offset[i].abs() - expected_ring.abs()) < 1.0);
        }
    }

    #[test]
    fn test_scenario_compute_current_variants() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);

        let motor = Scenario::MotorStart {
            inrush_multiplier: 6.0,
            v_dip_pu: 0.88,
        };
        let motor_result = motor.compute(0, 100, &ctx);
        assert_eq!(motor_result.v_factor, [0.88, 0.88, 0.88]);
        assert!((motor_result.i_factor[0] - 6.0).abs() < 0.001);

        let pv = Scenario::PvCloudTransient {
            ramp_depth_pct: 50.0,
        };
        let pv_result = pv.compute(50, 100, &ctx);
        assert!((pv_result.i_factor[0] - 0.5).abs() < 0.001);

        let near_zero = Scenario::NearZeroCurrent { target_amps: 0.5 };
        let nz_result = near_zero.compute(0, 100, &ctx);
        assert_eq!(nz_result.i_override, [Some(0.5), Some(0.5), Some(0.5)]);
    }

    #[test]
    fn test_scenario_compute_frequency_event_trapezoidal() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let duration_frames = 120;
        let ramp_ms = 500.0;
        let deviation_hz = 0.3;
        let ramp_frames = (ramp_ms / 1000.0 * 120.0) as usize;

        let freq = Scenario::FrequencyEvent {
            deviation_hz,
            ramp_ms,
        };

        let at_start = freq.compute(0, duration_frames, &ctx);
        assert!((at_start.freq_offset - 0.0).abs() < 0.001);

        let at_mid_ramp = freq.compute(ramp_frames / 2, duration_frames, &ctx);
        assert!(at_mid_ramp.freq_offset > 0.0);
        assert!(at_mid_ramp.freq_offset < deviation_hz);

        let at_ramp_end = freq.compute(ramp_frames, duration_frames, &ctx);
        assert!((at_ramp_end.freq_offset - deviation_hz).abs() < 0.001);

        let at_ramp_down = freq.compute(ramp_frames + 30, duration_frames, &ctx);
        assert!(at_ramp_down.freq_offset < deviation_hz);
        assert!(at_ramp_down.freq_offset > 0.0);

        let at_end = freq.compute(duration_frames - 1, duration_frames, &ctx);
        assert!((at_end.freq_offset - 0.0).abs() < 0.001);
    }

    #[test]
    fn test_scenario_compute_angle_jump_selected_phases() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);

        let angle = Scenario::AngleJump {
            delta_deg: 10.0,
            phases: [true, false, false],
        };
        let result = angle.compute(50, 100, &ctx);

        let expected_rad = 10.0_f32.to_radians();
        assert!((result.angle_offset[0] - expected_rad).abs() < 0.001);
        assert!(result.angle_offset[1].abs() < 0.001);
        assert!(result.angle_offset[2].abs() < 0.001);
    }

    #[test]
    fn test_scenario_compute_angle_jump_all_phases() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);

        let angle = Scenario::AngleJump {
            delta_deg: 15.0,
            phases: [true, true, true],
        };
        let result = angle.compute(0, 100, &ctx);

        let expected_rad = 15.0_f32.to_radians();
        for i in 0..3 {
            assert!(
                (result.angle_offset[i] - expected_rad).abs() < 0.001,
                "phase {}: expected {:.4}, got {:.4}",
                i,
                expected_rad,
                result.angle_offset[i]
            );
        }
    }

    #[test]
    fn test_scenario_compute_fault_variant() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let fault = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToGround(Phase::A),
            severity_pu: 0.4,
            fault_current_multiplier: 5.0,
        };
        let result = fault.compute(0, 100, &ctx);
        assert_eq!(result.v_factor, [0.4, 1.0, 1.0]);
        assert_eq!(result.i_factor, [5.0, 1.0, 1.0]);
    }

    #[test]
    fn test_scenario_compute_encoding_variants() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);

        let int16 = Scenario::Int16Boundary { target_scale: 0.99 };
        let result = int16.compute(0, 100, &ctx);
        assert_ne!(result.v_factor, [1.0, 1.0, 1.0]);

        let ts = Scenario::TimestampRollover;
        assert_eq!(ts.compute(0, 100, &ctx), FrameModifiers::default());
    }
}
