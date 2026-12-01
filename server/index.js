// MuzicStream – Server für den Heimserver
// /api/*        → YouTube-Music-API (JSON) und Audio-Stream
// alles andere  → Oberfläche aus ./public

import http from "node:http";
import { createReadStream } from "node:fs";
import { stat, readFile } from "node:fs/promises";
import { createHash } from "node:crypto";
import { extname, join, normalize, sep } from "node:path";
import { Readable } from "node:stream";
import { pipeline } from "node:stream/promises";
import { fileURLToPath } from "node:url";

import * as yt from "./yt.js";
import * as ytdlp from "./ytdlp.js";

const PORT = Number(process.env.PORT) || 8080;
const PUBLIC = fileURLToPath(new URL("../public/", import.meta.url));
const STARTED = new Date().toISOString();

// ---------- kleiner In-Memory-Cache für JSON ----------
const jsonCache = new Map();
async function cached(key, ttlSec, produce) {
  const hit = jsonCache.get(key);
  if (hit && hit.expires > Date.now()) return hit.value;
  const value = await produce();
  jsonCache.set(key, { value, expires: Date.now() + ttlSec * 1000 });
  if (jsonCache.size > 1000) jsonCache.delete(jsonCache.keys().next().value);
  return value;
}

function sendJson(res, data, status = 200, maxAge = 0) {
  const body = JSON.stringify(data);
  res.writeHead(status, {
    "Content-Type": "application/json; charset=utf-8",
    "Cache-Control": maxAge ? `public, max-age=${maxAge}` : "no-store",
    "Content-Length": Buffer.byteLength(body),
  });
  res.end(body);
}

const sleep = (ms, signal) =>
  new Promise((resolve, reject) => {
    const t = setTimeout(resolve, ms);
    signal?.addEventListener("abort", () => {
      clearTimeout(t);
      reject(new Error("abgebrochen"));
    });
  });

// ---------- Audio ----------
// googlevideo mag keine riesigen Range-Anfragen, deshalb holen wir die Datei
// in Abschnitten und reichen sie als einen Stream weiter. Der Browser bestimmt
// über die Rückpressung das Tempo.
const CHUNK = 4 * 1024 * 1024;

async function stream(req, res, id) {
  let src = await ytdlp.audioSource(id);
  const m = /bytes=(\d+)-(\d*)/.exec(req.headers.range || "");
  const start = m ? Number(m[1]) : 0;
  const wanted = m && m[2] ? Number(m[2]) : Infinity;

  // Abbruch durch den Browser (Seek/Songwechsel) erkennen: res, nicht req –
  // req "close" feuert schon, sobald die Anfrage gelesen ist.
  const ac = new AbortController();
  res.on("close", () => {
    if (!res.writableFinished) ac.abort();
  });

  // Frisch geholte URLs lehnt googlevideo oft für ein paar Sekunden mit 403 ab,
  // danach funktioniert dieselbe URL. Deshalb erst warten und wiederholen,
  // und nur im Notfall eine neue URL holen (die wäre ja wieder frisch).
  const RETRY_DELAYS = [1000, 2000, 3000, 4000];
  const rejected = (r) => r.status === 403 || r.status === 410;
  async function pull(s, e) {
    let r = await fetch(src.url, { headers: { ...src.headers, Range: `bytes=${s}-${e}` }, signal: ac.signal });
    for (let i = 0; rejected(r) && i < RETRY_DELAYS.length; i++) {
      await r.body?.cancel();
      if (i === 2) {
        console.warn(`${id}: googlevideo ${r.status} bei bytes=${s}-, hole URL neu`);
        ytdlp.forget(id);
        src = await ytdlp.audioSource(id);
      }
      await sleep(RETRY_DELAYS[i], ac.signal);
      r = await fetch(src.url, { headers: { ...src.headers, Range: `bytes=${s}-${e}` }, signal: ac.signal });
    }
    return r;
  }

  const firstEnd = Math.min(wanted, start + CHUNK - 1);
  const first = await pull(start, firstEnd);
  if (!first.ok && first.status !== 416) console.warn(`${id}: googlevideo ${first.status} (${src.format}), gebe auf`);
  if (first.status === 416) {
    res.writeHead(416, { "Content-Range": `bytes */${src.length || "*"}` });
    return res.end();
  }
  if (!first.ok) {
    await first.body?.cancel();
    return sendJson(res, { error: `Stream-Fehler ${first.status}` }, 502);
  }

  const total = src.length || Number(first.headers.get("content-range")?.split("/")[1]) || 0;
  const headers = {
    "Content-Type": src.mime,
    "Accept-Ranges": "bytes",
    "Cache-Control": "private, max-age=3600",
  };
  if (!total) {
    // Länge unbekannt: nur das weitergeben, was kam
    res.writeHead(206, { ...headers, "Content-Range": first.headers.get("content-range") || "" });
    return pipeline(Readable.fromWeb(first.body), res).catch(() => {});
  }
  const end = Math.min(wanted, total - 1);
  res.writeHead(m ? 206 : 200, {
    ...headers,
    "Content-Length": end - start + 1,
    ...(m ? { "Content-Range": `bytes ${start}-${end}/${total}` } : {}),
  });

  async function* chunks() {
    yield* first.body;
    for (let pos = firstEnd + 1; pos <= end; pos += CHUNK) {
      const r = await pull(pos, Math.min(end, pos + CHUNK - 1));
      if (!r.ok) throw new Error(`Chunk ${pos}: ${r.status}`);
      yield* r.body;
    }
  }
  try {
    await pipeline(Readable.from(chunks()), res);
  } catch {
    // Browser hat abgebrochen (Seek/Songwechsel) oder YouTube hat abgelehnt
    ac.abort();
    res.destroy();
  }
}

// ---------- API ----------
async function api(req, res, url) {
  const p = url.searchParams;
  switch (url.pathname.slice(5)) {
    case "home":
      return sendJson(res, await cached("home", 30 * 60, yt.home), 200, 300);
    case "search": {
      const q = (p.get("q") || "").slice(0, 200);
      return sendJson(res, await cached("search:" + q.toLowerCase(), 10 * 60, () => yt.search(q)));
    }
    case "suggest": {
      const q = (p.get("q") || "").slice(0, 100);
      return sendJson(res, await cached("suggest:" + q.toLowerCase(), 60 * 60, () => yt.suggest(q)), 200, 3600);
    }
    case "browse": {
      const id = p.get("id") || "";
      return sendJson(res, await cached("browse:" + id, 60 * 60, () => yt.browse(id)));
    }
    case "next": {
      const id = p.get("id") || "";
      const list = p.get("list") || "";
      return sendJson(res, await cached(`next:${id}:${list}`, 10 * 60, () => yt.upNext(id, list || undefined)));
    }
    case "stream":
      return stream(req, res, p.get("id") || "");
    case "prefetch": {
      // Holt die URL des nächsten Songs vorab, damit sie beim Abspielen nicht mehr „frisch“ ist
      const id = p.get("id") || "";
      ytdlp.audioSource(id).catch(() => {});
      return sendJson(res, { ok: true });
    }
    case "health":
      // Für die spätere Statusseite
      return sendJson(res, {
        ok: true,
        started: STARTED,
        ytdlp: await cached("ytdlp-version", 3600, ytdlp.version),
        streams: ytdlp.stats,
      });
    case "check": {
      // Prüft einmal komplett: URL holen und ein Stück hinter dem 1. MB laden
      const id = p.get("id") || "Jb6gcoR266U";
      const t0 = Date.now();
      let attempts = 0;
      let src, r, len;
      while (attempts < 2) {
        attempts++;
        ytdlp.forget(id);
        src = await ytdlp.audioSource(id);
        r = await fetch(src.url, { headers: { ...src.headers, Range: "bytes=1500000-1599999" } });
        len = (await r.arrayBuffer()).byteLength;
        if (r.status === 206) break;
      }
      return sendJson(res, { ok: r.status === 206 && len === 100000, id, format: src.format, status: r.status, bytes: len, attempts, ms: Date.now() - t0 });
    }
    default:
      return sendJson(res, { error: "Unbekannter Endpunkt" }, 404);
  }
}

// ---------- Statische Dateien ----------
const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".svg": "image/svg+xml",
  ".webmanifest": "application/manifest+json",
  ".json": "application/json",
  ".png": "image/png",
  ".ico": "image/x-icon",
};

// Hängt an /style.css und /app.js einen kurzen Hash ihres Inhalts an.
// Wird einmal pro Prozess berechnet (Dateien ändern sich nur mit neuem Image).
let indexCache;
async function versionedIndex() {
  if (indexCache) return indexCache;
  const hash = async (f) => createHash("sha1").update(await readFile(join(PUBLIC, f))).digest("hex").slice(0, 10);
  let html = await readFile(join(PUBLIC, "index.html"), "utf8");
  for (const f of ["style.css", "app.js"]) html = html.replace(new RegExp(`(["'])/${f.replace(".", "\\.")}\\1`, "g"), `$1/${f}?v=${await hash(f)}$1`);
  indexCache = html;
  return html;
}

async function serveStatic(req, res, url) {
  let rel = decodeURIComponent(url.pathname);
  if (rel.endsWith("/")) rel += "index.html";
  const file = normalize(join(PUBLIC, rel));
  if (!file.startsWith(PUBLIC.replace(/[\\/]$/, "") + sep) && file !== PUBLIC) {
    res.writeHead(403);
    return res.end();
  }
  let path = file;
  let info = await stat(path).catch(() => null);
  if (!info?.isFile()) {
    // Single-Page-App: unbekannte Pfade → index.html
    path = join(PUBLIC, "index.html");
    info = await stat(path);
  }
  const type = TYPES[extname(path)] || "application/octet-stream";

  // index.html: CSS/JS mit Versions-Parameter ausliefern, damit kein Cache
  // (Browser, Cloudflare) nach einem Update alte Dateien zeigt
  if (path === join(PUBLIC, "index.html")) {
    const html = await versionedIndex();
    res.writeHead(200, { "Content-Type": type, "Content-Length": Buffer.byteLength(html), "Cache-Control": "no-cache" });
    return res.end(req.method === "HEAD" ? undefined : html);
  }
  // Versionierte Dateien ändern sich nie → lange cachen erlaubt
  const versioned = url.searchParams.has("v");

  res.writeHead(200, {
    "Content-Type": type,
    "Content-Length": info.size,
    // HTML/CSS/JS immer neu prüfen lassen, damit Updates sofort ankommen
    "Cache-Control": versioned
      ? "public, max-age=31536000, immutable"
      : /^text\/(html|css|javascript)/.test(type)
        ? "no-cache"
        : "public, max-age=3600",
    "Last-Modified": info.mtime.toUTCString(),
    "X-Content-Type-Options": "nosniff",
  });
  if (req.method === "HEAD") return res.end();
  createReadStream(path).pipe(res);
}

// ---------- Server ----------
const server = http.createServer(async (req, res) => {
  const url = new URL(req.url, "http://localhost");
  try {
    if (req.method !== "GET" && req.method !== "HEAD") {
      res.writeHead(405);
      return res.end();
    }
    if (url.pathname.startsWith("/api/")) return await api(req, res, url);
    return await serveStatic(req, res, url);
  } catch (e) {
    console.error(new Date().toISOString(), req.method, url.pathname, e.message);
    if (!res.headersSent) sendJson(res, { error: e.message || "Fehler" }, e.status || 500);
    else res.destroy();
  }
});

server.listen(PORT, () => console.log(`MuzicStream läuft auf Port ${PORT}`));
for (const sig of ["SIGTERM", "SIGINT"]) process.on(sig, () => server.close(() => process.exit(0)));
