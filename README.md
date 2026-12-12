**English** | [Deutsch](README.de.md)

# MuzicStream

Community: [Discord](https://discord.muzic.stream) · Website: https://muzic.stream

An ad-free music player in the browser that **brings no music of its own**. The songs come from **sources** that everyone adds themselves – their own or other people's. Each source is hosted by its operator, who is responsible for its content.

To get started, MuzicStream suggests three public sources of its own ([`commons`](sources/commons/), [`musopen`](sources/musopen/), [`audius`](sources/audius/)): Wikimedia Commons and Musopen (public domain/CC0) and Audius (rights stay with the artists). They are only added with a click and are ordinary sources after that. The list lives in [`web/suggested-sources.json`](web/suggested-sources.json).

- **Several sources at once:** search results are merged, duplicate songs are shown only once.
- **Ranking by drag & drop:** you decide which source is preferred.
- **Three playback modes:** ranking, fastest source or best audio quality. While playing you can also switch the source manually.
- **Library independent of sources:** favorite songs and history are kept. Songs no active source has are greyed out.
- **No accounts:** sources, favorites and history live only in the browser (`localStorage`).
- **English and German:** website and desktop app follow the system language and can be switched anytime.

## Repository layout

| Folder | Contents |
|---|---|
| [`web/`](web/) | The website (static, no build step). Published via GitHub Pages at https://muzic.stream. |
| [`docs/SOURCE-API.md`](docs/SOURCE-API.md) | **The standard:** what a source has to look like |
| [`sources/`](sources/) | Ready-made sources for self-hosting and a guide to creating your own. Each source is a single Rust file, all built the same way. |
| [`desktop/`](desktop/) | The desktop app (Rust); it can also start the sources from `sources/` with one click |
| [`backend/`](backend/) | The backend (TypeScript): accounts and sync of the library. API: [`docs/BACKEND-API.md`](docs/BACKEND-API.md). |

## Find sources

Others publish theirs on GitHub:

- [Source lists](https://github.com/topics/muzicstream-source-lists) (topic `muzicstream-source-lists`): add them in the desktop app under "Host sources".
- [Sources](https://github.com/topics/muzicstream-sources) (topic `muzicstream-sources`)

Third-party sources are the responsibility of their authors; only use ones you trust.

## Your own source with one click

These sources run as Cloudflare Workers on the free plan, without a server of your own:

| Source | |
|---|---|
| [Wikimedia Commons](sources/commons/) (public domain/CC0) | [![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/commons) |
| [Musopen](sources/musopen/) (classical music, public domain) | [![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/musopen) |
| [Audius](sources/audius/) (independent artists) | [![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/audius) |

[Your own audio files](sources/library/) need a machine of your own (Docker or the desktop app), see [`sources/`](sources/).

The Spotify metadata, the lyrics providers and the YouTube sources were removed. MuzicStream only contains sources with free or your own music; anyone can connect further sources through the open source standard.

Website, standard and sources live in one repo on purpose: when the standard changes, website and sources are updated in the same commit.

## Run the website locally

Any static web server will do, e.g.:

```powershell
cd web
python -m http.server 8100
```

Then open <http://localhost:8100> and add a source under **Sources**. For local testing, `http://localhost` sources are allowed; otherwise only HTTPS.

## Publishing

A push to `main` publishes `web/` automatically via GitHub Pages (see [`.github/workflows/pages.yml`](.github/workflows/pages.yml)). CSS and JavaScript get the commit hash as a version parameter so no cache serves old files.

## Running your own source

See [`sources/README.md`](sources/README.md).

## License

[MIT](LICENSE) – applies to the website, standard and sources in this repo.
