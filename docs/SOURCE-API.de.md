[English](SOURCE-API.md) | **Deutsch**

# MuzicStream Source API – Version 1

Dieses Dokument beschreibt, wie eine **Quelle** für MuzicStream aussehen muss. Die Website (der Player) bringt selbst keine Musik mit. Nutzer fügen Quellen per URL hinzu, MuzicStream fragt sie ab, führt die Ergebnisse zusammen und spielt die Audiodateien direkt von der Quelle ab.

**Jede Quelle wird von ihrem Betreiber gehostet. Der Betreiber ist allein für die Inhalte verantwortlich, die seine Quelle ausliefert.**

Die Schlüsselwörter MUSS, SOLL und KANN sind wie in RFC 2119 gemeint.

---

## 1. Grundregeln

| Regel | |
|---|---|
| Transport | Die Quelle MUSS über **HTTPS** erreichbar sein. `http://` wird vom Player abgelehnt (Browser blockieren gemischte Inhalte). |
| CORS | Jede Antwort MUSS `Access-Control-Allow-Origin: *` senden. `OPTIONS`-Anfragen (Preflight) MÜSSEN mit `204` beantwortet werden und `Access-Control-Allow-Headers: Authorization, Content-Type` sowie `Access-Control-Allow-Methods: GET, POST, OPTIONS` enthalten. |
| Format | Anfragen und Antworten sind JSON in UTF-8 (`Content-Type: application/json`). |
| Basis-URL | Alle Pfade sind relativ zur Basis-URL, die der Nutzer einträgt, z. B. `https://music.example.org/` oder `https://example.org/muzic/`. |
| IDs | IDs sind frei wählbare Strings der Quelle. Der Player setzt sie URL-kodiert in Pfade ein (`encodeURIComponent`). |
| Fehler | Bei Fehlern einen passenden HTTP-Status und `{"error": "Beschreibung"}` senden. |
| Zeit | Dauern in **Sekunden** (Zahl), Zeitpunkte als Unix-Zeit in Sekunden. |

---

## 2. Manifest: `GET /muzic.json`

Pflicht. Ohne Passwort abrufbar. Damit erkennt der Player die Quelle.

```json
{
  "muzic": 1,
  "name": "Meine Quelle",
  "short": "MQ",
  "description": "Kurze Beschreibung, wird im Player angezeigt",
  "auth": "none",
  "features": ["search", "home", "album", "artist", "playlist", "radio", "suggest", "lookup"],
  "formats": [{ "codec": "aac", "bitrate": 128 }],
  "contact": "https://example.org/impressum"
}
```

| Feld | Pflicht | Bedeutung |
|---|---|---|
| `muzic` | ja | Version dieses Standards, aktuell `1` |
| `name` | ja | Anzeigename |
| `short` | nein | Kurzname (max. 6 Zeichen) für das Kennzeichen in Songlisten. Fehlt er, bildet der Player ihn aus dem Namen. |
| `description` | nein | Kurztext |
| `auth` | ja | `"none"` oder `"password"` (siehe Abschnitt 6) |
| `features` | ja | Welche optionalen Endpunkte die Quelle anbietet. `search` ist Pflicht für Quellen, die abspielen. |
| `play` | nein | `false`: Die Quelle liefert nur Daten (einen Katalog, Songtexte, eine Startseite) und spielt selbst nichts ab, siehe Abschnitt 4. Standard `true`. |
| `importFile` | nein | `{ "label", "help"?, "hint"? }`: Die Playlists der Quelle gibt es als CSV-Dateien eines anderen Dienstes. Der Player nimmt `label` (z. B. „Import von X“) ins „+“-Menü der Playlists auf, solange die Quelle aktiv ist. `help` (https) ist die Seite, auf der man die Dateien bekommt, `hint` ein kurzer Hinweis für den Dialog. Die Songs entstehen allein aus der CSV; Cover und Fundstellen werden nur für die Songs auf dem Bildschirm per `lookup` geholt. |
| `formats` | nein | Typische Audioformate (Info für den Nutzer) |
| `contact` | SOLL | Impressum / Kontakt des Betreibers |

---

## 3. Objekte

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
Pflicht: `id`, `type`, `title`, `artists` (mind. ein Eintrag mit `name`), `duration`.
Optional: `album`, `cover`, `explicit`, `isrc`, `ytId`, `license`, `origin`. Die optionalen IDs machen den Abgleich zwischen Quellen genauer (Abschnitt 7). `license` nennt die Lizenz des Titels als Kurzform (z. B. `"PD"`, `"CC0"`), `origin` verlinkt die Seite des Titels beim Katalog, aus dem er stammt.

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
{ "id": "p1", "type": "playlist", "title": "French House", "subtitle": "50 Titel", "cover": "https://…" }
```

### Section
Für Start- und Künstlerseiten.
```json
{ "title": "Neu erschienen", "items": [ /* Track | Album | Artist | Playlist */ ] }
```

### Format
```json
{ "codec": "aac", "bitrate": 128, "mime": "audio/mp4" }
```
`codec` ist einer von `aac`, `opus`, `vorbis`, `mp3`, `flac`, `alac`. `bitrate` in kbit/s (bei verlustfreien Formaten die durchschnittliche Bitrate oder `null`).

---

## 4. Pflicht-Endpunkte

Für Quellen, die abspielen. Eine Quelle mit `"play": false` bietet weder `/track` noch `/stream` an, und `/search` nur mit dem Feature `search`. Ihre Songs spielt der Player über die abspielenden Quellen ab, die er per `lookup` findet (Abschnitt 5).

### `GET /search?q={text}`
```json
{ "tracks": [Track], "albums": [Album], "artists": [Artist], "playlists": [Playlist] }
```
Alle Listen dürfen leer sein. Empfehlung: höchstens 30 Tracks.

### `GET /track/{id}`
```json
{ "track": Track, "formats": [Format] }
```
`formats` nennt alle Qualitäten, die `/stream` liefern kann, beste zuerst.

### `POST /stream/{id}`
Body (optional): `{ "format": 0 }` – Index aus `formats` von `/track/{id}`. Ohne Angabe die beste Qualität.

```json
{ "url": "https://…/audio/abc123?exp=…&sig=…", "mime": "audio/mp4", "codec": "aac", "bitrate": 128, "expires": 1767225600 }
```

Die Audio-URL MUSS:
- über **HTTPS** erreichbar sein,
- **ohne zusätzliche Header** funktionieren (der Browser lädt sie über ein `<audio>`-Element). Bei Quellen mit Passwort heißt das: die URL ist kurzlebig signiert,
- **Range-Anfragen** unterstützen (`Accept-Ranges: bytes`, Antwort `206`), sonst kann man nicht spulen,
- CORS-Header senden (der Player misst damit im Modus „Schnellste Quelle“, wer zuerst Daten liefert).

Optional: `"exclusive": true` sagt, dass von der Quelle immer nur ein Stream gleichzeitig laufen kann (z. B. eine Quelle, die eine Desktop-App in Echtzeit aufnimmt). Der Player schaltet dann für diesen Song Überblenden und Tempo aus, öffnet also nie einen zweiten Stream und spielt in Echtzeit.

Optional: `"events": "https://…"` ist eine URL mit [Server-Sent Events](https://developer.mozilla.org/de/docs/Web/API/Server-sent_events) (signiert wie die Audio-URL, mit CORS), solange der Song läuft. Die Daten jedes Ereignisses sind JSON: `{"type": "pause"}`, `{"type": "play"}`, `{"type": "next"}` oder `{"type": "seek", "position": 42.5}` (Sekunden). `{"type": "taken"}` heißt, ein anderer Player hat in dieser Quelle einen Song gestartet und dieser Stream ist zu Ende: Der Player pausiert ohne Fehler und fragt neu an, wenn man Play drückt. Der Player macht dasselbe, so lässt sich ein Song woanders steuern, z. B. in der App, die eine Quelle aufnimmt. Startet ein anderer Song, schließt der Player die Verbindung. Eine Quelle darf jede Antwort beenden (Cloudflare Quick Tunnels geben keinen offenen Stream weiter); der Player verbindet sich dann wie Browser mit `Last-Event-ID` neu, damit die Quelle Verpasstes nachliefern kann.

---

## 5. Optionale Endpunkte

Nur anbieten, wenn das entsprechende Feature im Manifest steht.

| Feature | Endpunkt | Antwort |
|---|---|---|
| `home` | `GET /home` | `{ "sections": [Section] }` |
| `suggest` | `GET /suggest?q={text}` | `{ "suggestions": ["…"] }` |
| `album` | `GET /album/{id}` | `{ "album": Album, "tracks": [Track] }` |
| `artist` | `GET /artist/{id}` | `{ "artist": Artist, "sections": [Section] }` |
| `playlist` | `GET /playlist/{id}` | `{ "playlist": Playlist, "tracks": [Track] }` |
| `radio` | `GET /radio/{trackId}` | `{ "tracks": [Track] }` – ähnliche Songs für „Als Nächstes“ |
| `lookup` | `POST /lookup` | siehe unten |
| `lyrics` | `GET /lyrics?…` | siehe unten |
| `import` | `GET /import?link={link}` | siehe unten |

### `POST /lookup`
Prüft für mehrere Songs auf einmal, ob die Quelle sie hat. Der Player nutzt das für Favoriten und Verlauf (Songs, die keine aktive Quelle hat, werden ausgegraut). Ohne `lookup` fällt der Player auf `/search` zurück, was langsamer ist.

```json
{ "tracks": [ { "title": "Around the World", "artists": ["Daft Punk"], "duration": 429, "isrc": "…", "ytId": "…", "link": "https://open.spotify.com/track/…" } ] }
```
`link` ist der normalisierte Link des Songs (docs/SONG-FORMAT.de.md). Eine Quelle, deren Katalog der hinter diesem Link ist, kann allein daraus antworten und die übrigen Felder zurückgeben. `"wantCover": true` fragt zusätzlich nach dem `cover` des Songs: Der Player setzt es für Songs auf dem Bildschirm, die noch keins haben, die Quelle darf dafür also eine Anfrage aufwenden.

Höchstens 25 Einträge pro Anfrage. Antwort in gleicher Reihenfolge, `null` für „nicht vorhanden“:
```json
{ "results": [ Track, null ] }
```
Die Quelle MUSS dabei die Abgleich-Regeln aus Abschnitt 7 anwenden.

### `GET /lyrics?title=…&artist=…&album=…&dur=…&isrc=…&link=…&n=…`
Songtext eines Songs. `title` und `artist` (der erste Künstler) kommen immer, der Rest, wenn bekannt: `dur` in Sekunden, `link` der normalisierte Link des Songs.

```json
{ "provider": "Example", "sync": "word", "candidates": 4, "n": 0, "rtl": false,
  "lines": [{ "t": 27395, "end": 28960, "text": "I been tryna call", "words": [{ "t": 27395, "end": 27549, "text": "I " }, { "t": 27549, "end": 27740, "text": "been " }] }] }
{ "provider": "Example", "sync": "none", "candidates": 4, "n": 3, "rtl": false, "plain": "…" }
```

- Zeiten in Millisekunden. `sync`: `word` (Zeilen mit `words`; die Wörter ergeben zusammen den Zeilentext), `line` (Zeilen ohne `words`) oder `none` (nur `plain`, keine `lines`).
- `provider`: woher der Text kommt, wird im Player angezeigt. `candidates`: wie viele verschiedene Texte die Quelle für den Song hat; `n` (Standard 0) wählt einen davon, so kann der Player „Falscher Text, nächsten zeigen“ anbieten. `rtl`: Der Text läuft von rechts nach links.
- 404, wenn die Quelle keinen Text für den Song hat, auch bei Instrumentals.

### `GET /import?link={link}`
Die Songs hinter einem Link, den die Quelle versteht: eine Playlist, ein Album oder ein Song, aus dem eigenen Katalog oder von einem anderen Dienst.

```json
{ "title": "Road Trip", "cover": "https://…", "tracks": [Track], "truncated": false }
```

404, wenn die Quelle den Link nicht versteht. `truncated`: Die Quelle hat eine lange Liste gekürzt. Der Player fragt alle Quellen mit `import` und nimmt die Antwort der am höchsten eingestuften.

---

## 6. Passwort

Bei `"auth": "password"` schickt der Player bei **allen Anfragen außer `/muzic.json`** den Header

```
Authorization: Bearer <passwort>
```

Falsches oder fehlendes Passwort: `401` mit `{"error": "…"}`.

Weil ein `<audio>`-Element keine Header senden kann, MUSS die von `/stream` gelieferte Audio-URL selbst berechtigt sein, z. B. mit einer HMAC-Signatur und Ablaufzeit in der Query (`?exp=…&sig=…`). Empfohlene Gültigkeit: 10 Minuten bis 6 Stunden.

---

## 7. Abgleich: „Ist das derselbe Song?“

MuzicStream führt Ergebnisse mehrerer Quellen zusammen und zeigt doppelte Songs nur einmal. Zwei Tracks gelten als gleich, wenn:

1. **beide eine `isrc` haben** → gleich, wenn die ISRC gleich ist (sonst verschieden). Sonst:
2. **beide eine `ytId` haben** → gleich, wenn die ID gleich ist. Sonst:
3. **Titel, Hauptkünstler und Dauer** passen:
   - `norm(titel)` ist gleich,
   - `norm(artists[0].name)` ist gleich,
   - die Dauer weicht höchstens **3 Sekunden** ab (fehlt eine Dauer, zählt nur Titel + Künstler).

### `norm(text)`
1. In Kleinbuchstaben umwandeln, Unicode-Normalisierung NFKD, Akzente entfernen (`é` → `e`).
2. Klammerzusätze `(…)` / `[…]` **entfernen**, wenn sie eines davon enthalten: `feat`, `ft.`, `with`, `official`, `video`, `audio`, `lyric`, `visualizer`, `hd`, `4k`, `remaster`.
3. Klammerzusätze **behalten** (nur die Klammern entfernen), wenn sie eines davon enthalten: `live`, `remix`, `mix`, `edit`, `acoustic`, `instrumental`, `version`, `sped up`, `slowed`, `cover`, `karaoke`. Damit bleiben z. B. Remix und Original getrennt. Passt ein Zusatz zu Schritt 2 **und** 3 (z. B. „Official Remix Video“), gilt Behalten. Alle anderen Klammerzusätze werden ebenfalls behalten.
4. Alles ab ` feat.`, ` ft.`, ` featuring ` außerhalb von Klammern entfernen.
5. `&` → `and`, alle Zeichen außer Buchstaben, Ziffern und Leerzeichen entfernen, mehrfache Leerzeichen zu einem zusammenfassen, trimmen.

Eine Referenz-Umsetzung steht in `web/match.js`.

---

## 8. Was der Player daraus macht (nicht normativ)

- **Rangfolge:** Der Nutzer sortiert seine Quellen per Drag & Drop. Gibt es einen Song in mehreren Quellen, nimmt der Player standardmäßig die höchste.
- **Modus „Schnellste Quelle“:** Der Player fragt alle Quellen gleichzeitig nach `/stream` und nimmt die, deren Audio-URL zuerst Daten liefert.
- **Modus „Beste Qualität“:** Der Player vergleicht `formats` (verlustfrei > hohe Bitrate) und nimmt die beste; bei Gleichstand entscheidet die Rangfolge.
- **Manuelle Wahl:** Beim Abspielen kann man die Quelle für den aktuellen Song wechseln.
- **Ausfall:** Bricht eine Quelle mitten im Song ab, versucht der Player die nächste an derselben Stelle.
- **Favoriten und Verlauf** speichert der Player selbst (im Browser) mit Titel, Künstlern, Dauer und IDs – unabhängig von der Quelle.
- **Quellen, die nicht abspielen** (`"play": false`): Ihre Suchtreffer, Seiten und Importe werden wie alle anderen gezeigt; zum Abspielen eines ihrer Songs fragt der Player die abspielenden Quellen per `lookup` (Titel, Künstler, Dauer, ISRC, Link). Listen aus Dateien (CSV, M3U) gleicht er genauso ab: zuerst per `lookup` der Quellen, die nicht abspielen, dann der abspielenden.
- **Songtexte** kommen von der am höchsten eingestuften Quelle mit `lyrics`, die den Song hat.

---

## 9. Versionierung

Neue optionale Felder und Features können ohne Versionswechsel dazukommen; Player und Quellen MÜSSEN unbekannte Felder ignorieren. Inkompatible Änderungen erhöhen `muzic` im Manifest.
