use crate::c37118::types::phasor::PhasorPolar;

const ALPHA_REAL: f32 = -0.5;
const ALPHA_IMAG: f32 = 0.866_025_4;
const ALPHA_SQ_REAL: f32 = -0.5;
const ALPHA_SQ_IMAG: f32 = -0.866_025_4;

#[inline]
fn polar_to_complex(phasor: &PhasorPolar) -> (f32, f32) {
    let (sin, cos) = phasor.angle_rad.sin_cos();
    (phasor.magnitude * cos, phasor.magnitude * sin)
}

#[inline]
fn complex_to_polar(real: f32, imag: f32) -> PhasorPolar {
    PhasorPolar::new((real * real + imag * imag).sqrt(), imag.atan2(real))
}

pub fn positive_sequence(a: &PhasorPolar, b: &PhasorPolar, c: &PhasorPolar) -> PhasorPolar {
    let (za_re, za_im) = polar_to_complex(a);
    let (zb_re, zb_im) = polar_to_complex(b);
    let (zc_re, zc_im) = polar_to_complex(c);

    let alpha_zb_re = ALPHA_REAL * zb_re - ALPHA_IMAG * zb_im;
    let alpha_zb_im = ALPHA_REAL * zb_im + ALPHA_IMAG * zb_re;

    let alpha_sq_zc_re = ALPHA_SQ_REAL * zc_re - ALPHA_SQ_IMAG * zc_im;
    let alpha_sq_zc_im = ALPHA_SQ_REAL * zc_im + ALPHA_SQ_IMAG * zc_re;

    let x1_re = (za_re + alpha_zb_re + alpha_sq_zc_re) / 3.0;
    let x1_im = (za_im + alpha_zb_im + alpha_sq_zc_im) / 3.0;

    complex_to_polar(x1_re, x1_im)
}

const UNWRAP_EPSILON: f32 = 1e-5;

pub fn unwrap_angles(angles_rad: &[f32]) -> Vec<f32> {
    if angles_rad.is_empty() {
        return vec![];
    }

    let mut result = Vec::with_capacity(angles_rad.len());
    result.push(angles_rad[0]);

    let mut offset = 0.0;
    let pi = std::f32::consts::PI;

    for i in 1..angles_rad.len() {
        let diff = angles_rad[i] - angles_rad[i - 1];

        let correction = if diff > pi + UNWRAP_EPSILON {
            -2.0 * pi
        } else if diff < -pi - UNWRAP_EPSILON {
            2.0 * pi
        } else {
            0.0
        };

        offset += correction;
        result.push(angles_rad[i] + offset);
    }

    result
}

pub fn derive_frequency(angles_rad: &[f32], sample_rate_hz: f32, f_nominal: f32) -> Vec<f32> {
    if angles_rad.is_empty() {
        return vec![];
    }

    let unwrapped = unwrap_angles(angles_rad);
    let mut freq_dev = Vec::with_capacity(unwrapped.len());
    freq_dev.push(0.0);

    for i in 1..unwrapped.len() {
        let delta_angle = unwrapped[i] - unwrapped[i - 1];
        let f_abs = delta_angle * sample_rate_hz / (2.0 * std::f32::consts::PI);
        freq_dev.push(f_abs - f_nominal);
    }

    freq_dev
}

pub fn derive_rocof(freq_deviations: &[f32], sample_rate_hz: f32) -> Vec<f32> {
    if freq_deviations.is_empty() {
        return vec![];
    }

    let mut rocof = Vec::with_capacity(freq_deviations.len());
    rocof.push(0.0);

    for i in 1..freq_deviations.len() {
        let delta_freq = freq_deviations[i] - freq_deviations[i - 1];
        rocof.push(delta_freq * sample_rate_hz);
    }

    rocof
}

/// Derive frequency deviation from a wrapped phase sample and the previous unwrapped phase.
///
/// The phase step must be within half a turn to be identifiable from adjacent samples.
/// Feed the returned unwrapped phase into the next call as the previous phase.
pub fn derive_frequency_sample(
    current_angle_rad: f32,
    prev_unwrapped_angle_rad: f32,
    sample_rate_hz: f32,
    f_nominal: f32,
) -> (f32, f32) {
    let pi = std::f32::consts::PI;
    let tau = std::f32::consts::TAU;
    let previous_wrapped = if prev_unwrapped_angle_rad.is_finite() {
        let remainder = prev_unwrapped_angle_rad % tau;
        if remainder > pi {
            remainder - tau
        } else if remainder < -pi {
            remainder + tau
        } else {
            remainder
        }
    } else {
        prev_unwrapped_angle_rad
    };

    let delta_angle = current_angle_rad - previous_wrapped;
    let correction = if delta_angle > pi + UNWRAP_EPSILON {
        -tau
    } else if delta_angle < -pi - UNWRAP_EPSILON {
        tau
    } else {
        0.0
    };
    let corrected_delta = delta_angle + correction;

    let f_abs = corrected_delta * sample_rate_hz / tau;
    let freq_deviation = f_abs - f_nominal;
    let unwrapped_current = prev_unwrapped_angle_rad + corrected_delta;

    (freq_deviation, unwrapped_current)
}

pub fn derive_rocof_sample(current_freq_dev: f32, prev_freq_dev: f32, sample_rate_hz: f32) -> f32 {
    (current_freq_dev - prev_freq_dev) * sample_rate_hz
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_RATE_120HZ: f32 = 120.0;
    const F_NOMINAL_60HZ: f32 = 60.0;

    #[test]
    fn test_positive_sequence_balanced() {
        let va = PhasorPolar::new(100.0, 0.0);
        let vb = PhasorPolar::new(100.0, -2.094_395_2);
        let vc = PhasorPolar::new(100.0, 2.094_395_2);

        let result = positive_sequence(&va, &vb, &vc);

        assert!((result.magnitude - 100.0).abs() < 0.001);
        assert!(result.angle_rad.abs() < 0.001);
    }

    #[test]
    fn test_positive_sequence_single_phase() {
        let va = PhasorPolar::new(100.0, 0.0);
        let vb = PhasorPolar::new(0.0, 0.0);
        let vc = PhasorPolar::new(0.0, 0.0);

        let result = positive_sequence(&va, &vb, &vc);

        assert!((result.magnitude - 33.333).abs() < 0.01);
    }

    #[test]
    fn test_positive_sequence_unbalanced_magnitude() {
        let va = PhasorPolar::new(120.0, 0.0);
        let vb = PhasorPolar::new(100.0, -2.094_395_2);
        let vc = PhasorPolar::new(110.0, 2.094_395_2);

        let result = positive_sequence(&va, &vb, &vc);

        assert!((result.magnitude - 110.0).abs() < 0.1);
        assert!(result.angle_rad.abs() < 0.01);
    }

    #[test]
    fn test_unwrap_angles_positive_boundary() {
        let angles = [2.967, 3.054, -3.054, -2.967];
        let result = unwrap_angles(&angles);

        assert!(result[0] < result[1]);
        assert!(result[1] < result[2]);
        assert!(result[2] < result[3]);
    }

    #[test]
    fn test_unwrap_angles_negative_boundary() {
        let angles = [-2.967, -3.054, 3.054, 2.967];
        let result = unwrap_angles(&angles);

        assert!(result[0] > result[1]);
        assert!(result[1] > result[2]);
        assert!(result[2] > result[3]);
    }

    #[test]
    fn test_unwrap_angles_empty() {
        let result: Vec<f32> = unwrap_angles(&[]);
        assert!(result.is_empty());
    }

    #[test]
    fn test_unwrap_angles_single() {
        let angles = [1.5];
        let result = unwrap_angles(&angles);
        assert_eq!(result.len(), 1);
        assert!((result[0] - 1.5).abs() < 0.001);
    }

    #[test]
    fn test_derive_frequency_60hz_nominal() {
        let mut angles = Vec::new();
        for i in 0..120 {
            angles.push((i as f32) * std::f32::consts::PI);
        }

        let freq_dev = derive_frequency(&angles, SAMPLE_RATE_120HZ, F_NOMINAL_60HZ);

        for (i, f) in freq_dev.iter().enumerate() {
            if i == 0 {
                continue;
            }
            assert!(f.abs() < 0.1, "freq_dev[{}] = {} expected ~0.0", i, f);
        }
    }

    #[test]
    fn test_derive_frequency_off_nominal() {
        let mut angles = Vec::new();
        for i in 0..10 {
            angles.push((i as f32) * 1.0);
        }

        let freq_dev = derive_frequency(&angles, SAMPLE_RATE_120HZ, F_NOMINAL_60HZ);

        let expected_f_abs = 120.0 / (2.0 * std::f32::consts::PI);
        let expected_dev = expected_f_abs - 60.0;

        for (i, f) in freq_dev.iter().enumerate() {
            if i == 0 {
                continue;
            }
            assert!(
                (*f - expected_dev).abs() < 0.1,
                "freq_dev[{}] = {} expected ~{}",
                i,
                f,
                expected_dev
            );
        }
    }

    #[test]
    fn test_derive_frequency_constant_angle() {
        let angles = [0.0; 10];

        let freq_dev = derive_frequency(&angles, SAMPLE_RATE_120HZ, F_NOMINAL_60HZ);

        for (i, f) in freq_dev.iter().enumerate() {
            if i == 0 {
                continue;
            }
            assert!(
                (*f + 60.0).abs() < 0.1,
                "freq_dev[{}] = {} expected ~-60.0",
                i,
                f
            );
        }
    }

    #[test]
    fn test_derive_rocof_constant_frequency() {
        let freq_dev = [60.0; 10];

        let rocof = derive_rocof(&freq_dev, SAMPLE_RATE_120HZ);

        for (i, r) in rocof.iter().enumerate() {
            if i == 0 {
                continue;
            }
            assert!(r.abs() < 0.001, "rocof[{}] = {} expected ~0.0", i, r);
        }
    }

    #[test]
    fn test_derive_rocof_linear_frequency() {
        let freq_dev: Vec<f32> = (0..10).map(|i| i as f32 * 2.0).collect();

        let rocof = derive_rocof(&freq_dev, SAMPLE_RATE_120HZ);

        for (i, r) in rocof.iter().enumerate() {
            if i == 0 {
                continue;
            }
            assert!(
                (*r - 240.0).abs() < 0.1,
                "rocof[{}] = {} expected ~240.0",
                i,
                r
            );
        }
    }

    #[test]
    fn test_derive_frequency_empty() {
        let result: Vec<f32> = derive_frequency(&[], SAMPLE_RATE_120HZ, F_NOMINAL_60HZ);
        assert!(result.is_empty());
    }

    #[test]
    fn test_derive_rocof_empty() {
        let result: Vec<f32> = derive_rocof(&[], SAMPLE_RATE_120HZ);
        assert!(result.is_empty());
    }

    #[test]
    fn test_derive_rocof_single_sample() {
        let freq_dev = [60.0];
        let rocof = derive_rocof(&freq_dev, SAMPLE_RATE_120HZ);
        assert_eq!(rocof.len(), 1);
        assert!((rocof[0] - 0.0).abs() < 0.001);
    }

    #[test]
    fn test_derive_frequency_sample_matches_vector() {
        let angles_rad = [0.0, 0.1, 0.2, 0.3, 0.4, 0.5];

        let vector_result = derive_frequency(&angles_rad, SAMPLE_RATE_120HZ, F_NOMINAL_60HZ);

        let mut sample_results = vec![0.0];
        let mut iter = angles_rad.iter();
        let mut prev_unwrapped = *iter.next().expect("angles_rad must not be empty");

        for current in iter {
            let (freq_dev, unwrapped) = derive_frequency_sample(
                *current,
                prev_unwrapped,
                SAMPLE_RATE_120HZ,
                F_NOMINAL_60HZ,
            );
            sample_results.push(freq_dev);
            prev_unwrapped = unwrapped;
        }

        for (i, (v, s)) in vector_result.iter().zip(sample_results.iter()).enumerate() {
            assert!(
                (v - s).abs() < 0.001,
                "sample {}: vector={}, sample={}",
                i,
                v,
                s
            );
        }
    }

    #[test]
    fn test_derive_rocof_sample_matches_vector() {
        let freq_devs = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0];

        let vector_result = derive_rocof(&freq_devs, SAMPLE_RATE_120HZ);

        let mut sample_results = vec![0.0];
        let mut iter = freq_devs.iter();
        let mut prev_freq = *iter.next().expect("freq_devs must not be empty");

        for current in iter {
            let rocof = derive_rocof_sample(*current, prev_freq, SAMPLE_RATE_120HZ);
            sample_results.push(rocof);
            prev_freq = *current;
        }

        for (i, (v, s)) in vector_result.iter().zip(sample_results.iter()).enumerate() {
            assert!(
                (v - s).abs() < 0.001,
                "sample {}: vector={}, sample={}",
                i,
                v,
                s
            );
        }
    }

    #[test]
    fn test_derive_frequency_sample_with_wrap() {
        let angles_rad = [3.1, -3.1, 3.1, -3.1];

        let vector_result = derive_frequency(&angles_rad, SAMPLE_RATE_120HZ, F_NOMINAL_60HZ);

        let mut sample_results = vec![0.0];
        let mut iter = angles_rad.iter();
        let mut prev_unwrapped = *iter.next().expect("angles_rad must not be empty");

        for current in iter {
            let (freq_dev, unwrapped) = derive_frequency_sample(
                *current,
                prev_unwrapped,
                SAMPLE_RATE_120HZ,
                F_NOMINAL_60HZ,
            );
            sample_results.push(freq_dev);
            prev_unwrapped = unwrapped;
        }

        for (i, (v, s)) in vector_result.iter().zip(sample_results.iter()).enumerate() {
            assert!(
                (v - s).abs() < 0.001,
                "sample {}: vector={}, sample={}",
                i,
                v,
                s
            );
        }
    }
    #[test]
    fn test_streaming_frequency_across_multiple_turns() {
        let tau = std::f32::consts::TAU;
        let pi = std::f32::consts::PI;
        for increment in [0.73_f32, -0.73] {
            let exact: Vec<_> = (0..256).map(|i| 0.18 + increment * i as f32).collect();
            let angles: Vec<_> = exact
                .iter()
                .map(|angle| (angle + pi).rem_euclid(tau) - pi)
                .collect();
            let vector = derive_frequency(&angles, SAMPLE_RATE_120HZ, F_NOMINAL_60HZ);
            let expected = increment * SAMPLE_RATE_120HZ / tau - F_NOMINAL_60HZ;
            let mut previous = angles[0];

            for i in 1..angles.len() {
                let (frequency, unwrapped) =
                    derive_frequency_sample(angles[i], previous, SAMPLE_RATE_120HZ, F_NOMINAL_60HZ);
                assert!(
                    (frequency - expected).abs() < 0.002,
                    "sample {i}, step {increment}: {frequency} vs {expected}"
                );
                assert!(
                    (frequency - vector[i]).abs() < 0.002,
                    "sample {i}, step {increment}: {frequency} vs {}",
                    vector[i]
                );
                assert!(
                    (unwrapped - exact[i]).abs() < 0.0001,
                    "sample {i}, step {increment}: {unwrapped} vs {}",
                    exact[i]
                );
                previous = unwrapped;
            }
        }
    }

    #[test]
    fn test_streaming_frequency_preserves_half_turn_ties() {
        let pi = std::f32::consts::PI;
        for direction in [1.0_f32, -1.0] {
            let (frequency, angle) = derive_frequency_sample(direction * pi, 0.0, 2.0, 0.0);
            assert_eq!(frequency, direction);
            assert_eq!(angle, direction * pi);
        }
    }
}
