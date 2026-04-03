use crate::c37118::error::C37Error;
use crate::c37118::parser::{
    CRC_SIZE, HEADER_SIZE, ParsedCfg2, ParsedDataFrame, parse_stream_with_stats,
};
use crate::c37118::types::phasor::PhasorData;
use crate::c37118::types::protocol::FrameType;
use std::fs::File;
use std::io::{BufWriter, Write};

/// Minimum valid frame size: header + CRC.
const MIN_FRAME_SIZE: usize = HEADER_SIZE + CRC_SIZE;

#[derive(Debug, thiserror::Error)]
pub enum InspectError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Parse error: {0}")]
    Parse(#[from] C37Error),
}

/// Options for the inspect CLI command.
#[derive(Debug, Default)]
pub struct InspectOptions {
    pub input: String,
    pub hexdump: bool,
    pub max_frames: Option<usize>,
    pub csv: Option<String>,
}

pub fn run(options: InspectOptions) -> Result<InspectSummary, InspectError> {
    let data = std::fs::read(&options.input)?;
    let (cfg, data_frames, stats) = parse_stream_with_stats(&data)?;

    if options.hexdump {
        print_hexdump(&data, options.max_frames);
    } else {
        print_summary(&cfg, &data_frames, &stats, options.max_frames);
    }

    if let Some(csv_path) = options.csv {
        write_csv(&csv_path, &cfg, &data_frames)?;
    }

    Ok(InspectSummary {
        cfg1_count: stats.cfg1_count,
        cfg2_count: stats.cfg2_count,
        cfg3_count: stats.cfg3_count,
        data_frame_count: stats.data_frame_count,
        header_count: stats.header_count,
        command_count: stats.command_count,
    })
}

/// Summary of parsed C37.118 binary data.
#[derive(Debug)]
pub struct InspectSummary {
    pub cfg1_count: usize,
    pub cfg2_count: usize,
    pub cfg3_count: usize,
    pub data_frame_count: usize,
    pub header_count: usize,
    pub command_count: usize,
}

fn print_hexdump(data: &[u8], max_frames: Option<usize>) {
    let mut offset = 0;
    let mut frame_num = 0;
    let limit = max_frames.unwrap_or(usize::MAX);

    while offset < data.len() && frame_num < limit {
        if data.len() - offset < 4 {
            break;
        }
        let framesize = u16::from_be_bytes([data[offset + 2], data[offset + 3]]) as usize;
        if framesize == 0 || framesize > data.len() - offset || framesize < MIN_FRAME_SIZE {
            break;
        }

        let frame_end = (offset + framesize).min(data.len());
        println!("\n--- Frame {} ({} bytes) ---", frame_num + 1, framesize);

        let mut line_offset = offset;
        while line_offset < frame_end {
            let chunk_end = (line_offset + 16).min(frame_end);
            let chunk = &data[line_offset..chunk_end];

            print!("{:08x}  ", line_offset);
            for (i, byte) in chunk.iter().enumerate() {
                print!("{:02x} ", byte);
                if i == 7 {
                    print!(" ");
                }
            }
            if chunk.len() < 16 {
                for _ in chunk.len()..16 {
                    print!("   ");
                }
                if chunk.len() <= 8 {
                    print!(" ");
                }
            }
            print!(" |");
            for byte in chunk {
                let c = *byte as char;
                if c.is_ascii_graphic() {
                    print!("{}", c);
                } else {
                    print!(".");
                }
            }
            println!("|");

            line_offset = chunk_end;
        }

        let sync_byte = data[offset];
        let frame_type_byte = data[offset + 1];
        let frame_type_val = (frame_type_byte >> 4) & 0x0F;
        let frame_type = FrameType::from_u8(frame_type_val);
        println!(
            "  Sync: 0x{:02x}{:02x}, Type: {:?}, ID: {}, SOC: {}",
            sync_byte,
            frame_type_byte,
            frame_type,
            u16::from_be_bytes([data[offset + 4], data[offset + 5]]),
            u32::from_be_bytes([
                data[offset + 6],
                data[offset + 7],
                data[offset + 8],
                data[offset + 9]
            ])
        );

        let computed_crc = crate::c37118::common::compute_crc(&data[offset..frame_end]);
        if computed_crc == 0 {
            println!("  CRC: OK");
        } else {
            println!("  CRC: FAILED (residue: 0x{:04x})", computed_crc);
        }

        offset = frame_end;
        frame_num += 1;
    }
}

fn format_stat_word(stat: &crate::c37118::types::status::StatWord) -> String {
    use crate::c37118::types::status::{DataError, TriggerReason};

    let sync = if stat.pmu_sync() { "Sync" } else { "Unsync" };
    let data_err = match stat.data_error() {
        DataError::Good => "Good",
        DataError::PmuError => "PmuErr",
        DataError::TestMode => "Test",
        DataError::PmuErrorNoData => "NoData",
    };
    let trig = if stat.trigger_detected() {
        if let Some(reason) = stat.trigger_reason() {
            match reason {
                TriggerReason::Manual => "Trig:Man",
                TriggerReason::MagnitudeLow => "Trig:Low",
                TriggerReason::MagnitudeHigh => "Trig:High",
                TriggerReason::PhaseAngleDiff => "Trig:Ang",
                TriggerReason::FreqHighLow => "Trig:Freq",
                TriggerReason::DfDtHigh => "Trig:dFdt",
                TriggerReason::Reserved6 => "Trig:R6",
                TriggerReason::Digital => "Trig:Dig",
            }
        } else {
            "Trig"
        }
    } else {
        ""
    };
    let cfg_chg = if stat.config_change() { "CfgChg" } else { "" };
    let data_mod = if stat.data_modified() { "DataMod" } else { "" };

    let mut parts = vec![sync, data_err];
    if !trig.is_empty() {
        parts.push(trig);
    }
    if !cfg_chg.is_empty() {
        parts.push(cfg_chg);
    }
    if !data_mod.is_empty() {
        parts.push(data_mod);
    }

    parts.join(",")
}

fn format_time_quality(fracsec: u32) -> String {
    let time_quality = (fracsec >> 24) as u8;
    if time_quality == 0 {
        return "OK".to_string();
    }
    let tq_indicator = (time_quality >> 4) & 0x0F;
    let leap_pending = (time_quality & 0x02) != 0;
    let leap_occurred = (time_quality & 0x01) != 0;

    let indicator = match tq_indicator {
        0 => "Locked",
        1 => "Holdover",
        2 => "Freerun",
        3 => "Invalid",
        _ => "Unknown",
    };

    let mut parts = vec![indicator.to_string()];
    if leap_pending {
        parts.push(" LeapPend".to_string());
    }
    if leap_occurred {
        parts.push(" LeapDone".to_string());
    }
    parts.join("")
}

fn print_summary(
    cfg: &ParsedCfg2,
    data_frames: &[ParsedDataFrame],
    stats: &crate::c37118::parser::ParseStats,
    max_frames: Option<usize>,
) {
    println!("=== C37.118 Binary File Inspection ===\n");
    println!("Configuration Frame (CFG-2):");
    println!("  ID Code: {}", cfg.idcode);
    println!("  Time Base: {} us", cfg.time_base);
    println!("  Data Rate: {} fps", cfg.data_rate);
    println!("  PMU Count: {}", cfg.pmu_configs.len());

    if cfg.pmu_configs.len() > 1 {
        println!(
            "  Stations: {}",
            cfg.pmu_configs
                .iter()
                .map(|p| p.stn.clone())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }

    if let Some(pmu) = cfg.pmu_configs.first() {
        println!("  First PMU Station: {}", pmu.stn);
        println!("  Phasor Count: {}", pmu.phasor_names.len());
        println!("  Analog Count: {}", pmu.analog_names.len());
        println!("  Digital Count: {}", pmu.digital_count);
        println!("  Format: {:?}", pmu.format_flags.phasor_notation);
        if !pmu.analog_names.is_empty() {
            println!("  Analog Names: {}", pmu.analog_names.join(", "));
        }
    }

    println!("\nStatistics:");
    println!("  CFG-1 frames: {}", stats.cfg1_count);
    println!("  CFG-2 frames: {}", stats.cfg2_count);
    println!("  CFG-3 frames: {}", stats.cfg3_count);
    println!("  Data frames: {}", stats.data_frame_count);
    println!("  Header frames: {}", stats.header_count);
    println!("  Command frames: {}", stats.command_count);

    let limit = max_frames.unwrap_or(data_frames.len());
    let pmu_count = data_frames.first().map(|df| df.pmu_data.len()).unwrap_or(1);

    if pmu_count > 1 {
        println!("\n  ⚠ Multi-PMU stream detected: {} PMUs", pmu_count);
        println!("  Note: Displaying PMU 0 data only. Use CSV export for all PMU data.");
    }

    println!(
        "\nData Frames (showing first {}):",
        limit.min(data_frames.len())
    );

    let analog_count = data_frames
        .first()
        .and_then(|df| df.pmu_data.first())
        .map(|p| p.analogs.len())
        .unwrap_or(0);

    let digital_count = data_frames
        .first()
        .and_then(|df| df.pmu_data.first())
        .map(|p| p.digitals.len())
        .unwrap_or(0);

    if analog_count > 0 || digital_count > 0 {
        let analog_names: Vec<String> = cfg
            .pmu_configs
            .first()
            .map(|p| p.analog_names.clone())
            .unwrap_or_default();

        print!(
            "{:>6} {:>10} {:>12} {:>12} {:>6} {:>20}",
            "Frame", "SOC", "FracSec", "TimeQual", "#Phas", "StatWord"
        );
        for name in &analog_names {
            print!(" {:>12}", &name[..name.len().min(12)]);
        }
        print!(" {:>8}", "Freq");
        print!(" {:>8}", "ROCOF");
        if digital_count > 0 {
            print!(" {:>10}", "Digitals");
        }
        println!();

        let mut sep_len =
            6 + 1 + 10 + 1 + 12 + 1 + 12 + 1 + 6 + 1 + 20 + (analog_count * 13) + 8 + 8;
        if digital_count > 0 {
            sep_len += 1 + 10;
        }
        println!("{}", "-".repeat(sep_len.min(160)));

        for (i, df) in data_frames.iter().take(limit).enumerate() {
            let pmu = df.pmu_data.first();
            let phasor_count = pmu.map(|p| p.phasors.len()).unwrap_or(0);
            let freq = pmu.map(|p| p.freq_deviation).unwrap_or(0.0);
            let dfreq = pmu.map(|p| p.dfreq).unwrap_or(0.0);
            let stat_str = pmu.map(|p| format_stat_word(&p.stat)).unwrap_or_default();
            let time_qual = format_time_quality(df.fracsec);

            print!(
                "{:>6} {:>10} {:>12} {:>12} {:>6} {:>20}",
                i + 1,
                df.soc,
                df.fracsec,
                &time_qual[..time_qual.len().min(12)],
                phasor_count,
                &stat_str[..stat_str.len().min(20)]
            );

            if let Some(p) = pmu {
                for (j, analog_val) in p.analogs.iter().enumerate() {
                    if j < analog_names.len() {
                        print!(" {:>12.2}", analog_val);
                    }
                }
                for _j in p.analogs.len()..analog_count {
                    print!(" {:>12}", "");
                }
            } else {
                for _j in 0..analog_count {
                    print!(" {:>12}", "");
                }
            }

            print!(" {:>8.3}", freq);
            print!(" {:>8.3}", dfreq);
            if digital_count > 0 {
                if let Some(p) = pmu {
                    let digital_str = p
                        .digitals
                        .iter()
                        .map(|w| format!("{:04X}", w))
                        .collect::<Vec<_>>()
                        .join(",");
                    print!(" {:>10}", &digital_str[..digital_str.len().min(10)]);
                } else {
                    print!(" {:>10}", "");
                }
            }
            println!();
        }
    } else if digital_count > 0 {
        println!(
            "{:>6} {:>10} {:>12} {:>12} {:>8} {:>20} {:>10} {:>8} {:>10}",
            "Frame",
            "SOC",
            "FracSec",
            "TimeQual",
            "#Phasors",
            "StatWord",
            "Freq(Hz)",
            "ROCOF",
            "Digitals"
        );
        println!("{}", "-".repeat(120));

        for (i, df) in data_frames.iter().take(limit).enumerate() {
            let pmu = df.pmu_data.first();
            let phasor_count = pmu.map(|p| p.phasors.len()).unwrap_or(0);
            let freq = pmu.map(|p| p.freq_deviation).unwrap_or(0.0);
            let dfreq = pmu.map(|p| p.dfreq).unwrap_or(0.0);
            let stat_str = pmu.map(|p| format_stat_word(&p.stat)).unwrap_or_default();
            let digital_str = pmu
                .map(|p| {
                    p.digitals
                        .iter()
                        .map(|w| format!("{:04X}", w))
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .unwrap_or_default();
            let time_qual = format_time_quality(df.fracsec);

            println!(
                "{:>6} {:>10} {:>12} {:>12} {:>8} {:>20} {:>10.2} {:>8.3} {:>10}",
                i + 1,
                df.soc,
                df.fracsec,
                &time_qual[..time_qual.len().min(12)],
                phasor_count,
                &stat_str[..stat_str.len().min(20)],
                freq,
                dfreq,
                &digital_str[..digital_str.len().min(10)]
            );
        }
    } else {
        println!(
            "{:>6} {:>10} {:>12} {:>12} {:>8} {:>20} {:>10} {:>8}",
            "Frame", "SOC", "FracSec", "TimeQual", "#Phasors", "StatWord", "Freq(Hz)", "ROCOF"
        );
        println!("{}", "-".repeat(110));

        for (i, df) in data_frames.iter().take(limit).enumerate() {
            let pmu = df.pmu_data.first();
            let phasor_count = pmu.map(|p| p.phasors.len()).unwrap_or(0);
            let freq = pmu.map(|p| p.freq_deviation).unwrap_or(0.0);
            let dfreq = pmu.map(|p| p.dfreq).unwrap_or(0.0);
            let stat_str = pmu.map(|p| format_stat_word(&p.stat)).unwrap_or_default();
            let time_qual = format_time_quality(df.fracsec);

            println!(
                "{:>6} {:>10} {:>12} {:>12} {:>8} {:>20} {:>10.2} {:>8.3}",
                i + 1,
                df.soc,
                df.fracsec,
                &time_qual[..time_qual.len().min(12)],
                phasor_count,
                &stat_str[..stat_str.len().min(20)],
                freq,
                dfreq
            );
        }
    }
}

fn write_csv(
    path: &str,
    cfg: &ParsedCfg2,
    data_frames: &[ParsedDataFrame],
) -> Result<(), InspectError> {
    let file = File::create(path)?;
    let mut writer = BufWriter::new(file);

    let pmu_count = cfg.pmu_configs.len();

    if pmu_count > 1 {
        writeln!(writer, "# Multi-PMU export: {} PMUs detected", pmu_count)?;
        for (pmu_idx, pmu_cfg) in cfg.pmu_configs.iter().enumerate() {
            writeln!(
                writer,
                "# PMU{}: {} (ID: {})",
                pmu_idx, pmu_cfg.stn, pmu_cfg.idcode
            )?;
        }
    }

    let pmu_cfg = cfg.pmu_configs.first();
    let phasor_names: Vec<String> = pmu_cfg.map(|p| p.phasor_names.clone()).unwrap_or_default();

    let header = if pmu_count > 1 {
        let mut cols = vec![
            "frame".to_string(),
            "pmu_idx".to_string(),
            "soc".to_string(),
            "fracsec".to_string(),
        ];
        for name in &phasor_names {
            cols.push(format!("{}_mag", name));
            cols.push(format!("{}_ang", name));
        }
        cols.push("freq".to_string());
        cols.push("dfreq".to_string());
        cols.join(",")
    } else {
        format!(
            "timestamp,soc,fracsec,{},freq,dfreq",
            phasor_names
                .iter()
                .map(|n| format!("{}_mag,{}_ang", n, n))
                .collect::<Vec<_>>()
                .join(",")
        )
    };
    writeln!(writer, "{}", header)?;

    for (frame_idx, df) in data_frames.iter().enumerate() {
        for (pmu_idx, pmu) in df.pmu_data.iter().enumerate() {
            let mut phasor_values: Vec<String> = Vec::new();

            for phasor in &pmu.phasors {
                match phasor {
                    PhasorData::Polar(p) => {
                        phasor_values.push(format!("{:.4}", p.magnitude));
                        phasor_values.push(format!("{:.6}", p.angle_rad));
                    }
                    PhasorData::Rectangular(r) => {
                        phasor_values.push(format!("{:.4}", r.real));
                        phasor_values.push(format!("{:.4}", r.imaginary));
                    }
                }
            }

            if pmu_count > 1 {
                writeln!(
                    writer,
                    "{},{},{},{},{},{:.4},{:.6}",
                    frame_idx + 1,
                    pmu_idx,
                    df.soc,
                    df.fracsec,
                    phasor_values.join(","),
                    pmu.freq_deviation,
                    pmu.dfreq
                )?;
            } else {
                let frac_count = (df.fracsec & 0x00FFFFFF) as f64;
                let timestamp = df.soc as f64 + frac_count / cfg.time_base as f64;
                writeln!(
                    writer,
                    "{},{},{},{},{:.4},{:.6}",
                    timestamp,
                    df.soc,
                    df.fracsec,
                    phasor_values.join(","),
                    pmu.freq_deviation,
                    pmu.dfreq
                )?;
            }
        }
    }

    writer.flush()?;
    println!("\nCSV exported to: {} ({} PMUs)", path, pmu_count);

    Ok(())
}

pub fn print_inspect_summary(summary: &InspectSummary) {
    println!("\n=== Parse Summary ===");
    println!("CFG-1 frames: {}", summary.cfg1_count);
    println!("CFG-2 frames: {}", summary.cfg2_count);
    println!("CFG-3 frames: {}", summary.cfg3_count);
    println!("Data frames:  {}", summary.data_frame_count);
    println!("Header frames: {}", summary.header_count);
    println!("Command frames: {}", summary.command_count);
}
