#[cfg(test)]
use crate::c37118::common::compute_crc;
use crate::c37118::common::{CommonHeader, finalize_frame, write_header};
use crate::c37118::error::C37Error;
use crate::c37118::types::config::{AnUnit, DigUnit, NominalFreq, PhUnit};
use crate::c37118::types::format::FormatFlags;
use crate::c37118::types::protocol::FrameType;
use crate::c37118::types::time::FracSec;
use byteorder::{BigEndian, WriteBytesExt};

/// Pad or truncate a station/channel name to exactly 16 bytes, null-filled per spec.
pub fn pad_name_16(name: &str) -> [u8; 16] {
    let mut result = [0u8; 16];
    let bytes = name.as_bytes();
    let len = bytes.len().min(16);
    result[..len].copy_from_slice(&bytes[..len]);
    result
}

fn digital_channel_name(word_idx: usize, bit_idx: usize) -> String {
    if word_idx == 0 {
        format!("D{:02}", bit_idx)
    } else {
        format!("D{:02}_{}", bit_idx, word_idx)
    }
}

fn write_channel_names(
    buf: &mut Vec<u8>,
    phasor_names: &[String],
    analog_names: &[String],
    digital_count: u16,
) {
    let dgnmr = digital_count as usize;

    for name in phasor_names {
        buf.extend_from_slice(&pad_name_16(name));
    }

    for name in analog_names {
        buf.extend_from_slice(&pad_name_16(name));
    }

    for word_idx in 0..dgnmr {
        for bit_idx in 0..16 {
            let name = digital_channel_name(word_idx, bit_idx);
            buf.extend_from_slice(&pad_name_16(&name));
        }
    }
}

/// Configuration for a single PMU within a CFG-2 frame.
/// Describes channel layout, encoding format, and unit scaling.
#[derive(Debug, Clone)]
pub struct PmuConfig {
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
pub struct PmuConfigBuilder {
    stn: Option<String>,
    idcode: Option<u16>,
    format_flags: Option<FormatFlags>,
    phasor_names: Vec<String>,
    phasor_units: Vec<PhUnit>,
    analog_names: Vec<String>,
    analog_units: Vec<AnUnit>,
    digital_count: u16,
    digital_units: Vec<DigUnit>,
    nominal_freq: Option<NominalFreq>,
    config_count: Option<u16>,
}

impl PmuConfigBuilder {
    pub fn new() -> Self {
        Self {
            stn: None,
            idcode: None,
            format_flags: None,
            phasor_names: Vec::new(),
            phasor_units: Vec::new(),
            analog_names: Vec::new(),
            analog_units: Vec::new(),
            digital_count: 0,
            digital_units: Vec::new(),
            nominal_freq: None,
            config_count: None,
        }
    }

    pub fn stn(mut self, stn: impl Into<String>) -> Self {
        self.stn = Some(stn.into());
        self
    }

    pub fn idcode(mut self, idcode: u16) -> Self {
        self.idcode = Some(idcode);
        self
    }

    pub fn format_flags(mut self, format_flags: FormatFlags) -> Self {
        self.format_flags = Some(format_flags);
        self
    }

    pub fn add_phasor(mut self, name: impl Into<String>, unit: PhUnit) -> Self {
        self.phasor_names.push(name.into());
        self.phasor_units.push(unit);
        self
    }

    pub fn phasors(mut self, names: Vec<String>, units: Vec<PhUnit>) -> Self {
        self.phasor_names = names;
        self.phasor_units = units;
        self
    }

    pub fn add_analog(mut self, name: impl Into<String>, unit: AnUnit) -> Self {
        self.analog_names.push(name.into());
        self.analog_units.push(unit);
        self
    }

    pub fn analogs(mut self, names: Vec<String>, units: Vec<AnUnit>) -> Self {
        self.analog_names = names;
        self.analog_units = units;
        self
    }

    pub fn digital_count(mut self, count: u16) -> Self {
        self.digital_count = count;
        self
    }

    pub fn digital_units(mut self, units: Vec<DigUnit>) -> Self {
        self.digital_units = units;
        self
    }

    pub fn nominal_freq(mut self, freq: NominalFreq) -> Self {
        self.nominal_freq = Some(freq);
        self
    }

    pub fn config_count(mut self, count: u16) -> Self {
        self.config_count = Some(count);
        self
    }

    pub fn build(self) -> Result<PmuConfig, C37Error> {
        let stn = self.stn.ok_or(C37Error::MissingField("stn"))?;
        let idcode = self.idcode.ok_or(C37Error::MissingField("idcode"))?;
        let format_flags = self
            .format_flags
            .ok_or(C37Error::MissingField("format_flags"))?;
        let nominal_freq = self
            .nominal_freq
            .ok_or(C37Error::MissingField("nominal_freq"))?;
        let config_count = self
            .config_count
            .ok_or(C37Error::MissingField("config_count"))?;

        if idcode == 0 || idcode == 65535 {
            return Err(C37Error::InvalidIdCode(idcode));
        }
        if self.phasor_names.len() != self.phasor_units.len() {
            return Err(C37Error::ChannelCountMismatch {
                field: "phasor",
                config: self.phasor_names.len(),
                data: self.phasor_units.len(),
            });
        }
        if self.analog_names.len() != self.analog_units.len() {
            return Err(C37Error::ChannelCountMismatch {
                field: "analog",
                config: self.analog_names.len(),
                data: self.analog_units.len(),
            });
        }

        let digital_units = if self.digital_units.is_empty() && self.digital_count > 0 {
            vec![DigUnit::default(); self.digital_count as usize]
        } else if !self.digital_units.is_empty() {
            if self.digital_units.len() != self.digital_count as usize {
                return Err(C37Error::ChannelCountMismatch {
                    field: "digital",
                    config: self.digital_count as usize,
                    data: self.digital_units.len(),
                });
            }
            self.digital_units
        } else {
            Vec::new()
        };

        Ok(PmuConfig {
            stn,
            idcode,
            format_flags,
            phasor_names: self.phasor_names,
            phasor_units: self.phasor_units,
            analog_names: self.analog_names,
            analog_units: self.analog_units,
            digital_count: self.digital_count,
            digital_units,
            nominal_freq,
            config_count,
        })
    }
}

impl Default for PmuConfigBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl PmuConfig {
    fn write_to(&self, buf: &mut Vec<u8>) {
        buf.extend_from_slice(&pad_name_16(&self.stn));
        buf.write_u16::<BigEndian>(self.idcode)
            .expect("writing to Vec<u8> cannot fail");
        buf.write_u16::<BigEndian>(self.format_flags.to_u16())
            .expect("writing to Vec<u8> cannot fail");

        let phnmr = self.phasor_names.len() as u16;
        let annmr = self.analog_names.len() as u16;
        let dgnmr = self.digital_count;

        buf.write_u16::<BigEndian>(phnmr)
            .expect("writing to Vec<u8> cannot fail");
        buf.write_u16::<BigEndian>(annmr)
            .expect("writing to Vec<u8> cannot fail");
        buf.write_u16::<BigEndian>(dgnmr)
            .expect("writing to Vec<u8> cannot fail");

        write_channel_names(
            buf,
            &self.phasor_names,
            &self.analog_names,
            self.digital_count,
        );

        for unit in &self.phasor_units {
            buf.write_u32::<BigEndian>(unit.to_u32())
                .expect("writing to Vec<u8> cannot fail");
        }

        for unit in &self.analog_units {
            buf.write_u32::<BigEndian>(unit.to_u32())
                .expect("writing to Vec<u8> cannot fail");
        }

        for unit in &self.digital_units {
            buf.write_u32::<BigEndian>(unit.to_u32())
                .expect("writing to Vec<u8> cannot fail");
        }

        buf.write_u16::<BigEndian>(self.nominal_freq.to_fnom_u16())
            .expect("writing to Vec<u8> cannot fail");
        buf.write_u16::<BigEndian>(self.config_count)
            .expect("writing to Vec<u8> cannot fail");
    }
}

/// IEEE C37.118.2 Configuration Frame 2. Describes the stream layout
/// including one or more PMU configurations, FRACSEC time base, and reporting rate.
#[derive(Debug, Clone)]
pub struct ConfigFrame2 {
    pub time_base: u32,
    pub pmu_configs: Vec<PmuConfig>,
    pub data_rate: i16,
}

impl ConfigFrame2 {
    pub fn new(time_base: u32, pmu_configs: Vec<PmuConfig>, data_rate: i16) -> Self {
        Self {
            time_base,
            pmu_configs,
            data_rate,
        }
    }

    fn write_payload(&self, buf: &mut Vec<u8>) {
        buf.write_u32::<BigEndian>(self.time_base & 0x00FFFFFF)
            .expect("writing to Vec<u8> cannot fail");
        buf.write_u16::<BigEndian>(self.pmu_configs.len() as u16)
            .expect("writing to Vec<u8> cannot fail");

        for pmu in &self.pmu_configs {
            pmu.write_to(buf);
        }

        buf.write_i16::<BigEndian>(self.data_rate)
            .expect("writing to Vec<u8> cannot fail");
    }
}

/// Serialize a CFG-1 or CFG-2 frame.
///
/// Both share an identical binary payload per IEEE C37.118.2; only the sync
/// word differs. Pass `FrameType::Cfg1` or `FrameType::Cfg2`.
pub fn write_config_frame(
    cfg: &ConfigFrame2,
    frame_type: FrameType,
    stream_idcode: u16,
    soc: u32,
    fracsec: FracSec,
) -> Result<Vec<u8>, C37Error> {
    let header = CommonHeader::new(frame_type, stream_idcode, soc, fracsec)?;
    let mut buf = Vec::new();
    write_header(&mut buf, &header);
    cfg.write_payload(&mut buf);
    finalize_frame(&mut buf)?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::c37118::types::config::{NominalFreq, PhUnit};
    use crate::c37118::types::format::{DataType, FormatFlags, PhasorNotation};
    use crate::c37118::types::time::TimeQuality;
    use crate::test_helpers::pmu::create_test_pmu_config;

    #[test]
    fn test_pad_name_16_basic() {
        let padded = pad_name_16("TEST");
        assert_eq!(&padded[..4], b"TEST");
        assert_eq!(&padded[4..], &[0u8; 12]);
    }

    #[test]
    fn test_pad_name_16_truncate() {
        let padded = pad_name_16("THIS_IS_A_VERY_LONG_NAME_EXCEEDING_16_CHARS");
        assert_eq!(&padded[..16], b"THIS_IS_A_VERY_L");
    }

    #[test]
    fn test_pad_name_16_empty() {
        let padded = pad_name_16("");
        assert_eq!(padded, [0u8; 16]);
    }

    #[test]
    fn test_pad_name_16_exact_16() {
        let padded = pad_name_16("1234567890123456");
        assert_eq!(&padded[..16], b"1234567890123456");
    }

    #[test]
    fn test_cfg2_sync_word() {
        let pmu = create_test_pmu_config();
        let cfg = ConfigFrame2::new(1000000, vec![pmu], 120);
        let result = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        assert_eq!(&buf[0..2], &[0xAA, 0x32]);
    }

    #[test]
    fn test_cfg2_framesize_matches() {
        let pmu = create_test_pmu_config();
        let cfg = ConfigFrame2::new(1000000, vec![pmu], 120);
        let result = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let framesize = u16::from_be_bytes([buf[2], buf[3]]);
        assert_eq!(framesize as usize, buf.len());
    }

    #[test]
    fn test_cfg2_crc_valid() {
        let pmu = create_test_pmu_config();
        let cfg = ConfigFrame2::new(1000000, vec![pmu], 120);
        let result = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let computed = compute_crc(&buf);
        assert_eq!(computed, 0x0000, "CRC residue must be zero");
    }

    #[test]
    fn test_cfg2_time_base_masked() {
        let pmu = create_test_pmu_config();
        let cfg = ConfigFrame2::new(0xFF_FF_FF_FF, vec![pmu], 120);
        let result = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let time_base = u32::from_be_bytes([buf[14], buf[15], buf[16], buf[17]]);
        assert_eq!(time_base, 0x00FF_FFFF, "Upper 8 bits must be zero");
    }

    #[test]
    fn test_cfg2_channel_names_padded() {
        let pmu = create_test_pmu_config();
        let cfg = ConfigFrame2::new(1000000, vec![pmu.clone()], 120);
        let result = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let stn_start = 20;
        let name_len = pmu.stn.len();
        assert_eq!(
            buf[stn_start + name_len],
            0x00,
            "Station name should be null-padded"
        );
    }

    #[test]
    fn test_cfg2_phunit_float32_zero_scale() {
        let pmu = PmuConfigBuilder::new()
            .stn("TEST")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Float32,
                DataType::Int16,
                DataType::Int16,
            ))
            .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 0)])
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();
        let cfg = ConfigFrame2::new(1000000, vec![pmu], 120);
        let result = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let phunit_start = 14 + 4 + 2 + 16 + 2 + 2 + 2 + 2 + 2 + 16;
        let phunit = u32::from_be_bytes([
            buf[phunit_start],
            buf[phunit_start + 1],
            buf[phunit_start + 2],
            buf[phunit_start + 3],
        ]);
        assert_eq!(
            phunit & 0xFFFFFF,
            0,
            "PHUNIT lower 24 bits should be zero for float32"
        );
    }

    #[test]
    fn test_cfg2_data_rate_positive() {
        let pmu = create_test_pmu_config();
        let cfg = ConfigFrame2::new(1000000, vec![pmu], 120);
        let result = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let data_rate_offset = buf.len() - 4;
        let data_rate = i16::from_be_bytes([buf[data_rate_offset], buf[data_rate_offset + 1]]);
        assert_eq!(
            data_rate, 120,
            "Data rate should be positive (frames per second)"
        );
    }

    #[test]
    fn test_cfg2_multiple_pmus() {
        let pmu1 = create_test_pmu_config();
        let pmu2 = PmuConfigBuilder::new()
            .stn("SECOND")
            .idcode(2)
            .format_flags(FormatFlags::new(
                PhasorNotation::Rectangular,
                DataType::Int16,
                DataType::Int16,
                DataType::Int16,
            ))
            .phasors(
                vec!["VA".to_string(), "IA".to_string()],
                vec![PhUnit::new(false, 1000), PhUnit::new(true, 1000)],
            )
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();
        let cfg = ConfigFrame2::new(1000000, vec![pmu1, pmu2], 60);
        let result = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let computed = compute_crc(&buf);
        assert_eq!(
            computed, 0x0000,
            "CRC residue must be zero for multi-PMU config"
        );
    }

    #[test]
    fn test_cfg2_invalid_idcode() {
        let pmu = PmuConfigBuilder::new()
            .stn("TEST")
            .idcode(0)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Float32,
                DataType::Float32,
                DataType::Float32,
            ))
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build();
        assert!(pmu.is_err());
        assert!(matches!(pmu.unwrap_err(), C37Error::InvalidIdCode(0)));
    }

    #[test]
    fn test_cfg2_mismatched_channel_count() {
        let pmu = PmuConfigBuilder::new()
            .stn("TEST")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Float32,
                DataType::Float32,
                DataType::Float32,
            ))
            .phasors(vec!["VA".to_string()], vec![])
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build();
        assert!(pmu.is_err());
    }

    #[test]
    fn test_cfg2_invalid_idcode_65535() {
        let pmu = PmuConfigBuilder::new()
            .stn("TEST")
            .idcode(65535)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Float32,
                DataType::Float32,
                DataType::Float32,
            ))
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build();
        assert!(pmu.is_err());
        assert!(matches!(pmu.unwrap_err(), C37Error::InvalidIdCode(65535)));
    }

    #[test]
    fn test_cfg2_empty_pmu_configs() {
        let cfg = ConfigFrame2::new(1000000, vec![], 120);
        let result = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let computed = compute_crc(&buf);
        assert_eq!(
            computed, 0x0000,
            "CRC residue must be zero for empty config"
        );
    }

    #[test]
    fn test_cfg2_negative_data_rate() {
        let pmu = create_test_pmu_config();
        let cfg = ConfigFrame2::new(1000000, vec![pmu], -1);
        let result = write_config_frame(
            &cfg,
            FrameType::Cfg2,
            1,
            0,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let data_rate_offset = buf.len() - 4;
        let data_rate = i16::from_be_bytes([buf[data_rate_offset], buf[data_rate_offset + 1]]);
        assert_eq!(
            data_rate, -1,
            "Data rate should be negative (1 frame per N seconds)"
        );
    }

    #[test]
    fn test_cfg1_sync_word_is_0xaa22() {
        let pmu = create_test_pmu_config();
        let cfg = ConfigFrame2::new(1000000, vec![pmu], 120);
        let buf = write_config_frame(
            &cfg,
            FrameType::Cfg1,
            1,
            0,
            FracSec::new(TimeQuality::new(0), 0),
        )
        .unwrap();
        assert_eq!(&buf[0..2], &[0xAA, 0x22], "CFG-1 sync word must be 0xAA22");
    }

    #[test]
    fn test_cfg1_and_cfg2_identical_payload() {
        let pmu = create_test_pmu_config();
        let cfg = ConfigFrame2::new(1000000, vec![pmu], 120);
        let fracsec = FracSec::new(TimeQuality::new(0), 0);
        let buf1 = write_config_frame(&cfg, FrameType::Cfg1, 1, 0, fracsec).unwrap();
        let buf2 = write_config_frame(&cfg, FrameType::Cfg2, 1, 0, fracsec).unwrap();
        // Bytes 2..len-2 are FRAMESIZE + header-tail + payload; CRC differs because sync word differs
        assert_eq!(buf1.len(), buf2.len(), "frames must be the same length");
        assert_eq!(
            buf1[2..buf1.len() - 2],
            buf2[2..buf2.len() - 2],
            "CFG-1 and CFG-2 must have identical payload (differ only in sync word and CRC)"
        );
    }

    #[test]
    fn test_cfg1_crc_valid() {
        let pmu = create_test_pmu_config();
        let cfg = ConfigFrame2::new(1000000, vec![pmu], 120);
        let buf = write_config_frame(
            &cfg,
            FrameType::Cfg1,
            1,
            0,
            FracSec::new(TimeQuality::new(0), 0),
        )
        .unwrap();
        assert_eq!(compute_crc(&buf), 0x0000, "CFG-1 CRC residue must be zero");
    }
}
