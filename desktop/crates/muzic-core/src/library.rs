//! Library file (docs/SONG-FORMAT.md, section 3) and the switch of old song keys to song IDs.
//!
//! Inside the app songs point to sources by their local number (`SourceConfig::id`), which
//! differs on every device. The file uses the source's base URL instead; this module translates.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::backend::{SPOTIFY, SPOTIFY_URL};
use crate::model::{Alt, Card, Ref, Song, SourceConfig};
use crate::store::{Store, now};
use crate::{Error, fx, songid, spotify};

const VERSION: u64 = 1;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    muzic_library: u64,
    #[serde(default)]
    exported_at: i64,
    #[serde(default)]
    favorites: Vec<Dated>,
    #[serde(default)]
    saved: Vec<SavedOut>,
    #[serde(default)]
    playlists: Vec<PlaylistOut>,
    #[serde(default)]
    history: Vec<Dated>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Dated {
    song: Value,
    #[serde(default)]
    at: i64,
}

/// Saved album, artist or playlist page; `ref` with the source's address.
#[derive(Debug, Serialize, Deserialize)]
struct SavedOut {
    r#ref: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    subtitle: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    thumb: Option<String>,
    #[serde(default)]
    at: i64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlaylistOut {
    uid: String,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    thumb: Option<String>,
    #[serde(default)]
    created_at: i64,
    #[serde(default)]
    songs: Vec<Value>,
}

/// What an import added.
#[derive(Debug, Default, PartialEq)]
pub struct ImportStats {
    pub favorites: usize,
    pub saved: usize,
    pub playlists: usize,
    pub songs: usize,
    pub history: usize,
}

/// Translates between local source numbers and base URLs.
struct Map<'a> {
    by_id: HashMap<&'a str, &'a str>,
    by_url: HashMap<&'a str, &'a str>,
}

impl<'a> Map<'a> {
    fn new(sources: &'a [SourceConfig]) -> Self {
        // Spotify refs come from the backend, not from a source, so they are added here
        let pairs = || sources.iter().map(|s| (s.id.as_str(), s.url.as_str())).chain([(SPOTIFY, SPOTIFY_URL)]);
        Map { by_id: pairs().collect(), by_url: pairs().map(|(i, u)| (u, i)).collect() }
    }

    /// Page ref → file form (`kind~https://x/~id`); `None` for an unknown source.
    fn ref_out(&self, r: &Ref) -> Option<String> {
        let url = self.by_id.get(r.src.as_str())?;
        Some(ref_out(&Ref { kind: r.kind, src: url.to_string(), id: r.id.clone() }))
    }

    fn ref_in(&self, s: &str) -> Option<Ref> {
        let r = ref_in(s)?;
        let src = self.by_url.get(r.src.as_str())?;
        Some(Ref { kind: r.kind, src: src.to_string(), id: r.id })
    }

    fn saved_out(&self, c: &Card, at: i64) -> Option<SavedOut> {
        Some(SavedOut { r#ref: self.ref_out(&c.r#ref)?, title: c.title.clone(), subtitle: c.subtitle.clone(), thumb: c.thumb.clone(), at })
    }

    fn saved_in(&self, s: SavedOut) -> Option<(Card, i64)> {
        Some((Card { r#ref: self.ref_in(&s.r#ref)?, title: s.title, subtitle: s.subtitle, thumb: s.thumb }, s.at))
    }

    /// `to_url`: local → file, else file → local. Unknown sources: the alt is dropped, a ref removed.
    fn song(&self, song: &Song, to_url: bool) -> Song {
        let map = if to_url { &self.by_id } else { &self.by_url };
        let conv = |src: &str| map.get(src).map(|s| s.to_string());
        let conv_ref = |r: &Option<Ref>| r.as_ref().and_then(|r| Some(Ref { kind: r.kind, src: conv(&r.src)?, id: r.id.clone() }));
        let mut s = song.clone();
        s.alts = song.alts.iter().filter_map(|a| Some(Alt { src: conv(&a.src)?, id: a.id.clone() })).collect();
        for a in &mut s.artists {
            a.r#ref = conv_ref(&a.r#ref);
        }
        if let Some(al) = &mut s.album {
            al.r#ref = conv_ref(&al.r#ref);
        }
        s
    }
}

/// Refs in the file contain a URL (`kind~https://x/~id`). `Ref::parse` splits at the first two
/// `~`, which is fine for local numbers but not for URLs, so file refs go through these two.
fn ref_out(r: &Ref) -> String {
    format!("{}~{}~{}", r.kind.as_str(), r.src, r.id)
}

fn ref_in(s: &str) -> Option<Ref> {
    let (kind, rest) = s.split_once('~')?;
    let cut = rest.find("/~")?;
    Some(Ref { kind: crate::model::RefKind::parse(kind)?, src: rest[..=cut].to_string(), id: rest[cut + 2..].to_string() })
}

/// Song → file JSON. Refs are written with `ref_out`, since `Ref`'s own text form is for local numbers.
fn song_out(map: &Map, song: &Song) -> Value {
    let s = map.song(song, true);
    let mut v = serde_json::to_value(&s).unwrap_or(Value::Null);
    for (i, a) in s.artists.iter().enumerate() {
        if let Some(r) = &a.r#ref {
            v["artists"][i]["ref"] = ref_out(r).into();
        }
    }
    if let Some(r) = s.album.as_ref().and_then(|a| a.r#ref.as_ref()) {
        v["album"]["ref"] = ref_out(r).into();
    }
    v
}

/// File JSON → song with local numbers. `None` for entries that are not a song.
fn song_in(map: &Map, mut v: Value) -> Option<Song> {
    let mut refs = Vec::new();
    for a in v["artists"].as_array_mut().into_iter().flatten() {
        refs.push(a.get_mut("ref").map(Value::take));
    }
    let album_ref = v.get_mut("album").and_then(|a| a.get_mut("ref")).map(Value::take);
    let mut s: Song = serde_json::from_value(v).ok()?;
    if s.title.is_empty() || s.key.is_empty() || songid::is_old_key(&s.key) {
        return None;
    }
    let parse = |r: Option<Value>| r.and_then(|r| r.as_str().and_then(ref_in));
    for (a, r) in s.artists.iter_mut().zip(refs) {
        a.r#ref = parse(r);
    }
    if let Some(al) = &mut s.album {
        al.r#ref = parse(album_ref);
    }
    if s.link.is_empty() {
        s.link = songid::link_of(&s.key).unwrap_or_default();
    }
    Some(map.song(&s, false))
}

pub fn export(store: &Store, sources: &[SourceConfig]) -> Result<String, Error> {
    let map = Map::new(sources);
    let dated = |list: Vec<(Song, i64)>| list.iter().map(|(s, at)| Dated { song: song_out(&map, s), at: *at }).collect();
    let mut playlists = Vec::new();
    for p in store.playlists()? {
        let songs = store.playlist_songs(p.id)?.iter().map(|s| song_out(&map, s)).collect();
        playlists.push(PlaylistOut { uid: p.uid, name: p.name, origin: p.origin, thumb: p.thumb, created_at: p.created_at, songs });
    }
    let file = File {
        muzic_library: VERSION,
        exported_at: now(),
        favorites: dated(store.favorites_at()?),
        saved: store.saved_at()?.iter().filter_map(|(c, at)| map.saved_out(c, *at)).collect(),
        playlists,
        history: dated(store.history(usize::MAX >> 1)?),
    };
    serde_json::to_string_pretty(&file).map_err(|e| Error::Store(e.to_string()))
}

/// Merges a library file into the store; deletes nothing.
pub fn import(store: &Store, sources: &[SourceConfig], json: &str) -> Result<ImportStats, Error> {
    let file: File = serde_json::from_str(json).map_err(|_| Error::Invalid("This is not a MuzicStream library file".into()))?;
    if file.muzic_library != VERSION {
        return Err(Error::Invalid(format!("Library file version {} is not supported", file.muzic_library)));
    }
    let map = Map::new(sources);
    let mut stats = ImportStats::default();
    for d in file.favorites {
        if let Some(s) = song_in(&map, d.song).filter(|s| !store.is_favorite(&s.key)) {
            store.add_favorite_at(&s, d.at)?;
            stats.favorites += 1;
        }
    }
    for x in file.saved {
        if let Some((c, at)) = map.saved_in(x).filter(|(c, _)| !store.is_saved(&c.r#ref)) {
            store.save_card(&c, at)?;
            stats.saved += 1;
        }
    }
    for p in file.playlists {
        let songs: Vec<Song> = p.songs.into_iter().filter_map(|v| song_in(&map, v)).collect();
        let id = match store.playlist_by_uid(&p.uid) {
            Some(id) => id,
            None => {
                stats.playlists += 1;
                let uid = if p.uid.is_empty() { crate::store::new_uid() } else { p.uid };
                store.create_playlist_with(&uid, &p.name, p.origin.as_deref(), p.thumb.as_deref(), p.created_at)?
            }
        };
        stats.songs += store.add_to_playlist(id, &songs)?;
    }
    let known: std::collections::HashSet<(String, i64)> =
        store.history(usize::MAX >> 1)?.into_iter().map(|(s, at)| (s.key, at)).collect();
    for d in file.history {
        if let Some(s) = song_in(&map, d.song).filter(|s| !known.contains(&(s.key.clone(), d.at))) {
            store.push_history_at(&s, d.at)?;
            stats.history += 1;
        }
    }
    Ok(stats)
}

// ---------- Sync (docs/BACKEND-API.md, section Sync) ----------

/// One entry of the library as the backend stores it; `data` has the form of the library file.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Record {
    pub collection: &'static str,
    pub id: String,
    pub data: Value,
}

/// A record from the backend (`deleted` without `data`).
#[derive(Debug, Clone, Deserialize)]
pub struct Change {
    pub collection: String,
    pub id: String,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default)]
    pub data: Option<Value>,
}

const HISTORY_SYNC: usize = 2000;
/// `settings` id prefix of an own equalizer preset
const PRESET: &str = "eqPreset:";

#[derive(Serialize, Deserialize)]
struct Preset {
    name: String,
    eq: [f32; 10],
}

fn to_value<T: Serialize>(x: &T) -> Value {
    serde_json::to_value(x).unwrap_or(Value::Null)
}

/// The library as sync records, keyed `collection/id`.
pub fn records(store: &Store, sources: &[SourceConfig]) -> Result<BTreeMap<String, Record>, Error> {
    let map = Map::new(sources);
    let mut out = BTreeMap::new();
    let mut put = |collection: &'static str, id: String, data: Value| {
        out.insert(format!("{collection}/{id}"), Record { collection, id, data });
    };
    for (s, at) in store.favorites_at()? {
        put("favorites", s.key.clone(), to_value(&Dated { song: song_out(&map, &s), at }));
    }
    for (c, at) in store.saved_at()? {
        if let Some(x) = map.saved_out(&c, at) {
            put("saved", x.r#ref.clone(), to_value(&x));
        }
    }
    for p in store.playlists()? {
        let songs = store.playlist_songs(p.id)?.iter().map(|s| song_out(&map, s)).collect();
        let uid = p.uid.clone();
        put("playlists", uid, to_value(&PlaylistOut { uid: p.uid, name: p.name, origin: p.origin, thumb: p.thumb, created_at: p.created_at, songs }));
    }
    for (s, at) in store.history(HISTORY_SYNC)? {
        put("history", format!("{}~{at}", s.key), to_value(&Dated { song: song_out(&map, &s), at }));
    }
    for (name, eq) in store.get::<fx::AudioFx>(fx::KEY).unwrap_or_default().custom {
        put("settings", format!("{PRESET}{name}"), to_value(&Preset { name, eq }));
    }
    Ok(out)
}

/// Applies records from the backend to the store. With `merge` (first sync after login), a
/// playlist on both sides keeps the songs of both. Returns the `collection/id` keys handled.
pub fn apply(store: &Store, sources: &[SourceConfig], changes: Vec<Change>, merge: bool) -> Result<Vec<String>, Error> {
    let map = Map::new(sources);
    let mut done = Vec::new();
    for c in changes {
        let data = if c.deleted { None } else { c.data };
        match c.collection.as_str() {
            "favorites" => {
                store.remove_favorite(&c.id)?;
                let d = data.and_then(|v| serde_json::from_value::<Dated>(v).ok());
                if let Some((s, at)) = d.and_then(|d| Some((song_in(&map, d.song)?, d.at))) {
                    store.add_favorite_at(&s, at)?;
                }
            }
            "saved" => {
                if let Some(r) = map.ref_in(&c.id) {
                    store.unsave(&r)?;
                }
                let d = data.and_then(|v| serde_json::from_value::<SavedOut>(v).ok());
                if let Some((card, at)) = d.and_then(|d| map.saved_in(d)) {
                    store.save_card(&card, at)?;
                }
            }
            "playlists" => {
                let old = store.playlist_by_uid(&c.id);
                match data.and_then(|v| serde_json::from_value::<PlaylistOut>(v).ok()) {
                    None => {
                        if let Some(id) = old {
                            store.delete_playlist(id)?;
                        }
                    }
                    Some(p) => {
                        let mut songs: Vec<Song> = p.songs.into_iter().filter_map(|v| song_in(&map, v)).collect();
                        if let (true, Some(id)) = (merge, old) {
                            let keys: HashSet<String> = songs.iter().map(|s| s.key.clone()).collect();
                            songs.extend(store.playlist_songs(id)?.into_iter().filter(|s| !keys.contains(&s.key)));
                        }
                        let id = match old {
                            Some(id) => id,
                            None => store.create_playlist_with(&c.id, &p.name, p.origin.as_deref(), p.thumb.as_deref(), p.created_at)?,
                        };
                        store.replace_playlist(id, &p.name, p.origin.as_deref(), p.thumb.as_deref(), &songs)?;
                    }
                }
            }
            "history" => {
                if let Some((key, at)) = c.id.rsplit_once('~').and_then(|(k, a)| Some((k, a.parse::<i64>().ok()?))) {
                    store.remove_history_at(key, at)?;
                }
                let d = data.and_then(|v| serde_json::from_value::<Dated>(v).ok());
                if let Some((s, at)) = d.and_then(|d| Some((song_in(&map, d.song)?, d.at))) {
                    store.push_history_at(&s, at)?;
                }
            }
            "settings" => {
                let Some(name) = c.id.strip_prefix(PRESET) else { continue };
                let mut f = store.get::<fx::AudioFx>(fx::KEY).unwrap_or_default();
                f.custom.retain(|(n, _)| n != name);
                if let Some(p) = data.and_then(|v| serde_json::from_value::<Preset>(v).ok()) {
                    f.custom.push((name.to_string(), p.eq.map(|g| g.clamp(-fx::EQ_MAX, fx::EQ_MAX))));
                }
                store.set(fx::KEY, &f)?;
            }
            _ => continue,
        }
        done.push(format!("{}/{}", c.collection, c.id));
    }
    Ok(done)
}

/// Song ID for a song stored with an old key (`sourceId~trackId`), `None` if it cannot be made
/// (its source was removed). Songs whose source sends `origin` (Audius, Commons, Musopen) get the
/// source's track address here, since the old data does not have `origin`.
pub fn upgrade(song: &Song, sources: &[SourceConfig]) -> Option<Song> {
    let (src, id) = song.key.split_once('~')?;
    let link = if src == "spotify" {
        spotify::track_link(id)
    } else {
        let url = &sources.iter().find(|s| s.id == src)?.url;
        songid::song_link(url, id, None, song.yt_id.as_deref())
    };
    let mut s = song.clone();
    s.key = songid::id_of(&link);
    s.link = link;
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Link, RefKind};

    fn src(id: &str, url: &str) -> SourceConfig {
        serde_json::from_value(serde_json::json!({ "id": id, "url": url, "name": id, "enabled": true })).unwrap()
    }

    fn song(src: &str, id: &str) -> Song {
        let link = songid::song_link(&format!("https://{src}.org/"), id, None, None);
        Song {
            key: songid::id_of(&link),
            link,
            title: format!("Song {id}"),
            artists: vec![Link { name: "A".into(), r#ref: Some(Ref { kind: RefKind::Artist, src: src.into(), id: "a~1".into() }) }],
            album: None,
            dur: Some(100.0),
            thumb: None,
            explicit: false,
            isrc: None,
            yt_id: None,
            alts: vec![Alt { src: src.into(), id: id.into() }],
        }
    }

    #[test]
    fn round_trip_between_devices() {
        // Same source, different local numbers on the two devices
        let a_src = [src("s1", "https://x.org/"), src("s2", "https://gone.org/")];
        let b_src = [src("q9", "https://x.org/")];
        let a = Store::open_in_memory().unwrap();
        a.add_favorite_at(&song("s1", "1"), 100).unwrap();
        a.push_history_at(&song("s1", "2"), 50).unwrap();
        let pl = a.create_playlist("Mix", None, None).unwrap();
        a.add_to_playlist(pl, &[song("s1", "1"), song("s2", "3")]).unwrap();
        let file = export(&a, &a_src).unwrap();
        assert!(file.contains("\"artist~https://x.org/~a~1\""), "{file}");

        let b = Store::open_in_memory().unwrap();
        let stats = import(&b, &b_src, &file).unwrap();
        assert_eq!(stats, ImportStats { favorites: 1, saved: 0, playlists: 1, songs: 2, history: 1 });
        let fav = &b.favorites_at().unwrap()[0];
        assert_eq!((fav.0.alts[0].src.as_str(), fav.1), ("q9", 100));
        assert_eq!(fav.0.artists[0].r#ref, Some(Ref { kind: RefKind::Artist, src: "q9".into(), id: "a~1".into() }));
        let songs = b.playlist_songs(b.playlists().unwrap()[0].id).unwrap();
        // The source of the second song is unknown on device B: no location, still in the list
        assert_eq!((songs.len(), songs[1].alts.len()), (2, 0));

        // A second import adds nothing
        assert_eq!(import(&b, &b_src, &file).unwrap(), ImportStats::default());
        assert!(import(&b, &b_src, "{\"x\":1}").is_err());
    }

    #[test]
    fn sync_records_between_devices() {
        let a_src = [src("s1", "https://x.org/")];
        let b_src = [src("q9", "https://x.org/")];
        let a = Store::open_in_memory().unwrap();
        a.add_favorite_at(&song("s1", "1"), 100).unwrap();
        a.push_history_at(&song("s1", "2"), 50).unwrap();
        a.save_card(&Card { r#ref: Ref { kind: RefKind::Album, src: "s1".into(), id: "al1".into() }, title: "Al".into(), subtitle: String::new(), thumb: None }, 70).unwrap();
        let pl = a.create_playlist("Mix", None, None).unwrap();
        a.add_to_playlist(pl, &[song("s1", "1")]).unwrap();
        let recs = records(&a, &a_src).unwrap();
        assert_eq!(recs.values().map(|r| r.collection).collect::<Vec<_>>(), ["favorites", "history", "playlists", "saved"]);
        assert!(recs.contains_key("saved/album~https://x.org/~al1"));

        // Device B has the same playlist with another song: the first sync keeps both
        let b = Store::open_in_memory().unwrap();
        let uid = a.playlists().unwrap()[0].uid.clone();
        let bp = b.create_playlist_with(&uid, "Mix", None, None, 1).unwrap();
        b.add_to_playlist(bp, &[song("q9", "7")]).unwrap();
        let as_changes = |recs: &BTreeMap<String, Record>| recs.values().map(|r| Change { collection: r.collection.into(), id: r.id.clone(), deleted: false, data: Some(r.data.clone()) }).collect::<Vec<_>>();
        assert_eq!(apply(&b, &b_src, as_changes(&recs), true).unwrap().len(), 4);
        assert_eq!(b.favorites_at().unwrap()[0].0.alts[0].src, "q9");
        assert_eq!(b.saved_at().unwrap()[0].0.r#ref, Ref { kind: RefKind::Album, src: "q9".into(), id: "al1".into() });
        assert_eq!(b.history(10).unwrap()[0].1, 50);
        let titles: Vec<String> = b.playlist_songs(bp).unwrap().into_iter().map(|s| s.title).collect();
        assert_eq!(titles, ["Song 1", "Song 7"]);
        // The same records as on device A (apart from the merged playlist)
        let back = records(&b, &b_src).unwrap();
        for k in ["favorites", "history", "saved"] {
            let key = recs.keys().find(|x| x.starts_with(k)).unwrap();
            assert_eq!(back[key], recs[key], "{k}");
        }
        // Deletions
        let del = |c: &str, id: &str| Change { collection: c.into(), id: id.into(), deleted: true, data: None };
        let fav = recs.values().find(|r| r.collection == "favorites").unwrap().id.clone();
        apply(&b, &b_src, vec![del("playlists", &uid), del("saved", "album~https://x.org/~al1"), del("favorites", &fav)], false).unwrap();
        assert!(b.playlists().unwrap().is_empty() && b.saved_at().unwrap().is_empty() && b.favorites_at().unwrap().is_empty());
    }

    #[test]
    fn spotify_refs_survive() {
        let map = Map::new(&[]);
        let mut s = song("s1", "1");
        s.artists[0].r#ref = Some(Ref { kind: RefKind::Artist, src: SPOTIFY.into(), id: "0gxyHStUsqpMadRV0Di1Qt".into() });
        let out = song_out(&map, &s);
        assert_eq!(out["artists"][0]["ref"], "artist~https://open.spotify.com/~0gxyHStUsqpMadRV0Di1Qt");
        assert_eq!(map.song(&map.song(&s, true), false).artists[0].r#ref, s.artists[0].r#ref);
    }

    #[test]
    fn upgrades_old_keys() {
        let sources = [src("s1", "https://x.org/")];
        let mut old = song("s1", "7");
        old.key = "s1~7".into();
        old.link.clear();
        let new = upgrade(&old, &sources).unwrap();
        assert_eq!(new.link, "https://x.org/track/7");
        old.key = "spotify~abc".into();
        assert_eq!(upgrade(&old, &sources).unwrap().link, "https://open.spotify.com/track/abc");
        old.key = "s5~1".into();
        assert_eq!(upgrade(&old, &sources), None);

        let store = Store::open_in_memory().unwrap();
        let mut a = song("s1", "7");
        a.key = "s1~7".into();
        store.add_favorite(&a).unwrap();
        store.add_favorite(&new).unwrap(); // already there under the new ID
        assert_eq!(store.migrate_keys(|s| upgrade(s, &sources)).unwrap(), 1);
        let favs = store.favorites().unwrap();
        assert_eq!((favs.len(), favs[0].key.as_str()), (1, new.key.as_str()));
    }

    #[test]
    fn presets_sync() {
        let a = Store::open_in_memory().unwrap();
        let mut f = fx::AudioFx::default();
        f.custom.push(("Mine".into(), [1.0; 10]));
        a.set(fx::KEY, &f).unwrap();
        let recs = records(&a, &[]).unwrap();
        let r = &recs["settings/eqPreset:Mine"];
        let b = Store::open_in_memory().unwrap();
        let ch = |deleted, data| serde_json::from_value::<Change>(serde_json::json!({ "collection": "settings", "id": "eqPreset:Mine", "updated": 1, "deleted": deleted, "data": data })).unwrap();
        apply(&b, &[], vec![ch(false, r.data.clone())], false).unwrap();
        assert_eq!(b.get::<fx::AudioFx>(fx::KEY).unwrap().custom, f.custom);
        apply(&b, &[], vec![ch(true, Value::Null)], false).unwrap();
        assert!(b.get::<fx::AudioFx>(fx::KEY).unwrap().custom.is_empty());
    }
}
