[English](BACKEND-API.md) | **Deutsch**

# MuzicStream Backend-API – Version 1 (Entwurf)

Ein **Backend** gibt den Playern Konten und die Synchronisierung der Bibliothek und erkennt geöffnete Audiodateien. Es spielt keine Musik: Suche, Metadaten, Lyrics und Wiedergabe kommen von den [Quellen](SOURCE-API.de.md). Die offizielle Instanz ist **MuzicStream Hub** unter `https://hub.muzic.stream`; jeder kann ein eigenes betreiben (siehe [`backend/`](../backend/README.de.md)).

Songs haben das Format aus [SONG-FORMAT.de.md](SONG-FORMAT.de.md).

Alle Antworten sind JSON, CORS ist offen. Fehler: `{"error": "…"}` mit Status 400 (falsche Eingabe), 401 (nicht angemeldet), 404 (nicht gefunden) oder 429 (mehr als 60 Anfragen pro Minute, siehe `Retry-After`).

---

## `GET /`

```json
{ "muzicBackend": 1, "name": "MuzicStream Hub", "version": "0.2.0", "features": ["accounts", "sync"], "contact": "https://…" }
```

`features` nennt, was das Backend anbietet: `accounts` und `sync` nur mit Datenbank (siehe unten). `contact` kann `null` sein.

## Liederkennung

Nur wenn `features` `identify` enthält.

**`POST /v1/identify`** `{"fingerprint": "AQAD…", "duration": 215}` → `{"match": {"title": "…", "artist": "…"}}` oder `{"match": null}`. `fingerprint` ist der komprimierte [Chromaprint](https://acoustid.org/chromaprint) der ersten zwei Minuten, `duration` die Länge der ganzen Datei in Sekunden. Das Backend fragt [AcoustID](https://acoustid.org) mit seinem eigenen Schlüssel und speichert nichts. Ohne Schlüssel: 501.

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
