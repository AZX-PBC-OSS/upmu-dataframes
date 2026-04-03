use crate::c37118::error::C37Error;
use crate::c37118::parser::common::{parse_common_header, validate_crc};
use crate::c37118::parser::safe_read::{
    MAX_ANALOGS, MAX_DIGITAL_WORDS, MAX_PHASORS, MAX_PMU_COUNT, SafeReader,
};
use crate::c37118::types::config::{AnUnit, DigUnit, NominalFreq, PhUnit};
use crate::c37118::types::format::FormatFlags;

/// CFG-2 fixed-width name field (STN, CHNAM): 16 bytes per IEEE C37.118.2 §6.4.
const CFG2_NAME_LEN: usize = 16;
/// Digital channel names: 16 bit-names per digital word.
const DIGITAL_BITS_PER_WORD: usize = 16;
/// Unit scaling factor size in bytes (PHUNIT, ANUNIT, DGUNIT).
const UNIT_SIZE: usize = 4;

#[derive(Debug, Clone)]
/// PMU configuration parsed from a CFG-2 frame.
pub struct ParsedPmuConfig {
    pub stn: String,
    pub idcode: u16,
    pub format_flags: FormatFlags,
    pub phasor_names: Vec<String>,
    pub phasor_units: Vec<PhUnit>,
    pub analog_names: Vec<String>,
    pub analog_units: Vec<AnUnit>,
    pub digital_count: u16,
    pub digital_units: Vec<DigUnit>,
    pub nominal_freq: NominalFreq,
    pub config_count: u16,
}

#[derive(Debug, Clone)]
/// Configuration frame 2 (CFG-2) parsed from binary C37.118 data.
pub struct ParsedCfg2 {
    pub time_base: u32,
    pub pmu_configs: Vec<ParsedPmuConfig>,
    pub data_rate: i16,
    pub idcode: u16,
    pub soc: u32,
    pub fracsec: u32,
}

fn parse_pmu_config(r: &mut SafeReader<'_>) -> Result<ParsedPmuConfig, C37Error> {
    let stn = r.read_cstring(CFG2_NAME_LEN)?;
    let idcode = r.read_u16_be()?;

    let format_raw = r.read_u16_be()?;
    let format_flags = FormatFlags::from_u16(format_raw);

    let phnmr = r.read_u16_be()? as usize;
    let annmr = r.read_u16_be()? as usize;
    let dgnmr = r.read_u16_be()? as usize;

    if phnmr > MAX_PHASORS {
        return Err(C37Error::ParseError {
            offset: r.offset(),
            message: format!("PHNMR {} exceeds maximum {}", phnmr, MAX_PHASORS),
        });
    }
    if annmr > MAX_ANALOGS {
        return Err(C37Error::ParseError {
            offset: r.offset(),
            message: format!("ANNMR {} exceeds maximum {}", annmr, MAX_ANALOGS),
        });
    }
    if dgnmr > MAX_DIGITAL_WORDS {
        return Err(C37Error::ParseError {
            offset: r.offset(),
            message: format!("DGNMR {} exceeds maximum {}", dgnmr, MAX_DIGITAL_WORDS),
        });
    }

    // Validate we have enough bytes for all channel names + units + FNOM + CFGCNT
    let digital_names_per_word = DIGITAL_BITS_PER_WORD * CFG2_NAME_LEN;
    let names_bytes = phnmr
        .checked_mul(CFG2_NAME_LEN)
        .and_then(|v| v.checked_add(annmr.checked_mul(CFG2_NAME_LEN)?))
        .and_then(|v| v.checked_add(dgnmr.checked_mul(digital_names_per_word)?))
        .ok_or(C37Error::FrameTooLarge(usize::MAX))?;
    let units_bytes = phnmr
        .checked_mul(UNIT_SIZE)
        .and_then(|v| v.checked_add(annmr.checked_mul(UNIT_SIZE)?))
        .and_then(|v| v.checked_add(dgnmr.checked_mul(UNIT_SIZE)?))
        .ok_or(C37Error::FrameTooLarge(usize::MAX))?;
    let fnom_cfgcnt_size = 4; // FNOM (2) + CFGCNT (2)
    let required = names_bytes
        .checked_add(units_bytes)
        .and_then(|v| v.checked_add(fnom_cfgcnt_size))
        .ok_or(C37Error::FrameTooLarge(usize::MAX))?;
    r.require(required)?;

    let mut phasor_names = Vec::with_capacity(phnmr);
    for _ in 0..phnmr {
        phasor_names.push(r.read_cstring(CFG2_NAME_LEN)?);
    }

    let mut analog_names = Vec::with_capacity(annmr);
    for _ in 0..annmr {
        analog_names.push(r.read_cstring(CFG2_NAME_LEN)?);
    }

    // Digital channel names: 16 bit-names per digital word
    for _ in 0..dgnmr {
        for _ in 0..DIGITAL_BITS_PER_WORD {
            let _ = r.read_cstring(CFG2_NAME_LEN)?;
        }
    }

    let mut phasor_units = Vec::with_capacity(phnmr);
    for _ in 0..phnmr {
        phasor_units.push(PhUnit::from_u32(r.read_u32_be()?));
    }

    let mut analog_units = Vec::with_capacity(annmr);
    for _ in 0..annmr {
        analog_units.push(AnUnit::from_u32(r.read_u32_be()?));
    }

    let mut digital_units = Vec::with_capacity(dgnmr);
    for _ in 0..dgnmr {
        digital_units.push(DigUnit::from_u32(r.read_u32_be()?));
    }

    let nominal_freq_raw = r.read_u16_be()?;
    let nominal_freq = NominalFreq::from_fnom_u16(nominal_freq_raw);

    let config_count = r.read_u16_be()?;

    Ok(ParsedPmuConfig {
        stn,
        idcode,
        format_flags,
        phasor_names,
        phasor_units,
        analog_names,
        analog_units,
        digital_count: dgnmr as u16,
        digital_units,
        nominal_freq,
        config_count,
    })
}

/// Type alias — CFG-1 and CFG-2 share an identical binary payload; parsing
/// produces the same struct.
pub type ParsedCfg1 = ParsedCfg2;

pub fn parse_config_frame(
    data: &[u8],
    expected_type: crate::c37118::types::protocol::FrameType,
    expected_name: &'static str,
) -> Result<ParsedCfg2, C37Error> {
    validate_crc(data)?;

    let (header, payload) = parse_common_header(data)?;

    if header.frame_type != expected_type {
        return Err(C37Error::InvalidFrameType {
            expected: expected_name,
            actual: format!("{:?}", header.frame_type),
        });
    }

    let mut r = SafeReader::new(payload);

    // TIME_BASE (4) + NUM_PMU (2) minimum
    r.require(6)?;

    let time_base = r.read_u32_be()? & 0x00FFFFFF;

    let num_pmu = r.read_u16_be()? as usize;
    if num_pmu > MAX_PMU_COUNT {
        return Err(C37Error::ParseError {
            offset: r.offset(),
            message: format!("NUM_PMU {} exceeds maximum {}", num_pmu, MAX_PMU_COUNT),
        });
    }

    let mut pmu_configs = Vec::with_capacity(num_pmu);
    for i in 0..num_pmu {
        pmu_configs.push(parse_pmu_config(&mut r).map_err(|e| C37Error::ParseError {
            offset: r.offset(),
            message: format!("PMU {} parse error: {}", i, e),
        })?);
    }

    let data_rate = r.read_i16_be().map_err(|_| C37Error::IncompleteFrame {
        expected: r.offset() + 2,
        actual: payload.len(),
    })?;

    Ok(ParsedCfg2 {
        time_base,
        pmu_configs,
        data_rate,
        idcode: header.idcode,
        soc: header.soc,
        fracsec: header.fracsec.to_u32(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::c37118::config_frame::{ConfigFrame2, PmuConfigBuilder, write_config_frame};
    use crate::c37118::types::config::PhUnit;
    use crate::c37118::types::format::{DataType, FormatFlags, PhasorNotation};
    use crate::c37118::types::protocol::FrameType;
    use crate::c37118::types::time::FracSec;
    use crate::test_helpers::pmu::create_test_config_frame2 as make_test_cfg;

    #[test]
    fn test_parse_cfg2_roundtrip() {
        let cfg = make_test_cfg();
        let bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            1234567890,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let parsed = parse_config_frame(&bin, FrameType::Cfg2, "CFG-2").unwrap();

        assert_eq!(parsed.idcode, 1);
        assert_eq!(parsed.soc, 1234567890);
        assert_eq!(parsed.time_base, 1000000);
        assert_eq!(parsed.data_rate, 120);
        assert_eq!(parsed.pmu_configs.len(), 1);

        let pmu = &parsed.pmu_configs[0];
        assert_eq!(pmu.stn, "TESTPMU");
        assert_eq!(pmu.idcode, 1);
        assert_eq!(pmu.phasor_names.len(), 8);
        assert_eq!(pmu.nominal_freq, NominalFreq::Hz60);
    }

    #[test]
    fn test_parse_cfg2_phasor_names() {
        let cfg = make_test_cfg();
        let bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let parsed = parse_config_frame(&bin, FrameType::Cfg2, "CFG-2").unwrap();
        let pmu = &parsed.pmu_configs[0];

        assert_eq!(pmu.phasor_names[0], "VA");
        assert_eq!(pmu.phasor_names[4], "IA");
    }

    #[test]
    fn test_parse_cfg2_format_flags() {
        let pmu = PmuConfigBuilder::new()
            .stn("TEST")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Rectangular,
                DataType::Int16,
                DataType::Float32,
                DataType::Int16,
            ))
            .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 0)])
            .digital_count(0)
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();
        let cfg = ConfigFrame2::new(1000000, vec![pmu], 60);
        let bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let parsed = parse_config_frame(&bin, FrameType::Cfg2, "CFG-2").unwrap();
        let pmu = &parsed.pmu_configs[0];

        assert_eq!(
            pmu.format_flags.phasor_notation,
            PhasorNotation::Rectangular
        );
        assert_eq!(pmu.format_flags.phasor_type, DataType::Int16);
        assert_eq!(pmu.format_flags.analog_type, DataType::Float32);
        assert_eq!(pmu.format_flags.freq_type, DataType::Int16);
    }

    #[test]
    fn test_parse_cfg2_invalid_crc() {
        let cfg = make_test_cfg();
        let mut bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();
        let last_idx = bin.len() - 1;
        bin[last_idx] ^= 0xFF;

        let result = parse_config_frame(&bin, FrameType::Cfg2, "CFG-2");
        assert!(matches!(result, Err(C37Error::CrcMismatch { .. })));
    }

    #[test]
    fn test_parse_cfg2_wrong_frame_type() {
        use crate::c37118::common::{CommonHeader, finalize_frame, write_header};

        let header = CommonHeader::new(
            FrameType::Data,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();
        let mut buf = Vec::new();
        write_header(&mut buf, &header);
        finalize_frame(&mut buf).unwrap();

        let result = parse_config_frame(&buf, FrameType::Cfg2, "CFG-2");
        assert!(matches!(result, Err(C37Error::InvalidFrameType { .. })));
    }

    #[test]
    fn test_parse_cfg2_with_digitals() {
        let pmu = PmuConfigBuilder::new()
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
        let cfg = ConfigFrame2::new(1000000, vec![pmu], 60);
        let bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let parsed = parse_config_frame(&bin, FrameType::Cfg2, "CFG-2").unwrap();
        assert_eq!(parsed.pmu_configs[0].digital_count, 2);
    }

    #[test]
    fn test_parse_cfg2_multiple_pmus() {
        let pmu1 = PmuConfigBuilder::new()
            .stn("PMU1")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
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
        let pmu2 = PmuConfigBuilder::new()
            .stn("PMU2")
            .idcode(2)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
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
        let cfg = ConfigFrame2::new(1000000, vec![pmu1, pmu2], 60);
        let bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let parsed = parse_config_frame(&bin, FrameType::Cfg2, "CFG-2").unwrap();
        assert_eq!(parsed.pmu_configs.len(), 2);
        assert_eq!(parsed.pmu_configs[0].stn, "PMU1");
        assert_eq!(parsed.pmu_configs[1].stn, "PMU2");
    }

    #[test]
    fn test_parse_cfg2_truncated_payload() {
        use crate::c37118::common::{CommonHeader, finalize_frame, write_header};

        let header = CommonHeader::new(
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();
        let mut buf = Vec::new();
        write_header(&mut buf, &header);
        // Only 3 bytes of payload (need at least 6 for TIME_BASE + NUM_PMU)
        buf.extend_from_slice(&[0x00, 0x01, 0x02]);
        finalize_frame(&mut buf).unwrap();

        let result = parse_config_frame(&buf, FrameType::Cfg2, "CFG-2");
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_cfg1_roundtrip() {
        use crate::c37118::types::config::NominalFreq;
        let cfg = make_test_cfg();
        let bin = write_config_frame(
            &cfg,
            FrameType::Cfg1,
            1,
            1234567890,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        // Sync word must be 0xAA22
        assert_eq!(&bin[0..2], &[0xAA, 0x22], "CFG-1 sync word must be 0xAA22");

        let parsed = parse_config_frame(&bin, FrameType::Cfg1, "CFG-1").unwrap();
        assert_eq!(parsed.idcode, 1);
        assert_eq!(parsed.soc, 1234567890);
        assert_eq!(parsed.time_base, 1000000);
        assert_eq!(parsed.data_rate, 120);
        assert_eq!(parsed.pmu_configs.len(), 1);
        assert_eq!(parsed.pmu_configs[0].stn, "TESTPMU");
        assert_eq!(parsed.pmu_configs[0].nominal_freq, NominalFreq::Hz60);
    }

    #[test]
    fn test_parse_cfg1_wrong_type_error() {
        // A CFG-2 frame must be rejected by parse_config_frame1
        let cfg = make_test_cfg();
        let bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();
        let result = parse_config_frame(&bin, FrameType::Cfg1, "CFG-1");
        assert!(
            matches!(
                result,
                Err(C37Error::InvalidFrameType {
                    expected: "CFG-1",
                    ..
                })
            ),
            "parse_config_frame must reject CFG-2 frames when expecting CFG-1"
        );
    }

    #[test]
    fn test_parse_cfg2_zero_pmus() {
        let cfg = ConfigFrame2::new(1000000, vec![], 60);
        let bin = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0),
        )
        .unwrap();

        let parsed = parse_config_frame(&bin, FrameType::Cfg2, "CFG-2").unwrap();
        assert!(parsed.pmu_configs.is_empty());
        assert_eq!(parsed.data_rate, 60);
        assert_eq!(parsed.time_base, 1000000);
    }
}
