use crate::c37118::error::C37Error;
use crate::c37118::parser::parse_stream;
use crate::c37118::types::phasor::PhasorData;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VerifyMode {
    #[default]
    BitExact,
    Lossy,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VerifyConfig {
    pub mode: VerifyMode,
    pub magnitude_tolerance: f32,
    pub angle_tolerance_rad: f32,
    pub freq_tolerance_hz: f32,
    pub analog_tolerance: f32,
}

impl Default for VerifyConfig {
    fn default() -> Self {
        Self {
            mode: VerifyMode::BitExact,
            magnitude_tolerance: 0.01,
            angle_tolerance_rad: 0.001,
            freq_tolerance_hz: 0.001,
            analog_tolerance: 0.01,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhasorError {
    pub channel: usize,
    pub magnitude_diff: f32,
    pub angle_diff_rad: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameComparison {
    pub frame_index: usize,
    pub timestamp_match: bool,
    pub byte_exact: bool,
    pub phasor_errors: Vec<PhasorError>,
    pub analog_errors: Vec<AnalogError>,
    pub digital_errors: Vec<DigitalError>,
    pub freq_error: f32,
    pub dfreq_error: f32,
    pub passed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalogError {
    pub channel: usize,
    pub value_diff: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DigitalError {
    pub word_index: usize,
    pub expected: u16,
    pub actual: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyReport {
    pub total_frames: usize,
    pub passed: usize,
    pub failed: usize,
    pub compression_ratio: Option<f64>,
    pub cfg_match: bool,
    pub frame_comparisons: Vec<FrameComparison>,
}

#[derive(Debug, thiserror::Error)]
pub enum VerifyError {
    #[error("Parse error: {0}")]
    Parse(#[from] C37Error),
    #[error("Frame count mismatch: original={original}, decompressed={decompressed}")]
    FrameCountMismatch {
        original: usize,
        decompressed: usize,
    },
    #[error("Missing CFG-2 in stream")]
    MissingConfig,
    #[error("CFG-2 mismatch: configuration frames differ")]
    ConfigMismatch,
}

fn normalize_angle_diff(angle_diff: f32) -> f32 {
    let mut diff = angle_diff.abs();
    if diff > std::f32::consts::PI {
        diff = 2.0 * std::f32::consts::PI - diff;
    }
    diff
}

fn compare_phasors(
    orig: &PhasorData,
    decomp: &PhasorData,
    mag_tol: f32,
    ang_tol_rad: f32,
) -> Option<PhasorError> {
    match (orig, decomp) {
        (PhasorData::Polar(orig_p), PhasorData::Polar(decomp_p)) => {
            let mag_diff = (orig_p.magnitude - decomp_p.magnitude).abs();
            let angle_diff = normalize_angle_diff(orig_p.angle_rad - decomp_p.angle_rad);

            if mag_diff > mag_tol || angle_diff > ang_tol_rad {
                Some(PhasorError {
                    channel: 0,
                    magnitude_diff: mag_diff,
                    angle_diff_rad: angle_diff,
                })
            } else {
                None
            }
        }
        (PhasorData::Rectangular(orig_r), PhasorData::Rectangular(decomp_r)) => {
            let mag_orig = (orig_r.real.powi(2) + orig_r.imaginary.powi(2)).sqrt();
            let mag_decomp = (decomp_r.real.powi(2) + decomp_r.imaginary.powi(2)).sqrt();
            let mag_diff = (mag_orig - mag_decomp).abs();

            let angle_orig = orig_r.imaginary.atan2(orig_r.real);
            let angle_decomp = decomp_r.imaginary.atan2(decomp_r.real);
            let angle_diff = normalize_angle_diff(angle_orig - angle_decomp);

            if mag_diff > mag_tol || angle_diff > ang_tol_rad {
                Some(PhasorError {
                    channel: 0,
                    magnitude_diff: mag_diff,
                    angle_diff_rad: angle_diff,
                })
            } else {
                None
            }
        }
        _ => Some(PhasorError {
            channel: 0,
            magnitude_diff: f32::MAX,
            angle_diff_rad: f32::MAX,
        }),
    }
}

fn compare_frames_byte_exact(orig_frame: &[u8], decomp_frame: &[u8]) -> bool {
    orig_frame == decomp_frame
}

fn split_frames(data: &[u8]) -> Result<Vec<Vec<u8>>, C37Error> {
    use crate::c37118::parser::common::split_frame;

    let mut frames = Vec::new();
    let mut remaining = data;

    while !remaining.is_empty() {
        match split_frame(remaining) {
            Ok((frame, rest)) => {
                frames.push(frame.to_vec());
                remaining = rest;
            }
            Err(_) => {
                break;
            }
        }
    }

    Ok(frames)
}

pub fn verify_streams(
    original: &[u8],
    decompressed: &[u8],
    config: &VerifyConfig,
) -> Result<VerifyReport, VerifyError> {
    let (_orig_cfg, orig_frames) = parse_stream(original)?;
    let (_decomp_cfg, decomp_frames) = parse_stream(decompressed)?;

    if orig_frames.len() != decomp_frames.len() {
        return Err(VerifyError::FrameCountMismatch {
            original: orig_frames.len(),
            decompressed: decomp_frames.len(),
        });
    }

    let orig_frames_bytes = split_frames(original)?;
    let decomp_frames_bytes = split_frames(decompressed)?;

    let cfg_match = if orig_frames_bytes.is_empty() || decomp_frames_bytes.is_empty() {
        false
    } else {
        compare_frames_byte_exact(&orig_frames_bytes[0], &decomp_frames_bytes[0])
    };

    if !cfg_match {
        return Err(VerifyError::ConfigMismatch);
    }

    let mut frame_comparisons = Vec::new();
    let mut passed_count = 0;

    for i in 0..orig_frames.len() {
        let orig_df = &orig_frames[i];
        let decomp_df = &decomp_frames[i];

        let timestamp_match = orig_df.soc == decomp_df.soc && orig_df.fracsec == decomp_df.fracsec;

        let byte_exact = if i + 1 < orig_frames_bytes.len() && i + 1 < decomp_frames_bytes.len() {
            compare_frames_byte_exact(&orig_frames_bytes[i + 1], &decomp_frames_bytes[i + 1])
        } else {
            false
        };

        let mut phasor_errors = Vec::new();
        let mut analog_errors = Vec::new();
        let mut digital_errors = Vec::new();
        let mut freq_error = 0.0;
        let mut dfreq_error = 0.0;

        let orig_pmu = orig_df.pmu_data.first();
        let decomp_pmu = decomp_df.pmu_data.first();

        if let (Some(orig_p), Some(decomp_p)) = (orig_pmu, decomp_pmu) {
            freq_error = (orig_p.freq_deviation - decomp_p.freq_deviation).abs();
            dfreq_error = (orig_p.dfreq - decomp_p.dfreq).abs();

            for (j, (orig_ph, decomp_ph)) in orig_p
                .phasors
                .iter()
                .zip(decomp_p.phasors.iter())
                .enumerate()
            {
                if let Some(err) = compare_phasors(
                    orig_ph,
                    decomp_ph,
                    config.magnitude_tolerance,
                    config.angle_tolerance_rad,
                ) {
                    phasor_errors.push(PhasorError { channel: j, ..err });
                }
            }

            for (j, (orig_analog, decomp_analog)) in orig_p
                .analogs
                .iter()
                .zip(decomp_p.analogs.iter())
                .enumerate()
            {
                let analog_diff = (orig_analog - decomp_analog).abs();
                let orig_abs = orig_analog.abs();
                let tol = config.analog_tolerance * orig_abs.max(1.0);
                if analog_diff > tol {
                    analog_errors.push(AnalogError {
                        channel: j,
                        value_diff: analog_diff,
                    });
                }
            }

            for (j, (orig_digital, decomp_digital)) in orig_p
                .digitals
                .iter()
                .zip(decomp_p.digitals.iter())
                .enumerate()
            {
                if orig_digital != decomp_digital {
                    digital_errors.push(DigitalError {
                        word_index: j,
                        expected: *orig_digital,
                        actual: *decomp_digital,
                    });
                }
            }
        }

        let passed = match config.mode {
            VerifyMode::BitExact => byte_exact && timestamp_match,
            VerifyMode::Lossy => {
                timestamp_match
                    && freq_error <= config.freq_tolerance_hz
                    && dfreq_error <= config.freq_tolerance_hz
                    && phasor_errors.is_empty()
                    && analog_errors.is_empty()
                    && digital_errors.is_empty()
            }
        };

        if passed {
            passed_count += 1;
        }

        frame_comparisons.push(FrameComparison {
            frame_index: i,
            timestamp_match,
            byte_exact,
            phasor_errors,
            analog_errors,
            digital_errors,
            freq_error,
            dfreq_error,
            passed,
        });
    }

    Ok(VerifyReport {
        total_frames: orig_frames.len(),
        passed: passed_count,
        failed: orig_frames.len() - passed_count,
        compression_ratio: None,
        cfg_match,
        frame_comparisons,
    })
}

pub fn verify_with_compressed(
    original: &[u8],
    decompressed: &[u8],
    compressed: Option<&[u8]>,
    config: &VerifyConfig,
) -> Result<VerifyReport, VerifyError> {
    let mut report = verify_streams(original, decompressed, config)?;

    if let Some(compressed_data) = compressed
        && !compressed_data.is_empty()
        && !original.is_empty()
    {
        report.compression_ratio = Some(original.len() as f64 / compressed_data.len() as f64);
    }

    Ok(report)
}

pub fn print_report(report: &VerifyReport) {
    println!("=== Compression Verification Report ===\n");
    println!("Total frames: {}", report.total_frames);
    println!("Passed: {}", report.passed);
    println!("Failed: {}", report.failed);
    println!(
        "CFG-2 match: {}",
        if report.cfg_match { "YES" } else { "NO" }
    );

    if let Some(ratio) = report.compression_ratio {
        println!("Compression ratio: {:.2}:1", ratio);
    }

    if report.total_frames > 0 {
        let pass_rate = (report.passed as f64 / report.total_frames as f64) * 100.0;
        println!("Pass rate: {:.1}%", pass_rate);
    }

    println!("\n=== Frame Details ===");
    println!(
        "{:>6} {:>10} {:>12} {:>8} {:>6}",
        "Frame", "Timestamp", "Byte Exact", "Freq Err", "Status"
    );
    println!("{}", "-".repeat(60));

    for fc in &report.frame_comparisons {
        let ts_status = if fc.timestamp_match { "OK" } else { "MISMATCH" };
        let byte_status = if fc.byte_exact { "YES" } else { "NO" };
        let status = if fc.passed { "PASS" } else { "FAIL" };

        println!(
            "{:>6} {:>10} {:>12} {:>8.4} {:>6}",
            fc.frame_index + 1,
            ts_status,
            byte_status,
            fc.freq_error,
            status
        );

        if !fc.phasor_errors.is_empty() {
            for pe in &fc.phasor_errors {
                println!(
                    "    Phasor {}: mag_err={:.6}, ang_err={:.6}",
                    pe.channel, pe.magnitude_diff, pe.angle_diff_rad
                );
            }
        }
    }

    if report.failed > 0 {
        println!("\n*** VERIFICATION FAILED ***");
    } else {
        println!("\n*** VERIFICATION PASSED ***");
    }
}

pub fn print_report_json(report: &VerifyReport) {
    let json =
        serde_json::to_string_pretty(report).expect("VerifyReport serialization should not fail");
    println!("{}", json);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::c37118::config_frame::{ConfigFrame2, PmuConfigBuilder, write_config_frame};
    use crate::c37118::data_frame::{DataFrame, PmuData, write_data_frame};
    use crate::c37118::types::config::{NominalFreq, PhUnit};
    use crate::c37118::types::format::{DataType, FormatFlags, PhasorNotation};
    use crate::c37118::types::phasor::{PhasorData, PhasorPolar};
    use crate::c37118::types::protocol::FrameType;
    use crate::c37118::types::status::StatWord;
    use crate::c37118::types::time::FracSec;

    fn make_test_cfg() -> ConfigFrame2 {
        let pmu = PmuConfigBuilder::new()
            .stn("TESTPMU")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Float32,
                DataType::Float32,
                DataType::Float32,
            ))
            .phasors(
                vec!["VA".to_string(), "VB".to_string(), "VC".to_string()],
                vec![
                    PhUnit::new(false, 0),
                    PhUnit::new(false, 0),
                    PhUnit::new(false, 0),
                ],
            )
            .digital_count(0)
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();
        ConfigFrame2::new(1000000, vec![pmu], 120)
    }

    fn make_test_stream(count: usize) -> Vec<u8> {
        let cfg = make_test_cfg();
        let cfg_bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let phasors = vec![
            PhasorData::Polar(PhasorPolar::new(120.0, 0.0)),
            PhasorData::Polar(PhasorPolar::new(120.0, -2.0944)),
            PhasorData::Polar(PhasorPolar::new(120.0, 2.0944)),
        ];
        let pmu_data = PmuData::new(
            StatWord::new().with_data_error(crate::c37118::types::status::DataError::Good),
            phasors,
            60.0,
            0.1,
            vec![],
            vec![],
        );
        let df = DataFrame::new(vec![pmu_data]);

        let mut stream = Vec::new();
        stream.extend_from_slice(&cfg_bin);

        for i in 0..count {
            let df_bin = write_data_frame(
                &df,
                &cfg,
                1,
                i as u32,
                FracSec::new(
                    crate::c37118::types::time::TimeQuality::new(0),
                    i as u32 * 10000,
                ),
            )
            .unwrap();
            stream.extend_from_slice(&df_bin);
        }

        stream
    }

    #[test]
    fn test_identical_streams_pass_bit_exact() {
        let stream = make_test_stream(5);
        let report = verify_streams(&stream, &stream, &VerifyConfig::default()).unwrap();

        assert_eq!(report.total_frames, 5);
        assert_eq!(report.passed, 5);
        assert_eq!(report.failed, 0);
        assert!(report.cfg_match);
    }

    #[test]
    fn test_identical_streams_compression_ratio_1() {
        let stream = make_test_stream(5);
        let config = VerifyConfig::default();

        let report = verify_with_compressed(&stream, &stream, Some(&stream), &config).unwrap();

        assert_eq!(report.compression_ratio, Some(1.0));
    }

    #[test]
    fn test_frame_count_mismatch_error() {
        let orig = make_test_stream(5);
        let decomp = make_test_stream(3);

        let result = verify_streams(&orig, &decomp, &VerifyConfig::default());

        assert!(matches!(
            result,
            Err(VerifyError::FrameCountMismatch { .. })
        ));
    }

    #[test]
    fn test_cfg_mismatch_error() {
        let pmu1 = PmuConfigBuilder::new()
            .stn("TESTPMU")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Float32,
                DataType::Float32,
                DataType::Float32,
            ))
            .phasors(
                vec!["VA".to_string(), "VB".to_string(), "VC".to_string()],
                vec![
                    PhUnit::new(false, 0),
                    PhUnit::new(false, 0),
                    PhUnit::new(false, 0),
                ],
            )
            .digital_count(0)
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();
        let cfg1 = ConfigFrame2::new(1000000, vec![pmu1], 120);
        let cfg_bin1 = write_config_frame(
            &cfg1,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let pmu2 = PmuConfigBuilder::new()
            .stn("DIFFERENT")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Float32,
                DataType::Float32,
                DataType::Float32,
            ))
            .phasors(
                vec!["VA".to_string(), "VB".to_string(), "VC".to_string()],
                vec![
                    PhUnit::new(false, 0),
                    PhUnit::new(false, 0),
                    PhUnit::new(false, 0),
                ],
            )
            .digital_count(0)
            .nominal_freq(NominalFreq::Hz50)
            .config_count(1)
            .build()
            .unwrap();
        let cfg2 = ConfigFrame2::new(1000000, vec![pmu2], 120);
        let cfg_bin2 = write_config_frame(
            &cfg2,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let phasors = vec![
            PhasorData::Polar(PhasorPolar::new(120.0, 0.0)),
            PhasorData::Polar(PhasorPolar::new(120.0, -2.0944)),
            PhasorData::Polar(PhasorPolar::new(120.0, 2.0944)),
        ];
        let pmu_data = PmuData::new(
            StatWord::new().with_data_error(crate::c37118::types::status::DataError::Good),
            phasors,
            60.0,
            0.1,
            vec![],
            vec![],
        );
        let df = DataFrame::new(vec![pmu_data]);

        let df_bin = write_data_frame(
            &df,
            &cfg1,
            1,
            1,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let mut orig_stream = Vec::new();
        orig_stream.extend_from_slice(&cfg_bin1);
        orig_stream.extend_from_slice(&df_bin);

        let mut decomp_stream = Vec::new();
        decomp_stream.extend_from_slice(&cfg_bin2);
        decomp_stream.extend_from_slice(&df_bin);

        let result = verify_streams(&orig_stream, &decomp_stream, &VerifyConfig::default());

        assert!(matches!(result, Err(VerifyError::ConfigMismatch)));
    }

    #[test]
    fn test_lossy_mode_within_tolerance() {
        let cfg = make_test_cfg();
        let cfg_bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let phasors = vec![
            PhasorData::Polar(PhasorPolar::new(120.0, 0.0)),
            PhasorData::Polar(PhasorPolar::new(120.0, -2.0944)),
            PhasorData::Polar(PhasorPolar::new(120.0, 2.0944)),
        ];
        let pmu_data = PmuData::new(
            StatWord::new().with_data_error(crate::c37118::types::status::DataError::Good),
            phasors,
            60.0,
            0.1,
            vec![],
            vec![],
        );
        let df = DataFrame::new(vec![pmu_data]);

        let orig_frame = write_data_frame(
            &df,
            &cfg,
            1,
            1,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let slightly_different_phasors = vec![
            PhasorData::Polar(PhasorPolar::new(120.005, 0.0)),
            PhasorData::Polar(PhasorPolar::new(120.0, -2.0944)),
            PhasorData::Polar(PhasorPolar::new(120.0, 2.0944)),
        ];
        let slightly_different_pmu_data = PmuData::new(
            StatWord::new().with_data_error(crate::c37118::types::status::DataError::Good),
            slightly_different_phasors,
            60.0005,
            0.1001,
            vec![],
            vec![],
        );
        let slightly_different_df = DataFrame::new(vec![slightly_different_pmu_data]);
        let decomp_frame = write_data_frame(
            &slightly_different_df,
            &cfg,
            1,
            1,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let mut orig_stream = Vec::new();
        orig_stream.extend_from_slice(&cfg_bin);
        orig_stream.extend_from_slice(&orig_frame);

        let mut decomp_stream = Vec::new();
        decomp_stream.extend_from_slice(&cfg_bin);
        decomp_stream.extend_from_slice(&decomp_frame);

        let config = VerifyConfig {
            mode: VerifyMode::Lossy,
            magnitude_tolerance: 0.1,
            angle_tolerance_rad: 0.01,
            freq_tolerance_hz: 0.01,
            analog_tolerance: 0.01,
        };

        let report = verify_streams(&orig_stream, &decomp_stream, &config).unwrap();

        assert_eq!(report.total_frames, 1);
        assert_eq!(report.passed, 1);
    }

    #[test]
    fn test_bit_exact_mode_detects_difference() {
        let cfg = make_test_cfg();
        let cfg_bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let phasors = vec![
            PhasorData::Polar(PhasorPolar::new(120.0, 0.0)),
            PhasorData::Polar(PhasorPolar::new(120.0, -2.0944)),
            PhasorData::Polar(PhasorPolar::new(120.0, 2.0944)),
        ];
        let pmu_data = PmuData::new(
            StatWord::new().with_data_error(crate::c37118::types::status::DataError::Good),
            phasors,
            60.0,
            0.1,
            vec![],
            vec![],
        );
        let df = DataFrame::new(vec![pmu_data.clone()]);
        let orig_frame = write_data_frame(
            &df,
            &cfg,
            1,
            1,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let different_phasors = vec![
            PhasorData::Polar(PhasorPolar::new(120.0, 0.1)),
            PhasorData::Polar(PhasorPolar::new(120.0, -2.0944)),
            PhasorData::Polar(PhasorPolar::new(120.0, 2.0944)),
        ];
        let different_pmu_data = PmuData::new(
            StatWord::new().with_data_error(crate::c37118::types::status::DataError::Good),
            different_phasors,
            60.0,
            0.1,
            vec![],
            vec![],
        );
        let different_df = DataFrame::new(vec![different_pmu_data]);
        let modified_frame = write_data_frame(
            &different_df,
            &cfg,
            1,
            1,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let mut orig_stream = Vec::new();
        orig_stream.extend_from_slice(&cfg_bin);
        orig_stream.extend_from_slice(&orig_frame);

        let mut modified_stream = Vec::new();
        modified_stream.extend_from_slice(&cfg_bin);
        modified_stream.extend_from_slice(&modified_frame);

        let report =
            verify_streams(&orig_stream, &modified_stream, &VerifyConfig::default()).unwrap();

        assert_eq!(report.total_frames, 1);
        assert!(report.failed > 0);
    }

    #[test]
    fn test_bit_exact_mode_catches_data_difference() {
        let cfg = make_test_cfg();
        let cfg_bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let phasors = vec![
            PhasorData::Polar(PhasorPolar::new(120.0, 0.0)),
            PhasorData::Polar(PhasorPolar::new(120.0, -2.0944)),
            PhasorData::Polar(PhasorPolar::new(120.0, 2.0944)),
        ];
        let pmu_data = PmuData::new(
            StatWord::new().with_data_error(crate::c37118::types::status::DataError::Good),
            phasors.clone(),
            60.0,
            0.1,
            vec![],
            vec![],
        );
        let df = DataFrame::new(vec![pmu_data]);
        let orig_frame = write_data_frame(
            &df,
            &cfg,
            1,
            1,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let slightly_different_phasors = vec![
            PhasorData::Polar(PhasorPolar::new(120.0, 0.00001)),
            PhasorData::Polar(PhasorPolar::new(120.0, -2.0944)),
            PhasorData::Polar(PhasorPolar::new(120.0, 2.0944)),
        ];
        let pmu_data_modified = PmuData::new(
            StatWord::new().with_data_error(crate::c37118::types::status::DataError::Good),
            slightly_different_phasors,
            60.0,
            0.1,
            vec![],
            vec![],
        );
        let df_modified = DataFrame::new(vec![pmu_data_modified]);

        let mut orig_stream = Vec::new();
        orig_stream.extend_from_slice(&cfg_bin);
        orig_stream.extend_from_slice(&orig_frame);

        let mut modified_stream = Vec::new();
        modified_stream.extend_from_slice(&cfg_bin);

        let modified_frame = write_data_frame(
            &df_modified,
            &cfg,
            1,
            1,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();
        modified_stream.extend_from_slice(&modified_frame);

        let report =
            verify_streams(&orig_stream, &modified_stream, &VerifyConfig::default()).unwrap();

        assert_eq!(report.total_frames, 1);
        assert_eq!(
            report.passed, 0,
            "Any difference should cause failure in bit-exact mode"
        );
        assert!(
            !report.frame_comparisons[0].byte_exact,
            "Byte-exact should detect the difference"
        );
    }

    #[test]
    fn test_timestamp_mismatch_flagged() {
        let cfg = make_test_cfg();
        let cfg_bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let phasors = vec![
            PhasorData::Polar(PhasorPolar::new(120.0, 0.0)),
            PhasorData::Polar(PhasorPolar::new(120.0, -2.0944)),
            PhasorData::Polar(PhasorPolar::new(120.0, 2.0944)),
        ];
        let pmu_data = PmuData::new(
            StatWord::new().with_data_error(crate::c37118::types::status::DataError::Good),
            phasors,
            60.0,
            0.1,
            vec![],
            vec![],
        );
        let df = DataFrame::new(vec![pmu_data]);

        let orig_frame = write_data_frame(
            &df,
            &cfg,
            1,
            1,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let diff_frame = write_data_frame(
            &df,
            &cfg,
            1,
            999,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let mut orig_stream = Vec::new();
        orig_stream.extend_from_slice(&cfg_bin);
        orig_stream.extend_from_slice(&orig_frame);

        let mut decomp_stream = Vec::new();
        decomp_stream.extend_from_slice(&cfg_bin);
        decomp_stream.extend_from_slice(&diff_frame);

        let config = VerifyConfig {
            mode: VerifyMode::Lossy,
            magnitude_tolerance: 1.0,
            angle_tolerance_rad: 1.0,
            freq_tolerance_hz: 1.0,
            analog_tolerance: 0.01,
        };

        let report = verify_streams(&orig_stream, &decomp_stream, &config).unwrap();

        assert_eq!(report.total_frames, 1);
        assert!(
            !report.frame_comparisons[0].timestamp_match,
            "Timestamp mismatch should be detected"
        );
    }
}
