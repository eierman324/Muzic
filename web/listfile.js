// Song lists from M3U and CSV files (#13), as items for the backend's `/v1/match`.
// Same rules as desktop/crates/muzic-core/src/listfile.rs.

const trackLink = (id) => `https://open.spotify.com/track/${id}`;

/** Items `{title, artist, album?, dur?, isrc?, link?}` of an M3U or CSV file (recognized by content). */
export function parseList(text) {
  text = String(text).replace(/^﻿/, "");
  return /^\s*#EXTM3U/.test(text) || /^#EXTINF/m.test(text) ? parseM3u(text) : parseCsv(text);
}

const split = (name) => {
  const i = name.indexOf(" - ");
  return i < 0 ? ["", name.trim()] : [name.slice(0, i).trim(), name.slice(i + 3).trim()];
};

function parseM3u(text) {
  const out = [];
  let pending = null;
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    if (line.startsWith("#EXTINF:")) {
      // #EXTINF:215,Artist - Title
      const info = line.slice(8);
      const c = info.indexOf(",");
      const dur = parseFloat(c < 0 ? info : info.slice(0, c));
      const [artist, title] = split(c < 0 ? "" : info.slice(c + 1));
      pending = { title, artist, ...(dur > 0 ? { dur } : {}) };
    } else if (line && !line.startsWith("#")) {
      let it = pending;
      pending = null;
      if (!it) {
        // Plain file path: "Artist - Title.mp3"
        const file = line.split(/[\/\\]/).pop();
        const [artist, title] = split(file.replace(/\.[^.]*$/, ""));
        it = { title, artist };
      }
      if (line.startsWith("http")) it.link = line;
      if (it.title || it.link) out.push(it);
    }
  }
  return out;
}

/** One CSV line (RFC 4180 quotes). */
function fields(line, sep) {
  const out = [""];
  let q = false;
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (c === '"' && q && line[i + 1] === '"') (out[out.length - 1] += '"'), i++;
    else if (c === '"') q = !q;
    else if (c === sep && !q) out.push("");
    else out[out.length - 1] += c;
  }
  return out.map((f) => f.trim());
}

const parseDur = (v) => {
  const n = v.split(":").reduce((a, p) => a * 60 + Number(p.trim()), 0);
  return n > 0 && isFinite(n) ? n : undefined;
};

function parseCsv(text) {
  const lines = text.split(/\r?\n/).filter((l) => l.trim());
  if (!lines.length) return [];
  const sep = (lines[0].match(/;/g) || []).length > (lines[0].match(/,/g) || []).length ? ";" : ",";
  const head = fields(lines[0], sep).map((h) => h.toLowerCase());
  // Column names of common exports (Exportify, TuneMyMusic, Soundiiz, our own)
  const col = (names) => {
    const i = head.findIndex((h) => names.includes(h));
    return i < 0 ? undefined : i;
  };
  const title = col(["title", "track name", "track", "name", "song", "titel"]);
  if (title === undefined) return [];
  const artist = col(["artist", "artist name(s)", "artists", "artist name", "interpret", "künstler"]);
  const album = col(["album", "album name"]);
  const ms = col(["duration (ms)", "track duration (ms)", "duration_ms"]);
  const secs = col(["duration", "length", "dauer", "länge"]);
  const isrc = col(["isrc"]);
  const link = col(["spotify - id", "track uri", "uri", "link", "url", "spotify track uri"]);
  return lines.slice(1).flatMap((l) => {
    const f = fields(l, sep);
    const get = (i) => (i === undefined ? undefined : f[i] || undefined);
    const t = get(title);
    if (!t) return [];
    let lk = get(link);
    if (lk?.startsWith("spotify:track:")) lk = trackLink(lk.slice(14));
    else if (lk && /^[A-Za-z0-9]{22}$/.test(lk)) lk = trackLink(lk);
    const dur = get(ms) ? Number(get(ms)) / 1000 : get(secs) ? parseDur(get(secs)) : undefined;
    const it = { title: t, artist: get(artist) || "" };
    if (get(album)) it.album = get(album);
    if (dur > 0) it.dur = dur;
    if (get(isrc)) it.isrc = get(isrc);
    if (lk?.startsWith("http")) it.link = lk;
    return [it];
  });
}
