// Finding imported items (import.ts) on Spotify: search by ISRC or title and artist, best hit by
// title, artist and duration. Text comparison as in web/match.js (docs/SOURCE-API.md, section 7).

import type { Item } from "./import";
import { parseSpotify, type Song } from "./song";
import { mapSearch, meta } from "./spotify";
import { searchDesktop } from "./vendor/idhs";

const DROP = /\b(feat|ft|with|official|video|audio|lyrics?|visuali[sz]er|hd|4k|remaster(ed)?)\b/;
const KEEP = /\b(live|remix|mix|edit|acoustic|instrumental|version|sped up|slowed|cover|karaoke)\b/;

/** Copy of norm() in web/match.js: lower case, bracketed fluff and "feat. …" removed, words kept. */
export function norm(text: string | undefined): string {
  let s = String(text ?? "").toLowerCase().normalize("NFKD").replace(/\p{M}/gu, "");
  s = s.replace(/[(\[]([^)\]]*)[)\]]/g, (_, inner: string) => (KEEP.test(inner) ? ` ${inner} ` : DROP.test(inner) ? " " : ` ${inner} `));
  s = s.replace(/\s(feat\.?|ft\.?|featuring)\s.*$/, "");
  return s.replace(/&/g, " and ").replace(/[^\p{L}\p{N} ]+/gu, " ").replace(/\s+/g, " ").trim();
}

/**
 * How well a Spotify song fits an item, 0 = not at all. The title must match (or one contains the
 * other: "Artist - Title (Official Video)"), and one of the song's artists must appear in the
 * item's artist or title. Duration within 3 s (10 s) adds to it.
 */
export function score(s: Song, item: Item): number {
  const t = norm(item.title);
  const st = norm(s.title);
  const title = !t || !st ? 0 : t === st ? 3 : ` ${t} `.includes(` ${st} `) || ` ${st} `.includes(` ${t} `) ? 1 : 0;
  if (!title) return 0;
  const where = ` ${norm(item.artist)} ${t} `;
  const artist = !norm(item.artist) || s.artists.some((a) => norm(a.name) && where.includes(` ${norm(a.name)} `));
  if (!artist) return 0;
  const off = item.dur && s.dur ? Math.abs(item.dur - s.dur) : undefined;
  return title + 2 + (off === undefined ? 0 : off <= 3 ? 2 : off <= 10 ? 1 : 0);
}

/** Best Spotify song of the hits; `min` is the least score that counts. */
export function best(songs: Song[], item: Item, min: number): Song | null {
  let top: Song | null = null;
  let topScore = min - 1;
  for (const s of songs) {
    const sc = score(s, item);
    if (sc > topScore) [top, topScore] = [s, sc];
  }
  return top;
}

/** The Spotify song for an item, or null. At most two searches (ISRC, then title and artist). */
export async function match(item: Item): Promise<Song | null> {
  const sp = parseSpotify(item.link ?? "");
  if (sp?.kind === "track") {
    const m = await meta("track", sp.id).catch(() => null);
    if (m?.type === "song") return m.song;
  }
  // The ISRC already says it is the same recording: a matching title is enough
  if (item.isrc && /^[A-Z0-9]{12}$/i.test(item.isrc)) {
    const hit = best(mapSearch(await searchDesktop(`isrc:${item.isrc}`, 5)).songs, { ...item, artist: "" }, 1);
    if (hit) return { ...hit, isrc: item.isrc.toUpperCase() };
  }
  const q = `${norm(item.title)} ${norm(item.artist)}`.trim().slice(0, 200);
  return q ? best(mapSearch(await searchDesktop(q, 10)).songs, item, 3) : null;
}
