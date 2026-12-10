// Accounts (login with a code by mail) and sync of the library (docs/BACKEND-API.md).
// Only hashes of codes and session tokens are stored.

import { Hono, type MiddlewareHandler } from "hono";
import type { Db } from "./db";
import { backendName, type C, database, type Env, setting } from "./env";
import { sendCode } from "./mail";

type Vars = { db: Db; user: string; session: string };
export const accounts = new Hono<{ Bindings: Env; Variables: Vars }>();

const MIN = 60_000;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;
const CODE_TTL = 10 * MIN;
const MAX_TRIES = 5;
const MAILS_PER_HOUR = 5;
const SESSION_IDLE = 365 * DAY;
export const COLLECTIONS = ["favorites", "saved", "playlists", "history", "sources", "settings"] as const;
const MAX_RECORDS = 50_000;
const MAX_HISTORY = 2000;
const PAGE = 500;
// One POST goes into the database as a single JSON value (D1 allows up to 2 MB)
const MAX_BATCH_BYTES = 1_500_000;

const hex = (b: ArrayBuffer | Uint8Array) => [...new Uint8Array(b)].map((x) => x.toString(16).padStart(2, "0")).join("");
const sha = async (s: string) => hex(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(s)));
const random = (n: number) => crypto.getRandomValues(new Uint8Array(n));
const token = () => btoa(String.fromCharCode(...random(32))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");

const normEmail = (e: unknown) => (typeof e === "string" ? e.trim().toLowerCase() : "");
const validEmail = (e: string) => e.length <= 254 && /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(e);

async function body(c: C): Promise<Record<string, any>> {
  const b = await c.req.json().catch(() => null);
  return b && typeof b === "object" && !Array.isArray(b) ? b : {};
}

// Mounted under /v1 next to the catalog routes, so the middleware is limited to these paths
const OWN = ["/auth/*", "/me", "/sessions", "/sessions/*", "/sync", "/export", "/source-index/*"];
const LOGGED_IN = OWN.filter((p) => p !== "/auth/*").concat("/auth/logout");

for (const p of OWN)
  accounts.use(p, async (c, next) => {
    const db = database(c);
    if (!db) return c.json({ error: "this backend has no accounts" }, 501);
    c.set("db", await db);
    await next();
  });

// Code requests per client address and hour, on top of the limit per address in login_codes.
// shortcut: counted per process like the general rate limit in index.ts.
const starts = new Map<string, { n: number; until: number }>();
function startAllowed(ip: string): boolean {
  const now = Date.now();
  const h = starts.get(ip);
  if (!h || h.until < now) {
    if (starts.size > 10_000) starts.clear();
    starts.set(ip, { n: 1, until: now + HOUR });
    return true;
  }
  return ++h.n <= 20;
}

/** Sends a login code. The answer is the same for known and unknown addresses. */
accounts.post("/auth/email/start", async (c) => {
  const email = normEmail((await body(c)).email);
  if (!validEmail(email)) return c.json({ error: "invalid email" }, 400);
  // Without a mail key the code only goes to the log: fine for trying it out locally, not for real users
  const local = /^(localhost|127\.0\.0\.1|\[::1\])$/.test(new URL(c.req.url).hostname);
  if (!setting(c, "RESEND_API_KEY") && !local) return c.json({ error: "this backend cannot send mail yet" }, 503);
  const ip = c.req.header("cf-connecting-ip") ?? c.req.header("x-real-ip") ?? "-";
  if (!startAllowed(ip)) return c.json({ error: "too many requests" }, 429);
  const db = c.var.db;
  const now = Date.now();
  const row = await db.first<{ sent: number; window: number }>("SELECT sent, window FROM login_codes WHERE email = ?", email);
  const fresh = !row || row.window + HOUR < now;
  if (!fresh && row.sent >= MAILS_PER_HOUR) return c.json({ error: "too many requests" }, 429);
  const code = String(crypto.getRandomValues(new Uint32Array(1))[0] % 1_000_000).padStart(6, "0");
  await db.run(
    `INSERT INTO login_codes (email, hash, expires, tries, sent, window) VALUES (?, ?, ?, 0, 1, ?)
     ON CONFLICT (email) DO UPDATE SET hash = excluded.hash, expires = excluded.expires, tries = 0,
       sent = CASE WHEN ? THEN 1 ELSE sent + 1 END, window = CASE WHEN ? THEN excluded.window ELSE window END`,
    email,
    await sha(`${email}:${code}`),
    now + CODE_TTL,
    now,
    fresh ? 1 : 0,
    fresh ? 1 : 0,
  );
  try {
    await sendCode({ key: setting(c, "RESEND_API_KEY"), from: setting(c, "MAIL_FROM"), name: backendName(c) }, email, code);
  } catch (e) {
    console.error(`Login mail failed: ${e}`);
    return c.json({ error: "the mail could not be sent" }, 502);
  }
  return c.json({ ok: true });
});

/** Checks a code; it can be used once. */
async function useCode(db: Db, email: string, code: unknown): Promise<boolean> {
  const row = await db.first<{ hash: string; expires: number; tries: number }>("SELECT hash, expires, tries FROM login_codes WHERE email = ?", email);
  if (!row || row.expires < Date.now() || row.tries >= MAX_TRIES) return false;
  if (typeof code !== "string" || (await sha(`${email}:${code.trim()}`)) !== row.hash) {
    await db.run("UPDATE login_codes SET tries = tries + 1 WHERE email = ?", email);
    return false;
  }
  // Keep the row for the mail limit, but the code no longer works
  await db.run("UPDATE login_codes SET expires = 0 WHERE email = ?", email);
  return true;
}

/** Removes an account with everything stored for it. */
export async function deleteUser(db: Db, user: string, email: string | null) {
  for (const t of ["records", "sessions", "identities", "source_index"]) await db.run(`DELETE FROM ${t} WHERE user_id = ?`, user);
  await db.run("DELETE FROM users WHERE id = ?", user);
  if (email) await db.run("DELETE FROM login_codes WHERE email = ?", email);
}

/** Notes activity (login, sync); a pending notice about deleting the account no longer applies. */
const active = (db: Db, user: string, now: number) => db.run("UPDATE users SET seen = ?, warned = NULL WHERE id = ?", now, user);

/** Logs in with the code (creates the account the first time) and returns a session token. */
accounts.post("/auth/email/verify", async (c) => {
  const b = await body(c);
  const email = normEmail(b.email);
  const db = c.var.db;
  if (!validEmail(email) || !(await useCode(db, email, b.code))) return c.json({ error: "invalid code" }, 400);
  const now = Date.now();
  let user = (await db.first<{ user_id: string }>("SELECT user_id FROM identities WHERE provider = 'email' AND subject = ?", email))?.user_id;
  if (!user) {
    user = crypto.randomUUID();
    await db.run("INSERT INTO users (id, created) VALUES (?, ?)", user, now);
    await db.run("INSERT INTO identities (provider, subject, user_id) VALUES ('email', ?, ?)", email, user);
  }
  await active(db, user, now);
  const t = token();
  const device = (typeof b.device === "string" ? b.device : "").trim().slice(0, 100) || "?";
  await db.run("INSERT INTO sessions (id, hash, user_id, device, created, seen) VALUES (?, ?, ?, ?, ?, ?)", hex(random(16)), await sha(t), user, device, now, now);
  return c.json({ token: t, user: { id: user, email } });
});

// Everything below needs `Authorization: Bearer <token>`
const auth: MiddlewareHandler<{ Bindings: Env; Variables: Vars }> = async (c, next) => {
  const t = c.req.header("authorization")?.match(/^Bearer\s+(\S+)$/i)?.[1];
  const db = c.var.db;
  const s = t ? await db.first<{ id: string; user_id: string; seen: number }>("SELECT id, user_id, seen FROM sessions WHERE hash = ?", await sha(t)) : null;
  const now = Date.now();
  if (s && s.seen + SESSION_IDLE < now) await db.run("DELETE FROM sessions WHERE id = ?", s.id);
  if (!s || s.seen + SESSION_IDLE < now) return c.json({ error: "not logged in" }, 401);
  if (s.seen + HOUR < now) {
    await db.run("UPDATE sessions SET seen = ? WHERE id = ?", now, s.id);
    await active(db, s.user_id, now);
  }
  c.set("user", s.user_id);
  c.set("session", s.id);
  await next();
};
for (const p of LOGGED_IN) accounts.use(p, auth);

accounts.post("/auth/logout", async (c) => {
  await c.var.db.run("DELETE FROM sessions WHERE id = ?", c.var.session);
  return c.json({ ok: true });
});

export const emailOf = async (db: Db, user: string) =>
  (await db.first<{ subject: string }>("SELECT subject FROM identities WHERE provider = 'email' AND user_id = ?", user))?.subject ?? null;

accounts.get("/me", async (c) => {
  const db = c.var.db;
  const u = await db.first<{ id: string; created: number }>("SELECT id, created FROM users WHERE id = ?", c.var.user);
  return c.json({ ...u, email: await emailOf(db, c.var.user) });
});

/** Deletes the account and all its data. Needs a fresh code (`/auth/email/start` with the account's address). */
accounts.delete("/me", async (c) => {
  const db = c.var.db;
  const user = c.var.user;
  const email = await emailOf(db, user);
  if (!email || !(await useCode(db, email, (await body(c)).code))) return c.json({ error: "invalid code" }, 400);
  await deleteUser(db, user, email);
  return c.json({ ok: true });
});

accounts.get("/sessions", async (c) => {
  const rows = await c.var.db.all<{ id: string; device: string; created: number; seen: number }>(
    "SELECT id, device, created, seen FROM sessions WHERE user_id = ? ORDER BY seen DESC, rowid DESC",
    c.var.user,
  );
  return c.json(rows.map((r) => ({ ...r, current: r.id === c.var.session })));
});

accounts.delete("/sessions/:id", async (c) => {
  const r = await c.var.db.run("DELETE FROM sessions WHERE id = ? AND user_id = ?", c.req.param("id"), c.var.user);
  return r.changes ? c.json({ ok: true }) : c.json({ error: "not found" }, 404);
});

type Row = { collection: string; id: string; data: string | null; updated: number; deleted: number; seq: number };
const out = (r: Row) => ({ collection: r.collection, id: r.id, updated: r.updated, ...(r.deleted ? { deleted: true } : { data: r.data == null ? null : JSON.parse(r.data) }) });

/** Changes since `since` (a `seq` from an earlier answer), oldest first, at most 500 per call. */
accounts.get("/sync", async (c) => {
  const db = c.var.db;
  const since = Math.max(Number(c.req.query("since")) || 0, 0);
  const rows = await db.all<Row>(
    "SELECT collection, id, data, updated, deleted, seq FROM records WHERE user_id = ? AND seq > ? ORDER BY seq LIMIT ?",
    c.var.user,
    since,
    PAGE + 1,
  );
  const more = rows.length > PAGE;
  if (more) rows.length = PAGE;
  const top = (await db.first<{ seq: number }>("SELECT seq FROM users WHERE id = ?", c.var.user))?.seq ?? 0;
  return c.json({ seq: more ? rows[rows.length - 1].seq : Math.max(top, since), more, changes: rows.map(out) });
});

/**
 * Takes changes `{collection, id, updated, data}` or `{collection, id, updated, deleted: true}`.
 * Per record the newest change wins (`updated`, milliseconds).
 */
accounts.post("/sync", async (c) => {
  const db = c.var.db;
  const user = c.var.user;
  const list = (await body(c)).changes;
  if (!Array.isArray(list) || list.length > PAGE) return c.json({ error: `changes must be a list of at most ${PAGE}` }, 400);
  const limit = Date.now() + DAY; // a wrong clock must not win forever
  const rows = [];
  for (const ch of list) {
    const ok =
      ch && COLLECTIONS.includes(ch.collection) && typeof ch.id === "string" && ch.id.length > 0 && ch.id.length <= 300 && Number.isSafeInteger(ch.updated) && ch.updated > 0;
    if (!ok) return c.json({ error: "invalid change", change: ch }, 400);
    rows.push({ c: ch.collection, i: ch.id, u: Math.min(ch.updated, limit), x: ch.deleted ? 1 : 0, d: ch.deleted ? null : (ch.data ?? null) });
  }
  const json = JSON.stringify(rows);
  if (json.length > MAX_BATCH_BYTES) return c.json({ error: "too large, send fewer changes at once" }, 413);
  if (!rows.length) return c.json({ seq: 0, applied: 0 });
  const count = (await db.first<{ n: number }>("SELECT count(*) AS n FROM records WHERE user_id = ?", user))?.n ?? 0;
  if (count + rows.length > MAX_RECORDS) return c.json({ error: "storage limit reached" }, 413);
  // Reserve one seq per change. shortcut: a pull running between this and the insert can miss these
  // changes until the next full sync; put both into one transaction if that shows up.
  const end = (await db.first<{ seq: number }>("UPDATE users SET seq = seq + ? WHERE id = ? RETURNING seq", rows.length, user))!.seq;
  const r = await db.run(
    `INSERT INTO records (user_id, collection, id, data, updated, deleted, seq)
     SELECT ?, j.value ->> 'c', j.value ->> 'i', j.value -> 'd', j.value ->> 'u', j.value ->> 'x', ? + j.key + 1 FROM json_each(?) AS j WHERE true
     ON CONFLICT (user_id, collection, id) DO UPDATE SET data = excluded.data, updated = excluded.updated, deleted = excluded.deleted, seq = excluded.seq
     WHERE excluded.updated > records.updated`,
    user,
    end - rows.length,
    json,
  );
  if (rows.some((x) => x.c === "history"))
    await db.run(
      `DELETE FROM records WHERE user_id = ? AND collection = 'history' AND id NOT IN
       (SELECT id FROM records WHERE user_id = ? AND collection = 'history' ORDER BY updated DESC LIMIT ?)`,
      user,
      user,
      MAX_HISTORY,
    );
  return c.json({ seq: end, applied: r.changes });
});

// ---------- Fixed addresses for sources hosted on a device ----------
// The device reports where a source runs now (a tunnel address that changes on every start);
// `/user/<user>/<id>/…` (index.ts) redirects there. Traffic itself does not pass this backend.

/** Reports older than this count as offline: the device reports every few minutes while the source runs. */
export const SOURCE_FRESH = 15 * MIN;
const MAX_INDEXED = 50;
const SOURCE_ID = /^[a-z0-9]{6,32}$/i;

/** Where a source may point: Cloudflare quick tunnels; plain localhost too when this backend runs locally (tests). */
// shortcut: only quick tunnels, so the index is no open redirect; widen when the app gets other tunnel kinds.
function tunnelUrl(c: C, v: unknown): string | null {
  if (typeof v !== "string" || v.length > 300) return null;
  let u: URL;
  try {
    u = new URL(v);
  } catch {
    return null;
  }
  const local = /^(localhost|127\.0\.0\.1)$/;
  const ok = (u.protocol === "https:" && /^[a-z0-9-]+\.trycloudflare\.com$/.test(u.hostname)) || (u.protocol === "http:" && local.test(u.hostname) && local.test(new URL(c.req.url).hostname));
  if (!ok || u.username || u.password) return null;
  return `${u.origin}${u.pathname.replace(/\/?$/, "/")}`;
}

/** Sets where the source `id` of this user runs now; the answer has its fixed address. */
accounts.put("/source-index/:id", async (c) => {
  const id = c.req.param("id");
  const url = tunnelUrl(c, (await body(c)).url);
  if (!SOURCE_ID.test(id) || !url) return c.json({ error: "invalid source id or url" }, 400);
  const db = c.var.db;
  const n = (await db.first<{ n: number }>("SELECT count(*) AS n FROM source_index WHERE user_id = ? AND id != ?", c.var.user, id))?.n ?? 0;
  if (n >= MAX_INDEXED) return c.json({ error: "too many sources" }, 413);
  await db.run(
    "INSERT INTO source_index (user_id, id, url, updated) VALUES (?, ?, ?, ?) ON CONFLICT (user_id, id) DO UPDATE SET url = excluded.url, updated = excluded.updated",
    c.var.user,
    id,
    url,
    Date.now(),
  );
  const base = setting(c, "SOURCE_INDEX_URL") ?? new URL(c.req.url).origin;
  return c.json({ url: `${base.replace(/\/$/, "")}/user/${c.var.user}/${id}/` });
});

/** The source went offline. */
accounts.delete("/source-index/:id", async (c) => {
  await c.var.db.run("DELETE FROM source_index WHERE user_id = ? AND id = ?", c.var.user, c.req.param("id"));
  return c.json({ ok: true });
});

/** All data of the account as JSON (right of access). */
accounts.get("/export", async (c) => {
  const db = c.var.db;
  const rows = await db.all<Row>("SELECT collection, id, data, updated, deleted, seq FROM records WHERE user_id = ? AND deleted = 0 ORDER BY collection, id", c.var.user);
  const me = await db.first<{ id: string; created: number }>("SELECT id, created FROM users WHERE id = ?", c.var.user);
  const sources = await db.all("SELECT id, url, updated FROM source_index WHERE user_id = ? ORDER BY id", c.var.user);
  return c.json({ user: { ...me, email: await emailOf(db, c.var.user) }, records: rows.map(out), sources });
});
