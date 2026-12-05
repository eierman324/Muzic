//! Die fertigen Quellen aus dem Repo (`sources/`) per One-Click hosten.
//!
//! Der JS-Code der Quellen läuft unverändert unter der mitgelieferten
//! Deno-Laufzeit: die Cloudflare-Worker aus `sources/open` (Wikimedia Commons,
//! Musopen, Audius) über `runtime/worker-host.js`, YouTube Music aus
//! `sources/youtube-music` mit yt-dlp und dem bgutil-PO-Token-Server.
//! Änderungen an den Quellen im Repo gelten so automatisch auch in der App.

use std::collections::VecDeque;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::{Child, Command};

use crate::Error;

/// Eine Quelle aus dem Repo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RepoKind {
    Commons,
    Musopen,
    Audius,
    YoutubeMusic,
}

impl RepoKind {
    pub const ALL: [RepoKind; 4] = [RepoKind::Commons, RepoKind::Musopen, RepoKind::Audius, RepoKind::YoutubeMusic];

    pub fn id(self) -> &'static str {
        match self {
            RepoKind::Commons => "commons",
            RepoKind::Musopen => "musopen",
            RepoKind::Audius => "audius",
            RepoKind::YoutubeMusic => "youtube-music",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            RepoKind::Commons => "Wikimedia Commons",
            RepoKind::Musopen => "Musopen",
            RepoKind::Audius => "Audius",
            RepoKind::YoutubeMusic => "YouTube Music",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            RepoKind::Commons => "Gemeinfreie und CC0-Musik von Wikimedia Commons: Klassik, Volkslieder, historische Aufnahmen.",
            RepoKind::Musopen => "Rund 1.000 gemeinfreie Studio-Aufnahmen klassischer Musik, viele als FLAC.",
            RepoKind::Audius => "Aktuelle Musik unabhängiger Künstler über die offene Audius-API (nicht gemeinfrei).",
            RepoKind::YoutubeMusic => "Vollständige Quelle mit Startseite, Alben, Künstlern und Radio über yt-dlp. Verstößt gegen die Nutzungsbedingungen von YouTube, Betrieb auf eigene Verantwortung.",
        }
    }

    /// Unterstützt ein Passwort (Bearer + signierte Audio-Links).
    pub fn supports_password(self) -> bool {
        self == RepoKind::YoutubeMusic
    }

    /// Bevorzugter Port, damit die Adresse in der App über Neustarts gleich bleibt.
    pub fn default_port(self) -> u16 {
        match self {
            RepoKind::Commons => 39591,
            RepoKind::Musopen => 39592,
            RepoKind::Audius => 39593,
            RepoKind::YoutubeMusic => 39594,
        }
    }

    pub fn from_id(id: &str) -> Option<RepoKind> {
        RepoKind::ALL.into_iter().find(|k| k.id() == id)
    }
}

/// Einstellungen beim Start.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RepoOptions {
    /// Nur YouTube Music.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// Fester Schlüssel für signierte Audio-Links (sonst neu bei jedem Start).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signing_secret: Option<String>,
}

/// Zufälliger Schlüssel (hex) für [`RepoOptions::signing_secret`].
pub fn new_secret() -> String {
    crate::random_secret().iter().map(|b| format!("{b:02x}")).collect()
}

/// Wo die Laufzeit-Dateien liegen.
#[derive(Debug, Clone)]
pub struct Runtime {
    pub deno: PathBuf,
    pub worker_host: PathBuf,
    /// Ordner `sources/` (aus dem Repo bzw. im Installer mitgeliefert).
    pub sources: PathBuf,
    pub yt_dlp: Option<PathBuf>,
    pub bgutil: Option<PathBuf>,
}

fn exe(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.to_string() }
}

/// Sucht `rel` neben der Programmdatei, im App-Bundle, im Linux-Paket und
/// (Entwicklung) in den übergeordneten Ordnern und deren `vendor/`.
fn find(rel: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let mut dirs = vec![dir.to_path_buf(), dir.join("../Resources"), dir.join("../lib/muzic")];
    for a in dir.ancestors().skip(1).take(5) {
        dirs.push(a.to_path_buf());
        dirs.push(a.join("vendor"));
    }
    dirs.into_iter().map(|d| d.join(rel)).find(|p| p.exists())
}

impl Runtime {
    pub fn locate() -> Result<Runtime, Error> {
        let missing = |what: &str| Error::Server(format!("{what} nicht gefunden (scripts/fetch-vendor ausführen)"));
        let deno = std::env::var_os("MUZIC_DENO").map(PathBuf::from).filter(|p| p.is_file()).or_else(|| find(&exe("deno"))).ok_or_else(|| missing("Deno"))?;
        let worker_host = find("runtime/worker-host.js").ok_or_else(|| missing("runtime/worker-host.js"))?;
        let sources = find("sources/open/src/index.js")
            .and_then(|p| p.ancestors().nth(3).map(Path::to_path_buf))
            .ok_or_else(|| missing("Ordner sources/"))?;
        Ok(Runtime { deno, worker_host, sources, yt_dlp: find(&exe("yt-dlp")), bgutil: find("bgutil/src/main.ts").and_then(|p| p.ancestors().nth(2).map(Path::to_path_buf)) })
    }

    /// Kann diese Quelle gestartet werden? Sonst: was fehlt.
    pub fn check(&self, kind: RepoKind) -> Result<(), String> {
        if kind == RepoKind::YoutubeMusic {
            if self.yt_dlp.is_none() {
                return Err("yt-dlp fehlt".into());
            }
            if self.bgutil.is_none() {
                return Err("bgutil-Server fehlt".into());
            }
        }
        Ok(())
    }
}

/// Letzte Ausgabezeilen eines Prozesses (für Fehlermeldungen).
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
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true).env("DENO_NO_UPDATE_CHECK", "1").env("NO_COLOR", "1");
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = cmd.spawn().map_err(|e| Error::Server(format!("Start fehlgeschlagen: {e}")))?;
    crate::proc::tie_to_app(&child);
    if let Some(o) = child.stdout.take() {
        capture(o, log.clone());
    }
    if let Some(e) = child.stderr.take() {
        capture(e, log.clone());
    }
    Ok(child)
}

/// Freier Port: bevorzugt `want`, sonst einer vom System.
fn free_port(want: u16) -> u16 {
    let bind = |p| std::net::TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, p)));
    if bind(want).is_ok() {
        return want;
    }
    bind(0).and_then(|l| l.local_addr()).map(|a| a.port()).unwrap_or(want)
}

/// Wartet, bis `port` Verbindungen annimmt, oder ein Prozess endet.
async fn wait_ready(port: u16, children: &mut [Child], log: &Log, timeout: Duration) -> Result<(), Error> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.is_ok() {
            return Ok(());
        }
        for c in children.iter_mut() {
            if let Ok(Some(status)) = c.try_wait() {
                let tail = log.lock().unwrap().iter().rev().take(4).rev().cloned().collect::<Vec<_>>().join("\n");
                return Err(Error::Server(format!("beendet ({status}): {tail}")));
            }
        }
        if tokio::time::Instant::now() > deadline {
            return Err(Error::Server("Zeitüberschreitung beim Start".into()));
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

/// Eine laufende Repo-Quelle. Beim `Drop` werden alle Prozesse beendet.
pub struct RepoSource {
    kind: RepoKind,
    port: u16,
    children: Vec<Child>,
    log: Log,
}

impl RepoSource {
    /// Startet die Quelle und wartet, bis sie erreichbar ist. Braucht eine Tokio-Laufzeit.
    pub async fn start(kind: RepoKind, opts: RepoOptions, rt: &Runtime) -> Result<RepoSource, Error> {
        rt.check(kind).map_err(Error::Server)?;
        let log: Log = Default::default();
        let port = free_port(kind.default_port());
        let mut children = Vec::new();

        if kind == RepoKind::YoutubeMusic {
            let (yt_dlp, bgutil) = (rt.yt_dlp.as_ref().unwrap(), rt.bgutil.as_ref().unwrap());
            // 1. PO-Token-Server für yt-dlp
            let pot_port = free_port(port + 100);
            let mut c = Command::new(&rt.deno);
            c.current_dir(bgutil).args(["run", "--allow-env", "--allow-net", "--allow-ffi=.", "--allow-read=.", "src/main.ts", "--host", "127.0.0.1", "--port"]).arg(pot_port.to_string());
            children.push(spawn(c, &log)?);
            wait_ready(pot_port, &mut children, &log, Duration::from_secs(60)).await?;

            // 2. Die Quelle selbst. yt-dlp und Deno (für die JS-Challenges) müssen im PATH liegen.
            let mut path = vec![yt_dlp.parent().unwrap().to_path_buf(), rt.deno.parent().unwrap().to_path_buf()];
            path.extend(std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default());
            let mut c = Command::new(&rt.deno);
            c.current_dir(rt.sources.join("youtube-music"))
                .args(["run", "-A", "server/index.js"])
                .env("PATH", std::env::join_paths(path).map_err(|e| Error::Server(e.to_string()))?)
                .env("PORT", port.to_string())
                .env("BGUTIL_URL", format!("http://127.0.0.1:{pot_port}"))
                .env("YTDLP_AUTO_UPDATE", "0");
            if let Some(pw) = opts.password.as_deref().filter(|p| !p.is_empty()) {
                c.env("SOURCE_PASSWORD", pw);
            }
            if let Some(s) = opts.signing_secret.as_deref().filter(|s| !s.is_empty()) {
                c.env("SIGNING_SECRET", s);
            }
            children.push(spawn(c, &log)?);

            // yt-dlp entpackt sich beim ersten Aufruf; vorwärmen, damit der erste Song schneller startet.
            let mut warm = Command::new(yt_dlp);
            warm.arg("--version").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            #[cfg(windows)]
            warm.creation_flags(0x0800_0000);
            if let Ok(mut w) = warm.spawn() {
                tokio::spawn(async move {
                    let _ = w.wait().await;
                });
            }
        } else {
            let mut c = Command::new(&rt.deno);
            c.args(["run", "--allow-net", "--allow-env", "--allow-read"])
                .arg(&rt.worker_host)
                .arg(rt.sources.join("open/src/index.js"))
                .env("PORT", port.to_string())
                .env("WORKER_ENV", serde_json::json!({ "CATALOG": kind.id() }).to_string());
            children.push(spawn(c, &log)?);
        }

        wait_ready(port, &mut children, &log, Duration::from_secs(60)).await?;
        Ok(RepoSource { kind, port, children, log })
    }

    pub fn kind(&self) -> RepoKind {
        self.kind
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn local_url(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }

    /// Laufen noch alle Prozesse?
    pub fn is_running(&mut self) -> bool {
        self.children.iter_mut().all(|c| matches!(c.try_wait(), Ok(None)))
    }

    /// Letzte Ausgabezeilen (Diagnose).
    pub fn log_tail(&self) -> Vec<String> {
        self.log.lock().unwrap().iter().cloned().collect()
    }

    pub fn stop(&mut self) {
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
