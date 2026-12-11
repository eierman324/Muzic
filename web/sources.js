// Source management and client for the MuzicStream Source API (docs/SOURCE-API.md).
//
// All data from the sources is converted here into the UI's internal format
// and – with several sources – merged (duplicate songs become one entry
// with several "alts" = matches in sources).

import { sameTrack, bucketKey } from "./match.js";
import { songLink, idOf } from "./songid.js";
import { t as tr } from "./i18n.js";

// ---------- Storage ----------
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

/** @type {{id:string,url:string,name:string,short?:string,auth:string,password?:string,enabled:boolean,features:string[],play?:boolean,formats?:any[],description?:string,contact?:string,status?:any}[]} */
let list = load(KEY, []);
// Our own sources moved from muzic-*.eierman.cc to source.muzic.stream/* (Dec 2026)
const moved = (u) => u.replace(/^https:\/\/muzic-(wikimedia|musopen|audius)\.eierman\.cc\//, "https://source.muzic.stream/$1/");
if (list.some((s) => moved(s.url) !== s.url)) {
  list.forEach((s) => (s.url = moved(s.url)));
  save(KEY, list);
}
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
/** Whether the source plays (`"play": false`: it only provides data, docs/SOURCE-API.md section 4). */
export const plays = (s) => s.play !== false;
const playing = () => active().filter(plays);
// A path to check reachability and the password with (sources without search: the manifest)
const probe = (s) => (s.features.includes("search") ? "search?q=a" : "muzic.json");

export const MODES = {
  rank: tr("Ranking"),
  fast: tr("Fastest source"),
  quality: tr("Best quality"),
};
export const mode = () => load(MODE_KEY, "rank");
export const setMode = (m) => {
  save(MODE_KEY, m);
  listeners.forEach((fn) => fn());
};

// ---------- HTTP ----------
export class SourceError extends Error {
  constructor(src, status, message) {
    super(`${src?.name || tr("Source")}: ${message}`);
    this.status = status;
    this.src = src;
  }
}

// http:// is only allowed for local testing (browsers treat localhost as secure)
const LOCAL = /^http:\/\/(localhost|127\.0\.0\.1|\[::1\])(:\d+)?(\/|$)/i;
const okUrl = (u) => /^https:\/\//i.test(u) || LOCAL.test(u);

function normalizeUrl(input) {
  let s = String(input || "").trim();
  if (!s) throw new Error(tr("Please enter an address"));
  if (/^http:\/\//i.test(s) && !LOCAL.test(s)) throw new Error(tr("Only HTTPS sources are allowed (the browser blocks http://)"));
  if (!/^https?:\/\//i.test(s)) s = "https://" + s;
  const u = new URL(s);
  if (u.hostname.endsWith(".onion")) throw new Error(tr(".onion sources are not supported"));
  if (!u.pathname.endsWith("/")) u.pathname += "/";
  u.search = "";
  u.hash = "";
  return u.toString();
}

// A fixed address at a source index (…/user/<user>/<source>/, docs/BACKEND-API.md) redirects to where a
// source hosted on a device runs now. Redirects to another host drop the password header, so the
// redirect target of muzic.json is looked up once and used directly.
const INDEXED = /^https?:\/\/[^/]+\/user\/[^/]+\/[^/]+\/$/;
const live = new Map();
function baseOf(src, fresh) {
  if (!INDEXED.test(src.url)) return src.url;
  if (fresh || !live.has(src.url)) {
    const p = fetch(new URL("muzic.json", src.url), { cache: "no-store", signal: AbortSignal.timeout(10000) })
      .then(async (r) => {
        if (!r.ok) throw new SourceError(src, r.status, (await r.json().catch(() => ({}))).error || `HTTP ${r.status}`);
        return new URL(".", r.url).href;
      })
      .catch((e) => {
        live.delete(src.url);
        throw e instanceof SourceError ? e : new SourceError(src, 0, tr("unreachable"));
      });
    live.set(src.url, p);
  }
  return live.get(src.url);
}

async function call(src, path, opts = {}, fresh = false) {
  const { method = "GET", body, timeout = 15000, signal, cache } = opts;
  const base = await baseOf(src, fresh);
  const ctrl = new AbortController();
  const t = setTimeout(() => ctrl.abort(), timeout);
  signal?.addEventListener("abort", () => ctrl.abort());
  const headers = {};
  if (src.password) headers.Authorization = "Bearer " + src.password;
  if (body !== undefined) headers["Content-Type"] = "application/json";
  try {
    const r = await fetch(new URL(path.replace(/^\//, ""), base), { method, headers, body: body === undefined ? undefined : JSON.stringify(body), signal: ctrl.signal, cache });
    const data = await r.json().catch(() => ({}));
    if (!r.ok) throw new SourceError(src, r.status, data.error || `HTTP ${r.status}`);
    return data;
  } catch (e) {
    // The source moved (new tunnel after a restart): look it up again
    if (!fresh && base !== src.url && !signal?.aborted && (!(e instanceof SourceError) || [502, 530].includes(e.status))) return call(src, path, opts, true);
    if (e instanceof SourceError) throw e;
    throw new SourceError(src, 0, e.name === "AbortError" ? tr("timed out") : tr("unreachable"));
  } finally {
    clearTimeout(t);
  }
}

const enc = encodeURIComponent;

// ---------- Managing sources ----------
export async function inspect(url) {
  const u = normalizeUrl(url);
  let m;
  try {
    const r = await fetch(new URL("muzic.json", u), { signal: AbortSignal.timeout(10000) });
    m = await r.json();
  } catch {
    throw new Error(tr("No MuzicStream source answers at this address (or CORS is missing)"));
  }
  if (m?.muzic !== 1) throw new Error(m?.muzic ? tr("Source uses version {v}, version 1 is supported", { v: m.muzic }) : tr("This is not a MuzicStream source (muzic.json is missing or invalid)"));
  if (!Array.isArray(m.features) || (m.play !== false && !m.features.includes("search"))) throw new Error(tr("The source does not offer search"));
  return { url: u, manifest: m };
}

export async function add(url, password) {
  const { url: u, manifest: m } = await inspect(url);
  if (list.some((s) => s.url === u)) throw new Error(tr("This source has already been added"));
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
    play: m.play !== false,
    formats: Array.isArray(m.formats) ? m.formats.slice(0, 5) : undefined,
    importFile: cleanImport(m.importFile),
  };
  if (src.auth === "password") {
    if (!password) throw Object.assign(new Error(tr("This source needs a password")), { needsPassword: true });
    await call(src, probe(src), { timeout: 10000 }).catch((e) => {
      if (e.status === 401) throw Object.assign(new Error(tr("Wrong password")), { needsPassword: true });
    });
  }
  list.push(src);
  changed();
  return src;
}

// Suggested sources (suggested-sources.json): only shown, added only on click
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
/** New order from a list of IDs (drag & drop) */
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

// Short name for tags in lists (max. 6 characters). A source can set it as "short",
// otherwise: the capital letters of the name ("YouTube Music" → "YTM") or the start of the name.
const cleanShort = (v) => (typeof v === "string" && v.trim() ? v.trim().slice(0, 6) : undefined);
export function shortName(src) {
  if (src.short) return src.short;
  const caps = (src.name.match(/\p{Lu}/gu) || []).join("");
  if (caps.length >= 2 && caps.length <= 4) return caps;
  const words = src.name.replace(/[^\p{L}\p{N}]+/gu, " ").split(" ").filter(Boolean);
  if (words.length >= 2) return words.slice(0, 3).map((w) => w[0].toUpperCase()).join("");
  return src.name.slice(0, 6);
}

/** Reloads the manifest (name, short name, formats, contact). true if something changed. */
/** The file import a source brings along (docs/SOURCE-API.md, `importFile`), limited to what the menu may show. */
function cleanImport(i) {
  const label = typeof i?.label === "string" ? i.label.trim().slice(0, 60) : "";
  if (!label) return undefined;
  return {
    label,
    help: typeof i.help === "string" && i.help.startsWith("https://") ? i.help.trim() : undefined,
    hint: typeof i.hint === "string" && i.hint.trim() ? i.hint.trim().slice(0, 240) : undefined,
  };
}

export async function refreshManifest(src) {
  try {
    const m = await call(src, "muzic.json", { timeout: 10000, cache: "no-cache" });
    if (m?.muzic !== 1) return false;
    const before = JSON.stringify([src.name, src.short, src.formats, src.contact, src.features, src.play, src.importFile]);
    if (m.name) src.name = String(m.name).slice(0, 60);
    src.short = cleanShort(m.short);
    if (Array.isArray(m.formats)) src.formats = m.formats.slice(0, 5);
    if (typeof m.contact === "string") src.contact = m.contact;
    if (Array.isArray(m.features)) src.features = m.features.filter((f) => typeof f === "string");
    src.play = m.play !== false;
    src.importFile = cleanImport(m.importFile);
    if (JSON.stringify([src.name, src.short, src.formats, src.contact, src.features, src.play, src.importFile]) === before) return false;
    save(KEY, list.map(({ status, ...s }) => s));
    return true;
  } catch {
    return false;
  }
}

/** Checks reachability and password, measures the response time, applies manifest changes */
export async function check(src) {
  const t0 = performance.now();
  refreshManifest(src);
  try {
    await call(src, probe(src), { timeout: 10000 });
    src.status = { ok: true, ms: Math.round(performance.now() - t0) };
  } catch (e) {
    src.status = { ok: false, error: e.status === 401 ? tr("Wrong password") : e.message.replace(/^[^:]*: /, "") };
  }
  return src.status;
}

// ---------- Conversion source → UI ----------
export const fmtDur = (s) => {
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
  const link = songLink(src.url, String(t.id), t.origin, t.ytId);
  return {
    type: "song",
    key: idOf(link),
    link,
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
    // Songs of a source that does not play are found in the playing ones with `lookup`
    alts: plays(src) ? [{ src: src.id, id: String(t.id) }] : [],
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
      return { type: "artist", ref: ref("artist", src, x.id), title: x.name, subtitle: "", label: tr("Artist"), thumb: x.cover, src: src.id };
    default:
      return null;
  }
}

// Song as comparison object for match.js
const asMatch = (t) => ({ title: t.title, artists: t.artists, duration: t.dur, isrc: t.isrc, ytId: t.ytId });

/** Merges songs from several sources (order = ranking of the sources) */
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

// Query all active sources with the feature in parallel, collect errors instead of aborting
async function fanout(feature, fn) {
  const srcs = active().filter((s) => s.features.includes(feature));
  const res = await Promise.allSettled(srcs.map((s) => fn(s)));
  const ok = [];
  const errors = [];
  res.forEach((r, i) => (r.status === "fulfilled" ? ok.push({ src: srcs[i], data: r.value }) : errors.push(r.reason)));
  return { ok, errors, asked: srcs.length };
}

// ---------- Data for the pages ----------
export async function home() {
  const { ok, errors, asked } = await fanout("home", (s) => call(s, "home"));
  const sections = [];
  for (const { src, data } of ok) {
    for (const sec of data.sections || []) {
      const items = (sec.items || []).map((x) => inItem(src, x)).filter(Boolean);
      if (!items.length) continue;
      const songs = items.filter((i) => i.type === "song").length;
      sections.push({ title: tr(sec.title || ""), items, src: src.id, layout: songs > items.length / 2 ? "list" : "carousel" });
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
  if (artists.length) sections.push({ title: tr("Artists"), layout: "carousel", items: artists });
  if (albums.length) sections.push({ title: tr("Albums"), layout: "carousel", items: albums });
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
  if (!src) throw new Error(tr("This source is no longer added"));
  if (!src.enabled) throw new Error(tr("The source “{name}” is disabled", { name: src.name }));
  if (!src.features.includes(type)) throw new Error(tr(type === "album" ? "“{name}” does not offer albums" : type === "artist" ? "“{name}” does not offer artist pages" : "“{name}” does not offer playlists", { name: src.name }));
  const d = await call(src, `${type}/${enc(id)}`);
  const tracks = (d.tracks || []).map((t) => inTrack(src, t)).filter(Boolean);
  if (type === "album") {
    const a = d.album || {};
    return {
      kind: "album",
      src,
      header: { title: a.title, artists: (a.artists || []).map((x) => ({ name: x.name, ref: x.id ? ref("artist", src, x.id) : undefined })), subtitle: ["Album", a.year, tracks.length ? tr("{n} tracks", { n: tracks.length }) : ""].filter(Boolean).join(" • "), thumb: a.cover },
      sections: [{ title: "", layout: "list", items: tracks.map((t, i) => ({ ...t, index: String(i + 1) })) }],
    };
  }
  if (type === "playlist") {
    const p = d.playlist || {};
    return { kind: "playlist", src, header: { title: p.title, subtitle: [p.subtitle, tracks.length ? tr("{n} tracks", { n: tracks.length }) : ""].filter(Boolean).join(" • "), thumb: p.cover }, sections: [{ title: "", layout: "list", items: tracks }] };
  }
  const ar = d.artist || {};
  const sections = (d.sections || [])
    .map((sec) => {
      const items = (sec.items || []).map((x) => inItem(src, x)).filter(Boolean);
      const songs = items.filter((i) => i.type === "song").length;
      return { title: tr(sec.title || ""), items, layout: songs > items.length / 2 ? "list" : "carousel" };
    })
    .filter((s) => s.items.length);
  return { kind: "artist", src, header: { title: ar.name, thumb: ar.cover }, sections };
}

/** Similar songs ("radio") from the first source that has the song and supports radio */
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

/** Lyrics (`lyrics` feature): the n-th candidate of the highest-ranked source that has the song; null if none. */
export async function lyrics(song, n = 0) {
  const q = new URLSearchParams({ title: song.title, artist: song.artists?.[0]?.name || song.subtitle || "" });
  for (const [k, v] of [["album", song.album?.name], ["dur", song.dur && Math.round(song.dur)], ["isrc", song.isrc], ["link", song.link]]) if (v) q.set(k, String(v));
  q.set("n", String(n));
  for (const src of active().filter((s) => s.features.includes("lyrics"))) {
    try {
      return { ...(await call(src, "lyrics?" + q, { timeout: 20000 })), srcName: src.name };
    } catch {}
  }
  return null;
}

/** Songs behind a link (`import` feature), from the highest-ranked source that understands it; null if none. */
export async function importLink(link) {
  const { ok } = await fanout("import", (s) => call(s, "import?link=" + enc(link), { timeout: 30000 }));
  const hit = ok.sort((a, b) => rankOf(a.src.id) - rankOf(b.src.id))[0];
  if (!hit) return null;
  const d = hit.data;
  return { title: d.title, thumb: d.cover, truncated: !!d.truncated, songs: mergeTracks((d.tracks || []).map((t) => inTrack(hit.src, t))) };
}

/**
 * Songs for list entries `{title, artist, album?, dur?, isrc?, link?}` (CSV, M3U): with `lookup`, first in the
 * sources that do not play (their catalog), then in the playing ones. Same order, null when not found.
 */
export async function matchItems(items) {
  const out = items.map(() => null);
  const asSong = (it) => ({ title: it.title, artists: [{ name: it.artist || "" }], dur: it.dur, isrc: it.isrc, link: it.link });
  const order = [...active().filter((s) => !plays(s) && s.features.includes("lookup")), ...playing()];
  for (const src of order) {
    const todo = out.map((x, i) => (x ? -1 : i)).filter((i) => i >= 0);
    if (!todo.length) break;
    try {
      const res = await lookupIn(src, todo.map((i) => asSong(items[i])));
      todo.forEach((i, k) => (out[i] = res[k] ? inTrack(src, res[k]) : null));
    } catch {}
  }
  return out;
}

// ---------- Finding matches in other sources ----------
// Looked-up locations (and covers) stay in the browser's storage for 48 hours, not in memory:
// `lc:${srcId}|${bucketKey}|${dur}…` → { h: alt | null, c: cover, at }
const CACHE_TTL = 48 * 3600e3;
const lcGet = (k) => {
  try {
    const v = JSON.parse(localStorage.getItem("lc:" + k));
    return v && Date.now() - v.at < CACHE_TTL ? v : undefined;
  } catch {
    return undefined;
  }
};
const lcSet = (k, h, c) => {
  try {
    localStorage.setItem("lc:" + k, JSON.stringify({ h, c, at: Date.now() }));
  } catch {
    // Storage full: drop the cache, the library matters more
    Object.keys(localStorage).filter((x) => x.startsWith("lc:")).forEach((x) => localStorage.removeItem(x));
  }
};
// shortcut: old entries are only removed at page load, not while the page stays open for days
Object.keys(localStorage).filter((x) => x.startsWith("lc:") && !lcGet(x.slice(3))).forEach((x) => localStorage.removeItem(x));

async function lookupIn(src, items) {
  const want = items.map((t) => ({ title: t.title, artists: (t.artists || []).map((a) => a.name), duration: t.dur, isrc: t.isrc, ytId: t.ytId, link: t.link || undefined, wantCover: t.thumb ? undefined : true }));
  if (src.features.includes("lookup")) {
    const out = [];
    for (let i = 0; i < want.length; i += 25) {
      const r = await call(src, "lookup", { method: "POST", body: { tracks: want.slice(i, i + 25) }, timeout: 12000 });
      out.push(...(r.results || []));
    }
    return out;
  }
  // Without lookup: search one by one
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

const cacheKey = (srcId, t) => `v2|${srcId}|${bucketKey(asMatch(t))}|${t.dur || ""}|${t.isrc || ""}|${t.ytId || ""}`;

/**
 * Adds to the songs their matches in all active sources that have not been
 * searched yet. Returns the songs (with extended alts).
 */
export async function resolveAlts(items, { timeout = 8000 } = {}) {
  const isrcs = new Map();
  const jobs = playing().map(async (src) => {
    const todo = items.filter((t) => !t.alts?.some((a) => a.src === src.id) && lcGet(cacheKey(src.id, t)) === undefined);
    if (todo.length) {
      try {
        const res = await lookupIn(src, todo);
        todo.forEach((t, i) => {
          lcSet(cacheKey(src.id, t), res[i]?.id ? { src: src.id, id: String(res[i].id) } : null, res[i]?.cover || undefined);
          // The match knows the ISRC the song lacks; only if it is clearly the same song
          if (!t.isrc && res[i]?.isrc && sameTrack(asMatch(t), { ...res[i], isrc: undefined, ytId: undefined })) isrcs.set(t, res[i].isrc);
        });
      } catch {
        // Source unreachable: cache nothing, try again later
      }
    }
    for (const t of items) {
      const v = lcGet(cacheKey(src.id, t));
      if (v?.h && !t.alts.some((a) => a.src === src.id)) t.alts.push(v.h);
      // Songs without a cover (e.g. imported) take the best-ranked source's, as the sources are asked in order
      if (v?.c && !t.thumb) t.thumb = v.c;
    }
  });
  // Covers: songs without one are asked of the sources that only provide data (a catalog), once per link
  for (const src of active().filter((s) => !plays(s) && s.features.includes("lookup"))) {
    const todo = items.filter((t) => !t.thumb && t.link && lcGet("cover|" + t.link) === undefined);
    if (!todo.length) continue;
    jobs.push(
      (async () => {
        try {
          const r = await call(src, "lookup", { method: "POST", body: { tracks: todo.slice(0, 25).map((t) => ({ title: t.title, artists: (t.artists || []).map((a) => a.name), duration: t.dur, isrc: t.isrc, link: t.link, wantCover: true })) }, timeout: 12000 });
          todo.slice(0, 25).forEach((t, i) => lcSet("cover|" + t.link, null, r.results?.[i]?.cover || undefined));
        } catch {
          // Source unreachable: cache nothing, try again later
        }
      })(),
    );
  }
  await Promise.race([Promise.all(jobs), new Promise((r) => setTimeout(r, timeout))]);
  for (const t of items) if (!t.thumb && t.link) t.thumb = lcGet("cover|" + t.link)?.c;
  // Set after all lookups: the ISRC is part of the cache key
  for (const [t, isrc] of isrcs) t.isrc ||= isrc;
  for (const t of items) t.alts.sort((a, b) => rankOf(a.src) - rankOf(b.src));
  return items;
}

/** Songs about to play: locations in advance, so playback starts without waiting. */
export async function prepare(items) {
  await resolveAlts(items, { timeout: 15000 });
}

/** true = available in an active source, false = certainly not, null = unknown */
/** How long an exclusive stream needs to start, for "fastest source". */
const EXCLUSIVE_START = 6000;

export function availability(t) {
  const act = playing();
  if (!act.length) return false;
  if (t.alts?.some((a) => byId(a.src)?.enabled)) return true;
  // A hit in the cache counts, even if this copy of the song has no locations yet
  const hits = act.map((s) => lcGet(cacheKey(s.id, t))?.h);
  if (hits.some(Boolean)) return true;
  return hits.every((h) => h !== undefined) ? false : null;
}

// ---------- Playback ----------
const qualityScore = (f) => {
  if (!f) return 0;
  if (f.codec === "flac" || f.codec === "alac") return 10000;
  const factor = { opus: 1.4, vorbis: 1.2, aac: 1.15, mp3: 1 }[f.codec] || 1;
  return (f.bitrate || 128) * factor;
};

async function streamFrom(alt, signal) {
  const src = byId(alt.src);
  const s = await call(src, "stream/" + enc(alt.id), { method: "POST", body: {}, timeout: 20000, signal });
  if (!okUrl(s.url || "")) throw new SourceError(src, 0, tr("does not return an HTTPS audio URL"));
  return { ...s, src: src.id, id: alt.id, srcName: src.name };
}

/**
 * Picks the source for a song and returns the audio URL.
 * opts.only: only this source (manual choice); opts.skip: sources that already failed
 */
export async function resolve(item, { only, skip = [] } = {}) {
  const m = mode();
  // In "ranking" mode a quick check of higher-ranked sources is enough; otherwise all
  if (!only) await resolveAlts([item], { timeout: m === "rank" ? 2500 : 4000 });
  let alts = (item.alts || []).filter((a) => byId(a.src)?.enabled && !skip.includes(a.src));
  if (only) alts = alts.filter((a) => a.src === only);
  if (!alts.length) throw new Error(tr("Not available in any active source"));

  if (m === "fast" && !only && alts.length > 1) {
    const ctrl = new AbortController();
    try {
      const winner = await Promise.any(
        alts.map(async (a) => {
          const s = await streamFrom(a, ctrl.signal);
          // An exclusive stream answers the probe at once but starts its audio later (a few seconds)
          if (s.exclusive) await new Promise((ok) => setTimeout(ok, EXCLUSIVE_START));
          // Who delivers audio bytes first?
          const r = await fetch(s.url, { headers: { Range: "bytes=0-1" }, signal: ctrl.signal });
          if (!r.ok) throw new Error("no audio");
          await r.body?.cancel();
          return s;
        })
      );
      ctrl.abort();
      return winner;
    } catch {
      // all failed → try one after another below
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
  throw last || new Error(tr("No source could deliver the song"));
}
