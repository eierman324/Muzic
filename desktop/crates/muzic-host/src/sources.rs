//! The sources the app can host: the newest GitHub release of every source in `sources/`
//! (tag `<id>-v<version>`, see `.github/workflows/source-releases.yml`), loaded once per app start.
//! Each release has `source.json` (name, description …), one executable per system and
//! `THIRD-PARTY.txt` (licenses), which is saved next to the executable.
//! Without internet the list from the last start is used, and the executables downloaded then.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::Error;

const RELEASES: &str = "https://api.github.com/repos/eierman324/MuzicStream/releases?per_page=100";
const CATALOG: &str = "catalog.json";
const LICENSES: &str = "THIRD-PARTY.txt";

/// One source from its newest release.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceDef {
    /// Folder name in sources/.
    pub id: String,
    pub name: String,
    pub description: String,
    /// Serves a folder the user picks (variable `FOLDER`).
    #[serde(default)]
    pub folder: bool,
    pub version: String,
    /// Download address of the executable for this system (None: no build for it).
    pub exe_url: Option<String>,
    /// Download address of the release's `THIRD-PARTY.txt` (older releases have none).
    #[serde(default)]
    pub licenses_url: Option<String>,
    /// Path of the source's setup page (manifest `SETUP`), e.g. `/login`.
    #[serde(default)]
    pub setup: Option<String>,
    /// Executable built locally (see [`local_sources`]), used instead of a download.
    #[serde(skip)]
    pub local_exe: Option<PathBuf>,
}

static SOURCES: OnceLock<(PathBuf, Vec<SourceDef>)> = OnceLock::new();

/// The sources loaded by [`load`] (empty before).
pub fn sources() -> &'static [SourceDef] {
    SOURCES.get().map(|(_, s)| s.as_slice()).unwrap_or_default()
}

/// Folder for the catalog and the downloaded executables, set by [`load`].
pub(crate) fn dir() -> Option<&'static Path> {
    SOURCES.get().map(|(d, _)| d.as_path())
}

pub(crate) fn http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder().user_agent(concat!("MuzicStream-Desktop/", env!("CARGO_PKG_VERSION"))).connect_timeout(Duration::from_secs(5)).build().expect("HTTP client")
    })
}

/// Fetches the newest release of every source and keeps the list for this app run.
/// Falls back to the list saved in `dir` at the last start. Call once, at app start.
pub async fn load(dir: &Path) -> Result<&'static [SourceDef], Error> {
    let saved: Option<Vec<SourceDef>> = std::fs::read(dir.join(CATALOG)).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let fetched = tokio::time::timeout(Duration::from_secs(8), fetch(saved.as_deref().unwrap_or_default())).await.unwrap_or_else(|_| Err(Error::Server("timed out".into())));
    let list = match fetched {
        Ok(list) => {
            let _ = std::fs::create_dir_all(dir).and_then(|_| std::fs::write(dir.join(CATALOG), serde_json::to_vec_pretty(&list).unwrap_or_default()));
            list
        }
        Err(e) => saved.ok_or_else(|| Error::Server(format!("source list: {e}")))?,
    };
    let mut list = list;
    for local in local_sources() {
        list.retain(|s| s.id != local.id);
        list.push(local);
    }
    let _ = SOURCES.set((dir.to_path_buf(), list));
    Ok(sources())
}

/// For development: with `MUZIC_LOCAL_SOURCES` set to a `sources/` folder, every source listed in its
/// `sources.json` that has a release build (`<id>/target/release/muzic-<id>`) is offered from there,
/// so a new or changed source can be hosted before it has a GitHub release.
fn local_sources() -> Vec<SourceDef> {
    let Some(dir) = std::env::var_os("MUZIC_LOCAL_SOURCES").map(PathBuf::from) else { return Vec::new() };
    let list: Vec<serde_json::Value> = std::fs::read(dir.join("sources.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    list.iter()
        .filter_map(|m| {
            let id = m["id"].as_str()?;
            let exe = dir.join(id).join("target").join("release").join(format!("muzic-{id}{}", std::env::consts::EXE_SUFFIX));
            exe.is_file().then(|| SourceDef {
                id: id.to_string(),
                name: format!("{} (local)", m["name"].as_str().unwrap_or(id)),
                description: m["description"].as_str().unwrap_or_default().to_string(),
                folder: m["folder"].as_bool().unwrap_or(false),
                version: "local".into(),
                exe_url: None,
                licenses_url: None,
                setup: m["setup"].as_str().map(str::to_string),
                local_exe: Some(exe),
            })
        })
        .collect()
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// The newest release of every source. `known` (the list from the last start) saves downloading
/// `source.json` again for versions already seen.
async fn fetch(known: &[SourceDef]) -> Result<Vec<SourceDef>, Error> {
    let fail = |e: reqwest::Error| Error::Server(e.to_string());
    let releases: Vec<Release> = http().get(RELEASES).header("Accept", "application/vnd.github+json").send().await.and_then(|r| r.error_for_status()).map_err(fail)?.json().await.map_err(fail)?;
    let mut out = Vec::new();
    for (id, version, rel) in newest(&releases) {
        if let Some(k) = known.iter().find(|k| k.id == id && k.version == version) {
            out.push(k.clone());
            continue;
        }
        let Some(manifest) = rel.assets.iter().find(|a| a.name == "source.json") else { continue };
        let m: serde_json::Value = http().get(&manifest.browser_download_url).send().await.and_then(|r| r.error_for_status()).map_err(fail)?.json().await.map_err(fail)?;
        let exe = exe_name(&id);
        out.push(SourceDef {
            name: m["name"].as_str().unwrap_or(&id).to_string(),
            description: m["description"].as_str().unwrap_or_default().to_string(),
            folder: m["folder"].as_bool().unwrap_or(false),
            exe_url: rel.assets.iter().find(|a| a.name == exe).map(|a| a.browser_download_url.clone()),
            licenses_url: rel.assets.iter().find(|a| a.name == LICENSES).map(|a| a.browser_download_url.clone()),
            local_exe: None,
            setup: m["setup"].as_str().map(str::to_string),
            id,
            version,
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

/// The newest release per source: tags `<id>-v<version>` with a `source.json` (skips e.g. `desktop-v…`).
fn newest(releases: &[Release]) -> Vec<(String, String, &Release)> {
    let mut best: Vec<(String, String, &Release)> = Vec::new();
    for r in releases.iter().filter(|r| !r.draft && r.assets.iter().any(|a| a.name == "source.json")) {
        let Some((id, version)) = r.tag_name.rsplit_once("-v") else { continue };
        match best.iter_mut().find(|(i, _, _)| i == id) {
            Some(b) if semver(version) > semver(&b.1) => *b = (id.into(), version.into(), r),
            Some(_) => {}
            None => best.push((id.into(), version.into(), r)),
        }
    }
    best
}

fn semver(v: &str) -> Vec<u64> {
    v.split(['.', '-']).map(|p| p.parse().unwrap_or(0)).collect()
}

/// Asset name of the executable for this system, as the release workflow names it.
pub(crate) fn exe_name(id: &str) -> String {
    let os = if cfg!(windows) { "windows" } else if cfg!(target_os = "macos") { "macos" } else { "linux" };
    let ext = if cfg!(windows) { ".exe" } else { "" };
    format!("muzic-{id}-{os}-{}{ext}", std::env::consts::ARCH)
}

/// The executable of `def`, downloaded on first use into `<dir>/<id>/<version>/`.
/// Older versions of that source are removed afterwards.
pub(crate) async fn executable(def: &SourceDef) -> Result<PathBuf, Error> {
    if let Some(exe) = &def.local_exe {
        return Ok(exe.clone());
    }
    let dir = dir().ok_or_else(|| Error::Server("source list not loaded".into()))?.join(&def.id);
    let path = dir.join(&def.version).join(exe_name(&def.id));
    if path.is_file() {
        return Ok(path);
    }
    let url = def.exe_url.as_deref().ok_or_else(|| Error::Server(format!("no build of {} for this system ({})", def.name, exe_name(&def.id))))?;
    let fail = |e: reqwest::Error| Error::Server(format!("download of {}: {e}", def.name));
    let bytes = http().get(url).send().await.and_then(|r| r.error_for_status()).map_err(fail)?.bytes().await.map_err(fail)?;
    let io = |e: std::io::Error| Error::Server(format!("saving {}: {e}", path.display()));
    std::fs::create_dir_all(path.parent().unwrap()).map_err(io)?;
    // The license texts belong to the executable: without them the download counts as failed
    if let Some(url) = &def.licenses_url {
        let text = http().get(url).send().await.and_then(|r| r.error_for_status()).map_err(fail)?.bytes().await.map_err(fail)?;
        std::fs::write(path.with_file_name(LICENSES), &text).map_err(io)?;
    }
    // Write next to it and rename, so a broken download never looks complete
    let part = path.with_extension("part");
    std::fs::write(&part, &bytes).map_err(io)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755)).map_err(io)?;
    }
    std::fs::rename(&part, &path).map_err(io)?;
    for old in std::fs::read_dir(&dir).into_iter().flatten().flatten().filter(|e| e.file_name() != def.version.as_str()) {
        let _ = std::fs::remove_dir_all(old.path());
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(tag: &str, assets: &[&str]) -> Release {
        Release { tag_name: tag.into(), draft: false, assets: assets.iter().map(|n| Asset { name: n.to_string(), browser_download_url: format!("https://x/{tag}/{n}") }).collect() }
    }

    #[test]
    fn newest_release_per_source() {
        let rels = [
            rel("youtube-direct-v1.0.0", &["source.json"]),
            rel("youtube-direct-v1.10.0", &["source.json"]),
            rel("youtube-direct-v1.9.0", &["source.json"]),
            rel("audius-v2.0.0", &["source.json"]),
            rel("desktop-v0.1.0", &["muzic.msi"]),
        ];
        let mut got: Vec<_> = newest(&rels).into_iter().map(|(i, v, _)| format!("{i} {v}")).collect();
        got.sort();
        assert_eq!(got, ["audius 2.0.0", "youtube-direct 1.10.0"]);
        assert!(exe_name("audius").starts_with("muzic-audius-"));
    }
}
