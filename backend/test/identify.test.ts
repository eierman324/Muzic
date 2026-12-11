// bun test – song recognition; AcoustID is replaced by a fake fetch.
import { afterEach, expect, test } from "bun:test";
import { app } from "../src/index";

const realFetch = globalThis.fetch;
afterEach(() => (globalThis.fetch = realFetch));

let ip = 0;
const call = (body: unknown, env: object = { ACOUSTID_API_KEY: "secret" }) =>
  app.request("/v1/identify", { method: "POST", headers: { "content-type": "application/json", "x-real-ip": `10.1.0.${++ip}` }, body: JSON.stringify(body) }, env);

const acoustid = (answer: unknown) => {
  const sent: string[] = [];
  globalThis.fetch = (async (_: string, init: RequestInit) => {
    sent.push(String(init.body));
    return Response.json(answer);
  }) as any;
  return sent;
};

test("answers with the best recording and keeps the key to itself", async () => {
  const sent = acoustid({
    status: "ok",
    results: [
      { score: 0.3, recordings: [{ title: "no" }] },
      { score: 0.9, recordings: [{ title: "rare", sources: 1 }, { title: "Song", sources: 40, artists: [{ name: "A" }] }] },
    ],
  });
  const r = await call({ fingerprint: "AQAAx_-9", duration: 201.6 });
  expect(await r.json()).toEqual({ match: { title: "Song", artist: "A" } });
  expect(sent[0]).toContain("client=secret");
  expect(sent[0]).toContain("duration=202");
});

test("no match, bad input, no key, AcoustID error", async () => {
  acoustid({ status: "ok", results: [] });
  expect(await (await call({ fingerprint: "AQAA", duration: 10 })).json()).toEqual({ match: null });
  expect((await call({ fingerprint: "not a fingerprint!", duration: 10 })).status).toBe(400);
  expect((await call({ fingerprint: "AQAA" })).status).toBe(400);
  expect((await call({ fingerprint: "AQAA", duration: 10 }, {})).status).toBe(501);
  acoustid({ status: "error", error: { message: "invalid API key" } });
  expect((await call({ fingerprint: "AQAA", duration: 10 })).status).toBe(502);
});
