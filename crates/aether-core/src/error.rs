use thiserror::Error;

/// Unified error type across Aether Player crates.
#[derive(Debug, Error)]
pub enum AetherError {
    #[error("media engine error: {0}")]
    Engine(String),

    #[error("unsupported or missing codec: {0}")]
    Codec(String),

    #[error("network stream error: {0}")]
    Network(String),

    #[error("configuration error: {0}")]
    Config(String),

    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("channel closed: {0}")]
    ChannelClosed(&'static str),
}

pub type Result<T> = std::result::Result<T, AetherError>;
