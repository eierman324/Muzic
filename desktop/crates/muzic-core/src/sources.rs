//! Quellen verwalten und abfragen – Port von `web/sources.js`.
//!
//! Alle Antworten werden in das interne Format (`model`) umgewandelt und bei
//! mehreren Quellen zusammengeführt (doppelte Songs werden ein Eintrag mit
//! mehreren Fundstellen = `alts`).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures::future::{join_all, select_ok};
use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use tokio::sync::watch;

use crate::api::*;
use crate::matching::{bucket_key, same_track};
use crate::model::*;
use crate::store::Store;
use crate::Error;

const KEY_SOURCES: &str = "sources";
const KEY_MODE: &str = "sourceMode";

/// Zentrale Schnittstelle zu allen Quellen. Billig zu klonen.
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
    /// `quelle|bucket|dauer|id` → Fundstelle oder `None` (= sicher nicht vorhanden)
    lookup: Mutex<HashMap<String, Option<Alt>>>,
    changed: watch::Sender<u64>,
}

fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>().replace('+', "%20")
}

/// Prüft und vereinheitlicht eine eingegebene Quellen-Adresse.
/// Anders als im Browser sind auch `http://`-Quellen erlaubt (z. B. im Heimnetz).
pub fn normalize_url(input: &str) -> Result<String, Error> {
    let s = input.trim();
    if s.is_empty() {
        return Err(Error::Invalid("Bitte eine Adresse eingeben".into()));
    }
    let lower = s.to_ascii_lowercase();
    let with_scheme = if lower.starts_with("http://") || lower.starts_with("https://") { s.to_string() } else { format!("https://{s}") };
    let mut u = url::Url::parse(&with_scheme).map_err(|_| Error::Invalid("Ungültige Adresse".into()))?;
    if u.host_str().is_none_or(|h| h.ends_with(".onion")) {
        return Err(Error::Invalid(".onion-Quellen werden nicht unterstützt".into()));
    }
    if !u.path().ends_with('/') {
        let p = format!("{}/", u.path());
        u.set_path(&p);
    }
    u.set_query(None);
    u.set_fragment(None);
    Ok(u.to_string())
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

/// Führt Songs aus mehreren Quellen zusammen (Reihenfolge = Rangfolge der Quellen).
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

/// Alben/Künstler aus mehreren Quellen: Doppelte (gleicher Typ, Titel, erster Untertitel) entfernen.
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

fn lookup_key(src: &str, t: &Song) -> String {
    format!(
        "{src}|{}|{}|{}",
        bucket_key(t),
        t.dur.map(|d| d.to_string()).unwrap_or_default(),
        t.isrc.as_deref().or(t.yt_id.as_deref()).unwrap_or("")
    )
}

/// Ergebnis einer Abfrage über alle Quellen: Fehler werden gesammelt statt abzubrechen.
#[derive(Debug, Default)]
pub struct Fanout<T> {
    pub value: T,
    pub errors: Vec<Error>,
    pub asked: usize,
}

impl Muzic {
    /// Mit Speicher im Standard-Datenordner.
    pub fn open_default() -> Result<Muzic, Error> {
        let dir = Store::default_dir().ok_or_else(|| Error::Store("Kein Datenordner gefunden".into()))?;
        Ok(Muzic::new(Arc::new(Store::open(&dir.join("muzic.db"))?)))
    }

    pub fn new(store: Arc<Store>) -> Muzic {
        let http = reqwest::Client::builder()
            .user_agent(concat!("Muzic-Desktop/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(8))
            .pool_idle_timeout(Duration::from_secs(30))
            .build()
            .expect("HTTP-Client");
        let sources: Vec<SourceConfig> = store.get(KEY_SOURCES).unwrap_or_default();
        let mode: Mode = store.get(KEY_MODE).unwrap_or_default();
        let (changed, _) = watch::channel(0);
        Muzic {
            inner: Arc::new(Inner {
                http,
                store,
                sources: RwLock::new(sources),
                mode: RwLock::new(mode),
                status: RwLock::new(HashMap::new()),
                lookup: Mutex::new(HashMap::new()),
                changed,
            }),
        }
    }

    pub fn store(&self) -> &Arc<Store> {
        &self.inner.store
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.inner.http
    }

    /// Meldet jede Änderung an Quellen oder Modus.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.inner.changed.subscribe()
    }

    fn notify(&self) {
        self.inner.changed.send_modify(|v| *v += 1);
    }

    fn save(&self) {
        let list = self.all();
        if let Err(e) = self.inner.store.set(KEY_SOURCES, &list) {
            eprintln!("Quellen speichern fehlgeschlagen: {e}");
        }
        self.notify();
    }

    // ---------- Zustand ----------

    pub fn all(&self) -> Vec<SourceConfig> {
        self.inner.sources.read().unwrap().clone()
    }

    pub fn active(&self) -> Vec<SourceConfig> {
        self.inner.sources.read().unwrap().iter().filter(|s| s.enabled).cloned().collect()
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

    async fn call<T: DeserializeOwned>(
        &self,
        src: &SourceConfig,
        path: &str,
        method: Method,
        body: Option<serde_json::Value>,
        timeout: Duration,
    ) -> Result<T, Error> {
        let url = url::Url::parse(&src.url)
            .and_then(|b| b.join(path.trim_start_matches('/')))
            .map_err(|_| Error::source(src, 0, "ungültige Adresse"))?;
        let mut req = self.inner.http.request(method, url).timeout(timeout);
        if let Some(pw) = src.password.as_deref().filter(|p| !p.is_empty()) {
            req = req.bearer_auth(pw);
        }
        if let Some(b) = body {
            req = req.json(&b);
        }
        let resp = req.send().await.map_err(|e| {
            Error::source(src, 0, if e.is_timeout() { "Zeitüberschreitung" } else { "nicht erreichbar" })
        })?;
        let status = resp.status();
        let bytes = resp.bytes().await.map_err(|_| Error::source(src, status.as_u16(), "Antwort abgebrochen"))?;
        if !status.is_success() {
            let msg = serde_json::from_slice::<ErrorBody>(&bytes)
                .ok()
                .and_then(|b| b.error)
                .unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
            return Err(Error::source(src, status.as_u16(), &msg));
        }
        serde_json::from_slice(&bytes).map_err(|_| Error::source(src, status.as_u16(), "ungültige Antwort"))
    }

    async fn get<T: DeserializeOwned>(&self, src: &SourceConfig, path: &str, timeout: Duration) -> Result<T, Error> {
        self.call(src, path, Method::GET, None, timeout).await
    }

    // ---------- Quellen verwalten ----------

    /// Lädt das Manifest einer Adresse und prüft, ob dort eine Muzic-Quelle antwortet.
    pub async fn inspect(&self, url: &str) -> Result<(String, Manifest), Error> {
        let u = normalize_url(url)?;
        let resp = self
            .inner
            .http
            .get(format!("{u}muzic.json"))
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .map_err(|_| Error::Invalid("Unter dieser Adresse antwortet keine Muzic-Quelle".into()))?;
        let m: Manifest = resp
            .json()
            .await
            .map_err(|_| Error::Invalid("Das ist keine Muzic-Quelle (muzic.json fehlt oder ist ungültig)".into()))?;
        match m.version() {
            Some(1) => {}
            Some(v) => return Err(Error::Invalid(format!("Quelle nutzt Version {v}, unterstützt wird 1"))),
            None => return Err(Error::Invalid("Das ist keine Muzic-Quelle (muzic.json fehlt oder ist ungültig)".into())),
        }
        if !m.features.iter().any(|f| f == "search") {
            return Err(Error::Invalid("Die Quelle bietet keine Suche an".into()));
        }
        Ok((u, m))
    }

    /// Fügt eine Quelle hinzu. Braucht sie ein Passwort und fehlt es, kommt `Error::NeedsPassword`.
    pub async fn add(&self, url: &str, password: Option<&str>) -> Result<SourceConfig, Error> {
        let (u, m) = self.inspect(url).await?;
        if self.all().iter().any(|s| s.url == u) {
            return Err(Error::Invalid("Diese Quelle ist schon hinzugefügt".into()));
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
        };
        if src.auth == Auth::Password {
            if src.password.is_none() {
                return Err(Error::NeedsPassword("Diese Quelle braucht ein Passwort".into()));
            }
            if let Err(Error::Source { status: 401, .. }) = self.get::<serde_json::Value>(&src, "search?q=test", Duration::from_secs(10)).await {
                return Err(Error::NeedsPassword("Passwort falsch".into()));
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

    /// Ändert eine Quelle (z. B. aktivieren, Passwort, Name).
    pub fn update(&self, id: &str, f: impl FnOnce(&mut SourceConfig)) {
        if let Some(s) = self.inner.sources.write().unwrap().iter_mut().find(|s| s.id == id) {
            f(s);
        }
        self.save();
    }

    /// Neue Reihenfolge nach Liste von IDs (Drag & Drop).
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

    /// Lädt das Manifest neu. `true`, wenn sich etwas geändert hat.
    pub async fn refresh_manifest(&self, id: &str) -> bool {
        let Some(src) = self.by_id(id) else { return false };
        let Ok(m) = self.get::<Manifest>(&src, "muzic.json", Duration::from_secs(10)).await else { return false };
        if m.version() != Some(1) {
            return false;
        }
        let mut changed = false;
        if let Some(s) = self.inner.sources.write().unwrap().iter_mut().find(|s| s.id == id) {
            let before = (s.name.clone(), s.short.clone(), s.formats.clone(), s.contact.clone());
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
            changed = before != (s.name.clone(), s.short.clone(), s.formats.clone(), s.contact.clone());
        }
        if changed {
            self.save();
        }
        changed
    }

    /// Prüft Erreichbarkeit und Passwort, misst die Antwortzeit.
    pub async fn check(&self, id: &str) -> Option<SourceStatus> {
        let src = self.by_id(id)?;
        let t0 = Instant::now();
        let (_, res) = tokio::join!(
            self.refresh_manifest(id),
            self.get::<serde_json::Value>(&src, "search?q=a", Duration::from_secs(10))
        );
        let st = match res {
            Ok(_) => SourceStatus::Ok { ms: t0.elapsed().as_millis() as u64 },
            Err(Error::Source { status: 401, .. }) => SourceStatus::Failed("Passwort falsch".into()),
            Err(Error::Source { message, .. }) => SourceStatus::Failed(message),
            Err(e) => SourceStatus::Failed(e.to_string()),
        };
        self.inner.status.write().unwrap().insert(id.to_string(), st.clone());
        self.notify();
        Some(st)
    }

    // ---------- Daten für die Seiten ----------

    /// Alle aktiven Quellen mit `feature` parallel abfragen.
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
        let artists = merge_cards(cards(|d| &d.artists, "artist"));
        let albums = merge_cards(cards(|d| &d.albums, "album"));
        let playlists = cards(|d| &d.playlists, "playlist");

        let mut sections = Vec::new();
        if !tracks.is_empty() {
            sections.push(Section { title: "Songs".into(), layout: Layout::List, items: tracks.into_iter().map(Item::Song).collect(), src: None });
        }
        for (title, list) in [("Künstler", artists), ("Alben", albums), ("Playlists", playlists)] {
            if !list.is_empty() {
                sections.push(Section { title: title.into(), layout: Layout::Carousel, items: list.into_iter().map(Item::Card).collect(), src: None });
            }
        }
        Fanout { value: sections, errors, asked }
    }

    /// Suchvorschläge der ersten aktiven Quelle, die das kann.
    pub async fn suggest(&self, q: &str) -> Vec<String> {
        let Some(src) = self.active().into_iter().find(|s| s.has("suggest")) else { return Vec::new() };
        self.get::<SuggestResponse>(&src, &format!("suggest?q={}", enc(q)), Duration::from_secs(4))
            .await
            .map(|r| r.suggestions.into_iter().take(8).collect())
            .unwrap_or_default()
    }

    pub async fn browse(&self, r: &Ref) -> Result<BrowsePage, Error> {
        let src = self.by_id(&r.src).ok_or_else(|| Error::Invalid("Diese Quelle ist nicht mehr hinzugefügt".into()))?;
        if !src.enabled {
            return Err(Error::Invalid(format!("Die Quelle „{}“ ist deaktiviert", src.name)));
        }
        if !src.has(r.kind.as_str()) {
            let what = match r.kind {
                RefKind::Album => "Alben",
                RefKind::Artist => "Künstlerseiten",
                RefKind::Playlist => "Playlists",
            };
            return Err(Error::Invalid(format!("„{}“ bietet keine {what} an", src.name)));
        }
        let d: BrowseResponse = self.get(&src, &format!("{}/{}", r.kind.as_str(), enc(&r.id)), Duration::from_secs(15)).await?;
        let tracks: Vec<Item> = d.tracks.iter().filter_map(|t| Song::from_raw(&src, t)).map(Item::Song).collect();
        let n = tracks.len();
        let count = if n > 0 { format!("{n} Titel") } else { String::new() };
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

    /// Ähnliche Songs („Radio“) aus der ersten Quelle, die den Song hat und Radio kann.
    pub async fn radio(&self, song: &Song) -> Vec<Song> {
        for a in &song.alts {
            let Some(src) = self.by_id(&a.src).filter(|s| s.enabled && s.has("radio")) else { continue };
            if let Ok(r) = self.get::<TracksResponse>(&src, &format!("radio/{}", enc(&a.id)), Duration::from_secs(15)).await {
                return merge_tracks(r.tracks.iter().filter_map(|t| Song::from_raw(&src, t)));
            }
        }
        Vec::new()
    }

    // ---------- Fundstellen in anderen Quellen ----------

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
        // Ohne lookup: einzeln suchen
        Ok(join_all(items.iter().map(|t| async move {
            let q = format!("{} {}", t.title, t.artists.first().map(|a| a.name.as_str()).unwrap_or(""));
            match self.get::<SearchResponse>(src, &format!("search?q={}", enc(q.trim())), Duration::from_secs(8)).await {
                Ok(r) => r.tracks.into_iter().find(|x| same_track(x, t)),
                Err(_) => None,
            }
        }))
        .await)
    }

    /// Ergänzt bei Songs die Fundstellen in allen aktiven Quellen, in denen noch
    /// nicht gesucht wurde. Läuft eine Quelle länger als `timeout`, wird ihr
    /// Ergebnis trotzdem noch für später gemerkt.
    pub async fn resolve_alts(&self, items: &mut [Song], timeout: Duration) {
        let mut jobs = Vec::new();
        for src in self.active() {
            let todo: Vec<Song> = {
                let cache = self.inner.lookup.lock().unwrap();
                items
                    .iter()
                    .filter(|t| !t.alts.iter().any(|a| a.src == src.id) && !cache.contains_key(&lookup_key(&src.id, t)))
                    .cloned()
                    .collect()
            };
            if todo.is_empty() {
                continue;
            }
            let me = self.clone();
            jobs.push(tokio::spawn(async move {
                if let Ok(res) = me.lookup_in(&src, &todo).await {
                    let mut cache = me.inner.lookup.lock().unwrap();
                    for (t, r) in todo.iter().zip(res) {
                        let hit = r.and_then(|x| x.id).map(|id| Alt { src: src.id.clone(), id });
                        cache.insert(lookup_key(&src.id, t), hit);
                    }
                }
                // Quelle nicht erreichbar: nichts merken, später erneut versuchen
            }));
        }
        let _ = tokio::time::timeout(timeout, join_all(jobs)).await;

        let cache = self.inner.lookup.lock().unwrap();
        let active = self.active();
        for t in items.iter_mut() {
            for src in &active {
                if let Some(Some(hit)) = cache.get(&lookup_key(&src.id, t))
                    && !t.alts.iter().any(|a| a.src == src.id)
                {
                    t.alts.push(hit.clone());
                }
            }
        }
        drop(cache);
        for t in items.iter_mut() {
            t.alts.sort_by_key(|a| self.rank_of(&a.src));
        }
    }

    /// `Some(true)` = in einer aktiven Quelle vorhanden, `Some(false)` = sicher nicht, `None` = unbekannt.
    pub fn availability(&self, t: &Song) -> Option<bool> {
        let active = self.active();
        if active.is_empty() {
            return Some(false);
        }
        if t.alts.iter().any(|a| active.iter().any(|s| s.id == a.src)) {
            return Some(true);
        }
        let cache = self.inner.lookup.lock().unwrap();
        active.iter().all(|s| cache.contains_key(&lookup_key(&s.id, t))).then_some(false)
    }

    // ---------- Abspielen ----------

    async fn stream_from(&self, alt: &Alt) -> Result<Stream, Error> {
        let src = self.by_id(&alt.src).ok_or_else(|| Error::Invalid("Quelle fehlt".into()))?;
        let s: StreamResponse = self
            .call(&src, &format!("stream/{}", enc(&alt.id)), Method::POST, Some(serde_json::json!({})), Duration::from_secs(20))
            .await?;
        let url = s.url.filter(|u| u.starts_with("https://") || u.starts_with("http://")).ok_or_else(|| Error::source(&src, 0, "liefert keine Audio-URL"))?;
        Ok(Stream {
            url,
            mime: s.mime,
            codec: s.codec,
            bitrate: s.bitrate,
            expires: s.expires,
            src: src.id.clone(),
            src_name: src.name.clone(),
            id: alt.id.clone(),
        })
    }

    /// Wählt die Quelle für einen Song und liefert die Audio-URL.
    /// `only`: nur diese Quelle (manuelle Wahl); `skip`: Quellen, die schon versagt haben.
    pub async fn resolve(&self, song: &mut Song, only: Option<&str>, skip: &[String]) -> Result<Stream, Error> {
        let mode = self.mode();
        if only.is_none() {
            let t = if mode == Mode::Rank { 2500 } else { 4000 };
            self.resolve_alts(std::slice::from_mut(song), Duration::from_millis(t)).await;
        }
        let active = self.active();
        let mut alts: Vec<Alt> = song
            .alts
            .iter()
            .filter(|a| active.iter().any(|s| s.id == a.src) && !skip.contains(&a.src))
            .filter(|a| only.is_none_or(|o| a.src == o))
            .cloned()
            .collect();
        if alts.is_empty() {
            return Err(Error::Invalid("In keiner aktiven Quelle verfügbar".into()));
        }

        if mode == Mode::Fast && only.is_none() && alts.len() > 1 {
            let races = alts.iter().map(|a| {
                Box::pin(async move {
                    let s = self.stream_from(a).await?;
                    // Wer liefert zuerst Audio-Bytes?
                    let r = self
                        .inner
                        .http
                        .get(&s.url)
                        .header("Range", "bytes=0-1")
                        .timeout(Duration::from_secs(10))
                        .send()
                        .await
                        .map_err(|_| Error::Invalid("kein Audio".into()))?;
                    if !(r.status().is_success() || r.status() == StatusCode::PARTIAL_CONTENT) {
                        return Err(Error::Invalid("kein Audio".into()));
                    }
                    Ok::<_, Error>(s)
                })
            });
            if let Ok((s, _rest)) = select_ok(races).await {
                return Ok(s);
            }
            // alle gescheitert → unten der Reihe nach probieren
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
        Err(last.unwrap_or_else(|| Error::Invalid("Keine Quelle konnte den Song liefern".into())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(normalize_url("music.example.org").unwrap(), "https://music.example.org/");
        assert_eq!(normalize_url("https://example.org/muzic?x=1#y").unwrap(), "https://example.org/muzic/");
        assert_eq!(normalize_url("http://192.168.1.5:8090").unwrap(), "http://192.168.1.5:8090/");
        assert!(normalize_url("").is_err());
        assert!(normalize_url("abc.onion").is_err());
    }

    fn song(src: &str, id: &str, title: &str, artist: &str, dur: f64, isrc: Option<&str>) -> Song {
        Song {
            key: format!("{src}~{id}"),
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
