use rand::SeedableRng;
use rand::rngs::StdRng;
use rand_distr::{Distribution, Normal};

use super::types::{FrameModifiers, ScenarioContext};

/// Jitter standard deviation in nanoseconds (~100 µs).
const JITTER_STDDEV_NS: f64 = 100_000.0;

/// Number of frames to duplicate in a DuplicateFrames window.
const DUPLICATE_FRAME_COUNT: usize = 3;

pub fn compute_missed_frames(
    scenario: &super::Scenario,
    frame_offset: usize,
    duration_frames: usize,
    _ctx: &ScenarioContext,
) -> FrameModifiers {
    let super::Scenario::MissedFrames {
        gap_start_ratio,
        gap_count,
    } = scenario
    else {
        return FrameModifiers::default();
    };

    let gap_start = (duration_frames as f32 * gap_start_ratio) as usize;
    let gap_end = gap_start + gap_count;

    if frame_offset >= gap_start && frame_offset < gap_end {
        FrameModifiers {
            skip_frame: true,
            ..Default::default()
        }
    } else {
        FrameModifiers::default()
    }
}

pub fn compute_duplicate_frames(
    scenario: &super::Scenario,
    frame_offset: usize,
    duration_frames: usize,
    _ctx: &ScenarioContext,
) -> FrameModifiers {
    let super::Scenario::DuplicateFrames { dup_start_ratio } = scenario else {
        return FrameModifiers::default();
    };

    let dup_start = (duration_frames as f32 * dup_start_ratio) as usize;
    let dup_end = dup_start + DUPLICATE_FRAME_COUNT;

    if frame_offset >= dup_start && frame_offset < dup_end {
        FrameModifiers {
            duplicate_frame: true,
            ..Default::default()
        }
    } else {
        FrameModifiers::default()
    }
}

pub fn compute_timing_jitter(
    scenario: &super::Scenario,
    frame_offset: usize,
    _duration_frames: usize,
    _ctx: &ScenarioContext,
) -> FrameModifiers {
    let super::Scenario::TimingJitter { seed_offset } = scenario else {
        return FrameModifiers::default();
    };

    // Use a deterministic per-frame seed derived from the scenario seed offset
    // and frame position so jitter is reproducible given a fixed generator seed.
    let frame_seed = seed_offset
        .wrapping_add(frame_offset as u64)
        .wrapping_mul(6364136223846793005);
    let mut rng = StdRng::seed_from_u64(frame_seed);
    let dist = Normal::new(0.0, JITTER_STDDEV_NS).expect("valid normal distribution");
    let jitter_ns = dist.sample(&mut rng) as i64;

    FrameModifiers {
        timestamp_jitter_ns: jitter_ns,
        ..Default::default()
    }
}
