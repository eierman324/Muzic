//! Client for a MuzicStream backend (docs/BACKEND-API.md) – port of `web/backend.js`.
//! The backend keeps accounts, syncs the library (`sync.rs`) and recognizes audio files;
//! music comes only from the sources.

use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::store::Store;
use crate::{Error, normalize_url};

pub const DEFAULT_URL: &str = "https://hub.muzic.stream/";
const KEY_URL: &str = "backend";

pub struct Backend {
    http: reqwest::Client,
    store: Arc<Store>,
    url: RwLock<String>,
    /// After a failure the backend is left alone for a minute.
    down_until: Mutex<Option<Instant>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Info {
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub features: Vec<String>,
}

impl Backend {
    pub fn new(http: reqwest::Client, store: Arc<Store>) -> Backend {
        let url = store.get(KEY_URL).unwrap_or_else(|| DEFAULT_URL.to_string());
        Backend { http, store, url: RwLock::new(url), down_until: Mutex::new(None) }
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

    /// `None` on 404.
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

    /// Title and artist of an audio fingerprint (`POST /v1/identify`); `None` if unknown.
    /// A failure does not count as the backend being down: sync goes on.
    pub async fn identify(&self, fingerprint: &str, duration: f64) -> Result<Option<(String, String)>, Error> {
        #[derive(Deserialize)]
        struct Match {
            title: String,
            #[serde(default)]
            artist: String,
        }
        #[derive(Deserialize)]
        struct Answer {
            r#match: Option<Match>,
            error: Option<String>,
        }
        let fail = |m: String| Error::Invalid(format!("Backend: {m}"));
        let body = serde_json::json!({ "fingerprint": fingerprint, "duration": duration.round() });
        let r = self.http.post(format!("{}v1/identify", self.url())).json(&body).timeout(Duration::from_secs(25)).send().await.map_err(|e| fail(e.without_url().to_string()))?;
        let status = r.status();
        let answer: Option<Answer> = r.json().await.ok();
        match answer {
            Some(a) if status.is_success() => Ok(a.r#match.map(|m| (m.title, m.artist))),
            a => Err(fail(a.and_then(|a| a.error).unwrap_or_else(|| format!("HTTP {}", status.as_u16())))),
        }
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
}
