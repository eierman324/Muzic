[English](README.md) | **Deutsch**

# MuzicStream-Backend

Konten und Sync der Bibliothek für die MuzicStream-Player. API: [docs/BACKEND-API.de.md](../docs/BACKEND-API.de.md). Die offizielle Instanz ist **MuzicStream Hub** unter `https://hub.muzic.stream`.

TypeScript mit [Hono](https://hono.dev); läuft als Cloudflare Worker oder mit Bun (Docker).

## Cloudflare

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/backend)

Oder von Hand: `bun install` (oder `npm install`), dann `npx wrangler deploy`. Name und Kontakt-Link: `BACKEND_NAME` und `BACKEND_CONTACT` unter Settings > Variables.

Konten: Beim Deploy entsteht eine D1-Datenbank (Binding `DB`). Die Anmeldecodes gehen über [Resend](https://resend.com) raus: dort die eigene Domain verifizieren, dann `npx wrangler secret put RESEND_API_KEY` und `MAIL_FROM` setzen (z. B. `noreply@example.org`). Ohne Key stehen die Codes nur im Log des Workers. Einmal am Tag (Cron-Trigger) räumt das Backend abgelaufene Codes und Sitzungen weg und löscht Konten, die zwei Jahre nicht genutzt wurden, nach einer Mail 30 Tage vorher. Als Betreiber brauchst du eine Datenschutzerklärung, die das abdeckt; [unsere](https://muzic.stream/datenschutz.html) kann als Vorlage dienen.

Liederkennung (geöffnete Audiodateien in der Desktop-App): einen Anwendungsschlüssel bei [AcoustID](https://acoustid.org/new-application) holen (kostenlos für nicht-kommerzielle Nutzung), dann `npx wrangler secret put ACOUSTID_API_KEY` bzw. bei Docker die gleichnamige Umgebungsvariable setzen.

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
