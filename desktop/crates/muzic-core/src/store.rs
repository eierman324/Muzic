//! Local storage (SQLite): sources, settings, favorites, history, playlists.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::Error;
use crate::model::{Card, Playlist, Song};

pub struct Store {
    conn: Mutex<Connection>,
    /// Counts changes to the library (favorites, saved pages, playlists, history), for the sync
    rev: AtomicU64,
}

const SCHEMA: &str = "
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
-- Where other sources have a song (+ cover): refetched after CACHE_TTL; not part of the library, not synced
CREATE TABLE IF NOT EXISTS lookup_cache (
    key TEXT PRIMARY KEY,
    hit TEXT NOT NULL,
    at  INTEGER NOT NULL
);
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
CREATE TABLE IF NOT EXISTS saved (
    ref      TEXT PRIMARY KEY,
    card     TEXT NOT NULL,
    added_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS playlist_songs (
    playlist INTEGER NOT NULL,
    pos      INTEGER NOT NULL,
    key      TEXT NOT NULL,
    song     TEXT NOT NULL,
    PRIMARY KEY (playlist, key)
);
";

/// How long a looked-up song location and cover stay valid (48 hours).
pub const CACHE_TTL: i64 = 48 * 3600;

/// Maximum number of entries the history keeps.
const HISTORY_MAX: i64 = 2000;

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn migrate(conn: &Connection) -> Result<(), Error> {
    conn.execute_batch(SCHEMA)?;
    conn.execute("DELETE FROM lookup_cache WHERE at <= ?1", [now() - CACHE_TTL])?;
    let has_uid = conn.prepare("SELECT 1 FROM pragma_table_info('playlists') WHERE name = 'uid'")?.exists([])?;
    if !has_uid {
        conn.execute_batch("ALTER TABLE playlists ADD COLUMN uid TEXT")?;
    }
    let missing: Vec<i64> =
        conn.prepare("SELECT id FROM playlists WHERE uid IS NULL")?.query_map([], |r| r.get(0))?.filter_map(|r| r.ok()).collect();
    for id in missing {
        conn.execute("UPDATE playlists SET uid = ?1 WHERE id = ?2", params![new_uid(), id])?;
    }
    Ok(())
}

const TABLES: [&str; 6] = ["kv", "favorites", "history", "playlists", "saved", "playlist_songs"];

/// False only for real damage; a locked file (another instance) counts as healthy.
fn healthy(conn: &Connection) -> bool {
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
    match conn.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0)) {
        Ok(s) => s == "ok",
        Err(rusqlite::Error::SqliteFailure(e, _)) => !matches!(e.code, DatabaseCorrupt | NotADatabase),
        Err(_) => true,
    }
}

/// A damaged database ("database disk image is malformed") is moved aside as
/// `<name>.broken-<time>` (with its WAL), and every row that can still be read goes into a new one.
fn salvage(path: &Path) -> Result<(), Error> {
    let io = |e: std::io::Error| Error::Store(e.to_string());
    let broken = PathBuf::from(format!("{}.broken-{}", path.display(), now()));
    std::fs::rename(path, &broken).map_err(io)?;
    for ext in ["-wal", "-shm"] {
        let side = PathBuf::from(format!("{}{ext}", path.display()));
        if side.exists() {
            std::fs::rename(&side, format!("{}{ext}", broken.display())).map_err(io)?;
        }
    }
    let conn = Connection::open(path)?;
    migrate(&conn)?;
    if conn.execute("ATTACH DATABASE ?1 AS old", [broken.to_string_lossy()]).is_err() {
        return Ok(());
    }
    for t in TABLES {
        if conn.execute(&format!("INSERT OR IGNORE INTO main.{t} SELECT * FROM old.{t}"), []).is_ok() {
            continue;
        }
        // Damaged table: copy row by row, skipping what cannot be read
        let max: i64 = conn.query_row(&format!("SELECT max(rowid) FROM old.{t}"), [], |r| r.get(0)).unwrap_or(10_000);
        let sql = format!("INSERT OR IGNORE INTO main.{t} SELECT * FROM old.{t} WHERE rowid = ?1");
        for id in 1..=max.min(1_000_000) {
            let _ = conn.execute(&sql, [id]);
        }
    }
    let _ = conn.execute_batch("DETACH DATABASE old");
    Ok(())
}

/// Random UUID (version 4) for playlists.
pub fn new_uid() -> String {
    use std::hash::{BuildHasher, Hasher};
    // RandomState is seeded randomly per instance; two hashes give 128 bits
    let part = || {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        h.finish()
    };
    let (a, b) = (part(), part());
    let a = (a & !0xf000) | 0x4000;
    let b = (b & !(0b11 << 62)) | (0b10 << 62);
    format!("{:08x}-{:04x}-{:04x}-{:04x}-{:012x}", a >> 32, (a >> 16) & 0xffff, a & 0xffff, b >> 48, b & 0xffff_ffff_ffff)
}

impl Store {
    /// The app's data folder, e.g. `%APPDATA%\eierman\Muzic\data` on Windows.
    /// `MUZIC_DATA` sets a different folder (e.g. for testing). The portable version (#67) has
    /// a file `portable` next to the program and keeps its data in `data` beside it.
    pub fn default_dir() -> Option<PathBuf> {
        if let Some(d) = std::env::var_os("MUZIC_DATA").filter(|d| !d.is_empty()) {
            return Some(PathBuf::from(d));
        }
        if let Some(dir) = Self::portable_dir() {
            return Some(dir.join("data"));
        }
        directories::ProjectDirs::from("cc", "eierman", "Muzic").map(|d| d.data_dir().to_path_buf())
    }

    /// Folder of the portable version (the program's folder, when it holds `portable`).
    pub fn portable_dir() -> Option<PathBuf> {
        let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
        dir.join("portable").is_file().then_some(dir)
    }

    pub fn open(path: &Path) -> Result<Store, Error> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| Error::Store(e.to_string()))?;
        }
        let mut conn = Connection::open(path)?;
        if !healthy(&conn) {
            drop(conn);
            salvage(path)?;
            conn = Connection::open(path)?;
        }
        migrate(&conn)?;
        Ok(Store { conn: Mutex::new(conn), rev: AtomicU64::new(0) })
    }

    pub fn open_in_memory() -> Result<Store, Error> {
        let conn = Connection::open_in_memory()?;
        migrate(&conn)?;
        Ok(Store { conn: Mutex::new(conn), rev: AtomicU64::new(0) })
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Goes up with every change to the library.
    pub fn revision(&self) -> u64 {
        self.rev.load(Ordering::Relaxed)
    }

    /// Counts a change kept outside the library tables (e.g. presets), so it gets synced.
    pub fn touch(&self) {
        self.rev.fetch_add(1, Ordering::Relaxed);
    }

    /// Connection for a library change (counts it in `revision`).
    fn write(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.rev.fetch_add(1, Ordering::Relaxed);
        self.conn()
    }

    // ---------- Lookup cache (48 h) ----------

    /// The cached JSON for `key` if it is younger than `CACHE_TTL`.
    pub fn cache_get(&self, key: &str) -> Option<String> {
        self.conn()
            .prepare_cached("SELECT hit FROM lookup_cache WHERE key = ?1 AND at > ?2")
            .and_then(|mut q| q.query_row(params![key, now() - CACHE_TTL], |r| r.get(0)).optional())
            .ok()
            .flatten()
    }

    pub fn cache_put(&self, rows: &[(String, String)]) {
        let mut conn = self.conn();
        let Ok(tx) = conn.transaction() else { return };
        for (k, v) in rows {
            let _ = tx.execute("INSERT INTO lookup_cache(key, hit, at) VALUES (?1, ?2, ?3) ON CONFLICT(key) DO UPDATE SET hit = excluded.hit, at = excluded.at", params![k, v, now()]);
        }
        let _ = tx.commit();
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
        self.add_favorite_at(song, now())
    }

    pub fn add_favorite_at(&self, song: &Song, at: i64) -> Result<(), Error> {
        let json = serde_json::to_string(song).map_err(|e| Error::Store(e.to_string()))?;
        self.write().execute(
            "INSERT INTO favorites(key, song, added_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET song = excluded.song",
            params![song.key, json, at],
        )?;
        Ok(())
    }

    pub fn remove_favorite(&self, key: &str) -> Result<(), Error> {
        self.write().execute("DELETE FROM favorites WHERE key = ?1", [key])?;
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
        Ok(self.favorites_at()?.into_iter().map(|(s, _)| s).collect())
    }

    /// Newest first, with the time each was added.
    pub fn favorites_at(&self) -> Result<Vec<(Song, i64)>, Error> {
        let conn = self.conn();
        let mut st = conn.prepare("SELECT song, added_at FROM favorites ORDER BY added_at DESC, rowid DESC")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        Ok(rows.filter_map(|r| r.ok()).filter_map(|(s, t)| serde_json::from_str(&s).ok().map(|song| (song, t))).collect())
    }

    // ---------- History ----------

    pub fn push_history(&self, song: &Song) -> Result<(), Error> {
        self.push_history_at(song, now())
    }

    /// Adds a play at time `at` (import). `history` sorts by this time.
    pub fn push_history_at(&self, song: &Song, at: i64) -> Result<(), Error> {
        let json = serde_json::to_string(song).map_err(|e| Error::Store(e.to_string()))?;
        let conn = self.write();
        conn.execute("INSERT INTO history(key, song, played_at) VALUES (?1, ?2, ?3)", params![song.key, json, at])?;
        conn.execute(
            "DELETE FROM history WHERE id NOT IN (SELECT id FROM history ORDER BY played_at DESC, id DESC LIMIT ?1)",
            [HISTORY_MAX],
        )?;
        Ok(())
    }

    /// Recently played songs, newest first, each song only once.
    pub fn history(&self, limit: usize) -> Result<Vec<(Song, i64)>, Error> {
        let conn = self.conn();
        let mut st = conn.prepare(
            "SELECT h.song, h.played_at FROM history h
             WHERE h.id = (SELECT id FROM history l WHERE l.key = h.key ORDER BY played_at DESC, id DESC LIMIT 1)
             ORDER BY h.played_at DESC, h.id DESC LIMIT ?1",
        )?;
        let rows = st.query_map([limit as i64], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        Ok(rows
            .filter_map(|r| r.ok())
            .filter_map(|(s, t)| serde_json::from_str(&s).ok().map(|song| (song, t)))
            .collect())
    }

    pub fn clear_history(&self) -> Result<(), Error> {
        self.write().execute("DELETE FROM history", [])?;
        Ok(())
    }

    /// Removes one play (sync).
    pub fn remove_history_at(&self, key: &str, at: i64) -> Result<(), Error> {
        self.write().execute("DELETE FROM history WHERE key = ?1 AND played_at = ?2", params![key, at])?;
        Ok(())
    }

    // ---------- Saved albums, artists and playlists ----------

    pub fn save_card(&self, card: &Card, at: i64) -> Result<(), Error> {
        let json = serde_json::to_string(card).map_err(|e| Error::Store(e.to_string()))?;
        self.write().execute(
            "INSERT INTO saved(ref, card, added_at) VALUES (?1, ?2, ?3) ON CONFLICT(ref) DO UPDATE SET card = excluded.card",
            params![card.r#ref.to_string(), json, at],
        )?;
        Ok(())
    }

    pub fn unsave(&self, r: &crate::model::Ref) -> Result<(), Error> {
        self.write().execute("DELETE FROM saved WHERE ref = ?1", [r.to_string()])?;
        Ok(())
    }

    pub fn is_saved(&self, r: &crate::model::Ref) -> bool {
        self.conn().query_row("SELECT 1 FROM saved WHERE ref = ?1", [r.to_string()], |_| Ok(())).optional().ok().flatten().is_some()
    }

    /// Newest first, with the time each was saved.
    pub fn saved_at(&self) -> Result<Vec<(Card, i64)>, Error> {
        let conn = self.conn();
        let mut st = conn.prepare("SELECT card, added_at FROM saved ORDER BY added_at DESC, rowid DESC")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        Ok(rows.filter_map(|r| r.ok()).filter_map(|(c, t)| serde_json::from_str(&c).ok().map(|card| (card, t))).collect())
    }

    // ---------- Playlists ----------

    /// `origin`: link of the imported playlist, if any.
    pub fn create_playlist(&self, name: &str, origin: Option<&str>, thumb: Option<&str>) -> Result<i64, Error> {
        self.create_playlist_with(&new_uid(), name, origin, thumb, now())
    }

    pub fn create_playlist_with(&self, uid: &str, name: &str, origin: Option<&str>, thumb: Option<&str>, created_at: i64) -> Result<i64, Error> {
        let conn = self.write();
        conn.execute(
            "INSERT INTO playlists(uid, name, origin, thumb, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![uid, name, origin, thumb, created_at],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn playlist_by_uid(&self, uid: &str) -> Option<i64> {
        self.conn().query_row("SELECT id FROM playlists WHERE uid = ?1", [uid], |r| r.get(0)).optional().ok().flatten()
    }

    /// Newest first.
    pub fn playlists(&self) -> Result<Vec<Playlist>, Error> {
        let conn = self.conn();
        let mut st = conn.prepare(
            "SELECT p.id, p.name, p.origin, p.thumb, (SELECT COUNT(*) FROM playlist_songs s WHERE s.playlist = p.id), p.uid, p.created_at
             FROM playlists p ORDER BY p.created_at DESC, p.id DESC",
        )?;
        let rows = st.query_map([], |r| {
            Ok(Playlist {
                id: r.get(0)?,
                name: r.get(1)?,
                origin: r.get(2)?,
                thumb: r.get(3)?,
                count: r.get::<_, i64>(4)? as usize,
                uid: r.get(5)?,
                created_at: r.get(6)?,
                covers: Vec::new(),
            })
        })?;
        let mut list: Vec<Playlist> = rows.filter_map(|r| r.ok()).collect();
        let mut st = conn.prepare("SELECT json_extract(song, '$.thumb') FROM playlist_songs WHERE playlist = ?1 AND json_extract(song, '$.thumb') IS NOT NULL ORDER BY pos LIMIT 40")?;
        for p in list.iter_mut().filter(|p| p.thumb.is_none()) {
            for t in st.query_map([p.id], |r| r.get::<_, String>(0))?.filter_map(|r| r.ok()) {
                if p.covers.len() < 4 && !p.covers.contains(&t) {
                    p.covers.push(t);
                }
            }
        }
        Ok(list)
    }

    pub fn playlist_songs(&self, id: i64) -> Result<Vec<Song>, Error> {
        let conn = self.conn();
        let mut st = conn.prepare("SELECT song FROM playlist_songs WHERE playlist = ?1 ORDER BY pos")?;
        let rows = st.query_map([id], |r| r.get::<_, String>(0))?;
        Ok(rows.filter_map(|r| r.ok()).filter_map(|s| serde_json::from_str(&s).ok()).collect())
    }

    /// Appends the songs; songs already in the playlist are skipped. Returns how many were added.
    pub fn add_to_playlist(&self, id: i64, songs: &[Song]) -> Result<usize, Error> {
        let mut conn = self.write();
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
        let mut conn = self.write();
        let tx = conn.transaction()?;
        for song in songs {
            let json = serde_json::to_string(song).map_err(|e| Error::Store(e.to_string()))?;
            tx.execute("UPDATE playlist_songs SET song = ?3 WHERE playlist = ?1 AND key = ?2", params![id, song.key, json])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn remove_from_playlist(&self, id: i64, key: &str) -> Result<(), Error> {
        self.write().execute("DELETE FROM playlist_songs WHERE playlist = ?1 AND key = ?2", params![id, key])?;
        Ok(())
    }

    /// Gives songs stored with an old key (`sourceId~trackId`) their song ID. `new` returns the
    /// updated song, or `None` to leave it as it is. Where the new ID already exists in the same
    /// list, the old entry is dropped. Returns how many entries were changed.
    pub fn migrate_keys(&self, new: impl Fn(&Song) -> Option<Song>) -> Result<usize, Error> {
        let mut conn = self.write();
        let tx = conn.transaction()?;
        let mut changed = 0;
        for (table, row_id) in [("favorites", "rowid"), ("history", "id"), ("playlist_songs", "rowid")] {
            let rows: Vec<(i64, String)> = tx
                .prepare(&format!("SELECT {row_id}, song FROM {table} WHERE key LIKE '%~%'"))?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .filter_map(|r| r.ok())
                .collect();
            for (rid, json) in rows {
                let Some(song) = serde_json::from_str::<Song>(&json).ok().and_then(|s| new(&s)) else { continue };
                let json = serde_json::to_string(&song).map_err(|e| Error::Store(e.to_string()))?;
                let n = tx.execute(&format!("UPDATE OR IGNORE {table} SET key = ?1, song = ?2 WHERE {row_id} = ?3"), params![song.key, json, rid])?;
                if n == 0 {
                    tx.execute(&format!("DELETE FROM {table} WHERE {row_id} = ?1"), [rid])?;
                }
                changed += 1;
            }
        }
        tx.commit()?;
        Ok(changed)
    }

    /// Sets name, link, cover and songs of a playlist at once (sync).
    pub fn replace_playlist(&self, id: i64, name: &str, origin: Option<&str>, thumb: Option<&str>, songs: &[Song]) -> Result<(), Error> {
        let mut conn = self.write();
        let tx = conn.transaction()?;
        tx.execute("UPDATE playlists SET name = ?2, origin = ?3, thumb = ?4 WHERE id = ?1", params![id, name, origin, thumb])?;
        tx.execute("DELETE FROM playlist_songs WHERE playlist = ?1", [id])?;
        for (pos, song) in songs.iter().enumerate() {
            let json = serde_json::to_string(song).map_err(|e| Error::Store(e.to_string()))?;
            tx.execute("INSERT OR IGNORE INTO playlist_songs(playlist, pos, key, song) VALUES (?1, ?2, ?3, ?4)", params![id, pos as i64, song.key, json])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn delete_playlist(&self, id: i64) -> Result<(), Error> {
        let mut conn = self.write();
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
            link: String::new(),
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
    fn locked_file_is_left_alone() {
        let dir = std::env::temp_dir().join(format!("muzic-locked-{}", new_uid()));
        let path = dir.join("muzic.db");
        Store::open(&path).unwrap().set("lang", "de").unwrap();
        let other = Connection::open(&path).unwrap();
        other.execute_batch("PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE; UPDATE kv SET value = value;").unwrap();
        let _ = Store::open(&path);
        assert!(!std::fs::read_dir(&dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().contains(".broken-")));
        drop(other);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn damaged_file_is_replaced() {
        let dir = std::env::temp_dir().join(format!("muzic-salvage-{}", new_uid()));
        let path = dir.join("muzic.db");
        Store::open(&path).unwrap().set("lang", "de").unwrap();
        let mut bytes = std::fs::read(&path).unwrap();
        let n = bytes.len();
        bytes[100..n].fill(0x5a);
        std::fs::write(&path, bytes).unwrap();
        let _ = std::fs::remove_file(dir.join("muzic.db-wal"));
        let store = Store::open(&path).unwrap();
        store.set("lang", "en").unwrap();
        assert!(std::fs::read_dir(&dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().contains(".broken-")));
        let _ = std::fs::remove_dir_all(dir);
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
        let id = s.create_playlist("Mix", Some("https://example.org/playlist/x"), None).unwrap();
        assert_eq!(s.add_to_playlist(id, &[song("a"), song("b"), song("a")]).unwrap(), 2);
        assert_eq!(s.add_to_playlist(id, &[song("c"), song("b")]).unwrap(), 1);
        let keys: Vec<String> = s.playlist_songs(id).unwrap().into_iter().map(|x| x.key).collect();
        assert_eq!(keys, ["a", "b", "c"]);
        let all = s.playlists().unwrap();
        assert_eq!((all.len(), all[0].count, all[0].origin.as_deref()), (1, 3, Some("https://example.org/playlist/x")));
        let mut b = song("b");
        b.thumb = Some("cover".into());
        s.update_playlist_songs(id, &[b]).unwrap();
        assert_eq!(s.playlist_songs(id).unwrap()[1].thumb.as_deref(), Some("cover"));
        s.remove_from_playlist(id, "b").unwrap();
        assert_eq!(s.playlist_songs(id).unwrap().len(), 2);
        s.delete_playlist(id).unwrap();
        assert!(s.playlists().unwrap().is_empty() && s.playlist_songs(id).unwrap().is_empty());
    }

    #[test]
    fn lookup_cache_expires_after_48_hours() {
        let s = Store::open_in_memory().unwrap();
        s.cache_put(&[("fresh".into(), "null".into()), ("old".into(), "null".into())]);
        s.conn().execute("UPDATE lookup_cache SET at = ?1 WHERE key = 'old'", [now() - CACHE_TTL - 1]).unwrap();
        assert_eq!(s.cache_get("fresh").as_deref(), Some("null"));
        assert_eq!(s.cache_get("old"), None);
        // The next start removes it
        migrate(&s.conn()).unwrap();
        assert_eq!(s.conn().query_row("SELECT COUNT(*) FROM lookup_cache", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    }
}
