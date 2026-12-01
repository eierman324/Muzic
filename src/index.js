// MuzicStream – Cloudflare Worker
// /api/*   → YouTube-Music-Proxy (JSON + Audio-Stream)
// alles andere → statische Dateien aus ./public (Workers Static Assets)

import * as yt from "./yt.js";

const JSON_TTL = {
  home: 30 * 60,
  search: 10 * 60,
  suggest: 60 * 60,
  browse: 60 * 60,
  next: 10 * 60,
};
const SOURCE_TTL = 3 * 60 * 60; // googlevideo-URLs gelten ~6 h, wir cachen 3 h

const json = (data, status = 200, maxAge = 0) =>
  new Response(JSON.stringify(data), {
    status,
    headers: {
      "Content-Type": "application/json; charset=utf-8",
      "Cache-Control": maxAge ? `public, max-age=${maxAge}` : "no-store",
    },
  });

// Cache API funktioniert nur auf eigenen Domains, auf workers.dev ist sie ein No-op.
async function cached(ctx, key, ttl, produce) {
  const cache = caches.default;
  const req = new Request(`https://muzicstream.cache/${key}`);
  const hit = await cache.match(req);
  if (hit) return hit.json();
  const data = await produce();
  ctx.waitUntil(cache.put(req, json(data, 200, ttl)));
  return data;
}

async function sourceFor(ctx, id, fresh = false) {
  const cache = caches.default;
  const req = new Request(`https://muzicstream.cache/source/${id}`);
  if (!fresh) {
    const hit = await cache.match(req);
    if (hit) return hit.json();
  }
  const src = await yt.audioSource(id);
  ctx.waitUntil(cache.put(req, json(src, 200, SOURCE_TTL)));
  return src;
}

// googlevideo liefert (je nach Client) nur Abschnitte bis ca. 1 MB pro Anfrage.
// Der Browser will aber "bytes=0-". Deshalb holen wir die Datei stückweise
// und reichen sie als einen durchgehenden Stream weiter.
const CHUNK = 1_000_000;

// Quelle aus einer fertigen, im Browser entschlüsselten googlevideo-URL
function sourceFromUrl(request, u) {
  let url;
  try {
    url = new URL(u);
  } catch {
    return null;
  }
  if (url.protocol !== "https:" || !url.hostname.endsWith(".googlevideo.com") || url.pathname !== "/videoplayback") return null;
  return {
    url: url.href,
    mime: url.searchParams.get("mime") || "audio/mp4",
    length: Number(url.searchParams.get("clen")) || undefined,
    ua: request.headers.get("User-Agent") || "Mozilla/5.0",
    fromBrowser: true,
  };
}

async function stream(request, ctx, p) {
  const id = p.get("id") || "";
  let src;
  if (p.get("u")) {
    src = sourceFromUrl(request, p.get("u"));
    if (!src) return json({ error: "Ungültige Stream-URL" }, 400);
  } else src = await sourceFor(ctx, id);
  const pull = (s, e) => fetch(src.url, { headers: { Range: `bytes=${s}-${e}`, "User-Agent": src.ua } });

  const m = /bytes=(\d+)-(\d*)/.exec(request.headers.get("Range") || "");
  let total = src.length;
  const start = m ? Number(m[1]) : 0;
  const wanted = m && m[2] ? Number(m[2]) : Infinity;
  const firstEnd = Math.min(wanted, start + CHUNK - 1);

  let first = await pull(start, firstEnd);
  // URL abgelaufen oder an eine andere Worker-IP gebunden → neu holen
  if ((first.status === 403 || first.status === 410) && src.fromBrowser) {
    // Browser muss die URL neu auflösen
    return json({ error: `Stream-URL abgelehnt (${first.status})` }, first.status);
  }
  if (first.status === 403 || first.status === 410) {
    src = await sourceFor(ctx, id, true);
    total = src.length;
    first = await pull(start, firstEnd);
  }
  if (first.status === 416) return new Response(null, { status: 416, headers: { "Content-Range": `bytes */${total || "*"}` } });
  if (!first.ok) return json({ error: `Stream-Fehler ${first.status}` }, 502);

  total ||= Number(first.headers.get("Content-Range")?.split("/")[1]) || 0;
  const end = Math.min(wanted, total - 1);

  const headers = new Headers({
    "Content-Type": src.mime,
    "Accept-Ranges": "bytes",
    "Cache-Control": "private, max-age=3600",
  });

  // Länge unbekannt: nur den ersten Abschnitt weitergeben
  if (!total) {
    for (const h of ["Content-Length", "Content-Range"]) first.headers.get(h) && headers.set(h, first.headers.get(h));
    return new Response(first.body, { status: 206, headers });
  }

  headers.set("Content-Length", String(end - start + 1));
  if (m) headers.set("Content-Range", `bytes ${start}-${end}/${total}`);

  const { readable, writable } = new TransformStream();
  const pump = async () => {
    try {
      await first.body.pipeTo(writable, { preventClose: true });
      for (let pos = firstEnd + 1; pos <= end; pos += CHUNK) {
        const r = await pull(pos, Math.min(end, pos + CHUNK - 1));
        if (!r.ok) throw new Error(`Chunk ${pos}: ${r.status}`);
        await r.body.pipeTo(writable, { preventClose: true });
      }
      await writable.close();
    } catch (e) {
      // Meist: Browser hat die Verbindung beendet (Seek/Songwechsel)
      try {
        await writable.abort(e);
      } catch {}
    }
  };
  ctx.waitUntil(pump());
  return new Response(readable, { status: m ? 206 : 200, headers });
}

// Proxy für die YouTube-Anfragen, die der Browser selbst stellt (youtubei.js,
// BotGuard). Nötig wegen CORS. Nur bestimmte Google-Hosts sind erlaubt.
const YT_HOSTS = /^(www|music|m)\.youtube\.com$|^(youtubei|jnn-pa)\.googleapis\.com$|^www\.google\.com$/;
const DROP_HEADERS = /^(host|cookie|content-length|connection|accept-encoding|x-yt-headers)$/i;

async function ytProxy(request, u) {
  let target;
  try {
    target = new URL(u);
  } catch {
    return json({ error: "Ungültige URL" }, 400);
  }
  if (target.protocol !== "https:" || !YT_HOSTS.test(target.hostname)) return json({ error: "Host nicht erlaubt" }, 403);

  // Header, die der Browser nicht selbst setzen darf (User-Agent, Origin …),
  // schickt der Client Base64-kodiert in x-yt-headers mit.
  const headers = new Headers();
  try {
    const extra = JSON.parse(decodeURIComponent(escape(atob(request.headers.get("x-yt-headers") || "e30="))));
    for (const [k, v] of Object.entries(extra)) if (!DROP_HEADERS.test(k)) headers.set(k, v);
  } catch {}
  if (!headers.has("user-agent")) headers.set("user-agent", request.headers.get("User-Agent") || "Mozilla/5.0");
  const origin = target.hostname === "music.youtube.com" ? "https://music.youtube.com" : "https://www.youtube.com";
  if (!headers.has("origin") && request.method === "POST") headers.set("origin", origin);
  if (!headers.has("referer")) headers.set("referer", origin + "/");

  const res = await fetch(target.href, {
    method: request.method,
    headers,
    body: request.method === "GET" || request.method === "HEAD" ? undefined : await request.arrayBuffer(),
    redirect: "follow",
  });
  const out = new Headers({ "Cache-Control": "no-store" });
  const ct = res.headers.get("content-type");
  if (ct) out.set("Content-Type", ct);
  return new Response(res.body, { status: res.status, headers: out });
}

async function api(request, ctx, url) {
  const p = url.searchParams;
  const route = url.pathname.replace(/^\/api\//, "");
  switch (route) {
    case "home":
      return json(await cached(ctx, "home", JSON_TTL.home, yt.home), 200, 300);
    case "search": {
      const q = (p.get("q") || "").slice(0, 200);
      return json(await cached(ctx, "search/" + encodeURIComponent(q.toLowerCase()), JSON_TTL.search, () => yt.search(q)));
    }
    case "suggest": {
      const q = (p.get("q") || "").slice(0, 100);
      return json(await cached(ctx, "suggest/" + encodeURIComponent(q.toLowerCase()), JSON_TTL.suggest, () => yt.suggest(q)), 200, 3600);
    }
    case "browse": {
      const id = p.get("id") || "";
      return json(await cached(ctx, "browse/" + id, JSON_TTL.browse, () => yt.browse(id)));
    }
    case "next": {
      const id = p.get("id") || "";
      const list = p.get("list") || "";
      return json(await cached(ctx, `next/${id}/${list}`, JSON_TTL.next, () => yt.upNext(id, list || undefined)));
    }
    case "stream":
      return stream(request, ctx, p);
    case "yt":
      return ytProxy(request, p.get("u") || "");
    case "debug":
      return json(await yt.diagnose(p.get("id") || undefined));
    default:
      return json({ error: "Unbekannter Endpunkt" }, 404);
  }
}

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    if (url.pathname.startsWith("/api/")) {
      const isProxy = url.pathname === "/api/yt";
      if (!["GET", "HEAD", ...(isProxy ? ["POST"] : [])].includes(request.method)) return json({ error: "Methode nicht erlaubt" }, 405);
      try {
        return await api(request, ctx, url);
      } catch (e) {
        return json({ error: e.message || "Fehler" }, e.status || 500);
      }
    }
    return env.ASSETS.fetch(request);
  },
};
