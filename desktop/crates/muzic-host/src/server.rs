//! HTTP-Server nach docs/SOURCE-API.md (Port von sources/library/server.js).

use std::io::SeekFrom;
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use base64::Engine;
use hmac::{Hmac, Mac};
use muzic_core::matching::{Matchable, same_track};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::Sha256;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::library::{Index, Track, embedded_picture};

/// Gültigkeit signierter Audio-Links.
const LINK_TTL: u64 = 6 * 3600;

pub struct Shared {
    pub index: RwLock<Arc<Index>>,
    pub name: String,
    pub password: Option<String>,
    pub secret: [u8; 32],
}

type St = Arc<Shared>;

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn sign(secret: &[u8], id: &str, exp: u64) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("HMAC-Schlüssel");
    mac.update(format!("{id}.{exp}").as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

/// Vergleich in konstanter Zeit.
fn safe_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn error(status: StatusCode, msg: &str) -> Response {
    (status, axum::Json(json!({ "error": msg }))).into_response()
}

/// Basis-URL, unter der der Client uns erreicht (hinter dem Tunnel: dessen HTTPS-Adresse).
fn base_url(headers: &HeaderMap) -> String {
    let h = |k: &str| headers.get(k).and_then(|v| v.to_str().ok()).map(str::to_string);
    let proto = h("x-forwarded-proto").unwrap_or_else(|| "http".into());
    let host = h("x-forwarded-host").or_else(|| h("host")).unwrap_or_else(|| "localhost".into());
    format!("{proto}://{host}")
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

fn cover_url(base: &str, t: &Track) -> Option<String> {
    t.has_cover().then(|| format!("{base}/cover/{}", t.id))
}

fn track_json(base: &str, t: &Track) -> Value {
    json!({
        "id": t.id,
        "type": "track",
        "title": t.title,
        "artists": t.artists.iter().map(|a| json!({ "name": a })).collect::<Vec<_>>(),
        "album": t.album.as_ref().map(|al| json!({ "id": t.album_id(), "title": al })),
        "duration": (t.duration * 10.0).round() / 10.0,
        "cover": cover_url(base, t),
        "isrc": t.isrc,
    })
}

fn album_json(base: &str, t: &Track) -> Value {
    json!({
        "id": t.album_id(),
        "type": "album",
        "title": t.album,
        "artists": [{ "name": t.album_artist.as_deref().or(t.artists.first().map(String::as_str)) }],
        "cover": cover_url(base, t),
        "year": t.year,
    })
}

fn format_json(t: &Track) -> Value {
    json!({ "codec": t.codec, "bitrate": t.bitrate, "mime": t.mime })
}

pub fn router(state: St) -> Router {
    Router::new()
        .route("/muzic.json", get(manifest))
        .route("/search", get(search))
        .route("/home", get(home))
        .route("/track/{id}", get(track))
        .route("/album/{id}", get(album))
        .route("/stream/{id}", post(stream))
        .route("/lookup", post(lookup))
        .route("/files/{id}", get(file))
        .route("/cover/{id}", get(cover))
        .fallback(|| async { error(StatusCode::NOT_FOUND, "Unbekannter Endpunkt") })
        .layer(middleware::from_fn_with_state(state.clone(), auth))
        .layer(middleware::from_fn(cors))
        .with_state(state)
}

async fn cors(req: Request, next: Next) -> Response {
    if req.method() == Method::OPTIONS {
        let mut r = StatusCode::NO_CONTENT.into_response();
        add_cors(r.headers_mut());
        return r;
    }
    let mut r = next.run(req).await;
    add_cors(r.headers_mut());
    r
}

fn add_cors(h: &mut HeaderMap) {
    h.insert("access-control-allow-origin", HeaderValue::from_static("*"));
    h.insert("access-control-allow-headers", HeaderValue::from_static("Authorization, Content-Type, Range"));
    h.insert("access-control-allow-methods", HeaderValue::from_static("GET, POST, OPTIONS"));
    h.insert("access-control-expose-headers", HeaderValue::from_static("Content-Length, Content-Range, Accept-Ranges"));
}

/// Passwort prüfen – außer für Manifest, Cover und signierte Audio-Links.
async fn auth(State(st): State<St>, req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let open = path == "/muzic.json" || path.starts_with("/files/") || path.starts_with("/cover/");
    if let Some(pw) = st.password.as_deref().filter(|_| !open) {
        let given = req
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.strip_prefix("Bearer ").unwrap_or(v))
            .unwrap_or("");
        if !safe_eq(given, pw) {
            return error(StatusCode::UNAUTHORIZED, "Passwort falsch");
        }
    }
    next.run(req).await
}

fn index(st: &St) -> Arc<Index> {
    st.index.read().unwrap().clone()
}

async fn manifest(State(st): State<St>) -> Response {
    axum::Json(json!({
        "muzic": 1,
        "name": st.name,
        "short": "MEINE",
        "description": "Eigene Musik, gehostet in der Muzic-App",
        "auth": if st.password.is_some() { "password" } else { "none" },
        "features": ["search", "home", "album", "lookup"],
    }))
    .into_response()
}

#[derive(Deserialize)]
struct Q {
    #[serde(default)]
    q: String,
}

async fn search(State(st): State<St>, headers: HeaderMap, Query(Q { q }): Query<Q>) -> Response {
    let base = base_url(&headers);
    let idx = index(&st);
    let hits = idx.search(&q, 200);
    let mut seen = std::collections::HashSet::new();
    let albums: Vec<Value> = hits.iter().filter(|t| t.album_id().is_some_and(|a| seen.insert(a))).take(20).map(|t| album_json(&base, t)).collect();
    let tracks: Vec<Value> = hits.iter().take(30).map(|t| track_json(&base, t)).collect();
    axum::Json(json!({ "tracks": tracks, "albums": albums, "artists": [], "playlists": [] })).into_response()
}

async fn home(State(st): State<St>, headers: HeaderMap) -> Response {
    let base = base_url(&headers);
    let idx = index(&st);
    let mut sections = Vec::new();
    let recent: Vec<Value> = idx.recent(20).into_iter().map(|t| track_json(&base, t)).collect();
    if !recent.is_empty() {
        sections.push(json!({ "title": "Zuletzt hinzugefügt", "items": recent }));
    }
    let albums: Vec<Value> = idx.albums().into_iter().take(30).map(|t| album_json(&base, t)).collect();
    if !albums.is_empty() {
        sections.push(json!({ "title": "Deine Alben", "items": albums }));
    }
    axum::Json(json!({ "sections": sections })).into_response()
}

async fn track(State(st): State<St>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let idx = index(&st);
    let Some(t) = idx.get(&id) else { return error(StatusCode::NOT_FOUND, "Song nicht gefunden") };
    axum::Json(json!({ "track": track_json(&base_url(&headers), t), "formats": [format_json(t)] })).into_response()
}

async fn album(State(st): State<St>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let base = base_url(&headers);
    let idx = index(&st);
    let tracks = idx.album(&id);
    let Some(first) = tracks.first() else { return error(StatusCode::NOT_FOUND, "Album nicht gefunden") };
    axum::Json(json!({
        "album": album_json(&base, first),
        "tracks": tracks.iter().map(|t| track_json(&base, t)).collect::<Vec<_>>(),
    }))
    .into_response()
}

async fn stream(State(st): State<St>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let idx = index(&st);
    let Some(t) = idx.get(&id) else { return error(StatusCode::NOT_FOUND, "Song nicht gefunden") };
    let exp = now() + LINK_TTL;
    let mut url = format!("{}/files/{}", base_url(&headers), enc(&t.id));
    if st.password.is_some() {
        url.push_str(&format!("?exp={exp}&sig={}", sign(&st.secret, &t.id, exp)));
    }
    axum::Json(json!({ "url": url, "mime": t.mime, "codec": t.codec, "bitrate": t.bitrate, "expires": exp })).into_response()
}

#[derive(Deserialize)]
struct LookupBody {
    #[serde(default)]
    tracks: Vec<LookupWant>,
}

#[derive(Deserialize)]
struct LookupWant {
    #[serde(default)]
    title: String,
    #[serde(default)]
    artists: Vec<Value>,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    isrc: Option<String>,
    #[serde(default, rename = "ytId")]
    yt_id: Option<String>,
}

struct Want {
    title: String,
    artist: String,
    duration: Option<f64>,
    isrc: Option<String>,
    yt_id: Option<String>,
}

impl Matchable for Want {
    fn title(&self) -> &str {
        &self.title
    }
    fn primary_artist(&self) -> &str {
        &self.artist
    }
    fn duration(&self) -> Option<f64> {
        self.duration
    }
    fn isrc(&self) -> Option<&str> {
        self.isrc.as_deref()
    }
    fn yt_id(&self) -> Option<&str> {
        self.yt_id.as_deref()
    }
}

async fn lookup(State(st): State<St>, headers: HeaderMap, body: Option<axum::Json<LookupBody>>) -> Response {
    let base = base_url(&headers);
    let idx = index(&st);
    let wants = body.map(|b| b.0.tracks).unwrap_or_default();
    let results: Vec<Value> = wants
        .into_iter()
        .take(25)
        .map(|w| {
            let artist = w
                .artists
                .first()
                .and_then(|a| a.as_str().map(str::to_string).or_else(|| a.get("name").and_then(Value::as_str).map(str::to_string)))
                .unwrap_or_default();
            let want = Want { title: w.title, artist, duration: w.duration, isrc: w.isrc, yt_id: w.yt_id };
            idx.tracks.iter().find(|t| same_track(*t, &want)).map(|t| track_json(&base, t)).unwrap_or(Value::Null)
        })
        .collect();
    axum::Json(json!({ "results": results })).into_response()
}

#[derive(Deserialize)]
struct Sig {
    exp: Option<u64>,
    sig: Option<String>,
}

async fn file(State(st): State<St>, headers: HeaderMap, Path(id): Path<String>, Query(sig): Query<Sig>) -> Response {
    if st.password.is_some() {
        let ok = match (sig.exp, sig.sig.as_deref()) {
            (Some(exp), Some(s)) => exp >= now() && safe_eq(&sign(&st.secret, &id, exp), s),
            _ => false,
        };
        if !ok {
            return error(StatusCode::FORBIDDEN, "Link abgelaufen");
        }
    }
    let idx = index(&st);
    let Some(t) = idx.get(&id) else { return error(StatusCode::NOT_FOUND, "Nicht gefunden") };
    serve_file(&idx.path_of(t), &t.mime, &headers).await
}

async fn cover(State(st): State<St>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let idx = index(&st);
    let Some(t) = idx.get(&id) else { return error(StatusCode::NOT_FOUND, "Nicht gefunden") };
    if t.picture {
        let path = idx.path_of(t);
        if let Ok(Some((bytes, mime))) = tokio::task::spawn_blocking(move || embedded_picture(&path)).await {
            return ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "max-age=86400".into())], bytes).into_response();
        }
    }
    if let Some(rel) = &t.folder_cover {
        let path = idx.root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        let mime = if rel.ends_with(".png") { "image/png" } else { "image/jpeg" };
        return serve_file(&path, mime, &headers).await;
    }
    error(StatusCode::NOT_FOUND, "Kein Cover")
}

/// Datei mit Range-Unterstützung ausliefern (zum Spulen nötig).
async fn serve_file(path: &std::path::Path, mime: &str, headers: &HeaderMap) -> Response {
    let Ok(mut f) = tokio::fs::File::open(path).await else { return error(StatusCode::NOT_FOUND, "Nicht gefunden") };
    let Ok(meta) = f.metadata().await else { return error(StatusCode::NOT_FOUND, "Nicht gefunden") };
    let size = meta.len();
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok()).and_then(|r| parse_range(r, size));
    let (start, end, status) = match range {
        Some(Ok((s, e))) => (s, e, StatusCode::PARTIAL_CONTENT),
        Some(Err(())) => {
            return Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{size}"))
                .body(Body::empty())
                .unwrap();
        }
        None => (0, size.saturating_sub(1), StatusCode::OK),
    };
    let len = if size == 0 { 0 } else { end - start + 1 };
    if start > 0 && f.seek(SeekFrom::Start(start)).await.is_err() {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "Lesefehler");
    }
    let body = Body::from_stream(tokio_util::io::ReaderStream::with_capacity(f.take(len), 64 * 1024));
    let mut b = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, len);
    if status == StatusCode::PARTIAL_CONTENT {
        b = b.header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}"));
    }
    b.body(body).unwrap()
}

/// `bytes=a-b`, `bytes=a-`, `bytes=-n`. `None` = kein/ungültiges Format (ganze Datei),
/// `Err` = nicht erfüllbar.
fn parse_range(h: &str, size: u64) -> Option<Result<(u64, u64), ()>> {
    let spec = h.strip_prefix("bytes=")?.split(',').next()?.trim();
    let (a, b) = spec.split_once('-')?;
    let last = size.checked_sub(1);
    let r = match (a.trim(), b.trim()) {
        ("", "") => return None,
        ("", n) => {
            let n: u64 = n.parse().ok()?;
            if n == 0 || size == 0 {
                Err(())
            } else {
                Ok((size.saturating_sub(n), size - 1))
            }
        }
        (s, e) => {
            let s: u64 = s.parse().ok()?;
            let e: u64 = if e.is_empty() { last.unwrap_or(0) } else { e.parse::<u64>().ok()?.min(last.unwrap_or(0)) };
            if last.is_none() || s > e { Err(()) } else { Ok((s, e)) }
        }
    };
    Some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-1", 100), Some(Ok((0, 1))));
        assert_eq!(parse_range("bytes=10-", 100), Some(Ok((10, 99))));
        assert_eq!(parse_range("bytes=-10", 100), Some(Ok((90, 99))));
        assert_eq!(parse_range("bytes=50-500", 100), Some(Ok((50, 99))));
        assert_eq!(parse_range("bytes=200-", 100), Some(Err(())));
        assert_eq!(parse_range("items=1-2", 100), None);
    }

    #[test]
    fn signatures() {
        let s = sign(b"secret", "abc", 123);
        assert!(safe_eq(&s, &sign(b"secret", "abc", 123)));
        assert!(!safe_eq(&s, &sign(b"secret", "abc", 124)));
    }
}
