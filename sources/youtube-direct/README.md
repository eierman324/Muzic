**English** | [Deutsch](README.de.md)

# Source “YouTube Music (direct)”

The same catalog as [`youtube-music/`](../youtube-music/) (search, home page, albums, artists, playlists, radio, matching), but the audio URLs come **straight from YouTube's player API**, without yt-dlp, Python or bgutil. All the code is in [`youtube-direct.rs`](youtube-direct.rs).

## How it gets the audio

The source asks `youtubei/v1/player` as the visionOS, Android VR and TV embed clients. They hand out unciphered audio URLs without a PO token. Before using a URL, the source checks that googlevideo actually serves it, and otherwise tries the next client. The approach is ported from [Riff](https://github.com/rootscripts/riff) (MIT, see [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md)).

Compared with `youtube-music/`: nothing to install and faster to start, but it depends on YouTube still accepting these clients. If it stops working, use `youtube-music/`.

## Why a server of its own?

YouTube binds stream URLs to the IP that requested them and often refuses data-center IPs. So the audio is proxied through this source, and it doesn't run on Cloudflare. It runs best on a normal home internet connection (about 130 kbit/s per listener).

## Start

Easiest: “Host sources” in the MuzicStream desktop app. By hand, with [Rust](https://rustup.rs):

```bash
cargo run --release   # port 8081
```

Then put an HTTPS proxy in front and add the address in MuzicStream under “Sources”.

## Settings

The shared ones: `SOURCE_NAME`, `SOURCE_SHORT`, `SOURCE_PASSWORD`, `PUBLIC_URL`, `SIGNING_SECRET`, `SOURCE_CONTACT`, `PORT` (see [`youtube-music/`](../youtube-music/README.md#settings)).

## Diagnosis

`/health` shows uptime and stream stats, including which client served the last URL (`lastClient`) and the last error.

## Legal

Using YouTube content through third-party clients violates YouTube's terms of service. Whoever runs this source does so at their own risk.
