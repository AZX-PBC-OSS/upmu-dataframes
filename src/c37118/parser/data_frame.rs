use crate::c37118::error::C37Error;
use crate::c37118::parser::common::{parse_common_header, validate_crc};
use crate::c37118::parser::config_frame::ParsedCfg2;
use crate::c37118::parser::safe_read::SafeReader;
use crate::c37118::scales::{
    DFREQ_INT16_SCALE, FREQ_INT16_SCALE, PHASOR_INT16_SCALE_ANGLE, anunit_to_analog_scale,
    phunit_to_magnitude_scale,
};
use crate::c37118::types::config::PhUnit;
use crate::c37118::types::format::{DataType, PhasorNotation};
use crate::c37118::types::phasor::{PhasorData, PhasorPolar, PhasorRectangular};
use crate::c37118::types::protocol::FrameType;
use crate::c37118::types::status::StatWord;

#[derive(Debug, Clone)]
/// PMU data block parsed from a data frame.
pub struct ParsedPmuData {
    pub stat: StatWord,
    pub phasors: Vec<PhasorData>,
    pub freq_deviation: f32,
    pub dfreq: f32,
    pub analogs: Vec<f32>,
    pub digitals: Vec<u16>,
}

#[derive(Debug, Clone)]
/// Data frame parsed from binary C37.118 data.
pub struct ParsedDataFrame {
    pub pmu_data: Vec<ParsedPmuData>,
    pub idcode: u16,
    pub soc: u32,
    pub fracsec: u32,
}

fn read_phasors_polar_float(
    r: &mut SafeReader<'_>,
    count: usize,
) -> Result<Vec<PhasorData>, C37Error> {
    r.require(
        count
            .checked_mul(8)
            .ok_or(C37Error::FrameTooLarge(usize::MAX))?,
    )?;
    let mut phasors = Vec::with_capacity(count);
    for _ in 0..count {
        let magnitude = r.read_f32_be()?;
        let angle_rad = r.read_f32_be()?;
        phasors.push(PhasorData::Polar(PhasorPolar::new(magnitude, angle_rad)));
    }
    Ok(phasors)
}

fn read_phasors_polar_int16(
    r: &mut SafeReader<'_>,
    count: usize,
    phasor_units: &[PhUnit],
) -> Result<Vec<PhasorData>, C37Error> {
    r.require(
        count
            .checked_mul(4)
            .ok_or(C37Error::FrameTooLarge(usize::MAX))?,
    )?;
    let mut phasors = Vec::with_capacity(count);
    for phunit in phasor_units.iter().take(count) {
        let magnitude_raw = r.read_i16_be()?;
        let angle_raw = r.read_i16_be()?;
        let magnitude_scale = phunit_to_magnitude_scale(phunit.scale);
        let magnitude = magnitude_raw as f32 / magnitude_scale;
        let angle_rad = angle_raw as f32 / PHASOR_INT16_SCALE_ANGLE;
        phasors.push(PhasorData::Polar(PhasorPolar::new(magnitude, angle_rad)));
    }
    Ok(phasors)
}

fn read_phasors_rectangular_float(
    r: &mut SafeReader<'_>,
    count: usize,
) -> Result<Vec<PhasorData>, C37Error> {
    r.require(
        count
            .checked_mul(8)
            .ok_or(C37Error::FrameTooLarge(usize::MAX))?,
    )?;
    let mut phasors = Vec::with_capacity(count);
    for _ in 0..count {
        let real = r.read_f32_be()?;
        let imaginary = r.read_f32_be()?;
        phasors.push(PhasorData::Rectangular(PhasorRectangular::new(
            real, imaginary,
        )));
    }
    Ok(phasors)
}

fn read_phasors_rectangular_int16(
    r: &mut SafeReader<'_>,
    count: usize,
    phasor_units: &[PhUnit],
) -> Result<Vec<PhasorData>, C37Error> {
    r.require(
        count
            .checked_mul(4)
            .ok_or(C37Error::FrameTooLarge(usize::MAX))?,
    )?;
    let mut phasors = Vec::with_capacity(count);
    for phunit in phasor_units.iter().take(count) {
        let real_raw = r.read_i16_be()?;
        let imaginary_raw = r.read_i16_be()?;
        let magnitude_scale = phunit_to_magnitude_scale(phunit.scale);
        let real = real_raw as f32 / magnitude_scale;
        let imaginary = imaginary_raw as f32 / magnitude_scale;
        phasors.push(PhasorData::Rectangular(PhasorRectangular::new(
            real, imaginary,
        )));
    }
    Ok(phasors)
}

fn read_phasors(
    r: &mut SafeReader<'_>,
    count: usize,
    phasor_units: &[PhUnit],
    notation: PhasorNotation,
    dtype: DataType,
) -> Result<Vec<PhasorData>, C37Error> {
    match (notation, dtype) {
        (PhasorNotation::Polar, DataType::Float32) => read_phasors_polar_float(r, count),
        (PhasorNotation::Polar, DataType::Int16) => {
            read_phasors_polar_int16(r, count, phasor_units)
        }
        (PhasorNotation::Rectangular, DataType::Float32) => {
            read_phasors_rectangular_float(r, count)
        }
        (PhasorNotation::Rectangular, DataType::Int16) => {
            read_phasors_rectangular_int16(r, count, phasor_units)
        }
    }
}

fn read_freq_dfreq_float(r: &mut SafeReader<'_>) -> Result<(f32, f32), C37Error> {
    let freq_deviation = r.read_f32_be()?;
    let dfreq = r.read_f32_be()?;
    Ok((freq_deviation, dfreq))
}

fn read_freq_dfreq_int16(r: &mut SafeReader<'_>) -> Result<(f32, f32), C37Error> {
    let freq_raw = r.read_i16_be()?;
    let dfreq_raw = r.read_i16_be()?;
    Ok((
        freq_raw as f32 / FREQ_INT16_SCALE,
        dfreq_raw as f32 / DFREQ_INT16_SCALE,
    ))
}

fn read_freq_dfreq(r: &mut SafeReader<'_>, dtype: DataType) -> Result<(f32, f32), C37Error> {
    match dtype {
        DataType::Float32 => read_freq_dfreq_float(r),
        DataType::Int16 => read_freq_dfreq_int16(r),
    }
}

fn read_analogs_float(r: &mut SafeReader<'_>, count: usize) -> Result<Vec<f32>, C37Error> {
    r.require(
        count
            .checked_mul(4)
            .ok_or(C37Error::FrameTooLarge(usize::MAX))?,
    )?;
    let mut analogs = Vec::with_capacity(count);
    for _ in 0..count {
        analogs.push(r.read_f32_be()?);
    }
    Ok(analogs)
}

fn read_analogs_int16(
    r: &mut SafeReader<'_>,
    count: usize,
    analog_units: &[crate::c37118::types::config::AnUnit],
) -> Result<Vec<f32>, C37Error> {
    r.require(
        count
            .checked_mul(2)
            .ok_or(C37Error::FrameTooLarge(usize::MAX))?,
    )?;
    let mut analogs = Vec::with_capacity(count);
    for anunit in analog_units.iter().take(count) {
        let val_raw = r.read_i16_be()?;
        let scale = anunit_to_analog_scale(anunit.scale);
        analogs.push(val_raw as f32 / scale);
    }
    Ok(analogs)
}

fn read_analogs(
    r: &mut SafeReader<'_>,
    count: usize,
    dtype: DataType,
    analog_units: &[crate::c37118::types::config::AnUnit],
) -> Result<Vec<f32>, C37Error> {
    match dtype {
        DataType::Float32 => read_analogs_float(r, count),
        DataType::Int16 => read_analogs_int16(r, count, analog_units),
    }
}

fn read_digitals(r: &mut SafeReader<'_>, count: usize) -> Result<Vec<u16>, C37Error> {
    r.require(
        count
            .checked_mul(2)
            .ok_or(C37Error::FrameTooLarge(usize::MAX))?,
    )?;
    let mut digitals = Vec::with_capacity(count);
    for _ in 0..count {
        digitals.push(r.read_u16_be()?);
    }
    Ok(digitals)
}

fn parse_pmu_data(
    r: &mut SafeReader<'_>,
    cfg: &ParsedCfg2,
    pmu_idx: usize,
) -> Result<ParsedPmuData, C37Error> {
    if cfg.pmu_configs.is_empty() {
        return Err(C37Error::MissingField("PMU config"));
    }

    if pmu_idx >= cfg.pmu_configs.len() {
        return Err(C37Error::ChannelCountMismatch {
            field: "PMU index",
            config: cfg.pmu_configs.len(),
            data: pmu_idx + 1,
        });
    }

    let pmu_cfg = &cfg.pmu_configs[pmu_idx];

    let stat_raw = r.read_u16_be()?;
    let stat = StatWord::from_u16(stat_raw);

    let phasors = read_phasors(
        r,
        pmu_cfg.phasor_names.len(),
        &pmu_cfg.phasor_units,
        pmu_cfg.format_flags.phasor_notation,
        pmu_cfg.format_flags.phasor_type,
    )?;

    let (freq_deviation, dfreq) = read_freq_dfreq(r, pmu_cfg.format_flags.freq_type)?;

    let analogs = read_analogs(
        r,
        pmu_cfg.analog_names.len(),
        pmu_cfg.format_flags.analog_type,
        &pmu_cfg.analog_units,
    )?;

    let digitals = read_digitals(r, pmu_cfg.digital_count as usize)?;

    Ok(ParsedPmuData {
        stat,
        phasors,
        freq_deviation,
        dfreq,
        analogs,
        digitals,
    })
}

pub fn parse_data_frame(data: &[u8], cfg: &ParsedCfg2) -> Result<ParsedDataFrame, C37Error> {
    validate_crc(data)?;

    let (header, payload) = parse_common_header(data)?;

    if !matches!(header.frame_type, FrameType::Data) {
        return Err(C37Error::InvalidFrameType {
            expected: "Data",
            actual: format!("{:?}", header.frame_type),
        });
    }

    let mut r = SafeReader::new(payload);

    let mut pmu_data = Vec::with_capacity(cfg.pmu_configs.len());
    for pmu_idx in 0..cfg.pmu_configs.len() {
        pmu_data.push(parse_pmu_data(&mut r, cfg, pmu_idx)?);
    }

    Ok(ParsedDataFrame {
        pmu_data,
        idcode: header.idcode,
        soc: header.soc,
        fracsec: header.fracsec.to_u32(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::c37118::config_frame::{ConfigFrame2, PmuConfigBuilder, write_config_frame};
    use crate::c37118::data_frame::{DataFrame, PmuData, write_data_frame};
    use crate::c37118::parser::config_frame::parse_config_frame;
    use crate::c37118::types::config::{NominalFreq, PhUnit};
    use crate::c37118::types::format::{DataType, FormatFlags, PhasorNotation};
    use crate::c37118::types::phasor::PhasorData;
    use crate::c37118::types::protocol::FrameType;
    use crate::c37118::types::status::StatWord;
    use crate::c37118::types::time::FracSec;
    use crate::test_helpers::pmu::{
        create_test_config_frame2 as make_test_cfg, create_test_pmu_data as make_test_pmu_data,
    };

    #[test]
    fn test_parse_data_frame_roundtrip() {
        let cfg = make_test_cfg();
        let cfg_bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            1234567890,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();
        let parsed_cfg = parse_config_frame(&cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

        let pmu_data = make_test_pmu_data();
        let df = DataFrame::new(vec![pmu_data]);
        let df_bin = write_data_frame(
            &df,
            &cfg,
            1,
            1234567891,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 1000000),
        )
        .unwrap();

        let parsed_df = parse_data_frame(&df_bin, &parsed_cfg).unwrap();

        assert_eq!(parsed_df.idcode, 1);
        assert_eq!(parsed_df.soc, 1234567891);

        let pmu = &parsed_df.pmu_data[0];
        assert_eq!(pmu.phasors.len(), 8);

        if let PhasorData::Polar(p) = &pmu.phasors[0] {
            assert!((p.magnitude - 120.0).abs() < 0.001);
            assert!((p.angle_rad).abs() < 0.001);
        } else {
            panic!("expected polar");
        }

        assert!((pmu.freq_deviation - 60.0).abs() < 0.001);
        assert!((pmu.dfreq - 0.1).abs() < 0.001);
    }

    #[test]
    fn test_parse_data_frame_8_phasors() {
        let cfg = make_test_cfg();
        let cfg_bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();
        let parsed_cfg = parse_config_frame(&cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

        let pmu_data = make_test_pmu_data();
        let df = DataFrame::new(vec![pmu_data]);
        let df_bin = write_data_frame(
            &df,
            &cfg,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let parsed_df = parse_data_frame(&df_bin, &parsed_cfg).unwrap();
        assert_eq!(parsed_df.pmu_data[0].phasors.len(), 8);
    }

    #[test]
    fn test_parse_data_frame_invalid_crc() {
        let cfg = make_test_cfg();
        let cfg_bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();
        let parsed_cfg = parse_config_frame(&cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

        let pmu_data = make_test_pmu_data();
        let df = DataFrame::new(vec![pmu_data]);
        let mut df_bin = write_data_frame(
            &df,
            &cfg,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();
        let last_idx = df_bin.len() - 1;
        df_bin[last_idx] ^= 0xFF;

        let result = parse_data_frame(&df_bin, &parsed_cfg);
        assert!(matches!(result, Err(C37Error::CrcMismatch { .. })));
    }

    #[test]
    fn test_parse_data_frame_int16_phasors() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TEST")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Int16,
                DataType::Float32,
                DataType::Float32,
            ))
            .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 0)])
            .digital_count(0)
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);

        let cfg_bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();
        let parsed_cfg = parse_config_frame(&cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

        let phasors = vec![PhasorData::Polar(PhasorPolar::new(10.0, 1.0))];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 60.0, 0.0, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data]);
        let df_bin = write_data_frame(
            &df,
            &cfg,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let parsed_df = parse_data_frame(&df_bin, &parsed_cfg).unwrap();

        if let PhasorData::Polar(p) = &parsed_df.pmu_data[0].phasors[0] {
            assert!((p.magnitude - 10.0).abs() < 0.1);
        }
    }

    #[test]
    fn test_parse_data_frame_rectangular() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TEST")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Rectangular,
                DataType::Float32,
                DataType::Float32,
                DataType::Float32,
            ))
            .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 0)])
            .digital_count(0)
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);

        let cfg_bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();
        let parsed_cfg = parse_config_frame(&cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

        let phasors = vec![PhasorData::Rectangular(PhasorRectangular::new(100.0, 50.0))];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 60.0, 0.0, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data]);
        let df_bin = write_data_frame(
            &df,
            &cfg,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let parsed_df = parse_data_frame(&df_bin, &parsed_cfg).unwrap();

        if let PhasorData::Rectangular(p) = &parsed_df.pmu_data[0].phasors[0] {
            assert!((p.real - 100.0).abs() < 0.001);
            assert!((p.imaginary - 50.0).abs() < 0.001);
        } else {
            panic!("expected rectangular");
        }
    }

    #[test]
    fn test_parse_data_frame_with_analogs() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TEST")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Float32,
                DataType::Int16,
                DataType::Float32,
            ))
            .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 0)])
            .analogs(
                vec!["ANA1".to_string()],
                vec![crate::c37118::types::config::AnUnit::new(0, 0)],
            )
            .digital_count(0)
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);

        let cfg_bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();
        let parsed_cfg = parse_config_frame(&cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

        let phasors = vec![PhasorData::Polar(PhasorPolar::new(120.0, 0.0))];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 60.0, 0.0, vec![1.5], vec![]);
        let df = DataFrame::new(vec![pmu_data]);
        let df_bin = write_data_frame(
            &df,
            &cfg,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let parsed_df = parse_data_frame(&df_bin, &parsed_cfg).unwrap();
        assert_eq!(parsed_df.pmu_data[0].analogs.len(), 1);
    }

    #[test]
    fn test_parse_data_frame_with_digitals() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TEST")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Float32,
                DataType::Float32,
                DataType::Float32,
            ))
            .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 0)])
            .digital_count(2)
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);

        let cfg_bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();
        let parsed_cfg = parse_config_frame(&cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

        let phasors = vec![PhasorData::Polar(PhasorPolar::new(120.0, 0.0))];
        let pmu_data = PmuData::new(
            StatWord::new(),
            phasors,
            60.0,
            0.0,
            vec![],
            vec![0x0001, 0x0002],
        );
        let df = DataFrame::new(vec![pmu_data]);
        let df_bin = write_data_frame(
            &df,
            &cfg,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let parsed_df = parse_data_frame(&df_bin, &parsed_cfg).unwrap();
        assert_eq!(parsed_df.pmu_data[0].digitals.len(), 2);
    }

    #[test]
    fn test_parse_data_frame_wrong_frame_type() {
        let cfg = make_test_cfg();
        let cfg_bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();
        let parsed_cfg = parse_config_frame(&cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

        let result = parse_data_frame(&cfg_bin, &parsed_cfg);
        assert!(matches!(result, Err(C37Error::InvalidFrameType { .. })));
    }

    #[test]
    fn test_parse_data_frame_multi_pmu() {
        use crate::test_helpers::pmu::{create_test_pmu_config, test_fracsec};

        let pmu1 = create_test_pmu_config();
        let pmu2 = PmuConfigBuilder::new()
            .stn("PMU2")
            .idcode(2)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Float32,
                DataType::Float32,
                DataType::Float32,
            ))
            .phasors(
                vec!["VB".to_string(), "VC".to_string()],
                vec![PhUnit::new(false, 0), PhUnit::new(false, 0)],
            )
            .digital_count(0)
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();

        let cfg = ConfigFrame2::new(1_000_000, vec![pmu1, pmu2], 60);

        let cfg_bin = write_config_frame(&cfg, FrameType::Cfg2, 1, 0, test_fracsec()).unwrap();
        let parsed_cfg = parse_config_frame(&cfg_bin, FrameType::Cfg2, "CFG-2").unwrap();

        assert_eq!(parsed_cfg.pmu_configs.len(), 2);
        assert_eq!(parsed_cfg.pmu_configs[0].phasor_names.len(), 8);
        assert_eq!(parsed_cfg.pmu_configs[1].phasor_names.len(), 2);

        let phasors1 = vec![
            PhasorData::Polar(PhasorPolar::new(120.0, 0.0)),
            PhasorData::Polar(PhasorPolar::new(120.0, -2.0944)),
            PhasorData::Polar(PhasorPolar::new(120.0, 2.0944)),
            PhasorData::Polar(PhasorPolar::new(120.0, 0.0)),
            PhasorData::Polar(PhasorPolar::new(5.0, 0.5)),
            PhasorData::Polar(PhasorPolar::new(5.0, -1.5944)),
            PhasorData::Polar(PhasorPolar::new(5.0, 2.5944)),
            PhasorData::Polar(PhasorPolar::new(5.0, 0.5)),
        ];
        let phasors2 = vec![
            PhasorData::Polar(PhasorPolar::new(110.0, 0.1)),
            PhasorData::Polar(PhasorPolar::new(110.0, -2.0)),
        ];

        let pmu_data1 = PmuData::new(StatWord::new(), phasors1, 60.0, 0.1, vec![], vec![]);
        let pmu_data2 = PmuData::new(StatWord::new(), phasors2, 60.0, 0.1, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data1, pmu_data2]);
        let df_bin = write_data_frame(&df, &cfg, 1, 0, test_fracsec()).unwrap();

        let parsed_df = parse_data_frame(&df_bin, &parsed_cfg).unwrap();

        assert_eq!(parsed_df.pmu_data.len(), 2);
        assert_eq!(parsed_df.pmu_data[0].phasors.len(), 8);
        assert_eq!(parsed_df.pmu_data[1].phasors.len(), 2);

        if let PhasorData::Polar(p) = &parsed_df.pmu_data[1].phasors[0] {
            assert!((p.magnitude - 110.0).abs() < 0.01);
        }
    }
}
