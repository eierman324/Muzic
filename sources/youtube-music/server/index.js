// Muzic-Quelle „YouTube Music“ – Umsetzung von docs/SOURCE-API.md (Version 1)
//
// Metadaten kommen aus der internen YouTube-Music-API (yt.js), die Audio-URLs
// per yt-dlp (ytdlp.js). Das Audio wird über diesen Server
// ausgeliefert, weil YouTube die URLs an die IP des Servers bindet.

import http from "node:http";
import { createHmac, randomBytes, timingSafeEqual } from "node:crypto";
import { Readable } from "node:stream";
import { pipeline } from "node:stream/promises";

import * as yt from "./yt.js";
import * as ytdlp from "./ytdlp.js";
import { sameTrack } from "./match.js";

const PORT = Number(process.env.PORT) || 8080;
const NAME = process.env.SOURCE_NAME || "YouTube Music";
const SHORT = process.env.SOURCE_SHORT || (NAME === "YouTube Music" ? "YTM" : undefined);
const PASSWORD = process.env.SOURCE_PASSWORD || "";
const SECRET = process.env.SIGNING_SECRET || randomBytes(32).toString("hex");
const PUBLIC_URL = (process.env.PUBLIC_URL || "").replace(/\/$/, "");
const CONTACT = process.env.SOURCE_CONTACT || undefined;
const STREAM_TTL = 6 * 3600; // Gültigkeit signierter Audio-URLs in Sekunden
const STARTED = new Date().toISOString();

const FORMAT = { codec: "aac", bitrate: 128, mime: "audio/mp4" };

// ---------- Hilfen ----------
const CORS = {
  "Access-Control-Allow-Origin": "*",
  "Access-Control-Allow-Headers": "Authorization, Content-Type, Range",
  "Access-Control-Allow-Methods": "GET, POST, OPTIONS",
  "Access-Control-Expose-Headers": "Content-Length, Content-Range, Accept-Ranges",
  "Access-Control-Max-Age": "86400",
};

function sendJson(res, data, status = 200, maxAge = 0) {
  const body = JSON.stringify(data);
  res.writeHead(status, {
    ...CORS,
    "Content-Type": "application/json; charset=utf-8",
    "Cache-Control": maxAge ? `public, max-age=${maxAge}` : "no-store",
    "Content-Length": Buffer.byteLength(body),
  });
  res.end(body);
}

class HttpError extends Error {
  constructor(status, message) {
    super(message);
    this.status = status;
  }
}

const jsonCache = new Map();
async function cached(key, ttlSec, produce) {
  const hit = jsonCache.get(key);
  if (hit && hit.expires > Date.now()) return hit.value;
  const value = await produce();
  jsonCache.set(key, { value, expires: Date.now() + ttlSec * 1000 });
  if (jsonCache.size > 2000) jsonCache.delete(jsonCache.keys().next().value);
  return value;
}

async function readJson(req, limit = 64 * 1024) {
  let size = 0;
  const parts = [];
  for await (const c of req) {
    size += c.length;
    if (size > limit) throw new HttpError(413, "Anfrage zu groß");
    parts.push(c);
  }
  if (!size) return {};
  try {
    return JSON.parse(Buffer.concat(parts).toString("utf8"));
  } catch {
    throw new HttpError(400, "Ungültiges JSON");
  }
}

const sleep = (ms, signal) =>
  new Promise((resolve, reject) => {
    const t = setTimeout(resolve, ms);
    signal?.addEventListener("abort", () => {
      clearTimeout(t);
      reject(new Error("abgebrochen"));
    });
  });

// ---------- Umwandlung in die Objekte des Standards ----------
const parseDuration = (s) => {
  if (typeof s === "number") return s;
  if (!s || !/^\d+(:\d{2}){1,2}$/.test(s)) return undefined;
  return s.split(":").reduce((a, n) => a * 60 + Number(n), 0);
};
const yearOf = (s) => Number(/\b(19|20)\d{2}\b/.exec(s || "")?.[0]) || undefined;
const artistsOf = (i, fallback) => {
  if (i.artists?.length) return i.artists.map((a) => ({ id: a.browseId, name: a.name }));
  const name = (fallback ?? i.subtitle ?? "").split(" • ")[0].trim();
  return [{ name: name || "Unbekannt" }];
};

function toTrack(i, ctx = {}) {
  if (!i.videoId) return null;
  return {
    id: i.videoId,
    type: "track",
    title: i.title,
    artists: artistsOf(i, ctx.artist),
    album: i.album ? { id: i.album.browseId, title: i.album.name } : ctx.album,
    duration: parseDuration(i.duration),
    cover: i.thumb || ctx.cover,
    explicit: !!i.explicit,
    ytId: i.videoId,
  };
}

function toItem(i) {
  switch (i.type) {
    case "song":
      return toTrack(i);
    case "album":
      return { id: i.browseId, type: "album", title: i.title, artists: artistsOf(i), cover: i.thumb, year: yearOf(i.subtitle) };
    case "playlist":
      return i.browseId || i.playlistId ? { id: i.browseId || i.playlistId, type: "playlist", title: i.title, subtitle: i.subtitle || undefined, cover: i.thumb } : null;
    case "artist":
      return i.browseId ? { id: i.browseId, type: "artist", name: i.title, cover: i.thumb } : null;
    default:
      return null;
  }
}

const sectionsOut = (sections) =>
  sections
    .map((s) => ({ title: s.title || "", items: s.items.map(toItem).filter(Boolean) }))
    .filter((s) => s.items.length);

function uniqueById(list) {
  const seen = new Set();
  return list.filter((x) => x && !seen.has(x.type + x.id) && seen.add(x.type + x.id));
}

// ---------- Endpunkte ----------
const manifest = () => ({
  muzic: 1,
  name: NAME,
  short: SHORT,
  description: "Musik aus YouTube Music, abgespielt über diese Quelle (yt-dlp + bgutil).",
  auth: PASSWORD ? "password" : "none",
  features: ["search", "home", "album", "artist", "playlist", "radio", "suggest", "lookup"],
  formats: [{ codec: FORMAT.codec, bitrate: FORMAT.bitrate }],
  contact: CONTACT,
});

async function search(q) {
  q = (q || "").trim().slice(0, 200);
  if (!q) throw new HttpError(400, "Parameter q fehlt");
  return cached("search:" + q.toLowerCase(), 600, async () => {
    const r = await yt.search(q);
    const all = r.sections.flatMap((s) => s.items);
    // Einträge ohne Künstler (z. B. Top-Ergebnis) nach hinten, damit beim
    // Entfernen von Doppelten die vollständige Variante bleibt
    const known = (x) => (x.type === "track" && x.artists[0]?.name === "Unbekannt" ? 1 : 0);
    const items = all
      .map(toItem)
      .filter(Boolean)
      .map((x, i) => [x, i])
      .sort((a, b) => known(a[0]) - known(b[0]) || a[1] - b[1])
      .map(([x]) => x);
    return {
      tracks: uniqueById(items.filter((x) => x.type === "track")).slice(0, 30),
      albums: uniqueById(items.filter((x) => x.type === "album")),
      artists: uniqueById(items.filter((x) => x.type === "artist")),
      playlists: uniqueById(items.filter((x) => x.type === "playlist")),
    };
  });
}

async function browseTracks(id) {
  const b = await cached("browse:" + id, 3600, () => yt.browse(id));
  const h = b.header || {};
  const ctx = { artist: h.artists?.[0]?.name || h.strapline, cover: h.thumb };
  const tracks = b.sections.filter((s) => s.items.some((i) => i.videoId)).flatMap((s) => s.items.filter((i) => i.videoId));
  return { b, h, ctx, tracks };
}

async function album(id) {
  const { h, ctx, tracks } = await browseTracks(id);
  const al = { id, type: "album", title: h.title, artists: h.artists?.length ? h.artists.map((a) => ({ id: a.browseId, name: a.name })) : [{ name: ctx.artist || "Unbekannt" }], cover: h.thumb, year: yearOf(h.subtitle) };
  return { album: al, tracks: tracks.map((t) => toTrack(t, { ...ctx, album: { id, title: h.title } })).filter(Boolean) };
}

async function playlist(id) {
  const { h, tracks } = await browseTracks(id);
  return { playlist: { id, type: "playlist", title: h.title, subtitle: h.subtitle || undefined, cover: h.thumb }, tracks: tracks.map((t) => toTrack(t)).filter(Boolean) };
}

async function artist(id) {
  const b = await cached("browse:" + id, 3600, () => yt.browse(id));
  const h = b.header || {};
  return { artist: { id, type: "artist", name: h.title, cover: h.thumb }, sections: sectionsOut(b.sections) };
}

async function radio(id) {
  const r = await cached("next:" + id, 600, () => yt.upNext(id));
  return { tracks: r.items.map((t) => toTrack(t)).filter(Boolean) };
}

async function track(id) {
  const r = await cached("next:" + id, 600, () => yt.upNext(id));
  const t = r.items.find((x) => x.videoId === id) || r.items[0];
  if (!t || t.videoId !== id) throw new HttpError(404, "Song nicht gefunden");
  return { track: toTrack(t), formats: [FORMAT] };
}

// Signierte Audio-URL (funktioniert ohne Header, also auch im <audio>-Element)
const sign = (id, exp) => createHmac("sha256", SECRET).update(`${id}.${exp}`).digest("base64url");
function checkSig(id, exp, sig) {
  if (!PASSWORD) return true;
  if (!exp || Number(exp) < Date.now() / 1000 || !sig) return false;
  const a = Buffer.from(sign(id, exp));
  const b = Buffer.from(String(sig));
  return a.length === b.length && timingSafeEqual(a, b);
}

function baseUrl(req) {
  if (PUBLIC_URL) return PUBLIC_URL;
  const host = (req.headers["x-forwarded-host"] || req.headers.host || "").split(",")[0].trim();
  // Ohne Proxy-Header: lokal (z. B. aus der Desktop-App) http, sonst https
  const local = /^(localhost|127\.0\.0\.1|\[::1\])(:\d+)?$/.test(host);
  const proto = (req.headers["x-forwarded-proto"] || (local ? "http" : "https")).split(",")[0].trim();
  return `${proto}://${host}`;
}

function streamInfo(req, id) {
  if (!/^[\w-]{11}$/.test(id)) throw new HttpError(400, "Ungültige ID");
  // URL schon jetzt im Hintergrund holen, dann startet die Wiedergabe schneller
  ytdlp.audioSource(id).catch(() => {});
  const exp = Math.floor(Date.now() / 1000) + STREAM_TTL;
  const q = PASSWORD ? `?exp=${exp}&sig=${sign(id, exp)}` : "";
  return { url: `${baseUrl(req)}/audio/${id}${q}`, ...FORMAT, expires: exp };
}

async function lookup(body) {
  const list = Array.isArray(body.tracks) ? body.tracks.slice(0, 25) : [];
  const results = new Array(list.length).fill(null);
  let next = 0;
  const worker = async () => {
    while (next < list.length) {
      const i = next++;
      const want = list[i] || {};
      want.artists = (want.artists || []).map((a) => (typeof a === "string" ? { name: a } : a));
      try {
        if (want.ytId && /^[\w-]{11}$/.test(want.ytId)) {
          results[i] = (await track(want.ytId)).track;
          continue;
        }
        if (!want.title) continue;
        const r = await search(`${want.title} ${want.artists[0]?.name || ""}`.trim());
        results[i] = r.tracks.find((t) => sameTrack(t, want)) || null;
      } catch {
        results[i] = null;
      }
    }
  };
  await Promise.all([worker(), worker(), worker(), worker()]);
  return { results };
}

// ---------- Audio ----------
// googlevideo mag keine riesigen Range-Anfragen, deshalb holen wir die Datei
// in Abschnitten und reichen sie als einen Stream weiter. Der Browser bestimmt
// über die Rückpressung das Tempo.
const CHUNK = 4 * 1024 * 1024;

async function audio(req, res, id) {
  let src = await ytdlp.audioSource(id);
  const m = /bytes=(\d+)-(\d*)/.exec(req.headers.range || "");
  const start = m ? Number(m[1]) : 0;
  const wanted = m && m[2] ? Number(m[2]) : Infinity;

  const ac = new AbortController();
  res.on("close", () => {
    if (!res.writableFinished) ac.abort();
  });

  // Frisch geholte URLs lehnt googlevideo oft für ein paar Sekunden mit 403 ab,
  // danach funktioniert dieselbe URL. Deshalb erst warten und wiederholen.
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
  if (first.status === 416) {
    res.writeHead(416, { ...CORS, "Content-Range": `bytes */${src.length || "*"}` });
    return res.end();
  }
  if (!first.ok) {
    console.warn(`${id}: googlevideo ${first.status} (${src.format}), gebe auf`);
    await first.body?.cancel();
    return sendJson(res, { error: `Stream-Fehler ${first.status}` }, 502);
  }

  const total = src.length || Number(first.headers.get("content-range")?.split("/")[1]) || 0;
  const headers = { ...CORS, "Content-Type": src.mime, "Accept-Ranges": "bytes", "Cache-Control": "private, max-age=3600" };
  if (!total) {
    res.writeHead(206, { ...headers, "Content-Range": first.headers.get("content-range") || "" });
    return pipeline(Readable.fromWeb(first.body), res).catch(() => {});
  }
  const end = Math.min(wanted, total - 1);
  res.writeHead(m ? 206 : 200, {
    ...headers,
    "Content-Length": end - start + 1,
    ...(m ? { "Content-Range": `bytes ${start}-${end}/${total}` } : {}),
  });
  if (req.method === "HEAD") {
    await first.body?.cancel();
    return res.end();
  }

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
    ac.abort();
    res.destroy();
  }
}

// ---------- Infoseite unter / ----------
const infoPage = (req) => `<!doctype html><html lang="de"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>${NAME} – Muzic-Quelle</title>
<style>body{margin:0;min-height:100vh;display:grid;place-items:center;background:#192332;color:#e7eef6;font:18px/1.5 system-ui,sans-serif}
main{max-width:560px;padding:32px;background:#243650;border-radius:13.5px;margin:16px}h1{color:#f0484e;font-size:24px;margin:0 0 8px}
code{background:#121a26;padding:3px 8px;border-radius:6px;word-break:break-all}p{color:#c8d2df}</style></head>
<body><main><h1>${NAME}</h1><p>Das ist eine <b>Muzic-Quelle</b>, keine Website zum Ansehen.</p>
<p>Füge diese Adresse in Muzic unter „Quellen“ hinzu:</p><p><code>${baseUrl(req)}</code></p>
${PASSWORD ? "<p>Diese Quelle ist mit einem Passwort geschützt.</p>" : ""}</main></body></html>`;

// ---------- Routing ----------
function authorized(req) {
  if (!PASSWORD) return true;
  const h = req.headers.authorization || "";
  const got = Buffer.from(h.startsWith("Bearer ") ? h.slice(7) : "");
  const want = Buffer.from(PASSWORD);
  return got.length === want.length && timingSafeEqual(got, want);
}

async function route(req, res, url) {
  const path = url.pathname.replace(/\/+$/, "") || "/";
  const seg = path.split("/").filter(Boolean).map(decodeURIComponent);
  const q = url.searchParams;

  if (path === "/") {
    const html = infoPage(req);
    res.writeHead(200, { ...CORS, "Content-Type": "text/html; charset=utf-8", "Content-Length": Buffer.byteLength(html) });
    return res.end(html);
  }
  if (path === "/muzic.json") return sendJson(res, manifest(), 200, 300);
  if (path === "/health") return sendJson(res, { ok: true, started: STARTED, ytdlp: await cached("v", 3600, ytdlp.version), streams: ytdlp.stats });
  if (seg[0] === "audio" && seg[1]) {
    if (!checkSig(seg[1], q.get("exp"), q.get("sig"))) throw new HttpError(403, "Link abgelaufen oder ungültig");
    return audio(req, res, seg[1]);
  }

  if (!authorized(req)) throw new HttpError(401, "Passwort fehlt oder ist falsch");

  const post = req.method === "POST";
  switch (seg[0]) {
    case "search":
      return sendJson(res, await search(q.get("q")));
    case "suggest":
      return sendJson(res, await cached("suggest:" + (q.get("q") || "").toLowerCase(), 3600, () => yt.suggest((q.get("q") || "").slice(0, 100))), 200, 3600);
    case "home":
      return sendJson(res, await cached("home", 1800, async () => ({ sections: sectionsOut((await yt.home()).sections) })), 200, 300);
    case "album":
      return sendJson(res, await album(seg[1]));
    case "playlist":
      return sendJson(res, await playlist(seg[1]));
    case "artist":
      return sendJson(res, await artist(seg[1]));
    case "radio":
      return sendJson(res, await radio(seg[1]));
    case "track":
      return sendJson(res, await track(seg[1]));
    case "stream":
      if (!post) throw new HttpError(405, "Bitte POST verwenden");
      await readJson(req);
      return sendJson(res, streamInfo(req, seg[1] || ""));
    case "lookup":
      if (!post) throw new HttpError(405, "Bitte POST verwenden");
      return sendJson(res, await lookup(await readJson(req)));
    default:
      throw new HttpError(404, "Unbekannter Endpunkt");
  }
}

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url, "http://localhost");
  try {
    if (req.method === "OPTIONS") {
      res.writeHead(204, CORS);
      return res.end();
    }
    if (!["GET", "HEAD", "POST"].includes(req.method)) throw new HttpError(405, "Methode nicht erlaubt");
    await route(req, res, url);
  } catch (e) {
    if (!e.status) console.error(new Date().toISOString(), req.method, url.pathname, e.message);
    if (!res.headersSent) sendJson(res, { error: e.message || "Fehler" }, e.status || 500);
    else res.destroy();
  }
});

server.listen(PORT, () => console.log(`Muzic-Quelle „${NAME}“ läuft auf Port ${PORT}${PASSWORD ? " (mit Passwort)" : ""}`));
for (const sig of ["SIGTERM", "SIGINT"]) process.on(sig, () => server.close(() => process.exit(0)));
