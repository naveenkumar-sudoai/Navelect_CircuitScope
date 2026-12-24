//! Engineering analysis engines.
//!
//! These modules are deliberately independent of the UI. A solver receives a
//! normalised physical input (a board plus explicit operating conditions) and
//! returns a result with its assumptions and numerical diagnostics attached.
//! Nothing here invents missing physical inputs.

pub mod signal;
pub mod thermal;

pub use signal::{
    LineKind, MicrostripParameters, SignalError, SignalLine, StepResponse, Termination,
    extract_microstrip, microstrip_parameters, net_layer_lengths, simulate_step_response,
};
pub use thermal::{
    ThermalAssessment, ThermalError, ThermalResult, ThermalSettings, assess_thermal, solve_thermal,
};
