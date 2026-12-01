// Holt über yt-dlp (mit bgutil-PO-Token-Provider) die direkte Audio-URL eines Songs.
// Die URL ist an die IP dieses Servers gebunden, deshalb wird das Audio auch
// über diesen Server ausgeliefert (siehe stream() in index.js).

import { spawn } from "node:child_process";

const BGUTIL_URL = process.env.BGUTIL_URL || "http://bgutil:4416";
// AAC (itag 140) zuerst: läuft in allen Browsern inkl. Safari/iOS
const FORMAT = process.env.AUDIO_FORMAT || "140/bestaudio[ext=m4a]/bestaudio";
const TIMEOUT_MS = 60_000;

const cache = new Map(); // videoId → { value, expires }
const inflight = new Map(); // videoId → Promise

export const stats = { resolved: 0, cached: 0, failed: 0, lastError: null, lastOk: null };

function run(args) {
  return new Promise((resolve, reject) => {
    const p = spawn("yt-dlp", args, { stdio: ["ignore", "pipe", "pipe"] });
    let out = "";
    let err = "";
    const timer = setTimeout(() => p.kill("SIGKILL"), TIMEOUT_MS);
    p.stdout.on("data", (d) => (out += d));
    p.stderr.on("data", (d) => (err += d));
    p.on("error", (e) => {
      clearTimeout(timer);
      reject(e);
    });
    p.on("close", (code) => {
      clearTimeout(timer);
      if (code === 0) resolve(out);
      else reject(new Error(lastErrorLine(err) || `yt-dlp beendet mit Code ${code}`));
    });
  });
}

const lastErrorLine = (s) =>
  s
    .split("\n")
    .filter((l) => /ERROR|WARNING/.test(l))
    .pop()
    ?.trim();

async function fetchSource(videoId) {
  const out = await run([
    "--no-playlist",
    "--no-warnings",
    "--no-progress",
    "-f",
    FORMAT,
    "--extractor-args",
    `youtubepot-bgutilhttp:base_url=${BGUTIL_URL}`,
    "-j",
    `https://music.youtube.com/watch?v=${videoId}`,
  ]);
  const j = JSON.parse(out);
  // Bei Einzelformat liegt die URL oben, sonst im ersten requested_format
  const f = j.url ? j : j.requested_formats?.[0];
  if (!f?.url) throw new Error("yt-dlp lieferte keine URL");
  const u = new URL(f.url);
  const expires = Number(u.searchParams.get("expire")) * 1000 || Date.now() + 3 * 3600_000;
  return {
    url: f.url,
    headers: f.http_headers || {},
    mime: f.ext === "webm" ? "audio/webm" : "audio/mp4",
    length: f.filesize || Number(u.searchParams.get("clen")) || undefined,
    format: f.format_id,
    duration: j.duration,
    expires,
  };
}

export function forget(videoId) {
  cache.delete(videoId);
}

export async function audioSource(videoId) {
  if (!/^[\w-]{11}$/.test(videoId || "")) {
    const e = new Error("Ungültige Video-ID");
    e.status = 400;
    throw e;
  }
  const hit = cache.get(videoId);
  if (hit && hit.expires > Date.now() + 5 * 60_000) {
    stats.cached++;
    return hit;
  }
  if (inflight.has(videoId)) return inflight.get(videoId);
  const p = fetchSource(videoId)
    .then((v) => {
      cache.set(videoId, v);
      stats.resolved++;
      stats.lastOk = new Date().toISOString();
      // Cache klein halten
      if (cache.size > 500) cache.delete(cache.keys().next().value);
      return v;
    })
    .catch((e) => {
      stats.failed++;
      stats.lastError = { at: new Date().toISOString(), videoId, message: e.message };
      throw e;
    })
    .finally(() => inflight.delete(videoId));
  inflight.set(videoId, p);
  return p;
}

export async function version() {
  try {
    return (await run(["--version"])).trim();
  } catch {
    return null;
  }
}
