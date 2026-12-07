[English](README.md) | **Deutsch**

# Quelle „Audius“

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/audius)

Aktuelle Musik unabhängiger Künstler (Hip-Hop, Elektro, Lo-Fi, Pop …) über die offene [Audius-API](https://docs.audius.org). Läuft als **Cloudflare Worker** oder lokal.

- **Lizenz: nicht gemeinfrei.** Die Rechte bleiben bei den Künstlern. Audius bietet die API ausdrücklich für fremde Apps an. Gesperrte und kostenpflichtige Tracks filtert die Quelle heraus.
- **Funktionen:** Suche, Startseite („Trending now“, „Discover something new“), Alben, Künstler, Abgleich (`lookup`)
- **Format:** MP3. Die Stream-URL leitet zu einer kurzlebigen Speicher-Adresse weiter, das Audio läuft nie über den Worker.

## Selbst betreiben

### Mit einem Klick

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/eierman324/MuzicStream/tree/main/sources/audius)

Der Button kopiert diesen Ordner in ein eigenes GitHub-Repo und veröffentlicht ihn als Worker in deinem Cloudflare-Konto. Der kostenlose Plan reicht (100.000 Anfragen pro Tag). Beim ersten Build installiert Cloudflare Rust, das dauert ein paar Minuten. Die Adresse (`https://muzic-audius.<konto>.workers.dev`) trägst du danach in MuzicStream unter „Quellen“ ein.

### Von Hand

Braucht [Rust](https://rustup.rs) und Node.

```bash
cd sources/audius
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

`[env.eierman]` in `wrangler.toml` ist die öffentliche Instanz unter `source.muzic.stream/audius`. Die GitHub Action [`sources.yml`](../../.github/workflows/sources.yml) veröffentlicht sie bei jedem Push auf `main` (Secrets `CLOUDFLARE_API_TOKEN` und `CLOUDFLARE_ACCOUNT_ID`).

## Code

Die ganze Quelle steht in [`audius.rs`](./audius.rs), aufgebaut wie jede Quelle hier (siehe [Übersicht](../README.de.md#aufbau-einer-quelle)). Tests: `cargo test`.
