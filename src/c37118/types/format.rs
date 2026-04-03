/// Phasor representation format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhasorNotation {
    Rectangular,
    Polar,
}

impl std::fmt::Display for PhasorNotation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PhasorNotation::Polar => write!(f, "polar"),
            PhasorNotation::Rectangular => write!(f, "rect"),
        }
    }
}

/// Data type for phasor, frequency, and analog values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataType {
    Int16,
    Float32,
}

impl std::fmt::Display for DataType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DataType::Float32 => write!(f, "float32"),
            DataType::Int16 => write!(f, "int16"),
        }
    }
}

/// Format flags from CFG-2 frame indicating data encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormatFlags {
    pub phasor_notation: PhasorNotation,
    pub phasor_type: DataType,
    pub analog_type: DataType,
    pub freq_type: DataType,
}

impl FormatFlags {
    pub fn new(
        phasor_notation: PhasorNotation,
        phasor_type: DataType,
        analog_type: DataType,
        freq_type: DataType,
    ) -> Self {
        Self {
            phasor_notation,
            phasor_type,
            analog_type,
            freq_type,
        }
    }

    pub fn to_u16(&self) -> u16 {
        let mut bits = 0u16;
        if matches!(self.phasor_notation, PhasorNotation::Polar) {
            bits |= 1 << 0;
        }
        if matches!(self.phasor_type, DataType::Float32) {
            bits |= 1 << 1;
        }
        if matches!(self.analog_type, DataType::Float32) {
            bits |= 1 << 2;
        }
        if matches!(self.freq_type, DataType::Float32) {
            bits |= 1 << 3;
        }
        bits
    }

    pub fn from_u16(val: u16) -> Self {
        let phasor_notation = if val & (1 << 0) != 0 {
            PhasorNotation::Polar
        } else {
            PhasorNotation::Rectangular
        };
        let phasor_type = if val & (1 << 1) != 0 {
            DataType::Float32
        } else {
            DataType::Int16
        };
        let analog_type = if val & (1 << 2) != 0 {
            DataType::Float32
        } else {
            DataType::Int16
        };
        let freq_type = if val & (1 << 3) != 0 {
            DataType::Float32
        } else {
            DataType::Int16
        };
        Self {
            phasor_notation,
            phasor_type,
            analog_type,
            freq_type,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_flags_roundtrip_rectangular_int16() {
        let flags = FormatFlags::new(
            PhasorNotation::Rectangular,
            DataType::Int16,
            DataType::Int16,
            DataType::Int16,
        );
        let encoded = flags.to_u16();
        let decoded = FormatFlags::from_u16(encoded);
        assert_eq!(flags.phasor_notation, decoded.phasor_notation);
        assert_eq!(flags.phasor_type, decoded.phasor_type);
        assert_eq!(flags.analog_type, decoded.analog_type);
        assert_eq!(flags.freq_type, decoded.freq_type);
    }

    #[test]
    fn test_format_flags_roundtrip_polar_float() {
        let flags = FormatFlags::new(
            PhasorNotation::Polar,
            DataType::Float32,
            DataType::Float32,
            DataType::Float32,
        );
        let encoded = flags.to_u16();
        let decoded = FormatFlags::from_u16(encoded);
        assert_eq!(flags.phasor_notation, decoded.phasor_notation);
        assert_eq!(flags.phasor_type, decoded.phasor_type);
        assert_eq!(flags.analog_type, decoded.analog_type);
        assert_eq!(flags.freq_type, decoded.freq_type);
    }

    #[test]
    fn test_format_flags_to_u16_all_bits() {
        let flags = FormatFlags::new(
            PhasorNotation::Polar,
            DataType::Float32,
            DataType::Float32,
            DataType::Float32,
        );
        assert_eq!(flags.to_u16(), 0b1111);
    }

    #[test]
    fn test_format_flags_from_u16_all_zeros() {
        let flags = FormatFlags::from_u16(0);
        assert_eq!(flags.phasor_notation, PhasorNotation::Rectangular);
        assert_eq!(flags.phasor_type, DataType::Int16);
        assert_eq!(flags.analog_type, DataType::Int16);
        assert_eq!(flags.freq_type, DataType::Int16);
    }

    #[test]
    fn test_format_flags_bit0_phasor_notation() {
        let polar = FormatFlags::from_u16(0b0001);
        assert_eq!(polar.phasor_notation, PhasorNotation::Polar);
        let rect = FormatFlags::from_u16(0b0000);
        assert_eq!(rect.phasor_notation, PhasorNotation::Rectangular);
    }

    #[test]
    fn test_format_flags_bit1_phasor_type() {
        let float32 = FormatFlags::from_u16(0b0010);
        assert_eq!(float32.phasor_type, DataType::Float32);
        let int16 = FormatFlags::from_u16(0b0000);
        assert_eq!(int16.phasor_type, DataType::Int16);
    }

    #[test]
    fn test_format_flags_bit2_analog_type() {
        let float32 = FormatFlags::from_u16(0b0100);
        assert_eq!(float32.analog_type, DataType::Float32);
        let int16 = FormatFlags::from_u16(0b0000);
        assert_eq!(int16.analog_type, DataType::Int16);
    }

    #[test]
    fn test_format_flags_bit3_freq_type() {
        let float32 = FormatFlags::from_u16(0b1000);
        assert_eq!(float32.freq_type, DataType::Float32);
        let int16 = FormatFlags::from_u16(0b0000);
        assert_eq!(int16.freq_type, DataType::Int16);
    }

    #[test]
    fn test_format_flags_all_16_combinations() {
        for bits in 0..16u16 {
            let flags = FormatFlags::from_u16(bits);
            let roundtrip = FormatFlags::from_u16(flags.to_u16());
            assert_eq!(flags.phasor_notation, roundtrip.phasor_notation);
            assert_eq!(flags.phasor_type, roundtrip.phasor_type);
            assert_eq!(flags.analog_type, roundtrip.analog_type);
            assert_eq!(flags.freq_type, roundtrip.freq_type);
        }
    }
}
