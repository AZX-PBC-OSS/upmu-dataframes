use std::fs::File;
use std::io::Write;
use std::path::Path;

use crate::archive::mux::KNOWN_LOCATIONS;
use crate::archive::pipeline::{ArchiveConvertConfig, ArchivePipeline};
use crate::c37118::types::format::DataType;
use thiserror::Error;

use crate::archive::ArchiveError;

const DEFAULT_STATION_NAME: &str = "LBNL-ARCHIVE";
const DEFAULT_IDCODE: u16 = 1;
const DEFAULT_DATA_RATE: i16 = 120;

#[derive(Debug, Clone)]
pub struct ImportArchiveOptions {
    pub input_dir: String,
    pub output: String,
    pub location: String,
    pub prefix: Option<String>,
    pub station_name: String,
    pub idcode: u16,
    pub polar: bool,
    pub data_type: DataType,
    pub data_rate: i16,
    pub offset_secs: Option<f64>,
    pub duration_secs: Option<f64>,
    pub chunk_duration_secs: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct ImportArchiveSummary {
    pub config_frames: usize,
    pub data_frames: u64,
    pub output_files: Vec<String>,
    pub total_bytes: u64,
    pub duration_sec: f64,
}

#[derive(Debug, Error)]
pub enum ArchiveImportError {
    #[error("archive error: {0}")]
    Archive(#[from] ArchiveError),
    #[error("C37.118 error: {0}")]
    C37(#[from] crate::c37118::error::C37Error),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Invalid configuration: {0}")]
    InvalidConfig(String),
    #[error("Invalid location: {0}")]
    InvalidLocation(String),
}

fn resolve_location(location: &str) -> Result<&'static str, ArchiveImportError> {
    KNOWN_LOCATIONS
        .iter()
        .find(|(name, _)| *name == location)
        .map(|(_, prefix)| *prefix)
        .ok_or_else(|| ArchiveImportError::InvalidLocation(location.to_string()))
}

pub fn run(options: ImportArchiveOptions) -> Result<ImportArchiveSummary, ArchiveImportError> {
    if options.idcode < 1 || options.idcode > 65534 {
        return Err(ArchiveImportError::InvalidConfig(format!(
            "idcode must be 1-65534, got {}",
            options.idcode
        )));
    }

    if options.data_rate <= 0 {
        return Err(ArchiveImportError::InvalidConfig(format!(
            "data_rate must be > 0, got {}",
            options.data_rate
        )));
    }

    let prefix = match &options.prefix {
        Some(p) => p.clone(),
        None => resolve_location(&options.location)?.to_string(),
    };

    let input_path = Path::new(&options.input_dir);
    let mut mux = crate::archive::mux::ChannelMux::open(input_path, &prefix)?;

    if let Some(offset_secs) = options.offset_secs {
        let skip_count = (offset_secs * options.data_rate as f64) as u64;
        eprintln!(
            "Skipping {} samples ({} seconds)...",
            skip_count, offset_secs
        );
        let skipped = mux.skip_samples(skip_count)?;
        eprintln!("Skipped {} samples", skipped);
    }

    let max_frames = options
        .duration_secs
        .map(|d| (d * options.data_rate as f64) as u64);

    let config = ArchiveConvertConfig {
        station_name: options.station_name.clone(),
        idcode: options.idcode,
        polar: options.polar,
        data_type: options.data_type,
        data_rate: options.data_rate,
        f_nominal: 60.0,
    };

    let mut pipeline = ArchivePipeline::new(mux, config);

    let mut output_files = Vec::new();
    let mut total_bytes = 0u64;
    let mut config_frames = 0usize;
    let mut data_frames = 0u64;
    let start_time = std::time::Instant::now();

    let chunk_duration_frames = options
        .chunk_duration_secs
        .map(|d| (d * options.data_rate as f64) as u64);

    let mut chunk_index = 0;
    let mut output_file: Option<File> = None;

    loop {
        if let Some(max) = max_frames
            && data_frames >= max
        {
            break;
        }

        match pipeline.next_frame()? {
            Some(frame_bytes) => {
                if output_file.is_none() {
                    let output_path = if chunk_duration_frames.is_some() {
                        format!(
                            "{}_{:04}.c37",
                            options.output.replace(".c37", ""),
                            chunk_index
                        )
                    } else {
                        options.output.clone()
                    };

                    let mut file = File::create(&output_path)?;
                    let cfg_bytes = pipeline.config_frame_bytes()?;
                    file.write_all(&cfg_bytes)?;
                    output_file = Some(file);
                    output_files.push(output_path);
                    config_frames += 1;
                    total_bytes += cfg_bytes.len() as u64;
                }

                if let Some(ref mut f) = output_file {
                    f.write_all(&frame_bytes)?;
                    total_bytes += frame_bytes.len() as u64;
                    data_frames += 1;
                }

                if let Some(chunk_max) = chunk_duration_frames
                    && pipeline.frames_in_file() >= chunk_max
                {
                    output_file = None;
                    pipeline.reset_for_new_file();
                    chunk_index += 1;
                }
            }
            None => break,
        }
    }

    if let Some(mut f) = output_file {
        f.flush()?;
    }

    let duration_sec = start_time.elapsed().as_secs_f64();

    eprintln!(
        "Completed: {} frames in {} files ({} bytes) in {:.1}s",
        data_frames,
        output_files.len(),
        total_bytes,
        duration_sec
    );

    Ok(ImportArchiveSummary {
        config_frames,
        data_frames,
        output_files,
        total_bytes,
        duration_sec,
    })
}

pub fn print_summary(summary: &ImportArchiveSummary) {
    println!();
    println!("=== Import Archive Summary ===");
    println!("Config frames:      {}", summary.config_frames);
    println!("Data frames:        {}", summary.data_frames);
    println!("Output files:       {}", summary.output_files.len());
    for f in &summary.output_files {
        println!("  - {}", f);
    }
    println!("Total bytes:        {}", summary.total_bytes);
    println!("Duration:           {:.2}s", summary.duration_sec);
}

impl Default for ImportArchiveOptions {
    fn default() -> Self {
        Self {
            input_dir: String::new(),
            output: String::new(),
            location: String::new(),
            prefix: None,
            station_name: DEFAULT_STATION_NAME.to_string(),
            idcode: DEFAULT_IDCODE,
            polar: true,
            data_type: DataType::Float32,
            data_rate: DEFAULT_DATA_RATE,
            offset_secs: None,
            duration_secs: None,
            chunk_duration_secs: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_location() {
        let result = resolve_location("a6_bus1");
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "_LBNL_a6_bus1_");

        let result = resolve_location("bank_514");
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "_LBNL_bank_514_");
    }

    #[test]
    fn test_resolve_location_invalid() {
        let result = resolve_location("invalid");
        assert!(result.is_err());
    }

    #[test]
    fn test_default_options() {
        let opts = ImportArchiveOptions::default();
        assert_eq!(opts.station_name, "LBNL-ARCHIVE");
        assert_eq!(opts.idcode, 1);
        assert_eq!(opts.data_rate, 120);
    }

    #[test]
    fn test_idcode_validation() {
        let temp_dir = tempfile::TempDir::new().unwrap();
        create_test_archive_files(temp_dir.path(), "_LBNL_test_");

        let opts = ImportArchiveOptions {
            input_dir: temp_dir.path().to_string_lossy().to_string(),
            output: temp_dir
                .path()
                .join("output.c37")
                .to_string_lossy()
                .to_string(),
            location: "invalid".to_string(),
            idcode: 0,
            ..Default::default()
        };
        assert!(matches!(
            run(opts.clone()).unwrap_err(),
            ArchiveImportError::InvalidConfig(_)
        ));

        let opts = ImportArchiveOptions {
            input_dir: temp_dir.path().to_string_lossy().to_string(),
            output: temp_dir
                .path()
                .join("output.c37")
                .to_string_lossy()
                .to_string(),
            location: "invalid".to_string(),
            idcode: 65535,
            ..Default::default()
        };
        assert!(matches!(
            run(opts.clone()).unwrap_err(),
            ArchiveImportError::InvalidConfig(_)
        ));

        let opts = ImportArchiveOptions {
            input_dir: temp_dir.path().to_string_lossy().to_string(),
            output: temp_dir
                .path()
                .join("output.c37")
                .to_string_lossy()
                .to_string(),
            location: "invalid".to_string(),
            idcode: 1,
            prefix: Some("_LBNL_test_".to_string()),
            ..Default::default()
        };
        let result = run(opts);
        assert!(result.is_ok());
    }

    #[test]
    fn test_data_rate_validation() {
        let temp_dir = tempfile::TempDir::new().unwrap();
        create_test_archive_files(temp_dir.path(), "_LBNL_test_");

        let opts = ImportArchiveOptions {
            input_dir: temp_dir.path().to_string_lossy().to_string(),
            output: temp_dir
                .path()
                .join("output.c37")
                .to_string_lossy()
                .to_string(),
            location: "invalid".to_string(),
            data_rate: 0,
            ..Default::default()
        };
        assert!(matches!(
            run(opts.clone()).unwrap_err(),
            ArchiveImportError::InvalidConfig(_)
        ));

        let opts = ImportArchiveOptions {
            input_dir: temp_dir.path().to_string_lossy().to_string(),
            output: temp_dir
                .path()
                .join("output.c37")
                .to_string_lossy()
                .to_string(),
            location: "invalid".to_string(),
            data_rate: -1,
            ..Default::default()
        };
        assert!(matches!(
            run(opts).unwrap_err(),
            ArchiveImportError::InvalidConfig(_)
        ));
    }

    fn create_test_archive_files(dir: &std::path::Path, prefix: &str) {
        use flate2::write::GzEncoder;
        use std::io::Write;

        let base_ts = 1_000_000_000u64;
        let suffixes = [
            "L1MAG", "L1ANG", "L2MAG", "L2ANG", "L3MAG", "L3ANG", "C1MAG", "C1ANG", "C2MAG",
            "C2ANG", "C3MAG", "C3ANG",
        ];

        for (i, suffix) in suffixes.iter().enumerate() {
            let filename = format!("{}{}.gz", prefix, suffix);
            let file_path = dir.join(&filename);
            let mut gz_file = GzEncoder::new(
                std::fs::File::create(&file_path).unwrap(),
                flate2::Compression::default(),
            );
            for j in 0..120 {
                writeln!(
                    gz_file,
                    "{},{}",
                    base_ts + j as u64 * 8_333_333,
                    100.0 + (i as f32) + j as f32
                )
                .unwrap();
            }
            gz_file.finish().unwrap();
        }
    }
}
