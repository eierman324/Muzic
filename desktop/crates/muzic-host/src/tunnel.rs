//! Make a source reachable from the internet without port forwarding (#24).
//!
//! First implementation: Cloudflare Quick Tunnel via the bundled
//! `cloudflared` binary. No account needed, but the address
//! (`*.trycloudflare.com`) changes on every start. A solution with a fixed
//! address can be added later as another implementation of [`Tunnel`].

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use regex::Regex;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::mpsc;

use crate::Error;

/// A running tunnel to the local source.
pub trait Tunnel: Send {
    /// Public HTTPS address.
    fn public_url(&self) -> &str;
    /// Is the tunnel process still running?
    fn is_running(&mut self) -> bool;
    /// Stops the tunnel.
    fn stop(&mut self);
}

pub struct QuickTunnel {
    child: Child,
    url: String,
}

fn exe_name() -> &'static str {
    if cfg!(windows) { "cloudflared.exe" } else { "cloudflared" }
}

/// Looks for `cloudflared`: `MUZIC_CLOUDFLARED`, next to the executable,
/// in the `vendor/` folder (development), otherwise in PATH.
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
    /// Starts a Quick Tunnel to `http://127.0.0.1:<port>` and waits
    /// until Cloudflare has assigned the public address and the tunnel is connected.
    pub async fn start(port: u16) -> Result<QuickTunnel, Error> {
        let exe = find_cloudflared().ok_or_else(|| Error::Tunnel("cloudflared not found".into()))?;
        let mut cmd = Command::new(exe);
        cmd.args(["tunnel", "--no-autoupdate", "--url", &format!("http://127.0.0.1:{port}")])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console window
        let mut child = cmd.spawn().map_err(|e| Error::Tunnel(format!("cloudflared does not start: {e}")))?;
        crate::proc::tie_to_app(&child);

        // cloudflared writes the address to its log (stderr). Read both outputs
        // so no buffer fills up, and look for the address.
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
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

        // 90 s: with only UDP blocked, cloudflared needs about a minute to fall back to TCP
        let found = wait_connected(&mut rx, Duration::from_secs(90)).await;

        // Keep discarding the remaining output
        tokio::spawn(async move { while rx.recv().await.is_some() {} });

        match found {
            Ok(url) => Ok(QuickTunnel { child, url }),
            Err(why) => {
                let _ = child.start_kill();
                Err(Error::Tunnel(why))
            }
        }
    }
}

/// Reads the log until it has shown both the public address and a connection to Cloudflare.
/// The address alone is not enough: it is assigned even when the connection is blocked.
// shortcut: only checked at start, watch cloudflared's /ready if tunnels drop while running
async fn wait_connected(rx: &mut mpsc::UnboundedReceiver<String>, limit: Duration) -> Result<String, String> {
    let re = Regex::new(r"https://[a-z0-9-]+\.trycloudflare\.com").unwrap();
    let mut url = None;
    let mut connected = false;
    let mut tail: Vec<String> = Vec::new();
    let read = tokio::time::timeout(limit, async {
        while let Some(line) = rx.recv().await {
            url = url.take().or_else(|| re.find(&line).map(|m| m.as_str().to_string()));
            connected |= line.contains("Registered tunnel connection");
            if connected && url.is_some() {
                return true;
            }
            tail.push(line);
            if tail.len() > 5 {
                tail.remove(0);
            }
        }
        false
    })
    .await;

    match (read, url) {
        (Ok(true), Some(url)) => Ok(url),
        (Ok(_), _) => Err(format!("cloudflared exited early: {}", tail.join("\n"))),
        (Err(_), Some(_)) => Err("no connection to Cloudflare. A VPN or firewall may be blocking port 7844".into()),
        (Err(_), None) => Err("timed out while setting up the tunnel".into()),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn address_without_connection_is_an_error() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let limit = Duration::from_millis(50);
        tx.send("INF |  https://a-b.trycloudflare.com  |".to_string()).unwrap();
        assert!(wait_connected(&mut rx, limit).await.unwrap_err().contains("7844"));

        tx.send("INF |  https://a-b.trycloudflare.com  |".to_string()).unwrap();
        tx.send("INF Registered tunnel connection connIndex=0".to_string()).unwrap();
        assert_eq!(wait_connected(&mut rx, limit).await.unwrap(), "https://a-b.trycloudflare.com");
    }
}
