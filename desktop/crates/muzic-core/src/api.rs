//! JSON objects of the MuzicStream Source API v1 (docs/SOURCE-API.md), as they
//! come over the wire. Deliberately lenient: unknown fields are ignored,
//! missing optional fields are `None`, IDs may also be numbers.

use serde::{Deserialize, Deserializer, Serialize};

/// Accepts a string or number and always turns it into a string.
fn de_opt_id<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let v = Option::<serde_json::Value>::deserialize(d)?;
    Ok(match v {
        Some(serde_json::Value::String(s)) if !s.is_empty() => Some(s),
        Some(serde_json::Value::Number(n)) => Some(n.to_string()),
        _ => None,
    })
}

/// Number or `null`/missing/garbage → Option<f64>.
fn de_opt_num<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    let v = Option::<serde_json::Value>::deserialize(d)?;
    Ok(v.and_then(|v| v.as_f64()).filter(|n| n.is_finite()))
}

/// List that becomes empty on `null` or a wrong type instead of failing.
fn de_lenient_vec<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let v = Option::<serde_json::Value>::deserialize(d)?;
    Ok(match v {
        Some(serde_json::Value::Array(items)) => items.into_iter().filter_map(|x| serde_json::from_value(x).ok()).collect(),
        _ => Vec::new(),
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    pub muzic: Option<serde_json::Value>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub short: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub auth: Option<String>,
    #[serde(default, deserialize_with = "de_lenient_vec")]
    pub features: Vec<String>,
    #[serde(default, deserialize_with = "de_lenient_vec")]
    pub formats: Vec<Format>,
    #[serde(default)]
    pub contact: Option<String>,
    /// `false`: the source only provides data and plays nothing itself.
    #[serde(default)]
    pub play: Option<bool>,
    /// File import the source brings along (CSV of another service).
    #[serde(default, rename = "importFile")]
    pub import_file: Option<crate::model::ImportFile>,
}

impl Manifest {
    pub fn version(&self) -> Option<i64> {
        self.muzic.as_ref().and_then(|v| v.as_i64())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Format {
    #[serde(default)]
    pub codec: Option<String>,
    #[serde(default, deserialize_with = "de_opt_num")]
    pub bitrate: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ArtistRef {
    #[serde(default, deserialize_with = "de_opt_id")]
    pub id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AlbumRef {
    #[serde(default, deserialize_with = "de_opt_id")]
    pub id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
}

/// Any object (track, album, artist, playlist). Which fields apply
/// depends on `kind`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RawItem {
    #[serde(default, deserialize_with = "de_opt_id")]
    pub id: Option<String>,
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default, deserialize_with = "de_lenient_vec")]
    pub artists: Vec<ArtistRef>,
    #[serde(default)]
    pub album: Option<AlbumRef>,
    #[serde(default, deserialize_with = "de_opt_num")]
    pub duration: Option<f64>,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub explicit: Option<bool>,
    #[serde(default)]
    pub isrc: Option<String>,
    #[serde(default, rename = "ytId")]
    pub yt_id: Option<String>,
    #[serde(default, deserialize_with = "de_opt_num")]
    pub year: Option<f64>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub origin: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RawSection {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default, deserialize_with = "de_lenient_vec")]
    pub items: Vec<RawItem>,
}

#[derive(Debug, Default, Deserialize)]
pub struct SearchResponse {
    #[serde(default, deserialize_with = "de_lenient_vec")]
    pub tracks: Vec<RawItem>,
    #[serde(default, deserialize_with = "de_lenient_vec")]
    pub albums: Vec<RawItem>,
    #[serde(default, deserialize_with = "de_lenient_vec")]
    pub artists: Vec<RawItem>,
    #[serde(default, deserialize_with = "de_lenient_vec")]
    pub playlists: Vec<RawItem>,
}

#[derive(Debug, Default, Deserialize)]
pub struct TrackResponse {
    #[serde(default)]
    pub track: Option<RawItem>,
    #[serde(default, deserialize_with = "de_lenient_vec")]
    pub formats: Vec<Format>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct StreamResponse {
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub mime: Option<String>,
    #[serde(default)]
    pub codec: Option<String>,
    #[serde(default, deserialize_with = "de_opt_num")]
    pub bitrate: Option<f64>,
    #[serde(default, deserialize_with = "de_opt_num")]
    pub expires: Option<f64>,
    /// Only one stream of the source plays at a time: no crossfade, no overlap.
    #[serde(default)]
    pub exclusive: bool,
    /// Server-sent events for this stream (e.g. pause or skip in the app the source records).
    #[serde(default)]
    pub events: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct SectionsResponse {
    #[serde(default, deserialize_with = "de_lenient_vec")]
    pub sections: Vec<RawSection>,
}

#[derive(Debug, Default, Deserialize)]
pub struct SuggestResponse {
    #[serde(default, deserialize_with = "de_lenient_vec")]
    pub suggestions: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct TracksResponse {
    #[serde(default, deserialize_with = "de_lenient_vec")]
    pub tracks: Vec<RawItem>,
}

#[derive(Debug, Default, Deserialize)]
pub struct BrowseResponse {
    #[serde(default)]
    pub album: Option<RawItem>,
    #[serde(default)]
    pub artist: Option<RawItem>,
    #[serde(default)]
    pub playlist: Option<RawItem>,
    #[serde(default, deserialize_with = "de_lenient_vec")]
    pub tracks: Vec<RawItem>,
    #[serde(default, deserialize_with = "de_lenient_vec")]
    pub sections: Vec<RawSection>,
}

/// One entry for `POST /lookup`.
#[derive(Debug, Clone, Serialize)]
pub struct LookupQuery {
    pub title: String,
    pub artists: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isrc: Option<String>,
    #[serde(rename = "ytId", skip_serializing_if = "Option::is_none")]
    pub yt_id: Option<String>,
    /// The song's normalized link, for sources whose catalog is the one behind it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Also return the song's cover (a source may spend a request on it).
    #[serde(rename = "wantCover", skip_serializing_if = "std::ops::Not::not")]
    pub want_cover: bool,
}

#[derive(Debug, Default, Deserialize)]
pub struct LookupResponse {
    /// `null` entries are kept as `None` so the order stays correct.
    #[serde(default)]
    pub results: Vec<Option<serde_json::Value>>,
}

/// Lyrics of a song (`GET /lyrics`). Times in ms.
#[derive(Debug, Clone, Deserialize)]
pub struct Lyrics {
    pub provider: String,
    /// "word", "line" or "none"
    pub sync: String,
    #[serde(default)]
    pub candidates: u32,
    #[serde(default)]
    pub n: u32,
    #[serde(default)]
    pub lines: Vec<LyricLine>,
    pub plain: Option<String>,
    #[serde(default)]
    pub rtl: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LyricLine {
    pub t: f64,
    pub end: Option<f64>,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub words: Vec<LyricWord>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LyricWord {
    pub t: f64,
    pub end: Option<f64>,
    pub text: String,
}

/// Answer of `GET /import`.
#[derive(Debug, Default, Deserialize)]
pub struct ImportResponse {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default, deserialize_with = "de_lenient_vec")]
    pub tracks: Vec<RawItem>,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Debug, Default, Deserialize)]
pub struct ErrorBody {
    #[serde(default)]
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lenient_parsing() {
        let r: SearchResponse = serde_json::from_str(
            r#"{"tracks":[{"id":5,"type":"track","title":"A","artists":[{"name":"X"}],"duration":"bad"},42,{"id":"b"}],"albums":null,"extra":1}"#,
        )
        .unwrap();
        assert_eq!(r.tracks.len(), 2);
        assert_eq!(r.tracks[0].id.as_deref(), Some("5"));
        assert_eq!(r.tracks[0].duration, None);
        assert!(r.albums.is_empty());
    }

    #[test]
    fn lookup_keeps_nulls() {
        let r: LookupResponse = serde_json::from_str(r#"{"results":[{"id":"a"},null]}"#).unwrap();
        assert_eq!(r.results.len(), 2);
        assert!(r.results[1].is_none());
    }
}
