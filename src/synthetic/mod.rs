pub mod config;
pub mod digital_constants;
pub mod generator;
pub mod presets;
pub mod scenario;

/// PHUNIT scale for float32 phasors (scale field ignored per spec).
pub const PHUNIT_SCALE_FLOAT: u32 = 0;
/// PHUNIT scale for int16 phasors (1000 = milliunit resolution).
pub const PHUNIT_SCALE_INT16: u32 = 1000;

pub use config::{
    AnalogBehavior, AnalogChannelConfig, DEFAULT_CURRENT_BASE, DEFAULT_FREQ_NOISE_STDDEV,
    DEFAULT_VOLTAGE_BASE_LN, DEFAULT_VOLTAGE_NOISE_PCT, DigitalWordConfig, SyntheticConfig,
    analog_preset_substation, digital_preset_breaker,
};
pub use digital_constants::{
    BREAKER_NORMAL_STATE, BREAKER_TOGGLE_BITS, BREAKER_TOGGLE_PROBABILITY, PHASE_A_BREAKER_MASK,
    PHASE_B_BREAKER_MASK, PHASE_C_BREAKER_MASK, phase_breaker_mask, reclose_breaker, trip_breaker,
};
pub use generator::{DataFrameOutput, generate_synthetic_stream, write_synthetic_stream};
pub use presets::{all_scenarios, preset_from_name, random_mix};
pub use scenario::{FrameModifiers, Scenario, ScenarioContext, ScenarioInstance};
