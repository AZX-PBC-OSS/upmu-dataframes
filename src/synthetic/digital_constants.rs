//! Named constants for digital bit positions in breaker preset.
//!
//! These constants MUST stay synchronized with `digital_preset_breaker()` channel order.
//! Using computed values (1 << bit) ensures consistency - if bit positions change,
//! the preset automatically updates.

use crate::synthetic::scenario::Phase;

pub const BKR_A_CLOSE_BIT: u16 = 0;
pub const BKR_B_CLOSE_BIT: u16 = 1;
pub const BKR_C_CLOSE_BIT: u16 = 2;
pub const BKR_A_TRIP_BIT: u16 = 3;
pub const BKR_B_TRIP_BIT: u16 = 4;
pub const BKR_C_TRIP_BIT: u16 = 5;
pub const RECLOSER_EN_BIT: u16 = 6;
pub const RECLOSER_ACT_BIT: u16 = 7;

pub const BKR_A_CLOSE_MASK: u16 = 1 << BKR_A_CLOSE_BIT;
pub const BKR_B_CLOSE_MASK: u16 = 1 << BKR_B_CLOSE_BIT;
pub const BKR_C_CLOSE_MASK: u16 = 1 << BKR_C_CLOSE_BIT;
pub const BKR_A_TRIP_MASK: u16 = 1 << BKR_A_TRIP_BIT;
pub const BKR_B_TRIP_MASK: u16 = 1 << BKR_B_TRIP_BIT;
pub const BKR_C_TRIP_MASK: u16 = 1 << BKR_C_TRIP_BIT;
pub const RECLOSER_EN_MASK: u16 = 1 << RECLOSER_EN_BIT;
pub const RECLOSER_ACT_MASK: u16 = 1 << RECLOSER_ACT_BIT;

pub const PHASE_A_BREAKER_MASK: u16 = BKR_A_CLOSE_MASK | BKR_A_TRIP_MASK;
pub const PHASE_B_BREAKER_MASK: u16 = BKR_B_CLOSE_MASK | BKR_B_TRIP_MASK;
pub const PHASE_C_BREAKER_MASK: u16 = BKR_C_CLOSE_MASK | BKR_C_TRIP_MASK;

pub const ALL_TRIP_BITS_MASK: u16 = BKR_A_TRIP_MASK | BKR_B_TRIP_MASK | BKR_C_TRIP_MASK;
pub const ALL_CLOSE_BITS_MASK: u16 = BKR_A_CLOSE_MASK | BKR_B_CLOSE_MASK | BKR_C_CLOSE_MASK;

pub const CLOSE_TO_TRIP_OFFSET: u16 = 3;

pub const BREAKER_NORMAL_STATE: u16 =
    BKR_A_CLOSE_MASK | BKR_B_CLOSE_MASK | BKR_C_CLOSE_MASK | RECLOSER_EN_MASK;
pub const BREAKER_TOGGLE_BITS: u16 = BKR_A_CLOSE_MASK
    | BKR_B_CLOSE_MASK
    | BKR_C_CLOSE_MASK
    | BKR_A_TRIP_MASK
    | BKR_B_TRIP_MASK
    | BKR_C_TRIP_MASK;
pub const BREAKER_TOGGLE_PROBABILITY: f32 = 0.0001;

pub const FAULT_TRIP_START_RATIO: f32 = 0.0;
pub const FAULT_TRIP_END_RATIO: f32 = 0.1;
pub const FAULT_RECLOSE_START_RATIO: f32 = 0.8;
pub const FAULT_RECLOSE_END_RATIO: f32 = 1.0;

pub const ANALOG_RNG_SEED_OFFSET: u64 = 0xABCD_1234;
pub const DIGITAL_RNG_SEED_OFFSET: u64 = 0xDEAD_BEEF;

pub fn phase_breaker_mask(phase: Phase) -> u16 {
    match phase {
        Phase::A => PHASE_A_BREAKER_MASK,
        Phase::B => PHASE_B_BREAKER_MASK,
        Phase::C => PHASE_C_BREAKER_MASK,
    }
}

pub fn trip_breaker(state: u16, phase: Phase) -> u16 {
    let mask = phase_breaker_mask(phase);
    let close_mask = mask & ALL_CLOSE_BITS_MASK;
    let trip_mask = mask & ALL_TRIP_BITS_MASK;
    (state & !close_mask) | trip_mask
}

pub fn reclose_breaker(state: u16, phase: Phase) -> u16 {
    let mask = phase_breaker_mask(phase);
    let close_mask = mask & ALL_CLOSE_BITS_MASK;
    let trip_mask = mask & ALL_TRIP_BITS_MASK;
    (state | close_mask) & !trip_mask
}
