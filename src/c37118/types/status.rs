#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataError {
    Good = 0,
    PmuError = 1,
    TestMode = 2,
    PmuErrorNoData = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeQualityIndicator {
    Locked = 0,
    Lt100ns = 1,
    Lt1us = 2,
    Lt10us = 3,
    Lt100us = 4,
    Lt1ms = 5,
    Lt10ms = 6,
    Unreliable = 7,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnlockedTime {
    Lt10s = 0,
    Lt100s = 1,
    Lt1000s = 2,
    Gt1000s = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerReason {
    Manual = 0,
    MagnitudeLow = 1,
    MagnitudeHigh = 2,
    PhaseAngleDiff = 3,
    FreqHighLow = 4,
    DfDtHigh = 5,
    Reserved6 = 6,
    Digital = 7,
}

impl TriggerReason {
    pub fn from_u8(val: u8) -> Option<Self> {
        match val {
            0 => Some(TriggerReason::Manual),
            1 => Some(TriggerReason::MagnitudeLow),
            2 => Some(TriggerReason::MagnitudeHigh),
            3 => Some(TriggerReason::PhaseAngleDiff),
            4 => Some(TriggerReason::FreqHighLow),
            5 => Some(TriggerReason::DfDtHigh),
            6 => Some(TriggerReason::Reserved6),
            7 => Some(TriggerReason::Digital),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatWord(u16);

impl StatWord {
    pub fn new() -> Self {
        Self(0)
    }

    pub fn with_data_error(self, e: DataError) -> Self {
        let bits = (e as u16) << 14;
        Self(self.0 & !(0x3 << 14) | bits)
    }

    pub fn with_pmu_sync(self, in_sync: bool) -> Self {
        let bit = if in_sync { 0 } else { 1 } << 13;
        Self(self.0 & !(1 << 13) | bit)
    }

    pub fn with_data_sorting(self, by_timestamp: bool) -> Self {
        let bit = if by_timestamp { 0 } else { 1 } << 12;
        Self(self.0 & !(1 << 12) | bit)
    }

    pub fn with_trigger_detected(self, detected: bool) -> Self {
        let bit = if detected { 1 } else { 0 } << 11;
        Self(self.0 & !(1 << 11) | bit)
    }

    pub fn with_config_change(self, pending: bool) -> Self {
        let bit = if pending { 1 } else { 0 } << 10;
        Self(self.0 & !(1 << 10) | bit)
    }

    pub fn with_data_modified(self, modified: bool) -> Self {
        let bit = if modified { 1 } else { 0 } << 9;
        Self(self.0 & !(1 << 9) | bit)
    }

    pub fn with_time_quality(self, q: TimeQualityIndicator) -> Self {
        let bits = (q as u16) << 6;
        Self(self.0 & !(0x7 << 6) | bits)
    }

    pub fn with_unlocked_time(self, u: UnlockedTime) -> Self {
        let bits = (u as u16) << 4;
        Self(self.0 & !(0x3 << 4) | bits)
    }

    pub fn with_trigger_reason(self, r: TriggerReason) -> Self {
        let bits = (r as u16) & 0xF;
        Self(self.0 & !0xF | bits)
    }

    pub fn with_user_trigger_reason(self, val: u8) -> Self {
        let bits = (val & 0xF) as u16;
        Self(self.0 & !0xF | bits)
    }

    pub fn to_u16(&self) -> u16 {
        self.0
    }

    pub fn from_u16(val: u16) -> Self {
        Self(val)
    }

    pub fn data_error(&self) -> DataError {
        let bits = (self.0 >> 14) & 0x3;
        match bits {
            0 => DataError::Good,
            1 => DataError::PmuError,
            2 => DataError::TestMode,
            _ => DataError::PmuErrorNoData,
        }
    }

    pub fn pmu_sync(&self) -> bool {
        (self.0 >> 13) & 1 == 0
    }

    pub fn data_sorting(&self) -> bool {
        (self.0 >> 12) & 1 == 1
    }

    pub fn trigger_detected(&self) -> bool {
        (self.0 >> 11) & 1 == 1
    }

    pub fn config_change(&self) -> bool {
        (self.0 >> 10) & 1 == 1
    }

    pub fn data_modified(&self) -> bool {
        (self.0 >> 9) & 1 == 1
    }

    pub fn time_quality(&self) -> TimeQualityIndicator {
        let bits = (self.0 >> 6) & 0x7;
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

    pub fn unlocked_time(&self) -> UnlockedTime {
        let bits = (self.0 >> 4) & 0x3;
        match bits {
            0 => UnlockedTime::Lt10s,
            1 => UnlockedTime::Lt100s,
            2 => UnlockedTime::Lt1000s,
            _ => UnlockedTime::Gt1000s,
        }
    }

    pub fn trigger_reason(&self) -> Option<TriggerReason> {
        TriggerReason::from_u8((self.0 & 0xF) as u8)
    }
}

impl Default for StatWord {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_trigger_reason_from_u8_valid() {
        assert_eq!(TriggerReason::from_u8(0), Some(TriggerReason::Manual));
        assert_eq!(TriggerReason::from_u8(1), Some(TriggerReason::MagnitudeLow));
        assert_eq!(
            TriggerReason::from_u8(2),
            Some(TriggerReason::MagnitudeHigh)
        );
        assert_eq!(
            TriggerReason::from_u8(3),
            Some(TriggerReason::PhaseAngleDiff)
        );
        assert_eq!(TriggerReason::from_u8(4), Some(TriggerReason::FreqHighLow));
        assert_eq!(TriggerReason::from_u8(5), Some(TriggerReason::DfDtHigh));
        assert_eq!(TriggerReason::from_u8(6), Some(TriggerReason::Reserved6));
        assert_eq!(TriggerReason::from_u8(7), Some(TriggerReason::Digital));
    }

    #[test]
    fn test_trigger_reason_from_u8_invalid() {
        assert_eq!(TriggerReason::from_u8(8), None);
        assert_eq!(TriggerReason::from_u8(255), None);
    }

    #[test]
    fn test_stat_word_new() {
        let stat = StatWord::new();
        assert_eq!(stat.to_u16(), 0);
    }

    #[test]
    fn test_stat_word_default() {
        let stat: StatWord = Default::default();
        assert_eq!(stat.to_u16(), 0);
    }

    #[test]
    fn test_stat_word_trigger_reason() {
        let stat = StatWord::new().with_trigger_reason(TriggerReason::MagnitudeHigh);
        assert_eq!(stat.to_u16(), 0x0002);
        assert_eq!(stat.trigger_reason(), Some(TriggerReason::MagnitudeHigh));
    }

    #[test]
    fn test_stat_word_data_error() {
        let stat = StatWord::new().with_data_error(DataError::TestMode);
        assert_eq!(stat.to_u16(), 0x8000);
        assert_eq!(stat.data_error(), DataError::TestMode);
    }

    #[test]
    fn test_stat_word_pmu_sync_in_sync() {
        let stat = StatWord::new().with_pmu_sync(true);
        assert_eq!(stat.to_u16(), 0x0000);
        assert!(stat.pmu_sync());
    }

    #[test]
    fn test_stat_word_pmu_sync_not_in_sync() {
        let stat = StatWord::new().with_pmu_sync(false);
        assert_eq!(stat.to_u16(), 0x2000);
        assert!(!stat.pmu_sync());
    }

    #[test]
    fn test_stat_word_trigger_detected() {
        let stat = StatWord::new().with_trigger_detected(true);
        assert_eq!(stat.to_u16(), 0x0800);
        assert!(stat.trigger_detected());
    }

    #[test]
    fn test_stat_word_config_change() {
        let stat = StatWord::new().with_config_change(true);
        assert_eq!(stat.to_u16(), 0x0400);
        assert!(stat.config_change());
    }

    #[test]
    fn test_stat_word_data_modified() {
        let stat = StatWord::new().with_data_modified(true);
        assert_eq!(stat.to_u16(), 0x0200);
        assert!(stat.data_modified());
    }

    #[test]
    fn test_stat_word_data_sorting_by_timestamp() {
        let stat = StatWord::new().with_data_sorting(true);
        assert_eq!(stat.to_u16(), 0x0000);
        assert!(!stat.data_sorting());
    }

    #[test]
    fn test_stat_word_data_sorting_by_arrival() {
        let stat = StatWord::new().with_data_sorting(false);
        assert_eq!(stat.to_u16(), 0x1000);
        assert!(stat.data_sorting());
    }

    #[test]
    fn test_stat_word_time_quality() {
        let stat = StatWord::new().with_time_quality(TimeQualityIndicator::Unreliable);
        assert_eq!(stat.to_u16(), 0x01C0);
        assert_eq!(stat.time_quality(), TimeQualityIndicator::Unreliable);
    }

    #[test]
    fn test_stat_word_unlocked_time() {
        let stat = StatWord::new().with_unlocked_time(UnlockedTime::Gt1000s);
        assert_eq!(stat.to_u16(), 0x0030);
        assert_eq!(stat.unlocked_time(), UnlockedTime::Gt1000s);
    }

    #[test]
    fn test_unlocked_time_all_variants() {
        assert_eq!(
            StatWord::new()
                .with_unlocked_time(UnlockedTime::Lt10s)
                .to_u16(),
            0x0000
        );
        assert_eq!(
            StatWord::new()
                .with_unlocked_time(UnlockedTime::Lt100s)
                .to_u16(),
            0x0010
        );
        assert_eq!(
            StatWord::new()
                .with_unlocked_time(UnlockedTime::Lt1000s)
                .to_u16(),
            0x0020
        );
        assert_eq!(
            StatWord::new()
                .with_unlocked_time(UnlockedTime::Gt1000s)
                .to_u16(),
            0x0030
        );
    }

    #[test]
    fn test_stat_word_user_trigger_reason() {
        let stat = StatWord::new().with_user_trigger_reason(10);
        assert_eq!(stat.to_u16(), 0x000A);
    }

    #[test]
    fn test_stat_word_full_combo() {
        let stat = StatWord::new()
            .with_data_error(DataError::TestMode)
            .with_pmu_sync(true)
            .with_data_sorting(true)
            .with_trigger_detected(true)
            .with_config_change(true)
            .with_data_modified(true)
            .with_time_quality(TimeQualityIndicator::Lt1ms)
            .with_unlocked_time(UnlockedTime::Lt100s)
            .with_trigger_reason(TriggerReason::MagnitudeHigh);

        let back = StatWord::from_u16(stat.to_u16());
        assert_eq!(stat.to_u16(), back.to_u16());
        assert_eq!(stat.data_error(), DataError::TestMode);
        assert!(stat.pmu_sync());
        assert!(stat.trigger_detected());
    }

    #[test]
    fn test_stat_word_roundtrip() {
        let stat = StatWord::new()
            .with_data_error(DataError::PmuError)
            .with_pmu_sync(false)
            .with_data_sorting(false)
            .with_trigger_detected(true)
            .with_config_change(false)
            .with_data_modified(true)
            .with_time_quality(TimeQualityIndicator::Lt100us)
            .with_unlocked_time(UnlockedTime::Lt1000s)
            .with_trigger_reason(TriggerReason::Digital);

        let decoded = StatWord::from_u16(stat.to_u16());
        assert_eq!(decoded.data_error(), DataError::PmuError);
        assert!(!decoded.pmu_sync());
        assert!(decoded.data_sorting());
        assert!(decoded.trigger_detected());
        assert!(!decoded.config_change());
        assert!(decoded.data_modified());
        assert_eq!(decoded.time_quality(), TimeQualityIndicator::Lt100us);
        assert_eq!(decoded.unlocked_time(), UnlockedTime::Lt1000s);
        assert_eq!(decoded.trigger_reason(), Some(TriggerReason::Digital));
    }

    #[test]
    fn test_data_error_all_variants() {
        assert_eq!(
            StatWord::new().with_data_error(DataError::Good).to_u16(),
            0x0000
        );
        assert_eq!(
            StatWord::new()
                .with_data_error(DataError::PmuError)
                .to_u16(),
            0x4000
        );
        assert_eq!(
            StatWord::new()
                .with_data_error(DataError::TestMode)
                .to_u16(),
            0x8000
        );
        assert_eq!(
            StatWord::new()
                .with_data_error(DataError::PmuErrorNoData)
                .to_u16(),
            0xC000
        );
    }

    #[test]
    fn test_time_quality_indicator_all_variants() {
        assert_eq!(
            StatWord::new()
                .with_time_quality(TimeQualityIndicator::Locked)
                .to_u16(),
            0x0000
        );
        assert_eq!(
            StatWord::new()
                .with_time_quality(TimeQualityIndicator::Lt100ns)
                .to_u16(),
            0x0040
        );
        assert_eq!(
            StatWord::new()
                .with_time_quality(TimeQualityIndicator::Lt1us)
                .to_u16(),
            0x0080
        );
        assert_eq!(
            StatWord::new()
                .with_time_quality(TimeQualityIndicator::Lt10us)
                .to_u16(),
            0x00C0
        );
        assert_eq!(
            StatWord::new()
                .with_time_quality(TimeQualityIndicator::Lt100us)
                .to_u16(),
            0x0100
        );
        assert_eq!(
            StatWord::new()
                .with_time_quality(TimeQualityIndicator::Lt1ms)
                .to_u16(),
            0x0140
        );
        assert_eq!(
            StatWord::new()
                .with_time_quality(TimeQualityIndicator::Lt10ms)
                .to_u16(),
            0x0180
        );
        assert_eq!(
            StatWord::new()
                .with_time_quality(TimeQualityIndicator::Unreliable)
                .to_u16(),
            0x01C0
        );
    }
}
