# Quelle „Eigene Musik“

Die kleinste Muzic-Quelle: eine einzelne Rust-Datei, [`library.rs`](library.rs). Sie liest eine `library.json` und liefert die Audiodateien aus einem Ordner aus. Gut geeignet, um den [Standard](../../docs/SOURCE-API.md) zu verstehen oder eigene Aufnahmen und gekaufte Musik bereitzustellen.

## Start

Braucht [Rust](https://rustup.rs).

```bash
cp library.example.json library.json   # Songs eintragen
mkdir music                            # Audiodateien hier ablegen
cargo run --release                    # Port 8090
```

Läuft nur lokal bzw. auf einem eigenen Server, nicht bei Cloudflare: Ein Worker hat kein Dateisystem.

Danach einen HTTPS-Proxy davor setzen (siehe [Übersicht](../README.md)) und die Adresse in Muzic unter „Quellen“ hinzufügen.

## library.json

```json
{
  "name": "Meine Sammlung",
  "description": "Eigene Aufnahmen",
  "contact": "https://example.org/impressum",
  "tracks": [
    { "id": "1", "title": "Erster Song", "artists": ["Meine Band"], "album": "Demo-Tape",
      "duration": 214, "file": "music/erster-song.mp3", "cover": "music/demo-tape.jpg", "bitrate": 320, "isrc": "…" }
  ]
}
```

- `file` und `cover` sind relativ zur `library.json` (oder volle `https://`-URLs).
- Unterstützte Formate: `.mp3`, `.m4a`, `.aac`, `.ogg`, `.opus`, `.flac`.
- `duration` in Sekunden ist wichtig, damit Muzic den Song mit anderen Quellen abgleichen kann.

## Einstellungen (Umgebungsvariablen)

| Variable | Standard | Bedeutung |
|---|---|---|
| `PORT` | `8090` | Port |
| `LIBRARY` | `./library.json` | Pfad zur Bibliothek |
| `SOURCE_NAME` | `name` aus der library.json | Anzeigename |
| `SOURCE_PASSWORD` | leer | Passwort für die Quelle |
| `PUBLIC_URL` | aus Proxy-Headern | Öffentliche Adresse, z. B. `https://musik.example.org` |

Tests: `cargo test`.

**Wichtig:** Stelle nur Musik bereit, an der du die nötigen Rechte hast.
