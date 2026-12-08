[English](BACKEND-API.md) | **Deutsch**

# MuzicStream Backend-API – Version 1 (Entwurf)

Ein **Backend** liefert den Playern Songsuche und Metadaten von Spotify, Konten und Sync der Bibliothek. Es spielt keine Musik ab: Das bleibt Sache der [Quellen](SOURCE-API.de.md). Die offizielle Instanz ist **MuzicStream Hub** unter `https://hub.muzic.stream`; jeder kann ein eigenes betreiben (siehe [`backend/`](../backend/README.de.md)).

Songs haben das Format aus [SONG-FORMAT.de.md](SONG-FORMAT.de.md). Künstler und Alben haben einen Spotify-`link` statt einer `ref`, solange die Player dafür keine Backend-Seiten haben.

Alle Antworten sind JSON, CORS ist offen. Fehler: `{"error": "…"}` mit Status 400 (falsche Eingabe), 404 (Spotify kennt den Link nicht), 429 (mehr als 60 Anfragen pro Minute, siehe `Retry-After`) oder 502 (Spotify oder Deezer fehlgeschlagen). Bekommt ein Player 502 oder erreicht er das Backend nicht, sucht er wie bisher in seinen Quellen.

---

## `GET /`

```json
{ "muzicBackend": 1, "name": "MuzicStream Hub", "version": "0.1.0", "features": ["search", "meta", "resolve"], "contact": "https://…" }
```

`features` nennt, was das Backend anbietet: `accounts` und `sync` nur mit Datenbank (siehe unten), später mehr (`lyrics` …). `contact` kann `null` sein.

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

## `GET /v1/tracks?ids=…`

Bis zu 50 Spotify-Track-IDs, durch Kommas getrennt (z. B. in der Spotify-App kopierte Songs). Antwort: `{"songs": [Song, …], "missing": ["<id>", …]}`, Songs in der Reihenfolge von `ids`; `missing` nennt IDs, die Spotify nicht kennt oder bei denen es einen Fehler gab.

## `GET /v1/resolve?link=…`

Externe Kennungen zu einem Spotify-Song, damit der Player ihn mit `lookup` in seinen Quellen findet (Titel, Künstler, Dauer und ISRC).

```json
{ "id": "b3Blbi5zcG90aWZ5…", "link": "https://open.spotify.com/track/…", "isrc": "GBARL9300135", "deezer": "https://www.deezer.com/track/…" }
```

`isrc` und `deezer` fehlen, wenn Deezer den Song nicht findet.

## Zwischenspeicher

Das Backend hält Antworten für alle seine Nutzer: Suche 1 Stunde, Metadaten 3 Tage (Playlists 1 Stunde), resolve 7 Tage (ohne ISRC 1 Stunde). Die Antworten haben ein passendes `Cache-Control`. Die Player speichern Metadaten und resolve-Antworten zusätzlich pro Song und lösen die nächsten 3 Songs der Warteschlange vorab auf.

## Konten

Nur wenn `features` `accounts` enthält (das Backend hat eine Datenbank). Angemeldet wird mit einem 6-stelligen Code per Mail, Passwörter gibt es nicht. Weitere Anmeldewege (Discord, Google) können folgen.

**`POST /v1/auth/email/start`** `{"email": "…"}` → `{"ok": true}`. Schickt einen Code, der 10 Minuten gilt. Die Antwort ist gleich, ob es ein Konto gibt oder nicht. Höchstens 5 Mails pro Adresse und Stunde (danach 429).

**`POST /v1/auth/email/verify`** `{"email": "…", "code": "123456", "device": "Firefox unter Windows"}` → `{"token": "…", "user": {"id": "…", "email": "…"}}`. Legt beim ersten Mal das Konto an. Ein Code gilt einmal; nach 5 falschen Versuchen braucht es einen neuen (400 `invalid code`).

Alles Folgende braucht `Authorization: Bearer <token>` (sonst 401). Das Backend speichert nur einen Hash des Tokens. Eine Sitzung endet nach einem Jahr ohne Nutzung.

- `POST /v1/auth/logout`: beendet diese Sitzung.
- `GET /v1/me` → `{"id", "email", "created"}`
- `DELETE /v1/me` `{"code": "…"}`: löscht das Konto mit allen Daten. Braucht einen frischen Code: vorher `POST /v1/auth/email/start` mit der Adresse des Kontos.
- `GET /v1/sessions` → `[{"id", "device", "created", "seen", "current"}]`, `DELETE /v1/sessions/{id}` meldet ein Gerät ab.
- `GET /v1/export` → `{"user": {…}, "records": [ … ]}`: alle Daten des Kontos.

Zeiten sind Unix-Zeit in **Millisekunden**.

## Sync

Nur wenn `features` `sync` enthält. Die Bibliothek bleibt im Player; das Backend hält eine Kopie als **Datensätze**:

```json
{ "collection": "favorites", "id": "b3Blbi5zcG90aWZ5…", "updated": 1765190000000, "data": { "song": { }, "at": 1765190000 } }
```

| `collection` | `id` | `data` |
|---|---|---|
| `favorites` | Song-ID | Eintrag von `favorites` in der [Bibliotheksdatei](SONG-FORMAT.de.md#3-bibliotheksdatei) |
| `saved` | `ref` der Seite | Eintrag von `saved` |
| `playlists` | `uid` | Eintrag von `playlists`, mit allen Songs |
| `history` | `<Song-ID>~<at>` | Eintrag von `history` |
| `sources` | Adresse der Quelle | `{"url", "name", "enabled", "order"}`, ein Passwort nur, wenn man das einschaltet |
| `settings` | Name der Einstellung | ihr Wert |

Ein gelöschter Datensatz ist `{"collection", "id", "updated", "deleted": true}` ohne `data`.

**`POST /v1/sync`** `{"changes": [Datensatz, …]}` → `{"seq": 42, "applied": 3}`. Höchstens 500 Änderungen und 1,5 MB pro Aufruf (sonst 400 bzw. 413). Pro Datensatz gewinnt die Änderung mit dem größeren `updated`, ältere werden ignoriert (`applied` zählt die übernommenen). Ein `updated` mehr als einen Tag in der Zukunft wird auf einen Tag gekürzt. Das Backend behält die neuesten 2000 Verlaufseinträge und höchstens 50.000 Datensätze pro Konto.

**`GET /v1/sync?since=<seq>`** → `{"seq": 42, "more": false, "changes": [Datensatz, …]}`: alle nach `seq` geänderten Datensätze, älteste zuerst, höchstens 500. Bei `more: true` mit dem zurückgegebenen `seq` erneut fragen. Der Player merkt sich das letzte `seq`; `since=0` holt alles.

So synchronisiert ein Player: Bei der Anmeldung schickt er seine ganze Bibliothek (gelöscht wird nichts, wie beim Import einer Bibliotheksdatei) und holt dann alles. Danach schickt er jede Änderung sofort und holt mit `since` beim Start und alle paar Minuten.
