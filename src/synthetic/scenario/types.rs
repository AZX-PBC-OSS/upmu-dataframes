#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    A,
    B,
    C,
}

impl Phase {
    pub fn index(&self) -> usize {
        match self {
            Phase::A => 0,
            Phase::B => 1,
            Phase::C => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultType {
    LineToGround(Phase),
    LineToLine(Phase, Phase),
    LineToLineToGround(Phase, Phase),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScenarioInstance {
    pub scenario: super::Scenario,
    pub start_frame: usize,
    pub duration_frames: usize,
}

impl ScenarioInstance {
    pub fn is_active(&self, frame_idx: usize) -> bool {
        frame_idx >= self.start_frame && frame_idx < self.start_frame + self.duration_frames
    }

    pub fn frame_offset(&self, frame_idx: usize) -> usize {
        frame_idx.saturating_sub(self.start_frame)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScenarioContext {
    pub voltage_base_ln: f32,
    pub current_base: f32,
    pub phunit_scale: u32,
    pub data_rate: i16,
}

impl ScenarioContext {
    pub fn new(voltage_base_ln: f32, current_base: f32, phunit_scale: u32, data_rate: i16) -> Self {
        Self {
            voltage_base_ln,
            current_base,
            phunit_scale,
            data_rate,
        }
    }
}

use crate::c37118::types::status::StatWord;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhasorOverride {
    Zero,
    NaN,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FrameModifiers {
    pub v_factor: [f32; 3],
    pub v_offset: [f32; 3],
    pub i_factor: [f32; 3],
    pub i_override: [Option<f32>; 3],
    pub angle_offset: [f32; 3],
    pub freq_offset: f32,
    pub freq_override: Option<f32>,
    pub stat_override: Option<StatWord>,
    pub time_quality_override: Option<u8>,
    pub phasor_override: Option<PhasorOverride>,
    /// If true, this frame should not be emitted (simulates a missed/dropped frame).
    pub skip_frame: bool,
    /// If true, this frame should be emitted twice with an identical timestamp.
    pub duplicate_frame: bool,
    /// Nanosecond offset added to the nominal frame timestamp (timing jitter).
    pub timestamp_jitter_ns: i64,
}

impl Default for FrameModifiers {
    fn default() -> Self {
        Self {
            v_factor: [1.0; 3],
            v_offset: [0.0; 3],
            i_factor: [1.0; 3],
            i_override: [None; 3],
            angle_offset: [0.0; 3],
            freq_offset: 0.0,
            freq_override: None,
            stat_override: None,
            time_quality_override: None,
            phasor_override: None,
            skip_frame: false,
            duplicate_frame: false,
            timestamp_jitter_ns: 0,
        }
    }
}

impl FrameModifiers {
    pub fn accumulate(&mut self, other: &FrameModifiers) {
        for i in 0..3 {
            self.v_factor[i] *= other.v_factor[i];
            self.v_offset[i] += other.v_offset[i];
            self.i_factor[i] *= other.i_factor[i];
            self.angle_offset[i] += other.angle_offset[i];
            if other.i_override[i].is_some() {
                self.i_override[i] = other.i_override[i];
            }
        }
        self.freq_offset += other.freq_offset;
        if other.freq_override.is_some() {
            self.freq_override = other.freq_override;
        }
        if let Some(other_stat) = other.stat_override {
            self.stat_override = Some(match self.stat_override {
                Some(current_stat) => Self::merge_stat_words(current_stat, other_stat),
                None => other_stat,
            });
        }
        if other.time_quality_override.is_some() {
            self.time_quality_override = other.time_quality_override;
        }
        if other.phasor_override.is_some() {
            self.phasor_override = other.phasor_override;
        }
        if other.skip_frame {
            self.skip_frame = true;
        }
        if other.duplicate_frame {
            self.duplicate_frame = true;
        }
        self.timestamp_jitter_ns += other.timestamp_jitter_ns;
    }

    // Merges two StatWords, giving priority to the non-default value for each field.
    // `UnlockedTime::Lt10s` is used as a "no override" sentinel: a scenario that does
    // not intend to set unlocked_time leaves it at the default Lt10s, and this function
    // treats Lt10s as "keep current". This means an explicit Lt10s value from a scenario
    // cannot be propagated through accumulation.
    fn merge_stat_words(
        current: crate::c37118::types::status::StatWord,
        other: crate::c37118::types::status::StatWord,
    ) -> crate::c37118::types::status::StatWord {
        use crate::c37118::types::status::{
            DataError, StatWord, TimeQualityIndicator, TriggerReason,
        };

        let data_error = if other.data_error() != DataError::Good {
            other.data_error()
        } else {
            current.data_error()
        };

        let pmu_sync = if !other.pmu_sync() {
            false
        } else {
            current.pmu_sync()
        };
        let data_sorting = other.data_sorting() || current.data_sorting();
        let trigger_detected = other.trigger_detected() || current.trigger_detected();
        let config_change = other.config_change() || current.config_change();
        let data_modified = other.data_modified() || current.data_modified();

        let time_quality = if other.time_quality() != TimeQualityIndicator::Locked {
            other.time_quality()
        } else {
            current.time_quality()
        };

        let unlocked_time =
            if other.unlocked_time() != crate::c37118::types::status::UnlockedTime::Lt10s {
                other.unlocked_time()
            } else {
                current.unlocked_time()
            };

        let trigger_reason = if other.trigger_detected() {
            other.trigger_reason().unwrap_or(TriggerReason::Manual)
        } else {
            current.trigger_reason().unwrap_or(TriggerReason::Manual)
        };

        StatWord::new()
            .with_data_error(data_error)
            .with_pmu_sync(pmu_sync)
            .with_data_sorting(data_sorting)
            .with_trigger_detected(trigger_detected)
            .with_config_change(config_change)
            .with_data_modified(data_modified)
            .with_time_quality(time_quality)
            .with_unlocked_time(unlocked_time)
            .with_trigger_reason(trigger_reason)
    }
}

pub fn validate_severity_pu(severity_pu: f32) -> Result<(), String> {
    if severity_pu <= 0.0 || severity_pu > 1.0 {
        return Err(format!(
            "severity_pu must be in (0.0, 1.0], got {}",
            severity_pu
        ));
    }
    Ok(())
}

pub fn validate_fault_current_multiplier(multiplier: f32) -> Result<(), String> {
    if multiplier <= 0.0 {
        return Err(format!(
            "fault_current_multiplier must be > 0, got {}",
            multiplier
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_frame_modifiers_default_is_identity() {
        let default = FrameModifiers::default();
        let mut test_mods = default.clone();
        test_mods.v_factor = [2.0; 3];
        test_mods.v_offset = [10.0; 3];
        test_mods.i_factor = [3.0; 3];
        test_mods.angle_offset = [0.5; 3];
        test_mods.freq_offset = 1.0;
        test_mods.time_quality_override = Some(0x80);

        let original = test_mods.clone();
        test_mods.accumulate(&default);

        assert_eq!(test_mods.v_factor, original.v_factor);
        assert_eq!(test_mods.v_offset, original.v_offset);
        assert_eq!(test_mods.i_factor, original.i_factor);
        assert_eq!(test_mods.angle_offset, original.angle_offset);
        assert_eq!(test_mods.freq_offset, original.freq_offset);
        assert_eq!(
            test_mods.time_quality_override,
            original.time_quality_override
        );
    }

    #[test]
    fn test_frame_modifiers_accumulate_v_factor() {
        let mut mods = FrameModifiers::default();
        let other = FrameModifiers {
            v_factor: [2.0, 3.0, 4.0],
            ..Default::default()
        };
        mods.accumulate(&other);
        assert_eq!(mods.v_factor, [2.0, 3.0, 4.0]);
    }

    #[test]
    fn test_frame_modifiers_accumulate_v_offset() {
        let mut mods = FrameModifiers::default();
        let other = FrameModifiers {
            v_offset: [10.0, 20.0, 30.0],
            ..Default::default()
        };
        mods.accumulate(&other);
        assert_eq!(mods.v_offset, [10.0, 20.0, 30.0]);
    }

    #[test]
    fn test_frame_modifiers_accumulate_i_override() {
        let mut mods = FrameModifiers::default();
        let other = FrameModifiers {
            i_override: [Some(100.0), None, Some(200.0)],
            ..Default::default()
        };
        mods.accumulate(&other);
        assert_eq!(mods.i_override, [Some(100.0), None, Some(200.0)]);
    }

    #[test]
    fn test_frame_modifiers_accumulate_freq_override() {
        let mut mods = FrameModifiers::default();
        let other = FrameModifiers {
            freq_override: Some(0.5),
            ..Default::default()
        };
        mods.accumulate(&other);
        assert_eq!(mods.freq_override, Some(0.5));
    }

    #[test]
    fn test_frame_modifiers_accumulate_time_quality_override() {
        let mut mods = FrameModifiers::default();
        let other = FrameModifiers {
            time_quality_override: Some(0x80),
            ..Default::default()
        };
        mods.accumulate(&other);
        assert_eq!(mods.time_quality_override, Some(0x80));
    }

    #[test]
    fn test_frame_modifiers_accumulate_time_quality_override_later_wins() {
        let mut mods = FrameModifiers {
            time_quality_override: Some(0x40),
            ..Default::default()
        };
        let other = FrameModifiers {
            time_quality_override: Some(0x80),
            ..Default::default()
        };
        mods.accumulate(&other);
        assert_eq!(mods.time_quality_override, Some(0x80));
    }

    #[test]
    fn test_scenario_instance_is_active() {
        let instance = ScenarioInstance {
            scenario: super::super::Scenario::VoltageSag { depth_pu: 0.8 },
            start_frame: 10,
            duration_frames: 20,
        };
        assert!(!instance.is_active(5));
        assert!(instance.is_active(10));
        assert!(instance.is_active(15));
        assert!(instance.is_active(29));
        assert!(!instance.is_active(30));
    }

    #[test]
    fn test_scenario_instance_frame_offset() {
        let instance = ScenarioInstance {
            scenario: super::super::Scenario::VoltageSag { depth_pu: 0.8 },
            start_frame: 10,
            duration_frames: 20,
        };
        assert_eq!(instance.frame_offset(10), 0);
        assert_eq!(instance.frame_offset(15), 5);
        assert_eq!(instance.frame_offset(5), 0);
    }

    #[test]
    fn test_validate_severity_pu_valid() {
        assert!(validate_severity_pu(0.5).is_ok());
        assert!(validate_severity_pu(1.0).is_ok());
        assert!(validate_severity_pu(0.001).is_ok());
    }

    #[test]
    fn test_validate_severity_pu_invalid() {
        assert!(validate_severity_pu(0.0).is_err());
        assert!(validate_severity_pu(-1.0).is_err());
        assert!(validate_severity_pu(1.1).is_err());
    }

    #[test]
    fn test_validate_fault_current_multiplier_valid() {
        assert!(validate_fault_current_multiplier(1.0).is_ok());
        assert!(validate_fault_current_multiplier(5.0).is_ok());
    }

    #[test]
    fn test_validate_fault_current_multiplier_invalid() {
        assert!(validate_fault_current_multiplier(0.0).is_err());
        assert!(validate_fault_current_multiplier(-1.0).is_err());
    }
}
