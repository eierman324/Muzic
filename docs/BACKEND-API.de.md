[English](BACKEND-API.md) | **Deutsch**

# MuzicStream Backend-API – Version 1 (Entwurf)

Ein **Backend** liefert den Playern Songsuche und Metadaten von Spotify, später auch Konten und Sync. Es spielt keine Musik ab: Das bleibt Sache der [Quellen](SOURCE-API.de.md). Die offizielle Instanz ist **MuzicStream Hub** unter `https://hub.muzic.stream`; jeder kann ein eigenes betreiben (siehe [`backend/`](../backend/README.de.md)).

Songs haben das Format aus [SONG-FORMAT.de.md](SONG-FORMAT.de.md). Künstler und Alben haben einen Spotify-`link` statt einer `ref`, solange die Player dafür keine Backend-Seiten haben.

Alle Antworten sind JSON, CORS ist offen. Fehler: `{"error": "…"}` mit Status 400 (falsche Eingabe), 404 (Spotify kennt den Link nicht), 429 (mehr als 60 Anfragen pro Minute, siehe `Retry-After`) oder 502 (Spotify oder Deezer fehlgeschlagen). Bekommt ein Player 502 oder erreicht er das Backend nicht, sucht er wie bisher in seinen Quellen.

---

## `GET /`

```json
{ "muzicBackend": 1, "name": "MuzicStream Hub", "version": "0.1.0", "features": ["search", "meta", "resolve"], "contact": "https://…" }
```

`features` wächst mit späteren Versionen (`accounts`, `sync`, `lyrics` …). `contact` kann `null` sein.

## `GET /v1/search?q=…&type=…&limit=…`

Spotify-Suche. `type` ist eine Komma-Liste aus `songs`, `albums`, `artists`, `playlists` (Standard: alle), `limit` 1–50 pro Typ (Standard 20).

```jsonc
{
  "songs": [ /* Song, mit album, dur, thumb, explicit */ ],
  "albums": [{ "link": "https://open.spotify.com/album/…", "title": "…", "artists": [{ "name": "…", "link": "…" }], "thumb": "…", "year": 1987 }],
  "artists": [{ "link": "https://open.spotify.com/artist/…", "name": "…", "thumb": "…" }],
  "playlists": [{ "link": "https://open.spotify.com/playlist/…", "title": "…", "owner": "…", "thumb": "…" }]
}
```

## `GET /v1/meta?link=…`

Metadaten zu einem Spotify-Link (`open.spotify.com/…` oder `spotify:…`) eines Songs, Albums, Künstlers oder einer Playlist. Die Antwort hängt von der Art ab:

```jsonc
{ "type": "song", "song": { /* Song */ }, "year": 1987 }
{ "type": "album", "link": "…", "title": "…", "artists": [{ "name": "…" }], "thumb": "…", "year": 1987, "songs": [ /* Song */ ] }
{ "type": "artist", "link": "…", "name": "…", "thumb": "…", "songs": [ /* Top-Songs */ ] }
{ "type": "playlist", "link": "…", "title": "…", "owner": "…", "thumb": "…", "songs": [ /* Song */ ], "truncated": false }
```

- Songs von Alben, Künstlern und Playlists haben die Künstler nur als einen Text (`[{ "name": "A, B" }]`), ohne Links. Album-Songs haben das Album-Cover als `thumb`, Künstler- und Playlist-Songs haben keins.
- `truncated: true`: Die Playlist hat mehr als die 100 gelisteten Songs.

## `GET /v1/resolve?link=…`

Externe Kennungen zu einem Spotify-Song, damit der Player ihn mit `lookup` in seinen Quellen findet (Titel, Künstler, Dauer und ISRC).

```json
{ "id": "b3Blbi5zcG90aWZ5…", "link": "https://open.spotify.com/track/…", "isrc": "GBARL9300135", "deezer": "https://www.deezer.com/track/…" }
```

`isrc` und `deezer` fehlen, wenn Deezer den Song nicht findet.

## Zwischenspeicher

Das Backend hält Antworten für alle seine Nutzer: Suche 1 Stunde, Metadaten 3 Tage (Playlists 1 Stunde), resolve 7 Tage (ohne ISRC 1 Stunde). Die Antworten haben ein passendes `Cache-Control`. Die Player speichern Metadaten und resolve-Antworten zusätzlich pro Song und lösen die nächsten 3 Songs der Warteschlange vorab auf.
