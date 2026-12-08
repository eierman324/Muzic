**English** | [Deutsch](README.de.md)

# Source “Wikimedia Commons”

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/commons)

Music audio files from Wikimedia Commons: classical music, folk songs, historical recordings, military and brass band music. Runs as a **Cloudflare Worker** or locally.

The source queries the public MediaWiki API and, on `/stream`, returns the file's address at upload.wikimedia.org. The audio goes straight from Wikimedia to the player, never through the Worker.

- **License:** public domain or CC0 only. The source filters out everything else (CC BY, BY-SA …) and files shorter than 30 seconds. Every track has `license` (`"PD"` or `"CC0"`) and `origin` (link to the file page).
- **Features:** search, home page (“Random from the archive”), matching (`lookup`)
- **Formats:** original (often Ogg/FLAC) and Wikimedia's MP3/Ogg transcodes

## Limits

- The license status comes from the Wikimedia Commons metadata. If something is tagged wrong there, the source serves it anyway.
- Commons only finds what's in the file name or description. Many hits are CC BY and get dropped, so a search sometimes returns only a few titles.
- Wikimedia rate-limits lots of requests from one IP (`429`).

## Run it yourself

### With one click

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/commons)

The button copies this folder into a GitHub repo of your own and publishes it as a Worker in your Cloudflare account. The free plan is enough (100,000 requests per day). On the first build Cloudflare installs Rust, which takes a few minutes. Then add the address (`https://muzic-commons.<account>.workers.dev`) in MuzicStream under “Sources”.

### By hand

Needs [Rust](https://rustup.rs) and Node.

```bash
cd sources/commons
npm install
npx wrangler login
npm run deploy
```

Locally: `cargo run --release` starts the source as a normal server at `http://localhost:8787` (without Cloudflare), `npx wrangler dev` as a Worker.

### Settings

In the Cloudflare dashboard under *Settings → Variables* (or `[vars]` in `wrangler.toml`):

| Variable | Meaning |
|---|---|
| `SOURCE_NAME`, `SOURCE_SHORT` | Display name and short name (optional) |
| `SOURCE_CONTACT` | Link to the operator's legal notice/contact |
| `SOURCE_PASSWORD` | Password (as a *secret*), empty = open |

`[env.eierman]` in `wrangler.toml` is the public instance at `source.muzic.stream/wikimedia`. The GitHub Action [`sources.yml`](../../.github/workflows/sources.yml) publishes it on every push to `main` (secrets `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID`).

## Code

The whole source is in [`commons.rs`](./commons.rs), laid out like every source here (see [overview](../README.md#how-a-source-is-built)). Tests: `cargo test`.
