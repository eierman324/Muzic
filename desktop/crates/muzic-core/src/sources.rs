//! Manage and query sources – port of `web/sources.js`.
//!
//! All responses are converted to the internal format (`model`) and merged
//! across sources (duplicate songs become one entry with several
//! locations = `alts`).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures::future::{join_all, select_ok};
use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use tokio::sync::watch;

use crate::api::*;
use crate::backend::Backend;
use crate::matching::{bucket_key, same_track};
use crate::model::*;
use crate::store::Store;
use crate::Error;

const KEY_SOURCES: &str = "sources";
const KEY_MODE: &str = "sourceMode";

/// Central interface to all sources. Cheap to clone.
#[derive(Clone)]
pub struct Muzic {
    inner: Arc<Inner>,
}

struct Inner {
    http: reqwest::Client,
    store: Arc<Store>,
    sources: RwLock<Vec<SourceConfig>>,
    mode: RwLock<Mode>,
    status: RwLock<HashMap<String, SourceStatus>>,
    changed: watch::Sender<u64>,
    backend: Backend,
    sync: crate::sync::SyncState,
    /// Fixed address at a source index → where that source runs now
    live: Mutex<HashMap<String, String>>,
}

fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>().replace('+', "%20")
}

/// Validates and normalizes a source address entered by the user.
/// Unlike in the browser, `http://` sources are allowed too (e.g. on the home network).
pub fn normalize_url(input: &str) -> Result<String, Error> {
    let s = input.trim();
    if s.is_empty() {
        return Err(Error::Invalid("Please enter an address".into()));
    }
    let lower = s.to_ascii_lowercase();
    let with_scheme = if lower.starts_with("http://") || lower.starts_with("https://") { s.to_string() } else { format!("https://{s}") };
    let mut u = url::Url::parse(&with_scheme).map_err(|_| Error::Invalid("Invalid address".into()))?;
    if u.host_str().is_none_or(|h| h.ends_with(".onion")) {
        return Err(Error::Invalid(".onion sources are not supported".into()));
    }
    if !u.path().ends_with('/') {
        let p = format!("{}/", u.path());
        u.set_path(&p);
    }
    u.set_query(None);
    u.set_fragment(None);
    Ok(u.to_string())
}

/// A fixed address at a source index (`…/user/<user>/<source>/`, docs/BACKEND-API.md), which redirects
/// to where a source hosted on a device runs now.
fn is_indexed(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| matches!(u.path().split('/').collect::<Vec<_>>()[..], ["", "user", a, b, ""] if !a.is_empty() && !b.is_empty()))
}

/// Our own sources moved from muzic-*.eierman.cc to source.muzic.stream/* (Dec 2026).
fn moved_url(url: &str) -> Option<String> {
    let name = url.strip_prefix("https://muzic-")?.strip_suffix(".eierman.cc/")?;
    ["wikimedia", "musopen", "audius"].contains(&name).then(|| format!("https://source.muzic.stream/{name}/"))
}

fn new_id() -> String {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("s{:x}", (n ^ (n >> 24)) & 0xff_ffff)
}

fn clean_short(v: Option<&str>) -> Option<String> {
    v.map(str::trim).filter(|s| !s.is_empty()).map(|s| s.chars().take(6).collect())
}

fn truncate(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// A request to check a source with (the password too, except via `muzic.json`): sources that do not play may lack `/search`.
fn probe(src: &SourceConfig) -> &'static str {
    match () {
        _ if src.has("search") => "search?q=a",
        _ if src.has("home") => "home",
        _ => "muzic.json",
    }
}

fn quality_score(f: &Format) -> f64 {
    match f.codec.as_deref() {
        Some("flac") | Some("alac") => 10_000.0,
        c => {
            let factor = match c {
                Some("opus") => 1.4,
                Some("vorbis") => 1.2,
                Some("aac") => 1.15,
                _ => 1.0,
            };
            f.bitrate.unwrap_or(128.0) * factor
        }
    }
}

/// Merges songs from several sources (order = source ranking).
pub fn merge_tracks(tracks: impl IntoIterator<Item = Song>) -> Vec<Song> {
    let mut out: Vec<Song> = Vec::new();
    let mut buckets: HashMap<String, Vec<usize>> = HashMap::new();
    for t in tracks {
        let k = bucket_key(&t);
        let mut cands: Vec<usize> = buckets.get(&k).cloned().unwrap_or_default();
        if t.isrc.is_some() || t.yt_id.is_some() {
            cands.extend(out.iter().enumerate().filter_map(|(i, o)| {
                let hit = (t.isrc.is_some() && o.isrc == t.isrc) || (t.yt_id.is_some() && o.yt_id == t.yt_id);
                hit.then_some(i)
            }));
        }
        if let Some(&i) = cands.iter().find(|&&i| same_track(&out[i], &t)) {
            let hit = &mut out[i];
            for a in t.alts {
                if !hit.alts.iter().any(|x| x.src == a.src) {
                    hit.alts.push(a);
                }
            }
            hit.isrc = hit.isrc.take().or(t.isrc);
            hit.yt_id = hit.yt_id.take().or(t.yt_id);
            hit.thumb = hit.thumb.take().or(t.thumb);
            hit.dur = hit.dur.or(t.dur);
            continue;
        }
        buckets.entry(k).or_default().push(out.len());
        out.push(t);
    }
    out
}

/// Albums/artists from several sources: drop duplicates (same type, title, first subtitle part).
fn merge_cards(items: Vec<Card>) -> Vec<Card> {
    let mut seen = HashSet::new();
    items
        .into_iter()
        .filter(|c| {
            let first = c.subtitle.split(" • ").next().unwrap_or("");
            let k = format!("{:?}|{}|{}", c.r#ref.kind, crate::matching::norm(&c.title), crate::matching::norm(first));
            seen.insert(k)
        })
        .collect()
}

/// Where a source has a song, its cover there and the ISRC the song was missing.
type Hit = (Alt, Option<String>, Option<String>);

/// How long an exclusive stream needs to start, for "fastest source".
const EXCLUSIVE_START: Duration = Duration::from_secs(6);

fn cover_key(link: &str) -> String {
    format!("cover|{link}")
}

fn lookup_key(src: &str, t: &Song) -> String {
    // "v2": older entries have no cover
    format!(
        "v2|{src}|{}|{}|{}|{}",
        bucket_key(t),
        t.dur.map(|d| d.to_string()).unwrap_or_default(),
        t.isrc.as_deref().unwrap_or(""),
        t.yt_id.as_deref().unwrap_or("")
    )
}

/// Result of a query across all sources: errors are collected instead of aborting.
#[derive(Debug, Default)]
pub struct Fanout<T> {
    pub value: T,
    pub errors: Vec<Error>,
    pub asked: usize,
}

impl Muzic {
    /// With storage in the default data folder.
    pub fn open_default() -> Result<Muzic, Error> {
        let dir = Store::default_dir().ok_or_else(|| Error::Store("No data folder found".into()))?;
        Ok(Muzic::new(Arc::new(Store::open(&dir.join("muzic.db"))?)))
    }

    pub fn new(store: Arc<Store>) -> Muzic {
        let http = reqwest::Client::builder()
            .user_agent(concat!("MuzicStream-Desktop/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(8))
            .pool_idle_timeout(Duration::from_secs(30))
            .build()
            .expect("HTTP client");
        let mut sources: Vec<SourceConfig> = store.get(KEY_SOURCES).unwrap_or_default();
        let mut moved = false;
        for s in &mut sources {
            if let Some(u) = moved_url(&s.url) {
                s.url = u;
                moved = true;
            }
        }
        if moved && let Err(e) = store.set(KEY_SOURCES, &sources) {
            eprintln!("Saving sources failed: {e}");
        }
        // Songs saved before the song format get their song ID (docs/SONG-FORMAT.md)
        if let Err(e) = store.migrate_keys(|s| crate::library::upgrade(s, &sources)) {
            eprintln!("Updating saved songs failed: {e}");
        }
        let mode: Mode = store.get(KEY_MODE).unwrap_or_default();
        let (changed, _) = watch::channel(0);
        Muzic {
            inner: Arc::new(Inner {
                backend: Backend::new(http.clone(), store.clone()),
                http,
                store,
                sources: RwLock::new(sources),
                mode: RwLock::new(mode),
                status: RwLock::new(HashMap::new()),
                changed,
                sync: Default::default(),
                live: Default::default(),
            }),
        }
    }

    pub fn store(&self) -> &Arc<Store> {
        &self.inner.store
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.inner.http
    }

    /// Backend for accounts and sync (docs/BACKEND-API.md).
    pub fn backend(&self) -> &Backend {
        &self.inner.backend
    }

    pub(crate) fn sync_state(&self) -> &crate::sync::SyncState {
        &self.inner.sync
    }

    /// Reports every change to sources or mode, and library changes from the sync.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.inner.changed.subscribe()
    }

    pub(crate) fn notify(&self) {
        self.inner.changed.send_modify(|v| *v += 1);
    }

    fn save(&self) {
        let list = self.all();
        if let Err(e) = self.inner.store.set(KEY_SOURCES, &list) {
            eprintln!("Saving sources failed: {e}");
        }
        self.notify();
    }

    // ---------- State ----------

    pub fn all(&self) -> Vec<SourceConfig> {
        self.inner.sources.read().unwrap().clone()
    }

    pub fn active(&self) -> Vec<SourceConfig> {
        self.inner.sources.read().unwrap().iter().filter(|s| s.enabled).cloned().collect()
    }

    /// Active sources that play (not `"play": false`).
    fn playing(&self) -> Vec<SourceConfig> {
        self.active().into_iter().filter(|s| s.play).collect()
    }

    pub fn by_id(&self, id: &str) -> Option<SourceConfig> {
        self.inner.sources.read().unwrap().iter().find(|s| s.id == id).cloned()
    }

    pub fn has(&self, feature: &str) -> bool {
        self.inner.sources.read().unwrap().iter().any(|s| s.enabled && s.has(feature))
    }

    pub fn rank_of(&self, id: &str) -> usize {
        self.inner.sources.read().unwrap().iter().position(|s| s.id == id).unwrap_or(usize::MAX)
    }

    pub fn status(&self, id: &str) -> Option<SourceStatus> {
        self.inner.status.read().unwrap().get(id).cloned()
    }

    pub fn mode(&self) -> Mode {
        *self.inner.mode.read().unwrap()
    }

    pub fn set_mode(&self, m: Mode) {
        *self.inner.mode.write().unwrap() = m;
        let _ = self.inner.store.set(KEY_MODE, &m);
        self.notify();
    }

    // ---------- HTTP ----------

    /// Where `src` runs now. Redirects to another host drop the password header, so for a fixed
    /// address at a source index the redirect target of `muzic.json` is looked up and kept.
    async fn base_of(&self, src: &SourceConfig, fresh: bool) -> Result<String, Error> {
        if !is_indexed(&src.url) {
            return Ok(src.url.clone());
        }
        if !fresh && let Some(u) = self.inner.live.lock().unwrap().get(&src.url) {
            return Ok(u.clone());
        }
        let resp = self.inner.http.get(format!("{}muzic.json", src.url)).timeout(Duration::from_secs(10)).send().await.map_err(|e| {
            Error::source(src, 0, if e.is_timeout() { "timed out" } else { "unreachable" })
        })?;
        let status = resp.status().as_u16();
        if !resp.status().is_success() {
            let msg = resp.json::<ErrorBody>().await.ok().and_then(|b| b.error).unwrap_or_else(|| format!("HTTP {status}"));
            return Err(Error::source(src, status, &msg));
        }
        let base = resp.url().join(".").map_err(|_| Error::source(src, status, "invalid address"))?.to_string();
        self.inner.live.lock().unwrap().insert(src.url.clone(), base.clone());
        Ok(base)
    }

    async fn call<T: DeserializeOwned>(
        &self,
        src: &SourceConfig,
        path: &str,
        method: Method,
        body: Option<serde_json::Value>,
        timeout: Duration,
    ) -> Result<T, Error> {
        let base = self.base_of(src, false).await?;
        let res = self.call_at(src, &base, path, method.clone(), body.clone(), timeout).await;
        // The source moved (new tunnel after a restart): look it up again
        if base != src.url && matches!(res, Err(Error::Source { status: 0 | 502 | 530, .. })) {
            let base = self.base_of(src, true).await?;
            return self.call_at(src, &base, path, method, body, timeout).await;
        }
        res
    }

    async fn call_at<T: DeserializeOwned>(
        &self,
        src: &SourceConfig,
        base: &str,
        path: &str,
        method: Method,
        body: Option<serde_json::Value>,
        timeout: Duration,
    ) -> Result<T, Error> {
        let url = url::Url::parse(base)
            .and_then(|b| b.join(path.trim_start_matches('/')))
            .map_err(|_| Error::source(src, 0, "invalid address"))?;
        let mut req = self.inner.http.request(method, url).timeout(timeout);
        if let Some(pw) = src.password.as_deref().filter(|p| !p.is_empty()) {
            req = req.bearer_auth(pw);
        }
        if let Some(b) = body {
            req = req.json(&b);
        }
        let resp = req.send().await.map_err(|e| {
            Error::source(src, 0, if e.is_timeout() { "timed out" } else { "unreachable" })
        })?;
        let status = resp.status();
        let bytes = resp.bytes().await.map_err(|_| Error::source(src, status.as_u16(), "response interrupted"))?;
        if !status.is_success() {
            let msg = serde_json::from_slice::<ErrorBody>(&bytes)
                .ok()
                .and_then(|b| b.error)
                .unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
            return Err(Error::source(src, status.as_u16(), &msg));
        }
        serde_json::from_slice(&bytes).map_err(|_| Error::source(src, status.as_u16(), "invalid response"))
    }

    async fn get<T: DeserializeOwned>(&self, src: &SourceConfig, path: &str, timeout: Duration) -> Result<T, Error> {
        self.call(src, path, Method::GET, None, timeout).await
    }

    // ---------- Managing sources ----------

    /// Loads the manifest at an address and checks whether a MuzicStream source answers there.
    pub async fn inspect(&self, url: &str) -> Result<(String, Manifest), Error> {
        let u = normalize_url(url)?;
        let resp = self
            .inner
            .http
            .get(format!("{u}muzic.json"))
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .map_err(|_| Error::Invalid("No MuzicStream source answers at this address".into()))?;
        let m: Manifest = resp
            .json()
            .await
            .map_err(|_| Error::Invalid("This is not a MuzicStream source (muzic.json is missing or invalid)".into()))?;
        match m.version() {
            Some(1) => {}
            Some(v) => return Err(Error::Invalid(format!("Source uses version {v}, only 1 is supported"))),
            None => return Err(Error::Invalid("This is not a MuzicStream source (muzic.json is missing or invalid)".into())),
        }
        if m.play != Some(false) && !m.features.iter().any(|f| f == "search") {
            return Err(Error::Invalid("The source does not offer search".into()));
        }
        Ok((u, m))
    }

    /// Adds a source. If it needs a password and none is given, returns `Error::NeedsPassword`.
    pub async fn add(&self, url: &str, password: Option<&str>) -> Result<SourceConfig, Error> {
        let (u, m) = self.inspect(url).await?;
        if self.all().iter().any(|s| s.url == u) {
            return Err(Error::Invalid("This source has already been added".into()));
        }
        let host = url::Url::parse(&u).ok().and_then(|x| x.host_str().map(str::to_string)).unwrap_or_default();
        let password = password.map(str::to_string).filter(|p| !p.is_empty());
        let src = SourceConfig {
            id: new_id(),
            url: u,
            name: truncate(m.name.as_deref().filter(|n| !n.is_empty()).unwrap_or(&host), 60),
            short: clean_short(m.short.as_deref()),
            description: m.description.as_deref().map(|d| truncate(d, 200)),
            contact: m.contact.clone(),
            auth: if m.auth.as_deref() == Some("password") { Auth::Password } else { Auth::None },
            password,
            enabled: true,
            features: m.features.clone(),
            formats: m.formats.iter().take(5).cloned().collect(),
            play: m.play != Some(false),
            import_file: m.import_file.as_ref().and_then(|i| i.clean()),
        };
        if src.auth == Auth::Password {
            if src.password.is_none() {
                return Err(Error::NeedsPassword("This source needs a password".into()));
            }
            if let Err(Error::Source { status: 401, .. }) = self.get::<serde_json::Value>(&src, probe(&src), Duration::from_secs(10)).await {
                return Err(Error::NeedsPassword("Wrong password".into()));
            }
        }
        self.inner.sources.write().unwrap().push(src.clone());
        self.save();
        Ok(src)
    }

    pub fn remove(&self, id: &str) {
        self.inner.sources.write().unwrap().retain(|s| s.id != id);
        self.save();
    }

    /// Changes a source (e.g. enable, password, name).
    pub fn update(&self, id: &str, f: impl FnOnce(&mut SourceConfig)) {
        if let Some(s) = self.inner.sources.write().unwrap().iter_mut().find(|s| s.id == id) {
            f(s);
        }
        self.save();
    }

    /// New order from a list of IDs (drag & drop).
    pub fn reorder(&self, ids: &[String]) {
        let pos: HashMap<&str, usize> = ids.iter().enumerate().map(|(i, id)| (id.as_str(), i)).collect();
        self.inner.sources.write().unwrap().sort_by_key(|s| pos.get(s.id.as_str()).copied().unwrap_or(usize::MAX));
        self.save();
    }

    pub fn move_to(&self, id: &str, to: usize) {
        {
            let mut list = self.inner.sources.write().unwrap();
            let Some(i) = list.iter().position(|s| s.id == id) else { return };
            let s = list.remove(i);
            let to = to.min(list.len());
            list.insert(to, s);
        }
        self.save();
    }

    /// Reloads the manifest. `true` if something changed.
    pub async fn refresh_manifest(&self, id: &str) -> bool {
        let Some(src) = self.by_id(id) else { return false };
        let Ok(m) = self.get::<Manifest>(&src, "muzic.json", Duration::from_secs(10)).await else { return false };
        if m.version() != Some(1) {
            return false;
        }
        let mut changed = false;
        if let Some(s) = self.inner.sources.write().unwrap().iter_mut().find(|s| s.id == id) {
            let before = (s.name.clone(), s.short.clone(), s.formats.clone(), s.contact.clone(), s.play, s.import_file.clone());
            if let Some(n) = m.name.as_deref().filter(|n| !n.is_empty()) {
                s.name = truncate(n, 60);
            }
            s.short = clean_short(m.short.as_deref());
            if !m.formats.is_empty() {
                s.formats = m.formats.iter().take(5).cloned().collect();
            }
            if m.contact.is_some() {
                s.contact = m.contact.clone();
            }
            s.play = m.play != Some(false);
            s.import_file = m.import_file.as_ref().and_then(|i| i.clean());
            changed = before != (s.name.clone(), s.short.clone(), s.formats.clone(), s.contact.clone(), s.play, s.import_file.clone());
        }
        if changed {
            self.save();
        }
        changed
    }

    /// Checks reachability and password, measures the response time.
    pub async fn check(&self, id: &str) -> Option<SourceStatus> {
        let src = self.by_id(id)?;
        let t0 = Instant::now();
        let (_, res) = tokio::join!(
            self.refresh_manifest(id),
            self.get::<serde_json::Value>(&src, probe(&src), Duration::from_secs(10))
        );
        let st = match res {
            Ok(_) => SourceStatus::Ok { ms: t0.elapsed().as_millis() as u64 },
            Err(Error::Source { status: 401, .. }) => SourceStatus::Failed("Wrong password".into()),
            Err(Error::Source { message, .. }) => SourceStatus::Failed(message),
            Err(e) => SourceStatus::Failed(e.to_string()),
        };
        self.inner.status.write().unwrap().insert(id.to_string(), st.clone());
        self.notify();
        Some(st)
    }

    // ---------- Data for the pages ----------

    /// Query all active sources with `feature` in parallel.
    async fn fanout<T, F, Fut>(&self, feature: &str, f: F) -> (Vec<(SourceConfig, T)>, Vec<Error>, usize)
    where
        F: Fn(SourceConfig) -> Fut,
        Fut: std::future::Future<Output = Result<T, Error>>,
    {
        let srcs: Vec<SourceConfig> = self.active().into_iter().filter(|s| s.has(feature)).collect();
        let asked = srcs.len();
        let res = join_all(srcs.iter().cloned().map(&f)).await;
        let mut ok = Vec::new();
        let mut errors = Vec::new();
        for (src, r) in srcs.into_iter().zip(res) {
            match r {
                Ok(v) => ok.push((src, v)),
                Err(e) => errors.push(e),
            }
        }
        (ok, errors, asked)
    }

    pub async fn home(&self) -> Fanout<Vec<Section>> {
        let (ok, errors, asked) = self
            .fanout("home", |s| async move { self.get::<SectionsResponse>(&s, "home", Duration::from_secs(15)).await })
            .await;
        let mut sections = Vec::new();
        for (src, data) in ok {
            for sec in data.sections {
                let items: Vec<Item> = sec.items.iter().filter_map(|x| Item::from_raw(&src, x)).collect();
                if !items.is_empty() {
                    sections.push(Section::from_items(sec.title.unwrap_or_default(), items, Some(src.id.clone())));
                }
            }
        }
        // Carousels first, then song lists; the sort is stable, so each group keeps its order.
        sections.sort_by_key(|s| s.layout == Layout::List);
        Fanout { value: sections, errors, asked }
    }

    pub async fn search(&self, q: &str) -> Fanout<Vec<Section>> {
        let path = format!("search?q={}", enc(q));
        let (ok, errors, asked) = self
            .fanout("search", |s| {
                let path = path.clone();
                async move { self.get::<SearchResponse>(&s, &path, Duration::from_secs(15)).await }
            })
            .await;
        let tracks = merge_tracks(ok.iter().flat_map(|(src, d)| d.tracks.iter().filter_map(|t| Song::from_raw(src, t))));
        let cards = |pick: fn(&SearchResponse) -> &Vec<RawItem>, kind: &'static str| -> Vec<Card> {
            ok.iter()
                .flat_map(|(src, d)| {
                    pick(d).iter().filter_map(move |x| {
                        let x = RawItem { kind: Some(kind.into()), ..x.clone() };
                        match Item::from_raw(src, &x)? {
                            Item::Card(c) => Some(c),
                            Item::Song(_) => None,
                        }
                    })
                })
                .collect()
        };
        let (artists, albums, playlists) = (merge_cards(cards(|d| &d.artists, "artist")), merge_cards(cards(|d| &d.albums, "album")), cards(|d| &d.playlists, "playlist"));

        let mut sections = Vec::new();
        if !tracks.is_empty() {
            sections.push(Section { title: "Songs".into(), layout: Layout::List, items: tracks.into_iter().map(Item::Song).collect(), src: None });
        }
        for (title, list) in [("Artists", artists), ("Albums", albums), ("Playlists", playlists)] {
            if !list.is_empty() {
                sections.push(Section { title: title.into(), layout: Layout::Carousel, items: list.into_iter().map(Item::Card).collect(), src: None });
            }
        }
        Fanout { value: sections, errors, asked }
    }

    /// Search suggestions from the first active source that supports them.
    pub async fn suggest(&self, q: &str) -> Vec<String> {
        let Some(src) = self.active().into_iter().find(|s| s.has("suggest")) else { return Vec::new() };
        self.get::<SuggestResponse>(&src, &format!("suggest?q={}", enc(q)), Duration::from_secs(4))
            .await
            .map(|r| r.suggestions.into_iter().take(8).collect())
            .unwrap_or_default()
    }

    pub async fn browse(&self, r: &Ref) -> Result<BrowsePage, Error> {
        let src = self.by_id(&r.src).ok_or_else(|| Error::Invalid("This source is no longer added".into()))?;
        if !src.enabled {
            return Err(Error::Invalid(format!("The source “{}” is disabled", src.name)));
        }
        if !src.has(r.kind.as_str()) {
            let what = match r.kind {
                RefKind::Album => "albums",
                RefKind::Artist => "artist pages",
                RefKind::Playlist => "playlists",
            };
            return Err(Error::Invalid(format!("“{}” does not offer {what}", src.name)));
        }
        let d: BrowseResponse = self.get(&src, &format!("{}/{}", r.kind.as_str(), enc(&r.id)), Duration::from_secs(15)).await?;
        let tracks: Vec<Item> = d.tracks.iter().filter_map(|t| Song::from_raw(&src, t)).map(Item::Song).collect();
        let n = tracks.len();
        let count = if n > 0 { format!("{n} {}", if n == 1 { "track" } else { "tracks" }) } else { String::new() };
        let join = |parts: Vec<String>| parts.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" • ");
        let page = match r.kind {
            RefKind::Album => {
                let a = d.album.unwrap_or_default();
                BrowsePage {
                    kind: r.kind,
                    src: src.id.clone(),
                    header: BrowseHeader {
                        title: a.title.unwrap_or_default(),
                        artists: a
                            .artists
                            .iter()
                            .filter_map(|x| {
                                Some(Link {
                                    name: x.name.clone()?,
                                    r#ref: x.id.clone().map(|id| Ref { kind: RefKind::Artist, src: src.id.clone(), id }),
                                })
                            })
                            .collect(),
                        subtitle: join(vec!["Album".into(), a.year.map(|y| (y as i64).to_string()).unwrap_or_default(), count]),
                        thumb: a.cover,
                    },
                    sections: vec![Section { title: String::new(), layout: Layout::List, items: tracks, src: Some(src.id.clone()) }],
                }
            }
            RefKind::Playlist => {
                let p = d.playlist.unwrap_or_default();
                BrowsePage {
                    kind: r.kind,
                    src: src.id.clone(),
                    header: BrowseHeader {
                        title: p.title.unwrap_or_default(),
                        artists: vec![],
                        subtitle: join(vec![p.subtitle.unwrap_or_default(), count]),
                        thumb: p.cover,
                    },
                    sections: vec![Section { title: String::new(), layout: Layout::List, items: tracks, src: Some(src.id.clone()) }],
                }
            }
            RefKind::Artist => {
                let ar = d.artist.unwrap_or_default();
                let sections = d
                    .sections
                    .into_iter()
                    .map(|sec| {
                        let items = sec.items.iter().filter_map(|x| Item::from_raw(&src, x)).collect();
                        Section::from_items(sec.title.unwrap_or_default(), items, Some(src.id.clone()))
                    })
                    .filter(|s| !s.items.is_empty())
                    .collect();
                BrowsePage {
                    kind: r.kind,
                    src: src.id.clone(),
                    header: BrowseHeader { title: ar.name.unwrap_or_default(), subtitle: String::new(), artists: vec![], thumb: ar.cover },
                    sections,
                }
            }
        };
        Ok(page)
    }

    /// Similar songs (“radio”) from the first source that has the song and supports radio.
    pub async fn radio(&self, song: &Song) -> Vec<Song> {
        for a in &song.alts {
            let Some(src) = self.by_id(&a.src).filter(|s| s.enabled && s.has("radio")) else { continue };
            if let Ok(r) = self.get::<TracksResponse>(&src, &format!("radio/{}", enc(&a.id)), Duration::from_secs(15)).await {
                return merge_tracks(r.tracks.iter().filter_map(|t| Song::from_raw(&src, t)));
            }
        }
        Vec::new()
    }

    /// The `n`-th lyrics of a song from the highest-ranked active source that has them (`None`: none has).
    pub async fn lyrics(&self, song: &Song, n: u32) -> Result<Option<Lyrics>, Error> {
        let mut q = format!("lyrics?title={}&artist={}", enc(&song.title), enc(song.artists.first().map(|a| a.name.as_str()).unwrap_or("")));
        if let Some(a) = &song.album {
            q += &format!("&album={}", enc(&a.name));
        }
        if let Some(d) = song.dur {
            q += &format!("&dur={}", d.round());
        }
        if let Some(i) = &song.isrc {
            q += &format!("&isrc={}", enc(i));
        }
        if !song.link.is_empty() {
            q += &format!("&link={}", enc(&song.link));
        }
        q += &format!("&n={n}");
        let (mut last, mut missing) = (None, false);
        for src in self.active().into_iter().filter(|s| s.has("lyrics")) {
            match self.get::<Lyrics>(&src, &q, Duration::from_secs(20)).await {
                Ok(l) => return Ok(Some(l)),
                Err(Error::Source { status: 404, .. }) => missing = true,
                Err(e) => last = Some(e),
            }
        }
        match last {
            Some(e) if !missing => Err(e),
            _ => Ok(None),
        }
    }

    /// Songs behind a link: the answer of the highest-ranked active source with `import` that understands it.
    pub async fn import(&self, link: &str) -> Result<Imported, Error> {
        let path = format!("import?link={}", enc(link));
        let (ok, errors, asked) = self
            .fanout("import", |s| {
                let path = path.clone();
                async move { self.get::<ImportResponse>(&s, &path, Duration::from_secs(30)).await }
            })
            .await;
        let Some((src, r)) = ok.into_iter().next() else {
            return Err(match errors.into_iter().find(|e| !matches!(e, Error::Source { status: 404, .. })) {
                _ if asked == 0 => Error::Invalid("No source can import links".into()),
                Some(e) => e,
                None => Error::Invalid("Nothing found behind this link".into()),
            });
        };
        Ok(Imported {
            name: r.title.unwrap_or_default(),
            thumb: r.cover.filter(|c| !c.is_empty()),
            url: link.to_string(),
            songs: r.tracks.iter().filter_map(|t| Song::from_raw(&src, t)).collect(),
            truncated: r.truncated,
        })
    }

    /// The song for each item of a list file: found with `lookup` of the sources that do not play,
    /// then of the playing ones; `None` where no source has it.
    pub async fn match_items(&self, items: &[crate::listfile::ImportItem]) -> Vec<Option<Song>> {
        let want: Vec<Song> = items
            .iter()
            .map(|i| Song {
                key: String::new(),
                link: i.link.as_deref().and_then(crate::songid::normalize_link).unwrap_or_default(),
                title: i.title.clone(),
                artists: vec![Link { name: i.artist.clone(), r#ref: None }],
                album: i.album.clone().map(|name| Link { name, r#ref: None }),
                dur: i.dur,
                thumb: None,
                explicit: false,
                isrc: i.isrc.clone(),
                yt_id: None,
                alts: Vec::new(),
            })
            .collect();
        let mut out: Vec<Option<Song>> = vec![None; items.len()];
        let (data, playing): (Vec<_>, Vec<_>) = self.active().into_iter().partition(|s| !s.play);
        for src in data.into_iter().filter(|s| s.has("lookup")).chain(playing) {
            let todo: Vec<usize> = (0..out.len()).filter(|&i| out[i].is_none()).collect();
            if todo.is_empty() {
                break;
            }
            let q: Vec<Song> = todo.iter().map(|&i| want[i].clone()).collect();
            let Ok(res) = self.lookup_in(&src, &q).await else { continue };
            for (i, r) in todo.into_iter().zip(res) {
                out[i] = r.and_then(|x| Song::from_raw(&src, &x));
            }
        }
        out
    }

    // ---------- Locations in other sources ----------

    async fn lookup_in(&self, src: &SourceConfig, items: &[Song]) -> Result<Vec<Option<RawItem>>, Error> {
        if src.has("lookup") {
            let want: Vec<LookupQuery> = items
                .iter()
                .map(|t| LookupQuery {
                    title: t.title.clone(),
                    artists: t.artists.iter().map(|a| a.name.clone()).collect(),
                    duration: t.dur,
                    isrc: t.isrc.clone(),
                    yt_id: t.yt_id.clone(),
                    link: Some(t.link.clone()).filter(|l| !l.is_empty()),
                    // A song on screen without a cover: the source may spend a request on it
                    want_cover: t.thumb.is_none(),
                })
                .collect();
            let mut out = Vec::with_capacity(want.len());
            for chunk in want.chunks(25) {
                let r: LookupResponse = self
                    .call(src, "lookup", Method::POST, Some(serde_json::json!({ "tracks": chunk })), Duration::from_secs(12))
                    .await?;
                let mut res: Vec<Option<RawItem>> =
                    r.results.into_iter().map(|v| v.and_then(|v| serde_json::from_value(v).ok())).collect();
                res.resize(chunk.len(), None);
                out.extend(res);
            }
            return Ok(out);
        }
        // Without lookup: search one by one
        Ok(join_all(items.iter().map(|t| async move {
            let q = format!("{} {}", t.title, t.artists.first().map(|a| a.name.as_str()).unwrap_or(""));
            match self.get::<SearchResponse>(src, &format!("search?q={}", enc(q.trim())), Duration::from_secs(8)).await {
                Ok(r) => r.tracks.into_iter().find(|x| same_track(x, t)),
                Err(_) => None,
            }
        }))
        .await)
    }

    /// A looked-up cover from the database cache (`Some(None)` = the source has none).
    fn cached_cover(&self, link: &str) -> Option<Option<String>> {
        serde_json::from_str(&self.inner.store.cache_get(&cover_key(link))?).ok()
    }

    /// A looked-up location from the database cache (`Some(None)` = the source does not have the song).
    fn cached(&self, key: &str) -> Option<Option<Hit>> {
        serde_json::from_str(&self.inner.store.cache_get(key)?).ok()
    }

    /// Adds the songs' locations in all playing sources not searched yet.
    /// If a source takes longer than `timeout`, its result is still
    /// remembered for later.
    pub async fn resolve_alts(&self, items: &mut [Song], timeout: Duration) {
        let mut jobs = Vec::new();
        for src in self.playing() {
            let todo: Vec<Song> = items.iter().filter(|t| !t.alts.iter().any(|a| a.src == src.id) && self.cached(&lookup_key(&src.id, t)).is_none()).cloned().collect();
            if todo.is_empty() {
                continue;
            }
            let me = self.clone();
            jobs.push(tokio::spawn(async move {
                if let Ok(res) = me.lookup_in(&src, &todo).await {
                    let rows: Vec<(String, String)> = todo
                        .iter()
                        .zip(res)
                        .map(|(t, r)| {
                            let hit: Option<Hit> = r.and_then(|x| {
                                // The match knows the ISRC the song lacks; only if it is clearly the same song
                                let isrc = x.isrc.clone().filter(|i| !i.is_empty() && t.isrc.is_none() && same_track(&x, t));
                                let cover = x.cover.filter(|c| !c.is_empty());
                                x.id.map(|id| (Alt { src: src.id.clone(), id }, cover, isrc))
                            });
                            (lookup_key(&src.id, t), serde_json::to_string(&hit).unwrap_or_else(|_| "null".into()))
                        })
                        .collect();
                    me.inner.store.cache_put(&rows);
                }
                // Source unreachable: remember nothing, try again later
            }));
        }
        // Covers: songs without one are asked of the sources that only provide data (a catalog), once per link
        for src in self.active().into_iter().filter(|s| !s.play && s.has("lookup")) {
            let todo: Vec<Song> = items.iter().filter(|t| t.thumb.is_none() && !t.link.is_empty() && self.cached_cover(&t.link).is_none()).cloned().collect();
            if todo.is_empty() {
                continue;
            }
            let me = self.clone();
            jobs.push(tokio::spawn(async move {
                if let Ok(res) = me.lookup_in(&src, &todo).await {
                    let rows: Vec<(String, String)> = todo
                        .iter()
                        .zip(res)
                        .map(|(t, r)| (cover_key(&t.link), serde_json::to_string(&r.and_then(|x| x.cover).filter(|c| !c.is_empty())).unwrap_or_else(|_| "null".into())))
                        .collect();
                    me.inner.store.cache_put(&rows);
                }
            }));
        }
        let _ = tokio::time::timeout(timeout, join_all(jobs)).await;

        let active = self.playing();
        for t in items.iter_mut() {
            // Set after all sources: the ISRC is part of the cache key
            let mut found = None;
            for src in &active {
                if let Some(Some((alt, cover, isrc))) = self.cached(&lookup_key(&src.id, t)) {
                    found = found.or(isrc);
                    if !t.alts.iter().any(|a| a.src == src.id) {
                        t.alts.push(alt);
                    }
                    // Songs without a cover (e.g. imported) take the best-ranked source's
                    if t.thumb.is_none() {
                        t.thumb = cover;
                    }
                }
            }
            t.isrc = t.isrc.take().or(found);
            if t.thumb.is_none() {
                t.thumb = self.cached_cover(&t.link).flatten();
            }
        }
        for t in items.iter_mut() {
            t.alts.sort_by_key(|a| self.rank_of(&a.src));
        }
    }

    /// Songs about to play: locations in advance, so playback starts without waiting.
    pub async fn prepare(&self, items: &mut [Song]) {
        self.resolve_alts(items, Duration::from_secs(15)).await;
    }

    /// `Some(true)` = available in an active source, `Some(false)` = definitely not, `None` = unknown.
    pub fn availability(&self, t: &Song) -> Option<bool> {
        let active = self.playing();
        if active.is_empty() {
            return Some(false);
        }
        if t.alts.iter().any(|a| active.iter().any(|s| s.id == a.src)) {
            return Some(true);
        }
        let mut asked_all = true;
        for s in &active {
            match self.cached(&lookup_key(&s.id, t)) {
                Some(Some(_)) => return Some(true),
                Some(None) => {}
                None => asked_all = false,
            }
        }
        asked_all.then_some(false)
    }

    // ---------- Playback ----------

    async fn stream_from(&self, alt: &Alt) -> Result<Stream, Error> {
        let src = self.by_id(&alt.src).ok_or_else(|| Error::Invalid("Source missing".into()))?;
        let s: StreamResponse = self
            .call(&src, &format!("stream/{}", enc(&alt.id)), Method::POST, Some(serde_json::json!({})), Duration::from_secs(20))
            .await?;
        let url = s.url.filter(|u| u.starts_with("https://") || u.starts_with("http://")).ok_or_else(|| Error::source(&src, 0, "returned no audio URL"))?;
        Ok(Stream {
            url,
            mime: s.mime,
            codec: s.codec,
            bitrate: s.bitrate,
            expires: s.expires,
            exclusive: s.exclusive,
            events: s.events.filter(|u| u.starts_with("https://") || u.starts_with("http://")),
            src: src.id.clone(),
            src_name: src.name.clone(),
            id: alt.id.clone(),
        })
    }

    /// Reads the server-sent events of a stream (`Stream::events`) and hands each one's data to `on`
    /// until `on` returns false or the source refuses. Events without data (the source's pings and ids) give `Null`,
    /// so the caller can end a connection it no longer needs.
    pub async fn stream_events(&self, url: &str, mut on: impl FnMut(serde_json::Value) -> bool) {
        // The source may end each answer (Cloudflare quick tunnels need that): reconnect with the last id
        let mut last_id = None::<String>;
        loop {
            let mut req = self.http().get(url).header("Accept", "text/event-stream");
            if let Some(id) = &last_id {
                req = req.header("Last-Event-ID", id);
            }
            let Ok(mut r) = req.send().await else { return };
            if !r.status().is_success() {
                return;
            }
            let mut buf = String::new();
            while let Ok(Some(chunk)) = r.chunk().await {
                buf.push_str(&String::from_utf8_lossy(&chunk));
                while let Some(end) = buf.find("

") {
                    let event: String = buf.drain(..end + 2).collect();
                    if let Some(id) = event.lines().find_map(|l| l.strip_prefix("id:")) {
                        last_id = Some(id.trim().to_string());
                    }
                    let data: String = event.lines().filter_map(|l| l.strip_prefix("data:")).map(str::trim).collect();
                    if !on(serde_json::from_str(&data).unwrap_or_default()) {
                        return;
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    /// Picks the source for a song and returns the audio URL.
    /// `only`: just this source (manual choice); `skip`: sources that already failed.
    pub async fn resolve(&self, song: &mut Song, only: Option<&str>, skip: &[String]) -> Result<Stream, Error> {
        let mode = self.mode();
        if only.is_none() {
            let t = if mode == Mode::Rank { 2500 } else { 4000 };
            self.resolve_alts(std::slice::from_mut(song), Duration::from_millis(t)).await;
        }
        let active = self.playing();
        let mut alts: Vec<Alt> = song
            .alts
            .iter()
            .filter(|a| active.iter().any(|s| s.id == a.src) && !skip.contains(&a.src))
            .filter(|a| only.is_none_or(|o| a.src == o))
            .cloned()
            .collect();
        if alts.is_empty() {
            return Err(Error::Invalid("Not available in any active source".into()));
        }

        if mode == Mode::Fast && only.is_none() && alts.len() > 1 {
            let races = alts.iter().map(|a| {
                Box::pin(async move {
                    let s = self.stream_from(a).await?;
                    // An exclusive stream answers the probe at once but starts its audio later (a few seconds)
                    if s.exclusive {
                        tokio::time::sleep(EXCLUSIVE_START).await;
                    }
                    // Who delivers audio bytes first?
                    let r = self
                        .inner
                        .http
                        .get(&s.url)
                        .header("Range", "bytes=0-1")
                        .timeout(Duration::from_secs(10))
                        .send()
                        .await
                        .map_err(|_| Error::Invalid("no audio".into()))?;
                    if !(r.status().is_success() || r.status() == StatusCode::PARTIAL_CONTENT) {
                        return Err(Error::Invalid("no audio".into()));
                    }
                    Ok::<_, Error>(s)
                })
            });
            if let Ok((s, _rest)) = select_ok(races).await {
                return Ok(s);
            }
            // all failed → try one after another below
        }

        if mode == Mode::Quality && only.is_none() && alts.len() > 1 {
            let infos = join_all(alts.iter().map(|a| async move {
                let Some(src) = self.by_id(&a.src) else { return (a.clone(), -1.0) };
                match self.get::<TrackResponse>(&src, &format!("track/{}", enc(&a.id)), Duration::from_secs(5)).await {
                    Ok(d) => (a.clone(), d.formats.iter().map(quality_score).fold(0.0, f64::max)),
                    Err(_) => (a.clone(), -1.0),
                }
            }))
            .await;
            let (mut good, bad): (Vec<_>, Vec<_>) = infos.into_iter().partition(|(_, s)| *s >= 0.0);
            good.sort_by(|(a, x), (b, y)| y.total_cmp(x).then(self.rank_of(&a.src).cmp(&self.rank_of(&b.src))));
            alts = good.into_iter().chain(bad).map(|(a, _)| a).collect();
        }

        let mut last = None;
        for a in &alts {
            match self.stream_from(a).await {
                Ok(s) => return Ok(s),
                Err(e) => last = Some(e),
            }
        }
        Err(last.unwrap_or_else(|| Error::Invalid("No source could deliver the song".into())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert!(is_indexed("https://source.muzic.stream/user/u1/abc123/"));
        assert!(!is_indexed("https://source.muzic.stream/audius/"));
        assert!(!is_indexed("https://source.muzic.stream/user/u1/"));
        assert_eq!(normalize_url("music.example.org").unwrap(), "https://music.example.org/");
        assert_eq!(normalize_url("https://example.org/muzic?x=1#y").unwrap(), "https://example.org/muzic/");
        assert_eq!(normalize_url("http://192.168.1.5:8090").unwrap(), "http://192.168.1.5:8090/");
        assert!(normalize_url("").is_err());
        assert!(normalize_url("abc.onion").is_err());
        assert_eq!(moved_url("https://muzic-audius.eierman.cc/").as_deref(), Some("https://source.muzic.stream/audius/"));
        assert_eq!(moved_url("https://muzic-other.eierman.cc/"), None);
        assert_eq!(moved_url("https://music.example.org/"), None);
    }

    fn song(src: &str, id: &str, title: &str, artist: &str, dur: f64, isrc: Option<&str>) -> Song {
        Song {
            key: format!("{src}~{id}"),
            link: String::new(),
            title: title.into(),
            artists: vec![Link { name: artist.into(), r#ref: None }],
            album: None,
            dur: Some(dur),
            thumb: None,
            explicit: false,
            isrc: isrc.map(Into::into),
            yt_id: None,
            alts: vec![Alt { src: src.into(), id: id.into() }],
        }
    }

    #[test]
    fn merging() {
        let merged = merge_tracks(vec![
            song("a", "1", "Around the World", "Daft Punk", 429.0, None),
            song("b", "x", "Around The World (Official Audio)", "Daft Punk", 430.0, Some("GBDUW0000059")),
            song("b", "y", "Other", "Someone", 100.0, None),
            song("c", "z", "Totally different title", "Other", 1.0, Some("GBDUW0000059")),
        ]);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].alts.iter().map(|a| a.src.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!(merged[0].isrc.as_deref(), Some("GBDUW0000059"));
    }

    #[test]
    fn quality() {
        let f = |c: &str, b| Format { codec: Some(c.into()), bitrate: Some(b), mime: None };
        assert!(quality_score(&f("flac", 900.0)) > quality_score(&f("opus", 256.0)));
        assert!(quality_score(&f("opus", 160.0)) > quality_score(&f("mp3", 192.0)));
    }
}
