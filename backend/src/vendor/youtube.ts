// YouTube link of a song, taken from idonthavespotify
// (https://github.com/sjdonado/idonthavespotify, src/adapters/youtube.ts, src/utils/compare.ts,
// src/utils/query.ts, src/config/constants.ts).
//
// MIT License, Copyright (c) 2024 Juan Rodriguez Donado. Full text: LICENSE in this folder.
//
// Changes: songs only, returns the video ID; no logger, cache, service guard or HttpClient;
// string-similarity's compareTwoStrings rewritten inline (same Dice coefficient).

const API_URL = "https://www.googleapis.com/youtube/v3";
// A match below this score counts as "not available" in idonthavespotify
const MIN_INCLUSION_SCORE = 0.3;

/** Removes typographic characters that spoil the search (cleanSearchQuery). */
export function cleanQuery(q: string): string {
  return q
    .replace(/[„“”«»‹›『』「」]/g, "")
    .replace(/[‘’‚‛]/g, "'")
    .replace(/·/g, " ")
    .replace(/[–—―]/g, "-")
    .replace(/[​-‍﻿]/g, "")
    .replace(/\s+/g, " ")
    .trim();
}

/** Dice coefficient over letter pairs, as string-similarity's compareTwoStrings. */
export function similarity(first: string, second: string): number {
  const a = first.replace(/\s+/g, "");
  const b = second.replace(/\s+/g, "");
  if (a === b) return 1;
  if (a.length < 2 || b.length < 2) return 0;
  const pairs = new Map<string, number>();
  for (let i = 0; i < a.length - 1; i++) {
    const p = a.substring(i, i + 2);
    pairs.set(p, (pairs.get(p) ?? 0) + 1);
  }
  let hits = 0;
  for (let i = 0; i < b.length - 1; i++) {
    const p = b.substring(i, i + 2);
    const n = pairs.get(p) ?? 0;
    if (n > 0) {
      pairs.set(p, n - 1);
      hits++;
    }
  }
  return (2 * hits) / (a.length + b.length - 2);
}

const score = (candidate: string, query: string) => similarity(cleanQuery(candidate).toLowerCase(), cleanQuery(query).toLowerCase());

type Item = { id?: { videoId?: string }; snippet?: { title?: string; channelTitle?: string } };

/** Best video of a YouTube Data API search answer for `query`, or null. */
export function bestVideo(items: Item[], query: string): string | null {
  let best: { id: string; score: number } | null = null;
  for (const it of items) {
    const id = it.id?.videoId;
    if (!id) continue;
    const s = score([it.snippet?.title, it.snippet?.channelTitle].filter(Boolean).join(" "), query);
    if (!best || s > best.score) best = { id, score: s };
  }
  return best && best.score >= MIN_INCLUSION_SCORE ? best.id : null;
}

/** Video ID of the song `query` ("title artist") on YouTube, or null. Costs 100 of the key's daily 10,000 quota units. */
export async function youtubeId(query: string, key: string): Promise<string | null> {
  const q = cleanQuery(query);
  const params = new URLSearchParams({ type: "video", regionCode: "US", q, part: "id,snippet", safeSearch: "none", key });
  const res = await fetch(`${API_URL}/search?${params}`, { signal: AbortSignal.timeout(10_000) });
  if (!res.ok) throw new Error(`YouTube: HTTP ${res.status}`);
  const data = (await res.json()) as { items?: Item[] };
  return bestVideo(data.items ?? [], q);
}
