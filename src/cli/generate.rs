use crate::c37118::types::format::{DataType, PhasorNotation};
use crate::synthetic::analog_preset_substation;
use crate::synthetic::config::{AnalogBehavior, AnalogChannelConfig, DigitalWordConfig};
use crate::synthetic::digital_preset_breaker;
use crate::synthetic::preset_from_name;
use crate::synthetic::scenario::{
    Scenario, ScenarioInstance, scenario_default_duration, scenario_from_name,
};
use crate::synthetic::{SyntheticConfig, write_synthetic_stream};
use clap::ValueEnum;
use rand::SeedableRng;
use rand::rngs::StdRng;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum AnalogPreset {
    Substation,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum DigitalPreset {
    Breaker,
}

pub struct GenerateOptions {
    pub output: String,
    pub duration: f64,
    pub rate: i16,
    pub config_count: u16,
    pub encoding: DataType,
    pub phasor_encoding: Option<DataType>,
    pub analog_encoding: Option<DataType>,
    pub freq_encoding: Option<DataType>,
    pub phasor_notation: PhasorNotation,
    pub voltage_ln: f32,
    pub current: f32,
    pub inject_sag: bool,
    pub scenario: Option<String>,
    pub seed: Option<u64>,
    pub station_name: String,
    pub phasor_count: usize,
    pub nominal_freq: f32,
    pub analog_count: usize,
    pub analog_preset: Option<AnalogPreset>,
    pub digital_count: usize,
    pub digital_preset: Option<DigitalPreset>,
    pub pmu_count: usize,
    pub cfg2_interval: Option<f64>,
    pub time_base: u32,
    pub header_text: Option<String>,
    pub include_cfg1: bool,
    pub include_cfg3: bool,
    pub include_commands: bool,
}

impl GenerateOptions {
    pub fn to_synthetic_config(&self) -> SyntheticConfig {
        let start_time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);

        let seed = self.seed.unwrap_or(start_time);
        let mut scenarios = Vec::new();

        if self.inject_sag {
            let abs_rate = self.rate.unsigned_abs() as f64;
            let total_frames = if self.rate > 0 {
                (self.duration * abs_rate).ceil() as usize
            } else {
                (self.duration / abs_rate).ceil() as usize
            };
            let mid_frame = total_frames / 2;
            let mut duration_frames = (0.2 * abs_rate).ceil() as usize;
            let available = total_frames.saturating_sub(mid_frame);
            if duration_frames > available {
                duration_frames = available.saturating_sub(1);
            }
            duration_frames = duration_frames.max(1);
            scenarios.push(ScenarioInstance {
                scenario: Scenario::VoltageSag { depth_pu: 0.8 },
                start_frame: mid_frame,
                duration_frames,
            });
        }

        if let Some(ref scenario_str) = self.scenario {
            let names: Vec<&str> = scenario_str.split(',').map(|s| s.trim()).collect();
            let n = names.len();
            if n > 0 {
                let abs_rate = self.rate.unsigned_abs() as f64;
                let total_frames = if self.rate > 0 {
                    (self.duration * abs_rate).ceil() as usize
                } else {
                    (self.duration / abs_rate).ceil() as usize
                };

                if n == 1 {
                    let name = names[0];
                    let mut rng = StdRng::seed_from_u64(seed);
                    if let Some(preset_scenarios) =
                        preset_from_name(name, total_frames, self.rate, &mut rng)
                    {
                        scenarios.extend(preset_scenarios);
                    } else {
                        match scenario_from_name(name) {
                            Ok(scenario) => {
                                let slot_size = total_frames / 2;
                                let mut duration = scenario_default_duration(&scenario, self.rate);
                                let available = slot_size.saturating_sub(10);
                                if duration > available {
                                    duration = available;
                                }
                                scenarios.push(ScenarioInstance {
                                    scenario,
                                    start_frame: slot_size,
                                    duration_frames: duration.max(1),
                                });
                            }
                            Err(e) => {
                                eprintln!("Warning: unknown scenario '{}': {}", name, e);
                            }
                        }
                    }
                } else {
                    let slot_count = n + 1;
                    let slot_size = total_frames / slot_count;

                    for (i, name) in names.iter().enumerate() {
                        if preset_from_name(
                            name,
                            total_frames,
                            self.rate,
                            &mut StdRng::seed_from_u64(seed),
                        )
                        .is_some()
                        {
                            eprintln!(
                                "Warning: preset '{}' cannot be used in comma-separated list, use it alone",
                                name
                            );
                            continue;
                        }
                        match scenario_from_name(name) {
                            Ok(scenario) => {
                                let mut duration = scenario_default_duration(&scenario, self.rate);
                                let available = slot_size.saturating_sub(10);
                                if duration > available {
                                    duration = available;
                                }
                                let start_frame = (i + 1) * slot_size;
                                scenarios.push(ScenarioInstance {
                                    scenario,
                                    start_frame,
                                    duration_frames: duration.max(1),
                                });
                            }
                            Err(e) => {
                                eprintln!("Warning: unknown scenario '{}': {}", name, e);
                            }
                        }
                    }
                }
            }
        }

        let analog_channels = if let Some(preset) = self.analog_preset {
            match preset {
                AnalogPreset::Substation => analog_preset_substation(),
            }
        } else if self.analog_count > 0 {
            (0..self.analog_count)
                .map(|i| AnalogChannelConfig {
                    name: format!("ANALOG-{}", i + 1),
                    analog_type: 2,
                    anunit_scale: 1,
                    base_value: 0.0,
                    noise_stddev: 1.0,
                    behavior: AnalogBehavior::Constant,
                })
                .collect()
        } else {
            Vec::new()
        };

        let digital_words = if let Some(preset) = self.digital_preset {
            match preset {
                DigitalPreset::Breaker => digital_preset_breaker(),
            }
        } else if self.digital_count > 0 {
            (0..self.digital_count)
                .map(|i| {
                    let channel_names: [String; 16] =
                        std::array::from_fn(|j| format!("DIG-{}-{}", i + 1, j));
                    DigitalWordConfig {
                        channel_names,
                        normal_state: 0x0000,
                        toggle_bits: 0xFFFF,
                        toggle_probability: 0.001,
                    }
                })
                .collect()
        } else {
            Vec::new()
        };

        SyntheticConfig {
            nominal_freq: self.nominal_freq,
            voltage_base_ln: self.voltage_ln,
            current_base: self.current,
            freq_noise_stddev: 0.01,
            voltage_noise_pct: 0.5,
            start_time,
            duration_secs: self.duration,
            data_rate: self.rate,
            config_count: self.config_count,
            phasor_encoding: self.phasor_encoding.unwrap_or(self.encoding),
            analog_encoding: self.analog_encoding.unwrap_or(self.encoding),
            freq_encoding: self.freq_encoding.unwrap_or(self.encoding),
            phasor_notation: self.phasor_notation,
            station_name: self.station_name.clone(),
            idcode: 1,
            scenarios,
            seed: Some(seed),
            phasor_count: self.phasor_count,
            analog_channels,
            digital_words,
            pmu_count: self.pmu_count,
            pmu_overrides: Vec::new(),
            cfg2_retransmit_interval_secs: self.cfg2_interval,
            time_base: self.time_base,
            header_text: self.header_text.clone(),
            include_cfg1: self.include_cfg1,
            include_cfg3: self.include_cfg3,
            include_commands: self.include_commands,
        }
    }
}

pub fn run(options: GenerateOptions) -> Result<GenerateSummary, GenerateError> {
    let config = options.to_synthetic_config();
    config
        .validate()
        .map_err(|e| GenerateError::Config(e.to_string()))?;

    let total_frames = config.total_frames();

    let data = write_synthetic_stream(&config).map_err(GenerateError::C37)?;
    std::fs::write(&options.output, &data).map_err(GenerateError::Io)?;

    let config_frames = 1 // CFG-2 (always)
        + usize::from(config.include_cfg1)
        + usize::from(config.include_cfg3);

    Ok(GenerateSummary {
        config_frames,
        data_frames: total_frames,
        output_bytes: data.len() as u64,
        duration_sec: config.duration_secs,
    })
}

#[derive(Debug)]
pub struct GenerateSummary {
    pub config_frames: usize,
    pub data_frames: usize,
    pub output_bytes: u64,
    pub duration_sec: f64,
}

#[derive(Debug, thiserror::Error)]
pub enum GenerateError {
    #[error("C37.118 error: {0}")]
    C37(#[from] crate::c37118::error::C37Error),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Configuration error: {0}")]
    Config(String),
}

pub fn print_summary(summary: &GenerateSummary) {
    println!("Generation complete:");
    println!("  Config frames: {}", summary.config_frames);
    println!("  Data frames: {}", summary.data_frames);
    println!("  Output size: {} bytes", summary.output_bytes);
    println!("  Duration: {:.3}s", summary.duration_sec);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    #[test]
    fn test_generate_options_default() {
        let opts = GenerateOptions {
            output: "test.c37".to_string(),
            duration: 60.0,
            rate: 120,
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
            seed: None,
            station_name: "SYNTH-PMU".to_string(),
            phasor_count: 8,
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
        assert_eq!(opts.duration, 60.0);
        assert_eq!(opts.rate, 120);
    }

    #[test]
    fn test_generate_options_to_synthetic_config() {
        let opts = GenerateOptions {
            output: "test.c37".to_string(),
            duration: 10.0,
            rate: 60,
            config_count: 1,
            encoding: DataType::Float32,
            phasor_encoding: None,
            analog_encoding: None,
            freq_encoding: None,
            phasor_notation: PhasorNotation::Polar,
            voltage_ln: 4800.0,
            current: 200.0,
            inject_sag: true,
            scenario: None,
            seed: None,
            station_name: "TEST-PMU".to_string(),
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
        assert_eq!(config.duration_secs, 10.0);
        assert_eq!(config.data_rate, 60);
        assert_eq!(config.voltage_base_ln, 4800.0);
        assert_eq!(config.current_base, 200.0);
        assert!(!config.scenarios.is_empty());
        assert_eq!(config.station_name, "TEST-PMU");
        assert_eq!(config.phasor_count, 4);
    }

    #[test]
    fn test_run_creates_binary_file() {
        let output = NamedTempFile::new().unwrap();
        let opts = GenerateOptions {
            output: output.path().to_string_lossy().to_string(),
            duration: 0.1,
            rate: 120,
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
            seed: None,
            station_name: "TEST".to_string(),
            phasor_count: 8,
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
        let result = run(opts);
        assert!(result.is_ok(), "run should succeed: {:?}", result.err());
        let summary = result.unwrap();
        assert!(summary.data_frames > 0);
        assert!(summary.output_bytes > 0);
    }

    #[test]
    fn test_run_binary_output_sync_word() {
        let output = NamedTempFile::new().unwrap();
        let opts = GenerateOptions {
            output: output.path().to_string_lossy().to_string(),
            duration: 0.1,
            rate: 120,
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
            seed: None,
            station_name: "TEST".to_string(),
            phasor_count: 8,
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
        run(opts).unwrap();
        let data = std::fs::read(output.path()).unwrap();
        assert_eq!(&data[0..2], &[0xAA, 0x32], "CFG-2 sync should be 0xAA32");
    }

    #[test]
    fn test_run_with_sag_creates_file() {
        let output = NamedTempFile::new().unwrap();
        let opts = GenerateOptions {
            output: output.path().to_string_lossy().to_string(),
            duration: 0.1,
            rate: 120,
            config_count: 1,
            encoding: DataType::Float32,
            phasor_encoding: None,
            analog_encoding: None,
            freq_encoding: None,
            phasor_notation: PhasorNotation::Polar,
            voltage_ln: 7200.0,
            current: 300.0,
            inject_sag: true,
            scenario: None,
            seed: None,
            station_name: "TEST".to_string(),
            phasor_count: 8,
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
        let result = run(opts);
        assert!(result.is_ok());

        let data = std::fs::read(output.path()).unwrap();
        assert_eq!(&data[0..2], &[0xAA, 0x32], "CFG-2 sync should be 0xAA32");
    }

    #[test]
    fn test_summary_default() {
        let summary = GenerateSummary {
            config_frames: 1,
            data_frames: 1200,
            output_bytes: 108000,
            duration_sec: 10.0,
        };
        assert_eq!(summary.data_frames, 1200);
    }

    #[test]
    fn test_generate_custom_voltage() {
        let output = NamedTempFile::new().unwrap();
        let opts = GenerateOptions {
            output: output.path().to_string_lossy().to_string(),
            duration: 0.1,
            rate: 60,
            config_count: 1,
            encoding: DataType::Float32,
            phasor_encoding: None,
            analog_encoding: None,
            freq_encoding: None,
            phasor_notation: PhasorNotation::Polar,
            voltage_ln: 4800.0,
            current: 200.0,
            inject_sag: false,
            scenario: None,
            seed: None,
            station_name: "TEST".to_string(),
            phasor_count: 8,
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
        assert_eq!(config.voltage_base_ln, 4800.0);
        assert_eq!(config.current_base, 200.0);
    }

    #[test]
    fn test_generate_with_scenario_arg() {
        let opts = GenerateOptions {
            output: "test.c37".to_string(),
            duration: 1.0,
            rate: 120,
            config_count: 1,
            encoding: DataType::Float32,
            phasor_encoding: None,
            analog_encoding: None,
            freq_encoding: None,
            phasor_notation: PhasorNotation::Polar,
            voltage_ln: 7200.0,
            current: 300.0,
            inject_sag: false,
            scenario: Some("sag,swell".to_string()),
            seed: Some(42),
            station_name: "TEST".to_string(),
            phasor_count: 8,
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
        assert_eq!(config.scenarios.len(), 2);
    }

    #[test]
    fn test_generate_seed_is_set() {
        let opts = GenerateOptions {
            output: "test.c37".to_string(),
            duration: 1.0,
            rate: 120,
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
            seed: Some(12345),
            station_name: "TEST".to_string(),
            phasor_count: 8,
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
        assert_eq!(config.seed, Some(12345));
    }
}
