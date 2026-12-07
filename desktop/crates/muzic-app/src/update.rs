//! Update check: is there a newer `desktop-v*` release on GitHub than this build?
//! Only looks and links to the download; installing stays with the user.

use muzic_core::Store;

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

/// Newest desktop release if it is newer than this build: (version, release page).
pub async fn newer() -> Result<Option<(String, String)>, String> {
    #[derive(serde::Deserialize)]
    struct Release {
        tag_name: String,
        html_url: String,
        draft: bool,
    }
    let releases: Vec<Release> = reqwest::Client::builder()
        .user_agent(concat!("MuzicStream/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?
        .get(RELEASES)
        .header("Accept", "application/vnd.github+json")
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
    Ok(best.filter(|(v, _)| *v > parse(env!("CARGO_PKG_VERSION")).unwrap_or_default()).map(|(_, r)| (r.tag_name["desktop-v".len()..].to_string(), r.html_url)))
}

/// "1.2.3" -> [1, 2, 3]; anything else (e.g. "1.2.3-beta") is not a release to offer.
fn parse(v: &str) -> Option<Vec<u64>> {
    v.split('.').map(|p| p.parse().ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn versions_compare_numerically() {
        assert!(parse("0.1.10") > parse("0.1.9"));
        assert!(parse("0.2.0") > parse("0.1.2"));
        assert_eq!(parse("0.1.2-beta"), None);
    }
}
