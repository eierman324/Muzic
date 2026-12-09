// MuzicStream – UI and player
// The music comes from sources the user adds themselves (see sources.js
// and docs/SOURCE-API.md). Everything personal (sources, favorites, history,
// queue) lives only in the browser's localStorage.

import * as S from "./sources.js";
import { sameTrack } from "./match.js";
import { exportLibrary, importLibrary, upgrade } from "./library.js";
import { t as tr, lang, setLang, translateDom } from "./i18n.js";
import * as B from "./backend.js";
import { parseList } from "./listfile.js";
import * as Lyrics from "./lyrics.js";
import * as Fx from "./fx.js";
import * as Sync from "./sync.js";

const DOCS_URL = "https://github.com/eierman324/MuzicStream/blob/main/docs/SOURCE-API.md";
const $ = (id) => document.getElementById(id);
const view = $("view");
const audio = $("audio");
translateDom(); // static text in index.html, before the first render

// ---------- Storage ----------
const store = {
  get(key, def) {
    try {
      const v = localStorage.getItem("ms:" + key);
      return v == null ? def : JSON.parse(v);
    } catch {
      return def;
    }
  },
  set(key, val) {
    try {
      localStorage.setItem("ms:" + key, JSON.stringify(val));
    } catch {}
  },
};

// Old entries (from before the source system) have no "alts" → drop them
const valid = (t) => t && Array.isArray(t.alts);
// Songs saved before the song format (key `sourceId~trackId`) get their song ID (docs/SONG-FORMAT.md)
const up = (t) => upgrade(t, S.all());
const lib = {
  songs: store.get("favSongs", []).filter(valid).map(up),
  saved: store.get("saved", []).filter((s) => s?.ref),
  history: store.get("history", []).filter((h) => valid(h?.item)).map((h) => ({ ...h, item: up(h.item) })),
  // Own playlists: { uid, name, origin, thumb, createdAt, songs } (format of the library file)
  playlists: store.get("playlists", []).filter((p) => p?.uid && Array.isArray(p.songs)).map((p) => ({ ...p, songs: p.songs.filter(valid).map(up) })),
};
const saveLib = () => {
  store.set("favSongs", lib.songs);
  store.set("saved", lib.saved);
  store.set("history", lib.history);
  store.set("playlists", lib.playlists);
  Sync.changed();
};
saveLib();

// Store only the fields the UI needs
const slim = (i) => ({
  type: i.type,
  key: i.key,
  link: i.link,
  ref: i.ref,
  title: i.title,
  subtitle: i.subtitle,
  label: i.label,
  artists: i.artists?.slice(0, 4),
  album: i.album,
  duration: i.duration,
  dur: i.dur,
  thumb: i.thumb,
  explicit: i.explicit,
  isrc: i.isrc,
  ytId: i.ytId,
  alts: i.alts?.slice(0, 8),
  src: i.src,
});
const asMatch = (t) => ({ title: t.title, artists: t.artists, duration: t.dur, isrc: t.isrc, ytId: t.ytId });
const same = (a, b) => a && b && (a.key === b.key || sameTrack(asMatch(a), asMatch(b)));
const findFav = (item) => lib.songs.find((s) => same(s, item));
const isSaved = (ref) => lib.saved.some((s) => s.ref === ref);

function toggleFavSong(item) {
  if (findFav(item)) {
    lib.songs = lib.songs.filter((s) => !same(s, item));
    toast(tr("Removed from library"));
  } else {
    lib.songs.unshift({ ...slim(item), addedAt: Date.now() });
    toast(tr("Added to library"));
  }
  saveLib();
  syncFavs();
}
function toggleSaved(item) {
  if (isSaved(item.ref)) {
    lib.saved = lib.saved.filter((s) => s.ref !== item.ref);
    toast(tr("Removed from library"));
  } else {
    lib.saved.unshift({ ...slim(item), addedAt: Date.now() });
    toast(tr("Saved"));
  }
  saveLib();
}

// ---------- Playlists ----------
const findPl = (uid) => lib.playlists.find((p) => p.uid === uid);
/** Adds songs that are not in the playlist yet; returns how many. */
function addSongs(p, items) {
  const keys = new Set(p.songs.map((t) => t.key));
  let n = 0;
  for (const t of items)
    if (t?.type === "song" && !keys.has(t.key)) {
      p.songs.push(slim(t));
      keys.add(t.key);
      n++;
    }
  return n;
}
function newPlaylist(name, items = [], extra = {}) {
  const p = { uid: crypto.randomUUID(), name, createdAt: Date.now(), songs: [], ...extra };
  addSongs(p, items);
  lib.playlists.unshift(p);
  saveLib();
  return p;
}
const plThumb = (p) => p.thumb || p.songs.find((t) => t.thumb)?.thumb;
/** Cover of a playlist: its own picture, else a 2×2 mosaic of the first four different song covers. */
function plCover(p, cls = "") {
  const thumbs = p.thumb ? [] : [...new Set(p.songs.map((t) => t.thumb).filter(Boolean))].slice(0, 4);
  if (thumbs.length < 4) return img(plThumb(p), cls, p.name);
  return `<div class="mosaic ${cls}" role="img" aria-label="${esc(p.name)}">${thumbs.map((t) => img(t)).join("")}</div>`;
}

// Menu "Add to playlist" next to the button that opened it
let plPending = [];
function openPlMenu(anchor, items) {
  plPending = items.filter((t) => t?.type === "song");
  if (!plPending.length) return;
  let m = $("plmenu");
  if (!m) {
    m = Object.assign(document.createElement("div"), { id: "plmenu", className: "plmenu" });
    m.setAttribute("role", "menu");
    document.body.append(m);
  }
  m.innerHTML =
    `<b>${tr("Add to playlist")}</b><button role="menuitem" data-act="plpick" data-u="">${icon("add")}${tr("New playlist …")}</button>` +
    lib.playlists.map((p) => `<button role="menuitem" data-act="plpick" data-u="${esc(p.uid)}">${esc(p.name)}<small>${p.songs.length}</small></button>`).join("") +
    (plPending.length === 1 ? `<hr><button role="menuitem" data-act="dlopen">${icon("dl")}${tr("Download …")}</button>` : "");
  m.hidden = false;
  const r = anchor.getBoundingClientRect();
  const h = m.offsetHeight;
  const w = m.offsetWidth;
  m.style.left = Math.max(8, Math.min(r.right - w, innerWidth - w - 8)) + "px";
  m.style.top = (r.bottom + h + 8 < innerHeight ? r.bottom + 4 : Math.max(8, r.top - h - 4)) + "px";
  m.querySelector("button").focus();
}
function closePlMenu() {
  const m = $("plmenu");
  if (m) m.hidden = true;
}
function pickPlaylist(uid) {
  closePlMenu();
  let p = uid ? findPl(uid) : null;
  if (!p) {
    const name = prompt(tr("Name of the new playlist"), "")?.trim();
    if (!name) return;
    p = newPlaylist(name);
  }
  const n = addSongs(p, plPending);
  saveLib();
  toast(n ? tr("Added {n} songs to “{name}”", { n, name: p.name }) : tr("Already in “{name}”", { name: p.name }));
}
document.addEventListener("keydown", (e) => e.key === "Escape" && closePlMenu());
window.addEventListener("scroll", closePlMenu, { passive: true });

// ---------- Helpers ----------
const esc = (s) =>
  String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
const icon = (id) => `<svg><use href="#i-${id}"/></svg>`;
const fmt = (s) => {
  if (!isFinite(s) || s < 0) return "0:00";
  s = Math.floor(s);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const ss = String(s % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
};
const pad2 = (n) => String(n).padStart(2, "0");
/** Artist names as links to their pages where known (#65). */
const artistLinks = (t) => (t.artists?.length ? t.artists.map((a) => (a.ref ? `<a href="${browseHref(a.ref)}">${esc(a.name)}</a>` : esc(a.name))).join(", ") : esc(artistName(t)));
const artistName = (i) => i.artists?.map((a) => a.name).join(", ") || i.subtitle?.split(" • ")[0] || "";
const img = (src, cls = "", alt = "") =>
  src ? `<img class="${cls}" src="${esc(src)}" alt="${esc(alt)}" loading="lazy" referrerpolicy="no-referrer">` : `<div class="${cls}"></div>`;
const browseHref = (ref) => "#/browse/" + encodeURIComponent(ref);

let toastTimer;
function toast(msg) {
  const t = $("toast");
  t.textContent = msg;
  t.classList.add("show");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => t.classList.remove("show"), 3000);
}

// Registry: every rendered item gets a number, clicks are dispatched centrally
let REG = [];
const reg = (item) => REG.push(item) - 1;
// Lists (for "play everything" starting at a song)
let LISTS = [];
const regList = (items) => LISTS.push(items) - 1;

// Short-lived page cache (back navigation without reloading)
const pageCache = new Map();
async function cachedPage(key, fn, ttl = 5 * 60_000) {
  const hit = pageCache.get(key);
  if (hit && hit.until > Date.now()) return hit.value;
  const value = await fn();
  pageCache.set(key, { value, until: Date.now() + ttl });
  return value;
}
S.onChange(() => pageCache.clear());

// ---------- Building blocks ----------
function sectionHead(title, link, strap) {
  const more = link ? `<a href="${esc(link.href)}">${esc(link.text || tr("show more"))}</a>` : "";
  return `<div class="sh"><h2>${strap ? `<span class="strap">${esc(strap)}</span>` : ""}${esc(title)}</h2>${more}</div>`;
}

// A song's source(s) as a small tag: short name of the preferred source, "+n" for more,
// all sources with their format in the tooltip
const fmtFormat = (f) => [f.codec, f.bitrate ? f.bitrate + " kbit/s" : ""].filter(Boolean).join(" ");
function srcTag(item) {
  const srcs = (item.alts || []).map((a) => S.byId(a.src)).filter((s) => s?.enabled);
  // Songs from the backend get their source only when they are played
  if (!srcs.length && S.availability(item) === null) return `<span class="tg" title="${tr("The source is chosen when the song is played")}">…</span>`;
  if (!srcs.length) return `<span class="tg na" title="${tr("Not available in any active source")}">–</span>`;
  const tip = [tr("Available in:"), ...srcs.map((s) => "• " + s.name + (s.formats?.[0] ? ` (${fmtFormat(s.formats[0])})` : ""))].join("\n");
  return `<span class="tg src" title="${esc(tip)}">${esc(S.shortName(srcs[0]))}${srcs.length > 1 ? `<i>+${srcs.length - 1}</i>` : ""}</span>`;
}

// Cover card. sm = cover row (--cover-w), otherwise "keep listening" size (--cont-w)
function card(item, sm = true) {
  const r = reg(item);
  const round = item.type === "artist";
  return `<div class="card ${sm ? "sm" : ""} ${round ? "round" : ""}" data-r="${r}" tabindex="0">
    <div class="cv">${img(item.thumb, "", item.title)}${item.type !== "artist" ? `<div class="pl"><i>${icon("play")}</i></div>` : ""}</div>
    <b class="ell">${item.explicit ? '<span class="ex">E</span>' : ""}${esc(item.title)}</b>
    <span class="ell">${esc([item.label && item.type !== "song" ? item.label : "", item.subtitle].filter(Boolean).join(" • "))}</span>
  </div>`;
}

function carousel(section, sm = true, link) {
  if (!section.items.length) return "";
  return `${sectionHead(section.title, link, section.strapline)}
  <div class="crow"><div class="scroller">${section.items.map((it) => card(it, sm)).join("")}</div>
  <div class="vbtns"><button data-scroll="1" title="${tr("Next")}">${icon("r")}</button><button data-scroll="-1" title="${tr("Back")}">${icon("l")}</button></div></div>`;
}

function ranked(section, n = 10) {
  const items = section.items.slice(0, n);
  return `${sectionHead(section.title)}
  <div class="crow"><div class="scroller ranked">${items
    .map((it, i) => {
      const r = reg(it);
      return `<div class="rcard ${it.type === "artist" ? "round" : ""}" data-r="${r}" tabindex="0"><div class="side"><span class="vt">${esc(it.title)}</span><span class="n">${pad2(i + 1)}</span></div><div class="cv">${img(it.thumb, "", it.title)}${it.type !== "artist" ? `<div class="pl"><i>${icon("play")}</i></div>` : ""}</div></div>`;
    })
    .join("")}</div>
  <div class="vbtns"><button data-scroll="1" title="${tr("Next")}">${icon("r")}</button><button data-scroll="-1" title="${tr("Back")}">${icon("l")}</button></div></div>`;
}

// A song row in list style
function row(item, { lead, list, pos, thumbs = false, tag = true, extra = false, queueIdx, plIdx } = {}) {
  const r = reg(item);
  const playing = item.type === "song" && same(current(), item);
  const fav = item.type === "song" ? `<button class="ic ${findFav(item) ? "on" : ""}" data-act="fav" title="${tr("Like")}">${icon(findFav(item) ? "heart" : "heart-o")}</button>` : "";
  const acts =
    queueIdx != null
      ? `<span class="acts"><button class="ic" data-act="qremove" data-q="${queueIdx}" title="${tr("Remove")}">${icon("x")}</button></span>`
      : `<span class="acts">${item.type === "song" ? `<button class="ic hide-m" data-act="queue" title="${tr("Add to queue")}">${icon("add")}</button><button class="ic" data-act="pladd" title="${tr("Add to playlist")}" aria-haspopup="menu">${icon("queue")}</button>` : ""}${fav}${plIdx != null ? `<button class="ic" data-act="plremove" data-i="${plIdx}" title="${tr("Remove from playlist")}">${icon("x")}</button>` : ""}</span>`;
  return `<div class="row ${playing ? "playing" : ""} ${extra ? "extra" : ""}" data-r="${r}" ${list != null ? `data-l="${list}" data-p="${pos}"` : ""} ${queueIdx != null ? `data-qi="${queueIdx}"` : ""} tabindex="0">
    ${lead != null ? `<span class="time">${esc(lead)}</span>` : ""}
    ${thumbs ? img(item.thumb, "mini", item.title) : ""}
    <span class="ttl"><b>${esc(item.title)}</b><small>${item.type === "song" ? artistLinks(item) : esc(artistName(item))}</small></span>
    ${acts}
    <span class="len">${esc(item.duration || "")}</span>
    ${tag ? (item.type === "song" ? srcTag(item) : `<span class="tg">${esc((item.label || item.type).toUpperCase())}</span>`) : ""}
  </div>`;
}

// Panel with a list (two columns, with "show more")
function listPanel(items, { cols = 2, limit = 12, leads, thumbs, tag = true, day, plIdx } = {}) {
  if (!items.length) return "";
  const songs = items.filter((i) => i.type === "song");
  const L = regList(songs);
  const collapsible = items.length > limit;
  const rows = items
    .map((it, i) => row(it, { lead: leads ? leads(it, i) : pad2(i + 1), list: it.type === "song" ? L : undefined, pos: songs.indexOf(it), thumbs, tag, extra: i >= limit, plIdx: plIdx?.(it, i) }))
    .join("");
  return `<section class="panel ${collapsible ? "collapsed" : "flat"}">
    ${day ? `<div class="daylabel">${esc(day)}</div>` : ""}
    <div class="${cols === 2 ? "grid2" : "grid1"}">${rows}</div>
    ${collapsible ? moreBar(items.length - limit) : ""}
  </section>`;
}

const moreBar = (n) =>
  `<div class="fade"></div><div class="morebar"><button data-act="expand">${tr("show more")} <span>+${n}</span>${icon("down")}</button></div>`;

// "Top list" with rank, cover and dividers
function topList(items, start = 1) {
  return `<div class="toplist">${items
    .map((it, i) => {
      const r = reg(it);
      return `<div class="titem ${it.type === "artist" ? "round" : ""}" data-r="${r}" tabindex="0"><span class="rk">${i + start}</span>${img(it.thumb, "", it.title)}<div class="tx"><b>${esc(it.title)}</b><small>${esc(it.type === "song" ? artistName(it) : it.subtitle || it.label || "")}</small></div></div>`;
    })
    .join("")}</div>`;
}

const skeleton = () =>
  `<div class="sk" style="height:var(--hero-h);margin-top:11px;border-radius:var(--r-xl)"></div>
   <div class="sk" style="height:22px;width:320px;max-width:80%;margin:34px 0 12px"></div>
   <div class="sk" style="height:220px"></div>`;

const errorBox = (e) =>
  `<div class="err"><b>${tr("That didn't work")}</b><span>${esc(e.message)}</span><br><button class="cta" data-act="retry">${tr("Try again")}</button></div>`;

// Notice when individual sources did not respond
function sourceErrors(errors) {
  if (!errors?.length) return;
  toast(errors.length === 1 ? errors[0].message : tr("{n} sources did not respond", { n: errors.length }));
}

// ---------- Availability (greyed-out songs) ----------
// Checks songs from library/history against the active sources and greys out unavailable ones.
async function markAvailability(root = view) {
  const els = [...root.querySelectorAll("[data-r]")].filter((el) => REG[+el.dataset.r]?.type === "song");
  const apply = () =>
    els.forEach((el) => {
      const v = S.availability(REG[+el.dataset.r]);
      el.classList.toggle("na", v === false);
      if (v === false) el.title = tr("Not available in any active source");
    });
  apply();
  const items = [...new Set(els.map((el) => REG[+el.dataset.r]))].filter((t) => S.availability(t) === null);
  if (!items.length) return;
  await S.resolveAlts(items, { timeout: 15000 });
  apply();
  // Also persist newly found matches
  for (const t of items) {
    const fav = findFav(t);
    if (fav && t.alts.length > fav.alts.length) fav.alts = t.alts.slice(0, 8);
    if (fav && t.ytId) fav.ytId ||= t.ytId;
  }
  saveLib();
}

// ---------- Pages ----------
let heroItems = [];
let heroIdx = 0;
let heroTimer;
const HERO_MS = 9000;

function setHero(i) {
  if (!heroItems.length) return;
  heroIdx = (i + heroItems.length) % heroItems.length;
  const h = heroItems[heroIdx];
  const bg = document.querySelector(".hero-bg img");
  if (!bg) return;
  bg.src = h.thumb || "";
  document.querySelector(".hero h1").textContent = h.title;
  document.querySelector(".hero .sub").textContent = [h.label, h.subtitle].filter(Boolean).join(" • ");
  document.querySelector(".hero .cta").dataset.r = reg(h);
  document.querySelectorAll(".thumb").forEach((t, j) => t.classList.toggle("on", j === heroIdx));
  const strip = document.querySelector(".thumbs");
  const on = document.querySelector(".thumb.on")?.parentElement;
  if (strip && on) strip.scrollTo({ left: on.offsetLeft - strip.firstElementChild.offsetLeft, behavior: "smooth" });
  const bar = document.querySelector(".hero-timer i");
  if (bar) {
    bar.classList.remove("run");
    void bar.offsetWidth;
    bar.classList.add("run");
  }
}

function startHeroTimer() {
  clearInterval(heroTimer);
  heroTimer = setInterval(() => document.querySelector(".hero") && !document.hidden && setHero(heroIdx + 1), HERO_MS);
}

function historyGroups(limit = 60) {
  const fmtDay = (d) => {
    const today = new Date();
    const y = new Date(today);
    y.setDate(today.getDate() - 1);
    if (d.toDateString() === today.toDateString()) return tr("Today");
    if (d.toDateString() === y.toDateString()) return tr("Yesterday");
    return d.toLocaleDateString(lang === "de" ? "de-DE" : "en-US", { weekday: "short", day: "numeric", month: "long" });
  };
  const groups = [];
  for (const h of lib.history.slice(0, limit)) {
    const d = new Date(h.at);
    const label = fmtDay(d);
    let g = groups[groups.length - 1];
    if (!g || g.label !== label) groups.push((g = { label, items: [] }));
    g.items.push(h);
  }
  return groups;
}

function historyPanel(limit = 12) {
  if (!lib.history.length) return `<section class="panel flat"><div class="empty"><b>${tr("Nothing played yet")}</b>${tr("Search for a song above or start a playlist.")}</div></section>`;
  const groups = historyGroups(limit > 100 ? 500 : 60);
  const all = groups.flatMap((g) => g.items.map((h) => h.item));
  const L = regList(all);
  let n = 0;
  const html = groups
    .map(
      (g) =>
        `<div class="daylabel">${esc(g.label)}</div>` +
        g.items
          .map((h) => {
            const d = new Date(h.at);
            const p = n++;
            return row(h.item, { lead: `${pad2(d.getHours())}:${pad2(d.getMinutes())}`, list: L, pos: p, extra: p >= limit });
          })
          .join("")
    )
    .join("");
  return `<section class="panel ${all.length > limit ? "collapsed" : "flat"}"><div class="grid2">${html}</div>${all.length > limit ? moreBar(all.length - limit) : ""}</section>`;
}

// Suggested sources with one-click add. Never automatic: only the click adds them.
async function showSuggestions(el, onAdded) {
  const list = await S.suggestions();
  if (!el?.isConnected) return;
  el.innerHTML = list.length
    ? `<h4 class="colhead">${tr("Suggested sources")}</h4>
    <p class="lead small">${tr("MuzicStream runs these sources itself. Like any other source, you can remove them at any time.")}</p>
    <div class="srclist">${list
      .map(
        (x) => `<div class="sugcard">
      <div class="sinfo"><b>${esc(x.name)}</b><small class="ell">${esc(x.url)}</small><small class="desc">${esc(tr(x.what))}</small>
        <div class="feats"><span>${esc(tr(x.license))}</span><span>${esc(x.formats)}</span></div></div>
      <button class="cta" data-sugg="${esc(x.url)}">${icon("add")}${tr("Add")}</button>
    </div>`
      )
      .join("")}</div>`
    : "";
  el.onclick = async (e) => {
    const b = e.target.closest("[data-sugg]");
    if (!b) return;
    b.disabled = true;
    try {
      const src = await S.add(b.dataset.sugg);
      toast(tr("“{name}” added", { name: src.name }));
      onAdded(src);
    } catch (err) {
      toast(err.message);
      b.disabled = false;
    }
  };
}

function welcome() {
  queueMicrotask(() => showSuggestions($("welcomeSugg"), route));
  return `<section class="welcome">
    <h1>${tr("Welcome to MuzicStream")}</h1>
    <p>${tr("Songs come from <b>sources</b>. To get started, you can add one of the suggested sources with one click. Or you add your own sources or sources from other people; those are run by someone else, who is responsible for their content.")}</p>
    <div class="btnrow"><a class="cta ghost" href="#/sources">${icon("add")}${tr("Add another source")}</a><a class="cta ghost" href="${DOCS_URL}" target="_blank" rel="noopener">${icon("ext")}${tr("Create your own source")}</a></div>
    <div id="welcomeSugg"></div>
  </section>
  ${lib.history.length ? `<div class="sh"><h2>${tr("Recently played")}</h2></div>${historyPanel()}` : ""}`;
}

async function pageHome() {
  if (!S.active().length) {
    view.innerHTML = welcome();
    markAvailability();
    return;
  }
  const data = await cachedPage("home", () => S.home());
  sourceErrors(data.errors);
  const secs = data.sections;
  const songSecs = secs.filter((s) => s.items.filter((i) => i.type === "song").length >= 4);
  const heroSec = secs.find((s) => s.items.filter((i) => i.type !== "song" && i.type !== "artist" && i.thumb).length >= 3);
  heroItems = (heroSec?.items || []).filter((i) => i.thumb && i.type !== "artist" && i.type !== "song").slice(0, 8);
  const artistSec = secs.filter((s) => s.items.filter((i) => i.type === "artist").length >= 10).sort((a, b) => b.items.length - a.items.length)[0];
  const playlistSec = secs.find((s) => s !== heroSec && s.items.filter((i) => i.type === "playlist").length >= 3);
  const used = new Set([heroSec, artistSec, playlistSec, ...songSecs]);
  const rest = secs.filter((s) => !used.has(s));

  // "Trending": songs if a source provides some, otherwise artists
  const trendFromSongs = !!songSecs.length;
  const trend = trendFromSongs ? songSecs[0].items.filter((i) => i.type === "song").slice(0, 10) : artistSec?.items.slice(0, 10) || [];
  const topItems = artistSec ? (trendFromSongs ? artistSec.items.slice(0, 20) : artistSec.items.slice(10, 30)) : [];

  const tabs = [...songSecs.map((s) => ({ title: s.title || "Songs", html: () => listPanel(s.items.filter((i) => i.type === "song")) })), { title: tr("Recently played"), html: () => historyPanel() }];
  const seen = new Set();
  const recent = lib.history.map((h) => h.item).filter((t) => t.key && !seen.has(t.key) && seen.add(t.key)).slice(0, 20);
  const nothing = !secs.length;

  // Order: hero, carousels, top artists, then the song lists
  view.innerHTML = `
    ${
      heroItems.length
        ? `<section class="hero" style="--hero-ms:${HERO_MS}ms">
      <div class="hero-bg"><img alt="" referrerpolicy="no-referrer"></div>
      <div class="hero-info">
        <div class="hero-meta"><span class="hb">${tr("Featured")}</span><span class="rating"><b>★</b>${esc(heroSec.title)}</span></div>
        <h1></h1><div class="sub"></div>
        <button class="cta" data-act="open">${icon("ext")}${tr("Listen now")}</button>
      </div>
      <div class="hero-timer"><i></i></div>
      <div class="hero-rail">
        <div class="hero-arrows"><button class="sq" data-act="hero" data-d="-1" title="${tr("Back")}">${icon("l")}</button><button class="sq" data-act="hero" data-d="1" title="${tr("Next")}">${icon("r")}</button></div>
        <div class="thumbs">${heroItems.map((h, i) => `<div class="thumb-slide"><div class="thumb" data-act="hero-go" data-i="${i}">${img(h.thumb, "", h.title)}<span>${esc(h.title)}</span></div></div>`).join("")}</div>
      </div>
    </section>`
        : ""
    }
    ${nothing ? `<section class="welcome"><h1>${tr("Your sources have no home page")}</h1><p>${tr("Use the search above to find songs.")}</p></section>` : ""}
    ${recent.length ? carousel({ title: tr("Keep listening"), items: recent }, false, { href: "#/library/history", text: tr("History") }) : ""}
    ${rest.map((s) => carousel(s)).join("")}
    ${topItems.length ? `${sectionHead(artistSec.title)}${topList(topItems, trendFromSongs ? 1 : 11)}` : ""}
    ${trend.length ? ranked({ title: tr("Trending"), items: trend }) : ""}
    <section class="block">
      <div class="tabs" id="homeTabs">${tabs.map((t, i) => `<button class="${i === 0 ? "on" : ""}" data-tab="${i}">${esc(t.title)}</button>`).join("")}</div>
      <div id="tabBody">${tabs[0].html()}</div>
    </section>
    ${
      playlistSec || lib.songs.length
        ? `<div class="cols${playlistSec ? "" : " one"}">${
        playlistSec
          ? `<div><h4 class="colhead">${esc(playlistSec.title)}</h4>${playlistSec.items
              .filter((i) => i.type === "playlist")
              .slice(0, 4)
              .map((p) => `<div class="coll" data-r="${reg(p)}">${img(p.thumb)}<b>${esc(p.title)}</b><span class="ell">${esc(p.subtitle)}</span></div>`)
              .join("")}</div>`
          : ""
      }
      <div>
        <h4 class="colhead">${tr("Your favorite songs")}</h4>
        <div class="widget">${
          lib.songs.length
            ? (() => {
                const L = regList(lib.songs.slice(0, 8));
                return lib.songs.slice(0, 8).map((s, i) => row(s, { lead: pad2(i + 1), list: L, pos: i, tag: false })).join("");
              })()
            : `<div class="empty"><b>${tr("No favorites yet")}</b>${tr("Click the heart on a song.")}</div>`
        }<div class="foot"><a href="#/saved">${tr("View all saved songs")}</a></div></div>
      </div>
    </div>`
        : ""
    }`;

  $("homeTabs").onclick = (e) => {
    const b = e.target.closest("[data-tab]");
    if (!b) return;
    $("homeTabs").querySelectorAll("button").forEach((x) => x.classList.toggle("on", x === b));
    $("tabBody").innerHTML = tabs[+b.dataset.tab].html();
    markAvailability($("tabBody"));
  };
  setHero(0);
  startHeroTimer();
  markAvailability();
}

async function pageSearch(q) {
  if (!S.active().length) {
    view.innerHTML = welcome();
    return;
  }
  const data = await cachedPage("search:" + q.toLowerCase(), () => S.search(q));
  sourceErrors(data.errors);
  let html = `<div class="sh"><h2>${tr("Search: {q}", { q: esc(q) })}</h2></div>`;
  if (!data.sections.length) {
    view.innerHTML = html + `<section class="panel flat"><div class="empty"><b>${tr("No results")}</b>${tr("Your active sources have nothing for this.")}</div></section>`;
    return;
  }
  for (const s of data.sections) {
    if (s.layout === "list") html += (s === data.sections[0] ? "" : sectionHead(s.title)) + listPanel(s.items, { thumbs: true, limit: 10 });
    else html += carousel(s);
  }
  view.innerHTML = html;
}

async function pageBrowse(ref) {
  const data = await cachedPage("browse:" + ref, () => S.browse(ref));
  const h = data.header || {};
  const tracks = data.sections.flatMap((s) => s.items).filter((i) => i.type === "song");
  const isArtist = data.kind === "artist";
  const isAlbum = data.kind === "album";
  const subj = { type: data.kind, ref, title: h.title, subtitle: h.artists?.map((a) => a.name).join(", ") || h.subtitle, thumb: h.thumb, label: isArtist ? tr("Artist") : isAlbum ? "Album" : "Playlist" };
  const L = regList(tracks);
  let html = `<section class="detail ${isArtist ? "artist" : ""}">
      ${h.thumb ? `<img class="bgimg" src="${esc(h.thumb)}" alt="" referrerpolicy="no-referrer">` : ""}
      ${img(h.thumb, "big", h.title)}
      <div class="info">
        <span class="hb">${esc(subj.label)}</span>
        <h1>${esc(h.title || "")}</h1>
        ${h.artists?.length ? `<div class="by">${h.artists.map((a) => (a.ref ? `<a href="${browseHref(a.ref)}">${esc(a.name)}</a>` : esc(a.name))).join(", ")}</div>` : ""}
        ${h.subtitle ? `<div class="meta">${esc(h.subtitle)} · ${tr("Source: {name}", { name: esc(data.src.name) })}</div>` : `<div class="meta">${tr("Source: {name}", { name: esc(data.src.name) })}</div>`}
        <div class="btns">
          ${tracks.length ? `<button class="cta" data-act="playall" data-l="${L}">${icon("play")}${isArtist ? tr("Play top songs") : tr("Play")}</button><button class="cta ghost" data-act="shuffleall" data-l="${L}">${icon("shuffle")}${tr("Shuffle")}</button><button class="cta ghost" data-act="pladd" data-l="${L}" aria-haspopup="menu">${icon("queue")}${tr("Add to playlist")}</button>` : ""}
          ${h.title ? `<button class="cta ghost ${isSaved(ref) ? "on" : ""}" data-act="save" data-r="${reg(subj)}">${icon(isSaved(ref) ? "heart" : "heart-o")}${isSaved(ref) ? tr("Saved") : tr("Save")}</button>` : ""}
        </div>
      </div>
    </section>`;
  for (const s of data.sections) {
    if (s.layout === "list") {
      html += (s.title ? sectionHead(s.title) : `<div style="height:22px"></div>`) + listPanel(s.items, { cols: isAlbum || s.items.length <= 6 ? 1 : 2, thumbs: !isAlbum, leads: isAlbum ? (it, i) => it.index || pad2(i + 1) : undefined, limit: isAlbum ? 200 : 20 });
    } else html += carousel(s);
  }
  view.innerHTML = html;
}

const tabBar = (base, tab, tabs) => `<div class="tabs">${tabs.map(([k, t]) => `<button class="${k === tab ? "on" : ""}" data-go="#/${base}/${k}">${esc(t)}</button>`).join("")}</div>`;
const savedOf = (type) => lib.saved.filter((s) => s.type === type);

// "Saved" (#74): favorite songs, saved albums and saved artists, as in the desktop app
function pageSaved(tab = "songs") {
  const tabs = [
    ["songs", `Songs (${lib.songs.length})`],
    ["albums", tr("Albums ({n})", { n: savedOf("album").length })],
    ["artists", tr("Artists ({n})", { n: savedOf("artist").length })],
  ];
  let body;
  if (tab === "albums" || tab === "artists") {
    const items = savedOf(tab === "albums" ? "album" : "artist");
    body = items.length
      ? `<div class="libgrid">${items.map((it) => card(it)).join("")}</div>`
      : `<section class="panel flat"><div class="empty"><b>${tab === "albums" ? tr("No saved albums yet") : tr("No saved artists yet")}</b>${tab === "albums" ? tr("Album pages have a “Save” button.") : tr("Artist pages have a “Save” button.")}</div></section>`;
  } else
    body = lib.songs.length
      ? `<div class="btnrow"><button class="cta" data-act="playall" data-l="${regList(lib.songs)}">${icon("play")}${tr("Play all")}</button><button class="cta ghost" data-act="shuffleall" data-l="${regList(lib.songs)}">${icon("shuffle")}${tr("Shuffle")}</button></div>` +
        listPanel(lib.songs, { cols: 1, thumbs: true, limit: 500 })
      : `<section class="panel flat"><div class="empty"><b>${tr("No favorite songs yet")}</b>${tr("Click the heart on a song and it lands here. It is only saved in this browser.")}</div></section>`;
  view.innerHTML = `<section class="block">${tabBar("saved", tab, tabs)}${body}</section>`;
  markAvailability();
}

// "Library": own and saved playlists, history
function pageLibrary(tab = "playlists") {
  const tabs = [
    ["playlists", `Playlists (${lib.playlists.length + savedOf("playlist").length})`],
    ["history", tr("History")],
  ];
  let body = "";
  if (tab === "playlists")
    body =
      `<div class="btnrow"><button class="cta plplus" data-act="plplus" aria-haspopup="menu" title="${tr("New playlist or import")}" aria-label="${tr("New playlist or import")}">${icon("add")}</button></div>` +
      (lib.playlists.length || savedOf("playlist").length
        ? `<div class="libgrid">${lib.playlists
            .map(
              (p) => `<div class="card sm" data-go="#/playlist/${esc(p.uid)}" tabindex="0">
          <div class="cv">${plCover(p)}</div>
          <b class="ell">${esc(p.name)}</b><span class="ell">${tr("{n} songs", { n: p.songs.length })}</span></div>`,
            )
            .join("")}${savedOf("playlist").map((it) => card(it)).join("")}</div>`
        : `<section class="panel flat"><div class="empty"><b>${tr("No playlists yet")}</b>${tr("Create one, or add songs with the list button next to a song.")}</div></section>`);
  else body = historyPanel(500) + (lib.history.length ? `<div style="text-align:center;margin-top:14px"><button class="cta ghost" data-act="clearhistory">${tr("Clear history")}</button></div>` : "");
  const file = `<div class="libfile"><span>${tr("Favorites, playlists, saved pages and history as a file, e.g. for another browser or the desktop app.")}</span><button class="cta ghost" data-act="libexport">${icon("dl")}${tr("Export")}</button><button class="cta ghost" data-act="libimport">${icon("up")}${tr("Import")}</button></div>`;
  view.innerHTML = `<section class="block">${tabBar("library", tab, tabs)}${body}${file}</section>`;
  markAvailability();
}

function pagePlaylist(uid) {
  const p = findPl(uid);
  if (!p) {
    view.innerHTML = `<section class="panel flat"><div class="empty"><b>${tr("Playlist not found")}</b><a href="#/library/playlists">${tr("To your playlists")}</a></div></section>`;
    return;
  }
  document.title = `${p.name} – MuzicStream`;
  const sort = plSort[uid] || "custom";
  const by = { title: (t) => t.title, artist: (t) => artistName(t), dur: (t) => t.dur || 0 }[sort];
  const order = p.songs.map((t, i) => [t, i]);
  if (by) order.sort(([a], [b]) => { const x = by(a), y = by(b); return typeof x === "number" ? x - y : String(x).localeCompare(String(y)); });
  const songs = order.map(([t]) => t);
  const L = regList(songs);
  const total = p.songs.reduce((s, t) => s + (t.dur || 0), 0);
  const thumb = plThumb(p);
  const sorts = { custom: tr("Own order"), title: tr("Title"), artist: tr("Artist"), dur: tr("Length") };
  view.innerHTML = `<section class="detail">
      ${thumb ? `<img class="bgimg" src="${esc(thumb)}" alt="" referrerpolicy="no-referrer">` : ""}
      ${plCover(p, "big")}
      <div class="info">
        <span class="hb">Playlist</span>
        <h1>${esc(p.name)}</h1>
        <div class="meta">${tr("{n} songs", { n: p.songs.length })}${total ? " · " + fmt(total) : ""}${p.origin ? ` · <a href="${esc(p.origin)}" target="_blank" rel="noopener">${tr("Original")}</a>` : ""}</div>
        <div class="btns">
          ${songs.length ? `<button class="cta" data-act="playall" data-l="${L}">${icon("play")}${tr("Play")}</button><button class="cta ghost" data-act="shuffleall" data-l="${L}">${icon("shuffle")}${tr("Shuffle")}</button>` : ""}
          <button class="cta ghost" data-act="plrename" data-u="${esc(uid)}">${tr("Rename")}</button>
          <button class="cta ghost" data-act="pldelete" data-u="${esc(uid)}">${icon("x")}${tr("Delete")}</button>
        </div>
      </div>
    </section>
    ${
      p.songs.length
        ? `<div class="pltools"><input id="plFilter" type="search" placeholder="${tr("Search in playlist")}" aria-label="${tr("Search in playlist")}" autocomplete="off">
          <select id="plSortSel" data-u="${esc(uid)}" aria-label="${tr("Sort")}">${Object.entries(sorts).map(([k, v]) => `<option value="${k}" ${k === sort ? "selected" : ""}>${esc(v)}</option>`).join("")}</select></div>` +
          listPanel(songs, { cols: 1, thumbs: true, limit: 1000, plIdx: (_, i) => order[i][1] })
        : `<section class="panel flat"><div class="empty"><b>${tr("This playlist is empty")}</b>${tr("Add songs with the list button next to a song.")}</div></section>`
    }`;
  markAvailability();
  if (sort === "custom") dragSongs(p);
}

/** Own order: drag songs of a playlist to move them (rows carry their index in the remove button). */
function dragSongs(p) {
  const panel = view.querySelector(".panel");
  if (!panel) return;
  const rows = () => [...panel.querySelectorAll(".row")].filter((r) => r.querySelector("[data-act=plremove]"));
  rows().forEach((r) => (r.draggable = true));
  let dragEl = null;
  panel.addEventListener("dragstart", (e) => {
    dragEl = e.target.closest?.(".row");
    if (!dragEl) return;
    dragEl.classList.add("dragging");
    e.dataTransfer.effectAllowed = "move";
    e.dataTransfer.setData("text/plain", "");
  });
  panel.addEventListener("dragover", (e) => {
    if (!dragEl) return;
    e.preventDefault();
    const over = e.target.closest(".row");
    if (!over || over === dragEl || over.parentNode !== dragEl.parentNode) return;
    const r = over.getBoundingClientRect();
    over.parentNode.insertBefore(dragEl, e.clientY < r.top + r.height / 2 ? over : over.nextSibling);
  });
  panel.addEventListener("dragend", () => {
    if (!dragEl) return;
    dragEl = null;
    const idx = rows().map((r) => +r.querySelector("[data-act=plremove]").dataset.i);
    if (idx.length === p.songs.length && idx.some((v, i) => v !== i)) {
      p.songs = idx.map((i) => p.songs[i]);
      saveLib();
    }
    route();
  });
}
// Sort order per playlist, for this visit
const plSort = {};

/** Saves imported songs as a playlist and opens it. */
function finishImport(name, songs, missing, opts = {}, note = "") {
  const p = newPlaylist(name, songs, opts);
  toast(tr("Imported “{name}” with {n} songs", { name: p.name, n: p.songs.length }) + (missing ? ". " + tr("{n} songs couldn't be read.", { n: missing }) : "") + note);
  location.hash = "#/playlist/" + p.uid;
}

/** Imported items → Spotify songs via the backend's `/v1/match`; { songs, missing }. */
async function matchAll(items) {
  if (!items.length) throw new Error(tr("No songs found in it"));
  const found = await B.matchItems(items);
  return { songs: found.filter(Boolean), missing: found.filter((s) => !s).length };
}

/** Link of Spotify or another service, or copied Spotify songs → new playlist (needs the backend, #13). */
async function importText(text, name) {
  if (!B.url()) return toast(tr("Importing needs a backend (Settings)"));
  const list = B.listLink(text);
  const ids = list ? [] : B.trackIds(text);
  const other = !list && !ids.length && text.match(/https?:\/\/\S+/)?.[0];
  if (!list && !ids.length && !other) return toast(tr("No link found"));
  toast(tr("Importing …"));
  try {
    if (list) {
      const m = await B.page(list[0], list[1]);
      if (!m?.songs?.length) return toast(tr("Spotify knows no songs for this link"));
      const note = m.truncated ? ". " + tr("Spotify only shows the first songs of a playlist. For all songs: in the Spotify app select all songs (Ctrl+A), copy them (Ctrl+C) and paste them here.") : "";
      finishImport(name || m.title || m.name || "Spotify", m.songs, 0, { origin: m.link, thumb: m.thumb }, note);
    } else if (ids.length) {
      const r = await B.tracks(ids);
      if (!r.songs.length) return toast(tr("Spotify knows none of these songs"));
      finishImport(name || tr("Spotify import"), r.songs, r.missing);
    } else {
      const l = await B.importList(other);
      if (!l?.items?.length) return toast(tr("Nothing found behind this link"));
      const r = await matchAll(l.items);
      if (!r.songs.length) return toast(tr("None of the songs were found on Spotify"));
      finishImport(name || l.title || tr("Import"), r.songs, r.missing, { origin: other, thumb: l.thumb });
    }
  } catch (e) {
    toast(tr("Import failed: {e}", { e: e.message }));
  }
}

/** M3U or CSV file → new playlist. */
async function importFile(file, name) {
  if (!B.url()) return toast(tr("Importing needs a backend (Settings)"));
  toast(tr("Importing …"));
  try {
    const r = await matchAll(parseList(await file.text()));
    if (!r.songs.length) return toast(tr("None of the songs were found on Spotify"));
    finishImport(name || file.name.replace(/\.[^.]*$/, ""), r.songs, r.missing);
  } catch (e) {
    toast(tr("Import failed: {e}", { e: e.message }));
  }
}

/** Modal dialog with the given inner HTML; closes on Escape, backdrop click or [data-close]. */
function openModal(html) {
  const d = document.createElement("dialog");
  d.className = "modal";
  d.innerHTML = `<button class="ic mclose" data-close aria-label="${tr("Close")}">${icon("x")}</button>${html}`;
  d.addEventListener("click", (e) => (e.target === d || e.target.closest("[data-close]")) && d.close());
  d.addEventListener("close", () => d.remove());
  document.body.append(d);
  d.showModal();
  return d;
}

// ---------- Download ----------
let dlFx = false;
function openDownload(t) {
  const d = openModal(`<h2>${tr("Download")}</h2><p class="lead small">${tr("Saved as the source delivers it, without re-encoding.")}</p>
    <div class="fxsw"><label><input type="checkbox" id="dlFx" ${dlFx ? "checked" : ""}> ${tr("Apply current equalizer and effects (WAV)")}</label></div>
    <div class="mbtns"><button class="cta" id="dlGo">${icon("dl")}${tr("Download")}</button></div>`);
  d.querySelector("#dlGo").onclick = () => {
    dlFx = d.querySelector("#dlFx").checked;
    d.close();
    downloadSong(t, dlFx);
  };
}
const AUDIO_EXT = { "audio/mp4": "m4a", "audio/x-m4a": "m4a", "audio/aac": "m4a", "audio/mpeg": "mp3", "audio/webm": "webm", "audio/ogg": "ogg", "audio/flac": "flac", "audio/x-flac": "flac", "audio/wav": "wav", "audio/x-wav": "wav" };
/** Saves a song: the file as the source delivers it, or rendered with the current effects as WAV. */
async function downloadSong(t, withFx) {
  toast(tr("Preparing download …"));
  let s;
  try {
    s = await S.resolve(t);
    if (s.exclusive) toast(tr("Recorded in real time: this can take as long as the song"));
    const r = await fetch(s.url);
    if (!r.ok) throw new Error((await r.json().catch(() => ({}))).error || `HTTP ${r.status}`);
    let blob = await r.blob();
    let ext = AUDIO_EXT[(blob.type || s.mime || "").split(";")[0].trim()] || "audio";
    if (withFx) {
      blob = await Fx.renderWav(await blob.arrayBuffer());
      ext = "wav";
    }
    const a = Object.assign(document.createElement("a"), { href: URL.createObjectURL(blob), download: `${artistName(t)} - ${t.title}.${ext}`.replace(/[<>:"/\\|?*\u0000-\u001f]/g, "_") });
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 60_000);
  } catch (e) {
    // Without CORS the browser cannot read the file; the plain file can still open in a new tab
    if (s?.url && !withFx && e instanceof TypeError) return window.open(s.url, "_blank", "noopener");
    toast(tr("Download failed: {why}", { why: e.message }));
  }
}

function openImport() {
  const d = openModal(`<h2>${tr("Import playlist")}</h2>
    <p>${tr("Link to a playlist, album or song from Spotify, YouTube Music, Apple Music, Deezer or SoundCloud, or songs copied in the Spotify app (Ctrl+A, Ctrl+C). MuzicStream only takes title, artist and length and finds the songs in your sources.")}</p>
    <form method="dialog" class="mform">
      <textarea id="impText" rows="3" placeholder="https://…" aria-label="${tr("Link or copied songs")}"></textarea>
      <input id="impName" placeholder="${tr("Name (optional)")}" aria-label="${tr("Name (optional)")}" autocomplete="off">
      <div class="mbtns">
        <label class="cta ghost">${icon("up")}${tr("From file (M3U, CSV)")}<input type="file" id="impFile" accept=".m3u,.m3u8,.csv,.txt" hidden></label>
        <span style="flex:1"></span>
        <button class="cta" value="ok">${icon("dl")}${tr("Import")}</button>
      </div>
    </form>`);
  const name = () => d.querySelector("#impName").value.trim();
  d.querySelector("#impText").focus();
  d.querySelector("#impFile").addEventListener("change", (e) => {
    const f = e.target.files[0];
    if (!f) return;
    const n = name();
    d.close();
    importFile(f, n);
  });
  d.querySelector("form").addEventListener("submit", () => {
    const v = d.querySelector("#impText").value.trim();
    if (v) importText(v, name());
  });
}

function openNewPlaylist() {
  const d = openModal(`<h2>${tr("New playlist")}</h2>
    <form method="dialog" class="mform"><input id="newPlName" placeholder="${tr("Name of the new playlist")}" aria-label="${tr("Name of the new playlist")}" autocomplete="off" required>
    <div class="mbtns"><span style="flex:1"></span><button class="cta" value="ok">${icon("add")}${tr("Create")}</button></div></form>`);
  const inp = d.querySelector("#newPlName");
  inp.focus();
  d.querySelector("form").addEventListener("submit", () => {
    const n = inp.value.trim();
    if (n) location.hash = "#/playlist/" + newPlaylist(n).uid;
  });
}

/** Menu of the "+" button: new playlist or import. */
function openPlPlus(anchor) {
  let m = $("plplusmenu");
  if (!m) {
    m = document.createElement("div");
    m.id = "plplusmenu";
    m.className = "plmenu";
    m.setAttribute("role", "menu");
    document.body.append(m);
    m.addEventListener("click", (e) => {
      const b = e.target.closest("button");
      if (!b) return;
      m.hidden = true;
      b.dataset.k === "new" ? openNewPlaylist() : openImport();
    });
    document.addEventListener("click", (e) => !e.target.closest("#plplusmenu,[data-act=plplus]") && (m.hidden = true));
  }
  m.innerHTML = `<button role="menuitem" data-k="new">${icon("add")}${tr("New playlist")}</button><button role="menuitem" data-k="import">${icon("dl")}${tr("Import playlist …")}</button>`;
  m.hidden = false;
  const r = anchor.getBoundingClientRect();
  m.style.left = Math.max(8, Math.min(r.left, innerWidth - m.offsetWidth - 8)) + "px";
  m.style.top = r.bottom + 6 + "px";
  m.querySelector("button").focus();
}

document.addEventListener("input", (e) => {
  if (e.target.id !== "plFilter") return;
  const q = e.target.value.trim().toLowerCase();
  const panel = view.querySelector(".panel");
  panel?.classList.toggle("collapsed", false);
  view.querySelectorAll(".panel .row").forEach((r) => (r.hidden = !!q && !r.textContent.toLowerCase().includes(q)));
});
document.addEventListener("change", (e) => {
  if (e.target.id !== "plSortSel") return;
  plSort[e.target.dataset.u] = e.target.value;
  route();
});

// ---------- "Sources" page ----------
function srcCard(s, i) {
  const st = s.status;
  const state = !s.enabled ? "off" : !st ? "wait" : st.ok ? "ok" : "bad";
  const stTxt = !s.enabled ? tr("disabled") : !st ? tr("checking …") : st.ok ? `online · ${st.ms} ms` : st.error;
  const feats = { home: tr("Home page"), album: tr("Albums"), artist: tr("Artists"), playlist: "Playlists", radio: "Radio", lookup: tr("Matching") };
  return `<div class="srccard ${s.enabled ? "" : "disabled"}" draggable="true" data-sid="${esc(s.id)}">
    <span class="grip" title="${tr("Drag to reorder")}">${icon("grip")}</span>
    <span class="srk">${i + 1}</span>
    <div class="sinfo">
      <b>${esc(s.name)}${s.auth === "password" ? ` <span class="lock" title="${tr("Password protected")}">${icon("lock")}</span>` : ""}</b>
      <small class="ell">${esc(s.url)}</small>
      ${s.description ? `<small class="desc">${esc(s.description)}</small>` : ""}
      <div class="feats">${s.features.filter((f) => feats[f]).map((f) => `<span>${feats[f]}</span>`).join("")}${(s.formats || []).map((f) => `<span>${esc(f.codec)} ${f.bitrate ? esc(f.bitrate) + "k" : ""}</span>`).join("")}${s.contact ? `<a href="${esc(s.contact)}" target="_blank" rel="noopener">${tr("Contact")}</a>` : ""}</div>
    </div>
    <span class="sst ${state}"><i></i>${esc(stTxt)}</span>
    <div class="sacts">
      <button class="ic" data-sact="up" title="${tr("Move up")}" ${i === 0 ? "disabled" : ""}>${icon("up")}</button>
      <button class="ic" data-sact="down" title="${tr("Move down")}" ${i === S.all().length - 1 ? "disabled" : ""}>${icon("down2")}</button>
      ${s.auth === "password" ? `<button class="ic" data-sact="pw" title="${tr("Change password")}">${icon("lock")}</button>` : ""}
      <label class="switch" title="${s.enabled ? tr("Disable") : tr("Enable")}"><input type="checkbox" data-sact="toggle" ${s.enabled ? "checked" : ""}><span></span></label>
      <button class="ic" data-sact="remove" title="${tr("Remove")}">${icon("x")}</button>
    </div>
  </div>`;
}

// ---------- Account (Sources page) ----------
let acctEmail = ""; // address a code was sent to
function syncLine() {
  const s = Sync.syncStatus();
  if (s.state === "syncing") return tr("Syncing …");
  if (s.state === "error") return tr("Sync failed: {e}", { e: s.error });
  if (s.state === "ok") return tr("Synced at {t}", { t: new Date(s.at).toLocaleTimeString(lang, { hour: "2-digit", minute: "2-digit" }) });
  return "";
}
async function renderAccount() {
  const el = $("acct");
  if (!el) return;
  const a = Sync.account();
  if (a) {
    el.innerHTML = `<p class="lead small">${tr("Signed in as <b>{email}</b>. Your library is synced with this backend.", { email: esc(a.email) })}</p>
      <div class="srcmsg ok" id="syncMsg">${esc(syncLine())}</div>
      <div class="btnrow"><button class="cta ghost" data-acct="sync">${tr("Sync now")}</button><button class="cta ghost" data-acct="logout">${tr("Log out")}</button><button class="cta ghost" data-acct="delete">${tr("Delete account")}</button></div>`;
    return;
  }
  if (!B.url()) {
    el.innerHTML = `<p class="lead small">${tr("Accounts need a backend (below).")}</p>`;
    return;
  }
  el.innerHTML = `<p class="lead small">${tr("Checking …")}</p>`;
  const ok = await Sync.available().catch(() => null);
  if ($("acct") !== el) return;
  if (ok === null) {
    el.innerHTML = `<p class="lead small">${tr("Log in once the backend is reachable.")}</p>`;
    return;
  }
  if (!ok) {
    el.innerHTML = `<p class="lead small">${tr("This backend has no accounts.")}</p>`;
    return;
  }
  el.innerHTML = acctEmail
    ? `<form class="addsrc" id="acctForm" data-step="code" autocomplete="off">
        <input id="acctCode" inputmode="numeric" autocomplete="one-time-code" maxlength="6" placeholder="${tr("Code from the mail")}" aria-label="${tr("Code from the mail")}" required>
        <button class="cta" type="submit">${tr("Log in")}</button><button class="cta ghost" type="button" data-acct="back">${tr("Other address")}</button>
      </form>
      <div class="srcmsg ok" id="acctMsg">${tr("We sent a code to {email}.", { email: esc(acctEmail) })}</div>`
    : `<form class="addsrc" id="acctForm" data-step="email">
        <input id="acctEmail" type="email" autocomplete="email" placeholder="${tr("Email address")}" aria-label="${tr("Email address")}" required>
        <button class="cta" type="submit">${tr("Send code")}</button>
      </form>
      <div class="srcmsg" id="acctMsg"></div>
      <p class="lead small">${tr("No password: you get a code by mail. Without an account, everything stays in this browser only.")}</p>`;
}
const acctMsg = (t, bad = false) => {
  const m = $("acctMsg") || $("syncMsg");
  if (m) {
    m.textContent = t;
    m.className = "srcmsg" + (bad ? " bad" : " ok");
  }
};
document.addEventListener("submit", async (e) => {
  if (e.target.id !== "acctForm") return;
  e.preventDefault();
  const btn = e.target.querySelector("button[type=submit]");
  btn.disabled = true;
  try {
    if (e.target.dataset.step === "email") {
      const email = $("acctEmail").value.trim();
      await Sync.sendCode(email);
      acctEmail = email;
    } else {
      acctMsg(tr("Logging in …"));
      await Sync.login(acctEmail, $("acctCode").value.trim());
      acctEmail = "";
      toast(tr("Logged in. Your library is synced."));
    }
    renderAccount();
  } catch (err) {
    btn.disabled = false;
    acctMsg(err.message === "invalid code" ? tr("Wrong or expired code") : err.message === "too many requests" ? tr("Too many tries, please wait a bit") : tr("That didn't work: {e}", { e: err.message }), true);
  }
});
document.addEventListener("click", async (e) => {
  const b = e.target.closest("[data-acct]");
  if (!b) return;
  const act = b.dataset.acct;
  if (act === "back") acctEmail = "";
  else if (act === "sync") await Sync.syncNow();
  else if (act === "logout") {
    await Sync.logout();
    toast(tr("Logged out. Your library stays in this browser."));
  } else if (act === "delete") {
    const a = Sync.account();
    if (!a || !confirm(tr("Delete your account and all data stored with it at the backend? Your library stays in this browser."))) return;
    try {
      await Sync.sendCode(a.email);
      const code = prompt(tr("We sent a code to {email}. Enter it to delete the account:", { email: a.email }))?.trim();
      if (!code) return;
      await Sync.deleteAccount(code);
      toast(tr("Account deleted"));
    } catch (err) {
      return acctMsg(err.message === "invalid code" ? tr("Wrong or expired code") : tr("That didn't work: {e}", { e: err.message }), true);
    }
  }
  renderAccount();
});

function renderSourceList() {
  const el = $("srcList");
  if (!el) return;
  const list = S.all();
  el.innerHTML = list.length ? list.map(srcCard).join("") : `<div class="empty"><b>${tr("No sources yet")}</b>${tr("Paste the address of a MuzicStream source above.")}</div>`;
}

// ---------- Desktop app download ----------

const RELEASES_URL = "https://github.com/eierman324/MuzicStream/releases";

/** Installer file name (cargo-packager) -> [system, label, order]; null for other files. */
function installerOf(name) {
  const rules = [
    [/x64-setup\.exe$/, "Windows", "Windows (x64)"],
    [/arm64-setup\.exe$/, "Windows", "Windows (ARM64)"],
    [/aarch64\.dmg$/, "macOS", "macOS (Apple Silicon)"],
    [/x64\.dmg$/, "macOS", "macOS (Intel)"],
    [/amd64\.deb$/, "Linux", ".deb, Debian/Ubuntu (x64)"],
    [/arm64\.deb$/, "Linux", ".deb, Debian/Ubuntu (ARM64)"],
    [/x86_64\.AppImage$/, "Linux", "AppImage (x64)"],
    [/aarch64\.AppImage$/, "Linux", "AppImage (ARM64)"],
  ];
  const i = rules.findIndex(([re]) => re.test(name));
  return i < 0 ? null : [rules[i][1], rules[i][2], i];
}

async function pageDownload() {
  const token = routeToken;
  view.innerHTML = `<section class="welcome">
    <h1>${tr("MuzicStream for your desktop")}</h1>
    <p>${tr("The desktop app plays from the same sources as this website, natively and with little memory. It can also run sources on your own computer. Your library, playlists and settings stay on your device.")}</p>
    <div id="dlList">${skeleton()}</div>
  </section>
  <p class="lead small dlnote">${tr("Beta: the installers are not signed yet, so Windows and macOS may warn before the first start. On macOS and Linux, playback uses mpv from your system (macOS: <code>brew install mpv</code>, Linux: package <code>libmpv2</code>).")}</p>`;
  const list = $("dlList");
  try {
    // Only this page asks GitHub (which also hosts this website) for the newest release.
    const r = await fetch("https://api.github.com/repos/eierman324/MuzicStream/releases?per_page=50", { headers: { Accept: "application/vnd.github+json" } });
    if (!r.ok) throw new Error(`GitHub: ${r.status}`);
    // Highest version number, independent of the list order and of the "Latest" badge
    const ver = (x) => x.tag_name.slice("desktop-v".length).split(".").map(Number);
    const newer = (a, b) => { const x = ver(a), y = ver(b); for (let i = 0; i < Math.max(x.length, y.length); i++) if ((x[i] || 0) !== (y[i] || 0)) return (x[i] || 0) > (y[i] || 0); return false; };
    const rel = (await r.json()).filter((x) => !x.draft && /^desktop-v\d+(\.\d+)*$/.test(x.tag_name)).reduce((a, b) => (!a || newer(b, a) ? b : a), null);
    if (token !== routeToken) return;
    if (!rel) throw new Error(tr("No desktop release yet"));
    const ua = (navigator.userAgentData?.platform || navigator.platform || navigator.userAgent).toLowerCase();
    const mine = /win/.test(ua) ? "Windows" : /mac/.test(ua) ? "macOS" : /linux|x11/.test(ua) ? "Linux" : "";
    const groups = { Windows: [], macOS: [], Linux: [] };
    for (const a of rel.assets) {
      const k = installerOf(a.name);
      if (k) groups[k[0]].push([k[1], a, k[2]]);
    }
    Object.values(groups).forEach((g) => g.sort((x, y) => x[2] - y[2])); // x64 first
    const order = Object.keys(groups).sort((a, b) => (b === mine) - (a === mine));
    list.innerHTML = `<div class="dlver">${tr("Version {v}", { v: esc(rel.tag_name.replace("desktop-v", "")) })} · <a href="${esc(rel.html_url)}" target="_blank" rel="noopener">${tr("Release notes")}</a></div>
      <div class="dlgrid">${order
        .filter((os) => groups[os].length)
        .map(
          (os) => `<div class="dlos ${os === mine ? "mine" : ""}"><h4>${os}</h4>${groups[os]
            .map(([label, a]) => `<a class="cta ${os === mine ? "" : "ghost"}" href="${esc(a.browser_download_url)}">${icon("dl")}${label}<small>${Math.round(a.size / 1048576)} MB</small></a>`)
            .join("")}</div>`
        )
        .join("")}</div>`;
  } catch {
    if (token !== routeToken) return;
    list.innerHTML = `<div class="btnrow"><a class="cta" href="${RELEASES_URL}" target="_blank" rel="noopener">${icon("ext")}${tr("Downloads on GitHub")}</a></div>`;
  }
}

function pageSources() {
  const m = S.mode();
  view.innerHTML = `<section class="block srcpage">
    <div class="sh" style="margin-top:0"><h2>${tr("Sources")}</h2><a href="${DOCS_URL}" target="_blank" rel="noopener">${tr("Create your own source")}</a></div>
    <p class="lead">${tr("Add the addresses of sources here – your own or other people's. Each source is hosted by its operator, who is responsible for its content. Sources must be reachable over <b>HTTPS</b>.")}</p>
    <form class="addsrc" id="addSrc" autocomplete="off">
      <input id="srcUrl" type="text" inputmode="url" autocapitalize="off" spellcheck="false" placeholder="${tr("https://source.example.org")}" required>
      <input id="srcPw" type="password" placeholder="${tr("Password")}" hidden autocomplete="new-password">
      <button class="cta" type="submit">${icon("add")}${tr("Add")}</button>
    </form>
    <div class="srcmsg" id="srcMsg"></div>
    <h4 class="colhead">${tr("Your sources")} <small>${tr("top = preferred, drag to reorder")}</small></h4>
    <div class="srclist" id="srcList"></div>
    <div id="srcSugg"></div>
    <h4 class="colhead">${tr("Which source to play from?")}</h4>
    <div class="modes" id="modes">
      ${[
        ["rank", S.MODES.rank, tr("Takes the top source that has the song.")],
        ["fast", S.MODES.fast, tr("Asks all sources at once and takes the one that delivers audio first.")],
        ["quality", S.MODES.quality, tr("Takes the source with the highest audio quality. On a tie, the ranking decides.")],
      ]
        .map(([k, t, d]) => `<label class="mode ${m === k ? "on" : ""}"><input type="radio" name="mode" value="${k}" ${m === k ? "checked" : ""}><b>${t}</b><small>${d}</small></label>`)
        .join("")}
    </div>
    <p class="lead small">${tr("While a song is playing, you can switch to another source manually via the source tag in the player.")}</p>
  </section>`;
  renderSourceList();
  S.all().forEach((s) => s.enabled && S.check(s).then(renderSourceList));
  const sugg = () =>
    showSuggestions($("srcSugg"), (src) => {
      renderSourceList();
      sugg();
      S.check(src).then(renderSourceList);
    });
  sugg();

  const msg = (t, bad = false) => {
    $("srcMsg").textContent = t;
    $("srcMsg").className = "srcmsg" + (bad ? " bad" : t ? " ok" : "");
  };
  $("addSrc").onsubmit = async (e) => {
    e.preventDefault();
    const btn = e.submitter || $("addSrc").querySelector("button");
    btn.disabled = true;
    msg(tr("Checking source …"));
    try {
      const src = await S.add($("srcUrl").value, $("srcPw").hidden ? undefined : $("srcPw").value);
      msg(tr("“{name}” added", { name: src.name }));
      $("srcUrl").value = "";
      $("srcPw").value = "";
      $("srcPw").hidden = true;
      renderSourceList();
      sugg();
      S.check(src).then(renderSourceList);
    } catch (err) {
      if (err.needsPassword) {
        $("srcPw").hidden = false;
        $("srcPw").focus();
      }
      msg(err.message, true);
    } finally {
      btn.disabled = false;
    }
  };
  $("modes").onchange = (e) => {
    if (e.target.name !== "mode") return;
    S.setMode(e.target.value);
    document.querySelectorAll(".mode").forEach((l) => l.classList.toggle("on", l.querySelector("input").checked));
    toast(tr("Mode: {name}", { name: S.MODES[e.target.value] }));
  };

  const list = $("srcList");
  list.onclick = async (e) => {
    const b = e.target.closest("[data-sact]");
    if (!b || b.tagName === "INPUT") return;
    const id = b.closest("[data-sid]").dataset.sid;
    const s = S.byId(id);
    const i = S.rankOf(id);
    if (b.dataset.sact === "up") S.move(id, i - 1);
    else if (b.dataset.sact === "down") S.move(id, i + 1);
    else if (b.dataset.sact === "remove") {
      if (!confirm(tr("Remove source “{name}”?", { name: s.name }))) return;
      S.remove(id);
      sugg();
    } else if (b.dataset.sact === "pw") {
      const pw = prompt(tr("Password for “{name}”", { name: s.name }));
      if (pw == null) return;
      S.update(id, { password: pw || undefined, status: undefined });
      renderSourceList();
      await S.check(s);
    }
    renderSourceList();
  };
  list.onchange = (e) => {
    if (e.target.dataset.sact !== "toggle") return;
    const id = e.target.closest("[data-sid]").dataset.sid;
    S.update(id, { enabled: e.target.checked });
    renderSourceList();
    if (e.target.checked) S.check(S.byId(id)).then(renderSourceList);
  };
  // Drag & drop to reorder
  let dragEl = null;
  list.addEventListener("dragstart", (e) => {
    dragEl = e.target.closest(".srccard");
    if (!dragEl) return;
    dragEl.classList.add("dragging");
    e.dataTransfer.effectAllowed = "move";
    e.dataTransfer.setData("text/plain", dragEl.dataset.sid);
  });
  list.addEventListener("dragover", (e) => {
    if (!dragEl) return;
    e.preventDefault();
    const over = e.target.closest(".srccard");
    if (!over || over === dragEl) return;
    const r = over.getBoundingClientRect();
    over.parentNode.insertBefore(dragEl, e.clientY < r.top + r.height / 2 ? over : over.nextSibling);
  });
  list.addEventListener("dragend", () => {
    if (!dragEl) return;
    dragEl.classList.remove("dragging");
    dragEl = null;
    S.reorder([...list.querySelectorAll("[data-sid]")].map((el) => el.dataset.sid));
    renderSourceList();
  });
}

// Indicator top right: number of active sources
function syncSourcePill() {
  const n = S.active().length;
  $("srcPillTxt").textContent = n ? tr(n === 1 ? "{n} source" : "{n} sources", { n }) : tr("No source");
  $("srcPill").classList.toggle("none", !n);
}
S.onChange(syncSourcePill);

// ---------- Router ----------
let routeToken = 0;
function pageSettings() {
  view.innerHTML = `<section class="block srcpage">
    <div class="sh" style="margin-top:0"><h2>${tr("Settings")}</h2></div>
    <h4 class="colhead">${tr("Account")} <small>${tr("favorites, playlists and history on all your devices")}</small></h4>
    <div id="acct"></div>
    <h4 class="colhead">Backend <small>${tr("search and song data from Spotify")}</small></h4>
    <form class="addsrc" id="backendForm" autocomplete="off">
      <input id="backendUrl" type="text" inputmode="url" autocapitalize="off" spellcheck="false" placeholder="${tr("empty = off")}" value="${esc(B.url())}">
      <button class="cta" type="submit">${tr("Save")}</button>
    </form>
    <div class="srcmsg" id="backendMsg"></div>
    <p class="lead small">${tr("With a backend, search, albums, artists and playlists come from Spotify, and your sources only play the songs. Sources without Spotify songs (e.g. Wikimedia Commons) are still searched. Default: {url}", { url: esc(B.DEFAULT_URL) })}</p>
    <h4 class="colhead">${tr("Language")}</h4>
    <div class="btnrow"><button class="cta ${lang === "en" ? "" : "ghost"}" data-setlang="en">English</button><button class="cta ${lang === "de" ? "" : "ghost"}" data-setlang="de">Deutsch</button></div>
    <h4 class="colhead">${tr("Library")}</h4>
    <div class="libfile"><span>${tr("Favorites, playlists, saved pages and history as a file, e.g. for another browser or the desktop app.")}</span><button class="cta ghost" data-act="libexport">${icon("dl")}${tr("Export")}</button><button class="cta ghost" data-act="libimport">${icon("up")}${tr("Import")}</button></div>
    <p class="lead small">${tr("The web player is always up to date; there is nothing to install.")}</p>
  </section>`;
  view.querySelectorAll("[data-setlang]").forEach((b) => (b.onclick = () => b.dataset.setlang !== lang && setLang(b.dataset.setlang)));
  renderAccount();
  const bmsg = (t, bad = false) => {
    $("backendMsg").textContent = t;
    $("backendMsg").className = "srcmsg" + (bad ? " bad" : t ? " ok" : "");
  };
  const checkBackend = () =>
    B.url()
      ? B.info()
          .then((m) => bmsg(`${m.name} · ${tr("online")}`))
          .catch(() => bmsg(tr("No MuzicStream backend answers at this address. Search uses your sources."), true))
      : bmsg(tr("Off: search uses your sources."));
  checkBackend();
  $("backendForm").onsubmit = (e) => {
    e.preventDefault();
    try {
      B.setUrl($("backendUrl").value);
    } catch {
      return bmsg(tr("Only HTTPS addresses are allowed"), true);
    }
    $("backendUrl").value = B.url();
    pageCache.clear();
    bmsg(tr("Checking …"));
    checkBackend();
    renderAccount();
  };
}

async function route() {
  const hash = location.hash.slice(1) || "/";
  const [, page = "", ...rest] = hash.split("/");
  const arg = decodeURIComponent(rest.join("/"));
  if (page === "suche") {
    // Link from the legal pages: home page with the search open
    history.replaceState(null, "", location.pathname + "#/");
    route();
    return openSearch();
  }
  if (hash.startsWith("/add?")) {
    // Link or QR code from "Host sources" in the desktop app (#69): add the source, then show the sources
    const q = new URLSearchParams(hash.slice(5));
    history.replaceState(null, "", location.pathname + "#/sources");
    const u = q.get("u");
    // Asked first: any page could link here
    if (u && confirm(tr("Add the source {url}?", { url: u }))) {
      toast(tr("Checking source …"));
      S.add(u, q.get("p") || undefined)
        .then((src) => {
          toast(tr("“{name}” added", { name: src.name }));
          S.check(src).then(() => location.hash === "#/sources" && route());
          route();
        })
        .catch((err) => toast(err.message));
    }
    return route();
  }
  const token = ++routeToken;
  REG = [];
  LISTS = [];
  clearInterval(heroTimer);
  document.querySelectorAll("[data-nav]").forEach((a) => a.classList.toggle("active", a.dataset.nav === (page || "home")));
  closeSearch(false);
  toggleMenu(false);
  window.scrollTo(0, 0);

  // Old links: songs, albums and artists moved from "Library" to "Saved" (#74)
  const moved = { songs: "songs", saved: "albums", artists: "artists" };
  if (page === "library" && moved[arg]) return location.replace(`#/saved/${moved[arg]}`);
  if (page === "saved") {
    document.title = `${tr("Saved")} – MuzicStream`;
    return pageSaved(arg || "songs");
  }
  if (page === "library") {
    document.title = `${tr("Playlists")} – MuzicStream`;
    return pageLibrary(arg || "playlists");
  }
  if (page === "playlist") return pagePlaylist(arg);
  if (page === "sources") {
    document.title = `${tr("Sources")} – MuzicStream`;
    return pageSources();
  }
  if (page === "settings") {
    document.title = `${tr("Settings")} – MuzicStream`;
    return pageSettings();
  }
  if (page === "download") {
    document.title = `${tr("Desktop app")} – MuzicStream`;
    return pageDownload();
  }
  view.innerHTML = skeleton();
  try {
    if (page === "search") {
      document.title = `${arg} – MuzicStream`;
      await pageSearch(arg);
    } else if (page === "browse") {
      await pageBrowse(arg);
      const h1 = view.querySelector("h1");
      document.title = (h1 ? h1.textContent + " – " : "") + "MuzicStream";
    } else {
      document.title = "MuzicStream";
      await pageHome();
    }
  } catch (e) {
    if (token === routeToken) view.innerHTML = errorBox(e);
  }
}
window.addEventListener("hashchange", route);

// ---------- Clicks ----------
function openItem(item, el) {
  if (!item) return;
  if (item.type === "song") {
    if (S.availability(item) === false) return toast(tr("This song is not available in any active source"));
    const l = el?.dataset.l;
    if (l != null && LISTS[l]) return playList(LISTS[l], +el.dataset.p);
    return playRadio(item);
  }
  if (item.ref) location.hash = browseHref(item.ref);
}

document.addEventListener("click", (e) => {
  if (!e.target.closest("#plmenu, [data-act=pladd]")) closePlMenu();
  const go = e.target.closest("[data-go]");
  if (go) return (location.hash = go.dataset.go);
  // Artist/album links inside a row open the page instead of playing the song (#65)
  if (e.target.closest(".row a[href]")) return;
  const actEl = e.target.closest("[data-act]");
  const itemEl = e.target.closest("[data-r]");
  const item = itemEl ? REG[+itemEl.dataset.r] : null;

  if (actEl) {
    const act = actEl.dataset.act;
    e.stopPropagation();
    switch (act) {
      case "fav":
        if (!item) return;
        toggleFavSong(item);
        actEl.innerHTML = icon(findFav(item) ? "heart" : "heart-o");
        actEl.classList.toggle("on", !!findFav(item));
        return;
      case "queue":
        return item && addToQueue(item);
      case "pladd":
        if ($("plmenu") && !$("plmenu").hidden) return closePlMenu();
        return openPlMenu(actEl, actEl.dataset.l != null ? LISTS[+actEl.dataset.l] : [item]);
      case "plpick":
        return pickPlaylist(actEl.dataset.u);
      case "dlopen":
        closePlMenu();
        return openDownload(plPending[0]);
      case "plnew":
        return openNewPlaylist();
      case "plplus":
        return openPlPlus(actEl);
      case "plremove": {
        const p = findPl(location.hash.split("/")[2]);
        if (!p) return;
        p.songs.splice(+actEl.dataset.i, 1);
        saveLib();
        return route();
      }
      case "plrename": {
        const p = findPl(actEl.dataset.u);
        const name = p && prompt(tr("New name"), p.name)?.trim();
        if (name) {
          p.name = name;
          saveLib();
          route();
        }
        return;
      }
      case "pldelete": {
        const p = findPl(actEl.dataset.u);
        if (p && confirm(tr("Delete the playlist “{name}”?", { name: p.name }))) {
          lib.playlists = lib.playlists.filter((x) => x !== p);
          saveLib();
          location.hash = "#/library/playlists";
        }
        return;
      }
      case "qremove":
        return removeFromQueue(+actEl.dataset.q);
      case "expand":
        return actEl.closest(".panel").classList.toggle("collapsed");
      case "hero":
        setHero(heroIdx + +actEl.dataset.d);
        return startHeroTimer();
      case "hero-go":
        setHero(+actEl.dataset.i);
        return startHeroTimer();
      case "open":
        return openItem(REG[+actEl.dataset.r]);
      case "playall":
        return playList(LISTS[+actEl.dataset.l], 0);
      case "shuffleall": {
        const l = [...LISTS[+actEl.dataset.l]];
        for (let i = l.length - 1; i > 0; i--) {
          const j = Math.floor(Math.random() * (i + 1));
          [l[i], l[j]] = [l[j], l[i]];
        }
        return playList(l, 0);
      }
      case "save": {
        toggleSaved(item);
        const on = isSaved(item.ref);
        actEl.classList.toggle("on", on);
        actEl.innerHTML = icon(on ? "heart" : "heart-o") + (on ? tr("Saved") : tr("Save"));
        return;
      }
      case "retry":
        return route();
      case "libexport": {
        const a = document.createElement("a");
        a.href = URL.createObjectURL(new Blob([exportLibrary(lib, S.all())], { type: "application/json" }));
        a.download = "muzicstream-library.json";
        a.click();
        setTimeout(() => URL.revokeObjectURL(a.href), 1000);
        return;
      }
      case "libimport": {
        const input = Object.assign(document.createElement("input"), { type: "file", accept: ".json,application/json" });
        input.onchange = async () => {
          const f = input.files?.[0];
          if (!f) return;
          try {
            const labels = { album: "Album", playlist: "Playlist", artist: tr("Artist") };
            const s = importLibrary(await f.text(), lib, S.all(), { fmtDur: S.fmtDur, label: (k) => labels[k] || k });
            saveLib();
            toast(tr("Imported: {f} favorites, {p} playlists ({n} songs), {s} saved pages, {h} plays", { f: s.favorites, p: s.playlists, n: s.songs, s: s.saved, h: s.history }));
            route();
          } catch {
            toast(tr("This is not a MuzicStream library file"));
          }
        };
        input.click();
        return;
      }
      case "clearhistory":
        if (confirm(tr("Really clear history?"))) {
          lib.history = [];
          saveLib();
          route();
        }
        return;
    }
  }

  const sc = e.target.closest("[data-scroll]");
  if (sc) {
    const s = sc.closest(".crow").querySelector(".scroller");
    s.scrollBy({ left: s.clientWidth * 0.85 * +sc.dataset.scroll });
    return;
  }

  if (itemEl && itemEl.closest("#qList, #fsQueue")) return jumpTo(+itemEl.dataset.qi);
  if (item) openItem(item, itemEl);
});
document.addEventListener("keydown", (e) => {
  if (e.key === "Enter" && e.target.matches?.("[data-r], [data-go]")) e.target.click();
});

// ---------- Search (modal with live results) ----------
const smodal = $("smodal");
const q = $("q");
const sres = $("sresults");
const schips = $("schips");
const SK = { song: "Songs", artist: tr("Artists"), album: tr("Albums"), playlist: "Playlists" };
let sItems = []; // results currently shown
let sAll = { song: [], artist: [], album: [], playlist: [] };
let sFilter = "all";
let sActive = -1;
let sTimer;
let sToken = 0;
let sLastFocus = null;

function openSearch() {
  if (!smodal.hidden) return q.focus();
  sLastFocus = document.activeElement;
  smodal.hidden = false;
  document.body.classList.add("smodal-open");
  q.setAttribute("aria-expanded", "true");
  requestAnimationFrame(() => smodal.classList.add("open"));
  q.focus();
  q.select();
  if (!q.value.trim()) renderSearchIdle();
}
function closeSearch(restoreFocus = true) {
  if (smodal.hidden) return;
  smodal.classList.remove("open");
  smodal.hidden = true;
  document.body.classList.remove("smodal-open");
  q.setAttribute("aria-expanded", "false");
  if (restoreFocus) sLastFocus?.focus?.();
}
$("searchBtn").onclick = openSearch;
smodal.addEventListener("click", (e) => {
  if (e.target.closest("[data-sclose]")) closeSearch();
});

// Mobile menu (below 992 px)
function toggleMenu(force) {
  const open = force ?? !$("mnav").classList.contains("open");
  $("mnav").classList.toggle("open", open);
  $("menuBtn").setAttribute("aria-expanded", open);
}
$("menuBtn").onclick = () => toggleMenu();

document.addEventListener("click", (e) => {
  if (!e.target.closest(".srcwrap")) $("srcPop").classList.remove("open");
});
document.addEventListener("keydown", (e) => {
  if (e.key !== "Escape") return;
  $("srcPop").classList.remove("open");
});

// Search words in bold in the result
function mark(text, term) {
  const out = esc(text);
  const words = term.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return out;
  const re = new RegExp("(" + words.map((w) => esc(w).replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|") + ")", "gi");
  return out.replace(re, "<b>$1</b>");
}

function renderSearchIdle() {
  schips.innerHTML = "";
  sItems = [];
  sActive = -1;
  if (!S.active().length) {
    sres.innerHTML = `<div class="sempty"><b>${tr("No source active")}</b>${tr('Add a source first, below with one click or under <a href="#/sources" data-sclose>Sources</a>.')}</div><div class="ssugg" id="sSugg"></div>`;
    showSuggestions($("sSugg"), route);
    return;
  }
  const recent = lib.history.slice(0, 5).map((h) => h.item);
  if (!recent.length) {
    sres.innerHTML = `<div class="sempty">${tr("Search for songs, artists, albums and playlists.")}</div>`;
    return;
  }
  sres.innerHTML = `<div class="sgroup"><div class="sgh">${tr("Recently played")}</div>${recent.map((it) => sRow(it, sItems.push(it) - 1, "")).join("")}</div>`;
}

function sRow(it, i, term) {
  const sub =
    it.type === "song"
      ? [artistName(it), it.album?.name].filter(Boolean).join(" · ")
      : it.type === "artist"
        ? tr("Artist")
        : [it.type === "album" ? "Album" : "Playlist", it.subtitle].filter(Boolean).join(" · ");
  const na = it.type === "song" && S.availability(it) === false;
  return `<a class="sitem${it.type === "artist" ? " round" : ""}${na ? " na" : ""}" role="option" data-si="${i}" href="${it.type === "song" ? "#" : browseHref(it.ref)}">
      ${img(it.thumb, "sthumb", it.title)}
      <span class="stxt"><span class="st">${mark(it.title || "", term)}</span><span class="ss">${esc(sub)}</span></span>
      ${it.type === "song" && it.duration ? `<span class="sdur">${esc(it.duration)}</span>` : ""}
    </a>`;
}

function renderSearchResults(term) {
  const kinds = Object.keys(SK).filter((k) => sAll[k].length);
  const total = kinds.reduce((n, k) => n + sAll[k].length, 0);
  schips.innerHTML = total
    ? `<button type="button" class="schip${sFilter === "all" ? " on" : ""}" data-sf="all">${tr("All")} <span>${total}</span></button>` +
      kinds.map((k) => `<button type="button" class="schip${sFilter === k ? " on" : ""}" data-sf="${k}">${SK[k]} <span>${sAll[k].length}</span></button>`).join("")
    : "";
  sItems = [];
  sActive = -1;
  if (!total) {
    sres.innerHTML = `<div class="sempty"><b>${tr("No results")}</b>${tr("Nothing for “{term}” in your active sources.", { term: esc(term) })}</div>`;
    return;
  }
  let html = "";
  for (const k of sFilter === "all" ? kinds : [sFilter]) {
    const list = sAll[k].slice(0, sFilter === "all" ? (k === "song" ? 5 : 3) : 40);
    html += `<div class="sgroup"><div class="sgh">${SK[k]}</div>${list.map((it) => sRow(it, sItems.push(it) - 1, term)).join("")}</div>`;
  }
  html += `<a class="sall" data-si="${sItems.push({ type: "all", term }) - 1}" href="#/search/${encodeURIComponent(term)}">${tr("Show all results for “{term}”", { term: esc(term) })}</a>`;
  sres.innerHTML = html;
  sres.scrollTop = 0;
}

async function runSearch(term) {
  const token = ++sToken;
  if (!S.active().length) return renderSearchIdle();
  sres.classList.add("loading");
  try {
    const data = await cachedPage("search:" + term.toLowerCase(), () => S.search(term));
    if (token !== sToken) return;
    sAll = { song: [], artist: [], album: [], playlist: [] };
    for (const s of data.sections) for (const it of s.items) sAll[it.type]?.push(it);
    if (sFilter !== "all" && !sAll[sFilter].length) sFilter = "all";
    renderSearchResults(term);
  } catch (e) {
    if (token === sToken) sres.innerHTML = `<div class="sempty"><b>${tr("Search failed")}</b>${esc(e.message)}</div>`;
  } finally {
    if (token === sToken) sres.classList.remove("loading");
  }
}

q.addEventListener("input", () => {
  clearTimeout(sTimer);
  const term = q.value.trim();
  if (!term) {
    sToken++;
    sres.classList.remove("loading");
    return renderSearchIdle();
  }
  sTimer = setTimeout(() => runSearch(term), 250);
});

function setActive(i) {
  const els = [...sres.querySelectorAll("[data-si]")];
  if (!els.length) return;
  sActive = (i + els.length) % els.length;
  els.forEach((el, k) => el.classList.toggle("active", k === sActive));
  els[sActive].scrollIntoView({ block: "nearest" });
}

function chooseSearch(i) {
  const it = sItems[i];
  if (!it) return;
  if (it.type === "song" && S.availability(it) === false) return toast(tr("This song is not available in any active source"));
  closeSearch(false);
  if (it.type === "all") location.hash = "#/search/" + encodeURIComponent(it.term);
  else if (it.type === "song") playRadio(it);
  else location.hash = browseHref(it.ref);
}

sres.addEventListener("click", (e) => {
  const el = e.target.closest("[data-si]");
  if (!el) return;
  e.preventDefault();
  chooseSearch(+el.dataset.si);
});
sres.addEventListener("mousemove", (e) => {
  const el = e.target.closest("[data-si]");
  if (!el) return;
  const k = [...sres.querySelectorAll("[data-si]")].indexOf(el);
  if (k !== sActive) setActive(k);
});
schips.addEventListener("click", (e) => {
  const b = e.target.closest("[data-sf]");
  if (!b) return;
  sFilter = b.dataset.sf;
  renderSearchResults(q.value.trim());
  q.focus();
});

q.addEventListener("keydown", (e) => {
  if (e.key === "ArrowDown") {
    e.preventDefault();
    setActive(sActive + 1);
  } else if (e.key === "ArrowUp") {
    e.preventDefault();
    setActive(sActive < 0 ? -1 : sActive - 1);
  } else if (e.key === "Enter") {
    e.preventDefault();
    if (sActive >= 0) return chooseSearch(+sres.querySelectorAll("[data-si]")[sActive].dataset.si);
    const term = q.value.trim();
    if (!term) return;
    closeSearch(false);
    location.hash = "#/search/" + encodeURIComponent(term);
  }
});
smodal.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    e.stopPropagation();
    closeSearch();
  } else if (e.key === "Tab") {
    // Keep focus inside the dialog
    const f = [...smodal.querySelectorAll("input, button, a[href]")].filter((x) => x.offsetParent);
    if (!f.length) return;
    const first = f[0];
    const last = f[f.length - 1];
    if (e.shiftKey && document.activeElement === first) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && document.activeElement === last) {
      e.preventDefault();
      first.focus();
    }
  }
});
document.addEventListener("keydown", (e) => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
    e.preventDefault();
    if (smodal.hidden) openSearch();
    else closeSearch();
  }
});

// ---------- Player ----------
const P = {
  queue: [],
  index: -1,
  shuffle: store.get("shuffle", false),
  repeat: store.get("repeat", "off"), // off | all | one
  radioFor: null,
  errors: 0,
  restoreAt: 0,
  cur: null, // { src, id, srcName, codec, bitrate, url }
  failedSrcs: [], // sources that failed for the current song
  prefetch: null, // { key, promise }
};
const current = () => P.queue[P.index];

function persistQueue() {
  store.set("queue", { queue: P.queue.slice(0, 300).map(slim), index: P.index, time: audio.currentTime || 0 });
}

let loadToken = 0;
async function load(i, autoplay = true, { only, keepTime = false } = {}) {
  if (i < 0 || i >= P.queue.length) return;
  const changedSong = i !== P.index || !keepTime;
  P.index = i;
  const t = current();
  const token = ++loadToken;
  P.taken = false;
  if (!keepTime) {
    P.failedSrcs = [];
    P.restoreAt = 0;
  }
  audio.pause();
  setLoading(true);
  if (changedSong && !keepTime) {
    $("seekFill").style.width = $("mFill").style.width = $("buf").style.width = $("fsFill").style.width = $("fsBuf").style.width = "0%";
    $("tCur").textContent = $("fsCur").textContent = "0:00";
  }
  if (autoplay && changedSong && !keepTime) {
    lib.history = [{ item: slim(t), at: Date.now() }, ...lib.history.filter((h, k) => k > 0 || !same(h.item, t))].slice(0, 500);
    saveLib();
  }
  renderNow();
  renderQueue();
  markPlaying();
  persistQueue();
  maybeExtend();
  try {
    let s;
    if (!only && !P.failedSrcs.length && P.prefetch?.key === t.key) s = await P.prefetch.promise.catch(() => null);
    if (!s || (s.expires && s.expires * 1000 < Date.now() + 60_000)) s = await S.resolve(t, { only, skip: P.failedSrcs });
    if (token !== loadToken) return;
    P.cur = s;
    Fx.setExclusive(!!s.exclusive);
    followEvents(s.events);
    P.audioKey = t.key;
    audio.src = s.url;
    if (autoplay) audio.play().catch(() => {});
    renderSourceChip();
    setTimeout(prefetchNext, 5000);
  } catch (e) {
    if (token !== loadToken) return;
    P.cur = null;
    followEvents(null);
    renderSourceChip();
    failed(t, e.message);
  }
}

// What the source reports for the current stream (pause or skip in another Spotify app)
let events = null;
function followEvents(url) {
  events?.close();
  events = null;
  if (!url || !/^https?:\/\//.test(url)) return;
  events = new EventSource(url);
  events.onmessage = (m) => {
    let e;
    try {
      e = JSON.parse(m.data);
    } catch {
      return;
    }
    if (e.type === "pause") audio.pause();
    else if (e.type === "play") audio.play().catch(() => {});
    else if (e.type === "next") next();
    else if (e.type === "seek" && isFinite(e.position)) audio.currentTime = e.position;
    else if (e.type === "taken" && !P.taken) {
      P.taken = true;
      audio.pause();
      toast(tr("{src} now plays in another player", { src: P.cur?.srcName || "" }));
    }
  };
}

// Finds the next 3 songs in the sources and fetches the next song's stream URL in advance
function prefetchNext() {
  if (P.shuffle) return;
  S.prepare(P.queue.slice(P.index + 1, P.index + 4)).catch(() => {});
  const n = P.queue[P.index + 1];
  if (!n || P.prefetch?.key === n.key) return;
  P.prefetch = { key: n.key, promise: S.resolve(n) };
  P.prefetch.promise.catch(() => {});
}

function failed(t, why) {
  setLoading(false);
  P.errors++;
  toast(tr("“{title}”: {why}", { title: t.title, why: why || tr("could not be loaded") }));
  if (P.errors < 3) setTimeout(next, 1500);
  else toast(tr("Several songs in a row failed – check your sources"));
}

function playList(items, start = 0) {
  if (!items?.length) return;
  P.queue = items.map(slim);
  P.radioFor = null;
  load(Math.max(0, start));
}

function playRadio(item) {
  P.queue = [slim(item)];
  P.radioFor = null;
  load(0);
  extendWithRadio(P.queue[0], true);
}

async function extendWithRadio(item, replaceRest = false) {
  if (!item || P.radioFor === item.key) return;
  P.radioFor = item.key;
  try {
    const items = await S.radio(item);
    const add = items.filter((t) => !P.queue.some((q) => same(q, t))).map(slim);
    if (replaceRest) P.queue = [...P.queue.slice(0, P.index + 1), ...add];
    else P.queue.push(...add);
    renderQueue();
    persistQueue();
  } catch {
    P.radioFor = null;
  }
}

// Autoplay: append similar songs shortly before the queue ends
function maybeExtend() {
  if (P.repeat !== "off") return;
  if (P.queue.length - P.index <= 2 && current()) extendWithRadio(current());
}

function nextIndex() {
  if (P.shuffle && P.queue.length > 1) {
    let n;
    do n = Math.floor(Math.random() * P.queue.length);
    while (n === P.index);
    return n;
  }
  if (P.index + 1 < P.queue.length) return P.index + 1;
  return P.repeat === "all" ? 0 : -1;
}

function next() {
  const n = nextIndex();
  if (n >= 0) load(n);
}
function prev() {
  if (audio.currentTime > 3 || P.index <= 0) {
    audio.currentTime = 0;
    return;
  }
  load(P.index - 1);
}
function togglePlay() {
  if (!current()) return toast(tr("Pick a song first"));
  if (!audio.getAttribute("src")) return load(P.index, true, { keepTime: true });
  // Another player took the source: ask it again at the same position
  if (P.taken) {
    P.restoreAt = audio.currentTime || P.restoreAt;
    return load(P.index, true, { keepTime: true });
  }
  audio.paused ? audio.play().catch(() => {}) : audio.pause();
}
function addToQueue(item) {
  if (!P.queue.length) return playRadio(item);
  P.queue.splice(P.index + 1, 0, slim(item));
  renderQueue();
  persistQueue();
  toast(tr("“{title}” plays next", { title: item.title }));
}
function removeFromQueue(i) {
  if (i === P.index) return;
  P.queue.splice(i, 1);
  if (i < P.index) P.index--;
  renderQueue();
  persistQueue();
}
function jumpTo(i) {
  if (i === P.index) return togglePlay();
  load(i);
}

// Manually switch to another source (continue at the same position)
function switchSource(srcId) {
  if (!current()) return;
  P.restoreAt = audio.currentTime || 0;
  P.failedSrcs = [];
  load(P.index, !audio.paused || true, { only: srcId, keepTime: true });
}

// ---------- Player display ----------
function renderNow() {
  const t = current();
  $("pTitle").textContent = t ? t.title : tr("Nothing playing");
  $("pArtist").innerHTML = t ? artistLinks(t) : tr("Pick a song");
  $("pArt").style.backgroundImage = t?.thumb ? `url("${t.thumb}")` : "";
  showDuration();
  syncFavs();
  renderFs();
  if (t && "mediaSession" in navigator) {
    navigator.mediaSession.metadata = new MediaMetadata({ title: t.title, artist: artistName(t), album: t.album?.name || "", artwork: t.thumb ? [{ src: t.thumb, sizes: "544x544" }] : [] });
  }
}

function renderSourceChip() {
  const chip = $("pSrc");
  const t = current();
  if (!t || !P.cur) {
    chip.hidden = true;
    return;
  }
  chip.hidden = false;
  const n = (t.alts || []).filter((a) => S.byId(a.src)?.enabled).length;
  chip.innerHTML = `${esc(P.cur.srcName)}${P.cur.codec ? ` · ${esc(P.cur.codec)}${P.cur.bitrate ? " " + esc(P.cur.bitrate) + "k" : ""}` : ""}${n > 1 ? ` <i>${n}</i>` : ""}`;
}

function renderSourcePop() {
  const t = current();
  const pop = $("srcPop");
  if (!t) return;
  const alts = (t.alts || []).filter((a) => S.byId(a.src)?.enabled);
  pop.innerHTML =
    `<div class="sp-head">${tr("Source for this song")}</div>` +
    alts.map((a) => `<button data-src="${esc(a.src)}" class="${P.cur?.src === a.src ? "on" : ""}">${esc(S.byId(a.src).name)}${P.failedSrcs.includes(a.src) ? ` <small>${tr("(error)")}</small>` : ""}</button>`).join("") +
    `<button data-act-src="search" class="more">${tr("Search all sources …")}</button>`;
}

$("pSrc").onclick = (e) => {
  e.stopPropagation();
  renderSourcePop();
  $("srcPop").classList.toggle("open");
};
$("srcPop").onclick = async (e) => {
  e.stopPropagation();
  const b = e.target.closest("button");
  if (!b) return;
  if (b.dataset.actSrc === "search") {
    b.textContent = tr("Searching …");
    await S.resolveAlts([current()], { timeout: 8000 });
    renderSourcePop();
    renderSourceChip();
    return;
  }
  $("srcPop").classList.remove("open");
  if (b.dataset.src !== P.cur?.src) switchSource(b.dataset.src);
};

// ---------- Full-screen player ----------
const fsp = $("fsp");
const playerSrcWrap = document.querySelector(".player .srcwrap");
function setLoading(on) {
  $("bPlay").classList.toggle("loading", on);
  $("fsPlay").classList.toggle("loading", on);
}

function renderFs() {
  const t = current();
  $("fsTitle").textContent = t ? t.title : tr("Nothing playing");
  $("fsArtist").innerHTML = $("pArtist").innerHTML;
  $("fsAlbum").innerHTML = t?.album?.name ? (t.album.ref ? `<a href="${browseHref(t.album.ref)}">${esc(t.album.name)}</a>` : esc(t.album.name)) : "";
  // request a larger cover if the URL contains a size (YouTube Music images)
  const big = t?.thumb ? t.thumb.replace(/=w\d+-h\d+/, "=w1200-h1200") : "";
  $("fsArt").style.backgroundImage = big ? `url("${big}")` : "";
  $("fsBg").style.backgroundImage = t?.thumb ? `url("${t.thumb}")` : "";
  if (!fsp.hidden && fsTab === "lyrics") Lyrics.show(t);
}

// Full screen: queue or lyrics on the side (#31), the choice is kept
let fsTab = localStorage.getItem("ms:fsTab") || "queue";
function setFsTab(tab) {
  fsTab = tab;
  localStorage.setItem("ms:fsTab", tab);
  document.querySelectorAll("[data-fstab]").forEach((b) => b.setAttribute("aria-selected", String(b.dataset.fstab === tab)));
  $("fsQueue").hidden = tab !== "queue";
  $("fsLyrics").hidden = tab !== "lyrics";
  if (tab === "lyrics" && !fsp.hidden) Lyrics.show(current()).then(Lyrics.resume);
}
document.querySelector(".fsp-tabs").addEventListener("click", (e) => {
  const b = e.target.closest("[data-fstab]");
  if (b) setFsTab(b.dataset.fstab);
});
Lyrics.init($("fsLyrics"), () => audio.currentTime * 1000, (ms) => (audio.currentTime = ms / 1000));
audio.addEventListener("play", () => fsTab === "lyrics" && Lyrics.resume());

function renderFsQueue() {
  if (fsp.hidden) return;
  const after = P.queue.slice(P.index + 1, P.index + 51);
  $("fsQueue").innerHTML = after.length
    ? after.map((t, i) => row(t, { lead: null, thumbs: true, tag: false, queueIdx: P.index + 1 + i })).join("")
    : `<div class="empty">${tr("Nothing left in the queue after this song.")}</div>`;
}

function openFs() {
  if (!current() || !fsp.hidden) return;
  fsp.hidden = false;
  document.body.classList.add("fsp-open");
  $("fsSrc").append(playerSrcWrap); // move the source picker into the full-screen player
  setFsTab(fsTab);
  renderFs();
  renderFsQueue();
  requestAnimationFrame(() => fsp.classList.add("open"));
  history.pushState({ fsp: true }, "");
  $("fsClose").focus();
}
function closeFs(fromHistory = false) {
  if (fsp.hidden) return;
  fsp.classList.remove("open");
  fsp.hidden = true;
  document.body.classList.remove("fsp-open");
  $("srcPop").classList.remove("open");
  document.querySelector(".player .pright").prepend(playerSrcWrap);
  if (!fromHistory && history.state?.fsp) history.back();
}
// Back button (phone) closes the full-screen player instead of changing the page
window.addEventListener("popstate", () => closeFs(true));

$("fsClose").onclick = () => closeFs();
$("fsPlay").onclick = togglePlay;
$("fsNext").onclick = next;
$("fsPrev").onclick = prev;
$("fsShuffle").onclick = () => $("bShuffle").click();
$("fsRepeat").onclick = () => $("bRepeat").click();
$("fsFav").onclick = () => current() && toggleFavSong(current());
$("pPl").onclick = $("fsPl").onclick = (e) => current() && openPlMenu(e.currentTarget, [current()]);
fsp.addEventListener("click", (e) => {
  // Link to artist/album: close full screen, open the page
  if (e.target.closest("#fsArtist a, #fsAlbum a, .row a[href]")) closeFs(true);
});
fsp.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && !$("srcPop").classList.contains("open")) closeFs();
});
document.querySelector(".now-txt").addEventListener("click", (e) => {
  if (!e.target.closest("a")) openFs();
});

// Swipe: up on the player bar opens, down in full screen closes
function swipe(el, dir, fn) {
  let y0 = null;
  let x0 = 0;
  el.addEventListener("touchstart", (e) => {
    y0 = e.touches[0].clientY;
    x0 = e.touches[0].clientX;
  }, { passive: true });
  el.addEventListener("touchend", (e) => {
    if (y0 == null) return;
    const dy = e.changedTouches[0].clientY - y0;
    const dx = e.changedTouches[0].clientX - x0;
    y0 = null;
    if (Math.abs(dy) > 50 && Math.abs(dy) > Math.abs(dx) * 1.5 && Math.sign(dy) === dir) fn();
  });
}
swipe($("player"), -1, openFs);
swipe($("fsTop"), 1, () => closeFs());
swipe($("fsArt"), 1, () => closeFs());

function syncFavs() {
  const t = current();
  const on = t && findFav(t);
  $("pFav").classList.toggle("on", !!on);
  $("pFav").innerHTML = icon(on ? "heart" : "heart-o");
  $("fsFav").classList.toggle("on", !!on);
  $("fsFav").innerHTML = icon(on ? "heart" : "heart-o");
}

function markPlaying() {
  const t = current();
  document.querySelectorAll("#view .row[data-r]").forEach((r) => r.classList.toggle("playing", !!t && REG[+r.dataset.r]?.type === "song" && same(REG[+r.dataset.r], t)));
}

function renderQueue() {
  const list = $("qList");
  if (!P.queue.length) {
    renderFsQueue();
    list.innerHTML = `<div class="empty"><b>${tr("Empty")}</b>${tr("Play a song and the queue fills up automatically with similar music.")}</div>`;
    return;
  }
  const before = P.queue.slice(0, P.index);
  const after = P.queue.slice(P.index + 1);
  let html = "";
  const r = (t, i) => row(t, { lead: null, thumbs: true, tag: false, queueIdx: i });
  if (before.length) html += `<div class="daylabel">${tr("Earlier")}</div>` + before.map((t, i) => r(t, i)).join("");
  html += `<div class="daylabel">${tr("Now playing")}</div>` + r(current(), P.index);
  if (after.length) html += `<div class="daylabel">${tr("Up next")}</div>` + after.map((t, i) => r(t, P.index + 1 + i)).join("");
  list.innerHTML = html;
  renderFsQueue();
  list.querySelectorAll(".row").forEach((el) => {
    const qi = +el.dataset.qi;
    el.classList.toggle("playing", qi === P.index);
    if (qi === P.index) el.querySelector(".acts")?.remove();
  });
}

function toggleQueue(force) {
  const qEl = $("queue");
  const open = force ?? !qEl.classList.contains("open");
  qEl.classList.toggle("open", open);
  qEl.setAttribute("aria-hidden", !open);
  $("bQueue").classList.toggle("on", open);
  if (open) {
    renderQueue();
    qEl.querySelector(".row.playing")?.scrollIntoView({ block: "center" });
  }
}

function syncModes() {
  $("bShuffle").classList.toggle("on", P.shuffle);
  $("bRepeat").classList.toggle("on", P.repeat !== "off");
  $("bRepeat").classList.toggle("one", P.repeat === "one");
  $("bRepeat").title = { off: tr("Repeat: off"), all: tr("Repeat all"), one: tr("Repeat one song") }[P.repeat];
  audio.loop = P.repeat === "one";
  $("fsShuffle").classList.toggle("on", P.shuffle);
  $("fsRepeat").classList.toggle("on", P.repeat !== "off");
  $("fsRepeat").classList.toggle("one", P.repeat === "one");
  $("fsRepeat").title = $("bRepeat").title;
}

$("bPlay").onclick = togglePlay;
$("bNext").onclick = next;
$("bPrev").onclick = prev;
$("bShuffle").onclick = () => {
  P.shuffle = !P.shuffle;
  store.set("shuffle", P.shuffle);
  syncModes();
  toast(P.shuffle ? tr("Shuffle on") : tr("Shuffle off"));
};
$("bRepeat").onclick = () => {
  P.repeat = { off: "all", all: "one", one: "off" }[P.repeat];
  store.set("repeat", P.repeat);
  syncModes();
};
$("bQueue").onclick = () => toggleQueue();
$("pArt").onclick = () => openFs();
$("qClose").onclick = () => toggleQueue(false);
$("qClear").onclick = () => {
  const t = current();
  P.queue = t ? [t] : [];
  P.index = t ? 0 : -1;
  renderQueue();
  persistQueue();
};
$("pFav").onclick = () => current() && toggleFavSong(current());

// Audio events
const setPlayIcon = () => {
  $("bPlay").innerHTML = $("fsPlay").innerHTML = icon(audio.paused ? "play" : "pause");
  if ("mediaSession" in navigator) navigator.mediaSession.playbackState = audio.paused ? "paused" : "playing";
};
audio.addEventListener("play", setPlayIcon);
audio.addEventListener("pause", () => {
  setPlayIcon();
  persistQueue();
});
audio.addEventListener("playing", () => {
  setLoading(false);
  P.errors = 0;
  const t = current();
  document.title = t ? `${t.title} · ${artistName(t)}` : "MuzicStream";
});
audio.addEventListener("waiting", () => setLoading(true));
audio.addEventListener("canplay", () => {
  setLoading(false);
  if (P.restoreAt) {
    audio.currentTime = P.restoreAt;
    P.restoreAt = 0;
  }
});
audio.addEventListener("ended", () => {
  if (P.repeat === "one" || P.taken) return;
  const n = nextIndex();
  if (n >= 0) load(n);
  else setPlayIcon();
});
// Error while loading/playing: try the next source at the same position
// An exclusive source cut off by another player says so on its events: give that a moment to arrive
audio.addEventListener("error", () => {
  const token = loadToken;
  if (P.cur?.exclusive) setTimeout(() => token === loadToken && audioFailed(), 1500);
  else audioFailed();
});
function audioFailed() {
  if (!audio.getAttribute("src") || !current() || !P.cur || P.taken) return;
  P.failedSrcs.push(P.cur.src);
  P.restoreAt = audio.currentTime || P.restoreAt;
  const left = (current().alts || []).filter((a) => S.byId(a.src)?.enabled && !P.failedSrcs.includes(a.src));
  if (left.length) {
    toast(tr("{from} stopped, switching to {to}", { from: P.cur.srcName, to: S.byId(left[0].src).name }));
    return load(P.index, true, { keepTime: true });
  }
  failed(current(), tr("no source could play it"));
}

let lastSave = 0;
audio.addEventListener("timeupdate", () => {
  if (dragging !== "seek" && dragging !== "fsseek") paintSeek(audio.currentTime);
  if (Date.now() - lastSave > 5000) {
    lastSave = Date.now();
    store.set("queue", { ...store.get("queue", {}), index: P.index, time: audio.currentTime });
  }
  if ("mediaSession" in navigator && isFinite(audio.duration)) {
    try {
      navigator.mediaSession.setPositionState({ duration: audio.duration, position: audio.currentTime, playbackRate: 1 });
    } catch {}
  }
});
audio.addEventListener("progress", () => {
  if (audio.buffered.length && audio.duration) $("buf").style.width = $("fsBuf").style.width = (audio.buffered.end(audio.buffered.length - 1) / audio.duration) * 100 + "%";
});
audio.addEventListener("durationchange", () => {
  showDuration();
  fillDuration(current(), audio.duration);
});

// Length in the player bar: the real audio length, until there is one the source's value
function showDuration() {
  const d = isFinite(audio.duration) && audio.duration > 0 && P.audioKey === current()?.key ? audio.duration : current()?.dur;
  $("tDur").textContent = $("fsDur").textContent = d ? fmt(d) : current()?.duration || "0:00";
}

// If a song has no length (the source did not provide one), fill it in from the audio
function fillDuration(t, secs) {
  if (!t || t.dur || !isFinite(secs) || secs <= 0) return;
  const d = Math.round(secs);
  const fix = (x) => {
    if (x && !x.dur && x.key === t.key) {
      x.dur = d;
      x.duration = fmt(d);
      return true;
    }
  };
  fix(t);
  const changed = [lib.songs.map(fix), lib.history.map((h) => fix(h.item))].flat().some(Boolean);
  if (changed) saveLib();
  persistQueue();
  renderQueue();
}

function paintSeek(t) {
  const d = audio.duration || 0;
  const pct = d ? (t / d) * 100 : 0;
  $("seekFill").style.width = pct + "%";
  $("mFill").style.width = $("fsFill").style.width = pct + "%";
  $("tCur").textContent = $("fsCur").textContent = fmt(t);
}

// Sliders (progress + volume)
let dragging = null;
function slider(el, name, onMove, onEnd) {
  const val = (e) => {
    const r = el.getBoundingClientRect();
    return Math.min(1, Math.max(0, (e.clientX - r.left) / r.width));
  };
  el.addEventListener("pointerdown", (e) => {
    dragging = name;
    el.classList.add("drag");
    el.setPointerCapture(e.pointerId);
    onMove(val(e));
  });
  el.addEventListener("pointermove", (e) => dragging === name && onMove(val(e)));
  el.addEventListener("pointerup", (e) => {
    if (dragging !== name) return;
    dragging = null;
    el.classList.remove("drag");
    onEnd?.(val(e));
  });
}
slider(
  $("seek"),
  "seek",
  (v) => audio.duration && paintSeek(v * audio.duration),
  (v) => audio.duration && (audio.currentTime = v * audio.duration)
);

slider(
  $("fsSeek"),
  "fsseek",
  (v) => audio.duration && paintSeek(v * audio.duration),
  (v) => audio.duration && (audio.currentTime = v * audio.duration)
);

// ---------- Equalizer and effects (#66) ----------
Fx.init(audio, () => next());
const fxMark = () => $("bFx").classList.toggle("on", Fx.active());
fxMark();

function openFx() {
  const f = Fx.fx;
  const range = (k, min, max, step, val, label, show) =>
    `<label class="fxk"><span>${esc(label)}<b data-show="${k}">${esc(show(val))}</b></span><input type="range" data-k="${k}" min="${min}" max="${max}" step="${step}" value="${val}"></label>`;
  const shows = {
    speed: (v) => (+v).toFixed(2) + "×",
    pitch: (v) => (v > 0 ? "+" : "") + v,
    reverb: (v) => v + " %",
    echo: (v) => v + " %",
    distortion: (v) => v + " %",
    crossfade: (v) => (+v ? v + " s" : tr("Off")),
  };
  const presetOpts = () =>
    `<option value="" ${f.preset ? "" : "selected"} disabled>${tr("Custom")}</option>` +
    Object.keys(Fx.presets()).map((n) => `<option value="${esc(n)}" ${n === f.preset ? "selected" : ""}>${esc(tr(n))}</option>`).join("");
  const d = openModal(`<h2>${tr("Equalizer & effects")}</h2>
    <div class="fxtop"><select id="fxPreset" aria-label="${tr("Preset")}">${presetOpts()}</select>
      <button class="ic" id="fxDel" title="${tr("Delete preset")}">${icon("x")}</button><span style="flex:1"></span>
      <input id="fxName" placeholder="${tr("Name of the preset")}" autocomplete="off"><button class="cta ghost" id="fxSave">${icon("add")}${tr("Save as preset")}</button></div>
    <div class="fxbands">${Fx.BANDS.map((hz, i) => `<label><b data-band="${i}">${f.eq[i] > 0 ? "+" : ""}${f.eq[i]}</b><input type="range" data-band="${i}" min="-12" max="12" step="0.5" value="${f.eq[i]}" aria-label="${hz} Hz"><span>${hz >= 1000 ? hz / 1000 + "k" : hz}</span></label>`).join("")}</div>
    <div class="fxknobs">
      ${range("speed", 0.5, 2, 0.05, f.speed, tr("Speed"), shows.speed)}
      ${range("pitch", -12, 12, 1, f.pitch, tr("Pitch"), shows.pitch)}
      ${range("reverb", 0, 100, 1, f.reverb, tr("Reverb"), shows.reverb)}
      ${range("echo", 0, 100, 1, f.echo, tr("Echo"), shows.echo)}
      ${range("distortion", 0, 100, 1, f.distortion, tr("Distortion"), shows.distortion)}
      ${range("crossfade", 0, 12, 1, f.crossfade, tr("Crossfade"), shows.crossfade)}
    </div>
    <label class="fxk fxvol"><span>${tr("Volume")}<b data-show="vol"></b></span><input type="range" data-vol min="0" max="100" step="1"></label>
    <div class="fxsw"><label><input type="checkbox" data-sw="boost" ${f.boost ? "checked" : ""}> ${tr("Up to 1000 %")}</label>
      <label><input type="checkbox" data-sw="normalize" ${f.normalize ? "checked" : ""}> ${tr("Normalize volume")}</label>
      <label><input type="checkbox" data-sw="mono" ${f.mono ? "checked" : ""}> ${tr("Mono")}</label>
      <span style="flex:1"></span><button class="cta ghost" id="fxReset">${tr("Reset")}</button></div>
    <p class="fxnote">${tr("Effects need sources that allow CORS. Saved in this browser only.")}</p>`);
  const refresh = () => {
    d.querySelector("#fxPreset").innerHTML = presetOpts();
    d.querySelector("#fxDel").hidden = !Fx.fx.custom.some(([n]) => n === Fx.fx.preset);
    d.querySelectorAll("[data-band]").forEach((el) => {
      const v = Fx.fx.eq[+el.dataset.band];
      el.tagName === "INPUT" ? (el.value = v) : (el.textContent = (v > 0 ? "+" : "") + v);
    });
    d.querySelectorAll("input[data-k]").forEach((el) => {
      el.value = Fx.fx[el.dataset.k];
      d.querySelector(`[data-show=${el.dataset.k}]`).textContent = shows[el.dataset.k](Fx.fx[el.dataset.k]);
    });
    d.querySelectorAll("[data-sw]").forEach((el) => (el.checked = !!Fx.fx[el.dataset.sw]));
    const vol = d.querySelector("[data-vol]");
    vol.max = volMax() * 100;
    vol.value = Math.round(curVol * 100);
    d.querySelector("[data-show=vol]").textContent = Math.round(curVol * 100) + " %";
    fxMark();
  };
  refresh();
  d.addEventListener("input", (e) => {
    const el = e.target;
    if (el.dataset.band != null) {
      const eq = [...Fx.fx.eq];
      eq[+el.dataset.band] = +el.value;
      Fx.set({ eq, preset: "" });
    } else if (el.dataset.k) Fx.set({ [el.dataset.k]: +el.value });
    else if (el.dataset.vol != null) setVolume(+el.value / 100);
    else if (el.dataset.sw) {
      Fx.set({ [el.dataset.sw]: el.checked });
      if (el.dataset.sw === "boost") setVolume(curVol); // switched off: back to at most 100 %
    } else return;
    refresh();
  });
  d.querySelector("#fxPreset").onchange = (e) => (Fx.usePreset(e.target.value), refresh());
  d.querySelector("#fxSave").onclick = () => (Fx.savePreset(d.querySelector("#fxName").value), (d.querySelector("#fxName").value = ""), refresh(), Sync.changed());
  d.querySelector("#fxDel").onclick = () => (Fx.deletePreset(Fx.fx.preset), refresh(), Sync.changed());
  d.querySelector("#fxReset").onclick = () => (Fx.reset(), refresh());
}
$("bFx").onclick = openFx;

// Volume 0–1, or up to 10 with "Up to 1000 %"; above 1 a gain in the effects graph takes over
const volMax = () => (Fx.fx.boost ? 10 : 1);
let curVol = 0;
function setVolume(v, save = true) {
  v = Math.min(volMax(), Math.max(0, v));
  curVol = v;
  audio.volume = Math.min(1, v);
  audio.muted = v === 0;
  Fx.setGain(Math.max(1, v));
  $("volFill").style.width = (v / volMax()) * 100 + "%";
  $("bMute").innerHTML = icon(v === 0 ? "mute" : "vol");
  if (save) store.set("volume", v);
}
slider($("vol"), "vol", (f) => setVolume(f * volMax()));
let lastVol = store.get("volume", 0.8) || 0.8;
$("bMute").onclick = () => {
  if (curVol > 0) {
    lastVol = curVol;
    setVolume(0);
  } else setVolume(lastVol || 0.8);
};

// Keyboard
document.addEventListener("keydown", (e) => {
  if (e.target.closest("input, textarea")) return;
  if (e.key === "/") {
    e.preventDefault();
    openSearch();
  } else if (e.code === "Space") {
    e.preventDefault();
    togglePlay();
  } else if (e.key === "ArrowRight" && e.shiftKey) next();
  else if (e.key === "ArrowLeft" && e.shiftKey) prev();
  else if (e.key === "ArrowRight" && audio.duration) audio.currentTime = Math.min(audio.duration, audio.currentTime + 10);
  else if (e.key === "ArrowLeft") audio.currentTime = Math.max(0, audio.currentTime - 10);
  else if (e.key === "Escape") toggleQueue(false);
});

// Media keys / lock screen
if ("mediaSession" in navigator) {
  const ms = navigator.mediaSession;
  ms.setActionHandler("play", () => audio.play());
  ms.setActionHandler("pause", () => audio.pause());
  ms.setActionHandler("nexttrack", next);
  ms.setActionHandler("previoustrack", prev);
  try {
    ms.setActionHandler("seekto", (d) => (audio.currentTime = d.seekTime));
  } catch {}
}

// ---------- Start ----------
setVolume(store.get("volume", 0.8), false);
syncModes();
syncSourcePill();
const savedQ = store.get("queue", null);
if (savedQ?.queue?.length && savedQ.queue.every(valid)) {
  P.queue = savedQ.queue.map(up);
  P.index = Math.min(Math.max(savedQ.index, 0), P.queue.length - 1);
  P.restoreAt = savedQ.time || 0;
  renderNow();
  paintSeek(0);
  $("tCur").textContent = fmt(P.restoreAt);
  showDuration();
}
renderQueue();
route();
// Reload the sources' manifests once per start (e.g. new short name); redraw on change
Promise.all(S.active().map(S.refreshManifest)).then((r) => {
  if (!r.some(Boolean)) return;
  pageCache.clear();
  if (!/^#\/sources/.test(location.hash)) route();
});

// ---------- Sync ----------
// Own equalizer presets sync with the library
Object.defineProperty(lib, "eqPresets", { get: () => Fx.fx.custom, set: (v) => Fx.set({ custom: v }) });
Sync.init({
  lib,
  save: saveLib,
  sources: S.all,
  fmtDur: S.fmtDur,
  label: (k) => ({ album: "Album", playlist: "Playlist", artist: tr("Artist") })[k] || k,
  // Show what came from other devices, unless the user is typing in a search
  onPulled: () => /^#\/(library|playlist|$)|^$/.test(location.hash) && !document.activeElement?.matches("input") && route(),
  onStatus: () => {
    const m = $("syncMsg");
    if (m) m.textContent = syncLine();
  },
});
