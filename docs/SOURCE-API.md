**English** | [Deutsch](SOURCE-API.de.md)

# MuzicStream Source API – Version 1

This document describes what a **source** for MuzicStream must look like. The website (the player) ships no music of its own. Users add sources by URL, MuzicStream queries them, merges the results and plays the audio files directly from the source.

**Every source is hosted by its operator. The operator alone is responsible for the content their source delivers.**

The keywords MUST, SHOULD and MAY are meant as in RFC 2119.

---

## 1. Basic rules

| Rule | |
|---|---|
| Transport | The source MUST be reachable over **HTTPS**. The player rejects `http://` (browsers block mixed content). |
| CORS | Every response MUST send `Access-Control-Allow-Origin: *`. `OPTIONS` requests (preflight) MUST be answered with `204` and include `Access-Control-Allow-Headers: Authorization, Content-Type` and `Access-Control-Allow-Methods: GET, POST, OPTIONS`. |
| Format | Requests and responses are JSON in UTF-8 (`Content-Type: application/json`). |
| Base URL | All paths are relative to the base URL the user enters, e.g. `https://music.example.org/` or `https://example.org/muzic/`. |
| IDs | IDs are strings the source chooses freely. The player inserts them into paths URL-encoded (`encodeURIComponent`). |
| Errors | On errors, send a fitting HTTP status and `{"error": "description"}`. |
| Time | Durations in **seconds** (number), points in time as Unix time in seconds. |

---

## 2. Manifest: `GET /muzic.json`

Required. Accessible without a password. This is how the player recognizes the source.

```json
{
  "muzic": 1,
  "name": "My Source",
  "short": "MS",
  "description": "Short description, shown in the player",
  "auth": "none",
  "features": ["search", "home", "album", "artist", "playlist", "radio", "suggest", "lookup"],
  "formats": [{ "codec": "aac", "bitrate": 128 }],
  "contact": "https://example.org/imprint"
}
```

| Field | Required | Meaning |
|---|---|---|
| `muzic` | yes | Version of this standard, currently `1` |
| `name` | yes | Display name |
| `short` | no | Short name (max. 6 characters) for the badge in song lists. If missing, the player derives it from the name. |
| `description` | no | Short text |
| `auth` | yes | `"none"` or `"password"` (see section 6) |
| `features` | yes | Which optional endpoints the source offers. `search` is required for sources that play. |
| `play` | no | `false`: the source only provides data (a catalog, lyrics, a home page) and plays nothing itself, see section 4. Default `true`. |
| `importFile` | no | `{ "label", "help"?, "hint"? }`: the source's playlists come as CSV files of another service. The player adds `label` (e.g. "Import from X") to the "+" menu of the playlists while the source is active. `help` (https) is where the user gets the files, `hint` a short explanation for the dialog. The songs are made from the CSV alone; cover and locations are looked up with `lookup` only for the songs on screen. |
| `formats` | no | Typical audio formats (info for the user) |
| `contact` | SHOULD | Operator's imprint / contact |

---

## 3. Objects

### Track
```json
{
  "id": "abc123",
  "type": "track",
  "title": "Around the World",
  "artists": [{ "id": "a1", "name": "Daft Punk" }],
  "album": { "id": "al1", "title": "Homework" },
  "duration": 429,
  "cover": "https://…/cover.jpg",
  "explicit": false,
  "isrc": "GBDUW0000059",
  "ytId": "K0HSD_i2DvA"
}
```
Required: `id`, `type`, `title`, `artists` (at least one entry with `name`), `duration`.
Optional: `album`, `cover`, `explicit`, `isrc`, `ytId`, `license`, `origin`. The optional IDs make matching between sources more accurate (section 7). `license` gives the track's license in short form (e.g. `"PD"`, `"CC0"`), `origin` links to the track's page in the catalog it comes from.

### Album
```json
{ "id": "al1", "type": "album", "title": "Homework", "artists": [{ "name": "Daft Punk" }], "cover": "https://…", "year": 1997 }
```

### Artist
```json
{ "id": "a1", "type": "artist", "name": "Daft Punk", "cover": "https://…" }
```

### Playlist
```json
{ "id": "p1", "type": "playlist", "title": "French House", "subtitle": "50 tracks", "cover": "https://…" }
```

### Section
For home and artist pages.
```json
{ "title": "New releases", "items": [ /* Track | Album | Artist | Playlist */ ] }
```

### Format
```json
{ "codec": "aac", "bitrate": 128, "mime": "audio/mp4" }
```
`codec` is one of `aac`, `opus`, `vorbis`, `mp3`, `flac`, `alac`. `bitrate` in kbit/s (for lossless formats the average bitrate or `null`).

---

## 4. Required endpoints

For sources that play. A source with `"play": false` offers neither `/track` nor `/stream`, and `/search` only with the feature `search`. The player plays its songs through the sources that do play, found with `lookup` (section 5).

### `GET /search?q={text}`
```json
{ "tracks": [Track], "albums": [Album], "artists": [Artist], "playlists": [Playlist] }
```
All lists may be empty. Recommendation: at most 30 tracks.

### `GET /track/{id}`
```json
{ "track": Track, "formats": [Format] }
```
`formats` lists every quality `/stream` can deliver, best first.

### `POST /stream/{id}`
Body (optional): `{ "format": 0 }` – index into `formats` from `/track/{id}`. If omitted, the best quality.

```json
{ "url": "https://…/audio/abc123?exp=…&sig=…", "mime": "audio/mp4", "codec": "aac", "bitrate": 128, "expires": 1767225600 }
```

The audio URL MUST:
- be reachable over **HTTPS**,
- work **without extra headers** (the browser loads it through an `<audio>` element). For password-protected sources this means the URL is signed and short-lived,
- support **range requests** (`Accept-Ranges: bytes`, response `206`), otherwise seeking does not work,
- send CORS headers (in “Fastest source” mode the player uses them to measure who delivers data first).

Optional: `"exclusive": true` says that only one stream of the source can play at a time (e.g. a source that records a desktop app in real time). The player then turns crossfade and tempo changes off for this song, so it never opens a second stream and plays in real time.

Optional: `"events": "https://…"` is a URL of [server-sent events](https://developer.mozilla.org/en-US/docs/Web/API/Server-sent_events) (signed like the audio URL, with CORS) for while the song plays. Each event's data is JSON: `{"type": "pause"}`, `{"type": "play"}`, `{"type": "next"}` or `{"type": "seek", "position": 42.5}` (seconds). `{"type": "taken"}` says another player started a song in this source, so this stream ended: the player pauses without an error and asks again when the user presses play. The player does the same, so a song can be controlled elsewhere, e.g. in the app a source records. The player closes the connection when another song starts. A source may end each answer (Cloudflare quick tunnels pass on no open stream); the player then reconnects with `Last-Event-ID`, as browsers do, so the source can send what it missed.

---

## 5. Optional endpoints

Only offer them if the matching feature is listed in the manifest.

| Feature | Endpoint | Response |
|---|---|---|
| `home` | `GET /home` | `{ "sections": [Section] }` |
| `suggest` | `GET /suggest?q={text}` | `{ "suggestions": ["…"] }` |
| `album` | `GET /album/{id}` | `{ "album": Album, "tracks": [Track] }` |
| `artist` | `GET /artist/{id}` | `{ "artist": Artist, "sections": [Section] }` |
| `playlist` | `GET /playlist/{id}` | `{ "playlist": Playlist, "tracks": [Track] }` |
| `radio` | `GET /radio/{trackId}` | `{ "tracks": [Track] }` – similar songs for “Up next” |
| `lookup` | `POST /lookup` | see below |
| `lyrics` | `GET /lyrics?…` | see below |
| `import` | `GET /import?link={link}` | see below |

### `POST /lookup`
Checks for several songs at once whether the source has them. The player uses this for favorites and history (songs no active source has are greyed out). Without `lookup` the player falls back to `/search`, which is slower.

```json
{ "tracks": [ { "title": "Around the World", "artists": ["Daft Punk"], "duration": 429, "isrc": "…", "ytId": "…", "link": "https://open.spotify.com/track/…" } ] }
```
`link` is the song's normalized link (docs/SONG-FORMAT.md). A source whose catalog is the one behind that link can answer from it alone and echo the other fields. `"wantCover": true` asks for the song's `cover` too: the player sets it for songs on screen that have none, so a source may spend a request on it.

At most 25 entries per request. Response in the same order, `null` for “not available”:
```json
{ "results": [ Track, null ] }
```
The source MUST apply the matching rules from section 7.

### `GET /lyrics?title=…&artist=…&album=…&dur=…&isrc=…&link=…&n=…`
Lyrics of a song. `title` and `artist` (the first artist) are always sent, the rest when known: `dur` in seconds, `link` the song's normalized link.

```json
{ "provider": "Example", "sync": "word", "candidates": 4, "n": 0, "rtl": false,
  "lines": [{ "t": 27395, "end": 28960, "text": "I been tryna call", "words": [{ "t": 27395, "end": 27549, "text": "I " }, { "t": 27549, "end": 27740, "text": "been " }] }] }
{ "provider": "Example", "sync": "none", "candidates": 4, "n": 3, "rtl": false, "plain": "…" }
```

- Times in milliseconds. `sync`: `word` (lines with `words`; the word texts add up to the line text), `line` (lines without `words`) or `none` (only `plain`, no `lines`).
- `provider`: where the text comes from, shown in the player. `candidates`: how many different lyrics the source has for the song; `n` (default 0) picks one, so the player can offer "wrong lyrics, show the next". `rtl`: the text runs right to left.
- 404 when the source has no lyrics for the song, also for instrumentals.

### `GET /import?link={link}`
The songs behind a link the source understands: a playlist, album or song, of its own catalog or of another service.

```json
{ "title": "Road Trip", "cover": "https://…", "tracks": [Track], "truncated": false }
```

404 when the source does not understand the link. `truncated`: the source cut a long list. The player asks all sources with `import` and takes the answer of the highest-ranked one.

---

## 6. Password

With `"auth": "password"` the player sends the header

```
Authorization: Bearer <password>
```

on **all requests except `/muzic.json`**.

Wrong or missing password: `401` with `{"error": "…"}`.

Because an `<audio>` element cannot send headers, the audio URL returned by `/stream` MUST be authorized by itself, e.g. with an HMAC signature and expiry time in the query (`?exp=…&sig=…`). Recommended validity: 10 minutes to 6 hours.

---

## 7. Matching: “Is this the same song?”

MuzicStream merges results from several sources and shows duplicate songs only once. Two tracks count as the same if:

1. **both have an `isrc`** → same if the ISRC is equal (otherwise different). Otherwise:
2. **both have a `ytId`** → same if the ID is equal. Otherwise:
3. **title, primary artist and duration** match:
   - `norm(title)` is equal,
   - `norm(artists[0].name)` is equal,
   - the duration differs by at most **3 seconds** (if a duration is missing, only title + artist count).

### `norm(text)`
1. Convert to lowercase, Unicode normalization NFKD, strip accents (`é` → `e`).
2. **Remove** bracketed additions `(…)` / `[…]` if they contain any of: `feat`, `ft.`, `with`, `official`, `video`, `audio`, `lyric`, `visualizer`, `hd`, `4k`, `remaster`.
3. **Keep** bracketed additions (only remove the brackets) if they contain any of: `live`, `remix`, `mix`, `edit`, `acoustic`, `instrumental`, `version`, `sped up`, `slowed`, `cover`, `karaoke`. This keeps e.g. a remix and the original apart. If an addition matches both step 2 **and** 3 (e.g. “Official Remix Video”), it is kept. All other bracketed additions are kept as well.
4. Remove everything from ` feat.`, ` ft.`, ` featuring ` outside brackets.
5. `&` → `and`, remove all characters except letters, digits and spaces, collapse multiple spaces into one, trim.

A reference implementation is in `web/match.js`.

---

## 8. What the player does with it (non-normative)

- **Ranking:** The user orders their sources by drag & drop. If a song exists in several sources, the player takes the highest one by default.
- **“Fastest source” mode:** The player asks all sources for `/stream` at the same time and takes the one whose audio URL delivers data first.
- **“Best quality” mode:** The player compares `formats` (lossless > high bitrate) and takes the best; on a tie, the ranking decides.
- **Manual choice:** While playing, you can switch the source for the current song.
- **Failure:** If a source drops out in the middle of a song, the player tries the next one at the same position.
- **Favorites and history** are stored by the player itself (in the browser) with title, artists, duration and IDs – independent of the source.
- **Sources that do not play** (`"play": false`): their search hits, pages and imports are shown like any others; to play one of their songs, the player asks the playing sources with `lookup` (title, artists, duration, ISRC, link). Lists from files (CSV, M3U) are matched the same way: first with `lookup` of the sources that do not play, then of the playing ones.
- **Lyrics** come from the highest-ranked source with `lyrics` that has the song.

---

## 9. Versioning

New optional fields and features can be added without a version change; players and sources MUST ignore unknown fields. Incompatible changes increase `muzic` in the manifest.
