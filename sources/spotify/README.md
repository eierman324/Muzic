**English** | [Deutsch](README.de.md)

# Source "Spotify"

Plays Spotify songs with your own Spotify account (Premium), **Windows only**. Search, metadata and covers come from the backend (Hub): the player asks `lookup` with the song's Spotify link, and the source plays it. All code is in [`spotify.rs`](spotify.rs).

## How it plays

The source starts a hidden Microsoft Edge with a profile of its own (no extensions, no GPU). It only runs Spotify's official [Web Playback SDK](https://developer.spotify.com/documentation/web-playback-sdk), turned all the way down (−80 dB, inaudible). The source captures only that Edge's audio (Windows per-process loopback), scales it back to full volume and serves it as uncompressed WAV (48 kHz, 16-bit). The player's equalizer and effects work as usual.

- Real time: one song at a time. Seeking restarts the song at the new point (the first song takes ~3 s while Edge starts, then ~0.3 s).
- Downloads: every song that plays from start to end is recorded losslessly (the last 10, about 40 MB each, in `DATA_DIR/recordings`). Downloading it then is instant; downloading the song playing now waits for its end. Any other song is recorded in real time, but only while nothing else plays from this source. Tempo and crossfade stay off for these songs.
- Edge needs about 200 MB of RAM, has no taskbar button and ends with the source.

## Setup

1. In the [Spotify Developer Dashboard](https://developer.spotify.com/dashboard), create an app: redirect URI `http://127.0.0.1:8091/login`, APIs "Web API" and "Web Playback SDK". Spotify allows such apps up to 5 users; best everyone creates their own.
2. Start the source: "Host sources" in the desktop app, or by hand with [Rust](https://rustup.rs): `cargo run --release` (port 8091).
3. **On the same computer**, open `http://127.0.0.1:<PORT>/login`, enter the Client ID and log in with Spotify. The login always returns through port 8091, whatever port the source runs on. Setup only works from this computer.

## Settings

- `DATA_DIR`: folder for the login and the Edge profile, default `./spotify-data`. The desktop app sets it itself. To log out, delete the folder.
- The shared ones: `SOURCE_NAME`, `SOURCE_SHORT`, `SOURCE_PASSWORD`, `PUBLIC_URL`, `SIGNING_SECRET`, `SOURCE_CONTACT`, `PORT` (see [`youtube-direct/`](../youtube-direct/README.md#settings)).

## Legal

Automating Spotify playback violates Spotify's terms of use, and the account can be banned. Whoever runs this source does so at their own risk. It is meant for your own account only: do not share it with others.
