# Eine Quelle für MuzicStream bauen

Eine Quelle ist ein kleiner Webdienst, der die [MuzicStream Source API](../docs/SOURCE-API.md) spricht. Die Website fragt ihn nach Suchergebnissen, Alben usw. und spielt die Audiodateien direkt von ihm ab. Welche Musik eine Quelle anbietet und woher sie kommt, entscheidet allein ihr Betreiber – **und er ist dafür verantwortlich**.

## Schnellstart

1. **Beispiel wählen**
   - [`library/`](library/) – deine eigenen Audiodateien plus eine `library.json`. Ein einzelnes Node-Skript ohne Abhängigkeiten. Der beste Startpunkt, um den Standard zu verstehen.
   - [`youtube-music/`](youtube-music/) – vollständige Quelle mit Startseite, Alben, Künstlern, Radio. Docker-Stack mit yt-dlp und bgutil.
2. **Starten** (siehe README im jeweiligen Ordner)
3. **HTTPS davor** – Pflicht, sonst blockiert der Browser die Quelle. Möglichkeiten: Reverse Proxy mit Let's Encrypt (Caddy, Traefik, nginx), Cloudflare Tunnel, Pangolin, Tailscale Funnel …
4. **In MuzicStream hinzufügen** – unter „Quellen“ die HTTPS-Adresse eintragen. Die Website prüft `/muzic.json` und zeigt an, ob alles passt.

## Checkliste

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

## Passwort

Soll nicht jeder deine Quelle nutzen, setze ein Passwort (`"auth": "password"` im Manifest). Der Player schickt es dann als `Authorization: Bearer …`. Die Audio-Links müssen dabei signiert und kurzlebig sein, weil ein `<audio>`-Element keine Header senden kann. Beide Beispiele zeigen, wie das geht (`SOURCE_PASSWORD`).
