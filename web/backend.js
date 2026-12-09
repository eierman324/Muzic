// Client for a MuzicStream backend (docs/BACKEND-API.md): song search and metadata from Spotify.
// Sources then only play: songs from the backend have no locations and are found with `lookup`.
// When the backend is off or fails, everything goes through the sources as before.

// fmtDur is only called at run time, so the import cycle with sources.js is harmless
import { fmtDur } from "./sources.js";
import { t as tr } from "./i18n.js";

const KEY = "ms:backend";
const IDS_KEY = "ms:songIds";
export const DEFAULT_URL = "https://hub.muzic.stream/";
// Spotify pages get refs like `album~spotify~<Spotify ID>` (see sources.js parseRef)
export const SPOTIFY = "spotify";
export const SPOTIFY_URL = "https://open.spotify.com/";

const read = (k, d) => {
  try {
    const v = localStorage.getItem(k);
    return v == null ? d : JSON.parse(v);
  } catch {
    return d;
  }
};
const write = (k, v) => {
  try {
    localStorage.setItem(k, JSON.stringify(v));
  } catch {}
};

/** Address of the backend ("" = off). */
export const url = () => read(KEY, DEFAULT_URL);
export function setUrl(u) {
  u = String(u || "").trim();
  if (u) {
    if (!/^https?:\/\//i.test(u)) u = "https://" + u;
    const p = new URL(u);
    if (p.protocol !== "https:" && !/^(localhost|127\.0\.0\.1|\[::1\])$/.test(p.hostname)) throw new Error("https");
    if (!p.pathname.endsWith("/")) p.pathname += "/";
    p.search = p.hash = "";
    u = p.toString();
  }
  write(KEY, u);
  downUntil = 0;
}

// After a failure the backend is left alone for a minute, so typing in the search stays fast
let downUntil = 0;
export const usable = () => !!url() && Date.now() > downUntil;

async function get(path, timeout = 8000) {
  try {
    const r = await fetch(new URL(path, url()), { signal: AbortSignal.timeout(timeout) });
    const data = await r.json().catch(() => ({}));
    if (r.status === 404) return null;
    if (!r.ok) throw new Error(data.error || `HTTP ${r.status}`);
    return data;
  } catch (e) {
    downUntil = Date.now() + 60_000;
    throw e;
  }
}

/** Manifest (`GET /`), for the settings. */
export async function info(u = url()) {
  const r = await fetch(new URL("./", u), { signal: AbortSignal.timeout(8000) });
  const m = await r.json();
  if (m?.muzicBackend !== 1) throw new Error("not a backend");
  return m;
}

const spotifyId = (link) => link?.match(/open\.spotify\.com\/(?:track|album|artist|playlist)\/([A-Za-z0-9]{22})/)?.[1];
const refOf = (kind, link) => (spotifyId(link) ? `${kind}~${SPOTIFY}~${spotifyId(link)}` : undefined);

/** Backend song → song of the UI (like `inTrack` in sources.js). */
export function inSong(s, isrc) {
  return {
    type: "song",
    key: s.id,
    link: s.link,
    title: s.title,
    artists: (s.artists || []).map((a) => ({ name: a.name, ref: refOf("artist", a.link) })),
    album: s.album ? { name: s.album.name, ref: refOf("album", s.album.link) } : undefined,
    subtitle: (s.artists || []).map((a) => a.name).join(", "),
    duration: fmtDur(s.dur),
    dur: s.dur,
    thumb: s.thumb,
    explicit: !!s.explicit,
    isrc: s.isrc || isrc || knownIsrc(s.link),
    alts: [],
  };
}

const card = (kind, x, title, subtitle, label) => ({ type: kind, ref: refOf(kind, x.link), title, subtitle, label, thumb: x.thumb, src: SPOTIFY });

/** Search results as sections, like `search` in sources.js. */
export async function search(q) {
  const r = await get("v1/search?limit=20&q=" + encodeURIComponent(q));
  const names = (l) => (l || []).map((a) => a.name).join(", ");
  return {
    songs: (r.songs || []).map((s) => inSong(s)),
    artists: (r.artists || []).map((a) => card("artist", a, a.name, "", tr("Artist"))),
    albums: (r.albums || []).map((a) => card("album", a, a.title, [names(a.artists), a.year].filter(Boolean).join(" • "), "Album")),
    playlists: (r.playlists || []).map((p) => card("playlist", p, p.title, p.owner || "", "Playlist")),
  };
}

/** Album, artist or playlist page by Spotify ID; null if Spotify does not know it. */
export async function page(kind, id) {
  const m = await get(`v1/meta?link=spotify:${kind}:${id}`, 15000);
  if (!m) return null;
  return {
    ...m,
    songs: (m.songs || []).map((s) => inSong(s)),
    artists: (m.artists || []).map((a) => ({ name: a.name, ref: refOf("artist", a.link) })),
    // Artist pages (#65): albums and related artists as tiles
    albums: (m.albums || []).map((a) => card("album", a, a.title, [a.type === "single" ? "Single" : a.type === "ep" ? "EP" : "Album", a.year].filter(Boolean).join(" • "), "Album")),
    related: (m.related || []).map((a) => card("artist", a, a.name, "", tr("Artist"))),
  };
}

/** Spotify track IDs in pasted text (songs copied in the Spotify app are one link per line). */
export const trackIds = (text) => [...new Set([...String(text).matchAll(/(?:open\.spotify\.com\/(?:intl-[a-z-]+\/)?track\/|spotify:track:)([A-Za-z0-9]{22})/g)].map((m) => m[1]))];

/** Spotify playlist or album in a link: [kind, id], or null. */
export const listLink = (text) => {
  const m = String(text).match(/(?:open\.spotify\.com\/(?:intl-[a-z-]+\/)?|spotify:)(playlist|album)[/:]([A-Za-z0-9]{22})/);
  return m ? [m[1], m[2]] : null;
};

/** Songs for Spotify track IDs, 50 per request. Returns { songs, missing }. */
export async function tracks(ids) {
  const out = { songs: [], missing: 0 };
  for (let i = 0; i < ids.length; i += 50) {
    const r = await get("v1/tracks?ids=" + ids.slice(i, i + 50).join(","), 30000);
    out.songs.push(...(r?.songs || []).map((s) => inSong(s)));
    out.missing += r?.missing?.length || 0;
  }
  return out;
}

/** Song list behind a link of another service (#13): { title, thumb, items, truncated }, null if none. */
export const importList = (link) => get("v1/import?link=" + encodeURIComponent(link), 30000);

/** Spotify song (or null) for each item `{title, artist, album?, dur?, isrc?, link?}`, 20 per request. */
export async function matchItems(items) {
  const out = [];
  for (let i = 0; i < items.length; i += 20) {
    const r = await fetch(new URL("v1/match", url()), {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ items: items.slice(i, i + 20) }),
      signal: AbortSignal.timeout(60000),
    });
    const data = await r.json().catch(() => ({}));
    if (!r.ok) throw new Error(data.error || `HTTP ${r.status}`);
    out.push(...(data.songs || []).map((s) => (s ? inSong(s) : null)));
  }
  return out;
}

/** Lyrics of a song (#31), the n-th best candidate; null when there are none. */
export function lyrics(song, n = 0) {
  const q = /^https:\/\/open\.spotify\.com\/track\//.test(song.link || "")
    ? "link=" + encodeURIComponent(song.link)
    : new URLSearchParams({ title: song.title, artist: song.artists?.[0]?.name || song.subtitle || "", album: song.album?.name || "", dur: song.dur ? String(Math.round(song.dur)) : "" }).toString();
  return get(`v1/lyrics?${q}&n=${n}`, 20000);
}

// ISRCs per song link (from `/v1/resolve`), kept between visits.
// shortcut: whole map in one localStorage entry, cut to the newest 2000; move to IndexedDB if it grows.
let ids = read(IDS_KEY, {});
const knownIsrc = (link) => ids[link] || undefined;
const pending = new Map();

/** Fills in `isrc` of a Spotify song before the sources are asked (more exact `lookup`). */
export async function addIsrc(t) {
  if (t.isrc || !spotifyId(t.link) || !t.link.includes("/track/") || !usable()) return t;
  if (ids[t.link] !== undefined) {
    t.isrc = ids[t.link] || undefined;
    return t;
  }
  if (!pending.has(t.link))
    pending.set(
      t.link,
      get("v1/resolve?link=" + encodeURIComponent(t.link))
        .then((r) => {
          ids[t.link] = r?.isrc || "";
          const keys = Object.keys(ids);
          if (keys.length > 2000) ids = Object.fromEntries(keys.slice(-2000).map((k) => [k, ids[k]]));
          write(IDS_KEY, ids);
        })
        .catch(() => {})
        .finally(() => pending.delete(t.link)),
    );
  await pending.get(t.link);
  t.isrc ||= ids[t.link] || undefined;
  return t;
}

// YouTube videos per Spotify song (`/v1/youtube`, as idonthavespotify finds them); "" = none. Per visit only.
const ytIds = new Map();

/** For a Spotify song no source found: its YouTube video, so YouTube sources can play it. */
export async function addYtId(t) {
  if (t.ytId || !t.link?.startsWith(SPOTIFY_URL + "track/") || !usable()) return false;
  if (!ytIds.has(t.link))
    ytIds.set(
      t.link,
      // Not get(): a backend without this endpoint (501) or a miss must not count as down
      fetch(new URL("v1/youtube?link=" + encodeURIComponent(t.link), url()), { signal: AbortSignal.timeout(15000) })
        .then((r) => (r.ok ? r.json() : {}))
        .then((d) => (typeof d.ytId === "string" ? d.ytId : ""))
        .catch(() => ""),
    );
  t.ytId = (await ytIds.get(t.link)) || undefined;
  return !!t.ytId;
}
