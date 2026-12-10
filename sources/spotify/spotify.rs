//! MuzicStream source "Spotify": plays Spotify songs with your own Spotify account (Premium), nothing else.
//! Search, metadata and covers come from the backend (Hub); the player asks `lookup` with the song's
//! open.spotify.com link. To play, the source runs Spotify's official Web Playback SDK in a hidden Edge
//! window (very quiet, so nothing is heard), captures that window's audio (Windows process loopback)
//! and serves it as an uncompressed WAV stream, so the player's equalizer and effects work on it.
//! Runs on: Windows only (desktop app, `cargo run`). Standard: docs/SOURCE-API.md.
//!
//! Settings: PORT (default 8091), DATA_DIR (login and browser profile, default ./spotify-data) and the
//! shared ones. Set up at http://127.0.0.1:PORT/login on the computer running this source, with the
//! Client ID of your own app from the Spotify Developer Dashboard.
//! Audio comes in real time: one song at a time, seeking restarts the song at that point.
//! Automating Spotify violates Spotify's terms and can get the account banned. Run it at your own risk,
//! for your own account only: do not share it with others.

// ==== 1. MANIFEST ====

pub mod manifest {
    pub const NAME: &str = "Spotify";
    pub const SHORT: &str = "SPOT";
    pub const DESCRIPTION: &str = "Plays Spotify songs with your own Spotify account (Premium), Windows only. Needs a backend for search. Set up at /login on the computer running it.";
    pub const FEATURES: &[&str] = &["search", "lookup"];
    /// (codec, bitrate in kbps): uncompressed 48 kHz 16-bit stereo, captured from Spotify's player
    pub const FORMATS: &[(&str, Option<u32>)] = &[("pcm", Some(1536))];
    /// Whether this source can run as a Cloudflare Worker.
    pub const CLOUDFLARE: bool = false;
    /// Whether this source serves files from a folder the operator picks. It reads the folder from `FOLDER`.
    pub const FOLDER: bool = false;
    /// Environment variables this source reads in addition to the shared ones.
    pub const VARS: &[&str] = &[];
    /// Default port when started on its own.
    pub const PORT: u16 = 8091;
    /// Page to set the source up on, opened from the desktop app's settings (optional constant).
    pub const SETUP: &str = "/login";
}

// ==== 2. CATALOG ====

pub mod catalog {
    use crate::shared::*;
    use base64::Engine;
    use serde_json::{Value, json};
    use std::path::PathBuf;
    use std::sync::Mutex;

    const SCOPES: &str = "streaming user-read-email user-read-private user-modify-playback-state user-read-playback-state";
    /// Validity of signed audio links.
    const STREAM_TTL: u64 = 6 * 3600;
    /// Volume of the hidden player: inaudible, and the capture scales it back up (Windows mixes in float, nothing is lost).
    pub(crate) const VOLUME: f32 = 0.0001;
    const RATE: u64 = 48_000;
    /// Bytes per second of the WAV stream (16-bit stereo).
    const BPS: u64 = RATE * 4;
    const WAV_HEADER: u64 = 44;

    // ---------- Settings and login ----------

    fn data_dir() -> PathBuf {
        std::env::var("DATA_DIR").ok().filter(|d| !d.is_empty()).map_or_else(|| PathBuf::from("spotify-data"), PathBuf::from)
    }

    pub(crate) fn base() -> String {
        let port = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(crate::manifest::PORT);
        format!("http://127.0.0.1:{port}")
    }

    /// Spotify only sends the browser back to the address registered in the app, so the login always
    /// returns to this port, whatever port the source runs on (the desktop app picks its own).
    const LOGIN_PORT: u16 = 8091;

    fn redirect_uri() -> String {
        format!("http://127.0.0.1:{LOGIN_PORT}/login")
    }

    /// Answers on LOGIN_PORT as well (once), if the source runs on another port.
    fn listen_for_login() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            tokio::spawn(async {
                if let Ok(l) = tokio::net::TcpListener::bind(("127.0.0.1", LOGIN_PORT)).await {
                    let _ = crate::shared::serve(l, Env::from_process()).await;
                }
            });
        });
    }

    fn not_set_up() -> Error {
        Error::new(503, format!("Spotify is not set up: open {}/login on the computer running this source", base()))
    }

    pub(crate) fn spotify_err(e: impl std::fmt::Display) -> Error {
        Error::upstream(format!("Spotify: {e}"))
    }

    /// `{ client_id, refresh_token }` in DATA_DIR/config.json.
    fn config() -> Value {
        std::fs::read(data_dir().join("config.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| json!({}))
    }

    fn save_config(c: &Value) -> Result<()> {
        let path = data_dir().join("config.json");
        std::fs::create_dir_all(data_dir()).and_then(|_| std::fs::write(&path, c.to_string())).map_err(|e| Error::new(500, format!("saving {}: {e}", path.display())))
    }

    fn set_up() -> bool {
        config()["refresh_token"].is_string()
    }

    struct Token {
        access: String,
        expires: u64,
    }
    static TOKEN: Mutex<Option<Token>> = Mutex::new(None);
    /// PKCE verifiers of logins in progress, by state.
    static PENDING: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
    }

    fn random() -> String {
        let mut buf = [0u8; 32];
        getrandom::fill(&mut buf).expect("random numbers");
        b64(&buf)
    }

    fn challenge(verifier: &str) -> String {
        use sha2::Digest;
        b64(&sha2::Sha256::digest(verifier.as_bytes()))
    }

    /// POSTs a form to Spotify's token endpoint, keeps the tokens and returns the access token.
    async fn token_request(form: &[(&str, &str)]) -> Result<String> {
        let body = form.iter().map(|(k, v)| format!("{k}={}", enc(v))).collect::<Vec<_>>().join("&");
        let r = client()
            .post("https://accounts.spotify.com/api/token")
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await
            .map_err(spotify_err)?;
        let status = r.status();
        let v: Value = serde_json::from_slice(&r.bytes().await.map_err(spotify_err)?).unwrap_or_default();
        let access = match v["access_token"].as_str() {
            Some(a) if status.is_success() => a.to_string(),
            _ if status.as_u16() == 400 => return Err(not_set_up()),
            _ => return Err(spotify_err(format!("login {status}: {}", v["error_description"].as_str().unwrap_or("")))),
        };
        if let Some(refresh) = v["refresh_token"].as_str() {
            let mut c = config();
            c["refresh_token"] = refresh.into();
            save_config(&c)?;
        }
        let expires = now() + v["expires_in"].as_u64().unwrap_or(3600).saturating_sub(60);
        *TOKEN.lock().unwrap() = Some(Token { access: access.clone(), expires });
        Ok(access)
    }

    pub(crate) async fn access_token() -> Result<String> {
        if let Some(t) = TOKEN.lock().unwrap().as_ref().filter(|t| t.expires > now()) {
            return Ok(t.access.clone());
        }
        let c = config();
        let (Some(id), Some(refresh)) = (c["client_id"].as_str(), c["refresh_token"].as_str()) else { return Err(not_set_up()) };
        token_request(&[("grant_type", "refresh_token"), ("refresh_token", refresh), ("client_id", id)]).await
    }

    /// Only from this computer: through a tunnel, someone else could swap in their account or take the token.
    fn local(cx: &Ctx) -> bool {
        let host = cx.req.header("host").unwrap_or("");
        let host = host.rsplit_once(':').map_or(host, |(h, p)| if p.chars().all(|c| c.is_ascii_digit()) { h } else { host });
        matches!(host, "127.0.0.1" | "localhost" | "[::1]") && cx.req.header("x-forwarded-for").is_none() && cx.req.header("cf-connecting-ip").is_none()
    }

    fn esc(s: &str) -> String {
        s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
    }

    fn page(body: &str) -> Resp {
        Resp::html(format!(
            "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Spotify – MuzicStream</title>\
<style>body{{margin:0;min-height:100vh;display:grid;place-items:center;background:#192332;color:#e7eef6;font:17px/1.5 system-ui,sans-serif}}\
main{{max-width:600px;padding:32px;background:#243650;border-radius:13.5px;margin:16px}}h1{{color:#1ed760;font-size:24px;margin:0 0 8px}}\
a.b,button{{display:inline-block;background:#1ed760;color:#000;padding:10px 20px;border:0;border-radius:99px;text-decoration:none;font:600 16px system-ui,sans-serif;cursor:pointer}}\
input{{width:100%;box-sizing:border-box;padding:10px;border-radius:8px;border:1px solid #4a5d78;background:#121a26;color:#e7eef6;font:16px monospace;margin:8px 0}}\
p,li{{color:#c8d2df}}code{{background:#121a26;padding:2px 6px;border-radius:5px}}</style></head>\
<body><main><h1>Spotify</h1>{body}</main></body></html>"
        ))
    }

    fn setup_page(note: &str) -> Resp {
        let c = config();
        let id = c["client_id"].as_str().unwrap_or("");
        let state = if set_up() { "<p>✅ Logged in. You can play Spotify songs in MuzicStream.</p>" } else { "<p>Needs Spotify Premium. One-time setup:</p>" };
        page(&format!(
            "{note}{state}<ol><li>Open the <a href=\"https://developer.spotify.com/dashboard\" target=\"_blank\" style=\"color:#1ed760\">Spotify Developer Dashboard</a> and create an app.</li>\
<li>Redirect URI: <code>{}</code>, API: <b>Web Playback SDK</b> and <b>Web API</b>.</li><li>Copy its Client ID here and log in.</li></ol>\
<form action=\"/login\"><input name=\"client_id\" placeholder=\"Client ID\" value=\"{}\" pattern=\"[0-9a-fA-F]{{32}}\" required><button>Log in with Spotify</button></form>",
            esc(&redirect_uri()),
            esc(id)
        ))
    }

    /// `GET /login`: setup page, start of the OAuth login (with `client_id`) and where Spotify sends the browser back to.
    async fn login(cx: &Ctx<'_>) -> Result<Resp> {
        if !local(cx) {
            return Err(Error::new(403, format!("set up on the computer running this source: {}", redirect_uri())));
        }
        if let Some(err) = cx.req.param("error") {
            return Ok(setup_page(&format!("<p>Login cancelled ({}).</p>", esc(&err))));
        }
        listen_for_login();
        if let Some(id) = cx.req.param("client_id") {
            let id = id.trim().to_lowercase();
            if id.len() != 32 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
                return Ok(setup_page("<p>That is not a Client ID (32 characters 0-9, a-f).</p>"));
            }
            let mut c = config();
            if c["client_id"].as_str() != Some(id.as_str()) {
                c = json!({ "client_id": id });
            }
            save_config(&c)?;
            let (state, verifier) = (random(), random());
            let url = format!(
                "https://accounts.spotify.com/authorize?response_type=code&client_id={id}&redirect_uri={}&scope={}&state={state}&code_challenge_method=S256&code_challenge={}",
                enc(&redirect_uri()),
                enc(SCOPES),
                challenge(&verifier)
            );
            let mut pending = PENDING.lock().unwrap();
            pending.push((state, verifier));
            let excess = pending.len().saturating_sub(10);
            pending.drain(..excess);
            return Ok(Resp::new(302).header("Location", &url));
        }
        let Some(code) = cx.req.param("code") else { return Ok(setup_page("")) };
        let state = cx.req.param("state").unwrap_or_default();
        let verifier = {
            let mut pending = PENDING.lock().unwrap();
            let i = pending.iter().position(|(s, _)| *s == state).ok_or_else(|| Error::bad_request("unknown login, start again at /login"))?;
            pending.remove(i).1
        };
        let id = config()["client_id"].as_str().unwrap_or_default().to_string();
        token_request(&[("grant_type", "authorization_code"), ("code", &code), ("redirect_uri", &redirect_uri()), ("client_id", &id), ("code_verifier", &verifier)]).await?;
        #[cfg(windows)]
        player::restart();
        Ok(setup_page("<p>✅ Login worked.</p>"))
    }

    // ---------- Spotify links ----------

    /// Track ID of an open.spotify.com track link or a spotify:track: URI.
    fn track_id(link: &str) -> Option<&str> {
        let rest = link.strip_prefix("spotify:track:").or_else(|| {
            let path = link.split_once("open.spotify.com/")?.1;
            let path = path.split_once('/').filter(|(a, _)| a.starts_with("intl-")).map_or(path, |(_, b)| b);
            path.strip_prefix("track/")
        })?;
        let id = rest.split(['?', '/', '#']).next()?;
        valid_id(id).then_some(id)
    }

    fn valid_id(id: &str) -> bool {
        id.len() == 22 && id.chars().all(|c| c.is_ascii_alphanumeric())
    }

    // ---------- WAV ----------

    /// Header of a 48 kHz 16-bit stereo WAV with `data` bytes of audio.
    fn wav_header(data: u64) -> Vec<u8> {
        let data = data.min(u32::MAX as u64 - 36) as u32;
        let mut h = Vec::with_capacity(44);
        h.extend(b"RIFF");
        h.extend((36 + data).to_le_bytes());
        h.extend(b"WAVEfmt ");
        h.extend(16u32.to_le_bytes());
        h.extend(1u16.to_le_bytes());
        h.extend(2u16.to_le_bytes());
        h.extend((RATE as u32).to_le_bytes());
        h.extend((BPS as u32).to_le_bytes());
        h.extend(4u16.to_le_bytes());
        h.extend(16u16.to_le_bytes());
        h.extend(b"data");
        h.extend(data.to_le_bytes());
        h
    }

    /// Requested range (start, inclusive end) of a `Range: bytes=a-b` header.
    fn range(header: Option<&str>) -> Option<(u64, Option<u64>)> {
        let (a, b) = header?.trim().strip_prefix("bytes=")?.split_once('-')?;
        Some((a.parse().ok()?, b.parse().ok()))
    }

    // ---------- Catalog functions ----------

    pub fn manifest_extra(_cx: &Ctx) -> Value {
        if set_up() {
            return Value::Null;
        }
        json!({ "description": format!("Plays Spotify songs with your own account (Premium), Windows only. Not set up yet: open {}/login on the computer running this source.", base()) })
    }

    /// `/login` (setup), `/player…` (the hidden player page), `/audio/{id}` (signed audio) and
    /// `/events/{id}` (signed: what is done in other Spotify apps), before the password check.
    pub async fn extra(cx: &Ctx<'_>) -> Option<Result<Resp>> {
        let seg = cx.req.segments();
        match seg.first().map(String::as_str) {
            Some("login") => Some(login(cx).await),
            #[cfg(windows)]
            Some("player") if local(cx) => Some(player::route(cx, seg.get(1).map(String::as_str)).await),
            Some("audio") if seg.len() > 1 => {
                if !check_signature(cx, &seg[1]) {
                    return Some(Err(Error::new(403, "link expired or invalid")));
                }
                Some(audio(cx, &seg[1]).await)
            }
            #[cfg(windows)]
            Some("events") if seg.len() > 1 => {
                if !check_signature(cx, &seg[1]) {
                    return Some(Err(Error::new(403, "link expired or invalid")));
                }
                let after = cx.req.header("last-event-id").and_then(|v| v.trim().parse().ok());
                Some(Ok(player::events(&seg[1], after).await))
            }
            _ => None,
        }
    }

    /// Search comes from the backend; this source has no catalog of its own.
    pub async fn search(_cx: &Ctx<'_>, _q: &str) -> Result<Value> {
        Ok(json!({ "tracks": [], "albums": [], "artists": [], "playlists": [] }))
    }

    pub async fn suggest(_cx: &Ctx<'_>, _q: &str) -> Result<Value> {
        Err(Error::unsupported())
    }

    pub async fn home(_cx: &Ctx<'_>) -> Result<Value> {
        Err(Error::unsupported())
    }

    fn formats() -> Vec<Value> {
        crate::manifest::FORMATS.iter().map(|(c, b)| json!({ "codec": c, "bitrate": b, "mime": "audio/wav" })).collect()
    }

    /// Only the formats (the player compares qualities with them), no metadata.
    pub async fn track(_cx: &Ctx<'_>, id: &str) -> Result<Value> {
        if !valid_id(id) {
            return Err(Error::bad_request("invalid id"));
        }
        Ok(json!({ "track": { "id": id, "type": "track" }, "formats": formats() }))
    }

    pub async fn stream(cx: &Ctx<'_>, id: &str, _format: usize) -> Result<Value> {
        if !valid_id(id) {
            return Err(Error::bad_request("invalid id"));
        }
        if !cfg!(windows) {
            return Err(Error::new(501, "this source runs on Windows only"));
        }
        if !set_up() {
            return Err(not_set_up());
        }
        let q = signed_query(cx, id, STREAM_TTL);
        // One ticket per stream: a stream another player cut off stays refused (see `player::revoked`)
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let ticket = format!("{}-{}", now(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let q = format!("{q}{}t={ticket}", if q.is_empty() { "?" } else { "&" });
        let url = format!("{}/audio/{id}{q}", cx.base_url());
        let events = format!("{}/events/{id}{q}", cx.base_url());
        Ok(json!({ "url": url, "codec": "pcm", "bitrate": 1536, "mime": "audio/wav", "expires": now() + STREAM_TTL, "exclusive": true, "events": events }))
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

    /// Every song with a Spotify link: the wanted fields back, with the Spotify ID as its ID.
    pub async fn lookup(_cx: &Ctx<'_>, want: &Value) -> Result<Option<Value>> {
        // Answers before setup too: `stream` then says what is missing, and nothing "not found" gets cached
        if !cfg!(windows) {
            return Ok(None);
        }
        let Some(id) = want["link"].as_str().and_then(track_id) else { return Ok(None) };
        let mut t = want.clone();
        t["id"] = id.into();
        t["type"] = "track".into();
        if let Some(o) = t.as_object_mut() {
            o.remove("link");
            o.retain(|_, v| !v.is_null());
        }
        Ok(Some(t))
    }

    // ---------- Audio ----------

    /// `GET /audio/{id}`: plays the song in the hidden player from the requested byte on and streams the captured audio.
    /// The WAV has a fixed byte rate, so a byte offset is a position in the song: seeking is a new range request.
    async fn audio(cx: &Ctx<'_>, id: &str) -> Result<Resp> {
        if !valid_id(id) {
            return Err(Error::bad_request("invalid id"));
        }
        let wanted = range(cx.req.header("range"));
        let start = wanted.map_or(0, |r| r.0);
        let resp = Resp::new(if wanted.is_some() { 206 } else { 200 }).header("Content-Type", "audio/wav").header("Accept-Ranges", "bytes").header("Cache-Control", "no-store");
        // Recorded before: from the file, with no need for Spotify
        if let Ok(file) = std::fs::read(recording::path(id)) {
            return Ok(from_file(resp, file, wanted));
        }
        // No range: a download, not a player. It gets the recording of the song playing now, or plays it if nothing else plays
        if cx.req.header("range").is_none() && cx.req.method != "HEAD" {
            if recording::wait(id).await == Some(true)
                && let Ok(file) = std::fs::read(recording::path(id))
            {
                return Ok(from_file(resp, file, wanted));
            }
            if busy() {
                return Err(Error::new(409, "Spotify plays one song at a time: download this song while it plays from the start (it is recorded), or when nothing else plays"));
            }
        }
        // Probes ("fastest source", HEAD) only need the header: answer without playing anything
        if cx.req.method == "HEAD" || wanted.is_some_and(|(_, e)| e.is_some_and(|e| e < WAV_HEADER)) {
            let end = wanted.and_then(|r| r.1).unwrap_or(WAV_HEADER - 1).min(WAV_HEADER - 1);
            let h = wav_header(u32::MAX as u64);
            let part = h.get(start as usize..=end as usize).unwrap_or_default().to_vec();
            return Ok(resp.header("Content-Range", &format!("bytes {start}-{end}/*")).bytes(part));
        }
        let ticket = cx.req.param("t").unwrap_or_default();
        if player_revoked(&ticket) {
            // Cut off by another player: its media stack asks again on its own, which must not take the source back
            return Err(Error::new(409, "taken: another player plays this source now"));
        }
        play(resp, id, start, wanted, ticket).await
    }

    /// Serves (a range of) a recorded file.
    fn from_file(resp: Resp, file: Vec<u8>, wanted: Option<(u64, Option<u64>)>) -> Resp {
        let total = file.len() as u64;
        let Some((start, end)) = wanted else { return resp.bytes(file) };
        let end = end.unwrap_or(total.saturating_sub(1)).min(total.saturating_sub(1));
        if start >= total || start > end {
            return Resp::new(416).header("Content-Range", &format!("bytes */{total}"));
        }
        resp.header("Content-Range", &format!("bytes {start}-{end}/{total}")).bytes(file[start as usize..=end as usize].to_vec())
    }

    /// Is a song of this source playing for someone right now?
    fn player_revoked(ticket: &str) -> bool {
        #[cfg(windows)]
        return player::revoked(ticket);
        #[cfg(not(windows))]
        {
            let _ = ticket;
            false
        }
    }

    fn busy() -> bool {
        #[cfg(windows)]
        return player::busy();
        #[cfg(not(windows))]
        false
    }

    /// Songs that played from start to end, kept losslessly as WAV files for downloads (and replays).
    #[cfg_attr(not(windows), allow(dead_code))]
    mod recording {
        use super::*;
        use tokio::sync::watch;

        /// How many recordings are kept (about 40 MB each).
        const KEEP: usize = 10;

        fn dir() -> PathBuf {
            data_dir().join("recordings")
        }

        pub fn path(id: &str) -> PathBuf {
            dir().join(format!("{id}.wav"))
        }

        /// The recording in progress: song and whether it got saved (`None` while recording).
        static CURRENT: Mutex<Option<(String, watch::Receiver<Option<bool>>)>> = Mutex::new(None);

        pub struct Recorder {
            id: String,
            want: usize,
            pcm: Vec<u8>,
            done: watch::Sender<Option<bool>>,
        }

        /// Starts recording song `id`, played from its start.
        pub fn start(id: &str, duration_ms: u64) -> Recorder {
            let (done, rx) = watch::channel(None);
            *CURRENT.lock().unwrap() = Some((id.to_string(), rx));
            let want = (duration_ms * RATE / 1000 * 4) as usize;
            Recorder { id: id.to_string(), want, pcm: Vec::with_capacity(want), done }
        }

        impl Recorder {
            pub fn push(&mut self, pcm: &[u8]) {
                let n = (self.want - self.pcm.len()).min(pcm.len());
                self.pcm.extend_from_slice(&pcm[..n]);
            }

            /// Saves the song if it was recorded to its end.
            pub fn finish(self) {
                let ok = self.pcm.len() == self.want && save(&self.id, &self.pcm).is_ok();
                let _ = self.done.send(Some(ok));
            }
        }

        fn save(id: &str, pcm: &[u8]) -> std::io::Result<()> {
            std::fs::create_dir_all(dir())?;
            let tmp = dir().join(format!("{id}.part"));
            let mut file = wav_header(pcm.len() as u64);
            file.extend_from_slice(pcm);
            std::fs::write(&tmp, file)?;
            std::fs::rename(&tmp, path(id))?;
            // Only the newest ones stay
            let mut all: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir())?
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "wav"))
                .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
                .collect();
            all.sort_by(|a, b| b.0.cmp(&a.0));
            for (_, p) in all.into_iter().skip(KEEP) {
                let _ = std::fs::remove_file(p);
            }
            Ok(())
        }

        /// If song `id` is being recorded: waits until it ends, `Some(true)` if it got saved.
        pub async fn wait(id: &str) -> Option<bool> {
            let mut rx = CURRENT.lock().unwrap().as_ref().filter(|(i, _)| i == id).map(|(_, rx)| rx.clone())?;
            rx.wait_for(|v| v.is_some()).await.ok().and_then(|v| *v)
        }
    }

    #[cfg(not(windows))]
    async fn play(_resp: Resp, _id: &str, _start: u64, _wanted: Option<(u64, Option<u64>)>, _ticket: String) -> Result<Resp> {
        Err(Error::new(501, "this source runs on Windows only"))
    }

    /// Audio held back before the first bytes go out: 3 s.
    #[cfg(windows)]
    const PREBUFFER: usize = (RATE * 4 * 3) as usize;

    #[cfg(windows)]
    async fn play(resp: Resp, id: &str, start: u64, wanted: Option<(u64, Option<u64>)>, ticket: String) -> Result<Resp> {
        // Frame the playback starts at; bytes before `start` in that frame are dropped
        let frame = start.saturating_sub(WAV_HEADER) / 4;
        let position_ms = frame * 1000 / RATE;
        let session = player::play(id, position_ms, ticket).await?;
        let total = WAV_HEADER + session.duration_ms * RATE / 1000 * 4;
        if start >= total {
            session.stop();
            return Ok(Resp::new(416).header("Content-Range", &format!("bytes */{total}")));
        }
        let end = wanted.and_then(|r| r.1).unwrap_or(total - 1).min(total - 1);
        let mut resp = resp.header("Content-Length", &(end - start + 1).to_string());
        if wanted.is_some() {
            resp = resp.header("Content-Range", &format!("bytes {start}-{end}/{total}"));
        }
        let header = wav_header(total - WAV_HEADER);
        let mut first = header.get(start as usize..).unwrap_or_default().to_vec();
        let skip = (start.max(WAV_HEADER) - WAV_HEADER - frame * 4) as usize;
        let (tx, rx) = tokio::sync::mpsc::channel::<std::io::Result<Vec<u8>>>(16);
        let left = end - start + 1;
        // Played from the start to the end: record it
        let mut rec = (frame == 0 && end == total - 1).then(|| recording::start(id, session.duration_ms));
        std::thread::spawn(move || {
            let mut left = left;
            let mut skip = skip;
            let send = |mut chunk: Vec<u8>, left: &mut u64| -> bool {
                chunk.truncate((*left).min(chunk.len() as u64) as usize);
                *left -= chunk.len() as u64;
                tx.blocking_send(Ok(chunk)).is_ok()
            };
            if !first.is_empty() && !send(std::mem::take(&mut first), &mut left) {
                return session.stop();
            }
            // The first seconds go out at once, so the player keeps them as a lead against hiccups
            let mut held = Vec::new();
            let mut primed = false;
            session.capture(|mut pcm: Vec<u8>| {
                if let Some(r) = rec.as_mut() {
                    r.push(&pcm);
                }
                if left == 0 {
                    return false;
                }
                let s = skip.min(pcm.len());
                pcm.drain(..s);
                skip -= s;
                if !primed {
                    held.extend_from_slice(&pcm);
                    if held.len() < PREBUFFER {
                        return true;
                    }
                    primed = true;
                    pcm = std::mem::take(&mut held);
                }
                send(pcm, &mut left) && left > 0
            });
            if !held.is_empty() {
                send(held, &mut left);
            }
            if let Some(r) = rec {
                r.finish();
            }
            session.stop();
        });
        let chunks = futures_util::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|c| (c, rx)) });
        let mut resp = resp;
        resp.body = Body::Stream(axum::body::Body::from_stream(chunks));
        Ok(resp)
    }

    // ---------- The hidden player (Windows) ----------

    #[cfg(windows)]
    mod player {
        use super::*;
        use std::process::{Child, Command};
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::time::{Duration, Instant};
        use tokio::sync::watch;

        /// What the player page reported last.
        #[derive(Clone, Default, Debug)]
        pub struct State {
            pub device: Option<String>,
            pub track: Option<String>,
            pub duration_ms: u64,
            pub paused: bool,
            pub position_ms: u64,
            /// Songs before the current one in the player's list (it plays the song twice: a skip in another app moves on).
            pub prev: u64,
            pub error: Option<String>,
            /// When this report arrived.
            pub at: Option<Instant>,
        }

        fn state() -> &'static watch::Sender<State> {
            static S: std::sync::OnceLock<watch::Sender<State>> = std::sync::OnceLock::new();
            S.get_or_init(|| watch::channel(State::default()).0)
        }

        /// Edge, kept in a job object so it ends with this source.
        struct Browser {
            child: Child,
            _job: windows::Win32::Foundation::HANDLE,
        }
        unsafe impl Send for Browser {}
        static BROWSER: Mutex<Option<Browser>> = Mutex::new(None);
        /// Playback generation: a newer request stops the capture of older ones.
        static GENERATION: AtomicU64 = AtomicU64::new(0);

        fn edge_path() -> Option<PathBuf> {
            ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"]
                .iter()
                .filter_map(|v| std::env::var(v).ok())
                .map(|d| PathBuf::from(d).join(r"Microsoft\Edge\Application\msedge.exe"))
                .find(|p| p.is_file())
        }

        fn kill_on_close(child: &Child) -> windows::core::Result<windows::Win32::Foundation::HANDLE> {
            use std::os::windows::io::AsRawHandle;
            use windows::Win32::Foundation::HANDLE;
            use windows::Win32::System::JobObjects::*;
            unsafe {
                let job = CreateJobObjectW(None, windows::core::PCWSTR::null())?;
                let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as *const _, std::mem::size_of_val(&info) as u32)?;
                AssignProcessToJobObject(job, HANDLE(child.as_raw_handle()))?;
                Ok(job)
            }
        }

        /// Starts Edge with the player page if it is not running. Returns its process ID.
        fn ensure_browser() -> Result<u32> {
            let mut b = BROWSER.lock().unwrap();
            if let Some(br) = b.as_mut() {
                if br.child.try_wait().ok().flatten().is_none() {
                    return Ok(br.child.id());
                }
            }
            let edge = edge_path().ok_or_else(|| Error::new(500, "Microsoft Edge not found: it plays Spotify for this source"))?;
            let profile = data_dir().join("edge");
            let child = Command::new(edge)
                .arg(format!("--user-data-dir={}", profile.display()))
                .arg(format!("--app={}/player", base()))
                .args([
                    "--no-first-run",
                    "--no-default-browser-check",
                    "--disable-extensions",
                    "--disable-sync",
                    "--disable-features=msImplicitSignin,msEdgeAutoSignIn,msShowFirstRunExperience,Translate,msEdgeShoppingAssistant,AudioServiceOutOfProcess,OptimizationHints,MediaRouter",
                    "--enable-features=NetworkServiceInProcess2",
                    "--in-process-gpu",
                    "--autoplay-policy=no-user-gesture-required",
                    // Keeps playing hidden; fewer processes and no GPU for less memory
                    "--disable-background-timer-throttling",
                    "--disable-renderer-backgrounding",
                    "--disable-backgrounding-occluded-windows",
                    "--disable-gpu",
                    "--renderer-process-limit=1",
                    "--disable-site-isolation-trials",
                    "--window-position=-32000,-32000",
                    "--window-size=320,240",
                ])
                .spawn()
                .map_err(|e| Error::new(500, format!("starting Edge: {e}")))?;
            let job = kill_on_close(&child).map_err(|e| Error::new(500, format!("Edge job: {e}")))?;
            let pid = child.id();
            // Take the window off the taskbar as soon as Edge creates it
            std::thread::spawn(move || {
                for _ in 0..150 {
                    hide_windows(pid);
                    std::thread::sleep(Duration::from_millis(100));
                }
            });
            state().send_replace(State::default());
            *b = Some(Browser { child, _job: job });
            Ok(pid)
        }

        /// Takes every visible top-level window of process `pid` off the taskbar and Alt+Tab.
        fn hide_windows(pid: u32) {
            use windows::Win32::Foundation::{HWND, LPARAM};
            use windows::Win32::UI::WindowsAndMessaging::*;
            use windows::core::BOOL;
            unsafe extern "system" fn each(hwnd: HWND, pid: LPARAM) -> BOOL {
                let mut owner = 0u32;
                unsafe {
                    GetWindowThreadProcessId(hwnd, Some(&mut owner));
                    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                    if owner == pid.0 as u32 && IsWindowVisible(hwnd).as_bool() && ex & WS_EX_TOOLWINDOW.0 as isize == 0 {
                        // A hidden window makes Edge go silent; a tool window stays "visible" but has no taskbar button
                        let _ = ShowWindow(hwnd, SW_HIDE);
                        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (ex | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_APPWINDOW.0 as isize));
                        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    }
                }
                true.into()
            }
            unsafe {
                let _ = EnumWindows(Some(each), LPARAM(pid as isize));
            }
        }

        /// Closes Edge, e.g. after a new login; the next song starts it again.
        pub fn restart() {
            if let Some(mut b) = BROWSER.lock().unwrap().take() {
                let _ = b.child.kill();
            }
            *TOKEN.lock().unwrap() = None;
        }

        /// Waits until `ok` holds for the page's state, up to `secs`.
        async fn wait_for(secs: u64, ok: impl Fn(&State) -> bool) -> Option<State> {
            let mut rx = state().subscribe();
            let r = tokio::time::timeout(Duration::from_secs(secs), rx.wait_for(|s| ok(s))).await;
            r.ok().and_then(|r| r.ok()).map(|s| s.clone())
        }

        async fn web_api(method: reqwest::Method, path: &str, body: Option<Value>) -> Result<u16> {
            let token = access_token().await?;
            let mut r = client().request(method, format!("https://api.spotify.com/v1/me/player/{path}")).bearer_auth(token);
            r = match body {
                Some(b) => r.header("Content-Type", "application/json").body(b.to_string()),
                None => r.header("Content-Length", "0"),
            };
            let r = r.send().await.map_err(spotify_err)?;
            let status = r.status().as_u16();
            if !(200..300).contains(&status) && status != 404 {
                let v: Value = serde_json::from_slice(&r.bytes().await.unwrap_or_default()).unwrap_or_default();
                return Err(spotify_err(format!("{status} {}", v["error"]["message"].as_str().unwrap_or(""))));
            }
            Ok(status)
        }

        /// One song playing in the hidden player.
        pub struct Session {
            pub duration_ms: u64,
            generation: u64,
            device: String,
            capture: Option<wasapi::AudioClient>,
        }
        unsafe impl Send for Session {}

        /// Starts `id` at `position_ms` in the hidden player; capturing starts before, so nothing is missed.
        pub async fn play(id: &str, position_ms: u64, ticket: String) -> Result<Session> {
            let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
            let before = ACTIVE.lock().unwrap().take();
            // Another song ends the one playing: tell its player, so it pauses instead of failing or skipping
            if let Some(old) = before.filter(|a| a.id != id) {
                if !old.ticket.is_empty() {
                    let mut r = REVOKED.lock().unwrap();
                    r.push_back(old.ticket);
                    if r.len() > 32 {
                        r.pop_front();
                    }
                }
                announce(&old.id, vec![Remote::Taken]);
            }
            let pid = ensure_browser()?;
            let ready = wait_for(40, |s| s.device.is_some() || s.error.is_some()).await.ok_or_else(|| Error::upstream("Spotify player did not start in Edge"))?;
            if let Some(e) = ready.error.filter(|_| ready.device.is_none()) {
                return Err(spotify_err(e));
            }
            let device = ready.device.unwrap_or_default();
            // COM objects of the multithreaded apartment may move between threads
            struct Client(wasapi::AudioClient);
            unsafe impl Send for Client {}
            let capture = tokio::task::spawn_blocking(move || capture_client(pid).map(Client)).await.map_err(|e| Error::new(500, e.to_string()))??;
            let sent = Instant::now();
            let uri = format!("spotify:track:{id}");
            let body = json!({ "uris": [&uri, &uri], "position_ms": position_ms });
            if web_api(reqwest::Method::PUT, &format!("play?device_id={device}"), Some(body.clone())).await? == 404 {
                // The device got lost: start Edge again once
                restart();
                return Err(Error::upstream("Spotify player was gone, try again"));
            }
            let playing = wait_for(15, |s| s.at.is_some_and(|t| t > sent) && !s.paused && s.duration_ms > 0)
                .await
                .ok_or_else(|| Error::upstream("Spotify did not start the song (Premium needed?)"))?;
            if GENERATION.load(Ordering::SeqCst) == generation {
                *ACTIVE.lock().unwrap() = Some(Active { id: id.to_string(), last: playing.clone(), ticket });
            }
            Ok(Session { duration_ms: playing.duration_ms, generation, device, capture: Some(capture.0) })
        }

        /// A song plays for someone (from `play` until `Session::stop`).
        pub fn busy() -> bool {
            ACTIVE.lock().unwrap().is_some()
        }

        // ---------- Control from other Spotify apps ----------

        /// What another Spotify app did to the song playing here.
        #[derive(Clone, Debug, PartialEq)]
        pub enum Remote {
            Pause,
            Play,
            Next,
            Seek(u64),
            /// Another player started a song here, so this one's stream ended.
            Taken,
        }

        /// The song this source plays right now and the player's last report about it.
        struct Active {
            id: String,
            last: State,
            /// The stream's ticket (`t` in its URL).
            ticket: String,
        }

        /// Tickets of streams another player cut off.
        static REVOKED: Mutex<std::collections::VecDeque<String>> = Mutex::new(std::collections::VecDeque::new());

        pub fn revoked(ticket: &str) -> bool {
            !ticket.is_empty() && REVOKED.lock().unwrap().iter().any(|t| t == ticket)
        }
        static ACTIVE: Mutex<Option<Active>> = Mutex::new(None);

        /// The last remote actions, numbered, so a client that reconnects gets what it missed: (last number, (number, song, action)).
        static LOG: Mutex<(u64, std::collections::VecDeque<(u64, String, Remote)>)> = Mutex::new((0, std::collections::VecDeque::new()));

        /// Wakes the waiting `/events` requests.
        fn remote_tx() -> &'static tokio::sync::broadcast::Sender<()> {
            static TX: std::sync::OnceLock<tokio::sync::broadcast::Sender<()>> = std::sync::OnceLock::new();
            TX.get_or_init(|| tokio::sync::broadcast::channel(16).0)
        }

        /// Compares a report with the last one: changes this source did not make came from another app.
        fn remote_control(now: &State) {
            let mut active = ACTIVE.lock().unwrap();
            let Some(a) = active.as_mut() else { return };
            let events = changes(&a.last, now, a.last.at.map_or(0, |t| t.elapsed().as_millis() as u64));
            a.last = now.clone();
            announce(&a.id, events);
        }

        /// Hands actions for song `id` to the waiting `/events` requests.
        fn announce(id: &str, events: Vec<Remote>) {
            if events.is_empty() {
                return;
            }
            let mut log = LOG.lock().unwrap();
            for e in events {
                log.0 += 1;
                let n = log.0;
                log.1.push_back((n, id.to_string(), e));
                if log.1.len() > 32 {
                    log.1.pop_front();
                }
            }
            let _ = remote_tx().send(());
        }

        /// Remote actions between two reports `ms` apart.
        pub(super) fn changes(before: &State, now: &State, ms: u64) -> Vec<Remote> {
            let expected = before.position_ms + if before.paused { 0 } else { ms };
            if now.prev > before.prev {
                // Moved on to the second copy: a skip, unless the song simply ended
                return if expected + 3000 < before.duration_ms { vec![Remote::Next] } else { vec![] };
            }
            let mut out = Vec::new();
            if now.paused != before.paused {
                out.push(if now.paused { Remote::Pause } else { Remote::Play });
            }
            if now.position_ms.abs_diff(expected) > 2500 {
                out.push(Remote::Seek(now.position_ms));
            }
            out
        }

        /// `GET /events/{id}`: server-sent events for song `id`, `{"type": "pause" | "play" | "next" | "seek" | "taken", "position": s}`.
        /// Each answer ends after the first actions or 20 s and the client reconnects with `Last-Event-ID`:
        /// Cloudflare quick tunnels do not pass on a stream that stays open.
        pub async fn events(id: &str, after: Option<u64>) -> Resp {
            let mut rx = remote_tx().subscribe();
            let after = after.unwrap_or_else(|| LOG.lock().unwrap().0);
            let pending = || {
                let log = LOG.lock().unwrap();
                let list: Vec<Remote> = log.1.iter().filter(|(n, i, _)| *n > after && i == id).map(|(_, _, e)| e.clone()).collect();
                (log.0, list)
            };
            let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
            let (last, list) = loop {
                let (last, list) = pending();
                if !list.is_empty() || tokio::time::timeout_at(deadline, rx.recv()).await.is_err() {
                    break (last, list);
                }
            };
            let mut body = String::from("retry: 200

");
            for e in list {
                let v = match e {
                    Remote::Pause => json!({ "type": "pause" }),
                    Remote::Play => json!({ "type": "play" }),
                    Remote::Next => json!({ "type": "next" }),
                    Remote::Seek(ms) => json!({ "type": "seek", "position": ms as f64 / 1000.0 }),
                    Remote::Taken => json!({ "type": "taken" }),
                };
                body += &format!("data: {v}

");
            }
            body += &format!("id: {last}

");
            let mut resp = Resp::new(200).header("Content-Type", "text/event-stream").header("Cache-Control", "no-store");
            resp.body = Body::Bytes(body.into_bytes());
            resp
        }

        fn capture_client(pid: u32) -> Result<wasapi::AudioClient> {
            use wasapi::*;
            let _ = initialize_mta();
            let fail = |e: WasapiError| Error::new(500, format!("audio capture: {e}"));
            let mut client = AudioClient::new_application_loopback_client(pid, true).map_err(fail)?;
            let format = WaveFormat::new(32, 32, SampleType::Float, RATE as usize, 2, None);
            client.initialize_client(&format, Direction::Capture, StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: 0 }, None).map_err(fail)?;
            Ok(client)
        }

        impl Session {
            fn current(&self) -> bool {
                GENERATION.load(Ordering::SeqCst) == self.generation
            }

            /// Hands captured 16-bit PCM to `out` in real time until `out` returns false, a newer song
            /// starts or the song ends. Gaps (Edge sends nothing while silent) are filled with silence.
            pub fn capture(&self, mut out: impl FnMut(Vec<u8>) -> bool) {
                let _ = wasapi::initialize_mta();
                let Some(client) = &self.capture else { return };
                let (Ok(event), Ok(cap)) = (client.set_get_eventhandle(), client.get_audiocaptureclient()) else { return };
                if client.start_stream().is_err() {
                    return;
                }
                let gain = 1.0 / VOLUME;
                let mut queue = std::collections::VecDeque::new();
                let mut last = Instant::now();
                let mut started = false;
                while self.current() {
                    let mut pcm = Vec::new();
                    if event.wait_for_event(100).is_ok() {
                        while cap.get_next_packet_size().ok().flatten().unwrap_or(0) > 0 {
                            if cap.read_from_device_to_deque(&mut queue).is_err() {
                                break;
                            }
                        }
                        let raw: Vec<u8> = queue.drain(..queue.len() / 8 * 8).collect();
                        pcm.reserve(raw.len() / 2);
                        for f in raw.chunks_exact(4) {
                            let v = (f32::from_le_bytes([f[0], f[1], f[2], f[3]]) * gain * 32767.0).clamp(-32768.0, 32767.0) as i16;
                            pcm.extend(v.to_le_bytes());
                        }
                        started |= !pcm.is_empty();
                        last = Instant::now();
                    } else if state().borrow().paused {
                        // Paused in another app: the stream waits too
                        last = Instant::now();
                    } else if started {
                        // Silence or a stall: keep the stream in real time
                        let frames = (last.elapsed().as_micros() as u64 * RATE / 1_000_000) as usize;
                        pcm = vec![0; frames * 4];
                        last = Instant::now();
                    }
                    if !pcm.is_empty() && !out(pcm) {
                        break;
                    }
                }
                let _ = client.stop_stream();
            }

            /// Pauses the song, unless a newer one already took over.
            pub fn stop(mut self) {
                self.capture = None;
                if !self.current() {
                    return;
                }
                *ACTIVE.lock().unwrap() = None;
                let device = self.device.clone();
                if let Ok(rt) = tokio::runtime::Handle::try_current() {
                    rt.spawn(async move { web_api(reqwest::Method::PUT, &format!("pause?device_id={device}"), None).await });
                } else {
                    std::thread::spawn(move || {
                        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build();
                        if let Ok(rt) = rt {
                            let _ = rt.block_on(web_api(reqwest::Method::PUT, &format!("pause?device_id={device}"), None));
                        }
                    });
                }
            }
        }

        /// `/player` (the page), `/player/token` and `/player/state` (its reports). Only from this computer.
        pub async fn route(cx: &Ctx<'_>, sub: Option<&str>) -> Result<Resp> {
            match sub {
                None => Ok(Resp::html(PAGE.replace("{VOLUME}", &VOLUME.to_string()))),
                Some("token") => Ok(Resp::new(200).header("Content-Type", "text/plain").header("Cache-Control", "no-store").bytes(access_token().await?.into_bytes())),
                Some("state") => {
                    let v = cx.req.json();
                    let s = |k: &str| v[k].as_str().map(String::from);
                    state().send_modify(|st| {
                        if v.get("device").is_some() {
                            st.device = s("device");
                        }
                        if v.get("error").is_some() {
                            st.error = s("error");
                        }
                        if v.get("paused").is_some() {
                            st.track = s("track");
                            st.duration_ms = v["duration"].as_u64().unwrap_or(0);
                            st.paused = v["paused"].as_bool().unwrap_or(true);
                            st.position_ms = v["position"].as_u64().unwrap_or(0);
                            st.prev = v["prev"].as_u64().unwrap_or(0);
                        }
                        st.at = Some(Instant::now());
                    });
                    if v.get("paused").is_some() {
                        remote_control(&state().borrow());
                    }
                    Ok(Resp::new(204))
                }
                _ => Err(Error::not_found("page")),
            }
        }

        const PAGE: &str = r#"<!doctype html><html><head><meta charset="utf-8"><title>MuzicStream Spotify player</title></head>
<body style="background:#000;color:#888;font:12px sans-serif">MuzicStream Spotify player. Keep this window open.
<script>
const post = (o) => fetch("/player/state", { method: "POST", body: JSON.stringify(o) });
window.onSpotifyWebPlaybackSDKReady = () => {
  const player = new Spotify.Player({
    name: "MuzicStream",
    getOAuthToken: (cb) => fetch("/player/token").then((r) => r.ok ? r.text() : Promise.reject(r.status)).then(cb, (e) => post({ error: "token " + e })),
    volume: {VOLUME},
  });
  player.addListener("ready", ({ device_id }) => post({ device: device_id, error: null }));
  player.addListener("not_ready", () => post({ device: null }));
  for (const e of ["initialization_error", "authentication_error", "account_error", "playback_error"])
    player.addListener(e, ({ message }) => post({ error: e + ": " + message }));
  player.addListener("player_state_changed", (s) => {
    if (!s) return;
    const t = s.track_window.current_track;
    post({ track: t ? (t.linked_from && t.linked_from.id) || t.id : null, duration: s.duration, paused: s.paused, position: s.position, prev: s.track_window.previous_tracks.length });
  });
  player.connect();
};
</script><script src="https://sdk.scdn.co/spotify-player.js"></script></body></html>"#;
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn reads_spotify_links() {
            assert_eq!(track_id("https://open.spotify.com/track/69kOkLUCkxIZYexIgSG8rq"), Some("69kOkLUCkxIZYexIgSG8rq"));
            assert_eq!(track_id("https://open.spotify.com/intl-de/track/69kOkLUCkxIZYexIgSG8rq?si=x"), Some("69kOkLUCkxIZYexIgSG8rq"));
            assert_eq!(track_id("spotify:track:69kOkLUCkxIZYexIgSG8rq"), Some("69kOkLUCkxIZYexIgSG8rq"));
            assert_eq!(track_id("https://open.spotify.com/album/4m2880jivSbbyEGAKfITCa"), None);
            assert_eq!(track_id("https://music.youtube.com/watch?v=abc"), None);
        }

        #[test]
        fn wav_header_and_ranges() {
            let h = wav_header(BPS * 10);
            assert_eq!(h.len() as u64, WAV_HEADER);
            assert_eq!(&h[..4], b"RIFF");
            assert_eq!(u32::from_le_bytes(h[40..44].try_into().unwrap()) as u64, BPS * 10);
            assert_eq!(range(Some("bytes=0-")), Some((0, None)));
            assert_eq!(range(Some("bytes=44-1043")), Some((44, Some(1043))));
            assert_eq!(range(Some("items=1-2")), None);
        }

        #[cfg(windows)]
        #[test]
        fn remote_actions() {
            use player::{Remote, State, changes};
            let st = |pos: u64, paused: bool, prev: u64| State { position_ms: pos, paused, prev, duration_ms: 200_000, ..Default::default() };
            assert_eq!(changes(&st(10_000, false, 0), &st(11_000, false, 0), 1000), vec![]);
            assert_eq!(changes(&st(10_000, false, 0), &st(11_000, true, 0), 1000), vec![Remote::Pause]);
            assert_eq!(changes(&st(11_000, true, 0), &st(11_000, false, 0), 30_000), vec![Remote::Play]);
            assert_eq!(changes(&st(10_000, false, 0), &st(90_000, false, 0), 1000), vec![Remote::Seek(90_000)]);
            assert_eq!(changes(&st(10_000, false, 0), &st(0, false, 1), 1000), vec![Remote::Next]);
            // The song ended on its own
            assert_eq!(changes(&st(199_000, false, 0), &st(0, false, 1), 1000), vec![]);
        }

        #[test]
        fn ranges_of_recordings() {
            let file: Vec<u8> = (0..100).collect();
            let r = from_file(Resp::new(206), file.clone(), Some((10, Some(19))));
            assert!(r.headers.iter().any(|(k, v)| k == "Content-Range" && v == "bytes 10-19/100"));
            assert_eq!(from_file(Resp::new(206), file.clone(), Some((100, None))).status, 416);
            assert_eq!(from_file(Resp::new(200), file, None).status, 200);
        }

        #[test]
        fn pkce_challenge_is_base64url_sha256() {
            assert_eq!(challenge("dBjftJeZ4CVP-mJ0moQ8ckWbtMB6aD6bE-W3Mg9cY_M"), "iEBygS7VvJqtSXKGnGmcZXI1Heuj17oK9h0aX_bgwYo");
        }

        #[test]
        fn only_local_setup() {
            let env = Env::new(Default::default());
            let req = |host: &str, extra: &[(&str, &str)]| Req { headers: [("host", host)].iter().chain(extra).map(|(k, v)| (k.to_string(), v.to_string())).collect(), ..Default::default() };
            for (r, ok) in [(req("127.0.0.1:8091", &[]), true), (req("localhost:8091", &[]), true), (req("x.trycloudflare.com", &[]), false), (req("127.0.0.1:8091", &[("cf-connecting-ip", "1.2.3.4")]), false)] {
                assert_eq!(local(&Ctx { env: &env, req: &r }), ok);
            }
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
            Error { status, message: message.into() }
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
    const _: () = assert!(!(manifest::FOLDER && manifest::CLOUDFLARE), "a FOLDER source cannot run on Cloudflare");

    pub const SHARED_VARS: &[&str] = &["SOURCE_NAME", "SOURCE_SHORT", "SOURCE_CONTACT", "SOURCE_PASSWORD", "SIGNING_SECRET", "PUBLIC_URL"];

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
            self.vars.get(key).map(String::as_str).filter(|v| !v.is_empty())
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
            self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
        }
        pub fn param(&self, key: &str) -> Option<String> {
            self.query.split('&').filter_map(|p| p.split_once('=').or(Some((p, "")))).find(|(k, _)| pct_decode(k) == key).map(|(_, v)| pct_decode(&v.replace('+', " ")))
        }
        /// Decoded path segments without empty ones.
        pub fn segments(&self) -> Vec<String> {
            self.path.split('/').filter(|s| !s.is_empty()).map(pct_decode).collect()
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
        ("Access-Control-Allow-Headers", "Authorization, Content-Type, Range"),
        ("Access-Control-Allow-Methods", "GET, HEAD, POST, OPTIONS"),
        ("Access-Control-Expose-Headers", "Content-Length, Content-Range, Accept-Ranges"),
        ("Access-Control-Max-Age", "86400"),
    ];

    impl Resp {
        /// Empty response with CORS headers.
        pub fn new(status: u16) -> Self {
            Resp { status, headers: CORS.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), body: Body::Empty }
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
            Resp::new(200).header("Content-Type", "text/html; charset=utf-8").bytes(html.into_bytes())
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
            let first = |name: &str| self.req.header(name).and_then(|v| v.split(',').next()).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
            // Cloudflare (also Quick Tunnels) sends the scheme but no X-Forwarded-Host: keep the Host then
            let proto = first("x-forwarded-proto").or_else(|| self.req.header("cf-visitor").filter(|v| v.contains("\"https\"")).map(|_| "https".into()));
            match (first("x-forwarded-host"), proto) {
                (Some(host), proto) => format!("{}://{host}", proto.unwrap_or_else(|| "https".into())),
                (None, Some(proto)) => {
                    let origin = self.req.origin.trim_end_matches('/');
                    origin.split_once("://").map_or_else(|| origin.to_string(), |(_, rest)| format!("{proto}://{rest}"))
                }
                (None, None) => self.req.origin.trim_end_matches('/').to_string(),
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
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
        }
    }

    // ---------- Password and signed links ----------

    /// Comparison in constant time.
    pub fn safe_eq(a: &str, b: &str) -> bool {
        a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
    }

    pub fn authorized(cx: &Ctx) -> bool {
        match cx.password() {
            None => true,
            Some(pw) => safe_eq(cx.req.header("authorization").unwrap_or("").strip_prefix("Bearer ").unwrap_or(""), pw),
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
        let mut mac = Hmac::<sha2::Sha256>::new_from_slice(&secret(cx)).expect("HMAC accepts any key length");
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
        let exp = cx.req.param("exp").and_then(|e| e.parse::<u64>().ok()).unwrap_or(0);
        exp >= now() && safe_eq(&sign(cx, subject, exp), &cx.req.param("sig").unwrap_or_default())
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
        if let Some((_, _, v)) = CACHE.lock().unwrap().iter().find(|(k, exp, _)| k == key && *exp > t) {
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

    pub const USER_AGENT: &str = "MuzicStream-Source/1.0 (+https://github.com/eierman324/MuzicStream)";

    fn host_of(url: &str) -> &str {
        url.split("://").nth(1).and_then(|r| r.split('/').next()).unwrap_or(url)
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
        CLIENT.get_or_init(|| reqwest::Client::builder().user_agent(USER_AGENT).build().expect("HTTP client"))
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn fetch_json(method: &str, url: &str, headers: &[(&str, &str)], body: Option<&Value>) -> Result<Value> {
        let fail = |e: reqwest::Error| Error::upstream(format!("upstream {}: {e}", host_of(url)));
        let mut rb = if method == "POST" { client().post(url) } else { client().get(url) };
        rb = rb.header("Accept", "application/json");
        for (k, v) in headers {
            rb = rb.header(*k, *v);
        }
        if let Some(b) = body {
            rb = rb.header("Content-Type", "application/json").body(serde_json::to_vec(b).unwrap_or_default());
        }
        let res = rb.send().await.map_err(fail)?;
        if !res.status().is_success() {
            return Err(Error::upstream(format!("upstream {}: {}", res.status().as_u16(), host_of(url))));
        }
        let bytes = res.bytes().await.map_err(fail)?;
        serde_json::from_slice(&bytes).map_err(|e| Error::upstream(format!("upstream {}: {e}", host_of(url))))
    }

    #[cfg(target_arch = "wasm32")]
    async fn fetch_json(method: &str, url: &str, headers: &[(&str, &str)], body: Option<&Value>) -> Result<Value> {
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
            init.with_method(worker::Method::Post).with_body(Some(serde_json::to_string(b).unwrap_or_default().into()));
        } else {
            init.with_method(worker::Method::Get).with_cf_properties(worker::CfProperties { cache_ttl: Some(3600), cache_everything: Some(true), ..Default::default() });
        }
        init.with_headers(h);
        let req = worker::Request::new_with_init(url, &init).map_err(fail)?;
        let mut res = worker::Fetch::Request(req).send().await.map_err(fail)?;
        if !(200..300).contains(&res.status_code()) {
            return Err(Error::upstream(format!("upstream {}: {}", res.status_code(), host_of(url))));
        }
        let _ = method;
        res.json::<Value>().await.map_err(fail)
    }

    // ---------- Text ----------

    /// Like JavaScript's `encodeURIComponent`.
    pub fn enc(s: &str) -> String {
        s.bytes()
            .map(|b| if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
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
        let s = s.replace("&amp;", "&").replace("&quot;", "\"").replace("&#039;", "'").replace("&#39;", "'").replace("&nbsp;", " ");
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
            || ["cc0", "cc-zero", "public domain", "pd-"].iter().any(|p| s.starts_with(p))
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

    const DROP: &[&str] = &["feat", "ft", "with", "official", "video", "audio", "lyric", "lyrics", "visualiser", "visualizer", "hd", "4k", "remaster", "remastered"];
    const KEEP: &[&str] = &["live", "remix", "mix", "edit", "acoustic", "instrumental", "version", "sped up", "slowed", "cover", "karaoke"];

    /// Whether `s` contains one of `words` as a whole word (ASCII word boundaries like JavaScript's `\b`).
    fn has_word(s: &str, words: &[&str]) -> bool {
        let is_word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        words.iter().any(|w| {
            s.match_indices(w).any(|(i, _)| !is_word(s[..i].chars().next_back()) && !is_word(s[i + w.len()..].chars().next()))
        })
    }

    /// Normalizes titles and artist names for comparison.
    pub fn norm(text: &str) -> String {
        use unicode_normalization::UnicodeNormalization;
        let s: String = text.to_lowercase().nfkd().filter(|c| !('\u{0300}'..='\u{036f}').contains(c)).collect();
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
        let cut = out.char_indices().filter(|(_, c)| c.is_whitespace()).map(|(i, c)| (i, i + c.len_utf8())).find(|&(_, after)| {
            let tail = &out[after..];
            ["featuring", "feat.", "feat", "ft.", "ft"].iter().any(|w| tail.starts_with(w) && tail[w.len()..].chars().next().is_some_and(char::is_whitespace))
        });
        if let Some((i, _)) = cut {
            out.truncate(i);
        }
        let out = out.replace('&', " and ");
        let out: String = out.chars().map(|c| if c.is_alphanumeric() || c == ' ' { c } else { ' ' }).collect();
        collapse(&out)
    }

    /// Name of the first artist of a track object (`artists` as objects or strings, or `artist`).
    pub fn primary_artist(t: &Value) -> String {
        let a = &t["artists"][0];
        a["name"].as_str().or(a.as_str()).or(t["artist"].as_str()).unwrap_or("").to_string()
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
        match (a["duration"].as_f64().filter(|d| *d > 0.0), b["duration"].as_f64().filter(|d| *d > 0.0)) {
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
            cx.var(var).map(Value::from).or_else(|| extra[key].as_str().map(Value::from)).unwrap_or_else(|| if default.is_empty() { Value::Null } else { default.into() })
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
        let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let name = esc(m["name"].as_str().unwrap_or(""));
        format!(
            "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<title>{name} – MuzicStream source</title><style>body{{margin:0;min-height:100vh;display:grid;place-items:center;background:#192332;color:#e7eef6;font:18px/1.5 system-ui,sans-serif}}\
main{{max-width:560px;padding:32px;background:#243650;border-radius:13.5px;margin:16px}}h1{{color:#f0484e;font-size:24px;margin:0 0 8px}}\
code{{background:#121a26;padding:3px 8px;border-radius:6px;word-break:break-all}}p{{color:#c8d2df}}</style></head>\
<body><main><h1>{name}</h1><p>This is a <b>MuzicStream source</b>, not a website to browse.</p>\
<p>Add this address in MuzicStream under “Sources”:</p><p><code>{}</code></p>{}</main></body></html>",
            esc(&cx.base_url()),
            if cx.password().is_some() { "<p>This source is password protected.</p>" } else { "" }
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
        let need_post = || if post { Ok(()) } else { Err(Error::new(405, "use POST")) };
        let first = seg.first().map(String::as_str).unwrap_or("");
        if !has(first) && !matches!(first, "track" | "stream") {
            return Err(Error::unsupported());
        }
        let value = match first {
            "search" => {
                let q: String = cx.req.param("q").unwrap_or_default().trim().chars().take(200).collect();
                if q.is_empty() { json!({ "tracks": [], "albums": [], "artists": [], "playlists": [] }) } else { catalog::search(cx, &q).await? }
            }
            "suggest" => {
                let q: String = cx.req.param("q").unwrap_or_default().trim().chars().take(100).collect();
                return Ok(Resp::json(&json!({ "suggestions": catalog::suggest(cx, &q).await? })).max_age(3600));
            }
            "home" => return Ok(Resp::json(&json!({ "sections": catalog::home(cx).await? })).max_age(300)),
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
        let wanted: Vec<Value> = body["tracks"].as_array().map(|a| a.iter().take(25).cloned().collect()).unwrap_or_default();
        futures_util::stream::iter(wanted)
            .map(|mut want| async move {
                if let Some(list) = want["artists"].as_array() {
                    want["artists"] = list.iter().map(|a| if a.is_string() { json!({ "name": a }) } else { a.clone() }).collect();
                }
                catalog::lookup(cx, &want).await.ok().flatten().unwrap_or(Value::Null)
            })
            .buffered(6)
            .collect()
            .await
    }

    // ---------- Start: Cloudflare Worker ----------

    #[cfg(target_arch = "wasm32")]
    const _: () = assert!(manifest::CLOUDFLARE, "this source cannot run as a Cloudflare Worker");

    #[cfg(target_arch = "wasm32")]
    pub async fn worker_fetch(mut req: worker::Request, env: worker::Env) -> worker::Result<worker::Response> {
        let url = req.url()?;
        let headers: Vec<(String, String)> = req.headers().entries().map(|(k, v)| (k.to_lowercase(), v)).collect();
        let method = req.method().to_string().to_uppercase();
        let body = if method == "POST" { req.bytes().await.unwrap_or_default() } else { Vec::new() };
        let mut vars = HashMap::new();
        for key in SHARED_VARS.iter().chain(manifest::VARS) {
            let value = env.var(key).map(|v| v.to_string()).or_else(|_| env.secret(key).map(|v| v.to_string()));
            if let Ok(v) = value {
                vars.insert(key.to_string(), v);
            }
        }
        let r = Req { method, path: url.path().to_string(), query: url.query().unwrap_or("").to_string(), headers, body, origin: url.origin().ascii_serialization() };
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
                let headers: Vec<(String, String)> = parts.headers.iter().filter_map(|(k, v)| Some((k.as_str().to_lowercase(), v.to_str().ok()?.to_string()))).collect();
                let host = parts.headers.get("host").and_then(|h| h.to_str().ok()).unwrap_or("localhost").to_string();
                let r = Req {
                    method: parts.method.as_str().to_uppercase(),
                    path: parts.uri.path().to_string(),
                    query: parts.uri.query().unwrap_or("").to_string(),
                    headers,
                    body: to_bytes(body, 1 << 20).await.map(|b| b.to_vec()).unwrap_or_default(),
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

    /// Standalone start: `PORT` (default `manifest::PORT`), `HOST` (default all interfaces; the desktop
    /// app sets 127.0.0.1) and all variables from the environment.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn run() {
        let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(manifest::PORT);
        let host = std::env::var("HOST").ok().filter(|h| !h.is_empty()).unwrap_or_else(|| "0.0.0.0".into());
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
        rt.block_on(async move {
            let listener = tokio::net::TcpListener::bind((host.as_str(), port)).await.expect("bind port");
            eprintln!("MuzicStream source \"{}\" listening on port {port}", manifest::NAME);
            serve(listener, Env::from_process()).await.expect("server");
        });
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn is_free_accepts_pd_and_cc0_only() {
            for ok in ["Public domain", "CC0", "CC0 1.0", "PD-old", "pd", "http://creativecommons.org/publicdomain/zero/1.0/", "https://creativecommons.org/publicdomain/mark/1.0/"] {
                assert!(is_free(ok), "{ok}");
            }
            for no in ["CC BY 3.0", "CC BY-SA 4.0", "http://creativecommons.org/licenses/by/3.0/", "", "GFDL", "Copyrighted"] {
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
            assert_eq!(plain("<bdi><a href=\"x\">Fr&eacute; Chopin</a></bdi> &amp; Co"), "Fr&eacute; Chopin & Co");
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
            assert!(same_track(&json!({ "isrc": "gbbkS1500214" }), &json!({ "isrc": "GBBKS1500214", "title": "x" })));
        }

        #[test]
        fn encoding_round_trip() {
            assert_eq!(enc("a b/ü"), "a%20b%2F%C3%BC");
            assert_eq!(pct_decode("a%20b%2F%C3%BC"), "a b/ü");
            assert_eq!(pct_decode("100%"), "100%");
            let r = Req { query: "q=a+b%26c&x".into(), ..Default::default() };
            assert_eq!(r.param("q").as_deref(), Some("a b&c"));
            assert_eq!(r.param("x").as_deref(), Some(""));
        }

        #[test]
        fn signed_links() {
            let env = Env::new(HashMap::from([("SOURCE_PASSWORD".into(), "pw".into()), ("SIGNING_SECRET".into(), "s".into())]));
            let req = Req::default();
            let cx = Ctx { env: &env, req: &req };
            let q = signed_query(&cx, "song", 60);
            let req2 = Req { query: q.trim_start_matches('?').into(), ..Default::default() };
            let cx2 = Ctx { env: &env, req: &req2 };
            assert!(check_signature(&cx2, "song"));
            assert!(!check_signature(&cx2, "other"));
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[worker::event(fetch)]
pub async fn fetch(req: worker::Request, env: worker::Env, _ctx: worker::Context) -> worker::Result<worker::Response> {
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
