use super::{FrameModifiers, Scenario, ScenarioContext};
use std::f32::consts::TAU;

pub fn validate_voltage_sag(depth_pu: f32) -> Result<(), String> {
    if depth_pu <= 0.0 || depth_pu > 1.0 {
        return Err(format!("depth_pu must be in (0.0, 1.0], got {}", depth_pu));
    }
    Ok(())
}

pub fn validate_voltage_swell(magnitude_pu: f32) -> Result<(), String> {
    if magnitude_pu <= 0.0 || magnitude_pu > 2.0 {
        return Err(format!(
            "magnitude_pu must be in (0.0, 2.0], got {}",
            magnitude_pu
        ));
    }
    Ok(())
}

pub fn validate_cap_switching(
    ring_freq_hz: f32,
    decay_tau_ms: f32,
    amplitude_pu: f32,
) -> Result<(), String> {
    if ring_freq_hz <= 0.0 || ring_freq_hz > 10000.0 {
        return Err(format!(
            "ring_freq_hz must be in (0.0, 10000.0], got {}",
            ring_freq_hz
        ));
    }
    if decay_tau_ms <= 0.0 {
        return Err(format!("decay_tau_ms must be > 0, got {}", decay_tau_ms));
    }
    if amplitude_pu <= 0.0 || amplitude_pu > 1.0 {
        return Err(format!(
            "amplitude_pu must be in (0.0, 1.0], got {}",
            amplitude_pu
        ));
    }
    Ok(())
}

fn voltage_factor_modifier(factor: f32) -> FrameModifiers {
    FrameModifiers {
        v_factor: [factor, factor, factor],
        ..Default::default()
    }
}

pub fn compute(
    scenario: &Scenario,
    frame_offset: usize,
    _duration_frames: usize,
    ctx: &ScenarioContext,
) -> FrameModifiers {
    match scenario {
        Scenario::VoltageSag { depth_pu } => voltage_factor_modifier(*depth_pu),
        Scenario::VoltageSwell { magnitude_pu } => voltage_factor_modifier(*magnitude_pu),
        Scenario::CapSwitching {
            ring_freq_hz,
            decay_tau_ms,
            amplitude_pu,
        } => {
            let t_sec = frame_offset as f32 / ctx.data_rate as f32;
            let ring =
                ctx.voltage_base_ln * amplitude_pu * (-t_sec / (decay_tau_ms / 1000.0)).exp();
            let phase_offsets = [0.0, -TAU / 3.0, TAU / 3.0];
            let v_offset: [f32; 3] = std::array::from_fn(|i| {
                ring * (TAU * ring_freq_hz * t_sec + phase_offsets[i]).sin()
            });
            FrameModifiers {
                v_offset,
                ..Default::default()
            }
        }
        other => {
            debug_assert!(
                matches!(
                    other,
                    Scenario::VoltageSag { .. }
                        | Scenario::VoltageSwell { .. }
                        | Scenario::CapSwitching { .. }
                ),
                "voltage::compute only handles voltage scenarios, got {:?}",
                other
            );
            FrameModifiers::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_voltage_sag_default_v_factor() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let sag = Scenario::VoltageSag { depth_pu: 0.8 };
        let result = compute(&sag, 0, 100, &ctx);
        assert_eq!(result.v_factor, [0.8, 0.8, 0.8]);
    }

    #[test]
    fn test_voltage_swell_default_v_factor() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let swell = Scenario::VoltageSwell { magnitude_pu: 1.15 };
        let result = compute(&swell, 0, 100, &ctx);
        assert_eq!(result.v_factor, [1.15, 1.15, 1.15]);
    }

    #[test]
    fn test_cap_switching_oscillatory_pattern() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let cap = Scenario::CapSwitching {
            ring_freq_hz: 500.0,
            decay_tau_ms: 20.0,
            amplitude_pu: 0.30,
        };
        let result_at_frame_1 = compute(&cap, 1, 100, &ctx);
        let decay_tau_s = 20.0 / 1000.0;
        let frame_at_5tau = (5.0 * decay_tau_s * 120.0) as usize;
        let result_at_5tau = compute(&cap, frame_at_5tau, 100, &ctx);
        let expected_decay = (-5.0_f32).exp();
        let max_at_frame_1: f32 = result_at_frame_1
            .v_offset
            .iter()
            .map(|v| v.abs())
            .fold(0.0, f32::max);
        let max_at_5tau: f32 = result_at_5tau
            .v_offset
            .iter()
            .map(|v| v.abs())
            .fold(0.0, f32::max);
        let ratio = max_at_5tau / max_at_frame_1;
        assert!(
            ratio < 0.02,
            "v_offset at 5*tau should be decayed to ~{:.2} but was {:.2}",
            expected_decay,
            ratio
        );
    }

    #[test]
    fn test_cap_switching_per_phase_offsets() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let cap = Scenario::CapSwitching {
            ring_freq_hz: 500.0,
            decay_tau_ms: 20.0,
            amplitude_pu: 0.30,
        };
        let result = compute(&cap, 0, 100, &ctx);
        let phase_b_from_a = result.v_offset[1] - result.v_offset[0];
        let phase_c_from_a = result.v_offset[2] - result.v_offset[0];
        let expected_phase_diff = (TAU / 3.0).sin() * ctx.voltage_base_ln * 0.30;
        let tolerance = expected_phase_diff.abs() * 0.01;
        assert!((phase_b_from_a - (-expected_phase_diff)).abs() < tolerance);
        assert!((phase_c_from_a - expected_phase_diff).abs() < tolerance);
    }

    #[test]
    fn test_validate_voltage_sag_valid() {
        assert!(validate_voltage_sag(0.5).is_ok());
        assert!(validate_voltage_sag(1.0).is_ok());
    }

    #[test]
    fn test_validate_voltage_sag_invalid() {
        assert!(validate_voltage_sag(0.0).is_err());
        assert!(validate_voltage_sag(-1.0).is_err());
        assert!(validate_voltage_sag(1.1).is_err());
    }

    #[test]
    fn test_validate_voltage_swell_valid() {
        assert!(validate_voltage_swell(1.0).is_ok());
        assert!(validate_voltage_swell(1.5).is_ok());
        assert!(validate_voltage_swell(2.0).is_ok());
    }

    #[test]
    fn test_validate_voltage_swell_invalid() {
        assert!(validate_voltage_swell(0.0).is_err());
        assert!(validate_voltage_swell(2.1).is_err());
    }

    #[test]
    fn test_validate_cap_switching_valid() {
        assert!(validate_cap_switching(500.0, 20.0, 0.30).is_ok());
        assert!(validate_cap_switching(300.0, 100.0, 0.5).is_ok());
    }

    #[test]
    fn test_validate_cap_switching_invalid_decay_tau() {
        assert!(validate_cap_switching(500.0, 0.0, 0.30).is_err());
        assert!(validate_cap_switching(500.0, -1.0, 0.30).is_err());
    }

    #[test]
    fn test_validate_cap_switching_invalid_amplitude() {
        assert!(validate_cap_switching(500.0, 20.0, 0.0).is_err());
        assert!(validate_cap_switching(500.0, 20.0, 1.1).is_err());
    }

    #[test]
    fn test_validate_cap_switching_invalid_frequency() {
        assert!(validate_cap_switching(0.0, 20.0, 0.30).is_err());
        assert!(validate_cap_switching(-100.0, 20.0, 0.30).is_err());
    }

    #[test]
    fn test_voltage_factor_modifier() {
        let mods = voltage_factor_modifier(0.5);
        assert_eq!(mods.v_factor, [0.5, 0.5, 0.5]);
    }

    #[test]
    fn test_cap_switching_zero_frame_offset() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let cap = Scenario::CapSwitching {
            ring_freq_hz: 500.0,
            decay_tau_ms: 20.0,
            amplitude_pu: 0.30,
        };
        let result = compute(&cap, 0, 100, &ctx);
        let ring_amplitude = ctx.voltage_base_ln * 0.30;
        let phase_offsets = [0.0, -TAU / 3.0, TAU / 3.0];
        for (i, offset) in phase_offsets.iter().enumerate() {
            let expected = ring_amplitude * offset.sin();
            assert!(
                (result.v_offset[i] - expected).abs() < 1.0,
                "phase {}: expected {:.1}, got {:.1}",
                i,
                expected,
                result.v_offset[i]
            );
        }
    }

    #[test]
    fn test_cap_switching_high_frequency_ring() {
        let ctx = ScenarioContext::new(7200.0, 300.0, 1000, 120);
        let cap = Scenario::CapSwitching {
            ring_freq_hz: 800.0,
            decay_tau_ms: 50.0,
            amplitude_pu: 0.20,
        };
        let result_frame_0 = compute(&cap, 0, 100, &ctx);
        let result_frame_60 = compute(&cap, 60, 100, &ctx);
        let max_at_0: f32 = result_frame_0
            .v_offset
            .iter()
            .map(|v| v.abs())
            .fold(0.0, f32::max);
        let max_at_60: f32 = result_frame_60
            .v_offset
            .iter()
            .map(|v| v.abs())
            .fold(0.0, f32::max);
        assert!(max_at_60 < max_at_0);
    }
}
