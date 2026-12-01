# MuzicStream

Privater, werbefreier Web-Player für YouTube Music. Läuft als Docker-Stack auf dem Heimserver (Ugreen-NAS, verwaltet mit Komodo) und ist über Pangolin unter `muzic.pelmeni.cc` erreichbar.

- `public/` – Oberfläche (HTML/CSS/JS, kein Build-Schritt), Design im Stil von s.to in Rot
- `server/index.js` – Node-Server: liefert die Oberfläche aus, stellt `/api/*` bereit und reicht das Audio durch
- `server/yt.js` – spricht mit der internen YouTube-Music-API (Startseite, Suche, Alben, Künstler, Radio)
- `server/ytdlp.js` – holt per **yt-dlp** die Audio-URL eines Songs
- `bgutil` (eigener Container) – erzeugt die PO-Tokens, die YouTube inzwischen verlangt

Keine Accounts: Favoriten, gespeicherte Alben/Playlists, Verlauf und Warteschlange liegen nur im `localStorage` des Browsers.

## Warum über den Heimserver?

YouTube bindet Stream-URLs an die IP, die sie angefragt hat, und verlangt für fast alle Zugänge ein PO-Token (Bot-Schutz). Cloudflare-Worker-IPs werden als Bot abgelehnt. Vom Heimanschluss aus funktioniert yt-dlp mit bgutil zuverlässig. Das Audio läuft deshalb über die Heimleitung (ca. 130 kbit/s pro Hörer).

## API

| Endpunkt | Zweck |
|---|---|
| `/api/home` | Startseite + Charts |
| `/api/search?q=` | Suche, gruppiert nach Songs/Künstler/Alben/Playlists/Videos |
| `/api/suggest?q=` | Suchvorschläge |
| `/api/browse?id=` | Album, Playlist, Künstler, `FEmusic_charts`, `FEmusic_new_releases` |
| `/api/next?id=` | Radio/„Als Nächstes“ zu einem Song |
| `/api/stream?id=` | Audio (AAC) mit Range-Support |
| `/api/health` | Laufzeit, yt-dlp-Version, Statistik (für die spätere Statusseite) |
| `/api/check?id=` | Holt einen Song frisch und prüft, ob der Stream vollständig lädt |

## Betrieb

Der Stack `muzicstream` in Komodo baut das Image direkt aus diesem Repo (`docker-compose.yml`, Build aktiviert). Port auf dem NAS: **39580**.

**Wenn etwas kaputt geht:** Stack in Komodo neu starten. Beim Start aktualisiert der Container yt-dlp und das bgutil-Plugin automatisch (abschaltbar mit `YTDLP_AUTO_UPDATE=0`). Der bgutil-Container zieht mit `latest` ebenfalls die neueste Version, wenn er neu gepullt wird.

Danach `/api/check` aufrufen: `"ok": true` heißt, die Wiedergabe funktioniert.

## Lokal starten

Braucht Node 22 und yt-dlp im `PATH` (ohne bgutil klappt es oft trotzdem):

```powershell
npm start
```

Dann <http://localhost:8080> öffnen.
