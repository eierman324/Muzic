# Beispiel-Quelle „YouTube Music“

Eine vollständige MuzicStream-Quelle mit Suche, Startseite, Alben, Künstlern, Playlists, Radio und Abgleich. Metadaten kommen aus der internen YouTube-Music-API, die Audio-URLs per **yt-dlp** mit dem **bgutil**-PO-Token-Provider.

## Warum ein eigener Server?

YouTube bindet Stream-URLs an die IP, die sie angefragt hat, und verlangt ein PO-Token (Bot-Schutz). Rechenzentrums-IPs (z. B. Cloudflare Workers) werden oft als Bot abgelehnt. Am zuverlässigsten läuft die Quelle an einem normalen Internetanschluss, z. B. auf einem Heimserver. Das Audio läuft dann über diesen Anschluss (ca. 130 kbit/s pro Hörer).

## Start (Docker)

```bash
docker compose up -d --build
```

Startet zwei Container: `muzicstream` (Port **39580**) und `muzicstream-bgutil` (PO-Tokens). Danach einen HTTPS-Proxy auf Port 39580 zeigen lassen und die Adresse in MuzicStream unter „Quellen“ hinzufügen.

## Einstellungen

Als Umgebungsvariablen bzw. in einer `.env` neben der `docker-compose.yml`:

| Variable | Bedeutung |
|---|---|
| `SOURCE_NAME` | Anzeigename (Standard: „YouTube Music“) |
| `SOURCE_PASSWORD` | Passwort für die Quelle (leer = offen) |
| `PUBLIC_URL` | Öffentliche Adresse, falls die Proxy-Header nicht stimmen |
| `SIGNING_SECRET` | Fester Schlüssel für signierte Audio-Links (sonst neu bei jedem Start) |
| `SOURCE_CONTACT` | Link zu Impressum/Kontakt |
| `YTDLP_AUTO_UPDATE` | `0` schaltet das automatische yt-dlp-Update beim Start ab |

## Wartung

YouTube ändert oft etwas. Der Container aktualisiert yt-dlp und das bgutil-Plugin bei jedem Start – meist reicht also ein Neustart. Zur Diagnose:

- `/health` – Laufzeit, yt-dlp-Version, Statistik
- `/muzic.json` – Manifest nach Standard

## Rechtliches

Die Nutzung von YouTube-Inhalten über Dritt-Clients verstößt gegen die Nutzungsbedingungen von YouTube. Wer diese Quelle betreibt, tut das auf eigene Verantwortung.
