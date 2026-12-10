// MuzicStream backend: HTTP API (docs/BACKEND-API.md). Runs as a Cloudflare Worker (this file)
// and with Bun (server.ts, Docker).

import { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { cors } from "hono/cors";
import pkg from "../package.json";
import { accounts, SOURCE_FRESH } from "./accounts";
import { cached } from "./cache";
import { find } from "./deezer";
import { type Item, parseLink, readList } from "./import";
import { match } from "./match";
import { type Kind, parseSpotify } from "./song";
import { cleanup } from "./cleanup";
import { backendName, type C, database, databaseOf, type Env, mailConfig, setting } from "./env";
import { meta, NotFound, search } from "./spotify";
import { youtubeId } from "./vendor/youtube";
import { lyricsAnswer, lyricsBlocked, lyricsCandidates } from "./lyrics";
import type { Cand, Query } from "./vendor/riff";

const HOUR = 3600;
const DAY = 24 * HOUR;

// Requests per minute and client address.
// shortcut: counted per process (per isolate on Cloudflare); use Cloudflare rate limiting rules for a public instance.
const LIMIT = 60;
const hits = new Map<string, { n: number; until: number }>();
function allowed(ip: string): boolean {
  const now = Date.now();
  const h = hits.get(ip);
  if (!h || h.until < now) {
    if (hits.size > 10_000) hits.clear();
    hits.set(ip, { n: 1, until: now + 60_000 });
    return true;
  }
  return ++h.n <= LIMIT;
}

export const app = new Hono<{ Bindings: Env }>();

app.use("*", cors());
app.use("/v1/*", bodyLimit({ maxSize: 2 * 1024 * 1024, onError: (c) => c.json({ error: "too large" }, 413) }));

app.use("/v1/*", async (c, next) => {
  const ip = c.req.header("cf-connecting-ip") ?? c.req.header("x-real-ip") ?? c.req.header("x-forwarded-for")?.split(",")[0].trim() ?? "-";
  if (!allowed(ip)) return c.json({ error: "too many requests" }, 429, { "Retry-After": "60" });
  await next();
});

app.onError((err, c) => {
  if (err instanceof NotFound) return c.json({ error: "not found" }, 404);
  console.error(err);
  return c.json({ error: "upstream failed" }, 502);
});

app.get("/", (c) =>
  c.json({
    muzicBackend: 1,
    name: backendName(c),
    version: pkg.version,
    features: ["search", "meta", "resolve", "import", "lyrics", ...(setting(c, "YOUTUBE_API_KEY") ? ["youtube"] : []), ...(database(c) ? ["accounts", "sync"] : [])],
    contact: setting(c, "BACKEND_CONTACT") ?? null,
  }),
);

const TYPES = ["songs", "albums", "artists", "playlists"] as const;

app.get("/v1/search", async (c) => {
  const q = (c.req.query("q") ?? "").trim().slice(0, 200);
  if (!q) return c.json({ error: "q is missing" }, 400);
  const limit = Math.min(Math.max(Number(c.req.query("limit")) || 20, 1), 50);
  const want = (c.req.query("type") ?? TYPES.join(",")).split(",");
  const all = await cached(`search:${limit}:${q.toLowerCase()}`, HOUR, () => search(q, limit));
  c.header("Cache-Control", `public, max-age=${HOUR}`);
  return c.json(Object.fromEntries(TYPES.filter((t) => want.includes(t)).map((t) => [t, all[t]])));
});

/** Spotify link from `?link=`, or a 400 answer. */
function spotifyParam(c: C, only?: Kind) {
  const p = parseSpotify(c.req.query("link") ?? "");
  if (!p || (only && p.kind !== only)) return { error: c.json({ error: `link must be a Spotify ${only ?? "track, album, artist or playlist"} link` }, 400) };
  return { p };
}

const metaOf = (kind: Kind, id: string) => cached(`meta:${kind}:${id}`, kind === "playlist" ? HOUR : 3 * DAY, () => meta(kind, id));

app.get("/v1/meta", async (c) => {
  const { p, error } = spotifyParam(c);
  if (error) return error;
  const m = await metaOf(p.kind, p.id);
  c.header("Cache-Control", `public, max-age=${p.kind === "playlist" ? HOUR : DAY}`);
  return c.json(m);
});

/** Several songs at once (`?ids=` up to 50 Spotify track IDs), e.g. songs copied in the Spotify app. */
app.get("/v1/tracks", async (c) => {
  const ids = (c.req.query("ids") ?? "").split(",").filter((id) => /^[A-Za-z0-9]{22}$/.test(id)).slice(0, 50);
  if (!ids.length) return c.json({ error: "ids is missing" }, 400);
  const songs: unknown[] = new Array(ids.length);
  const missing: string[] = [];
  for (let i = 0; i < ids.length; i += 5)
    await Promise.all(
      ids.slice(i, i + 5).map(async (id, k) => {
        const m = await metaOf("track", id).catch(() => null);
        if (m?.type === "song") songs[i + k] = m.song;
        else missing.push(id);
      }),
    );
  return c.json({ songs: songs.filter(Boolean), missing });
});

app.get("/v1/resolve", async (c) => {
  const { p, error } = spotifyParam(c, "track");
  if (error) return error;
  // Deezer sometimes finds nothing for a song it has: try again after an hour
  const ids = await cached(`resolve:${p.id}`, (v: { isrc?: string }) => (v.isrc ? 7 * DAY : HOUR), async () => {
    const m = await metaOf("track", p.id);
    if (m.type !== "song") throw new NotFound();
    const s = m.song;
    return { id: s.id, link: s.link, ...(await find(s.title, s.artists[0]?.name ?? "", s.dur)) };
  });
  c.header("Cache-Control", `public, max-age=${ids.isrc ? DAY : HOUR}`);
  return c.json(ids);
});

/** YouTube video of a Spotify song, for songs the sources don't find (as idonthavespotify finds it). */
app.get("/v1/youtube", async (c) => {
  const { p, error } = spotifyParam(c, "track");
  if (error) return error;
  const key = setting(c, "YOUTUBE_API_KEY");
  if (!key) return c.json({ error: "no YouTube API key" }, 501);
  // Each search costs quota: hits are kept a month, misses a day
  const ytId = await cached(`youtube:${p.id}`, (v: string | null) => (v ? 30 * DAY : DAY), async () => {
    const m = await metaOf("track", p.id);
    if (m.type !== "song") throw new NotFound();
    return youtubeId(`${m.song.title} ${m.song.artists.map((a) => a.name).join(" ")}`, key);
  });
  if (!ytId) return c.json({ error: "not found" }, 404);
  c.header("Cache-Control", `public, max-age=${DAY}`);
  return c.json({ ytId });
});

/** Lyrics of a Spotify track (`?link=`) or of `?title=&artist=&album=&dur=`; `?n=` picks the n-th best candidate. */
app.get("/v1/lyrics", async (c) => {
  let q: Query, key: string;
  if (c.req.query("link")) {
    const { p, error } = spotifyParam(c, "track");
    if (error) return error;
    const m = await metaOf("track", p.id);
    if (m.type !== "song") throw new NotFound();
    q = { title: m.song.title, artist: m.song.artists[0]?.name ?? "", album: m.song.album?.name, dur: m.song.dur ?? 0 };
    key = p.id;
  } else {
    const s = (k: string) => (c.req.query(k) ?? "").trim().slice(0, 200);
    q = { title: s("title"), artist: s("artist"), album: s("album") || undefined, dur: Math.max(Number(c.req.query("dur")) || 0, 0) };
    if (!q.title) return c.json({ error: "link or title is missing" }, 400);
    key = `${q.title}|${q.artist}|${q.album ?? ""}|${Math.round(q.dur)}`.toLowerCase();
  }
  if (lyricsBlocked(setting(c, "LYRICS_BLOCK"), q)) return c.json({ error: "not found" }, 404);
  const mxmToken = setting(c, "MUSIXMATCH_TOKEN");
  // The ranked list is kept, so `n` pages through it without asking the providers again
  const list = await cached(`lyrics:${key}`, (v: Cand[]) => (v.length ? 7 * DAY : DAY), () => lyricsCandidates({ ...q, mxmToken }));
  const n = Math.max(Math.floor(Number(c.req.query("n")) || 0), 0);
  if (n >= list.length) return c.json({ error: "not found" }, 404);
  c.header("Cache-Control", `public, max-age=${DAY}`);
  return c.json(lyricsAnswer(list[n], n, list.length));
});

/** Songs of a playlist, album or song on YouTube, Apple Music, Deezer, SoundCloud or Spotify. */
app.get("/v1/import", async (c) => {
  const link = (c.req.query("link") ?? "").trim().slice(0, 500);
  if (!parseLink(link)) return c.json({ error: "link must be a YouTube, Apple Music, Deezer, SoundCloud or Spotify link" }, 400);
  const list = await cached(`import:${link}`, HOUR, () => readList(link));
  c.header("Cache-Control", `public, max-age=${HOUR}`);
  return c.json(list);
});

/** Spotify songs for up to 20 imported items (same order, null when not found). */
app.post("/v1/match", async (c) => {
  const body = (await c.req.json().catch(() => null)) as { items?: unknown } | null;
  const str = (v: unknown) => (typeof v === "string" && v.length <= 300 ? v : undefined);
  const items = Array.isArray(body?.items) && body.items.length <= 20 ? (body.items as Record<string, unknown>[]) : null;
  if (!items) return c.json({ error: "items must be a list of at most 20" }, 400);
  const clean = items.map(
    (i): Item => ({ title: str(i?.title) ?? "", artist: str(i?.artist) ?? "", dur: typeof i?.dur === "number" ? i.dur : undefined, isrc: str(i?.isrc), link: str(i?.link) }),
  );
  // Misses are kept a day only: Spotify's search changes
  const one = (i: Item) => cached(`match:${JSON.stringify([i.title, i.artist, i.dur, i.isrc, i.link])}`, (s) => (s ? 7 * DAY : DAY), () => match(i));
  const songs: unknown[] = [];
  for (let k = 0; k < clean.length; k += 5) songs.push(...(await Promise.all(clean.slice(k, k + 5).map((i) => one(i).catch(() => null)))));
  return c.json({ songs });
});

app.route("/v1", accounts);

/**
 * Fixed address of a source hosted on a user's device: redirects (307, keeps method and body) to
 * where it runs now. Clients that send a password look the address up first (muzic.json without
 * a password), because redirects to another host drop the Authorization header.
 */
app.all("/user/:user/:id/*", async (c) => {
  const db = database(c);
  if (!db) return c.json({ error: "this backend has no accounts" }, 501);
  const row = await (await db).first<{ url: string }>(
    "SELECT url FROM source_index WHERE user_id = ? AND id = ? AND updated > ?",
    c.req.param("user"),
    c.req.param("id"),
    Date.now() - SOURCE_FRESH,
  );
  c.header("Cache-Control", "no-store");
  if (!row) return c.json({ error: "the source is offline" }, 503);
  const u = new URL(c.req.url);
  // Appended as text (row.url ends with /), so the target always stays on the tunnel's host
  const rest = u.pathname.split("/").slice(4).join("/").replace(/^\/+/, "");
  return c.redirect(row.url + rest + u.search, 307);
});

// Cloudflare Workers: requests, and the daily cleanup from the cron trigger in wrangler.toml
export default {
  fetch: app.fetch,
  async scheduled(_event: unknown, env: Env) {
    const db = databaseOf(env);
    if (db) console.log("Cleanup:", await cleanup(await db, mailConfig(env)));
  },
};
