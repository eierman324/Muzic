**English** | [Deutsch](README.de.md)

# Sources for MuzicStream

This folder holds **ready-made sources to self-host**, for anyone who wants to run a source. Further down it explains how to build your own.

A source is a small web service that speaks the [MuzicStream Source API](../docs/SOURCE-API.md). The website asks it for search results, albums and so on, and plays the audio files straight from it. Which music a source offers and where it comes from is up to its operator alone, **and the operator is responsible for it**.

## Running a source

**Easiest:** in the MuzicStream desktop app, “Host sources” starts any source here with one click, no Docker, Rust or Cloudflare account needed. A switch makes it reachable on the go through a Cloudflare tunnel, a password protects it. For “My music” you pick your music folder right there.

By hand:

1. **Pick a source** (or build your own, see below)

   | Source | What's in it | Runs on | |
   |---|---|---|---|
   | [`commons/`](commons/) | Wikimedia Commons, public domain and CC0 only | Cloudflare or local | [![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/commons) |
   | [`musopen/`](musopen/) | Musopen, classical music, public domain | Cloudflare or local | [![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/musopen) |
   | [`audius/`](audius/) | Audius, current music by independent artists (not public domain) | Cloudflare or local | [![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/audius) |
   | [`library/`](library/) | Your own audio files from a folder (tags are read) | local only | |
   | [`lrclib/`](lrclib/) | Lyrics from LRCLIB for every song (plays no music, `"play": false`) | Cloudflare or local | [![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/lrclib) |

2. **Start it** (see the README in its folder)
3. **Put HTTPS in front** (included on Cloudflare). Required, otherwise the browser blocks the source. Options: a reverse proxy with Let's Encrypt (Caddy, Traefik, nginx), Cloudflare Tunnel, Pangolin, Tailscale Funnel …
4. **Add it in MuzicStream**: enter the HTTPS address under “Sources”. The website checks `/muzic.json` and shows whether everything is fine.

## How a source is built

Every source is **a single Rust file** (`<name>/<name>.rs`), and they all share the same layout:

1. `mod manifest`: profile with name, short name, description, `FEATURES`, `FORMATS`, whether it runs on Cloudflare, whether it serves a folder (`FOLDER`, see below), its own environment variables, port
2. `mod catalog`: **the only part that differs between sources:** `search`, `suggest`, `home`, `track`, `stream`, `album`, `artist`, `playlist`, `radio`, `lookup`, `lyrics`, `import`. Whatever a source can't do returns `Err(Error::unsupported())` and is left out of `FEATURES`.
3. `mod shared`: from `// ==== SHARED ====` to the end, **identical in every file:** HTTP types, CORS, router following the [standard](../docs/SOURCE-API.md), password and signed links, cache, matching (`same_track`), license filter, startup as a Cloudflare Worker (Wasm) or local server

Next to it are only the files the tools require: `Cargo.toml`/`Cargo.lock`, plus `wrangler.toml` and `package.json` for Cloudflare sources (for the deploy button). Each folder stands on its own because the deploy button copies just that one folder. That's why the shared part is in every file; `node sources/sync-shared.mjs` copies it (and the dependencies in `Cargo.toml`) from `commons/` into all the others, and CI checks this with `--check`.

From the profiles of all sources the same script writes [`sources.json`](sources.json) (the list of all sources). CI builds every source listed there and releases it (see [Releases](#releases)). The desktop app loads the newest release of every source at startup, **so a new source or version shows up in the app after its release**, without a new app.

### Sources with a folder (`FOLDER`)

If a source serves files from a folder the operator picks, it sets `FOLDER = true` in its profile and reads the folder from the `FOLDER` environment variable. The desktop app shows a folder picker for such sources and passes the folder at startup. A `FOLDER` source can't run on Cloudflare (the shared part checks this at compile time). Example: [`library/`](library/).

## Building your own source

1. Copy the `commons/` folder and rename the file and the names (`commons.rs` → `mine.rs`, in `Cargo.toml`, `wrangler.toml` and `package.json`)
2. Fill in `mod manifest` and rewrite `mod catalog` for your catalog. Don't touch the `SHARED` part.
3. Run `node sources/sync-shared.mjs`: it adds the source to `sources.json`, so CI tests and releases it and the desktop app offers it
4. `cargo run` starts it locally at `http://localhost:8787`, `cargo test` tests it
5. If it runs without a file system and subprocesses, it also works on Cloudflare (`npm run deploy`, see [`commons/`](commons/)). Otherwise set `CLOUDFLARE = false`.

A source doesn't have to be written in Rust: any web service that speaks the standard works. The checklist:

### Checklist

- [ ] `GET /muzic.json` returns `"muzic": 1`, a name and `features` (at least `search`)
- [ ] Every response has `Access-Control-Allow-Origin: *`, `OPTIONS` answers with `204`
- [ ] `GET /search?q=…`, `GET /track/{id}` and `POST /stream/{id}` work
- [ ] The audio URL from `/stream` is HTTPS, needs no headers and supports range requests (`206`)
- [ ] Tracks have `title`, `artists`, `duration`, otherwise matching with other sources fails
- [ ] Optional but recommended: send `isrc`, offer `lookup`, `contact` with a legal notice

## Quick test with curl

```bash
Q=https://your-source.example.org
curl -s $Q/muzic.json
curl -s -X OPTIONS -D - -o /dev/null $Q/search | grep -i allow-origin
curl -s "$Q/search?q=test"
curl -s -X POST $Q/stream/<id-from-search>
curl -s -o /dev/null -w "%{http_code}\n" -H "Range: bytes=0-99" "<url-from-stream>"   # expects 206
```

## Releases

Every source is also released as a standalone executable, one GitHub release per source and version (tag `<id>-v<version>`), for Windows, macOS and Linux on x86_64 and aarch64 ([workflow](../.github/workflows/source-releases.yml)). To release a new version, raise `version` in the source's `Cargo.toml`; after the merge the release is built automatically. The executable starts the source on `PORT` (and `HOST`, default all interfaces) and reads all settings from the environment.

## Source lists

The desktop app offers this repo's sources for one-click hosting (the built-in list). Other repos can offer theirs too: in the app, under "Host sources", the user adds a source list, a JSON file at an https URL:

```json
{ "name": "My sources", "repos": ["owner/repo"] }
```

Every repo listed publishes GitHub releases exactly like this repo's source releases ([workflow](../.github/workflows/source-releases.yml) as the reference): one release per source and version with the tag `<id>-v<version>` and the assets `source.json` (the manifest), `muzic-<id>-<os>-<arch>` (`.exe` on Windows; `os` is `windows`, `macos` or `linux`, `arch` is `x86_64` or `aarch64`) and `THIRD-PARTY.txt` (licenses). The app loads the newest release of each source at start; if two sources share an id, the first one wins (built-in, then the lists in order).

## Password

If not everyone should use your source, set a password (`"auth": "password"` in the manifest). The player then sends it as `Authorization: Bearer …`. The audio links must then be signed and short-lived, because an `<audio>` element can't send headers. All sources here support this (`SOURCE_PASSWORD`).
