use crate::verify::{
    VerifyConfig, VerifyError, VerifyMode, print_report, print_report_json, verify_with_compressed,
};
use std::fs;

#[derive(Debug, thiserror::Error)]
pub enum VerifyCliError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Verification error: {0}")]
    Verify(#[from] VerifyError),
}

#[derive(Debug, Default)]
pub struct VerifyOptions {
    pub original: String,
    pub decompressed: String,
    pub compressed: Option<String>,
    pub mode: String,
    pub mag_tolerance: f32,
    pub angle_tolerance: f32,
    pub freq_tolerance: f32,
    pub json: bool,
}

pub fn run(options: VerifyOptions) -> Result<(), VerifyCliError> {
    let original_data = fs::read(&options.original)?;
    let decompressed_data = fs::read(&options.decompressed)?;

    let compressed_data = options.compressed.as_ref().map(fs::read).transpose()?;

    let mode = match options.mode.to_lowercase().as_str() {
        "lossy" => VerifyMode::Lossy,
        _ => VerifyMode::BitExact,
    };

    let config = VerifyConfig {
        mode,
        magnitude_tolerance: options.mag_tolerance,
        angle_tolerance_rad: options.angle_tolerance,
        freq_tolerance_hz: options.freq_tolerance,
        analog_tolerance: 0.01,
    };

    let report = verify_with_compressed(
        &original_data,
        &decompressed_data,
        compressed_data.as_deref(),
        &config,
    )?;

    if options.json {
        print_report_json(&report);
    } else {
        print_report(&report);
    }

    if report.failed > 0 {
        std::process::exit(1);
    }

    Ok(())
}
