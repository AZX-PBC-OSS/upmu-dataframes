//! Scale factors for IEEE C37.118.2 int16 encoding.
//!
//! All scales follow the specification: raw_value = engineering_value * scale_factor
//!
//! # References
//! - IEEE C37.118.2-2011 (Synchrophasor Measurements)
//! - IEEE C37.118.2a-2014 (Amendments)

/// Scale for polar phasor angle in radians.
/// Format: int16 with units of 10^-4 radians (±3.2767 rad ≈ ±187.8°)
pub const PHASOR_INT16_SCALE_ANGLE: f32 = 10000.0;

/// Scale for frequency deviation (FREQ).
/// Format: signed int16 in millihertz deviation from nominal.
/// Example: +60 mHz deviation = stored as +60
pub const FREQ_INT16_SCALE: f32 = 1000.0;

/// Scale for analog channel values.
/// Format: int16 with scale factor from ANUNIT.
/// Default scale is 1000 when ANUNIT scale is 0.
pub const ANALOG_INT16_SCALE: f32 = 1000.0;

/// Scale for rate of change of frequency (DFREQ).
/// Format: signed int16 in units of 10^-2 Hz/s (centi-Hz/s).
/// Example: 0.5 Hz/s = stored as 50
pub const DFREQ_INT16_SCALE: f32 = 100.0;

/// Default scale for phasor magnitude when PHUNIT is zero (float32 mode or unspecified).
/// Used when legacy PHUNIT scale is 0, defaults to 1000 for backward compatibility.
const DEFAULT_PHASOR_INT16_SCALE_MAGNITUDE: f32 = 1000.0;

/// Convert ANUNIT scale factor to analog int16 scale.
///
/// When ANUNIT scale is 0, falls back to `ANALOG_INT16_SCALE` (1000.0) for backward
/// compatibility. The spec allows signed ANUNIT scales, so we use `abs()` to handle
/// negative values correctly.
pub fn anunit_to_analog_scale(scale: i32) -> f32 {
    if scale == 0 {
        ANALOG_INT16_SCALE
    } else {
        scale.abs() as f32
    }
}

/// Convert PHUNIT scale factor to phasor magnitude scale.
///
/// PHUNIT lower 24 bits store scale in units of 10^-5 (volts or amps) per bit.
/// Formula: scale_factor = 10^5 / PHUNIT_scale
///
/// # Example
/// PHUNIT=1000 means 10^-5 * 1000 = 0.01 units per bit, so divide by 100
/// This gives: raw = eng_value / 0.01 => eng_value = raw * 0.01
/// Which is equivalent to: eng_value = raw / (10^5 / 1000) = raw / 100
pub fn phunit_to_magnitude_scale(phunit_scale: u32) -> f32 {
    if phunit_scale == 0 {
        return DEFAULT_PHASOR_INT16_SCALE_MAGNITUDE;
    }
    100000.0 / phunit_scale as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_phunit_zero_returns_default() {
        let scale = phunit_to_magnitude_scale(0);
        assert_eq!(scale, 1000.0);
    }

    #[test]
    fn test_phunit_1000_returns_100() {
        let scale = phunit_to_magnitude_scale(1000);
        assert_eq!(scale, 100.0);
    }

    #[test]
    fn test_phunit_10000_returns_10() {
        let scale = phunit_to_magnitude_scale(10000);
        assert_eq!(scale, 10.0);
    }

    #[test]
    fn test_freq_scale_is_1000() {
        assert_eq!(FREQ_INT16_SCALE, 1000.0);
    }

    #[test]
    fn test_dfreq_scale_is_100() {
        assert_eq!(DFREQ_INT16_SCALE, 100.0);
    }

    #[test]
    fn test_angle_scale_is_10000() {
        assert_eq!(PHASOR_INT16_SCALE_ANGLE, 10000.0);
    }

    #[test]
    fn test_anunit_zero_returns_default() {
        let scale = anunit_to_analog_scale(0);
        assert_eq!(scale, 1000.0);
    }

    #[test]
    fn test_anunit_100_returns_100() {
        let scale = anunit_to_analog_scale(100);
        assert_eq!(scale, 100.0);
    }

    #[test]
    fn test_anunit_5000_returns_5000() {
        let scale = anunit_to_analog_scale(5000);
        assert_eq!(scale, 5000.0);
    }

    #[test]
    fn test_anunit_negative_returns_abs() {
        let scale = anunit_to_analog_scale(-100);
        assert_eq!(scale, 100.0);
    }
}
