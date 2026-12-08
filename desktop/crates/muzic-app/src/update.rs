//! Updates: is there a newer `desktop-v*` release on GitHub than this build? If so, its
//! installer for this system is downloaded, checked against GitHub's SHA-256 and installed.

use muzic_core::Store;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;

const KEY: &str = "update_check";
const RELEASES: &str = "https://api.github.com/repos/eierman324/MuzicStream/releases?per_page=50";

/// Whether to check at start (default on). The Windows installer leaves its choice
/// in `update-check` next to the executable; it is taken over once, then removed.
pub fn enabled(store: &Store) -> bool {
    if let Some(file) = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("update-check")))
        && let Ok(v) = std::fs::read_to_string(&file)
    {
        let _ = store.set(KEY, &(v.trim() != "0"));
        let _ = std::fs::remove_file(&file);
    }
    store.get(KEY).unwrap_or(true)
}

pub fn set_enabled(store: &Store, on: bool) {
    let _ = store.set(KEY, &on);
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct Asset {
    name: String,
    browser_download_url: String,
    /// "sha256:…", set by GitHub for uploads since mid-2025
    digest: Option<String>,
}

/// A newer release: version, release page and this system's installer (`None`: install by hand).
#[derive(Debug, Clone)]
pub struct Update {
    pub version: String,
    pub page: String,
    asset: Option<Asset>,
}

impl Update {
    pub fn installable(&self) -> bool {
        self.asset.is_some()
    }
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder().user_agent(concat!("MuzicStream/", env!("CARGO_PKG_VERSION"))).build().map_err(|e| e.to_string())
}

/// Newest desktop release if it is newer than this build.
pub async fn newer() -> Result<Option<Update>, String> {
    #[derive(serde::Deserialize)]
    struct Release {
        tag_name: String,
        html_url: String,
        draft: bool,
        #[serde(default)]
        assets: Vec<Asset>,
    }
    let releases: Vec<Release> = client()?
        .get(RELEASES)
        .header("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let best = releases
        .into_iter()
        .filter(|r| !r.draft)
        .filter_map(|r| Some((parse(r.tag_name.strip_prefix("desktop-v")?)?, r)))
        .max_by(|a, b| a.0.cmp(&b.0));
    Ok(best.filter(|(v, _)| *v > parse(env!("CARGO_PKG_VERSION")).unwrap_or_default()).map(|(_, r)| {
        let suffix = kind().map(|k| k.suffix());
        Update {
            version: r.tag_name["desktop-v".len()..].to_string(),
            page: r.html_url,
            asset: suffix.and_then(|s| r.assets.into_iter().find(|a| a.name.ends_with(s))),
        }
    }))
}

/// "1.2.3" -> [1, 2, 3]; anything else (e.g. "1.2.3-beta") is not a release to offer.
fn parse(v: &str) -> Option<Vec<u64>> {
    v.split('.').map(|p| p.parse().ok()).collect()
}

/// How this copy was installed, i.e. which installer replaces it.
#[derive(Debug, Clone, PartialEq)]
enum Kind {
    /// NSIS setup, run with `/P /R`: passive, closes the app, starts it again
    WindowsSetup,
    /// The `.app` bundle at this path, replaced from the disk image
    MacApp(PathBuf),
    /// The AppImage at this path (`$APPIMAGE`), replaced in place
    AppImage(PathBuf),
    /// Debian package, installed with `pkexec dpkg -i`
    Deb,
}

impl Kind {
    /// End of the release asset's name (see the packages in .github/workflows/desktop.yml).
    fn suffix(&self) -> &'static str {
        let arm = cfg!(target_arch = "aarch64");
        match self {
            Kind::WindowsSetup => if arm { "_arm64-setup.exe" } else { "_x64-setup.exe" },
            Kind::MacApp(_) => if arm { "_aarch64.dmg" } else { "_x64.dmg" },
            Kind::AppImage(_) => if arm { "_aarch64.AppImage" } else { "_x86_64.AppImage" },
            Kind::Deb => if arm { "_arm64.deb" } else { "_amd64.deb" },
        }
    }
}

/// `None` for a development build: those are updated by hand.
fn kind() -> Option<Kind> {
    if cfg!(debug_assertions) {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    if cfg!(windows) {
        // Installed by the setup: its uninstaller sits next to the program
        return exe.parent()?.join("uninstall.exe").exists().then_some(Kind::WindowsSetup);
    }
    if cfg!(target_os = "macos") {
        let app = exe.ancestors().nth(3)?;
        return (app.extension()? == "app").then(|| Kind::MacApp(app.to_path_buf()));
    }
    if let Some(p) = std::env::var_os("APPIMAGE") {
        return Some(Kind::AppImage(PathBuf::from(p)));
    }
    exe.starts_with("/usr").then_some(Kind::Deb)
}

/// Downloads the installer (`progress` gets 0.0–1.0) and checks it. Returns the file.
pub async fn download(u: &Update, progress: impl Fn(f32)) -> Result<PathBuf, String> {
    let a = u.asset.as_ref().ok_or("no installer for this system")?;
    let kind = kind().ok_or("no installer for this system")?;
    // The AppImage is downloaded next to the old one, so the rename below stays on one file system
    let file = match &kind {
        Kind::AppImage(p) => p.with_extension("update"),
        _ => {
            let dir = std::env::temp_dir().join("muzicstream-update");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            dir.join(&a.name)
        }
    };
    let mut r = client()?.get(&a.browser_download_url).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?;
    let total = r.content_length().unwrap_or(0);
    let (mut data, mut hash) = (Vec::with_capacity(total as usize), Sha256::new());
    while let Some(chunk) = r.chunk().await.map_err(|e| e.to_string())? {
        hash.update(&chunk);
        data.extend_from_slice(&chunk);
        // Whole percents only, so the UI isn't flooded
        if total > 0 && data.len() as u64 * 100 / total != (data.len() - chunk.len()) as u64 * 100 / total {
            progress(data.len() as f32 / total as f32);
        }
    }
    let got = format!("sha256:{:x}", hash.finalize());
    if a.digest.as_deref().is_some_and(|want| !want.eq_ignore_ascii_case(&got)) {
        return Err("the download is damaged (checksum differs)".into());
    }
    std::fs::write(&file, &data).map_err(|e| e.to_string())?;
    Ok(file)
}

/// Installs the downloaded file. Afterwards the app must quit: the new version starts by itself.
pub fn install(file: &Path) -> Result<(), String> {
    let pid = std::process::id().to_string();
    let err = |e: std::io::Error| e.to_string();
    match kind().ok_or("no installer for this system")? {
        Kind::WindowsSetup => {
            Command::new(file).args(["/P", "/R"]).spawn().map_err(err)?;
        }
        Kind::MacApp(app) => {
            // After this process has ended: mount, replace the bundle, unmount, start
            let script = r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done
m=$(mktemp -d) && hdiutil attach -nobrowse -readonly -mountpoint "$m" "$2" >/dev/null || exit 1
new=$(ls -d "$m"/*.app | head -n 1)
[ -n "$new" ] && rm -rf "$3" && cp -R "$new" "$3"
hdiutil detach "$m" >/dev/null; rm -f "$2"
open "$3""#;
            Command::new("/bin/sh").arg("-c").arg(script).args(["sh", &pid]).arg(file).arg(app).spawn().map_err(err)?;
        }
        Kind::AppImage(path) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).map_err(err)?;
            }
            // The running copy keeps its open file; the new one takes the name
            std::fs::rename(file, &path).map_err(err)?;
            relaunch_after(&pid, &path)?;
        }
        Kind::Deb => {
            let ok = Command::new("pkexec").arg("dpkg").arg("-i").arg(file).status().map_err(err)?.success();
            let _ = std::fs::remove_file(file);
            if !ok {
                return Err("installing the package failed or was cancelled".into());
            }
            relaunch_after(&pid, &std::env::current_exe().map_err(err)?)?;
        }
    }
    Ok(())
}

/// Starts `exe` once this process has ended.
#[allow(dead_code)] // unused on Windows
fn relaunch_after(pid: &str, exe: &Path) -> Result<(), String> {
    let script = r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; exec "$2""#;
    Command::new("/bin/sh").arg("-c").arg(script).args(["sh", pid]).arg(exe).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_numerically() {
        assert!(parse("0.1.10") > parse("0.1.9"));
        assert!(parse("0.2.0") > parse("0.1.2"));
        assert_eq!(parse("0.1.2-beta"), None);
    }

    #[test]
    fn each_kind_finds_its_asset() {
        // Asset names of the 0.1.3 release
        let names = [
            "MuzicStream_0.1.3_aarch64.dmg",
            "MuzicStream_0.1.3_x64.dmg",
            "muzic_0.1.3_aarch64.AppImage",
            "muzic_0.1.3_amd64.deb",
            "muzic_0.1.3_arm64-setup.exe",
            "muzic_0.1.3_arm64.deb",
            "muzic_0.1.3_x64-setup.exe",
            "muzic_0.1.3_x86_64.AppImage",
        ];
        for k in [Kind::WindowsSetup, Kind::MacApp(PathBuf::new()), Kind::AppImage(PathBuf::new()), Kind::Deb] {
            assert_eq!(names.iter().filter(|n| n.ends_with(k.suffix())).count(), 1, "{k:?}");
        }
    }
}
