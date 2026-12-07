//! Host the repo's sources (`sources/`) right from the Muzic app (#23)
//! and make them reachable from the internet without port forwarding (#24).
//!
//! ```no_run
//! # async fn demo() -> Result<(), muzic_host::Error> {
//! let rt = muzic_host::Runtime::locate()?;
//! muzic_host::sources::load(std::path::Path::new("/tmp/muzic-sources")).await?;
//! let def = muzic_host::repo::source("audius").unwrap();
//! let src = muzic_host::RepoSource::start(def, Default::default(), &rt).await?;
//! println!("Source running at {}", src.local_url());
//! # Ok(()) }
//! ```

mod proc;
pub mod repo;
pub mod sources;
pub mod tunnel;

pub use repo::{RepoOptions, RepoSource, Runtime};
pub use sources::{SourceDef, sources};
pub use tunnel::{QuickTunnel, Tunnel};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Folder: {0}")]
    Folder(String),
    #[error("Server: {0}")]
    Server(String),
    #[error("Tunnel: {0}")]
    Tunnel(String),
}

fn random_secret() -> [u8; 32] {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).expect("random numbers");
    b
}
