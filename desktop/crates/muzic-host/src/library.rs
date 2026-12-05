//! Musikordner einlesen: Audiodateien finden, Tags lesen, Index aufbauen.
//! Bereits gelesene Dateien (gleiche Größe und Änderungszeit) werden aus
//! einem Cache übernommen, damit ein erneuter Scan schnell ist.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use lofty::prelude::*;
use muzic_core::matching::{Matchable, norm};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Unterstützte Audioformate: Endung → (MIME-Typ, Codec nach SOURCE-API).
pub fn audio_type(ext: &str) -> Option<(&'static str, &'static str)> {
    Some(match ext.to_ascii_lowercase().as_str() {
        "mp3" => ("audio/mpeg", "mp3"),
        "m4a" | "mp4" => ("audio/mp4", "aac"),
        "aac" => ("audio/aac", "aac"),
        "ogg" | "oga" => ("audio/ogg", "vorbis"),
        "opus" => ("audio/ogg", "opus"),
        "flac" => ("audio/flac", "flac"),
        // WAV ist unkomprimiert; die API kennt kein eigenes Kürzel, „flac“ steht für verlustfrei.
        "wav" => ("audio/wav", "flac"),
        _ => return None,
    })
}

const COVER_FILES: &[&str] = &["cover.jpg", "cover.png", "folder.jpg", "folder.png", "front.jpg", "front.png", "album.jpg"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    /// Pfad relativ zum Musikordner, mit `/` getrennt.
    pub rel: String,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub year: Option<i32>,
    pub track_no: Option<u32>,
    pub disc_no: Option<u32>,
    pub duration: f64,
    pub isrc: Option<String>,
    pub bitrate: Option<u32>,
    pub mime: String,
    pub codec: String,
    /// Eingebettetes Cover vorhanden.
    pub picture: bool,
    /// Cover-Datei im selben Ordner (relativ zum Musikordner).
    pub folder_cover: Option<String>,
    pub mtime: u64,
    pub size: u64,
    #[serde(skip)]
    pub search: String,
}

impl Track {
    pub fn album_id(&self) -> Option<String> {
        let album = self.album.as_deref()?;
        let artist = self.album_artist.as_deref().or(self.artists.first().map(String::as_str)).unwrap_or("");
        Some(norm(&format!("{album} {artist}")).replace(' ', "-"))
    }

    pub fn has_cover(&self) -> bool {
        self.picture || self.folder_cover.is_some()
    }

    fn fill_search(&mut self) {
        self.search = norm(&format!("{} {} {}", self.title, self.artists.join(" "), self.album.as_deref().unwrap_or("")));
    }
}

impl Matchable for Track {
    fn title(&self) -> &str {
        &self.title
    }
    fn primary_artist(&self) -> &str {
        self.artists.first().map(String::as_str).unwrap_or("")
    }
    fn duration(&self) -> Option<f64> {
        (self.duration > 0.0).then_some(self.duration)
    }
    fn isrc(&self) -> Option<&str> {
        self.isrc.as_deref()
    }
    fn yt_id(&self) -> Option<&str> {
        None
    }
}

/// Stabile ID aus dem relativen Pfad.
fn track_id(rel: &str) -> String {
    let h = Sha256::digest(rel.as_bytes());
    h[..9].iter().map(|b| format!("{b:02x}")).collect()
}

/// Künstler aus einem Tag-Wert: „A; B“, „A / B“ oder „A, B & C“ bleiben bewusst
/// beim ersten Trenner, damit Bandnamen wie „Simon & Garfunkel“ heil bleiben.
fn split_artists(s: &str) -> Vec<String> {
    s.split([';', '\0'])
        .flat_map(|p| p.split(" / "))
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

fn read_track(root: &Path, path: &Path, rel: String, mtime: u64, size: u64) -> Option<Track> {
    let ext = path.extension()?.to_str()?;
    let (mime, codec) = audio_type(ext)?;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Unbekannt").to_string();

    let mut t = Track {
        id: track_id(&rel),
        rel,
        title: stem.clone(),
        artists: Vec::new(),
        album: None,
        album_artist: None,
        year: None,
        track_no: None,
        disc_no: None,
        duration: 0.0,
        isrc: None,
        bitrate: None,
        mime: mime.into(),
        codec: codec.into(),
        picture: false,
        folder_cover: None,
        mtime,
        size,
        search: String::new(),
    };

    if let Ok(tf) = lofty::read_from_path(path) {
        let props = tf.properties();
        t.duration = props.duration().as_secs_f64();
        t.bitrate = props.audio_bitrate();
        if let Some(tag) = tf.primary_tag().or_else(|| tf.first_tag()) {
            if let Some(v) = tag.title().filter(|v| !v.trim().is_empty()) {
                t.title = v.trim().to_string();
            }
            if let Some(v) = tag.artist() {
                t.artists = split_artists(&v);
            }
            t.album = tag.album().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
            t.album_artist = tag.get_string(ItemKey::AlbumArtist).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
            t.isrc = tag.get_string(ItemKey::Isrc).map(|v| v.trim().to_uppercase()).filter(|v| !v.is_empty());
            t.year = tag.date().map(|d| d.year as i32);
            t.track_no = tag.track();
            t.disc_no = tag.disk();
            t.picture = !tag.pictures().is_empty();
        }
    }

    // Ohne Künstler-Tag: „Künstler - Titel“ aus dem Dateinamen
    if t.artists.is_empty() {
        if let Some((a, title)) = stem.split_once(" - ") {
            t.artists = vec![a.trim().to_string()];
            if t.title == stem {
                t.title = title.trim().to_string();
            }
        } else {
            t.artists = vec!["Unbekannt".to_string()];
        }
    }

    if let Some(dir) = path.parent() {
        t.folder_cover = COVER_FILES.iter().map(|n| dir.join(n)).find(|p| p.is_file()).and_then(|p| relative(root, &p));
    }
    t.fill_search();
    Some(t)
}

fn relative(root: &Path, p: &Path) -> Option<String> {
    let rel = p.strip_prefix(root).ok()?;
    let parts: Vec<&str> = rel.components().filter_map(|c| c.as_os_str().to_str()).collect();
    Some(parts.join("/"))
}

/// Der eingelesene Musikordner.
#[derive(Debug, Default)]
pub struct Index {
    pub root: PathBuf,
    /// Sortiert nach Album, CD, Titelnummer, Titel.
    pub tracks: Vec<Track>,
    by_id: HashMap<String, usize>,
}

impl Index {
    pub fn get(&self, id: &str) -> Option<&Track> {
        self.by_id.get(id).map(|&i| &self.tracks[i])
    }

    pub fn path_of(&self, t: &Track) -> PathBuf {
        self.root.join(t.rel.replace('/', std::path::MAIN_SEPARATOR_STR))
    }

    pub fn search(&self, q: &str, limit: usize) -> Vec<&Track> {
        let q = norm(q);
        if q.is_empty() {
            return Vec::new();
        }
        let words: Vec<&str> = q.split(' ').collect();
        self.tracks.iter().filter(|t| words.iter().all(|w| t.search.contains(w))).take(limit).collect()
    }

    pub fn album(&self, album_id: &str) -> Vec<&Track> {
        self.tracks.iter().filter(|t| t.album_id().as_deref() == Some(album_id)).collect()
    }

    /// Ein Eintrag pro Album, in Index-Reihenfolge.
    pub fn albums(&self) -> Vec<&Track> {
        let mut seen = std::collections::HashSet::new();
        self.tracks.iter().filter(|t| t.album_id().is_some_and(|a| seen.insert(a))).collect()
    }

    pub fn recent(&self, limit: usize) -> Vec<&Track> {
        let mut v: Vec<&Track> = self.tracks.iter().collect();
        v.sort_by_key(|t| std::cmp::Reverse(t.mtime));
        v.truncate(limit);
        v
    }
}

/// Liest den Ordner ein. `cache` sind die Tracks des letzten Scans.
pub fn scan(root: &Path, cache: &[Track]) -> Index {
    let old: HashMap<&str, &Track> = cache.iter().map(|t| (t.rel.as_str(), t)).collect();
    let mut tracks = Vec::new();
    for entry in walkdir::WalkDir::new(root).follow_links(true).into_iter().filter_map(Result::ok) {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()).and_then(audio_type).is_none() {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let mtime = meta.modified().ok().and_then(|m| m.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
        let size = meta.len();
        let Some(rel) = relative(root, path) else { continue };
        if let Some(t) = old.get(rel.as_str()).filter(|t| t.mtime == mtime && t.size == size) {
            let mut t = (*t).clone();
            t.fill_search();
            tracks.push(t);
        } else if let Some(t) = read_track(root, path, rel, mtime, size) {
            tracks.push(t);
        }
    }
    tracks.sort_by(|a, b| {
        (a.album.as_deref().unwrap_or("\u{10FFFF}"), a.disc_no.unwrap_or(1), a.track_no.unwrap_or(u32::MAX), &a.title).cmp(&(
            b.album.as_deref().unwrap_or("\u{10FFFF}"),
            b.disc_no.unwrap_or(1),
            b.track_no.unwrap_or(u32::MAX),
            &b.title,
        ))
    });
    let by_id = tracks.iter().enumerate().map(|(i, t)| (t.id.clone(), i)).collect();
    Index { root: root.to_path_buf(), tracks, by_id }
}

/// Eingebettetes Cover lesen: (Bytes, MIME-Typ).
pub fn embedded_picture(path: &Path) -> Option<(Vec<u8>, String)> {
    let tf = lofty::read_from_path(path).ok()?;
    let tag = tf.primary_tag().or_else(|| tf.first_tag())?;
    let pic = tag.get_picture_type(lofty::picture::PictureType::CoverFront).or_else(|| tag.pictures().first())?;
    let mime = pic.mime_type().map(|m| m.as_str().to_string()).unwrap_or_else(|| "image/jpeg".into());
    Some((pic.data().to_vec(), mime))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artists_split() {
        assert_eq!(split_artists("A; B"), ["A", "B"]);
        assert_eq!(split_artists("Simon & Garfunkel"), ["Simon & Garfunkel"]);
        assert_eq!(split_artists("A / B"), ["A", "B"]);
    }

    #[test]
    fn scan_uses_filename_fallback() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("Album")).unwrap();
        std::fs::write(dir.path().join("Album/Daft Punk - Da Funk.mp3"), b"not really audio").unwrap();
        std::fs::write(dir.path().join("Album/cover.jpg"), b"jpg").unwrap();
        std::fs::write(dir.path().join("notes.txt"), b"x").unwrap();
        let idx = scan(dir.path(), &[]);
        assert_eq!(idx.tracks.len(), 1);
        let t = &idx.tracks[0];
        assert_eq!(t.title, "Da Funk");
        assert_eq!(t.artists, ["Daft Punk"]);
        assert_eq!(t.rel, "Album/Daft Punk - Da Funk.mp3");
        assert_eq!(t.folder_cover.as_deref(), Some("Album/cover.jpg"));
        assert_eq!(idx.search("funk daft", 10).len(), 1);
        assert!(idx.get(&t.id).is_some());
    }
}
