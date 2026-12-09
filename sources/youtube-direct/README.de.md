[English](README.md) | **Deutsch**

# Quelle „YouTube Music“

Der Katalog von YouTube Music (Suche, Startseite, Alben, Künstler, Playlists, Radio, Abgleich), die Audio-URLs kommen **direkt aus der Player-API von YouTube**: kein yt-dlp, Python oder bgutil zu installieren. Der ganze Code steht in [`youtube-direct.rs`](youtube-direct.rs).

## Wie sie an das Audio kommt

Die Quelle fragt `youtubei/v1/player` als visionOS-, Android-VR- und TV-Embed-Client. Diese bekommen Audio-URLs ohne Verschlüsselung und ohne PO-Token. Bevor eine URL benutzt wird, prüft die Quelle, ob googlevideo sie wirklich ausliefert, sonst probiert sie den nächsten Client. Das Vorgehen ist aus [Riff](https://github.com/rootscripts/riff) übernommen (MIT, siehe [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md)).

Sie hängt davon ab, dass YouTube diese Clients weiter akzeptiert.

## Warum ein eigener Server?

YouTube bindet Stream-URLs an die IP, die sie angefragt hat, und lehnt Rechenzentrums-IPs oft ab. Deshalb läuft das Audio durch diese Quelle, und sie läuft nicht auf Cloudflare. Am besten an einem normalen Internetanschluss (ca. 130 kbit/s pro Hörer).

## Start

Am einfachsten: „Quellen hosten“ in der MuzicStream-Desktop-App. Von Hand, mit [Rust](https://rustup.rs):

```bash
cargo run --release   # Port 8081
```

Danach einen HTTPS-Proxy davorsetzen und die Adresse in MuzicStream unter „Quellen“ hinzufügen.

## Einstellungen

Als Umgebungsvariablen:

| Variable | Bedeutung |
|---|---|
| `SOURCE_NAME` | Anzeigename (Standard: „YouTube Music“) |
| `SOURCE_SHORT` | Kurzname für das Kennzeichen in Songlisten, max. 6 Zeichen (Standard: „YTM“) |
| `SOURCE_PASSWORD` | Passwort für die Quelle (leer = offen) |
| `PUBLIC_URL` | Öffentliche Adresse, falls die Proxy-Header nicht stimmen |
| `SIGNING_SECRET` | Fester Schlüssel für signierte Audio-Links (sonst neu bei jedem Start) |
| `SOURCE_CONTACT` | Link zu Impressum/Kontakt |
| `PORT` | Port (Standard: 8081) |

## Diagnose

`/health` zeigt Laufzeit und Stream-Statistik, auch welcher Client die letzte URL geliefert hat (`lastClient`) und den letzten Fehler.

## Rechtliches

Die Nutzung von YouTube-Inhalten über Drittanbieter-Clients verstößt gegen die Nutzungsbedingungen von YouTube. Wer diese Quelle betreibt, tut das auf eigenes Risiko.
