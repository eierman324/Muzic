**English** | [Deutsch](BACKEND-API.de.md)

# MuzicStream Backend API – Version 1 (draft)

A **backend** gives the players song search and metadata from Spotify, and later accounts and sync. It plays no music: playback stays with the [sources](SOURCE-API.md). The official instance is **MuzicStream Hub** at `https://hub.muzic.stream`; anyone can run their own (see [`backend/`](../backend/)).

Songs use the format of [SONG-FORMAT.md](SONG-FORMAT.md). Artists and albums carry a Spotify `link` instead of a `ref`, as long as the players have no backend pages for them.

All answers are JSON, CORS is open. Errors: `{"error": "…"}` with status 400 (wrong input), 404 (Spotify does not know the link), 429 (more than 60 requests per minute, see `Retry-After`) or 502 (Spotify or Deezer failed). A player that gets 502 or cannot reach the backend falls back to searching its sources.

---

## `GET /`

```json
{ "muzicBackend": 1, "name": "MuzicStream Hub", "version": "0.1.0", "features": ["search", "meta", "resolve"], "contact": "https://…" }
```

`features` grows with later versions (`accounts`, `sync`, `lyrics` …). `contact` may be `null`.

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

## `GET /v1/resolve?link=…`

External IDs for a Spotify track, so the player can find the song in its sources with `lookup` (title, artists, duration and ISRC).

```json
{ "id": "b3Blbi5zcG90aWZ5…", "link": "https://open.spotify.com/track/…", "isrc": "GBARL9300135", "deezer": "https://www.deezer.com/track/…" }
```

`isrc` and `deezer` are missing when Deezer does not find the song.

## Caching

The backend keeps answers for all its users: search 1 hour, metadata 3 days (playlists 1 hour), resolve 7 days (without ISRC 1 hour). The answers carry a matching `Cache-Control`. Players additionally keep metadata and resolve answers per song, and resolve the next 3 songs of the queue in advance.
