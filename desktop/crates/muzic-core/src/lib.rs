//! Muzic-Kern ohne Oberfläche: Source-API-Client, Abgleich, Rangfolge und
//! lokaler Speicher. Bewusst ohne Desktop-Abhängigkeiten, damit ihn später
//! auch die Mobile-Apps (über UniFFI) nutzen können.

pub mod api;
pub mod matching;
pub mod model;
pub mod sources;
pub mod store;

pub use model::*;
pub use sources::{Fanout, Muzic, merge_tracks, normalize_url};
pub use store::Store;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Fehler einer bestimmten Quelle (HTTP-Status 0 = nicht erreichbar).
    #[error("{name}: {message}")]
    Source { src: String, name: String, status: u16, message: String },
    #[error("{0}")]
    NeedsPassword(String),
    #[error("{0}")]
    Invalid(String),
    #[error("Speicher: {0}")]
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
