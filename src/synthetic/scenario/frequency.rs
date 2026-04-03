use super::{FrameModifiers, Scenario, ScenarioContext};

pub fn validate_frequency_event(deviation_hz: f32, ramp_ms: f32) -> Result<(), String> {
    if deviation_hz.is_nan() || deviation_hz.is_infinite() {
        return Err(format!("deviation_hz must be finite, got {}", deviation_hz));
    }
    if deviation_hz.abs() > 1.0 {
        return Err(format!(
            "deviation_hz must be in [-1.0, 1.0], got {}",
            deviation_hz
        ));
    }
    if ramp_ms.is_nan() || ramp_ms.is_infinite() {
        return Err(format!("ramp_ms must be finite, got {}", ramp_ms));
    }
    if ramp_ms < 0.0 {
        return Err(format!("ramp_ms must be >= 0, got {}", ramp_ms));
    }
    Ok(())
}

pub fn validate_angle_jump(delta_deg: f32, _phases: [bool; 3]) -> Result<(), String> {
    if delta_deg.is_nan() || delta_deg.is_infinite() {
        return Err(format!("delta_deg must be finite, got {}", delta_deg));
    }
    if delta_deg.abs() > 180.0 {
        return Err(format!(
            "delta_deg should be in [-180.0, 180.0], got {}",
            delta_deg
        ));
    }
    Ok(())
}

pub fn compute(
    scenario: &Scenario,
    frame_offset: usize,
    duration_frames: usize,
    ctx: &ScenarioContext,
) -> FrameModifiers {
    match scenario {
        Scenario::FrequencyEvent {
            deviation_hz,
            ramp_ms,
        } => {
            let ramp_frames = (*ramp_ms / 1000.0 * ctx.data_rate as f32) as usize;
            let total_ramp_frames = ramp_frames.saturating_mul(2);

            let effective_ramp;
            let peak_deviation;

            if total_ramp_frames == 0 {
                effective_ramp = 0;
                peak_deviation = *deviation_hz;
            } else if total_ramp_frames > duration_frames {
                effective_ramp = duration_frames / 2;
                peak_deviation = *deviation_hz;
            } else {
                effective_ramp = ramp_frames;
                peak_deviation = *deviation_hz;
            };

            let freq_offset = if frame_offset >= duration_frames {
                0.0
            } else if effective_ramp == 0 {
                peak_deviation
            } else if frame_offset <= effective_ramp {
                peak_deviation * (frame_offset as f32 / effective_ramp as f32)
            } else if frame_offset < duration_frames - effective_ramp {
                peak_deviation
            } else if frame_offset >= duration_frames - 1 {
                0.0
            } else {
                let ramp_down_offset = frame_offset - (duration_frames - effective_ramp);
                peak_deviation * (1.0 - ramp_down_offset as f32 / effective_ramp as f32)
            };

            FrameModifiers {
                freq_offset,
                ..Default::default()
            }
        }
        Scenario::AngleJump { delta_deg, phases } => {
            let delta_rad = delta_deg.to_radians();
            let angle_offset: [f32; 3] =
                std::array::from_fn(|i| if phases[i] { delta_rad } else { 0.0 });
            FrameModifiers {
                angle_offset,
                ..Default::default()
            }
        }
        other => {
            unreachable!(
                "frequency::compute received {:?} - dispatcher should only pass FrequencyEvent/AngleJump",
                other
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_frequency_event_ramp_up() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let freq = Scenario::FrequencyEvent {
            deviation_hz: 0.3,
            ramp_ms: 500.0,
        };
        let ramp_frames = (500.0 / 1000.0 * 120.0) as usize;

        let at_frame_0 = freq.compute(0, 120, &ctx);
        assert!((at_frame_0.freq_offset - 0.0).abs() < 0.001);

        let at_mid_ramp = freq.compute(ramp_frames / 2, 120, &ctx);
        assert!(at_mid_ramp.freq_offset > at_frame_0.freq_offset);
        assert!(at_mid_ramp.freq_offset < 0.3);

        let at_ramp_end = freq.compute(ramp_frames, 120, &ctx);
        assert!((at_ramp_end.freq_offset - 0.3).abs() < 0.001);
    }

    #[test]
    fn test_frequency_event_hold() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let freq = Scenario::FrequencyEvent {
            deviation_hz: 0.3,
            ramp_ms: 500.0,
        };
        let ramp_frames = (500.0 / 1000.0 * 120.0) as usize;
        let hold_start = ramp_frames;
        let hold_end = 120 - ramp_frames;

        let at_hold_start = freq.compute(hold_start, 120, &ctx);
        assert!((at_hold_start.freq_offset - 0.3).abs() < 0.001);

        let at_hold_mid = freq.compute((hold_start + hold_end) / 2, 120, &ctx);
        assert!((at_hold_mid.freq_offset - 0.3).abs() < 0.001);
    }

    #[test]
    fn test_frequency_event_ramp_down() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let freq = Scenario::FrequencyEvent {
            deviation_hz: 0.3,
            ramp_ms: 500.0,
        };
        let ramp_frames = (500.0 / 1000.0 * 120.0) as usize;
        let hold_end = 120 - ramp_frames;

        let at_ramp_down_start = freq.compute(hold_end, 120, &ctx);
        assert!((at_ramp_down_start.freq_offset - 0.3).abs() < 0.001);

        let at_ramp_down_mid = freq.compute(hold_end + ramp_frames / 2, 120, &ctx);
        assert!(at_ramp_down_mid.freq_offset < 0.3);
        assert!(at_ramp_down_mid.freq_offset > 0.0);
    }

    #[test]
    fn test_angle_jump_phase_a_only() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let angle = Scenario::AngleJump {
            delta_deg: 10.0,
            phases: [true, false, false],
        };
        let result = angle.compute(50, 100, &ctx);

        let expected = 10.0_f32.to_radians();
        assert!((result.angle_offset[0] - expected).abs() < 0.001);
        assert!(result.angle_offset[1].abs() < 0.001);
        assert!(result.angle_offset[2].abs() < 0.001);
    }

    #[test]
    fn test_angle_jump_phase_bc_only() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let angle = Scenario::AngleJump {
            delta_deg: 20.0,
            phases: [false, true, true],
        };
        let result = angle.compute(0, 100, &ctx);

        let expected = 20.0_f32.to_radians();
        assert!(result.angle_offset[0].abs() < 0.001);
        assert!((result.angle_offset[1] - expected).abs() < 0.001);
        assert!((result.angle_offset[2] - expected).abs() < 0.001);
    }

    #[test]
    fn test_frequency_event_overlapping_ramps_triangular() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let freq = Scenario::FrequencyEvent {
            deviation_hz: 0.3,
            ramp_ms: 1000.0,
        };

        let at_start = freq.compute(0, 120, &ctx);
        assert!((at_start.freq_offset - 0.0).abs() < 0.001);

        let at_mid = freq.compute(60, 120, &ctx);
        assert!((at_mid.freq_offset - 0.3).abs() < 0.001);

        let at_end = freq.compute(119, 120, &ctx);
        assert!((at_end.freq_offset - 0.0).abs() < 0.001);
    }

    #[test]
    fn test_frequency_event_negative_deviation() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let freq = Scenario::FrequencyEvent {
            deviation_hz: -0.3,
            ramp_ms: 500.0,
        };

        let at_start = freq.compute(0, 120, &ctx);
        assert!((at_start.freq_offset - 0.0).abs() < 0.001);

        let at_mid = freq.compute(30, 120, &ctx);
        assert!(at_mid.freq_offset < 0.0);

        let at_mid_ramp = freq.compute(60, 120, &ctx);
        assert!((at_mid_ramp.freq_offset - (-0.3)).abs() < 0.001);

        let at_end = freq.compute(119, 120, &ctx);
        assert!((at_end.freq_offset - 0.0).abs() < 0.001);
    }

    #[test]
    fn test_frequency_event_zero_ramp_instant_step() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let freq = Scenario::FrequencyEvent {
            deviation_hz: 0.3,
            ramp_ms: 0.0,
        };

        let at_frame_0 = freq.compute(0, 120, &ctx);
        assert!((at_frame_0.freq_offset - 0.3).abs() < 0.001);

        let at_frame_50 = freq.compute(50, 120, &ctx);
        assert!((at_frame_50.freq_offset - 0.3).abs() < 0.001);

        let at_frame_119 = freq.compute(119, 120, &ctx);
        assert!((at_frame_119.freq_offset - 0.3).abs() < 0.001);
    }

    #[test]
    fn test_frequency_event_zero_deviation() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let freq = Scenario::FrequencyEvent {
            deviation_hz: 0.0,
            ramp_ms: 500.0,
        };

        let at_any_frame = freq.compute(60, 120, &ctx);
        assert!((at_any_frame.freq_offset - 0.0).abs() < 0.001);
    }

    #[test]
    fn test_frequency_event_frame_offset_beyond_duration() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let freq = Scenario::FrequencyEvent {
            deviation_hz: 0.3,
            ramp_ms: 500.0,
        };

        let beyond = freq.compute(200, 120, &ctx);
        assert!((beyond.freq_offset - 0.0).abs() < 0.001);
    }

    #[test]
    fn test_frequency_event_duration_one() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let freq = Scenario::FrequencyEvent {
            deviation_hz: 0.3,
            ramp_ms: 500.0,
        };

        let at_frame_0 = freq.compute(0, 1, &ctx);
        assert!((at_frame_0.freq_offset - 0.3).abs() < 0.001);
    }

    #[test]
    fn test_validate_frequency_event_valid() {
        assert!(validate_frequency_event(0.3, 500.0).is_ok());
        assert!(validate_frequency_event(-0.5, 1000.0).is_ok());
        assert!(validate_frequency_event(0.0, 0.0).is_ok());
        assert!(validate_frequency_event(1.0, 100.0).is_ok());
    }

    #[test]
    fn test_validate_frequency_event_invalid_deviation() {
        assert!(validate_frequency_event(1.5, 500.0).is_err());
        assert!(validate_frequency_event(-1.5, 500.0).is_err());
        assert!(validate_frequency_event(f32::NAN, 500.0).is_err());
        assert!(validate_frequency_event(f32::INFINITY, 500.0).is_err());
    }

    #[test]
    fn test_validate_frequency_event_invalid_ramp_ms() {
        assert!(validate_frequency_event(0.3, -100.0).is_err());
        assert!(validate_frequency_event(0.3, f32::NAN).is_err());
        assert!(validate_frequency_event(0.3, f32::INFINITY).is_err());
    }

    #[test]
    fn test_validate_angle_jump_valid() {
        assert!(validate_angle_jump(10.0, [true, false, false]).is_ok());
        assert!(validate_angle_jump(-45.0, [false, true, true]).is_ok());
        assert!(validate_angle_jump(180.0, [true, true, true]).is_ok());
        assert!(validate_angle_jump(0.0, [false, false, false]).is_ok());
    }

    #[test]
    fn test_validate_angle_jump_invalid() {
        assert!(validate_angle_jump(200.0, [true, false, false]).is_err());
        assert!(validate_angle_jump(-200.0, [true, false, false]).is_err());
        assert!(validate_angle_jump(f32::NAN, [true, false, false]).is_err());
        assert!(validate_angle_jump(f32::INFINITY, [true, false, false]).is_err());
    }
}
