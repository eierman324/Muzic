// Löst eine Video-ID im Browser in eine abspielbare googlevideo-URL auf.
//
// Ablauf:
// 1. BotGuard (Googles Bot-Prüfung) läuft hier im Browser und liefert ein
//    Integrity-Token. Daraus erzeugt der WebPO-Minter pro Video ein PO-Token.
// 2. youtubei.js fragt /player (über den Worker-Proxy wegen CORS) mit dem
//    PO-Token an und entschlüsselt die Stream-URL (n/sig) mit YouTubes
//    Player-Skript – dafür braucht es eval, das Workers nicht dürfen.
// 3. Der Worker holt das Audio dann über /api/stream?u=… ab.

import { Innertube, Platform, UniversalCache } from "./vendor/youtubei.js";
import { BotGuardClient } from "./vendor/bgutils/exports/botguard.js";
import { WebPoMinter } from "./vendor/bgutils/exports/webpo.js";

const REQUEST_KEY = "O43z0dpjhgX20SCx4KAo";
const GOOG_API_KEY = "AIzaSyDyT5W0Jh49F30Pqqtyfdf7pDLFKLJoAnw";

// Reihenfolge der Clients. Stand Dez. 2026 liefert nur YTMUSIC noch direkte
// URLs (MWEB nur SABR, WEB_EMBEDDED „unavailable“). YTMUSIC braucht für mehr
// als das erste ~1 MB ein gültiges PO-Token.
export const CLIENTS = ["YTMUSIC", "MWEB", "WEB_EMBEDDED"];

// youtubei.js ruft das hier auf, um Code aus dem Player-Skript auszuführen
Platform.shim.eval = async (data) => new Function(data.output)();

const log = [];
const note = (msg) => {
  log.push(`${new Date().toLocaleTimeString("de-DE")} ${msg}`);
  if (log.length > 50) log.shift();
};
export const resolverLog = () => [...log];

// Header, die der Browser nicht setzen darf, gehen kodiert an den Worker
const b64 = (s) => btoa(unescape(encodeURIComponent(s)));
export async function proxyFetch(input, init = {}) {
  const isReq = typeof Request !== "undefined" && input instanceof Request;
  const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
  const method = (init.method || (isReq ? input.method : "GET")).toUpperCase();
  const headers = new Headers(isReq ? input.headers : undefined);
  new Headers(init.headers || {}).forEach((v, k) => headers.set(k, v));
  let body = init.body;
  if (body === undefined && isReq && method !== "GET" && method !== "HEAD") body = await input.arrayBuffer();
  const h = {};
  headers.forEach((v, k) => (h[k] = v));
  return fetch("/api/yt?u=" + encodeURIComponent(url), {
    method,
    body: method === "GET" || method === "HEAD" ? undefined : body,
    headers: { "x-yt-headers": b64(JSON.stringify(h)), "content-type": headers.get("content-type") || "text/plain" },
  });
}

// ---------- Innertube-Sitzung ----------
let ytPromise;
export function innertube() {
  ytPromise ||= Innertube.create({
    fetch: proxyFetch,
    cache: new UniversalCache(true),
    lang: "de",
    location: "DE",
    retrieve_player: true,
  }).catch((e) => {
    ytPromise = null;
    throw e;
  });
  return ytPromise;
}

// ---------- BotGuard / PO-Token ----------
let minterState; // { minter, expires } | Promise

export async function createMinter() {
  const t0 = performance.now();
  const yt = await innertube();
  const challenge = await yt.getAttestationChallenge("ENGAGEMENT_TYPE_UNBOUND");
  const bg = challenge.bg_challenge;
  if (!bg) throw new Error("Keine BotGuard-Challenge erhalten");

  const iurl = bg.interpreter_url.private_do_not_access_or_else_trusted_resource_url_wrapped_value;
  const interpreter = await (await proxyFetch(iurl.startsWith("//") ? "https:" + iurl : iurl)).text();
  // Googles BotGuard-VM laden (wie auf youtube.com)
  new Function(interpreter)();

  const client = await BotGuardClient.create({ program: bg.program, globalName: bg.global_name, globalObject: globalThis });
  const webPoSignalOutput = [];
  const botguardResponse = await client.snapshot({ webPoSignalOutput });

  const res = await proxyFetch("https://www.youtube.com/api/jnn/v1/GenerateIT", {
    method: "POST",
    headers: {
      "content-type": "application/json+protobuf",
      "x-goog-api-key": GOOG_API_KEY,
      "x-user-agent": "grpc-web-javascript/0.1",
    },
    body: JSON.stringify([REQUEST_KEY, botguardResponse]),
  });
  const [integrityToken, ttl] = await res.json();
  if (!integrityToken)
    throw new Error(
      webPoSignalOutput.length
        ? "Kein Integrity-Token erhalten"
        : "BotGuard hat diesen Browser nicht akzeptiert (kein Integrity-Token). Typisch für ferngesteuerte oder stark abgeschirmte Browser."
    );
  const minter = await WebPoMinter.create({ integrityToken }, webPoSignalOutput);
  note(`BotGuard bereit in ${Math.round(performance.now() - t0)} ms (TTL ${ttl}s)`);
  return { minter, expires: Date.now() + Math.max(300, (ttl || 3600) * 0.9) * 1000 };
}

export async function getMinter() {
  if (minterState && !(minterState instanceof Promise) && minterState.expires > Date.now()) return minterState.minter;
  if (!(minterState instanceof Promise)) {
    minterState = createMinter().then(
      (s) => (minterState = s),
      (e) => {
        minterState = null;
        throw e;
      }
    );
  }
  return (await minterState).minter;
}

// Schon beim Laden der Seite vorbereiten, damit der erste Song schneller startet
export function warmUp() {
  getMinter().catch((e) => note("BotGuard-Fehler: " + e.message));
}

// ---------- Auflösen ----------
const cache = new Map(); // videoId → { url, mime, length, expires }

export function forget(videoId) {
  cache.delete(videoId);
}

export async function resolve(videoId) {
  const hit = cache.get(videoId);
  if (hit && hit.expires > Date.now() + 60_000) return hit;

  const yt = await innertube();
  let pot;
  try {
    pot = await (await getMinter()).mintAsWebsafeString(videoId);
  } catch (e) {
    note("PO-Token fehlgeschlagen: " + e.message);
  }

  const errors = [];
  for (const client of CLIENTS) {
    if (!pot && client === "YTMUSIC") {
      errors.push("YTMUSIC: ohne PO-Token bricht der Stream nach ~1 MB ab");
      continue;
    }
    try {
      const info = await yt.getBasicInfo(videoId, { client, po_token: pot });
      const ps = info.playability_status;
      if (ps?.status !== "OK") {
        errors.push(`${client}: ${ps?.status} ${ps?.reason || ""}`.trim());
        continue;
      }
      const audio = (info.streaming_data?.adaptive_formats || []).filter((f) => f.has_audio && !f.has_video);
      const f = audio.find((x) => x.itag === 140) || audio.find((x) => x.mime_type?.startsWith("audio/mp4")) || audio[0];
      if (!f) {
        errors.push(`${client}: keine Audio-Formate`);
        continue;
      }
      let url = await f.decipher(yt.session.player);
      const u = new URL(url);
      if (pot && !u.searchParams.has("pot")) u.searchParams.set("pot", pot);
      url = u.toString();
      const expires = Number(u.searchParams.get("expire")) * 1000 || Date.now() + 3 * 3600_000;
      const out = { url, mime: f.mime_type?.split(";")[0] || "audio/mp4", length: f.content_length, client, expires };
      cache.set(videoId, out);
      note(`${videoId} über ${client}${pot ? " mit PO-Token" : ""}`);
      return out;
    } catch (e) {
      errors.push(`${client}: ${e.message}`);
    }
  }
  note(`${videoId} fehlgeschlagen: ${errors.join(" | ")}`);
  throw new Error(errors.join(" | ") || "Kein Stream gefunden");
}
