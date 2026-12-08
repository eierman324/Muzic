**English** | [Deutsch](SONG-FORMAT.de.md)

# MuzicStream song format and library file – Version 1

How the players identify a song, and the file format for exporting and importing a library (favorites, saved pages, playlists, history). The MuzicStream backend will use the same format for sync.

---

## 1. Song ID

Every song has exactly one **link** and one **ID** derived from it.

**Which link** (the first that applies):

1. The song's Spotify track link, if known: `https://open.spotify.com/track/<id>`
2. `origin` of the track, if its source sends one (e.g. Audius, Wikimedia Commons, Musopen; see [SOURCE-API.md](SOURCE-API.md), section 3)
3. `https://music.youtube.com/watch?v=<ytId>`, if the track has a `ytId`
4. Otherwise the source's own address for the track: `<source base URL>track/<id, URL-encoded>`

**Normalizing the link** (before the ID is made):

- `http:` becomes `https:`; host in lower case, without `www.` and `m.`
- No fragment (`#…`) and no trailing `/` on the path
- Query parameters are dropped, except `v` on `youtube.com` / `music.youtube.com`
- Spotify: `/intl-xx/` is removed from the path (`open.spotify.com/intl-de/track/X?si=…` → `open.spotify.com/track/X`)
- `youtu.be/<v>` and `www.youtube.com/watch?v=<v>` become `music.youtube.com/watch?v=<v>`

**The ID** is the normalized link **without** `https://`, as base64url (RFC 4648 §5) without `=` padding:

```
https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC
→ b3Blbi5zcG90aWZ5LmNvbS90cmFjay80dUxVNmhNQ2pNSTc1TTFBMnRLVVFD
```

The ID can be turned back into the link: decode it and put `https://` in front.

The same recording can still have more than one ID (e.g. single and album version on Spotify, or one ID per source before the backend links them). Players merge such duplicates with the matching rules of [SOURCE-API.md](SOURCE-API.md), section 7 (ISRC, title, artists, duration).

---

## 2. Song

```jsonc
{
  "id": "b3Blbi5zcG90aWZ5LmNvbS90cmFjay80dUxVNmhNQ2pNSTc1TTFBMnRLVVFD",
  "link": "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC",
  "title": "Never Gonna Give You Up",
  "artists": [{ "name": "Rick Astley", "ref": "artist~https://source.example.org/~a1" }],
  "album": { "name": "Whenever You Need Somebody", "ref": "album~https://source.example.org/~al1" },
  "dur": 213,
  "thumb": "https://…/cover.jpg",
  "explicit": false,
  "isrc": "GBARL9300135",
  "ytId": "dQw4w9WgXcQ",
  "alts": [{ "src": "https://source.example.org/", "id": "abc123" }]
}
```

Required: `id`, `link`, `title`, `artists` (may be empty), `alts` (may be empty). Everything else is optional.

- `dur`: duration in seconds
- `alts`: where the song was found, one entry per source. `src` is the **source base URL** (with a trailing `/`), not the player's internal source number, because that number is different on every device. A player that has no source with this URL ignores the entry and finds the song again with `lookup`.
- `ref` (artist, album, saved page): `<kind>~<source base URL>~<id>`, `kind` is `artist`, `album` or `playlist`. To split: `kind` ends at the first `~`, the URL ends at the first `/~` after it (base URLs always end with `/`), the rest is the ID, which may itself contain `~`.
- Spotify pages (from a backend) use Spotify's address as the base URL: `album~https://open.spotify.com/~6eUW0wxWtzkFdaEFsTJto6`.

---

## 3. Library file

Export and import in the players (file extension `.json`):

```jsonc
{
  "muzicLibrary": 1,
  "exportedAt": 1765190000,
  "favorites": [{ "song": { /* Song */ }, "at": 1765190000 }],
  "saved": [{ "ref": "album~https://source.example.org/~al1", "title": "…", "subtitle": "…", "thumb": "…", "at": 1765190000 }],
  "playlists": [{
    "uid": "2b0c8a8e-6a7b-4a8e-9a43-1f8d3b0e9f11",
    "name": "Mix",
    "origin": "https://open.spotify.com/playlist/…",
    "thumb": "…",
    "createdAt": 1765190000,
    "songs": [ /* Song, in playlist order */ ]
  }],
  "history": [{ "song": { /* Song */ }, "at": 1765190000 }]
}
```

- Times are Unix time in **seconds**.
- Every list is optional. A player that does not know a list (e.g. `saved` in a player without saved pages) skips it.
- **Import merges** and deletes nothing: favorites and history are added (same `id` counts once), a playlist with a known `uid` gets the missing songs, an unknown `uid` becomes a new playlist.
