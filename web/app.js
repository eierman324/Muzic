// Muzic – Oberfläche und Player
// Die Musik kommt aus Quellen, die der Nutzer selbst hinzufügt (siehe sources.js
// und docs/SOURCE-API.md). Alles Persönliche (Quellen, Favoriten, Verlauf,
// Warteschlange) liegt nur im localStorage des Browsers.

import * as S from "./sources.js";
import { sameTrack } from "./match.js";

const DOCS_URL = "https://github.com/eierman324/Muzic/blob/main/docs/SOURCE-API.md";
const $ = (id) => document.getElementById(id);
const view = $("view");
const audio = $("audio");

// ---------- Speicher ----------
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

// Alte Einträge (vor dem Quellen-System) haben keine „alts“ → verwerfen
const valid = (t) => t && Array.isArray(t.alts);
const lib = {
  songs: store.get("favSongs", []).filter(valid),
  saved: store.get("saved", []).filter((s) => s?.ref),
  history: store.get("history", []).filter((h) => valid(h?.item)),
};
const saveLib = () => {
  store.set("favSongs", lib.songs);
  store.set("saved", lib.saved);
  store.set("history", lib.history);
};

// Nur die Felder speichern, die die Oberfläche braucht
const slim = (i) => ({
  type: i.type,
  key: i.key,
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
    toast("Aus der Bibliothek entfernt");
  } else {
    lib.songs.unshift(slim(item));
    toast("Zur Bibliothek hinzugefügt");
  }
  saveLib();
  syncFavs();
}
function toggleSaved(item) {
  if (isSaved(item.ref)) {
    lib.saved = lib.saved.filter((s) => s.ref !== item.ref);
    toast("Aus der Bibliothek entfernt");
  } else {
    lib.saved.unshift(slim(item));
    toast("In der Bibliothek gespeichert");
  }
  saveLib();
}

// ---------- Hilfen ----------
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

// Registry: jedes gerenderte Item bekommt eine Nummer, Klicks werden zentral verteilt
let REG = [];
const reg = (item) => REG.push(item) - 1;
// Listen (für „alles abspielen“ ab einem Song)
let LISTS = [];
const regList = (items) => LISTS.push(items) - 1;

// Kurzer Cache für Seiten (Zurück-Navigation ohne Neuladen)
const pageCache = new Map();
async function cachedPage(key, fn, ttl = 5 * 60_000) {
  const hit = pageCache.get(key);
  if (hit && hit.until > Date.now()) return hit.value;
  const value = await fn();
  pageCache.set(key, { value, until: Date.now() + ttl });
  return value;
}
S.onChange(() => pageCache.clear());

// ---------- Bausteine ----------
function sectionHead(title, link, strap) {
  const more = link ? `<a href="${esc(link.href)}">${esc(link.text || "mehr anzeigen")}</a>` : "";
  return `<div class="sh"><h2>${strap ? `<span class="strap">${esc(strap)}</span>` : ""}${esc(title)}</h2>${more}</div>`;
}

// Quelle(n) eines Songs als kleines Kennzeichen: Kurzname der bevorzugten Quelle, „+n“ für weitere,
// alle Quellen mit Format im Tooltip
const fmtFormat = (f) => [f.codec, f.bitrate ? f.bitrate + " kbit/s" : ""].filter(Boolean).join(" ");
function srcTag(item) {
  const srcs = (item.alts || []).map((a) => S.byId(a.src)).filter((s) => s?.enabled);
  if (!srcs.length) return `<span class="tg na" title="In keiner aktiven Quelle verfügbar">–</span>`;
  const tip = ["Verfügbar in:", ...srcs.map((s) => "• " + s.name + (s.formats?.[0] ? ` (${fmtFormat(s.formats[0])})` : ""))].join("\n");
  return `<span class="tg src" title="${esc(tip)}">${esc(S.shortName(srcs[0]))}${srcs.length > 1 ? `<i>+${srcs.length - 1}</i>` : ""}</span>`;
}

// Cover-Karte. sm = Cover-Reihe (--cover-w), sonst „Weiterhören“-Größe (--cont-w)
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
  <div class="vbtns"><button data-scroll="1" title="Weiter">${icon("r")}</button><button data-scroll="-1" title="Zurück">${icon("l")}</button></div></div>`;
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
  <div class="vbtns"><button data-scroll="1" title="Weiter">${icon("r")}</button><button data-scroll="-1" title="Zurück">${icon("l")}</button></div></div>`;
}

// Eine Song-Zeile im Listenstil
function row(item, { lead, list, pos, thumbs = false, tag = true, extra = false, queueIdx } = {}) {
  const r = reg(item);
  const playing = item.type === "song" && same(current(), item);
  const fav = item.type === "song" ? `<button class="ic ${findFav(item) ? "on" : ""}" data-act="fav" title="Merken">${icon(findFav(item) ? "heart" : "heart-o")}</button>` : "";
  const acts =
    queueIdx != null
      ? `<span class="acts"><button class="ic" data-act="qremove" data-q="${queueIdx}" title="Entfernen">${icon("x")}</button></span>`
      : `<span class="acts">${item.type === "song" ? `<button class="ic hide-m" data-act="queue" title="Zur Warteschlange">${icon("add")}</button>` : ""}${fav}</span>`;
  return `<div class="row ${playing ? "playing" : ""} ${extra ? "extra" : ""}" data-r="${r}" ${list != null ? `data-l="${list}" data-p="${pos}"` : ""} ${queueIdx != null ? `data-qi="${queueIdx}"` : ""} tabindex="0">
    ${lead != null ? `<span class="time">${esc(lead)}</span>` : ""}
    ${thumbs ? img(item.thumb, "mini", item.title) : ""}
    <span class="ttl"><b>${esc(item.title)}</b><small>${esc(artistName(item))}</small></span>
    ${acts}
    <span class="len">${esc(item.duration || "")}</span>
    ${tag ? (item.type === "song" ? srcTag(item) : `<span class="tg">${esc((item.label || item.type).toUpperCase())}</span>`) : ""}
  </div>`;
}

// Panel mit Liste (zweispaltig, mit „mehr anzeigen“)
function listPanel(items, { cols = 2, limit = 12, leads, thumbs, tag = true, day } = {}) {
  if (!items.length) return "";
  const songs = items.filter((i) => i.type === "song");
  const L = regList(songs);
  const collapsible = items.length > limit;
  const rows = items
    .map((it, i) => row(it, { lead: leads ? leads(it, i) : pad2(i + 1), list: it.type === "song" ? L : undefined, pos: songs.indexOf(it), thumbs, tag, extra: i >= limit }))
    .join("");
  return `<section class="panel ${collapsible ? "collapsed" : "flat"}">
    ${day ? `<div class="daylabel">${esc(day)}</div>` : ""}
    <div class="${cols === 2 ? "grid2" : "grid1"}">${rows}</div>
    ${collapsible ? moreBar(items.length - limit) : ""}
  </section>`;
}

const moreBar = (n) =>
  `<div class="fade"></div><div class="morebar"><button data-act="expand">mehr anzeigen <span>+${n}</span>${icon("down")}</button></div>`;

// „Top-Liste“ mit Rang, Cover und Trennlinien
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
  `<div class="err"><b>Das hat nicht geklappt</b><span>${esc(e.message)}</span><br><button class="cta" data-act="retry">Nochmal versuchen</button></div>`;

// Hinweis, wenn einzelne Quellen nicht geantwortet haben
function sourceErrors(errors) {
  if (!errors?.length) return;
  toast(errors.length === 1 ? errors[0].message : `${errors.length} Quellen haben nicht geantwortet`);
}

// ---------- Verfügbarkeit (ausgegraute Songs) ----------
// Prüft Songs aus Bibliothek/Verlauf gegen die aktiven Quellen und graut nicht verfügbare aus.
async function markAvailability(root = view) {
  const els = [...root.querySelectorAll("[data-r]")].filter((el) => REG[+el.dataset.r]?.type === "song");
  const apply = () =>
    els.forEach((el) => {
      const v = S.availability(REG[+el.dataset.r]);
      el.classList.toggle("na", v === false);
      if (v === false) el.title = "In keiner aktiven Quelle verfügbar";
    });
  apply();
  const items = [...new Set(els.map((el) => REG[+el.dataset.r]))].filter((t) => S.availability(t) === null);
  if (!items.length) return;
  await S.resolveAlts(items, { timeout: 15000 });
  apply();
  // Neu gefundene Fundstellen auch dauerhaft merken
  for (const t of items) {
    const fav = findFav(t);
    if (fav && t.alts.length > fav.alts.length) fav.alts = t.alts.slice(0, 8);
  }
  saveLib();
}

// ---------- Seiten ----------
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
    if (d.toDateString() === today.toDateString()) return "Heute";
    if (d.toDateString() === y.toDateString()) return "Gestern";
    return d.toLocaleDateString("de-DE", { weekday: "short", day: "numeric", month: "long" });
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
  if (!lib.history.length) return `<section class="panel flat"><div class="empty"><b>Noch nichts gehört</b>Such oben nach einem Song oder starte eine Playlist.</div></section>`;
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

// Vorgeschlagene Quellen mit Ein-Klick-Hinzufügen. Nie automatisch: erst der Klick fügt sie hinzu.
async function showSuggestions(el, onAdded) {
  const list = await S.suggestions();
  if (!el?.isConnected) return;
  el.innerHTML = list.length
    ? `<h4 class="colhead">Vorgeschlagene Quellen</h4>
    <p class="lead small">Diese Quellen betreibt Muzic selbst. Du kannst sie wie jede andere Quelle jederzeit wieder entfernen.</p>
    <div class="srclist">${list
      .map(
        (x) => `<div class="sugcard">
      <div class="sinfo"><b>${esc(x.name)}</b><small class="ell">${esc(x.url)}</small><small class="desc">${esc(x.what)}</small>
        <div class="feats"><span>${esc(x.license)}</span><span>${esc(x.formats)}</span></div></div>
      <button class="cta" data-sugg="${esc(x.url)}">${icon("add")}Hinzufügen</button>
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
      toast(`„${src.name}“ hinzugefügt`);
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
    <h1>Willkommen bei Muzic</h1>
    <p>Die Songs kommen aus <b>Quellen</b>. Zum Start kannst du mit einem Klick eine der vorgeschlagenen Quellen hinzufügen. Oder du fügst eigene Quellen oder Quellen von anderen hinzu; die betreibt dann jemand anderes, der für ihre Inhalte verantwortlich ist.</p>
    <div class="btnrow"><a class="cta ghost" href="#/sources">${icon("add")}Andere Quelle hinzufügen</a><a class="cta ghost" href="${DOCS_URL}" target="_blank" rel="noopener">${icon("ext")}Eigene Quelle erstellen</a></div>
    <div id="welcomeSugg"></div>
  </section>
  ${lib.history.length ? `<div class="sh"><h2>Zuletzt gehört</h2></div>${historyPanel()}` : ""}`;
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

  // „Angesagt“: Songs, wenn eine Quelle welche liefert, sonst Künstler
  const trendFromSongs = !!songSecs.length;
  const trend = trendFromSongs ? songSecs[0].items.filter((i) => i.type === "song").slice(0, 10) : artistSec?.items.slice(0, 10) || [];
  const topItems = artistSec ? (trendFromSongs ? artistSec.items.slice(0, 20) : artistSec.items.slice(10, 30)) : [];

  const tabs = [...songSecs.map((s) => ({ title: s.title || "Songs", html: () => listPanel(s.items.filter((i) => i.type === "song")) })), { title: "Zuletzt gehört", html: () => historyPanel() }];
  const seen = new Set();
  const recent = lib.history.map((h) => h.item).filter((t) => t.key && !seen.has(t.key) && seen.add(t.key)).slice(0, 20);
  const nothing = !secs.length;

  view.innerHTML = `
    ${
      heroItems.length
        ? `<section class="hero" style="--hero-ms:${HERO_MS}ms">
      <div class="hero-bg"><img alt="" referrerpolicy="no-referrer"></div>
      <div class="hero-info">
        <div class="hero-meta"><span class="hb">Empfohlen</span><span class="rating"><b>★</b>${esc(heroSec.title)}</span></div>
        <h1></h1><div class="sub"></div>
        <button class="cta" data-act="open">${icon("ext")}Jetzt anhören</button>
      </div>
      <div class="hero-timer"><i></i></div>
      <div class="hero-rail">
        <div class="hero-arrows"><button class="sq" data-act="hero" data-d="-1" title="Zurück">${icon("l")}</button><button class="sq" data-act="hero" data-d="1" title="Weiter">${icon("r")}</button></div>
        <div class="thumbs">${heroItems.map((h, i) => `<div class="thumb-slide"><div class="thumb" data-act="hero-go" data-i="${i}">${img(h.thumb, "", h.title)}<span>${esc(h.title)}</span></div></div>`).join("")}</div>
      </div>
    </section>`
        : ""
    }
    ${nothing ? `<section class="welcome"><h1>Deine Quellen haben keine Startseite</h1><p>Nutze die Suche oben, um Songs zu finden.</p></section>` : ""}
    <section class="block">
      <div class="tabs" id="homeTabs">${tabs.map((t, i) => `<button class="${i === 0 ? "on" : ""}" data-tab="${i}">${esc(t.title)}</button>`).join("")}</div>
      <div id="tabBody">${tabs[0].html()}</div>
    </section>
    ${trend.length ? ranked({ title: "Angesagt", items: trend }) : ""}
    ${recent.length ? carousel({ title: "Weiterhören", items: recent }, false, { href: "#/library/history", text: "Verlauf" }) : ""}
    ${rest.slice(0, 2).map((s) => carousel(s)).join("")}
    ${
      playlistSec || lib.songs.length
        ? `<div class="cols">
      <div>${
        playlistSec
          ? `<h4 class="colhead">${esc(playlistSec.title)}</h4>${playlistSec.items
              .filter((i) => i.type === "playlist")
              .slice(0, 4)
              .map((p) => `<div class="coll" data-r="${reg(p)}">${img(p.thumb)}<b>${esc(p.title)}</b><span class="ell">${esc(p.subtitle)}</span></div>`)
              .join("")}`
          : ""
      }</div>
      <div>
        <h4 class="colhead">Deine Lieblingssongs</h4>
        <div class="widget">${
          lib.songs.length
            ? (() => {
                const L = regList(lib.songs.slice(0, 8));
                return lib.songs.slice(0, 8).map((s, i) => row(s, { lead: pad2(i + 1), list: L, pos: i, tag: false })).join("");
              })()
            : `<div class="empty"><b>Noch keine Favoriten</b>Klick bei einem Song auf das Herz.</div>`
        }<div class="foot"><a href="#/library">Ganze Bibliothek anzeigen</a></div></div>
      </div>
    </div>`
        : ""
    }
    ${topItems.length ? `${sectionHead(artistSec.title)}${topList(topItems, trendFromSongs ? 1 : 11)}` : ""}
    ${rest.slice(2).map((s) => carousel(s)).join("")}`;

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
  let html = `<div class="sh"><h2>Suche: ${esc(q)}</h2></div>`;
  if (!data.sections.length) {
    view.innerHTML = html + `<section class="panel flat"><div class="empty"><b>Keine Treffer</b>In deinen aktiven Quellen gibt es dazu nichts.</div></section>`;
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
  const subj = { type: data.kind, ref, title: h.title, subtitle: h.artists?.map((a) => a.name).join(", ") || h.subtitle, thumb: h.thumb, label: isArtist ? "Künstler" : isAlbum ? "Album" : "Playlist" };
  const L = regList(tracks);
  let html = `<section class="detail ${isArtist ? "artist" : ""}">
      ${h.thumb ? `<img class="bgimg" src="${esc(h.thumb)}" alt="" referrerpolicy="no-referrer">` : ""}
      ${img(h.thumb, "big", h.title)}
      <div class="info">
        <span class="hb">${esc(subj.label)}</span>
        <h1>${esc(h.title || "")}</h1>
        ${h.artists?.length ? `<div class="by">${h.artists.map((a) => (a.ref ? `<a href="${browseHref(a.ref)}">${esc(a.name)}</a>` : esc(a.name))).join(", ")}</div>` : ""}
        ${h.subtitle ? `<div class="meta">${esc(h.subtitle)} · Quelle: ${esc(data.src.name)}</div>` : `<div class="meta">Quelle: ${esc(data.src.name)}</div>`}
        <div class="btns">
          ${tracks.length ? `<button class="cta" data-act="playall" data-l="${L}">${icon("play")}${isArtist ? "Top-Songs abspielen" : "Abspielen"}</button><button class="cta ghost" data-act="shuffleall" data-l="${L}">${icon("shuffle")}Zufällig</button>` : ""}
          ${h.title ? `<button class="cta ghost ${isSaved(ref) ? "on" : ""}" data-act="save" data-r="${reg(subj)}">${icon(isSaved(ref) ? "heart" : "heart-o")}${isSaved(ref) ? "Gespeichert" : "Speichern"}</button>` : ""}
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

function pageLibrary(tab = "songs") {
  const tabs = [
    ["songs", `Songs (${lib.songs.length})`],
    ["saved", `Alben & Playlists (${lib.saved.filter((s) => s.type !== "artist").length})`],
    ["artists", `Künstler (${lib.saved.filter((s) => s.type === "artist").length})`],
    ["history", "Verlauf"],
  ];
  let body = "";
  if (tab === "songs")
    body = lib.songs.length
      ? `<div class="btnrow"><button class="cta" data-act="playall" data-l="${regList(lib.songs)}">${icon("play")}Alle abspielen</button><button class="cta ghost" data-act="shuffleall" data-l="${regList(lib.songs)}">${icon("shuffle")}Zufällig</button></div>` +
        listPanel(lib.songs, { cols: 1, thumbs: true, limit: 500 })
      : `<section class="panel flat"><div class="empty"><b>Noch keine Lieblingssongs</b>Klick bei einem Song auf das Herz, dann landet er hier. Gespeichert wird nur in diesem Browser.</div></section>`;
  else if (tab === "saved" || tab === "artists") {
    const items = lib.saved.filter((s) => (tab === "artists" ? s.type === "artist" : s.type !== "artist"));
    body = items.length
      ? `<div class="libgrid">${items.map((it) => card(it)).join("")}</div>`
      : `<section class="panel flat"><div class="empty"><b>Noch nichts gespeichert</b>Auf Album-, Playlist- und Künstlerseiten gibt es den Button „Speichern“.</div></section>`;
  } else body = historyPanel(500) + (lib.history.length ? `<div style="text-align:center;margin-top:14px"><button class="cta ghost" data-act="clearhistory">Verlauf löschen</button></div>` : "");
  view.innerHTML = `<section class="block"><div class="tabs">${tabs.map(([k, t]) => `<button class="${k === tab ? "on" : ""}" data-go="#/library/${k}">${esc(t)}</button>`).join("")}</div>${body}</section>`;
  markAvailability();
}

// ---------- Seite „Quellen“ ----------
function srcCard(s, i) {
  const st = s.status;
  const state = !s.enabled ? "off" : !st ? "wait" : st.ok ? "ok" : "bad";
  const stTxt = !s.enabled ? "deaktiviert" : !st ? "prüfe …" : st.ok ? `online · ${st.ms} ms` : st.error;
  const feats = { home: "Startseite", album: "Alben", artist: "Künstler", playlist: "Playlists", radio: "Radio", lookup: "Abgleich" };
  return `<div class="srccard ${s.enabled ? "" : "disabled"}" draggable="true" data-sid="${esc(s.id)}">
    <span class="grip" title="Ziehen zum Sortieren">${icon("grip")}</span>
    <span class="srk">${i + 1}</span>
    <div class="sinfo">
      <b>${esc(s.name)}${s.auth === "password" ? ` <span class="lock" title="Mit Passwort">${icon("lock")}</span>` : ""}</b>
      <small class="ell">${esc(s.url)}</small>
      ${s.description ? `<small class="desc">${esc(s.description)}</small>` : ""}
      <div class="feats">${s.features.filter((f) => feats[f]).map((f) => `<span>${feats[f]}</span>`).join("")}${(s.formats || []).map((f) => `<span>${esc(f.codec)} ${f.bitrate ? esc(f.bitrate) + "k" : ""}</span>`).join("")}${s.contact ? `<a href="${esc(s.contact)}" target="_blank" rel="noopener">Kontakt</a>` : ""}</div>
    </div>
    <span class="sst ${state}"><i></i>${esc(stTxt)}</span>
    <div class="sacts">
      <button class="ic" data-sact="up" title="Nach oben" ${i === 0 ? "disabled" : ""}>${icon("up")}</button>
      <button class="ic" data-sact="down" title="Nach unten" ${i === S.all().length - 1 ? "disabled" : ""}>${icon("down2")}</button>
      ${s.auth === "password" ? `<button class="ic" data-sact="pw" title="Passwort ändern">${icon("lock")}</button>` : ""}
      <label class="switch" title="${s.enabled ? "Deaktivieren" : "Aktivieren"}"><input type="checkbox" data-sact="toggle" ${s.enabled ? "checked" : ""}><span></span></label>
      <button class="ic" data-sact="remove" title="Entfernen">${icon("x")}</button>
    </div>
  </div>`;
}

function renderSourceList() {
  const el = $("srcList");
  if (!el) return;
  const list = S.all();
  el.innerHTML = list.length ? list.map(srcCard).join("") : `<div class="empty"><b>Noch keine Quellen</b>Füge oben die Adresse einer Muzic-Quelle ein.</div>`;
}

function pageSources() {
  const m = S.mode();
  view.innerHTML = `<section class="block srcpage">
    <div class="sh" style="margin-top:0"><h2>Quellen</h2><a href="${DOCS_URL}" target="_blank" rel="noopener">Eigene Quelle erstellen</a></div>
    <p class="lead">Füge hier die Adressen von Quellen hinzu – eigene oder von anderen. Jede Quelle wird von ihrem Betreiber gehostet, der für ihre Inhalte verantwortlich ist. Quellen müssen über <b>HTTPS</b> erreichbar sein.</p>
    <form class="addsrc" id="addSrc" autocomplete="off">
      <input id="srcUrl" type="text" inputmode="url" autocapitalize="off" spellcheck="false" placeholder="https://quelle.example.org" required>
      <input id="srcPw" type="password" placeholder="Passwort" hidden autocomplete="new-password">
      <button class="cta" type="submit">${icon("add")}Hinzufügen</button>
    </form>
    <div class="srcmsg" id="srcMsg"></div>
    <h4 class="colhead">Deine Quellen <small>oben = bevorzugt, per Ziehen sortieren</small></h4>
    <div class="srclist" id="srcList"></div>
    <div id="srcSugg"></div>
    <h4 class="colhead">Welche Quelle beim Abspielen?</h4>
    <div class="modes" id="modes">
      ${[
        ["rank", "Rangfolge", "Nimmt die oberste Quelle, die den Song hat."],
        ["fast", "Schnellste Quelle", "Fragt alle Quellen gleichzeitig und nimmt die, die zuerst Audio liefert."],
        ["quality", "Beste Qualität", "Nimmt die Quelle mit der höchsten Audioqualität. Bei Gleichstand zählt die Rangfolge."],
      ]
        .map(([k, t, d]) => `<label class="mode ${m === k ? "on" : ""}"><input type="radio" name="mode" value="${k}" ${m === k ? "checked" : ""}><b>${t}</b><small>${d}</small></label>`)
        .join("")}
    </div>
    <p class="lead small">Während ein Song läuft, kannst du im Player über das Quellen-Kennzeichen manuell zu einer anderen Quelle wechseln.</p>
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
    msg("Prüfe Quelle …");
    try {
      const src = await S.add($("srcUrl").value, $("srcPw").hidden ? undefined : $("srcPw").value);
      msg(`„${src.name}“ hinzugefügt`);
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
    toast(`Modus: ${S.MODES[e.target.value]}`);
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
      if (!confirm(`Quelle „${s.name}“ entfernen?`)) return;
      S.remove(id);
      sugg();
    } else if (b.dataset.sact === "pw") {
      const pw = prompt(`Passwort für „${s.name}“`);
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
  // Drag & Drop zum Sortieren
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

// Anzeige oben rechts: Anzahl aktiver Quellen
function syncSourcePill() {
  const n = S.active().length;
  $("srcPillTxt").textContent = n ? `${n} ${n === 1 ? "Quelle" : "Quellen"}` : "Keine Quelle";
  $("srcPill").classList.toggle("none", !n);
}
S.onChange(syncSourcePill);

// ---------- Router ----------
let routeToken = 0;
async function route() {
  const hash = location.hash.slice(1) || "/";
  const [, page = "", ...rest] = hash.split("/");
  const arg = decodeURIComponent(rest.join("/"));
  if (page === "suche") {
    // Link von den Rechtsseiten: Startseite mit offener Suche
    history.replaceState(null, "", location.pathname + "#/");
    route();
    return openSearch();
  }
  const token = ++routeToken;
  REG = [];
  LISTS = [];
  clearInterval(heroTimer);
  document.querySelectorAll("[data-nav]").forEach((a) => a.classList.toggle("active", a.dataset.nav === (page || "home")));
  closeSearch(false);
  toggleMenu(false);
  window.scrollTo(0, 0);

  if (page === "library") {
    document.title = "Bibliothek – Muzic";
    return pageLibrary(arg || "songs");
  }
  if (page === "sources") {
    document.title = "Quellen – Muzic";
    return pageSources();
  }
  view.innerHTML = skeleton();
  try {
    if (page === "search") {
      document.title = `${arg} – Muzic`;
      await pageSearch(arg);
    } else if (page === "browse") {
      await pageBrowse(arg);
      const h1 = view.querySelector("h1");
      document.title = (h1 ? h1.textContent + " – " : "") + "Muzic";
    } else {
      document.title = "Muzic";
      await pageHome();
    }
  } catch (e) {
    if (token === routeToken) view.innerHTML = errorBox(e);
  }
}
window.addEventListener("hashchange", route);

// ---------- Klicks ----------
function openItem(item, el) {
  if (!item) return;
  if (item.type === "song") {
    if (S.availability(item) === false) return toast("Dieser Song ist in keiner aktiven Quelle verfügbar");
    const l = el?.dataset.l;
    if (l != null && LISTS[l]) return playList(LISTS[l], +el.dataset.p);
    return playRadio(item);
  }
  if (item.ref) location.hash = browseHref(item.ref);
}

document.addEventListener("click", (e) => {
  const go = e.target.closest("[data-go]");
  if (go) return (location.hash = go.dataset.go);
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
        actEl.innerHTML = icon(on ? "heart" : "heart-o") + (on ? "Gespeichert" : "Speichern");
        return;
      }
      case "retry":
        return route();
      case "clearhistory":
        if (confirm("Verlauf wirklich löschen?")) {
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
  if (e.key === "Enter" && e.target.matches?.("[data-r]")) e.target.click();
});

// ---------- Suche (Modal mit Live-Ergebnissen) ----------
const smodal = $("smodal");
const q = $("q");
const sres = $("sresults");
const schips = $("schips");
const SK = { song: "Songs", artist: "Künstler", album: "Alben", playlist: "Playlists" };
let sItems = []; // aktuell angezeigte Treffer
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

// Mobil-Menü (unter 992 px)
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

// Suchwörter im Treffer fett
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
    sres.innerHTML = `<div class="sempty"><b>Keine Quelle aktiv</b>Füge zuerst eine Quelle hinzu, unten mit einem Klick oder unter <a href="#/sources" data-sclose>Quellen</a>.</div><div class="ssugg" id="sSugg"></div>`;
    showSuggestions($("sSugg"), route);
    return;
  }
  const recent = lib.history.slice(0, 5).map((h) => h.item);
  if (!recent.length) {
    sres.innerHTML = `<div class="sempty">Suche nach Songs, Künstlern, Alben und Playlists.</div>`;
    return;
  }
  sres.innerHTML = `<div class="sgroup"><div class="sgh">Zuletzt gehört</div>${recent.map((it) => sRow(it, sItems.push(it) - 1, "")).join("")}</div>`;
}

function sRow(it, i, term) {
  const sub =
    it.type === "song"
      ? [artistName(it), it.album?.name].filter(Boolean).join(" · ")
      : it.type === "artist"
        ? "Künstler"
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
    ? `<button type="button" class="schip${sFilter === "all" ? " on" : ""}" data-sf="all">Alle <span>${total}</span></button>` +
      kinds.map((k) => `<button type="button" class="schip${sFilter === k ? " on" : ""}" data-sf="${k}">${SK[k]} <span>${sAll[k].length}</span></button>`).join("")
    : "";
  sItems = [];
  sActive = -1;
  if (!total) {
    sres.innerHTML = `<div class="sempty"><b>Keine Treffer</b>Zu „${esc(term)}“ gibt es in deinen aktiven Quellen nichts.</div>`;
    return;
  }
  let html = "";
  for (const k of sFilter === "all" ? kinds : [sFilter]) {
    const list = sAll[k].slice(0, sFilter === "all" ? (k === "song" ? 5 : 3) : 40);
    html += `<div class="sgroup"><div class="sgh">${SK[k]}</div>${list.map((it) => sRow(it, sItems.push(it) - 1, term)).join("")}</div>`;
  }
  html += `<a class="sall" data-si="${sItems.push({ type: "all", term }) - 1}" href="#/search/${encodeURIComponent(term)}">Alle Ergebnisse für „${esc(term)}“ anzeigen</a>`;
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
    if (token === sToken) sres.innerHTML = `<div class="sempty"><b>Suche fehlgeschlagen</b>${esc(e.message)}</div>`;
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
  if (it.type === "song" && S.availability(it) === false) return toast("Dieser Song ist in keiner aktiven Quelle verfügbar");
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
    // Fokus im Dialog halten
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
  failedSrcs: [], // Quellen, die beim aktuellen Song versagt haben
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
    P.audioKey = t.key;
    audio.src = s.url;
    if (autoplay) audio.play().catch(() => {});
    renderSourceChip();
    setTimeout(prefetchNext, 5000);
  } catch (e) {
    if (token !== loadToken) return;
    P.cur = null;
    renderSourceChip();
    failed(t, e.message);
  }
}

// Holt die Stream-URL des nächsten Songs schon vorab (die Quelle kann sich dann vorbereiten)
function prefetchNext() {
  if (P.shuffle) return;
  const n = P.queue[P.index + 1];
  if (!n || P.prefetch?.key === n.key) return;
  P.prefetch = { key: n.key, promise: S.resolve(n) };
  P.prefetch.promise.catch(() => {});
}

function failed(t, why) {
  setLoading(false);
  P.errors++;
  toast(`„${t.title}“: ${why || "konnte nicht geladen werden"}`);
  if (P.errors < 3) setTimeout(next, 1500);
  else toast("Mehrere Songs hintereinander fehlgeschlagen – prüfe deine Quellen");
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

// Autoplay: kurz vor Ende der Warteschlange ähnliche Songs anhängen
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
  if (!current()) return toast("Wähle zuerst einen Song aus");
  if (!audio.getAttribute("src")) return load(P.index, true, { keepTime: true });
  audio.paused ? audio.play().catch(() => {}) : audio.pause();
}
function addToQueue(item) {
  if (!P.queue.length) return playRadio(item);
  P.queue.splice(P.index + 1, 0, slim(item));
  renderQueue();
  persistQueue();
  toast(`„${item.title}“ wird als Nächstes gespielt`);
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

// Manuell zu einer anderen Quelle wechseln (an derselben Stelle weiter)
function switchSource(srcId) {
  if (!current()) return;
  P.restoreAt = audio.currentTime || 0;
  P.failedSrcs = [];
  load(P.index, !audio.paused || true, { only: srcId, keepTime: true });
}

// ---------- Player-Anzeige ----------
function renderNow() {
  const t = current();
  $("pTitle").textContent = t ? t.title : "Nichts läuft";
  $("pArtist").innerHTML = t
    ? t.artists?.length
      ? t.artists.map((a) => (a.ref ? `<a href="${browseHref(a.ref)}">${esc(a.name)}</a>` : esc(a.name))).join(", ")
      : esc(artistName(t))
    : "Such dir einen Song aus";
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
    `<div class="sp-head">Quelle für diesen Song</div>` +
    alts.map((a) => `<button data-src="${esc(a.src)}" class="${P.cur?.src === a.src ? "on" : ""}">${esc(S.byId(a.src).name)}${P.failedSrcs.includes(a.src) ? " <small>(Fehler)</small>" : ""}</button>`).join("") +
    `<button data-act-src="search" class="more">In allen Quellen suchen …</button>`;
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
    b.textContent = "Suche …";
    await S.resolveAlts([current()], { timeout: 8000 });
    renderSourcePop();
    renderSourceChip();
    return;
  }
  $("srcPop").classList.remove("open");
  if (b.dataset.src !== P.cur?.src) switchSource(b.dataset.src);
};

// ---------- Vollbild-Player ----------
const fsp = $("fsp");
const playerSrcWrap = document.querySelector(".player .srcwrap");
function setLoading(on) {
  $("bPlay").classList.toggle("loading", on);
  $("fsPlay").classList.toggle("loading", on);
}

function renderFs() {
  const t = current();
  $("fsTitle").textContent = t ? t.title : "Nichts läuft";
  $("fsArtist").innerHTML = $("pArtist").innerHTML;
  $("fsAlbum").innerHTML = t?.album?.name ? (t.album.ref ? `<a href="${browseHref(t.album.ref)}">${esc(t.album.name)}</a>` : esc(t.album.name)) : "";
  // größeres Cover anfordern, wenn die Adresse eine Größenangabe hat (YouTube-Music-Bilder)
  const big = t?.thumb ? t.thumb.replace(/=w\d+-h\d+/, "=w1200-h1200") : "";
  $("fsArt").style.backgroundImage = big ? `url("${big}")` : "";
  $("fsBg").style.backgroundImage = t?.thumb ? `url("${t.thumb}")` : "";
}

function renderFsQueue() {
  if (fsp.hidden) return;
  const after = P.queue.slice(P.index + 1, P.index + 51);
  $("fsQueue").innerHTML = after.length
    ? after.map((t, i) => row(t, { lead: null, thumbs: true, tag: false, queueIdx: P.index + 1 + i })).join("")
    : `<div class="empty">Nach diesem Song ist nichts mehr in der Warteschlange.</div>`;
}

function openFs() {
  if (!current() || !fsp.hidden) return;
  fsp.hidden = false;
  document.body.classList.add("fsp-open");
  $("fsSrc").append(playerSrcWrap); // Quellenwahl in den Vollbild-Player holen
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
// Zurück-Taste (Handy) schließt den Vollbild-Player statt die Seite zu wechseln
window.addEventListener("popstate", () => closeFs(true));

$("fsClose").onclick = () => closeFs();
$("fsPlay").onclick = togglePlay;
$("fsNext").onclick = next;
$("fsPrev").onclick = prev;
$("fsShuffle").onclick = () => $("bShuffle").click();
$("fsRepeat").onclick = () => $("bRepeat").click();
$("fsFav").onclick = () => current() && toggleFavSong(current());
fsp.addEventListener("click", (e) => {
  // Link zu Künstler/Album: Vollbild schließen, Seite öffnen
  if (e.target.closest("#fsArtist a, #fsAlbum a")) closeFs(true);
});
fsp.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && !$("srcPop").classList.contains("open")) closeFs();
});
document.querySelector(".now-txt").addEventListener("click", (e) => {
  if (!e.target.closest("a")) openFs();
});

// Wischen: auf der Player-Leiste nach oben öffnet, im Vollbild nach unten schließt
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
    list.innerHTML = `<div class="empty"><b>Leer</b>Spiel einen Song ab, dann füllt sich die Warteschlange automatisch mit ähnlicher Musik.</div>`;
    return;
  }
  const before = P.queue.slice(0, P.index);
  const after = P.queue.slice(P.index + 1);
  let html = "";
  const r = (t, i) => row(t, { lead: null, thumbs: true, tag: false, queueIdx: i });
  if (before.length) html += `<div class="daylabel">Zuvor</div>` + before.map((t, i) => r(t, i)).join("");
  html += `<div class="daylabel">Läuft gerade</div>` + r(current(), P.index);
  if (after.length) html += `<div class="daylabel">Als Nächstes</div>` + after.map((t, i) => r(t, P.index + 1 + i)).join("");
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
  $("bRepeat").title = { off: "Wiederholen: aus", all: "Alle wiederholen", one: "Einen Song wiederholen" }[P.repeat];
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
  toast(P.shuffle ? "Zufallswiedergabe an" : "Zufallswiedergabe aus");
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

// Audio-Events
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
  document.title = t ? `${t.title} · ${artistName(t)}` : "Muzic";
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
  if (P.repeat === "one") return;
  const n = nextIndex();
  if (n >= 0) load(n);
  else setPlayIcon();
});
// Fehler beim Laden/Abspielen: nächste Quelle an derselben Stelle versuchen
audio.addEventListener("error", () => {
  if (!audio.getAttribute("src") || !current() || !P.cur) return;
  P.failedSrcs.push(P.cur.src);
  P.restoreAt = audio.currentTime || P.restoreAt;
  const left = (current().alts || []).filter((a) => S.byId(a.src)?.enabled && !P.failedSrcs.includes(a.src));
  if (left.length) {
    toast(`${P.cur.srcName} hat abgebrochen, wechsle zu ${S.byId(left[0].src).name}`);
    return load(P.index, true, { keepTime: true });
  }
  failed(current(), "keine Quelle konnte ihn abspielen");
});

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

// Länge in der Wiedergabeleiste: echte Audio-Länge, solange keine da ist die Angabe der Quelle
function showDuration() {
  const d = isFinite(audio.duration) && audio.duration > 0 && P.audioKey === current()?.key ? audio.duration : current()?.dur;
  $("tDur").textContent = $("fsDur").textContent = d ? fmt(d) : current()?.duration || "0:00";
}

// Fehlt einem Song die Länge (Quelle hat keine geliefert), sie aus dem Audio nachtragen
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

// Slider (Fortschritt + Lautstärke)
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

function setVolume(v, save = true) {
  audio.volume = v;
  audio.muted = v === 0;
  $("volFill").style.width = v * 100 + "%";
  $("bMute").innerHTML = icon(v === 0 ? "mute" : "vol");
  if (save) store.set("volume", v);
}
slider($("vol"), "vol", (v) => setVolume(v));
let lastVol = store.get("volume", 0.8) || 0.8;
$("bMute").onclick = () => {
  if (audio.volume > 0) {
    lastVol = audio.volume;
    setVolume(0);
  } else setVolume(lastVol || 0.8);
};

// Tastatur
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

// Medientasten / Sperrbildschirm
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
  P.queue = savedQ.queue;
  P.index = Math.min(Math.max(savedQ.index, 0), P.queue.length - 1);
  P.restoreAt = savedQ.time || 0;
  renderNow();
  paintSeek(0);
  $("tCur").textContent = fmt(P.restoreAt);
  showDuration();
}
renderQueue();
route();
// Manifeste der Quellen einmal pro Start frisch laden (z. B. neuer Kurzname); bei Änderung neu zeichnen
Promise.all(S.active().map(S.refreshManifest)).then((r) => {
  if (!r.some(Boolean)) return;
  pageCache.clear();
  if (!/^#\/sources/.test(location.hash)) route();
});
