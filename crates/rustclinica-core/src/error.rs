//! Shared error type.

use thiserror::Error;

/// Errors raised by RustClinica operations. Every variant carries a human-readable
/// message so that GlassBox can show it unchanged to the user.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum Error {
    #[error("data ingestion error: {0}")]
    Ingestion(String),
    #[error("unknown column '{0}'")]
    UnknownColumn(String),
    #[error("invalid configuration: {0}")]
    Config(String),
    #[error("insufficient data: {0}")]
    InsufficientData(String),
    #[error("numerical error: {0}")]
    Numerical(String),
}

/// Convenience alias.
pub type Result<T> = std::result::Result<T, Error>;
