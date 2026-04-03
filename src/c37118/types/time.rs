use super::status::TimeQualityIndicator;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeQuality {
    flags: u8,
}

impl TimeQuality {
    pub fn new(flags: u8) -> Self {
        Self { flags }
    }

    pub fn to_u8(&self) -> u8 {
        self.flags
    }

    pub fn time_quality_indicator(&self) -> TimeQualityIndicator {
        let bits = (self.flags >> 5) & 0x7;
        match bits {
            0 => TimeQualityIndicator::Locked,
            1 => TimeQualityIndicator::Lt100ns,
            2 => TimeQualityIndicator::Lt1us,
            3 => TimeQualityIndicator::Lt10us,
            4 => TimeQualityIndicator::Lt100us,
            5 => TimeQualityIndicator::Lt1ms,
            6 => TimeQualityIndicator::Lt10ms,
            _ => TimeQualityIndicator::Unreliable,
        }
    }

    pub fn leap_second_pending(&self) -> bool {
        (self.flags & 0x10) != 0
    }

    pub fn leap_second_occurred(&self) -> bool {
        (self.flags & 0x08) != 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FracSec {
    pub quality: TimeQuality,
    pub fraction: u32,
}

impl FracSec {
    pub fn new(quality: TimeQuality, fraction: u32) -> Self {
        Self {
            quality,
            fraction: fraction & 0xFFFFFF,
        }
    }

    pub fn to_u32(&self) -> u32 {
        ((self.quality.to_u8() as u32) << 24) | (self.fraction & 0xFFFFFF)
    }

    pub fn from_u32(val: u32) -> Self {
        let quality = TimeQuality::new(((val >> 24) & 0xFF) as u8);
        let fraction = val & 0xFFFFFF;
        Self { quality, fraction }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_time_quality_new() {
        let tq = TimeQuality::new(0x80);
        assert_eq!(tq.to_u8(), 0x80);
    }

    #[test]
    fn test_time_quality_time_quality_indicator() {
        assert_eq!(
            TimeQuality::new(0x00).time_quality_indicator(),
            TimeQualityIndicator::Locked
        );
        assert_eq!(
            TimeQuality::new(0x20).time_quality_indicator(),
            TimeQualityIndicator::Lt100ns
        );
        assert_eq!(
            TimeQuality::new(0x40).time_quality_indicator(),
            TimeQualityIndicator::Lt1us
        );
        assert_eq!(
            TimeQuality::new(0x60).time_quality_indicator(),
            TimeQualityIndicator::Lt10us
        );
        assert_eq!(
            TimeQuality::new(0x80).time_quality_indicator(),
            TimeQualityIndicator::Lt100us
        );
        assert_eq!(
            TimeQuality::new(0xA0).time_quality_indicator(),
            TimeQualityIndicator::Lt1ms
        );
        assert_eq!(
            TimeQuality::new(0xC0).time_quality_indicator(),
            TimeQualityIndicator::Lt10ms
        );
        assert_eq!(
            TimeQuality::new(0xE0).time_quality_indicator(),
            TimeQualityIndicator::Unreliable
        );
    }

    #[test]
    fn test_time_quality_leap_second_pending() {
        assert!(!TimeQuality::new(0x00).leap_second_pending());
        assert!(TimeQuality::new(0x10).leap_second_pending());
        assert!(TimeQuality::new(0x1F).leap_second_pending());
    }

    #[test]
    fn test_time_quality_leap_second_occurred() {
        assert!(!TimeQuality::new(0x00).leap_second_occurred());
        assert!(TimeQuality::new(0x08).leap_second_occurred());
        assert!(TimeQuality::new(0x0F).leap_second_occurred());
    }

    #[test]
    fn test_time_quality_both_leap_bits() {
        let tq = TimeQuality::new(0x18);
        assert!(tq.leap_second_pending());
        assert!(tq.leap_second_occurred());
    }

    #[test]
    fn test_fracsec_new() {
        let fracsec = FracSec::new(TimeQuality::new(0), 0x123456);
        assert_eq!(fracsec.fraction, 0x123456);
    }

    #[test]
    fn test_fracsec_fraction_mask() {
        let fracsec = FracSec::new(TimeQuality::new(0), 0xFFFFFF);
        assert_eq!(fracsec.fraction, 0xFFFFFF);
        let fracsec_large = FracSec::new(TimeQuality::new(0), 0x1FFFFFF);
        assert_eq!(fracsec_large.fraction, 0xFFFFFF);
    }

    #[test]
    fn test_fracsec_roundtrip() {
        let fracsec = FracSec::new(TimeQuality::new(0x80), 0x123456);
        let encoded = fracsec.to_u32();
        let decoded = FracSec::from_u32(encoded);
        assert_eq!(decoded.fraction, 0x123456);
        assert_eq!(decoded.quality.to_u8(), 0x80);
    }

    #[test]
    fn test_fracsec_encoding() {
        let fracsec = FracSec::new(TimeQuality::new(0xAB), 0x123456);
        let encoded = fracsec.to_u32();
        assert_eq!((encoded >> 24) & 0xFF, 0xAB);
        assert_eq!(encoded & 0xFFFFFF, 0x123456);
    }

    #[test]
    fn test_fracsec_zero_fraction() {
        let fracsec = FracSec::new(TimeQuality::new(0), 0);
        let encoded = fracsec.to_u32();
        assert_eq!(encoded, 0);
    }
}
