// MuzicStream-Beispielquelle „Eigene Musik“ – die kleinstmögliche Quelle nach
// docs/SOURCE-API.md. Keine Abhängigkeiten, nur Node ≥ 20.
//
// Liest eine library.json mit Songs und liefert die Audiodateien aus einem Ordner aus.
// Start:  node server.js            (Port 8090, ./library.json, Ordner ./music)
// Optionen über Umgebungsvariablen: PORT, LIBRARY, SOURCE_NAME, SOURCE_PASSWORD, PUBLIC_URL

import http from "node:http";
import { createReadStream } from "node:fs";
import { readFile, stat } from "node:fs/promises";
import { createHmac, randomBytes, timingSafeEqual } from "node:crypto";
import { dirname, extname, join, normalize, resolve, sep } from "node:path";
import { sameTrack, norm } from "./match.js";

const PORT = Number(process.env.PORT) || 8090;
const LIBRARY = resolve(process.env.LIBRARY || "library.json");
const ROOT = dirname(LIBRARY);
const PASSWORD = process.env.SOURCE_PASSWORD || "";
const SECRET = process.env.SIGNING_SECRET || randomBytes(32).toString("hex");
const PUBLIC_URL = (process.env.PUBLIC_URL || "").replace(/\/$/, "");

const MIME = { ".mp3": ["audio/mpeg", "mp3"], ".m4a": ["audio/mp4", "aac"], ".aac": ["audio/aac", "aac"], ".ogg": ["audio/ogg", "vorbis"], ".opus": ["audio/ogg", "opus"], ".flac": ["audio/flac", "flac"],".jpg": ["image/jpeg"], ".jpeg": ["image/jpeg"], ".png": ["image/png"], ".webp": ["image/webp"] };

const CORS = {
  "Access-Control-Allow-Origin": "*",
  "Access-Control-Allow-Headers": "Authorization, Content-Type, Range",
  "Access-Control-Allow-Methods": "GET, POST, OPTIONS",
  "Access-Control-Expose-Headers": "Content-Length, Content-Range, Accept-Ranges",
};

// ---------- Bibliothek laden ----------
let lib = { name: "Eigene Musik", tracks: [] };
async function load() {
  lib = JSON.parse(await readFile(LIBRARY, "utf8"));
  lib.tracks = (lib.tracks || []).map((t, i) => ({ ...t, id: String(t.id ?? i + 1), artists: (t.artists || []).map((a) => (typeof a === "string" ? a : a.name)) }));
  console.log(`${lib.tracks.length} Songs aus ${LIBRARY} geladen`);
}

const base = (req) => PUBLIC_URL || `${req.headers["x-forwarded-proto"] || "http"}://${req.headers["x-forwarded-host"] || req.headers.host}`;
const fileUrl = (req, f) => (f ? (/^https?:/.test(f) ? f : `${base(req)}/files/${encodeURI(f)}`) : undefined);
const albumId = (t) => norm(`${t.album} ${t.artists[0]}`).replace(/ /g, "-");

const toTrack = (req, t) => ({
  id: t.id,
  type: "track",
  title: t.title,
  artists: t.artists.map((name) => ({ name })),
  album: t.album ? { id: albumId(t), title: t.album } : undefined,
  duration: t.duration,
  cover: fileUrl(req, t.cover),
  isrc: t.isrc,
});

// ---------- Signierte Links (nur mit Passwort nötig) ----------
const sign = (p, exp) => createHmac("sha256", SECRET).update(`${p}.${exp}`).digest("base64url");
const safeEq = (a, b) => a.length === b.length && timingSafeEqual(Buffer.from(a), Buffer.from(b));

// ---------- Antworten ----------
function json(res, data, status = 200) {
  const body = JSON.stringify(data);
  res.writeHead(status, { ...CORS, "Content-Type": "application/json; charset=utf-8", "Content-Length": Buffer.byteLength(body) });
  res.end(body);
}

async function body(req) {
  let s = "";
  for await (const c of req) if ((s += c).length > 65536) break;
  try {
    return s ? JSON.parse(s) : {};
  } catch {
    return {};
  }
}

async function serveFile(req, res, rel) {
  const file = normalize(join(ROOT, rel));
  if (!file.startsWith(ROOT + sep)) return json(res, { error: "Verboten" }, 403);
  const info = await stat(file).catch(() => null);
  if (!info?.isFile()) return json(res, { error: "Nicht gefunden" }, 404);
  const type = MIME[extname(file).toLowerCase()]?.[0] || "application/octet-stream";
  const m = /bytes=(\d*)-(\d*)/.exec(req.headers.range || "");
  let start = 0;
  let end = info.size - 1;
  if (m) {
    start = m[1] ? Number(m[1]) : info.size - Number(m[2]);
    end = m[1] && m[2] ? Math.min(Number(m[2]), end) : end;
    if (start > end) {
      res.writeHead(416, { ...CORS, "Content-Range": `bytes */${info.size}` });
      return res.end();
    }
  }
  res.writeHead(m ? 206 : 200, {
    ...CORS,
    "Content-Type": type,
    "Accept-Ranges": "bytes",
    "Content-Length": end - start + 1,
    ...(m ? { "Content-Range": `bytes ${start}-${end}/${info.size}` } : {}),
  });
  if (req.method === "HEAD") return res.end();
  createReadStream(file, { start, end }).pipe(res);
}

// ---------- Routen ----------
async function route(req, res, url) {
  const seg = url.pathname.split("/").filter(Boolean).map(decodeURIComponent);
  const find = (id) => lib.tracks.find((t) => t.id === id);

  if (url.pathname === "/muzic.json")
    return json(res, { muzic: 1, name: process.env.SOURCE_NAME || lib.name, description: lib.description, auth: PASSWORD ? "password" : "none", features: ["search", "album", "lookup"], contact: lib.contact });

  if (seg[0] === "files") {
    const rel = seg.slice(1).join("/");
    const isAudio = !!MIME[extname(rel).toLowerCase()]?.[1];
    if (PASSWORD && isAudio) {
      const exp = url.searchParams.get("exp");
      if (!exp || exp < Date.now() / 1000 || !safeEq(sign(rel, exp), url.searchParams.get("sig") || "")) return json(res, { error: "Link abgelaufen" }, 403);
    }
    return serveFile(req, res, rel);
  }

  if (PASSWORD && !safeEq((req.headers.authorization || "").replace(/^Bearer /, ""), PASSWORD)) return json(res, { error: "Passwort falsch" }, 401);

  switch (seg[0]) {
    case "search": {
      const q = norm(url.searchParams.get("q"));
      const hits = lib.tracks.filter((t) => norm(`${t.title} ${t.artists.join(" ")} ${t.album || ""}`).includes(q));
      const albums = [...new Map(hits.filter((t) => t.album).map((t) => [albumId(t), { id: albumId(t), type: "album", title: t.album, artists: [{ name: t.artists[0] }], cover: fileUrl(req, t.cover) }])).values()];
      return json(res, { tracks: hits.slice(0, 30).map((t) => toTrack(req, t)), albums, artists: [], playlists: [] });
    }
    case "album": {
      const tracks = lib.tracks.filter((t) => albumId(t) === seg[1]);
      if (!tracks.length) return json(res, { error: "Album nicht gefunden" }, 404);
      const t = tracks[0];
      return json(res, { album: { id: seg[1], type: "album", title: t.album, artists: [{ name: t.artists[0] }], cover: fileUrl(req, t.cover) }, tracks: tracks.map((x) => toTrack(req, x)) });
    }
    case "track": {
      const t = find(seg[1]);
      if (!t) return json(res, { error: "Song nicht gefunden" }, 404);
      const [mime, codec] = MIME[extname(t.file).toLowerCase()] || ["audio/mpeg", "mp3"];
      return json(res, { track: toTrack(req, t), formats: [{ codec, bitrate: t.bitrate ?? null, mime }] });
    }
    case "stream": {
      const t = find(seg[1]);
      if (!t) return json(res, { error: "Song nicht gefunden" }, 404);
      const [mime, codec] = MIME[extname(t.file).toLowerCase()] || ["audio/mpeg", "mp3"];
      const exp = Math.floor(Date.now() / 1000) + 6 * 3600;
      const q = PASSWORD ? `?exp=${exp}&sig=${sign(t.file, exp)}` : "";
      return json(res, { url: fileUrl(req, t.file) + q, mime, codec, bitrate: t.bitrate ?? null, expires: exp });
    }
    case "lookup": {
      const { tracks = [] } = await body(req);
      const results = tracks.slice(0, 25).map((w) => {
        const want = { ...w, artists: (w.artists || []).map((a) => (typeof a === "string" ? { name: a } : a)) };
        const t = lib.tracks.find((x) => sameTrack({ ...x, artists: x.artists.map((name) => ({ name })) }, want));
        return t ? toTrack(req, t) : null;
      });
      return json(res, { results });
    }
    default:
      return json(res, { error: "Unbekannter Endpunkt" }, 404);
  }
}

await load();
http
  .createServer(async (req, res) => {
    const url = new URL(req.url, "http://localhost");
    if (req.method === "OPTIONS") {
      res.writeHead(204, CORS);
      return res.end();
    }
    try {
      await route(req, res, url);
    } catch (e) {
      console.error(e);
      if (!res.headersSent) json(res, { error: e.message }, 500);
    }
  })
  .listen(PORT, () => console.log(`Quelle läuft auf http://localhost:${PORT} (für den Player braucht es HTTPS davor)`));
