use crate::c37118::parser::compute_data_frame_size;
use crate::c37118::types::format::DataType;

pub const PHASOR_COUNT: usize = 8;
pub const DIGITAL_COUNT: usize = 0;
pub const ANALOG_COUNT: usize = 0;

pub fn lbnl_data_frame_size() -> usize {
    compute_data_frame_size(
        PHASOR_COUNT,
        DataType::Float32,
        DataType::Float32,
        ANALOG_COUNT,
        DataType::Float32,
        DIGITAL_COUNT,
    )
    .expect("LBNL constants are well within bounds")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lbnl_data_frame_size() {
        let size = lbnl_data_frame_size();
        assert!(size > 0, "data frame size should be positive");
        assert_eq!(size, 90, "default LBNL format should be 90 bytes");
    }

    #[test]
    fn test_phasor_count_constant() {
        assert_eq!(PHASOR_COUNT, 8, "LBNL format has 8 phasors");
    }
}
