//! Account and sync with the backend (docs/BACKEND-API.md, sections Accounts and Sync), like
//! web/sync.js: the library stays in the store, the backend keeps a copy. A "shadow" keeps a
//! hash of each record as last synced, so a sync sends only what changed here (and deletions).

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::library::{self, Change};
use crate::store::now;
use crate::{Error, Muzic};

const KEY_ACCOUNT: &str = "account";
const KEY_SHADOW: &str = "syncShadow";
const KEY_SEQ: &str = "syncSeq";
const MAX_CHANGES: usize = 500;
const MAX_BYTES: usize = 1_200_000;

/// Login at a backend.
/// shortcut: the token is kept in the app's database, not in the system keychain; move it there
/// when other apps on the device are a concern.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub email: String,
    pub url: String,
    pub token: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum SyncStatus {
    #[default]
    Idle,
    Syncing,
    /// Unix time of the last sync
    Ok(i64),
    Failed(String),
}

#[derive(Default)]
pub(crate) struct SyncState {
    run: tokio::sync::Mutex<()>,
    status: Mutex<SyncStatus>,
    /// Store revision after the last sync (nothing to send while it is unchanged)
    synced_rev: AtomicU64,
}

#[derive(Deserialize)]
struct Pull {
    seq: i64,
    #[serde(default)]
    more: bool,
    #[serde(default)]
    changes: Vec<Change>,
}

/// FNV-1a over the record without `alts`: locations change often and every device finds its own.
fn hash(data: &Value) -> String {
    fn strip(v: &Value) -> Value {
        match v {
            Value::Object(m) => Value::Object(m.iter().filter(|(k, _)| *k != "alts").map(|(k, v)| (k.clone(), strip(v))).collect()),
            Value::Array(a) => Value::Array(a.iter().map(strip).collect()),
            v => v.clone(),
        }
    }
    let s = strip(data).to_string();
    let mut h: u32 = 0x811c9dc5;
    for b in s.bytes() {
        h = (h ^ b as u32).wrapping_mul(0x01000193);
    }
    format!("{h:x}")
}

impl Muzic {
    /// The login at the current backend, if any.
    pub fn account(&self) -> Option<Account> {
        self.store().get::<Account>(KEY_ACCOUNT).filter(|a| !a.token.is_empty() && a.url == self.backend().url())
    }

    pub fn sync_status(&self) -> SyncStatus {
        self.sync_state().status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    fn set_status(&self, s: SyncStatus) {
        if let Ok(mut st) = self.sync_state().status.lock() {
            *st = s;
        }
        self.notify();
    }

    async fn api(&self, method: reqwest::Method, path: &str, body: Option<Value>, token: Option<&str>) -> Result<Value, Error> {
        let base = self.backend().url();
        if base.is_empty() {
            return Err(Error::Invalid("No backend set".into()));
        }
        let mut req = self.http().request(method, format!("{base}{path}")).timeout(Duration::from_secs(30));
        if let Some(t) = token {
            req = req.bearer_auth(t);
        }
        if let Some(b) = body {
            req = req.json(&b);
        }
        let res = req.send().await.map_err(|e| Error::Invalid(format!("Backend not reachable: {e}")))?;
        let status = res.status();
        let data: Value = res.json().await.unwrap_or(Value::Null);
        if status == reqwest::StatusCode::UNAUTHORIZED && token.is_some() {
            self.forget();
        }
        if !status.is_success() {
            return Err(Error::Invalid(data["error"].as_str().map(str::to_string).unwrap_or_else(|| format!("HTTP {status}"))));
        }
        Ok(data)
    }

    async fn authed(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> Result<Value, Error> {
        let a = self.account().ok_or_else(|| Error::Invalid("not logged in".into()))?;
        self.api(method, path, body, Some(&a.token)).await
    }

    /// Whether the current backend offers accounts and sync.
    /// Sends a login code to `email`.
    pub async fn send_code(&self, email: &str) -> Result<(), Error> {
        self.api(reqwest::Method::POST, "v1/auth/email/start", Some(json!({ "email": email })), None).await.map(|_| ())
    }

    /// Logs in with the code from the mail, then merges the library with the account.
    pub async fn login(&self, email: &str, code: &str) -> Result<(), Error> {
        let device = format!("MuzicStream Desktop · {}", std::env::consts::OS);
        let r = self.api(reqwest::Method::POST, "v1/auth/email/verify", Some(json!({ "email": email, "code": code, "device": device })), None).await?;
        let token = r["token"].as_str().ok_or_else(|| Error::Invalid("no token".into()))?;
        let email = r["user"]["email"].as_str().unwrap_or(email).to_string();
        self.store().set(KEY_ACCOUNT, &Account { email, url: self.backend().url(), token: token.into() })?;
        self.reset_sync()?;
        self.sync_now().await
    }

    /// Reports to the backend's source index where a source hosted here runs now (`None`: offline).
    /// Returns its fixed address (docs/BACKEND-API.md, "Fixed addresses for hosted sources").
    pub async fn report_source(&self, id: &str, url: Option<&str>) -> Result<Option<String>, Error> {
        let path = format!("v1/source-index/{id}");
        match url {
            Some(u) => Ok(self.authed(reqwest::Method::PUT, &path, Some(json!({ "url": u }))).await?["url"].as_str().map(str::to_string)),
            None => self.authed(reqwest::Method::DELETE, &path, None).await.map(|_| None),
        }
    }

    /// Ends the session; the library stays on this device.
    pub async fn logout(&self) {
        let _ = self.authed(reqwest::Method::POST, "v1/auth/logout", None).await;
        self.forget();
    }

    /// Deletes the account and its data at the backend (needs a fresh code from `send_code`).
    pub async fn delete_account(&self, code: &str) -> Result<(), Error> {
        self.authed(reqwest::Method::DELETE, "v1/me", Some(json!({ "code": code }))).await?;
        self.forget();
        Ok(())
    }

    fn forget(&self) {
        let _ = self.store().set(KEY_ACCOUNT, &Value::Null);
        let _ = self.reset_sync();
        self.set_status(SyncStatus::Idle);
    }

    fn reset_sync(&self) -> Result<(), Error> {
        self.store().set(KEY_SHADOW, &Value::Null)?;
        self.store().set(KEY_SEQ, &0)
    }

    /// Whether the library changed since the last sync.
    pub fn needs_sync(&self) -> bool {
        self.account().is_some() && self.store().revision() != self.sync_state().synced_rev.load(Ordering::Relaxed)
    }

    /// Sends local changes, then fetches the backend's. Does nothing when not logged in.
    pub async fn sync_now(&self) -> Result<(), Error> {
        if self.account().is_none() {
            return Ok(());
        }
        let Ok(_guard) = self.sync_state().run.try_lock() else { return Ok(()) };
        self.set_status(SyncStatus::Syncing);
        let r = self.run_sync().await;
        self.sync_state().synced_rev.store(self.store().revision(), Ordering::Relaxed);
        self.set_status(match &r {
            Ok(()) => SyncStatus::Ok(now()),
            Err(e) => SyncStatus::Failed(e.to_string()),
        });
        r
    }

    async fn run_sync(&self) -> Result<(), Error> {
        let mut shadow = match self.store().get::<HashMap<String, String>>(KEY_SHADOW) {
            Some(s) => s,
            None => {
                // First sync on this device: take the account's data first, merging with what is here
                let mut s = HashMap::new();
                self.pull(&mut s, true).await?;
                s
            }
        };
        self.push(&mut shadow).await?;
        self.pull(&mut shadow, false).await
    }

    async fn push(&self, shadow: &mut HashMap<String, String>) -> Result<(), Error> {
        let recs = library::records(self.store(), &self.all())?;
        let t = now() * 1000;
        let mut out: Vec<(String, Option<String>, Value)> = Vec::new();
        for (k, r) in &recs {
            let h = hash(&r.data);
            if shadow.get(k) != Some(&h) {
                out.push((k.clone(), Some(h), json!({ "collection": r.collection, "id": r.id, "updated": t, "data": r.data })));
            }
        }
        for k in shadow.keys().filter(|k| !recs.contains_key(*k)) {
            if let Some((c, id)) = k.split_once('/') {
                out.push((k.clone(), None, json!({ "collection": c, "id": id, "updated": t, "deleted": true })));
            }
        }
        // In pieces the backend accepts (count and size)
        let mut rest = out.into_iter().peekable();
        while rest.peek().is_some() {
            let mut batch = Vec::new();
            let mut size = 0;
            while let Some(next) = rest.peek() {
                let n = next.2.to_string().len();
                if batch.len() >= MAX_CHANGES || (!batch.is_empty() && size + n > MAX_BYTES) {
                    break;
                }
                size += n;
                batch.extend(rest.next());
            }
            let changes: Vec<&Value> = batch.iter().map(|b| &b.2).collect();
            self.authed(reqwest::Method::POST, "v1/sync", Some(json!({ "changes": changes }))).await?;
            for (k, h, _) in batch {
                match h {
                    Some(h) => shadow.insert(k, h),
                    None => shadow.remove(&k),
                };
            }
            self.store().set(KEY_SHADOW, &*shadow)?;
        }
        Ok(())
    }

    async fn pull(&self, shadow: &mut HashMap<String, String>, merge: bool) -> Result<(), Error> {
        let mut seq: i64 = if merge { 0 } else { self.store().get(KEY_SEQ).unwrap_or(0) };
        let mut changed = false;
        loop {
            let v = self.authed(reqwest::Method::GET, &format!("v1/sync?since={seq}"), None).await?;
            let r: Pull = serde_json::from_value(v).map_err(|e| Error::Invalid(format!("Sync answer: {e}")))?;
            if !r.changes.is_empty() {
                // On the first sync, records that exist on both sides stay out of the shadow, so
                // the merged version is sent back
                let before = if merge { Some(library::records(self.store(), &self.all())?) } else { None };
                let done = library::apply(self.store(), &self.all(), r.changes, merge)?;
                // The shadow gets the record as this device stores it, so a song whose source is
                // unknown here is not sent back without that location.
                // shortcut: a later local edit of such a record does send it back without it.
                let now_recs = library::records(self.store(), &self.all())?;
                for k in done {
                    if before.as_ref().is_some_and(|b| b.contains_key(&k)) {
                        continue;
                    }
                    match now_recs.get(&k) {
                        Some(rec) => shadow.insert(k, hash(&rec.data)),
                        None => shadow.remove(&k),
                    };
                }
                changed = true;
            }
            seq = r.seq;
            if !r.more {
                break;
            }
        }
        self.store().set(KEY_SHADOW, &*shadow)?;
        self.store().set(KEY_SEQ, &seq)?;
        if changed {
            self.notify();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_ignores_locations() {
        let a = json!({ "song": { "id": "x", "title": "T", "alts": [{ "src": "a", "id": "1" }] }, "at": 1 });
        let b = json!({ "song": { "id": "x", "title": "T", "alts": [] }, "at": 1 });
        let c = json!({ "song": { "id": "x", "title": "U", "alts": [] }, "at": 1 });
        assert_eq!(hash(&a), hash(&b));
        assert_ne!(hash(&a), hash(&c));
    }

    /// Against a running backend: MUZIC_SYNC_URL and MUZIC_SYNC_TOKEN (from a login with curl).
    #[tokio::test]
    #[ignore]
    async fn live_sync() {
        let (Ok(url), Ok(token)) = (std::env::var("MUZIC_SYNC_URL"), std::env::var("MUZIC_SYNC_TOKEN")) else { return };
        let core = Muzic::new(std::sync::Arc::new(crate::Store::open_in_memory().unwrap()));
        core.backend().set_url(&url).unwrap();
        core.store().set(KEY_ACCOUNT, &Account { email: "t".into(), url: core.backend().url(), token }).unwrap();
        let song = crate::Song { key: "dGVzdA".into(), link: "https://x.org/track/1".into(), title: "Desktop test".into(), artists: vec![], album: None, dur: None, thumb: None, explicit: false, isrc: None, yt_id: None, alts: vec![] };
        core.store().add_favorite_at(&song, 5).unwrap();
        core.sync_now().await.unwrap();
        assert!(matches!(core.sync_status(), SyncStatus::Ok(_)));
        assert!(!core.needs_sync());
        // Records of other devices arrived (shadow holds every record)
        let shadow: HashMap<String, String> = core.store().get(KEY_SHADOW).unwrap();
        println!("{} records, playlists here: {:?}", shadow.len(), core.store().playlists().unwrap().iter().map(|p| p.name.clone()).collect::<Vec<_>>());
        assert!(shadow.contains_key("favorites/dGVzdA"));
    }
}
