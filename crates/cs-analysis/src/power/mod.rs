//! Power-electronics project intelligence and first-order loss models.

pub mod error;
pub mod loss;
pub mod operating;
pub mod waveform;

pub use error::PowerError;
pub use loss::{
    LossEntry, LossEstimate, LossModel, LossModelKind, LossPart, LossSource, estimate_loss,
};
pub use operating::{OperatingProfile, profile_presets};
pub use waveform::{LtspiceWaveform, SignalMetrics, WaveformSignal, import_ltspice_csv};
