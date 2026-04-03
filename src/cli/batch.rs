use crate::c37118::types::format::DataType;
use crate::csv_input::lbnl::read_lbnl_csv;
use crate::csv_input::lbnl_format::lbnl_data_frame_size;
use crate::{ConvertConfig, ConvertError, convert_lbnl_to_c37118};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use walkdir::WalkDir;

pub struct BatchOptions {
    pub input_dir: String,
    pub output_dir: String,
    pub polar: bool,
    pub data_type: DataType,
}

#[derive(Debug, Clone)]
pub struct FileResult {
    pub event: String,
    pub station: String,
    pub rows: usize,
    pub bytes: u64,
    pub success: bool,
    pub error: Option<String>,
}

pub fn run(options: BatchOptions) -> Result<Vec<FileResult>, ConvertError> {
    let input_path = Path::new(&options.input_dir);
    if !input_path.exists() {
        return Err(ConvertError::InvalidConfig(format!(
            "Input directory does not exist: {}",
            options.input_dir
        )));
    }

    fs::create_dir_all(&options.output_dir).map_err(ConvertError::Io)?;

    let mut results = Vec::new();
    let mut event_stats: HashMap<String, (usize, usize)> = HashMap::new();

    for entry in WalkDir::new(input_path)
        .follow_links(true)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }

        let Some(filename) = path.file_name() else {
            continue;
        };
        let filename = filename.to_string_lossy();

        if !filename.ends_with("_raw_data.csv") {
            continue;
        }

        let station = filename
            .strip_suffix("_raw_data.csv")
            .unwrap_or(&filename)
            .to_string();

        let Some(parent) = path.parent() else {
            continue;
        };
        let event = parent
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "unknown".to_string());

        let output_event_dir = Path::new(&options.output_dir).join(&event);
        if let Err(e) = fs::create_dir_all(&output_event_dir) {
            results.push(FileResult {
                event: event.clone(),
                station: station.clone(),
                rows: 0,
                bytes: 0,
                success: false,
                error: Some(format!("Failed to create output directory: {}", e)),
            });
            continue;
        }

        let output_file = output_event_dir.join(format!("{}_raw_data.c37", station));

        let config = ConvertConfig {
            station_name: station.clone(),
            idcode: 1,
            phasor_notation: if options.polar {
                crate::c37118::types::format::PhasorNotation::Polar
            } else {
                crate::c37118::types::format::PhasorNotation::Rectangular
            },
            data_type: options.data_type,
            data_rate: crate::DATA_RATE,
        };

        match convert_lbnl_to_c37118(path, config.clone()) {
            Ok(data) => {
                if let Err(e) = fs::write(&output_file, &data) {
                    results.push(FileResult {
                        event: event.clone(),
                        station: station.clone(),
                        rows: 0,
                        bytes: 0,
                        success: false,
                        error: Some(format!("Failed to write output: {}", e)),
                    });
                } else {
                    let csv_rows = read_lbnl_csv(path)
                        .map(|records| records.len())
                        .unwrap_or(data.len() / lbnl_data_frame_size());

                    let entry = event_stats.entry(event.clone()).or_insert((0, 0));
                    entry.0 += 1;
                    entry.1 += csv_rows;

                    results.push(FileResult {
                        event,
                        station,
                        rows: csv_rows,
                        bytes: data.len() as u64,
                        success: true,
                        error: None,
                    });
                }
            }
            Err(e) => {
                results.push(FileResult {
                    event,
                    station,
                    rows: 0,
                    bytes: 0,
                    success: false,
                    error: Some(e.to_string()),
                });
            }
        }
    }

    print_summary(&results, &event_stats);

    Ok(results)
}

fn print_summary(results: &[FileResult], event_stats: &HashMap<String, (usize, usize)>) {
    println!(
        "\n{:<25} {:<10} {:>8} {:>12}",
        "Event", "Station", "Rows", "Size (B)"
    );
    println!("{}", "-".repeat(60));

    let mut sorted: Vec<_> = results.iter().collect();
    sorted.sort_by(|a, b| a.event.cmp(&b.event).then(a.station.cmp(&b.station)));

    for r in &sorted {
        let size_str = if r.bytes >= 1024 * 1024 {
            format!("{:.1}MB", r.bytes as f64 / (1024.0 * 1024.0))
        } else if r.bytes >= 1024 {
            format!("{:.1}KB", r.bytes as f64 / 1024.0)
        } else {
            format!("{}", r.bytes)
        };

        if r.success {
            println!(
                "{:<25} {:<10} {:>8} {:>12}",
                r.event, r.station, r.rows, size_str
            );
        } else {
            println!(
                "{:<25} {:<10} {:>8} {:>12} FAILED",
                r.event, r.station, "-", "-"
            );
        }
    }

    println!("{}", "-".repeat(60));

    let total_success = results.iter().filter(|r| r.success).count();
    let total_failed = results.iter().filter(|r| !r.success).count();
    let total_rows: usize = results.iter().map(|r| r.rows).sum();
    let total_bytes: u64 = results.iter().map(|r| r.bytes).sum();

    println!(
        "Total: {} converted, {} failed, {} rows, {} bytes",
        total_success, total_failed, total_rows, total_bytes
    );

    if !event_stats.is_empty() {
        println!("\nEvents processed: {}", event_stats.len());
    }

    if total_failed > 0 {
        println!("\nFailed files:");
        for r in results.iter().filter(|r| !r.success) {
            if let Some(err) = &r.error {
                println!("  {}/{}: {}", r.event, r.station, err);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;

    fn create_test_csv(dir: &TempDir, name: &str) -> std::path::PathBuf {
        let csv_content = ",C1-Ang [Deg],C1-Mag [Arms],C2-Ang [Deg],C2-Mag [Arms],C3-Ang [Deg],C3-Mag [Arms],L1-Ang [Deg],L1-Mag [Vrms],L2-Ang [Deg],L2-Mag [Vrms],L3-Ang [Deg],L3-Mag [Vrms],Active-Power-1 [W],Reactive-Power-1 [VAR],Apparent-Power-1 [VA],Active-Power-2 [W],Reactive-Power-2 [VAR],Apparent-Power-2 [VA],Active-Power-3 [W],Reactive-Power-3 [VAR],Apparent-Power-3 [VA],Voltage-Sag [-],Voltage-Swell [-]\n1484119757366666653,121.47,149.35,-118.53,148.21,118.53,147.89,113.82,288.80,-126.18,289.21,126.18,287.65,34567.8,12345.6,45678.9,34567.8,12345.6,45678.9,34567.8,12345.6,45678.9,false,false";
        let path = dir.path().join(name);
        let mut file = std::fs::File::create(&path).unwrap();
        file.write_all(csv_content.as_bytes()).unwrap();
        path
    }

    #[test]
    fn test_batch_options_default() {
        let opts = BatchOptions {
            input_dir: "input".to_string(),
            output_dir: "output".to_string(),
            polar: true,
            data_type: DataType::Float32,
        };
        assert!(opts.polar);
    }

    #[test]
    fn test_batch_with_empty_directory() {
        let input_dir = TempDir::new().unwrap();
        let output_dir = TempDir::new().unwrap();

        let opts = BatchOptions {
            input_dir: input_dir.path().to_string_lossy().to_string(),
            output_dir: output_dir.path().to_string_lossy().to_string(),
            polar: true,
            data_type: DataType::Float32,
        };

        let result = run(opts);
        assert!(result.is_ok());
        let results = result.unwrap();
        assert!(results.is_empty());
    }

    #[test]
    fn test_batch_with_valid_csv() {
        let input_dir = TempDir::new().unwrap();
        let output_dir = TempDir::new().unwrap();

        let event_dir = input_dir.path().join("2023-01-01T120000");
        std::fs::create_dir_all(&event_dir).unwrap();
        create_test_csv(&input_dir, "2023-01-01T120000/B90_raw_data.csv");

        let opts = BatchOptions {
            input_dir: input_dir.path().to_string_lossy().to_string(),
            output_dir: output_dir.path().to_string_lossy().to_string(),
            polar: true,
            data_type: DataType::Float32,
        };

        let result = run(opts);
        assert!(result.is_ok());
        let results = result.unwrap();
        assert_eq!(results.len(), 1);
        assert!(results[0].success);
        assert_eq!(results[0].station, "B90");
        assert_eq!(results[0].event, "2023-01-01T120000");
        assert!(results[0].bytes > 0);
    }

    #[test]
    fn test_batch_with_multiple_stations() {
        let input_dir = TempDir::new().unwrap();
        let output_dir = TempDir::new().unwrap();

        let event_dir = input_dir.path().join("2023-01-01T120000");
        std::fs::create_dir_all(&event_dir).unwrap();
        create_test_csv(&input_dir, "2023-01-01T120000/B90_raw_data.csv");
        create_test_csv(&input_dir, "2023-01-01T120000/FG_raw_data.csv");
        create_test_csv(&input_dir, "2023-01-01T120000/FL_raw_data.csv");

        let opts = BatchOptions {
            input_dir: input_dir.path().to_string_lossy().to_string(),
            output_dir: output_dir.path().to_string_lossy().to_string(),
            polar: true,
            data_type: DataType::Float32,
        };

        let result = run(opts);
        assert!(result.is_ok());
        let results = result.unwrap();
        assert_eq!(results.len(), 3);
        let success_count = results.iter().filter(|r| r.success).count();
        assert_eq!(success_count, 3);
    }

    #[test]
    fn test_batch_output_directory_structure() {
        let input_dir = TempDir::new().unwrap();
        let output_dir = TempDir::new().unwrap();

        let event_dir = input_dir.path().join("2023-01-01T120000");
        std::fs::create_dir_all(&event_dir).unwrap();
        create_test_csv(&input_dir, "2023-01-01T120000/B90_raw_data.csv");

        let opts = BatchOptions {
            input_dir: input_dir.path().to_string_lossy().to_string(),
            output_dir: output_dir.path().to_string_lossy().to_string(),
            polar: true,
            data_type: DataType::Float32,
        };

        run(opts).unwrap();

        let expected_output = output_dir
            .path()
            .join("2023-01-01T120000")
            .join("B90_raw_data.c37");
        assert!(expected_output.exists());
    }

    #[test]
    fn test_batch_skips_non_raw_data_files() {
        let input_dir = TempDir::new().unwrap();
        let output_dir = TempDir::new().unwrap();

        let event_dir = input_dir.path().join("2023-01-01T120000");
        std::fs::create_dir_all(&event_dir).unwrap();
        create_test_csv(&input_dir, "2023-01-01T120000/B90_parameter.csv");

        let opts = BatchOptions {
            input_dir: input_dir.path().to_string_lossy().to_string(),
            output_dir: output_dir.path().to_string_lossy().to_string(),
            polar: true,
            data_type: DataType::Float32,
        };

        let result = run(opts).unwrap();
        assert!(result.is_empty());
    }

    #[test]
    fn test_batch_invalid_input_directory() {
        let output_dir = TempDir::new().unwrap();

        let opts = BatchOptions {
            input_dir: "/nonexistent/path".to_string(),
            output_dir: output_dir.path().to_string_lossy().to_string(),
            polar: true,
            data_type: DataType::Float32,
        };

        let result = run(opts);
        assert!(result.is_err());
    }

    #[test]
    fn test_batch_rectangular_format() {
        let input_dir = TempDir::new().unwrap();
        let output_dir = TempDir::new().unwrap();

        let event_dir = input_dir.path().join("2023-01-01T120000");
        std::fs::create_dir_all(&event_dir).unwrap();
        create_test_csv(&input_dir, "2023-01-01T120000/B90_raw_data.csv");

        let opts = BatchOptions {
            input_dir: input_dir.path().to_string_lossy().to_string(),
            output_dir: output_dir.path().to_string_lossy().to_string(),
            polar: false,
            data_type: DataType::Float32,
        };

        let result = run(opts).unwrap();
        assert!(result[0].success);
    }

    #[test]
    fn test_batch_multiple_events() {
        let input_dir = TempDir::new().unwrap();
        let output_dir = TempDir::new().unwrap();

        let event1 = input_dir.path().join("2023-01-01T120000");
        let event2 = input_dir.path().join("2023-01-02T120000");
        std::fs::create_dir_all(&event1).unwrap();
        std::fs::create_dir_all(&event2).unwrap();
        create_test_csv(&input_dir, "2023-01-01T120000/B90_raw_data.csv");
        create_test_csv(&input_dir, "2023-01-02T120000/B90_raw_data.csv");

        let opts = BatchOptions {
            input_dir: input_dir.path().to_string_lossy().to_string(),
            output_dir: output_dir.path().to_string_lossy().to_string(),
            polar: true,
            data_type: DataType::Float32,
        };

        let result = run(opts).unwrap();
        assert_eq!(result.len(), 2);
        assert!(result.iter().all(|r| r.success));
    }

    #[test]
    fn test_batch_nested_subdirectories() {
        let input_dir = TempDir::new().unwrap();
        let output_dir = TempDir::new().unwrap();

        let nested_dir = input_dir.path().join("PV").join("2023-01-01T120000");
        std::fs::create_dir_all(&nested_dir).unwrap();
        create_test_csv(&input_dir, "PV/2023-01-01T120000/B90_raw_data.csv");

        let opts = BatchOptions {
            input_dir: input_dir.path().to_string_lossy().to_string(),
            output_dir: output_dir.path().to_string_lossy().to_string(),
            polar: true,
            data_type: DataType::Float32,
        };

        let result = run(opts).unwrap();
        assert_eq!(result.len(), 1);
        assert!(result[0].success);
    }

    #[test]
    fn test_batch_row_count_matches_csv_rows() {
        let input_dir = TempDir::new().unwrap();
        let output_dir = TempDir::new().unwrap();

        let event_dir = input_dir.path().join("2023-01-01T120000");
        std::fs::create_dir_all(&event_dir).unwrap();
        create_test_csv(&input_dir, "2023-01-01T120000/B90_raw_data.csv");

        let opts = BatchOptions {
            input_dir: input_dir.path().to_string_lossy().to_string(),
            output_dir: output_dir.path().to_string_lossy().to_string(),
            polar: true,
            data_type: DataType::Float32,
        };

        let result = run(opts).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].rows, 1, "row count should match CSV rows");
    }

    #[test]
    fn test_batch_with_multiple_csv_rows() {
        let input_dir = TempDir::new().unwrap();
        let output_dir = TempDir::new().unwrap();

        let event_dir = input_dir.path().join("2023-01-01T120000");
        std::fs::create_dir_all(&event_dir).unwrap();

        let csv_content = ",C1-Ang [Deg],C1-Mag [Arms],C2-Ang [Deg],C2-Mag [Arms],C3-Ang [Deg],C3-Mag [Arms],L1-Ang [Deg],L1-Mag [Vrms],L2-Ang [Deg],L2-Mag [Vrms],L3-Ang [Deg],L3-Mag [Vrms],Active-Power-1 [W],Reactive-Power-1 [VAR],Apparent-Power-1 [VA],Active-Power-2 [W],Reactive-Power-2 [VAR],Apparent-Power-2 [VA],Active-Power-3 [W],Reactive-Power-3 [VAR],Apparent-Power-3 [VA],Voltage-Sag [-],Voltage-Swell [-]\n1484119757366666653,121.47,149.35,-118.53,148.21,118.53,147.89,113.82,288.80,-126.18,289.21,126.18,287.65,34567.8,12345.6,45678.9,34567.8,12345.6,45678.9,34567.8,12345.6,45678.9,false,false\n1484119757366666654,122.0,150.0,-117.0,149.0,119.0,148.0,114.0,289.0,-125.0,290.0,127.0,288.0,35000.0,12400.0,46000.0,35000.0,12400.0,46000.0,35000.0,12400.0,46000.0,false,false\n1484119757366666655,123.0,151.0,-116.0,150.0,120.0,149.0,115.0,290.0,-124.0,291.0,128.0,289.0,36000.0,12500.0,47000.0,36000.0,12500.0,47000.0,36000.0,12500.0,47000.0,false,false";

        let path = input_dir.path().join("2023-01-01T120000/B90_raw_data.csv");
        std::fs::write(&path, csv_content).unwrap();

        let opts = BatchOptions {
            input_dir: input_dir.path().to_string_lossy().to_string(),
            output_dir: output_dir.path().to_string_lossy().to_string(),
            polar: true,
            data_type: DataType::Float32,
        };

        let result = run(opts).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].rows, 3, "row count should match 3 CSV rows");
    }

    #[test]
    fn test_batch_malformed_csv_handling() {
        let input_dir = TempDir::new().unwrap();
        let output_dir = TempDir::new().unwrap();

        let event_dir = input_dir.path().join("2023-01-01T120000");
        std::fs::create_dir_all(&event_dir).unwrap();

        let csv_content = ",C1-Ang [Deg],C1-Mag [Arms],C2-Ang [Deg],C2-Mag [Arms],C3-Ang [Deg],C3-Mag [Arms],L1-Ang [Deg],L1-Mag [Vrms],L2-Ang [Deg],L2-Mag [Vrms],L3-Ang [Deg],L3-Mag [Vrms],Active-Power-1 [W],Reactive-Power-1 [VAR],Apparent-Power-1 [VA],Active-Power-2 [W],Reactive-Power-2 [VAR],Apparent-Power-2 [VA],Active-Power-3 [W],Reactive-Power-3 [VAR],Apparent-Power-3 [VA],Voltage-Sag [-],Voltage-Swell [-]\n1484119757366666653,not_a_number,149.35,-118.53,148.21,118.53,147.89,113.82,288.80,-126.18,289.21,126.18,287.65,34567.8,12345.6,45678.9,34567.8,12345.6,45678.9,34567.8,12345.6,45678.9,false,false";

        let path = input_dir.path().join("2023-01-01T120000/B90_raw_data.csv");
        std::fs::write(&path, csv_content).unwrap();

        let opts = BatchOptions {
            input_dir: input_dir.path().to_string_lossy().to_string(),
            output_dir: output_dir.path().to_string_lossy().to_string(),
            polar: true,
            data_type: DataType::Float32,
        };

        let result = run(opts).unwrap();
        assert_eq!(result.len(), 1);
        assert!(!result[0].success, "malformed CSV should fail");
        assert!(result[0].error.is_some());
    }

    #[test]
    fn test_batch_invalid_header_handling() {
        let input_dir = TempDir::new().unwrap();
        let output_dir = TempDir::new().unwrap();

        let event_dir = input_dir.path().join("2023-01-01T120000");
        std::fs::create_dir_all(&event_dir).unwrap();

        let csv_content = "invalid,header,columns\n1484119757366653,121.47,149.35";

        let path = input_dir.path().join("2023-01-01T120000/B90_raw_data.csv");
        std::fs::write(&path, csv_content).unwrap();

        let opts = BatchOptions {
            input_dir: input_dir.path().to_string_lossy().to_string(),
            output_dir: output_dir.path().to_string_lossy().to_string(),
            polar: true,
            data_type: DataType::Float32,
        };

        let result = run(opts).unwrap();
        assert_eq!(result.len(), 1);
        assert!(!result[0].success, "invalid header should fail");
        assert!(result[0].error.is_some());
    }
}
