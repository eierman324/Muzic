[English](README.md) | **Deutsch**

# Quelle „YouTube Music“

Eine vollständige MuzicStream-Quelle mit Suche, Startseite, Alben, Künstlern, Playlists, Radio und Abgleich. Metadaten kommen aus der internen YouTube-Music-API, die Audio-URLs per **yt-dlp** (mit dem Plugin bgutil-ytdlp-pot-provider). Der ganze Code steht in [`youtube-music.rs`](youtube-music.rs).

## Warum ein eigener Server?

YouTube bindet Stream-URLs an die IP, die sie angefragt hat. Anfragen aus Rechenzentren (z. B. Cloudflare Workers) werden oft abgelehnt. Deshalb gibt es diese Quelle nicht für Cloudflare (dazu kommt, dass yt-dlp Python braucht). Am zuverlässigsten läuft die Quelle an einem normalen Internetanschluss, z. B. auf einem Heimserver. Das Audio läuft dann über diesen Anschluss (ca. 130 kbit/s pro Hörer).

## Start (Docker)

```bash
docker compose up -d --build
```

Startet zwei Container: `muzicstream` (Port **39580**) und `muzicstream-bgutil` (Hilfsdienst für yt-dlp). Danach einen HTTPS-Proxy auf Port 39580 zeigen lassen und die Adresse in MuzicStream unter „Quellen“ hinzufügen.

## Start ohne Docker

Braucht [Rust](https://rustup.rs), yt-dlp mit dem bgutil-Plugin und einen laufenden bgutil-Server.

```bash
YTDLP=/pfad/zu/yt-dlp BGUTIL_URL=http://127.0.0.1:4416 cargo run --release   # Port 8080
```

Noch einfacher: die MuzicStream-Desktop-App startet die Quelle samt yt-dlp und bgutil mit einem Klick.

## Einstellungen

Als Umgebungsvariablen bzw. in einer `.env` neben der `docker-compose.yml`:

| Variable | Bedeutung |
|---|---|
| `SOURCE_NAME` | Anzeigename (Standard: „YouTube Music“) |
| `SOURCE_SHORT` | Kurzname für das Kennzeichen in Songlisten, max. 6 Zeichen (Standard: „YTM“) |
| `SOURCE_PASSWORD` | Passwort für die Quelle (leer = offen) |
| `PUBLIC_URL` | Öffentliche Adresse, falls die Proxy-Header nicht stimmen |
| `SIGNING_SECRET` | Fester Schlüssel für signierte Audio-Links (sonst neu bei jedem Start) |
| `SOURCE_CONTACT` | Link zu Impressum/Kontakt |
| `YTDLP` | Pfad zu yt-dlp (Standard: `yt-dlp` aus dem PATH) |
| `BGUTIL_URL` | Adresse des bgutil-Servers (Standard: `http://bgutil:4416`) |
| `DATA_DIR` | Ohne `YTDLP`: Die Quelle lädt Deno, yt-dlp und den bgutil-Server beim ersten Gebrauch in diesen Ordner und startet den Server selbst (setzt die Desktop-App) |
| `AUDIO_FORMAT` | yt-dlp-Format (Standard: `140/bestaudio[ext=m4a]/bestaudio`, AAC läuft in allen Browsern) |
| `YTDLP_AUTO_UPDATE` | `0` schaltet das automatische yt-dlp-Update beim Start ab |

## Wartung

YouTube ändert oft etwas. Der Container aktualisiert yt-dlp und das bgutil-Plugin bei jedem Start – meist reicht also ein Neustart. Zur Diagnose:

- `/health` – Laufzeit, yt-dlp-Version, Statistik
- `/muzic.json` – Manifest nach Standard

## Rechtliches

Die Nutzung von YouTube-Inhalten über Dritt-Clients verstößt gegen die Nutzungsbedingungen von YouTube. Wer diese Quelle betreibt, tut das auf eigene Verantwortung.
