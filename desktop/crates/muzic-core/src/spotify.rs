//! Import a public Spotify playlist by link, without login: reads the
//! song list from the playlist's public embed page (open.spotify.com/embed).
//! Only metadata is taken; playback later goes through the user's sources.
//!
//! Note: this reads a web page, not Spotify's official API, which no longer
//! lists the songs of other people's playlists (Feb 2026). Spotify may change
//! the page at any time.
//!
//! Song covers come from the sources the songs are found in, not from Spotify.
//!
//! shortcut: the embed page lists at most 100 songs; longer playlists need
//! an official login (Web API, only for the user's own playlists).

use std::sync::LazyLock;
use std::time::Duration;

use futures::stream::{self, StreamExt};
use regex::Regex;
use serde_json::Value;

use crate::Error;
use crate::model::{Link, Song};
use crate::songid;

/// Most songs the embed page shows.
pub const EMBED_LIMIT: usize = 100;

/// Link of a Spotify track; imported songs get their ID from it.
pub fn track_link(id: &str) -> String {
    format!("https://open.spotify.com/track/{id}")
}

#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    pub name: String,
    pub thumb: Option<String>,
    /// Canonical link of the playlist on Spotify.
    pub url: String,
    pub songs: Vec<Song>,
    /// The page showed exactly `EMBED_LIMIT` songs: the playlist is probably longer.
    pub maybe_truncated: bool,
}

static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|playlist[/:])([A-Za-z0-9]{22})(?:[/?#]|$)").unwrap());
static TRACK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"track[/:]([A-Za-z0-9]{22})").unwrap());
static NEXT_DATA: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?s)<script id="__NEXT_DATA__"[^>]*>(.*?)</script>"#).unwrap());

/// Playlist ID from a link (`open.spotify.com/…/playlist/ID`, `spotify:playlist:ID`) or a bare ID.
pub fn playlist_id(link: &str) -> Option<String> {
    let link = link.trim();
    if link.contains("/album/") || link.contains("/track/") || link.contains("/artist/") {
        return None;
    }
    ID.captures(link).map(|c| c[1].to_string())
}

/// Track IDs from pasted text, e.g. the links the Spotify app copies with Ctrl+A, Ctrl+C
/// (one `open.spotify.com/track/ID` per song). Keeps the order, drops duplicates.
pub fn track_ids(text: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    TRACK.captures_iter(text).map(|c| c[1].to_string()).filter(|id| seen.insert(id.clone())).collect()
}

/// Reads each song from its embed page. Songs that can't be read are skipped;
/// returns the songs and how many failed.
pub async fn import_tracks(http: &reqwest::Client, ids: Vec<String>) -> (Vec<Song>, usize) {
    let res: Vec<Option<Song>> = stream::iter(ids.into_iter().map(|id| {
        let http = http.clone();
        async move {
            let html = embed_page(&http, "track", &id).await.ok()?;
            parse_track(&html)
        }
    }))
    .buffered(8)
    .collect()
    .await;
    let failed = res.iter().filter(|s| s.is_none()).count();
    (res.into_iter().flatten().collect(), failed)
}

pub async fn import_playlist(http: &reqwest::Client, link: &str) -> Result<Imported, Error> {
    let id = playlist_id(link).ok_or_else(|| Error::Invalid("This is not a Spotify playlist link".into()))?;
    let html = embed_page(http, "playlist", &id).await?;
    parse_embed(&html, &id)
}

async fn embed_page(http: &reqwest::Client, kind: &str, id: &str) -> Result<String, Error> {
    let res = http
        .get(format!("https://open.spotify.com/embed/{kind}/{id}"))
        // The page is only served to browsers
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36")
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|_| Error::Invalid("Spotify is not reachable".into()))?;
    match res.status().as_u16() {
        200 => {}
        404 => return Err(Error::Invalid("Playlist not found. Is it public?".into())),
        429 => return Err(Error::Invalid("Spotify is limiting requests. Try again in a minute.".into())),
        s => return Err(Error::Invalid(format!("Spotify answered with status {s}"))),
    }
    res.text().await.map_err(|_| Error::Invalid("Spotify is not reachable".into()))
}

fn entity(html: &str) -> Option<Value> {
    let json = NEXT_DATA.captures(html)?;
    let mut v: Value = serde_json::from_str(&json[1]).ok()?;
    Some(v["props"]["pageProps"]["state"]["data"]["entity"].take())
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

/// One song from its embed page.
pub fn parse_track(html: &str) -> Option<Song> {
    let e = entity(html)?;
    let id = e["uri"].as_str()?.strip_prefix("spotify:track:")?.to_string();
    let link = track_link(&id);
    Some(Song {
        key: songid::id_of(&link),
        link,
        title: text(&e["name"]).or_else(|| text(&e["title"]))?,
        artists: e["artists"].as_array().into_iter().flatten().filter_map(|a| Some(Link { name: text(&a["name"])?, r#ref: None })).collect(),
        album: None,
        dur: e["duration"].as_f64().filter(|d| *d > 0.0).map(|ms| ms / 1000.0),
        thumb: None,
        explicit: e["isExplicit"].as_bool().unwrap_or(false),
        isrc: None,
        yt_id: None,
        alts: Vec::new(),
    })
}

/// Reads the playlist from the embed page's `__NEXT_DATA__` JSON.
pub fn parse_embed(html: &str, id: &str) -> Result<Imported, Error> {
    let unreadable = || Error::Invalid("Couldn't read the playlist (Spotify changed the page?)".into());
    let e = entity(html).ok_or_else(unreadable)?;
    let list = e["trackList"].as_array().ok_or_else(unreadable)?;
    let songs: Vec<Song> = list
        .iter()
        .filter(|t| t["entityType"].as_str().is_none_or(|k| k == "track"))
        .filter_map(|t| {
            let track_id = t["uri"].as_str()?.strip_prefix("spotify:track:")?.to_string();
            let link = track_link(&track_id);
            Some(Song {
                key: songid::id_of(&link),
                link,
                title: text(&t["title"])?,
                // “Artist A,\u{a0}Artist B”
                artists: t["subtitle"]
                    .as_str()
                    .unwrap_or("")
                    .split(',')
                    .map(|a| a.trim_matches(|c: char| c.is_whitespace()))
                    .filter(|a| !a.is_empty())
                    .map(|a| Link { name: a.to_string(), r#ref: None })
                    .collect(),
                album: None,
                dur: t["duration"].as_f64().filter(|d| *d > 0.0).map(|ms| ms / 1000.0),
                thumb: None,
                explicit: t["isExplicit"].as_bool().unwrap_or(false),
                isrc: None,
                yt_id: None,
                // Found in the user's sources when played
                alts: Vec::new(),
            })
        })
        .collect();
    if songs.is_empty() {
        return Err(Error::Invalid("The playlist is empty or couldn't be read".into()));
    }
    let thumb = e["coverArt"]["sources"].as_array().and_then(|s| s.iter().filter_map(|x| text(&x["url"])).next());
    Ok(Imported {
        name: text(&e["name"]).or_else(|| text(&e["title"])).unwrap_or_else(|| "Spotify playlist".into()),
        thumb,
        url: format!("https://open.spotify.com/playlist/{id}"),
        maybe_truncated: list.len() >= EMBED_LIMIT,
        songs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_from_links() {
        let id = "37i9dQZF1DXcBWIGoYBM5M";
        for link in [
            "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M?si=abc",
            "open.spotify.com/intl-de/playlist/37i9dQZF1DXcBWIGoYBM5M",
            "https://open.spotify.com/embed/playlist/37i9dQZF1DXcBWIGoYBM5M",
            "spotify:playlist:37i9dQZF1DXcBWIGoYBM5M",
            " 37i9dQZF1DXcBWIGoYBM5M ",
        ] {
            assert_eq!(playlist_id(link).as_deref(), Some(id), "{link}");
        }
        assert_eq!(playlist_id("https://open.spotify.com/album/37i9dQZF1DXcBWIGoYBM5M"), None);
        assert_eq!(playlist_id("https://example.org"), None);
    }

    #[test]
    fn reads_embed_page() {
        let html = r#"<html><script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":{"entity":{
            "name":"Mix","coverArt":{"sources":[{"url":"https://i.scdn.co/image/x"}]},
            "trackList":[
              {"uri":"spotify:track:aaa","title":"Song A","subtitle":"Justice, Tame Impala","duration":224877,"isExplicit":true,"entityType":"track"},
              {"uri":"spotify:episode:bbb","title":"Podcast","subtitle":"X","entityType":"episode"},
              {"uri":"spotify:track:ccc","title":"","subtitle":"Y"}
            ]}}}}}}</script></html>"#;
        let p = parse_embed(html, "ID").unwrap();
        assert_eq!((p.name.as_str(), p.thumb.as_deref(), p.maybe_truncated), ("Mix", Some("https://i.scdn.co/image/x"), false));
        assert_eq!(p.songs.len(), 1);
        let s = &p.songs[0];
        assert_eq!((s.link.as_str(), s.subtitle(), s.dur, s.explicit), ("https://open.spotify.com/track/aaa", "Justice, Tame Impala".to_string(), Some(224.877), true));
        assert!(parse_embed("<html></html>", "ID").is_err());
    }

    #[test]
    fn pasted_track_links() {
        let text = "https://open.spotify.com/track/190jyVPHYjAqEaOGmMzdyk\nhttps://open.spotify.com/track/2QjOHCTQ1Jl3zawyYOpxh6?si=x spotify:track:190jyVPHYjAqEaOGmMzdyk";
        assert_eq!(track_ids(text), ["190jyVPHYjAqEaOGmMzdyk", "2QjOHCTQ1Jl3zawyYOpxh6"]);
        // A single-line input drops the line breaks: links stick together
        assert_eq!(track_ids(&text.replace('\n', "")).len(), 2);
        let html = r#"<script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":{"entity":{
            "uri":"spotify:track:aaa","name":"Beauty And A Beat","artists":[{"name":"Justin Bieber"},{"name":"Nicki Minaj"}],"duration":227986}}}}}}</script>"#;
        let s = parse_track(html).unwrap();
        assert_eq!(s.key, songid::id_of(&s.link));
        assert_eq!((s.link.as_str(), s.title.as_str(), s.subtitle(), s.dur), ("https://open.spotify.com/track/aaa", "Beauty And A Beat", "Justin Bieber, Nicki Minaj".to_string(), Some(227.986)));
    }
}
