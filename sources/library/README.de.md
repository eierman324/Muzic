[English](README.md) | **Deutsch**

# Quelle „My music“ (eigene Musik)

Eine einzelne Rust-Datei, [`library.rs`](library.rs): Sie macht einen Ordner mit Audiodateien zur MuzicStream-Quelle. Titel, Künstler, Album, Titelnummer und Cover kommen aus den Tags der Dateien; ohne Tags gilt „Künstler - Titel“ aus dem Dateinamen. Ein `cover.jpg` (oder `folder.jpg`, `front.jpg` …) im Album-Ordner wird als Cover genommen, wenn die Datei keins enthält.

**Am einfachsten** in der MuzicStream-Desktop-App unter „Quellen hosten“ → „My music“: Ordner wählen, einschalten, fertig.

## Start von Hand

Braucht [Rust](https://rustup.rs).

```bash
FOLDER=/pfad/zur/musik cargo run --release   # Port 8090
```

Läuft nur lokal bzw. auf einem eigenen Server, nicht bei Cloudflare: Ein Worker hat kein Dateisystem.

Danach einen HTTPS-Proxy davor setzen (siehe [Übersicht](../README.de.md)) und die Adresse in MuzicStream unter „Quellen“ hinzufügen.

Neue oder geänderte Dateien erkennt die Quelle nach spätestens 30 Sekunden; unveränderte Dateien werden dabei nicht neu gelesen.

## Statt der Tags: library.json

Liegt im Ordner eine `library.json`, gilt nur sie, der Ordner wird dann nicht durchsucht. So lassen sich Songs von Hand beschreiben (Vorlage: [`library.example.json`](library.example.json)):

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

- `file` und `cover` sind relativ zum Ordner (oder volle `https://`-URLs).
- `duration` in Sekunden ist wichtig, damit MuzicStream den Song mit anderen Quellen abgleichen kann.

Unterstützte Formate: `.mp3`, `.m4a`, `.mp4`, `.aac`, `.ogg`, `.oga`, `.opus`, `.flac`, `.wav`.

## Einstellungen (Umgebungsvariablen)

| Variable | Standard | Bedeutung |
|---|---|---|
| `PORT` | `8090` | Port |
| `FOLDER` | aktueller Ordner | Musikordner |
| `SOURCE_NAME` | `My music` bzw. `name` aus der library.json | Anzeigename |
| `SOURCE_PASSWORD` | leer | Passwort für die Quelle (Audio nur noch über signierte Links) |
| `PUBLIC_URL` | aus Proxy-Headern | Öffentliche Adresse, z. B. `https://musik.example.org` |

Tests: `cargo test`.

**Wichtig:** Stelle nur Musik bereit, an der du die nötigen Rechte hast.
