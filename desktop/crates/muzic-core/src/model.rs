//! Internal format for the UI (desktop and later mobile).
//! Matches what `web/sources.js` makes of the sources' responses.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::api::{Format, RawItem};
use crate::matching::Matchable;
use crate::songid;

/// How the player picks the source for a song.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Highest source in the ranking.
    #[default]
    Rank,
    /// Whoever delivers audio first.
    Fast,
    /// Best quality (lossless > high bitrate).
    Quality,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Rank, Mode::Fast, Mode::Quality];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Rank => "Ranking",
            Mode::Fast => "Fastest source",
            Mode::Quality => "Best quality",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Auth {
    #[default]
    None,
    Password,
}

/// An added source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceConfig {
    pub id: String,
    /// Base URL, always ends with `/`.
    pub url: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact: Option<String>,
    #[serde(default)]
    pub auth: Auth,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    pub enabled: bool,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub formats: Vec<Format>,
    /// `false`: provides only data; its songs are played through the other sources (`lookup`).
    #[serde(default = "yes")]
    pub play: bool,
    /// The source reads list files (CSV) of another service; the "+" menu offers it (docs/SOURCE-API.md, `importFile`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import_file: Option<ImportFile>,
}

/// A file import a source brings along: menu text, where to get the file, a hint for the dialog.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportFile {
    pub label: String,
    /// Page where the user gets the file (opened in the browser).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl ImportFile {
    /// Limits what a source may put into the player's menu.
    pub fn clean(&self) -> Option<ImportFile> {
        let cut = |s: &str, n: usize| s.trim().chars().take(n).collect::<String>();
        let label = cut(&self.label, 60);
        (!label.is_empty()).then(|| ImportFile {
            label,
            help: self.help.as_deref().map(str::trim).filter(|u| u.starts_with("https://")).map(str::to_string),
            hint: self.hint.as_deref().map(|h| cut(h, 240)).filter(|h| !h.is_empty()),
        })
    }
}

fn yes() -> bool {
    true
}

impl SourceConfig {
    pub fn has(&self, feature: &str) -> bool {
        self.features.iter().any(|f| f == feature)
    }

    /// Short name for badges in lists (max. 6 characters).
    pub fn short_name(&self) -> String {
        if let Some(s) = self.short.as_deref().filter(|s| !s.is_empty()) {
            return s.to_string();
        }
        let caps: String = self.name.chars().filter(|c| c.is_uppercase()).collect();
        let n = caps.chars().count();
        if (2..=4).contains(&n) {
            return caps;
        }
        let words: Vec<&str> = self.name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
        if words.len() >= 2 {
            return words.iter().take(3).filter_map(|w| w.chars().next()).flat_map(char::to_uppercase).collect();
        }
        self.name.chars().take(6).collect()
    }
}

/// Status of a source after `check`.
#[derive(Debug, Clone, PartialEq)]
pub enum SourceStatus {
    Ok { ms: u64 },
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RefKind {
    Album,
    Artist,
    Playlist,
}

impl RefKind {
    pub fn as_str(self) -> &'static str {
        match self {
            RefKind::Album => "album",
            RefKind::Artist => "artist",
            RefKind::Playlist => "playlist",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "album" => Some(RefKind::Album),
            "artist" => Some(RefKind::Artist),
            "playlist" => Some(RefKind::Playlist),
            _ => None,
        }
    }
}

/// Reference to an album, artist or playlist page of a source.
/// Stored as text `type~sourceId~id` (as in the web app); older data has it as an object.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Ref {
    pub kind: RefKind,
    pub src: String,
    pub id: String,
}

impl Ref {
    pub fn parse(s: &str) -> Option<Self> {
        let mut parts = s.splitn(3, '~');
        let kind = RefKind::parse(parts.next()?)?;
        let src = parts.next()?.to_string();
        let id = parts.next()?.to_string();
        Some(Ref { kind, src, id })
    }
}

impl Serialize for Ref {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Ref {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Any {
            Text(String),
            Obj { kind: RefKind, src: String, id: String },
        }
        match Any::deserialize(d)? {
            Any::Text(s) => Ref::parse(&s).ok_or_else(|| serde::de::Error::custom("invalid ref")),
            Any::Obj { kind, src, id } => Ok(Ref { kind, src, id }),
        }
    }
}

impl fmt::Display for Ref {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}~{}~{}", self.kind.as_str(), self.src, self.id)
    }
}

/// Location of a song in a source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alt {
    pub src: String,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#ref: Option<Ref>,
}

/// A song, possibly merged from several sources.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Song {
    /// Song ID: base64url of `link` (docs/SONG-FORMAT.md). Older data has `sourceId~trackId` here.
    #[serde(rename = "id", alias = "key")]
    pub key: String,
    /// Normalized link the ID is made from.
    #[serde(default)]
    pub link: String,
    pub title: String,
    pub artists: Vec<Link>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<Link>,
    /// Duration in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dur: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumb: Option<String>,
    #[serde(default)]
    pub explicit: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isrc: Option<String>,
    #[serde(default, rename = "ytId", skip_serializing_if = "Option::is_none")]
    pub yt_id: Option<String>,
    pub alts: Vec<Alt>,
}

impl Song {
    pub fn from_raw(src: &SourceConfig, t: &RawItem) -> Option<Song> {
        let id = t.id.clone()?;
        let title = t.title.clone().filter(|s| !s.is_empty())?;
        let artists = t
            .artists
            .iter()
            .filter_map(|a| {
                Some(Link {
                    name: a.name.clone().filter(|n| !n.is_empty())?,
                    r#ref: a.id.clone().map(|id| Ref { kind: RefKind::Artist, src: src.id.clone(), id }),
                })
            })
            .collect();
        let album = t.album.as_ref().and_then(|al| {
            Some(Link {
                name: al.title.clone()?,
                r#ref: al.id.clone().map(|id| Ref { kind: RefKind::Album, src: src.id.clone(), id }),
            })
        });
        let link = songid::song_link(&src.url, &id, t.origin.as_deref(), t.yt_id.as_deref().filter(|s| !s.is_empty()));
        Some(Song {
            key: songid::id_of(&link),
            link,
            title,
            artists,
            album,
            dur: t.duration.filter(|d| *d > 0.0),
            thumb: t.cover.clone().filter(|s| !s.is_empty()),
            explicit: t.explicit.unwrap_or(false),
            isrc: t.isrc.clone().filter(|s| !s.is_empty()),
            yt_id: t.yt_id.clone().filter(|s| !s.is_empty()),
            alts: if src.play { vec![Alt { src: src.id.clone(), id }] } else { Vec::new() },
        })
    }

    /// Artists as text, e.g. “Daft Punk, Pharrell Williams”.
    pub fn subtitle(&self) -> String {
        self.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")
    }

    /// Duration as `m:ss` or `h:mm:ss`.
    pub fn duration_text(&self) -> Option<String> {
        self.dur.map(fmt_duration)
    }
}

impl Matchable for Song {
    fn title(&self) -> &str {
        &self.title
    }
    fn primary_artist(&self) -> &str {
        self.artists.first().map(|a| a.name.as_str()).unwrap_or("")
    }
    fn duration(&self) -> Option<f64> {
        self.dur
    }
    fn isrc(&self) -> Option<&str> {
        self.isrc.as_deref()
    }
    fn yt_id(&self) -> Option<&str> {
        self.yt_id.as_deref()
    }
}

impl Matchable for RawItem {
    fn title(&self) -> &str {
        self.title.as_deref().unwrap_or("")
    }
    fn primary_artist(&self) -> &str {
        self.artists.first().and_then(|a| a.name.as_deref()).unwrap_or("")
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

pub fn fmt_duration(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    let (h, m, ss) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{ss:02}") } else { format!("{m}:{ss:02}") }
}

/// Tile for an album, artist or playlist.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub r#ref: Ref,
    pub title: String,
    pub subtitle: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumb: Option<String>,
}

impl Card {
    pub fn label(&self) -> &'static str {
        match self.r#ref.kind {
            RefKind::Album => "Album",
            RefKind::Artist => "Artist",
            RefKind::Playlist => "Playlist",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Song(Song),
    Card(Card),
}

impl Item {
    pub fn from_raw(src: &SourceConfig, x: &RawItem) -> Option<Item> {
        let id = x.id.clone()?;
        let mk = |kind| Ref { kind, src: src.id.clone(), id: id.clone() };
        let artists = || x.artists.iter().filter_map(|a| a.name.clone()).collect::<Vec<_>>().join(", ");
        match x.kind.as_deref()? {
            "track" => Song::from_raw(src, x).map(Item::Song),
            "album" => Some(Item::Card(Card {
                r#ref: mk(RefKind::Album),
                title: x.title.clone()?,
                subtitle: [artists(), x.year.map(|y| (y as i64).to_string()).unwrap_or_default()]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" • "),
                thumb: x.cover.clone(),
            })),
            "playlist" => Some(Item::Card(Card {
                r#ref: mk(RefKind::Playlist),
                title: x.title.clone()?,
                subtitle: x.subtitle.clone().unwrap_or_default(),
                thumb: x.cover.clone(),
            })),
            "artist" => Some(Item::Card(Card {
                r#ref: mk(RefKind::Artist),
                title: x.name.clone()?,
                subtitle: String::new(),
                thumb: x.cover.clone(),
            })),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// Song list
    List,
    /// Tiles side by side
    Carousel,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub title: String,
    pub items: Vec<Item>,
    pub layout: Layout,
    /// Source the section comes from (on home/artist pages).
    pub src: Option<String>,
}

impl Section {
    pub fn from_items(title: String, items: Vec<Item>, src: Option<String>) -> Section {
        let songs = items.iter().filter(|i| matches!(i, Item::Song(_))).count();
        let layout = if songs * 2 > items.len() { Layout::List } else { Layout::Carousel };
        Section { title, items, layout, src }
    }
}

/// Header of an album, artist or playlist page.
#[derive(Debug, Clone, PartialEq)]
pub struct BrowseHeader {
    pub title: String,
    pub subtitle: String,
    pub artists: Vec<Link>,
    pub thumb: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BrowsePage {
    pub kind: RefKind,
    pub src: String,
    pub header: BrowseHeader,
    pub sections: Vec<Section>,
}

/// A playlist of the user (stored locally).
/// Songs read from a link or a file, to save as a playlist.
#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    pub name: String,
    pub thumb: Option<String>,
    /// The link they came from ("" for a file).
    pub url: String,
    pub songs: Vec<Song>,
    /// The source cut a long list.
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Playlist {
    pub id: i64,
    /// Stable ID across devices (export/import, later sync).
    pub uid: String,
    pub name: String,
    /// Link of the playlist it was imported from.
    pub origin: Option<String>,
    pub thumb: Option<String>,
    pub count: usize,
    pub created_at: i64,
    /// Covers of the first (up to 4) different songs, for a mosaic when `thumb` is missing.
    pub covers: Vec<String>,
}

/// Result of `resolve`: what the player should play.
#[derive(Debug, Clone, PartialEq)]
pub struct Stream {
    pub url: String,
    pub mime: Option<String>,
    pub codec: Option<String>,
    pub bitrate: Option<f64>,
    pub expires: Option<f64>,
    /// See `StreamResponse::exclusive`.
    pub exclusive: bool,
    /// See `StreamResponse::events`.
    pub events: Option<String>,
    pub src: String,
    pub src_name: String,
    pub id: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(name: &str, short: Option<&str>) -> SourceConfig {
        SourceConfig {
            id: "s1".into(),
            url: "https://x/".into(),
            name: name.into(),
            short: short.map(Into::into),
            description: None,
            contact: None,
            auth: Auth::None,
            password: None,
            enabled: true,
            features: vec![],
            formats: vec![],
            play: true,
            import_file: None,
        }
    }

    #[test]
    fn data_only_sources_give_no_locations() {
        let raw = RawItem { id: Some("1".into()), title: Some("A".into()), origin: Some("https://www.deezer.com/track/1".into()), ..Default::default() };
        let mut s = src("Catalog", None);
        assert_eq!(Song::from_raw(&s, &raw).unwrap().alts.len(), 1);
        s.play = false;
        let song = Song::from_raw(&s, &raw).unwrap();
        assert!(song.alts.is_empty());
        assert_eq!(song.link, "https://www.deezer.com/track/1");
        let old: SourceConfig = serde_json::from_str(r#"{"id":"s1","url":"https://x/","name":"X","enabled":true}"#).unwrap();
        assert!(old.play);
    }

    #[test]
    fn short_names() {
        assert_eq!(src("YouTube Music", None).short_name(), "YTM");
        assert_eq!(src("x", Some("ABC")).short_name(), "ABC");
        assert_eq!(src("wikimedia commons", None).short_name(), "WC");
        assert_eq!(src("Bibliothek", None).short_name(), "Biblio");
    }

    #[test]
    fn refs_roundtrip() {
        let r = Ref::parse("album~s1~a~b").unwrap();
        assert_eq!(r.id, "a~b");
        assert_eq!(r.to_string(), "album~s1~a~b");
        assert!(Ref::parse("song~s1~x").is_none());
    }

    #[test]
    fn durations() {
        assert_eq!(fmt_duration(429.0), "7:09");
        assert_eq!(fmt_duration(3725.0), "1:02:05");
    }
}
