use crate::c37118::config_frame::ConfigFrame2;
use crate::c37118::data_frame::{DataFrame, PmuData};
use crate::c37118::types::format::{DataType, PhasorNotation};
use crate::c37118::types::phasor::{PhasorData, PhasorPolar, PhasorRectangular};
use crate::c37118::types::status::{DataError, StatWord};
use crate::c37118::types::time::FracSec;
use crate::c37118::types::timestamp_to_soc_fracsec;
use crate::phasor_math::positive_sequence;
use crate::synthetic::config::{AnalogBehavior, NS_PER_SEC, SyntheticConfig};
use crate::synthetic::digital_constants::{
    ANALOG_RNG_SEED_OFFSET, DIGITAL_RNG_SEED_OFFSET, FAULT_RECLOSE_START_RATIO,
    FAULT_TRIP_END_RATIO, reclose_breaker, trip_breaker,
};
use crate::synthetic::scenario::{FrameModifiers, PhasorOverride, ScenarioContext};
use rand::Rng;
use rand::SeedableRng;
use rand::rngs::StdRng;
use rand_distr::{Distribution, Normal};

/// Output of synthetic stream generation: a CFG-2 config frame and a list of
/// (SOC, FRACSEC, per-PMU measurement data) tuples — one per emitted data frame.
pub type DataFrameOutput = (ConfigFrame2, Vec<(u32, FracSec, Vec<PmuData>)>);

const TWO_PI: f32 = std::f32::consts::TAU;
/// Current noise is 10% of voltage noise magnitude.
const CURRENT_NOISE_SENSITIVITY: f32 = 0.1;
const ROLLOVER_PRE_EVENT_BUFFER_NS: u64 = 100_000_000;
const PHUNIT_SCALE_FLOAT: u32 = 0;
const PHUNIT_SCALE_INT16: u32 = 1000;
/// Angular offset between PMUs in multi-PMU streams (simulates electrical distance).
const PMU_ANGLE_OFFSET_DEG: f32 = 5.0;
/// IIR damping factor for random frequency deviation (0.0 = no damping, 1.0 = full).
const FREQ_DAMPING: f32 = 0.1;
/// Maximum random frequency deviation from nominal (Hz). Scenarios can exceed this.
const MAX_FREQ_DEV: f32 = 0.05;

fn apply_fault_to_breaker_state(
    current_state: u16,
    frame_offset: usize,
    fault_duration: usize,
    fault_type: &crate::synthetic::scenario::FaultType,
) -> u16 {
    let fault_progress = frame_offset as f32 / fault_duration as f32;
    let phase = match fault_type {
        crate::synthetic::scenario::FaultType::LineToGround(p) => *p,
        crate::synthetic::scenario::FaultType::LineToLineToGround(p, _) => *p,
        crate::synthetic::scenario::FaultType::LineToLine(p, _) => *p,
    };

    if fault_progress < FAULT_TRIP_END_RATIO {
        trip_breaker(current_state, phase)
    } else if fault_progress > FAULT_RECLOSE_START_RATIO {
        reclose_breaker(current_state, phase)
    } else {
        current_state
    }
}

fn sample_analog_noise(rng: &mut StdRng, stddev: f32) -> f32 {
    if stddev <= 0.0 {
        return 0.0;
    }
    // Safe: stddev > 0.0 guaranteed by early return above
    Normal::new(0.0, stddev as f64).unwrap().sample(rng) as f32
}

/// Generate synthetic IEEE C37.118.2 frames from a [`SyntheticConfig`].
/// Returns the config frame and all data frames (not yet serialized to bytes).
pub fn generate_synthetic_stream(config: &SyntheticConfig) -> DataFrameOutput {
    let cfg_frame = config.build_config_frame2();
    let total_frames = config.total_frames();
    let frame_interval_ns = config.frame_interval_ns();

    let effective_start_time = compute_effective_start_time(config, frame_interval_ns);

    let seed = config.seed.unwrap_or(effective_start_time);
    let mut rng = StdRng::seed_from_u64(seed);
    let v_noise_stddev = config.voltage_noise_pct as f64 / 100.0;
    let voltage_noise = if v_noise_stddev > 0.0 {
        Some(Normal::new(0.0, v_noise_stddev).unwrap())
    } else {
        None
    };
    let freq_noise = if config.freq_noise_stddev > 0.0 {
        Some(Normal::new(0.0, config.freq_noise_stddev as f64).unwrap())
    } else {
        None
    };

    let mut angle_a = 0.0f32;
    let mut freq_dev = 0.0f32;
    let mut prev_total_freq = 0.0f32;

    let ctx = ScenarioContext::new(
        config.voltage_base_ln,
        config.current_base,
        match config.phasor_encoding {
            DataType::Float32 => PHUNIT_SCALE_FLOAT,
            DataType::Int16 => PHUNIT_SCALE_INT16,
        },
        config.data_rate,
    );

    let mut frames = Vec::with_capacity(total_frames);

    let mut analog_noise_rngs: Vec<StdRng> = (0..config.pmu_count)
        .map(|i| {
            StdRng::seed_from_u64(
                seed.wrapping_add(ANALOG_RNG_SEED_OFFSET)
                    .wrapping_add(i as u64),
            )
        })
        .collect();

    let channel_count = config.analog_channels.len();
    let mut analog_state: Vec<Vec<f32>> = vec![vec![0.0; channel_count]; config.pmu_count];
    let mut discrete_step_counter: Vec<Vec<usize>> = vec![vec![0; channel_count]; config.pmu_count];
    let mut discrete_step_index: Vec<Vec<usize>> = vec![vec![0; channel_count]; config.pmu_count];

    for pmu_idx in 0..config.pmu_count {
        for (idx, channel) in config.analog_channels.iter().enumerate() {
            if let AnalogBehavior::DiscreteStep { values, .. } = &channel.behavior {
                if !values.is_empty() {
                    let mid_idx = values.len() / 2;
                    analog_state[pmu_idx][idx] = values[mid_idx];
                    discrete_step_index[pmu_idx][idx] = mid_idx;
                }
            } else {
                analog_state[pmu_idx][idx] = channel.base_value;
            }
        }
    }

    let mut digital_states: Vec<Vec<u16>> = (0..config.pmu_count)
        .map(|_| {
            config
                .digital_words
                .iter()
                .map(|w| w.normal_state)
                .collect()
        })
        .collect();

    let mut digital_toggle_rngs: Vec<StdRng> = (0..config.pmu_count)
        .map(|i| {
            StdRng::seed_from_u64(
                seed.wrapping_add(DIGITAL_RNG_SEED_OFFSET)
                    .wrapping_add(i as u64),
            )
        })
        .collect();

    for frame_idx in 0..total_frames {
        let nominal_ts_ns = effective_start_time + frame_idx as u64 * frame_interval_ns;

        let mut modifiers = FrameModifiers::default();
        for instance in &config.scenarios {
            if instance.is_active(frame_idx) {
                let frame_offset = instance.frame_offset(frame_idx);
                let scenario_mods =
                    instance
                        .scenario
                        .compute(frame_offset, instance.duration_frames, &ctx);
                modifiers.accumulate(&scenario_mods);
            }
        }

        if modifiers.skip_frame {
            continue;
        }

        let ts_ns = nominal_ts_ns.saturating_add_signed(modifiers.timestamp_jitter_ns);
        let (soc, fracsec_base) = timestamp_to_soc_fracsec(ts_ns, config.time_base)
            .expect("timestamp conversion should not fail");

        let fracsec = if let Some(q_override) = modifiers.time_quality_override {
            FracSec::new(
                crate::c37118::types::time::TimeQuality::new(q_override),
                fracsec_base.fraction,
            )
        } else {
            fracsec_base
        };

        let v_noise_factor = 1.0
            + voltage_noise
                .as_ref()
                .map(|d| d.sample(&mut rng) as f32)
                .unwrap_or(0.0);
        let v_base = config.voltage_base_ln * v_noise_factor;

        let v_mag_a = v_base * modifiers.v_factor[0] + modifiers.v_offset[0];
        let v_mag_b = v_base * modifiers.v_factor[1] + modifiers.v_offset[1];
        let v_mag_c = v_base * modifiers.v_factor[2] + modifiers.v_offset[2];

        let base_freq = config.nominal_freq + freq_dev;
        let freq_offset = modifiers.freq_override.unwrap_or(modifiers.freq_offset);
        angle_a += (TWO_PI * (base_freq + freq_offset)) / config.data_rate as f32;
        angle_a = angle_a.rem_euclid(TWO_PI);
        if angle_a > std::f32::consts::PI {
            angle_a -= TWO_PI;
        }

        let angle_b = angle_a - TWO_PI / 3.0 + modifiers.angle_offset[1];
        let angle_c = angle_a + TWO_PI / 3.0 + modifiers.angle_offset[2];
        let angle_a_frame = angle_a + modifiers.angle_offset[0];

        let va = PhasorPolar::new(v_mag_a.max(0.0), angle_a_frame);
        let vb = PhasorPolar::new(v_mag_b.max(0.0), angle_b);
        let vc = PhasorPolar::new(v_mag_c.max(0.0), angle_c);
        let v_pos = positive_sequence(&va, &vb, &vc);

        let current_factor = 1.0
            + voltage_noise
                .as_ref()
                .map(|d| d.sample(&mut rng) as f32)
                .unwrap_or(0.0)
                * CURRENT_NOISE_SENSITIVITY;
        let i_base = config.current_base * current_factor;

        let i_mag_a = modifiers.i_override[0]
            .unwrap_or(i_base * (v_mag_a / config.voltage_base_ln) * modifiers.i_factor[0]);
        let i_mag_b = modifiers.i_override[1]
            .unwrap_or(i_base * (v_mag_b / config.voltage_base_ln) * modifiers.i_factor[1]);
        let i_mag_c = modifiers.i_override[2]
            .unwrap_or(i_base * (v_mag_c / config.voltage_base_ln) * modifiers.i_factor[2]);

        let i_angle_a = angle_a_frame - std::f32::consts::FRAC_PI_6;
        let i_angle_b = angle_b - std::f32::consts::FRAC_PI_6;
        let i_angle_c = angle_c - std::f32::consts::FRAC_PI_6;

        let ia = PhasorPolar::new(i_mag_a.max(0.0), i_angle_a);
        let ib = PhasorPolar::new(i_mag_b.max(0.0), i_angle_b);
        let ic = PhasorPolar::new(i_mag_c.max(0.0), i_angle_c);
        let i_pos = positive_sequence(&ia, &ib, &ic);

        let noise_sample = freq_noise
            .as_ref()
            .map(|d| d.sample(&mut rng) as f32)
            .unwrap_or(0.0);
        let clamped_noise = (freq_dev * (1.0 - FREQ_DAMPING) + noise_sample * FREQ_DAMPING)
            .clamp(-MAX_FREQ_DEV, MAX_FREQ_DEV);
        let freq_dev_with_offset = modifiers
            .freq_override
            .unwrap_or(clamped_noise + modifiers.freq_offset);
        let dfreq = if frame_idx == 0 {
            0.0
        } else {
            (freq_dev_with_offset - prev_total_freq) * config.data_rate as f32
        };
        prev_total_freq = freq_dev_with_offset;
        freq_dev = clamped_noise;

        let pmu_angle_offset_rad = PMU_ANGLE_OFFSET_DEG.to_radians();

        update_digital_states(config, frame_idx, &mut digital_states);

        let mut pmu_data_list = Vec::with_capacity(config.pmu_count);

        for pmu_idx in 0..config.pmu_count {
            let pmu_angle_offset = pmu_angle_offset_rad * pmu_idx as f32;
            let (pmu_v_base, pmu_i_base) = pmu_bases(config, pmu_idx);

            let v_scale = pmu_v_base / config.voltage_base_ln;
            let i_scale = pmu_i_base / config.current_base;

            let phasors = build_phasors(
                config,
                pmu_angle_offset,
                &PhaseInputs {
                    v_mag: [v_mag_a * v_scale, v_mag_b * v_scale, v_mag_c * v_scale],
                    v_pos: PhasorPolar::new(v_pos.magnitude * v_scale, v_pos.angle_rad),
                    i_mag: [i_mag_a * i_scale, i_mag_b * i_scale, i_mag_c * i_scale],
                    i_pos: PhasorPolar::new(i_pos.magnitude * i_scale, i_pos.angle_rad),
                    v_angle: [angle_a_frame, angle_b, angle_c],
                    i_angle: [i_angle_a, i_angle_b, i_angle_c],
                },
            );

            let phasors = apply_phasor_override(phasors, modifiers.phasor_override);

            let (v_a_mag, v_a_angle, i_a_mag, i_a_angle) =
                extract_reference_values(&phasors, config.phasor_count);

            let analogs = generate_analogs(
                config,
                &mut analog_noise_rngs[pmu_idx],
                &mut AnalogState {
                    values: &mut analog_state[pmu_idx],
                    step_counters: &mut discrete_step_counter[pmu_idx],
                    step_indices: &mut discrete_step_index[pmu_idx],
                },
                v_a_mag,
                i_a_mag,
                v_a_angle,
                i_a_angle,
            );

            let digital_words = generate_digitals(
                config,
                frame_idx,
                &digital_states[pmu_idx],
                &mut digital_toggle_rngs[pmu_idx],
            );

            digital_states[pmu_idx] = digital_words.clone();

            let stat = build_stat_word(&modifiers, config, frame_idx);

            let (frame_freq, frame_dfreq) = if modifiers.phasor_override.is_some() {
                (0.0, 0.0)
            } else {
                (freq_dev_with_offset, dfreq)
            };

            let pmu_data = PmuData::new(
                stat,
                phasors,
                frame_freq,
                frame_dfreq,
                analogs,
                digital_words,
            );
            pmu_data_list.push(pmu_data);
        }

        if modifiers.duplicate_frame {
            frames.push((soc, fracsec, pmu_data_list.clone()));
        }
        frames.push((soc, fracsec, pmu_data_list));
    }

    (cfg_frame, frames)
}

fn compute_effective_start_time(config: &SyntheticConfig, frame_interval_ns: u64) -> u64 {
    let mut effective_start_time = config.start_time;

    // Find the first TimestampRollover scenario and adjust start time so the
    // rollover event lands on a UTC second boundary. validate() ensures at most one.
    for instance in &config.scenarios {
        if instance.scenario.requires_time_adjustment() {
            let start_frame = instance.start_frame;
            let original_start_ns = config.start_time + start_frame as u64 * frame_interval_ns;
            let second_boundary = (original_start_ns / NS_PER_SEC) * NS_PER_SEC;
            let target_offset_ns = second_boundary.saturating_sub(ROLLOVER_PRE_EVENT_BUFFER_NS);
            effective_start_time =
                target_offset_ns.saturating_sub(start_frame as u64 * frame_interval_ns);
            break;
        }
    }
    effective_start_time
}

fn pmu_bases(config: &SyntheticConfig, pmu_idx: usize) -> (f32, f32) {
    let override_voltage = config
        .pmu_overrides
        .get(pmu_idx)
        .and_then(|o| o.voltage_base_ln);
    let override_current = config
        .pmu_overrides
        .get(pmu_idx)
        .and_then(|o| o.current_base);
    (
        override_voltage.unwrap_or(config.voltage_base_ln),
        override_current.unwrap_or(config.current_base),
    )
}

/// Per-phase voltage and current values for phasor construction.
struct PhaseInputs {
    v_mag: [f32; 3],
    v_pos: PhasorPolar,
    i_mag: [f32; 3],
    i_pos: PhasorPolar,
    v_angle: [f32; 3],
    i_angle: [f32; 3],
}

fn build_phasors(
    config: &SyntheticConfig,
    pmu_angle_offset: f32,
    inputs: &PhaseInputs,
) -> Vec<PhasorData> {
    let phasor_count = config.phasor_count;

    use crate::synthetic::config::PHASOR_SET_SIZE;
    let mut phasors = Vec::with_capacity(phasor_count);

    for phasor_idx in 0..phasor_count {
        let set_idx = phasor_idx / PHASOR_SET_SIZE;
        let is_voltage = config.is_voltage_phasor(phasor_idx);

        let phase_offset = if set_idx > 0 {
            (set_idx as f32) * 0.1
        } else {
            0.0
        };

        if !is_voltage {
            let idx_in_set = phasor_idx % PHASOR_SET_SIZE;
            let local_idx = idx_in_set - 4;

            let base_mag = match local_idx {
                0 => inputs.i_mag[0],
                1 => inputs.i_mag[1],
                2 => inputs.i_mag[2],
                3 => inputs.i_pos.magnitude,
                _ => inputs.i_pos.magnitude,
            };

            let base_angle = match local_idx {
                0 => inputs.i_angle[0],
                1 => inputs.i_angle[1],
                2 => inputs.i_angle[2],
                3 => inputs.i_pos.angle_rad,
                _ => inputs.i_pos.angle_rad,
            };
            let angle = base_angle + phase_offset + pmu_angle_offset;

            phasors.push(PhasorData::Polar(PhasorPolar::new(
                base_mag.max(0.0),
                angle,
            )));
        } else {
            let local_idx = phasor_idx % PHASOR_SET_SIZE;

            let base_mag = match local_idx {
                0 => inputs.v_mag[0],
                1 => inputs.v_mag[1],
                2 => inputs.v_mag[2],
                3 => inputs.v_pos.magnitude,
                _ => inputs.v_pos.magnitude,
            };

            let base_angle = match local_idx {
                0 => inputs.v_angle[0],
                1 => inputs.v_angle[1],
                2 => inputs.v_angle[2],
                3 => inputs.v_pos.angle_rad,
                _ => inputs.v_pos.angle_rad,
            };
            let angle = base_angle + phase_offset + pmu_angle_offset;

            phasors.push(PhasorData::Polar(PhasorPolar::new(
                base_mag.max(0.0),
                angle,
            )));
        }
    }

    if config.phasor_notation == PhasorNotation::Rectangular {
        phasors
            .into_iter()
            .map(|p| match p {
                PhasorData::Polar(polar) => {
                    let real = polar.magnitude * polar.angle_rad.cos();
                    let imaginary = polar.magnitude * polar.angle_rad.sin();
                    PhasorData::Rectangular(PhasorRectangular::new(real, imaginary))
                }
                PhasorData::Rectangular(r) => PhasorData::Rectangular(r),
            })
            .collect()
    } else {
        phasors
    }
}

fn apply_phasor_override(
    phasors: Vec<PhasorData>,
    override_mode: Option<PhasorOverride>,
) -> Vec<PhasorData> {
    let Some(mode) = override_mode else {
        return phasors;
    };
    phasors
        .into_iter()
        .map(|p| match (p, mode) {
            (PhasorData::Polar(_), PhasorOverride::NaN) => {
                PhasorData::Polar(PhasorPolar::new(f32::NAN, f32::NAN))
            }
            (PhasorData::Rectangular(_), PhasorOverride::NaN) => {
                PhasorData::Rectangular(PhasorRectangular::new(f32::NAN, f32::NAN))
            }
            (PhasorData::Polar(_), PhasorOverride::Zero) => {
                PhasorData::Polar(PhasorPolar::new(0.0, 0.0))
            }
            (PhasorData::Rectangular(_), PhasorOverride::Zero) => {
                PhasorData::Rectangular(PhasorRectangular::new(0.0, 0.0))
            }
        })
        .collect()
}

fn phasor_to_mag_angle(p: &PhasorData) -> (f32, f32) {
    match p {
        PhasorData::Polar(p) => (p.magnitude, p.angle_rad),
        PhasorData::Rectangular(r) => {
            let magnitude = (r.real * r.real + r.imaginary * r.imaginary).sqrt();
            let angle = r.imaginary.atan2(r.real);
            (magnitude, angle)
        }
    }
}

fn extract_reference_values(phasors: &[PhasorData], phasor_count: usize) -> (f32, f32, f32, f32) {
    let (v_a_mag, v_a_angle) = phasors
        .first()
        .map(phasor_to_mag_angle)
        .unwrap_or((7200.0, 0.0));

    let i_a_index = if phasor_count >= 4 { 4 } else { phasor_count };
    let (i_a_mag, i_a_angle) = phasors
        .get(i_a_index)
        .map(phasor_to_mag_angle)
        .unwrap_or((300.0, 0.0));

    (v_a_mag, v_a_angle, i_a_mag, i_a_angle)
}

/// Per-PMU analog state passed by mutable reference to avoid excessive function arguments.
struct AnalogState<'a> {
    values: &'a mut [f32],
    step_counters: &'a mut [usize],
    step_indices: &'a mut [usize],
}

fn generate_analogs(
    config: &SyntheticConfig,
    rng: &mut StdRng,
    state: &mut AnalogState<'_>,
    v_a_mag: f32,
    i_a_mag: f32,
    v_a_angle: f32,
    i_a_angle: f32,
) -> Vec<f32> {
    config
        .analog_channels
        .iter()
        .enumerate()
        .map(|(idx, channel)| {
            let noise = sample_analog_noise(rng, channel.noise_stddev);

            match &channel.behavior {
                AnalogBehavior::RandomWalk {
                    step_size,
                    min,
                    max,
                } => {
                    let new_value = (state.values[idx] + noise * step_size).clamp(*min, *max);
                    state.values[idx] = new_value;
                    new_value
                }
                AnalogBehavior::DiscreteStep {
                    values,
                    dwell_frames,
                } => {
                    if values.is_empty() {
                        state.values[idx]
                    } else {
                        state.step_counters[idx] += 1;
                        if state.step_counters[idx] >= *dwell_frames {
                            state.step_counters[idx] = 0;
                            state.step_indices[idx] = (state.step_indices[idx] + 1) % values.len();
                        }
                        values[state.step_indices[idx]] + noise
                    }
                }
                AnalogBehavior::DerivedPower { reactive } => {
                    let angle_diff = v_a_angle - i_a_angle;
                    let power_factor = if *reactive {
                        angle_diff.sin()
                    } else {
                        angle_diff.cos()
                    };
                    v_a_mag * i_a_mag * power_factor + noise
                }
                AnalogBehavior::Constant => channel.base_value + noise,
            }
        })
        .collect()
}

fn generate_digitals(
    config: &SyntheticConfig,
    frame_idx: usize,
    digital_states: &[u16],
    digital_toggle_rng: &mut StdRng,
) -> Vec<u16> {
    let has_unbalanced_fault = config.scenarios.iter().any(|instance| {
        instance.is_active(frame_idx)
            && matches!(
                instance.scenario,
                crate::synthetic::scenario::Scenario::UnbalancedFault { .. }
            )
    });

    let mut digital_words = Vec::with_capacity(config.digital_words.len());

    for (word_idx, word_config) in config.digital_words.iter().enumerate() {
        let current_state = digital_states
            .get(word_idx)
            .copied()
            .unwrap_or(word_config.normal_state);

        if has_unbalanced_fault {
            let mut new_state = current_state;
            for instance in &config.scenarios {
                if instance.is_active(frame_idx)
                    && let crate::synthetic::scenario::Scenario::UnbalancedFault {
                        fault_type,
                        severity_pu: _,
                        fault_current_multiplier: _,
                    } = &instance.scenario
                {
                    let frame_offset = instance.frame_offset(frame_idx);
                    let fault_duration = instance.duration_frames;
                    new_state = apply_fault_to_breaker_state(
                        new_state,
                        frame_offset,
                        fault_duration,
                        fault_type,
                    );
                }
            }
            digital_words.push(new_state);
        } else {
            let mut new_state = current_state;
            for bit_idx in 0..16u16 {
                if (word_config.toggle_bits & (1 << bit_idx)) != 0 {
                    let toggle_roll: f32 = digital_toggle_rng.random();
                    if toggle_roll < word_config.toggle_probability {
                        new_state ^= 1 << bit_idx;
                    }
                }
            }
            digital_words.push(new_state);
        }
    }
    digital_words
}

fn build_stat_word(
    modifiers: &FrameModifiers,
    config: &SyntheticConfig,
    frame_idx: usize,
) -> StatWord {
    let has_trigger = config.scenarios.iter().any(|instance| {
        instance.is_active(frame_idx)
            && matches!(
                instance.scenario,
                crate::synthetic::scenario::Scenario::TriggerEvent
            )
    });

    let has_voltage_sag = config.scenarios.iter().any(|instance| {
        instance.is_active(frame_idx)
            && matches!(
                instance.scenario,
                crate::synthetic::scenario::Scenario::VoltageSag { .. }
            )
    });

    let has_voltage_swell = config.scenarios.iter().any(|instance| {
        instance.is_active(frame_idx)
            && matches!(
                instance.scenario,
                crate::synthetic::scenario::Scenario::VoltageSwell { .. }
            )
    });

    let has_freq_event = config.scenarios.iter().any(|instance| {
        instance.is_active(frame_idx)
            && matches!(
                instance.scenario,
                crate::synthetic::scenario::Scenario::FrequencyEvent { .. }
            )
    });

    match modifiers.stat_override {
        Some(sw) => {
            if has_trigger {
                crate::synthetic::scenario::status::modify_trigger_reason(
                    sw,
                    has_voltage_sag,
                    has_voltage_swell,
                    has_freq_event,
                )
            } else {
                sw
            }
        }
        None => StatWord::new()
            .with_data_error(DataError::Good)
            .with_pmu_sync(true),
    }
}

fn update_digital_states(
    config: &SyntheticConfig,
    frame_idx: usize,
    digital_states: &mut [Vec<u16>],
) {
    let has_unbalanced_fault = config.scenarios.iter().any(|instance| {
        instance.is_active(frame_idx)
            && matches!(
                instance.scenario,
                crate::synthetic::scenario::Scenario::UnbalancedFault { .. }
            )
    });

    for pmu_states in digital_states.iter_mut() {
        for (word_idx, _word_config) in config.digital_words.iter().enumerate() {
            let current_state = pmu_states[word_idx];
            let mut final_state = current_state;

            if has_unbalanced_fault {
                for instance in &config.scenarios {
                    if instance.is_active(frame_idx)
                        && let crate::synthetic::scenario::Scenario::UnbalancedFault {
                            fault_type,
                            severity_pu: _,
                            fault_current_multiplier: _,
                        } = &instance.scenario
                    {
                        let frame_offset = instance.frame_offset(frame_idx);
                        let fault_duration = instance.duration_frames;
                        final_state = apply_fault_to_breaker_state(
                            final_state,
                            frame_offset,
                            fault_duration,
                            fault_type,
                        );
                    }
                }
            }
            pmu_states[word_idx] = final_state;
        }
    }
}

/// Generate and serialize a complete IEEE C37.118.2 binary stream (CFG-2 + data frames).
/// Returns the raw bytes ready to write to a file or send over TCP.
pub fn write_synthetic_stream(
    config: &SyntheticConfig,
) -> Result<Vec<u8>, crate::c37118::error::C37Error> {
    use crate::c37118::config_frame::write_config_frame;
    use crate::c37118::data_frame::write_data_frame;
    use crate::c37118::types::protocol::FrameType;

    let (cfg_frame, frames) = generate_synthetic_stream(config);

    let zero_fracsec = FracSec::new(crate::c37118::types::time::TimeQuality::new(0), 0);
    let mut output = Vec::new();

    // Session preamble: HDR → CFG-1 → CFG-2 → CFG-3 → CMD TurnOnData
    if let Some(ref text) = config.header_text {
        use crate::c37118::header_frame::{HeaderFrame, write_header_frame};
        let hdr = HeaderFrame { text: text.clone() };
        output.extend_from_slice(&write_header_frame(&hdr, config.idcode, 0, zero_fracsec)?);
    }

    if config.include_cfg1 {
        output.extend_from_slice(&write_config_frame(
            &cfg_frame,
            FrameType::Cfg1,
            config.idcode,
            0,
            zero_fracsec,
        )?);
    }

    let cfg_bytes =
        write_config_frame(&cfg_frame, FrameType::Cfg2, config.idcode, 0, zero_fracsec)?;
    output.extend_from_slice(&cfg_bytes);

    if config.include_cfg3 {
        use crate::c37118::cfg3_frame::{cfg2_to_cfg3, write_config_frame3};
        let cfg3 = cfg2_to_cfg3(&cfg_frame);
        output.extend_from_slice(&write_config_frame3(&cfg3, config.idcode, 0, zero_fracsec)?);
    }

    if config.include_commands {
        use crate::c37118::command_frame::{CommandCode, CommandFrame, write_command_frame};
        let cmd = CommandFrame {
            command: CommandCode::TurnOnData,
            extended_payload: None,
        };
        output.extend_from_slice(&write_command_frame(&cmd, config.idcode, 0, zero_fracsec)?);
    }

    let frame_interval_ns = config.frame_interval_ns();
    let retransmit_interval_ns: Option<u64> = config
        .cfg2_retransmit_interval_secs
        .filter(|&s| s > 0.0)
        .map(|s| (s * NS_PER_SEC as f64) as u64);

    let mut next_retransmit_ns: u64 = retransmit_interval_ns.unwrap_or(u64::MAX);

    for (frame_idx, (soc, fracsec, pmu_data_list)) in frames.into_iter().enumerate() {
        let elapsed_ns = frame_idx as u64 * frame_interval_ns;

        if let Some(interval_ns) = retransmit_interval_ns
            && elapsed_ns >= next_retransmit_ns
        {
            output.extend_from_slice(&cfg_bytes);
            next_retransmit_ns = elapsed_ns
                .saturating_div(interval_ns)
                .saturating_add(1)
                .saturating_mul(interval_ns);
        }

        let data_frame = DataFrame::new(pmu_data_list);
        let data_bytes = write_data_frame(&data_frame, &cfg_frame, config.idcode, soc, fracsec)?;
        output.extend_from_slice(&data_bytes);
    }

    if config.include_commands {
        use crate::c37118::command_frame::{CommandCode, CommandFrame, write_command_frame};
        let cmd = CommandFrame {
            command: CommandCode::TurnOffData,
            extended_payload: None,
        };
        output.extend_from_slice(&write_command_frame(&cmd, config.idcode, 0, zero_fracsec)?);
    }

    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::c37118::types::phasor::PhasorData;
    use crate::synthetic::scenario::{Scenario, ScenarioInstance};

    fn make_test_config() -> SyntheticConfig {
        SyntheticConfig {
            nominal_freq: 60.0,
            voltage_base_ln: 7200.0,
            current_base: 300.0,
            freq_noise_stddev: 0.0,
            voltage_noise_pct: 0.0,
            start_time: 1_000_000_000,
            duration_secs: 1.0,
            data_rate: 120,
            config_count: 1,
            phasor_encoding: DataType::Float32,
            analog_encoding: DataType::Float32,
            freq_encoding: DataType::Float32,
            phasor_notation: PhasorNotation::Polar,
            station_name: "TEST".to_string(),
            idcode: 1,
            scenarios: Vec::new(),
            seed: Some(42),
            phasor_count: 8,
            analog_channels: Vec::new(),
            digital_words: Vec::new(),
            pmu_count: 1,
            pmu_overrides: Vec::new(),
            time_base: 1_000_000,
            cfg2_retransmit_interval_secs: None,
            header_text: None,
            include_cfg1: false,
            include_cfg3: false,
            include_commands: false,
        }
    }

    #[test]
    fn test_generate_synthetic_stream_frame_count() {
        let config = SyntheticConfig {
            duration_secs: 1.0,
            data_rate: 120,
            ..make_test_config()
        };
        let (_, frames) = generate_synthetic_stream(&config);
        assert_eq!(frames.len(), 120);
    }

    #[test]
    fn test_generate_synthetic_stream_phasor_count() {
        let config = make_test_config();
        let (_, frames) = generate_synthetic_stream(&config);
        assert_eq!(frames[0].2[0].phasors.len(), 8);
    }

    #[test]
    fn test_generate_synthetic_stream_voltage_phasors() {
        let config = make_test_config();
        let (_, frames) = generate_synthetic_stream(&config);
        if let PhasorData::Polar(p) = &frames[0].2[0].phasors[0] {
            assert!((p.magnitude - 7200.0).abs() < 1.0);
        } else {
            panic!("expected polar phasor");
        }
    }

    #[test]
    fn test_generate_synthetic_stream_current_phasors() {
        let config = make_test_config();
        let (_, frames) = generate_synthetic_stream(&config);
        if let PhasorData::Polar(p) = &frames[0].2[0].phasors[4] {
            assert!((p.magnitude - 300.0).abs() < 1.0);
        } else {
            panic!("expected polar phasor");
        }
    }

    #[test]
    fn test_generate_synthetic_stream_three_phase_balanced() {
        let config = make_test_config();
        let (_, frames) = generate_synthetic_stream(&config);
        let pmu_data = &frames[0].2[0];
        if let (Some(va), Some(vb), Some(vc)) = (
            pmu_data.phasors.first().and_then(|p| match p {
                PhasorData::Polar(p) => Some(p),
                _ => None,
            }),
            pmu_data.phasors.get(1).and_then(|p| match p {
                PhasorData::Polar(p) => Some(p),
                _ => None,
            }),
            pmu_data.phasors.get(2).and_then(|p| match p {
                PhasorData::Polar(p) => Some(p),
                _ => None,
            }),
        ) {
            let normalize_angle = |a: f32| -> f32 {
                let mut a = a % std::f32::consts::TAU;
                if a > std::f32::consts::PI {
                    a -= std::f32::consts::TAU;
                } else if a < -std::f32::consts::PI {
                    a += std::f32::consts::TAU;
                }
                a
            };

            let diff_ab = normalize_angle(va.angle_rad - vb.angle_rad).abs();
            let diff_bc = normalize_angle(vb.angle_rad - vc.angle_rad).abs();
            let diff_ca = normalize_angle(vc.angle_rad - va.angle_rad).abs();

            let expected = std::f32::consts::FRAC_PI_3 * 2.0;
            assert!(
                (diff_ab - expected).abs() < 0.01,
                "VA-VB angle diff = {} should be ~{}",
                diff_ab,
                expected
            );
            assert!(
                (diff_bc - expected).abs() < 0.01,
                "VB-VC angle diff = {} should be ~{}",
                diff_bc,
                expected
            );
            assert!(
                (diff_ca - expected).abs() < 0.01,
                "VC-VA angle diff = {} should be ~{}",
                diff_ca,
                expected
            );
        }
    }

    #[test]
    fn test_generate_synthetic_stream_frequency_deviation() {
        let config = SyntheticConfig {
            freq_noise_stddev: 0.0,
            ..make_test_config()
        };
        let (_, frames) = generate_synthetic_stream(&config);
        for (_, _, pmu_data_list) in &frames {
            for pmu_data in pmu_data_list {
                assert!(pmu_data.freq_deviation.abs() < 0.5);
            }
        }
    }

    #[test]
    fn test_generate_synthetic_stream_rocof_bounded() {
        let config = make_test_config();
        let (_, frames) = generate_synthetic_stream(&config);
        for (_, _, pmu_data_list) in &frames {
            for pmu_data in pmu_data_list {
                assert!(
                    pmu_data.dfreq.abs() < 1.0,
                    "dfreq = {} too large",
                    pmu_data.dfreq
                );
            }
        }
    }

    #[test]
    fn test_generate_synthetic_stream_timestamps_monotonic() {
        let config = SyntheticConfig {
            duration_secs: 1.0,
            data_rate: 120,
            start_time: 1_000_000_000,
            ..make_test_config()
        };
        let (_, frames) = generate_synthetic_stream(&config);
        let mut prev_ts_ns = 0u64;
        for (soc, fracsec, _) in &frames {
            let ts_ns = (*soc as u64) * 1_000_000_000 + fracsec.fraction as u64;
            assert!(
                ts_ns >= prev_ts_ns,
                "timestamp should not go backwards: {} < {}",
                ts_ns,
                prev_ts_ns
            );
            prev_ts_ns = ts_ns;
        }
    }

    #[test]
    fn test_generate_synthetic_stream_with_sag() {
        let total_frames = 120;
        let mid_frame = total_frames / 2;
        let config = SyntheticConfig {
            duration_secs: 1.0,
            data_rate: 120,
            scenarios: vec![ScenarioInstance {
                scenario: Scenario::VoltageSag { depth_pu: 0.8 },
                start_frame: mid_frame,
                duration_frames: 12,
            }],
            ..make_test_config()
        };
        let (_, frames) = generate_synthetic_stream(&config);
        let mid_idx = frames.len() / 2;
        let sag_frame = &frames[mid_idx].2[0];
        if let PhasorData::Polar(vp) = &sag_frame.phasors[0] {
            assert!(vp.magnitude < 7200.0 * 0.9);
        }
    }

    #[test]
    fn test_write_synthetic_stream() {
        let config = SyntheticConfig {
            duration_secs: 0.1,
            data_rate: 120,
            ..make_test_config()
        };
        let result = write_synthetic_stream(&config);
        assert!(result.is_ok());
        let data = result.unwrap();
        assert!(data.len() > 16);
        assert_eq!(&data[0..2], &[0xAA, 0x32]);
    }

    #[test]
    fn test_write_synthetic_stream_has_data_frames() {
        let config = SyntheticConfig {
            duration_secs: 0.1,
            data_rate: 120,
            ..make_test_config()
        };
        let result = write_synthetic_stream(&config).unwrap();
        let framesize = u16::from_be_bytes([result[2], result[3]]) as usize;
        assert!(result.len() > framesize);
        assert_eq!(&result[framesize..framesize + 2], &[0xAA, 0x02]);
    }

    #[test]
    fn test_round_trip_phasor_count_1() {
        use crate::c37118::parser::stream::parse_stream;
        let config = SyntheticConfig {
            duration_secs: 0.1,
            data_rate: 120,
            phasor_count: 1,
            ..make_test_config()
        };
        let data = write_synthetic_stream(&config).unwrap();
        let (cfg, frames) = parse_stream(&data).unwrap();
        assert_eq!(cfg.pmu_configs[0].phasor_names.len(), 1);
        assert_eq!(frames[0].pmu_data[0].phasors.len(), 1);
    }

    #[test]
    fn test_round_trip_phasor_count_4() {
        use crate::c37118::parser::stream::parse_stream;
        let config = SyntheticConfig {
            duration_secs: 0.1,
            data_rate: 120,
            phasor_count: 4,
            ..make_test_config()
        };
        let data = write_synthetic_stream(&config).unwrap();
        let (cfg, frames) = parse_stream(&data).unwrap();
        assert_eq!(cfg.pmu_configs[0].phasor_names.len(), 4);
        assert_eq!(frames[0].pmu_data[0].phasors.len(), 4);
    }

    #[test]
    fn test_round_trip_phasor_count_16() {
        use crate::c37118::parser::stream::parse_stream;
        let config = SyntheticConfig {
            duration_secs: 0.1,
            data_rate: 120,
            phasor_count: 16,
            ..make_test_config()
        };
        let data = write_synthetic_stream(&config).unwrap();
        let (cfg, frames) = parse_stream(&data).unwrap();
        assert_eq!(cfg.pmu_configs[0].phasor_names.len(), 16);
        assert_eq!(frames[0].pmu_data[0].phasors.len(), 16);
    }

    #[test]
    fn test_round_trip_default_phasor_count() {
        use crate::c37118::parser::stream::parse_stream;
        let config = SyntheticConfig {
            duration_secs: 0.1,
            data_rate: 120,
            phasor_count: 8,
            ..make_test_config()
        };
        let data = write_synthetic_stream(&config).unwrap();
        let (cfg, frames) = parse_stream(&data).unwrap();
        assert_eq!(cfg.pmu_configs[0].phasor_names.len(), 8);
        assert_eq!(frames[0].pmu_data[0].phasors.len(), 8);
    }

    #[test]
    fn test_rectangular_notation_roundtrip() {
        use crate::c37118::parser::stream::parse_stream;
        use crate::c37118::types::phasor::PhasorData;
        let config = SyntheticConfig {
            phasor_notation: PhasorNotation::Rectangular,
            duration_secs: 0.1,
            data_rate: 120,
            seed: Some(42),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            ..Default::default()
        };
        let data = write_synthetic_stream(&config).unwrap();
        let (cfg, frames) = parse_stream(&data).unwrap();

        assert_eq!(
            cfg.pmu_configs[0].format_flags.phasor_notation,
            PhasorNotation::Rectangular
        );

        assert!(!frames.is_empty());
        for frame in &frames {
            for phasor in &frame.pmu_data[0].phasors {
                match phasor {
                    PhasorData::Rectangular(r) => {
                        assert!(r.real.is_finite());
                        assert!(r.imaginary.is_finite());
                    }
                    PhasorData::Polar(_) => panic!("expected Rectangular phasor"),
                }
            }
        }
    }

    #[test]
    fn test_polar_notation_default() {
        use crate::c37118::parser::stream::parse_stream;
        use crate::c37118::types::phasor::PhasorData;
        let config = SyntheticConfig {
            phasor_notation: PhasorNotation::Polar,
            duration_secs: 0.1,
            data_rate: 120,
            seed: Some(42),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            ..Default::default()
        };
        let data = write_synthetic_stream(&config).unwrap();
        let (cfg, frames) = parse_stream(&data).unwrap();

        assert_eq!(
            cfg.pmu_configs[0].format_flags.phasor_notation,
            PhasorNotation::Polar
        );

        assert!(!frames.is_empty());
        for frame in &frames {
            for phasor in &frame.pmu_data[0].phasors {
                match phasor {
                    PhasorData::Polar(p) => {
                        assert!(p.magnitude.is_finite());
                        assert!(p.angle_rad.is_finite());
                    }
                    PhasorData::Rectangular(_) => panic!("expected Polar phasor"),
                }
            }
        }
    }

    #[test]
    fn test_multi_pmu_config_frame_has_correct_count() {
        use crate::c37118::parser::stream::parse_stream;
        let config = SyntheticConfig {
            pmu_count: 3,
            station_name: "TEST".to_string(),
            duration_secs: 0.1,
            data_rate: 60,
            seed: Some(42),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            ..Default::default()
        };
        let data = write_synthetic_stream(&config).unwrap();
        let (cfg, frames) = parse_stream(&data).unwrap();

        assert_eq!(cfg.pmu_configs.len(), 3, "CFG-2 should have 3 PMU configs");
        assert_eq!(cfg.pmu_configs[0].stn, "TEST");
        assert_eq!(cfg.pmu_configs[1].stn, "TEST-PMU2");
        assert_eq!(cfg.pmu_configs[2].stn, "TEST-PMU3");

        assert_eq!(cfg.pmu_configs[0].idcode, 1);
        assert_eq!(cfg.pmu_configs[1].idcode, 2);
        assert_eq!(cfg.pmu_configs[2].idcode, 3);

        assert!(!frames.is_empty());
        assert_eq!(
            frames[0].pmu_data.len(),
            3,
            "Data frame should have 3 PMU data blocks"
        );
    }

    #[test]
    fn test_multi_pmu_timestamps_shared() {
        let config = SyntheticConfig {
            pmu_count: 3,
            duration_secs: 0.1,
            data_rate: 60,
            seed: Some(42),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            ..Default::default()
        };
        let (_, frames) = generate_synthetic_stream(&config);

        assert!(!frames.is_empty());
        let (_soc, _fracsec, pmu_data_list) = &frames[0];
        assert_eq!(pmu_data_list.len(), 3);

        for pmu_data in pmu_data_list {
            assert_eq!(pmu_data.freq_deviation, pmu_data_list[0].freq_deviation);
            assert_eq!(pmu_data.dfreq, pmu_data_list[0].dfreq);
        }
    }

    #[test]
    fn test_multi_pmu_angle_offsets_differ() {
        use crate::c37118::types::phasor::PhasorData;
        let config = SyntheticConfig {
            pmu_count: 3,
            duration_secs: 0.1,
            data_rate: 60,
            seed: Some(42),
            voltage_noise_pct: 0.0,
            freq_noise_stddev: 0.0,
            ..Default::default()
        };
        let (_, frames) = generate_synthetic_stream(&config);

        assert!(!frames.is_empty());
        let (_, _, pmu_data_list) = &frames[0];

        if let (Some(p0), Some(p1), Some(p2)) = (
            pmu_data_list.first().and_then(|p| {
                p.phasors.first().and_then(|x| match x {
                    PhasorData::Polar(p) => Some(p),
                    _ => None,
                })
            }),
            pmu_data_list.get(1).and_then(|p| {
                p.phasors.first().and_then(|x| match x {
                    PhasorData::Polar(p) => Some(p),
                    _ => None,
                })
            }),
            pmu_data_list.get(2).and_then(|p| {
                p.phasors.first().and_then(|x| match x {
                    PhasorData::Polar(p) => Some(p),
                    _ => None,
                })
            }),
        ) {
            let angle_diff_01 = (p1.angle_rad - p0.angle_rad).abs();
            let angle_diff_12 = (p2.angle_rad - p1.angle_rad).abs();
            let expected_offset = PMU_ANGLE_OFFSET_DEG.to_radians();

            assert!(
                (angle_diff_01 - expected_offset).abs() < 0.01,
                "PMU1 to PMU2 angle diff should be ~5 degrees"
            );
            assert!(
                (angle_diff_12 - expected_offset).abs() < 0.01,
                "PMU2 to PMU3 angle diff should be ~5 degrees"
            );
        }
    }

    #[test]
    fn test_single_pmu_station_name_preserved() {
        let config = SyntheticConfig {
            pmu_count: 1,
            station_name: "MY-PMU".to_string(),
            duration_secs: 0.1,
            data_rate: 60,
            seed: Some(42),
            ..Default::default()
        };
        let cfg = config.build_config_frame2();

        assert_eq!(cfg.pmu_configs.len(), 1);
        assert_eq!(cfg.pmu_configs[0].stn, "MY-PMU");
    }
}
