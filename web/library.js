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

/** The library as file text. `lib` = { songs, saved, playlists, history } of app.js. */
export function exportLibrary(lib, sources, now = Date.now()) {
  const m = maps(sources);
  const at = sec(now);
  const file = {
    muzicLibrary: VERSION,
    exportedAt: at,
    // The web player keeps no time for favorites and saved pages
    favorites: lib.songs.map((t) => ({ song: songOut(t, m), at })),
    saved: lib.saved.flatMap((s) => {
      const ref = refOut(s.ref, m.urlOf);
      return ref ? [{ ref, title: s.title, subtitle: s.subtitle, thumb: s.thumb, at }] : [];
    }),
    playlists: (lib.playlists || []).map((p) => ({
      uid: p.uid,
      name: p.name,
      origin: p.origin,
      thumb: p.thumb,
      createdAt: sec(p.createdAt),
      songs: p.songs.map((t) => songOut(t, m)),
    })),
    history: lib.history.map((h) => ({ song: songOut(h.item, m), at: sec(h.at) })),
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
  const list = (x) => (Array.isArray(x) ? x : []);
  const stats = { favorites: 0, saved: 0, history: 0, playlists: 0, songs: 0 };

  const favKeys = new Set(lib.songs.map((s) => s.key));
  for (const f of list(file.favorites)) {
    const t = songIn(f?.song, m, fmtDur);
    if (t && !favKeys.has(t.key)) {
      lib.songs.push(t);
      favKeys.add(t.key);
      stats.favorites++;
    }
  }
  const savedRefs = new Set(lib.saved.map((s) => s.ref));
  for (const s of list(file.saved)) {
    const ref = refIn(s?.ref, m.idOfUrl);
    if (!ref || savedRefs.has(ref)) continue;
    const kind = ref.slice(0, ref.indexOf("~"));
    const src = ref.split("~")[1];
    lib.saved.push({ type: kind, ref, title: String(s.title ?? ""), subtitle: String(s.subtitle ?? ""), label: label(kind), thumb: s.thumb, src });
    savedRefs.add(ref);
    stats.saved++;
  }
  // A known playlist (same uid) gets the missing songs, an unknown one is added
  lib.playlists ||= [];
  for (const p of list(file.playlists)) {
    if (!p || typeof p.uid !== "string" || !p.uid) continue;
    const songs = list(p.songs).map((x) => songIn(x, m, fmtDur)).filter(Boolean);
    let pl = lib.playlists.find((x) => x.uid === p.uid);
    if (!pl) {
      const created = Number(p.createdAt) * 1000;
      pl = { uid: p.uid, name: String(p.name || "Playlist"), origin: typeof p.origin === "string" ? p.origin : undefined, thumb: typeof p.thumb === "string" ? p.thumb : undefined, createdAt: isFinite(created) ? created : Date.now(), songs: [] };
      lib.playlists.push(pl);
      stats.playlists++;
    }
    const keys = new Set(pl.songs.map((t) => t.key));
    for (const t of songs)
      if (!keys.has(t.key)) {
        pl.songs.push(t);
        keys.add(t.key);
        stats.songs++;
      }
  }
  const seen = new Set(lib.history.map((h) => `${h.item.key}@${sec(h.at)}`));
  for (const h of list(file.history)) {
    const t = songIn(h?.song, m, fmtDur);
    const at = Number(h?.at) * 1000;
    if (t && isFinite(at) && !seen.has(`${t.key}@${sec(at)}`)) {
      lib.history.push({ item: t, at });
      seen.add(`${t.key}@${sec(at)}`);
      stats.history++;
    }
  }
  lib.history.sort((a, b) => b.at - a.at);
  lib.history.splice(historyMax);
  return stats;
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
