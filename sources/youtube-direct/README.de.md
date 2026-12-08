[English](README.md) | **Deutsch**

# Quelle „YouTube Music (direkt)“

Derselbe Katalog wie [`youtube-music/`](../youtube-music/) (Suche, Startseite, Alben, Künstler, Playlists, Radio, Abgleich), aber die Audio-URLs kommen **direkt aus der Player-API von YouTube**, ohne yt-dlp, Python oder bgutil. Der ganze Code steht in [`youtube-direct.rs`](youtube-direct.rs).

## Wie sie an das Audio kommt

Die Quelle fragt `youtubei/v1/player` als visionOS-, Android-VR- und TV-Embed-Client. Diese bekommen Audio-URLs ohne Verschlüsselung und ohne PO-Token. Bevor eine URL benutzt wird, prüft die Quelle, ob googlevideo sie wirklich ausliefert, sonst probiert sie den nächsten Client. Das Vorgehen ist aus [Riff](https://github.com/rootscripts/riff) übernommen (MIT, siehe [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md)).

Im Vergleich zu `youtube-music/`: nichts zu installieren und schneller gestartet, aber sie hängt davon ab, dass YouTube diese Clients weiter akzeptiert. Wenn sie nicht mehr geht, `youtube-music/` nehmen.

## Warum ein eigener Server?

YouTube bindet Stream-URLs an die IP, die sie angefragt hat, und lehnt Rechenzentrums-IPs oft ab. Deshalb läuft das Audio durch diese Quelle, und sie läuft nicht auf Cloudflare. Am besten an einem normalen Internetanschluss (ca. 130 kbit/s pro Hörer).

## Start

Am einfachsten: „Quellen hosten“ in der MuzicStream-Desktop-App. Von Hand, mit [Rust](https://rustup.rs):

```bash
cargo run --release   # Port 8081
```

Danach einen HTTPS-Proxy davorsetzen und die Adresse in MuzicStream unter „Quellen“ hinzufügen.

## Einstellungen

Die gemeinsamen: `SOURCE_NAME`, `SOURCE_SHORT`, `SOURCE_PASSWORD`, `PUBLIC_URL`, `SIGNING_SECRET`, `SOURCE_CONTACT`, `PORT` (siehe [`youtube-music/`](../youtube-music/README.de.md#einstellungen)).

## Diagnose

`/health` zeigt Laufzeit und Stream-Statistik, auch welcher Client die letzte URL geliefert hat (`lastClient`) und den letzten Fehler.

## Rechtliches

Die Nutzung von YouTube-Inhalten über Drittanbieter-Clients verstößt gegen die Nutzungsbedingungen von YouTube. Wer diese Quelle betreibt, tut das auf eigenes Risiko.
