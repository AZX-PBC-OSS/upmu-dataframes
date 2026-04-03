/// Nominal system frequency for PMU configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NominalFreq {
    /// 50 Hz nominal frequency (Europe/Asia)
    Hz50,
    /// 60 Hz nominal frequency (North America)
    Hz60,
}

impl NominalFreq {
    pub fn to_fnom_u16(&self) -> u16 {
        match self {
            NominalFreq::Hz60 => 0,
            NominalFreq::Hz50 => 1,
        }
    }

    pub fn from_fnom_u16(val: u16) -> Self {
        if val & 1 == 0 {
            NominalFreq::Hz60
        } else {
            NominalFreq::Hz50
        }
    }
}

/// Phasor unit configuration (voltage or current).
#[derive(Debug, Clone, Copy)]
pub struct PhUnit {
    /// True if this is a current phasor, false for voltage
    pub is_current: bool,
    /// Scale factor encoded in lower 24 bits
    pub scale: u32,
}

impl PhUnit {
    pub fn new(is_current: bool, scale: u32) -> Self {
        Self { is_current, scale }
    }

    pub fn to_u32(&self) -> u32 {
        let type_byte = if self.is_current { 0x01 } else { 0x00 };
        (type_byte << 24) | (self.scale & 0xFFFFFF)
    }

    pub fn from_u32(val: u32) -> Self {
        let is_current = ((val >> 24) & 0xFF) == 0x01;
        let scale = val & 0xFFFFFF;
        Self { is_current, scale }
    }
}

/// Analog channel unit configuration.
#[derive(Debug, Clone, Copy)]
pub struct AnUnit {
    /// Analog type (0=single-point-on-wave, 1=peak, 2=rms, 3=reserved)
    pub analog_type: u8,
    /// Scale factor for analog values (24-bit signed range)
    pub scale: i32,
}

impl AnUnit {
    pub fn new(analog_type: u8, scale: i32) -> Self {
        Self { analog_type, scale }
    }

    pub fn to_u32(&self) -> u32 {
        debug_assert!(
            (-8_388_608..=8_388_607).contains(&self.scale),
            "AnUnit scale {} is out of 24-bit signed range [-8388608, 8388607]",
            self.scale
        );
        let type_byte = self.analog_type & 0x0F;
        (type_byte as u32) << 24 | ((self.scale as u32) & 0xFFFFFF)
    }

    pub fn from_u32(val: u32) -> Self {
        let analog_type = ((val >> 24) & 0x0F) as u8;
        let raw_scale = val & 0xFFFFFF;
        let scale = if raw_scale & 0x800000 != 0 {
            (raw_scale as i32) | !0xFFFFFF
        } else {
            raw_scale as i32
        };
        Self { analog_type, scale }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DigUnit {
    pub normal_status: u16,
    pub valid_bits: u16,
}

impl DigUnit {
    pub fn new(normal_status: u16, valid_bits: u16) -> Self {
        Self {
            normal_status,
            valid_bits,
        }
    }

    pub fn to_u32(&self) -> u32 {
        ((self.normal_status as u32) << 16) | (self.valid_bits as u32)
    }

    pub fn from_u32(val: u32) -> Self {
        let normal_status = (val >> 16) as u16;
        let valid_bits = (val & 0xFFFF) as u16;
        Self {
            normal_status,
            valid_bits,
        }
    }
}

impl Default for DigUnit {
    fn default() -> Self {
        Self {
            normal_status: 0x0000,
            valid_bits: 0xFFFF,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_nominal_freq_hz60() {
        assert_eq!(NominalFreq::Hz60.to_fnom_u16(), 0);
        assert_eq!(NominalFreq::from_fnom_u16(0), NominalFreq::Hz60);
    }

    #[test]
    fn test_nominal_freq_hz50() {
        assert_eq!(NominalFreq::Hz50.to_fnom_u16(), 1);
        assert_eq!(NominalFreq::from_fnom_u16(1), NominalFreq::Hz50);
    }

    #[test]
    fn test_nominal_freq_roundtrip() {
        let freq = NominalFreq::Hz50;
        let encoded = freq.to_fnom_u16();
        let decoded = NominalFreq::from_fnom_u16(encoded);
        assert_eq!(decoded, freq);
    }

    #[test]
    fn test_phunit_current() {
        let unit = PhUnit::new(true, 1000);
        let encoded = unit.to_u32();
        let decoded = PhUnit::from_u32(encoded);
        assert!(decoded.is_current);
        assert_eq!(decoded.scale, 1000);
    }

    #[test]
    fn test_phunit_voltage() {
        let unit = PhUnit::new(false, 5000);
        let encoded = unit.to_u32();
        let decoded = PhUnit::from_u32(encoded);
        assert!(!decoded.is_current);
        assert_eq!(decoded.scale, 5000);
    }

    #[test]
    fn test_phunit_type_encoding() {
        let current = PhUnit::new(true, 0).to_u32();
        let voltage = PhUnit::new(false, 0).to_u32();
        assert_eq!((current >> 24) & 0xFF, 0x01);
        assert_eq!((voltage >> 24) & 0xFF, 0x00);
    }

    #[test]
    fn test_phunit_scale_mask() {
        let unit = PhUnit::new(true, 0xFFFFFF);
        let encoded = unit.to_u32();
        assert_eq!(encoded & 0xFFFFFF, 0xFFFFFF);
    }

    #[test]
    fn test_anunit_basic() {
        let unit = AnUnit::new(2, 100);
        let encoded = unit.to_u32();
        let decoded = AnUnit::from_u32(encoded);
        assert_eq!(decoded.analog_type, 2);
        assert_eq!(decoded.scale, 100);
    }

    #[test]
    fn test_anunit_type_encoding() {
        let unit = AnUnit::new(0x0F, 0);
        let encoded = unit.to_u32();
        assert_eq!((encoded >> 24) & 0x0F, 0x0F);
    }

    #[test]
    fn test_anunit_negative_scale() {
        let unit = AnUnit::new(0, -500);
        let encoded = unit.to_u32();
        let decoded = AnUnit::from_u32(encoded);
        assert_eq!(decoded.scale, -500);
    }

    #[test]
    fn test_anunit_roundtrip() {
        let unit = AnUnit::new(3, -12345);
        let encoded = unit.to_u32();
        let decoded = AnUnit::from_u32(encoded);
        assert_eq!(decoded.analog_type, unit.analog_type);
        assert_eq!(decoded.scale, unit.scale);
    }

    #[test]
    fn test_anunit_scale_min_boundary() {
        let unit = AnUnit::new(0, -8388608);
        let encoded = unit.to_u32();
        let decoded = AnUnit::from_u32(encoded);
        assert_eq!(decoded.scale, -8388608);
    }

    #[test]
    fn test_anunit_scale_max_boundary() {
        let unit = AnUnit::new(0, 8388607);
        let encoded = unit.to_u32();
        let decoded = AnUnit::from_u32(encoded);
        assert_eq!(decoded.scale, 8388607);
    }

    #[test]
    fn test_phunit_scale_overflow_masked() {
        let unit = PhUnit::new(true, 0x1_0000);
        assert_eq!(unit.scale, 0x1_0000 & 0xFFFFFF);
    }

    #[test]
    fn test_phunit_scale_max_value() {
        let unit = PhUnit::new(false, 0xFFFFFF);
        let encoded = unit.to_u32();
        assert_eq!(encoded & 0xFFFFFF, 0xFFFFFF);
    }

    #[test]
    fn test_anunit_type_mask() {
        let unit = AnUnit::new(0xFF, 0);
        let encoded = unit.to_u32();
        assert_eq!((encoded >> 24) & 0x0F, 0x0F);
    }

    #[test]
    fn test_digunit_default() {
        let unit = DigUnit::default();
        assert_eq!(unit.normal_status, 0x0000);
        assert_eq!(unit.valid_bits, 0xFFFF);
    }

    #[test]
    fn test_digunit_roundtrip() {
        let unit = DigUnit::new(0xFF00, 0x00FF);
        let encoded = unit.to_u32();
        let decoded = DigUnit::from_u32(encoded);
        assert_eq!(decoded.normal_status, 0xFF00);
        assert_eq!(decoded.valid_bits, 0x00FF);
    }

    #[test]
    fn test_digunit_encoding() {
        let unit = DigUnit::new(0x1234, 0x5678);
        let encoded = unit.to_u32();
        assert_eq!(encoded, 0x12345678);
    }

    #[test]
    fn test_digunit_all_valid() {
        let unit = DigUnit::new(0xFFFF, 0xFFFF);
        let encoded = unit.to_u32();
        let decoded = DigUnit::from_u32(encoded);
        assert_eq!(decoded.normal_status, 0xFFFF);
        assert_eq!(decoded.valid_bits, 0xFFFF);
    }
}
