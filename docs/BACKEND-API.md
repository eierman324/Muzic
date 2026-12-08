**English** | [Deutsch](BACKEND-API.de.md)

# MuzicStream Backend API – Version 1 (draft)

A **backend** gives the players song search and metadata from Spotify, accounts and sync of the library. It plays no music: playback stays with the [sources](SOURCE-API.md). The official instance is **MuzicStream Hub** at `https://hub.muzic.stream`; anyone can run their own (see [`backend/`](../backend/)).

Songs use the format of [SONG-FORMAT.md](SONG-FORMAT.md). Artists and albums carry a Spotify `link` instead of a `ref`, as long as the players have no backend pages for them.

All answers are JSON, CORS is open. Errors: `{"error": "…"}` with status 400 (wrong input), 404 (Spotify does not know the link), 429 (more than 60 requests per minute, see `Retry-After`) or 502 (Spotify or Deezer failed). A player that gets 502 or cannot reach the backend falls back to searching its sources.

---

## `GET /`

```json
{ "muzicBackend": 1, "name": "MuzicStream Hub", "version": "0.1.0", "features": ["search", "meta", "resolve"], "contact": "https://…" }
```

`features` lists what the backend offers: `accounts` and `sync` only with a database (see below), later more (`lyrics` …). `contact` may be `null`.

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
{ "type": "album", "link": "…", "title": "…", "artists": [{ "name": "…" }], "thumb": "…", "year": 1987, "songs": [ /* Song */ ] }
{ "type": "artist", "link": "…", "name": "…", "thumb": "…", "songs": [ /* top songs */ ] }
{ "type": "playlist", "link": "…", "title": "…", "owner": "…", "thumb": "…", "songs": [ /* Song */ ], "truncated": false }
```

- Songs of albums, artists and playlists have the artists only as one text (`[{ "name": "A, B" }]`), without links. Album songs have the album cover as `thumb`, artist and playlist songs have none.
- `truncated: true`: the playlist has more than the 100 songs listed.

## `GET /v1/tracks?ids=…`

Up to 50 Spotify track IDs, separated by commas (e.g. songs copied in the Spotify app). Answer: `{"songs": [Song, …], "missing": ["<id>", …]}`, songs in the order of `ids`; `missing` lists IDs Spotify does not know or that failed.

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

## Caching

The backend keeps answers for all its users: search 1 hour, metadata 3 days (playlists 1 hour), resolve 7 days (without ISRC 1 hour). The answers carry a matching `Cache-Control`. Players additionally keep metadata and resolve answers per song, and resolve the next 3 songs of the queue in advance.

## Accounts

Only when `features` contains `accounts` (the backend has a database). Login is with a 6-digit code sent by mail; there are no passwords. Other login methods (Discord, Google) may follow.

**`POST /v1/auth/email/start`** `{"email": "…"}` → `{"ok": true}`. Sends a code that is valid for 10 minutes. The answer is the same whether an account exists or not. At most 5 mails per address and hour (then 429).

**`POST /v1/auth/email/verify`** `{"email": "…", "code": "123456", "device": "Firefox on Windows"}` → `{"token": "…", "user": {"id": "…", "email": "…"}}`. Creates the account the first time. A code works once; after 5 wrong tries a new one is needed (400 `invalid code`).

Everything below needs `Authorization: Bearer <token>` (401 without a valid one). The backend stores only a hash of the token. A session ends after a year without use.

- `POST /v1/auth/logout`: ends this session.
- `GET /v1/me` → `{"id", "email", "created"}`
- `DELETE /v1/me` `{"code": "…"}`: deletes the account with all its data. Needs a fresh code: first `POST /v1/auth/email/start` with the account's address.
- `GET /v1/sessions` → `[{"id", "device", "created", "seen", "current"}]`, `DELETE /v1/sessions/{id}` logs a device out.
- `GET /v1/export` → `{"user": {…}, "records": [ … ]}`: all data of the account.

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
| `settings` | name of the setting | its value |

A deleted record is `{"collection", "id", "updated", "deleted": true}` without `data`.

**`POST /v1/sync`** `{"changes": [record, …]}` → `{"seq": 42, "applied": 3}`. At most 500 changes and 1.5 MB per call (else 400 or 413). Per record the change with the larger `updated` wins; older ones are ignored (`applied` counts the accepted ones). `updated` more than a day in the future is cut to a day. The backend keeps the newest 2000 history entries and at most 50,000 records per account.

**`GET /v1/sync?since=<seq>`** → `{"seq": 42, "more": false, "changes": [record, …]}`: every record changed after `seq`, oldest first, at most 500. With `more: true`, ask again with the returned `seq`. A player remembers the last `seq`; `since=0` gets everything.

How a player syncs: at login it sends its whole library (nothing is deleted, as with the import of a library file) and then fetches everything. After that it sends each change as it happens and fetches with `since` at start and every few minutes.
