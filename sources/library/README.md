**English** | [Deutsch](README.de.md)

# Source “My music”

A single Rust file, [`library.rs`](library.rs), that turns a folder of audio files into a MuzicStream source. Title, artist, album, track number and cover come from the files' tags; without tags, “Artist - Title” from the file name is used. A `cover.jpg` (or `folder.jpg`, `front.jpg` …) in the album folder is used as the cover if the file has none.

**Easiest** in the MuzicStream desktop app under “Host sources” → “My music”: pick a folder, switch it on, done.

## Starting by hand

Needs [Rust](https://rustup.rs).

```bash
FOLDER=/path/to/music cargo run --release   # port 8090
```

Runs only locally or on your own server, not on Cloudflare: a Worker has no file system.

Then put an HTTPS proxy in front (see [overview](../README.md)) and add the address in MuzicStream under “Sources”.

The source picks up new or changed files within 30 seconds; unchanged files are not read again.

## Instead of tags: library.json

If the folder contains a `library.json`, only that file counts and the folder is not scanned. This lets you describe songs by hand (template: [`library.example.json`](library.example.json)):

```json
{
  "name": "My collection",
  "description": "My own recordings",
  "contact": "https://example.org/legal",
  "tracks": [
    { "id": "1", "title": "First song", "artists": ["My band"], "album": "Demo tape",
      "duration": 214, "file": "music/first-song.mp3", "cover": "music/demo-tape.jpg", "bitrate": 320, "isrc": "…" }
  ]
}
```

- `file` and `cover` are relative to the folder (or full `https://` URLs).
- `duration` in seconds matters, so MuzicStream can match the song with other sources.

Supported formats: `.mp3`, `.m4a`, `.mp4`, `.aac`, `.ogg`, `.oga`, `.opus`, `.flac`, `.wav`.

## Settings (environment variables)

| Variable | Default | Meaning |
|---|---|---|
| `PORT` | `8090` | Port |
| `FOLDER` | current folder | Music folder |
| `SOURCE_NAME` | `My music` or `name` from library.json | Display name |
| `SOURCE_PASSWORD` | empty | Password for the source (audio only through signed links then) |
| `PUBLIC_URL` | from proxy headers | Public address, e.g. `https://music.example.org` |

Tests: `cargo test`.

**Important:** only serve music you hold the necessary rights to.
