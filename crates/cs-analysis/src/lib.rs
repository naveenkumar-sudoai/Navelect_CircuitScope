//! Engineering analysis engines.
//!
//! These modules are deliberately independent of the UI. A solver receives a
//! normalised physical input (a board plus explicit operating conditions) and
//! returns a result with its assumptions and numerical diagnostics attached.
//! Nothing here invents missing physical inputs.

pub mod components;
pub mod coupling;
pub mod current;
pub mod operating_point;
pub mod power;
pub mod power_stage;
pub mod revision;
pub mod signal;
pub mod switching;
pub mod thermal;

pub use components::{
    ComponentClass, ComponentConnection, ComponentInventory, ComponentRecord, Confidence,
    DataSource, InventoryStats, ProvenancedText, TopologyHypothesis, build_component_inventory,
};
pub use coupling::{
    CoupledMicrostripParameters, CoupledPairAnalysis, CouplingError, analyze_coupled_microstrip,
    coupled_microstrip_parameters,
};
pub use current::{
    CurrentAssessment, CurrentError, CurrentPadOption, CurrentRequest, CurrentResult,
    CurrentSettings, CurrentTerminal, CurrentTerminalResult, assess_current, current_net_pads,
    solve_current,
};
pub use operating_point::{
    ComponentCurrentSuggestion, CurrentApplyReport, CurrentQuantity, OperatingMode,
    OperatingPointEstimate, RailCurrentSuggestion, apply_operating_point_currents,
    component_class_map, estimate_operating_point,
};
pub use power::{
    LossEntry, LossEstimate, LossModel, LossModelKind, LossPart, LossSource, LtspiceWaveform,
    OperatingProfile, PowerError, SignalMetrics, WaveformSignal, estimate_loss, import_ltspice_csv,
    profile_presets,
};
pub use power_stage::{
    HalfBridge, PowerStageAnalysis, PowerTopology, StageInductor, TopologySource,
    recognize_power_stage,
};
pub use revision::{
    BoardRevision, RevisionComponent, RevisionComponentChange, RevisionDiff, RevisionFieldChange,
    RevisionNet, RevisionNetChange, RevisionStackupLayer, compare_revisions, summarize_board,
};
pub use signal::{
    LineKind, MicrostripParameters, SignalError, SignalLine, SignalLossResult, SignalLossSettings,
    StepResponse, StriplineParameters, Termination, extract_microstrip, extract_signal_line,
    extract_stripline, microstrip_parameters, net_layer_lengths, signal_loss,
    simulate_step_response, stripline_parameters,
};
pub use switching::{
    RlcError, RlcResponseKind, RlcStepResponse, RlcStepSettings, series_rlc_step_response,
};
pub use thermal::{
    ThermalAssessment, ThermalError, ThermalResult, ThermalSettings, assess_thermal, solve_thermal,
};
