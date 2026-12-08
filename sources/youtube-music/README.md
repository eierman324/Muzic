**English** | [Deutsch](README.de.md)

# Source “YouTube Music”

A complete MuzicStream source with search, home page, albums, artists, playlists, radio and matching. Metadata comes from the internal YouTube Music API, audio URLs from **yt-dlp** (with the bgutil-ytdlp-pot-provider plugin). All the code is in [`youtube-music.rs`](youtube-music.rs).

## Why a server of its own?

YouTube binds stream URLs to the IP that requested them. Requests from data centers (e.g. Cloudflare Workers) are often rejected. That's why this source isn't available for Cloudflare (on top of that, yt-dlp needs Python). The source runs most reliably on a normal home internet connection, e.g. on a home server. The audio then goes through that connection (about 130 kbit/s per listener).

## Start (Docker)

```bash
docker compose up -d --build
```

Starts two containers: `muzicstream` (port **39580**) and `muzicstream-bgutil` (helper service for yt-dlp). Then point an HTTPS proxy at port 39580 and add the address in MuzicStream under “Sources”.

## Start without Docker

Needs [Rust](https://rustup.rs), yt-dlp with the bgutil plugin and a running bgutil server.

```bash
YTDLP=/path/to/yt-dlp BGUTIL_URL=http://127.0.0.1:4416 cargo run --release   # port 8080
```

Even easier: the MuzicStream desktop app starts the source together with yt-dlp and bgutil in one click.

## Settings

As environment variables or in a `.env` next to `docker-compose.yml`:

| Variable | Meaning |
|---|---|
| `SOURCE_NAME` | Display name (default: “YouTube Music”) |
| `SOURCE_SHORT` | Short name for the badge in song lists, max. 6 characters (default: “YTM”) |
| `SOURCE_PASSWORD` | Password for the source (empty = open) |
| `PUBLIC_URL` | Public address, if the proxy headers are wrong |
| `SIGNING_SECRET` | Fixed key for signed audio links (otherwise a new one on every start) |
| `SOURCE_CONTACT` | Link to legal notice/contact |
| `YTDLP` | Path to yt-dlp (default: `yt-dlp` from PATH) |
| `BGUTIL_URL` | Address of the bgutil server (default: `http://bgutil:4416`) |
| `DATA_DIR` | Without `YTDLP`: the source downloads Deno, yt-dlp and the bgutil server into this folder on first use and starts the server itself (the desktop app sets it) |
| `AUDIO_FORMAT` | yt-dlp format (default: `140/bestaudio[ext=m4a]/bestaudio`, AAC plays in every browser) |
| `YTDLP_AUTO_UPDATE` | `0` turns off the automatic yt-dlp update at startup |

## Maintenance

YouTube changes things often. The container updates yt-dlp and the bgutil plugin on every start, so a restart is usually enough. For diagnostics:

- `/health`: uptime, yt-dlp version, stats
- `/muzic.json`: manifest following the standard

## Legal

Using YouTube content through third-party clients violates YouTube's terms of service. Whoever runs this source does so at their own risk.
