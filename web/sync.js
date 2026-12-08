// Account and sync with the backend (docs/BACKEND-API.md, sections Accounts and Sync).
// The library stays in localStorage; the backend keeps a copy. A "shadow" remembers a hash of each
// record as last synced, so a sync sends only what changed here since then (and deletions).

import * as B from "./backend.js";
import { applyRecords, toRecords } from "./library.js";

const ACCOUNT = "ms:account";
const SHADOW = "ms:syncShadow";
const SEQ = "ms:syncSeq";
const MAX_CHANGES = 500;
const MAX_BYTES = 1_200_000;

const read = (k, d) => {
  try {
    const v = localStorage.getItem(k);
    return v == null ? d : JSON.parse(v);
  } catch {
    return d;
  }
};
const write = (k, v) => {
  try {
    if (v == null) localStorage.removeItem(k);
    else localStorage.setItem(k, JSON.stringify(v));
  } catch {}
};

/** { email, url, token } while logged in at the current backend, else null. */
export function account() {
  const a = read(ACCOUNT, null);
  return a?.token && a.url === B.url() ? a : null;
}

let ctx = null; // { lib, save, sources, fmtDur, label, onPulled, onStatus }
let status = { state: "idle" }; // idle | syncing | ok | error
const setStatus = (s) => {
  status = s;
  ctx?.onStatus?.(s);
};
export const syncStatus = () => status;

async function api(method, path, body, token = account()?.token) {
  const r = await fetch(new URL(path, B.url()), {
    method,
    headers: { ...(body ? { "content-type": "application/json" } : {}), ...(token ? { authorization: `Bearer ${token}` } : {}) },
    body: body ? JSON.stringify(body) : undefined,
    signal: AbortSignal.timeout(30_000),
  });
  const data = await r.json().catch(() => ({}));
  if (r.status === 401 && token) forget();
  if (!r.ok) throw new Error(data.error || `HTTP ${r.status}`);
  return data;
}

/** Whether the current backend offers accounts and sync. */
export async function available() {
  if (!B.url()) return false;
  const m = await B.info();
  return (m.features || []).includes("sync");
}

export const sendCode = (email) => api("POST", "v1/auth/email/start", { email }, null);

/** Logs in with the code from the mail; then merges the library with the account. */
export async function login(email, code) {
  const device = (navigator.userAgentData?.platform || navigator.platform || "") + " · Web";
  const r = await api("POST", "v1/auth/email/verify", { email, code, device }, null);
  write(ACCOUNT, { email: r.user.email, url: B.url(), token: r.token });
  write(SHADOW, null);
  write(SEQ, 0);
  await syncNow();
}

/** Ends the session; the library stays on this device. */
export async function logout() {
  await api("POST", "v1/auth/logout").catch(() => {});
  forget();
}
function forget() {
  write(ACCOUNT, null);
  write(SHADOW, null);
  write(SEQ, 0);
  setStatus({ state: "idle" });
}

/** Deletes the account and its data at the backend (needs a fresh code, see `sendCode`). */
export async function deleteAccount(code) {
  await api("DELETE", "v1/me", { code });
  forget();
}

// FNV-1a over the record without `alts`: locations change often and are found again on each device
function hash(data) {
  const s = JSON.stringify(data, (k, v) => (k === "alts" ? undefined : v));
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 0x01000193);
  return (h >>> 0).toString(36);
}

let running = null;
let applying = false;

/** Sends local changes, then fetches the backend's. Safe to call often. */
export function syncNow() {
  if (!ctx || !account()) return Promise.resolve();
  running ||= run()
    .then(() => setStatus({ state: "ok", at: Date.now() }))
    .catch((e) => setStatus({ state: "error", error: e.message }))
    .finally(() => (running = null));
  return running;
}

async function run() {
  setStatus({ state: "syncing" });
  let shadow = read(SHADOW, null);
  if (!shadow) {
    // First sync on this device: take the account's data first, merging with what is here
    shadow = {};
    await pull(shadow, true);
  }
  await push(shadow);
  await pull(shadow, false);
}

async function push(shadow) {
  const recs = toRecords(ctx.lib, ctx.sources());
  const now = Date.now();
  const out = [];
  for (const [k, r] of recs) {
    const h = hash(r.data);
    if (shadow[k] !== h) out.push([k, h, { ...r, updated: now }]);
  }
  for (const k of Object.keys(shadow))
    if (!recs.has(k)) {
      const i = k.indexOf("/");
      out.push([k, null, { collection: k.slice(0, i), id: k.slice(i + 1), updated: now, deleted: true }]);
    }
  // In pieces the backend accepts (count and size)
  while (out.length) {
    const batch = [];
    let size = 0;
    while (out.length && batch.length < MAX_CHANGES) {
      const n = JSON.stringify(out[0][2]).length;
      if (batch.length && size + n > MAX_BYTES) break;
      size += n;
      batch.push(out.shift());
    }
    await api("POST", "v1/sync", { changes: batch.map((b) => b[2]) });
    for (const [k, h] of batch) {
      if (h) shadow[k] = h;
      else delete shadow[k];
    }
    write(SHADOW, shadow);
  }
}

async function pull(shadow, merge) {
  let seq = merge ? 0 : read(SEQ, 0);
  let changed = false;
  for (;;) {
    const r = await api("GET", `v1/sync?since=${seq}`);
    if (r.changes?.length) {
      // On the first sync, records that exist on both sides stay out of the shadow, so the merged
      // version is sent back
      const before = merge ? toRecords(ctx.lib, ctx.sources()) : null;
      const done = applyRecords(ctx.lib, r.changes, ctx.sources(), { fmtDur: ctx.fmtDur, label: ctx.label, merge });
      // The shadow gets the record as this device stores it, so a song whose source is unknown
      // here is not sent back without that location.
      // shortcut: a later local edit of such a record does send it back without it.
      const now = toRecords(ctx.lib, ctx.sources());
      for (const k of done) {
        if (before?.has(k)) continue;
        const rec = now.get(k);
        if (rec) shadow[k] = hash(rec.data);
        else delete shadow[k];
      }
      changed = true;
    }
    seq = r.seq;
    if (!r.more) break;
  }
  write(SHADOW, shadow);
  write(SEQ, seq);
  if (changed) {
    applying = true;
    try {
      ctx.save();
    } finally {
      applying = false;
    }
    ctx.onPulled?.();
  }
}

let timer;
/** Call after every change of the library: syncs a few seconds later. */
export function changed() {
  if (applying || !account()) return;
  clearTimeout(timer);
  timer = setTimeout(syncNow, 3000);
}

/** Starts syncing (at start, every 5 minutes and when the tab comes back). */
export function init(c) {
  ctx = c;
  syncNow();
  setInterval(syncNow, 5 * 60_000);
  document.addEventListener("visibilitychange", () => document.visibilityState === "visible" && syncNow());
}
