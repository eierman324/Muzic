[English](SONG-FORMAT.md) | **Deutsch**

# MuzicStream Song-Format und Bibliotheksdatei – Version 1

Wie die Player einen Song kennzeichnen, und das Dateiformat zum Exportieren und Importieren einer Bibliothek (Favoriten, gespeicherte Seiten, Playlists, Verlauf). Das MuzicStream-Backend nutzt dasselbe Format später für den Sync.

---

## 1. Song-ID

Jeder Song hat genau einen **Link** und eine daraus gebildete **ID**.

**Welcher Link** (der erste, der zutrifft):

1. Der Spotify-Link des Songs, falls bekannt: `https://open.spotify.com/track/<id>`
2. `origin` des Tracks, falls seine Quelle das mitschickt (zum Beispiel Audius, Wikimedia Commons, Musopen; siehe [SOURCE-API.de.md](SOURCE-API.de.md), Abschnitt 3)
3. `https://music.youtube.com/watch?v=<ytId>`, falls der Track eine `ytId` hat
4. Sonst die eigene Adresse der Quelle für den Track: `<Basis-URL der Quelle>track/<id, URL-kodiert>`

**Den Link vereinheitlichen** (bevor die ID gebildet wird):

- `http:` wird zu `https:`; Host in Kleinbuchstaben, ohne `www.` und `m.`
- Kein Fragment (`#…`) und kein `/` am Ende des Pfads
- Query-Parameter fallen weg, außer `v` bei `youtube.com` / `music.youtube.com`
- Spotify: `/intl-xx/` wird aus dem Pfad entfernt (`open.spotify.com/intl-de/track/X?si=…` → `open.spotify.com/track/X`)
- `youtu.be/<v>` und `www.youtube.com/watch?v=<v>` werden zu `music.youtube.com/watch?v=<v>`

**Die ID** ist der vereinheitlichte Link **ohne** `https://`, als base64url (RFC 4648 §5) ohne `=` am Ende:

```
https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC
→ b3Blbi5zcG90aWZ5LmNvbS90cmFjay80dUxVNmhNQ2pNSTc1TTFBMnRLVVFD
```

Aus der ID lässt sich der Link zurückgewinnen: dekodieren und `https://` davorsetzen.

Dieselbe Aufnahme kann trotzdem mehrere IDs haben (zum Beispiel Single- und Album-Version bei Spotify, oder eine ID pro Quelle, bevor das Backend sie verbindet). Solche Dubletten führen die Player mit den Regeln aus [SOURCE-API.de.md](SOURCE-API.de.md), Abschnitt 7 zusammen (ISRC, Titel, Künstler, Dauer).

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

Pflicht: `id`, `link`, `title`, `artists` (darf leer sein), `alts` (darf leer sein). Alles andere ist optional.

- `dur`: Dauer in Sekunden
- `alts`: wo der Song gefunden wurde, ein Eintrag pro Quelle. `src` ist die **Basis-URL der Quelle** (mit `/` am Ende), nicht die interne Quellen-Nummer des Players, denn die ist auf jedem Gerät anders. Ein Player ohne Quelle mit dieser URL ignoriert den Eintrag und findet den Song per `lookup` neu.
- `ref` (Künstler, Album, gespeicherte Seite): `<art>~<Basis-URL der Quelle>~<id>`, `art` ist `artist`, `album` oder `playlist`. Zum Zerlegen: `art` endet am ersten `~`, die URL endet am ersten `/~` danach (Basis-URLs enden immer mit `/`), der Rest ist die ID, die selbst `~` enthalten darf.
- Spotify-Seiten (über ein Backend) haben Spotifys Adresse als Basis-URL: `album~https://open.spotify.com/~6eUW0wxWtzkFdaEFsTJto6`.

---

## 3. Bibliotheksdatei

Export und Import in den Playern (Dateiendung `.json`):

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
    "songs": [ /* Song, in Playlist-Reihenfolge */ ]
  }],
  "history": [{ "song": { /* Song */ }, "at": 1765190000 }]
}
```

- Zeitpunkte sind Unix-Zeit in **Sekunden**.
- Jede Liste ist optional. Ein Player, der eine Liste nicht kennt (zum Beispiel `saved` in einem Player ohne gespeicherte Seiten), überspringt sie.
- **Der Import führt zusammen** und löscht nichts: Favoriten und Verlauf werden ergänzt (gleiche `id` zählt einmal), eine Playlist mit bekannter `uid` bekommt die fehlenden Songs, eine unbekannte `uid` wird eine neue Playlist.
