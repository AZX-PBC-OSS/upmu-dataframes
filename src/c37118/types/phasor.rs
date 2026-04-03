/// Phasor in polar coordinates (magnitude and angle).
#[derive(Debug, Clone, Copy)]
pub struct PhasorPolar {
    /// Magnitude (typically RMS voltage in V or current in A)
    pub magnitude: f32,
    /// Angle in radians (-π to π)
    pub angle_rad: f32,
}

impl PhasorPolar {
    pub fn new(magnitude: f32, angle_rad: f32) -> Self {
        Self {
            magnitude,
            angle_rad,
        }
    }
}

/// Phasor in rectangular coordinates (real and imaginary components).
#[derive(Debug, Clone, Copy)]
pub struct PhasorRectangular {
    pub real: f32,
    pub imaginary: f32,
}

impl PhasorRectangular {
    pub fn new(real: f32, imaginary: f32) -> Self {
        Self { real, imaginary }
    }
}

/// Phasor data in either polar or rectangular representation.
#[derive(Debug, Clone)]
pub enum PhasorData {
    Polar(PhasorPolar),
    Rectangular(PhasorRectangular),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_phasor_polar_new() {
        let phasor = PhasorPolar::new(1.414, std::f32::consts::FRAC_PI_4);
        assert!((phasor.magnitude - 1.414).abs() < 0.001);
        assert!((phasor.angle_rad - std::f32::consts::FRAC_PI_4).abs() < 0.001);
    }

    #[test]
    fn test_phasor_rectangular_new() {
        let phasor = PhasorRectangular::new(1.0, 1.0);
        assert_eq!(phasor.real, 1.0);
        assert_eq!(phasor.imaginary, 1.0);
    }

    #[test]
    fn test_phasor_data_polar_variant() {
        let phasor = PhasorData::Polar(PhasorPolar::new(100.0, 0.0));
        match &phasor {
            PhasorData::Polar(p) => assert_eq!(p.magnitude, 100.0),
            PhasorData::Rectangular(_) => panic!("expected Polar"),
        }
    }

    #[test]
    fn test_phasor_data_rectangular_variant() {
        let phasor = PhasorData::Rectangular(PhasorRectangular::new(50.0, 50.0));
        match &phasor {
            PhasorData::Polar(_) => panic!("expected Rectangular"),
            PhasorData::Rectangular(p) => assert_eq!(p.real, 50.0),
        }
    }

    #[test]
    fn test_phasor_polar_zero() {
        let phasor = PhasorPolar::new(0.0, 0.0);
        assert_eq!(phasor.magnitude, 0.0);
        assert_eq!(phasor.angle_rad, 0.0);
    }

    #[test]
    fn test_phasor_rectangular_negative() {
        let phasor = PhasorRectangular::new(-1.5, -2.5);
        assert_eq!(phasor.real, -1.5);
        assert_eq!(phasor.imaginary, -2.5);
    }
}
