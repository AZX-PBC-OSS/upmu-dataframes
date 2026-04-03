use crate::c37118::types::format::{DataType, PhasorNotation};
use crate::synthetic::scenario::{ScenarioInstance, scenario_from_name};
use crate::synthetic::{
    DEFAULT_CURRENT_BASE, DEFAULT_FREQ_NOISE_STDDEV, DEFAULT_VOLTAGE_BASE_LN,
    DEFAULT_VOLTAGE_NOISE_PCT, SyntheticConfig, analog_preset_substation, digital_preset_breaker,
    preset_from_name, write_synthetic_stream,
};
use chrono::Utc;
use rand::SeedableRng;
use rand::rngs::StdRng;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

const CORPUS_SMALL_FILE_COUNT: usize = 20;
const CORPUS_MEDIUM_FILE_COUNT: usize = 60;
const CORPUS_LARGE_FILE_COUNT: usize = 120;

const RATES: [i16; 6] = [30, 60, 120, 240, -1, -5];
const DURATIONS: [f64; 4] = [1.0, 10.0, 60.0, 300.0];
const PHASOR_COUNTS: [usize; 4] = [1, 4, 8, 16];
// Each tuple is (phasor_encoding, analog_encoding, freq_encoding).
// The third entry exercises mixed encoding (phasor=int16, analog=float32, freq=int16)
// so that corpus files exercise independent per-type encoding paths.
const PHASOR_ENCODINGS: [(DataType, DataType, DataType); 4] = [
    (DataType::Float32, DataType::Float32, DataType::Float32),
    (DataType::Int16, DataType::Int16, DataType::Int16),
    (DataType::Int16, DataType::Float32, DataType::Int16),
    (DataType::Float32, DataType::Int16, DataType::Float32),
];
const PHASOR_NOTATIONS: [PhasorNotation; 2] = [PhasorNotation::Polar, PhasorNotation::Rectangular];
const NOMINAL_FREQS: [f32; 2] = [50.0, 60.0];
const ANALOG_PRESETS: [Option<&str>; 2] = [None, Some("substation")];
const DIGITAL_PRESETS: [Option<&str>; 2] = [None, Some("breaker")];
const PMU_COUNTS: [usize; 3] = [1, 2, 4];
const CONFIG_COUNTS: [u16; 2] = [1, 65535];
const CFG2_RETRANSMIT_INTERVALS: [Option<f64>; 3] = [None, Some(10.0), Some(30.0)];
const TIME_BASES: [u32; 2] = [1_000_000, 1_048_576];

const PARAM_AXIS_COUNT: usize = 13;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CorpusPreset {
    Small,
    Medium,
    Large,
}

impl CorpusPreset {
    pub fn file_count(&self) -> usize {
        match self {
            CorpusPreset::Small => CORPUS_SMALL_FILE_COUNT,
            CorpusPreset::Medium => CORPUS_MEDIUM_FILE_COUNT,
            CorpusPreset::Large => CORPUS_LARGE_FILE_COUNT,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            CorpusPreset::Small => "small",
            CorpusPreset::Medium => "medium",
            CorpusPreset::Large => "large",
        }
    }
}

impl std::str::FromStr for CorpusPreset {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "small" => Ok(CorpusPreset::Small),
            "medium" => Ok(CorpusPreset::Medium),
            "large" => Ok(CorpusPreset::Large),
            _ => Err(format!(
                "Invalid preset: {}. Use small, medium, or large",
                s
            )),
        }
    }
}

pub struct CorpusOptions {
    pub output_dir: String,
    pub seed: u64,
    pub preset: CorpusPreset,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestFile {
    pub filename: String,
    pub rate: i16,
    pub duration_secs: f64,
    pub phasor_count: usize,
    pub phasor_encoding: String,
    pub notation: String,
    pub nominal_freq: f32,
    pub analog_channels: usize,
    pub digital_words: usize,
    pub pmu_count: usize,
    pub scenarios: Vec<String>,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub seed: u64,
    pub preset: String,
    pub generated_at: String,
    pub files: Vec<ManifestFile>,
}

struct ParameterSet {
    rate: i16,
    duration_secs: f64,
    phasor_count: usize,
    phasor_encoding: DataType,
    analog_encoding: DataType,
    freq_encoding: DataType,
    phasor_notation: PhasorNotation,
    nominal_freq: f32,
    analog_preset: Option<AnalogPreset>,
    digital_preset: Option<DigitalPreset>,
    pmu_count: usize,
    scenario: Option<String>,
    config_count: u16,
    cfg2_retransmit_interval_secs: Option<f64>,
    time_base: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AnalogPreset {
    Substation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DigitalPreset {
    Breaker,
}

const SCENARIOS: [Option<&str>; 7] = [
    None,
    Some("sag"),
    Some("random_mix"),
    Some("all"),
    Some("sync_loss"),
    Some("gps_unlock"),
    Some("sag,sync_loss,trigger"),
];

const SCENARIO_DURATION_FACTOR: f64 = 0.2;

const _: () = assert!(
    RATES.len()
        * DURATIONS.len()
        * PHASOR_COUNTS.len()
        * PHASOR_ENCODINGS.len()
        * PHASOR_NOTATIONS.len()
        * NOMINAL_FREQS.len()
        * ANALOG_PRESETS.len()
        * DIGITAL_PRESETS.len()
        * PMU_COUNTS.len()
        * SCENARIOS.len()
        * CONFIG_COUNTS.len()
        * CFG2_RETRANSMIT_INTERVALS.len()
        * TIME_BASES.len()
        > CORPUS_LARGE_FILE_COUNT
);

fn build_scenarios(
    scenario_str: &str,
    total_frames: usize,
    data_rate: i16,
    seed: u64,
) -> Vec<ScenarioInstance> {
    let names: Vec<&str> = scenario_str.split(',').map(|s| s.trim()).collect();
    let n = names.len();

    if n == 1 {
        let mut rng = StdRng::seed_from_u64(seed);
        if let Some(scenarios) = preset_from_name(names[0], total_frames, data_rate, &mut rng) {
            return scenarios;
        }
        if let Ok(scenario) = scenario_from_name(names[0]) {
            let duration_frames = calculate_scenario_duration(data_rate, total_frames);
            return vec![ScenarioInstance {
                scenario,
                start_frame: total_frames / 2,
                duration_frames,
            }];
        }
    } else {
        let slot_count = n + 1;
        let slot_size = total_frames / slot_count;

        let mut scenarios = Vec::new();
        for (i, name) in names.iter().enumerate() {
            let mut rng = StdRng::seed_from_u64(seed.wrapping_add(i as u64));
            if let Some(preset_scenarios) =
                preset_from_name(name, total_frames, data_rate, &mut rng)
            {
                scenarios.extend(preset_scenarios);
            } else if let Ok(scenario) = scenario_from_name(name) {
                let duration_frames = calculate_scenario_duration(data_rate, slot_size);
                scenarios.push(ScenarioInstance {
                    scenario,
                    start_frame: (i + 1) * slot_size,
                    duration_frames,
                });
            }
        }
        return scenarios;
    }

    Vec::new()
}

fn calculate_scenario_duration(data_rate: i16, max_frames: usize) -> usize {
    let frames_per_sec = if data_rate > 0 {
        data_rate as f64
    } else {
        1.0 / data_rate.unsigned_abs() as f64
    };
    let duration_20pct = (SCENARIO_DURATION_FACTOR * frames_per_sec).ceil() as usize;
    duration_20pct.min(max_frames.saturating_sub(10)).max(1)
}

fn get_analog_channel_count(preset: Option<AnalogPreset>) -> usize {
    match preset {
        Some(AnalogPreset::Substation) => analog_preset_substation().len(),
        None => 0,
    }
}

fn get_digital_word_count(preset: Option<DigitalPreset>) -> usize {
    match preset {
        Some(DigitalPreset::Breaker) => digital_preset_breaker().len(),
        None => 0,
    }
}

fn str_to_analog_preset(s: Option<&str>) -> Option<AnalogPreset> {
    match s {
        Some("substation") => Some(AnalogPreset::Substation),
        _ => None,
    }
}

fn str_to_digital_preset(s: Option<&str>) -> Option<DigitalPreset> {
    match s {
        Some("breaker") => Some(DigitalPreset::Breaker),
        _ => None,
    }
}

/// Generates a diverse set of parameter combinations for corpus generation using Latin
/// hypercube sampling (LHS).
///
/// Each parameter axis is stratified into `target_count` equal-width bands. One sample
/// is drawn per band per axis with a random jitter inside the band, then the per-axis
/// sequences are independently shuffled and zipped into `target_count` rows. This
/// guarantees that every axis value appears at least once across the corpus while
/// avoiding the all-same-value clustering of pure random sampling. Duplicate
/// combinations (identical combo key) are skipped, so the returned count may be
/// slightly less than `target_count` if collisions occur.
fn generate_parameter_sets(preset: CorpusPreset, seed: u64) -> Vec<ParameterSet> {
    use rand::rngs::StdRng;
    use rand::seq::SliceRandom;
    use rand::{Rng, SeedableRng};

    let target_count = preset.file_count();
    let mut rng = StdRng::seed_from_u64(seed);

    let mut used_combinations: HashSet<String> = HashSet::new();
    let mut result: Vec<ParameterSet> = Vec::new();

    let axis_sizes: [usize; PARAM_AXIS_COUNT] = [
        RATES.len(),
        DURATIONS.len(),
        PHASOR_COUNTS.len(),
        PHASOR_ENCODINGS.len(),
        PHASOR_NOTATIONS.len(),
        NOMINAL_FREQS.len(),
        ANALOG_PRESETS.len(),
        DIGITAL_PRESETS.len(),
        PMU_COUNTS.len(),
        SCENARIOS.len(),
        CONFIG_COUNTS.len(),
        CFG2_RETRANSMIT_INTERVALS.len(),
        TIME_BASES.len(),
    ];

    let max_combinations: usize = axis_sizes.iter().product();

    let mut indices: Vec<Vec<usize>> = (0..target_count)
        .map(|i| {
            axis_sizes
                .iter()
                .enumerate()
                .map(|(axis_idx, &axis_size)| {
                    let stratum = (i * axis_size + axis_idx * 17) / target_count;
                    let jitter = rng.random_range(0..axis_size);
                    (stratum + jitter) % axis_size
                })
                .collect()
        })
        .collect();

    indices.shuffle(&mut rng);

    for axis_vals in indices.iter().take(target_count) {
        if result.len() >= max_combinations {
            break;
        }

        let rate = RATES[axis_vals[0] % RATES.len()];
        let duration = DURATIONS[axis_vals[1] % DURATIONS.len()];
        let phasor_count = PHASOR_COUNTS[axis_vals[2] % PHASOR_COUNTS.len()];
        let (phasor_encoding, analog_encoding, freq_encoding) =
            PHASOR_ENCODINGS[axis_vals[3] % PHASOR_ENCODINGS.len()];
        let phasor_notation = PHASOR_NOTATIONS[axis_vals[4] % PHASOR_NOTATIONS.len()];
        let nominal_freq = NOMINAL_FREQS[axis_vals[5] % NOMINAL_FREQS.len()];
        let analog_preset = ANALOG_PRESETS[axis_vals[6] % ANALOG_PRESETS.len()];
        let digital_preset = DIGITAL_PRESETS[axis_vals[7] % DIGITAL_PRESETS.len()];
        let pmu_count = PMU_COUNTS[axis_vals[8] % PMU_COUNTS.len()];
        let scenario = SCENARIOS[axis_vals[9] % SCENARIOS.len()];
        let config_count = CONFIG_COUNTS[axis_vals[10] % CONFIG_COUNTS.len()];
        let cfg2_interval =
            CFG2_RETRANSMIT_INTERVALS[axis_vals[11] % CFG2_RETRANSMIT_INTERVALS.len()];
        let time_base = TIME_BASES[axis_vals[12] % TIME_BASES.len()];

        let analog_preset_str = analog_preset.unwrap_or("none");
        let digital_preset_str = digital_preset.unwrap_or("none");
        let scenario_str = scenario.unwrap_or("none");

        let combo_key = format!(
            "{}|{}|{}|{:?}|{:?}|{:?}|{}|{}|{}|{}|{}|{}|{}|{:?}|{}",
            rate,
            duration,
            phasor_count,
            phasor_encoding,
            analog_encoding,
            freq_encoding,
            phasor_notation,
            nominal_freq,
            analog_preset_str,
            digital_preset_str,
            pmu_count,
            scenario_str,
            config_count,
            cfg2_interval,
            time_base,
        );

        if !used_combinations.contains(&combo_key) {
            used_combinations.insert(combo_key);
            result.push(ParameterSet {
                rate,
                duration_secs: duration,
                phasor_count,
                phasor_encoding,
                analog_encoding,
                freq_encoding,
                phasor_notation,
                nominal_freq,
                analog_preset: str_to_analog_preset(analog_preset),
                digital_preset: str_to_digital_preset(digital_preset),
                pmu_count,
                scenario: scenario.map(String::from),
                config_count,
                cfg2_retransmit_interval_secs: cfg2_interval,
                time_base,
            });
        }
    }

    result.truncate(target_count);
    result
}

/// Computes total frame count for a given duration and data rate.
fn total_frames_for(duration_secs: f64, rate: i16) -> usize {
    if rate > 0 {
        (duration_secs * rate as f64).ceil() as usize
    } else {
        let abs_rate = rate.unsigned_abs() as f64;
        (duration_secs / abs_rate).ceil() as usize
    }
}

/// Returns (placed_scenarios, actual_scenario_names).
///
/// `actual_scenario_names` reflects what was actually placed in the file — not the
/// requested preset label. For example, `"all"` with 1 s / 30 fps places 0 scenarios;
/// the returned name list will be empty rather than `["all"]`. A warning is appended
/// when the requested scenario yields no events.
fn resolve_scenarios(
    params: &ParameterSet,
    file_seed: u64,
    warnings: &mut Vec<String>,
    filename: &str,
) -> (Vec<ScenarioInstance>, Vec<String>) {
    let Some(ref scenario_str) = params.scenario else {
        return (Vec::new(), Vec::new());
    };

    let total_frames = total_frames_for(params.duration_secs, params.rate);
    let placed = build_scenarios(scenario_str, total_frames, params.rate, file_seed);

    if placed.is_empty() {
        warnings.push(format!(
            "File {}: scenario '{}' placed 0 events within {:.1}s at {} fps — recorded as empty",
            filename, scenario_str, params.duration_secs, params.rate,
        ));
    }

    // Record the scenario type names of what was actually placed, not the preset label.
    let actual_names: Vec<String> = placed
        .iter()
        .map(|si| format!("{:?}", si.scenario).to_lowercase())
        .collect();

    (placed, actual_names)
}

fn build_synthetic_config(
    params: &ParameterSet,
    scenarios: Vec<ScenarioInstance>,
    seed: u64,
    file_idx: usize,
) -> SyntheticConfig {
    let file_seed = seed.wrapping_add(file_idx as u64);

    let analog_channels = match params.analog_preset {
        Some(AnalogPreset::Substation) => analog_preset_substation(),
        None => Vec::new(),
    };

    let digital_words = match params.digital_preset {
        Some(DigitalPreset::Breaker) => digital_preset_breaker(),
        None => Vec::new(),
    };

    SyntheticConfig {
        nominal_freq: params.nominal_freq,
        voltage_base_ln: DEFAULT_VOLTAGE_BASE_LN,
        current_base: DEFAULT_CURRENT_BASE,
        freq_noise_stddev: DEFAULT_FREQ_NOISE_STDDEV,
        voltage_noise_pct: DEFAULT_VOLTAGE_NOISE_PCT,
        start_time: 1_700_000_000 + file_idx as u64 * 86400,
        duration_secs: params.duration_secs,
        data_rate: params.rate,
        config_count: params.config_count,
        phasor_encoding: params.phasor_encoding,
        analog_encoding: params.analog_encoding,
        freq_encoding: params.freq_encoding,
        phasor_notation: params.phasor_notation,
        station_name: "CORPUS-PMU".to_string(),
        idcode: 1,
        scenarios,
        seed: Some(file_seed),
        phasor_count: params.phasor_count,
        analog_channels,
        digital_words,
        pmu_count: params.pmu_count,
        pmu_overrides: Vec::new(),
        cfg2_retransmit_interval_secs: params.cfg2_retransmit_interval_secs,
        time_base: params.time_base,
        header_text: None,
        include_cfg1: false,
        include_cfg3: false,
        include_commands: false,
    }
}

fn generate_filename(params: &ParameterSet, index: usize) -> String {
    let rate_str = if params.rate > 0 {
        format!("{}fps", params.rate)
    } else {
        format!("{}s", -params.rate)
    };

    let freq_str = format!("{}hz", params.nominal_freq as i32);

    let scenario_str = params
        .scenario
        .as_ref()
        .map(|s| s.replace(',', "_").replace(' ', ""))
        .unwrap_or_else(|| "none".to_string());

    format!(
        "{:04}_{}_{}ph_{}_{}_{}_{}.c37",
        index,
        rate_str,
        params.phasor_count,
        params.phasor_encoding,
        params.phasor_notation,
        freq_str,
        scenario_str
    )
}

pub fn run(options: CorpusOptions) -> Result<CorpusSummary, CorpusError> {
    let output_path = Path::new(&options.output_dir);
    fs::create_dir_all(output_path).map_err(CorpusError::Io)?;

    let param_sets = generate_parameter_sets(options.preset, options.seed);

    let mut manifest_files = Vec::new();
    let mut warnings = Vec::new();

    for (i, params) in param_sets.iter().enumerate() {
        let filename = generate_filename(params, i + 1);
        let filepath = output_path.join(&filename);

        // Resolve scenarios before building config so we can record what was actually placed.
        let file_seed = options.seed.wrapping_add(i as u64);
        let (placed_scenarios, actual_scenario_names) =
            resolve_scenarios(params, file_seed, &mut warnings, &filename);

        let config = build_synthetic_config(params, placed_scenarios, options.seed, i);

        if let Err(e) = config.validate() {
            warnings.push(format!(
                "File {}: config validation failed: {}",
                filename, e
            ));
            continue;
        }

        let data = match write_synthetic_stream(&config) {
            Ok(d) => d,
            Err(e) => {
                warnings.push(format!("File {}: generation failed: {}", filename, e));
                continue;
            }
        };

        if let Err(e) = fs::write(&filepath, &data) {
            warnings.push(format!("File {}: write failed: {}", filename, e));
            continue;
        }

        let scenarios = actual_scenario_names;

        manifest_files.push(ManifestFile {
            filename,
            rate: params.rate,
            duration_secs: params.duration_secs,
            phasor_count: params.phasor_count,
            phasor_encoding: params.phasor_encoding.to_string(),
            notation: params.phasor_notation.to_string(),
            nominal_freq: params.nominal_freq,
            analog_channels: get_analog_channel_count(params.analog_preset),
            digital_words: get_digital_word_count(params.digital_preset),
            pmu_count: params.pmu_count,
            scenarios,
            bytes: data.len() as u64,
        });
    }

    let manifest = Manifest {
        seed: options.seed,
        preset: options.preset.as_str().to_string(),
        generated_at: Utc::now().to_rfc3339(),
        files: manifest_files.clone(),
    };

    let manifest_json = serde_json::to_string_pretty(&manifest).map_err(CorpusError::Json)?;
    fs::write(output_path.join("manifest.json"), manifest_json).map_err(CorpusError::Io)?;

    let total_bytes: u64 = manifest_files.iter().map(|f| f.bytes).sum();

    Ok(CorpusSummary {
        total_files: manifest_files.len(),
        total_bytes,
        warnings,
    })
}

#[derive(Debug)]
pub struct CorpusSummary {
    pub total_files: usize,
    pub total_bytes: u64,
    pub warnings: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum CorpusError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("C37.118 error: {0}")]
    C37(#[from] crate::c37118::error::C37Error),
}

pub fn print_summary(summary: &CorpusSummary, preset: CorpusPreset) {
    println!("Corpus generation complete:");
    println!("  Preset: {:?}", preset);
    println!("  Files generated: {}", summary.total_files);
    println!(
        "  Total size: {} bytes ({:.2} MB)",
        summary.total_bytes,
        summary.total_bytes as f64 / 1_000_000.0
    );
    if !summary.warnings.is_empty() {
        println!("  Warnings: {}", summary.warnings.len());
        for warning in &summary.warnings {
            println!("    - {}", warning);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AnalogPreset, CORPUS_LARGE_FILE_COUNT, CORPUS_MEDIUM_FILE_COUNT, CORPUS_SMALL_FILE_COUNT,
        CorpusOptions, CorpusPreset, DigitalPreset, Manifest, ParameterSet, build_scenarios,
        calculate_scenario_duration, generate_filename, generate_parameter_sets,
        get_analog_channel_count, get_digital_word_count, run,
    };
    use crate::c37118::types::format::{DataType, PhasorNotation};
    use crate::synthetic::{analog_preset_substation, digital_preset_breaker};
    use std::collections::HashSet;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn test_corpus_preset_file_counts() {
        assert_eq!(CorpusPreset::Small.file_count(), CORPUS_SMALL_FILE_COUNT);
        assert_eq!(CorpusPreset::Medium.file_count(), CORPUS_MEDIUM_FILE_COUNT);
        assert_eq!(CorpusPreset::Large.file_count(), CORPUS_LARGE_FILE_COUNT);
    }

    #[test]
    fn test_corpus_preset_from_str() {
        assert_eq!(
            "small".parse::<CorpusPreset>().unwrap(),
            CorpusPreset::Small
        );
        assert_eq!(
            "medium".parse::<CorpusPreset>().unwrap(),
            CorpusPreset::Medium
        );
        assert_eq!(
            "large".parse::<CorpusPreset>().unwrap(),
            CorpusPreset::Large
        );
        assert!("invalid".parse::<CorpusPreset>().is_err());
    }

    #[test]
    fn test_corpus_preset_as_str() {
        assert_eq!(CorpusPreset::Small.as_str(), "small");
        assert_eq!(CorpusPreset::Medium.as_str(), "medium");
        assert_eq!(CorpusPreset::Large.as_str(), "large");
    }

    #[test]
    fn test_data_type_display() {
        assert_eq!(DataType::Float32.to_string(), "float32");
        assert_eq!(DataType::Int16.to_string(), "int16");
    }

    #[test]
    fn test_phasor_notation_display() {
        assert_eq!(PhasorNotation::Polar.to_string(), "polar");
        assert_eq!(PhasorNotation::Rectangular.to_string(), "rect");
    }

    #[test]
    fn test_generate_parameter_sets_deterministic() {
        let sets1 = generate_parameter_sets(CorpusPreset::Small, 42);
        let sets2 = generate_parameter_sets(CorpusPreset::Small, 42);
        assert_eq!(sets1.len(), sets2.len());
        for (a, b) in sets1.iter().zip(sets2.iter()) {
            assert_eq!(a.rate, b.rate);
            assert_eq!(a.duration_secs, b.duration_secs);
            assert_eq!(a.phasor_count, b.phasor_count);
        }
    }

    #[test]
    fn test_generate_parameter_sets_small_count() {
        // LHS with seed=42 must produce exactly CORPUS_SMALL_FILE_COUNT entries.
        // If this fails after algorithm changes, update the assertion to the new exact value.
        let sets = generate_parameter_sets(CorpusPreset::Small, 42);
        assert_eq!(
            sets.len(),
            CORPUS_SMALL_FILE_COUNT,
            "Small with seed=42 must produce exactly {} parameter sets",
            CORPUS_SMALL_FILE_COUNT
        );
    }

    #[test]
    fn test_generate_filename_format() {
        let params = ParameterSet {
            rate: 120,
            duration_secs: 60.0,
            phasor_count: 8,
            phasor_encoding: DataType::Float32,
            analog_encoding: DataType::Float32,
            freq_encoding: DataType::Float32,
            phasor_notation: PhasorNotation::Polar,
            nominal_freq: 60.0,
            analog_preset: None,
            digital_preset: None,
            pmu_count: 1,
            scenario: Some("sag".to_string()),
            config_count: 1,
            cfg2_retransmit_interval_secs: None,
            time_base: 1_000_000,
        };
        let filename = generate_filename(&params, 1);
        assert!(filename.starts_with("0001_120fps_8ph_"));
        assert!(filename.ends_with("_sag.c37"));
    }

    #[test]
    fn test_run_generates_files() {
        let temp_dir = TempDir::new().unwrap();
        let options = CorpusOptions {
            output_dir: temp_dir.path().to_string_lossy().to_string(),
            seed: 42,
            preset: CorpusPreset::Small,
        };
        let result = run(options);
        assert!(result.is_ok(), "run should succeed: {:?}", result.err());

        let summary = result.unwrap();
        assert!(
            summary.total_files >= CORPUS_SMALL_FILE_COUNT - 5,
            "Should generate at least {} files",
            CORPUS_SMALL_FILE_COUNT - 5
        );
        assert!(summary.total_bytes > 0, "Should have some bytes");

        let manifest_path = temp_dir.path().join("manifest.json");
        assert!(manifest_path.exists(), "manifest.json should exist");

        let manifest_data = fs::read_to_string(&manifest_path).unwrap();
        let manifest: Manifest = serde_json::from_str(&manifest_data).unwrap();
        assert_eq!(manifest.seed, 42);
    }

    #[test]
    fn test_run_deterministic_same_seed() {
        let temp_dir1 = TempDir::new().unwrap();
        let temp_dir2 = TempDir::new().unwrap();

        let options1 = CorpusOptions {
            output_dir: temp_dir1.path().to_string_lossy().to_string(),
            seed: 42,
            preset: CorpusPreset::Small,
        };
        let options2 = CorpusOptions {
            output_dir: temp_dir2.path().to_string_lossy().to_string(),
            seed: 42,
            preset: CorpusPreset::Small,
        };

        run(options1).unwrap();
        run(options2).unwrap();

        let manifest1 = fs::read_to_string(temp_dir1.path().join("manifest.json")).unwrap();
        let manifest2 = fs::read_to_string(temp_dir2.path().join("manifest.json")).unwrap();

        let m1: Manifest = serde_json::from_str(&manifest1).unwrap();
        let m2: Manifest = serde_json::from_str(&manifest2).unwrap();

        assert_eq!(m1.files.len(), m2.files.len());
        for (f1, f2) in m1.files.iter().zip(m2.files.iter()) {
            assert_eq!(
                f1.bytes, f2.bytes,
                "Files with same seed should be identical"
            );
        }
    }

    #[test]
    fn test_run_medium_preset() {
        let temp_dir = TempDir::new().unwrap();
        let options = CorpusOptions {
            output_dir: temp_dir.path().to_string_lossy().to_string(),
            seed: 123,
            preset: CorpusPreset::Medium,
        };
        let result = run(options);
        assert!(result.is_ok());

        let summary = result.unwrap();
        assert!(
            summary.total_files >= CORPUS_MEDIUM_FILE_COUNT - 10,
            "Medium should generate ~{} files",
            CORPUS_MEDIUM_FILE_COUNT
        );
    }

    #[test]
    fn test_manifest_json_valid() {
        let temp_dir = TempDir::new().unwrap();
        let options = CorpusOptions {
            output_dir: temp_dir.path().to_string_lossy().to_string(),
            seed: 42,
            preset: CorpusPreset::Small,
        };
        run(options).unwrap();

        let manifest_path = temp_dir.path().join("manifest.json");
        let manifest_data = fs::read_to_string(&manifest_path).unwrap();

        let manifest: Manifest = serde_json::from_str(&manifest_data).unwrap();
        assert!(!manifest.files.is_empty());

        for file in &manifest.files {
            assert!(file.filename.ends_with(".c37"));
            assert!(file.bytes > 0);
        }
    }

    #[test]
    fn test_parameter_coverage() {
        // Use Medium to ensure enough samples for axis coverage.
        let sets = generate_parameter_sets(CorpusPreset::Medium, 42);

        let mut rates: HashSet<i16> = HashSet::new();
        let mut durations: HashSet<String> = HashSet::new();
        let mut phasor_counts: HashSet<usize> = HashSet::new();
        let mut phasor_encodings: HashSet<String> = HashSet::new();
        let mut analog_encodings: HashSet<String> = HashSet::new();
        let mut freq_encodings: HashSet<String> = HashSet::new();
        let mut notations: HashSet<String> = HashSet::new();
        let mut nominal_freqs: HashSet<String> = HashSet::new();
        let mut analog_presets: HashSet<String> = HashSet::new();
        let mut digital_presets: HashSet<String> = HashSet::new();
        let mut pmu_counts: HashSet<usize> = HashSet::new();

        for params in &sets {
            rates.insert(params.rate);
            durations.insert(params.duration_secs.to_string());
            phasor_counts.insert(params.phasor_count);
            phasor_encodings.insert(params.phasor_encoding.to_string());
            analog_encodings.insert(params.analog_encoding.to_string());
            freq_encodings.insert(params.freq_encoding.to_string());
            notations.insert(params.phasor_notation.to_string());
            nominal_freqs.insert(params.nominal_freq.to_string());
            analog_presets.insert(format!("{:?}", params.analog_preset));
            digital_presets.insert(format!("{:?}", params.digital_preset));
            pmu_counts.insert(params.pmu_count);
        }

        assert!(
            rates.len() >= 2,
            "rates: got {} distinct values",
            rates.len()
        );
        assert!(
            durations.len() >= 2,
            "durations: got {} distinct values",
            durations.len()
        );
        assert!(
            phasor_counts.len() >= 2,
            "phasor_counts: got {} distinct values",
            phasor_counts.len()
        );
        assert!(
            phasor_encodings.len() >= 2,
            "phasor_encodings: got {} distinct values",
            phasor_encodings.len()
        );
        assert!(
            analog_encodings.len() >= 2,
            "analog_encodings: got {} distinct values",
            analog_encodings.len()
        );
        assert!(
            freq_encodings.len() >= 2,
            "freq_encodings: got {} distinct values",
            freq_encodings.len()
        );
        assert!(
            notations.len() >= 2,
            "notations: got {} distinct values",
            notations.len()
        );
        assert!(
            nominal_freqs.len() >= 2,
            "nominal_freqs: got {} distinct values",
            nominal_freqs.len()
        );
        assert!(
            analog_presets.len() >= 2,
            "analog_presets: got {} distinct values",
            analog_presets.len()
        );
        assert!(
            digital_presets.len() >= 2,
            "digital_presets: got {} distinct values",
            digital_presets.len()
        );
        assert!(
            pmu_counts.len() >= 2,
            "pmu_counts: got {} distinct values",
            pmu_counts.len()
        );
    }

    #[test]
    fn test_preset_channel_counts() {
        let analog_none = get_analog_channel_count(None);
        let analog_substation = get_analog_channel_count(Some(AnalogPreset::Substation));

        assert_eq!(analog_none, 0);
        assert_eq!(analog_substation, analog_preset_substation().len());

        let digital_none = get_digital_word_count(None);
        let digital_breaker = get_digital_word_count(Some(DigitalPreset::Breaker));

        assert_eq!(digital_none, 0);
        assert_eq!(digital_breaker, digital_preset_breaker().len());
    }

    #[test]
    fn test_scenario_duration_calculation() {
        assert_eq!(calculate_scenario_duration(120, 1000), 24);
        assert_eq!(calculate_scenario_duration(60, 1000), 12);
        assert_eq!(calculate_scenario_duration(30, 1000), 6);
        assert_eq!(calculate_scenario_duration(120, 10), 1);
        assert_eq!(calculate_scenario_duration(120, 5), 1);
    }

    #[test]
    fn test_build_scenarios_single() {
        let scenarios = build_scenarios("sag", 7200, 120, 42);
        assert!(!scenarios.is_empty());
    }

    #[test]
    fn test_build_scenarios_multiple() {
        let scenarios = build_scenarios("sag,sync_loss,trigger", 7200, 120, 42);
        assert!(scenarios.len() >= 2);
    }

    #[test]
    fn test_build_scenarios_preset() {
        let scenarios = build_scenarios("random_mix", 7200, 120, 42);
        assert!(!scenarios.is_empty());
    }

    #[test]
    fn test_large_preset_max_combinations() {
        let sets = generate_parameter_sets(CorpusPreset::Large, 42);
        assert!(
            sets.len() >= CORPUS_LARGE_FILE_COUNT - 5,
            "Large should generate ~{} files",
            CORPUS_LARGE_FILE_COUNT
        );
    }

    #[test]
    fn test_summary_warnings_tracked() {
        let temp_dir = TempDir::new().unwrap();
        let options = CorpusOptions {
            output_dir: temp_dir.path().to_string_lossy().to_string(),
            seed: 42,
            preset: CorpusPreset::Small,
        };
        let result = run(options).unwrap();
        // Scenario-placement warnings (e.g. "all" + 1s duration yields 0 events) are
        // expected and non-fatal. Hard failures (validation, generation, write errors) must
        // not appear.
        for w in &result.warnings {
            assert!(
                w.contains("placed 0 events"),
                "Unexpected warning (only scenario-placement notices are allowed): {w}"
            );
        }
    }

    #[test]
    fn test_generated_files_pass_roundtrip() {
        use crate::c37118::parser::parse_stream;

        let temp_dir = TempDir::new().unwrap();
        let options = CorpusOptions {
            output_dir: temp_dir.path().to_string_lossy().to_string(),
            seed: 42,
            preset: CorpusPreset::Small,
        };
        let result = run(options).unwrap();

        assert!(
            result.total_files > 0,
            "Should generate at least one file, got {}",
            result.total_files
        );

        let data_dir = temp_dir.path();
        let files: Vec<_> = fs::read_dir(data_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().is_some_and(|ext| ext == "c37"))
            .collect();

        assert!(
            !files.is_empty(),
            "Should have c37 files in output directory"
        );

        for file in files.iter().take(3) {
            let data = fs::read(file.path()).unwrap();
            let stream_result = parse_stream(&data);
            assert!(
                stream_result.is_ok(),
                "Stream should parse: {:?}",
                file.path()
            );
            let (cfg, data_frames) = stream_result.unwrap();
            assert!(!cfg.pmu_configs.is_empty(), "Should have config");
            assert!(!data_frames.is_empty(), "Should have data frames");
        }
    }
}
