// Deezer's public API (no key): the ISRC of a song, found by title, artist and duration.

import { norm } from "./song";

export interface Ids {
  isrc?: string;
  deezer?: string;
}

interface Hit {
  id: number;
  title: string;
  duration: number;
  artist: { name: string };
}

/** The hit for this song: same title and artist, closest duration (at most 3 s off when `dur` is known). */
export function pick(hits: Hit[], title: string, artist: string, dur?: number): Hit | undefined {
  const t = norm(title);
  const a = norm(artist);
  const ok = hits.filter((h) => norm(h.title) === t && (!a || norm(h.artist.name).includes(a) || a.includes(norm(h.artist.name))));
  if (!dur) return ok[0];
  const off = (h: Hit) => Math.abs(h.duration - dur);
  return ok.filter((h) => off(h) <= 3).sort((x, y) => off(x) - off(y))[0];
}

async function get(path: string): Promise<any> {
  const res = await fetch(`https://api.deezer.com/${path}`, { signal: AbortSignal.timeout(10_000) });
  if (!res.ok) throw new Error(`Deezer: HTTP ${res.status}`);
  const data = (await res.json()) as any;
  if (data?.error) throw new Error(`Deezer: ${data.error.message ?? "error"}`);
  return data;
}

export async function find(title: string, artist: string, dur?: number): Promise<Ids> {
  const q = (s: string) => `"${s.replace(/"/g, "")}"`;
  // The exact search misses some songs that the plain one finds.
  for (const query of [`track:${q(title)} artist:${q(artist)}`, `${title} ${artist}`]) {
    const { data } = await get(`search?limit=10&q=${encodeURIComponent(query)}`);
    const hit = pick(data ?? [], title, artist, dur);
    if (!hit) continue;
    // Album and date are left out: the hit is often on a compilation, the ISRC is the same.
    const t = await get(`track/${hit.id}`);
    return { isrc: t.isrc || undefined, deezer: `https://www.deezer.com/track/${hit.id}` };
  }
  return {};
}
