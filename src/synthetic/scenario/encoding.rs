use super::{FrameModifiers, Scenario, ScenarioContext};
use crate::c37118::scales::phunit_to_magnitude_scale;

const MAX_TARGET_SCALE: f32 = 0.99;

pub fn validate_target_scale(scale: f32) -> Result<f32, String> {
    if scale <= 0.0 || scale > 1.0 {
        return Err(format!("target_scale must be in (0.0, 1.0], got {}", scale));
    }
    Ok(scale.min(MAX_TARGET_SCALE))
}

pub fn compute(
    scenario: &Scenario,
    _frame_offset: usize,
    _duration_frames: usize,
    ctx: &ScenarioContext,
) -> FrameModifiers {
    match scenario {
        Scenario::Int16Boundary { target_scale } => {
            let target_scale = validate_target_scale(*target_scale).unwrap_or(MAX_TARGET_SCALE);
            let magnitude_scale = phunit_to_magnitude_scale(ctx.phunit_scale);
            let target_int16 = target_scale * 32767.0;
            let target_magnitude = target_int16 / magnitude_scale;
            let v_factor = target_magnitude / ctx.voltage_base_ln;

            FrameModifiers {
                v_factor: [v_factor, v_factor, v_factor],
                ..Default::default()
            }
        }
        Scenario::TimestampRollover => FrameModifiers::default(),
        _ => {
            debug_assert!(
                false,
                "encoding::compute only handles Int16Boundary/TimestampRollover, got {:?}",
                scenario
            );
            FrameModifiers::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_int16_boundary_default_scale() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let scenario = Scenario::Int16Boundary { target_scale: 0.99 };
        let result = scenario.compute(0, 100, &ctx);

        let magnitude_scale = 100000.0 / 1000.0;
        let target_int16 = 0.99 * 32767.0;
        let target_magnitude = target_int16 / magnitude_scale;
        let expected_v_factor = target_magnitude / 7200.0;

        for i in 0..3 {
            assert!(
                (result.v_factor[i] - expected_v_factor).abs() < 0.001,
                "v_factor[{}]: expected {}, got {}",
                i,
                expected_v_factor,
                result.v_factor[i]
            );
        }
    }

    #[test]
    fn test_int16_boundary_produces_values_near_max_int16() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let scenario = Scenario::Int16Boundary { target_scale: 0.99 };
        let result = scenario.compute(50, 100, &ctx);

        let magnitude_scale = 100000.0 / 1000.0;
        let v_mag = ctx.voltage_base_ln * result.v_factor[0];
        let int16_value = v_mag * magnitude_scale;

        assert!(
            int16_value <= 32767.0,
            "int16 value must not exceed i16::MAX: got {}",
            int16_value
        );
        assert!(
            (int16_value - 0.99 * 32767.0).abs() < 100.0,
            "int16 value should be near 99% of max: expected ~{}, got {}",
            0.99 * 32767.0,
            int16_value
        );
    }

    #[test]
    fn test_int16_boundary_different_phunit_scale() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 10000, 120);
        let scenario = Scenario::Int16Boundary { target_scale: 0.95 };
        let result = scenario.compute(0, 100, &ctx);

        let magnitude_scale = 100000.0 / 10000.0;
        let v_mag = ctx.voltage_base_ln * result.v_factor[0];
        let int16_value = v_mag * magnitude_scale;

        assert!(
            int16_value <= 32767.0,
            "int16 value must not exceed i16::MAX: got {}",
            int16_value
        );
        assert!(
            (int16_value - 0.95 * 32767.0).abs() < 100.0,
            "int16 value should be near 95% of max: expected ~{}, got {}",
            0.95 * 32767.0,
            int16_value
        );
    }

    #[test]
    fn test_timestamp_rollover_returns_default() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let scenario = Scenario::TimestampRollover;
        let result = scenario.compute(0, 100, &ctx);

        assert_eq!(result, FrameModifiers::default());
    }

    #[test]
    fn test_int16_boundary_float32_mode() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 0, 120);
        let scenario = Scenario::Int16Boundary { target_scale: 0.99 };
        let result = scenario.compute(0, 100, &ctx);

        let magnitude_scale = 1000.0;
        let v_mag = ctx.voltage_base_ln * result.v_factor[0];
        let int16_value = v_mag * magnitude_scale;
        let expected = 0.99 * 32767.0;

        assert!(
            int16_value <= 32767.0,
            "int16 value must not exceed i16::MAX: got {}",
            int16_value
        );
        assert!(
            (int16_value - expected).abs() < 100.0,
            "int16 value should be near {} even in float32 mode, got {}",
            expected,
            int16_value
        );
    }

    #[test]
    fn test_validate_target_scale_valid() {
        assert_eq!(validate_target_scale(0.5).unwrap(), 0.5);
        assert_eq!(validate_target_scale(1.0).unwrap(), 0.99);
        assert_eq!(validate_target_scale(0.99).unwrap(), 0.99);
    }

    #[test]
    fn test_validate_target_scale_invalid() {
        assert!(validate_target_scale(0.0).is_err());
        assert!(validate_target_scale(-1.0).is_err());
        assert!(validate_target_scale(1.1).is_err());
        assert!(validate_target_scale(2.0).is_err());
    }

    #[test]
    fn test_int16_boundary_caps_at_max() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let scenario = Scenario::Int16Boundary { target_scale: 1.5 };
        let result = scenario.compute(0, 100, &ctx);

        let magnitude_scale = 100000.0 / 1000.0;
        let v_mag = ctx.voltage_base_ln * result.v_factor[0];
        let int16_value = v_mag * magnitude_scale;

        assert!(
            int16_value <= 32767.0,
            "int16 value should be capped at i16::MAX, got {}",
            int16_value
        );
    }
}
