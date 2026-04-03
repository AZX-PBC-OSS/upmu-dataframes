use super::types::{FrameModifiers, PhasorOverride, ScenarioContext};
use crate::c37118::types::status::{DataError, StatWord, TimeQualityIndicator, TriggerReason};

pub const SYNC_LOSS_RECOVERY_RATIO: f32 = 0.8;

const GPS_UNLOCK_RAMP_UP_RATIO: f32 = 0.3;
const GPS_UNLOCK_HOLD_RATIO: f32 = 0.4;
const GPS_UNLOCK_RAMP_DOWN_RATIO: f32 = 0.3;

const TIME_QUALITY_RAMP: [u8; 8] = [
    (TimeQualityIndicator::Locked as u8) << 5,
    (TimeQualityIndicator::Lt100ns as u8) << 5,
    (TimeQualityIndicator::Lt1us as u8) << 5,
    (TimeQualityIndicator::Lt10us as u8) << 5,
    (TimeQualityIndicator::Lt100us as u8) << 5,
    (TimeQualityIndicator::Lt1ms as u8) << 5,
    (TimeQualityIndicator::Lt10ms as u8) << 5,
    (TimeQualityIndicator::Unreliable as u8) << 5,
];

const LEAP_SECOND_PENDING: u8 = 0x10;
const LEAP_SECOND_OCCURRED: u8 = 0x08;

// Sets StatWord TQI (time_quality) to indicate degraded sync, but does NOT touch the
// FRACSEC quality byte (time_quality_override). The FRACSEC byte tracks GPS/leap-second
// state; SyncLoss is a PMU-level sync failure distinct from GPS lock quality.
pub fn compute_sync_loss(
    _scenario: &super::Scenario,
    frame_offset: usize,
    duration_frames: usize,
    _ctx: &ScenarioContext,
) -> FrameModifiers {
    let recover_threshold = (duration_frames as f32 * SYNC_LOSS_RECOVERY_RATIO) as usize;

    if frame_offset < recover_threshold {
        FrameModifiers {
            stat_override: Some(
                StatWord::new()
                    .with_pmu_sync(false)
                    .with_time_quality(TimeQualityIndicator::Lt1ms),
            ),
            ..Default::default()
        }
    } else {
        FrameModifiers {
            stat_override: Some(
                StatWord::new()
                    .with_data_error(DataError::Good)
                    .with_pmu_sync(true)
                    .with_time_quality(TimeQualityIndicator::Locked),
            ),
            ..Default::default()
        }
    }
}

pub fn compute_config_change_pending(
    _scenario: &super::Scenario,
    _frame_offset: usize,
    _duration_frames: usize,
    _ctx: &ScenarioContext,
) -> FrameModifiers {
    FrameModifiers {
        stat_override: Some(StatWord::new().with_config_change(true)),
        ..Default::default()
    }
}

pub fn compute_data_quality_degradation(
    scenario: &super::Scenario,
    _frame_offset: usize,
    _duration_frames: usize,
    _ctx: &ScenarioContext,
) -> FrameModifiers {
    let error_type = match scenario {
        super::Scenario::DataQualityDegradation { error_type } => *error_type,
        _ => DataError::PmuError,
    };

    FrameModifiers {
        stat_override: Some(
            StatWord::new()
                .with_data_error(error_type)
                .with_data_modified(true),
        ),
        ..Default::default()
    }
}

pub fn compute_trigger_event(
    _scenario: &super::Scenario,
    _frame_offset: usize,
    _duration_frames: usize,
    _ctx: &ScenarioContext,
) -> FrameModifiers {
    FrameModifiers {
        stat_override: Some(
            StatWord::new()
                .with_trigger_detected(true)
                .with_trigger_reason(TriggerReason::Manual),
        ),
        ..Default::default()
    }
}

pub fn modify_trigger_reason(
    stat: StatWord,
    has_voltage_sag: bool,
    has_voltage_swell: bool,
    has_freq_event: bool,
) -> StatWord {
    if has_voltage_sag {
        stat.with_trigger_reason(TriggerReason::MagnitudeLow)
    } else if has_voltage_swell {
        stat.with_trigger_reason(TriggerReason::MagnitudeHigh)
    } else if has_freq_event {
        stat.with_trigger_reason(TriggerReason::FreqHighLow)
    } else {
        stat.with_trigger_reason(TriggerReason::Manual)
    }
}

// Sets the FRACSEC quality byte (time_quality_override) to reflect GPS lock degradation,
// but does NOT set StatWord TQI. GPS unlock is a time-source quality event reported via
// FRACSEC; the StatWord TQI reflects PMU sync state, which remains valid during a GPS
// unlock if the PMU has a holdover oscillator.
pub fn compute_gps_unlock(
    _scenario: &super::Scenario,
    frame_offset: usize,
    duration_frames: usize,
    _ctx: &ScenarioContext,
) -> FrameModifiers {
    let total = duration_frames as f32;
    let progress = frame_offset as f32 / total;

    let quality_byte = if progress < GPS_UNLOCK_RAMP_UP_RATIO {
        let ramp_progress = progress / GPS_UNLOCK_RAMP_UP_RATIO;
        let step = ((ramp_progress * 8.0) as usize).min(7);
        TIME_QUALITY_RAMP[step]
    } else if progress < GPS_UNLOCK_RAMP_UP_RATIO + GPS_UNLOCK_HOLD_RATIO {
        TIME_QUALITY_RAMP[7]
    } else {
        let ramp_down_progress = (progress - GPS_UNLOCK_RAMP_UP_RATIO - GPS_UNLOCK_HOLD_RATIO)
            / GPS_UNLOCK_RAMP_DOWN_RATIO;
        let step = ((1.0 - ramp_down_progress) * 8.0).round() as usize;
        TIME_QUALITY_RAMP[step.min(7)]
    };

    FrameModifiers {
        time_quality_override: Some(quality_byte),
        ..Default::default()
    }
}

pub fn compute_leap_second(
    _scenario: &super::Scenario,
    frame_offset: usize,
    duration_frames: usize,
    _ctx: &ScenarioContext,
) -> FrameModifiers {
    let midpoint = duration_frames / 2;
    let quality_byte = if frame_offset < midpoint {
        LEAP_SECOND_PENDING
    } else {
        LEAP_SECOND_OCCURRED
    };

    FrameModifiers {
        time_quality_override: Some(quality_byte),
        ..Default::default()
    }
}

pub fn compute_invalid_measurement(
    _scenario: &super::Scenario,
    _frame_offset: usize,
    _duration_frames: usize,
    ctx: &ScenarioContext,
) -> FrameModifiers {
    // Float32 uses NaN; Int16 (phunit_scale != 0) uses Zero.
    let phasor_override = if ctx.phunit_scale == 0 {
        PhasorOverride::NaN
    } else {
        PhasorOverride::Zero
    };

    FrameModifiers {
        stat_override: Some(StatWord::new().with_data_error(DataError::PmuErrorNoData)),
        phasor_override: Some(phasor_override),
        freq_override: Some(0.0),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_ctx() -> ScenarioContext {
        ScenarioContext::new(7200.0, 300.0, 1000, 120)
    }

    #[test]
    fn test_gps_unlock_ramp_up() {
        let ctx = make_ctx();
        let duration = 100;

        let at_start = compute_gps_unlock(&super::super::Scenario::GpsUnlock, 0, duration, &ctx);
        assert_eq!(at_start.time_quality_override, Some(TIME_QUALITY_RAMP[0]));

        let at_10pct = compute_gps_unlock(&super::super::Scenario::GpsUnlock, 10, duration, &ctx);
        assert_eq!(at_10pct.time_quality_override, Some(TIME_QUALITY_RAMP[2]));

        let at_30pct = compute_gps_unlock(&super::super::Scenario::GpsUnlock, 30, duration, &ctx);
        assert_eq!(at_30pct.time_quality_override, Some(TIME_QUALITY_RAMP[7]));
    }

    #[test]
    fn test_gps_unlock_hold() {
        let ctx = make_ctx();
        let duration = 100;

        let at_50pct = compute_gps_unlock(&super::super::Scenario::GpsUnlock, 50, duration, &ctx);
        assert_eq!(at_50pct.time_quality_override, Some(TIME_QUALITY_RAMP[7]));

        let at_69pct = compute_gps_unlock(&super::super::Scenario::GpsUnlock, 69, duration, &ctx);
        assert_eq!(at_69pct.time_quality_override, Some(TIME_QUALITY_RAMP[7]));
    }

    #[test]
    fn test_gps_unlock_ramp_down() {
        let ctx = make_ctx();
        let duration = 100;

        let at_75pct = compute_gps_unlock(&super::super::Scenario::GpsUnlock, 75, duration, &ctx);
        assert!(at_75pct.time_quality_override.unwrap() > TIME_QUALITY_RAMP[5]);

        let at_85pct = compute_gps_unlock(&super::super::Scenario::GpsUnlock, 85, duration, &ctx);
        assert!(at_85pct.time_quality_override.unwrap() < at_75pct.time_quality_override.unwrap());

        let at_near_end =
            compute_gps_unlock(&super::super::Scenario::GpsUnlock, 98, duration, &ctx);
        assert!(
            at_near_end.time_quality_override.unwrap() < at_85pct.time_quality_override.unwrap()
        );
    }

    #[test]
    fn test_leap_second_pending_first_half() {
        let ctx = make_ctx();
        let duration = 100;

        let at_start = compute_leap_second(&super::super::Scenario::LeapSecond, 0, duration, &ctx);
        assert_eq!(at_start.time_quality_override, Some(LEAP_SECOND_PENDING));

        let at_49pct = compute_leap_second(&super::super::Scenario::LeapSecond, 49, duration, &ctx);
        assert_eq!(at_49pct.time_quality_override, Some(LEAP_SECOND_PENDING));
    }

    #[test]
    fn test_leap_second_occurred_second_half() {
        let ctx = make_ctx();
        let duration = 100;

        let at_50pct = compute_leap_second(&super::super::Scenario::LeapSecond, 50, duration, &ctx);
        assert_eq!(at_50pct.time_quality_override, Some(LEAP_SECOND_OCCURRED));

        let at_end = compute_leap_second(&super::super::Scenario::LeapSecond, 99, duration, &ctx);
        assert_eq!(at_end.time_quality_override, Some(LEAP_SECOND_OCCURRED));
    }

    #[test]
    fn test_leap_second_mutually_exclusive() {
        let ctx = make_ctx();
        let duration = 100;

        let pending = compute_leap_second(&super::super::Scenario::LeapSecond, 0, duration, &ctx);
        let occurred = compute_leap_second(&super::super::Scenario::LeapSecond, 60, duration, &ctx);

        assert!(pending.time_quality_override.unwrap() & LEAP_SECOND_OCCURRED == 0);
        assert!(occurred.time_quality_override.unwrap() & LEAP_SECOND_PENDING == 0);
    }
}
