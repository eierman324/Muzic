//! Local storage (SQLite): sources, settings, favorites, history, queue.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::Error;
use crate::model::Song;

pub struct Store {
    conn: Mutex<Connection>,
}

const SCHEMA: &str = "
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
CREATE TABLE IF NOT EXISTS kv (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS favorites (
    key      TEXT PRIMARY KEY,
    song     TEXT NOT NULL,
    added_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS history (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    key       TEXT NOT NULL,
    song      TEXT NOT NULL,
    played_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS history_played ON history(played_at DESC);
";

/// Maximum number of entries the history keeps.
const HISTORY_MAX: i64 = 2000;

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Store {
    /// The app's data folder, e.g. `%APPDATA%\eierman\Muzic\data` on Windows.
    /// `MUZIC_DATA` sets a different folder (e.g. for testing).
    pub fn default_dir() -> Option<PathBuf> {
        if let Some(d) = std::env::var_os("MUZIC_DATA").filter(|d| !d.is_empty()) {
            return Some(PathBuf::from(d));
        }
        directories::ProjectDirs::from("cc", "eierman", "Muzic").map(|d| d.data_dir().to_path_buf())
    }

    pub fn open(path: &Path) -> Result<Store, Error> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| Error::Store(e.to_string()))?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        Ok(Store {
            conn: Mutex::new(conn),
        })
    }

    pub fn open_in_memory() -> Result<Store, Error> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Store {
            conn: Mutex::new(conn),
        })
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    // ---------- Key/value ----------

    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        let v: Option<String> = self
            .conn()
            .query_row("SELECT value FROM kv WHERE key = ?1", [key], |r| r.get(0))
            .optional()
            .ok()
            .flatten();
        v.and_then(|s| serde_json::from_str(&s).ok())
    }

    pub fn set<T: Serialize + ?Sized>(&self, key: &str, value: &T) -> Result<(), Error> {
        let json = serde_json::to_string(value).map_err(|e| Error::Store(e.to_string()))?;
        self.conn().execute(
            "INSERT INTO kv(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, json],
        )?;
        Ok(())
    }

    // ---------- Favorites ----------

    pub fn add_favorite(&self, song: &Song) -> Result<(), Error> {
        let json = serde_json::to_string(song).map_err(|e| Error::Store(e.to_string()))?;
        self.conn().execute(
            "INSERT INTO favorites(key, song, added_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET song = excluded.song",
            params![song.key, json, now()],
        )?;
        Ok(())
    }

    pub fn remove_favorite(&self, key: &str) -> Result<(), Error> {
        self.conn()
            .execute("DELETE FROM favorites WHERE key = ?1", [key])?;
        Ok(())
    }

    pub fn is_favorite(&self, key: &str) -> bool {
        self.conn()
            .query_row("SELECT 1 FROM favorites WHERE key = ?1", [key], |_| Ok(()))
            .optional()
            .ok()
            .flatten()
            .is_some()
    }

    /// Newest first.
    pub fn favorites(&self) -> Result<Vec<Song>, Error> {
        let conn = self.conn();
        let mut st =
            conn.prepare("SELECT song FROM favorites ORDER BY added_at DESC, rowid DESC")?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows
            .filter_map(|r| r.ok())
            .filter_map(|s| serde_json::from_str(&s).ok())
            .collect())
    }

    // ---------- History ----------

    pub fn push_history(&self, song: &Song) -> Result<(), Error> {
        let json = serde_json::to_string(song).map_err(|e| Error::Store(e.to_string()))?;
        let conn = self.conn();
        conn.execute(
            "INSERT INTO history(key, song, played_at) VALUES (?1, ?2, ?3)",
            params![song.key, json, now()],
        )?;
        conn.execute(
            "DELETE FROM history WHERE id NOT IN (SELECT id FROM history ORDER BY id DESC LIMIT ?1)",
            [HISTORY_MAX],
        )?;
        Ok(())
    }

    /// Recently played songs, newest first, each song only once.
    pub fn history(&self, limit: usize) -> Result<Vec<(Song, i64)>, Error> {
        let conn = self.conn();
        let mut st = conn.prepare(
            "SELECT h.song, h.played_at FROM history h
             JOIN (SELECT key, MAX(id) AS id FROM history GROUP BY key) last ON last.id = h.id
             ORDER BY h.id DESC LIMIT ?1",
        )?;
        let rows = st.query_map([limit as i64], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        Ok(rows
            .filter_map(|r| r.ok())
            .filter_map(|(s, t)| serde_json::from_str(&s).ok().map(|song| (song, t)))
            .collect())
    }

    pub fn clear_history(&self) -> Result<(), Error> {
        self.conn().execute("DELETE FROM history", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Alt, Link};

    fn song(key: &str) -> Song {
        Song {
            key: key.into(),
            title: format!("Title {key}"),
            artists: vec![Link {
                name: "X".into(),
                r#ref: None,
            }],
            album: None,
            dur: Some(100.0),
            thumb: None,
            explicit: false,
            isrc: None,
            yt_id: None,
            alts: vec![Alt {
                src: "s1".into(),
                id: key.into(),
            }],
        }
    }

    #[test]
    fn kv_and_favorites() {
        let s = Store::open_in_memory().unwrap();
        s.set("mode", "fast").unwrap();
        assert_eq!(s.get::<String>("mode").as_deref(), Some("fast"));
        s.add_favorite(&song("a")).unwrap();
        s.add_favorite(&song("b")).unwrap();
        assert!(s.is_favorite("a"));
        assert_eq!(s.favorites().unwrap().len(), 2);
        s.remove_favorite("a").unwrap();
        assert!(!s.is_favorite("a"));
    }

    #[test]
    fn history_dedupes_newest_first() {
        let s = Store::open_in_memory().unwrap();
        for k in ["a", "b", "a", "c"] {
            s.push_history(&song(k)).unwrap();
        }
        let keys: Vec<String> = s
            .history(10)
            .unwrap()
            .into_iter()
            .map(|(x, _)| x.key)
            .collect();
        assert_eq!(keys, ["c", "a", "b"]);
    }
}
