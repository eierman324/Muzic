[English](README.md) | **Deutsch**

# MuzicStream

Community: [Discord](https://discord.muzic.stream) · Website: https://muzic.stream

Ein werbefreier Musik-Player im Browser, der **selbst keine Musik mitbringt**. Die Songs kommen aus **Quellen**, die jeder selbst hinzufügt – eigene oder von anderen. Jede Quelle wird von ihrem Betreiber gehostet, und der ist für ihre Inhalte verantwortlich.

Zum Start schlägt MuzicStream drei eigene, öffentliche Quellen vor ([`commons`](sources/commons/), [`musopen`](sources/musopen/), [`audius`](sources/audius/)): Wikimedia Commons und Musopen (gemeinfrei/CC0) sowie Audius (Rechte bei den Künstlern). Hinzugefügt werden sie nur per Klick, danach sind sie ganz normale Quellen. Die Liste steht in [`web/suggested-sources.json`](web/suggested-sources.json).

- **Mehrere Quellen gleichzeitig:** Suchergebnisse werden zusammengeführt, doppelte Songs nur einmal angezeigt.
- **Rangfolge per Drag & Drop:** Welche Quelle bevorzugt wird, legst du selbst fest.
- **Drei Wiedergabe-Modi:** Rangfolge, schnellste Quelle oder beste Audioqualität. Beim Abspielen kannst du die Quelle auch manuell wechseln.
- **Bibliothek unabhängig von Quellen:** Lieblingssongs und Verlauf bleiben erhalten. Songs, die keine aktive Quelle hat, werden ausgegraut.
- **Keine Accounts:** Quellen, Favoriten und Verlauf liegen nur im Browser (`localStorage`).
- **Deutsch und Englisch:** Website und Desktop-App folgen der Systemsprache und lassen sich jederzeit umschalten.

## Aufbau des Repos

| Ordner | Inhalt |
|---|---|
| [`web/`](web/) | Die Website (statisch, kein Build-Schritt). Wird per GitHub Pages unter https://muzic.stream veröffentlicht. |
| [`docs/SOURCE-API.md`](docs/SOURCE-API.de.md) | **Der Standard:** wie eine Quelle aussehen muss |
| [`sources/`](sources/) | Fertige Quellen zum Selbsthosten und Anleitung zum Erstellen eigener Quellen. Jede Quelle ist eine einzige Rust-Datei, alle gleich aufgebaut. |
| [`desktop/`](desktop/) | Die Desktop-App (Rust), startet die Quellen aus `sources/` auch mit einem Klick |
| [`backend/`](backend/README.de.md) | Das Backend (TypeScript): Konten und Sync der Bibliothek. API: [`docs/BACKEND-API.de.md`](docs/BACKEND-API.de.md). |

## Quellen finden

Andere veröffentlichen ihre auf GitHub:

- [Quellen-Listen](https://github.com/topics/muzicstream-source-lists) (Topic `muzicstream-source-lists`): in der Desktop-App unter „Quellen hosten“ hinzufügen.
- [Quellen](https://github.com/topics/muzicstream-sources) (Topic `muzicstream-sources`)

Für Quellen von Dritten sind deren Autoren verantwortlich; nutze nur solche, denen du vertraust.

## Eigene Quelle mit einem Klick

Diese Quellen laufen als Cloudflare Worker im kostenlosen Plan, ohne eigenen Server:

| Quelle | |
|---|---|
| [Wikimedia Commons](sources/commons/) (gemeinfrei/CC0) | [![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/commons) |
| [Musopen](sources/musopen/) (klassische Musik, gemeinfrei) | [![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/musopen) |
| [Audius](sources/audius/) (unabhängige Künstler) | [![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/audius) |

[Eigene Audiodateien](sources/library/) brauchen einen eigenen Rechner (Docker oder die Desktop-App), siehe [`sources/`](sources/).

Die Spotify-Metadaten, die Songtext-Anbieter und die YouTube-Quellen wurden entfernt. MuzicStream enthält nur noch Quellen mit freier oder eigener Musik; über den offenen Quellen-Standard kann jeder weitere Quellen anbinden.

Website, Standard und Quellen liegen bewusst in einem Repo: Ändert sich der Standard, werden Website und Quellen im selben Commit angepasst.

## Website lokal starten

Irgendein statischer Webserver reicht, z. B.:

```powershell
cd web
python -m http.server 8100
```

Dann <http://localhost:8100> öffnen und unter **Quellen** eine Quelle hinzufügen. Für lokale Tests sind `http://localhost`-Quellen erlaubt, sonst nur HTTPS.

## Veröffentlichung

Ein Push auf `main` veröffentlicht `web/` automatisch über GitHub Pages (siehe [`.github/workflows/pages.yml`](.github/workflows/pages.yml)). CSS und JavaScript bekommen dabei den Commit-Hash als Versions-Parameter, damit kein Cache alte Dateien ausliefert.

## Eine eigene Quelle betreiben

Siehe [`sources/README.de.md`](sources/README.de.md).

## Lizenz

[MIT](LICENSE) – gilt für Website, Standard und Quellen in diesem Repo.
