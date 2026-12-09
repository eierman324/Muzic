//! Client for a MuzicStream backend (docs/BACKEND-API.md) – port of `web/backend.js`.
//! Search and song data come from Spotify; the sources then only play: songs from the
//! backend have no locations and are found with `lookup`. When the backend is off or
//! fails, everything goes through the sources as before.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::model::*;
use crate::store::Store;
use crate::{Error, normalize_url};

pub const DEFAULT_URL: &str = "https://hub.muzic.stream/";
/// Source ID of Spotify pages in refs (`album~spotify~<Spotify ID>`).
pub const SPOTIFY: &str = "spotify";
/// Base URL of Spotify pages in the library file.
pub const SPOTIFY_URL: &str = "https://open.spotify.com/";
const KEY_URL: &str = "backend";
const KEY_ISRC: &str = "songIsrc";
const MAX_ISRC: usize = 5000;

pub struct Backend {
    http: reqwest::Client,
    store: Arc<Store>,
    url: RwLock<String>,
    /// After a failure the backend is left alone for a minute.
    down_until: Mutex<Option<Instant>>,
    /// Song link → ISRC ("" = Deezer does not know it), kept between starts.
    isrc: Mutex<HashMap<String, String>>,
    /// Song link → YouTube video from `/v1/youtube` ("" = none), per start only.
    yt: Mutex<HashMap<String, String>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Info {
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub features: Vec<String>,
}

#[derive(Deserialize)]
struct BNamed {
    name: String,
    link: Option<String>,
}

#[derive(Deserialize)]
struct BSong {
    id: String,
    link: String,
    title: String,
    #[serde(default)]
    artists: Vec<BNamed>,
    album: Option<BNamed>,
    dur: Option<f64>,
    thumb: Option<String>,
    #[serde(default)]
    explicit: bool,
    isrc: Option<String>,
}

#[derive(Deserialize)]
struct BCard {
    link: String,
    title: Option<String>,
    name: Option<String>,
    #[serde(default)]
    artists: Vec<BNamed>,
    owner: Option<String>,
    thumb: Option<String>,
    year: Option<f64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct BSearch {
    songs: Vec<BSong>,
    albums: Vec<BCard>,
    artists: Vec<BCard>,
    playlists: Vec<BCard>,
}

#[derive(Deserialize)]
struct BMeta {
    title: Option<String>,
    name: Option<String>,
    #[serde(default)]
    artists: Vec<BNamed>,
    owner: Option<String>,
    thumb: Option<String>,
    year: Option<f64>,
    #[serde(default)]
    songs: Vec<BSong>,
    /// Artist pages: albums, singles, compilations
    #[serde(default)]
    albums: Vec<BCard>,
    #[serde(default)]
    related: Vec<BCard>,
}

#[derive(Deserialize)]
struct BResolve {
    isrc: Option<String>,
}

/// Lyrics of a song (`/v1/lyrics`, #31). Times in ms.
#[derive(Debug, Clone, Deserialize)]
pub struct Lyrics {
    pub provider: String,
    /// "word", "line" or "none"
    pub sync: String,
    #[serde(default)]
    pub candidates: u32,
    #[serde(default)]
    pub n: u32,
    #[serde(default)]
    pub lines: Vec<LyricLine>,
    pub plain: Option<String>,
    #[serde(default)]
    pub rtl: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LyricLine {
    pub t: f64,
    pub end: Option<f64>,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub words: Vec<LyricWord>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LyricWord {
    pub t: f64,
    pub end: Option<f64>,
    pub text: String,
}

/// Answer of `/v1/import`.
#[derive(Debug, Deserialize)]
pub struct ImportList {
    #[serde(default)]
    pub title: String,
    pub thumb: Option<String>,
    #[serde(default)]
    pub items: Vec<crate::listfile::ImportItem>,
    #[serde(default)]
    pub truncated: bool,
}

/// Search results of the backend in the UI's types.
pub struct Results {
    pub songs: Vec<Song>,
    pub artists: Vec<Card>,
    pub albums: Vec<Card>,
    pub playlists: Vec<Card>,
}

fn spotify_ref(kind: RefKind, link: Option<&str>) -> Option<Ref> {
    let rest = link?.strip_prefix(SPOTIFY_URL)?.strip_prefix(kind.as_str())?.strip_prefix('/')?;
    let id: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    (id.len() == 22).then(|| Ref { kind, src: SPOTIFY.into(), id })
}

fn names(l: &[BNamed]) -> String {
    l.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")
}

fn song(s: BSong) -> Song {
    Song {
        key: s.id,
        link: s.link,
        title: s.title,
        artists: s.artists.into_iter().map(|a| Link { r#ref: spotify_ref(RefKind::Artist, a.link.as_deref()), name: a.name }).collect(),
        album: s.album.map(|a| Link { r#ref: spotify_ref(RefKind::Album, a.link.as_deref()), name: a.name }),
        dur: s.dur,
        thumb: s.thumb,
        explicit: s.explicit,
        isrc: s.isrc,
        yt_id: None,
        alts: Vec::new(),
    }
}

fn card(kind: RefKind, c: BCard) -> Option<Card> {
    let subtitle = match kind {
        RefKind::Album => [names(&c.artists), c.year.map(|y| (y as i64).to_string()).unwrap_or_default()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" • "),
        RefKind::Playlist => c.owner.unwrap_or_default(),
        RefKind::Artist => String::new(),
    };
    Some(Card { r#ref: spotify_ref(kind, Some(&c.link))?, title: c.title.or(c.name)?, subtitle, thumb: c.thumb })
}

impl Backend {
    pub fn new(http: reqwest::Client, store: Arc<Store>) -> Backend {
        let url = store.get(KEY_URL).unwrap_or_else(|| DEFAULT_URL.to_string());
        let isrc = store.get(KEY_ISRC).unwrap_or_default();
        Backend { http, store, url: RwLock::new(url), down_until: Mutex::new(None), isrc: Mutex::new(isrc), yt: Mutex::default() }
    }

    /// Address of the backend ("" = off).
    pub fn url(&self) -> String {
        self.url.read().unwrap().clone()
    }

    pub fn set_url(&self, input: &str) -> Result<(), Error> {
        let u = if input.trim().is_empty() { String::new() } else { normalize_url(input)? };
        self.store.set(KEY_URL, &u)?;
        *self.url.write().unwrap() = u;
        *self.down_until.lock().unwrap() = None;
        Ok(())
    }

    pub fn usable(&self) -> bool {
        !self.url().is_empty() && self.down_until.lock().unwrap().is_none_or(|t| Instant::now() > t)
    }

    /// `None` on 404 (Spotify does not know the link).
    async fn get<T: DeserializeOwned>(&self, path: &str, timeout: Duration) -> Result<Option<T>, Error> {
        let fail = |m: String| {
            *self.down_until.lock().unwrap() = Some(Instant::now() + Duration::from_secs(60));
            Error::Invalid(format!("Backend: {m}"))
        };
        let r = self.http.get(format!("{}{path}", self.url())).timeout(timeout).send().await.map_err(|e| fail(e.to_string()))?;
        if r.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !r.status().is_success() {
            return Err(fail(format!("HTTP {}", r.status().as_u16())));
        }
        r.json().await.map(Some).map_err(|e| fail(e.to_string()))
    }

    /// Manifest (`GET /`) of the backend at `url`, for the settings.
    pub async fn info(&self) -> Result<Info, Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct M {
            muzic_backend: Option<u32>,
            #[serde(flatten)]
            info: Info,
        }
        let m: M = self.get("", Duration::from_secs(8)).await?.ok_or_else(|| Error::Invalid("Not a MuzicStream backend".into()))?;
        if m.muzic_backend != Some(1) {
            return Err(Error::Invalid("Not a MuzicStream backend".into()));
        }
        Ok(m.info)
    }

    pub async fn search(&self, q: &str) -> Result<Results, Error> {
        let q = url::form_urlencoded::byte_serialize(q.as_bytes()).collect::<String>();
        let r: BSearch = self.get(&format!("v1/search?limit=20&q={q}"), Duration::from_secs(8)).await?.unwrap_or_default();
        Ok(Results {
            songs: r.songs.into_iter().map(song).collect(),
            artists: r.artists.into_iter().filter_map(|c| card(RefKind::Artist, c)).collect(),
            albums: r.albums.into_iter().filter_map(|c| card(RefKind::Album, c)).collect(),
            playlists: r.playlists.into_iter().filter_map(|c| card(RefKind::Playlist, c)).collect(),
        })
    }

    /// Album, artist or playlist page by Spotify ID.
    pub async fn page(&self, r: &Ref) -> Result<BrowsePage, Error> {
        if self.url().is_empty() {
            return Err(Error::Invalid("Spotify pages need a backend (Sources page)".into()));
        }
        let m: BMeta = self
            .get(&format!("v1/meta?link=spotify:{}:{}", r.kind.as_str(), r.id), Duration::from_secs(15))
            .await?
            .ok_or_else(|| Error::Invalid("Spotify does not know this page".into()))?;
        let songs: Vec<Item> = m.songs.into_iter().map(|s| Item::Song(song(s))).collect();
        let n = songs.len();
        let count = if n > 0 { format!("{n} {}", if n == 1 { "track" } else { "tracks" }) } else { String::new() };
        let join = |p: Vec<String>| p.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" • ");
        let (subtitle, title) = match r.kind {
            RefKind::Album => (join(vec!["Album".into(), m.year.map(|y| (y as i64).to_string()).unwrap_or_default(), count]), m.title),
            RefKind::Playlist => (join(vec![m.owner.unwrap_or_default(), count]), m.title),
            RefKind::Artist => (String::new(), m.name),
        };
        let section_title = if r.kind == RefKind::Artist { "Popular songs" } else { "" };
        let cards = |kind: RefKind, list: Vec<BCard>| list.into_iter().filter_map(|c| card(kind, c)).map(Item::Card).collect::<Vec<_>>();
        let (albums, related) = (cards(RefKind::Album, m.albums), cards(RefKind::Artist, m.related));
        Ok(BrowsePage {
            kind: r.kind,
            src: SPOTIFY.into(),
            header: BrowseHeader {
                title: title.unwrap_or_default(),
                subtitle,
                artists: m.artists.into_iter().map(|a| Link { r#ref: spotify_ref(RefKind::Artist, a.link.as_deref()), name: a.name }).collect(),
                thumb: m.thumb,
            },
            sections: [
                (section_title, Layout::List, songs),
                ("Discography", Layout::Carousel, albums),
                ("Fans also like", Layout::Carousel, related),
            ]
            .into_iter()
            .filter(|(t, _, items)| t.is_empty() || !items.is_empty())
            .map(|(t, layout, items)| Section { title: t.into(), layout, items, src: None })
            .collect(),
        })
    }

    /// Spotify songs by track ID, with cover, album and ISRC (50 per request).
    /// Returns the songs found and how many IDs Spotify didn't know.
    pub async fn tracks(&self, ids: &[String]) -> Result<(Vec<Song>, usize), Error> {
        #[derive(Deserialize)]
        struct R {
            #[serde(default)]
            songs: Vec<BSong>,
            #[serde(default)]
            missing: Vec<String>,
        }
        let (mut songs, mut missing) = (Vec::new(), 0);
        for chunk in ids.chunks(50) {
            let r: R = self.get(&format!("v1/tracks?ids={}", chunk.join(",")), Duration::from_secs(60)).await?.ok_or_else(|| Error::Invalid("Spotify knows none of these songs".into()))?;
            songs.extend(r.songs.into_iter().map(song));
            missing += r.missing.len();
        }
        Ok((songs, missing))
    }

    /// The `n`-th best lyrics of a song (`None`: there are none).
    pub async fn lyrics(&self, song: &Song, n: u32) -> Result<Option<Lyrics>, Error> {
        let enc = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
        let q = if song.link.starts_with("https://open.spotify.com/track/") {
            format!("link={}", enc(&song.link))
        } else {
            let album = song.album.as_ref().map(|a| a.name.as_str()).unwrap_or("");
            let dur = song.dur.map(|d| d.round().to_string()).unwrap_or_default();
            format!("title={}&artist={}&album={}&dur={dur}", enc(&song.title), enc(song.artists.first().map(|a| a.name.as_str()).unwrap_or("")), enc(album))
        };
        self.get(&format!("v1/lyrics?{q}&n={n}"), Duration::from_secs(20)).await
    }

    /// Song list behind a link of another service (`/v1/import`, #13).
    pub async fn import_list(&self, link: &str) -> Result<ImportList, Error> {
        let l = url::form_urlencoded::byte_serialize(link.as_bytes()).collect::<String>();
        self.get(&format!("v1/import?link={l}"), Duration::from_secs(30)).await?.ok_or_else(|| Error::Invalid("Nothing found behind this link".into()))
    }

    /// The Spotify song for each item (`/v1/match`, 20 per request), `None` where none fits.
    pub async fn match_items(&self, items: &[crate::listfile::ImportItem]) -> Result<Vec<Option<Song>>, Error> {
        #[derive(Deserialize)]
        struct R {
            songs: Vec<Option<BSong>>,
        }
        let mut out = Vec::with_capacity(items.len());
        for chunk in items.chunks(20) {
            let r = self.http.post(format!("{}v1/match", self.url())).json(&serde_json::json!({ "items": chunk })).timeout(Duration::from_secs(60)).send().await.map_err(|e| Error::Invalid(format!("Backend: {e}")))?;
            if !r.status().is_success() {
                return Err(Error::Invalid(format!("Backend: HTTP {}", r.status().as_u16())));
            }
            let r: R = r.json().await.map_err(|e| Error::Invalid(format!("Backend: {e}")))?;
            out.extend(r.songs.into_iter().map(|s| s.map(song)));
        }
        Ok(out)
    }

    /// Fills in `isrc` of a Spotify song before the sources are asked (more exact `lookup`).
    pub async fn add_isrc(&self, song: &mut Song) {
        if song.isrc.is_some() || !song.link.starts_with("https://open.spotify.com/track/") || !self.usable() {
            return;
        }
        let known = self.isrc.lock().unwrap().get(&song.link).cloned();
        let isrc = match known {
            Some(i) => i,
            None => {
                let link = url::form_urlencoded::byte_serialize(song.link.as_bytes()).collect::<String>();
                let Ok(r) = self.get::<BResolve>(&format!("v1/resolve?link={link}"), Duration::from_secs(8)).await else { return };
                let i = r.and_then(|r| r.isrc).unwrap_or_default();
                let mut map = self.isrc.lock().unwrap();
                // shortcut: whole map in one store entry, cleared when full; move to its own table if it grows
                if map.len() >= MAX_ISRC {
                    map.clear();
                }
                map.insert(song.link.clone(), i.clone());
                if let Err(e) = self.store.set(KEY_ISRC, &*map) {
                    eprintln!("Saving ISRCs failed: {e}");
                }
                i
            }
        };
        song.isrc = Some(isrc).filter(|i| !i.is_empty());
    }
}

impl Backend {
    /// For a Spotify song no source found: its YouTube video (as idonthavespotify finds it),
    /// so YouTube sources can play it. Returns whether `yt_id` was set.
    pub async fn add_yt_id(&self, song: &mut Song) -> bool {
        if song.yt_id.is_some() || !song.link.starts_with("https://open.spotify.com/track/") || !self.usable() {
            return false;
        }
        let known = self.yt.lock().unwrap().get(&song.link).cloned();
        let id = match known {
            Some(i) => i,
            None => {
                #[derive(Deserialize)]
                struct R {
                    #[serde(rename = "ytId")]
                    yt_id: String,
                }
                let link = url::form_urlencoded::byte_serialize(song.link.as_bytes()).collect::<String>();
                // Not get(): a backend without this endpoint (501) or a miss must not count as down
                let r = self.http.get(format!("{}v1/youtube?link={link}", self.url())).timeout(Duration::from_secs(15)).send().await;
                let i = match r {
                    Ok(r) if r.status().is_success() => r.json::<R>().await.map(|r| r.yt_id).unwrap_or_default(),
                    _ => String::new(),
                };
                self.yt.lock().unwrap().insert(song.link.clone(), i.clone());
                i
            }
        };
        song.yt_id = Some(id).filter(|i| !i.is_empty());
        song.yt_id.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spotify_refs() {
        let r = spotify_ref(RefKind::Album, Some("https://open.spotify.com/album/6eUW0wxWtzkFdaEFsTJto6")).unwrap();
        assert_eq!((r.src.as_str(), r.id.as_str()), (SPOTIFY, "6eUW0wxWtzkFdaEFsTJto6"));
        assert!(spotify_ref(RefKind::Album, Some("https://open.spotify.com/artist/6eUW0wxWtzkFdaEFsTJto6")).is_none());
        assert!(spotify_ref(RefKind::Album, Some("https://evil.org/album/6eUW0wxWtzkFdaEFsTJto6")).is_none());
    }

    #[test]
    fn search_answer() {
        let r: BSearch = serde_json::from_str(
            r#"{"songs":[{"id":"b3Bl","link":"https://open.spotify.com/track/4PTG3Z6ehGkBFwjybzWkR8","title":"Never Gonna Give You Up",
                "artists":[{"name":"Rick Astley","link":"https://open.spotify.com/artist/0gxyHStUsqpMadRV0Di1Qt"}],
                "album":{"name":"W","link":"https://open.spotify.com/album/6eUW0wxWtzkFdaEFsTJto6"},"dur":214,"explicit":false,"alts":[]}],
              "albums":[{"link":"https://open.spotify.com/album/6eUW0wxWtzkFdaEFsTJto6","title":"W","artists":[{"name":"Rick Astley"}],"year":1987}],
              "playlists":[{"link":"https://open.spotify.com/playlist/19RcUUR4b9oxhcREqD8Xoq","title":"Hits","owner":"martin"}]}"#,
        )
        .unwrap();
        let s = song(r.songs.into_iter().next().unwrap());
        assert_eq!(s.artists[0].r#ref.as_ref().unwrap().id, "0gxyHStUsqpMadRV0Di1Qt");
        assert_eq!(s.album.unwrap().r#ref.unwrap().kind, RefKind::Album);
        let a = card(RefKind::Album, r.albums.into_iter().next().unwrap()).unwrap();
        assert_eq!(a.subtitle, "Rick Astley • 1987");
        assert_eq!(card(RefKind::Playlist, r.playlists.into_iter().next().unwrap()).unwrap().subtitle, "martin");
    }
}
