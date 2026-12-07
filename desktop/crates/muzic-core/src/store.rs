//! Local storage (SQLite): sources, settings, favorites, history, playlists.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::Error;
use crate::model::{Playlist, Song};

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
CREATE TABLE IF NOT EXISTS playlists (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT NOT NULL,
    origin     TEXT,
    thumb      TEXT,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS playlist_songs (
    playlist INTEGER NOT NULL,
    pos      INTEGER NOT NULL,
    key      TEXT NOT NULL,
    song     TEXT NOT NULL,
    PRIMARY KEY (playlist, key)
);
";

/// Maximum number of entries the history keeps.
const HISTORY_MAX: i64 = 2000;

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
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
        Ok(Store { conn: Mutex::new(conn) })
    }

    pub fn open_in_memory() -> Result<Store, Error> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Store { conn: Mutex::new(conn) })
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
        self.conn().execute("DELETE FROM favorites WHERE key = ?1", [key])?;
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
        let mut st = conn.prepare("SELECT song FROM favorites ORDER BY added_at DESC, rowid DESC")?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.filter_map(|r| r.ok()).filter_map(|s| serde_json::from_str(&s).ok()).collect())
    }

    // ---------- History ----------

    pub fn push_history(&self, song: &Song) -> Result<(), Error> {
        let json = serde_json::to_string(song).map_err(|e| Error::Store(e.to_string()))?;
        let conn = self.conn();
        conn.execute("INSERT INTO history(key, song, played_at) VALUES (?1, ?2, ?3)", params![song.key, json, now()])?;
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
        let rows = st.query_map([limit as i64], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        Ok(rows
            .filter_map(|r| r.ok())
            .filter_map(|(s, t)| serde_json::from_str(&s).ok().map(|song| (song, t)))
            .collect())
    }

    pub fn clear_history(&self) -> Result<(), Error> {
        self.conn().execute("DELETE FROM history", [])?;
        Ok(())
    }

    // ---------- Playlists ----------

    /// `origin`: link of the imported playlist, if any.
    pub fn create_playlist(&self, name: &str, origin: Option<&str>, thumb: Option<&str>) -> Result<i64, Error> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO playlists(name, origin, thumb, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![name, origin, thumb, now()],
        )?;
        Ok(conn.last_insert_rowid())
    }

    /// Newest first.
    pub fn playlists(&self) -> Result<Vec<Playlist>, Error> {
        let conn = self.conn();
        let mut st = conn.prepare(
            "SELECT p.id, p.name, p.origin, p.thumb, (SELECT COUNT(*) FROM playlist_songs s WHERE s.playlist = p.id)
             FROM playlists p ORDER BY p.created_at DESC, p.id DESC",
        )?;
        let rows = st.query_map([], |r| {
            Ok(Playlist { id: r.get(0)?, name: r.get(1)?, origin: r.get(2)?, thumb: r.get(3)?, count: r.get::<_, i64>(4)? as usize })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn playlist_songs(&self, id: i64) -> Result<Vec<Song>, Error> {
        let conn = self.conn();
        let mut st = conn.prepare("SELECT song FROM playlist_songs WHERE playlist = ?1 ORDER BY pos")?;
        let rows = st.query_map([id], |r| r.get::<_, String>(0))?;
        Ok(rows.filter_map(|r| r.ok()).filter_map(|s| serde_json::from_str(&s).ok()).collect())
    }

    /// Appends the songs; songs already in the playlist are skipped. Returns how many were added.
    pub fn add_to_playlist(&self, id: i64, songs: &[Song]) -> Result<usize, Error> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let mut pos: i64 = tx.query_row("SELECT COALESCE(MAX(pos), -1) FROM playlist_songs WHERE playlist = ?1", [id], |r| r.get(0))?;
        let mut added = 0;
        for song in songs {
            let json = serde_json::to_string(song).map_err(|e| Error::Store(e.to_string()))?;
            pos += 1;
            added += tx.execute(
                "INSERT OR IGNORE INTO playlist_songs(playlist, pos, key, song) VALUES (?1, ?2, ?3, ?4)",
                params![id, pos, song.key, json],
            )?;
        }
        tx.commit()?;
        Ok(added)
    }

    /// Saves new data (locations, cover) of songs already in the playlist.
    pub fn update_playlist_songs(&self, id: i64, songs: &[Song]) -> Result<(), Error> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for song in songs {
            let json = serde_json::to_string(song).map_err(|e| Error::Store(e.to_string()))?;
            tx.execute("UPDATE playlist_songs SET song = ?3 WHERE playlist = ?1 AND key = ?2", params![id, song.key, json])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn remove_from_playlist(&self, id: i64, key: &str) -> Result<(), Error> {
        self.conn().execute("DELETE FROM playlist_songs WHERE playlist = ?1 AND key = ?2", params![id, key])?;
        Ok(())
    }

    pub fn delete_playlist(&self, id: i64) -> Result<(), Error> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM playlist_songs WHERE playlist = ?1", [id])?;
        tx.execute("DELETE FROM playlists WHERE id = ?1", [id])?;
        tx.commit()?;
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
            artists: vec![Link { name: "X".into(), r#ref: None }],
            album: None,
            dur: Some(100.0),
            thumb: None,
            explicit: false,
            isrc: None,
            yt_id: None,
            alts: vec![Alt { src: "s1".into(), id: key.into() }],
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
        let keys: Vec<String> = s.history(10).unwrap().into_iter().map(|(x, _)| x.key).collect();
        assert_eq!(keys, ["c", "a", "b"]);
    }

    #[test]
    fn playlists_keep_order_and_skip_duplicates() {
        let s = Store::open_in_memory().unwrap();
        let id = s.create_playlist("Mix", Some("https://open.spotify.com/playlist/x"), None).unwrap();
        assert_eq!(s.add_to_playlist(id, &[song("a"), song("b"), song("a")]).unwrap(), 2);
        assert_eq!(s.add_to_playlist(id, &[song("c"), song("b")]).unwrap(), 1);
        let keys: Vec<String> = s.playlist_songs(id).unwrap().into_iter().map(|x| x.key).collect();
        assert_eq!(keys, ["a", "b", "c"]);
        let all = s.playlists().unwrap();
        assert_eq!((all.len(), all[0].count, all[0].origin.as_deref()), (1, 3, Some("https://open.spotify.com/playlist/x")));
        let mut b = song("b");
        b.thumb = Some("cover".into());
        s.update_playlist_songs(id, &[b]).unwrap();
        assert_eq!(s.playlist_songs(id).unwrap()[1].thumb.as_deref(), Some("cover"));
        s.remove_from_playlist(id, "b").unwrap();
        assert_eq!(s.playlist_songs(id).unwrap().len(), 2);
        s.delete_playlist(id).unwrap();
        assert!(s.playlists().unwrap().is_empty() && s.playlist_songs(id).unwrap().is_empty());
    }
}
