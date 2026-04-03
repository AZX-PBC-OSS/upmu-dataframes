use std::path::PathBuf;

pub fn test_csv_path() -> PathBuf {
    PathBuf::from("vendor/pmu_event_library/Event_Library/No_PV/2017-01-10T232917/B90_raw_data.csv")
}

pub mod pmu {
    use crate::c37118::config_frame::{ConfigFrame2, PmuConfig, PmuConfigBuilder};
    use crate::c37118::data_frame::PmuData;
    use crate::c37118::types::config::{NominalFreq, PhUnit};
    use crate::c37118::types::format::{DataType, FormatFlags, PhasorNotation};
    use crate::c37118::types::phasor::{PhasorData, PhasorPolar};
    use crate::c37118::types::status::StatWord;
    use crate::c37118::types::time::FracSec;
    use crate::c37118::types::time::TimeQuality;

    pub const TEST_TIME_BASE: u32 = crate::TIME_BASE;
    pub const TEST_DATA_RATE: i16 = crate::DATA_RATE;

    pub fn create_test_pmu_config() -> PmuConfig {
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
                vec![
                    "VA".to_string(),
                    "VB".to_string(),
                    "VC".to_string(),
                    "V+".to_string(),
                    "IA".to_string(),
                    "IB".to_string(),
                    "IC".to_string(),
                    "I+".to_string(),
                ],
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

    pub fn create_test_config_frame2() -> ConfigFrame2 {
        ConfigFrame2::new(1_000_000, vec![create_test_pmu_config()], 120)
    }

    pub fn test_fracsec() -> FracSec {
        FracSec::new(TimeQuality::new(0), 0)
    }

    pub fn create_test_pmu_data() -> PmuData {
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
        PmuData::new(StatWord::new(), phasors, 60.0, 0.1, vec![], vec![])
    }
}

pub mod constants {
    pub const CFG_FRAME_HEADER_SIZE: usize = 14;
    pub const DATA_FRAME_HEADER_SIZE: usize = 14;
    pub const STAT_WORD_SIZE: usize = 2;
    pub const PHASOR_FLOAT32_SIZE: usize = 8;
    pub const FREQ_SIZE: usize = 4;
    pub const DFREQ_SIZE: usize = 4;
    pub const CHK_SIZE: usize = 2;

    pub const DATA_FRAME_SIZE_8_PHASORS: usize = DATA_FRAME_HEADER_SIZE
        + STAT_WORD_SIZE
        + 8 * PHASOR_FLOAT32_SIZE
        + FREQ_SIZE
        + DFREQ_SIZE
        + CHK_SIZE;
}
