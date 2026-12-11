//! Song lists from M3U and CSV files (#13), as items to find with the sources' `lookup`.
//! Same rules as `web/listfile.js`.

use serde::{Deserialize, Serialize};

/// One song of an imported list: what is needed to find it in a source.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportItem {
    pub title: String,
    pub artist: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// Seconds
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dur: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isrc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

impl ImportItem {
    /// The song straight from the list, without asking a source. Needs its link: the song ID is made from it.
    pub fn song(&self) -> Option<crate::model::Song> {
        let link = crate::songid::normalize_link(self.link.as_deref()?)?;
        (!self.title.is_empty()).then(|| crate::model::Song {
            key: crate::songid::id_of(&link),
            link,
            title: self.title.clone(),
            artists: Some(&self.artist).filter(|a| !a.is_empty()).map(|name| crate::model::Link { name: name.clone(), r#ref: None }).into_iter().collect(),
            album: self.album.clone().map(|name| crate::model::Link { name, r#ref: None }),
            dur: self.dur,
            thumb: None,
            explicit: false,
            isrc: self.isrc.clone(),
            yt_id: None,
            alts: Vec::new(),
        })
    }
}

/// A track URI of a list (`spotify:track:ID`) as the song's link.
fn uri_link(v: &str) -> String {
    v.strip_prefix("spotify:track:").map_or_else(|| v.to_string(), |id| format!("https://open.spotify.com/track/{id}"))
}

/// Items of an M3U or CSV file (recognized by content, not by name).
pub fn parse(text: &str) -> Vec<ImportItem> {
    let text = text.trim_start_matches('\u{feff}');
    if text.trim_start().starts_with("#EXTM3U") || text.lines().any(|l| l.starts_with("#EXTINF")) {
        parse_m3u(text)
    } else {
        parse_csv(text)
    }
}

fn parse_m3u(text: &str) -> Vec<ImportItem> {
    let mut out = Vec::new();
    let mut pending: Option<ImportItem> = None;
    for line in text.lines().map(str::trim) {
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            // #EXTINF:215,Artist - Title
            let (dur, name) = info.split_once(',').unwrap_or((info, ""));
            let dur = dur.split_whitespace().next().and_then(|d| d.parse::<f64>().ok()).filter(|d| *d > 0.0);
            let (artist, title) = name.split_once(" - ").unwrap_or(("", name));
            pending = Some(ImportItem { title: title.trim().into(), artist: artist.trim().into(), dur, ..Default::default() });
        } else if !line.is_empty() && !line.starts_with('#') {
            let mut it = pending.take().unwrap_or_else(|| {
                // Plain file path: "Artist - Title.mp3"
                let file = line.rsplit(['/', '\\']).next().unwrap_or(line);
                let stem = file.rsplit_once('.').map(|(s, _)| s).unwrap_or(file);
                let (artist, title) = stem.split_once(" - ").unwrap_or(("", stem));
                ImportItem { title: title.trim().into(), artist: artist.trim().into(), ..Default::default() }
            });
            if line.starts_with("http") {
                it.link = Some(line.to_string());
            }
            if !it.title.is_empty() || it.link.is_some() {
                out.push(it);
            }
        }
    }
    out
}

/// One CSV line (RFC 4180 quotes), separator `,` or `;`.
fn fields(line: &str, sep: char) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                out.last_mut().unwrap().push('"');
            }
            '"' => quoted = !quoted,
            c if c == sep && !quoted => out.push(String::new()),
            c => out.last_mut().unwrap().push(c),
        }
    }
    out.into_iter().map(|f| f.trim().to_string()).collect()
}

fn parse_csv(text: &str) -> Vec<ImportItem> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let Some(head) = lines.next() else { return Vec::new() };
    let sep = if head.matches(';').count() > head.matches(',').count() { ';' } else { ',' };
    let head: Vec<String> = fields(head, sep).iter().map(|h| h.to_lowercase()).collect();
    // Column names of common exports (Exportify, TuneMyMusic, Soundiiz, our own)
    let col = |names: &[&str]| head.iter().position(|h| names.iter().any(|n| h == n));
    let title = col(&["title", "track name", "track", "name", "song", "titel"]);
    let artist = col(&["artist", "artist name(s)", "artists", "artist name", "interpret", "künstler"]);
    let album = col(&["album", "album name"]);
    let ms = col(&["duration (ms)", "track duration (ms)", "duration_ms"]);
    let secs = col(&["duration", "length", "dauer", "länge"]);
    let isrc = col(&["isrc"]);
    let link = col(&["link", "url", "track uri", "uri"]);
    let Some(title) = title else { return Vec::new() };
    lines
        .filter_map(|l| {
            let f = fields(l, sep);
            let get = |i: Option<usize>| i.and_then(|i| f.get(i)).filter(|v| !v.is_empty()).cloned();
            let t = get(Some(title))?;
            let dur = get(ms).and_then(|v| v.parse::<f64>().ok()).map(|v| v / 1000.0).or_else(|| get(secs).and_then(|v| parse_dur(&v)));
            let link = get(link).map(|l| uri_link(&l));
            Some(ImportItem {
                title: t,
                // "A, B" or "A;B": the first artist is enough to find the song
                artist: get(artist).unwrap_or_default().split(';').next().unwrap_or_default().trim().to_string(),
                album: get(album),
                dur,
                isrc: get(isrc),
                link: link.filter(|l| l.starts_with("http")),
            })
        })
        .collect()
}

/// "215", "3:35" or "1:02:03" → seconds
fn parse_dur(v: &str) -> Option<f64> {
    v.split(':').try_fold(0.0, |acc, p| p.trim().parse::<f64>().ok().map(|n| acc * 60.0 + n)).filter(|d| *d > 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m3u() {
        let items = parse("#EXTM3U\n#EXTINF:214,Rick Astley - Never Gonna Give You Up\nmusic/rick.mp3\nC:\\Music\\Queen - Bohemian Rhapsody.flac\n");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0], ImportItem { title: "Never Gonna Give You Up".into(), artist: "Rick Astley".into(), dur: Some(214.0), ..Default::default() });
        assert_eq!((items[1].artist.as_str(), items[1].title.as_str()), ("Queen", "Bohemian Rhapsody"));
    }

    #[test]
    fn csv() {
        let items = parse("Link,Track Name,Artist Name(s),Album Name,Duration (ms),ISRC\nhttps://www.deezer.com/track/3135556,\"Never Gonna Give You Up\",Rick Astley,Whenever You Need Somebody,213573,GBARL9300135\n");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].link.as_deref(), Some("https://www.deezer.com/track/3135556"));
        assert_eq!(items[0].isrc.as_deref(), Some("GBARL9300135"));
        assert!((items[0].dur.unwrap() - 213.573).abs() < 0.01);
        let de = parse("Titel;Interpret;Dauer\n\"Song; mit Semikolon\";Band;3:35\n");
        assert_eq!((de[0].title.as_str(), de[0].artist.as_str(), de[0].dur), ("Song; mit Semikolon", "Band", Some(215.0)));
    }

    #[test]
    fn exportify_csv() {
        let csv = "Track URI,ISRC,Track Name,Album Name,Artist Name(s),Release Date,Duration (ms),Popularity\nspotify:track:7xLbQTeLpeqlxxTPLSiM20,DECE72401939,\"aç bleiben\",\"aç bleiben\",\"Pashanim;RB030\",2024-09-19,123640,63\n";
        let items = parse(csv);
        assert_eq!(items, vec![ImportItem { title: "aç bleiben".into(), artist: "Pashanim".into(), album: Some("aç bleiben".into()), dur: Some(123.64), isrc: Some("DECE72401939".into()), link: Some("https://open.spotify.com/track/7xLbQTeLpeqlxxTPLSiM20".into()) }]);
        let song = items[0].song().unwrap();
        assert_eq!((song.title.as_str(), song.artists[0].name.as_str(), song.link.as_str()), ("aç bleiben", "Pashanim", "https://open.spotify.com/track/7xLbQTeLpeqlxxTPLSiM20"));
        assert_eq!(song.key, crate::songid::id_of(&song.link));
    }
}
