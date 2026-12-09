**English** | [Deutsch](BACKEND-API.de.md)

# MuzicStream Backend API – Version 1 (draft)

A **backend** gives the players song search and metadata from Spotify, accounts and sync of the library. It plays no music: playback stays with the [sources](SOURCE-API.md). The official instance is **MuzicStream Hub** at `https://hub.muzic.stream`; anyone can run their own (see [`backend/`](../backend/)).

Songs use the format of [SONG-FORMAT.md](SONG-FORMAT.md). Artists and albums carry a Spotify `link` instead of a `ref`, as long as the players have no backend pages for them.

All answers are JSON, CORS is open. Errors: `{"error": "…"}` with status 400 (wrong input), 404 (Spotify does not know the link), 429 (more than 60 requests per minute, see `Retry-After`) or 502 (Spotify or Deezer failed). A player that gets 502 or cannot reach the backend falls back to searching its sources.

---

## `GET /`

```json
{ "muzicBackend": 1, "name": "MuzicStream Hub", "version": "0.1.0", "features": ["search", "meta", "resolve", "import", "lyrics"], "contact": "https://…" }
```

`features` lists what the backend offers: `accounts` and `sync` only with a database (see below), `youtube` only with a YouTube key. `contact` may be `null`.

## `GET /v1/search?q=…&type=…&limit=…`

Spotify search. `type` is a comma list of `songs`, `albums`, `artists`, `playlists` (default: all), `limit` 1–50 per type (default 20).

```jsonc
{
  "songs": [ /* Song, with album, dur, thumb, explicit */ ],
  "albums": [{ "link": "https://open.spotify.com/album/…", "title": "…", "artists": [{ "name": "…", "link": "…" }], "thumb": "…", "year": 1987 }],
  "artists": [{ "link": "https://open.spotify.com/artist/…", "name": "…", "thumb": "…" }],
  "playlists": [{ "link": "https://open.spotify.com/playlist/…", "title": "…", "owner": "…", "thumb": "…" }]
}
```

## `GET /v1/meta?link=…`

Metadata for a Spotify link (`open.spotify.com/…` or `spotify:…`) of a track, album, artist or playlist. The answer depends on the kind:

```jsonc
{ "type": "song", "song": { /* Song */ }, "year": 1987 }
{ "type": "album", "link": "…", "title": "…", "artists": [{ "name": "…", "link": "…" }], "thumb": "…", "year": 1987, "songs": [ /* Song */ ] }
{ "type": "artist", "link": "…", "name": "…", "thumb": "…", "songs": [ /* top songs */ ],
  "albums": [{ "link": "https://open.spotify.com/album/…", "title": "…", "thumb": "…", "year": 1987, "type": "album" }],
  "related": [{ "link": "https://open.spotify.com/artist/…", "name": "…", "thumb": "…" }] }
{ "type": "playlist", "link": "…", "title": "…", "owner": "…", "thumb": "…", "songs": [ /* Song */ ], "truncated": false }
```

- Albums and artists come from the Spotify web player: songs have every artist with `link`, album songs the album cover as `thumb`, top songs their album's cover. `albums` are the newest releases of each kind (`type` is `album`, `single`, `ep` or `compilation`; Spotify sends about 10 per kind), `related` are similar artists.
- If the web player fails, the backend falls back to the embed page: then album artists and the artists of album and artist songs are one text without links (`[{ "name": "A, B" }]`), and `albums` and `related` are missing. Playlist songs always look like that and have no `thumb`.
- `truncated: true`: the playlist has more than the 100 songs listed.

## `GET /v1/tracks?ids=…`

Up to 50 Spotify track IDs, separated by commas (e.g. songs copied in the Spotify app). Answer: `{"songs": [Song, …], "missing": ["<id>", …]}`, songs in the order of `ids`; `missing` lists IDs Spotify does not know or that failed.

## `GET /v1/import?link=…`

Feature `import`. Songs of a playlist, album or song on another service, so a player can bring them over: first read the list, then find its songs on Spotify with `POST /v1/match`. Supported links (others get 400):

| `source` | Links |
|---|---|
| `youtube` | `youtube.com` / `music.youtube.com` playlists (`?list=`, not mixes) and videos, `youtu.be` |
| `apple` | `music.apple.com` playlists, albums, songs (`/song/…` or `/album/…?i=…`) |
| `deezer` | `deezer.com` playlists, albums, tracks; short links `link.deezer.com`, `deezer.page.link` |
| `soundcloud` | `soundcloud.com/<user>/<track>`, `soundcloud.com/<user>/sets/<set>`; short links `on.soundcloud.com` |
| `spotify` | the links of `/v1/meta` |

```jsonc
{
  "title": "…", "owner": "…", "thumb": "…", "source": "deezer", "truncated": false,
  "items": [{ "title": "Never Gonna Give You Up", "artist": "Rick Astley", "album": "…", "dur": 213, "isrc": "GBARL9300135", "link": "https://www.deezer.com/track/…" }]
}
```

- `owner`, `thumb` and per item `album`, `dur`, `isrc`, `link` are optional; `link` is the item on its service. `artist` may be several names in one text.
- YouTube items are videos: `title` is the video title (often "Artist - Title (Official Video)"), `artist` the channel (without " - Topic").
- `truncated: true`: the list has more songs than were read. At most 500 items; YouTube playlists give their first 100 videos, Apple Music playlists the songs on the page, SoundCloud sets only their first ~5 tracks (the rest needs SoundCloud's internal API), Spotify playlists the songs of `/v1/meta`.
- 404 when the list does not exist or is empty. Answers are kept 1 hour.

## `POST /v1/match`

Feature `import`. `{"items": [item, …]}` with up to 20 items of `/v1/import` → `{"songs": [Song | null, …]}` in the same order. Each item is searched on Spotify: by `isrc` if given, then by title and artist; the best hit needs the same title (or one containing the other, as in "Artist - Title (Official Video)"), one of its artists in the item's `artist` or title, and a close duration counts extra (texts compared as in [SOURCE-API.md](SOURCE-API.md), section 7). A Spotify `link` is taken directly. `null`: nothing fits well enough or Spotify failed. Hits are kept 7 days, misses 1 day. A player sends a long list 20 items at a time.

## `GET /v1/resolve?link=…`

External IDs for a Spotify track, so the player can find the song in its sources with `lookup` (title, artists, duration and ISRC).

```json
{ "id": "b3Blbi5zcG90aWZ5…", "link": "https://open.spotify.com/track/…", "isrc": "GBARL9300135", "deezer": "https://www.deezer.com/track/…" }
```

`isrc` and `deezer` are missing when Deezer does not find the song.

## `GET /v1/youtube?link=…`

Only with the feature `youtube` (the operator set `YOUTUBE_API_KEY`). The YouTube video of a Spotify track, found the way [idonthavespotify](https://github.com/sjdonado/idonthavespotify) finds it: a YouTube Data API search for title and artists, best match by text similarity. Players ask only for songs none of their sources found, then run `lookup` again with `ytId`, which YouTube sources play directly.

```json
{ "ytId": "dQw4w9WgXcQ" }
```

404 when nothing similar enough was found, 501 without a key. Each search costs 100 of the key's 10,000 daily quota units, so the backend keeps hits 30 days and misses 1 day.

## `GET /v1/lyrics?link=…&n=…`

Only with the feature `lyrics`. Lyrics of a Spotify track; without a Spotify link also `?title=…&artist=…&album=…&dur=…` (`dur` in seconds, `album` and `dur` optional). The backend asks all providers of [Riff](https://github.com/rootscripts/riff) at once (lrclib, Musixmatch, LyricsPlus, Apple Music TTML from the AMLL database, QQ Music, Kugou, Netease, Genius), drops songs whose title or artist don't match, and ranks the rest: word sync (karaoke) before line sync before plain text, within that by title, artist and duration as Riff does. The same text from two providers is listed once.

```json
{ "provider": "lrclib", "sync": "word", "candidates": 4, "n": 0, "rtl": false,
  "lines": [{ "t": 27395, "end": 28960, "text": "I been tryna call", "words": [{ "t": 27395, "end": 27549, "text": "I " }, { "t": 27549, "end": 27740, "text": "been " }] }] }
{ "provider": "genius", "sync": "none", "candidates": 4, "n": 3, "rtl": false, "plain": "…" }
```

- Times in milliseconds. `sync`: `word` (lines with `words`; the word texts add up to the line text), `line` (lines without `words`) or `none` (only `plain`, no `lines`).
- `candidates`: how many different lyrics were found; `n` (default 0) picks one of them, so a player can offer "wrong lyrics, show the next". `rtl`: the text runs right to left (Arabic, Hebrew …).
- 404 when nothing matching was found, also for instrumentals.
- These are unofficial endpoints of the providers; any of them can stop working. Musixmatch currently refuses anonymous clients: the operator can set a user token of the Musixmatch desktop app as `MUSIXMATCH_TOKEN`.

## Caching

The backend keeps answers for all its users: search 1 hour, metadata 3 days (playlists 1 hour), resolve 7 days (without ISRC 1 hour), lyrics 7 days (none found: 1 day; the ranked list, so `n` costs nothing). The answers carry a matching `Cache-Control`. Players additionally keep metadata and resolve answers per song, and resolve the next 3 songs of the queue in advance.

## Accounts

Only when `features` contains `accounts` (the backend has a database). Login is with a 6-digit code sent by mail; there are no passwords. Other login methods (Discord, Google) may follow.

**`POST /v1/auth/email/start`** `{"email": "…"}` → `{"ok": true}`. Sends a code that is valid for 10 minutes. The answer is the same whether an account exists or not. At most 5 mails per address and hour (then 429).

**`POST /v1/auth/email/verify`** `{"email": "…", "code": "123456", "device": "Firefox on Windows"}` → `{"token": "…", "user": {"id": "…", "email": "…"}}`. Creates the account the first time. A code works once; after 5 wrong tries a new one is needed (400 `invalid code`).

Everything below needs `Authorization: Bearer <token>` (401 without a valid one). The backend stores only a hash of the token. A session ends after a year without use.

- `POST /v1/auth/logout`: ends this session.
- `GET /v1/me` → `{"id", "email", "created"}`
- `DELETE /v1/me` `{"code": "…"}`: deletes the account with all its data. Needs a fresh code: first `POST /v1/auth/email/start` with the account's address.
- `GET /v1/sessions` → `[{"id", "device", "created", "seen", "current"}]`, `DELETE /v1/sessions/{id}` logs a device out.
- `GET /v1/export` → `{"user": {…}, "records": [ … ], "sources": [ … ]}`: all data of the account.

Times are Unix time in **milliseconds**.

## Sync

Only when `features` contains `sync`. The library stays in the player; the backend keeps a copy as **records**:

```json
{ "collection": "favorites", "id": "b3Blbi5zcG90aWZ5…", "updated": 1765190000000, "data": { "song": { }, "at": 1765190000 } }
```

| `collection` | `id` | `data` |
|---|---|---|
| `favorites` | song ID | entry of `favorites` in the [library file](SONG-FORMAT.md#3-library-file) |
| `saved` | `ref` of the page | entry of `saved` |
| `playlists` | `uid` | entry of `playlists`, with all songs |
| `history` | `<song ID>~<at>` | entry of `history` |
| `sources` | address of the source | `{"url", "name", "enabled", "order"}`, a password only if the user turns that on |
| `settings` | name of the setting | its value; an own equalizer preset is `eqPreset:<name>` → `{"name", "eq": [10 gains in dB]}` |

A deleted record is `{"collection", "id", "updated", "deleted": true}` without `data`.

**`POST /v1/sync`** `{"changes": [record, …]}` → `{"seq": 42, "applied": 3}`. At most 500 changes and 1.5 MB per call (else 400 or 413). Per record the change with the larger `updated` wins; older ones are ignored (`applied` counts the accepted ones). `updated` more than a day in the future is cut to a day. The backend keeps the newest 2000 history entries and at most 50,000 records per account.

**`GET /v1/sync?since=<seq>`** → `{"seq": 42, "more": false, "changes": [record, …]}`: every record changed after `seq`, oldest first, at most 500. With `more: true`, ask again with the returned `seq`. A player remembers the last `seq`; `since=0` gets everything.

How a player syncs: at login it sends its whole library (nothing is deleted, as with the import of a library file) and then fetches everything. After that it sends each change as it happens and fetches with `since` at start and every few minutes.

## Fixed addresses for hosted sources

Only with accounts. A player that hosts a source on the user's device and shares it through a tunnel whose address changes on every start (Cloudflare quick tunnel) reports the current address; the source then keeps a fixed address `<index>/user/<user id>/<source id>/`. The backend is only an index: audio and API traffic go straight to the tunnel. `<index>` is the setting `SOURCE_INDEX_URL` (`https://source.muzic.stream` for MuzicStream Hub), otherwise the backend's own address.

- **`PUT /v1/source-index/{id}`** `{"url": "https://….trycloudflare.com"}` → `{"url": "<fixed address>"}`. `id` is chosen by the player, 6–32 letters and digits, different per device and source. Only quick-tunnel addresses are accepted. A player repeats it every 5 minutes while the source runs; a report older than 15 minutes counts as offline.
- **`DELETE /v1/source-index/{id}`**: the source went offline.
- **`<fixed address><path>`** (any method) → `307` to `<tunnel address><path>` with the same query, or `503 {"error": "the source is offline"}`. A 307 keeps method and body; preflights are answered by the index itself. Browsers and HTTP libraries drop the `Authorization` header when a redirect leads to another host, so players look up the tunnel address first for sources with a password: they load `muzic.json` at the fixed address (no password needed) and use the address the redirect led to.
