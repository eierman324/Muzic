**English** | [Deutsch](README.de.md)

# Source “Musopen”

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/musopen)

About 1,000 studio recordings of classical music by the non-profit Musopen, many as FLAC. They live on Wikimedia Commons (category “Musopen”). Runs as a **Cloudflare Worker** or locally.

The code is almost the same as for [Wikimedia Commons](../commons/), just filtered to the Musopen category and with its own home page (“From the Musopen archive”).

- **License:** public domain or CC0 only, same filter as Commons
- **Features:** search, home page, matching (`lookup`)

## Run it yourself

### With one click

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/musopen)

The button copies this folder into a GitHub repo of your own and publishes it as a Worker in your Cloudflare account. The free plan is enough (100,000 requests per day). On the first build Cloudflare installs Rust, which takes a few minutes. Then add the address (`https://muzic-musopen.<account>.workers.dev`) in MuzicStream under “Sources”.

### By hand

Needs [Rust](https://rustup.rs) and Node.

```bash
cd sources/musopen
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

`[env.eierman]` in `wrangler.toml` is the public instance at `source.muzic.stream/musopen`. The GitHub Action [`sources.yml`](../../.github/workflows/sources.yml) publishes it on every push to `main` (secrets `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID`).

## Code

The whole source is in [`musopen.rs`](./musopen.rs), laid out like every source here (see [overview](../README.md#how-a-source-is-built)). Tests: `cargo test`.
