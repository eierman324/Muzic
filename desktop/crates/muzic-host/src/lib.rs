//! Die Quellen aus dem Repo (`sources/`) direkt aus der Muzic-App hosten (#23)
//! und ohne Portfreigabe im Internet erreichbar machen (#24).
//!
//! ```no_run
//! # async fn demo() -> Result<(), muzic_host::Error> {
//! let rt = muzic_host::Runtime::locate()?;
//! let def = muzic_host::repo::source("audius").unwrap();
//! let src = muzic_host::RepoSource::start(def, Default::default(), &rt).await?;
//! println!("Quelle läuft auf {}", src.local_url());
//! # Ok(()) }
//! ```

mod proc;
pub mod repo;
pub mod sources;
pub mod tunnel;

pub use repo::{RepoOptions, RepoSource, Runtime};
pub use sources::{SOURCES, SourceDef};
pub use tunnel::{QuickTunnel, Tunnel};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Ordner: {0}")]
    Folder(String),
    #[error("Server: {0}")]
    Server(String),
    #[error("Tunnel: {0}")]
    Tunnel(String),
}

fn random_secret() -> [u8; 32] {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).expect("Zufallszahlen");
    b
}
