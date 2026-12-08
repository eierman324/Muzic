// MuzicStream backend: HTTP API (docs/BACKEND-API.md). Runs as a Cloudflare Worker (this file)
// and with Bun (server.ts, Docker).

import { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { cors } from "hono/cors";
import pkg from "../package.json";
import { accounts } from "./accounts";
import { cached } from "./cache";
import { find } from "./deezer";
import { type Kind, parseSpotify } from "./song";
import { cleanup } from "./cleanup";
import { backendName, type C, database, databaseOf, type Env, mailConfig, setting } from "./env";
import { meta, NotFound, search } from "./spotify";
import { youtubeId } from "./vendor/youtube";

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
    features: ["search", "meta", "resolve", ...(setting(c, "YOUTUBE_API_KEY") ? ["youtube"] : []), ...(database(c) ? ["accounts", "sync"] : [])],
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

app.route("/v1", accounts);

// Cloudflare Workers: requests, and the daily cleanup from the cron trigger in wrangler.toml
export default {
  fetch: app.fetch,
  async scheduled(_event: unknown, env: Env) {
    const db = databaseOf(env);
    if (db) console.log("Cleanup:", await cleanup(await db, mailConfig(env)));
  },
};
