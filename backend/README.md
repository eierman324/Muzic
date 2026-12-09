**English** | [Deutsch](README.de.md)

# MuzicStream backend

Song search and metadata from Spotify for the MuzicStream players, accounts and sync of the library. API: [docs/BACKEND-API.md](../docs/BACKEND-API.md). The official instance is **MuzicStream Hub** at `https://hub.muzic.stream`.

TypeScript with [Hono](https://hono.dev); runs as a Cloudflare Worker or with Bun (Docker).

**Note:** the backend does not use Spotify's official API. Metadata comes from Spotify's public embed pages, search from the token of the open.spotify.com web player (code from [idonthavespotify](https://github.com/sjdonado/idonthavespotify), MIT, in [`src/vendor/`](src/vendor/)). Spotify can change or block this at any time. ISRCs come from Deezer's public API. Lyrics come from the unofficial endpoints of lrclib, Musixmatch, LyricsPlus, Apple Music (AMLL), QQ Music, Kugou, Netease and Genius, code from [Riff](https://github.com/rootscripts/riff) (MIT, `src/vendor/riff.ts`). Whoever runs a backend is responsible for it.

## Cloudflare

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/backend)

Or by hand: `bun install` (or `npm install`), then `npx wrangler deploy`. Name and contact link: `BACKEND_NAME` and `BACKEND_CONTACT` under Settings > Variables.

Accounts: the deploy creates a D1 database (binding `DB`). Login codes are sent through [Resend](https://resend.com): verify your domain there, then `npx wrangler secret put RESEND_API_KEY` and set `MAIL_FROM` (e.g. `noreply@example.org`). Without a key the codes only appear in the Worker's log. Once a day (cron trigger) the backend removes expired codes and sessions and deletes accounts unused for two years, after a notice by mail 30 days before. As operator you need a privacy policy that covers this; [ours](https://muzic.stream/datenschutz.html) can serve as a model. Songs no source finds: with `YOUTUBE_API_KEY` (a YouTube Data API v3 key from the Google Cloud Console, `npx wrangler secret put YOUTUBE_API_KEY`) the backend looks up their YouTube video, as idonthavespotify does. Lyrics (`/v1/lyrics`) need no setting; Musixmatch currently refuses anonymous clients, so its lyrics only come with `MUSIXMATCH_TOKEN` (the user token of a logged-in Musixmatch desktop app, `npx wrangler secret put MUSIXMATCH_TOKEN`). Lyrics a rights holder reported go into `LYRICS_BLOCK` as `artist - title` entries separated by `;`; the backend then answers 404 for them.

## Docker

```yaml
services:
  backend:
    image: ghcr.io/eierman324/muzic-backend:latest
    ports: ["8790:8790"]
    environment:
      BACKEND_NAME: My backend
      BACKEND_CONTACT: https://example.org/imprint
      RESEND_API_KEY: re_…
      MAIL_FROM: noreply@example.org
    volumes: ["./data:/data"]
    restart: unless-stopped
```

Accounts are stored in `/data` (SQLite), so keep the volume. Without `RESEND_API_KEY` the login codes only appear in the log.

As with sources, put HTTPS in front (reverse proxy, Cloudflare Tunnel …). Behind a proxy, it must set `X-Forwarded-For` or `X-Real-IP` for the rate limit.

## Development

```powershell
bun install
bun run dev        # Bun on http://localhost:8790
bun run dev:cf     # Workers runtime (wrangler dev)
bun test
bun run check      # TypeScript
```
