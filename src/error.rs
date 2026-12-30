use thiserror::Error;

/// Domain and shell errors returned by `dssi`.
#[derive(Debug, Error)]
pub enum DssiError {
    #[error("configuration error: {0}")]
    Config(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("command failed: {0}")]
    Command(String),

    #[error("protocol error: {0}")]
    Protocol(String),

    #[error("clipboard payload {size} bytes exceeds maximum {max} bytes")]
    PayloadTooLarge { size: usize, max: usize },
}
