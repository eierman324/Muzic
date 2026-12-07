**English** | [Deutsch](README.de.md)

# Source “Audius”

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/audius)

Current music by independent artists (hip-hop, electronic, lo-fi, pop …) via the open [Audius API](https://docs.audius.org). Runs as a **Cloudflare Worker** or locally.

- **License: not public domain.** The artists keep their rights. Audius explicitly offers the API for third-party apps. The source filters out blocked and paid tracks.
- **Features:** search, home page (“Trending now”, “Discover something new”), albums, artists, matching (`lookup`)
- **Format:** MP3. The stream URL redirects to a short-lived storage address, the audio never goes through the Worker.

## Run it yourself

### With one click

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/audius)

The button copies this folder into a GitHub repo of your own and publishes it as a Worker in your Cloudflare account. The free plan is enough (100,000 requests per day). On the first build Cloudflare installs Rust, which takes a few minutes. Then add the address (`https://muzic-audius.<account>.workers.dev`) in MuzicStream under “Sources”.

### By hand

Needs [Rust](https://rustup.rs) and Node.

```bash
cd sources/audius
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

`[env.eierman]` in `wrangler.toml` is the public instance at `source.muzic.stream/audius`. The GitHub Action [`sources.yml`](../../.github/workflows/sources.yml) publishes it on every push to `main` (secrets `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID`).

## Code

The whole source is in [`audius.rs`](./audius.rs), laid out like every source here (see [overview](../README.md#how-a-source-is-built)). Tests: `cargo test`.
