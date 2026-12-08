[English](README.md) | **Deutsch**

# MuzicStream-Backend

Songsuche und Metadaten von Spotify für die MuzicStream-Player, später auch Konten und Sync. API: [docs/BACKEND-API.de.md](../docs/BACKEND-API.de.md). Die offizielle Instanz ist **MuzicStream Hub** unter `https://hub.muzic.stream`.

TypeScript mit [Hono](https://hono.dev); läuft als Cloudflare Worker oder mit Bun (Docker).

**Hinweis:** Das Backend nutzt nicht die offizielle Spotify-API. Metadaten kommen von Spotifys öffentlichen Embed-Seiten, die Suche über den Token des Web-Players von open.spotify.com (Code von [idonthavespotify](https://github.com/sjdonado/idonthavespotify), MIT, in [`src/vendor/`](src/vendor/)). Spotify kann das jederzeit ändern oder sperren. ISRCs kommen von der öffentlichen Deezer-API. Wer ein Backend betreibt, ist dafür verantwortlich.

## Cloudflare

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/backend)

Oder von Hand: `bun install` (oder `npm install`), dann `npx wrangler deploy`. Name und Kontakt-Link: `BACKEND_NAME` und `BACKEND_CONTACT` unter Settings > Variables.

## Docker

```yaml
services:
  backend:
    image: ghcr.io/eierman324/muzic-backend:latest
    ports: ["8790:8790"]
    environment:
      BACKEND_NAME: Mein Backend
      BACKEND_CONTACT: https://example.org/impressum
    restart: unless-stopped
```

Wie bei Quellen gehört HTTPS davor (Reverse Proxy, Cloudflare Tunnel …). Hinter einem Proxy muss dieser `X-Forwarded-For` oder `X-Real-IP` setzen, sonst greift das Anfragelimit für alle gemeinsam.

## Entwicklung

```powershell
bun install
bun run dev        # Bun auf http://localhost:8790
bun run dev:cf     # Workers-Laufzeit (wrangler dev)
bun test
bun run check      # TypeScript
```
