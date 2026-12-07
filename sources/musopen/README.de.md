[English](README.md) | **Deutsch**

# Quelle „Musopen“

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/musopen)

Rund 1.000 Studio-Aufnahmen klassischer Musik der gemeinnützigen Organisation Musopen, viele als FLAC. Sie liegen auf Wikimedia Commons (Kategorie „Musopen“). Läuft als **Cloudflare Worker** oder lokal.

Der Code ist fast derselbe wie bei [Wikimedia Commons](../commons/README.de.md), nur mit Filter auf die Musopen-Kategorie und eigener Startseite („From the Musopen archive“).

- **Lizenz:** nur gemeinfrei oder CC0, gleicher Filter wie bei Commons
- **Funktionen:** Suche, Startseite, Abgleich (`lookup`)

## Selbst betreiben

### Mit einem Klick

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/musopen)

Der Button kopiert diesen Ordner in ein eigenes GitHub-Repo und veröffentlicht ihn als Worker in deinem Cloudflare-Konto. Der kostenlose Plan reicht (100.000 Anfragen pro Tag). Beim ersten Build installiert Cloudflare Rust, das dauert ein paar Minuten. Die Adresse (`https://muzic-musopen.<konto>.workers.dev`) trägst du danach in MuzicStream unter „Quellen“ ein.

### Von Hand

Braucht [Rust](https://rustup.rs) und Node.

```bash
cd sources/musopen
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

`[env.eierman]` in `wrangler.toml` ist die öffentliche Instanz unter `source.muzic.stream/musopen`. Die GitHub Action [`sources.yml`](../../.github/workflows/sources.yml) veröffentlicht sie bei jedem Push auf `main` (Secrets `CLOUDFLARE_API_TOKEN` und `CLOUDFLARE_ACCOUNT_ID`).

## Code

Die ganze Quelle steht in [`musopen.rs`](./musopen.rs), aufgebaut wie jede Quelle hier (siehe [Übersicht](../README.de.md#aufbau-einer-quelle)). Tests: `cargo test`.
