//! Song IDs: base64url of the normalized link (docs/SONG-FORMAT.md, section 1).
//! Same rules as `web/songid.js`; keep both in step.

use url::Url;

/// The link a song gets: `origin` from the source, else YouTube Music for a `ytId`,
/// else the source's own address for the track.
pub fn song_link(src_url: &str, track_id: &str, origin: Option<&str>, yt_id: Option<&str>) -> String {
    if let Some(o) = origin.and_then(normalize_link) {
        return o;
    }
    if let Some(v) = yt_id.filter(|v| !v.is_empty()) {
        return format!("https://music.youtube.com/watch?v={v}");
    }
    let base = if src_url.ends_with('/') { src_url.to_string() } else { format!("{src_url}/") };
    let link = format!("{base}track/{}", url::form_urlencoded::byte_serialize(track_id.as_bytes()).collect::<String>().replace('+', "%20"));
    normalize_link(&link).unwrap_or(link)
}

/// Normalized form of a link, `None` if it is not an http(s) URL.
pub fn normalize_link(link: &str) -> Option<String> {
    let u = Url::parse(link.trim()).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    let mut host = u.host_str()?.to_ascii_lowercase();
    for p in ["www.", "m."] {
        if let Some(h) = host.strip_prefix(p) {
            host = h.to_string();
        }
    }
    let mut path = u.path().trim_end_matches('/').to_string();
    let mut query = String::new();
    match host.as_str() {
        "open.spotify.com" => {
            let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
            let segs: Vec<&str> = match segs.first() {
                Some(s) if s.starts_with("intl-") => segs[1..].to_vec(),
                _ => segs,
            };
            path = format!("/{}", segs.join("/"));
        }
        // Deezer links are only recognized with www
        "deezer.com" => host = "www.deezer.com".into(),
        // `i` is the song inside an album link
        "music.apple.com" => {
            if let Some((_, i)) = u.query_pairs().find(|(k, _)| k == "i") {
                query = format!("?i={i}");
            }
        }
        "youtu.be" => {
            let v = path.trim_start_matches('/');
            if v.is_empty() {
                return None;
            }
            return Some(format!("https://music.youtube.com/watch?v={v}"));
        }
        "youtube.com" | "music.youtube.com" => {
            if let Some((_, v)) = u.query_pairs().find(|(k, _)| k == "v") {
                host = "music.youtube.com".into();
                query = format!("?v={v}");
            }
        }
        _ => {}
    }
    let port = u.port().map(|p| format!(":{p}")).unwrap_or_default();
    Some(format!("https://{host}{port}{path}{query}"))
}

/// The ID of an already normalized link.
pub fn id_of(link: &str) -> String {
    b64url(link.strip_prefix("https://").unwrap_or(link).as_bytes())
}

/// The link an ID stands for.
pub fn link_of(id: &str) -> Option<String> {
    let bytes = b64url_decode(id)?;
    Some(format!("https://{}", String::from_utf8(bytes).ok()?))
}

/// True for IDs from before the song format (`sourceId~trackId`); base64url never contains `~`.
pub fn is_old_key(key: &str) -> bool {
    key.contains('~')
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn b64url(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len() * 4 / 3 + 2);
    for chunk in data.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |acc, (i, b)| acc | (*b as u32) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn b64url_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes() {
        let v = ALPHABET.iter().position(|a| *a == c)? as u32;
        acc = acc << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // The same cases are in web/songid.test.mjs.
    #[test]
    fn normalizes_links() {
        let cases = [
            ("https://open.spotify.com/intl-de/track/4uLU6hMCjMI75M1A2tKUQC?si=abc", "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC"),
            ("http://WWW.YouTube.com/watch?v=dQw4w9WgXcQ&list=x#t=3", "https://music.youtube.com/watch?v=dQw4w9WgXcQ"),
            ("https://youtu.be/dQw4w9WgXcQ?t=1", "https://music.youtube.com/watch?v=dQw4w9WgXcQ"),
            ("https://m.audius.co/artist/song/", "https://audius.co/artist/song"),
            ("https://commons.wikimedia.org/wiki/File:A_B.ogg", "https://commons.wikimedia.org/wiki/File:A_B.ogg"),
            ("https://deezer.com/track/3135553?utm_source=x", "https://www.deezer.com/track/3135553"),
            ("https://music.apple.com/de/album/one-more-time/697194953?i=697195462&uo=4", "https://music.apple.com/de/album/one-more-time/697194953?i=697195462"),
        ];
        for (input, want) in cases {
            assert_eq!(normalize_link(input).as_deref(), Some(want), "{input}");
        }
        assert_eq!(normalize_link("ftp://x/y"), None);
    }

    #[test]
    fn id_round_trip() {
        let link = "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC";
        assert_eq!(id_of(link), "b3Blbi5zcG90aWZ5LmNvbS90cmFjay80dUxVNmhNQ2pNSTc1TTFBMnRLVVFD");
        for l in [link, "https://a.b/c", "https://a.b/cd", "https://a.b/cde", "https://x.org/track/%C3%A4%20b"] {
            assert_eq!(link_of(&id_of(l)).as_deref(), Some(l));
        }
        assert!(!id_of(link).contains('~') && is_old_key("s1abc~42"));
    }

    #[test]
    fn picks_the_link() {
        assert_eq!(song_link("https://s.org/audius/", "1", Some("https://audius.co/a/b?x=1"), None), "https://audius.co/a/b");
        assert_eq!(song_link("https://s.org/", "1", None, Some("dQw4w9WgXcQ")), "https://music.youtube.com/watch?v=dQw4w9WgXcQ");
        assert_eq!(song_link("http://localhost:8787", "a b/c", None, None), "https://localhost:8787/track/a%20b%2Fc");
        assert_eq!(song_link("https://s.org/", "a~b(c)", None, None), "https://s.org/track/a%7Eb%28c%29");
    }
}
