//! Muzic source "YouTube Music": home page, search, albums, artists, playlists and radio from YouTube Music.
//! Runs on: locally only (Docker, desktop app, `cargo run`). Not on Cloudflare: yt-dlp and the bgutil
//! PO-token server cannot run in a Worker, and YouTube binds audio URLs to the IP that requested them.
//! Standard: docs/SOURCE-API.md. Metadata comes from the internal YouTube Music API (InnerTube), audio URLs
//! from yt-dlp. The audio is proxied through this source because YouTube binds the URLs to its IP.
//!
//! Settings: YTDLP (yt-dlp binary, default from PATH), BGUTIL_URL (default http://bgutil:4416),
//! AUDIO_FORMAT (yt-dlp format, default AAC itag 140), PORT (default 8080) and the shared ones.
//! Using YouTube content through third-party clients violates YouTube's terms. Run it at your own risk.

// ==== 1. MANIFEST ====

pub mod manifest {
    pub const NAME: &str = "YouTube Music";
    pub const SHORT: &str = "YTM";
    pub const DESCRIPTION: &str =
        "Music from YouTube Music, played through this source (yt-dlp + bgutil).";
    pub const FEATURES: &[&str] = &[
        "search", "home", "album", "artist", "playlist", "radio", "suggest", "lookup",
    ];
    /// (codec, bitrate in kbps)
    pub const FORMATS: &[(&str, Option<u32>)] = &[("aac", Some(128))];
    /// Whether this source can run as a Cloudflare Worker.
    pub const CLOUDFLARE: bool = false;
    /// Whether this source serves files from a folder the operator picks. It reads the folder from `FOLDER`.
    pub const FOLDER: bool = false;
    /// Environment variables this source reads in addition to the shared ones.
    pub const VARS: &[&str] = &["YTDLP", "BGUTIL_URL", "AUDIO_FORMAT", "PATH"];
    /// Default port when started on its own.
    pub const PORT: u16 = 8080;
}

// ==== 2. CATALOG ====

pub mod catalog {
    use crate::shared::*;
    use serde_json::{Value, json};

    const HL: &str = "de";
    const GL: &str = "DE";
    const WEB_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
    const CLIENT_VERSION: &str = "1.20241127.01.00";
    /// Validity of signed audio links.
    const STREAM_TTL: u64 = 6 * 3600;
    const FORMAT: (&str, u32, &str) = ("aac", 128, "audio/mp4");
    /// Search filters (songs only / videos only). Only these answers contain length and album.
    const FILTER_SONGS: &str = "EgWKAQIIAWoKEAkQBRAKEAMQBA==";
    const FILTER_VIDEOS: &str = "EgWKAQIQAWoKEAkQChAFEAMQBA==";
    const LABELS: &[&str] = &[
        "Song",
        "Titel",
        "Video",
        "Album",
        "Single",
        "EP",
        "Künstler",
        "Artist",
        "Playlist",
        "Episode",
        "Podcast",
        "Profil",
    ];
    const UNKNOWN: &str = "Unknown";

    // ---------- InnerTube client ----------

    async fn music(endpoint: &str, mut body: Value) -> Result<Value> {
        body["context"] = json!({ "client": { "clientName": "WEB_REMIX", "clientVersion": CLIENT_VERSION, "hl": HL, "gl": GL } });
        let url = format!("https://music.youtube.com/youtubei/v1/{endpoint}?prettyPrint=false");
        let headers = [
            ("User-Agent", WEB_UA),
            ("Origin", "https://music.youtube.com"),
            ("Referer", "https://music.youtube.com/"),
        ];
        post_json(&url, &headers, &body)
            .await
            .map_err(|e| Error::upstream(format!("YouTube Music: {}", e.message)))
    }

    // ---------- Small helpers ----------

    /// Removes null fields of an object.
    fn clean(mut v: Value) -> Value {
        if let Some(o) = v.as_object_mut() {
            o.retain(|_, x| !x.is_null());
        }
        v
    }

    fn s(v: &Value) -> &str {
        v.as_str().unwrap_or("")
    }

    fn nonempty(v: String) -> Value {
        if v.is_empty() { Value::Null } else { v.into() }
    }

    fn arr(v: &Value) -> &[Value] {
        v.as_array().map(Vec::as_slice).unwrap_or(&[])
    }

    /// Text of a `runs` or `simpleText` object.
    fn txt(t: &Value) -> String {
        match t["runs"].as_array() {
            Some(runs) => runs.iter().map(|r| s(&r["text"])).collect(),
            None => s(&t["simpleText"]).to_string(),
        }
    }

    fn split_dot(text: &str) -> Vec<String> {
        text.split(" • ")
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .collect()
    }

    fn is_word_id(id: &str, min: usize, max: usize) -> bool {
        (min..=max).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    }

    fn valid_video_id(id: &str) -> bool {
        is_word_id(id, 11, 11)
    }

    /// "3:45" or "1:02:03"
    fn is_duration(p: &str) -> bool {
        let parts: Vec<&str> = p.split(':').collect();
        (2..=3).contains(&parts.len())
            && (1..=2).contains(&parts[0].len())
            && parts
                .iter()
                .all(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit()))
            && parts[1..].iter().all(|x| x.len() == 2)
    }

    /// Lowercase ASCII contains, for the view counter filters.
    fn mentions(p: &str, words: &[&str]) -> bool {
        let l = p.to_lowercase();
        words.iter().any(|w| l.contains(&w.to_lowercase()))
    }

    fn big_thumb(url: &str) -> Value {
        if url.is_empty() {
            return Value::Null;
        }
        let url = if url.starts_with("//") {
            format!("https:{url}")
        } else {
            url.to_string()
        };
        // lh3/yt3 images can be scaled up through the size suffix
        if url.contains("googleusercontent.com") || url.contains("ggpht.com") {
            for (i, _) in url.match_indices("=w") {
                let rest = &url[i + 2..];
                let w = rest.bytes().take_while(u8::is_ascii_digit).count();
                if w > 0
                    && rest[w..].starts_with("-h")
                    && rest[w + 2..]
                        .bytes()
                        .next()
                        .is_some_and(|b| b.is_ascii_digit())
                {
                    return format!("{}=w544-h544-l90-rj", &url[..i]).into();
                }
            }
        }
        url.into()
    }

    fn thumb_of(o: &Value) -> Value {
        let list = [
            &o["musicThumbnailRenderer"]["thumbnail"]["thumbnails"],
            &o["croppedSquareThumbnailRenderer"]["thumbnail"]["thumbnails"],
            &o["thumbnail"]["thumbnails"],
            &o["thumbnails"],
        ]
        .into_iter()
        .find(|l| l.is_array())
        .map(arr)
        .unwrap_or(&[]);
        list.last()
            .map(|t| big_thumb(s(&t["url"])))
            .unwrap_or(Value::Null)
    }

    /// Where an endpoint leads: videoId/playlistId, or browseId with its kind (album, artist, playlist …).
    fn nav(ep: &Value) -> Value {
        if ep["watchEndpoint"].is_object() {
            return clean(
                json!({ "videoId": ep["watchEndpoint"]["videoId"], "playlistId": ep["watchEndpoint"]["playlistId"] }),
            );
        }
        if ep["watchPlaylistEndpoint"].is_object() {
            return clean(json!({ "playlistId": ep["watchPlaylistEndpoint"]["playlistId"] }));
        }
        let b = &ep["browseEndpoint"];
        if b.is_object() {
            let pt = s(
                &b["browseEndpointContextSupportedConfigs"]["browseEndpointContextMusicConfig"]["pageType"],
            );
            return clean(
                json!({ "browseId": b["browseId"], "kind": pt.replace("MUSIC_PAGE_TYPE_", "").to_lowercase() }),
            );
        }
        json!({})
    }

    fn explicit(r: &Value) -> bool {
        let badges = if r["badges"].is_array() {
            &r["badges"]
        } else {
            &r["subtitleBadges"]
        };
        arr(badges)
            .iter()
            .any(|b| b["musicInlineBadgeRenderer"]["icon"]["iconType"] == "MUSIC_EXPLICIT_BADGE")
    }

    fn artists_from(runs: &Value) -> Vec<Value> {
        arr(runs)
            .iter()
            .filter(|r| nav(&r["navigationEndpoint"])["kind"] == "artist")
            .map(|r| json!({ "name": r["text"], "browseId": r["navigationEndpoint"]["browseEndpoint"]["browseId"] }))
            .collect()
    }

    /// Splits a leading label ("Song", "Album" …) off the subtitle parts.
    fn take_label(parts: &mut Vec<String>) -> Value {
        if parts.first().is_some_and(|p| LABELS.contains(&p.as_str())) {
            parts.remove(0).into()
        } else {
            Value::Null
        }
    }

    /// Merges the endpoint into the item and sets `type`; None if it leads nowhere or has no title.
    fn finish(n: Value, fields: Value) -> Option<Value> {
        let mut item = n;
        for (k, v) in fields.as_object()?.iter() {
            item[k] = v.clone();
        }
        let kind = item["kind"]
            .as_str()
            .filter(|k| !k.is_empty())
            .map(str::to_string);
        let t = if item["videoId"].is_string() {
            "song".to_string()
        } else if item["browseId"].is_string() {
            kind.unwrap_or_else(|| "browse".into())
        } else if item["playlistId"].is_string() {
            "playlist".into()
        } else {
            return None;
        };
        item["type"] = t.into();
        let mut item = clean(item);
        item.as_object_mut()?.remove("kind");
        if s(&item["title"]).is_empty() {
            return None;
        }
        Some(item)
    }

    fn two_row(r: &Value) -> Option<Value> {
        let mut parts = split_dot(&txt(&r["subtitle"]));
        let label = take_label(&mut parts);
        finish(
            nav(&r["navigationEndpoint"]),
            json!({ "title": txt(&r["title"]), "subtitle": parts.join(" • "), "label": label, "artists": artists_from(&r["subtitle"]["runs"]), "thumb": thumb_of(&r["thumbnailRenderer"]), "explicit": explicit(r) }),
        )
    }

    fn responsive(r: &Value) -> Option<Value> {
        let cols: Vec<&Value> = arr(&r["flexColumns"])
            .iter()
            .map(|c| &c["musicResponsiveListItemFlexColumnRenderer"]["text"])
            .collect();
        let title_run = cols.first().map(|c| &c["runs"][0]).unwrap_or(&Value::Null);
        let video_id = [
            &r["playlistItemData"]["videoId"],
            &title_run["navigationEndpoint"]["watchEndpoint"]["videoId"],
            &r["overlay"]["musicItemThumbnailOverlayRenderer"]["content"]["musicPlayButtonRenderer"]
                ["playNavigationEndpoint"]["watchEndpoint"]["videoId"],
        ]
        .into_iter()
        .find_map(|v| v.as_str().filter(|v| !v.is_empty()));
        let n = match video_id {
            Some(v) => json!({ "videoId": v }),
            None => nav(&r["navigationEndpoint"]),
        };
        let sub_runs: Vec<Value> = cols
            .iter()
            .skip(1)
            .flat_map(|c| arr(&c["runs"]).iter().cloned())
            .collect();
        let joined = cols
            .iter()
            .skip(1)
            .map(|c| txt(c))
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" • ");
        let mut parts = split_dot(&joined);
        let label = take_label(&mut parts);
        let mut duration =
            txt(&r["fixedColumns"][0]["musicResponsiveListItemFixedColumnRenderer"]["text"]);
        if let Some(i) = parts.iter().position(|p| is_duration(p)) {
            if duration.is_empty() {
                duration = parts[i].clone();
            }
            parts.remove(i);
        }
        // Drop view and listener counts from the subtitle
        parts.retain(|p| !mentions(p, &["Aufrufe", "Wiedergaben", "Hörer", "views", "plays"]));
        let album = sub_runs
            .iter()
            .find(|x| nav(&x["navigationEndpoint"])["kind"] == "album")
            .map(|x| json!({ "name": x["text"], "browseId": x["navigationEndpoint"]["browseEndpoint"]["browseId"] }))
            .unwrap_or(Value::Null);
        finish(
            n,
            json!({
                "title": txt(cols.first().copied().unwrap_or(&Value::Null)),
                "subtitle": parts.join(" • "),
                "label": label,
                "artists": artists_from(&Value::Array(sub_runs.clone())),
                "album": album,
                "duration": nonempty(duration),
                "index": nonempty(txt(&r["index"])),
                "thumb": thumb_of(&r["thumbnail"]),
                "explicit": explicit(r),
            }),
        )
    }

    fn card_shelf(r: &Value) -> Option<Value> {
        let ep = if r["title"]["runs"][0]["navigationEndpoint"].is_object() {
            &r["title"]["runs"][0]["navigationEndpoint"]
        } else {
            &r["onTap"]
        };
        let mut parts = split_dot(&txt(&r["subtitle"]));
        let label = take_label(&mut parts);
        let duration = parts.iter().find(|p| is_duration(p)).cloned();
        finish(
            nav(ep),
            json!({
                "title": txt(&r["title"]),
                "subtitle": parts.iter().filter(|p| !is_duration(p)).cloned().collect::<Vec<_>>().join(" • "),
                "duration": duration,
                "label": label,
                "artists": artists_from(&r["subtitle"]["runs"]),
                "thumb": thumb_of(&r["thumbnail"]),
                "explicit": explicit(r),
            }),
        )
    }

    fn item_of(c: &Value) -> Option<Value> {
        if c["musicTwoRowItemRenderer"].is_object() {
            return two_row(&c["musicTwoRowItemRenderer"]);
        }
        if c["musicResponsiveListItemRenderer"].is_object() {
            return responsive(&c["musicResponsiveListItemRenderer"]);
        }
        None
    }

    fn items_of(list: &Value) -> Vec<Value> {
        arr(list).iter().filter_map(item_of).collect()
    }

    fn is_item(c: &Value) -> bool {
        c["musicResponsiveListItemRenderer"].is_object() || c["musicTwoRowItemRenderer"].is_object()
    }

    /// All shelves (carousels, lists, grids …) of an InnerTube answer, in document order.
    fn sections_of(root: &Value) -> Vec<Value> {
        fn walk(o: &Value, out: &mut Vec<Value>) {
            match o {
                Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
                Value::Object(m) => {
                    for (k, v) in m {
                        match k.as_str() {
                            "musicCarouselShelfRenderer" => {
                                let h = &v["header"]["musicCarouselShelfBasicHeaderRenderer"];
                                out.push(json!({ "title": txt(&h["title"]), "layout": "carousel", "items": items_of(&v["contents"]) }));
                            }
                            "musicShelfRenderer" => out.push(json!({ "title": txt(&v["title"]), "layout": "list", "items": items_of(&v["contents"]) })),
                            "musicPlaylistShelfRenderer" => out.push(json!({ "title": "", "layout": "list", "items": items_of(&v["contents"]) })),
                            "gridRenderer" => out.push(json!({ "title": txt(&v["header"]["gridHeaderRenderer"]["title"]), "layout": "grid", "items": items_of(&v["items"]) })),
                            "musicCardShelfRenderer" => {
                                let mut items: Vec<Value> = card_shelf(v).into_iter().collect();
                                items.extend(items_of(&v["contents"]));
                                out.push(json!({ "title": "Top result", "layout": "top", "items": items }));
                            }
                            "itemSectionRenderer" if arr(&v["contents"]).iter().any(is_item) => {
                                // Newer search layout: loose results without a shelf title
                                let items = items_of(&v["contents"]);
                                match out.last_mut().filter(|l| l["layout"] == "loose") {
                                    Some(last) => last["items"].as_array_mut().unwrap().extend(items),
                                    None => out.push(json!({ "title": "Results", "layout": "loose", "items": items })),
                                }
                                let rest: Vec<Value> = arr(&v["contents"]).iter().filter(|c| !is_item(c)).cloned().collect();
                                walk(&Value::Array(rest), out);
                            }
                            "musicImmersiveHeaderRenderer" | "musicResponsiveHeaderRenderer" | "musicDetailHeaderRenderer" | "musicVisualHeaderRenderer" => {}
                            _ => walk(v, out),
                        }
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        walk(root, &mut out);
        out.retain(|s| !arr(&s["items"]).is_empty());
        out
    }

    /// Header of an album, artist or playlist page.
    fn header_of(root: &Value) -> Value {
        const KEYS: &[&str] = &[
            "musicResponsiveHeaderRenderer",
            "musicImmersiveHeaderRenderer",
            "musicDetailHeaderRenderer",
            "musicVisualHeaderRenderer",
            "musicEditablePlaylistDetailHeaderRenderer",
        ];
        fn find(o: &Value) -> Option<Value> {
            match o {
                Value::Array(a) => a.iter().find_map(find),
                Value::Object(m) => {
                    for k in KEYS {
                        if let Some(x) = m.get(*k).filter(|x| !x.is_null()) {
                            let h = if x["header"]["musicResponsiveHeaderRenderer"].is_object() {
                                &x["header"]["musicResponsiveHeaderRenderer"]
                            } else {
                                x
                            };
                            let subtitle = [txt(&h["subtitle"]), txt(&h["secondSubtitle"])]
                                .into_iter()
                                .filter(|t| !t.is_empty())
                                .collect::<Vec<_>>()
                                .join(" • ");
                            let description = [txt(&h["description"]["musicDescriptionShelfRenderer"]["description"]), txt(&h["description"])].into_iter().find(|t| !t.is_empty()).unwrap_or_default();
                            let thumb = Some(thumb_of(&h["thumbnail"]))
                                .filter(|t| !t.is_null())
                                .unwrap_or_else(|| thumb_of(&h["foregroundThumbnail"]));
                            return Some(clean(json!({
                                "title": txt(&h["title"]),
                                "subtitle": subtitle,
                                "strapline": nonempty(txt(&h["straplineTextOne"])),
                                "artists": artists_from(&h["straplineTextOne"]["runs"]),
                                "description": nonempty(description),
                                "thumb": thumb,
                            })));
                        }
                    }
                    m.values().find_map(find)
                }
                _ => None,
            }
        }
        find(root).unwrap_or(Value::Null)
    }

    // ---------- InnerTube calls ----------

    async fn yt_home() -> Result<Vec<Value>> {
        let (h, charts) = futures_util::join!(
            music("browse", json!({ "browseId": "FEmusic_home" })),
            music(
                "browse",
                json!({ "browseId": "FEmusic_charts", "formData": { "selectedValues": [GL] } })
            )
        );
        let mut sections = sections_of(&h?);
        if let Ok(c) = charts {
            sections.extend(sections_of(&c));
        }
        Ok(sections)
    }

    async fn yt_search(q: &str) -> Result<Vec<Value>> {
        let filtered = |params: &'static str| async move {
            music("search", json!({ "query": q, "params": params }))
                .await
                .ok()
        };
        let (r, songs, videos) = futures_util::join!(
            music("search", json!({ "query": q })),
            filtered(FILTER_SONGS),
            filtered(FILTER_VIDEOS)
        );
        Ok(group_search(&r?, songs.as_ref(), videos.as_ref()))
    }

    /// Search results in display order: top result, then songs, artists, albums, playlists, videos.
    /// `songs` and `videos` are the answers of the filtered searches, if they worked.
    fn group_search(r: &Value, songs: Option<&Value>, videos: Option<&Value>) -> Vec<Value> {
        let songs_of = |r: &Value| {
            sections_of(r)
                .into_iter()
                .flat_map(|s| arr(&s["items"]).to_vec())
                .filter(|i| i["type"] == "song" && i["videoId"].is_string())
                .collect::<Vec<_>>()
        };
        let (songs, videos) = (songs.map(songs_of), videos.map(songs_of));

        // Take length and album from the filtered results
        let extra: Vec<Value> = videos
            .iter()
            .flatten()
            .chain(songs.iter().flatten())
            .cloned()
            .collect();
        let enrich = |mut i: Value| -> Value {
            if let Some(e) = i["videoId"]
                .as_str()
                .and_then(|v| extra.iter().rev().find(|e| e["videoId"] == v))
            {
                for k in ["duration", "album"] {
                    if i[k].is_null() && !e[k].is_null() {
                        i[k] = e[k].clone();
                    }
                }
            }
            i
        };
        let key = |i: &Value| {
            [&i["videoId"], &i["browseId"], &i["playlistId"]]
                .into_iter()
                .find_map(|x| x.as_str().map(str::to_string))
                .unwrap_or_default()
        };

        let all = sections_of(r);
        let mut sections: Vec<Vec<Value>> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        for s in all.iter().filter(|s| s["layout"] == "top") {
            let items: Vec<Value> = arr(&s["items"]).iter().cloned().map(&enrich).collect();
            seen.extend(items.iter().map(key));
            sections.push(items);
        }
        let mut rest_seen = seen.clone();
        let rest: Vec<Value> = all
            .iter()
            .filter(|s| s["layout"] != "top")
            .flat_map(|s| arr(&s["items"]).to_vec())
            .filter(|i| {
                let k = key(i);
                if rest_seen.contains(&k) {
                    false
                } else {
                    rest_seen.push(k);
                    true
                }
            })
            .collect();
        // Songs/videos from the filtered searches; skip only the top result and results already shown
        let mut fresh = |list: &Option<Vec<Value>>| -> Vec<Value> {
            list.iter()
                .flatten()
                .filter(|i| {
                    let v = s(&i["videoId"]).to_string();
                    if seen.contains(&v) {
                        false
                    } else {
                        seen.push(v);
                        true
                    }
                })
                .cloned()
                .collect()
        };
        type Test = fn(&Value) -> bool;
        let groups: [(&str, Test); 5] = [
            ("Songs", |i| i["type"] == "song" && i["label"] != "Video"),
            ("Artists", |i| i["type"] == "artist"),
            ("Albums", |i| i["type"] == "album"),
            ("Playlists", |i| i["type"] == "playlist"),
            ("Videos", |i| i["type"] == "song" && i["label"] == "Video"),
        ];
        for (title, test) in groups {
            let items = if title == "Songs" && songs.as_ref().is_some_and(|l| !l.is_empty()) {
                fresh(&songs)
            } else if title == "Videos" && videos.as_ref().is_some_and(|l| !l.is_empty()) {
                fresh(&videos)
            } else {
                rest.iter()
                    .filter(|i| test(i))
                    .cloned()
                    .map(&enrich)
                    .collect()
            };
            if !items.is_empty() {
                sections.push(items);
            }
        }
        sections.into_iter().flatten().collect()
    }

    async fn yt_browse(browse_id: &str) -> Result<Value> {
        if !is_word_id(browse_id, 2, 80) {
            return Err(Error::bad_request("invalid id"));
        }
        // Playlist IDs (PL…, RD…, OLAK…) need the VL prefix
        let id = if ["PL", "RD", "OLAK", "LRYR"]
            .iter()
            .any(|p| browse_id.starts_with(p))
        {
            format!("VL{browse_id}")
        } else {
            browse_id.to_string()
        };
        let r = music("browse", json!({ "browseId": id })).await?;
        let header = header_of(&r);
        let mut sections = sections_of(&r);
        // Album tracks have no cover of their own: take the header cover (and artists)
        for sec in &mut sections {
            for it in sec["items"].as_array_mut().into_iter().flatten() {
                if it["thumb"].is_null() && !header["thumb"].is_null() {
                    it["thumb"] = header["thumb"].clone();
                }
                if arr(&it["artists"]).is_empty() && !arr(&header["artists"]).is_empty() {
                    it["artists"] = header["artists"].clone();
                }
            }
        }
        Ok(json!({ "header": header, "sections": sections }))
    }

    async fn yt_next(video_id: &str) -> Result<Value> {
        if !valid_video_id(video_id) {
            return Err(Error::bad_request("invalid video id"));
        }
        let r = music(
            "next",
            json!({ "videoId": video_id, "playlistId": format!("RDAMVM{video_id}"), "isAudioOnly": true, "enablePersistentPlaylistPanel": true, "tunerSettingValue": "AUTOMIX_SETTING_NORMAL" }),
        )
        .await?;
        fn walk(o: &Value, out: &mut Vec<Value>) {
            match o {
                Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
                Value::Object(m) => {
                    if let Some(p) = m.get("playlistPanelVideoRenderer") {
                        let byline: Vec<String> = txt(&p["longBylineText"])
                            .split(" • ")
                            .filter(|x| {
                                !(x.len() == 4 && x.bytes().all(|b| b.is_ascii_digit()))
                                    && !mentions(x, &["Aufrufe", "Likes", "views"])
                            })
                            .map(str::to_string)
                            .collect();
                        out.push(clean(json!({
                            "type": "song",
                            "videoId": p["videoId"],
                            "title": txt(&p["title"]),
                            "subtitle": byline.join(" • "),
                            "artists": artists_from(&p["longBylineText"]["runs"]),
                            "duration": nonempty(txt(&p["lengthText"])),
                            "thumb": thumb_of(&p["thumbnail"]),
                        })));
                        return;
                    }
                    m.values().for_each(|x| walk(x, out));
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        walk(&r, &mut out);
        let mut seen = Vec::new();
        out.retain(|x| {
            x["videoId"].as_str().is_some_and(|v| {
                if seen.contains(&v.to_string()) {
                    false
                } else {
                    seen.push(v.to_string());
                    true
                }
            })
        });
        Ok(json!({ "items": out }))
    }

    // ---------- Conversion to the objects of the standard ----------

    fn parse_duration(v: &Value) -> Value {
        if v.is_number() {
            return v.clone();
        }
        let t = s(v);
        let parts: Vec<&str> = t.split(':').collect();
        let ok = (2..=3).contains(&parts.len())
            && !parts[0].is_empty()
            && parts.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit()))
            && parts[1..].iter().all(|p| p.len() == 2);
        if !ok {
            return Value::Null;
        }
        parts
            .iter()
            .fold(0u64, |a, p| a * 60 + p.parse::<u64>().unwrap_or(0))
            .into()
    }

    fn year_of(text: &str) -> Value {
        let b = text.as_bytes();
        let is_w = |i: usize| {
            b.get(i)
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
        };
        for i in 0..b.len().saturating_sub(3) {
            let four = &text.as_bytes()[i..i + 4];
            if four.iter().all(u8::is_ascii_digit)
                && (four.starts_with(b"19") || four.starts_with(b"20"))
                && (i == 0 || !is_w(i - 1))
                && !is_w(i + 4)
            {
                return text[i..i + 4]
                    .parse::<u64>()
                    .map(Value::from)
                    .unwrap_or(Value::Null);
            }
        }
        Value::Null
    }

    fn artists_of(i: &Value, fallback: Option<&str>) -> Value {
        let list = arr(&i["artists"]);
        if !list.is_empty() {
            return list
                .iter()
                .map(|a| clean(json!({ "id": a["browseId"], "name": a["name"] })))
                .collect();
        }
        let name = fallback
            .unwrap_or(s(&i["subtitle"]))
            .split(" • ")
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        json!([{ "name": if name.is_empty() { UNKNOWN.to_string() } else { name } }])
    }

    #[derive(Default)]
    struct TrackCtx {
        artist: Option<String>,
        cover: Value,
        album: Value,
    }

    fn to_track(i: &Value, cx: &TrackCtx) -> Option<Value> {
        let id = i["videoId"].as_str()?;
        let album = if i["album"].is_object() {
            json!({ "id": i["album"]["browseId"], "title": i["album"]["name"] })
        } else {
            cx.album.clone()
        };
        Some(clean(json!({
            "id": id,
            "type": "track",
            "title": i["title"],
            "artists": artists_of(i, cx.artist.as_deref()),
            "album": album,
            "duration": parse_duration(&i["duration"]),
            "cover": if i["thumb"].is_null() { cx.cover.clone() } else { i["thumb"].clone() },
            "explicit": i["explicit"] == true,
            "ytId": id,
        })))
    }

    fn to_item(i: &Value) -> Option<Value> {
        match s(&i["type"]) {
            "song" => to_track(i, &TrackCtx::default()),
            "album" => Some(clean(json!({ "id": i["browseId"], "type": "album", "title": i["title"], "artists": artists_of(i, None), "cover": i["thumb"], "year": year_of(s(&i["subtitle"])) }))),
            "playlist" => {
                let id = [&i["browseId"], &i["playlistId"]].into_iter().find(|x| x.as_str().is_some_and(|x| !x.is_empty()))?;
                Some(clean(json!({ "id": id, "type": "playlist", "title": i["title"], "subtitle": nonempty(s(&i["subtitle"]).to_string()), "cover": i["thumb"] })))
            }
            "artist" => i["browseId"].is_string().then(|| clean(json!({ "id": i["browseId"], "type": "artist", "name": i["title"], "cover": i["thumb"] }))),
            _ => None,
        }
    }

    fn sections_out(sections: &Value) -> Vec<Value> {
        arr(sections)
            .iter()
            .map(|s| json!({ "title": s["title"].as_str().unwrap_or(""), "items": arr(&s["items"]).iter().filter_map(to_item).collect::<Vec<_>>() }))
            .filter(|s| !arr(&s["items"]).is_empty())
            .collect()
    }

    fn unique_by_id(list: Vec<Value>) -> Vec<Value> {
        let mut seen = Vec::new();
        list.into_iter()
            .filter(|x| {
                let k = format!("{}{}", s(&x["type"]), x["id"]);
                if seen.contains(&k) {
                    false
                } else {
                    seen.push(k);
                    true
                }
            })
            .collect()
    }

    async fn browse_cached(id: &str) -> Result<Value> {
        memo(&format!("browse:{id}"), 3600, || yt_browse(id)).await
    }

    async fn next_cached(id: &str) -> Result<Value> {
        memo(&format!("next:{id}"), 600, || yt_next(id)).await
    }

    /// Tracks of an album or playlist page plus the header-derived context.
    async fn browse_tracks(id: &str) -> Result<(Value, TrackCtx, Vec<Value>)> {
        let b = browse_cached(id).await?;
        let h = b["header"].clone();
        let artist = h["artists"][0]["name"]
            .as_str()
            .or(h["strapline"].as_str())
            .filter(|a| !a.is_empty())
            .map(str::to_string);
        let cx = TrackCtx {
            artist,
            cover: h["thumb"].clone(),
            album: Value::Null,
        };
        let tracks = arr(&b["sections"])
            .iter()
            .filter(|s| arr(&s["items"]).iter().any(|i| i["videoId"].is_string()))
            .flat_map(|s| {
                arr(&s["items"])
                    .iter()
                    .filter(|i| i["videoId"].is_string())
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .collect();
        Ok((h, cx, tracks))
    }

    async fn search_cached(q: &str) -> Result<Value> {
        let q: String = q.trim().chars().take(200).collect();
        memo(&format!("search:{}", q.to_lowercase()), 600, || async {
            let items: Vec<Value> = yt_search(&q).await?.iter().filter_map(to_item).collect();
            // Items without a known artist (e.g. the top result) to the back, so de-duplication keeps the full one
            let unknown = |x: &Value| x["type"] == "track" && x["artists"][0]["name"] == UNKNOWN;
            let mut ordered: Vec<&Value> = items.iter().collect();
            ordered.sort_by_key(|x| unknown(x));
            let pick = |t: &str| unique_by_id(ordered.iter().filter(|x| x["type"] == t).map(|x| (*x).clone()).collect());
            let tracks: Vec<Value> = pick("track").into_iter().take(30).collect();
            Ok(json!({ "tracks": tracks, "albums": pick("album"), "artists": pick("artist"), "playlists": pick("playlist") }))
        })
        .await
    }

    // ---------- Catalog functions ----------

    pub fn manifest_extra(_cx: &Ctx) -> Value {
        Value::Null
    }

    /// `/audio/{id}` (signed audio proxy) and `/health` (diagnosis), both before the password check.
    pub async fn extra(cx: &Ctx<'_>) -> Option<Result<Resp>> {
        STARTED.get_or_init(now);
        let seg = cx.req.segments();
        match seg.first().map(String::as_str) {
            Some("health") => Some(Ok(Resp::json(&json!({
                "ok": true,
                "started": iso_time(*STARTED.get_or_init(now)),
                "ytdlp": memo("ytdlp-version", 3600, || async { Ok(ytdlp::version(&ytdlp::Config::from(cx)).await.map(Value::from).unwrap_or(Value::Null)) }).await.unwrap_or(Value::Null),
                "streams": ytdlp::stats(),
            })))),
            Some("audio") if seg.len() > 1 => {
                if !check_signature(cx, &seg[1]) {
                    return Some(Err(Error::new(403, "link expired or invalid")));
                }
                Some(audio::serve(cx, &seg[1]).await)
            }
            _ => None,
        }
    }

    static STARTED: std::sync::OnceLock<u64> = std::sync::OnceLock::new();

    pub async fn search(_cx: &Ctx<'_>, q: &str) -> Result<Value> {
        search_cached(q).await
    }

    pub async fn suggest(_cx: &Ctx<'_>, q: &str) -> Result<Value> {
        if q.trim().is_empty() {
            return Ok(json!([]));
        }
        memo(&format!("suggest:{}", q.to_lowercase()), 3600, || async {
            let r = music("music/get_search_suggestions", json!({ "input": q })).await?;
            fn walk(o: &Value, out: &mut Vec<Value>) {
                match o {
                    Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
                    Value::Object(m) => match m.get("searchSuggestionRenderer") {
                        Some(r) => out.push(txt(&r["suggestion"]).into()),
                        None => m.values().for_each(|x| walk(x, out)),
                    },
                    _ => {}
                }
            }
            let mut out = Vec::new();
            walk(&r, &mut out);
            out.truncate(8);
            Ok(Value::Array(out))
        })
        .await
    }

    pub async fn home(_cx: &Ctx<'_>) -> Result<Value> {
        memo("home", 1800, || async {
            Ok(Value::Array(sections_out(&Value::Array(yt_home().await?))))
        })
        .await
    }

    pub async fn track(_cx: &Ctx<'_>, id: &str) -> Result<Value> {
        let r = next_cached(id).await?;
        let items = arr(&r["items"]);
        let t = items
            .iter()
            .find(|x| x["videoId"] == id)
            .or(items.first())
            .filter(|t| t["videoId"] == id)
            .ok_or_else(|| Error::not_found("track"))?;
        Ok(
            json!({ "track": to_track(t, &TrackCtx::default()), "formats": [{ "codec": FORMAT.0, "bitrate": FORMAT.1, "mime": FORMAT.2 }] }),
        )
    }

    pub async fn stream(cx: &Ctx<'_>, id: &str, _format: usize) -> Result<Value> {
        if !valid_video_id(id) {
            return Err(Error::bad_request("invalid id"));
        }
        // Fetch the URL in the background already, so playback starts faster
        let config = ytdlp::Config::from(cx);
        let vid = id.to_string();
        tokio::spawn(async move {
            let _ = ytdlp::audio_source(&config, &vid).await;
        });
        let url = format!(
            "{}/audio/{id}{}",
            cx.base_url(),
            signed_query(cx, id, STREAM_TTL)
        );
        Ok(
            json!({ "url": url, "codec": FORMAT.0, "bitrate": FORMAT.1, "mime": FORMAT.2, "expires": now() + STREAM_TTL }),
        )
    }

    pub async fn album(_cx: &Ctx<'_>, id: &str) -> Result<Value> {
        let (h, mut tcx, tracks) = browse_tracks(id).await?;
        let artists = if arr(&h["artists"]).is_empty() {
            json!([{ "name": tcx.artist.clone().unwrap_or_else(|| UNKNOWN.into()) }])
        } else {
            arr(&h["artists"])
                .iter()
                .map(|a| clean(json!({ "id": a["browseId"], "name": a["name"] })))
                .collect()
        };
        let album = clean(
            json!({ "id": id, "type": "album", "title": h["title"], "artists": artists, "cover": h["thumb"], "year": year_of(s(&h["subtitle"])) }),
        );
        tcx.album = json!({ "id": id, "title": h["title"] });
        Ok(
            json!({ "album": album, "tracks": tracks.iter().filter_map(|t| to_track(t, &tcx)).collect::<Vec<_>>() }),
        )
    }

    pub async fn artist(_cx: &Ctx<'_>, id: &str) -> Result<Value> {
        let b = browse_cached(id).await?;
        let h = &b["header"];
        Ok(
            json!({ "artist": clean(json!({ "id": id, "type": "artist", "name": h["title"], "cover": h["thumb"] })), "sections": sections_out(&b["sections"]) }),
        )
    }

    pub async fn playlist(_cx: &Ctx<'_>, id: &str) -> Result<Value> {
        let (h, _, tracks) = browse_tracks(id).await?;
        let playlist = clean(
            json!({ "id": id, "type": "playlist", "title": h["title"], "subtitle": nonempty(s(&h["subtitle"]).to_string()), "cover": h["thumb"] }),
        );
        Ok(
            json!({ "playlist": playlist, "tracks": tracks.iter().filter_map(|t| to_track(t, &TrackCtx::default())).collect::<Vec<_>>() }),
        )
    }

    pub async fn radio(_cx: &Ctx<'_>, id: &str) -> Result<Value> {
        let r = next_cached(id).await?;
        Ok(Value::Array(
            arr(&r["items"])
                .iter()
                .filter_map(|t| to_track(t, &TrackCtx::default()))
                .collect(),
        ))
    }

    pub async fn lookup(cx: &Ctx<'_>, want: &Value) -> Result<Option<Value>> {
        if let Some(yt) = want["ytId"].as_str().filter(|v| valid_video_id(v)) {
            return Ok(track(cx, yt).await.ok().map(|r| r["track"].clone()));
        }
        let title = s(&want["title"]);
        if title.is_empty() {
            return Ok(None);
        }
        let r = search_cached(format!("{title} {}", primary_artist(want)).trim()).await?;
        Ok(arr(&r["tracks"])
            .iter()
            .find(|t| same_track(t, want))
            .cloned())
    }

    /// Unix seconds as an ISO 8601 UTC time.
    fn iso_time(secs: u64) -> String {
        let days = (secs / 86400) as i64;
        let rem = secs % 86400;
        // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm)
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = yoe + era * 400 + i64::from(m <= 2);
        format!(
            "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
            rem / 3600,
            rem % 3600 / 60,
            rem % 60
        )
    }

    // ---------- yt-dlp ----------

    mod ytdlp {
        use super::iso_time;
        use crate::shared::*;
        use serde_json::{Value, json};
        use std::collections::HashMap;
        use std::sync::{Arc, Mutex};
        use std::time::Duration;

        const TIMEOUT: Duration = Duration::from_secs(60);

        /// How to call yt-dlp.
        #[derive(Clone)]
        pub struct Config {
            bin: String,
            path: Option<String>,
            bgutil: String,
            format: String,
        }

        impl Config {
            pub fn from(cx: &Ctx) -> Self {
                Config {
                    bin: cx.var("YTDLP").unwrap_or("yt-dlp").to_string(),
                    path: cx.var("PATH").map(str::to_string),
                    bgutil: cx
                        .var("BGUTIL_URL")
                        .unwrap_or("http://bgutil:4416")
                        .to_string(),
                    // AAC (itag 140) first: plays in all browsers incl. Safari/iOS
                    format: cx
                        .var("AUDIO_FORMAT")
                        .unwrap_or("140/bestaudio[ext=m4a]/bestaudio")
                        .to_string(),
                }
            }
        }

        /// A resolved audio URL. It is bound to this machine's IP.
        #[derive(Clone)]
        pub struct Source {
            pub url: String,
            pub headers: Vec<(String, String)>,
            pub mime: String,
            pub length: Option<u64>,
            pub format: String,
            pub expires: u64,
        }

        static CACHE: Mutex<Vec<(String, Source)>> = Mutex::new(Vec::new());
        static LOCKS: Mutex<Option<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> =
            Mutex::new(None);
        static STATS: Mutex<Option<Value>> = Mutex::new(None);

        pub fn stats() -> Value {
            STATS.lock().unwrap().clone().unwrap_or_else(|| json!({ "resolved": 0, "cached": 0, "failed": 0, "lastError": null, "lastOk": null }))
        }

        fn count(field: &str, extra: Option<(&str, Value)>) {
            let mut slot = STATS.lock().unwrap();
            let st = slot.get_or_insert_with(|| json!({ "resolved": 0, "cached": 0, "failed": 0, "lastError": null, "lastOk": null }));
            st[field] = (st[field].as_u64().unwrap_or(0) + 1).into();
            if let Some((k, v)) = extra {
                st[k] = v;
            }
        }

        async fn run(config: &Config, args: &[&str]) -> Result<String> {
            let mut cmd = tokio::process::Command::new(&config.bin);
            cmd.args(args)
                .stdin(std::process::Stdio::null())
                .kill_on_drop(true);
            if let Some(p) = &config.path {
                cmd.env("PATH", p);
            }
            #[cfg(windows)]
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
            let out = tokio::time::timeout(TIMEOUT, cmd.output())
                .await
                .map_err(|_| Error::upstream("yt-dlp timed out"))?
                .map_err(|e| Error::upstream(format!("yt-dlp could not be started: {e}")))?;
            if out.status.success() {
                return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
            }
            let err = String::from_utf8_lossy(&out.stderr);
            let line = err
                .lines()
                .filter(|l| l.contains("ERROR") || l.contains("WARNING"))
                .last()
                .map(str::trim)
                .map(str::to_string);
            Err(Error::upstream(line.unwrap_or_else(|| {
                format!("yt-dlp exited with {}", out.status)
            })))
        }

        fn query_param(url: &str, key: &str) -> Option<u64> {
            url.split_once('?')?
                .1
                .split('&')
                .find_map(|p| p.strip_prefix(&format!("{key}=")))?
                .parse()
                .ok()
        }

        async fn fetch_source(config: &Config, video_id: &str) -> Result<Source> {
            let pot = format!("youtubepot-bgutilhttp:base_url={}", config.bgutil);
            let url = format!("https://music.youtube.com/watch?v={video_id}");
            let out = run(
                config,
                &[
                    "--no-playlist",
                    "--no-warnings",
                    "--no-progress",
                    "-f",
                    &config.format,
                    "--extractor-args",
                    &pot,
                    "-j",
                    &url,
                ],
            )
            .await?;
            let j: Value =
                serde_json::from_str(&out).map_err(|e| Error::upstream(format!("yt-dlp: {e}")))?;
            // With a single format the URL is at the top, otherwise in the first requested format
            let f = if j["url"].is_string() {
                &j
            } else {
                &j["requested_formats"][0]
            };
            let url = f["url"]
                .as_str()
                .ok_or_else(|| Error::upstream("yt-dlp returned no URL"))?
                .to_string();
            let headers = f["http_headers"]
                .as_object()
                .map(|h| {
                    h.iter()
                        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                        .collect()
                })
                .unwrap_or_default();
            Ok(Source {
                headers,
                mime: if f["ext"] == "webm" {
                    "audio/webm"
                } else {
                    "audio/mp4"
                }
                .into(),
                length: f["filesize"].as_u64().or_else(|| query_param(&url, "clen")),
                format: f["format_id"].as_str().unwrap_or("").into(),
                expires: query_param(&url, "expire").unwrap_or(now() + 3 * 3600),
                url,
            })
        }

        pub fn forget(video_id: &str) {
            CACHE.lock().unwrap().retain(|(k, _)| k != video_id);
        }

        /// Audio URL for a video, cached until shortly before it expires. Concurrent calls share one yt-dlp run.
        pub async fn audio_source(config: &Config, video_id: &str) -> Result<Source> {
            let lock = LOCKS
                .lock()
                .unwrap()
                .get_or_insert_with(HashMap::new)
                .entry(video_id.to_string())
                .or_default()
                .clone();
            let _guard = lock.lock().await;
            if let Some((_, hit)) = CACHE
                .lock()
                .unwrap()
                .iter()
                .find(|(k, s)| k == video_id && s.expires > now() + 300)
            {
                count("cached", None);
                return Ok(hit.clone());
            }
            match fetch_source(config, video_id).await {
                Ok(src) => {
                    let mut cache = CACHE.lock().unwrap();
                    cache.retain(|(k, _)| k != video_id);
                    if cache.len() >= 500 {
                        cache.remove(0);
                    }
                    cache.push((video_id.to_string(), src.clone()));
                    count("resolved", Some(("lastOk", iso_time(now()).into())));
                    Ok(src)
                }
                Err(e) => {
                    count(
                        "failed",
                        Some((
                            "lastError",
                            json!({ "at": iso_time(now()), "videoId": video_id, "message": e.message }),
                        )),
                    );
                    Err(e)
                }
            }
        }

        pub async fn version(config: &Config) -> Option<String> {
            run(config, &["--version"])
                .await
                .ok()
                .map(|v| v.trim().to_string())
        }
    }

    // ---------- Audio proxy ----------

    mod audio {
        use super::ytdlp::{self, Source};
        use crate::shared::*;
        use futures_util::StreamExt;
        use futures_util::stream::BoxStream;
        use std::time::Duration;

        /// googlevideo dislikes huge Range requests, so the file is fetched in chunks and passed on as one stream.
        const CHUNK: u64 = 4 * 1024 * 1024;
        /// Freshly fetched URLs are often refused with 403 for a few seconds; then the same URL works.
        const RETRY_DELAYS: [u64; 4] = [1, 2, 3, 4];

        type Bytes = BoxStream<'static, std::io::Result<axum::body::Bytes>>;

        struct Puller {
            config: ytdlp::Config,
            id: String,
            src: Source,
        }

        impl Puller {
            async fn get(&self, s: u64, e: u64) -> Result<reqwest::Response> {
                let mut rb = client().get(&self.src.url);
                for (k, v) in &self.src.headers {
                    rb = rb.header(k, v);
                }
                rb.header("Range", format!("bytes={s}-{e}"))
                    .send()
                    .await
                    .map_err(|err| Error::upstream(format!("googlevideo: {err}")))
            }

            async fn pull(&mut self, s: u64, e: u64) -> Result<reqwest::Response> {
                let mut r = self.get(s, e).await?;
                for (i, delay) in RETRY_DELAYS.iter().enumerate() {
                    if !matches!(r.status().as_u16(), 403 | 410) {
                        break;
                    }
                    if i == 2 {
                        eprintln!(
                            "{}: googlevideo {} at bytes={s}-, fetching a new URL",
                            self.id,
                            r.status().as_u16()
                        );
                        ytdlp::forget(&self.id);
                        self.src = ytdlp::audio_source(&self.config, &self.id).await?;
                    }
                    tokio::time::sleep(Duration::from_secs(*delay)).await;
                    r = self.get(s, e).await?;
                }
                Ok(r)
            }
        }

        fn body_of(r: reqwest::Response) -> Bytes {
            r.bytes_stream()
                .map(|b| b.map_err(std::io::Error::other))
                .boxed()
        }

        pub async fn serve(cx: &Ctx<'_>, id: &str) -> Result<Resp> {
            let config = ytdlp::Config::from(cx);
            let src = ytdlp::audio_source(&config, id).await?;
            let range = cx
                .req
                .header("range")
                .and_then(|r| r.trim().strip_prefix("bytes="))
                .and_then(|r| r.split_once('-'))
                .and_then(|(a, b)| Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok())));
            let start = range.map_or(0, |r| r.0);
            let wanted = range.and_then(|r| r.1).unwrap_or(u64::MAX);
            let mut p = Puller {
                config,
                id: id.to_string(),
                src,
            };

            let first_end = wanted.min(start + CHUNK - 1);
            let first = p.pull(start, first_end).await?;
            if first.status().as_u16() == 416 {
                let total = p.src.length.map_or("*".to_string(), |l| l.to_string());
                return Ok(Resp::new(416).header("Content-Range", &format!("bytes */{total}")));
            }
            if !first.status().is_success() {
                eprintln!(
                    "{id}: googlevideo {} ({}), giving up",
                    first.status().as_u16(),
                    p.src.format
                );
                return Err(Error::upstream(format!(
                    "stream error {}",
                    first.status().as_u16()
                )));
            }
            let first_range = first
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            let total = p
                .src
                .length
                .or_else(|| first_range.rsplit('/').next().and_then(|t| t.parse().ok()))
                .unwrap_or(0);
            let resp = Resp::new(200)
                .header("Content-Type", &p.src.mime)
                .header("Accept-Ranges", "bytes")
                .header("Cache-Control", "private, max-age=3600");
            if total == 0 {
                let mut r = resp.header("Content-Range", &first_range);
                r.status = 206;
                r.body = Body::Stream(axum::body::Body::from_stream(body_of(first)));
                return Ok(r);
            }
            let end = wanted.min(total - 1);
            let mut resp = resp.header("Content-Length", &(end - start + 1).to_string());
            if range.is_some() {
                resp.status = 206;
                resp = resp.header("Content-Range", &format!("bytes {start}-{end}/{total}"));
            }
            if cx.req.method == "HEAD" {
                return Ok(resp);
            }
            let chunks = futures_util::stream::unfold(
                (Some(body_of(first)), first_end + 1, p),
                move |(mut cur, mut pos, mut p)| async move {
                    loop {
                        if let Some(s) = cur.as_mut() {
                            if let Some(item) = s.next().await {
                                return Some((item, (cur, pos, p)));
                            }
                        }
                        if pos > end {
                            return None;
                        }
                        let e = end.min(pos + CHUNK - 1);
                        match p.pull(pos, e).await {
                            Ok(r) if r.status().is_success() => {
                                cur = Some(body_of(r));
                                pos = e + 1;
                            }
                            Ok(r) => {
                                return Some((
                                    Err(std::io::Error::other(format!(
                                        "chunk {pos}: {}",
                                        r.status().as_u16()
                                    ))),
                                    (None, end + 1, p),
                                ));
                            }
                            Err(err) => {
                                return Some((
                                    Err(std::io::Error::other(err.message)),
                                    (None, end + 1, p),
                                ));
                            }
                        }
                    }
                },
            );
            resp.body = Body::Stream(axum::body::Body::from_stream(chunks));
            Ok(resp)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Prints the search result for recorded InnerTube answers in $YTM_REPLAY/{search,songs,videos}.json.
        #[test]
        fn replay_search() {
            let Ok(dir) = std::env::var("YTM_REPLAY") else {
                return;
            };
            let read = |n: &str| {
                std::fs::read_to_string(format!("{dir}/{n}.json"))
                    .ok()
                    .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            };
            let items: Vec<Value> = group_search(
                &read("search").unwrap(),
                read("songs").as_ref(),
                read("videos").as_ref(),
            )
            .iter()
            .filter_map(to_item)
            .collect();
            println!("REPLAY {}", serde_json::to_string(&items).unwrap());
        }

        #[test]
        fn helpers() {
            assert!(
                is_duration("3:45")
                    && is_duration("1:02:03")
                    && !is_duration("123")
                    && !is_duration("2026")
            );
            assert_eq!(parse_duration(&json!("1:02:03")), json!(3723));
            assert_eq!(parse_duration(&json!("abc")), Value::Null);
            assert_eq!(year_of("Album • 2019"), json!(2019));
            assert_eq!(year_of("12019"), Value::Null);
            assert_eq!(
                big_thumb("https://lh3.googleusercontent.com/abc=w120-h120-l90-rj"),
                json!("https://lh3.googleusercontent.com/abc=w544-h544-l90-rj")
            );
            assert_eq!(
                big_thumb("//i.ytimg.com/x.jpg"),
                json!("https://i.ytimg.com/x.jpg")
            );
            assert_eq!(iso_time(0), "1970-01-01T00:00:00Z");
            assert_eq!(iso_time(1_765_000_000), "2025-12-06T05:46:40Z");
        }

        #[test]
        fn parses_shelves_and_items() {
            let song = json!({ "musicResponsiveListItemRenderer": {
                "playlistItemData": { "videoId": "abcdefghijk" },
                "flexColumns": [
                    { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Hello" }] } } },
                    { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [
                        { "text": "Song" }, { "text": " • " },
                        { "text": "Adele", "navigationEndpoint": { "browseEndpoint": { "browseId": "UC1", "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ARTIST" } } } } },
                        { "text": " • " }, { "text": "4:55" }, { "text": " • " }, { "text": "1 Mrd. Aufrufe" }
                    ] } } }
                ] } });
            let root = json!({ "contents": [{ "musicCarouselShelfRenderer": { "header": { "musicCarouselShelfBasicHeaderRenderer": { "title": { "runs": [{ "text": "Hits von Heute" }] } } }, "contents": [song] } }] });
            let secs = sections_of(&root);
            assert_eq!(secs.len(), 1);
            let item = &secs[0]["items"][0];
            assert_eq!(item["type"], "song");
            assert_eq!(item["label"], "Song");
            assert_eq!(item["duration"], "4:55");
            assert_eq!(item["subtitle"], "Adele");
            let out = sections_out(&json!(secs));
            assert_eq!(out[0]["title"], "Hits von Heute");
            assert_eq!(
                out[0]["items"][0]["artists"][0],
                json!({ "id": "UC1", "name": "Adele" })
            );
            assert_eq!(out[0]["items"][0]["duration"], 295);
        }
    }
}

// ==== SHARED ====
// Everything from here to the end of the file is identical in every source.
// Edit it in sources/commons/commons.rs, then run `node sources/sync-shared.mjs`.

pub mod shared {
    use serde_json::{Value, json};
    use std::collections::HashMap;
    use std::sync::Mutex;

    use crate::{catalog, manifest};

    // ---------- Errors ----------

    #[derive(Debug, Clone, PartialEq)]
    pub struct Error {
        pub status: u16,
        pub message: String,
    }

    impl Error {
        pub fn new(status: u16, message: impl Into<String>) -> Self {
            Error {
                status,
                message: message.into(),
            }
        }
        pub fn not_found(what: &str) -> Self {
            Error::new(404, format!("{what} not found"))
        }
        pub fn bad_request(message: impl Into<String>) -> Self {
            Error::new(400, message)
        }
        pub fn upstream(message: impl Into<String>) -> Self {
            Error::new(502, message)
        }
        /// Endpoint or feature this source does not offer.
        pub fn unsupported() -> Self {
            Error::new(404, "unknown endpoint")
        }
    }

    impl std::fmt::Display for Error {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "{} {}", self.status, self.message)
        }
    }

    pub type Result<T> = std::result::Result<T, Error>;

    // ---------- Configuration ----------

    /// Environment variables every source understands.
    /// Every manifest says whether the source serves a folder; such a source reads it from `FOLDER`
    /// and cannot run as a Cloudflare Worker.
    const _: () = assert!(
        !(manifest::FOLDER && manifest::CLOUDFLARE),
        "a FOLDER source cannot run on Cloudflare"
    );

    pub const SHARED_VARS: &[&str] = &[
        "SOURCE_NAME",
        "SOURCE_SHORT",
        "SOURCE_CONTACT",
        "SOURCE_PASSWORD",
        "SIGNING_SECRET",
        "PUBLIC_URL",
    ];

    #[derive(Debug, Clone, Default)]
    pub struct Env {
        vars: HashMap<String, String>,
    }

    impl Env {
        pub fn new(vars: HashMap<String, String>) -> Self {
            Env { vars }
        }
        /// A variable, `None` if unset or empty.
        pub fn var(&self, key: &str) -> Option<&str> {
            self.vars
                .get(key)
                .map(String::as_str)
                .filter(|v| !v.is_empty())
        }
        #[cfg(not(target_arch = "wasm32"))]
        pub fn from_process() -> Self {
            Env::new(std::env::vars().collect())
        }
    }

    // ---------- Request and response ----------

    #[derive(Debug, Clone, Default)]
    pub struct Req {
        /// Upper case, e.g. `GET`.
        pub method: String,
        pub path: String,
        /// Raw query string without `?`.
        pub query: String,
        /// Names in lower case.
        pub headers: Vec<(String, String)>,
        pub body: Vec<u8>,
        /// Scheme and host the request reached, e.g. `http://127.0.0.1:8080`.
        pub origin: String,
    }

    impl Req {
        pub fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str())
        }
        pub fn param(&self, key: &str) -> Option<String> {
            self.query
                .split('&')
                .filter_map(|p| p.split_once('=').or(Some((p, ""))))
                .find(|(k, _)| pct_decode(k) == key)
                .map(|(_, v)| pct_decode(&v.replace('+', " ")))
        }
        /// Decoded path segments without empty ones.
        pub fn segments(&self) -> Vec<String> {
            self.path
                .split('/')
                .filter(|s| !s.is_empty())
                .map(pct_decode)
                .collect()
        }
        /// Body as JSON, `{}` if empty or invalid.
        pub fn json(&self) -> Value {
            serde_json::from_slice(&self.body).unwrap_or_else(|_| json!({}))
        }
    }

    pub enum Body {
        Empty,
        Bytes(Vec<u8>),
        #[cfg(not(target_arch = "wasm32"))]
        Stream(axum::body::Body),
    }

    pub struct Resp {
        pub status: u16,
        pub headers: Vec<(String, String)>,
        pub body: Body,
    }

    const CORS: &[(&str, &str)] = &[
        ("Access-Control-Allow-Origin", "*"),
        (
            "Access-Control-Allow-Headers",
            "Authorization, Content-Type, Range",
        ),
        ("Access-Control-Allow-Methods", "GET, HEAD, POST, OPTIONS"),
        (
            "Access-Control-Expose-Headers",
            "Content-Length, Content-Range, Accept-Ranges",
        ),
        ("Access-Control-Max-Age", "86400"),
    ];

    impl Resp {
        /// Empty response with CORS headers.
        pub fn new(status: u16) -> Self {
            Resp {
                status,
                headers: CORS
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                body: Body::Empty,
            }
        }
        pub fn json(value: &Value) -> Self {
            Resp::json_status(200, value)
        }
        pub fn json_status(status: u16, value: &Value) -> Self {
            Resp::new(status)
                .header("Content-Type", "application/json; charset=utf-8")
                .header("Cache-Control", "no-store")
                .bytes(serde_json::to_vec(value).unwrap_or_default())
        }
        pub fn html(html: String) -> Self {
            Resp::new(200)
                .header("Content-Type", "text/html; charset=utf-8")
                .bytes(html.into_bytes())
        }
        pub fn error(e: &Error) -> Self {
            Resp::json_status(e.status, &json!({ "error": e.message }))
        }
        /// Sets a header, replacing one with the same name.
        pub fn header(mut self, name: &str, value: &str) -> Self {
            self.headers.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
            self.headers.push((name.to_string(), value.to_string()));
            self
        }
        pub fn bytes(mut self, body: Vec<u8>) -> Self {
            self.body = Body::Bytes(body);
            self
        }
        /// Lets clients cache the response for `secs` seconds.
        pub fn max_age(self, secs: u64) -> Self {
            self.header("Cache-Control", &format!("public, max-age={secs}"))
        }
    }

    /// Everything a catalog function may need about the current request.
    pub struct Ctx<'a> {
        pub env: &'a Env,
        pub req: &'a Req,
    }

    impl Ctx<'_> {
        pub fn var(&self, key: &str) -> Option<&str> {
            self.env.var(key)
        }
        pub fn password(&self) -> Option<&str> {
            self.var("SOURCE_PASSWORD")
        }
        /// Public base URL of this source (behind a proxy or tunnel: its HTTPS address).
        pub fn base_url(&self) -> String {
            if let Some(url) = self.var("PUBLIC_URL") {
                return url.trim_end_matches('/').to_string();
            }
            let first = |name: &str| {
                self.req
                    .header(name)
                    .and_then(|v| v.split(',').next())
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty())
            };
            match first("x-forwarded-host") {
                Some(host) => format!(
                    "{}://{host}",
                    first("x-forwarded-proto").unwrap_or_else(|| "https".into())
                ),
                None => self.req.origin.trim_end_matches('/').to_string(),
            }
        }
    }

    // ---------- Time ----------

    /// Seconds since the Unix epoch.
    pub fn now() -> u64 {
        #[cfg(target_arch = "wasm32")]
        {
            worker::Date::now().as_millis() / 1000
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0)
        }
    }

    // ---------- Password and signed links ----------

    /// Comparison in constant time.
    pub fn safe_eq(a: &str, b: &str) -> bool {
        a.len() == b.len()
            && a.bytes()
                .zip(b.bytes())
                .fold(0u8, |acc, (x, y)| acc | (x ^ y))
                == 0
    }

    pub fn authorized(cx: &Ctx) -> bool {
        match cx.password() {
            None => true,
            Some(pw) => safe_eq(
                cx.req
                    .header("authorization")
                    .unwrap_or("")
                    .strip_prefix("Bearer ")
                    .unwrap_or(""),
                pw,
            ),
        }
    }

    fn secret(cx: &Ctx) -> Vec<u8> {
        if let Some(s) = cx.var("SIGNING_SECRET") {
            return s.as_bytes().to_vec();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            static RANDOM: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
            RANDOM
                .get_or_init(|| {
                    let mut b = [0u8; 32];
                    getrandom::fill(&mut b).expect("random secret");
                    b
                })
                .to_vec()
        }
        #[cfg(target_arch = "wasm32")]
        {
            format!("muzic-link:{}", cx.password().unwrap_or("")).into_bytes()
        }
    }

    pub fn sign(cx: &Ctx, subject: &str, exp: u64) -> String {
        use base64::Engine;
        use hmac::{Hmac, Mac};
        let mut mac =
            Hmac::<sha2::Sha256>::new_from_slice(&secret(cx)).expect("HMAC accepts any key length");
        mac.update(format!("{subject}.{exp}").as_bytes());
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
    }

    /// Query string (`?exp=…&sig=…`) for a link to `subject` valid for `ttl` seconds.
    /// Empty without a password: then links need no signature.
    pub fn signed_query(cx: &Ctx, subject: &str, ttl: u64) -> String {
        if cx.password().is_none() {
            return String::new();
        }
        let exp = now() + ttl;
        format!("?exp={exp}&sig={}", sign(cx, subject, exp))
    }

    /// Checks `exp` and `sig` of the current request for `subject`. Always true without a password.
    pub fn check_signature(cx: &Ctx, subject: &str) -> bool {
        if cx.password().is_none() {
            return true;
        }
        let exp = cx
            .req
            .param("exp")
            .and_then(|e| e.parse::<u64>().ok())
            .unwrap_or(0);
        exp >= now()
            && safe_eq(
                &sign(cx, subject, exp),
                &cx.req.param("sig").unwrap_or_default(),
            )
    }

    // ---------- Cache ----------

    static CACHE: Mutex<Vec<(String, u64, Value)>> = Mutex::new(Vec::new());
    const CACHE_SIZE: usize = 1000;

    /// Result of `produce` for `key`, kept in memory for `ttl` seconds.
    pub async fn memo<F, Fut>(key: &str, ttl: u64, produce: F) -> Result<Value>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<Value>>,
    {
        let t = now();
        if let Some((_, _, v)) = CACHE
            .lock()
            .unwrap()
            .iter()
            .find(|(k, exp, _)| k == key && *exp > t)
        {
            return Ok(v.clone());
        }
        let value = produce().await?;
        let mut cache = CACHE.lock().unwrap();
        cache.retain(|(k, exp, _)| k != key && *exp > t);
        if cache.len() >= CACHE_SIZE {
            cache.remove(0);
        }
        cache.push((key.to_string(), t + ttl, value.clone()));
        Ok(value)
    }

    // ---------- Upstream requests ----------

    pub const USER_AGENT: &str = "Muzic-Source/1.0 (+https://github.com/eierman324/Muzic)";

    fn host_of(url: &str) -> &str {
        url.split("://")
            .nth(1)
            .and_then(|r| r.split('/').next())
            .unwrap_or(url)
    }

    /// GET JSON from an upstream API, cached for an hour.
    pub async fn get_json(url: &str) -> Result<Value> {
        memo(url, 3600, || fetch_json("GET", url, &[], None)).await
    }

    /// POST JSON to an upstream API (not cached).
    pub async fn post_json(url: &str, headers: &[(&str, &str)], body: &Value) -> Result<Value> {
        fetch_json("POST", url, headers, Some(body)).await
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn client() -> &'static reqwest::Client {
        static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
        CLIENT.get_or_init(|| {
            reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .build()
                .expect("HTTP client")
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn fetch_json(
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Value> {
        let fail = |e: reqwest::Error| Error::upstream(format!("upstream {}: {e}", host_of(url)));
        let mut rb = if method == "POST" {
            client().post(url)
        } else {
            client().get(url)
        };
        rb = rb.header("Accept", "application/json");
        for (k, v) in headers {
            rb = rb.header(*k, *v);
        }
        if let Some(b) = body {
            rb = rb
                .header("Content-Type", "application/json")
                .body(serde_json::to_vec(b).unwrap_or_default());
        }
        let res = rb.send().await.map_err(fail)?;
        if !res.status().is_success() {
            return Err(Error::upstream(format!(
                "upstream {}: {}",
                res.status().as_u16(),
                host_of(url)
            )));
        }
        let bytes = res.bytes().await.map_err(fail)?;
        serde_json::from_slice(&bytes)
            .map_err(|e| Error::upstream(format!("upstream {}: {e}", host_of(url))))
    }

    #[cfg(target_arch = "wasm32")]
    async fn fetch_json(
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Value> {
        let fail = |e: worker::Error| Error::upstream(format!("upstream {}: {e}", host_of(url)));
        let h = worker::Headers::new();
        h.set("User-Agent", USER_AGENT).map_err(fail)?;
        h.set("Accept", "application/json").map_err(fail)?;
        for (k, v) in headers {
            h.set(k, v).map_err(fail)?;
        }
        let mut init = worker::RequestInit::new();
        if let Some(b) = body {
            h.set("Content-Type", "application/json").map_err(fail)?;
            init.with_method(worker::Method::Post)
                .with_body(Some(serde_json::to_string(b).unwrap_or_default().into()));
        } else {
            init.with_method(worker::Method::Get)
                .with_cf_properties(worker::CfProperties {
                    cache_ttl: Some(3600),
                    cache_everything: Some(true),
                    ..Default::default()
                });
        }
        init.with_headers(h);
        let req = worker::Request::new_with_init(url, &init).map_err(fail)?;
        let mut res = worker::Fetch::Request(req).send().await.map_err(fail)?;
        if !(200..300).contains(&res.status_code()) {
            return Err(Error::upstream(format!(
                "upstream {}: {}",
                res.status_code(),
                host_of(url)
            )));
        }
        let _ = method;
        res.json::<Value>().await.map_err(fail)
    }

    // ---------- Text ----------

    /// Like JavaScript's `encodeURIComponent`.
    pub fn enc(s: &str) -> String {
        s.bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect()
    }

    /// Percent-decoding; invalid sequences stay as they are.
    pub fn pct_decode(s: &str) -> String {
        let b = s.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            let hex = |c: u8| (c as char).to_digit(16);
            if b[i] == b'%' && i + 2 < b.len() {
                if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                    out.push((h * 16 + l) as u8);
                    i += 3;
                    continue;
                }
            }
            out.push(b[i]);
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    /// HTML snippet (e.g. Commons metadata) to plain text.
    pub fn plain(html: &str) -> String {
        let mut s = String::with_capacity(html.len());
        let mut in_tag = false;
        for c in html.chars() {
            match c {
                '<' => in_tag = true,
                '>' if in_tag => {
                    in_tag = false;
                    s.push(' ');
                }
                _ if !in_tag => s.push(c),
                _ => {}
            }
        }
        if in_tag {
            // A lone "<" is text, not a tag.
            return collapse(&html.replace("&amp;", "&"));
        }
        let s = s
            .replace("&amp;", "&")
            .replace("&quot;", "\"")
            .replace("&#039;", "'")
            .replace("&#39;", "'")
            .replace("&nbsp;", " ");
        collapse(&s)
    }

    /// Collapses whitespace to single spaces and trims.
    pub fn collapse(s: &str) -> String {
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// "123.4", "2:03" or "1:02:03" in seconds.
    pub fn seconds(v: &str) -> Option<u64> {
        let v = v.trim();
        if v.is_empty() {
            return None;
        }
        let mut acc = 0.0f64;
        for part in v.split(':') {
            acc = acc * 60.0 + part.trim().parse::<f64>().ok()?;
        }
        acc.is_finite().then(|| acc.round() as u64)
    }

    /// Public domain (incl. PD mark) or CC0 only. Anything else, including a missing license, is not free.
    pub fn is_free(license: &str) -> bool {
        let s = license.trim().to_lowercase();
        s.contains("creativecommons.org/publicdomain/zero/")
            || s.contains("creativecommons.org/publicdomain/mark/")
            || ["cc0", "cc-zero", "public domain", "pd-"]
                .iter()
                .any(|p| s.starts_with(p))
            || s == "pd"
    }

    /// Codec name of the standard for a MIME type, `None` if the standard does not know it.
    pub fn codec_of(mime: &str) -> Option<&'static str> {
        Some(match mime.to_lowercase().as_str() {
            "audio/mpeg" | "audio/mp3" => "mp3",
            "audio/ogg" | "application/ogg" => "vorbis",
            "audio/opus" => "opus",
            "audio/flac" | "audio/x-flac" => "flac",
            "audio/mp4" | "audio/aac" => "aac",
            _ => return None,
        })
    }

    // ---------- Matching (docs/SOURCE-API.md, section 7; same rules as web/match.js) ----------

    const DROP: &[&str] = &[
        "feat",
        "ft",
        "with",
        "official",
        "video",
        "audio",
        "lyric",
        "lyrics",
        "visualiser",
        "visualizer",
        "hd",
        "4k",
        "remaster",
        "remastered",
    ];
    const KEEP: &[&str] = &[
        "live",
        "remix",
        "mix",
        "edit",
        "acoustic",
        "instrumental",
        "version",
        "sped up",
        "slowed",
        "cover",
        "karaoke",
    ];

    /// Whether `s` contains one of `words` as a whole word (ASCII word boundaries like JavaScript's `\b`).
    fn has_word(s: &str, words: &[&str]) -> bool {
        let is_word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        words.iter().any(|w| {
            s.match_indices(w).any(|(i, _)| {
                !is_word(s[..i].chars().next_back()) && !is_word(s[i + w.len()..].chars().next())
            })
        })
    }

    /// Normalizes titles and artist names for comparison.
    pub fn norm(text: &str) -> String {
        use unicode_normalization::UnicodeNormalization;
        let s: String = text
            .to_lowercase()
            .nfkd()
            .filter(|c| !('\u{0300}'..='\u{036f}').contains(c))
            .collect();
        // Bracketed additions: keep versions, drop fluff, otherwise keep the content.
        let mut out = String::with_capacity(s.len());
        let mut rest = s.as_str();
        while let Some(open) = rest.find(['(', '[']) {
            out.push_str(&rest[..open]);
            let after = &rest[open + 1..];
            match after.find([')', ']']) {
                Some(close) => {
                    let inner = &after[..close];
                    if has_word(inner, KEEP) || !has_word(inner, DROP) {
                        out.push_str(&format!(" {inner} "));
                    } else {
                        out.push(' ');
                    }
                    rest = &after[close + 1..];
                }
                None => {
                    out.push_str(&rest[open..open + 1]);
                    rest = after;
                }
            }
        }
        out.push_str(rest);
        // " feat. …" up to the end goes.
        let cut = out
            .char_indices()
            .filter(|(_, c)| c.is_whitespace())
            .map(|(i, c)| (i, i + c.len_utf8()))
            .find(|&(_, after)| {
                let tail = &out[after..];
                ["featuring", "feat.", "feat", "ft.", "ft"].iter().any(|w| {
                    tail.starts_with(w)
                        && tail[w.len()..]
                            .chars()
                            .next()
                            .is_some_and(char::is_whitespace)
                })
            });
        if let Some((i, _)) = cut {
            out.truncate(i);
        }
        let out = out.replace('&', " and ");
        let out: String = out
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == ' ' {
                    c
                } else {
                    ' '
                }
            })
            .collect();
        collapse(&out)
    }

    /// Name of the first artist of a track object (`artists` as objects or strings, or `artist`).
    pub fn primary_artist(t: &Value) -> String {
        let a = &t["artists"][0];
        a["name"]
            .as_str()
            .or(a.as_str())
            .or(t["artist"].as_str())
            .unwrap_or("")
            .to_string()
    }

    /// Are `a` and `b` the same song?
    pub fn same_track(a: &Value, b: &Value) -> bool {
        let s = |v: &Value, k: &str| v[k].as_str().filter(|s| !s.is_empty()).map(str::to_string);
        if let (Some(x), Some(y)) = (s(a, "isrc"), s(b, "isrc")) {
            return x.eq_ignore_ascii_case(&y);
        }
        if let (Some(x), Some(y)) = (s(a, "ytId"), s(b, "ytId")) {
            return x == y;
        }
        if norm(a["title"].as_str().unwrap_or("")) != norm(b["title"].as_str().unwrap_or("")) {
            return false;
        }
        if norm(&primary_artist(a)) != norm(&primary_artist(b)) {
            return false;
        }
        match (
            a["duration"].as_f64().filter(|d| *d > 0.0),
            b["duration"].as_f64().filter(|d| *d > 0.0),
        ) {
            (Some(x), Some(y)) => (x - y).abs() <= 3.0,
            _ => true,
        }
    }

    // ---------- Routing ----------

    fn has(feature: &str) -> bool {
        manifest::FEATURES.contains(&feature)
    }

    fn manifest_json(cx: &Ctx) -> Value {
        let extra = catalog::manifest_extra(cx);
        let pick = |var: &str, key: &str, default: &str| -> Value {
            cx.var(var)
                .map(Value::from)
                .or_else(|| extra[key].as_str().map(Value::from))
                .unwrap_or_else(|| {
                    if default.is_empty() {
                        Value::Null
                    } else {
                        default.into()
                    }
                })
        };
        let formats: Vec<Value> = manifest::FORMATS
            .iter()
            .map(|(codec, bitrate)| match bitrate {
                Some(b) => json!({ "codec": codec, "bitrate": b }),
                None => json!({ "codec": codec }),
            })
            .collect();
        let mut m = json!({
            "muzic": 1,
            "name": pick("SOURCE_NAME", "name", manifest::NAME),
            "short": pick("SOURCE_SHORT", "short", manifest::SHORT),
            "description": pick("", "description", manifest::DESCRIPTION),
            "auth": if cx.password().is_some() { "password" } else { "none" },
            "features": manifest::FEATURES,
            "formats": formats,
            "contact": pick("SOURCE_CONTACT", "contact", ""),
        });
        if let Some(o) = m.as_object_mut() {
            o.retain(|_, v| !v.is_null() && v.as_array().is_none_or(|a| !a.is_empty()));
        }
        m
    }

    fn info_page(cx: &Ctx) -> String {
        let m = manifest_json(cx);
        let esc = |s: &str| {
            s.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        };
        let name = esc(m["name"].as_str().unwrap_or(""));
        format!(
            "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<title>{name} – Muzic source</title><style>body{{margin:0;min-height:100vh;display:grid;place-items:center;background:#192332;color:#e7eef6;font:18px/1.5 system-ui,sans-serif}}\
main{{max-width:560px;padding:32px;background:#243650;border-radius:13.5px;margin:16px}}h1{{color:#f0484e;font-size:24px;margin:0 0 8px}}\
code{{background:#121a26;padding:3px 8px;border-radius:6px;word-break:break-all}}p{{color:#c8d2df}}</style></head>\
<body><main><h1>{name}</h1><p>This is a <b>Muzic source</b>, not a website to browse.</p>\
<p>Add this address in Muzic under “Sources”:</p><p><code>{}</code></p>{}</main></body></html>",
            esc(&cx.base_url()),
            if cx.password().is_some() {
                "<p>This source is password protected.</p>"
            } else {
                ""
            }
        )
    }

    /// Answers one request according to docs/SOURCE-API.md.
    pub async fn handle(req: Req, env: &Env) -> Resp {
        if req.method == "OPTIONS" {
            return Resp::new(204);
        }
        if !matches!(req.method.as_str(), "GET" | "HEAD" | "POST") {
            return Resp::error(&Error::new(405, "method not allowed"));
        }
        let cx = Ctx { env, req: &req };
        match route(&cx).await {
            Ok(r) => r,
            Err(e) => {
                if e.status >= 500 {
                    eprintln!("{} {}: {}", req.method, req.path, e.message);
                }
                Resp::error(&e)
            }
        }
    }

    async fn route(cx: &Ctx<'_>) -> Result<Resp> {
        let path = cx.req.path.trim_end_matches('/');
        if path.is_empty() {
            return Ok(Resp::html(info_page(cx)));
        }
        if path == "/muzic.json" {
            return Ok(Resp::json(&manifest_json(cx)).max_age(300));
        }
        if let Some(r) = catalog::extra(cx).await {
            return r;
        }
        if !authorized(cx) {
            return Err(Error::new(401, "password missing or wrong"));
        }
        let seg = cx.req.segments();
        let id = seg.get(1).map(String::as_str).unwrap_or("");
        let post = cx.req.method == "POST";
        let need_post = || {
            if post {
                Ok(())
            } else {
                Err(Error::new(405, "use POST"))
            }
        };
        let first = seg.first().map(String::as_str).unwrap_or("");
        if !has(first) && !matches!(first, "track" | "stream") {
            return Err(Error::unsupported());
        }
        let value = match first {
            "search" => {
                let q: String = cx
                    .req
                    .param("q")
                    .unwrap_or_default()
                    .trim()
                    .chars()
                    .take(200)
                    .collect();
                if q.is_empty() {
                    json!({ "tracks": [], "albums": [], "artists": [], "playlists": [] })
                } else {
                    catalog::search(cx, &q).await?
                }
            }
            "suggest" => {
                let q: String = cx
                    .req
                    .param("q")
                    .unwrap_or_default()
                    .trim()
                    .chars()
                    .take(100)
                    .collect();
                return Ok(
                    Resp::json(&json!({ "suggestions": catalog::suggest(cx, &q).await? }))
                        .max_age(3600),
                );
            }
            "home" => {
                return Ok(Resp::json(&json!({ "sections": catalog::home(cx).await? })).max_age(300));
            }
            "track" => catalog::track(cx, id).await?,
            "stream" => {
                need_post()?;
                let format = cx.req.json()["format"].as_u64().unwrap_or(0) as usize;
                catalog::stream(cx, id, format).await?
            }
            "album" => catalog::album(cx, id).await?,
            "artist" => catalog::artist(cx, id).await?,
            "playlist" => catalog::playlist(cx, id).await?,
            "radio" => json!({ "tracks": catalog::radio(cx, id).await? }),
            "lookup" => {
                need_post()?;
                json!({ "results": lookup(cx).await })
            }
            _ => return Err(Error::unsupported()),
        };
        Ok(Resp::json(&value))
    }

    async fn lookup(cx: &Ctx<'_>) -> Vec<Value> {
        use futures_util::StreamExt;
        let body = cx.req.json();
        let wanted: Vec<Value> = body["tracks"]
            .as_array()
            .map(|a| a.iter().take(25).cloned().collect())
            .unwrap_or_default();
        futures_util::stream::iter(wanted)
            .map(|mut want| async move {
                if let Some(list) = want["artists"].as_array() {
                    want["artists"] = list
                        .iter()
                        .map(|a| {
                            if a.is_string() {
                                json!({ "name": a })
                            } else {
                                a.clone()
                            }
                        })
                        .collect();
                }
                catalog::lookup(cx, &want)
                    .await
                    .ok()
                    .flatten()
                    .unwrap_or(Value::Null)
            })
            .buffered(6)
            .collect()
            .await
    }

    // ---------- Start: Cloudflare Worker ----------

    #[cfg(target_arch = "wasm32")]
    const _: () = assert!(
        manifest::CLOUDFLARE,
        "this source cannot run as a Cloudflare Worker"
    );

    #[cfg(target_arch = "wasm32")]
    pub async fn worker_fetch(
        mut req: worker::Request,
        env: worker::Env,
    ) -> worker::Result<worker::Response> {
        let url = req.url()?;
        let headers: Vec<(String, String)> = req
            .headers()
            .entries()
            .map(|(k, v)| (k.to_lowercase(), v))
            .collect();
        let method = req.method().to_string().to_uppercase();
        let body = if method == "POST" {
            req.bytes().await.unwrap_or_default()
        } else {
            Vec::new()
        };
        let mut vars = HashMap::new();
        for key in SHARED_VARS.iter().chain(manifest::VARS) {
            let value = env
                .var(key)
                .map(|v| v.to_string())
                .or_else(|_| env.secret(key).map(|v| v.to_string()));
            if let Ok(v) = value {
                vars.insert(key.to_string(), v);
            }
        }
        let r = Req {
            method,
            path: url.path().to_string(),
            query: url.query().unwrap_or("").to_string(),
            headers,
            body,
            origin: url.origin().ascii_serialization(),
        };
        let resp = handle(r, &Env::new(vars)).await;
        let out = match resp.body {
            Body::Empty => worker::Response::empty()?,
            Body::Bytes(b) => worker::Response::from_bytes(b)?,
        };
        let h = worker::Headers::new();
        for (k, v) in &resp.headers {
            h.set(k, v)?;
        }
        Ok(out.with_status(resp.status).with_headers(h))
    }

    // ---------- Start: local server ----------

    /// Serves this source on `listener` until the task is dropped.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn serve(listener: tokio::net::TcpListener, env: Env) -> std::io::Result<()> {
        use axum::body::to_bytes;
        let env = std::sync::Arc::new(env);
        let app = axum::Router::new().fallback(move |req: axum::extract::Request| {
            let env = env.clone();
            async move {
                let (parts, body) = req.into_parts();
                let headers: Vec<(String, String)> = parts
                    .headers
                    .iter()
                    .filter_map(|(k, v)| {
                        Some((k.as_str().to_lowercase(), v.to_str().ok()?.to_string()))
                    })
                    .collect();
                let host = parts
                    .headers
                    .get("host")
                    .and_then(|h| h.to_str().ok())
                    .unwrap_or("localhost")
                    .to_string();
                let r = Req {
                    method: parts.method.as_str().to_uppercase(),
                    path: parts.uri.path().to_string(),
                    query: parts.uri.query().unwrap_or("").to_string(),
                    headers,
                    body: to_bytes(body, 1 << 20)
                        .await
                        .map(|b| b.to_vec())
                        .unwrap_or_default(),
                    origin: format!("http://{host}"),
                };
                let resp = handle(r, &env).await;
                let mut b = axum::http::Response::builder().status(resp.status);
                for (k, v) in &resp.headers {
                    b = b.header(k, v);
                }
                let body = match resp.body {
                    Body::Empty => axum::body::Body::empty(),
                    Body::Bytes(v) => axum::body::Body::from(v),
                    Body::Stream(s) => s,
                };
                b.body(body).unwrap_or_default()
            }
        });
        axum::serve(listener, app).await
    }

    /// Standalone start: `PORT` (default `manifest::PORT`) and all variables from the environment.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn run() {
        let port: u16 = std::env::var("PORT")
            .ok()
            .and_then(|p| p.parse().ok())
            .unwrap_or(manifest::PORT);
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        rt.block_on(async move {
            let listener = tokio::net::TcpListener::bind(("0.0.0.0", port))
                .await
                .expect("bind port");
            eprintln!(
                "Muzic source \"{}\" listening on port {port}",
                manifest::NAME
            );
            serve(listener, Env::from_process()).await.expect("server");
        });
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn is_free_accepts_pd_and_cc0_only() {
            for ok in [
                "Public domain",
                "CC0",
                "CC0 1.0",
                "PD-old",
                "pd",
                "http://creativecommons.org/publicdomain/zero/1.0/",
                "https://creativecommons.org/publicdomain/mark/1.0/",
            ] {
                assert!(is_free(ok), "{ok}");
            }
            for no in [
                "CC BY 3.0",
                "CC BY-SA 4.0",
                "http://creativecommons.org/licenses/by/3.0/",
                "",
                "GFDL",
                "Copyrighted",
            ] {
                assert!(!is_free(no), "{no}");
            }
        }

        #[test]
        fn seconds_parses_numbers_and_clock_times() {
            assert_eq!(seconds("123.6"), Some(124));
            assert_eq!(seconds("2:03"), Some(123));
            assert_eq!(seconds("1:02:03"), Some(3723));
            assert_eq!(seconds(""), None);
            assert_eq!(seconds("abc"), None);
        }

        #[test]
        fn plain_strips_html() {
            assert_eq!(
                plain("<bdi><a href=\"x\">Fr&eacute; Chopin</a></bdi> &amp; Co"),
                "Fr&eacute; Chopin & Co"
            );
        }

        #[test]
        fn norm_and_same_track() {
            assert_eq!(norm("Café (Remastered 2011)"), "cafe");
            assert_eq!(norm("Song (Live) [Official Video]"), "song live");
            assert_eq!(norm("Song feat. Someone"), "song");
            assert_eq!(norm("Rock & Roll!"), "rock and roll");
            let a = json!({ "title": "Hello (Remastered)", "artists": [{ "name": "Adele" }], "duration": 295 });
            let b = json!({ "title": "Hello", "artists": ["ADELE"], "duration": 297 });
            let c = json!({ "title": "Hello", "artists": ["Adele"], "duration": 320 });
            assert!(same_track(&a, &b));
            assert!(!same_track(&a, &c));
            assert!(same_track(
                &json!({ "isrc": "gbbkS1500214" }),
                &json!({ "isrc": "GBBKS1500214", "title": "x" })
            ));
        }

        #[test]
        fn encoding_round_trip() {
            assert_eq!(enc("a b/ü"), "a%20b%2F%C3%BC");
            assert_eq!(pct_decode("a%20b%2F%C3%BC"), "a b/ü");
            assert_eq!(pct_decode("100%"), "100%");
            let r = Req {
                query: "q=a+b%26c&x".into(),
                ..Default::default()
            };
            assert_eq!(r.param("q").as_deref(), Some("a b&c"));
            assert_eq!(r.param("x").as_deref(), Some(""));
        }

        #[test]
        fn signed_links() {
            let env = Env::new(HashMap::from([
                ("SOURCE_PASSWORD".into(), "pw".into()),
                ("SIGNING_SECRET".into(), "s".into()),
            ]));
            let req = Req::default();
            let cx = Ctx {
                env: &env,
                req: &req,
            };
            let q = signed_query(&cx, "song", 60);
            let req2 = Req {
                query: q.trim_start_matches('?').into(),
                ..Default::default()
            };
            let cx2 = Ctx {
                env: &env,
                req: &req2,
            };
            assert!(check_signature(&cx2, "song"));
            assert!(!check_signature(&cx2, "other"));
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[worker::event(fetch)]
pub async fn fetch(
    req: worker::Request,
    env: worker::Env,
    _ctx: worker::Context,
) -> worker::Result<worker::Response> {
    shared::worker_fetch(req, env).await
}

#[cfg(not(target_arch = "wasm32"))]
pub use shared::{Env, serve};

/// Entry point of the binary; unused in the library.
#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code)]
pub fn main() {
    shared::run();
}
