// bun test – accounts and sync against SQLite in memory; Resend is replaced by a fake fetch.
import { afterEach, beforeEach, expect, test } from "bun:test";
import { app } from "../src/index";
import { sqlite } from "../src/sqlite";

const realFetch = globalThis.fetch;
let env: { db: ReturnType<typeof sqlite>; RESEND_API_KEY: string };
let mails: { to: string[]; subject: string }[];

beforeEach(() => {
  env = { db: sqlite(), RESEND_API_KEY: "test" };
  mails = [];
  globalThis.fetch = (async (url: string, init: RequestInit) => {
    expect(url).toBe("https://api.resend.com/emails");
    mails.push(JSON.parse(String(init.body)));
    return new Response("{}");
  }) as any;
});
afterEach(() => (globalThis.fetch = realFetch));

let ip = 0;
const call = (method: string, path: string, body?: unknown, token?: string) =>
  app.request(
    path,
    {
      method,
      headers: { "content-type": "application/json", "x-real-ip": `10.0.0.${++ip}`, ...(token ? { authorization: `Bearer ${token}` } : {}) },
      body: body === undefined ? undefined : JSON.stringify(body),
    },
    env,
  );
const lastCode = () => mails.at(-1)!.subject.slice(0, 6);

async function login(email = "Felix@Example.org", device = "Test") {
  expect((await call("POST", "/v1/auth/email/start", { email })).status).toBe(200);
  const r = await call("POST", "/v1/auth/email/verify", { email, code: lastCode(), device });
  expect(r.status).toBe(200);
  return (await r.json() as any) as { token: string; user: { id: string; email: string } };
}

test("manifest lists accounts only with a database", async () => {
  expect((await (await app.request("/", {}, env)).json() as any).features).toContain("sync");
  expect((await (await app.request("/", {}, {})).json() as any).features).not.toContain("sync");
  expect((await app.request("/v1/me", {}, {})).status).toBe(501);
});

test("login with a code", async () => {
  const a = await login();
  expect(a.user.email).toBe("felix@example.org");
  expect(mails[0].to).toEqual(["felix@example.org"]);
  // The same address logs into the same account; the code works once
  const b = await login("felix@example.org", "Phone");
  expect(b.user.id).toBe(a.user.id);
  expect((await call("POST", "/v1/auth/email/verify", { email: "felix@example.org", code: lastCode() })).status).toBe(400);

  const me = await (await call("GET", "/v1/me", undefined, a.token)).json() as any;
  expect(me).toMatchObject({ id: a.user.id, email: "felix@example.org" });
  const sessions = await (await call("GET", "/v1/sessions", undefined, b.token)).json() as any;
  expect(sessions.map((s: any) => [s.device, s.current])).toEqual([
    ["Phone", true],
    ["Test", false],
  ]);
  expect((await call("POST", "/v1/auth/logout", undefined, a.token)).status).toBe(200);
  expect((await call("GET", "/v1/me", undefined, a.token)).status).toBe(401);
  expect((await call("GET", "/v1/me")).status).toBe(401);
});

test("wrong codes and too many mails", async () => {
  const email = "x@example.org";
  await call("POST", "/v1/auth/email/start", { email });
  const code = lastCode();
  const wrong = code === "000000" ? "111111" : "000000";
  for (let i = 0; i < 5; i++) expect((await call("POST", "/v1/auth/email/verify", { email, code: wrong })).status).toBe(400);
  // After 5 wrong tries even the right code no longer works
  expect((await call("POST", "/v1/auth/email/verify", { email, code })).status).toBe(400);
  for (let i = 0; i < 4; i++) expect((await call("POST", "/v1/auth/email/start", { email })).status).toBe(200);
  expect((await call("POST", "/v1/auth/email/start", { email })).status).toBe(429);
  expect((await call("POST", "/v1/auth/email/start", { email: "no-address" })).status).toBe(400);
});

test("sync: newest change wins, deletions and paging", async () => {
  const { token } = await login();
  const other = await login("someone@example.org");
  const post = (changes: unknown[], t = token) => call("POST", "/v1/sync", { changes }, t);

  let r = await (await post([
    { collection: "favorites", id: "s1", updated: 100, data: { title: "A" } },
    { collection: "playlists", id: "p1", updated: 100, data: { name: "Mix", songs: [] } },
  ])).json() as any;
  expect(r).toEqual({ seq: 2, applied: 2 });
  // Older change is ignored, newer one wins
  r = await (await post([{ collection: "favorites", id: "s1", updated: 50, data: { title: "old" } }])).json() as any;
  expect(r.applied).toBe(0);
  await post([{ collection: "playlists", id: "p1", updated: 200, deleted: true }]);

  const all = await (await call("GET", "/v1/sync?since=0", undefined, token)).json() as any;
  expect(all.more).toBe(false);
  expect(all.changes).toEqual([
    { collection: "favorites", id: "s1", updated: 100, data: { title: "A" } },
    { collection: "playlists", id: "p1", updated: 200, deleted: true },
  ]);
  const since = await (await call("GET", `/v1/sync?since=${all.seq}`, undefined, token)).json() as any;
  expect(since).toEqual({ seq: all.seq, more: false, changes: [] });
  // Other accounts see nothing of it
  expect((await (await call("GET", "/v1/sync", undefined, other.token)).json() as any).changes).toEqual([]);

  expect((await post([{ collection: "passwords", id: "x", updated: 1 }])).status).toBe(400);
  expect((await post([{ collection: "favorites", id: "x", updated: "1" }])).status).toBe(400);

  // 600 changes in two posts come back in two pages
  const many = Array.from({ length: 600 }, (_, i) => ({ collection: "history", id: `h${i}`, updated: 1000 + i, data: {} }));
  await post(many.slice(0, 500));
  await post(many.slice(500));
  const p1 = await (await call("GET", `/v1/sync?since=${all.seq}`, undefined, token)).json() as any;
  const p2 = await (await call("GET", `/v1/sync?since=${p1.seq}`, undefined, token)).json() as any;
  expect([p1.more, p1.changes.length, p2.more, p2.changes.length]).toEqual([true, 500, false, 100]);
});

test("export and account deletion", async () => {
  const { token, user } = await login();
  await call("POST", "/v1/sync", { changes: [{ collection: "favorites", id: "s1", updated: 1, data: { t: 1 } }] }, token);
  const ex = await (await call("GET", "/v1/export", undefined, token)).json() as any;
  expect(ex.user).toMatchObject({ id: user.id, email: "felix@example.org" });
  expect(ex.records).toHaveLength(1);

  expect((await call("DELETE", "/v1/me", { code: "123" }, token)).status).toBe(400);
  await call("POST", "/v1/auth/email/start", { email: "felix@example.org" });
  expect((await call("DELETE", "/v1/me", { code: lastCode() }, token)).status).toBe(200);
  expect((await call("GET", "/v1/me", undefined, token)).status).toBe(401);
  // Logging in again makes a new, empty account
  const again = await login();
  expect(again.user.id).not.toBe(user.id);
  expect((await (await call("GET", "/v1/sync", undefined, again.token)).json() as any).changes).toEqual([]);
});

test("cleanup: notice after 23 months, deletion 30 days later, activity resets it", async () => {
  const { cleanup, INACTIVE, NOTICE } = await import("../src/cleanup");
  const { migrate } = await import("../src/db");
  const db = await migrate(env.db);
  const a = await login("old@example.org");
  const b = await login("busy@example.org");
  const cfg = { key: "test", name: "Test" };
  const t0 = Date.now();
  mails = [];

  // Shortly before the notice: nothing happens
  expect(await cleanup(db, cfg, t0 + INACTIVE - NOTICE - 1000)).toEqual({ warned: 0, deleted: 0 });
  // Notice period begins: both get the mail
  const t1 = t0 + INACTIVE - NOTICE + 1000;
  expect(await cleanup(db, cfg, t1)).toEqual({ warned: 2, deleted: 0 });
  expect(mails.map((m) => m.to[0]).sort()).toEqual(["busy@example.org", "old@example.org"]);
  expect(mails[0].subject).toContain("deleted");
  // Running again sends nothing twice
  expect((await cleanup(db, cfg, t1 + 1000)).warned).toBe(0);
  // "busy" uses the account during the notice period
  await db.run("UPDATE users SET seen = ?, warned = NULL WHERE id = ?", t1 + DAY_MS, b.user.id);
  // After the notice period only "old" goes, with all its data
  expect(await cleanup(db, cfg, t1 + NOTICE + 1000)).toEqual({ warned: 0, deleted: 1 });
  expect(await db.first("SELECT id FROM users WHERE id = ?", a.user.id)).toBeNull();
  expect(await db.first("SELECT user_id FROM identities WHERE user_id = ?", a.user.id)).toBeNull();
  expect(await db.first("SELECT id FROM users WHERE id = ?", b.user.id)).not.toBeNull();
});

test("activity clears a pending notice", async () => {
  const s = await login("back@example.org");
  await env.db.run("UPDATE users SET warned = 1, seen = 1 WHERE id = ?", s.user.id);
  // The session counts as seen more than an hour ago, so this request records activity
  await env.db.run("UPDATE sessions SET seen = ? WHERE user_id = ?", Date.now() - 2 * 3600_000, s.user.id);
  expect((await call("GET", "/v1/me", undefined, s.token)).status).toBe(200);
  const u = await env.db.first<{ warned: number | null; seen: number }>("SELECT warned, seen FROM users WHERE id = ?", s.user.id);
  expect(u!.warned).toBeNull();
  expect(u!.seen).toBeGreaterThan(Date.now() - 60_000);
});

const DAY_MS = 24 * 3600_000;

test("no mail key: refused outside localhost, so nobody waits for a mail that never comes", async () => {
  const r = await app.request("https://hub.example.org/v1/auth/email/start", { method: "POST", headers: { "content-type": "application/json", "x-real-ip": "10.9.9.9" }, body: JSON.stringify({ email: "a@example.org" }) }, { db: env.db });
  expect(r.status).toBe(503);
});

test("Resend refuses: the client gets an error instead of ok", async () => {
  globalThis.fetch = (async () => new Response("domain not verified", { status: 403 })) as any;
  expect((await call("POST", "/v1/auth/email/start", { email: "a@example.org" })).status).toBe(502);
});

test("fixed source addresses redirect to where the source runs now", async () => {
  const a = await login();
  const put = (id: string, url: unknown, token = a.token) => call("PUT", `/v1/source-index/${id}`, { url }, token);
  expect((await put("abc123", "https://evil.example.org")).status).toBe(400);
  expect((await put("x", "https://a-b.trycloudflare.com")).status).toBe(400);
  expect((await put("abc123", "https://a-b.trycloudflare.com", "wrong")).status).toBe(401);

  const r = await put("abc123", "https://a-b.trycloudflare.com");
  expect(r.status).toBe(200);
  const fixed = ((await r.json()) as any).url as string;
  expect(fixed).toBe(`http://localhost/user/${a.user.id}/abc123/`);
  const path = new URL(fixed).pathname;

  const go = await app.request(`${path}search?q=a`, { method: "POST" }, env);
  expect(go.status).toBe(307);
  expect(go.headers.get("location")).toBe("https://a-b.trycloudflare.com/search?q=a");
  expect((await app.request(path.slice(0, -1), {}, env)).headers.get("location")).toBe("https://a-b.trycloudflare.com/");
  // Extra slashes must not turn into a protocol-relative URL to another host
  expect((await app.request(`${path}//evil.example.org/x`, {}, env)).headers.get("location")).toBe("https://a-b.trycloudflare.com/evil.example.org/x");
  // The preflight is answered here and not redirected
  const pre = await app.request(`${path}search`, { method: "OPTIONS", headers: { origin: "http://localhost:8101", "access-control-request-method": "POST" } }, env);
  expect(pre.status).toBe(204);

  // A new tunnel address after a restart
  await put("abc123", "https://c-d.trycloudflare.com");
  expect((await app.request(`${path}muzic.json`, {}, env)).headers.get("location")).toBe("https://c-d.trycloudflare.com/muzic.json");

  expect((await call("DELETE", "/v1/source-index/abc123", undefined, a.token)).status).toBe(200);
  const off = await app.request(`${path}muzic.json`, {}, env);
  expect(off.status).toBe(503);
  expect(off.headers.get("access-control-allow-origin")).toBe("*");
});
