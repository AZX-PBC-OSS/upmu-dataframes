use crate::c37118::config_frame::{ConfigFrame2, PmuConfigBuilder};
use crate::c37118::types::config::{AnUnit, DigUnit, NominalFreq, PhUnit};
use crate::c37118::types::format::{DataType, FormatFlags, PhasorNotation};
use crate::synthetic::digital_constants::{
    BREAKER_NORMAL_STATE, BREAKER_TOGGLE_BITS, BREAKER_TOGGLE_PROBABILITY,
};
use crate::synthetic::scenario::ScenarioInstance;

const BASE_PHASOR_NAMES: [&str; 8] = ["VA", "VB", "VC", "V+", "IA", "IB", "IC", "I+"];

#[derive(Debug, Clone, Default)]
pub struct PmuSubConfig {
    pub station_name_suffix: String,
    pub idcode_offset: u16,
    pub voltage_base_ln: Option<f32>,
    pub current_base: Option<f32>,
}

/// Behavior pattern for analog channel value generation.
/// Each variant models a different type of real-world analog measurement.
#[derive(Debug, Clone)]
pub enum AnalogBehavior {
    /// Random walk: gradual drift with Gaussian steps (e.g., temperature, ambient conditions).
    RandomWalk {
        /// Size of each random step.
        step_size: f32,
        /// Minimum bound (clamped).
        min: f32,
        /// Maximum bound (clamped).
        max: f32,
    },
    /// Discrete step: stays at one value for `dwell_frames`, then jumps to next (e.g., tap changer position).
    DiscreteStep {
        /// Sequence of discrete values to cycle through.
        values: Vec<f32>,
        /// Number of frames to stay at each value before advancing.
        dwell_frames: usize,
    },
    /// Derived power: MW/MVAR computed from voltage × current phasor (V × I * cos/sin(θ)).
    DerivedPower {
        /// If true, computes reactive power (MVAR) using sin(θ). If false, computes real power (MW) using cos(θ).
        reactive: bool,
    },
    /// Constant: fixed base value with small noise overlay (e.g., fixed setpoint).
    Constant,
}

/// Configuration for a single digital word (16 independent boolean channels).
/// Digital words model real PMU status inputs like breaker position, relay states,
/// alarm indicators, and recloser status.
#[derive(Debug, Clone)]
pub struct DigitalWordConfig {
    /// Channel names for each of the 16 bits in this digital word.
    pub channel_names: [String; 16],
    /// Expected state when idle (normal operation). Used as the normal_status
    /// in DigUnit for configuration and as the initial state in the generator.
    pub normal_state: u16,
    /// Bit mask indicating which bits may toggle during fault events or
    /// normal operation. Bits outside this mask remain fixed at normal_state.
    pub toggle_bits: u16,
    /// Per-frame probability of toggling for any active toggle bit.
    /// Used for random transitions outside of fault scenarios.
    /// Typical values: 0.0001 (rare) to 0.01 (occasional).
    pub toggle_probability: f32,
}

/// Configuration for a single analog channel in synthetic PMU data.
#[derive(Debug, Clone)]
pub struct AnalogChannelConfig {
    /// Channel name (up to 16 characters, null-padded in CFG-2).
    pub name: String,
    /// Analog type: 0=single-point-on-wave, 1=peak, 2=rms, 3=reserved.
    pub analog_type: u8,
    /// ANUNIT scale factor (determines integer-to-float conversion in data frames).
    pub anunit_scale: i32,
    /// Base value for Constant behavior, or starting point for RandomWalk.
    pub base_value: f32,
    /// Standard deviation of Gaussian noise added to each sample.
    pub noise_stddev: f32,
    /// Behavior pattern governing value generation.
    pub behavior: AnalogBehavior,
}

const NOMINAL_FREQ_THRESHOLD_HZ: f32 = 55.0;

use super::{PHUNIT_SCALE_FLOAT, PHUNIT_SCALE_INT16};

pub(crate) const NS_PER_SEC: u64 = 1_000_000_000;

const MAX_PMU_COUNT: usize = 256;
pub(crate) const PHASOR_SET_SIZE: usize = 8;
const MAX_PHASOR_COUNT: usize = PHASOR_SET_SIZE * 2;

pub const DEFAULT_VOLTAGE_BASE_LN: f32 = 7200.0;
pub const DEFAULT_CURRENT_BASE: f32 = 300.0;
pub const DEFAULT_FREQ_NOISE_STDDEV: f32 = 0.01;
pub const DEFAULT_VOLTAGE_NOISE_PCT: f32 = 0.5;

/// Complete configuration for synthetic IEEE C37.118.2 stream generation.
/// Drives phasor count, encoding, analog/digital channels, multi-PMU layout,
/// scenario selection, and all timing parameters. Validated via [`Self::validate`].
#[derive(Debug, Clone)]
pub struct SyntheticConfig {
    pub nominal_freq: f32,
    pub voltage_base_ln: f32,
    pub current_base: f32,
    pub freq_noise_stddev: f32,
    pub voltage_noise_pct: f32,
    pub start_time: u64,
    pub duration_secs: f64,
    pub data_rate: i16,
    pub time_base: u32,
    pub config_count: u16,
    pub phasor_encoding: DataType,
    pub analog_encoding: DataType,
    pub freq_encoding: DataType,
    pub phasor_notation: PhasorNotation,
    pub station_name: String,
    pub idcode: u16,
    pub scenarios: Vec<ScenarioInstance>,
    pub seed: Option<u64>,
    pub phasor_count: usize,
    pub analog_channels: Vec<AnalogChannelConfig>,
    pub digital_words: Vec<DigitalWordConfig>,
    pub pmu_count: usize,
    pub pmu_overrides: Vec<PmuSubConfig>,
    /// If `Some(interval)`, re-emit the identical CFG-2 frame every `interval` seconds
    /// between data frames, matching real PMU periodic retransmission behavior.
    /// `None` (default) means no retransmission — one CFG-2 at the start only.
    pub cfg2_retransmit_interval_secs: Option<f64>,
    /// ASCII text for an HDR frame prepended at stream start. Simulates station description.
    pub header_text: Option<String>,
    /// Prepend a CFG-1 (capabilities) frame before CFG-2. Uses identical config.
    pub include_cfg1: bool,
    /// Emit a CFG-3 (extended config) frame after CFG-2.
    pub include_cfg3: bool,
    /// Wrap data with CMD TurnOnData before and CMD TurnOffData after.
    pub include_commands: bool,
}

impl Default for SyntheticConfig {
    fn default() -> Self {
        Self {
            nominal_freq: 60.0,
            voltage_base_ln: 7200.0,
            current_base: 300.0,
            freq_noise_stddev: 0.01,
            voltage_noise_pct: 0.5,
            start_time: 0,
            duration_secs: 60.0,
            data_rate: 120,
            time_base: 1_000_000,
            config_count: 1,
            phasor_encoding: DataType::Float32,
            analog_encoding: DataType::Float32,
            freq_encoding: DataType::Float32,
            phasor_notation: PhasorNotation::Polar,
            station_name: "SYNTH-PMU".to_string(),
            idcode: 1,
            scenarios: Vec::new(),
            seed: None,
            phasor_count: 8,
            analog_channels: Vec::new(),
            digital_words: Vec::new(),
            pmu_count: 1,
            pmu_overrides: Vec::new(),
            cfg2_retransmit_interval_secs: None,
            header_text: None,
            include_cfg1: false,
            include_cfg3: false,
            include_commands: false,
        }
    }
}

impl SyntheticConfig {
    pub fn validate(&self) -> Result<(), SyntheticConfigError> {
        if self.pmu_count == 0 || self.pmu_count > MAX_PMU_COUNT {
            return Err(SyntheticConfigError::InvalidPmuCount(self.pmu_count));
        }
        if self.idcode == 0 || self.idcode > 65534 {
            return Err(SyntheticConfigError::InvalidIdCode(self.idcode));
        }
        let max_idcode = self.idcode as usize + self.pmu_count - 1;
        if max_idcode > 65534 {
            return Err(SyntheticConfigError::IdcodeOverflow {
                base: self.idcode,
                pmu_count: self.pmu_count,
            });
        }
        if self.data_rate == 0 {
            return Err(SyntheticConfigError::InvalidDataRate);
        }
        if self.duration_secs <= 0.0 {
            return Err(SyntheticConfigError::InvalidDuration);
        }
        if self.voltage_base_ln <= 0.0 {
            return Err(SyntheticConfigError::InvalidVoltage);
        }
        if self.current_base <= 0.0 {
            return Err(SyntheticConfigError::InvalidCurrent);
        }
        if !(0.0..=100.0).contains(&self.voltage_noise_pct) || !self.voltage_noise_pct.is_finite() {
            return Err(SyntheticConfigError::InvalidVoltageNoise);
        }
        if self.freq_noise_stddev < 0.0 || !self.freq_noise_stddev.is_finite() {
            return Err(SyntheticConfigError::InvalidFreqNoise);
        }
        // Ensure SOC won't overflow u32 during generation
        let end_ns = self.start_time + (self.duration_secs * NS_PER_SEC as f64) as u64;
        let end_soc = end_ns / NS_PER_SEC;
        if end_soc > u32::MAX as u64 {
            return Err(SyntheticConfigError::TimestampOverflow {
                start_time: self.start_time,
                duration_secs: self.duration_secs,
            });
        }
        if self.nominal_freq < 45.0 || self.nominal_freq > 65.0 {
            return Err(SyntheticConfigError::InvalidNominalFreq(self.nominal_freq));
        }
        if self.phasor_count == 0 || self.phasor_count > MAX_PHASOR_COUNT {
            return Err(SyntheticConfigError::InvalidPhasorCount(self.phasor_count));
        }
        let total_frames = self.total_frames();
        let mut rollover_count = 0;
        for scenario in &self.scenarios {
            let end_frame = scenario
                .start_frame
                .saturating_add(scenario.duration_frames);
            if end_frame > total_frames {
                return Err(SyntheticConfigError::ScenarioExceedsDuration {
                    start: scenario.start_frame,
                    duration: scenario.duration_frames,
                    total: total_frames,
                });
            }
            if scenario.scenario.requires_time_adjustment() {
                rollover_count += 1;
            }
        }
        if rollover_count > 1 {
            return Err(SyntheticConfigError::MultipleTimestampRollovers(
                rollover_count,
            ));
        }
        self.validate_idcodes()?;
        Ok(())
    }

    fn validate_idcodes(&self) -> Result<(), SyntheticConfigError> {
        use std::collections::HashSet;
        let mut seen: HashSet<u16> = HashSet::new();
        for pmu_idx in 0..self.pmu_count {
            let base = self.idcode as u32 + pmu_idx as u32;
            let resolved = if let Some(ov) = self.pmu_overrides.get(pmu_idx) {
                let with_offset = base + ov.idcode_offset as u32;
                if with_offset > 65534 {
                    return Err(SyntheticConfigError::IdcodeOffsetOverflow {
                        pmu_idx,
                        resolved: with_offset,
                    });
                }
                with_offset as u16
            } else {
                base as u16
            };
            if resolved == 0 || resolved == 65535 {
                return Err(SyntheticConfigError::IdcodeReserved {
                    pmu_idx,
                    idcode: resolved,
                });
            }
            if !seen.insert(resolved) {
                return Err(SyntheticConfigError::IdcodeDuplicate {
                    pmu_idx,
                    idcode: resolved,
                });
            }
        }
        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SyntheticConfigError {
    #[error("pmu_count must be between 1 and 256, got {0}")]
    InvalidPmuCount(usize),
    #[error("idcode must be between 1 and 65534, got {0}")]
    InvalidIdCode(u16),
    #[error("idcode {base} + pmu_count {pmu_count} exceeds 65534")]
    IdcodeOverflow { base: u16, pmu_count: usize },
    #[error("data_rate must be non-zero")]
    InvalidDataRate,
    #[error("duration must be positive")]
    InvalidDuration,
    #[error("voltage_base_ln must be positive")]
    InvalidVoltage,
    #[error("current_base must be positive")]
    InvalidCurrent,
    #[error("voltage_noise_pct must be between 0 and 100")]
    InvalidVoltageNoise,
    #[error("freq_noise_stddev must be non-negative")]
    InvalidFreqNoise,
    #[error("nominal_freq must be between 45 and 65 Hz, got {0}")]
    InvalidNominalFreq(f32),
    #[error("phasor_count must be between 1 and 16 inclusive, got {0}")]
    InvalidPhasorCount(usize),
    #[error("scenario at frame {start} with duration {duration} exceeds total frames {total}")]
    ScenarioExceedsDuration {
        start: usize,
        duration: usize,
        total: usize,
    },
    #[error("at most 1 TimestampRollover scenario allowed, got {0}")]
    MultipleTimestampRollovers(usize),
    #[error("idcode_offset for PMU {pmu_idx} overflows: resolved idcode {resolved} exceeds 65534")]
    IdcodeOffsetOverflow { pmu_idx: usize, resolved: u32 },
    #[error("resolved idcode {idcode} for PMU {pmu_idx} is a reserved value (0 or 65535)")]
    IdcodeReserved { pmu_idx: usize, idcode: u16 },
    #[error("duplicate resolved idcode {idcode} for PMU {pmu_idx}")]
    IdcodeDuplicate { pmu_idx: usize, idcode: u16 },
    #[error(
        "SOC overflow: start_time {start_time} + duration {duration_secs}s exceeds u32::MAX seconds"
    )]
    TimestampOverflow { start_time: u64, duration_secs: f64 },
}

impl SyntheticConfig {
    pub fn is_voltage_phasor(&self, idx: usize) -> bool {
        let idx_in_set = idx % PHASOR_SET_SIZE;
        idx_in_set < 4
    }

    pub fn total_frames(&self) -> usize {
        if self.data_rate > 0 {
            (self.duration_secs * self.data_rate as f64).ceil() as usize
        } else {
            let abs_rate = self.data_rate.unsigned_abs() as f64;
            (self.duration_secs / abs_rate).ceil() as usize
        }
    }

    pub fn frame_interval_ns(&self) -> u64 {
        if self.data_rate > 0 {
            NS_PER_SEC / self.data_rate as u64
        } else {
            let abs_rate = self.data_rate.unsigned_abs() as u64;
            abs_rate * NS_PER_SEC
        }
    }

    pub fn build_config_frame2(&self) -> ConfigFrame2 {
        let format_flags = FormatFlags::new(
            self.phasor_notation,
            self.phasor_encoding,
            self.analog_encoding,
            self.freq_encoding,
        );

        let phunit_scale = match self.phasor_encoding {
            DataType::Float32 => PHUNIT_SCALE_FLOAT,
            DataType::Int16 => PHUNIT_SCALE_INT16,
        };

        let phasor_names = self.build_phasor_names();
        let phasor_units: Vec<PhUnit> = (0..self.phasor_count)
            .map(|i| {
                let is_voltage = self.is_voltage_phasor(i);
                PhUnit::new(!is_voltage, phunit_scale)
            })
            .collect();

        let analog_names: Vec<String> = self
            .analog_channels
            .iter()
            .map(|c| c.name.clone())
            .collect();
        let analog_units: Vec<AnUnit> = self
            .analog_channels
            .iter()
            .map(|c| AnUnit::new(c.analog_type, c.anunit_scale))
            .collect();

        let nominal_freq = if self.nominal_freq <= NOMINAL_FREQ_THRESHOLD_HZ {
            NominalFreq::Hz50
        } else {
            NominalFreq::Hz60
        };

        let digital_count = self.digital_words.len() as u16;
        let digital_units: Vec<DigUnit> = self
            .digital_words
            .iter()
            .map(|w| DigUnit::new(w.normal_state, w.toggle_bits))
            .collect();

        let mut pmu_configs = Vec::with_capacity(self.pmu_count);

        for pmu_idx in 0..self.pmu_count {
            let (stn, idcode) = self.pmu_identity(pmu_idx);

            let pmu_cfg = PmuConfigBuilder::new()
                .stn(&stn)
                .idcode(idcode)
                .format_flags(format_flags)
                .phasors(phasor_names.clone(), phasor_units.clone())
                .analogs(analog_names.clone(), analog_units.clone())
                .digital_count(digital_count)
                .digital_units(digital_units.clone())
                .nominal_freq(nominal_freq)
                .config_count(self.config_count)
                .build()
                .expect("failed to build PMU config");

            pmu_configs.push(pmu_cfg);
        }

        ConfigFrame2::new(self.time_base, pmu_configs, self.data_rate)
    }

    fn build_phasor_names(&self) -> Vec<String> {
        (0..self.phasor_count)
            .map(|i| {
                let set_idx = i / PHASOR_SET_SIZE;
                let idx_in_set = i % PHASOR_SET_SIZE;
                let base_name = BASE_PHASOR_NAMES[idx_in_set];
                if set_idx > 0 {
                    format!("{}{}", base_name, set_idx + 1)
                } else {
                    base_name.to_string()
                }
            })
            .collect()
    }

    fn pmu_identity(&self, pmu_idx: usize) -> (String, u16) {
        let idcode = self.idcode.saturating_add(pmu_idx as u16);

        if pmu_idx < self.pmu_overrides.len() {
            let pmu_override = &self.pmu_overrides[pmu_idx];
            let stn = format!("{}{}", self.station_name, pmu_override.station_name_suffix);
            let final_idcode = idcode
                .saturating_add(pmu_override.idcode_offset)
                .clamp(1, 65534);
            (stn, final_idcode)
        } else if self.pmu_count == 1 || pmu_idx == 0 {
            (self.station_name.clone(), idcode)
        } else {
            let stn = format!("{}-PMU{}", self.station_name, pmu_idx + 1);
            (stn, idcode)
        }
    }
}

pub fn analog_preset_substation() -> Vec<AnalogChannelConfig> {
    vec![
        AnalogChannelConfig {
            name: "TEMP-XFMR".to_string(),
            analog_type: 2,
            anunit_scale: 100,
            base_value: 65.0,
            noise_stddev: 0.5,
            behavior: AnalogBehavior::RandomWalk {
                step_size: 0.5,
                min: 40.0,
                max: 95.0,
            },
        },
        AnalogChannelConfig {
            name: "TAP-POS".to_string(),
            analog_type: 0,
            anunit_scale: 1,
            base_value: 9.0,
            noise_stddev: 0.1,
            behavior: AnalogBehavior::DiscreteStep {
                values: (1..=17).map(|v| v as f32).collect(),
                dwell_frames: 3600,
            },
        },
        AnalogChannelConfig {
            name: "MW".to_string(),
            analog_type: 2,
            anunit_scale: 1000,
            base_value: 0.0,
            noise_stddev: 1.0,
            behavior: AnalogBehavior::DerivedPower { reactive: false },
        },
        AnalogChannelConfig {
            name: "MVAR".to_string(),
            analog_type: 2,
            anunit_scale: 1000,
            base_value: 0.0,
            noise_stddev: 1.0,
            behavior: AnalogBehavior::DerivedPower { reactive: true },
        },
    ]
}

pub fn digital_preset_breaker() -> Vec<DigitalWordConfig> {
    vec![DigitalWordConfig {
        channel_names: [
            "BKR-A-CLOSE".to_string(),
            "BKR-B-CLOSE".to_string(),
            "BKR-C-CLOSE".to_string(),
            "BKR-A-TRIP".to_string(),
            "BKR-B-TRIP".to_string(),
            "BKR-C-TRIP".to_string(),
            "RECLOSER-EN".to_string(),
            "RECLOSER-ACT".to_string(),
            "SPARE-08".to_string(),
            "SPARE-09".to_string(),
            "SPARE-10".to_string(),
            "SPARE-11".to_string(),
            "SPARE-12".to_string(),
            "SPARE-13".to_string(),
            "SPARE-14".to_string(),
            "SPARE-15".to_string(),
        ],
        normal_state: BREAKER_NORMAL_STATE,
        toggle_bits: BREAKER_TOGGLE_BITS,
        toggle_probability: BREAKER_TOGGLE_PROBABILITY,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthetic::scenario::Scenario;

    #[test]
    fn test_synthetic_config_default() {
        let config = SyntheticConfig::default();
        assert_eq!(config.nominal_freq, 60.0);
        assert_eq!(config.voltage_base_ln, 7200.0);
        assert_eq!(config.current_base, 300.0);
        assert_eq!(config.data_rate, 120);
    }

    #[test]
    fn test_validate_valid_config() {
        let config = SyntheticConfig::default();
        assert!(config.validate().is_ok());
    }

    #[test]
    fn test_validate_invalid_idcode() {
        let config = SyntheticConfig {
            idcode: 0,
            ..Default::default()
        };
        assert!(config.validate().is_err());

        let config = SyntheticConfig {
            idcode: 65535,
            ..Default::default()
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn test_validate_invalid_data_rate() {
        let config = SyntheticConfig {
            data_rate: 0,
            ..Default::default()
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn test_validate_invalid_duration() {
        let config = SyntheticConfig {
            duration_secs: 0.0,
            ..Default::default()
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn test_validate_invalid_voltage() {
        let config = SyntheticConfig {
            voltage_base_ln: 0.0,
            ..Default::default()
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn test_validate_invalid_current() {
        let config = SyntheticConfig {
            current_base: 0.0,
            ..Default::default()
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn test_validate_invalid_voltage_noise() {
        let config = SyntheticConfig {
            voltage_noise_pct: -1.0,
            ..Default::default()
        };
        assert!(config.validate().is_err());
        let config = SyntheticConfig {
            voltage_noise_pct: 101.0,
            ..Default::default()
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn test_validate_invalid_freq_noise() {
        let config = SyntheticConfig {
            freq_noise_stddev: -1.0,
            ..Default::default()
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn test_validate_invalid_nominal_freq_too_low() {
        let config = SyntheticConfig {
            nominal_freq: 44.0,
            ..Default::default()
        };
        let result = config.validate();
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("nominal_freq must be between 45 and 65 Hz")
        );
    }

    #[test]
    fn test_validate_invalid_nominal_freq_too_high() {
        let config = SyntheticConfig {
            nominal_freq: 66.0,
            ..Default::default()
        };
        let result = config.validate();
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("nominal_freq must be between 45 and 65 Hz")
        );
    }

    #[test]
    fn test_validate_nominal_freq_boundary_values() {
        let config = SyntheticConfig {
            nominal_freq: 45.0,
            ..Default::default()
        };
        assert!(config.validate().is_ok());

        let config = SyntheticConfig {
            nominal_freq: 65.0,
            ..Default::default()
        };
        assert!(config.validate().is_ok());
    }

    #[test]
    fn test_total_frames_60fps() {
        let config = SyntheticConfig {
            duration_secs: 60.0,
            data_rate: 120,
            ..Default::default()
        };
        assert_eq!(config.total_frames(), 7200);
    }

    #[test]
    fn test_total_frames_30fps_10sec() {
        let config = SyntheticConfig {
            duration_secs: 10.0,
            data_rate: 30,
            ..Default::default()
        };
        assert_eq!(config.total_frames(), 300);
    }

    #[test]
    fn test_frame_interval_ns() {
        let config = SyntheticConfig {
            data_rate: 120,
            ..Default::default()
        };
        assert_eq!(config.frame_interval_ns(), 8_333_333);
    }

    #[test]
    fn test_frame_interval_ns_60fps() {
        let config = SyntheticConfig {
            data_rate: 60,
            ..Default::default()
        };
        assert_eq!(config.frame_interval_ns(), 16_666_666);
    }

    #[test]
    fn test_build_config_frame2() {
        let config = SyntheticConfig::default();
        let cfg = config.build_config_frame2();
        assert_eq!(cfg.pmu_configs.len(), 1);
        assert_eq!(cfg.pmu_configs[0].phasor_names.len(), 8);
        assert_eq!(cfg.data_rate, 120);
    }

    #[test]
    fn test_build_config_frame2_custom_station() {
        let config = SyntheticConfig {
            station_name: "TEST-PMU".to_string(),
            idcode: 42,
            data_rate: 60,
            ..Default::default()
        };
        let cfg = config.build_config_frame2();
        assert_eq!(cfg.pmu_configs[0].stn, "TEST-PMU");
        assert_eq!(cfg.pmu_configs[0].idcode, 42);
        assert_eq!(cfg.data_rate, 60);
    }

    #[test]
    fn test_config_with_scenario() {
        let scenario = ScenarioInstance {
            scenario: Scenario::VoltageSag { depth_pu: 0.8 },
            start_frame: 100,
            duration_frames: 24,
        };
        let config = SyntheticConfig {
            scenarios: vec![scenario.clone()],
            ..Default::default()
        };
        assert_eq!(config.scenarios.len(), 1);
        assert_eq!(config.scenarios[0], scenario);
    }

    #[test]
    fn test_validate_scenario_exceeds_duration() {
        let config = SyntheticConfig {
            scenarios: vec![ScenarioInstance {
                scenario: Scenario::VoltageSag { depth_pu: 0.8 },
                start_frame: 1000,
                duration_frames: 500,
            }],
            duration_secs: 1.0,
            data_rate: 120,
            ..Default::default()
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn test_validate_invalid_phasor_count_zero() {
        let config = SyntheticConfig {
            phasor_count: 0,
            ..Default::default()
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn test_validate_invalid_phasor_count_too_large() {
        let config = SyntheticConfig {
            phasor_count: 17,
            ..Default::default()
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn test_build_config_frame2_phasor_count_1() {
        let config = SyntheticConfig {
            phasor_count: 1,
            ..Default::default()
        };
        let cfg = config.build_config_frame2();
        assert_eq!(cfg.pmu_configs[0].phasor_names.len(), 1);
        assert_eq!(cfg.pmu_configs[0].phasor_names[0], "VA");
    }

    #[test]
    fn test_build_config_frame2_phasor_count_4() {
        let config = SyntheticConfig {
            phasor_count: 4,
            ..Default::default()
        };
        let cfg = config.build_config_frame2();
        assert_eq!(cfg.pmu_configs[0].phasor_names.len(), 4);
        assert_eq!(
            cfg.pmu_configs[0].phasor_names,
            vec!["VA", "VB", "VC", "V+"]
        );
        let units = &cfg.pmu_configs[0].phasor_units;
        assert_eq!(units.len(), 4);
        for (i, unit) in units.iter().enumerate() {
            assert!(
                !unit.is_current,
                "phasor {i} (voltage) should have is_current=false"
            );
        }
    }

    #[test]
    fn test_phunit_types_phasor_count_6() {
        let config = SyntheticConfig {
            phasor_count: 6,
            ..Default::default()
        };
        let cfg = config.build_config_frame2();
        let units = &cfg.pmu_configs[0].phasor_units;
        assert_eq!(units.len(), 6);
        for (i, unit) in units.iter().enumerate().take(4) {
            assert!(
                !unit.is_current,
                "phasor {i} (VA/VB/VC/V+) should have is_current=false"
            );
        }
        for (i, unit) in units.iter().enumerate().skip(4).take(2) {
            assert!(
                unit.is_current,
                "phasor {i} (IA/IB) should have is_current=true"
            );
        }
    }

    #[test]
    fn test_phunit_types_phasor_count_8() {
        let config = SyntheticConfig {
            phasor_count: 8,
            ..Default::default()
        };
        let cfg = config.build_config_frame2();
        let units = &cfg.pmu_configs[0].phasor_units;
        assert_eq!(units.len(), 8);
        for (i, unit) in units.iter().enumerate().take(4) {
            assert!(
                !unit.is_current,
                "phasor {i} (VA/VB/VC/V+) should have is_current=false"
            );
        }
        for (i, unit) in units.iter().enumerate().skip(4).take(4) {
            assert!(
                unit.is_current,
                "phasor {i} (IA/IB/IC/I+) should have is_current=true"
            );
        }
    }

    #[test]
    fn test_build_config_frame2_phasor_count_16() {
        let config = SyntheticConfig {
            phasor_count: 16,
            ..Default::default()
        };
        let cfg = config.build_config_frame2();
        assert_eq!(cfg.pmu_configs[0].phasor_names.len(), 16);
        assert_eq!(cfg.pmu_configs[0].phasor_names[0], "VA");
        assert_eq!(cfg.pmu_configs[0].phasor_names[7], "I+");
        assert_eq!(cfg.pmu_configs[0].phasor_names[8], "VA2");
    }

    #[test]
    fn test_is_voltage_phasor_basic() {
        let config = SyntheticConfig::default();
        assert!(config.is_voltage_phasor(0));
        assert!(config.is_voltage_phasor(1));
        assert!(config.is_voltage_phasor(2));
        assert!(config.is_voltage_phasor(3));
        assert!(!config.is_voltage_phasor(4));
        assert!(!config.is_voltage_phasor(5));
        assert!(!config.is_voltage_phasor(6));
        assert!(!config.is_voltage_phasor(7));
    }

    #[test]
    fn test_is_voltage_phasor_odd_count() {
        let config = SyntheticConfig {
            phasor_count: 5,
            ..Default::default()
        };
        assert!(config.is_voltage_phasor(0));
        assert!(config.is_voltage_phasor(1));
        assert!(config.is_voltage_phasor(2));
        assert!(config.is_voltage_phasor(3));
        assert!(!config.is_voltage_phasor(4));
    }

    #[test]
    fn test_build_config_frame2_nominal_freq_50hz() {
        let config = SyntheticConfig {
            nominal_freq: 50.0,
            ..Default::default()
        };
        let cfg = config.build_config_frame2();
        assert_eq!(
            cfg.pmu_configs[0].nominal_freq,
            crate::c37118::types::config::NominalFreq::Hz50
        );
    }

    #[test]
    fn test_build_config_frame2_nominal_freq_60hz() {
        let config = SyntheticConfig {
            nominal_freq: 60.0,
            ..Default::default()
        };
        let cfg = config.build_config_frame2();
        assert_eq!(
            cfg.pmu_configs[0].nominal_freq,
            crate::c37118::types::config::NominalFreq::Hz60
        );
    }

    #[test]
    fn test_build_config_frame2_nominal_freq_threshold() {
        let config_hz50 = SyntheticConfig {
            nominal_freq: 55.0,
            ..Default::default()
        };
        assert_eq!(
            config_hz50.build_config_frame2().pmu_configs[0].nominal_freq,
            crate::c37118::types::config::NominalFreq::Hz50
        );

        let config_hz60 = SyntheticConfig {
            nominal_freq: 55.1,
            ..Default::default()
        };
        assert_eq!(
            config_hz60.build_config_frame2().pmu_configs[0].nominal_freq,
            crate::c37118::types::config::NominalFreq::Hz60
        );
    }

    #[test]
    fn test_mixed_encoding_mixed_int16_float32() {
        use crate::c37118::types::format::PhasorNotation;
        let config = SyntheticConfig {
            phasor_encoding: DataType::Int16,
            analog_encoding: DataType::Float32,
            freq_encoding: DataType::Int16,
            ..Default::default()
        };
        let cfg = config.build_config_frame2();
        let format_flags = cfg.pmu_configs[0].format_flags;

        assert_eq!(format_flags.phasor_notation, PhasorNotation::Polar);
        assert_eq!(format_flags.phasor_type, DataType::Int16);
        assert_eq!(format_flags.analog_type, DataType::Float32);
        assert_eq!(format_flags.freq_type, DataType::Int16);
    }

    #[test]
    fn test_mixed_encoding_all_int16() {
        use crate::c37118::types::format::PhasorNotation;
        let config = SyntheticConfig {
            phasor_encoding: DataType::Int16,
            analog_encoding: DataType::Int16,
            freq_encoding: DataType::Int16,
            ..Default::default()
        };
        let cfg = config.build_config_frame2();
        let format_flags = cfg.pmu_configs[0].format_flags;

        assert_eq!(format_flags.phasor_notation, PhasorNotation::Polar);
        assert_eq!(format_flags.phasor_type, DataType::Int16);
        assert_eq!(format_flags.analog_type, DataType::Int16);
        assert_eq!(format_flags.freq_type, DataType::Int16);
    }

    #[test]
    fn test_mixed_encoding_all_float32() {
        use crate::c37118::types::format::PhasorNotation;
        let config = SyntheticConfig {
            phasor_encoding: DataType::Float32,
            analog_encoding: DataType::Float32,
            freq_encoding: DataType::Float32,
            ..Default::default()
        };
        let cfg = config.build_config_frame2();
        let format_flags = cfg.pmu_configs[0].format_flags;

        assert_eq!(format_flags.phasor_notation, PhasorNotation::Polar);
        assert_eq!(format_flags.phasor_type, DataType::Float32);
        assert_eq!(format_flags.analog_type, DataType::Float32);
        assert_eq!(format_flags.freq_type, DataType::Float32);
    }

    #[test]
    fn test_backward_compatibility_encoding_fallback() {
        use crate::c37118::types::format::PhasorNotation;
        let config = SyntheticConfig::default();
        let cfg = config.build_config_frame2();
        let format_flags = cfg.pmu_configs[0].format_flags;

        assert_eq!(format_flags.phasor_notation, PhasorNotation::Polar);
        assert_eq!(format_flags.phasor_type, DataType::Float32);
        assert_eq!(format_flags.analog_type, DataType::Float32);
        assert_eq!(format_flags.freq_type, DataType::Float32);
    }

    #[test]
    fn test_phunit_scale_uses_phasor_encoding() {
        let config_float = SyntheticConfig {
            phasor_encoding: DataType::Float32,
            analog_encoding: DataType::Int16,
            freq_encoding: DataType::Int16,
            ..Default::default()
        };
        let cfg_float = config_float.build_config_frame2();
        assert_eq!(cfg_float.pmu_configs[0].phasor_units[0].scale, 0);

        let config_int = SyntheticConfig {
            phasor_encoding: DataType::Int16,
            analog_encoding: DataType::Float32,
            freq_encoding: DataType::Float32,
            ..Default::default()
        };
        let cfg_int = config_int.build_config_frame2();
        assert_eq!(cfg_int.pmu_configs[0].phasor_units[0].scale, 1000);
    }

    #[test]
    fn test_total_frames_negative_rate_minus5_60sec() {
        let config = SyntheticConfig {
            duration_secs: 60.0,
            data_rate: -5,
            ..Default::default()
        };
        assert_eq!(config.total_frames(), 12);
    }

    #[test]
    fn test_total_frames_negative_rate_minus1_10sec() {
        let config = SyntheticConfig {
            duration_secs: 10.0,
            data_rate: -1,
            ..Default::default()
        };
        assert_eq!(config.total_frames(), 10);
    }

    #[test]
    fn test_total_frames_negative_rate_minus2_5sec() {
        let config = SyntheticConfig {
            duration_secs: 5.0,
            data_rate: -2,
            ..Default::default()
        };
        assert_eq!(config.total_frames(), 3);
    }

    #[test]
    fn test_frame_interval_ns_negative_rate_minus5() {
        let config = SyntheticConfig {
            data_rate: -5,
            ..Default::default()
        };
        assert_eq!(config.frame_interval_ns(), 5_000_000_000);
    }

    #[test]
    fn test_frame_interval_ns_negative_rate_minus1() {
        let config = SyntheticConfig {
            data_rate: -1,
            ..Default::default()
        };
        assert_eq!(config.frame_interval_ns(), 1_000_000_000);
    }

    #[test]
    fn test_build_config_frame2_negative_data_rate() {
        let config = SyntheticConfig {
            data_rate: -5,
            ..Default::default()
        };
        let cfg = config.build_config_frame2();
        assert_eq!(cfg.data_rate, -5);
    }

    #[test]
    fn test_validate_negative_data_rate() {
        let config = SyntheticConfig {
            data_rate: -5,
            ..Default::default()
        };
        assert!(config.validate().is_ok());
    }

    #[test]
    fn test_validate_zero_data_rate_still_fails() {
        let config = SyntheticConfig {
            data_rate: 0,
            ..Default::default()
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn test_config_count_default() {
        let config = SyntheticConfig::default();
        assert_eq!(config.config_count, 1);
    }

    #[test]
    fn test_build_config_frame2_custom_config_count() {
        let config = SyntheticConfig {
            config_count: 42,
            ..Default::default()
        };
        let cfg = config.build_config_frame2();
        assert_eq!(cfg.pmu_configs[0].config_count, 42);
    }

    #[test]
    fn test_config_count_in_synthetic_config() {
        let config = SyntheticConfig {
            config_count: 100,
            data_rate: -1,
            duration_secs: 1.0,
            ..Default::default()
        };
        let cfg = config.build_config_frame2();
        assert_eq!(cfg.pmu_configs[0].config_count, 100);
        assert_eq!(cfg.data_rate, -1);
    }

    #[test]
    fn test_negative_data_rate_generates_correct_frame_count_and_timestamps() {
        use crate::c37118::parser::stream::parse_stream;
        use crate::synthetic::write_synthetic_stream;

        let config = SyntheticConfig {
            duration_secs: 60.0,
            data_rate: -5,
            seed: Some(42),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            ..Default::default()
        };

        let binary = write_synthetic_stream(&config).unwrap();
        let (cfg, frames) = parse_stream(&binary).unwrap();

        assert_eq!(frames.len(), 12, "60s / 5s = 12 frames");
        assert_eq!(cfg.data_rate, -5);

        for i in 1..frames.len() {
            let diff = frames[i].soc.saturating_sub(frames[0].soc) as u64;
            let expected = i as u64 * 5;
            assert!(
                diff == expected || diff == expected - 1 || diff == expected + 1,
                "frame {} soc diff = {}, expected ~{}",
                i,
                diff,
                expected
            );
        }
    }

    #[test]
    fn test_negative_rate_minus1_produces_10_frames_1s_apart() {
        use crate::c37118::parser::stream::parse_stream;
        use crate::synthetic::write_synthetic_stream;

        let config = SyntheticConfig {
            duration_secs: 10.0,
            data_rate: -1,
            seed: Some(42),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            ..Default::default()
        };

        let binary = write_synthetic_stream(&config).unwrap();
        let (cfg, frames) = parse_stream(&binary).unwrap();

        assert_eq!(frames.len(), 10, "10s / 1s = 10 frames");
        assert_eq!(cfg.data_rate, -1);
    }

    #[test]
    fn test_config_count_round_trips_through_cfg2() {
        use crate::c37118::parser::stream::parse_stream;
        use crate::synthetic::write_synthetic_stream;

        let config = SyntheticConfig {
            duration_secs: 1.0,
            data_rate: 60,
            config_count: 42,
            seed: Some(42),
            ..Default::default()
        };

        let binary = write_synthetic_stream(&config).unwrap();
        let (cfg, _frames) = parse_stream(&binary).unwrap();

        assert_eq!(cfg.pmu_configs[0].config_count, 42);
    }

    #[test]
    fn test_pmu_sub_config_default() {
        let sub = PmuSubConfig::default();
        assert_eq!(sub.station_name_suffix, "");
        assert_eq!(sub.idcode_offset, 0);
        assert!(sub.voltage_base_ln.is_none());
        assert!(sub.current_base.is_none());
    }

    #[test]
    fn test_3_pmus_distinct_station_names_and_idcodes() {
        let config = SyntheticConfig {
            pmu_count: 3,
            idcode: 10,
            ..Default::default()
        };
        let cfg = config.build_config_frame2();
        let names: Vec<&str> = cfg.pmu_configs.iter().map(|p| p.stn.as_str()).collect();
        let idcodes: Vec<u16> = cfg.pmu_configs.iter().map(|p| p.idcode).collect();

        assert_eq!(names[0], "SYNTH-PMU");
        assert_eq!(names[1], "SYNTH-PMU-PMU2");
        assert_eq!(names[2], "SYNTH-PMU-PMU3");

        assert_eq!(idcodes[0], 10);
        assert_eq!(idcodes[1], 11);
        assert_eq!(idcodes[2], 12);
        let unique: std::collections::HashSet<u16> = idcodes.into_iter().collect();
        assert_eq!(unique.len(), 3, "all IDCodes must be distinct");
    }

    #[test]
    fn test_partial_overrides_auto_names_for_remainder() {
        let config = SyntheticConfig {
            pmu_count: 3,
            idcode: 1,
            pmu_overrides: vec![PmuSubConfig {
                station_name_suffix: "-ALPHA".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let cfg = config.build_config_frame2();
        assert_eq!(cfg.pmu_configs[0].stn, "SYNTH-PMU-ALPHA");
        assert_eq!(cfg.pmu_configs[1].stn, "SYNTH-PMU-PMU2");
        assert_eq!(cfg.pmu_configs[2].stn, "SYNTH-PMU-PMU3");
    }

    #[test]
    fn test_idcode_offset_overflow_returns_error() {
        let config = SyntheticConfig {
            pmu_count: 1,
            idcode: 65000,
            pmu_overrides: vec![PmuSubConfig {
                idcode_offset: 600,
                ..Default::default()
            }],
            ..Default::default()
        };
        let result = config.validate();
        assert!(
            result.is_err(),
            "overflow idcode_offset must fail validation"
        );
        let msg = result.unwrap_err().to_string();
        assert!(
            msg.contains("overflow") || msg.contains("exceeds"),
            "error message should describe overflow: {msg}"
        );
    }

    #[test]
    fn test_3_pmus_with_voltage_overrides_produce_different_magnitudes() {
        use crate::c37118::parser::stream::parse_stream;
        use crate::c37118::types::phasor::PhasorData;
        use crate::synthetic::write_synthetic_stream;

        let config = SyntheticConfig {
            pmu_count: 3,
            idcode: 1,
            duration_secs: 0.1,
            data_rate: 10,
            seed: Some(42),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            pmu_overrides: vec![
                PmuSubConfig {
                    station_name_suffix: "-A".to_string(),
                    voltage_base_ln: Some(7200.0),
                    ..Default::default()
                },
                PmuSubConfig {
                    station_name_suffix: "-B".to_string(),
                    voltage_base_ln: Some(14400.0),
                    ..Default::default()
                },
                PmuSubConfig {
                    station_name_suffix: "-C".to_string(),
                    voltage_base_ln: Some(3600.0),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        assert!(config.validate().is_ok());
        let binary = write_synthetic_stream(&config).unwrap();
        let (_cfg, frames) = parse_stream(&binary).unwrap();
        assert!(!frames.is_empty());

        let frame = &frames[0];
        assert_eq!(frame.pmu_data.len(), 3);

        let mag = |pmu_idx: usize| -> f32 {
            match &frame.pmu_data[pmu_idx].phasors[0] {
                PhasorData::Polar(p) => p.magnitude,
                PhasorData::Rectangular(r) => (r.real * r.real + r.imaginary * r.imaginary).sqrt(),
            }
        };

        let m0 = mag(0);
        let m1 = mag(1);
        let m2 = mag(2);

        assert!(
            (m1 - m0).abs() > 1000.0,
            "PMU 1 (14400V base) should have substantially higher magnitude than PMU 0 (7200V base): {m1} vs {m0}"
        );
        assert!(
            (m0 - m2).abs() > 1000.0,
            "PMU 0 (7200V base) should have substantially higher magnitude than PMU 2 (3600V base): {m0} vs {m2}"
        );
    }
}

#[cfg(test)]
mod mixed_encoding_tests {
    use super::*;
    use crate::c37118::parser::stream::parse_stream;
    use crate::synthetic::write_synthetic_stream;

    #[test]
    fn test_mixed_encoding_round_trip() {
        let config = SyntheticConfig {
            phasor_encoding: DataType::Int16,
            analog_encoding: DataType::Float32,
            freq_encoding: DataType::Int16,
            duration_secs: 0.1,
            data_rate: 120,
            seed: Some(42),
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
    fn test_generate_options_per_type_encoding() {
        use crate::cli::generate::GenerateOptions;
        let opts = GenerateOptions {
            output: "test.c37".to_string(),
            duration: 1.0,
            rate: 60,
            config_count: 1,
            encoding: DataType::Float32,
            phasor_encoding: Some(DataType::Int16),
            analog_encoding: Some(DataType::Float32),
            freq_encoding: Some(DataType::Int16),
            phasor_notation: PhasorNotation::Polar,
            voltage_ln: 7200.0,
            current: 300.0,
            inject_sag: false,
            scenario: None,
            seed: None,
            station_name: "TEST".to_string(),
            phasor_count: 4,
            nominal_freq: 60.0,
            analog_count: 0,
            analog_preset: None,
            digital_count: 0,
            digital_preset: None,
            pmu_count: 1,
            cfg2_interval: None,
            time_base: 1_000_000,
            header_text: None,
            include_cfg1: false,
            include_cfg3: false,
            include_commands: false,
        };
        let config = opts.to_synthetic_config();
        assert_eq!(config.phasor_encoding, DataType::Int16);
        assert_eq!(config.analog_encoding, DataType::Float32);
        assert_eq!(config.freq_encoding, DataType::Int16);
    }

    #[test]
    fn test_generate_options_fallback_to_default_encoding() {
        use crate::cli::generate::GenerateOptions;
        let opts = GenerateOptions {
            output: "test.c37".to_string(),
            duration: 1.0,
            rate: 60,
            config_count: 1,
            encoding: DataType::Int16,
            phasor_encoding: None,
            analog_encoding: None,
            freq_encoding: None,
            phasor_notation: PhasorNotation::Polar,
            voltage_ln: 7200.0,
            current: 300.0,
            inject_sag: false,
            scenario: None,
            seed: None,
            station_name: "TEST".to_string(),
            phasor_count: 4,
            nominal_freq: 60.0,
            analog_count: 0,
            analog_preset: None,
            digital_count: 0,
            digital_preset: None,
            pmu_count: 1,
            cfg2_interval: None,
            time_base: 1_000_000,
            header_text: None,
            include_cfg1: false,
            include_cfg3: false,
            include_commands: false,
        };
        let config = opts.to_synthetic_config();
        assert_eq!(config.phasor_encoding, DataType::Int16);
        assert_eq!(config.analog_encoding, DataType::Int16);
        assert_eq!(config.freq_encoding, DataType::Int16);
    }

    #[test]
    fn test_analog_preset_substation_round_trip() {
        use crate::c37118::parser::stream::parse_stream;
        use crate::synthetic::write_synthetic_stream;

        let config = SyntheticConfig {
            duration_secs: 1.0,
            data_rate: 60,
            seed: Some(42),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            analog_channels: analog_preset_substation(),
            ..Default::default()
        };

        let binary = write_synthetic_stream(&config).unwrap();
        let (cfg, frames) = parse_stream(&binary).unwrap();

        assert_eq!(
            cfg.pmu_configs[0].analog_names.len(),
            4,
            "ANNMR should be 4"
        );
        assert_eq!(cfg.pmu_configs[0].analog_names[0], "TEMP-XFMR");
        assert_eq!(cfg.pmu_configs[0].analog_names[1], "TAP-POS");
        assert_eq!(cfg.pmu_configs[0].analog_names[2], "MW");
        assert_eq!(cfg.pmu_configs[0].analog_names[3], "MVAR");

        assert!(!frames.is_empty());
        for frame in &frames {
            let analogs = &frame.pmu_data[0].analogs;
            assert_eq!(analogs.len(), 4, "Each frame should have 4 analog values");
        }
    }

    #[test]
    fn test_analog_preset_substation_temperature_bounds() {
        use crate::synthetic::write_synthetic_stream;

        let config = SyntheticConfig {
            duration_secs: 10.0,
            data_rate: 60,
            seed: Some(42),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            analog_channels: analog_preset_substation(),
            ..Default::default()
        };

        let binary = write_synthetic_stream(&config).unwrap();
        let (_, frames) = crate::c37118::parser::stream::parse_stream(&binary).unwrap();

        for frame in &frames {
            let analogs = &frame.pmu_data[0].analogs;
            let temp = analogs[0];
            assert!(
                (40.0..=95.0).contains(&temp),
                "Temperature should stay within bounds 40-95°C, got {}",
                temp
            );
        }
    }

    #[test]
    fn test_analog_preset_substation_tap_discrete() {
        use crate::c37118::parser::stream::parse_stream;
        use crate::synthetic::write_synthetic_stream;

        let config = SyntheticConfig {
            duration_secs: 10.0,
            data_rate: 60,
            seed: Some(42),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            analog_channels: analog_preset_substation(),
            ..Default::default()
        };

        let binary = write_synthetic_stream(&config).unwrap();
        let (_, frames) = parse_stream(&binary).unwrap();

        for frame in &frames {
            let analogs = &frame.pmu_data[0].analogs;
            let tap = analogs[1];
            let tap_int = tap.round();
            assert!(
                (tap - tap_int).abs() < 0.5,
                "Tap position should be close to integer, got {}",
                tap
            );
            assert!(
                (1.0..=17.0).contains(&tap),
                "Tap position should be in range 1-17"
            );
        }
    }

    #[test]
    fn test_analog_count_generic_round_trip() {
        use crate::c37118::parser::stream::parse_stream;
        use crate::c37118::types::format::PhasorNotation;
        use crate::cli::generate::GenerateOptions;

        let opts = GenerateOptions {
            output: "test.c37".to_string(),
            duration: 1.0,
            rate: 60,
            config_count: 1,
            encoding: DataType::Float32,
            phasor_encoding: None,
            analog_encoding: None,
            freq_encoding: None,
            phasor_notation: PhasorNotation::Polar,
            voltage_ln: 7200.0,
            current: 300.0,
            inject_sag: false,
            scenario: None,
            seed: Some(42),
            station_name: "TEST".to_string(),
            phasor_count: 8,
            nominal_freq: 60.0,
            analog_count: 2,
            analog_preset: None,
            digital_count: 0,
            digital_preset: None,
            pmu_count: 1,
            cfg2_interval: None,
            time_base: 1_000_000,
            header_text: None,
            include_cfg1: false,
            include_cfg3: false,
            include_commands: false,
        };
        let config = opts.to_synthetic_config();
        assert_eq!(config.analog_channels.len(), 2);

        let binary = write_synthetic_stream(&config).unwrap();
        let (cfg, frames) = parse_stream(&binary).unwrap();

        assert_eq!(cfg.pmu_configs[0].analog_names.len(), 2);
        assert!(!frames.is_empty());
        assert_eq!(frames[0].pmu_data[0].analogs.len(), 2);
    }

    #[test]
    fn test_default_no_analogs() {
        use crate::c37118::parser::stream::parse_stream;
        use crate::synthetic::write_synthetic_stream;

        let config = SyntheticConfig {
            duration_secs: 1.0,
            data_rate: 60,
            seed: Some(42),
            ..Default::default()
        };

        let binary = write_synthetic_stream(&config).unwrap();
        let (cfg, frames) = parse_stream(&binary).unwrap();

        assert_eq!(
            cfg.pmu_configs[0].analog_names.len(),
            0,
            "Default should have no analogs"
        );
        assert!(frames[0].pmu_data[0].analogs.is_empty());
    }

    #[test]
    fn test_analog_preset_substation_derived_power_correlation() {
        use crate::c37118::parser::stream::parse_stream;
        use crate::c37118::types::phasor::PhasorData;
        use crate::synthetic::write_synthetic_stream;

        let config = SyntheticConfig {
            duration_secs: 1.0,
            data_rate: 60,
            seed: Some(42),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            analog_channels: analog_preset_substation(),
            ..Default::default()
        };

        let binary = write_synthetic_stream(&config).unwrap();
        let (cfg, frames) = parse_stream(&binary).unwrap();

        let pmu_cfg = &cfg.pmu_configs[0];
        let _phunit_scale = pmu_cfg.phasor_units[0].scale as f32;

        for frame in &frames {
            let pmu = &frame.pmu_data[0];
            let v_mag = match &pmu.phasors[0] {
                PhasorData::Polar(p) => p.magnitude,
                _ => continue,
            };
            let i_mag = match &pmu.phasors[4] {
                PhasorData::Polar(p) => p.magnitude,
                _ => continue,
            };
            let i_angle = match &pmu.phasors[4] {
                PhasorData::Polar(p) => p.angle_rad,
                _ => continue,
            };
            let v_angle = match &pmu.phasors[0] {
                PhasorData::Polar(p) => p.angle_rad,
                _ => continue,
            };

            let angle_diff = v_angle - i_angle;
            let expected_mw = v_mag * i_mag * angle_diff.cos();
            let expected_mvar = v_mag * i_mag * angle_diff.sin();

            let mw = pmu.analogs[2];
            let _mvar = pmu.analogs[3];

            let tolerance = (expected_mw.abs() + expected_mvar.abs()) * 0.01 + 10.0;
            assert!(
                (mw - expected_mw).abs() < tolerance,
                "MW should correlate with V*I*cos(theta), expected {}, got {}",
                expected_mw,
                mw
            );
        }
    }
}

#[cfg(test)]
mod digital_tests {
    use super::*;
    use crate::c37118::parser::stream::parse_stream;
    use crate::synthetic::write_synthetic_stream;

    #[test]
    fn test_digital_preset_breaker_round_trip() {
        let config = SyntheticConfig {
            duration_secs: 1.0,
            data_rate: 60,
            seed: Some(42),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            digital_words: digital_preset_breaker(),
            ..Default::default()
        };

        let binary = write_synthetic_stream(&config).unwrap();
        let (cfg, frames) = parse_stream(&binary).unwrap();

        assert_eq!(
            cfg.pmu_configs[0].digital_count, 1,
            "should have 1 digital word"
        );

        assert_eq!(
            cfg.pmu_configs[0].digital_units.len(),
            1,
            "should have 1 digital unit"
        );
        let dig_unit = &cfg.pmu_configs[0].digital_units[0];
        assert_eq!(
            dig_unit.normal_status, 0x0047,
            "normal_status should match preset"
        );
        assert_eq!(
            dig_unit.valid_bits, 0x003F,
            "valid_bits should be toggle_bits"
        );

        assert!(!frames.is_empty());
        assert_eq!(
            frames[0].pmu_data[0].digitals.len(),
            1,
            "each frame should have 1 digital word"
        );
    }

    #[test]
    fn test_digital_preset_breaker_normal_state() {
        let config = SyntheticConfig {
            duration_secs: 0.1,
            data_rate: 60,
            seed: Some(42),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            digital_words: digital_preset_breaker(),
            ..Default::default()
        };

        let binary = write_synthetic_stream(&config).unwrap();
        let (_, frames) = parse_stream(&binary).unwrap();

        let first_word = frames[0].pmu_data[0].digitals[0];
        assert_eq!(
            first_word & 0x0047,
            0x0047,
            "normal_state bits 0,1,2,6 should be set"
        );
    }

    #[test]
    fn test_digital_default_zero_words() {
        let config = SyntheticConfig::default();

        let cfg = config.build_config_frame2();
        assert_eq!(
            cfg.pmu_configs[0].digital_count, 0,
            "default should have 0 digital words"
        );
        assert!(cfg.pmu_configs[0].digital_units.is_empty());
    }

    #[test]
    fn test_digital_generic_count_round_trip() {
        let config = SyntheticConfig {
            duration_secs: 0.1,
            data_rate: 60,
            seed: Some(42),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            digital_words: vec![DigitalWordConfig {
                channel_names: std::array::from_fn(|i| format!("CHAN-{}", i)),
                normal_state: 0x0000,
                toggle_bits: 0x0001,
                toggle_probability: 0.0,
            }],
            ..Default::default()
        };

        let binary = write_synthetic_stream(&config).unwrap();
        let (cfg, frames) = parse_stream(&binary).unwrap();

        assert_eq!(cfg.pmu_configs[0].digital_count, 1);
        assert_eq!(cfg.pmu_configs[0].digital_units.len(), 1);
        assert_eq!(frames[0].pmu_data[0].digitals.len(), 1);
    }

    #[test]
    fn test_digital_words_with_fault_correlation() {
        use crate::synthetic::scenario::{Scenario, ScenarioInstance};

        let config = SyntheticConfig {
            duration_secs: 1.0,
            data_rate: 60,
            seed: Some(42),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            digital_words: digital_preset_breaker(),
            scenarios: vec![ScenarioInstance {
                scenario: Scenario::UnbalancedFault {
                    fault_type: crate::synthetic::scenario::FaultType::LineToGround(
                        crate::synthetic::scenario::Phase::A,
                    ),
                    severity_pu: 0.5,
                    fault_current_multiplier: 5.0,
                },
                start_frame: 30,
                duration_frames: 20,
            }],
            ..Default::default()
        };

        let binary = write_synthetic_stream(&config).unwrap();
        let (_, frames) = parse_stream(&binary).unwrap();

        let _before_fault = frames[25].pmu_data[0].digitals[0];
        let during_fault = frames[35].pmu_data[0].digitals[0];
        let _after_fault = frames[55].pmu_data[0].digitals[0];

        assert!(
            (during_fault & 0x0008) != 0,
            "During fault: A-TRIP should be set"
        );
        assert!(
            (during_fault & 0x0001) == 0,
            "During fault: A-CLOSE should be cleared"
        );
    }

    #[test]
    fn test_digital_toggle_rate_low() {
        let config = SyntheticConfig {
            duration_secs: 10.0,
            data_rate: 60,
            seed: Some(42),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            digital_words: vec![DigitalWordConfig {
                channel_names: std::array::from_fn(|i| format!("DIG-{}", i)),
                normal_state: 0x0000,
                toggle_bits: 0xFFFF,
                toggle_probability: 0.0001,
            }],
            ..Default::default()
        };

        let binary = write_synthetic_stream(&config).unwrap();
        let (_, frames) = parse_stream(&binary).unwrap();

        let mut transitions = 0usize;
        let mut prev_word = frames[0].pmu_data[0].digitals[0];
        for frame in &frames[1..] {
            let curr_word = frame.pmu_data[0].digitals[0];
            if curr_word != prev_word {
                transitions += 1;
            }
            prev_word = curr_word;
        }

        let total_frames = frames.len() - 1;
        let toggle_rate = transitions as f64 / total_frames as f64;
        assert!(
            toggle_rate < 0.01,
            "Toggle rate {} should be very low (< 1%)",
            toggle_rate
        );
    }

    #[test]
    fn test_digital_preset_breaker_cfg2_matches() {
        let config = SyntheticConfig {
            duration_secs: 1.0,
            data_rate: 60,
            digital_words: digital_preset_breaker(),
            ..Default::default()
        };

        let cfg = config.build_config_frame2();
        let pmu_cfg = &cfg.pmu_configs[0];

        assert_eq!(pmu_cfg.digital_count, 1);
        assert_eq!(pmu_cfg.digital_units.len(), 1);
        assert_eq!(pmu_cfg.digital_units[0].normal_status, 0x0047);
        assert_eq!(pmu_cfg.digital_units[0].valid_bits, 0x003F);
    }

    #[test]
    fn test_digital_deterministic_output() {
        let config1 = SyntheticConfig {
            duration_secs: 1.0,
            data_rate: 60,
            seed: Some(12345),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            digital_words: vec![DigitalWordConfig {
                channel_names: std::array::from_fn(|i| format!("DIG-{}", i)),
                normal_state: 0x0000,
                toggle_bits: 0xFFFF,
                toggle_probability: 0.001,
            }],
            ..Default::default()
        };

        let binary1 = write_synthetic_stream(&config1).unwrap();

        let config2 = SyntheticConfig {
            duration_secs: 1.0,
            data_rate: 60,
            seed: Some(12345),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            digital_words: vec![DigitalWordConfig {
                channel_names: std::array::from_fn(|i| format!("DIG-{}", i)),
                normal_state: 0x0000,
                toggle_bits: 0xFFFF,
                toggle_probability: 0.001,
            }],
            ..Default::default()
        };

        let binary2 = write_synthetic_stream(&config2).unwrap();

        assert_eq!(
            binary1, binary2,
            "Same seed should produce identical output"
        );
    }

    #[test]
    fn test_digital_fault_phase_b_correlation() {
        use crate::synthetic::scenario::{Scenario, ScenarioInstance};

        let config = SyntheticConfig {
            duration_secs: 1.0,
            data_rate: 60,
            seed: Some(42),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            digital_words: digital_preset_breaker(),
            scenarios: vec![ScenarioInstance {
                scenario: Scenario::UnbalancedFault {
                    fault_type: crate::synthetic::scenario::FaultType::LineToGround(
                        crate::synthetic::scenario::Phase::B,
                    ),
                    severity_pu: 0.5,
                    fault_current_multiplier: 5.0,
                },
                start_frame: 30,
                duration_frames: 20,
            }],
            ..Default::default()
        };

        let binary = write_synthetic_stream(&config).unwrap();
        let (_, frames) = parse_stream(&binary).unwrap();

        let during_fault = frames[35].pmu_data[0].digitals[0];

        assert!(
            (during_fault & 0x0010) != 0,
            "During fault: B-TRIP (bit 4) should be set"
        );
        assert!(
            (during_fault & 0x0002) == 0,
            "During fault: B-CLOSE (bit 1) should be cleared"
        );
    }

    #[test]
    fn test_digital_fault_phase_c_correlation() {
        use crate::synthetic::scenario::{Scenario, ScenarioInstance};

        let config = SyntheticConfig {
            duration_secs: 1.0,
            data_rate: 60,
            seed: Some(42),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            digital_words: digital_preset_breaker(),
            scenarios: vec![ScenarioInstance {
                scenario: Scenario::UnbalancedFault {
                    fault_type: crate::synthetic::scenario::FaultType::LineToGround(
                        crate::synthetic::scenario::Phase::C,
                    ),
                    severity_pu: 0.5,
                    fault_current_multiplier: 5.0,
                },
                start_frame: 30,
                duration_frames: 20,
            }],
            ..Default::default()
        };

        let binary = write_synthetic_stream(&config).unwrap();
        let (_, frames) = parse_stream(&binary).unwrap();

        let during_fault = frames[35].pmu_data[0].digitals[0];

        assert!(
            (during_fault & 0x0020) != 0,
            "During fault: C-TRIP (bit 5) should be set"
        );
        assert!(
            (during_fault & 0x0004) == 0,
            "During fault: C-CLOSE (bit 2) should be cleared"
        );
    }

    #[test]
    fn test_digital_reclosure_after_fault() {
        use crate::synthetic::scenario::{Scenario, ScenarioInstance};

        let config = SyntheticConfig {
            duration_secs: 1.0,
            data_rate: 60,
            seed: Some(42),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            digital_words: digital_preset_breaker(),
            scenarios: vec![ScenarioInstance {
                scenario: Scenario::UnbalancedFault {
                    fault_type: crate::synthetic::scenario::FaultType::LineToGround(
                        crate::synthetic::scenario::Phase::A,
                    ),
                    severity_pu: 0.5,
                    fault_current_multiplier: 5.0,
                },
                start_frame: 30,
                duration_frames: 20,
            }],
            ..Default::default()
        };

        let binary = write_synthetic_stream(&config).unwrap();
        let (_, frames) = parse_stream(&binary).unwrap();

        let during_fault = frames[35].pmu_data[0].digitals[0];
        let after_fault = frames[55].pmu_data[0].digitals[0];

        assert!(
            (during_fault & 0x0001) == 0,
            "During fault: A-CLOSE should be cleared"
        );
        assert!(
            (after_fault & 0x0001) != 0,
            "After fault: A-CLOSE should be restored (reclose)"
        );
    }
}
