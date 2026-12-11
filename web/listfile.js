// Song lists from M3U and CSV files (#13), as items for matching in the sources (`lookup`).
// Same rules as desktop/crates/muzic-core/src/listfile.rs.

import { normalizeLink, idOf } from "./songid.js";

/** A track URI of a list (`spotify:track:ID`) as the song's link. */
const uriLink = (v) => (v?.startsWith("spotify:track:") ? "https://open.spotify.com/track/" + v.slice(14) : v);

/** The song straight from a list item, without asking a source; null without a link (the song ID is made from it). */
export function itemSong(it, fmtDur) {
  const link = it.link && normalizeLink(it.link);
  if (!link || !it.title) return null;
  return {
    type: "song", key: idOf(link), link, title: it.title,
    artists: it.artist ? [{ name: it.artist }] : [],
    album: it.album ? { name: it.album } : undefined,
    subtitle: it.artist || "",
    duration: it.dur ? fmtDur(it.dur) : "",
    dur: it.dur, explicit: false, isrc: it.isrc, alts: [],
  };
}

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
  const link = col(["link", "url", "track uri", "uri"]);
  return lines.slice(1).flatMap((l) => {
    const f = fields(l, sep);
    const get = (i) => (i === undefined ? undefined : f[i] || undefined);
    const t = get(title);
    if (!t) return [];
    const lk = uriLink(get(link));
    const dur = get(ms) ? Number(get(ms)) / 1000 : get(secs) ? parseDur(get(secs)) : undefined;
    // Exportify joins several artists with ";": the first is enough to find the song
    const it = { title: t, artist: (get(artist) || "").split(";")[0].trim() };
    if (get(album)) it.album = get(album);
    if (dur > 0) it.dur = dur;
    if (get(isrc)) it.isrc = get(isrc);
    if (lk?.startsWith("http")) it.link = lk;
    return [it];
  });
}
