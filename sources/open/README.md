# Offene Quellen: Wikimedia Commons, Musopen, Audius

Drei Muzic-Quellen aus einem Code, jede als eigener **Cloudflare Worker**. Sie brauchen keinen Server und keine Datenbank: Der Worker fragt die öffentliche API des Katalogs ab und gibt bei `/stream` die Audio-URL des Katalogs zurück. Das Audio läuft direkt vom Katalog zum Browser, nie über den Worker.

| Quelle | Worker | Was drin ist | Lizenz |
|---|---|---|---|
| **Wikimedia Commons** | `muzic-commons` | Musik-Audiodateien von Wikimedia Commons: Klassik, Volkslieder, historische Aufnahmen, Militär- und Blasmusik | Nur gemeinfrei oder CC0. Alles andere (CC BY, BY-SA …) und Dateien unter 30 Sekunden filtert die Quelle heraus. |
| **Musopen** | `muzic-musopen` | Rund 1.000 Studio-Aufnahmen klassischer Musik der gemeinnützigen Organisation Musopen, viele als FLAC. Liegen auf Wikimedia Commons (Kategorie „Musopen“). | Nur gemeinfrei oder CC0, gleicher Filter |
| **Audius** | `muzic-audius` | Aktuelle Musik unabhängiger Künstler: Hip-Hop, Elektro, Lo-Fi, Pop … | **Nicht gemeinfrei.** Die Rechte bleiben bei den Künstlern. Abgespielt wird über die öffentliche [Audius-API](https://docs.audius.org), die Audius für fremde Apps anbietet. Gesperrte und kostenpflichtige Tracks filtert die Quelle heraus. |

Jeder Track hat zusätzlich `origin` (Link zur Seite beim Katalog) und bei Commons/Musopen `license` (`"PD"` oder `"CC0"`).

| | Commons | Musopen | Audius |
|---|---|---|---|
| Suche, Startseite, Abgleich (`lookup`) | ✓ | ✓ | ✓ |
| Alben, Künstler | | | ✓ |
| Formate | Original (oft Ogg/FLAC) und MP3/Ogg-Umwandlungen von Wikimedia | dito | MP3 |

## Selbst betreiben

Du brauchst ein kostenloses Cloudflare-Konto. Der Free-Plan reicht (100.000 Anfragen pro Tag).

```bash
cd sources/open
npm install
npx wrangler login
npx wrangler deploy --env commons    # bzw. musopen, audius
```

Die Adresse steht danach in der Ausgabe (`https://muzic-commons.<konto>.workers.dev`). HTTPS ist schon dabei. Trag sie in Muzic unter „Quellen“ ein.

Die `routes`-Zeilen in `wrangler.toml` sind die Domains der öffentlichen Instanz (`muzic-wikimedia.eierman.cc`, `muzic-musopen.eierman.cc`, `muzic-audius.eierman.cc`); für eine eigene Instanz entfernen oder auf eine eigene Domain bei Cloudflare ändern.

Lokal testen: `npx wrangler dev --env commons` startet die Quelle unter `http://localhost:8787`.

Einstellungen stehen in `wrangler.toml` pro Umgebung (`vars`):

| Variable | Bedeutung |
|---|---|
| `CATALOG` | `commons`, `musopen` oder `audius` |
| `NAME`, `SHORT` | Anzeigename und Kurzname (optional, sonst Standard der Quelle) |
| `CONTACT` | Link zu Impressum/Kontakt des Betreibers |

## Automatisch über GitHub

Der Workflow [`sources-open.yml`](../../.github/workflows/sources-open.yml) testet und veröffentlicht alle drei Worker bei jedem Push auf `main`, der `sources/open/` ändert. Dafür braucht das Repo zwei Secrets:

- `CLOUDFLARE_API_TOKEN`: in Cloudflare unter *My Profile → API Tokens* mit der Vorlage „Edit Cloudflare Workers“ erstellen
- `CLOUDFLARE_ACCOUNT_ID`: steht im Cloudflare-Dashboard rechts unter *Account ID*

## Grenzen

- Der Lizenzstatus stammt aus den Metadaten von Wikimedia Commons. Ist dort etwas falsch eingetragen, liefert die Quelle es trotzdem aus. Meldungen gehen an den Kontakt im Manifest.
- Commons findet nur, was im Dateinamen oder in der Beschreibung steht. Viele Treffer sind CC BY und fallen weg, deshalb liefert eine Suche manchmal nur wenige Titel.
- Wikimedia begrenzt sehr viele Anfragen von einer IP (`429`). Für normale Hörer spielt das keine Rolle.
- Audius: Die Stream-URL leitet zu einer kurzlebigen Speicher-Adresse weiter. Wer nach langer Pause spult, kann kurz einen Abbruch bekommen; der Player holt den Stream dann neu.
