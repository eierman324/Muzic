[English](README.md) | **Deutsch**

# Quellen für MuzicStream

In diesem Ordner liegen **fertige Quellen zum Selbsthosten** – für alle, die eine Quelle betreiben möchten. Darunter steht, wie man eine eigene Quelle erstellt.

Eine Quelle ist ein kleiner Webdienst, der die [MuzicStream Source API](../docs/SOURCE-API.de.md) spricht. Die Website fragt ihn nach Suchergebnissen, Alben usw. und spielt die Audiodateien direkt von ihm ab. Welche Musik eine Quelle anbietet und woher sie kommt, entscheidet allein ihr Betreiber – **und er ist dafür verantwortlich**.

## Eine Quelle betreiben

**Am einfachsten:** In der MuzicStream-Desktop-App unter „Quellen hosten“ startet jede Quelle hier mit einem Klick, ohne Docker, Rust oder Cloudflare-Konto. Ein Schalter macht sie über einen Cloudflare-Tunnel auch von unterwegs erreichbar, ein Passwort schützt sie. Bei „My music“ (eigene Musik) wählst du dort direkt deinen Musikordner.

Von Hand:

1. **Quelle wählen** (oder eine eigene erstellen, siehe unten)

   | Quelle | Was drin ist | Läuft auf | |
   |---|---|---|---|
   | [`commons/`](commons/README.de.md) | Wikimedia Commons, nur gemeinfrei und CC0 | Cloudflare oder lokal | [![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/commons) |
   | [`musopen/`](musopen/README.de.md) | Musopen, klassische Musik, gemeinfrei | Cloudflare oder lokal | [![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/musopen) |
   | [`audius/`](audius/README.de.md) | Audius, aktuelle Musik unabhängiger Künstler (nicht gemeinfrei) | Cloudflare oder lokal | [![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/audius) |
   | [`library/`](library/README.de.md) | Deine eigenen Audiodateien aus einem Ordner (Tags werden gelesen) | nur lokal | |
   | [`lrclib/`](lrclib/README.de.md) | Songtexte von LRCLIB für alle Songs (spielt keine Musik, `"play": false`) | Cloudflare oder lokal | [![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/lrclib) |

2. **Starten** (siehe README im jeweiligen Ordner)
3. **HTTPS davor** (bei Cloudflare schon dabei) – Pflicht, sonst blockiert der Browser die Quelle. Möglichkeiten: Reverse Proxy mit Let's Encrypt (Caddy, Traefik, nginx), Cloudflare Tunnel, Pangolin, Tailscale Funnel …
4. **In MuzicStream hinzufügen** – unter „Quellen“ die HTTPS-Adresse eintragen. Die Website prüft `/muzic.json` und zeigt an, ob alles passt.

## Aufbau einer Quelle

Jede Quelle ist **eine einzige Rust-Datei** (`<name>/<name>.rs`), und alle sind gleich aufgebaut:

1. `mod manifest` – Steckbrief: Name, Kurzname, Beschreibung, `FEATURES`, `FORMATS`, ob sie auf Cloudflare läuft, ob sie einen Ordner ausliefert (`FOLDER`, siehe unten), eigene Umgebungsvariablen, Port
2. `mod catalog` – **der einzige Teil, der sich zwischen den Quellen unterscheidet:** `search`, `suggest`, `home`, `track`, `stream`, `album`, `artist`, `playlist`, `radio`, `lookup`, `lyrics`, `import`. Was eine Quelle nicht kann, liefert `Err(Error::unsupported())` und fehlt in `FEATURES`.
3. `mod shared` – ab `// ==== SHARED ====` bis zum Ende, **in allen Dateien gleich:** HTTP-Typen, CORS, Router nach dem [Standard](../docs/SOURCE-API.de.md), Passwort und signierte Links, Cache, Abgleich (`same_track`), Lizenzfilter, Start als Cloudflare Worker (Wasm) oder lokaler Server

Daneben liegen nur die Dateien, die die Werkzeuge verlangen: `Cargo.toml`/`Cargo.lock`, bei Cloudflare-Quellen dazu `wrangler.toml` und `package.json` (für den Deploy-Button). Jeder Ordner ist eigenständig, weil der Deploy-Button nur diesen einen Ordner kopiert. Deshalb steht der gemeinsame Teil in jeder Datei; `node sources/sync-shared.mjs` kopiert ihn (und die Abhängigkeiten in der `Cargo.toml`) aus `commons/` in alle anderen, die CI prüft das mit `--check`.

Aus den Steckbriefen aller Quellen schreibt dasselbe Skript [`sources.json`](sources.json) (die Liste aller Quellen). Die CI baut jede dort gelistete Quelle und veröffentlicht sie (siehe [Releases](#releases)). Die Desktop-App lädt beim Start das neueste Release jeder Quelle, **eine neue Quelle oder Version taucht also nach ihrem Release in der App auf**, ohne neue App.

### Quellen mit Ordner (`FOLDER`)

Liefert eine Quelle Dateien aus einem Ordner aus, den der Betreiber wählt, setzt sie im Steckbrief `FOLDER = true` und liest den Ordner aus der Umgebungsvariable `FOLDER`. Die Desktop-App zeigt für solche Quellen eine Ordnerauswahl und übergibt den Ordner beim Start. Eine `FOLDER`-Quelle kann nicht auf Cloudflare laufen (der gemeinsame Teil prüft das beim Kompilieren). Beispiel: [`library/`](library/README.de.md).

## Eine eigene Quelle erstellen

1. Ordner `commons/` kopieren und Datei sowie Namen umbenennen (`commons.rs` → `meine.rs`, in `Cargo.toml`, `wrangler.toml` und `package.json`)
2. `mod manifest` ausfüllen und `mod catalog` für deinen Katalog neu schreiben. Den `SHARED`-Teil nicht anfassen.
3. `node sources/sync-shared.mjs` ausführen: trägt sie in `sources.json` ein, damit die CI sie testet und veröffentlicht und die Desktop-App sie anbietet
4. `cargo run` startet sie lokal unter `http://localhost:8787`, `cargo test` testet sie
5. Läuft sie ohne Dateisystem und Unterprozesse, geht sie auch auf Cloudflare (`npm run deploy`, siehe [`commons/`](commons/README.de.md)). Sonst `CLOUDFLARE = false` setzen.

Eine Quelle muss nicht in Rust geschrieben sein: Jeder Webdienst, der den Standard spricht, funktioniert. Die Checkliste:

### Checkliste

- [ ] `GET /muzic.json` liefert `"muzic": 1`, einen Namen und `features` (mindestens `search`)
- [ ] Jede Antwort hat `Access-Control-Allow-Origin: *`, `OPTIONS` antwortet mit `204`
- [ ] `GET /search?q=…`, `GET /track/{id}` und `POST /stream/{id}` funktionieren
- [ ] Die Audio-URL aus `/stream` ist HTTPS, braucht keine Header und kann Range-Anfragen (`206`)
- [ ] Tracks haben `title`, `artists`, `duration` – sonst klappt der Abgleich mit anderen Quellen nicht
- [ ] Optional, aber empfohlen: `isrc` mitschicken, `lookup` anbieten, `contact` mit Impressum

## Schnelltest mit curl

```bash
Q=https://deine-quelle.example.org
curl -s $Q/muzic.json
curl -s -X OPTIONS -D - -o /dev/null $Q/search | grep -i allow-origin
curl -s "$Q/search?q=test"
curl -s -X POST $Q/stream/<id-aus-der-suche>
curl -s -o /dev/null -w "%{http_code}\n" -H "Range: bytes=0-99" "<url-aus-stream>"   # erwartet 206
```

## Releases

Jede Quelle gibt es auch als eigenständiges Programm, ein GitHub-Release pro Quelle und Version (Tag `<id>-v<version>`), für Windows, macOS und Linux auf x86_64 und aarch64 ([Workflow](../.github/workflows/source-releases.yml)). Für eine neue Version `version` in der `Cargo.toml` der Quelle erhöhen; nach dem Merge wird das Release automatisch gebaut. Das Programm startet die Quelle auf `PORT` (und `HOST`, Standard: alle Schnittstellen) und liest alle Einstellungen aus der Umgebung.

## Quellen-Listen

Die Desktop-App bietet die Quellen dieses Repos zum Hosten mit einem Klick an (die eingebaute Liste). Andere Repos können ihre auch anbieten: In der App fügt man unter „Quellen hosten“ eine Quellen-Liste hinzu, eine JSON-Datei unter einer https-Adresse:

```json
{ "name": "Meine Quellen", "repos": ["owner/repo"] }
```

Jedes aufgeführte Repo veröffentlicht GitHub-Releases genau wie die Quellen-Releases dieses Repos ([Workflow](../.github/workflows/source-releases.yml) als Vorlage): ein Release pro Quelle und Version mit dem Tag `<id>-v<version>` und den Dateien `source.json` (das Manifest), `muzic-<id>-<os>-<arch>` (`.exe` unter Windows; `os` ist `windows`, `macos` oder `linux`, `arch` ist `x86_64` oder `aarch64`) und `THIRD-PARTY.txt` (Lizenzen). Die App lädt beim Start das neueste Release jeder Quelle; haben zwei Quellen dieselbe ID, gilt die erste (eingebaut, dann die Listen der Reihe nach).

## Passwort

Soll nicht jeder deine Quelle nutzen, setze ein Passwort (`"auth": "password"` im Manifest). Der Player schickt es dann als `Authorization: Bearer …`. Die Audio-Links müssen dabei signiert und kurzlebig sein, weil ein `<audio>`-Element keine Header senden kann. Alle Quellen hier können das (`SOURCE_PASSWORD`).
