//! The sources the app can host: the newest GitHub release of every source in `sources/`
//! (tag `<id>-v<version>`, see `.github/workflows/source-releases.yml`), loaded once per app start.
//! Each release has `source.json` (name, description …), one executable per system and
//! `THIRD-PARTY.txt` (licenses), which is saved next to the executable.
//! Without internet the list from the last start is used, and the executables downloaded then.
//!
//! Besides this repo (the built-in list), the user can add source lists: a JSON file at an https URL,
//! `{ "name": "My sources", "repos": ["owner/repo", …] }`, whose repos publish releases the same way.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::Error;

/// The built-in list: this repo.
const BUILTIN_REPO: &str = "eierman324/MuzicStream";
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
    /// Name of the source list it comes from (None: built-in).
    #[serde(default)]
    pub list: Option<String>,
    /// Address of that source list (for the offline fallback).
    #[serde(default)]
    pub list_url: Option<String>,
    /// Executable built locally (see [`local_sources`]), used instead of a download.
    #[serde(skip)]
    pub local_exe: Option<PathBuf>,
}

static SOURCES: OnceLock<(PathBuf, Vec<SourceDef>)> = OnceLock::new();
static LIST_ERRORS: OnceLock<Vec<String>> = OnceLock::new();

/// Source lists that could not be loaded by [`load`], as `"<url>: <error>"` (their sources from the last start are used).
pub fn list_errors() -> &'static [String] {
    LIST_ERRORS.get().map(Vec::as_slice).unwrap_or_default()
}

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

/// Fetches the newest release of every source of the built-in repo and of each source list in `lists`
/// (URLs) and keeps them for this app run. If two sources share an id, the first wins (built-in, then
/// the lists in order). A part that fails falls back to its sources saved in `dir` at the last start;
/// failed lists are in [`list_errors`]. Err only when the built-in sources are missing. Call once, at app start.
pub async fn load(dir: &Path, lists: &[String]) -> Result<&'static [SourceDef], Error> {
    let saved: Vec<SourceDef> = std::fs::read(dir.join(CATALOG)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let known = |url: Option<&str>| saved.iter().filter(|s| s.list_url.as_deref() == url).cloned().collect::<Vec<_>>();
    let wait = Duration::from_secs(8);
    let timed_out = || Err(Error::Server("timed out".into()));
    // The lists in parallel to the built-in repo, each within the same 8 s
    let tasks: Vec<_> = lists
        .iter()
        .map(|url| {
            let (url, known) = (url.clone(), known(Some(url)));
            tokio::spawn(async move { tokio::time::timeout(wait, fetch_from_list(&url, &known)).await.unwrap_or_else(|_| timed_out()) })
        })
        .collect();
    let mut all = Vec::new();
    let mut error = None;
    match tokio::time::timeout(wait, fetch(BUILTIN_REPO, &known(None))).await.unwrap_or_else(|_| timed_out()) {
        Ok(list) => all.extend(list),
        Err(e) => {
            let old = known(None);
            if old.is_empty() {
                error = Some(Error::Server(format!("source list: {e}")));
            }
            all.extend(old);
        }
    }
    let mut errors = Vec::new();
    for (url, task) in lists.iter().zip(tasks) {
        match task.await.unwrap_or_else(|e| Err(Error::Server(e.to_string()))) {
            Ok(list) => all.extend(list),
            Err(e) => {
                errors.push(format!("{url}: {e}"));
                all.extend(known(Some(url)));
            }
        }
    }
    // Contains the fallbacks too, so nothing saved gets lost
    let _ = std::fs::create_dir_all(dir).and_then(|_| std::fs::write(dir.join(CATALOG), serde_json::to_vec_pretty(&all).unwrap_or_default()));
    let mut list: Vec<SourceDef> = Vec::new();
    for s in all {
        if !list.iter().any(|l| l.id == s.id) {
            list.push(s);
        }
    }
    for local in local_sources() {
        list.retain(|s| s.id != local.id);
        list.push(local);
    }
    let _ = SOURCES.set((dir.to_path_buf(), list));
    let _ = LIST_ERRORS.set(errors);
    match error {
        Some(e) => Err(e),
        None => Ok(sources()),
    }
}

/// A source list: `{ "name": "My sources", "repos": ["owner/repo", …] }`.
#[derive(Debug, Clone, Deserialize)]
pub struct SourceList {
    pub name: String,
    pub repos: Vec<String>,
}

/// Parses a source list and checks every repo, as it goes into a URL.
fn parse_list(body: &[u8]) -> Result<SourceList, String> {
    let list: SourceList = serde_json::from_slice(body).map_err(|e| format!("not a source list: {e}"))?;
    if list.name.trim().is_empty() {
        return Err("the list has no name".into());
    }
    static REPO: OnceLock<regex::Regex> = OnceLock::new();
    let re = REPO.get_or_init(|| regex::Regex::new(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$").unwrap());
    match list.repos.iter().find(|r| !re.is_match(r) || r.split('/').any(|p| p.chars().all(|c| c == '.'))) {
        Some(bad) => Err(format!("invalid repo \"{bad}\" (expected owner/repo)")),
        None => Ok(list),
    }
}

/// Downloads and checks the source list at `url` (https only).
pub async fn fetch_list(url: &str) -> Result<SourceList, Error> {
    if !url.starts_with("https://") {
        return Err(Error::Server("the address must start with https://".into()));
    }
    let fail = |e: reqwest::Error| Error::Server(e.to_string());
    let body = http().get(url).send().await.and_then(|r| r.error_for_status()).map_err(fail)?.bytes().await.map_err(fail)?;
    parse_list(&body).map_err(Error::Server)
}

/// The sources of every repo in the list at `url`; one failing repo fails the whole list (it then falls back).
async fn fetch_from_list(url: &str, known: &[SourceDef]) -> Result<Vec<SourceDef>, Error> {
    let list = fetch_list(url).await?;
    let mut out = Vec::new();
    for repo in &list.repos {
        let mut defs = fetch(repo, known).await.map_err(|e| Error::Server(format!("{repo}: {e}")))?;
        for d in &mut defs {
            d.list = Some(list.name.clone());
            d.list_url = Some(url.to_string());
        }
        out.extend(defs);
    }
    Ok(out)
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
                list: None,
                list_url: None,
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

/// The newest release of every source in `repo` (`owner/repo`). `known` (the list from the last start) saves
/// downloading `source.json` again for versions already seen.
// shortcut: `known` matches by id and version only, so two repos of one list with the same id and version could mix up; fine while ids are unique
async fn fetch(repo: &str, known: &[SourceDef]) -> Result<Vec<SourceDef>, Error> {
    let fail = |e: reqwest::Error| Error::Server(e.to_string());
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=100");
    let releases: Vec<Release> = http().get(&url).header("Accept", "application/vnd.github+json").send().await.and_then(|r| r.error_for_status()).map_err(fail)?.json().await.map_err(fail)?;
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
            list: None,
            list_url: None,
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
    // Where the file came from: another repo can publish the same id and version
    let origin = path.with_file_name("origin.txt");
    if path.is_file() && (def.exe_url.is_none() || std::fs::read_to_string(&origin).ok().as_deref() == def.exe_url.as_deref()) {
        return Ok(path);
    }
    let url = def.exe_url.as_deref().ok_or_else(|| Error::Server(format!("no build of {} for this system ({})", def.name, exe_name(&def.id))))?;
    let fail = |e: reqwest::Error| Error::Server(format!("download of {}: {e}", def.name));
    // A stalled download (e.g. a blocked network) ends with an error instead of hanging the start
    let bytes = http().get(url).timeout(Duration::from_secs(300)).send().await.and_then(|r| r.error_for_status()).map_err(fail)?.bytes().await.map_err(fail)?;
    let io = |e: std::io::Error| Error::Server(format!("saving {}: {e}", path.display()));
    std::fs::create_dir_all(path.parent().unwrap()).map_err(io)?;
    // The license texts belong to the executable: without them the download counts as failed
    if let Some(url) = &def.licenses_url {
        let text = http().get(url).timeout(Duration::from_secs(60)).send().await.and_then(|r| r.error_for_status()).map_err(fail)?.bytes().await.map_err(fail)?;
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
    std::fs::write(&origin, url).map_err(io)?;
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
            rel("my-source-v1.0.0", &["source.json"]),
            rel("my-source-v1.10.0", &["source.json"]),
            rel("my-source-v1.9.0", &["source.json"]),
            rel("audius-v2.0.0", &["source.json"]),
            rel("desktop-v0.1.0", &["muzic.msi"]),
        ];
        let mut got: Vec<_> = newest(&rels).into_iter().map(|(i, v, _)| format!("{i} {v}")).collect();
        got.sort();
        assert_eq!(got, ["audius 2.0.0", "my-source 1.10.0"]);
        assert!(exe_name("audius").starts_with("muzic-audius-"));
    }

    #[test]
    fn source_list_parsing() {
        let l = parse_list(br#"{ "name": "My sources", "repos": ["some-one/muzic.sources", "A_b/c-1"] }"#).unwrap();
        assert_eq!((l.name.as_str(), l.repos.len()), ("My sources", 2));
        for bad in [r#"{"name":"x","repos":["a/b/c"]}"#, r#"{"name":"x","repos":["a"]}"#, r#"{"name":"x","repos":["../.."]}"#, r#"{"name":"x","repos":["a/b?x=1"]}"#, r#"{"name":"","repos":[]}"#, r#"{"repos":[]}"#, "[]"] {
            assert!(parse_list(bad.as_bytes()).is_err(), "{bad}");
        }
    }
}
