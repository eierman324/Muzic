// Song IDs: base64url of the normalized link (docs/SONG-FORMAT.md, section 1).
// Same rules as desktop/crates/muzic-core/src/songid.rs; keep both in step.

// Like Rust's form_urlencoded (only letters, digits and *-._ stay), space as %20
const encodeId = (s) =>
  encodeURIComponent(s).replace(/[!'()~]/g, (c) => "%" + c.charCodeAt(0).toString(16).toUpperCase());

/** The link a song gets: `origin` from the source, else YouTube Music for a `ytId`, else the source's own address. */
export function songLink(srcUrl, trackId, origin, ytId) {
  const o = origin && normalizeLink(origin);
  if (o) return o;
  if (ytId) return `https://music.youtube.com/watch?v=${ytId}`;
  const base = srcUrl.endsWith("/") ? srcUrl : srcUrl + "/";
  const link = `${base}track/${encodeId(String(trackId))}`;
  return normalizeLink(link) || link;
}

/** Normalized form of a link, null if it is not an http(s) URL. */
export function normalizeLink(link) {
  let u;
  try {
    u = new URL(String(link).trim());
  } catch {
    return null;
  }
  if (u.protocol !== "http:" && u.protocol !== "https:") return null;
  let host = u.hostname.toLowerCase();
  for (const p of ["www.", "m."]) if (host.startsWith(p)) host = host.slice(p.length);
  let path = u.pathname.replace(/\/+$/, "");
  let query = "";
  if (host === "open.spotify.com") {
    const segs = path.split("/").filter(Boolean);
    if (segs[0]?.startsWith("intl-")) segs.shift();
    path = "/" + segs.join("/");
  } else if (host === "deezer.com") {
    host = "www.deezer.com"; // Deezer links are only recognized with www
  } else if (host === "music.apple.com") {
    const i = u.searchParams.get("i"); // the song inside an album link
    if (i != null) query = `?i=${i}`;
  } else if (host === "youtu.be") {
    const v = path.replace(/^\/+/, "");
    return v ? `https://music.youtube.com/watch?v=${v}` : null;
  } else if (host === "youtube.com" || host === "music.youtube.com") {
    const v = u.searchParams.get("v");
    if (v != null) {
      host = "music.youtube.com";
      query = `?v=${v}`;
    }
  }
  return `https://${host}${u.port ? ":" + u.port : ""}${path}${query}`;
}

/** The ID of an already normalized link. */
export function idOf(link) {
  const bytes = new TextEncoder().encode(link.replace(/^https:\/\//, ""));
  let bin = "";
  for (const b of bytes) bin += String.fromCharCode(b);
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

/** The link an ID stands for, null if it is no ID. */
export function linkOf(id) {
  try {
    const bin = atob(id.replace(/-/g, "+").replace(/_/g, "/"));
    return "https://" + new TextDecoder("utf-8", { fatal: true }).decode(Uint8Array.from(bin, (c) => c.charCodeAt(0)));
  } catch {
    return null;
  }
}

/** True for keys from before the song format (`sourceId~trackId`); base64url never contains `~`. */
export const isOldKey = (key) => String(key).includes("~");
