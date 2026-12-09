[English](README.md) | **Deutsch**

# Quelle „Spotify“

Spielt Spotify-Songs mit deinem eigenen Spotify-Konto (Premium) ab, **nur unter Windows**. Suche, Metadaten und Cover kommen vom Backend (Hub): Der Player fragt `lookup` mit dem Spotify-Link des Songs, die Quelle spielt ihn ab. Der ganze Code steht in [`spotify.rs`](spotify.rs).

## Wie sie abspielt

Die Quelle startet ein unsichtbares Microsoft Edge mit eigenem Profil (ohne Erweiterungen, ohne GPU). Darin läuft nur Spotifys offizielles [Web Playback SDK](https://developer.spotify.com/documentation/web-playback-sdk), ganz leise gestellt (−80 dB, nicht hörbar). Die Quelle nimmt nur den Ton dieses Edge auf (Windows-Mitschnitt pro Programm), rechnet ihn wieder auf volle Lautstärke hoch und liefert ihn als unkomprimiertes WAV (48 kHz, 16 Bit). Equalizer und Effekte des Players wirken also ganz normal.

- In Echtzeit: ein Song zur Zeit. Spulen startet den Song an der neuen Stelle (der erste Song braucht ~3 s, weil Edge startet, danach ~0,3 s).
- Downloads: Jeder Song, der von Anfang bis Ende läuft, wird verlustfrei aufgenommen (die letzten 10, je rund 40 MB, in `DATA_DIR/recordings`). Ihn herunterzuladen geht dann sofort; der gerade laufende Song wird bis zu seinem Ende abgewartet. Jeder andere Song wird in Echtzeit aufgenommen, aber nur, solange von dieser Quelle nichts anderes läuft. Tempo und Überblenden bleiben bei diesen Songs aus.
- Edge braucht dabei rund 200 MB RAM, hat keinen Eintrag in der Taskleiste und endet mit der Quelle.

## Einrichten

1. Im [Spotify Developer Dashboard](https://developer.spotify.com/dashboard) eine App anlegen: Redirect URI `http://127.0.0.1:8091/login`, APIs „Web API“ und „Web Playback SDK“. Spotify erlaubt solchen Apps bis zu 5 Nutzer, jeder legt am besten seine eigene an.
2. Quelle starten: „Quellen hosten“ in der Desktop-App oder von Hand mit [Rust](https://rustup.rs): `cargo run --release` (Port 8091).
3. **Auf demselben Rechner** `http://127.0.0.1:<PORT>/login` öffnen, die Client ID eintragen und mit Spotify anmelden. Die Anmeldung kommt immer über Port 8091 zurück, egal auf welchem Port die Quelle läuft. Einrichten geht nur von diesem Rechner aus.

## Einstellungen

- `DATA_DIR`: Ordner für Anmeldung und Edge-Profil, Standard `./spotify-data`. Die Desktop-App setzt ihn selbst. Zum Abmelden den Ordner löschen.
- Die gemeinsamen: `SOURCE_NAME`, `SOURCE_SHORT`, `SOURCE_PASSWORD`, `PUBLIC_URL`, `SIGNING_SECRET`, `SOURCE_CONTACT`, `PORT` (siehe [`youtube-direct/`](../youtube-direct/README.de.md#einstellungen)).

## Rechtliches

Spotify automatisiert abzuspielen verstößt gegen die Nutzungsbedingungen von Spotify, das Konto kann gesperrt werden. Wer diese Quelle betreibt, tut das auf eigenes Risiko. Sie ist nur für dein eigenes Konto gedacht: nicht für andere freigeben.
