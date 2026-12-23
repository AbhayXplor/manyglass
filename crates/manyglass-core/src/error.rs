//! Error type shared by the engine, store, and model backends.

/// All errors that can come out of the Manyglass core.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A model backend failed (network, transport, or response shape).
    #[error("model error: {0}")]
    Model(String),

    /// A model provider returned a non-success HTTP status.
    #[error("model provider returned HTTP {status}: {body}")]
    ModelHttp { status: u16, body: String },

    /// Storage failed.
    #[error("storage error: {0}")]
    Storage(#[from] rusqlite::Error),

    /// File system failed.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    /// JSON encode or decode failed.
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    /// A run id does not exist in the store.
    #[error("run not found: {0}")]
    NotFound(String),

    /// The caller passed bad input.
    #[error("invalid input: {0}")]
    Invalid(String),
}

/// Convenience result type used across the core.
pub type Result<T> = std::result::Result<T, Error>;
