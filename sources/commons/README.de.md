[English](README.md) | **Deutsch**

# Quelle „Wikimedia Commons“

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/commons)

Musik-Audiodateien von Wikimedia Commons: Klassik, Volkslieder, historische Aufnahmen, Militär- und Blasmusik. Läuft als **Cloudflare Worker** oder lokal.

Die Quelle fragt die öffentliche MediaWiki-API ab und gibt bei `/stream` die Adresse der Datei bei upload.wikimedia.org zurück. Das Audio läuft direkt von Wikimedia zum Player, nie über den Worker.

- **Lizenz:** nur gemeinfrei oder CC0. Alles andere (CC BY, BY-SA …) und Dateien unter 30 Sekunden filtert die Quelle heraus. Jeder Track hat `license` (`"PD"` oder `"CC0"`) und `origin` (Link zur Dateiseite).
- **Funktionen:** Suche, Startseite („Random from the archive“), Abgleich (`lookup`)
- **Formate:** Original (oft Ogg/FLAC) und die MP3/Ogg-Umwandlungen von Wikimedia

## Grenzen

- Der Lizenzstatus stammt aus den Metadaten von Wikimedia Commons. Ist dort etwas falsch eingetragen, liefert die Quelle es trotzdem aus.
- Commons findet nur, was im Dateinamen oder in der Beschreibung steht. Viele Treffer sind CC BY und fallen weg, deshalb liefert eine Suche manchmal nur wenige Titel.
- Wikimedia begrenzt sehr viele Anfragen von einer IP (`429`).

## Selbst betreiben

### Mit einem Klick

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/commons)

Der Button kopiert diesen Ordner in ein eigenes GitHub-Repo und veröffentlicht ihn als Worker in deinem Cloudflare-Konto. Der kostenlose Plan reicht (100.000 Anfragen pro Tag). Beim ersten Build installiert Cloudflare Rust, das dauert ein paar Minuten. Die Adresse (`https://muzic-commons.<konto>.workers.dev`) trägst du danach in MuzicStream unter „Quellen“ ein.

### Von Hand

Braucht [Rust](https://rustup.rs) und Node.

```bash
cd sources/commons
npm install
npx wrangler login
npm run deploy
```

Lokal: `cargo run --release` startet die Quelle als normalen Server unter `http://localhost:8787` (ohne Cloudflare), `npx wrangler dev` als Worker.

### Einstellungen

Im Cloudflare-Dashboard unter *Settings → Variables* (oder `[vars]` in `wrangler.toml`):

| Variable | Bedeutung |
|---|---|
| `SOURCE_NAME`, `SOURCE_SHORT` | Anzeigename und Kurzname (optional) |
| `SOURCE_CONTACT` | Link zu Impressum/Kontakt des Betreibers |
| `SOURCE_PASSWORD` | Passwort (als *Secret*), leer = offen |

`[env.eierman]` in `wrangler.toml` ist die öffentliche Instanz unter `source.muzic.stream/wikimedia`. Die GitHub Action [`sources.yml`](../../.github/workflows/sources.yml) veröffentlicht sie bei jedem Push auf `main` (Secrets `CLOUDFLARE_API_TOKEN` und `CLOUDFLARE_ACCOUNT_ID`).

## Code

Die ganze Quelle steht in [`commons.rs`](./commons.rs), aufgebaut wie jede Quelle hier (siehe [Übersicht](../README.de.md#aufbau-einer-quelle)). Tests: `cargo test`.
