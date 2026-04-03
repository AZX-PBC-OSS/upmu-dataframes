use crate::c37118::common::{CommonHeader, finalize_frame, write_header};
use crate::c37118::error::C37Error;
use crate::c37118::types::config::{AnUnit, DigUnit, NominalFreq, PhUnit};
use crate::c37118::types::format::FormatFlags;
use crate::c37118::types::protocol::FrameType;
use crate::c37118::types::time::FracSec;
use byteorder::{BigEndian, WriteBytesExt};

/// PMU configuration entry within a CFG-3 frame.
///
/// Unlike CFG-2, CFG-3 uses length-prefixed (TLV-style) fields, allowing
/// variable-length station names and vendor-defined extensions beyond the
/// 14 standard fields specified in IEEE C37.118.2-2011 Table 6.
#[derive(Debug, Clone)]
pub struct Cfg3PmuConfig {
    /// Station name (variable length, not fixed to 16 bytes like CFG-2).
    pub stn: String,
    /// PMU ID code within this stream.
    pub idcode: u16,
    /// Data format flags (phasor notation, data types).
    pub format_flags: FormatFlags,
    /// Phasor channel names (variable length per name).
    pub phasor_names: Vec<String>,
    /// Phasor unit configurations.
    pub phasor_units: Vec<PhUnit>,
    /// Analog channel names (variable length per name).
    pub analog_names: Vec<String>,
    /// Analog unit configurations.
    pub analog_units: Vec<AnUnit>,
    /// Number of digital status word channels.
    pub digital_count: u16,
    /// Digital channel unit configurations.
    pub digital_units: Vec<DigUnit>,
    /// Nominal system frequency.
    pub nominal_freq: NominalFreq,
    /// Running configuration change count.
    pub config_count: u16,
    /// Vendor-defined extension fields beyond the 14 standard fields.
    /// Each entry is `(field_index, data)` where `field_index >= 14`.
    /// Preserving the index maintains round-trip fidelity.
    pub extra_fields: Vec<(u16, Vec<u8>)>,
}

/// IEEE C37.118.2 Configuration Frame 3.
///
/// CFG-3 extends CFG-2 with length-prefixed per-PMU fields, enabling
/// variable-length names and vendor extension fields. Field index 0-13
/// are the standard fields defined in the spec.
#[derive(Debug, Clone)]
pub struct ConfigFrame3 {
    /// FRACSEC time base (lower 24 bits used per spec).
    pub time_base: u32,
    /// Per-PMU configuration blocks.
    pub pmu_configs: Vec<Cfg3PmuConfig>,
    /// Data reporting rate (positive = fps, negative = seconds/frame).
    pub data_rate: i16,
}

/// Convert a CFG-2 `ConfigFrame2` into a CFG-3 `ConfigFrame3`.
/// Maps each PMU's fixed-length fields to variable-length CFG-3 equivalents.
pub fn cfg2_to_cfg3(cfg2: &crate::c37118::config_frame::ConfigFrame2) -> ConfigFrame3 {
    ConfigFrame3 {
        time_base: cfg2.time_base,
        data_rate: cfg2.data_rate,
        pmu_configs: cfg2
            .pmu_configs
            .iter()
            .map(|pmu| Cfg3PmuConfig {
                stn: pmu.stn.clone(),
                idcode: pmu.idcode,
                format_flags: pmu.format_flags,
                phasor_names: pmu.phasor_names.clone(),
                phasor_units: pmu.phasor_units.clone(),
                analog_names: pmu.analog_names.clone(),
                analog_units: pmu.analog_units.clone(),
                digital_count: pmu.digital_count,
                digital_units: pmu.digital_units.clone(),
                nominal_freq: pmu.nominal_freq,
                config_count: pmu.config_count,
                extra_fields: Vec::new(),
            })
            .collect(),
    }
}

/// Write a length-prefixed (LEN + DATA) field to `buf`.
fn write_tlv_field(buf: &mut Vec<u8>, data: &[u8]) -> Result<(), C37Error> {
    let len = u16::try_from(data.len()).map_err(|_| C37Error::FrameTooLarge(data.len()))?;
    buf.write_u16::<BigEndian>(len)
        .expect("writing to Vec<u8> cannot fail");
    buf.extend_from_slice(data);
    Ok(())
}

/// Write a string as a length-prefixed field (no null padding).
fn write_tlv_string(buf: &mut Vec<u8>, s: &str) -> Result<(), C37Error> {
    write_tlv_field(buf, s.as_bytes())
}

/// Write concatenated null-terminated channel names as a single length-prefixed field.
///
/// Each name is followed by a null byte so the parser can locate boundaries.
fn write_tlv_names(buf: &mut Vec<u8>, names: &[String]) -> Result<(), C37Error> {
    let total: usize = names.iter().map(|n| n.len() + 1).sum();
    let len = u16::try_from(total).map_err(|_| C37Error::FrameTooLarge(total))?;
    buf.write_u16::<BigEndian>(len)
        .expect("writing to Vec<u8> cannot fail");
    for name in names {
        buf.extend_from_slice(name.as_bytes());
        buf.push(0);
    }
    Ok(())
}

fn write_pmu_cfg3(buf: &mut Vec<u8>, pmu: &Cfg3PmuConfig) -> Result<(), C37Error> {
    let ncon = u16::try_from(14 + pmu.extra_fields.len())
        .map_err(|_| C37Error::FrameTooLarge(14 + pmu.extra_fields.len()))?;
    buf.write_u16::<BigEndian>(ncon)
        .expect("writing to Vec<u8> cannot fail");

    // Field 0: STN
    write_tlv_string(buf, &pmu.stn)?;

    // Field 1: IDCODE
    write_tlv_field(buf, &pmu.idcode.to_be_bytes())?;

    // Field 2: FORMAT
    write_tlv_field(buf, &pmu.format_flags.to_u16().to_be_bytes())?;

    // Field 3: PHNMR
    let phnmr = u16::try_from(pmu.phasor_names.len())
        .map_err(|_| C37Error::FrameTooLarge(pmu.phasor_names.len()))?;
    write_tlv_field(buf, &phnmr.to_be_bytes())?;

    // Field 4: ANNMR
    let annmr = u16::try_from(pmu.analog_names.len())
        .map_err(|_| C37Error::FrameTooLarge(pmu.analog_names.len()))?;
    write_tlv_field(buf, &annmr.to_be_bytes())?;

    // Field 5: DGNMR
    write_tlv_field(buf, &pmu.digital_count.to_be_bytes())?;

    // Field 6: CHNAM — phasor names
    write_tlv_names(buf, &pmu.phasor_names)?;

    // Field 7: CHNAM — analog names
    write_tlv_names(buf, &pmu.analog_names)?;

    // Field 8: CHNAM — digital names (empty: zero-length field)
    write_tlv_field(buf, &[])?;

    // Field 9: PHUNIT (4 bytes per phasor)
    {
        let mut phunit_data: Vec<u8> = Vec::with_capacity(pmu.phasor_units.len() * 4);
        for unit in &pmu.phasor_units {
            phunit_data
                .write_u32::<BigEndian>(unit.to_u32())
                .expect("writing to Vec<u8> cannot fail");
        }
        write_tlv_field(buf, &phunit_data)?;
    }

    // Field 10: ANUNIT (4 bytes per analog)
    {
        let mut anunit_data: Vec<u8> = Vec::with_capacity(pmu.analog_units.len() * 4);
        for unit in &pmu.analog_units {
            anunit_data
                .write_u32::<BigEndian>(unit.to_u32())
                .expect("writing to Vec<u8> cannot fail");
        }
        write_tlv_field(buf, &anunit_data)?;
    }

    // Field 11: DGUNIT (4 bytes per digital word)
    {
        let mut dgunit_data: Vec<u8> = Vec::with_capacity(pmu.digital_units.len() * 4);
        for unit in &pmu.digital_units {
            dgunit_data
                .write_u32::<BigEndian>(unit.to_u32())
                .expect("writing to Vec<u8> cannot fail");
        }
        write_tlv_field(buf, &dgunit_data)?;
    }

    // Field 12: FNOM
    write_tlv_field(buf, &pmu.nominal_freq.to_fnom_u16().to_be_bytes())?;

    // Field 13: CFGCNT
    write_tlv_field(buf, &pmu.config_count.to_be_bytes())?;

    // Extra vendor fields (index 14+)
    for (_, data) in &pmu.extra_fields {
        write_tlv_field(buf, data)?;
    }

    Ok(())
}

/// Serialize an IEEE C37.118.2 CFG-3 frame.
///
/// CFG-3 uses length-prefixed (TLV) per-PMU fields, enabling variable-length
/// station names and vendor extensions. Sync word is 0xAA52 (FrameType::Cfg3).
pub fn write_config_frame3(
    cfg: &ConfigFrame3,
    stream_idcode: u16,
    soc: u32,
    fracsec: FracSec,
) -> Result<Vec<u8>, C37Error> {
    let header = CommonHeader::new(FrameType::Cfg3, stream_idcode, soc, fracsec)?;
    let mut buf = Vec::new();
    write_header(&mut buf, &header);

    buf.write_u32::<BigEndian>(cfg.time_base & 0x00FFFFFF)
        .expect("writing to Vec<u8> cannot fail");
    buf.write_u16::<BigEndian>(cfg.pmu_configs.len() as u16)
        .expect("writing to Vec<u8> cannot fail");

    for pmu in &cfg.pmu_configs {
        write_pmu_cfg3(&mut buf, pmu)?;
    }

    buf.write_i16::<BigEndian>(cfg.data_rate)
        .expect("writing to Vec<u8> cannot fail");

    finalize_frame(&mut buf)?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::c37118::common::compute_crc;
    use crate::c37118::types::format::{DataType, FormatFlags, PhasorNotation};
    use crate::c37118::types::time::TimeQuality;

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

    #[test]
    fn test_sync_word_is_cfg3() {
        let cfg = ConfigFrame3 {
            time_base: 1_000_000,
            pmu_configs: vec![make_pmu()],
            data_rate: 60,
        };
        let buf = write_config_frame3(&cfg, 1, 0, make_fracsec()).unwrap();
        // FrameType::Cfg3 = 5, version = 2 → 0xAA, (5 << 4) | 2 = 0x52
        assert_eq!(&buf[0..2], &[0xAA, 0x52], "CFG-3 sync word must be 0xAA52");
    }

    #[test]
    fn test_crc_residue_is_zero() {
        let cfg = ConfigFrame3 {
            time_base: 1_000_000,
            pmu_configs: vec![make_pmu()],
            data_rate: 60,
        };
        let buf = write_config_frame3(&cfg, 1, 0, make_fracsec()).unwrap();
        assert_eq!(compute_crc(&buf), 0x0000, "CRC residue must be zero");
    }

    #[test]
    fn test_framesize_field_matches_len() {
        let cfg = ConfigFrame3 {
            time_base: 1_000_000,
            pmu_configs: vec![make_pmu()],
            data_rate: 60,
        };
        let buf = write_config_frame3(&cfg, 1, 0, make_fracsec()).unwrap();
        let reported = u16::from_be_bytes([buf[2], buf[3]]) as usize;
        assert_eq!(reported, buf.len());
    }

    #[test]
    fn test_empty_pmu_configs() {
        let cfg = ConfigFrame3 {
            time_base: 1_000_000,
            pmu_configs: vec![],
            data_rate: 30,
        };
        let buf = write_config_frame3(&cfg, 1, 0, make_fracsec()).unwrap();
        assert_eq!(compute_crc(&buf), 0x0000);
    }

    #[test]
    fn test_extra_fields_written() {
        let mut pmu = make_pmu();
        pmu.extra_fields = vec![(14, vec![0xDE, 0xAD]), (15, vec![0xBE, 0xEF, 0x00])];
        let cfg = ConfigFrame3 {
            time_base: 1_000_000,
            pmu_configs: vec![pmu],
            data_rate: 60,
        };
        let buf = write_config_frame3(&cfg, 1, 0, make_fracsec()).unwrap();
        assert_eq!(compute_crc(&buf), 0x0000);
        // NCON should be 14 + 2 = 16
        // NCON is written after TIME_BASE(4) + NUM_PMU(2) = 6 bytes after header
        let ncon_offset = 14 + 6;
        let ncon = u16::from_be_bytes([buf[ncon_offset], buf[ncon_offset + 1]]);
        assert_eq!(ncon, 16, "NCON must be 14 + 2 extra fields");
    }

    #[test]
    fn test_variable_length_stn() {
        let mut pmu = make_pmu();
        pmu.stn = "LONG_STATION_NAME_BEYOND_16_CHARS".to_string();
        let cfg = ConfigFrame3 {
            time_base: 1_000_000,
            pmu_configs: vec![pmu],
            data_rate: 60,
        };
        let buf = write_config_frame3(&cfg, 1, 0, make_fracsec()).unwrap();
        assert_eq!(compute_crc(&buf), 0x0000);
    }

    #[test]
    fn test_invalid_idcode_rejected() {
        let cfg = ConfigFrame3 {
            time_base: 1_000_000,
            pmu_configs: vec![make_pmu()],
            data_rate: 60,
        };
        let result = write_config_frame3(&cfg, 0, 0, make_fracsec());
        assert!(matches!(result, Err(C37Error::InvalidIdCode(0))));
    }
}
