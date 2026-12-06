//! Host the ready-made sources from the repo (`sources/`) with one click.
//!
//! Each source is a Rust crate (one file, see `sources/README.md`) compiled into
//! the app and served in-process on a local port. The list is generated from
//! `sources/` (see `sources.rs`), so a new source shows up here by itself. YouTube Music additionally
//! needs yt-dlp and the bgutil PO token server (run under the bundled Deno).

use std::collections::{HashMap, VecDeque};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::JoinHandle;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::{Child, Command};

use crate::Error;

pub use crate::sources::{SOURCES, SourceDef};

/// The source with this ID (folder name in `sources/`).
pub fn source(id: &str) -> Option<&'static SourceDef> {
    SOURCES.iter().find(|s| s.id == id)
}

/// Needs yt-dlp and the bgutil server.
// shortcut: helper programs are tied to the ID; make it a manifest field once a second source needs some.
fn needs_ytdlp(def: &SourceDef) -> bool {
    def.id == "youtube-music"
}

/// Preferred port, so the address in the app stays the same across restarts.
fn default_port(def: &SourceDef) -> u16 {
    39591 + SOURCES.iter().position(|s| s.id == def.id).unwrap_or(0) as u16
}

/// Settings at startup.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RepoOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// Fixed key for signed audio links (otherwise new on every start).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signing_secret: Option<String>,
    /// Folder for sources with `folder` (variable `FOLDER`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<PathBuf>,
}

/// Random key (hex) for [`RepoOptions::signing_secret`].
pub fn new_secret() -> String {
    crate::random_secret()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Where the helper programs live. Only YouTube Music needs them.
#[derive(Debug, Clone)]
pub struct Runtime {
    pub deno: Option<PathBuf>,
    pub yt_dlp: Option<PathBuf>,
    pub bgutil: Option<PathBuf>,
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// Looks for `rel` next to the executable, in the app bundle, in the Linux package and
/// (development) in the parent folders and their `vendor/`.
fn find(rel: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let mut dirs = vec![
        dir.to_path_buf(),
        dir.join("../Resources"),
        dir.join("../lib/muzic"),
    ];
    for a in dir.ancestors().skip(1).take(5) {
        dirs.push(a.to_path_buf());
        dirs.push(a.join("vendor"));
    }
    dirs.into_iter().map(|d| d.join(rel)).find(|p| p.exists())
}

impl Runtime {
    pub fn locate() -> Result<Runtime, Error> {
        let deno = std::env::var_os("MUZIC_DENO")
            .map(PathBuf::from)
            .filter(|p| p.is_file())
            .or_else(|| find(&exe("deno")));
        Ok(Runtime {
            deno,
            yt_dlp: find(&exe("yt-dlp")),
            bgutil: find("bgutil/src/main.ts")
                .and_then(|p| p.ancestors().nth(2).map(Path::to_path_buf)),
        })
    }

    /// Can this source be started? Otherwise: what is missing.
    pub fn check(&self, def: &SourceDef) -> Result<(), String> {
        if needs_ytdlp(def) {
            if self.deno.is_none() {
                return Err("Deno missing (run scripts/fetch-vendor)".into());
            }
            if self.yt_dlp.is_none() {
                return Err("yt-dlp missing".into());
            }
            if self.bgutil.is_none() {
                return Err("bgutil server missing".into());
            }
        }
        Ok(())
    }
}

/// Last output lines of a process (for error messages).
type Log = Arc<Mutex<VecDeque<String>>>;

fn capture(r: impl AsyncRead + Unpin + Send + 'static, log: Log) {
    tokio::spawn(async move {
        let mut lines = BufReader::new(r).lines();
        while let Ok(Some(l)) = lines.next_line().await {
            let mut q = log.lock().unwrap();
            q.push_back(l);
            if q.len() > 20 {
                q.pop_front();
            }
        }
    });
}

fn spawn(mut cmd: Command, log: &Log) -> Result<Child, Error> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .env("DENO_NO_UPDATE_CHECK", "1")
        .env("NO_COLOR", "1");
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = cmd
        .spawn()
        .map_err(|e| Error::Server(format!("start failed: {e}")))?;
    crate::proc::tie_to_app(&child);
    if let Some(o) = child.stdout.take() {
        capture(o, log.clone());
    }
    if let Some(e) = child.stderr.take() {
        capture(e, log.clone());
    }
    Ok(child)
}

/// Listener on `want`, otherwise on a port the system picks.
async fn listen(want: u16) -> Result<tokio::net::TcpListener, Error> {
    match tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, want)).await {
        Ok(l) => Ok(l),
        Err(_) => tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|e| Error::Server(e.to_string())),
    }
}

/// Free port: `want` if possible, otherwise one from the system.
fn free_port(want: u16) -> u16 {
    let bind = |p| std::net::TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, p)));
    if bind(want).is_ok() {
        return want;
    }
    bind(0)
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .unwrap_or(want)
}

/// Waits until `port` accepts connections or a process exits.
async fn wait_ready(
    port: u16,
    children: &mut [Child],
    log: &Log,
    timeout: Duration,
) -> Result<(), Error> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .is_ok()
        {
            return Ok(());
        }
        for c in children.iter_mut() {
            if let Ok(Some(status)) = c.try_wait() {
                let tail = log
                    .lock()
                    .unwrap()
                    .iter()
                    .rev()
                    .take(4)
                    .rev()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n");
                return Err(Error::Server(format!("exited ({status}): {tail}")));
            }
        }
        if tokio::time::Instant::now() > deadline {
            return Err(Error::Server("timed out while starting".into()));
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

/// A running repo source. Dropping it stops the server and all helper processes.
pub struct RepoSource {
    def: &'static SourceDef,
    port: u16,
    server: JoinHandle<std::io::Result<()>>,
    children: Vec<Child>,
    log: Log,
}

impl RepoSource {
    /// Starts the source and waits until it accepts connections. Needs a Tokio runtime.
    pub async fn start(
        def: &'static SourceDef,
        opts: RepoOptions,
        rt: &Runtime,
    ) -> Result<RepoSource, Error> {
        rt.check(def).map_err(Error::Server)?;
        let log: Log = Default::default();
        let listener = listen(default_port(def)).await?;
        let port = listener
            .local_addr()
            .map_err(|e| Error::Server(e.to_string()))?
            .port();
        let mut children = Vec::new();
        let mut vars = HashMap::new();
        for (k, v) in [
            ("SOURCE_PASSWORD", &opts.password),
            ("SIGNING_SECRET", &opts.signing_secret),
        ] {
            if let Some(v) = v.as_deref().filter(|v| !v.is_empty()) {
                vars.insert(k.to_string(), v.to_string());
            }
        }
        if def.folder {
            match opts.folder.as_deref() {
                Some(f) if f.is_dir() => {
                    vars.insert("FOLDER".into(), f.to_string_lossy().into_owned())
                }
                Some(f) => return Err(Error::Folder(format!("“{}” is not a folder", f.display()))),
                None => return Err(Error::Folder("Please choose a folder first".into())),
            };
        }

        if needs_ytdlp(def) {
            let (deno, yt_dlp, bgutil) = (
                rt.deno.as_ref().unwrap(),
                rt.yt_dlp.as_ref().unwrap(),
                rt.bgutil.as_ref().unwrap(),
            );
            // PO token server for yt-dlp
            let pot_port = free_port(port + 100);
            let mut c = Command::new(deno);
            c.current_dir(bgutil)
                .args([
                    "run",
                    "--allow-env",
                    "--allow-net",
                    "--allow-ffi=.",
                    "--allow-read=.",
                    "src/main.ts",
                    "--host",
                    "127.0.0.1",
                    "--port",
                ])
                .arg(pot_port.to_string());
            children.push(spawn(c, &log)?);
            wait_ready(pot_port, &mut children, &log, Duration::from_secs(60)).await?;

            // yt-dlp needs Deno in PATH for YouTube's JS challenges.
            let mut path = vec![deno.parent().unwrap().to_path_buf()];
            path.extend(
                std::env::var_os("PATH")
                    .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
                    .unwrap_or_default(),
            );
            vars.insert(
                "PATH".into(),
                std::env::join_paths(path)
                    .map_err(|e| Error::Server(e.to_string()))?
                    .to_string_lossy()
                    .into_owned(),
            );
            vars.insert("YTDLP".into(), yt_dlp.to_string_lossy().into_owned());
            vars.insert("BGUTIL_URL".into(), format!("http://127.0.0.1:{pot_port}"));

            // yt-dlp unpacks itself on first run; warm it up so the first song starts faster.
            let mut warm = Command::new(yt_dlp);
            warm.arg("--version")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(windows)]
            warm.creation_flags(0x0800_0000);
            if let Ok(mut w) = warm.spawn() {
                tokio::spawn(async move {
                    let _ = w.wait().await;
                });
            }
        }

        let server = (def.serve)(listener, vars);
        Ok(RepoSource {
            def,
            port,
            server,
            children,
            log,
        })
    }

    pub fn def(&self) -> &'static SourceDef {
        self.def
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn local_url(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }

    /// Are the server and all helper processes still running?
    pub fn is_running(&mut self) -> bool {
        !self.server.is_finished()
            && self
                .children
                .iter_mut()
                .all(|c| matches!(c.try_wait(), Ok(None)))
    }

    /// Last output lines (diagnostics).
    pub fn log_tail(&self) -> Vec<String> {
        self.log.lock().unwrap().iter().cloned().collect()
    }

    pub fn stop(&mut self) {
        self.server.abort();
        for c in &mut self.children {
            let _ = c.start_kill();
        }
    }
}

impl Drop for RepoSource {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn folder_source_gets_its_folder() {
        let rt = Runtime {
            deno: None,
            yt_dlp: None,
            bgutil: None,
        };
        let lib = source("library").expect("sources/library");
        assert!(lib.folder);
        let err = RepoSource::start(lib, RepoOptions::default(), &rt)
            .await
            .err()
            .unwrap();
        assert!(err.to_string().contains("Folder"), "{err}");

        let dir = std::env::temp_dir().join(format!("muzic-host-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Band - Song.mp3"), b"x").unwrap();
        let opts = RepoOptions {
            folder: Some(dir.clone()),
            password: Some("pw".into()),
            ..Default::default()
        };
        let src = RepoSource::start(lib, opts, &rt).await.unwrap();
        let http = reqwest::Client::new();
        let m: serde_json::Value = http
            .get(format!("{}muzic.json", src.local_url()))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(m["auth"], "password");
        let r = http
            .get(format!("{}search?q=song", src.local_url()))
            .bearer_auth("pw")
            .send()
            .await
            .unwrap();
        let r: serde_json::Value = r.json().await.unwrap();
        assert_eq!(r["tracks"][0]["artists"][0]["name"], "Band");
        drop(src);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
