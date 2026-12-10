[English](README.md) | **Deutsch**

# Quelle „LRCLIB lyrics“

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/lrclib)

Synchronisierte Songtexte von [LRCLIB](https://lrclib.net), einer offenen Songtext-Datenbank, zu der jeder beitragen kann. Läuft als **Cloudflare Worker** oder lokal. Sie spielt keine Musik ab (`"play": false`): Füg sie neben deinen anderen Quellen hinzu, dann zeigt MuzicStream ihre Songtexte für Songs aus allen Quellen.

- **Features:** Songtexte (`/lyrics`). Einträge eines anderen Songs oder einer Fassung, die mehr als 3 Sekunden länger oder kürzer ist, fallen weg; synchronisierte Texte kommen vor reinem Text, ein Eintrag pro Text („Falscher Text, nächsten zeigen“ wechselt zwischen ihnen).
- **Rechte:** Die Songtexte gehören ihren Urhebern und Verlagen. Die Quelle reicht die Antwort von LRCLIB nur weiter und speichert nichts; Antworten dürfen einen Tag zwischengespeichert werden.

## Selbst betreiben

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/lrclib)

Der Button kopiert diesen Ordner in ein eigenes GitHub-Repo und veröffentlicht ihn als Worker in deinem Cloudflare-Konto (der kostenlose Plan reicht). Von Hand, mit [Rust](https://rustup.rs) und Node:

```bash
cd sources/lrclib
npm install
npx wrangler login
npm run deploy
```

Lokal: `cargo run --release` startet sie unter `http://localhost:8787`.

### Einstellungen

| Variable | Bedeutung |
|---|---|
| `SOURCE_NAME`, `SOURCE_SHORT` | Anzeigename und Kurzname (optional) |
| `SOURCE_CONTACT` | Link zum Impressum/Kontakt des Betreibers |
| `SOURCE_PASSWORD` | Passwort (als *Secret*), leer = offen |
| `LYRICS_BLOCK` | Songtexte, die ein Rechteinhaber gemeldet hat: Einträge `Künstler - Titel`, getrennt mit `;`. Die Quelle antwortet dafür mit 404. |

`[env.eierman]` in `wrangler.toml` ist die öffentliche Instanz unter `source.muzic.stream/lrclib`, veröffentlicht von [`sources.yml`](../../.github/workflows/sources.yml).

## Code

Die ganze Quelle steht in [`lrclib.rs`](./lrclib.rs), aufgebaut wie alle Quellen hier (siehe [Überblick](../README.de.md)). Tests: `cargo test`.
