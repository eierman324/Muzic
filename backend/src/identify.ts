// Song recognition: a player sends the fingerprint of an audio file, the backend asks AcoustID
// with its own key (docs/BACKEND-API.md). Nothing is stored.

import { Hono } from "hono";
import { type Env, setting } from "./env";

export const identify = new Hono<{ Bindings: Env }>();

type Answer = {
  status?: string;
  error?: { message?: string };
  results?: { score?: number; recordings?: { title?: string; sources?: number; artists?: { name?: string }[] }[] }[];
};

/** The most submitted recording of the best-scoring result. */
function best(a: Answer): { title: string; artist: string } | null {
  const results = (a.results ?? []).filter((r) => (r.score ?? 0) >= 0.5).sort((x, y) => (y.score ?? 0) - (x.score ?? 0));
  for (const r of results) {
    const rec = (r.recordings ?? []).filter((x) => x.title).sort((x, y) => (y.sources ?? 0) - (x.sources ?? 0))[0];
    if (rec) return { title: rec.title!, artist: rec.artists?.[0]?.name ?? "" };
  }
  return null;
}

identify.post("/identify", async (c) => {
  const key = setting(c, "ACOUSTID_API_KEY");
  if (!key) return c.json({ error: "this backend has no song recognition" }, 501);
  const b = (await c.req.json().catch(() => null)) as { fingerprint?: unknown; duration?: unknown } | null;
  const fingerprint = b?.fingerprint;
  const duration = Math.round(Number(b?.duration));
  // Two minutes of audio give about 4,000 characters
  if (typeof fingerprint !== "string" || !/^[A-Za-z0-9_-]{1,20000}$/.test(fingerprint) || !(duration >= 1 && duration <= 86_400))
    return c.json({ error: "invalid fingerprint or duration" }, 400);
  const r = await fetch("https://api.acoustid.org/v2/lookup", {
    method: "POST",
    body: new URLSearchParams({ client: key, duration: String(duration), fingerprint, meta: "recordings sources" }),
    signal: AbortSignal.timeout(15_000),
  });
  const a = (await r.json().catch(() => null)) as Answer | null;
  if (a?.status !== "ok") {
    console.error("AcoustID:", r.status, a?.error?.message);
    return c.json({ error: "upstream failed" }, 502);
  }
  return c.json({ match: best(a) });
});
