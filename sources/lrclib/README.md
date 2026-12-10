**English** | [Deutsch](README.de.md)

# Source “LRCLIB lyrics”

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/lrclib)

Synced lyrics from [LRCLIB](https://lrclib.net), an open lyrics database anyone can add to. Runs as a **Cloudflare Worker** or locally. It plays no music (`"play": false`): add it next to your other sources, and MuzicStream shows its lyrics for songs from any of them.

- **Features:** lyrics (`/lyrics`). Entries of another song or of a version more than 3 seconds longer or shorter are dropped; synced lyrics come before plain text, one entry per text (“wrong lyrics, show the next” switches between them).
- **Rights:** the lyrics belong to their authors and publishers. The source passes LRCLIB's answer through and stores nothing; answers may be cached for a day.

## Run it yourself

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/lrclib)

The button copies this folder into a GitHub repo of your own and publishes it as a Worker in your Cloudflare account (free plan is enough). By hand, with [Rust](https://rustup.rs) and Node:

```bash
cd sources/lrclib
npm install
npx wrangler login
npm run deploy
```

Locally: `cargo run --release` starts it at `http://localhost:8787`.

### Settings

| Variable | Meaning |
|---|---|
| `SOURCE_NAME`, `SOURCE_SHORT` | Display name and short name (optional) |
| `SOURCE_CONTACT` | Link to the operator's legal notice/contact |
| `SOURCE_PASSWORD` | Password (as a *secret*), empty = open |
| `LYRICS_BLOCK` | Lyrics a rights holder reported: `artist - title` entries separated by `;`. The source answers 404 for them. |

`[env.eierman]` in `wrangler.toml` is the public instance at `source.muzic.stream/lrclib`, published by [`sources.yml`](../../.github/workflows/sources.yml).

## Code

The whole source is in [`lrclib.rs`](./lrclib.rs), laid out like every source here (see [overview](../README.md#how-a-source-is-built)). Tests: `cargo test`.
