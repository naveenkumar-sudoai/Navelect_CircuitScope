use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Error)]
pub enum PowerError {
    #[error("invalid operating profile: {0}")]
    InvalidProfile(String),
    #[error("invalid loss model: {0}")]
    InvalidLossModel(String),
    #[error("waveform import failed: {0}")]
    Waveform(String),
}
