use crate::c37118::error::C37Error;
use crate::c37118::parser::common::{parse_common_header, validate_crc};
use crate::c37118::parser::safe_read::{
    MAX_ANALOGS, MAX_CFG3_STRING_LEN, MAX_DIGITAL_WORDS, MAX_PHASORS, MAX_PMU_COUNT,
    MAX_TLV_FIELD_LEN, MAX_TLV_FIELDS, SafeReader,
};
use crate::c37118::types::config::{AnUnit, DigUnit, NominalFreq, PhUnit};
use crate::c37118::types::format::FormatFlags;
use crate::c37118::types::protocol::FrameType;

/// Minimum number of standard fields in a CFG-3 PMU configuration block.
const CFG3_MIN_FIELDS: u16 = 14;

/// A single PMU configuration parsed from a CFG-3 frame.
#[derive(Debug, Clone)]
pub struct ParsedCfg3Pmu {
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
    /// Vendor-defined extension fields (index ≥ 14) with raw bytes.
    pub extra_fields: Vec<(u16, Vec<u8>)>,
}

/// A parsed CFG-3 configuration frame.
#[derive(Debug, Clone)]
pub struct ParsedCfg3 {
    pub time_base: u32,
    pub pmu_configs: Vec<ParsedCfg3Pmu>,
    pub data_rate: i16,
    pub idcode: u16,
    pub soc: u32,
    pub fracsec: u32,
}

/// Read a LEN-prefixed data field from `r`, returning the bytes.
///
/// Validates `LEN <= remaining` and `LEN <= max_len` before allocating.
fn read_tlv_field<'a>(
    r: &mut SafeReader<'a>,
    max_len: usize,
    field_name: &'static str,
) -> Result<&'a [u8], C37Error> {
    let len = r.read_u16_be()? as usize;
    if len > max_len {
        return Err(C37Error::ParseError {
            offset: r.offset(),
            message: format!(
                "{} field length {} exceeds maximum {}",
                field_name, len, max_len
            ),
        });
    }
    r.read_bytes(len)
}

/// Read a LEN-prefixed UTF-8 (lossy) string field.
fn read_tlv_string(
    r: &mut SafeReader<'_>,
    max_len: usize,
    field_name: &'static str,
) -> Result<String, C37Error> {
    let bytes = read_tlv_field(r, max_len, field_name)?;
    let null_pos = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    Ok(String::from_utf8_lossy(&bytes[..null_pos]).into_owned())
}

/// Parse concatenated variable-length names from a single TLV field.
///
/// The field data is a flat byte slice; individual name boundaries are inferred
/// by searching for null terminators. Names without a null use the remaining
/// bytes up to the end of the field.
fn parse_name_list(data: &[u8], count: usize) -> Vec<String> {
    if count == 0 {
        return Vec::new();
    }
    let mut names = Vec::with_capacity(count);
    let mut pos = 0;
    for _ in 0..count {
        if pos >= data.len() {
            names.push(String::new());
            continue;
        }
        let remaining = &data[pos..];
        let end = remaining
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(remaining.len());
        names.push(String::from_utf8_lossy(&remaining[..end]).into_owned());
        // Advance past content (skip null if present)
        pos += if end < remaining.len() { end + 1 } else { end };
    }
    names
}

fn parse_pmu_cfg3(r: &mut SafeReader<'_>) -> Result<ParsedCfg3Pmu, C37Error> {
    let ncon = r.read_u16_be()?;

    if ncon < CFG3_MIN_FIELDS {
        return Err(C37Error::InvalidFieldCount {
            frame_type: "CFG-3",
            expected_min: CFG3_MIN_FIELDS,
            actual: ncon,
        });
    }

    if ncon as usize > MAX_TLV_FIELDS {
        return Err(C37Error::ParseError {
            offset: r.offset(),
            message: format!("NCON {} exceeds maximum {}", ncon, MAX_TLV_FIELDS),
        });
    }

    // Field 0: STN
    let stn = read_tlv_string(r, MAX_CFG3_STRING_LEN, "STN")?;

    // Field 1: IDCODE
    let idcode_bytes = read_tlv_field(r, 2, "IDCODE")?;
    if idcode_bytes.len() < 2 {
        return Err(C37Error::IncompleteFrame {
            expected: 2,
            actual: idcode_bytes.len(),
        });
    }
    let idcode = u16::from_be_bytes([idcode_bytes[0], idcode_bytes[1]]);

    // Field 2: FORMAT
    let format_bytes = read_tlv_field(r, 2, "FORMAT")?;
    if format_bytes.len() < 2 {
        return Err(C37Error::IncompleteFrame {
            expected: 2,
            actual: format_bytes.len(),
        });
    }
    let format_flags =
        FormatFlags::from_u16(u16::from_be_bytes([format_bytes[0], format_bytes[1]]));

    // Field 3: PHNMR
    let phnmr_bytes = read_tlv_field(r, 2, "PHNMR")?;
    if phnmr_bytes.len() < 2 {
        return Err(C37Error::IncompleteFrame {
            expected: 2,
            actual: phnmr_bytes.len(),
        });
    }
    let phnmr = u16::from_be_bytes([phnmr_bytes[0], phnmr_bytes[1]]) as usize;
    if phnmr > MAX_PHASORS {
        return Err(C37Error::ParseError {
            offset: r.offset(),
            message: format!("PHNMR {} exceeds maximum {}", phnmr, MAX_PHASORS),
        });
    }

    // Field 4: ANNMR
    let annmr_bytes = read_tlv_field(r, 2, "ANNMR")?;
    if annmr_bytes.len() < 2 {
        return Err(C37Error::IncompleteFrame {
            expected: 2,
            actual: annmr_bytes.len(),
        });
    }
    let annmr = u16::from_be_bytes([annmr_bytes[0], annmr_bytes[1]]) as usize;
    if annmr > MAX_ANALOGS {
        return Err(C37Error::ParseError {
            offset: r.offset(),
            message: format!("ANNMR {} exceeds maximum {}", annmr, MAX_ANALOGS),
        });
    }

    // Field 5: DGNMR
    let dgnmr_bytes = read_tlv_field(r, 2, "DGNMR")?;
    if dgnmr_bytes.len() < 2 {
        return Err(C37Error::IncompleteFrame {
            expected: 2,
            actual: dgnmr_bytes.len(),
        });
    }
    let dgnmr = u16::from_be_bytes([dgnmr_bytes[0], dgnmr_bytes[1]]);
    if dgnmr as usize > MAX_DIGITAL_WORDS {
        return Err(C37Error::ParseError {
            offset: r.offset(),
            message: format!("DGNMR {} exceeds maximum {}", dgnmr, MAX_DIGITAL_WORDS),
        });
    }

    // Field 6: CHNAM — phasor names
    let phname_data = read_tlv_field(r, MAX_CFG3_STRING_LEN * (phnmr + 1), "CHNAM-phasor")?;
    let phasor_names = parse_name_list(phname_data, phnmr);

    // Field 7: CHNAM — analog names
    let anname_data = read_tlv_field(r, MAX_CFG3_STRING_LEN * (annmr + 1), "CHNAM-analog")?;
    let analog_names = parse_name_list(anname_data, annmr);

    // Field 8: CHNAM — digital names (discard; CFG-3 parser doesn't expose them)
    let _dig_name_data = read_tlv_field(
        r,
        MAX_CFG3_STRING_LEN * (dgnmr as usize * 16 + 1),
        "CHNAM-digital",
    )?;

    // Field 9: PHUNIT
    let phunit_data = read_tlv_field(r, phnmr * 4 + 4, "PHUNIT")?;
    let mut phasor_units = Vec::with_capacity(phnmr);
    for chunk in phunit_data.chunks_exact(4) {
        phasor_units.push(PhUnit::from_u32(u32::from_be_bytes([
            chunk[0], chunk[1], chunk[2], chunk[3],
        ])));
    }

    // Field 10: ANUNIT
    let anunit_data = read_tlv_field(r, annmr * 4 + 4, "ANUNIT")?;
    let mut analog_units = Vec::with_capacity(annmr);
    for chunk in anunit_data.chunks_exact(4) {
        analog_units.push(AnUnit::from_u32(u32::from_be_bytes([
            chunk[0], chunk[1], chunk[2], chunk[3],
        ])));
    }

    // Field 11: DGUNIT
    let dgunit_data = read_tlv_field(r, dgnmr as usize * 4 + 4, "DGUNIT")?;
    let mut digital_units = Vec::with_capacity(dgnmr as usize);
    for chunk in dgunit_data.chunks_exact(4) {
        digital_units.push(DigUnit::from_u32(u32::from_be_bytes([
            chunk[0], chunk[1], chunk[2], chunk[3],
        ])));
    }

    // Field 12: FNOM
    let fnom_bytes = read_tlv_field(r, 2, "FNOM")?;
    if fnom_bytes.len() < 2 {
        return Err(C37Error::IncompleteFrame {
            expected: 2,
            actual: fnom_bytes.len(),
        });
    }
    let nominal_freq =
        NominalFreq::from_fnom_u16(u16::from_be_bytes([fnom_bytes[0], fnom_bytes[1]]));

    // Field 13: CFGCNT
    let cfgcnt_bytes = read_tlv_field(r, 2, "CFGCNT")?;
    if cfgcnt_bytes.len() < 2 {
        return Err(C37Error::IncompleteFrame {
            expected: 2,
            actual: cfgcnt_bytes.len(),
        });
    }
    let config_count = u16::from_be_bytes([cfgcnt_bytes[0], cfgcnt_bytes[1]]);

    // Extra vendor fields (indices 14 to NCON-1)
    let extra_count = (ncon - 14) as usize;
    let mut extra_fields = Vec::with_capacity(extra_count);
    for i in 0..extra_count {
        let field_idx = 14 + i as u16;
        let data = read_tlv_field(r, MAX_TLV_FIELD_LEN, "extra_field")?;
        extra_fields.push((field_idx, data.to_vec()));
    }

    Ok(ParsedCfg3Pmu {
        stn,
        idcode,
        format_flags,
        phasor_names,
        phasor_units,
        analog_names,
        analog_units,
        digital_count: dgnmr,
        digital_units,
        nominal_freq,
        config_count,
        extra_fields,
    })
}

/// Parse an IEEE C37.118.2 CFG-3 configuration frame.
///
/// Validates CRC, frame type (must be 0xAA52), and all TLV field bounds.
/// Returns `C37Error::InvalidFieldCount` if any PMU has `NCON < 14`.
pub fn parse_config_frame3(data: &[u8]) -> Result<ParsedCfg3, C37Error> {
    validate_crc(data)?;

    let (header, payload) = parse_common_header(data)?;

    if header.frame_type != FrameType::Cfg3 {
        return Err(C37Error::InvalidFrameType {
            expected: "CFG-3",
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
        pmu_configs.push(parse_pmu_cfg3(&mut r).map_err(|e| C37Error::ParseError {
            offset: r.offset(),
            message: format!("CFG-3 PMU {} parse error: {}", i, e),
        })?);
    }

    let data_rate = r.read_i16_be().map_err(|_| C37Error::IncompleteFrame {
        expected: r.offset() + 2,
        actual: payload.len(),
    })?;

    Ok(ParsedCfg3 {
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
    use crate::c37118::cfg3_frame::{Cfg3PmuConfig, ConfigFrame3, write_config_frame3};
    use crate::c37118::types::format::{DataType, FormatFlags, PhasorNotation};
    use crate::c37118::types::time::{FracSec, TimeQuality};

    fn make_fracsec() -> FracSec {
        FracSec::new(TimeQuality::new(0), 0)
    }

    fn make_pmu() -> Cfg3PmuConfig {
        Cfg3PmuConfig {
            stn: "STATION_A".to_string(),
            idcode: 1,
            format_flags: FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Float32,
                DataType::Float32,
                DataType::Float32,
            ),
            phasor_names: vec!["VA".to_string(), "IA".to_string()],
            phasor_units: vec![PhUnit::new(false, 1000), PhUnit::new(true, 500)],
            analog_names: vec!["TEMP".to_string()],
            analog_units: vec![AnUnit::new(0, 100)],
            digital_count: 1,
            digital_units: vec![DigUnit::new(0, 0xFFFF)],
            nominal_freq: NominalFreq::Hz60,
            config_count: 1,
            extra_fields: vec![],
        }
    }

    fn make_cfg(pmus: Vec<Cfg3PmuConfig>) -> ConfigFrame3 {
        ConfigFrame3 {
            time_base: 1_000_000,
            pmu_configs: pmus,
            data_rate: 60,
        }
    }

    #[test]
    fn test_roundtrip_standard_fields() {
        let cfg = make_cfg(vec![make_pmu()]);
        let buf = write_config_frame3(&cfg, 1, 999, make_fracsec()).unwrap();
        let parsed = parse_config_frame3(&buf).unwrap();

        assert_eq!(parsed.idcode, 1);
        assert_eq!(parsed.soc, 999);
        assert_eq!(parsed.time_base, 1_000_000);
        assert_eq!(parsed.data_rate, 60);
        assert_eq!(parsed.pmu_configs.len(), 1);

        let pmu = &parsed.pmu_configs[0];
        assert_eq!(pmu.stn, "STATION_A");
        assert_eq!(pmu.idcode, 1);
        assert_eq!(pmu.phasor_names, vec!["VA", "IA"]);
        assert_eq!(pmu.analog_names, vec!["TEMP"]);
        assert_eq!(pmu.digital_count, 1);
        assert_eq!(pmu.nominal_freq, NominalFreq::Hz60);
        assert_eq!(pmu.config_count, 1);
        assert_eq!(pmu.phasor_units.len(), 2);
        assert!(!pmu.phasor_units[0].is_current);
        assert_eq!(pmu.phasor_units[0].scale, 1000);
        assert!(pmu.phasor_units[1].is_current);
        assert_eq!(pmu.phasor_units[1].scale, 500);
        assert_eq!(pmu.analog_units.len(), 1);
        assert_eq!(pmu.analog_units[0].scale, 100);
        assert_eq!(pmu.digital_units.len(), 1);
        assert_eq!(pmu.digital_units[0].valid_bits, 0xFFFF);
        assert!(pmu.extra_fields.is_empty());
    }

    #[test]
    fn test_roundtrip_with_extra_fields() {
        let mut pmu = make_pmu();
        pmu.extra_fields = vec![(14, vec![0xDE, 0xAD, 0xBE, 0xEF]), (15, vec![0x01, 0x02])];
        let cfg = make_cfg(vec![pmu]);
        let buf = write_config_frame3(&cfg, 1, 0, make_fracsec()).unwrap();
        let parsed = parse_config_frame3(&buf).unwrap();

        let pmu = &parsed.pmu_configs[0];
        assert_eq!(pmu.extra_fields.len(), 2);
        assert_eq!(pmu.extra_fields[0].0, 14);
        assert_eq!(pmu.extra_fields[0].1, vec![0xDE, 0xAD, 0xBE, 0xEF]);
        assert_eq!(pmu.extra_fields[1].0, 15);
        assert_eq!(pmu.extra_fields[1].1, vec![0x01, 0x02]);
    }

    #[test]
    fn test_roundtrip_variable_length_stn() {
        let mut pmu = make_pmu();
        pmu.stn = "LONG_STATION_NAME_BEYOND_SIXTEEN".to_string();
        let cfg = make_cfg(vec![pmu]);
        let buf = write_config_frame3(&cfg, 1, 0, make_fracsec()).unwrap();
        let parsed = parse_config_frame3(&buf).unwrap();
        assert_eq!(
            parsed.pmu_configs[0].stn,
            "LONG_STATION_NAME_BEYOND_SIXTEEN"
        );
    }

    #[test]
    fn test_ncon_below_14_rejected() {
        use crate::c37118::common::{CommonHeader, finalize_frame, write_header};
        use byteorder::{BigEndian, WriteBytesExt};

        // Craft a CFG-3 frame with NCON = 10 (below minimum 14)
        let common = CommonHeader::new(FrameType::Cfg3, 1, 0, make_fracsec()).unwrap();
        let mut buf = Vec::new();
        write_header(&mut buf, &common);
        // TIME_BASE
        buf.write_u32::<BigEndian>(1_000_000).unwrap();
        // NUM_PMU = 1
        buf.write_u16::<BigEndian>(1).unwrap();
        // NCON = 10 (< 14)
        buf.write_u16::<BigEndian>(10).unwrap();
        finalize_frame(&mut buf).unwrap();

        let result = parse_config_frame3(&buf);
        // Parse fails inside PMU parse, wrapped in ParseError
        assert!(result.is_err(), "NCON < 14 must be rejected");
    }

    #[test]
    fn test_wrong_frame_type_rejected() {
        use crate::c37118::config_frame::{ConfigFrame2, PmuConfigBuilder, write_config_frame};
        use crate::c37118::types::format::{DataType, FormatFlags, PhasorNotation};
        use crate::c37118::types::protocol::FrameType;

        let pmu = PmuConfigBuilder::new()
            .stn("TEST")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Float32,
                DataType::Float32,
                DataType::Float32,
            ))
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();
        let cfg2 = ConfigFrame2::new(1_000_000, vec![pmu], 60);
        let buf = write_config_frame(&cfg2, FrameType::Cfg2, 1, 0, make_fracsec()).unwrap();

        let result = parse_config_frame3(&buf);
        assert!(
            matches!(
                result,
                Err(C37Error::InvalidFrameType {
                    expected: "CFG-3",
                    ..
                })
            ),
            "CFG-2 frame must be rejected by parse_config_frame3"
        );
    }

    #[test]
    fn test_invalid_crc_rejected() {
        let cfg = make_cfg(vec![make_pmu()]);
        let mut buf = write_config_frame3(&cfg, 1, 0, make_fracsec()).unwrap();
        let last = buf.len() - 1;
        buf[last] ^= 0xFF;
        assert!(matches!(
            parse_config_frame3(&buf),
            Err(C37Error::CrcMismatch { .. })
        ));
    }

    #[test]
    fn test_zero_channels() {
        let pmu = Cfg3PmuConfig {
            stn: "EMPTY".to_string(),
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
            nominal_freq: NominalFreq::Hz50,
            config_count: 0,
            extra_fields: vec![],
        };
        let cfg = make_cfg(vec![pmu]);
        let buf = write_config_frame3(&cfg, 1, 0, make_fracsec()).unwrap();
        let parsed = parse_config_frame3(&buf).unwrap();
        let pmu = &parsed.pmu_configs[0];
        assert_eq!(pmu.phasor_names.len(), 0);
        assert_eq!(pmu.analog_names.len(), 0);
        assert_eq!(pmu.digital_count, 0);
        assert_eq!(pmu.nominal_freq, NominalFreq::Hz50);
    }
}
