// Library file (docs/SONG-FORMAT.md, section 3) and the switch of old song keys to song IDs.
//
// Inside the player songs point to sources by their local number (`src.id`), which differs on
// every device. The file uses the source's base URL instead; this module translates.
// No DOM here, so `node web/library.test.mjs` can test it.

import { songLink, idOf, linkOf, isOldKey } from "./songid.js";

// Same as in backend.js (not imported: this module stays free of the browser for the node tests)
const SPOTIFY = "spotify";
const SPOTIFY_URL = "https://open.spotify.com/";

const VERSION = 1;
const sec = (ms) => Math.floor(ms / 1000);

/** `kind~localNumber~id` ↔ `kind~https://url/~id` */
function refOut(ref, urlOf) {
  if (!ref) return undefined;
  const i = ref.indexOf("~");
  const j = ref.indexOf("~", i + 1);
  const url = urlOf(ref.slice(i + 1, j));
  return url ? `${ref.slice(0, i)}~${url}~${ref.slice(j + 1)}` : undefined;
}
function refIn(ref, idOfUrl) {
  if (typeof ref !== "string") return undefined;
  const i = ref.indexOf("~");
  const j = ref.indexOf("/~", i + 1);
  if (i < 0 || j < 0) return undefined;
  const id = idOfUrl(ref.slice(i + 1, j + 1));
  return id ? `${ref.slice(0, i)}~${id}~${ref.slice(j + 2)}` : undefined;
}

function maps(sources) {
  // Spotify pages (refs `kind~spotify~id`, see backend.js) appear in the file under Spotify's address
  sources = [...sources, { id: SPOTIFY, url: SPOTIFY_URL }];
  const byId = new Map(sources.map((s) => [s.id, s.url]));
  const byUrl = new Map(sources.map((s) => [s.url, s.id]));
  return { urlOf: (id) => byId.get(id), idOfUrl: (url) => byUrl.get(url) };
}

function songOut(t, m) {
  return {
    id: t.key,
    link: t.link || linkOf(t.key) || "",
    title: t.title,
    artists: (t.artists || []).map((a) => ({ name: a.name, ref: refOut(a.ref, m.urlOf) })),
    album: t.album ? { name: t.album.name, ref: refOut(t.album.ref, m.urlOf) } : undefined,
    dur: t.dur,
    thumb: t.thumb,
    explicit: !!t.explicit,
    isrc: t.isrc,
    ytId: t.ytId,
    alts: (t.alts || []).flatMap((a) => (m.urlOf(a.src) ? [{ src: m.urlOf(a.src), id: a.id }] : [])),
  };
}

/** File song → player song, null if it is none. `fmtDur` makes the "m:ss" text. */
function songIn(s, m, fmtDur) {
  if (!s || typeof s.id !== "string" || isOldKey(s.id) || typeof s.title !== "string" || !s.title) return null;
  const artists = (Array.isArray(s.artists) ? s.artists : [])
    .filter((a) => a && typeof a.name === "string")
    .map((a) => ({ name: a.name, ref: refIn(a.ref, m.idOfUrl) }));
  const dur = typeof s.dur === "number" && s.dur > 0 ? s.dur : undefined;
  return {
    type: "song",
    key: s.id,
    link: typeof s.link === "string" && s.link ? s.link : linkOf(s.id) || "",
    title: s.title,
    artists,
    album: s.album?.name ? { name: String(s.album.name), ref: refIn(s.album.ref, m.idOfUrl) } : undefined,
    subtitle: artists.map((a) => a.name).join(", "),
    duration: fmtDur(dur),
    dur,
    thumb: typeof s.thumb === "string" ? s.thumb : undefined,
    explicit: !!s.explicit,
    isrc: typeof s.isrc === "string" ? s.isrc : undefined,
    ytId: typeof s.ytId === "string" ? s.ytId : undefined,
    alts: (Array.isArray(s.alts) ? s.alts : []).flatMap((a) => {
      const src = m.idOfUrl(a?.src);
      return src && a.id != null ? [{ src, id: String(a.id) }] : [];
    }),
  };
}

// One entry of each library list in file form (also the `data` of a sync record) and back.
// The web player keeps the time a song was liked or a page saved in `addedAt` (ms; older entries have none).
const favOut = (t, m, at) => ({ song: songOut(t, m), at: t.addedAt ? sec(t.addedAt) : at });
const savedOut = (s, m, at) => {
  const ref = refOut(s.ref, m.urlOf);
  return ref ? { ref, title: s.title, subtitle: s.subtitle, thumb: s.thumb, at: s.addedAt ? sec(s.addedAt) : at } : null;
};
const playlistOut = (p, m) => ({ uid: p.uid, name: p.name, origin: p.origin, thumb: p.thumb, createdAt: sec(p.createdAt), songs: p.songs.map((t) => songOut(t, m)) });
const historyOut = (h, m) => ({ song: songOut(h.item, m), at: sec(h.at) });

const list = (x) => (Array.isArray(x) ? x : []);
const ms = (s) => (isFinite(Number(s)) && Number(s) > 0 ? Number(s) * 1000 : undefined);
function favIn(f, m, fmtDur) {
  const t = songIn(f?.song, m, fmtDur);
  if (t && ms(f.at)) t.addedAt = ms(f.at);
  return t;
}
function savedIn(s, m, label) {
  const ref = refIn(s?.ref, m.idOfUrl);
  if (!ref) return null;
  const kind = ref.slice(0, ref.indexOf("~"));
  const out = { type: kind, ref, title: String(s.title ?? ""), subtitle: String(s.subtitle ?? ""), label: label(kind), thumb: s.thumb, src: ref.split("~")[1] };
  if (ms(s.at)) out.addedAt = ms(s.at);
  return out;
}
function playlistIn(p, m, fmtDur) {
  if (!p || typeof p.uid !== "string" || !p.uid) return null;
  return {
    uid: p.uid,
    name: String(p.name || "Playlist"),
    origin: typeof p.origin === "string" ? p.origin : undefined,
    thumb: typeof p.thumb === "string" ? p.thumb : undefined,
    createdAt: ms(p.createdAt) ?? Date.now(),
    songs: list(p.songs).map((x) => songIn(x, m, fmtDur)).filter(Boolean),
  };
}
function historyIn(h, m, fmtDur) {
  const t = songIn(h?.song, m, fmtDur);
  return t && ms(h.at) ? { item: t, at: ms(h.at) } : null;
}
/** Adds the songs of `from` that `to` does not have yet; returns how many. */
function unionSongs(to, from) {
  const keys = new Set(to.songs.map((t) => t.key));
  let n = 0;
  for (const t of from.songs)
    if (!keys.has(t.key)) {
      to.songs.push(t);
      keys.add(t.key);
      n++;
    }
  return n;
}

/** The library as file text. `lib` = { songs, saved, playlists, history } of app.js. */
export function exportLibrary(lib, sources, now = Date.now()) {
  const m = maps(sources);
  const at = sec(now);
  const file = {
    muzicLibrary: VERSION,
    exportedAt: at,
    favorites: lib.songs.map((t) => favOut(t, m, at)),
    saved: lib.saved.map((s) => savedOut(s, m, at)).filter(Boolean),
    playlists: (lib.playlists || []).map((p) => playlistOut(p, m)),
    history: lib.history.map((h) => historyOut(h, m)),
  };
  return JSON.stringify(file, null, 2);
}

/** Merges a library file into `lib` (changes it, deletes nothing). Throws on a wrong file. */
export function importLibrary(text, lib, sources, { fmtDur = () => undefined, label = (k) => k, historyMax = 500 } = {}) {
  let file;
  try {
    file = JSON.parse(text);
  } catch {
    file = null;
  }
  if (!file || typeof file !== "object" || !("muzicLibrary" in file)) throw new Error("not-a-library");
  if (file.muzicLibrary !== VERSION) throw new Error("version");
  const m = maps(sources);
  const stats = { favorites: 0, saved: 0, history: 0, playlists: 0, songs: 0 };

  const favKeys = new Set(lib.songs.map((s) => s.key));
  for (const f of list(file.favorites)) {
    const t = favIn(f, m, fmtDur);
    if (t && !favKeys.has(t.key)) {
      lib.songs.push(t);
      favKeys.add(t.key);
      stats.favorites++;
    }
  }
  const savedRefs = new Set(lib.saved.map((s) => s.ref));
  for (const x of list(file.saved)) {
    const s = savedIn(x, m, label);
    if (!s || savedRefs.has(s.ref)) continue;
    lib.saved.push(s);
    savedRefs.add(s.ref);
    stats.saved++;
  }
  // A known playlist (same uid) gets the missing songs, an unknown one is added
  lib.playlists ||= [];
  for (const x of list(file.playlists)) {
    const p = playlistIn(x, m, fmtDur);
    if (!p) continue;
    let pl = lib.playlists.find((y) => y.uid === p.uid);
    if (!pl) {
      pl = { ...p, songs: [] };
      lib.playlists.push(pl);
      stats.playlists++;
    }
    stats.songs += unionSongs(pl, p);
  }
  const seen = new Set(lib.history.map((h) => `${h.item.key}@${sec(h.at)}`));
  for (const x of list(file.history)) {
    const h = historyIn(x, m, fmtDur);
    if (h && !seen.has(`${h.item.key}@${sec(h.at)}`)) {
      lib.history.push(h);
      seen.add(`${h.item.key}@${sec(h.at)}`);
      stats.history++;
    }
  }
  lib.history.sort((a, b) => b.at - a.at);
  lib.history.splice(historyMax);
  return stats;
}

// ---------- Sync (docs/BACKEND-API.md, section Sync) ----------

/** The library as sync records: Map `collection/id` → { collection, id, data }. */
// `settings` id prefix of an own equalizer preset ([name, [10 gains]] in `lib.eqPresets`)
const PRESET = "eqPreset:";

export function toRecords(lib, sources) {
  const m = maps(sources);
  const out = new Map();
  const put = (collection, id, data) => id && data && out.set(`${collection}/${id}`, { collection, id, data });
  for (const t of lib.songs) put("favorites", t.key, favOut(t, m, 0));
  for (const s of lib.saved) {
    const d = savedOut(s, m, 0);
    put("saved", d?.ref, d);
  }
  for (const p of lib.playlists || []) put("playlists", p.uid, playlistOut(p, m));
  for (const h of lib.history) put("history", `${h.item.key}~${sec(h.at)}`, historyOut(h, m));
  for (const [name, eq] of lib.eqPresets || []) put("settings", PRESET + name, { name, eq });
  return out;
}

/**
 * Applies records from the backend to `lib` (changes it). With `merge` (first sync after login),
 * a playlist that exists on both sides keeps the songs of both instead of taking the backend's.
 * Returns the `collection/id` keys that changed.
 */
export function applyRecords(lib, changes, sources, { fmtDur = () => undefined, label = (k) => k, historyMax = 500, merge = false } = {}) {
  const m = maps(sources);
  lib.playlists ||= [];
  const done = [];
  for (const c of changes) {
    const d = c.deleted ? null : c.data;
    if (c.collection === "favorites") {
      const t = d && favIn(d, m, fmtDur);
      lib.songs = lib.songs.filter((x) => x.key !== c.id);
      if (t) lib.songs.push(t);
    } else if (c.collection === "saved") {
      const ref = refIn(c.id, m.idOfUrl);
      const s = d && savedIn(d, m, label);
      lib.saved = lib.saved.filter((x) => x.ref !== ref);
      if (s) lib.saved.push(s);
    } else if (c.collection === "playlists") {
      const p = d && playlistIn(d, m, fmtDur);
      const old = lib.playlists.findIndex((x) => x.uid === c.id);
      if (p && merge && old >= 0) unionSongs(p, lib.playlists[old]);
      if (old >= 0) lib.playlists.splice(old, 1, ...(p ? [p] : []));
      else if (p) lib.playlists.push(p);
    } else if (c.collection === "history") {
      const h = d && historyIn(d, m, fmtDur);
      lib.history = lib.history.filter((x) => `${x.item.key}~${sec(x.at)}` !== c.id);
      if (h) lib.history.push(h);
    } else if (c.collection === "settings" && c.id.startsWith(PRESET)) {
      const name = c.id.slice(PRESET.length);
      const rest = (lib.eqPresets || []).filter(([n]) => n !== name);
      const eq = Array.isArray(d?.eq) && d.eq.length === 10 ? d.eq.map((g) => Math.max(-12, Math.min(12, +g || 0))) : null;
      lib.eqPresets = eq ? [...rest, [name, eq]] : rest;
    } else continue;
    done.push(`${c.collection}/${c.id}`);
  }
  // Newest first, like in the player; entries without a time stay behind
  const by = (f) => (a, b) => (f(b) || 0) - (f(a) || 0);
  lib.songs.sort(by((t) => t.addedAt));
  lib.saved.sort(by((s) => s.addedAt));
  lib.playlists.sort(by((p) => p.createdAt));
  lib.history.sort(by((h) => h.at));
  lib.history.splice(historyMax);
  return done;
}

/**
 * Song ID for a song saved with an old key (`sourceId~trackId`). Returns the updated song, or
 * the same object if it cannot be made (source removed). Songs whose source sends `origin`
 * (Audius, Commons, Musopen) get the source's track address, since old data has no `origin`.
 */
export function upgrade(t, sources) {
  if (!t || !isOldKey(t.key)) return t;
  const i = t.key.indexOf("~");
  const src = sources.find((s) => s.id === t.key.slice(0, i));
  if (!src) return t;
  const link = songLink(src.url, t.key.slice(i + 1), null, t.ytId);
  return { ...t, key: idOf(link), link };
}
