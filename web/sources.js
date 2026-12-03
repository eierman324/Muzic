// Quellen-Verwaltung und Client für die Muzic Source API (docs/SOURCE-API.md).
//
// Alle Daten aus den Quellen werden hier in das interne Format der Oberfläche
// umgewandelt und – bei mehreren Quellen – zusammengeführt (doppelte Songs
// werden ein Eintrag mit mehreren „alts“ = Fundstellen in Quellen).

import { sameTrack, bucketKey } from "./match.js";

// ---------- Speicher ----------
const KEY = "ms:sources";
const MODE_KEY = "ms:sourceMode";
const load = (k, d) => {
  try {
    const v = localStorage.getItem(k);
    return v == null ? d : JSON.parse(v);
  } catch {
    return d;
  }
};
const save = (k, v) => {
  try {
    localStorage.setItem(k, JSON.stringify(v));
  } catch {}
};

/** @type {{id:string,url:string,name:string,short?:string,auth:string,password?:string,enabled:boolean,features:string[],formats?:any[],description?:string,contact?:string,status?:any}[]} */
let list = load(KEY, []);
const listeners = new Set();
const changed = () => {
  save(KEY, list.map(({ status, ...s }) => s));
  listeners.forEach((fn) => fn());
};

export const onChange = (fn) => listeners.add(fn);
export const all = () => list;
export const active = () => list.filter((s) => s.enabled);
export const byId = (id) => list.find((s) => s.id === id);
export const has = (feature) => active().some((s) => s.features.includes(feature));
export const rankOf = (id) => list.findIndex((s) => s.id === id);

export const MODES = {
  rank: "Rangfolge",
  fast: "Schnellste Quelle",
  quality: "Beste Qualität",
};
export const mode = () => load(MODE_KEY, "rank");
export const setMode = (m) => {
  save(MODE_KEY, m);
  listeners.forEach((fn) => fn());
};

// ---------- HTTP ----------
export class SourceError extends Error {
  constructor(src, status, message) {
    super(`${src?.name || "Quelle"}: ${message}`);
    this.status = status;
    this.src = src;
  }
}

// http:// ist nur für lokale Tests erlaubt (Browser behandeln localhost als sicher)
const LOCAL = /^http:\/\/(localhost|127\.0\.0\.1|\[::1\])(:\d+)?(\/|$)/i;
const okUrl = (u) => /^https:\/\//i.test(u) || LOCAL.test(u);

function normalizeUrl(input) {
  let s = String(input || "").trim();
  if (!s) throw new Error("Bitte eine Adresse eingeben");
  if (/^http:\/\//i.test(s) && !LOCAL.test(s)) throw new Error("Nur HTTPS-Quellen sind erlaubt (http:// wird vom Browser blockiert)");
  if (!/^https?:\/\//i.test(s)) s = "https://" + s;
  const u = new URL(s);
  if (u.hostname.endsWith(".onion")) throw new Error(".onion-Quellen werden nicht unterstützt");
  if (!u.pathname.endsWith("/")) u.pathname += "/";
  u.search = "";
  u.hash = "";
  return u.toString();
}

async function call(src, path, { method = "GET", body, timeout = 15000, signal, cache } = {}) {
  const ctrl = new AbortController();
  const t = setTimeout(() => ctrl.abort(), timeout);
  signal?.addEventListener("abort", () => ctrl.abort());
  const headers = {};
  if (src.password) headers.Authorization = "Bearer " + src.password;
  if (body !== undefined) headers["Content-Type"] = "application/json";
  try {
    const r = await fetch(new URL(path.replace(/^\//, ""), src.url), { method, headers, body: body === undefined ? undefined : JSON.stringify(body), signal: ctrl.signal, cache });
    const data = await r.json().catch(() => ({}));
    if (!r.ok) throw new SourceError(src, r.status, data.error || `HTTP ${r.status}`);
    return data;
  } catch (e) {
    if (e instanceof SourceError) throw e;
    throw new SourceError(src, 0, e.name === "AbortError" ? "Zeitüberschreitung" : "nicht erreichbar");
  } finally {
    clearTimeout(t);
  }
}

const enc = encodeURIComponent;

// ---------- Quellen verwalten ----------
export async function inspect(url) {
  const u = normalizeUrl(url);
  let m;
  try {
    const r = await fetch(new URL("muzic.json", u), { signal: AbortSignal.timeout(10000) });
    m = await r.json();
  } catch {
    throw new Error("Unter dieser Adresse antwortet keine Muzic-Quelle (oder CORS fehlt)");
  }
  if (m?.muzic !== 1) throw new Error(m?.muzic ? `Quelle nutzt Version ${m.muzic}, unterstützt wird 1` : "Das ist keine Muzic-Quelle (muzic.json fehlt oder ist ungültig)");
  if (!Array.isArray(m.features) || !m.features.includes("search")) throw new Error("Die Quelle bietet keine Suche an");
  return { url: u, manifest: m };
}

export async function add(url, password) {
  const { url: u, manifest: m } = await inspect(url);
  if (list.some((s) => s.url === u)) throw new Error("Diese Quelle ist schon hinzugefügt");
  const src = {
    id: "s" + Math.random().toString(36).slice(2, 8),
    url: u,
    name: String(m.name || new URL(u).hostname).slice(0, 60),
    short: cleanShort(m.short),
    description: m.description ? String(m.description).slice(0, 200) : undefined,
    contact: typeof m.contact === "string" ? m.contact : undefined,
    auth: m.auth === "password" ? "password" : "none",
    password: password || undefined,
    enabled: true,
    features: m.features.filter((f) => typeof f === "string"),
    formats: Array.isArray(m.formats) ? m.formats.slice(0, 5) : undefined,
  };
  if (src.auth === "password") {
    if (!password) throw Object.assign(new Error("Diese Quelle braucht ein Passwort"), { needsPassword: true });
    await call(src, "search?q=test", { timeout: 10000 }).catch((e) => {
      if (e.status === 401) throw Object.assign(new Error("Passwort falsch"), { needsPassword: true });
    });
  }
  list.push(src);
  changed();
  return src;
}

// Vorgeschlagene Quellen (suggested-sources.json): nur angezeigt, hinzugefügt wird erst per Klick
let suggested;
export async function suggestions() {
  suggested ||= fetch("suggested-sources.json", { cache: "no-cache" })
    .then((r) => (r.ok ? r.json() : []))
    .catch(() => []);
  return (await suggested).filter((x) => !list.some((s) => s.url === x.url));
}

export function remove(id) {
  list = list.filter((s) => s.id !== id);
  changed();
}
export function update(id, patch) {
  const s = byId(id);
  if (s) Object.assign(s, patch);
  changed();
}
/** Neue Reihenfolge nach Liste von IDs (Drag & Drop) */
export function reorder(ids) {
  const pos = new Map(ids.map((id, i) => [id, i]));
  list.sort((a, b) => (pos.get(a.id) ?? 999) - (pos.get(b.id) ?? 999));
  changed();
}
export function move(id, toIndex) {
  const i = rankOf(id);
  if (i < 0) return;
  const [s] = list.splice(i, 1);
  list.splice(Math.max(0, Math.min(list.length, toIndex)), 0, s);
  changed();
}

// Kurzname für Kennzeichen in Listen (max. 6 Zeichen). Quelle kann ihn als „short“ vorgeben,
// sonst: Großbuchstaben des Namens („YouTube Music“ → „YTM“) oder der Anfang des Namens.
const cleanShort = (v) => (typeof v === "string" && v.trim() ? v.trim().slice(0, 6) : undefined);
export function shortName(src) {
  if (src.short) return src.short;
  const caps = (src.name.match(/\p{Lu}/gu) || []).join("");
  if (caps.length >= 2 && caps.length <= 4) return caps;
  const words = src.name.replace(/[^\p{L}\p{N}]+/gu, " ").split(" ").filter(Boolean);
  if (words.length >= 2) return words.slice(0, 3).map((w) => w[0].toUpperCase()).join("");
  return src.name.slice(0, 6);
}

/** Lädt das Manifest neu (Name, Kurzname, Formate, Kontakt). true, wenn sich etwas geändert hat. */
export async function refreshManifest(src) {
  try {
    const m = await call(src, "muzic.json", { timeout: 10000, cache: "no-cache" });
    if (m?.muzic !== 1) return false;
    const before = JSON.stringify([src.name, src.short, src.formats, src.contact]);
    if (m.name) src.name = String(m.name).slice(0, 60);
    src.short = cleanShort(m.short);
    if (Array.isArray(m.formats)) src.formats = m.formats.slice(0, 5);
    if (typeof m.contact === "string") src.contact = m.contact;
    if (JSON.stringify([src.name, src.short, src.formats, src.contact]) === before) return false;
    save(KEY, list.map(({ status, ...s }) => s));
    return true;
  } catch {
    return false;
  }
}

/** Prüft Erreichbarkeit und Passwort, misst die Antwortzeit, übernimmt Änderungen am Manifest */
export async function check(src) {
  const t0 = performance.now();
  refreshManifest(src);
  try {
    await call(src, "search?q=a", { timeout: 10000 });
    src.status = { ok: true, ms: Math.round(performance.now() - t0) };
  } catch (e) {
    src.status = { ok: false, error: e.status === 401 ? "Passwort falsch" : e.message.replace(/^[^:]*: /, "") };
  }
  return src.status;
}

// ---------- Umwandlung Quelle → Oberfläche ----------
const fmtDur = (s) => {
  if (s == null || !isFinite(s)) return undefined;
  s = Math.round(s);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const ss = String(s % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
};
const ref = (type, src, id) => `${type}~${src.id}~${id}`;
export const parseRef = (r) => {
  const [type, srcId, ...rest] = String(r).split("~");
  return { type, srcId, id: rest.join("~") };
};
const names = (artists) => (artists || []).map((a) => a.name).filter(Boolean);

export function inTrack(src, t) {
  if (!t?.id || !t.title) return null;
  return {
    type: "song",
    key: `${src.id}~${t.id}`,
    title: t.title,
    artists: (t.artists || []).map((a) => ({ name: a.name, ref: a.id ? ref("artist", src, a.id) : undefined })),
    album: t.album ? { name: t.album.title, ref: t.album.id ? ref("album", src, t.album.id) : undefined } : undefined,
    subtitle: names(t.artists).join(", "),
    duration: fmtDur(t.duration),
    dur: t.duration,
    thumb: t.cover,
    explicit: !!t.explicit,
    isrc: t.isrc,
    ytId: t.ytId,
    alts: [{ src: src.id, id: String(t.id) }],
  };
}

function inItem(src, x) {
  if (!x?.id) return null;
  switch (x.type) {
    case "track":
      return inTrack(src, x);
    case "album":
      return { type: "album", ref: ref("album", src, x.id), title: x.title, subtitle: [names(x.artists).join(", "), x.year].filter(Boolean).join(" • "), label: "Album", thumb: x.cover, src: src.id };
    case "playlist":
      return { type: "playlist", ref: ref("playlist", src, x.id), title: x.title, subtitle: x.subtitle || "", label: "Playlist", thumb: x.cover, src: src.id };
    case "artist":
      return { type: "artist", ref: ref("artist", src, x.id), title: x.name, subtitle: "", label: "Künstler", thumb: x.cover, src: src.id };
    default:
      return null;
  }
}

// Song als Vergleichsobjekt für match.js
const asMatch = (t) => ({ title: t.title, artists: t.artists, duration: t.dur, isrc: t.isrc, ytId: t.ytId });

/** Führt Songs aus mehreren Quellen zusammen (Reihenfolge = Rangfolge der Quellen) */
export function mergeTracks(tracks) {
  const out = [];
  const buckets = new Map();
  for (const t of tracks) {
    if (!t) continue;
    const k = bucketKey(asMatch(t));
    const cands = [...(buckets.get(k) || []), ...(t.isrc || t.ytId ? out.filter((o) => (t.isrc && o.isrc === t.isrc) || (t.ytId && o.ytId === t.ytId)) : [])];
    const hit = cands.find((o) => sameTrack(asMatch(o), asMatch(t)));
    if (hit) {
      for (const a of t.alts) if (!hit.alts.some((x) => x.src === a.src)) hit.alts.push(a);
      hit.isrc ||= t.isrc;
      hit.ytId ||= t.ytId;
      hit.thumb ||= t.thumb;
      hit.dur ||= t.dur;
      hit.duration ||= t.duration;
      continue;
    }
    const copy = { ...t, alts: [...t.alts] };
    out.push(copy);
    if (!buckets.has(k)) buckets.set(k, []);
    buckets.get(k).push(copy);
  }
  return out;
}

function mergeOthers(items) {
  const seen = new Set();
  return items.filter((x) => {
    const k = x.type + "|" + bucketKey({ title: x.title, artists: [{ name: x.subtitle?.split(" • ")[0] || "" }] });
    return !seen.has(k) && seen.add(k);
  });
}

// Alle aktiven Quellen mit Feature parallel abfragen, Fehler einsammeln statt abbrechen
async function fanout(feature, fn) {
  const srcs = active().filter((s) => s.features.includes(feature));
  const res = await Promise.allSettled(srcs.map((s) => fn(s)));
  const ok = [];
  const errors = [];
  res.forEach((r, i) => (r.status === "fulfilled" ? ok.push({ src: srcs[i], data: r.value }) : errors.push(r.reason)));
  return { ok, errors, asked: srcs.length };
}

// ---------- Daten für die Seiten ----------
export async function home() {
  const { ok, errors, asked } = await fanout("home", (s) => call(s, "home"));
  const sections = [];
  for (const { src, data } of ok) {
    for (const sec of data.sections || []) {
      const items = (sec.items || []).map((x) => inItem(src, x)).filter(Boolean);
      if (!items.length) continue;
      const songs = items.filter((i) => i.type === "song").length;
      sections.push({ title: sec.title || "", items, src: src.id, layout: songs > items.length / 2 ? "list" : "carousel" });
    }
  }
  return { sections, errors, asked };
}

export async function search(q) {
  const { ok, errors } = await fanout("search", (s) => call(s, "search?q=" + enc(q)));
  const pick = (key, map) => ok.flatMap(({ src, data }) => (data[key] || []).map((x) => map(src, x)).filter(Boolean));
  const tracks = mergeTracks(pick("tracks", inTrack));
  const albums = mergeOthers(pick("albums", (s, x) => inItem(s, { ...x, type: "album" })));
  const artists = mergeOthers(pick("artists", (s, x) => inItem(s, { ...x, type: "artist" })));
  const playlists = pick("playlists", (s, x) => inItem(s, { ...x, type: "playlist" }));
  const sections = [];
  if (tracks.length) sections.push({ title: "Songs", layout: "list", items: tracks });
  if (artists.length) sections.push({ title: "Künstler", layout: "carousel", items: artists });
  if (albums.length) sections.push({ title: "Alben", layout: "carousel", items: albums });
  if (playlists.length) sections.push({ title: "Playlists", layout: "carousel", items: playlists });
  return { sections, errors };
}

export async function suggest(q) {
  const src = active().find((s) => s.features.includes("suggest"));
  if (!src) return [];
  const r = await call(src, "suggest?q=" + enc(q), { timeout: 4000 });
  return (r.suggestions || []).slice(0, 8);
}

export async function browse(refStr) {
  const { type, srcId, id } = parseRef(refStr);
  const src = byId(srcId);
  if (!src) throw new Error("Diese Quelle ist nicht mehr hinzugefügt");
  if (!src.enabled) throw new Error(`Die Quelle „${src.name}“ ist deaktiviert`);
  if (!src.features.includes(type)) throw new Error(`„${src.name}“ bietet keine ${type === "album" ? "Alben" : type === "artist" ? "Künstlerseiten" : "Playlists"} an`);
  const d = await call(src, `${type}/${enc(id)}`);
  const tracks = (d.tracks || []).map((t) => inTrack(src, t)).filter(Boolean);
  if (type === "album") {
    const a = d.album || {};
    return {
      kind: "album",
      src,
      header: { title: a.title, artists: (a.artists || []).map((x) => ({ name: x.name, ref: x.id ? ref("artist", src, x.id) : undefined })), subtitle: ["Album", a.year, tracks.length ? `${tracks.length} Titel` : ""].filter(Boolean).join(" • "), thumb: a.cover },
      sections: [{ title: "", layout: "list", items: tracks.map((t, i) => ({ ...t, index: String(i + 1) })) }],
    };
  }
  if (type === "playlist") {
    const p = d.playlist || {};
    return { kind: "playlist", src, header: { title: p.title, subtitle: [p.subtitle, tracks.length ? `${tracks.length} Titel` : ""].filter(Boolean).join(" • "), thumb: p.cover }, sections: [{ title: "", layout: "list", items: tracks }] };
  }
  const ar = d.artist || {};
  const sections = (d.sections || [])
    .map((sec) => {
      const items = (sec.items || []).map((x) => inItem(src, x)).filter(Boolean);
      const songs = items.filter((i) => i.type === "song").length;
      return { title: sec.title || "", items, layout: songs > items.length / 2 ? "list" : "carousel" };
    })
    .filter((s) => s.items.length);
  return { kind: "artist", src, header: { title: ar.name, thumb: ar.cover }, sections };
}

/** Ähnliche Songs („Radio“) aus der ersten Quelle, die den Song hat und Radio kann */
export async function radio(item) {
  for (const a of item.alts || []) {
    const src = byId(a.src);
    if (!src?.enabled || !src.features.includes("radio")) continue;
    try {
      const r = await call(src, "radio/" + enc(a.id));
      return mergeTracks((r.tracks || []).map((t) => inTrack(src, t)));
    } catch {}
  }
  return [];
}

// ---------- Fundstellen in anderen Quellen suchen ----------
const lookupCache = new Map(); // `${srcId}|${bucketKey}|${dur}` → alt | null

async function lookupIn(src, items) {
  const want = items.map((t) => ({ title: t.title, artists: (t.artists || []).map((a) => a.name), duration: t.dur, isrc: t.isrc, ytId: t.ytId }));
  if (src.features.includes("lookup")) {
    const out = [];
    for (let i = 0; i < want.length; i += 25) {
      const r = await call(src, "lookup", { method: "POST", body: { tracks: want.slice(i, i + 25) }, timeout: 12000 });
      out.push(...(r.results || []));
    }
    return out;
  }
  // Ohne lookup: einzeln suchen
  return Promise.all(
    items.map(async (t) => {
      try {
        const r = await call(src, "search?q=" + enc(`${t.title} ${t.artists?.[0]?.name || ""}`), { timeout: 8000 });
        return (r.tracks || []).find((x) => sameTrack(x, asMatch(t))) || null;
      } catch {
        return null;
      }
    })
  );
}

const cacheKey = (srcId, t) => `${srcId}|${bucketKey(asMatch(t))}|${t.dur || ""}|${t.isrc || t.ytId || ""}`;

/**
 * Ergänzt bei Songs die Fundstellen in allen aktiven Quellen, in denen noch
 * nicht gesucht wurde. Gibt die Songs (mit erweiterten alts) zurück.
 */
export async function resolveAlts(items, { timeout = 8000 } = {}) {
  const jobs = active().map(async (src) => {
    const todo = items.filter((t) => !t.alts?.some((a) => a.src === src.id) && !lookupCache.has(cacheKey(src.id, t)));
    if (todo.length) {
      try {
        const res = await lookupIn(src, todo);
        todo.forEach((t, i) => lookupCache.set(cacheKey(src.id, t), res[i]?.id ? { src: src.id, id: String(res[i].id) } : null));
      } catch {
        // Quelle nicht erreichbar: nichts cachen, später erneut versuchen
      }
    }
    for (const t of items) {
      const hit = lookupCache.get(cacheKey(src.id, t));
      if (hit && !t.alts.some((a) => a.src === src.id)) t.alts.push(hit);
    }
  });
  await Promise.race([Promise.all(jobs), new Promise((r) => setTimeout(r, timeout))]);
  for (const t of items) t.alts.sort((a, b) => rankOf(a.src) - rankOf(b.src));
  return items;
}

/** true = in einer aktiven Quelle vorhanden, false = sicher nicht, null = unbekannt */
export function availability(t) {
  const act = active();
  if (!act.length) return false;
  if (t.alts?.some((a) => byId(a.src)?.enabled)) return true;
  const checked = act.every((s) => lookupCache.has(cacheKey(s.id, t)));
  return checked ? false : null;
}

// ---------- Abspielen ----------
const qualityScore = (f) => {
  if (!f) return 0;
  if (f.codec === "flac" || f.codec === "alac") return 10000;
  const factor = { opus: 1.4, vorbis: 1.2, aac: 1.15, mp3: 1 }[f.codec] || 1;
  return (f.bitrate || 128) * factor;
};

async function streamFrom(alt, signal) {
  const src = byId(alt.src);
  const s = await call(src, "stream/" + enc(alt.id), { method: "POST", body: {}, timeout: 20000, signal });
  if (!okUrl(s.url || "")) throw new SourceError(src, 0, "liefert keine HTTPS-Audio-URL");
  return { ...s, src: src.id, id: alt.id, srcName: src.name };
}

/**
 * Wählt die Quelle für einen Song und liefert die Audio-URL.
 * opts.only: nur diese Quelle (manuelle Wahl); opts.skip: Quellen, die schon versagt haben
 */
export async function resolve(item, { only, skip = [] } = {}) {
  const m = mode();
  // In „Rangfolge“ reicht es, höher gerankte Quellen kurz zu prüfen; sonst alle
  if (!only) await resolveAlts([item], { timeout: m === "rank" ? 2500 : 4000 });
  let alts = (item.alts || []).filter((a) => byId(a.src)?.enabled && !skip.includes(a.src));
  if (only) alts = alts.filter((a) => a.src === only);
  if (!alts.length) throw new Error("In keiner aktiven Quelle verfügbar");

  if (m === "fast" && !only && alts.length > 1) {
    const ctrl = new AbortController();
    try {
      const winner = await Promise.any(
        alts.map(async (a) => {
          const s = await streamFrom(a, ctrl.signal);
          // Wer liefert zuerst Audio-Bytes?
          const r = await fetch(s.url, { headers: { Range: "bytes=0-1" }, signal: ctrl.signal });
          if (!r.ok) throw new Error("kein Audio");
          await r.body?.cancel();
          return s;
        })
      );
      ctrl.abort();
      return winner;
    } catch {
      // alle gescheitert → unten der Reihe nach probieren
    }
  }

  if (m === "quality" && !only && alts.length > 1) {
    const infos = await Promise.all(
      alts.map(async (a) => {
        try {
          const d = await call(byId(a.src), "track/" + enc(a.id), { timeout: 5000 });
          return { a, score: Math.max(0, ...(d.formats || []).map(qualityScore)) };
        } catch {
          return { a, score: -1 };
        }
      })
    );
    alts = infos.filter((x) => x.score >= 0).sort((x, y) => y.score - x.score || rankOf(x.a.src) - rankOf(y.a.src)).map((x) => x.a).concat(infos.filter((x) => x.score < 0).map((x) => x.a));
  }

  let last;
  for (const a of alts) {
    try {
      return await streamFrom(a);
    } catch (e) {
      last = e;
    }
  }
  throw last || new Error("Keine Quelle konnte den Song liefern");
}
