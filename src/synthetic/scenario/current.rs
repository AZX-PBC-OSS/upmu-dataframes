use super::{FrameModifiers, Scenario, ScenarioContext};

const MOTOR_VOLTAGE_RECOVERY_THRESHOLD: f32 = 0.33;

pub fn validate_motor_start_params(inrush_multiplier: f32, v_dip_pu: f32) -> Result<(), String> {
    if inrush_multiplier <= 1.0 {
        return Err(format!(
            "inrush_multiplier must be > 1.0 for motor start, got {}",
            inrush_multiplier
        ));
    }
    if !(0.0..=1.0).contains(&v_dip_pu) {
        return Err(format!("v_dip_pu must be in [0.0, 1.0], got {}", v_dip_pu));
    }
    Ok(())
}

pub fn validate_pv_cloud_params(ramp_depth_pct: f32) -> Result<(), String> {
    if !(0.0..=100.0).contains(&ramp_depth_pct) {
        return Err(format!(
            "ramp_depth_pct must be in [0.0, 100.0], got {}",
            ramp_depth_pct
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
        Scenario::MotorStart {
            inrush_multiplier,
            v_dip_pu,
        } => {
            if duration_frames == 0 || ctx.data_rate == 0 || *inrush_multiplier <= 1.0 {
                return FrameModifiers::default();
            }
            let mut mods = FrameModifiers::default();
            let progress = frame_offset as f32 / duration_frames as f32;
            let v_factor = v_dip_pu
                + (1.0 - v_dip_pu) * (progress / MOTOR_VOLTAGE_RECOVERY_THRESHOLD).min(1.0);
            mods.v_factor = [v_factor; 3];

            let t = frame_offset as f32 / ctx.data_rate as f32;
            let duration_sec = duration_frames as f32 / ctx.data_rate as f32;
            let tau = duration_sec / inrush_multiplier.ln();
            let i_factor = 1.0 + (inrush_multiplier - 1.0) * (-t / tau).exp();
            mods.i_factor = [i_factor; 3];
            mods
        }
        Scenario::PvCloudTransient { ramp_depth_pct } => {
            if duration_frames == 0 {
                return FrameModifiers::default();
            }
            let mut mods = FrameModifiers::default();
            let progress = frame_offset as f32 / duration_frames as f32;
            let max_reduction = (ramp_depth_pct / 100.0).clamp(0.0, 0.95);
            let ramp = if progress < 0.5 {
                1.0 - max_reduction * (progress / 0.5)
            } else {
                1.0 - max_reduction * ((1.0 - progress) / 0.5)
            };
            mods.i_factor = [ramp; 3];
            mods
        }
        Scenario::NearZeroCurrent { target_amps } => {
            let clamped = target_amps.max(0.0);
            FrameModifiers {
                i_override: [clamped; 3].map(Some),
                ..Default::default()
            }
        }
        _ => unreachable!("current::compute called with non-current scenario"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_motor_start_valid() {
        assert!(validate_motor_start_params(6.0, 0.88).is_ok());
        assert!(validate_motor_start_params(2.0, 0.5).is_ok());
    }

    #[test]
    fn test_validate_motor_start_invalid_multiplier() {
        assert!(validate_motor_start_params(1.0, 0.88).is_err());
        assert!(validate_motor_start_params(0.5, 0.88).is_err());
        assert!(validate_motor_start_params(-1.0, 0.88).is_err());
    }

    #[test]
    fn test_validate_motor_start_invalid_v_dip() {
        assert!(validate_motor_start_params(6.0, 1.1).is_err());
        assert!(validate_motor_start_params(6.0, -0.1).is_err());
    }

    #[test]
    fn test_validate_pv_cloud_valid() {
        assert!(validate_pv_cloud_params(50.0).is_ok());
        assert!(validate_pv_cloud_params(0.0).is_ok());
        assert!(validate_pv_cloud_params(100.0).is_ok());
    }

    #[test]
    fn test_validate_pv_cloud_invalid() {
        assert!(validate_pv_cloud_params(-1.0).is_err());
        assert!(validate_pv_cloud_params(101.0).is_err());
    }

    #[test]
    fn test_motor_start_current_starts_at_multiplier() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let motor = Scenario::MotorStart {
            inrush_multiplier: 6.0,
            v_dip_pu: 0.88,
        };
        let result = compute(&motor, 0, 100, &ctx);
        assert!((result.i_factor[0] - 6.0).abs() < 0.001);
    }

    #[test]
    fn test_motor_start_current_decays_to_expected_end_value() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let motor = Scenario::MotorStart {
            inrush_multiplier: 6.0,
            v_dip_pu: 0.88,
        };
        let result = compute(&motor, 100, 100, &ctx);
        let expected_end = 2.0 - 1.0 / 6.0;
        assert!((result.i_factor[0] - expected_end).abs() < 0.01);
    }

    #[test]
    fn test_motor_start_voltage_starts_at_dip() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let motor = Scenario::MotorStart {
            inrush_multiplier: 6.0,
            v_dip_pu: 0.88,
        };
        let result = compute(&motor, 0, 100, &ctx);
        assert!((result.v_factor[0] - 0.88).abs() < 0.001);
    }

    #[test]
    fn test_motor_start_voltage_recovers_by_one_third() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let motor = Scenario::MotorStart {
            inrush_multiplier: 6.0,
            v_dip_pu: 0.88,
        };
        let result = compute(&motor, 33, 100, &ctx);
        assert!(result.v_factor[0] > 0.99);
    }

    #[test]
    fn test_motor_start_duration_zero_returns_default() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let motor = Scenario::MotorStart {
            inrush_multiplier: 6.0,
            v_dip_pu: 0.88,
        };
        let result = compute(&motor, 0, 0, &ctx);
        assert_eq!(result, FrameModifiers::default());
    }

    #[test]
    fn test_motor_start_data_rate_zero_returns_default() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 0);
        let motor = Scenario::MotorStart {
            inrush_multiplier: 6.0,
            v_dip_pu: 0.88,
        };
        let result = compute(&motor, 50, 100, &ctx);
        assert_eq!(result, FrameModifiers::default());
    }

    #[test]
    fn test_motor_start_invalid_multiplier_returns_default() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let motor = Scenario::MotorStart {
            inrush_multiplier: 0.5,
            v_dip_pu: 0.88,
        };
        // Use frame_offset=0 where v_dip_pu would produce non-default v_factor
        // to verify the guard returns true default before any mutation
        let result = compute(&motor, 0, 100, &ctx);
        assert_eq!(result, FrameModifiers::default());
    }

    #[test]
    fn test_pv_cloud_midpoint_reduction() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let pv = Scenario::PvCloudTransient {
            ramp_depth_pct: 50.0,
        };
        let result = compute(&pv, 50, 100, &ctx);
        let expected = 1.0 - 0.50;
        assert!((result.i_factor[0] - expected).abs() < 0.001);
    }

    #[test]
    fn test_pv_cloud_recovers_at_endpoints() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let pv = Scenario::PvCloudTransient {
            ramp_depth_pct: 50.0,
        };
        let result_start = compute(&pv, 0, 100, &ctx);
        let result_end = compute(&pv, 100, 100, &ctx);
        assert!((result_start.i_factor[0] - 1.0).abs() < 0.001);
        assert!((result_end.i_factor[0] - 1.0).abs() < 0.001);
    }

    #[test]
    fn test_pv_cloud_always_positive() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let pv = Scenario::PvCloudTransient {
            ramp_depth_pct: 50.0,
        };
        for offset in 0..=100 {
            let result = compute(&pv, offset, 100, &ctx);
            assert!(
                result.i_factor[0] > 0.0,
                "i_factor at offset {} should be positive",
                offset
            );
        }
    }

    #[test]
    fn test_pv_cloud_duration_zero_returns_default() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let pv = Scenario::PvCloudTransient {
            ramp_depth_pct: 50.0,
        };
        let result = compute(&pv, 0, 0, &ctx);
        assert_eq!(result, FrameModifiers::default());
    }

    #[test]
    fn test_pv_cloud_no_reduction_at_zero_pct() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let pv = Scenario::PvCloudTransient {
            ramp_depth_pct: 0.0,
        };
        let result = compute(&pv, 50, 100, &ctx);
        assert!((result.i_factor[0] - 1.0).abs() < 0.001);
    }

    #[test]
    fn test_pv_cloud_clamped_at_max_pct() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let pv = Scenario::PvCloudTransient {
            ramp_depth_pct: 100.0,
        };
        let result = compute(&pv, 50, 100, &ctx);
        let expected = 1.0 - 0.95;
        assert!((result.i_factor[0] - expected).abs() < 0.001);
    }

    #[test]
    fn test_near_zero_current_override() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let near_zero = Scenario::NearZeroCurrent { target_amps: 0.5 };
        let result = compute(&near_zero, 50, 100, &ctx);
        assert_eq!(result.i_override, [Some(0.5), Some(0.5), Some(0.5)]);
    }

    #[test]
    fn test_near_zero_current_zero_amps() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let near_zero = Scenario::NearZeroCurrent { target_amps: 0.0 };
        let result = compute(&near_zero, 50, 100, &ctx);
        assert_eq!(result.i_override, [Some(0.0), Some(0.0), Some(0.0)]);
    }
}
