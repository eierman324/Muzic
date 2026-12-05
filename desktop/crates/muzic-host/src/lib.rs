//! Eigene Musik direkt aus der Muzic-App hosten (#23) und ohne Portfreigabe
//! im Internet erreichbar machen (#24).
//!
//! ```no_run
//! # async fn demo() -> Result<(), muzic_host::Error> {
//! let host = muzic_host::Host::start(muzic_host::HostConfig::new("C:/Musik".into())).await?;
//! println!("Quelle läuft auf {}", host.local_url());
//! # Ok(()) }
//! ```

pub mod library;
mod proc;
pub mod repo;
mod server;
pub mod tunnel;

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use notify::{RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot};

pub use repo::{RepoKind, RepoOptions, RepoSource, Runtime};
pub use tunnel::{QuickTunnel, Tunnel};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Musikordner: {0}")]
    Folder(String),
    #[error("Server: {0}")]
    Server(String),
    #[error("Tunnel: {0}")]
    Tunnel(String),
}

/// Bevorzugter Port der eingebauten Quelle (fällt auf einen freien Port zurück).
pub const DEFAULT_PORT: u16 = 39581;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostConfig {
    pub folder: PathBuf,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    pub port: u16,
    /// Auch im Heimnetz erreichbar (sonst nur auf diesem Gerät und über den Tunnel).
    #[serde(default)]
    pub lan: bool,
    /// Datei für den Tag-Cache (beschleunigt den nächsten Start).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache: Option<PathBuf>,
}

impl HostConfig {
    pub fn new(folder: PathBuf) -> HostConfig {
        HostConfig { folder, name: "Meine Musik".into(), password: None, port: DEFAULT_PORT, lan: false, cache: None }
    }
}

/// Die laufende Quelle. Beim `Drop` wird der Server beendet.
pub struct Host {
    port: u16,
    shared: Arc<server::Shared>,
    shutdown: Option<oneshot::Sender<()>>,
    _watcher: Option<notify::RecommendedWatcher>,
}

fn random_secret() -> [u8; 32] {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).expect("Zufallszahlen");
    b
}

fn load_cache(cfg: &HostConfig) -> Vec<library::Track> {
    cfg.cache
        .as_ref()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice::<Vec<library::Track>>(&b).ok())
        .unwrap_or_default()
}

fn save_cache(cfg: &HostConfig, idx: &library::Index) {
    if let Some(p) = &cfg.cache
        && let Ok(json) = serde_json::to_vec(&idx.tracks)
    {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, json);
    }
}

impl Host {
    /// Liest den Ordner ein und startet den Server. Braucht eine Tokio-Laufzeit.
    pub async fn start(cfg: HostConfig) -> Result<Host, Error> {
        if !cfg.folder.is_dir() {
            return Err(Error::Folder(format!("„{}“ ist kein Ordner", cfg.folder.display())));
        }
        let c = cfg.clone();
        let index = tokio::task::spawn_blocking(move || {
            let idx = library::scan(&c.folder, &load_cache(&c));
            save_cache(&c, &idx);
            idx
        })
        .await
        .map_err(|e| Error::Folder(e.to_string()))?;

        let shared = Arc::new(server::Shared {
            index: RwLock::new(Arc::new(index)),
            name: cfg.name.clone(),
            password: cfg.password.clone().filter(|p| !p.is_empty()),
            secret: random_secret(),
        });

        let ip = if cfg.lan { Ipv4Addr::UNSPECIFIED } else { Ipv4Addr::LOCALHOST };
        let listener = match tokio::net::TcpListener::bind(SocketAddr::from((ip, cfg.port))).await {
            Ok(l) => l,
            Err(_) => tokio::net::TcpListener::bind(SocketAddr::from((ip, 0))).await.map_err(|e| Error::Server(e.to_string()))?,
        };
        let port = listener.local_addr().map_err(|e| Error::Server(e.to_string()))?.port();

        let (tx, rx) = oneshot::channel::<()>();
        let app = server::router(shared.clone());
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).with_graceful_shutdown(async { let _ = rx.await; }).await;
        });

        let watcher = watch(cfg, shared.clone());
        Ok(Host { port, shared, shutdown: Some(tx), _watcher: watcher })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Adresse für diese App selbst.
    pub fn local_url(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }

    pub fn track_count(&self) -> usize {
        self.shared.index.read().unwrap().tracks.len()
    }

    pub fn stop(mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
    }
}

/// Beobachtet den Musikordner und liest ihn nach Änderungen (gebündelt) neu ein.
fn watch(cfg: HostConfig, shared: Arc<server::Shared>) -> Option<notify::RecommendedWatcher> {
    let (tx, mut rx) = mpsc::unbounded_channel::<()>();
    let mut w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if res.is_ok_and(|e| !e.kind.is_access()) {
            let _ = tx.send(());
        }
    })
    .ok()?;
    w.watch(&cfg.folder, RecursiveMode::Recursive).ok()?;
    tokio::spawn(async move {
        while rx.recv().await.is_some() {
            // Weitere Änderungen der nächsten 2 s zusammenfassen
            tokio::time::sleep(Duration::from_secs(2)).await;
            while rx.try_recv().is_ok() {}
            let old = shared.index.read().unwrap().tracks.clone();
            let c = cfg.clone();
            if let Ok(idx) = tokio::task::spawn_blocking(move || {
                let idx = library::scan(&c.folder, &old);
                save_cache(&c, &idx);
                idx
            })
            .await
            {
                *shared.index.write().unwrap() = Arc::new(idx);
            }
        }
    });
    Some(w)
}
