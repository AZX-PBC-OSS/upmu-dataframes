use clap::{Parser, Subcommand};
use upmu_dataframes::c37118::types::format::{DataType, PhasorNotation};
use upmu_dataframes::cli::generate::{AnalogPreset, DigitalPreset};

#[derive(Parser, Debug)]
#[command(name = "upmu-dataframes")]
#[command(about = "IEEE C37.118 synchrophasor data frame utilities", long_about = None)]
struct Args {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    Batch(BatchArgs),
    Convert(ConvertArgs),
    Corpus(CorpusArgs),
    DownloadArchive(DownloadArchiveArgs),
    Generate(GenerateArgs),
    ImportArchive(ImportArchiveArgs),
    Inspect(InspectArgs),
    Verify(VerifyArgs),
}

fn parse_encoding(s: &str) -> DataType {
    match s.to_lowercase().as_str() {
        "int16" => DataType::Int16,
        "float32" => DataType::Float32,
        _ => {
            eprintln!(
                "Error: unknown encoding '{}'. Valid values: float32, int16",
                s
            );
            std::process::exit(1);
        }
    }
}

fn parse_notation(s: &str) -> PhasorNotation {
    match s.to_lowercase().as_str() {
        "rect" => PhasorNotation::Rectangular,
        "polar" => PhasorNotation::Polar,
        _ => {
            eprintln!("Error: unknown notation '{}'. Valid values: polar, rect", s);
            std::process::exit(1);
        }
    }
}

#[derive(Parser, Debug)]
#[command(arg_required_else_help = true)]
struct ConvertArgs {
    #[arg(long, help = "Input LBNL microPMU CSV file")]
    input: String,

    #[arg(long, help = "Output C37.118 binary file")]
    output: String,

    #[arg(long, default_value = "LBNL-uPMU", help = "Station name")]
    station_name: String,

    #[arg(long, default_value = "1", help = "PMU stream ID (1-65534)")]
    idcode: u16,

    #[arg(long, default_value = "polar", help = "Phasor notation (polar|rect)")]
    format: String,

    #[arg(
        long,
        default_value = "float32",
        help = "Data encoding (float32|int16)"
    )]
    encoding: String,

    #[arg(long, default_value = "120", help = "Reporting rate in fps")]
    data_rate: i16,
}

#[derive(Parser, Debug)]
#[command(arg_required_else_help = true)]
struct DownloadArchiveArgs {
    #[arg(
        long,
        default_value = "./vendor/lbnl_archive",
        help = "Directory to save .gz files"
    )]
    output_dir: String,

    #[arg(long, help = "Location: a6_bus1, bank_514, grizzly_bus1_2")]
    location: String,

    #[arg(
        long,
        default_value = "all",
        help = "Channel set: all, voltage, current"
    )]
    channels: String,

    #[arg(long, help = "Re-download existing files")]
    force: bool,
}

#[derive(Parser, Debug)]
#[command(arg_required_else_help = true)]
struct ImportArchiveArgs {
    #[arg(long, help = "Directory containing .gz channel files")]
    input_dir: String,

    #[arg(long, help = "Output .c37 file path")]
    output: String,

    #[arg(long, help = "Location name: a6_bus1, bank_514, grizzly_bus1_2")]
    location: String,

    #[arg(long, help = "Custom file prefix (overrides --location)")]
    prefix: Option<String>,

    #[arg(long, default_value = "LBNL-ARCHIVE", help = "Station name in CFG-2")]
    station_name: String,

    #[arg(long, default_value = "1", help = "PMU stream ID 1-65534")]
    idcode: u16,

    #[arg(long, default_value = "polar", help = "polar or rect")]
    format: String,

    #[arg(long, default_value = "float32", help = "float32 or int16")]
    encoding: String,

    #[arg(long, default_value = "120", help = "Reporting rate")]
    data_rate: i16,

    #[arg(long, help = "Skip this many seconds from start")]
    offset: Option<f64>,

    #[arg(long, help = "Process this many seconds")]
    duration: Option<f64>,

    #[arg(long, help = "Split output into chunks of this duration")]
    chunk_duration: Option<f64>,
}

#[derive(Parser, Debug)]
#[command(arg_required_else_help = true)]
struct BatchArgs {
    #[arg(long, help = "Root of LBNL event library")]
    input_dir: String,

    #[arg(long, help = "Output directory for .c37 files")]
    output_dir: String,

    #[arg(long, default_value = "polar", help = "Phasor notation (polar|rect)")]
    format: String,

    #[arg(
        long,
        default_value = "float32",
        help = "Data encoding (float32|int16)"
    )]
    encoding: String,
}

#[derive(Parser, Debug)]
#[command(arg_required_else_help = true)]
struct CorpusArgs {
    #[arg(long, help = "Output directory for corpus files")]
    output_dir: String,

    #[arg(
        long,
        default_value = "42",
        help = "Random seed for deterministic corpus"
    )]
    seed: u64,

    #[arg(
        long,
        default_value = "medium",
        help = "Corpus size: small|medium|large"
    )]
    preset: String,
}

#[derive(Parser, Debug)]
#[command(arg_required_else_help = true)]
struct GenerateArgs {
    #[arg(long, help = "Output C37.118 binary file")]
    output: String,

    #[arg(long, default_value = "60", help = "Duration in seconds")]
    duration: f64,

    #[arg(
        long,
        default_value = "120",
        help = "Reporting rate (fps, negative = seconds per frame)"
    )]
    rate: i16,

    #[arg(
        long,
        default_value = "1",
        help = "Config count (CFGCNT) in config frame"
    )]
    config_count: u16,

    #[arg(
        long,
        default_value = "float32",
        help = "Default data encoding (float32|int16)"
    )]
    encoding: String,

    #[arg(
        long,
        help = "Phasor encoding override (float32|int16). Defaults to --encoding if not specified"
    )]
    phasor_encoding: Option<String>,

    #[arg(
        long,
        help = "Analog encoding override (float32|int16). Defaults to --encoding if not specified"
    )]
    analog_encoding: Option<String>,

    #[arg(
        long,
        help = "Frequency encoding override (float32|int16). Defaults to --encoding if not specified"
    )]
    freq_encoding: Option<String>,

    #[arg(
        long,
        default_value = "7200",
        help = "Base line-to-neutral voltage (Vrms)"
    )]
    voltage_ln: f32,

    #[arg(long, default_value = "300", help = "Base current (Arms)")]
    current: f32,

    #[arg(long, help = "Inject a voltage sag event at midpoint")]
    inject_sag: bool,

    #[arg(long, help = "Comma-separated scenario names (e.g., sag,swell)")]
    scenario: Option<String>,

    #[arg(long, help = "Random seed for deterministic output")]
    seed: Option<u64>,

    #[arg(long, default_value = "SYNTH-PMU", help = "Station name")]
    station_name: String,

    #[arg(
        long,
        default_value = "8",
        help = "Number of phasors to generate (1-16)"
    )]
    phasor_count: usize,

    #[arg(
        long,
        default_value = "60",
        help = "Nominal grid frequency (≤55 Hz = Hz50, >55 Hz = Hz60)"
    )]
    nominal_freq: f32,

    #[arg(long, default_value = "polar", help = "Phasor notation (polar|rect)")]
    notation: String,

    #[arg(
        long,
        default_value = "0",
        help = "Number of generic analog channels to generate"
    )]
    analog_count: usize,

    #[arg(
        long,
        value_enum,
        help = "Analog preset (e.g., 'substation' for 4 realistic channels)"
    )]
    analog_preset: Option<AnalogPreset>,

    #[arg(
        long,
        default_value = "0",
        help = "Number of generic digital words to generate (16 channels each)"
    )]
    digital_count: usize,

    #[arg(
        long,
        value_enum,
        help = "Digital preset (e.g., 'breaker' for breaker/recloser status)"
    )]
    digital_preset: Option<DigitalPreset>,

    #[arg(long, default_value = "1", help = "Number of PMUs to generate (1-256)")]
    pmu_count: usize,

    #[arg(
        long,
        help = "Re-emit CFG-2 every N seconds mid-stream (e.g., 10.0). Omit for no retransmission"
    )]
    cfg2_interval: Option<f64>,

    #[arg(
        long,
        default_value = "1000000",
        help = "TIME_BASE for FRACSEC encoding (1-16777215, e.g. 1000000 or 1048576)"
    )]
    time_base: u32,

    #[arg(long, help = "Prepend HDR frame with this ASCII station description")]
    header_text: Option<String>,

    #[arg(long, help = "Prepend CFG-1 capabilities frame before CFG-2")]
    include_cfg1: bool,

    #[arg(long, help = "Include CFG-3 extended config frame after CFG-2")]
    include_cfg3: bool,

    #[arg(long, help = "Wrap data with CMD TurnOnData/TurnOffData frames")]
    include_commands: bool,
}

#[derive(Parser, Debug)]
#[command(arg_required_else_help = true)]
struct InspectArgs {
    #[arg(long, help = "Input C37.118 binary file")]
    input: String,

    #[arg(long, help = "Print hex bytes of each frame")]
    hexdump: bool,

    #[arg(long, help = "Limit number of frames to display")]
    max_frames: Option<usize>,

    #[arg(long, help = "Export parsed data frames as CSV")]
    csv: Option<String>,
}

#[derive(Parser, Debug)]
#[command(arg_required_else_help = true)]
struct VerifyArgs {
    #[arg(long, help = "Original .c37 file (pre-compression)")]
    original: String,

    #[arg(long, help = "Decompressed .c37 file (post-decompression)")]
    decompressed: String,

    #[arg(long, help = "Compressed file (optional, for ratio calculation)")]
    compressed: Option<String>,

    #[arg(
        long,
        default_value = "exact",
        help = "Verification mode (exact|lossy)"
    )]
    mode: String,

    #[arg(
        long,
        default_value = "0.01",
        help = "Magnitude tolerance for lossy mode"
    )]
    mag_tolerance: f32,

    #[arg(
        long,
        default_value = "0.001",
        help = "Angle tolerance in radians for lossy mode"
    )]
    angle_tolerance: f32,

    #[arg(
        long,
        default_value = "0.001",
        help = "Frequency tolerance in Hz for lossy mode"
    )]
    freq_tolerance: f32,

    #[arg(long, help = "Output report as JSON")]
    json: bool,
}

fn main() {
    let args = Args::parse();

    match args.command {
        Commands::Batch(opts) => {
            let polar = opts.format.to_lowercase() != "rect";
            let data_type = parse_encoding(&opts.encoding);
            let result =
                upmu_dataframes::cli::batch::run(upmu_dataframes::cli::batch::BatchOptions {
                    input_dir: opts.input_dir,
                    output_dir: opts.output_dir,
                    polar,
                    data_type,
                });

            match result {
                Ok(_) => {}
                Err(e) => {
                    eprintln!("Error: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Convert(opts) => {
            let polar = opts.format.to_lowercase() != "rect";
            let data_type = parse_encoding(&opts.encoding);
            let result =
                upmu_dataframes::cli::convert::run(upmu_dataframes::cli::convert::ConvertOptions {
                    input: opts.input,
                    output: opts.output,
                    station_name: opts.station_name,
                    idcode: opts.idcode,
                    polar,
                    data_type,
                    data_rate: opts.data_rate,
                });

            match result {
                Ok(summary) => {
                    upmu_dataframes::cli::convert::print_summary(&summary);
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Corpus(opts) => {
            let preset = match opts.preset.parse() {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("Error: {}", e);
                    std::process::exit(1);
                }
            };
            let result =
                upmu_dataframes::cli::corpus::run(upmu_dataframes::cli::corpus::CorpusOptions {
                    output_dir: opts.output_dir,
                    seed: opts.seed,
                    preset,
                });

            match result {
                Ok(summary) => {
                    upmu_dataframes::cli::corpus::print_summary(&summary, preset);
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::DownloadArchive(opts) => {
            let channel_set =
                match upmu_dataframes::cli::download_archive::parse_channel_set(&opts.channels) {
                    Ok(cs) => cs,
                    Err(e) => {
                        eprintln!("Error: {}", e);
                        std::process::exit(1);
                    }
                };

            let result = upmu_dataframes::cli::download_archive::run(
                upmu_dataframes::cli::download_archive::DownloadArchiveOptions {
                    output_dir: opts.output_dir,
                    location: opts.location,
                    channels: channel_set,
                    force: opts.force,
                },
            );

            match result {
                Ok(summary) => {
                    upmu_dataframes::cli::download_archive::print_summary(&summary);
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::ImportArchive(opts) => {
            let polar = opts.format.to_lowercase() != "rect";
            let data_type = parse_encoding(&opts.encoding);

            let result = upmu_dataframes::cli::import_archive::run(
                upmu_dataframes::cli::import_archive::ImportArchiveOptions {
                    input_dir: opts.input_dir,
                    output: opts.output,
                    location: opts.location,
                    prefix: opts.prefix,
                    station_name: opts.station_name,
                    idcode: opts.idcode,
                    polar,
                    data_type,
                    data_rate: opts.data_rate,
                    offset_secs: opts.offset,
                    duration_secs: opts.duration,
                    chunk_duration_secs: opts.chunk_duration,
                },
            );

            match result {
                Ok(summary) => {
                    upmu_dataframes::cli::import_archive::print_summary(&summary);
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Generate(opts) => {
            let encoding = parse_encoding(&opts.encoding);
            let phasor_encoding = opts.phasor_encoding.as_ref().map(|s| parse_encoding(s));
            let analog_encoding = opts.analog_encoding.as_ref().map(|s| parse_encoding(s));
            let freq_encoding = opts.freq_encoding.as_ref().map(|s| parse_encoding(s));
            let phasor_notation = parse_notation(&opts.notation);
            let result = upmu_dataframes::cli::generate::run(
                upmu_dataframes::cli::generate::GenerateOptions {
                    output: opts.output,
                    duration: opts.duration,
                    rate: opts.rate,
                    config_count: opts.config_count,
                    encoding,
                    phasor_encoding,
                    analog_encoding,
                    freq_encoding,
                    phasor_notation,
                    voltage_ln: opts.voltage_ln,
                    current: opts.current,
                    inject_sag: opts.inject_sag,
                    scenario: opts.scenario,
                    seed: opts.seed,
                    station_name: opts.station_name,
                    phasor_count: opts.phasor_count,
                    nominal_freq: opts.nominal_freq,
                    analog_count: opts.analog_count,
                    analog_preset: opts.analog_preset,
                    digital_count: opts.digital_count,
                    digital_preset: opts.digital_preset,
                    pmu_count: opts.pmu_count,
                    cfg2_interval: opts.cfg2_interval,
                    time_base: opts.time_base,
                    header_text: opts.header_text,
                    include_cfg1: opts.include_cfg1,
                    include_cfg3: opts.include_cfg3,
                    include_commands: opts.include_commands,
                },
            );

            match result {
                Ok(summary) => {
                    upmu_dataframes::cli::generate::print_summary(&summary);
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Inspect(opts) => {
            let result =
                upmu_dataframes::cli::inspect::run(upmu_dataframes::cli::inspect::InspectOptions {
                    input: opts.input,
                    hexdump: opts.hexdump,
                    max_frames: opts.max_frames,
                    csv: opts.csv,
                });

            match result {
                Ok(summary) => {
                    upmu_dataframes::cli::inspect::print_inspect_summary(&summary);
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Verify(opts) => {
            let result =
                upmu_dataframes::cli::verify::run(upmu_dataframes::cli::verify::VerifyOptions {
                    original: opts.original,
                    decompressed: opts.decompressed,
                    compressed: opts.compressed,
                    mode: opts.mode,
                    mag_tolerance: opts.mag_tolerance,
                    angle_tolerance: opts.angle_tolerance,
                    freq_tolerance: opts.freq_tolerance,
                    json: opts.json,
                });

            match result {
                Ok(_) => {}
                Err(e) => {
                    eprintln!("Error: {}", e);
                    std::process::exit(1);
                }
            }
        }
    }
}
