//! Muzic source "Wikimedia Commons": public-domain and CC0 recordings from Wikimedia Commons.
//! Runs on: Cloudflare Workers and locally (desktop app, `cargo run`).
//! Standard: docs/SOURCE-API.md. Audio is served by upload.wikimedia.org, never through this source.

// ==== 1. MANIFEST ====

pub mod manifest {
    pub const NAME: &str = "Wikimedia Commons (public domain)";
    pub const SHORT: &str = "WIKI";
    pub const DESCRIPTION: &str = "Public domain and CC0 recordings from Wikimedia Commons: classical music, folk songs, historical recordings.";
    pub const FEATURES: &[&str] = &["search", "home", "lookup"];
    /// (codec, bitrate in kbps)
    pub const FORMATS: &[(&str, Option<u32>)] = &[("flac", None), ("vorbis", None), ("mp3", None)];
    /// Whether this source can run as a Cloudflare Worker.
    pub const CLOUDFLARE: bool = true;
    /// Whether this source serves files from a folder the operator picks. It reads the folder from `FOLDER`.
    pub const FOLDER: bool = false;
    /// Environment variables this source reads in addition to the shared ones.
    pub const VARS: &[&str] = &[];
    /// Default port when started on its own.
    pub const PORT: u16 = 8787;
}

// ==== 2. CATALOG ====

pub mod catalog {
    use crate::shared::*;
    use serde_json::{Value, json};

    const API: &str = "https://commons.wikimedia.org/w/api.php";
    /// Drops pronunciation snippets and sound samples.
    const MIN_SECONDS: f64 = 30.0;
    /// Music only (no speeches, animal sounds …); Musopen has its own source.
    const FILTER: &str = "-deepcat:Musopen deepcat:\"Audio files of music\"";
    const HOME_TITLE: &str = "Random from the archive";
    /// Structured data: status public domain or license CC0, so enough is left after the license filter.
    const HOME_QUERY: &str = "filetype:audio -deepcat:Musopen deepcat:\"Audio files of music\" haswbstatement:P6216=Q19652|P275=Q6938433";
    const HOME_LIMIT: u32 = 50;
    const PROPS: &str = "prop=videoinfo&viprop=url|size|mime|derivatives|extmetadata&viextmetadatafilter=License|LicenseShortName|Artist|ObjectName";

    struct Format {
        codec: &'static str,
        bitrate: Option<u64>,
        mime: String,
        url: String,
    }

    async fn query(params: &str) -> Result<Vec<Value>> {
        let d = get_json(&format!(
            "{API}?action=query&format=json&formatversion=2&{PROPS}&{params}"
        ))
        .await?;
        Ok(d["query"]["pages"].as_array().cloned().unwrap_or_default())
    }

    /// The "Artist" field is often a whole sentence with remarks; keep the first sentence only.
    fn artist_name(html: &str) -> String {
        let text = plain(html);
        let chars: Vec<char> = text.chars().collect();
        let mut end = chars.len();
        for i in 1..chars.len().saturating_sub(2) {
            let prev = chars[i - 1];
            if chars[i] == '.'
                && chars[i + 1] == ' '
                && (prev.is_ascii_lowercase() || prev == ')' || prev == ']')
                && chars[i + 2].is_ascii_uppercase()
            {
                end = i;
                break;
            }
        }
        let first: String = chars[..end].iter().collect();
        let name: String = first
            .strip_suffix('.')
            .unwrap_or(&first)
            .chars()
            .take(80)
            .collect();
        if name.is_empty() {
            "Unknown".into()
        } else {
            name
        }
    }

    fn kbps(bits: f64, secs: f64) -> Option<u64> {
        (bits > 0.0 && secs > 0.0).then(|| (bits / secs / 1000.0).round() as u64)
    }

    /// Commons page -> (track, formats), or None if not free or not a piece of music.
    fn to_entry(page: &Value) -> Option<(Value, Vec<Format>)> {
        let info = &page["videoinfo"][0];
        if !info.is_object() {
            return None;
        }
        let meta = &info["extmetadata"];
        let license = meta["License"]["value"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or(meta["LicenseShortName"]["value"].as_str())
            .unwrap_or("");
        let duration = info["duration"].as_f64().unwrap_or(0.0);
        if !is_free(license) || duration < MIN_SECONDS {
            return None;
        }

        let mut formats: Vec<Format> = Vec::new();
        let mut add = |url: &str, mime: &str, bitrate: Option<u64>| {
            let mime = mime.split(';').next().unwrap_or("").trim();
            if let Some(codec) = codec_of(mime) {
                if !formats.iter().any(|f| f.codec == codec) {
                    formats.push(Format {
                        codec,
                        bitrate,
                        mime: mime.to_string(),
                        url: url.to_string(),
                    });
                }
            }
        };
        let url = info["url"].as_str().unwrap_or("");
        add(
            url.split('?').next().unwrap_or(url),
            info["mime"].as_str().unwrap_or(""),
            kbps(info["size"].as_f64().unwrap_or(0.0) * 8.0, duration),
        );
        for d in info["derivatives"].as_array().into_iter().flatten() {
            let bw = d["bandwidth"]
                .as_f64()
                .filter(|b| *b > 0.0)
                .map(|b| (b / 1000.0).round() as u64);
            add(
                d["src"].as_str().unwrap_or(""),
                d["type"].as_str().unwrap_or(""),
                bw,
            );
        }
        if formats.is_empty() {
            return None; // e.g. MIDI without a rendering
        }
        formats.sort_by(|a, b| {
            (b.codec == "flac")
                .cmp(&(a.codec == "flac"))
                .then(b.bitrate.unwrap_or(0).cmp(&a.bitrate.unwrap_or(0)))
        });

        let title = page["title"].as_str().unwrap_or("");
        let id = title.strip_prefix("File:").unwrap_or(title);
        let name = plain(meta["ObjectName"]["value"].as_str().unwrap_or(""));
        let name = if name.is_empty() {
            id.rsplit_once('.').map_or(id, |(stem, _)| stem).to_string()
        } else {
            name
        };
        let track = json!({
            "id": id,
            "type": "track",
            "title": name,
            "artists": [{ "name": artist_name(meta["Artist"]["value"].as_str().unwrap_or("")) }],
            "duration": duration.round() as u64,
            "license": if license.to_lowercase().starts_with("cc0") { "CC0" } else { "PD" },
            "origin": info["descriptionurl"],
        });
        Some((track, formats))
    }

    fn entries(mut pages: Vec<Value>) -> Vec<(Value, Vec<Format>)> {
        pages.sort_by_key(|p| p["index"].as_i64().unwrap_or(0));
        pages.iter().filter_map(to_entry).collect()
    }

    async fn find_tracks(q: &str) -> Result<Vec<Value>> {
        let pages = query(&format!(
            "generator=search&gsrnamespace=6&gsrlimit=50&gsrsearch={}",
            enc(&format!("filetype:audio {FILTER} {q}"))
        ))
        .await?;
        Ok(entries(pages)
            .into_iter()
            .take(30)
            .map(|(t, _)| t)
            .collect())
    }

    async fn entry(id: &str) -> Result<(Value, Vec<Format>)> {
        let pages = query(&format!("titles={}", enc(&format!("File:{id}")))).await?;
        pages
            .first()
            .filter(|p| p["missing"].is_null())
            .and_then(to_entry)
            .ok_or_else(|| Error::not_found("track"))
    }

    pub fn manifest_extra(_cx: &Ctx) -> Value {
        Value::Null
    }

    pub async fn extra(_cx: &Ctx<'_>) -> Option<Result<Resp>> {
        None
    }

    pub async fn search(_cx: &Ctx<'_>, q: &str) -> Result<Value> {
        Ok(json!({ "tracks": find_tracks(q).await?, "albums": [], "artists": [], "playlists": [] }))
    }

    pub async fn suggest(_cx: &Ctx<'_>, _q: &str) -> Result<Value> {
        Err(Error::unsupported())
    }

    pub async fn home(_cx: &Ctx<'_>) -> Result<Value> {
        let pages = query(&format!(
            "generator=search&gsrnamespace=6&gsrlimit={HOME_LIMIT}&gsrsort=random&gsrsearch={}",
            enc(HOME_QUERY)
        ))
        .await?;
        let items: Vec<Value> = entries(pages)
            .into_iter()
            .take(40)
            .map(|(t, _)| t)
            .collect();
        Ok(json!([{ "title": HOME_TITLE, "items": items }]))
    }

    pub async fn track(_cx: &Ctx<'_>, id: &str) -> Result<Value> {
        let (track, formats) = entry(id).await?;
        let formats: Vec<Value> = formats
            .iter()
            .map(|f| json!({ "codec": f.codec, "bitrate": f.bitrate, "mime": f.mime }))
            .collect();
        Ok(json!({ "track": track, "formats": formats }))
    }

    pub async fn stream(_cx: &Ctx<'_>, id: &str, format: usize) -> Result<Value> {
        let (_, formats) = entry(id).await?;
        let f = formats.get(format).unwrap_or(&formats[0]);
        Ok(
            json!({ "url": f.url, "mime": f.mime, "codec": f.codec, "bitrate": f.bitrate, "expires": now() + 3600 }),
        )
    }

    pub async fn album(_cx: &Ctx<'_>, _id: &str) -> Result<Value> {
        Err(Error::unsupported())
    }

    pub async fn artist(_cx: &Ctx<'_>, _id: &str) -> Result<Value> {
        Err(Error::unsupported())
    }

    pub async fn playlist(_cx: &Ctx<'_>, _id: &str) -> Result<Value> {
        Err(Error::unsupported())
    }

    pub async fn radio(_cx: &Ctx<'_>, _id: &str) -> Result<Value> {
        Err(Error::unsupported())
    }

    pub async fn lookup(_cx: &Ctx<'_>, want: &Value) -> Result<Option<Value>> {
        let hits = find_tracks(
            &format!(
                "{} {}",
                want["title"].as_str().unwrap_or(""),
                primary_artist(want)
            )
            .trim()
            .to_string(),
        )
        .await?;
        Ok(hits.into_iter().find(|t| same_track(t, want)))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn artist_name_keeps_first_sentence() {
            assert_eq!(
                artist_name("Frédéric Chopin. Performed by X."),
                "Frédéric Chopin"
            );
            assert_eq!(artist_name("<a href=\"x\">J. S. Bach</a>"), "J. S. Bach");
            assert_eq!(artist_name(""), "Unknown");
        }

        #[test]
        fn to_entry_filters_license_and_length() {
            let page = |license: &str, duration: f64| {
                json!({ "title": "File:Test.ogg", "videoinfo": [{ "url": "https://x/Test.ogg", "mime": "application/ogg", "size": 1000000, "duration": duration,
                    "descriptionurl": "https://commons/Test", "extmetadata": { "License": { "value": license } } }] })
            };
            assert!(to_entry(&page("cc0", 120.0)).is_some());
            assert!(to_entry(&page("cc-by-sa-4.0", 120.0)).is_none());
            assert!(to_entry(&page("pd", 10.0)).is_none());
            let (t, f) = to_entry(&page("pd", 120.0)).unwrap();
            assert_eq!(t["title"], "Test");
            assert_eq!(t["license"], "PD");
            assert_eq!(f[0].codec, "vorbis");
        }
    }
}

// ==== SHARED ====
// Everything from here to the end of the file is identical in every source.
// Edit it in sources/commons/commons.rs, then run `node sources/sync-shared.mjs`.

pub mod shared {
    use serde_json::{Value, json};
    use std::collections::HashMap;
    use std::sync::Mutex;

    use crate::{catalog, manifest};

    // ---------- Errors ----------

    #[derive(Debug, Clone, PartialEq)]
    pub struct Error {
        pub status: u16,
        pub message: String,
    }

    impl Error {
        pub fn new(status: u16, message: impl Into<String>) -> Self {
            Error {
                status,
                message: message.into(),
            }
        }
        pub fn not_found(what: &str) -> Self {
            Error::new(404, format!("{what} not found"))
        }
        pub fn bad_request(message: impl Into<String>) -> Self {
            Error::new(400, message)
        }
        pub fn upstream(message: impl Into<String>) -> Self {
            Error::new(502, message)
        }
        /// Endpoint or feature this source does not offer.
        pub fn unsupported() -> Self {
            Error::new(404, "unknown endpoint")
        }
    }

    impl std::fmt::Display for Error {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "{} {}", self.status, self.message)
        }
    }

    pub type Result<T> = std::result::Result<T, Error>;

    // ---------- Configuration ----------

    /// Environment variables every source understands.
    /// Every manifest says whether the source serves a folder; such a source reads it from `FOLDER`
    /// and cannot run as a Cloudflare Worker.
    const _: () = assert!(
        !(manifest::FOLDER && manifest::CLOUDFLARE),
        "a FOLDER source cannot run on Cloudflare"
    );

    pub const SHARED_VARS: &[&str] = &[
        "SOURCE_NAME",
        "SOURCE_SHORT",
        "SOURCE_CONTACT",
        "SOURCE_PASSWORD",
        "SIGNING_SECRET",
        "PUBLIC_URL",
    ];

    #[derive(Debug, Clone, Default)]
    pub struct Env {
        vars: HashMap<String, String>,
    }

    impl Env {
        pub fn new(vars: HashMap<String, String>) -> Self {
            Env { vars }
        }
        /// A variable, `None` if unset or empty.
        pub fn var(&self, key: &str) -> Option<&str> {
            self.vars
                .get(key)
                .map(String::as_str)
                .filter(|v| !v.is_empty())
        }
        #[cfg(not(target_arch = "wasm32"))]
        pub fn from_process() -> Self {
            Env::new(std::env::vars().collect())
        }
    }

    // ---------- Request and response ----------

    #[derive(Debug, Clone, Default)]
    pub struct Req {
        /// Upper case, e.g. `GET`.
        pub method: String,
        pub path: String,
        /// Raw query string without `?`.
        pub query: String,
        /// Names in lower case.
        pub headers: Vec<(String, String)>,
        pub body: Vec<u8>,
        /// Scheme and host the request reached, e.g. `http://127.0.0.1:8080`.
        pub origin: String,
    }

    impl Req {
        pub fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str())
        }
        pub fn param(&self, key: &str) -> Option<String> {
            self.query
                .split('&')
                .filter_map(|p| p.split_once('=').or(Some((p, ""))))
                .find(|(k, _)| pct_decode(k) == key)
                .map(|(_, v)| pct_decode(&v.replace('+', " ")))
        }
        /// Decoded path segments without empty ones.
        pub fn segments(&self) -> Vec<String> {
            self.path
                .split('/')
                .filter(|s| !s.is_empty())
                .map(pct_decode)
                .collect()
        }
        /// Body as JSON, `{}` if empty or invalid.
        pub fn json(&self) -> Value {
            serde_json::from_slice(&self.body).unwrap_or_else(|_| json!({}))
        }
    }

    pub enum Body {
        Empty,
        Bytes(Vec<u8>),
        #[cfg(not(target_arch = "wasm32"))]
        Stream(axum::body::Body),
    }

    pub struct Resp {
        pub status: u16,
        pub headers: Vec<(String, String)>,
        pub body: Body,
    }

    const CORS: &[(&str, &str)] = &[
        ("Access-Control-Allow-Origin", "*"),
        (
            "Access-Control-Allow-Headers",
            "Authorization, Content-Type, Range",
        ),
        ("Access-Control-Allow-Methods", "GET, HEAD, POST, OPTIONS"),
        (
            "Access-Control-Expose-Headers",
            "Content-Length, Content-Range, Accept-Ranges",
        ),
        ("Access-Control-Max-Age", "86400"),
    ];

    impl Resp {
        /// Empty response with CORS headers.
        pub fn new(status: u16) -> Self {
            Resp {
                status,
                headers: CORS
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                body: Body::Empty,
            }
        }
        pub fn json(value: &Value) -> Self {
            Resp::json_status(200, value)
        }
        pub fn json_status(status: u16, value: &Value) -> Self {
            Resp::new(status)
                .header("Content-Type", "application/json; charset=utf-8")
                .header("Cache-Control", "no-store")
                .bytes(serde_json::to_vec(value).unwrap_or_default())
        }
        pub fn html(html: String) -> Self {
            Resp::new(200)
                .header("Content-Type", "text/html; charset=utf-8")
                .bytes(html.into_bytes())
        }
        pub fn error(e: &Error) -> Self {
            Resp::json_status(e.status, &json!({ "error": e.message }))
        }
        /// Sets a header, replacing one with the same name.
        pub fn header(mut self, name: &str, value: &str) -> Self {
            self.headers.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
            self.headers.push((name.to_string(), value.to_string()));
            self
        }
        pub fn bytes(mut self, body: Vec<u8>) -> Self {
            self.body = Body::Bytes(body);
            self
        }
        /// Lets clients cache the response for `secs` seconds.
        pub fn max_age(self, secs: u64) -> Self {
            self.header("Cache-Control", &format!("public, max-age={secs}"))
        }
    }

    /// Everything a catalog function may need about the current request.
    pub struct Ctx<'a> {
        pub env: &'a Env,
        pub req: &'a Req,
    }

    impl Ctx<'_> {
        pub fn var(&self, key: &str) -> Option<&str> {
            self.env.var(key)
        }
        pub fn password(&self) -> Option<&str> {
            self.var("SOURCE_PASSWORD")
        }
        /// Public base URL of this source (behind a proxy or tunnel: its HTTPS address).
        pub fn base_url(&self) -> String {
            if let Some(url) = self.var("PUBLIC_URL") {
                return url.trim_end_matches('/').to_string();
            }
            let first = |name: &str| {
                self.req
                    .header(name)
                    .and_then(|v| v.split(',').next())
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty())
            };
            match first("x-forwarded-host") {
                Some(host) => format!(
                    "{}://{host}",
                    first("x-forwarded-proto").unwrap_or_else(|| "https".into())
                ),
                None => self.req.origin.trim_end_matches('/').to_string(),
            }
        }
    }

    // ---------- Time ----------

    /// Seconds since the Unix epoch.
    pub fn now() -> u64 {
        #[cfg(target_arch = "wasm32")]
        {
            worker::Date::now().as_millis() / 1000
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0)
        }
    }

    // ---------- Password and signed links ----------

    /// Comparison in constant time.
    pub fn safe_eq(a: &str, b: &str) -> bool {
        a.len() == b.len()
            && a.bytes()
                .zip(b.bytes())
                .fold(0u8, |acc, (x, y)| acc | (x ^ y))
                == 0
    }

    pub fn authorized(cx: &Ctx) -> bool {
        match cx.password() {
            None => true,
            Some(pw) => safe_eq(
                cx.req
                    .header("authorization")
                    .unwrap_or("")
                    .strip_prefix("Bearer ")
                    .unwrap_or(""),
                pw,
            ),
        }
    }

    fn secret(cx: &Ctx) -> Vec<u8> {
        if let Some(s) = cx.var("SIGNING_SECRET") {
            return s.as_bytes().to_vec();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            static RANDOM: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
            RANDOM
                .get_or_init(|| {
                    let mut b = [0u8; 32];
                    getrandom::fill(&mut b).expect("random secret");
                    b
                })
                .to_vec()
        }
        #[cfg(target_arch = "wasm32")]
        {
            format!("muzic-link:{}", cx.password().unwrap_or("")).into_bytes()
        }
    }

    pub fn sign(cx: &Ctx, subject: &str, exp: u64) -> String {
        use base64::Engine;
        use hmac::{Hmac, Mac};
        let mut mac =
            Hmac::<sha2::Sha256>::new_from_slice(&secret(cx)).expect("HMAC accepts any key length");
        mac.update(format!("{subject}.{exp}").as_bytes());
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
    }

    /// Query string (`?exp=…&sig=…`) for a link to `subject` valid for `ttl` seconds.
    /// Empty without a password: then links need no signature.
    pub fn signed_query(cx: &Ctx, subject: &str, ttl: u64) -> String {
        if cx.password().is_none() {
            return String::new();
        }
        let exp = now() + ttl;
        format!("?exp={exp}&sig={}", sign(cx, subject, exp))
    }

    /// Checks `exp` and `sig` of the current request for `subject`. Always true without a password.
    pub fn check_signature(cx: &Ctx, subject: &str) -> bool {
        if cx.password().is_none() {
            return true;
        }
        let exp = cx
            .req
            .param("exp")
            .and_then(|e| e.parse::<u64>().ok())
            .unwrap_or(0);
        exp >= now()
            && safe_eq(
                &sign(cx, subject, exp),
                &cx.req.param("sig").unwrap_or_default(),
            )
    }

    // ---------- Cache ----------

    static CACHE: Mutex<Vec<(String, u64, Value)>> = Mutex::new(Vec::new());
    const CACHE_SIZE: usize = 1000;

    /// Result of `produce` for `key`, kept in memory for `ttl` seconds.
    pub async fn memo<F, Fut>(key: &str, ttl: u64, produce: F) -> Result<Value>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<Value>>,
    {
        let t = now();
        if let Some((_, _, v)) = CACHE
            .lock()
            .unwrap()
            .iter()
            .find(|(k, exp, _)| k == key && *exp > t)
        {
            return Ok(v.clone());
        }
        let value = produce().await?;
        let mut cache = CACHE.lock().unwrap();
        cache.retain(|(k, exp, _)| k != key && *exp > t);
        if cache.len() >= CACHE_SIZE {
            cache.remove(0);
        }
        cache.push((key.to_string(), t + ttl, value.clone()));
        Ok(value)
    }

    // ---------- Upstream requests ----------

    pub const USER_AGENT: &str = "Muzic-Source/1.0 (+https://github.com/eierman324/Muzic)";

    fn host_of(url: &str) -> &str {
        url.split("://")
            .nth(1)
            .and_then(|r| r.split('/').next())
            .unwrap_or(url)
    }

    /// GET JSON from an upstream API, cached for an hour.
    pub async fn get_json(url: &str) -> Result<Value> {
        memo(url, 3600, || fetch_json("GET", url, &[], None)).await
    }

    /// POST JSON to an upstream API (not cached).
    pub async fn post_json(url: &str, headers: &[(&str, &str)], body: &Value) -> Result<Value> {
        fetch_json("POST", url, headers, Some(body)).await
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn client() -> &'static reqwest::Client {
        static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
        CLIENT.get_or_init(|| {
            reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .build()
                .expect("HTTP client")
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn fetch_json(
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Value> {
        let fail = |e: reqwest::Error| Error::upstream(format!("upstream {}: {e}", host_of(url)));
        let mut rb = if method == "POST" {
            client().post(url)
        } else {
            client().get(url)
        };
        rb = rb.header("Accept", "application/json");
        for (k, v) in headers {
            rb = rb.header(*k, *v);
        }
        if let Some(b) = body {
            rb = rb
                .header("Content-Type", "application/json")
                .body(serde_json::to_vec(b).unwrap_or_default());
        }
        let res = rb.send().await.map_err(fail)?;
        if !res.status().is_success() {
            return Err(Error::upstream(format!(
                "upstream {}: {}",
                res.status().as_u16(),
                host_of(url)
            )));
        }
        let bytes = res.bytes().await.map_err(fail)?;
        serde_json::from_slice(&bytes)
            .map_err(|e| Error::upstream(format!("upstream {}: {e}", host_of(url))))
    }

    #[cfg(target_arch = "wasm32")]
    async fn fetch_json(
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Value> {
        let fail = |e: worker::Error| Error::upstream(format!("upstream {}: {e}", host_of(url)));
        let h = worker::Headers::new();
        h.set("User-Agent", USER_AGENT).map_err(fail)?;
        h.set("Accept", "application/json").map_err(fail)?;
        for (k, v) in headers {
            h.set(k, v).map_err(fail)?;
        }
        let mut init = worker::RequestInit::new();
        if let Some(b) = body {
            h.set("Content-Type", "application/json").map_err(fail)?;
            init.with_method(worker::Method::Post)
                .with_body(Some(serde_json::to_string(b).unwrap_or_default().into()));
        } else {
            init.with_method(worker::Method::Get)
                .with_cf_properties(worker::CfProperties {
                    cache_ttl: Some(3600),
                    cache_everything: Some(true),
                    ..Default::default()
                });
        }
        init.with_headers(h);
        let req = worker::Request::new_with_init(url, &init).map_err(fail)?;
        let mut res = worker::Fetch::Request(req).send().await.map_err(fail)?;
        if !(200..300).contains(&res.status_code()) {
            return Err(Error::upstream(format!(
                "upstream {}: {}",
                res.status_code(),
                host_of(url)
            )));
        }
        let _ = method;
        res.json::<Value>().await.map_err(fail)
    }

    // ---------- Text ----------

    /// Like JavaScript's `encodeURIComponent`.
    pub fn enc(s: &str) -> String {
        s.bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect()
    }

    /// Percent-decoding; invalid sequences stay as they are.
    pub fn pct_decode(s: &str) -> String {
        let b = s.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            let hex = |c: u8| (c as char).to_digit(16);
            if b[i] == b'%' && i + 2 < b.len() {
                if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                    out.push((h * 16 + l) as u8);
                    i += 3;
                    continue;
                }
            }
            out.push(b[i]);
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    /// HTML snippet (e.g. Commons metadata) to plain text.
    pub fn plain(html: &str) -> String {
        let mut s = String::with_capacity(html.len());
        let mut in_tag = false;
        for c in html.chars() {
            match c {
                '<' => in_tag = true,
                '>' if in_tag => {
                    in_tag = false;
                    s.push(' ');
                }
                _ if !in_tag => s.push(c),
                _ => {}
            }
        }
        if in_tag {
            // A lone "<" is text, not a tag.
            return collapse(&html.replace("&amp;", "&"));
        }
        let s = s
            .replace("&amp;", "&")
            .replace("&quot;", "\"")
            .replace("&#039;", "'")
            .replace("&#39;", "'")
            .replace("&nbsp;", " ");
        collapse(&s)
    }

    /// Collapses whitespace to single spaces and trims.
    pub fn collapse(s: &str) -> String {
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// "123.4", "2:03" or "1:02:03" in seconds.
    pub fn seconds(v: &str) -> Option<u64> {
        let v = v.trim();
        if v.is_empty() {
            return None;
        }
        let mut acc = 0.0f64;
        for part in v.split(':') {
            acc = acc * 60.0 + part.trim().parse::<f64>().ok()?;
        }
        acc.is_finite().then(|| acc.round() as u64)
    }

    /// Public domain (incl. PD mark) or CC0 only. Anything else, including a missing license, is not free.
    pub fn is_free(license: &str) -> bool {
        let s = license.trim().to_lowercase();
        s.contains("creativecommons.org/publicdomain/zero/")
            || s.contains("creativecommons.org/publicdomain/mark/")
            || ["cc0", "cc-zero", "public domain", "pd-"]
                .iter()
                .any(|p| s.starts_with(p))
            || s == "pd"
    }

    /// Codec name of the standard for a MIME type, `None` if the standard does not know it.
    pub fn codec_of(mime: &str) -> Option<&'static str> {
        Some(match mime.to_lowercase().as_str() {
            "audio/mpeg" | "audio/mp3" => "mp3",
            "audio/ogg" | "application/ogg" => "vorbis",
            "audio/opus" => "opus",
            "audio/flac" | "audio/x-flac" => "flac",
            "audio/mp4" | "audio/aac" => "aac",
            _ => return None,
        })
    }

    // ---------- Matching (docs/SOURCE-API.md, section 7; same rules as web/match.js) ----------

    const DROP: &[&str] = &[
        "feat",
        "ft",
        "with",
        "official",
        "video",
        "audio",
        "lyric",
        "lyrics",
        "visualiser",
        "visualizer",
        "hd",
        "4k",
        "remaster",
        "remastered",
    ];
    const KEEP: &[&str] = &[
        "live",
        "remix",
        "mix",
        "edit",
        "acoustic",
        "instrumental",
        "version",
        "sped up",
        "slowed",
        "cover",
        "karaoke",
    ];

    /// Whether `s` contains one of `words` as a whole word (ASCII word boundaries like JavaScript's `\b`).
    fn has_word(s: &str, words: &[&str]) -> bool {
        let is_word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        words.iter().any(|w| {
            s.match_indices(w).any(|(i, _)| {
                !is_word(s[..i].chars().next_back()) && !is_word(s[i + w.len()..].chars().next())
            })
        })
    }

    /// Normalizes titles and artist names for comparison.
    pub fn norm(text: &str) -> String {
        use unicode_normalization::UnicodeNormalization;
        let s: String = text
            .to_lowercase()
            .nfkd()
            .filter(|c| !('\u{0300}'..='\u{036f}').contains(c))
            .collect();
        // Bracketed additions: keep versions, drop fluff, otherwise keep the content.
        let mut out = String::with_capacity(s.len());
        let mut rest = s.as_str();
        while let Some(open) = rest.find(['(', '[']) {
            out.push_str(&rest[..open]);
            let after = &rest[open + 1..];
            match after.find([')', ']']) {
                Some(close) => {
                    let inner = &after[..close];
                    if has_word(inner, KEEP) || !has_word(inner, DROP) {
                        out.push_str(&format!(" {inner} "));
                    } else {
                        out.push(' ');
                    }
                    rest = &after[close + 1..];
                }
                None => {
                    out.push_str(&rest[open..open + 1]);
                    rest = after;
                }
            }
        }
        out.push_str(rest);
        // " feat. …" up to the end goes.
        let cut = out
            .char_indices()
            .filter(|(_, c)| c.is_whitespace())
            .map(|(i, c)| (i, i + c.len_utf8()))
            .find(|&(_, after)| {
                let tail = &out[after..];
                ["featuring", "feat.", "feat", "ft.", "ft"].iter().any(|w| {
                    tail.starts_with(w)
                        && tail[w.len()..]
                            .chars()
                            .next()
                            .is_some_and(char::is_whitespace)
                })
            });
        if let Some((i, _)) = cut {
            out.truncate(i);
        }
        let out = out.replace('&', " and ");
        let out: String = out
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == ' ' {
                    c
                } else {
                    ' '
                }
            })
            .collect();
        collapse(&out)
    }

    /// Name of the first artist of a track object (`artists` as objects or strings, or `artist`).
    pub fn primary_artist(t: &Value) -> String {
        let a = &t["artists"][0];
        a["name"]
            .as_str()
            .or(a.as_str())
            .or(t["artist"].as_str())
            .unwrap_or("")
            .to_string()
    }

    /// Are `a` and `b` the same song?
    pub fn same_track(a: &Value, b: &Value) -> bool {
        let s = |v: &Value, k: &str| v[k].as_str().filter(|s| !s.is_empty()).map(str::to_string);
        if let (Some(x), Some(y)) = (s(a, "isrc"), s(b, "isrc")) {
            return x.eq_ignore_ascii_case(&y);
        }
        if let (Some(x), Some(y)) = (s(a, "ytId"), s(b, "ytId")) {
            return x == y;
        }
        if norm(a["title"].as_str().unwrap_or("")) != norm(b["title"].as_str().unwrap_or("")) {
            return false;
        }
        if norm(&primary_artist(a)) != norm(&primary_artist(b)) {
            return false;
        }
        match (
            a["duration"].as_f64().filter(|d| *d > 0.0),
            b["duration"].as_f64().filter(|d| *d > 0.0),
        ) {
            (Some(x), Some(y)) => (x - y).abs() <= 3.0,
            _ => true,
        }
    }

    // ---------- Routing ----------

    fn has(feature: &str) -> bool {
        manifest::FEATURES.contains(&feature)
    }

    fn manifest_json(cx: &Ctx) -> Value {
        let extra = catalog::manifest_extra(cx);
        let pick = |var: &str, key: &str, default: &str| -> Value {
            cx.var(var)
                .map(Value::from)
                .or_else(|| extra[key].as_str().map(Value::from))
                .unwrap_or_else(|| {
                    if default.is_empty() {
                        Value::Null
                    } else {
                        default.into()
                    }
                })
        };
        let formats: Vec<Value> = manifest::FORMATS
            .iter()
            .map(|(codec, bitrate)| match bitrate {
                Some(b) => json!({ "codec": codec, "bitrate": b }),
                None => json!({ "codec": codec }),
            })
            .collect();
        let mut m = json!({
            "muzic": 1,
            "name": pick("SOURCE_NAME", "name", manifest::NAME),
            "short": pick("SOURCE_SHORT", "short", manifest::SHORT),
            "description": pick("", "description", manifest::DESCRIPTION),
            "auth": if cx.password().is_some() { "password" } else { "none" },
            "features": manifest::FEATURES,
            "formats": formats,
            "contact": pick("SOURCE_CONTACT", "contact", ""),
        });
        if let Some(o) = m.as_object_mut() {
            o.retain(|_, v| !v.is_null() && v.as_array().is_none_or(|a| !a.is_empty()));
        }
        m
    }

    fn info_page(cx: &Ctx) -> String {
        let m = manifest_json(cx);
        let esc = |s: &str| {
            s.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        };
        let name = esc(m["name"].as_str().unwrap_or(""));
        format!(
            "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<title>{name} – Muzic source</title><style>body{{margin:0;min-height:100vh;display:grid;place-items:center;background:#192332;color:#e7eef6;font:18px/1.5 system-ui,sans-serif}}\
main{{max-width:560px;padding:32px;background:#243650;border-radius:13.5px;margin:16px}}h1{{color:#f0484e;font-size:24px;margin:0 0 8px}}\
code{{background:#121a26;padding:3px 8px;border-radius:6px;word-break:break-all}}p{{color:#c8d2df}}</style></head>\
<body><main><h1>{name}</h1><p>This is a <b>Muzic source</b>, not a website to browse.</p>\
<p>Add this address in Muzic under “Sources”:</p><p><code>{}</code></p>{}</main></body></html>",
            esc(&cx.base_url()),
            if cx.password().is_some() {
                "<p>This source is password protected.</p>"
            } else {
                ""
            }
        )
    }

    /// Answers one request according to docs/SOURCE-API.md.
    pub async fn handle(req: Req, env: &Env) -> Resp {
        if req.method == "OPTIONS" {
            return Resp::new(204);
        }
        if !matches!(req.method.as_str(), "GET" | "HEAD" | "POST") {
            return Resp::error(&Error::new(405, "method not allowed"));
        }
        let cx = Ctx { env, req: &req };
        match route(&cx).await {
            Ok(r) => r,
            Err(e) => {
                if e.status >= 500 {
                    eprintln!("{} {}: {}", req.method, req.path, e.message);
                }
                Resp::error(&e)
            }
        }
    }

    async fn route(cx: &Ctx<'_>) -> Result<Resp> {
        let path = cx.req.path.trim_end_matches('/');
        if path.is_empty() {
            return Ok(Resp::html(info_page(cx)));
        }
        if path == "/muzic.json" {
            return Ok(Resp::json(&manifest_json(cx)).max_age(300));
        }
        if let Some(r) = catalog::extra(cx).await {
            return r;
        }
        if !authorized(cx) {
            return Err(Error::new(401, "password missing or wrong"));
        }
        let seg = cx.req.segments();
        let id = seg.get(1).map(String::as_str).unwrap_or("");
        let post = cx.req.method == "POST";
        let need_post = || {
            if post {
                Ok(())
            } else {
                Err(Error::new(405, "use POST"))
            }
        };
        let first = seg.first().map(String::as_str).unwrap_or("");
        if !has(first) && !matches!(first, "track" | "stream") {
            return Err(Error::unsupported());
        }
        let value = match first {
            "search" => {
                let q: String = cx
                    .req
                    .param("q")
                    .unwrap_or_default()
                    .trim()
                    .chars()
                    .take(200)
                    .collect();
                if q.is_empty() {
                    json!({ "tracks": [], "albums": [], "artists": [], "playlists": [] })
                } else {
                    catalog::search(cx, &q).await?
                }
            }
            "suggest" => {
                let q: String = cx
                    .req
                    .param("q")
                    .unwrap_or_default()
                    .trim()
                    .chars()
                    .take(100)
                    .collect();
                return Ok(
                    Resp::json(&json!({ "suggestions": catalog::suggest(cx, &q).await? }))
                        .max_age(3600),
                );
            }
            "home" => {
                return Ok(Resp::json(&json!({ "sections": catalog::home(cx).await? })).max_age(300));
            }
            "track" => catalog::track(cx, id).await?,
            "stream" => {
                need_post()?;
                let format = cx.req.json()["format"].as_u64().unwrap_or(0) as usize;
                catalog::stream(cx, id, format).await?
            }
            "album" => catalog::album(cx, id).await?,
            "artist" => catalog::artist(cx, id).await?,
            "playlist" => catalog::playlist(cx, id).await?,
            "radio" => json!({ "tracks": catalog::radio(cx, id).await? }),
            "lookup" => {
                need_post()?;
                json!({ "results": lookup(cx).await })
            }
            _ => return Err(Error::unsupported()),
        };
        Ok(Resp::json(&value))
    }

    async fn lookup(cx: &Ctx<'_>) -> Vec<Value> {
        use futures_util::StreamExt;
        let body = cx.req.json();
        let wanted: Vec<Value> = body["tracks"]
            .as_array()
            .map(|a| a.iter().take(25).cloned().collect())
            .unwrap_or_default();
        futures_util::stream::iter(wanted)
            .map(|mut want| async move {
                if let Some(list) = want["artists"].as_array() {
                    want["artists"] = list
                        .iter()
                        .map(|a| {
                            if a.is_string() {
                                json!({ "name": a })
                            } else {
                                a.clone()
                            }
                        })
                        .collect();
                }
                catalog::lookup(cx, &want)
                    .await
                    .ok()
                    .flatten()
                    .unwrap_or(Value::Null)
            })
            .buffered(6)
            .collect()
            .await
    }

    // ---------- Start: Cloudflare Worker ----------

    #[cfg(target_arch = "wasm32")]
    const _: () = assert!(
        manifest::CLOUDFLARE,
        "this source cannot run as a Cloudflare Worker"
    );

    #[cfg(target_arch = "wasm32")]
    pub async fn worker_fetch(
        mut req: worker::Request,
        env: worker::Env,
    ) -> worker::Result<worker::Response> {
        let url = req.url()?;
        let headers: Vec<(String, String)> = req
            .headers()
            .entries()
            .map(|(k, v)| (k.to_lowercase(), v))
            .collect();
        let method = req.method().to_string().to_uppercase();
        let body = if method == "POST" {
            req.bytes().await.unwrap_or_default()
        } else {
            Vec::new()
        };
        let mut vars = HashMap::new();
        for key in SHARED_VARS.iter().chain(manifest::VARS) {
            let value = env
                .var(key)
                .map(|v| v.to_string())
                .or_else(|_| env.secret(key).map(|v| v.to_string()));
            if let Ok(v) = value {
                vars.insert(key.to_string(), v);
            }
        }
        let r = Req {
            method,
            path: url.path().to_string(),
            query: url.query().unwrap_or("").to_string(),
            headers,
            body,
            origin: url.origin().ascii_serialization(),
        };
        let resp = handle(r, &Env::new(vars)).await;
        let out = match resp.body {
            Body::Empty => worker::Response::empty()?,
            Body::Bytes(b) => worker::Response::from_bytes(b)?,
        };
        let h = worker::Headers::new();
        for (k, v) in &resp.headers {
            h.set(k, v)?;
        }
        Ok(out.with_status(resp.status).with_headers(h))
    }

    // ---------- Start: local server ----------

    /// Serves this source on `listener` until the task is dropped.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn serve(listener: tokio::net::TcpListener, env: Env) -> std::io::Result<()> {
        use axum::body::to_bytes;
        let env = std::sync::Arc::new(env);
        let app = axum::Router::new().fallback(move |req: axum::extract::Request| {
            let env = env.clone();
            async move {
                let (parts, body) = req.into_parts();
                let headers: Vec<(String, String)> = parts
                    .headers
                    .iter()
                    .filter_map(|(k, v)| {
                        Some((k.as_str().to_lowercase(), v.to_str().ok()?.to_string()))
                    })
                    .collect();
                let host = parts
                    .headers
                    .get("host")
                    .and_then(|h| h.to_str().ok())
                    .unwrap_or("localhost")
                    .to_string();
                let r = Req {
                    method: parts.method.as_str().to_uppercase(),
                    path: parts.uri.path().to_string(),
                    query: parts.uri.query().unwrap_or("").to_string(),
                    headers,
                    body: to_bytes(body, 1 << 20)
                        .await
                        .map(|b| b.to_vec())
                        .unwrap_or_default(),
                    origin: format!("http://{host}"),
                };
                let resp = handle(r, &env).await;
                let mut b = axum::http::Response::builder().status(resp.status);
                for (k, v) in &resp.headers {
                    b = b.header(k, v);
                }
                let body = match resp.body {
                    Body::Empty => axum::body::Body::empty(),
                    Body::Bytes(v) => axum::body::Body::from(v),
                    Body::Stream(s) => s,
                };
                b.body(body).unwrap_or_default()
            }
        });
        axum::serve(listener, app).await
    }

    /// Standalone start: `PORT` (default `manifest::PORT`) and all variables from the environment.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn run() {
        let port: u16 = std::env::var("PORT")
            .ok()
            .and_then(|p| p.parse().ok())
            .unwrap_or(manifest::PORT);
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        rt.block_on(async move {
            let listener = tokio::net::TcpListener::bind(("0.0.0.0", port))
                .await
                .expect("bind port");
            eprintln!(
                "Muzic source \"{}\" listening on port {port}",
                manifest::NAME
            );
            serve(listener, Env::from_process()).await.expect("server");
        });
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn is_free_accepts_pd_and_cc0_only() {
            for ok in [
                "Public domain",
                "CC0",
                "CC0 1.0",
                "PD-old",
                "pd",
                "http://creativecommons.org/publicdomain/zero/1.0/",
                "https://creativecommons.org/publicdomain/mark/1.0/",
            ] {
                assert!(is_free(ok), "{ok}");
            }
            for no in [
                "CC BY 3.0",
                "CC BY-SA 4.0",
                "http://creativecommons.org/licenses/by/3.0/",
                "",
                "GFDL",
                "Copyrighted",
            ] {
                assert!(!is_free(no), "{no}");
            }
        }

        #[test]
        fn seconds_parses_numbers_and_clock_times() {
            assert_eq!(seconds("123.6"), Some(124));
            assert_eq!(seconds("2:03"), Some(123));
            assert_eq!(seconds("1:02:03"), Some(3723));
            assert_eq!(seconds(""), None);
            assert_eq!(seconds("abc"), None);
        }

        #[test]
        fn plain_strips_html() {
            assert_eq!(
                plain("<bdi><a href=\"x\">Fr&eacute; Chopin</a></bdi> &amp; Co"),
                "Fr&eacute; Chopin & Co"
            );
        }

        #[test]
        fn norm_and_same_track() {
            assert_eq!(norm("Café (Remastered 2011)"), "cafe");
            assert_eq!(norm("Song (Live) [Official Video]"), "song live");
            assert_eq!(norm("Song feat. Someone"), "song");
            assert_eq!(norm("Rock & Roll!"), "rock and roll");
            let a = json!({ "title": "Hello (Remastered)", "artists": [{ "name": "Adele" }], "duration": 295 });
            let b = json!({ "title": "Hello", "artists": ["ADELE"], "duration": 297 });
            let c = json!({ "title": "Hello", "artists": ["Adele"], "duration": 320 });
            assert!(same_track(&a, &b));
            assert!(!same_track(&a, &c));
            assert!(same_track(
                &json!({ "isrc": "gbbkS1500214" }),
                &json!({ "isrc": "GBBKS1500214", "title": "x" })
            ));
        }

        #[test]
        fn encoding_round_trip() {
            assert_eq!(enc("a b/ü"), "a%20b%2F%C3%BC");
            assert_eq!(pct_decode("a%20b%2F%C3%BC"), "a b/ü");
            assert_eq!(pct_decode("100%"), "100%");
            let r = Req {
                query: "q=a+b%26c&x".into(),
                ..Default::default()
            };
            assert_eq!(r.param("q").as_deref(), Some("a b&c"));
            assert_eq!(r.param("x").as_deref(), Some(""));
        }

        #[test]
        fn signed_links() {
            let env = Env::new(HashMap::from([
                ("SOURCE_PASSWORD".into(), "pw".into()),
                ("SIGNING_SECRET".into(), "s".into()),
            ]));
            let req = Req::default();
            let cx = Ctx {
                env: &env,
                req: &req,
            };
            let q = signed_query(&cx, "song", 60);
            let req2 = Req {
                query: q.trim_start_matches('?').into(),
                ..Default::default()
            };
            let cx2 = Ctx {
                env: &env,
                req: &req2,
            };
            assert!(check_signature(&cx2, "song"));
            assert!(!check_signature(&cx2, "other"));
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[worker::event(fetch)]
pub async fn fetch(
    req: worker::Request,
    env: worker::Env,
    _ctx: worker::Context,
) -> worker::Result<worker::Response> {
    shared::worker_fetch(req, env).await
}

#[cfg(not(target_arch = "wasm32"))]
pub use shared::{Env, serve};

/// Entry point of the binary; unused in the library.
#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code)]
pub fn main() {
    shared::run();
}
