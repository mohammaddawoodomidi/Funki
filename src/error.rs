//! One error type for the whole app, with enough context to show a useful message to the user.

use std::fmt;

#[derive(Debug, thiserror::Error)]
pub enum FunkiError {
    #[error("{context}: {source}")]
    Io {
        context: String,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid data in {context}: {source}")]
    Json {
        context: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("{0}")]
    Message(String),
}

pub type Result<T> = std::result::Result<T, FunkiError>;

impl FunkiError {
    pub fn msg(m: impl fmt::Display) -> Self {
        FunkiError::Message(m.to_string())
    }
}

/// Attach a human-readable context (usually a path) to an I/O error.
pub trait IoContext<T> {
    fn ctx(self, what: impl FnOnce() -> String) -> Result<T>;
}

impl<T> IoContext<T> for std::io::Result<T> {
    fn ctx(self, what: impl FnOnce() -> String) -> Result<T> {
        self.map_err(|source| FunkiError::Io { context: what(), source })
    }
}

impl From<rusqlite::Error> for FunkiError {
    fn from(e: rusqlite::Error) -> Self {
        FunkiError::Message(format!("database error: {e}"))
    }
}

impl From<zip::result::ZipError> for FunkiError {
    fn from(e: zip::result::ZipError) -> Self {
        FunkiError::Message(format!("zip error: {e}"))
    }
}

impl From<csv::Error> for FunkiError {
    fn from(e: csv::Error) -> Self {
        FunkiError::Message(format!("csv error: {e}"))
    }
}
