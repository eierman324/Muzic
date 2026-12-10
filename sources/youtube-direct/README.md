**English** | [Deutsch](README.de.md)

# Source “YouTube Music”

The YouTube Music catalog (search, home page, albums, artists, playlists, radio, matching), with the audio URLs **straight from YouTube's player API**: no yt-dlp, Python or bgutil to install. All the code is in [`youtube-direct.rs`](youtube-direct.rs).

## How it gets the audio

The source asks `youtubei/v1/player` as the visionOS, Android VR and TV embed clients. They hand out unciphered audio URLs without a PO token. Before using a URL, the source checks that googlevideo actually serves it, and otherwise tries the next client. The approach is ported from [Riff](https://github.com/rootscripts/riff) (MIT, see [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md)).

It depends on YouTube still accepting these clients.

## Why a server of its own?

YouTube binds stream URLs to the IP that requested them and often refuses data-center IPs. So the audio is proxied through this source, and it doesn't run on Cloudflare. It runs best on a normal home internet connection (about 130 kbit/s per listener).

## Start

Easiest: “Host sources” in the MuzicStream desktop app. By hand, with [Rust](https://rustup.rs):

```bash
cargo run --release   # port 8081
```

Then put an HTTPS proxy in front and add the address in MuzicStream under “Sources”.

## Settings

As environment variables:

| Variable | Meaning |
|---|---|
| `SOURCE_NAME` | Display name (default: “YouTube Music”) |
| `SOURCE_SHORT` | Short name for the badge in song lists, max. 6 characters (default: “YTM”) |
| `SOURCE_PASSWORD` | Password for the source (empty = open) |
| `PUBLIC_URL` | Public address, if the proxy headers are wrong |
| `SIGNING_SECRET` | Fixed key for signed audio links (otherwise a new one on every start) |
| `SOURCE_CONTACT` | Link to legal notice/contact |
| `PORT` | Port (default: 8081) |

## Diagnosis

`/health` shows uptime and stream stats, including which client served the last URL (`lastClient`) and the last error.

## Legal

Using YouTube content through third-party clients violates YouTube's terms of service. Whoever runs this source does so at their own risk.
