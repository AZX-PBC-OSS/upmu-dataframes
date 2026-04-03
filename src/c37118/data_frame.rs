use crate::c37118::common::{CommonHeader, finalize_frame, write_header};
use crate::c37118::config_frame::{ConfigFrame2, PmuConfig};
use crate::c37118::error::C37Error;
use crate::c37118::scales::{
    DFREQ_INT16_SCALE, FREQ_INT16_SCALE, PHASOR_INT16_SCALE_ANGLE, anunit_to_analog_scale,
    phunit_to_magnitude_scale,
};
use crate::c37118::types::format::{DataType, PhasorNotation};
use crate::c37118::types::phasor::PhasorData;
#[cfg(test)]
use crate::c37118::types::phasor::PhasorRectangular;
use crate::c37118::types::protocol::FrameType;
use crate::c37118::types::status::StatWord;
use crate::c37118::types::time::FracSec;
use byteorder::{BigEndian, WriteBytesExt};

fn write_f32(buf: &mut Vec<u8>, val: f32) {
    buf.write_f32::<BigEndian>(val)
        .expect("writing f32 to Vec<u8> cannot fail");
}

fn write_i16(buf: &mut Vec<u8>, val: i16) {
    buf.write_i16::<BigEndian>(val)
        .expect("writing i16 to Vec<u8> cannot fail");
}

fn write_u16(buf: &mut Vec<u8>, val: u16) {
    buf.write_u16::<BigEndian>(val)
        .expect("writing u16 to Vec<u8> cannot fail");
}

/// Convert f32 to i16 with scaling and clamping to valid range.
///
/// # Valid Input Ranges for int16
/// - Phasor magnitude: 0 to ~327.67 (scale=100) or 0 to ~3276.7 (scale=10)
/// - Phasor angle: -3.2767 to +3.2767 radians (±187.8°)
/// - FREQ deviation: ±32.767 Hz (scale=1000 = millihertz)
/// - DFREQ: ±327.67 Hz/s (scale=100 = centi-Hz/s)
///
/// # Behavior
/// Values outside valid range are clamped to i16::MIN/i16::MAX to prevent
/// undefined behavior from silent truncation.
fn write_scaled_f32_as_i16(buf: &mut Vec<u8>, val: f32, scale: f32) {
    let scaled = (val * scale).clamp(i16::MIN as f32, i16::MAX as f32) as i16;
    write_i16(buf, scaled);
}

/// Measurement data for a single PMU within a data frame.
#[derive(Debug, Clone)]
pub struct PmuData {
    pub stat: StatWord,
    pub phasors: Vec<PhasorData>,
    pub freq_deviation: f32,
    pub dfreq: f32,
    pub analogs: Vec<f32>,
    pub digitals: Vec<u16>,
}

impl PmuData {
    pub fn new(
        stat: StatWord,
        phasors: Vec<PhasorData>,
        freq_deviation: f32,
        dfreq: f32,
        analogs: Vec<f32>,
        digitals: Vec<u16>,
    ) -> Self {
        Self {
            stat,
            phasors,
            freq_deviation,
            dfreq,
            analogs,
            digitals,
        }
    }
}

/// IEEE C37.118.2 data frame containing measurement data for one or more PMUs.
#[derive(Debug, Clone)]
pub struct DataFrame {
    pub pmu_data: Vec<PmuData>,
}

impl DataFrame {
    pub fn new(pmu_data: Vec<PmuData>) -> Self {
        Self { pmu_data }
    }
}

fn validate_pmu_data(pmu_data: &PmuData, cfg: &PmuConfig) -> Result<(), C37Error> {
    let phnmr = cfg.phasor_names.len();
    let annmr = cfg.analog_names.len();
    let dgnmr = cfg.digital_count as usize;

    if pmu_data.phasors.len() != phnmr {
        return Err(C37Error::ChannelCountMismatch {
            field: "phasor",
            config: phnmr,
            data: pmu_data.phasors.len(),
        });
    }
    if pmu_data.analogs.len() != annmr {
        return Err(C37Error::ChannelCountMismatch {
            field: "analog",
            config: annmr,
            data: pmu_data.analogs.len(),
        });
    }
    if pmu_data.digitals.len() != dgnmr {
        return Err(C37Error::ChannelCountMismatch {
            field: "digital",
            config: dgnmr,
            data: pmu_data.digitals.len(),
        });
    }
    Ok(())
}

fn write_phasors(
    buf: &mut Vec<u8>,
    phasors: &[PhasorData],
    cfg: &PmuConfig,
) -> Result<(), C37Error> {
    let is_polar = matches!(cfg.format_flags.phasor_notation, PhasorNotation::Polar);
    let is_float = matches!(cfg.format_flags.phasor_type, DataType::Float32);

    if is_float {
        for phasor in phasors {
            match (phasor, is_polar) {
                (PhasorData::Polar(p), true) => {
                    write_f32(buf, p.magnitude);
                    write_f32(buf, p.angle_rad);
                }
                (PhasorData::Rectangular(_), true) => {
                    return Err(C37Error::PhasorFormatMismatch {
                        expected: "polar",
                        actual: "rectangular",
                    });
                }
                (PhasorData::Rectangular(p), false) => {
                    write_f32(buf, p.real);
                    write_f32(buf, p.imaginary);
                }
                (PhasorData::Polar(_), false) => {
                    return Err(C37Error::PhasorFormatMismatch {
                        expected: "rectangular",
                        actual: "polar",
                    });
                }
            }
        }
    } else {
        for (phasor, phunit) in phasors.iter().zip(cfg.phasor_units.iter()) {
            let magnitude_scale = phunit_to_magnitude_scale(phunit.scale);
            match (phasor, is_polar) {
                (PhasorData::Polar(p), true) => {
                    write_scaled_f32_as_i16(buf, p.magnitude, magnitude_scale);
                    write_scaled_f32_as_i16(buf, p.angle_rad, PHASOR_INT16_SCALE_ANGLE);
                }
                (PhasorData::Rectangular(_), true) => {
                    return Err(C37Error::PhasorFormatMismatch {
                        expected: "polar",
                        actual: "rectangular",
                    });
                }
                (PhasorData::Rectangular(p), false) => {
                    write_scaled_f32_as_i16(buf, p.real, magnitude_scale);
                    write_scaled_f32_as_i16(buf, p.imaginary, magnitude_scale);
                }
                (PhasorData::Polar(_), false) => {
                    return Err(C37Error::PhasorFormatMismatch {
                        expected: "rectangular",
                        actual: "polar",
                    });
                }
            }
        }
    }
    Ok(())
}

fn write_freq_dfreq(buf: &mut Vec<u8>, pmu_data: &PmuData, cfg: &PmuConfig) {
    match cfg.format_flags.freq_type {
        DataType::Float32 => {
            write_f32(buf, pmu_data.freq_deviation);
            write_f32(buf, pmu_data.dfreq);
        }
        DataType::Int16 => {
            write_scaled_f32_as_i16(buf, pmu_data.freq_deviation, FREQ_INT16_SCALE);
            write_scaled_f32_as_i16(buf, pmu_data.dfreq, DFREQ_INT16_SCALE);
        }
    }
}

fn write_analogs(buf: &mut Vec<u8>, analogs: &[f32], cfg: &PmuConfig) {
    match cfg.format_flags.analog_type {
        DataType::Float32 => {
            for &val in analogs {
                write_f32(buf, val);
            }
        }
        DataType::Int16 => {
            for (val, anunit) in analogs.iter().zip(cfg.analog_units.iter()) {
                let scale = anunit_to_analog_scale(anunit.scale);
                write_scaled_f32_as_i16(buf, *val, scale);
            }
        }
    }
}

fn write_digitals(buf: &mut Vec<u8>, digitals: &[u16]) {
    for &val in digitals {
        buf.write_u16::<BigEndian>(val)
            .expect("writing u16 to Vec<u8> cannot fail");
    }
}

fn write_pmu_data(buf: &mut Vec<u8>, pmu_data: &PmuData, cfg: &PmuConfig) -> Result<(), C37Error> {
    write_u16(buf, pmu_data.stat.to_u16());
    write_phasors(buf, &pmu_data.phasors, cfg)?;
    write_freq_dfreq(buf, pmu_data, cfg);
    write_analogs(buf, &pmu_data.analogs, cfg);
    write_digitals(buf, &pmu_data.digitals);
    Ok(())
}

pub fn write_data_frame(
    df: &DataFrame,
    cfg: &ConfigFrame2,
    stream_idcode: u16,
    soc: u32,
    fracsec: FracSec,
) -> Result<Vec<u8>, C37Error> {
    if df.pmu_data.len() != cfg.pmu_configs.len() {
        return Err(C37Error::ChannelCountMismatch {
            field: "pmu",
            config: cfg.pmu_configs.len(),
            data: df.pmu_data.len(),
        });
    }

    for (pmu_data, pmu_cfg) in df.pmu_data.iter().zip(cfg.pmu_configs.iter()) {
        validate_pmu_data(pmu_data, pmu_cfg)?;
    }

    let header = CommonHeader::new(FrameType::Data, stream_idcode, soc, fracsec)?;
    let mut buf = Vec::new();
    write_header(&mut buf, &header);

    for (pmu_data, pmu_cfg) in df.pmu_data.iter().zip(cfg.pmu_configs.iter()) {
        write_pmu_data(&mut buf, pmu_data, pmu_cfg)?;
    }

    finalize_frame(&mut buf)?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::c37118::common::compute_crc;
    use crate::c37118::config_frame::{ConfigFrame2, PmuConfig, PmuConfigBuilder};
    use crate::c37118::types::config::{NominalFreq, PhUnit};
    use crate::c37118::types::format::{DataType, FormatFlags, PhasorNotation};
    use crate::c37118::types::phasor::{PhasorData, PhasorPolar};
    use crate::c37118::types::time::TimeQuality;
    use crate::test_helpers::pmu::create_test_pmu_config as make_pmu_cfg;

    #[allow(dead_code)]
    fn make_pmu_config_with_names(names: Vec<String>) -> PmuConfig {
        PmuConfigBuilder::new()
            .stn("TESTPMU")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Float32,
                DataType::Float32,
                DataType::Float32,
            ))
            .phasors(
                names,
                vec![
                    PhUnit::new(false, 0),
                    PhUnit::new(false, 0),
                    PhUnit::new(false, 0),
                    PhUnit::new(false, 0),
                    PhUnit::new(true, 0),
                    PhUnit::new(true, 0),
                    PhUnit::new(true, 0),
                    PhUnit::new(true, 0),
                ],
            )
            .digital_count(0)
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap()
    }

    fn create_test_pmu_data() -> PmuData {
        let phasors = vec![
            PhasorData::Polar(PhasorPolar::new(120.0, 0.0)),
            PhasorData::Polar(PhasorPolar::new(120.0, -2.0944)),
            PhasorData::Polar(PhasorPolar::new(120.0, 2.0944)),
            PhasorData::Polar(PhasorPolar::new(120.0, 0.0)),
            PhasorData::Polar(PhasorPolar::new(5.0, 0.5)),
            PhasorData::Polar(PhasorPolar::new(5.0, -1.5944)),
            PhasorData::Polar(PhasorPolar::new(5.0, 2.5944)),
            PhasorData::Polar(PhasorPolar::new(5.0, 0.5)),
        ];
        PmuData::new(
            StatWord::new().with_data_error(crate::c37118::types::status::DataError::Good),
            phasors,
            0.0,
            0.0,
            vec![],
            vec![],
        )
    }

    #[test]
    fn test_data_frame_sync_word() {
        let pmu_cfg = make_pmu_cfg();
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);
        let pmu_data = create_test_pmu_data();
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        assert_eq!(&buf[0..2], &[0xAA, 0x02]);
    }

    #[test]
    fn test_data_frame_framesize_90_bytes() {
        let pmu_cfg = make_pmu_cfg();
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);
        let pmu_data = create_test_pmu_data();
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let framesize = u16::from_be_bytes([buf[2], buf[3]]);
        assert_eq!(framesize as usize, buf.len());
        assert_eq!(buf.len(), 90);
    }

    #[test]
    fn test_data_frame_crc_valid() {
        let pmu_cfg = make_pmu_cfg();
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);
        let pmu_data = create_test_pmu_data();
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let computed = compute_crc(&buf);
        assert_eq!(computed, 0x0000, "CRC residue must be zero");
    }

    #[test]
    fn test_data_frame_phasor_count_mismatch() {
        let pmu_cfg = make_pmu_cfg();
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);
        let phasors = vec![PhasorData::Polar(PhasorPolar::new(120.0, 0.0))];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 0.0, 0.0, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            C37Error::ChannelCountMismatch {
                field: "phasor",
                ..
            }
        ));
    }

    #[test]
    fn test_data_frame_analog_count_mismatch() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TESTPMU")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Float32,
                DataType::Float32,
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
        let phasors = vec![PhasorData::Polar(PhasorPolar::new(120.0, 0.0))];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 0.0, 0.0, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            C37Error::ChannelCountMismatch {
                field: "analog",
                ..
            }
        ));
    }

    #[test]
    fn test_data_frame_digital_count_mismatch() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TESTPMU")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Float32,
                DataType::Float32,
                DataType::Float32,
            ))
            .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 0)])
            .digital_count(1)
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);
        let phasors = vec![PhasorData::Polar(PhasorPolar::new(120.0, 0.0))];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 0.0, 0.0, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            C37Error::ChannelCountMismatch {
                field: "digital",
                ..
            }
        ));
    }

    #[test]
    fn test_data_frame_pmu_count_mismatch() {
        let pmu_cfg = make_pmu_cfg();
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);
        let pmu_data = create_test_pmu_data();
        let df = DataFrame::new(vec![pmu_data.clone(), pmu_data.clone()]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            C37Error::ChannelCountMismatch { field: "pmu", .. }
        ));
    }

    #[test]
    fn test_data_frame_int16_polar_phasors() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TESTPMU")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Int16,
                DataType::Float32,
                DataType::Float32,
            ))
            .phasors(
                vec!["VA".to_string(), "VB".to_string()],
                vec![PhUnit::new(false, 0), PhUnit::new(false, 0)],
            )
            .digital_count(0)
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);
        let phasors = vec![
            PhasorData::Polar(PhasorPolar::new(120.0, 1.0)),
            PhasorData::Polar(PhasorPolar::new(120.0, 2.0)),
        ];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 0.0, 0.0, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let computed = compute_crc(&buf);
        assert_eq!(computed, 0x0000);
        let expected_size = 14 + 2 + 2 * 4 + 4 + 4 + 2;
        assert_eq!(buf.len(), expected_size);
    }

    #[test]
    fn test_data_frame_rectangular_float32() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TESTPMU")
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
        let phasors = vec![PhasorData::Rectangular(
            crate::c37118::types::phasor::PhasorRectangular::new(100.0, 50.0),
        )];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 0.0, 0.0, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let computed = compute_crc(&buf);
        assert_eq!(computed, 0x0000);
    }

    #[test]
    fn test_data_frame_rectangular_int16() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TESTPMU")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Rectangular,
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
        let phasors = vec![PhasorData::Rectangular(
            crate::c37118::types::phasor::PhasorRectangular::new(100.0, 50.0),
        )];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 0.0, 0.0, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let computed = compute_crc(&buf);
        assert_eq!(computed, 0x0000);
    }

    #[test]
    fn test_data_frame_int16_freq_dfreq() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TESTPMU")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Float32,
                DataType::Float32,
                DataType::Int16,
            ))
            .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 0)])
            .digital_count(0)
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);
        let phasors = vec![PhasorData::Polar(PhasorPolar::new(120.0, 0.0))];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 0.05, -0.1, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let computed = compute_crc(&buf);
        assert_eq!(computed, 0x0000);
        let freq_offset = 14 + 2 + 8;
        let freq_val = i16::from_be_bytes([buf[freq_offset], buf[freq_offset + 1]]);
        assert_eq!(freq_val, 50);
        let dfreq_val = i16::from_be_bytes([buf[freq_offset + 2], buf[freq_offset + 3]]);
        assert_eq!(dfreq_val, -10);
    }

    #[test]
    fn test_data_frame_int16_analogs() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TESTPMU")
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
        let phasors = vec![PhasorData::Polar(PhasorPolar::new(120.0, 0.0))];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 0.0, 0.0, vec![1.5], vec![]);
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let computed = compute_crc(&buf);
        assert_eq!(computed, 0x0000);
        let analog_offset = 14 + 2 + 8 + 4 + 4;
        let analog_val = i16::from_be_bytes([buf[analog_offset], buf[analog_offset + 1]]);
        assert_eq!(analog_val, 1500);
    }

    #[test]
    fn test_data_frame_with_digitals() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TESTPMU")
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
        let phasors = vec![PhasorData::Polar(PhasorPolar::new(120.0, 0.0))];
        let pmu_data = PmuData::new(
            StatWord::new(),
            phasors,
            0.0,
            0.0,
            vec![],
            vec![0x0001, 0x0002],
        );
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let computed = compute_crc(&buf);
        assert_eq!(computed, 0x0000);
    }

    #[test]
    fn test_data_frame_multiple_pmus() {
        let pmu_cfg = make_pmu_cfg();
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg.clone(), pmu_cfg], 120);
        let pmu_data = create_test_pmu_data();
        let df = DataFrame::new(vec![pmu_data.clone(), pmu_data.clone()]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let computed = compute_crc(&buf);
        assert_eq!(computed, 0x0000);
        let expected = 14 + 2 * (2 + 8 * 8 + 4 + 4) + 2;
        assert_eq!(buf.len(), expected);
    }

    #[test]
    fn test_data_frame_float_freq_preserves_value() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TESTPMU")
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
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);
        let phasors = vec![PhasorData::Polar(PhasorPolar::new(120.0, 0.0))];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 0.123, 0.456, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let freq_offset = 14 + 2 + 8;
        let freq_val = f32::from_be_bytes([
            buf[freq_offset],
            buf[freq_offset + 1],
            buf[freq_offset + 2],
            buf[freq_offset + 3],
        ]);
        assert!((freq_val - 0.123).abs() < 0.001);
        let dfreq_val = f32::from_be_bytes([
            buf[freq_offset + 4],
            buf[freq_offset + 5],
            buf[freq_offset + 6],
            buf[freq_offset + 7],
        ]);
        assert!((dfreq_val - 0.456).abs() < 0.001);
    }

    #[test]
    fn test_data_frame_polar_format_with_rectangular_phasor_error() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TESTPMU")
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
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);
        let phasors = vec![PhasorData::Rectangular(
            crate::c37118::types::phasor::PhasorRectangular::new(100.0, 50.0),
        )];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 0.0, 0.0, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            C37Error::PhasorFormatMismatch {
                expected: "polar",
                actual: "rectangular"
            }
        ));
    }

    #[test]
    fn test_data_frame_rectangular_format_with_polar_phasor_error() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TESTPMU")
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
        let phasors = vec![PhasorData::Polar(PhasorPolar::new(120.0, 0.0))];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 0.0, 0.0, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            C37Error::PhasorFormatMismatch {
                expected: "rectangular",
                actual: "polar"
            }
        ));
    }

    #[test]
    fn test_data_frame_int16_phasor_bytes() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TESTPMU")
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
        let phasors = vec![PhasorData::Polar(PhasorPolar::new(1.5, 0.5))];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 0.0, 0.0, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let mag_offset = 14 + 2;
        let expected_mag = (1.5 * 1000.0) as i16;
        let actual_mag = i16::from_be_bytes([buf[mag_offset], buf[mag_offset + 1]]);
        assert_eq!(actual_mag, expected_mag);
        let expected_ang = (0.5 * 10000.0) as i16;
        let actual_ang = i16::from_be_bytes([buf[mag_offset + 2], buf[mag_offset + 3]]);
        assert_eq!(actual_ang, expected_ang);
    }

    #[test]
    fn test_data_frame_int16_8_phasors_framesize_54() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TESTPMU")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Int16,
                DataType::Int16,
                DataType::Int16,
            ))
            .phasors(
                vec![
                    "VA".to_string(),
                    "VB".to_string(),
                    "VC".to_string(),
                    "VS".to_string(),
                    "IA".to_string(),
                    "IB".to_string(),
                    "IC".to_string(),
                    "IS".to_string(),
                ],
                vec![
                    PhUnit::new(false, 1000),
                    PhUnit::new(false, 1000),
                    PhUnit::new(false, 1000),
                    PhUnit::new(false, 1000),
                    PhUnit::new(true, 1000),
                    PhUnit::new(true, 1000),
                    PhUnit::new(true, 1000),
                    PhUnit::new(true, 1000),
                ],
            )
            .digital_count(0)
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);
        let phasors = vec![
            PhasorData::Polar(PhasorPolar::new(120.0, 0.0)),
            PhasorData::Polar(PhasorPolar::new(120.0, -2.0944)),
            PhasorData::Polar(PhasorPolar::new(120.0, 2.0944)),
            PhasorData::Polar(PhasorPolar::new(120.0, 0.0)),
            PhasorData::Polar(PhasorPolar::new(5.0, 0.5)),
            PhasorData::Polar(PhasorPolar::new(5.0, -1.5944)),
            PhasorData::Polar(PhasorPolar::new(5.0, 2.5944)),
            PhasorData::Polar(PhasorPolar::new(5.0, 0.5)),
        ];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 0.0, 0.0, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        assert_eq!(
            buf.len(),
            54,
            "8 int16 polar phasors + int16 freq/dfreq = 54 bytes"
        );
    }

    #[test]
    fn test_data_frame_int16_phasor_precision_bounds() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TESTPMU")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Int16,
                DataType::Int16,
                DataType::Int16,
            ))
            .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 1000)])
            .digital_count(0)
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);
        let phasors = vec![PhasorData::Polar(PhasorPolar::new(100.0, 1.23456))];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 0.05, 0.5, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();

        let angle_raw = i16::from_be_bytes([buf[18], buf[19]]);
        let angle_recovered = angle_raw as f32 / 10000.0;
        assert!(
            (angle_recovered - 1.23456).abs() < 0.0001,
            "angle precision within ±0.0001 rad"
        );

        let freq_raw = i16::from_be_bytes([buf[20], buf[21]]);
        let freq_recovered = freq_raw as f32 / 1000.0;
        assert!(
            (freq_recovered - 0.05).abs() < 0.001,
            "freq precision within ±0.001 Hz"
        );

        let dfreq_raw = i16::from_be_bytes([buf[22], buf[23]]);
        let dfreq_recovered = dfreq_raw as f32 / 100.0;
        assert!(
            (dfreq_recovered - 0.5).abs() < 0.01,
            "dfreq precision within ±0.01 Hz/s"
        );
    }

    #[test]
    fn test_data_frame_int16_phunit_scale_roundtrip() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TESTPMU")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Int16,
                DataType::Int16,
                DataType::Int16,
            ))
            .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 1000)])
            .digital_count(0)
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);

        let phasors = vec![PhasorData::Polar(PhasorPolar::new(120.0, 0.5))];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 60.0, 0.1, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();

        let mag_raw = i16::from_be_bytes([buf[16], buf[17]]);
        let scale_factor = phunit_to_magnitude_scale(1000);
        let mag_recovered = mag_raw as f32 / scale_factor;
        assert!(
            (mag_recovered - 120.0).abs() < 0.01,
            "magnitude recovers within precision"
        );
    }

    #[test]
    fn test_write_scaled_f32_as_i16_positive_overflow_clamped() {
        let mut buf = Vec::new();
        let val = 500.0;
        let scale = 100.0;
        write_scaled_f32_as_i16(&mut buf, val, scale);
        let result = i16::from_be_bytes([buf[0], buf[1]]);
        assert_eq!(result, i16::MAX, "overflow should clamp to MAX");
    }

    #[test]
    fn test_write_scaled_f32_as_i16_negative_overflow_clamped() {
        let mut buf = Vec::new();
        let val = -500.0;
        let scale = 100.0;
        write_scaled_f32_as_i16(&mut buf, val, scale);
        let result = i16::from_be_bytes([buf[0], buf[1]]);
        assert_eq!(result, i16::MIN, "negative overflow should clamp to MIN");
    }

    #[test]
    fn test_write_scaled_f32_as_i16_angle_overflow() {
        let mut buf = Vec::new();
        let val = 10.0;
        let scale = 10000.0;
        write_scaled_f32_as_i16(&mut buf, val, scale);
        let result = i16::from_be_bytes([buf[0], buf[1]]);
        assert_eq!(result, i16::MAX, "large angle should clamp to MAX");
    }

    #[test]
    fn test_write_scaled_f32_as_i16_valid_values() {
        let mut buf = Vec::new();
        let val = 100.0;
        let scale = 100.0;
        write_scaled_f32_as_i16(&mut buf, val, scale);
        let result = i16::from_be_bytes([buf[0], buf[1]]);
        assert_eq!(result, 10000);
    }

    #[test]
    fn test_data_frame_int16_negative_freq_deviation() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TESTPMU")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Int16,
                DataType::Int16,
                DataType::Int16,
            ))
            .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 1000)])
            .digital_count(0)
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);
        let phasors = vec![PhasorData::Polar(PhasorPolar::new(120.0, 0.0))];
        let pmu_data = PmuData::new(StatWord::new(), phasors, -0.05, -0.1, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let freq_offset = 14 + 2 + 4;
        let freq_val = i16::from_be_bytes([buf[freq_offset], buf[freq_offset + 1]]);
        assert_eq!(
            freq_val, -50,
            "negative frequency should serialize correctly"
        );
        let dfreq_val = i16::from_be_bytes([buf[freq_offset + 2], buf[freq_offset + 3]]);
        assert_eq!(dfreq_val, -10, "negative dfreq should serialize correctly");
    }

    #[test]
    fn test_data_frame_int16_angle_at_pi_limit() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TESTPMU")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Int16,
                DataType::Int16,
                DataType::Int16,
            ))
            .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 1000)])
            .digital_count(0)
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);
        let phasors = vec![PhasorData::Polar(PhasorPolar::new(120.0, 3.2767))];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 0.0, 0.0, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let angle_offset = 14 + 2 + 2;
        let angle_val = i16::from_be_bytes([buf[angle_offset], buf[angle_offset + 1]]);
        assert_eq!(angle_val, i16::MAX, "angle at limit should clamp to MAX");
    }

    #[test]
    fn test_data_frame_int16_rectangular_roundtrip() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TESTPMU")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Rectangular,
                DataType::Int16,
                DataType::Int16,
                DataType::Int16,
            ))
            .phasors(
                vec!["VA".to_string(), "VB".to_string()],
                vec![PhUnit::new(false, 1000), PhUnit::new(false, 1000)],
            )
            .digital_count(0)
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);
        let phasors = vec![
            PhasorData::Rectangular(PhasorRectangular::new(100.0, 50.0)),
            PhasorData::Rectangular(PhasorRectangular::new(-75.0, 80.0)),
        ];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 0.0, 0.0, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        assert!(
            buf.len() >= 30,
            "rectangular int16 frames should be non-zero, got {}",
            buf.len()
        );

        let real_offset = 14 + 2;
        let real1 = i16::from_be_bytes([buf[real_offset], buf[real_offset + 1]]);
        let imag1 = i16::from_be_bytes([buf[real_offset + 2], buf[real_offset + 3]]);
        assert_eq!(real1, 10000, "real value should serialize correctly");
        assert_eq!(imag1, 5000, "imaginary value should serialize correctly");

        let real2 = i16::from_be_bytes([buf[real_offset + 4], buf[real_offset + 5]]);
        let imag2 = i16::from_be_bytes([buf[real_offset + 6], buf[real_offset + 7]]);
        assert_eq!(real2, -7500, "negative real should serialize correctly");
        assert_eq!(imag2, 8000, "positive imag should serialize correctly");
    }

    #[test]
    fn test_data_frame_int16_magnitude_at_limit() {
        let pmu_cfg = PmuConfigBuilder::new()
            .stn("TESTPMU")
            .idcode(1)
            .format_flags(FormatFlags::new(
                PhasorNotation::Polar,
                DataType::Int16,
                DataType::Int16,
                DataType::Int16,
            ))
            .phasors(vec!["VA".to_string()], vec![PhUnit::new(false, 1000)])
            .digital_count(0)
            .nominal_freq(NominalFreq::Hz60)
            .config_count(1)
            .build()
            .unwrap();
        let cfg = ConfigFrame2::new(1000000, vec![pmu_cfg], 120);
        let phasors = vec![PhasorData::Polar(PhasorPolar::new(327.67, 0.0))];
        let pmu_data = PmuData::new(StatWord::new(), phasors, 0.0, 0.0, vec![], vec![]);
        let df = DataFrame::new(vec![pmu_data]);

        let result = write_data_frame(
            &df,
            &cfg,
            1,
            1234567890,
            FracSec::new(TimeQuality::new(0), 0),
        );
        assert!(result.is_ok());
        let buf = result.unwrap();
        let mag_offset = 14 + 2;
        let mag_val = i16::from_be_bytes([buf[mag_offset], buf[mag_offset + 1]]);
        assert_eq!(mag_val, 32767, "magnitude at max should be MAX");
    }
}
