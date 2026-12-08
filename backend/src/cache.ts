// Answers from Spotify and Deezer, shared by all users of this backend.
// shortcut: memory of one process (one isolate on Cloudflare), lost on restart; move to D1/SQLite with Phase D.

const MAX = 5000;
const store = new Map<string, { until: number; value: Promise<unknown> }>();

/**
 * `fn()` once per `key` for `ttl` seconds (or `ttl(result)`). Concurrent callers share one request;
 * failures are not kept.
 */
export function cached<T>(key: string, ttl: number | ((v: T) => number), fn: () => Promise<T>): Promise<T> {
  const now = Date.now();
  const hit = store.get(key);
  if (hit && hit.until > now) return hit.value as Promise<T>;
  if (store.size >= MAX) store.delete(store.keys().next().value!);
  const value = fn();
  const entry = { until: now + (typeof ttl === "number" ? ttl : 60) * 1000, value };
  store.set(key, entry);
  value.then(
    (v) => typeof ttl === "function" && (entry.until = Date.now() + ttl(v) * 1000),
    () => store.get(key) === entry && store.delete(key),
  );
  return value;
}
