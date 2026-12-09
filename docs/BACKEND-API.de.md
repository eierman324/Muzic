[English](BACKEND-API.md) | **Deutsch**

# MuzicStream Backend-API – Version 1 (Entwurf)

Ein **Backend** liefert den Playern Songsuche und Metadaten von Spotify, Konten und Sync der Bibliothek. Es spielt keine Musik ab: Das bleibt Sache der [Quellen](SOURCE-API.de.md). Die offizielle Instanz ist **MuzicStream Hub** unter `https://hub.muzic.stream`; jeder kann ein eigenes betreiben (siehe [`backend/`](../backend/README.de.md)).

Songs haben das Format aus [SONG-FORMAT.de.md](SONG-FORMAT.de.md). Künstler und Alben haben einen Spotify-`link` statt einer `ref`, solange die Player dafür keine Backend-Seiten haben.

Alle Antworten sind JSON, CORS ist offen. Fehler: `{"error": "…"}` mit Status 400 (falsche Eingabe), 404 (Spotify kennt den Link nicht), 429 (mehr als 60 Anfragen pro Minute, siehe `Retry-After`) oder 502 (Spotify oder Deezer fehlgeschlagen). Bekommt ein Player 502 oder erreicht er das Backend nicht, sucht er wie bisher in seinen Quellen.

---

## `GET /`

```json
{ "muzicBackend": 1, "name": "MuzicStream Hub", "version": "0.1.0", "features": ["search", "meta", "resolve", "import", "lyrics"], "contact": "https://…" }
```

`features` nennt, was das Backend anbietet: `accounts` und `sync` nur mit Datenbank (siehe unten), `youtube` nur mit YouTube-Key. `contact` kann `null` sein.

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
{ "type": "album", "link": "…", "title": "…", "artists": [{ "name": "…", "link": "…" }], "thumb": "…", "year": 1987, "songs": [ /* Song */ ] }
{ "type": "artist", "link": "…", "name": "…", "thumb": "…", "songs": [ /* Top-Songs */ ],
  "albums": [{ "link": "https://open.spotify.com/album/…", "title": "…", "thumb": "…", "year": 1987, "type": "album" }],
  "related": [{ "link": "https://open.spotify.com/artist/…", "name": "…", "thumb": "…" }] }
{ "type": "playlist", "link": "…", "title": "…", "owner": "…", "thumb": "…", "songs": [ /* Song */ ], "truncated": false }
```

- Alben und Künstler kommen aus dem Spotify-Webplayer: Songs haben jeden Künstler mit `link`, Album-Songs das Album-Cover als `thumb`, Top-Songs das Cover ihres Albums. `albums` sind die neuesten Veröffentlichungen jeder Art (`type` ist `album`, `single`, `ep` oder `compilation`; Spotify schickt etwa 10 pro Art), `related` sind ähnliche Künstler.
- Scheitert der Webplayer, nimmt das Backend die Embed-Seite: Dann sind Album-Künstler und die Künstler von Album- und Künstler-Songs ein Text ohne Links (`[{ "name": "A, B" }]`), `albums` und `related` fehlen. Playlist-Songs sehen immer so aus und haben kein `thumb`.
- `truncated: true`: Die Playlist hat mehr als die 100 gelisteten Songs.

## `GET /v1/tracks?ids=…`

Bis zu 50 Spotify-Track-IDs, durch Kommas getrennt (z. B. in der Spotify-App kopierte Songs). Antwort: `{"songs": [Song, …], "missing": ["<id>", …]}`, Songs in der Reihenfolge von `ids`; `missing` nennt IDs, die Spotify nicht kennt oder bei denen es einen Fehler gab.

## `GET /v1/import?link=…`

Feature `import`. Songs einer Playlist, eines Albums oder Songs bei einem anderen Dienst, damit ein Player sie übernehmen kann: erst die Liste lesen, dann ihre Songs mit `POST /v1/match` auf Spotify finden. Unterstützte Links (andere bekommen 400):

| `source` | Links |
|---|---|
| `youtube` | Playlists (`?list=`, keine Mixe) und Videos auf `youtube.com` / `music.youtube.com`, `youtu.be` |
| `apple` | Playlists, Alben, Songs (`/song/…` oder `/album/…?i=…`) auf `music.apple.com` |
| `deezer` | Playlists, Alben, Tracks auf `deezer.com`; Kurzlinks `link.deezer.com`, `deezer.page.link` |
| `soundcloud` | `soundcloud.com/<user>/<track>`, `soundcloud.com/<user>/sets/<set>`; Kurzlinks `on.soundcloud.com` |
| `spotify` | die Links von `/v1/meta` |

```jsonc
{
  "title": "…", "owner": "…", "thumb": "…", "source": "deezer", "truncated": false,
  "items": [{ "title": "Never Gonna Give You Up", "artist": "Rick Astley", "album": "…", "dur": 213, "isrc": "GBARL9300135", "link": "https://www.deezer.com/track/…" }]
}
```

- `owner`, `thumb` und pro Eintrag `album`, `dur`, `isrc`, `link` sind optional; `link` ist der Eintrag bei seinem Dienst. `artist` kann mehrere Namen in einem Text sein.
- YouTube-Einträge sind Videos: `title` ist der Videotitel (oft „Künstler - Titel (Official Video)“), `artist` der Kanal (ohne „ - Topic“).
- `truncated: true`: Die Liste hat mehr Songs als gelesen wurden. Höchstens 500 Einträge; YouTube-Playlists liefern ihre ersten 100 Videos, Apple-Music-Playlists die Songs auf der Seite, SoundCloud-Sets nur ihre ersten ~5 Tracks (der Rest bräuchte SoundClouds interne API), Spotify-Playlists die Songs von `/v1/meta`.
- 404, wenn es die Liste nicht gibt oder sie leer ist. Antworten werden 1 Stunde gehalten.

## `POST /v1/match`

Feature `import`. `{"items": [Eintrag, …]}` mit bis zu 20 Einträgen von `/v1/import` → `{"songs": [Song | null, …]}` in derselben Reihenfolge. Jeder Eintrag wird auf Spotify gesucht: per `isrc`, wenn vorhanden, dann nach Titel und Künstler; der beste Treffer braucht denselben Titel (oder einer enthält den anderen, wie bei „Künstler - Titel (Official Video)“), einen seiner Künstler im `artist` oder Titel des Eintrags, und eine passende Dauer zählt extra (Texte verglichen wie in [SOURCE-API.de.md](SOURCE-API.de.md), Abschnitt 7). Ein Spotify-`link` wird direkt genommen. `null`: Nichts passt gut genug oder Spotify ist gescheitert. Treffer werden 7 Tage gehalten, Fehlschläge 1 Tag. Ein Player schickt eine lange Liste in Stücken zu 20 Einträgen.

## `GET /v1/resolve?link=…`

Externe Kennungen zu einem Spotify-Song, damit der Player ihn mit `lookup` in seinen Quellen findet (Titel, Künstler, Dauer und ISRC).

```json
{ "id": "b3Blbi5zcG90aWZ5…", "link": "https://open.spotify.com/track/…", "isrc": "GBARL9300135", "deezer": "https://www.deezer.com/track/…" }
```

`isrc` und `deezer` fehlen, wenn Deezer den Song nicht findet.

## `GET /v1/lyrics?link=…&n=…`

Nur mit dem Feature `lyrics`. Songtext eines Spotify-Tracks; ohne Spotify-Link auch `?title=…&artist=…&album=…&dur=…` (`dur` in Sekunden, `album` und `dur` optional). Das Backend fragt alle Anbieter von [Riff](https://github.com/rootscripts/riff) gleichzeitig (lrclib, Musixmatch, LyricsPlus, Apple-Music-TTML aus der AMLL-Datenbank, QQ Music, Kugou, Netease, Genius), verwirft Songs, deren Titel oder Künstler nicht passen, und sortiert den Rest: wortgenau synchron (Karaoke) vor zeilengenau vor reinem Text, innerhalb davon nach Titel, Künstler und Dauer wie Riff. Derselbe Text von zwei Anbietern steht nur einmal in der Liste.

```json
{ "provider": "lrclib", "sync": "word", "candidates": 4, "n": 0, "rtl": false,
  "lines": [{ "t": 27395, "end": 28960, "text": "I been tryna call", "words": [{ "t": 27395, "end": 27549, "text": "I " }, { "t": 27549, "end": 27740, "text": "been " }] }] }
{ "provider": "genius", "sync": "none", "candidates": 4, "n": 3, "rtl": false, "plain": "…" }
```

- Zeiten in Millisekunden. `sync`: `word` (Zeilen mit `words`; die Worttexte ergeben zusammen den Zeilentext), `line` (Zeilen ohne `words`) oder `none` (nur `plain`, keine `lines`).
- `candidates`: wie viele verschiedene Songtexte gefunden wurden; `n` (Standard 0) wählt einen davon, so kann ein Player „falscher Text, nächsten zeigen“ anbieten. `rtl`: Der Text läuft von rechts nach links (Arabisch, Hebräisch …).
- 404, wenn nichts Passendes gefunden wurde, auch bei Instrumentals.
- Das sind inoffizielle Schnittstellen der Anbieter; jede davon kann ausfallen. Musixmatch lehnt anonyme Clients zurzeit ab: Der Betreiber kann einen Nutzer-Token der Musixmatch-Desktop-App als `MUSIXMATCH_TOKEN` setzen.

## Zwischenspeicher

Das Backend hält Antworten für alle seine Nutzer: Suche 1 Stunde, Metadaten 3 Tage (Playlists 1 Stunde), resolve 7 Tage (ohne ISRC 1 Stunde), Songtexte 7 Tage (nichts gefunden: 1 Tag; die sortierte Liste, `n` kostet also nichts). Die Antworten haben ein passendes `Cache-Control`. Die Player speichern Metadaten und resolve-Antworten zusätzlich pro Song und lösen die nächsten 3 Songs der Warteschlange vorab auf.

## Konten

Nur wenn `features` `accounts` enthält (das Backend hat eine Datenbank). Angemeldet wird mit einem 6-stelligen Code per Mail, Passwörter gibt es nicht. Weitere Anmeldewege (Discord, Google) können folgen.

**`POST /v1/auth/email/start`** `{"email": "…"}` → `{"ok": true}`. Schickt einen Code, der 10 Minuten gilt. Die Antwort ist gleich, ob es ein Konto gibt oder nicht. Höchstens 5 Mails pro Adresse und Stunde (danach 429).

**`POST /v1/auth/email/verify`** `{"email": "…", "code": "123456", "device": "Firefox unter Windows"}` → `{"token": "…", "user": {"id": "…", "email": "…"}}`. Legt beim ersten Mal das Konto an. Ein Code gilt einmal; nach 5 falschen Versuchen braucht es einen neuen (400 `invalid code`).

Alles Folgende braucht `Authorization: Bearer <token>` (sonst 401). Das Backend speichert nur einen Hash des Tokens. Eine Sitzung endet nach einem Jahr ohne Nutzung.

- `POST /v1/auth/logout`: beendet diese Sitzung.
- `GET /v1/me` → `{"id", "email", "created"}`
- `DELETE /v1/me` `{"code": "…"}`: löscht das Konto mit allen Daten. Braucht einen frischen Code: vorher `POST /v1/auth/email/start` mit der Adresse des Kontos.
- `GET /v1/sessions` → `[{"id", "device", "created", "seen", "current"}]`, `DELETE /v1/sessions/{id}` meldet ein Gerät ab.
- `GET /v1/export` → `{"user": {…}, "records": [ … ], "sources": [ … ]}`: alle Daten des Kontos.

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
| `settings` | Name der Einstellung | ihr Wert; ein eigenes Equalizer-Preset ist `eqPreset:<Name>` → `{"name", "eq": [10 Verstärkungen in dB]}` |

Ein gelöschter Datensatz ist `{"collection", "id", "updated", "deleted": true}` ohne `data`.

**`POST /v1/sync`** `{"changes": [Datensatz, …]}` → `{"seq": 42, "applied": 3}`. Höchstens 500 Änderungen und 1,5 MB pro Aufruf (sonst 400 bzw. 413). Pro Datensatz gewinnt die Änderung mit dem größeren `updated`, ältere werden ignoriert (`applied` zählt die übernommenen). Ein `updated` mehr als einen Tag in der Zukunft wird auf einen Tag gekürzt. Das Backend behält die neuesten 2000 Verlaufseinträge und höchstens 50.000 Datensätze pro Konto.

**`GET /v1/sync?since=<seq>`** → `{"seq": 42, "more": false, "changes": [Datensatz, …]}`: alle nach `seq` geänderten Datensätze, älteste zuerst, höchstens 500. Bei `more: true` mit dem zurückgegebenen `seq` erneut fragen. Der Player merkt sich das letzte `seq`; `since=0` holt alles.

So synchronisiert ein Player: Bei der Anmeldung schickt er seine ganze Bibliothek (gelöscht wird nichts, wie beim Import einer Bibliotheksdatei) und holt dann alles. Danach schickt er jede Änderung sofort und holt mit `since` beim Start und alle paar Minuten.

## Feste Adressen für gehostete Quellen

Nur mit Konten. Ein Player, der eine Quelle auf dem Gerät des Nutzers betreibt und über einen Tunnel teilt, dessen Adresse sich bei jedem Start ändert (Cloudflare Quick Tunnel), meldet die aktuelle Adresse; die Quelle behält dann die feste Adresse `<index>/user/<Konto-ID>/<Quellen-ID>/`. Das Backend ist nur ein Verzeichnis: Audio- und API-Verkehr gehen direkt an den Tunnel. `<index>` ist die Einstellung `SOURCE_INDEX_URL` (`https://source.muzic.stream` beim MuzicStream Hub), sonst die eigene Adresse des Backends.

- **`PUT /v1/source-index/{id}`** `{"url": "https://….trycloudflare.com"}` → `{"url": "<feste Adresse>"}`. Die `id` wählt der Player, 6–32 Buchstaben und Ziffern, je Gerät und Quelle verschieden. Nur Quick-Tunnel-Adressen werden angenommen. Der Player wiederholt die Meldung alle 5 Minuten, solange die Quelle läuft; eine Meldung, die älter als 15 Minuten ist, gilt als offline.
- **`DELETE /v1/source-index/{id}`**: die Quelle ist offline.
- **`<feste Adresse><Pfad>`** (jede Methode) → `307` zu `<Tunnel-Adresse><Pfad>` mit derselben Query, oder `503 {"error": "the source is offline"}`. Ein 307 behält Methode und Body; Preflights beantwortet das Verzeichnis selbst. Browser und HTTP-Bibliotheken lassen den `Authorization`-Header weg, wenn ein Redirect auf einen anderen Host führt. Für Quellen mit Passwort schlagen Player die Tunnel-Adresse deshalb zuerst nach: Sie laden `muzic.json` unter der festen Adresse (ohne Passwort) und nutzen die Adresse, zu der der Redirect geführt hat.
