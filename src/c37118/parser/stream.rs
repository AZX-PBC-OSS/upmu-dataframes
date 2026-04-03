use crate::c37118::error::C37Error;
use crate::c37118::parser::cfg3_frame::{ParsedCfg3, parse_config_frame3};
use crate::c37118::parser::command_frame::{ParsedCommandFrame, parse_command_frame};
use crate::c37118::parser::common::{CRC_SIZE, HEADER_SIZE, parse_sync_word, split_frame};
use crate::c37118::parser::config_frame::{ParsedCfg1, ParsedCfg2, parse_config_frame};
use crate::c37118::parser::data_frame::{ParsedDataFrame, parse_data_frame};
use crate::c37118::parser::header_frame::{ParsedHeaderFrame, parse_header_frame};
use crate::c37118::types::protocol::FrameType;

/// A parsed frame from a C37.118.2 binary stream.
#[derive(Debug, Clone)]
pub enum ParsedFrame {
    /// Configuration frame 1 (capabilities)
    Cfg1(ParsedCfg1),
    /// Configuration frame 2 (operating configuration)
    Cfg2(ParsedCfg2),
    /// Configuration frame 3 (extended, TLV-based)
    Cfg3(ParsedCfg3),
    /// Data frame
    Data(ParsedDataFrame),
    /// Header frame (ASCII text)
    Header(ParsedHeaderFrame),
    /// Command frame
    Command(ParsedCommandFrame),
}

/// Statistics from parsing a C37.118.2 binary stream.
#[derive(Debug, Default)]
pub struct ParseStats {
    pub cfg1_count: usize,
    pub cfg2_count: usize,
    pub cfg3_count: usize,
    pub data_frame_count: usize,
    pub header_count: usize,
    pub command_count: usize,
}

/// Parse a mixed C37.118.2 binary stream, extracting the last CFG-2 and all data frames.
///
/// CFG-1, CFG-3, Header, and Command frames are silently skipped; they do not
/// affect data frame parsing. Returns an error if no CFG-2 is found before data frames.
pub fn parse_stream(data: &[u8]) -> Result<(ParsedCfg2, Vec<ParsedDataFrame>), C37Error> {
    let mut remaining = data;
    let mut cfg: Option<ParsedCfg2> = None;
    let mut data_frames = Vec::new();

    while !remaining.is_empty() {
        match split_frame(remaining) {
            Ok((frame, rest)) => match parse_sync_word(frame) {
                Ok((frame_type, _)) => {
                    match frame_type {
                        FrameType::Cfg2 => {
                            match parse_config_frame(frame, FrameType::Cfg2, "CFG-2") {
                                Ok(parsed_cfg) => {
                                    cfg = Some(parsed_cfg);
                                }
                                Err(e) => {
                                    return Err(C37Error::ParseError {
                                        offset: data.len() - remaining.len(),
                                        message: format!("CFG-2 parse error: {}", e),
                                    });
                                }
                            }
                        }
                        FrameType::Data => {
                            if let Some(ref cfg) = cfg {
                                match parse_data_frame(frame, cfg) {
                                    Ok(parsed_df) => {
                                        data_frames.push(parsed_df);
                                    }
                                    Err(e) => {
                                        return Err(C37Error::ParseError {
                                            offset: data.len() - remaining.len(),
                                            message: format!("Data frame parse error: {}", e),
                                        });
                                    }
                                }
                            } else {
                                return Err(C37Error::ParseError {
                                    offset: data.len() - remaining.len(),
                                    message: "Data frame before CFG-2".to_string(),
                                });
                            }
                        }
                        // CFG-1, CFG-3, Header, Command are informational; skip for stream parsing
                        FrameType::Cfg1
                        | FrameType::Cfg3
                        | FrameType::Header
                        | FrameType::Command => {}
                    }
                    remaining = rest;
                }
                Err(e) => {
                    return Err(C37Error::ParseError {
                        offset: data.len() - remaining.len(),
                        message: format!("Sync word parse error: {}", e),
                    });
                }
            },
            Err(e) => {
                if remaining.len() < HEADER_SIZE + CRC_SIZE {
                    break;
                }
                return Err(C37Error::ParseError {
                    offset: data.len() - remaining.len(),
                    message: format!("Frame split error: {}", e),
                });
            }
        }
    }

    let cfg = cfg.ok_or(C37Error::MissingField("CFG-2"))?;

    Ok((cfg, data_frames))
}

/// Parse a stream, returning the last CFG-2, all data frames, and frame-type statistics.
///
/// CFG-1 and CFG-3 are counted but do not replace CFG-2 for data frame layout.
/// Header and Command frames are counted; their payload is discarded.
pub fn parse_stream_with_stats(
    data: &[u8],
) -> Result<(ParsedCfg2, Vec<ParsedDataFrame>, ParseStats), C37Error> {
    let mut stats = ParseStats::default();
    let mut remaining = data;
    let mut cfg: Option<ParsedCfg2> = None;
    let mut data_frames = Vec::new();
    let mut offset = 0;

    while !remaining.is_empty() {
        match split_frame(remaining) {
            Ok((frame, rest)) => match parse_sync_word(frame) {
                Ok((frame_type, _)) => {
                    // Each per-type parser calls validate_crc internally
                    match frame_type {
                        FrameType::Cfg1 => {
                            parse_config_frame(frame, FrameType::Cfg1, "CFG-1").map_err(|e| {
                                C37Error::ParseError {
                                    offset,
                                    message: format!("CFG-1 parse error: {}", e),
                                }
                            })?;
                            stats.cfg1_count += 1;
                        }
                        FrameType::Cfg2 => {
                            let parsed_cfg = parse_config_frame(frame, FrameType::Cfg2, "CFG-2")
                                .map_err(|e| C37Error::ParseError {
                                    offset,
                                    message: format!("CFG-2 parse error: {}", e),
                                })?;
                            cfg = Some(parsed_cfg);
                            stats.cfg2_count += 1;
                        }
                        FrameType::Cfg3 => {
                            parse_config_frame3(frame).map_err(|e| C37Error::ParseError {
                                offset,
                                message: format!("CFG-3 parse error: {}", e),
                            })?;
                            stats.cfg3_count += 1;
                        }
                        FrameType::Data => {
                            let Some(ref cfg) = cfg else {
                                return Err(C37Error::ParseError {
                                    offset,
                                    message: "Data frame before CFG-2".to_string(),
                                });
                            };
                            let parsed_df =
                                parse_data_frame(frame, cfg).map_err(|e| C37Error::ParseError {
                                    offset,
                                    message: format!("Data frame parse error: {}", e),
                                })?;
                            data_frames.push(parsed_df);
                            stats.data_frame_count += 1;
                        }
                        FrameType::Header => {
                            parse_header_frame(frame).map_err(|e| C37Error::ParseError {
                                offset,
                                message: format!("Header frame parse error: {}", e),
                            })?;
                            stats.header_count += 1;
                        }
                        FrameType::Command => {
                            parse_command_frame(frame).map_err(|e| C37Error::ParseError {
                                offset,
                                message: format!("Command frame parse error: {}", e),
                            })?;
                            stats.command_count += 1;
                        }
                    }
                    offset += frame.len();
                    remaining = rest;
                }
                Err(e) => {
                    return Err(C37Error::ParseError {
                        offset,
                        message: format!("Sync word parse error: {}", e),
                    });
                }
            },
            Err(_) => {
                break;
            }
        }
    }

    let cfg = cfg.ok_or(C37Error::MissingField("CFG-2"))?;

    Ok((cfg, data_frames, stats))
}

/// Parse all frames from a binary stream, returning typed `ParsedFrame` variants.
///
/// Data frames without a preceding CFG-2 return an error. All other frame types
/// are parsed independently.
pub fn parse_frames(data: &[u8]) -> Result<Vec<ParsedFrame>, C37Error> {
    let mut frames = Vec::new();
    let mut remaining = data;
    let mut cfg: Option<ParsedCfg2> = None;

    while !remaining.is_empty() {
        match split_frame(remaining) {
            Ok((frame, rest)) => match parse_sync_word(frame) {
                Ok((frame_type, _)) => {
                    match frame_type {
                        FrameType::Cfg1 => {
                            match parse_config_frame(frame, FrameType::Cfg1, "CFG-1") {
                                Ok(parsed) => {
                                    frames.push(ParsedFrame::Cfg1(parsed));
                                }
                                Err(e) => {
                                    return Err(C37Error::ParseError {
                                        offset: data.len() - remaining.len(),
                                        message: format!("CFG-1 parse error: {}", e),
                                    });
                                }
                            }
                        }
                        FrameType::Cfg2 => {
                            match parse_config_frame(frame, FrameType::Cfg2, "CFG-2") {
                                Ok(parsed) => {
                                    cfg = Some(parsed.clone());
                                    frames.push(ParsedFrame::Cfg2(parsed));
                                }
                                Err(e) => {
                                    return Err(C37Error::ParseError {
                                        offset: data.len() - remaining.len(),
                                        message: format!("CFG-2 parse error: {}", e),
                                    });
                                }
                            }
                        }
                        FrameType::Cfg3 => match parse_config_frame3(frame) {
                            Ok(parsed) => {
                                frames.push(ParsedFrame::Cfg3(parsed));
                            }
                            Err(e) => {
                                return Err(C37Error::ParseError {
                                    offset: data.len() - remaining.len(),
                                    message: format!("CFG-3 parse error: {}", e),
                                });
                            }
                        },
                        FrameType::Data => {
                            if let Some(ref cfg) = cfg {
                                match parse_data_frame(frame, cfg) {
                                    Ok(parsed) => {
                                        frames.push(ParsedFrame::Data(parsed));
                                    }
                                    Err(e) => {
                                        return Err(C37Error::ParseError {
                                            offset: data.len() - remaining.len(),
                                            message: format!("Data frame parse error: {}", e),
                                        });
                                    }
                                }
                            } else {
                                return Err(C37Error::ParseError {
                                    offset: data.len() - remaining.len(),
                                    message: "Data frame requires CFG-2 context".to_string(),
                                });
                            }
                        }
                        FrameType::Header => match parse_header_frame(frame) {
                            Ok(parsed) => {
                                frames.push(ParsedFrame::Header(parsed));
                            }
                            Err(e) => {
                                return Err(C37Error::ParseError {
                                    offset: data.len() - remaining.len(),
                                    message: format!("Header frame parse error: {}", e),
                                });
                            }
                        },
                        FrameType::Command => match parse_command_frame(frame) {
                            Ok(parsed) => {
                                frames.push(ParsedFrame::Command(parsed));
                            }
                            Err(e) => {
                                return Err(C37Error::ParseError {
                                    offset: data.len() - remaining.len(),
                                    message: format!("Command frame parse error: {}", e),
                                });
                            }
                        },
                    }
                    remaining = rest;
                }
                Err(e) => {
                    return Err(C37Error::ParseError {
                        offset: data.len() - remaining.len(),
                        message: format!("Sync word parse error: {}", e),
                    });
                }
            },
            Err(_) => {
                break;
            }
        }
    }

    Ok(frames)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::c37118::cfg3_frame::{Cfg3PmuConfig, ConfigFrame3, write_config_frame3};
    use crate::c37118::command_frame::{CommandCode, CommandFrame, write_command_frame};
    use crate::c37118::config_frame::write_config_frame;
    use crate::c37118::data_frame::{DataFrame, write_data_frame};
    use crate::c37118::header_frame::{HeaderFrame, write_header_frame};
    use crate::c37118::types::config::NominalFreq;
    use crate::c37118::types::format::{DataType, FormatFlags, PhasorNotation};
    use crate::c37118::types::protocol::FrameType;
    use crate::c37118::types::time::FracSec;
    use crate::test_helpers::pmu::{
        create_test_config_frame2 as make_test_cfg, create_test_pmu_data as make_test_pmu_data,
    };

    fn fracsec() -> FracSec {
        FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0)
    }

    #[test]
    fn test_parse_stream() {
        let cfg = make_test_cfg();
        let cfg_bin = write_config_frame(&cfg, FrameType::Cfg2, 1, 0, fracsec()).unwrap();

        let pmu_data = make_test_pmu_data();
        let df = DataFrame::new(vec![pmu_data.clone()]);
        let df_bin1 = write_data_frame(&df, &cfg, 1, 1, fracsec()).unwrap();
        let df_bin2 = write_data_frame(&df, &cfg, 1, 2, fracsec()).unwrap();

        let mut stream = Vec::new();
        stream.extend_from_slice(&cfg_bin);
        stream.extend_from_slice(&df_bin1);
        stream.extend_from_slice(&df_bin2);

        let (parsed_cfg, parsed_dfs) = parse_stream(&stream).unwrap();

        assert_eq!(parsed_cfg.idcode, 1);
        assert_eq!(parsed_dfs.len(), 2);
        assert_eq!(parsed_dfs[0].soc, 1);
        assert_eq!(parsed_dfs[1].soc, 2);
    }

    #[test]
    fn test_parse_stream_skips_non_cfg2_frames() {
        let cfg = make_test_cfg();
        let cfg2_bin = write_config_frame(&cfg, FrameType::Cfg2, 1, 0, fracsec()).unwrap();
        let hdr_bin = write_header_frame(
            &HeaderFrame {
                text: "hello".to_string(),
            },
            1,
            0,
            fracsec(),
        )
        .unwrap();
        let cmd_bin = write_command_frame(
            &CommandFrame {
                command: CommandCode::TurnOnData,
                extended_payload: None,
            },
            1,
            0,
            fracsec(),
        )
        .unwrap();
        let pmu_data = make_test_pmu_data();
        let df = DataFrame::new(vec![pmu_data]);
        let df_bin = write_data_frame(&df, &cfg, 1, 1, fracsec()).unwrap();

        let mut stream = Vec::new();
        stream.extend_from_slice(&hdr_bin);
        stream.extend_from_slice(&cfg2_bin);
        stream.extend_from_slice(&cmd_bin);
        stream.extend_from_slice(&df_bin);

        let (parsed_cfg, parsed_dfs) = parse_stream(&stream).unwrap();
        assert_eq!(parsed_cfg.idcode, 1);
        assert_eq!(parsed_dfs.len(), 1);
    }

    #[test]
    fn test_parse_stream_multiple_data_frames() {
        let cfg = make_test_cfg();
        let cfg_bin = write_config_frame(&cfg, FrameType::Cfg2, 1, 0, fracsec()).unwrap();
        let pmu_data = make_test_pmu_data();
        let df = DataFrame::new(vec![pmu_data]);

        let mut stream = Vec::new();
        stream.extend_from_slice(&cfg_bin);

        for i in 0..10 {
            let df_bin = write_data_frame(
                &df,
                &cfg,
                1,
                i,
                FracSec::new(crate::c37118::types::time::TimeQuality::new(0), i * 1000),
            )
            .unwrap();
            stream.extend_from_slice(&df_bin);
        }

        let (_parsed_cfg, parsed_dfs) = parse_stream(&stream).unwrap();
        assert_eq!(parsed_dfs.len(), 10);
    }

    #[test]
    fn test_parse_stream_missing_cfg() {
        let pmu_data = make_test_pmu_data();
        let df = DataFrame::new(vec![pmu_data]);
        let cfg = make_test_cfg();
        let df_bin = write_data_frame(&df, &cfg, 1, 0, fracsec()).unwrap();

        let result = parse_stream(&df_bin);
        assert!(matches!(result, Err(C37Error::ParseError { .. })));
    }

    #[test]
    fn test_parse_stream_with_stats() {
        let cfg = make_test_cfg();
        let cfg_bin = write_config_frame(&cfg, FrameType::Cfg2, 1, 0, fracsec()).unwrap();

        let pmu_data = make_test_pmu_data();
        let df = DataFrame::new(vec![pmu_data]);
        let df_bin = write_data_frame(&df, &cfg, 1, 1, fracsec()).unwrap();

        let mut stream = Vec::new();
        stream.extend_from_slice(&cfg_bin);
        stream.extend_from_slice(&df_bin);

        let (_parsed_cfg, parsed_dfs, stats) = parse_stream_with_stats(&stream).unwrap();

        assert_eq!(stats.cfg2_count, 1);
        assert_eq!(stats.data_frame_count, 1);
        assert_eq!(parsed_dfs.len(), 1);
    }

    #[test]
    fn test_parse_stream_with_stats_all_types() {
        let cfg = make_test_cfg();
        let cfg1_bin = write_config_frame(&cfg, FrameType::Cfg1, 1, 0, fracsec()).unwrap();
        let cfg2_bin = write_config_frame(&cfg, FrameType::Cfg2, 1, 0, fracsec()).unwrap();

        let pmu_cfg3 = Cfg3PmuConfig {
            stn: "TEST".to_string(),
            idcode: 1,
            format_flags: FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Float32,
                DataType::Float32,
                DataType::Float32,
            ),
            phasor_names: vec![],
            phasor_units: vec![],
            analog_names: vec![],
            analog_units: vec![],
            digital_count: 0,
            digital_units: vec![],
            nominal_freq: NominalFreq::Hz60,
            config_count: 1,
            extra_fields: vec![],
        };
        let cfg3 = ConfigFrame3 {
            time_base: 1_000_000,
            pmu_configs: vec![pmu_cfg3],
            data_rate: 60,
        };
        let cfg3_bin = write_config_frame3(&cfg3, 1, 0, fracsec()).unwrap();

        let hdr_bin = write_header_frame(
            &HeaderFrame {
                text: "hello".to_string(),
            },
            1,
            0,
            fracsec(),
        )
        .unwrap();
        let cmd_bin = write_command_frame(
            &CommandFrame {
                command: CommandCode::TurnOnData,
                extended_payload: None,
            },
            1,
            0,
            fracsec(),
        )
        .unwrap();

        let pmu_data = make_test_pmu_data();
        let df = DataFrame::new(vec![pmu_data]);
        let df_bin = write_data_frame(&df, &cfg, 1, 1, fracsec()).unwrap();

        let mut stream = Vec::new();
        stream.extend_from_slice(&hdr_bin);
        stream.extend_from_slice(&cfg1_bin);
        stream.extend_from_slice(&cfg2_bin);
        stream.extend_from_slice(&cfg3_bin);
        stream.extend_from_slice(&cmd_bin);
        stream.extend_from_slice(&df_bin);

        let (_, _, stats) = parse_stream_with_stats(&stream).unwrap();

        assert_eq!(stats.cfg1_count, 1);
        assert_eq!(stats.cfg2_count, 1);
        assert_eq!(stats.cfg3_count, 1);
        assert_eq!(stats.header_count, 1);
        assert_eq!(stats.command_count, 1);
        assert_eq!(stats.data_frame_count, 1);
    }

    #[test]
    fn test_parse_frames_all_types() {
        let cfg = make_test_cfg();
        let cfg1_bin = write_config_frame(&cfg, FrameType::Cfg1, 1, 0, fracsec()).unwrap();
        let cfg2_bin = write_config_frame(&cfg, FrameType::Cfg2, 1, 0, fracsec()).unwrap();

        let pmu_cfg3 = Cfg3PmuConfig {
            stn: "TEST".to_string(),
            idcode: 1,
            format_flags: FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Float32,
                DataType::Float32,
                DataType::Float32,
            ),
            phasor_names: vec![],
            phasor_units: vec![],
            analog_names: vec![],
            analog_units: vec![],
            digital_count: 0,
            digital_units: vec![],
            nominal_freq: NominalFreq::Hz60,
            config_count: 1,
            extra_fields: vec![],
        };
        let cfg3 = ConfigFrame3 {
            time_base: 1_000_000,
            pmu_configs: vec![pmu_cfg3],
            data_rate: 60,
        };
        let cfg3_bin = write_config_frame3(&cfg3, 1, 0, fracsec()).unwrap();

        let hdr_bin = write_header_frame(
            &HeaderFrame {
                text: "test hdr".to_string(),
            },
            1,
            0,
            fracsec(),
        )
        .unwrap();
        let cmd_bin = write_command_frame(
            &CommandFrame {
                command: CommandCode::SendCfg2,
                extended_payload: None,
            },
            1,
            0,
            fracsec(),
        )
        .unwrap();

        let pmu_data = make_test_pmu_data();
        let df = DataFrame::new(vec![pmu_data]);
        let df_bin = write_data_frame(&df, &cfg, 1, 1, fracsec()).unwrap();

        let mut stream = Vec::new();
        stream.extend_from_slice(&hdr_bin);
        stream.extend_from_slice(&cfg1_bin);
        stream.extend_from_slice(&cfg2_bin);
        stream.extend_from_slice(&cfg3_bin);
        stream.extend_from_slice(&cmd_bin);
        stream.extend_from_slice(&df_bin);

        let frames = parse_frames(&stream).unwrap();

        assert_eq!(frames.len(), 6);
        assert!(matches!(frames[0], ParsedFrame::Header(_)));
        assert!(matches!(frames[1], ParsedFrame::Cfg1(_)));
        assert!(matches!(frames[2], ParsedFrame::Cfg2(_)));
        assert!(matches!(frames[3], ParsedFrame::Cfg3(_)));
        assert!(matches!(frames[4], ParsedFrame::Command(_)));
        assert!(matches!(frames[5], ParsedFrame::Data(_)));
    }
}
