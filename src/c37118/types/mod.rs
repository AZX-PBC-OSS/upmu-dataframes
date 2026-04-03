pub mod config;
pub mod format;
pub mod phasor;
pub mod protocol;
pub mod status;
pub mod time;

use crate::c37118::error::C37Error;

pub use config::{AnUnit, DigUnit, NominalFreq, PhUnit};
pub use format::{DataType, FormatFlags, PhasorNotation};
pub use phasor::{PhasorData, PhasorPolar, PhasorRectangular};
pub use protocol::{FrameType, PROTOCOL_VERSION, SYNC_LEAD, SyncWord};
pub use status::{DataError, StatWord, TimeQualityIndicator, TriggerReason, UnlockedTime};
pub use time::{FracSec, TimeQuality};

pub fn timestamp_to_soc_fracsec(ns: u64, time_base: u32) -> Result<(u32, FracSec), C37Error> {
    const NS_PER_SEC: u64 = 1_000_000_000;

    let secs = ns / NS_PER_SEC;
    let remainder_ns = ns % NS_PER_SEC;

    let soc = secs
        .try_into()
        .map_err(|_| C37Error::TimestampOutOfRange(ns))?;

    // IEEE C37.118-2011 §6.3: FRACSEC fraction = floor(sub-second_time * TIME_BASE)
    let frac = (remainder_ns * time_base as u64 / NS_PER_SEC) as u32;

    let quality = TimeQuality::new(0);
    let fracsec = FracSec::new(quality, frac);

    Ok((soc, fracsec))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_timestamp_to_soc_fracsec() {
        let (soc, fracsec) = timestamp_to_soc_fracsec(1_000_000_000_000, 3600).unwrap();
        assert_eq!(soc, 1000);
        assert_eq!(fracsec.fraction, 0);
    }

    #[test]
    fn test_timestamp_fracsec_fraction() {
        let (soc, fracsec) = timestamp_to_soc_fracsec(500_500_000_000, 3600).unwrap();
        assert_eq!(soc, 500);
        assert!(fracsec.fraction > 0);
    }

    #[test]
    fn test_timestamp_soc_large_value() {
        let (soc, _) = timestamp_to_soc_fracsec(7_200_000_000_000, 3600).unwrap();
        assert_eq!(soc, 7200);
    }

    #[test]
    fn test_timestamp_soc_is_unix_timestamp() {
        let (soc, _) = timestamp_to_soc_fracsec(3_700_000_000_000, 3600).unwrap();
        assert_eq!(soc, 3700);
    }

    #[test]
    fn test_timestamp_fracsec_zero_time_base() {
        // time_base=0 produces fraction=0 for any sub-second remainder
        let (soc, fracsec) = timestamp_to_soc_fracsec(1_500_000_000, 0).unwrap();
        assert_eq!(soc, 1);
        assert_eq!(fracsec.fraction, 0);
    }

    #[test]
    fn test_timestamp_fracsec_precision_500ms() {
        // 500ms with TIME_BASE=1_000_000: fraction = 500_000_000 * 1_000_000 / 1_000_000_000 = 500_000
        let (_, fracsec) = timestamp_to_soc_fracsec(500_000_000, 1_000_000).unwrap();
        assert_eq!(fracsec.fraction, 500_000);
    }

    #[test]
    fn test_timestamp_fracsec_precision_250ms() {
        // 250ms with TIME_BASE=1_000_000: fraction = 250_000_000 * 1_000_000 / 1_000_000_000 = 250_000
        let (_, fracsec) = timestamp_to_soc_fracsec(250_000_000, 1_000_000).unwrap();
        assert_eq!(fracsec.fraction, 250_000);
    }

    #[test]
    fn test_timestamp_nanoseconds_roundtrip() {
        let ns = 1_234_567_890u64;
        let (soc, fracsec) = timestamp_to_soc_fracsec(ns, 1_000_000).unwrap();
        assert_eq!(soc, 1);
        // 234_567_890 ns * 1_000_000 / 1_000_000_000 = 234_567
        assert_eq!(fracsec.fraction, 234_567);
    }

    #[test]
    fn test_timestamp_fracsec_time_base_1048576() {
        // 500ms with TIME_BASE=1_048_576 (2^20): fraction = 500_000_000 * 1_048_576 / 1_000_000_000 = 524_288
        let (_, fracsec) = timestamp_to_soc_fracsec(500_000_000, 1_048_576).unwrap();
        assert_eq!(fracsec.fraction, 524_288);
    }
}
