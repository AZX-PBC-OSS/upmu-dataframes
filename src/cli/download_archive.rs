use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

use indicatif::{HumanBytes, ProgressBar, ProgressStyle};
use thiserror::Error;

use crate::archive::mux::{CHANNEL_SUFFIXES, KNOWN_LOCATIONS};

const ARCHIVE_BASE_URL: &str = "https://powerdata-download.lbl.gov/data/";

const VOLTAGE_CHANNELS: [&str; 6] = ["L1MAG", "L1ANG", "L2MAG", "L2ANG", "L3MAG", "L3ANG"];
const CURRENT_CHANNELS: [&str; 6] = ["C1MAG", "C1ANG", "C2MAG", "C2ANG", "C3MAG", "C3ANG"];

pub fn parse_channel_set(input: &str) -> Result<ChannelSet, String> {
    match input.to_lowercase().as_str() {
        "all" => Ok(ChannelSet::All),
        "voltage" => Ok(ChannelSet::Voltage),
        "current" => Ok(ChannelSet::Current),
        "" => Ok(ChannelSet::Custom(vec![])),
        other => {
            let channels: Vec<String> = other.split(',').map(|s| s.trim().to_string()).collect();
            let mut valid_channels = Vec::new();
            for channel in &channels {
                if channel.is_empty() {
                    continue;
                }
                let channel_lower = channel.to_lowercase();
                let matched = CHANNEL_SUFFIXES
                    .iter()
                    .find(|&s| s.to_lowercase() == channel_lower);
                match matched {
                    Some(&s) => valid_channels.push(s.to_string()),
                    None => {
                        return Err(format!(
                            "Invalid channel '{}'. Valid channels: {}",
                            channel,
                            CHANNEL_SUFFIXES.join(", ")
                        ));
                    }
                }
            }
            Ok(ChannelSet::Custom(valid_channels))
        }
    }
}

#[derive(Debug, Clone)]
pub enum ChannelSet {
    All,
    Voltage,
    Current,
    Custom(Vec<String>),
}

#[derive(Debug, Clone)]
pub struct DownloadArchiveOptions {
    pub output_dir: String,
    pub location: String,
    pub channels: ChannelSet,
    pub force: bool,
}

#[derive(Debug, Clone)]
pub struct DownloadSummary {
    pub files_downloaded: usize,
    pub files_skipped: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Error)]
pub enum DownloadError {
    #[error("HTTP error fetching {url}: {source}")]
    Http { url: String, source: ureq::Error },
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Invalid location: {0}. Valid options: a6_bus1, bank_514, grizzly_bus1_2")]
    InvalidLocation(String),
}

fn resolve_location(location: &str) -> Result<&'static str, DownloadError> {
    KNOWN_LOCATIONS
        .iter()
        .find(|(name, _)| *name == location)
        .map(|(_, prefix)| *prefix)
        .ok_or_else(|| DownloadError::InvalidLocation(location.to_string()))
}

fn resolve_channels(channels: &ChannelSet) -> Vec<String> {
    match channels {
        ChannelSet::All => CHANNEL_SUFFIXES.iter().map(|s| s.to_string()).collect(),
        ChannelSet::Voltage => VOLTAGE_CHANNELS.iter().map(|s| s.to_string()).collect(),
        ChannelSet::Current => CURRENT_CHANNELS.iter().map(|s| s.to_string()).collect(),
        ChannelSet::Custom(v) => v.clone(),
    }
}

pub fn run(options: DownloadArchiveOptions) -> Result<DownloadSummary, DownloadError> {
    let prefix = resolve_location(&options.location)?;
    let channel_suffixes = resolve_channels(&options.channels);

    let output_path = Path::new(&options.output_dir);
    fs::create_dir_all(output_path)?;

    let mut files_downloaded = 0;
    let mut files_skipped = 0;
    let mut total_bytes = 0u64;

    println!(
        "Downloading {} channel files for location '{}' to '{}'",
        channel_suffixes.len(),
        options.location,
        options.output_dir
    );

    for suffix in &channel_suffixes {
        let filename = format!("{}{}.gz", prefix, suffix);
        let url = format!("{}{}", ARCHIVE_BASE_URL, filename);
        let dest_path = output_path.join(&filename);
        let part_path = output_path.join(format!("{}.part", filename));

        if dest_path.exists() && !options.force {
            println!("Skipping {} (already exists)", filename);
            files_skipped += 1;
            continue;
        }

        println!("Downloading {}...", filename);

        let part_file = match File::create(&part_path) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("Failed to create part file for {}: {}", filename, e);
                continue;
            }
        };
        let mut part_writer = BufWriter::new(part_file);

        let mut response = match ureq::get(&url).call() {
            Ok(resp) => resp,
            Err(e) => {
                eprintln!("Failed to download {}: {}", filename, e);
                let _ = fs::remove_file(&part_path);
                continue;
            }
        };

        let content_length: u64 = response
            .headers()
            .get("Content-Length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);

        let progress_bar = if content_length > 0 {
            let pb = ProgressBar::new(content_length);
            pb.set_style(
                ProgressStyle::default_bar()
                    .template(
                        "[====>    ] {bytes:>7} / {total_bytes:>7}  {bytes_per_sec:>7}  eta {eta}",
                    )
                    .unwrap()
                    .progress_chars("=>- "),
            );
            pb
        } else {
            let pb = ProgressBar::new_spinner();
            pb.set_style(
                ProgressStyle::default_spinner()
                    .template("{spinner} {bytes} downloaded")
                    .unwrap(),
            );
            pb
        };

        let mut reader = BufReader::new(response.body_mut().as_reader());
        let mut buffer = [0u8; 8192];
        let mut download_success = false;

        loop {
            let bytes_read = match reader.read(&mut buffer) {
                Ok(0) => {
                    download_success = true;
                    break;
                }
                Ok(n) => n,
                Err(e) => {
                    eprintln!("\nError reading {}: {}", filename, e);
                    let _ = fs::remove_file(&part_path);
                    progress_bar.finish();
                    break;
                }
            };

            if let Err(e) = part_writer.write_all(&buffer[..bytes_read]) {
                eprintln!("\nError writing {}: {}", filename, e);
                let _ = fs::remove_file(&part_path);
                progress_bar.finish();
                break;
            }

            progress_bar.inc(bytes_read as u64);
        }

        drop(part_writer);
        progress_bar.finish();

        if download_success && part_path.exists() {
            if let Err(e) = fs::rename(&part_path, &dest_path) {
                eprintln!("Failed to rename part file for {}: {}", filename, e);
                let _ = fs::remove_file(&part_path);
            } else if let Ok(metadata) = fs::metadata(&dest_path) {
                total_bytes += metadata.len();
                files_downloaded += 1;
                println!("Completed {}", filename);
            }
        }
    }

    Ok(DownloadSummary {
        files_downloaded,
        files_skipped,
        total_bytes,
    })
}

pub fn print_summary(summary: &DownloadSummary) {
    println!();
    println!("=== Download Summary ===");
    println!("Files downloaded: {}", summary.files_downloaded);
    println!("Files skipped:    {}", summary.files_skipped);
    println!("Total size:       {}", HumanBytes(summary.total_bytes));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_channel_set_all() {
        let result = parse_channel_set("all");
        assert!(result.is_ok());
        assert!(matches!(result.unwrap(), ChannelSet::All));
    }

    #[test]
    fn test_parse_channel_set_voltage() {
        let result = parse_channel_set("voltage");
        assert!(result.is_ok());
        assert!(matches!(result.unwrap(), ChannelSet::Voltage));
    }

    #[test]
    fn test_parse_channel_set_current() {
        let result = parse_channel_set("current");
        assert!(result.is_ok());
        assert!(matches!(result.unwrap(), ChannelSet::Current));
    }

    #[test]
    fn test_parse_channel_set_case_insensitive() {
        assert!(parse_channel_set("ALL").is_ok());
        assert!(parse_channel_set("Voltage").is_ok());
        assert!(parse_channel_set("CURRENT").is_ok());
    }

    #[test]
    fn test_parse_channel_set_custom_valid() {
        let result = parse_channel_set("L1MAG,L2MAG");
        assert!(result.is_ok());
        assert!(matches!(
            result.unwrap(),
            ChannelSet::Custom(v) if v == vec!["L1MAG", "L2MAG"]
        ));
    }

    #[test]
    fn test_parse_channel_set_custom_valid_case_insensitive() {
        let result = parse_channel_set("l1mag,l2mag");
        assert!(result.is_ok());
        assert!(matches!(
            result.unwrap(),
            ChannelSet::Custom(v) if v == vec!["L1MAG", "L2MAG"]
        ));
    }

    #[test]
    fn test_parse_channel_set_custom_invalid() {
        let result = parse_channel_set("L1MAG,invalid");
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.contains("invalid"));
    }

    #[test]
    fn test_parse_channel_set_empty_custom() {
        let result = parse_channel_set("");
        assert!(result.is_ok());
        let channels = match result.unwrap() {
            ChannelSet::Custom(v) => v,
            _ => vec![],
        };
        assert!(channels.is_empty());
    }

    #[test]
    fn test_resolve_location() {
        let result = resolve_location("a6_bus1");
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "_LBNL_a6_bus1_");

        let result = resolve_location("bank_514");
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "_LBNL_bank_514_");

        let result = resolve_location("grizzly_bus1_2");
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "_LBNL_grizzly_bus1_2_");
    }

    #[test]
    fn test_resolve_location_invalid() {
        let result = resolve_location("invalid_location");
        assert!(result.is_err());
    }

    #[test]
    fn test_resolve_channels_all() {
        let channels = resolve_channels(&ChannelSet::All);
        assert_eq!(channels.len(), 12);
        assert!(channels.contains(&"L1MAG".to_string()));
    }

    #[test]
    fn test_resolve_channels_voltage() {
        let channels = resolve_channels(&ChannelSet::Voltage);
        assert_eq!(channels.len(), 6);
        assert!(channels.contains(&"L1MAG".to_string()));
        assert!(!channels.contains(&"C1MAG".to_string()));
    }

    #[test]
    fn test_resolve_channels_current() {
        let channels = resolve_channels(&ChannelSet::Current);
        assert_eq!(channels.len(), 6);
        assert!(channels.contains(&"C1MAG".to_string()));
        assert!(!channels.contains(&"L1MAG".to_string()));
    }

    #[test]
    fn test_resolve_channels_custom() {
        let channels = resolve_channels(&ChannelSet::Custom(vec!["L1MAG".to_string()]));
        assert_eq!(channels.len(), 1);
        assert_eq!(channels[0], "L1MAG");
    }

    #[test]
    fn test_current_channels_has_correct_values() {
        assert_eq!(CURRENT_CHANNELS[0], "C1MAG");
        assert_eq!(CURRENT_CHANNELS[1], "C1ANG");
        assert_eq!(CURRENT_CHANNELS[2], "C2MAG");
        assert_eq!(CURRENT_CHANNELS[3], "C2ANG");
        assert_eq!(CURRENT_CHANNELS[4], "C3MAG");
        assert_eq!(CURRENT_CHANNELS[5], "C3ANG");
    }
}
