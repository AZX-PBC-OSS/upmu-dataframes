use super::{
    FaultType, FrameModifiers, Scenario, ScenarioContext, validate_fault_current_multiplier,
    validate_severity_pu,
};

const LLG_UNFAULTED_ELEVATION_FACTOR: f32 = 0.05;

pub fn compute(
    scenario: &Scenario,
    _frame_offset: usize,
    _duration_frames: usize,
    _ctx: &ScenarioContext,
) -> FrameModifiers {
    match scenario {
        Scenario::UnbalancedFault {
            fault_type,
            severity_pu,
            fault_current_multiplier,
        } => compute_unbalanced_fault(*fault_type, *severity_pu, *fault_current_multiplier)
            .unwrap_or_default(),
        other => {
            debug_assert!(
                false,
                "fault::compute only handles UnbalancedFault scenarios, got {:?}",
                other
            );
            FrameModifiers::default()
        }
    }
}

fn compute_unbalanced_fault(
    fault_type: FaultType,
    severity_pu: f32,
    fault_current_multiplier: f32,
) -> Result<FrameModifiers, String> {
    validate_severity_pu(severity_pu)?;
    validate_fault_current_multiplier(fault_current_multiplier)?;

    let mut mods = FrameModifiers {
        v_factor: [1.0; 3],
        i_factor: [1.0; 3],
        angle_offset: [0.0; 3],
        ..Default::default()
    };

    match fault_type {
        FaultType::LineToGround(faulted_phase) => {
            let idx = faulted_phase.index();
            mods.v_factor[idx] = severity_pu;
            mods.i_factor[idx] = fault_current_multiplier;
        }
        FaultType::LineToLine(phase1, phase2) => {
            if phase1 == phase2 {
                return Err(format!(
                    "LineToLine fault requires distinct phases, got {:?}",
                    phase1
                ));
            }
            let idx1 = phase1.index();
            let idx2 = phase2.index();

            mods.v_factor[idx1] = severity_pu;
            mods.v_factor[idx2] = severity_pu;

            let angle_offset = (1.0 - severity_pu).asin();
            mods.angle_offset[idx1] = angle_offset;
            mods.angle_offset[idx2] = -angle_offset;

            mods.i_factor[idx1] = fault_current_multiplier;
            mods.i_factor[idx2] = fault_current_multiplier;
        }
        FaultType::LineToLineToGround(phase1, phase2) => {
            if phase1 == phase2 {
                return Err(format!(
                    "LineToLineToGround fault requires distinct phases, got {:?}",
                    phase1
                ));
            }
            let idx1 = phase1.index();
            let idx2 = phase2.index();
            let third = 3 - idx1 - idx2;

            mods.v_factor[idx1] = severity_pu;
            mods.v_factor[idx2] = severity_pu;
            mods.v_factor[third] = 1.0 + (1.0 - severity_pu) * LLG_UNFAULTED_ELEVATION_FACTOR;

            mods.i_factor[idx1] = fault_current_multiplier;
            mods.i_factor[idx2] = fault_current_multiplier;
        }
    }

    Ok(mods)
}

#[cfg(test)]
mod tests {
    use super::super::{FaultType, Phase, Scenario};
    use super::*;

    fn ctx() -> ScenarioContext {
        ScenarioContext::new(7200.0, 300.0, 1000, 120)
    }

    #[test]
    fn test_line_to_ground_fault_affects_one_phase() {
        let fault = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToGround(Phase::A),
            severity_pu: 0.3,
            fault_current_multiplier: 5.0,
        };
        let result = compute(&fault, 0, 100, &ctx());
        assert_eq!(result.v_factor, [0.3, 1.0, 1.0]);
        assert_eq!(result.i_factor, [5.0, 1.0, 1.0]);
    }

    #[test]
    fn test_line_to_ground_fault_b_phase() {
        let fault = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToGround(Phase::B),
            severity_pu: 0.5,
            fault_current_multiplier: 7.0,
        };
        let result = compute(&fault, 0, 100, &ctx());
        assert_eq!(result.v_factor, [1.0, 0.5, 1.0]);
        assert_eq!(result.i_factor, [1.0, 7.0, 1.0]);
    }

    #[test]
    fn test_line_to_line_fault_affects_two_phases() {
        let fault = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToLine(Phase::A, Phase::B),
            severity_pu: 0.4,
            fault_current_multiplier: 5.0,
        };
        let result = compute(&fault, 0, 100, &ctx());
        assert_eq!(result.v_factor, [0.4, 0.4, 1.0]);
        assert_eq!(result.i_factor, [5.0, 5.0, 1.0]);
    }

    #[test]
    fn test_line_to_line_fault_angle_offsets() {
        let fault = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToLine(Phase::A, Phase::B),
            severity_pu: 0.4,
            fault_current_multiplier: 5.0,
        };
        let result = compute(&fault, 0, 100, &ctx());
        let expected_offset: f32 = (1.0_f32 - 0.4).asin();
        assert!((result.angle_offset[0] - expected_offset).abs() < 0.001);
        assert!((result.angle_offset[1] - (-expected_offset)).abs() < 0.001);
        assert!((result.angle_offset[2] - 0.0).abs() < 0.001);
    }

    #[test]
    fn test_line_to_line_fault_bc_phases() {
        let fault = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToLine(Phase::B, Phase::C),
            severity_pu: 0.6,
            fault_current_multiplier: 8.0,
        };
        let result = compute(&fault, 0, 100, &ctx());
        assert_eq!(result.v_factor, [1.0, 0.6, 0.6]);
        assert_eq!(result.i_factor, [1.0, 8.0, 8.0]);
    }

    #[test]
    fn test_line_to_line_to_ground_fault_two_phases_elevated_third() {
        let fault = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToLineToGround(Phase::A, Phase::B),
            severity_pu: 0.4,
            fault_current_multiplier: 5.0,
        };
        let result = compute(&fault, 0, 100, &ctx());
        assert_eq!(result.v_factor, [0.4, 0.4, 1.03]);
        assert_eq!(result.i_factor, [5.0, 5.0, 1.0]);
    }

    #[test]
    fn test_line_to_line_to_ground_fault_ca_phases() {
        let fault = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToLineToGround(Phase::C, Phase::A),
            severity_pu: 0.2,
            fault_current_multiplier: 3.0,
        };
        let result = compute(&fault, 0, 100, &ctx());
        assert_eq!(result.v_factor, [0.2, 1.04, 0.2]);
        assert_eq!(result.i_factor, [3.0, 1.0, 3.0]);
    }

    #[test]
    fn test_unbalanced_fault_positive_sequence_reduced() {
        let fault = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToGround(Phase::A),
            severity_pu: 0.4,
            fault_current_multiplier: 5.0,
        };
        let result = compute(&fault, 0, 100, &ctx());
        let avg_v = (result.v_factor[0] + result.v_factor[1] + result.v_factor[2]) / 3.0;
        assert!(avg_v < 1.0);
        assert!(avg_v > 0.0);
    }

    #[test]
    fn test_fault_current_multiplier_independent_of_voltage_severity() {
        let fault_low = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToGround(Phase::A),
            severity_pu: 0.3,
            fault_current_multiplier: 5.0,
        };
        let fault_high = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToGround(Phase::A),
            severity_pu: 0.8,
            fault_current_multiplier: 5.0,
        };
        let result_low = compute(&fault_low, 0, 100, &ctx());
        let result_high = compute(&fault_high, 0, 100, &ctx());
        assert_eq!(result_low.i_factor[0], result_high.i_factor[0]);
        assert_ne!(result_low.v_factor[0], result_high.v_factor[0]);
    }

    #[test]
    fn test_default_fault_params() {
        let fault = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToGround(Phase::A),
            severity_pu: 0.4,
            fault_current_multiplier: 5.0,
        };
        let result = compute(&fault, 0, 100, &ctx());
        assert_eq!(result.v_factor, [0.4, 1.0, 1.0]);
        assert_eq!(result.i_factor, [5.0, 1.0, 1.0]);
    }

    #[test]
    fn test_lg_fault_severity_min() {
        let fault = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToGround(Phase::A),
            severity_pu: 0.001,
            fault_current_multiplier: 5.0,
        };
        let result = compute(&fault, 0, 100, &ctx());
        assert!((result.v_factor[0] - 0.001).abs() < 0.0001);
    }

    #[test]
    fn test_lg_fault_severity_max() {
        let fault = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToGround(Phase::A),
            severity_pu: 1.0,
            fault_current_multiplier: 5.0,
        };
        let result = compute(&fault, 0, 100, &ctx());
        assert_eq!(result.v_factor, [1.0, 1.0, 1.0]);
    }

    #[test]
    fn test_ll_fault_same_phase_rejected() {
        let fault = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToLine(Phase::A, Phase::A),
            severity_pu: 0.4,
            fault_current_multiplier: 5.0,
        };
        let result = compute(&fault, 0, 100, &ctx());
        assert_eq!(result, FrameModifiers::default());
    }

    #[test]
    fn test_llg_fault_same_phase_rejected() {
        let fault = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToLineToGround(Phase::B, Phase::B),
            severity_pu: 0.4,
            fault_current_multiplier: 5.0,
        };
        let result = compute(&fault, 0, 100, &ctx());
        assert_eq!(result, FrameModifiers::default());
    }

    #[test]
    fn test_invalid_severity_returns_default() {
        let fault = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToGround(Phase::A),
            severity_pu: 1.5,
            fault_current_multiplier: 5.0,
        };
        let result = compute(&fault, 0, 100, &ctx());
        assert_eq!(result, FrameModifiers::default());
    }

    #[test]
    fn test_invalid_fault_current_multiplier_returns_default() {
        let fault = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToGround(Phase::A),
            severity_pu: 0.4,
            fault_current_multiplier: 0.0,
        };
        let result = compute(&fault, 0, 100, &ctx());
        assert_eq!(result, FrameModifiers::default());
    }

    #[test]
    fn test_llg_third_phase_all_combinations() {
        let fault_ab = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToLineToGround(Phase::A, Phase::B),
            severity_pu: 0.5,
            fault_current_multiplier: 5.0,
        };
        let result_ab = compute(&fault_ab, 0, 100, &ctx());
        assert_eq!(result_ab.v_factor[2], 1.025);

        let fault_bc = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToLineToGround(Phase::B, Phase::C),
            severity_pu: 0.5,
            fault_current_multiplier: 5.0,
        };
        let result_bc = compute(&fault_bc, 0, 100, &ctx());
        assert_eq!(result_bc.v_factor[0], 1.025);

        let fault_ca = Scenario::UnbalancedFault {
            fault_type: FaultType::LineToLineToGround(Phase::C, Phase::A),
            severity_pu: 0.5,
            fault_current_multiplier: 5.0,
        };
        let result_ca = compute(&fault_ca, 0, 100, &ctx());
        assert_eq!(result_ca.v_factor[1], 1.025);
    }
}
