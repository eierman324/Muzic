// Client for a MuzicStream backend (docs/BACKEND-API.md): accounts and library sync (sync.js).

import { t as tr } from "./i18n.js";

const KEY = "ms:backend";
export const DEFAULT_URL = "https://hub.muzic.stream/";

const read = (k, d) => {
  try {
    const v = localStorage.getItem(k);
    return v == null ? d : JSON.parse(v);
  } catch {
    return d;
  }
};

/** Address of the backend ("" = off). */
export const url = () => read(KEY, DEFAULT_URL);
export function setUrl(u) {
  u = String(u || "").trim();
  if (u) {
    if (!/^https?:\/\//i.test(u)) u = "https://" + u;
    const p = new URL(u);
    if (p.protocol !== "https:" && !/^(localhost|127\.0\.0\.1|\[::1\])$/.test(p.hostname)) throw new Error("https");
    if (!p.pathname.endsWith("/")) p.pathname += "/";
    p.search = p.hash = "";
    u = p.toString();
  }
  try {
    localStorage.setItem(KEY, JSON.stringify(u));
  } catch {}
}

/** Manifest (`GET /`), for the settings. */
export async function info(u = url()) {
  const r = await fetch(new URL("./", u), { signal: AbortSignal.timeout(8000) });
  const m = await r.json();
  if (m?.muzicBackend !== 1) throw new Error(tr("not a backend"));
  return m;
}
