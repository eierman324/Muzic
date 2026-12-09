//! MuzicStream core without UI: Source API client, matching, ranking and
//! local storage. Deliberately free of desktop dependencies so the
//! mobile apps (via UniFFI) can use it later.

pub mod api;
pub mod backend;
pub mod sync;
pub mod library;
pub mod listfile;
pub mod fx;
pub mod matching;
pub mod songid;
pub mod model;
pub mod sources;
pub mod spotify;
pub mod store;

pub use model::*;
pub use sources::{Fanout, Muzic, merge_tracks, normalize_url};
pub use store::Store;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Error from a specific source (HTTP status 0 = unreachable).
    #[error("{name}: {message}")]
    Source { src: String, name: String, status: u16, message: String },
    #[error("{0}")]
    NeedsPassword(String),
    #[error("{0}")]
    Invalid(String),
    #[error("Storage: {0}")]
    Store(String),
}

impl Error {
    pub(crate) fn source(src: &SourceConfig, status: u16, message: &str) -> Error {
        Error::Source { src: src.id.clone(), name: src.name.clone(), status, message: message.to_string() }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Store(e.to_string())
    }
}
