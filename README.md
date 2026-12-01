# MuzicStream

Privater, werbefreier Web-Player für YouTube Music. Läuft komplett als ein Cloudflare Worker:

- `public/` – Oberfläche (HTML/CSS/JS, kein Build-Schritt), Design im Stil von s.to in Rot
- `src/index.js` – Worker: liefert die Oberfläche aus und stellt `/api/*` bereit
- `src/yt.js` – spricht mit der internen YouTube-Music-API (InnerTube) und wandelt die Antworten in einfache Listen um

Keine Accounts: Favoriten, gespeicherte Alben/Playlists, Verlauf und Warteschlange liegen nur im `localStorage` des Browsers.

## API

| Endpunkt | Zweck |
|---|---|
| `/api/home` | Startseite + Charts |
| `/api/search?q=` | Suche, gruppiert nach Songs/Künstler/Alben/Playlists/Videos |
| `/api/suggest?q=` | Suchvorschläge |
| `/api/browse?id=` | Album, Playlist, Künstler, `FEmusic_charts`, `FEmusic_new_releases` |
| `/api/next?id=` | Radio/„Als Nächstes“ zu einem Song |
| `/api/stream?id=` | Audio (AAC), vom Worker durchgereicht, mit Range-Support |
| `/api/debug` | Zeigt, welche YouTube-Clients von der Worker-IP aus funktionieren |

## Lokal starten

```powershell
cd main
npm install
npm run dev
```

Dann <http://localhost:8787> öffnen.

## Deploy

Der Worker wird über **Cloudflare Workers Builds** direkt aus diesem Repo gebaut: Jeder Push auf `main` deployt automatisch nach <https://muzic.pelmeni.cc>.

Einmalig einrichten: Cloudflare-Dashboard → Workers & Pages → Create → **Import a repository** → `eierman324/MuzicStream` wählen. Build-Befehl leer lassen, Deploy-Befehl `npx wrangler deploy`, Root-Verzeichnis `/`. Den Worker-Namen `muzicstream` aus der `wrangler.toml` übernehmen.

Manuell geht es auch:

```powershell
npx wrangler login
npx wrangler deploy
```

Danach `https://muzic.pelmeni.cc/api/debug` aufrufen (siehe unten).

### Domains

- Aktuell: `muzic.pelmeni.cc` (in `wrangler.toml` unter `routes`)
- Später: `muzicstream.cc` und `mzic.cc` als Zonen anlegen und in `routes` ergänzen
- Zugriffsschutz: Cloudflare Zero Trust → Access → Applications → Self-hosted-App für die Domain(s)

Hinweis: Die Cache API (für schnellere Antworten) greift nur auf eigenen Domains, nicht auf `workers.dev`.

## Bekannte Grenze: Audio-Streams

YouTube verlangt für viele Clients inzwischen ein „PO-Token“ (Bot-Schutz). Stand Dezember 2026:

- **ANDROID_VR** liefert vollständige Streams ohne Token, wird aber von manchen IPs mit „Melde dich an, damit wir sehen, dass du kein Bot bist“ abgewiesen.
- **IOS** funktioniert fast immer, liefert ohne Token aber nur das erste ~1 MB. Der Song bricht dann nach etwa einer Minute ab, und der Player springt zum nächsten.

Ob die Cloudflare-IP durchkommt, zeigt `/api/debug`: Steht bei einem Client `"fullStreamWorks": true`, funktioniert die Wiedergabe vollständig.

Suche, Startseite, Alben, Playlists und Künstlerseiten sind davon nicht betroffen.
