[English](README.md) | **Deutsch**

# MuzicStream-Backend

Songsuche und Metadaten von Spotify für die MuzicStream-Player, Konten und Sync der Bibliothek. API: [docs/BACKEND-API.de.md](../docs/BACKEND-API.de.md). Die offizielle Instanz ist **MuzicStream Hub** unter `https://hub.muzic.stream`.

TypeScript mit [Hono](https://hono.dev); läuft als Cloudflare Worker oder mit Bun (Docker).

**Hinweis:** Das Backend nutzt nicht die offizielle Spotify-API. Metadaten kommen von Spotifys öffentlichen Embed-Seiten, die Suche über den Token des Web-Players von open.spotify.com (Code von [idonthavespotify](https://github.com/sjdonado/idonthavespotify), MIT, in [`src/vendor/`](src/vendor/)). Spotify kann das jederzeit ändern oder sperren. ISRCs kommen von der öffentlichen Deezer-API. Songtexte kommen von inoffiziellen Schnittstellen von lrclib, Musixmatch, LyricsPlus, Apple Music (AMLL), QQ Music, Kugou, Netease und Genius, Code von [Riff](https://github.com/rootscripts/riff) (MIT, `src/vendor/riff.ts`). Wer ein Backend betreibt, ist dafür verantwortlich.

## Cloudflare

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/backend)

Oder von Hand: `bun install` (oder `npm install`), dann `npx wrangler deploy`. Name und Kontakt-Link: `BACKEND_NAME` und `BACKEND_CONTACT` unter Settings > Variables.

Konten: Beim Deploy entsteht eine D1-Datenbank (Binding `DB`). Die Anmeldecodes gehen über [Resend](https://resend.com) raus: dort die eigene Domain verifizieren, dann `npx wrangler secret put RESEND_API_KEY` und `MAIL_FROM` setzen (z. B. `noreply@example.org`). Ohne Key stehen die Codes nur im Log des Workers. Einmal am Tag (Cron-Trigger) räumt das Backend abgelaufene Codes und Sitzungen weg und löscht Konten, die zwei Jahre nicht genutzt wurden, nach einer Mail 30 Tage vorher. Als Betreiber brauchst du eine Datenschutzerklärung, die das abdeckt; [unsere](https://muzic.stream/datenschutz.html) kann als Vorlage dienen. Songs, die keine Quelle findet: Mit `YOUTUBE_API_KEY` (ein Schlüssel für die YouTube Data API v3 aus der Google Cloud Console, `npx wrangler secret put YOUTUBE_API_KEY`) sucht das Backend ihr YouTube-Video, so wie idonthavespotify. Songtexte (`/v1/lyrics`) brauchen keine Einstellung; Musixmatch lehnt anonyme Clients zurzeit ab, seine Texte kommen deshalb nur mit `MUSIXMATCH_TOKEN` (der Nutzer-Token einer angemeldeten Musixmatch-Desktop-App, `npx wrangler secret put MUSIXMATCH_TOKEN`). Songtexte, die ein Rechteinhaber gemeldet hat, kommen in `LYRICS_BLOCK` als Einträge `Künstler - Titel`, getrennt mit `;`; das Backend antwortet dafür dann mit 404.

## Docker

```yaml
services:
  backend:
    image: ghcr.io/eierman324/muzic-backend:latest
    ports: ["8790:8790"]
    environment:
      BACKEND_NAME: Mein Backend
      BACKEND_CONTACT: https://example.org/impressum
      RESEND_API_KEY: re_…
      MAIL_FROM: noreply@example.org
    volumes: ["./data:/data"]
    restart: unless-stopped
```

Konten liegen in `/data` (SQLite), das Volume also behalten. Ohne `RESEND_API_KEY` stehen die Anmeldecodes nur im Log.

Wie bei Quellen gehört HTTPS davor (Reverse Proxy, Cloudflare Tunnel …). Hinter einem Proxy muss dieser `X-Forwarded-For` oder `X-Real-IP` setzen, sonst greift das Anfragelimit für alle gemeinsam.

## Entwicklung

```powershell
bun install
bun run dev        # Bun auf http://localhost:8790
bun run dev:cf     # Workers-Laufzeit (wrangler dev)
bun test
bun run check      # TypeScript
```
