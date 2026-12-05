//! Quelle ohne Portfreigabe im Internet erreichbar machen (#24).
//!
//! Erste Umsetzung: Cloudflare Quick Tunnel über die mitgelieferte
//! `cloudflared`-Binary. Kein Account nötig, aber die Adresse
//! (`*.trycloudflare.com`) ändert sich bei jedem Start. Eine Lösung mit fester
//! Adresse kann später als weitere Implementierung von [`Tunnel`] dazukommen.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use regex::Regex;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::mpsc;

use crate::Error;

/// Ein laufender Tunnel zur lokalen Quelle.
pub trait Tunnel: Send {
    /// Öffentliche HTTPS-Adresse.
    fn public_url(&self) -> &str;
    /// Ist der Tunnel-Prozess noch aktiv?
    fn is_running(&mut self) -> bool;
    /// Beendet den Tunnel.
    fn stop(&mut self);
}

pub struct QuickTunnel {
    child: Child,
    url: String,
}

fn exe_name() -> &'static str {
    if cfg!(windows) { "cloudflared.exe" } else { "cloudflared" }
}

/// Sucht `cloudflared`: `MUZIC_CLOUDFLARED`, neben der Programmdatei,
/// im `vendor/`-Ordner (Entwicklung), sonst im PATH.
pub fn find_cloudflared() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("MUZIC_CLOUDFLARED").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let mut dirs = vec![dir.to_path_buf(), dir.join("../Resources"), dir.join("../lib/muzic")];
        dirs.extend(dir.ancestors().skip(1).take(4).map(|a| a.join("vendor")));
        if let Some(p) = dirs.into_iter().map(|d| d.join(exe_name())).find(|p| p.is_file()) {
            return Some(p);
        }
    }
    std::env::var_os("PATH").and_then(|paths| std::env::split_paths(&paths).map(|d| d.join(exe_name())).find(|p| p.is_file()))
}

impl QuickTunnel {
    /// Startet einen Quick Tunnel zu `http://127.0.0.1:<port>` und wartet,
    /// bis Cloudflare die öffentliche Adresse vergeben hat.
    pub async fn start(port: u16) -> Result<QuickTunnel, Error> {
        let exe = find_cloudflared().ok_or_else(|| Error::Tunnel("cloudflared nicht gefunden".into()))?;
        let mut cmd = Command::new(exe);
        cmd.args(["tunnel", "--no-autoupdate", "--url", &format!("http://127.0.0.1:{port}")])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: kein Konsolenfenster
        let mut child = cmd.spawn().map_err(|e| Error::Tunnel(format!("cloudflared startet nicht: {e}")))?;
        crate::proc::tie_to_app(&child);

        // cloudflared schreibt die Adresse ins Log (stderr). Beide Ausgaben lesen,
        // damit kein Puffer volläuft, und nach der Adresse suchen.
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        let re = Regex::new(r"https://[a-z0-9-]+\.trycloudflare\.com").unwrap();
        if let Some(err) = child.stderr.take() {
            let tx = tx.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(err).lines();
                while let Ok(Some(l)) = lines.next_line().await {
                    let _ = tx.send(l);
                }
            });
        }
        if let Some(out) = child.stdout.take() {
            tokio::spawn(async move {
                let mut lines = BufReader::new(out).lines();
                while let Ok(Some(l)) = lines.next_line().await {
                    let _ = tx.send(l);
                }
            });
        }

        let found = tokio::time::timeout(Duration::from_secs(45), async {
            let mut tail: Vec<String> = Vec::new();
            while let Some(line) = rx.recv().await {
                if let Some(m) = re.find(&line) {
                    return Ok(m.as_str().to_string());
                }
                tail.push(line);
                if tail.len() > 5 {
                    tail.remove(0);
                }
            }
            Err(tail.join("\n"))
        })
        .await;

        // Restliche Ausgabe weiter verwerfen
        tokio::spawn(async move { while rx.recv().await.is_some() {} });

        match found {
            Ok(Ok(url)) => Ok(QuickTunnel { child, url }),
            Ok(Err(log)) => {
                let _ = child.start_kill();
                Err(Error::Tunnel(format!("cloudflared beendet ohne Adresse: {log}")))
            }
            Err(_) => {
                let _ = child.start_kill();
                Err(Error::Tunnel("Zeitüberschreitung beim Aufbau des Tunnels".into()))
            }
        }
    }
}

impl Tunnel for QuickTunnel {
    fn public_url(&self) -> &str {
        &self.url
    }

    fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn stop(&mut self) {
        let _ = self.child.start_kill();
    }
}

impl Drop for QuickTunnel {
    fn drop(&mut self) {
        self.stop();
    }
}
