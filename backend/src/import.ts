// Import: songs of a playlist, album or song on another service (YouTube, Apple Music, Deezer,
// SoundCloud, Spotify), as plain items that /v1/match then finds on Spotify.
// The idea is idonthavespotify's (https://github.com/sjdonado/idonthavespotify, MIT): read the
// service's public pages and APIs without a login. Only links of the hosts below are accepted, and
// every request goes to an address built here from the IDs in the link, never to the link itself.

import { cached } from "./cache";
import { type Kind, parseSpotify } from "./song";
import { meta, NotFound } from "./spotify";

export type Source = "spotify" | "deezer" | "youtube" | "apple" | "soundcloud";
export interface Item {
  title: string;
  artist: string;
  album?: string;
  dur?: number;
  isrc?: string;
  link?: string;
}
export interface List {
  title: string;
  owner?: string;
  thumb?: string;
  source: Source;
  items: Item[];
  truncated: boolean;
}
type Ref =
  | { source: "spotify"; kind: Kind; id: string }
  | { source: "deezer"; kind: "playlist" | "album" | "track"; id: string }
  | { source: "youtube"; kind: "playlist" | "video"; id: string }
  | { source: "apple"; kind: "playlist" | "album" | "song"; id: string; country: string }
  | { source: "soundcloud"; path: string }
  | { source: "short"; url: string };

/** Most items of one list. */
export const MAX_ITEMS = 500;
const UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";
// Short links that only redirect to one of the hosts below
const SHORT = ["link.deezer.com", "deezer.page.link", "on.soundcloud.com"];
const SEGMENT = /^[A-Za-z0-9_-]{1,100}$/;

/** What a link points to, or null for anything but the supported services. */
export function parseLink(input: string): Ref | null {
  const sp = parseSpotify(input);
  if (sp) return { source: "spotify", ...sp };
  let u: URL;
  try {
    u = new URL(/^https?:\/\//i.test(input.trim()) ? input.trim() : `https://${input.trim()}`);
  } catch {
    return null;
  }
  const host = u.hostname.toLowerCase().replace(/^(www|m)\./, "");
  const parts = u.pathname.split("/").filter(Boolean);
  const [a, b, c, d] = parts;
  if (!/^https?:$/.test(u.protocol) || u.username || u.port) return null;
  if (SHORT.includes(host)) return parts.every((p) => SEGMENT.test(p)) && parts.length ? { source: "short", url: `https://${host}/${parts.join("/")}` } : null;
  if (host === "deezer.com") {
    const m = u.pathname.match(/^\/(?:[a-z]{2}(?:-[a-z]{2})?\/)?(playlist|album|track)\/(\d{1,20})\/?$/);
    return m ? { source: "deezer", kind: m[1] as "playlist", id: m[2] } : null;
  }
  if (host === "youtube.com" || host === "music.youtube.com" || host === "youtu.be") {
    const list = u.searchParams.get("list");
    const v = host === "youtu.be" ? a : (a === "watch" && u.searchParams.get("v")) || (a === "shorts" && b) || "";
    // Mixes (RD…) are made per viewer and have no playlist page
    if (list && SEGMENT.test(list) && !list.startsWith("RD") && (a === "playlist" || !v)) return { source: "youtube", kind: "playlist", id: list };
    return /^[A-Za-z0-9_-]{11}$/.test(v) ? { source: "youtube", kind: "video", id: v } : null;
  }
  if (host === "music.apple.com" && /^[a-z]{2}$/.test(a ?? "")) {
    // /us/album/<slug>/<id>?i=<song id>, /us/song/<slug>/<id>, /us/playlist/<slug>/pl.<id> (the slug may be missing)
    const id = d ?? c;
    const song = u.searchParams.get("i");
    if (b === "album" && song && /^\d{1,20}$/.test(song)) return { source: "apple", kind: "song", id: song, country: a };
    if ((b === "album" || b === "song") && /^\d{1,20}$/.test(id ?? "")) return { source: "apple", kind: b, id: id!, country: a };
    if (b === "playlist" && /^pl\.[A-Za-z0-9-]{1,100}$/.test(id ?? "")) return { source: "apple", kind: "playlist", id: id!, country: a };
    return null;
  }
  if (host === "soundcloud.com" && (parts.length === 2 || (parts.length === 3 && b === "sets")) && parts.every((p) => SEGMENT.test(p)))
    return ["discover", "search", "you", "stream"].includes(a) ? null : { source: "soundcloud", path: parts.join("/") };
  return null;
}

async function get(url: string, json = true): Promise<any> {
  const res = await fetch(url, { headers: { "User-Agent": UA, "Accept-Language": "en" }, signal: AbortSignal.timeout(10_000) });
  if (res.status === 404) throw new NotFound();
  if (!res.ok) throw new Error(`Import: HTTP ${res.status} for ${url.split("?")[0]}`);
  return json ? res.json() : res.text();
}

/** Songs of a playlist, album or song on one of the services. */
export async function readList(input: string): Promise<List> {
  let ref = parseLink(input);
  if (ref?.source === "short") {
    const res = await fetch(ref.url, { redirect: "manual", headers: { "User-Agent": UA }, signal: AbortSignal.timeout(10_000) });
    ref = parseLink(res.headers.get("location") ?? "");
    // One redirect only, and it must lead to a supported link again
    if (!ref || ref.source === "short") throw new NotFound();
  }
  if (!ref) throw new NotFound();
  const list = await READERS[ref.source](ref as never);
  if (!list.items.length) throw new NotFound();
  return { ...list, truncated: list.truncated || list.items.length > MAX_ITEMS, items: list.items.slice(0, MAX_ITEMS) };
}

const READERS: { [S in Exclude<Ref["source"], "short">]: (r: Extract<Ref, { source: S }>) => Promise<List> } = {
  async spotify({ kind, id }) {
    const m = await cached(`meta:${kind}:${id}`, 3600, () => meta(kind, id));
    const songs = m.type === "song" ? [m.song] : m.songs;
    return {
      title: m.type === "song" ? m.song.title : m.type === "artist" ? m.name : m.title,
      owner: m.type === "playlist" ? m.owner : m.type === "album" ? m.artists.map((a) => a.name).join(", ") : undefined,
      thumb: m.type === "song" ? m.song.thumb : m.thumb,
      source: "spotify",
      items: songs.map((s) => ({ title: s.title, artist: s.artists.map((a) => a.name).join(", "), album: s.album?.name, dur: s.dur, link: s.link })),
      truncated: m.type === "playlist" && m.truncated,
    };
  },

  // api.deezer.com: public, with ISRCs
  async deezer({ kind, id }) {
    const item = (t: any): Item => ({ title: t.title, artist: t.artist?.name ?? "", album: t.album?.title ?? (kind === "album" ? head.title : undefined), dur: t.duration || undefined, isrc: t.isrc || undefined, link: t.link });
    const head = await get(`https://api.deezer.com/${kind}/${id}`);
    if (head.error) throw new NotFound();
    if (kind === "track") return { title: head.title, owner: head.artist?.name, thumb: head.album?.cover_xl, source: "deezer", items: [item(head)], truncated: false };
    const items: Item[] = [];
    let next: string | undefined = `https://api.deezer.com/${kind}/${id}/tracks?limit=100`;
    while (next && items.length < MAX_ITEMS) {
      const page = await get(next);
      items.push(...(page.data ?? []).map(item));
      next = typeof page.next === "string" && page.next.startsWith("https://api.deezer.com/") ? page.next : undefined;
    }
    return { title: head.title, owner: head.creator?.name ?? head.artist?.name, thumb: head.picture_xl ?? head.cover_xl, source: "deezer", items, truncated: !!next };
  },

  // Playlist page (first 100 videos, the rest loads in the browser) and oEmbed for one video
  async youtube({ kind, id }) {
    const link = (v: string) => `https://music.youtube.com/watch?v=${v}`;
    if (kind === "video") {
      const o = await get(`https://www.youtube.com/oembed?format=json&url=${encodeURIComponent(`https://www.youtube.com/watch?v=${id}`)}`);
      return { title: o.title, owner: o.author_name, thumb: o.thumbnail_url, source: "youtube", items: [videoItem(o.title, o.author_name, link(id))], truncated: false };
    }
    const html: string = await get(`https://www.youtube.com/playlist?list=${id}`, false);
    const data = html.match(/var ytInitialData = (\{.+?\});<\/script>/s)?.[1];
    if (!data) throw new Error("YouTube: playlist page without data");
    return parseYoutubePlaylist(JSON.parse(data), link);
  },

  // Albums and songs from the iTunes lookup API, playlists from the page's data
  async apple({ kind, id, country }) {
    if (kind !== "playlist") {
      const r = await get(`https://itunes.apple.com/lookup?id=${id}&country=${country}${kind === "album" ? "&entity=song&limit=200" : ""}`);
      const all: any[] = r.results ?? [];
      const songs = all.filter((t) => t.wrapperType === "track" && t.kind === "song");
      const head = all.find((x) => x.wrapperType === "collection") ?? songs[0];
      if (!head) throw new NotFound();
      const items = songs.map((t): Item => ({ title: t.trackName, artist: t.artistName, album: t.collectionName, dur: t.trackTimeMillis ? Math.round(t.trackTimeMillis / 1000) : undefined, link: t.trackViewUrl?.split("&uo=")[0] }));
      const thumb = head.artworkUrl100?.replace("100x100", "600x600");
      return { title: kind === "song" ? head.trackName : head.collectionName, owner: head.artistName, thumb, source: "apple", items, truncated: false };
    }
    return parseApplePlaylist(await get(`https://music.apple.com/${country}/playlist/x/${id}`, false));
  },

  // The page's data, with ISRC and the label's artist and album
  async soundcloud({ path }) {
    return parseSoundcloud(await get(`https://soundcloud.com/${path}`, false));
  },
};

/** Video title and channel as an item: "Artist - Title" titles stay whole, /v1/match finds both parts in it. */
function videoItem(title: string, channel: string, link: string): Item {
  return { title, artist: channel.replace(/ - Topic$/, ""), link };
}

/** "3:55" or "1:02:03" in seconds. */
const dur = (text: string | undefined) => (text && /^\d+(:\d\d){1,2}$/.test(text) ? text.split(":").reduce((s, p) => s * 60 + Number(p), 0) : undefined);

function walk(o: any, visit: (o: any) => void, depth = 0) {
  if (!o || typeof o !== "object" || depth > 40) return;
  visit(o);
  for (const v of Object.values(o)) walk(v, visit, depth + 1);
}

export function parseYoutubePlaylist(data: any, link: (v: string) => string): List {
  const items: Item[] = [];
  walk(data, (o) => {
    const v = o.lockupViewModel;
    if (v?.contentType !== "LOCKUP_CONTENT_TYPE_VIDEO" || !v.contentId) return;
    const m = v.metadata?.lockupMetadataViewModel;
    const channel = m?.metadata?.contentMetadataViewModel?.metadataRows?.[0]?.metadataParts?.[0]?.text?.content ?? "";
    let time: string | undefined;
    walk(v.contentImage, (x) => (time ??= x.thumbnailBadgeViewModel?.text));
    if (m?.title?.content) items.push({ ...videoItem(m.title.content, channel, link(v.contentId)), dur: dur(time) });
  });
  const meta = data.metadata?.playlistMetadataRenderer ?? {};
  let more = false;
  walk(data.contents, (o) => (more ||= !!o.continuationItemRenderer || !!o.continuationItemViewModel));
  const thumb = data.microformat?.microformatDataRenderer?.thumbnail?.thumbnails?.at(-1)?.url;
  return { title: meta.title ?? "YouTube", thumb, source: "youtube", items, truncated: more };
}

export function parseApplePlaylist(html: string): List {
  const ld = JSON.parse(html.match(/<script id=schema:music-playlist type="application\/ld\+json">(.+?)<\/script>/s)?.[1] ?? "{}");
  const data = html.match(/<script type="application\/json" id="serialized-server-data">(.+?)<\/script>/s)?.[1];
  if (!data || !ld.name) throw new Error("Apple Music: playlist page without data");
  const items: Item[] = [];
  walk(JSON.parse(data), (o) => {
    if (typeof o.id === "string" && o.id.startsWith("track-lockup") && o.title)
      items.push({ title: o.title, artist: o.artistName ?? "", album: o.tertiaryLinks?.[0]?.title, dur: o.duration ? Math.round(o.duration / 1000) : undefined, link: o.contentDescriptor?.url });
  });
  const thumb = html.match(/<meta property="og:image" content="([^"]+)"/)?.[1];
  return { title: ld.name, owner: ld.author?.name, thumb, source: "apple", items, truncated: Number(ld.numTracks) > items.length };
}

export function parseSoundcloud(html: string): List {
  const hydration: any[] = JSON.parse(html.match(/window\.__sc_hydration = (\[.+?\]);<\/script>/s)?.[1] ?? "[]");
  const main = hydration.find((h) => h.hydratable === "playlist" || h.hydratable === "sound")?.data;
  if (!main) throw new NotFound();
  // shortcut: a set's page has full data only for its first ~5 tracks, the rest are bare IDs that
  // need SoundCloud's internal API (client_id); the list is marked truncated.
  const tracks: any[] = (main.kind === "track" ? [main] : (main.tracks ?? [])).filter((t: any) => t?.title && t.permalink_url);
  const items = tracks.map((t): Item => {
    const pm = t.publisher_metadata ?? {};
    const ms = t.full_duration || t.duration;
    return { title: t.title, artist: pm.artist || t.user?.username || "", album: pm.album_title || undefined, dur: ms ? Math.round(ms / 1000) : undefined, isrc: pm.isrc || undefined, link: t.permalink_url };
  });
  return {
    title: main.title,
    owner: main.user?.username,
    thumb: main.artwork_url?.replace("-large.", "-t500x500."),
    source: "soundcloud",
    items,
    truncated: main.kind === "playlist" && main.track_count > items.length,
  };
}
