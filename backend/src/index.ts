// MuzicStream backend: HTTP API (docs/BACKEND-API.md). Runs as a Cloudflare Worker (this file)
// and with Bun (server.ts, Docker).

import { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { cors } from "hono/cors";
import pkg from "../package.json";
import { accounts, SOURCE_FRESH } from "./accounts";
import { cleanup } from "./cleanup";
import { backendName, database, databaseOf, type Env, mailConfig, setting } from "./env";
import { identify } from "./identify";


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
  console.error(err);
  return c.json({ error: "upstream failed" }, 502);
});

app.get("/", (c) =>
  c.json({
    muzicBackend: 1,
    name: backendName(c),
    version: pkg.version,
    features: [...(database(c) ? ["accounts", "sync"] : []), ...(setting(c, "ACOUSTID_API_KEY") ? ["identify"] : [])],
    contact: setting(c, "BACKEND_CONTACT") ?? null,
  }),
);

app.route("/v1", accounts);
app.route("/v1", identify);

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
