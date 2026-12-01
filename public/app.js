// MuzicStream – Oberfläche und Player
// Alles Persönliche (Favoriten, Verlauf, Warteschlange) liegt nur in localStorage.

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

const lib = {
  songs: store.get("favSongs", []), // Songs
  saved: store.get("saved", []), // Alben, Playlists, Künstler
  history: store.get("history", []), // {item, at}
};
const saveLib = () => {
  store.set("favSongs", lib.songs);
  store.set("saved", lib.saved);
  store.set("history", lib.history);
};

// Nur die Felder speichern, die die Oberfläche braucht
const slim = (i) => ({
  type: i.type,
  videoId: i.videoId,
  browseId: i.browseId,
  playlistId: i.playlistId,
  title: i.title,
  subtitle: i.subtitle,
  label: i.label,
  artists: i.artists?.slice(0, 4),
  album: i.album,
  duration: i.duration,
  thumb: i.thumb,
  explicit: i.explicit,
});
const keyOf = (i) => i.videoId || i.browseId || i.playlistId;
const isFavSong = (id) => lib.songs.some((s) => s.videoId === id);
const isSaved = (id) => lib.saved.some((s) => keyOf(s) === id);

function toggleFavSong(item) {
  if (isFavSong(item.videoId)) {
    lib.songs = lib.songs.filter((s) => s.videoId !== item.videoId);
    toast("Aus der Bibliothek entfernt");
  } else {
    lib.songs.unshift(slim(item));
    toast("Zur Bibliothek hinzugefügt");
  }
  saveLib();
  syncFavs();
}
function toggleSaved(item) {
  const k = keyOf(item);
  if (isSaved(k)) {
    lib.saved = lib.saved.filter((s) => keyOf(s) !== k);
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

let toastTimer;
function toast(msg) {
  const t = $("toast");
  t.textContent = msg;
  t.classList.add("show");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => t.classList.remove("show"), 2600);
}

// Registry: jedes gerenderte Item bekommt eine Nummer, Klicks werden zentral verteilt
let REG = [];
const reg = (item) => REG.push(item) - 1;
// Listen (für "alles abspielen" ab einem Song)
let LISTS = [];
const regList = (items) => LISTS.push(items) - 1;

// ---------- API ----------
const apiCache = new Map();
async function api(path, { cache = true } = {}) {
  if (cache && apiCache.has(path)) return apiCache.get(path);
  const p = fetch("/api/" + path).then(async (r) => {
    const data = await r.json().catch(() => ({}));
    if (!r.ok) throw new Error(data.error || `Fehler ${r.status}`);
    return data;
  });
  if (cache) {
    apiCache.set(path, p);
    p.catch(() => apiCache.delete(path));
  }
  return p;
}

// ---------- Bausteine ----------
function sectionHead(title, more, strap) {
  const moreLink = more?.browseId ? `<a href="#/browse/${esc(more.browseId)}">mehr anzeigen</a>` : "";
  return `<div class="sh"><h2>${strap ? `<span class="strap">${esc(strap)}</span>` : ""}${esc(title)}</h2>${moreLink}</div>`;
}

// Cover-Karte. sm = Cover-Reihe (--cover-w), sonst „Weiterhören“-Größe (--cont-w)
function card(item, sm = true) {
  const r = reg(item);
  const round = item.type === "artist";
  const wide = item.type === "song" && item.thumb?.includes("i.ytimg.com");
  return `<div class="card ${sm ? "sm" : ""} ${round ? "round" : ""} ${wide ? "wide" : ""}" data-r="${r}" tabindex="0">
    <div class="cv">${img(item.thumb, "", item.title)}${item.type === "song" || item.type === "album" || item.type === "playlist" ? `<div class="pl"><i>${icon("play")}</i></div>` : ""}</div>
    <b class="ell">${item.explicit ? '<span class="ex">E</span>' : ""}${esc(item.title)}</b>
    <span class="ell">${esc([item.label && item.type !== "song" ? item.label : "", item.subtitle].filter(Boolean).join(" • "))}</span>
  </div>`;
}

function carousel(section, sm = true) {
  if (!section.items.length) return "";
  return `${sectionHead(section.title, section.more, section.strapline)}
  <div class="crow"><div class="scroller">${section.items.map((it) => card(it, sm)).join("")}</div>
  <div class="vbtns"><button data-scroll="1" title="Weiter">${icon("r")}</button><button data-scroll="-1" title="Zurück">${icon("l")}</button></div></div>`;
}

function ranked(section, n = 10) {
  const items = section.items.slice(0, n);
  return `${sectionHead(section.title, section.more)}
  <div class="crow"><div class="scroller ranked">${items
    .map((it, i) => {
      const r = reg(it);
      return `<div class="rcard ${it.type === "artist" ? "round" : ""}" data-r="${r}" tabindex="0"><div class="side"><span class="vt">${esc(it.title)}</span><span class="n">${pad2(i + 1)}</span></div><div class="cv">${img(it.thumb, "", it.title)}${it.type !== "artist" ? `<div class="pl"><i>${icon("play")}</i></div>` : ""}</div></div>`;
    })
    .join("")}</div>
  <div class="vbtns"><button data-scroll="1" title="Weiter">${icon("r")}</button><button data-scroll="-1" title="Zurück">${icon("l")}</button></div></div>`;
}

// Eine Song-Zeile im s.to-Listenstil
function row(item, { lead, list, pos, thumbs = false, tag = true, extra = false, queueIdx } = {}) {
  const r = reg(item);
  const playing = current()?.videoId === item.videoId && item.videoId;
  const tg = item.explicit ? '<span class="tg e">EXPLICIT</span>' : item.label === "Video" ? '<span class="tg">VIDEO</span>' : item.type !== "song" ? `<span class="tg">${esc((item.label || item.type).toUpperCase())}</span>` : '<span class="tg">SONG</span>';
  const fav = item.videoId ? `<button class="ic ${isFavSong(item.videoId) ? "on" : ""}" data-act="fav" title="Merken">${icon(isFavSong(item.videoId) ? "heart" : "heart-o")}</button>` : "";
  const acts =
    queueIdx != null
      ? `<span class="acts"><button class="ic" data-act="qremove" data-q="${queueIdx}" title="Entfernen">${icon("x")}</button></span>`
      : `<span class="acts">${item.videoId ? `<button class="ic hide-m" data-act="queue" title="Zur Warteschlange">${icon("add")}</button>` : ""}${fav}</span>`;
  return `<div class="row ${playing ? "playing" : ""} ${extra ? "extra" : ""}" data-r="${r}" ${list != null ? `data-l="${list}" data-p="${pos}"` : ""} ${queueIdx != null ? `data-qi="${queueIdx}"` : ""} tabindex="0">
    ${lead != null ? `<span class="time">${esc(lead)}</span>` : ""}
    ${thumbs ? img(item.thumb, "mini", item.title) : ""}
    <span class="ttl"><b>${esc(item.title)}</b><small>${esc(artistName(item))}</small></span>
    ${acts}
    <span class="len">${esc(item.duration || "")}</span>
    ${tag ? tg : ""}
  </div>`;
}

// Panel mit Liste (zweispaltig, mit "mehr anzeigen")
function listPanel(items, { cols = 2, limit = 12, leads, thumbs, tag = true, day } = {}) {
  if (!items.length) return "";
  const songs = items.filter((i) => i.videoId);
  const L = regList(songs);
  const collapsible = items.length > limit;
  const rows = items
    .map((it, i) => row(it, { lead: leads ? leads(it, i) : pad2(i + 1), list: it.videoId ? L : undefined, pos: songs.indexOf(it), thumbs, tag, extra: i >= limit }))
    .join("");
  return `<section class="panel ${collapsible ? "collapsed" : "flat"}">
    ${day ? `<div class="daylabel">${esc(day)}</div>` : ""}
    <div class="${cols === 2 ? "grid2" : "grid1"}">${rows}</div>
    ${collapsible ? moreBar(items.length - limit) : ""}
  </section>`;
}

const moreBar = (n) =>
  `<div class="fade"></div><div class="morebar"><button data-act="expand">mehr anzeigen <span>+${n}</span>${icon("down")}</button></div>`;

// „Top-Liste“ mit Rang, Cover und Trennlinien (Charts)
function topList(items, start = 1) {
  return `<div class="toplist">${items
    .map((it, i) => {
      const r = reg(it);
      return `<div class="titem ${it.type === "artist" ? "round" : ""}" data-r="${r}" tabindex="0"><span class="rk">${i + start}</span>${img(it.thumb, "", it.title)}<div class="tx"><b>${esc(it.title)}</b><small>${esc(it.subtitle || it.label || "")}</small></div></div>`;
    })
    .join("")}</div>`;
}

const skeleton = () =>
  `<div class="sk" style="height:300px;margin-top:6px;border-radius:20px"></div>
   <div class="sk" style="height:22px;width:320px;margin:26px 0 12px"></div>
   <div class="sk" style="height:220px"></div>
   <div class="sk" style="height:22px;width:180px;margin:34px 0 14px"></div>
   <div style="display:flex;gap:16px">${'<div class="sk" style="flex:1;aspect-ratio:1"></div>'.repeat(5)}</div>`;

const errorBox = (e) =>
  `<div class="err"><b>Das hat nicht geklappt</b><span>${esc(e.message)}</span><br><button class="cta" data-act="retry">Nochmal versuchen</button></div>`;

// ---------- Seiten ----------
let heroItems = [];
let heroIdx = 0;
let heroTimer;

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
  // aktives Vorschaubild in den sichtbaren Bereich schieben (ohne die Seite zu scrollen)
  const strip = document.querySelector(".thumbs");
  const on = document.querySelector(".thumb.on")?.parentElement;
  if (strip && on) strip.scrollTo({ left: on.offsetLeft - strip.firstElementChild.offsetLeft, behavior: "smooth" });
  // Fortschrittsbalken oben rechts neu starten
  const bar = document.querySelector(".hero-timer i");
  if (bar) {
    bar.classList.remove("run");
    void bar.offsetWidth;
    bar.classList.add("run");
  }
}

const HERO_MS = 9000;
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
  if (!lib.history.length)
    return `<section class="panel"><div class="empty"><b>Noch nichts gehört</b>Such oben nach einem Song oder starte eine Playlist.</div></section>`;
  const groups = historyGroups();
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

async function pageHome() {
  const data = await api("home");
  const secs = data.sections;
  const songSecs = secs.filter((s) => s.items.filter((i) => i.type === "song").length >= 4 && !s.chart);
  const heroSec = secs.find((s) => !s.chart && s.items.filter((i) => i.type !== "song" && i.thumb).length >= 3) || secs[0];
  heroItems = (heroSec?.items || []).filter((i) => i.thumb && i.type !== "artist").slice(0, 8);
  const chartSec = secs.find((s) => s.chart && s.items.length >= 5 && s.items.some((i) => i.type === "artist")) || secs.find((s) => s.chart && s.items.length >= 5);
  const playlistSec = secs.find((s) => s !== heroSec && s.items.filter((i) => i.type === "playlist").length >= 3);
  const used = new Set([heroSec, chartSec, playlistSec, ...songSecs]);
  const rest = secs.filter((s) => !used.has(s));
  // „Angesagt“: Songs, wenn YouTube welche liefert, sonst die Top-Künstler
  const trendFromSongs = !!songSecs.length;
  const trendSongs = trendFromSongs ? songSecs[0].items.filter((i) => i.type === "song").slice(0, 10) : chartSec?.items.slice(0, 10) || [];
  const topItems = chartSec ? (trendFromSongs ? chartSec.items.slice(0, 20) : chartSec.items.slice(10, 30)) : [];

  // Tabs: Song-Sektionen der Startseite + Verlauf
  const tabs = [...songSecs.map((s) => ({ title: s.title, html: () => listPanel(s.items.filter((i) => i.type === "song")) })), { title: "Zuletzt gehört", html: () => historyPanel() }];
  const firstTab = 0;

  // „Weiterhören“: zuletzt gehörte Songs als Cover-Karten (ohne Doppelte)
  const seen = new Set();
  const recent = lib.history.map((h) => h.item).filter((t) => t.videoId && !seen.has(t.videoId) && seen.add(t.videoId)).slice(0, 20);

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
    <section class="block">
      <div class="tabs" id="homeTabs">${tabs.map((t, i) => `<button class="${i === firstTab ? "on" : ""}" data-tab="${i}">${esc(t.title)}</button>`).join("")}</div>
      <div id="tabBody">${tabs[firstTab].html()}</div>
    </section>
    ${trendSongs.length ? ranked({ title: "Angesagt", items: trendSongs, more: trendFromSongs ? songSecs[0]?.more : chartSec?.more }) : ""}
    ${recent.length ? carousel({ title: "Weiterhören", items: recent, more: { browseId: null } }, false).replace("</h2>", '</h2><a href="#/library/history">Verlauf</a>') : ""}
    ${rest.slice(0, 2).map((s) => carousel(s)).join("")}
    <div class="cols">
      <div>
        ${
          playlistSec
            ? `<h4 class="colhead">${esc(playlistSec.title)}</h4>${playlistSec.items
                .filter((i) => i.type === "playlist")
                .slice(0, 4)
                .map((p) => `<div class="coll" data-r="${reg(p)}">${img(p.thumb)}<b>${esc(p.title)}</b><span class="ell">${esc(p.subtitle)}</span></div>`)
                .join("")}`
            : ""
        }
      </div>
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
    </div>
    ${topItems.length ? `${sectionHead("Charts: " + chartSec.title, { browseId: "FEmusic_charts" })}${topList(topItems, trendFromSongs ? 1 : 11)}` : ""}
    ${rest.slice(2).map((s) => carousel(s)).join("")}`;

  $("homeTabs").onclick = (e) => {
    const b = e.target.closest("[data-tab]");
    if (!b) return;
    $("homeTabs").querySelectorAll("button").forEach((x) => x.classList.toggle("on", x === b));
    $("tabBody").innerHTML = tabs[+b.dataset.tab].html();
  };
  setHero(0);
  startHeroTimer();
}

function topCard(item) {
  const r = reg(item);
  return `<div class="topcard ${item.type === "artist" ? "round" : ""}" data-r="${r}" tabindex="0">
    ${img(item.thumb, "", item.title)}
    <b>${esc(item.title)}</b>
    <span class="ell">${esc(item.subtitle)}</span>
    <span class="lbl">${esc(item.label || item.type)}</span>
    ${item.type === "song" || item.type === "album" || item.type === "playlist" ? `<span class="pbtn">${icon("play")}</span>` : ""}
  </div>`;
}

async function pageSearch(q) {
  $("q").value = q;
  const data = await api("search?q=" + encodeURIComponent(q));
  if (!data.sections.length) {
    view.innerHTML = `<div class="sh"><h2>Suche: ${esc(q)}</h2></div><section class="panel"><div class="empty"><b>Keine Treffer</b>Versuch es mit einem anderen Begriff.</div></section>`;
    return;
  }
  const top = data.sections.find((s) => s.layout === "top");
  const songs = data.sections.find((s) => s.title === "Songs");
  let html = `<div class="sh"><h2>Suche: ${esc(q)}</h2></div>`;
  if (top) {
    const [first, ...more] = top.items;
    const sideSongs = [...more.filter((i) => i.type === "song"), ...(songs?.items || [])].slice(0, 5);
    html += `<div class="topres">${topCard(first)}${listPanel(sideSongs, { cols: 1, thumbs: true, limit: 5 })}</div>`;
    if (songs) songs.items = songs.items.filter((i) => !sideSongs.includes(i));
  }
  for (const s of data.sections) {
    if (s.layout === "top") continue;
    if (s.layout === "list") {
      if (!s.items.length) continue;
      html += sectionHead(s.title) + listPanel(s.items, { thumbs: true, limit: 8 });
    } else html += carousel(s);
  }
  view.innerHTML = html;
}

async function pageBrowse(id) {
  const data = await api("browse?id=" + encodeURIComponent(id));
  const h = data.header;
  const lists = data.sections.filter((s) => s.layout === "list" || s.layout === "loose");
  const tracks = lists.flatMap((s) => s.items).filter((i) => i.videoId);
  const isArtist = id.startsWith("UC");
  const subj = { type: isArtist ? "artist" : id.startsWith("MPRE") ? "album" : "playlist", browseId: id, title: h?.title, subtitle: h?.strapline || h?.subtitle, thumb: h?.thumb, label: isArtist ? "Künstler" : id.startsWith("MPRE") ? "Album" : "Playlist" };
  let html = "";
  const pageTitles = { FEmusic_charts: "Charts", FEmusic_new_releases: "Neuheiten" };
  if (!h && pageTitles[id]) html += `<div class="sh" style="margin-top:14px"><h2>${pageTitles[id]}</h2></div>`;
  if (h) {
    const L = regList(tracks);
    html += `<section class="detail ${isArtist ? "artist" : ""}">
      ${h.thumb ? `<img class="bgimg" src="${esc(h.thumb)}" alt="" referrerpolicy="no-referrer">` : ""}
      ${img(h.thumb, "big", h.title)}
      <div class="info">
        <span class="hb">${esc(subj.label)}</span>
        <h1>${esc(h.title)}</h1>
        ${h.artists?.length ? `<div class="by">${h.artists.map((a) => `<a href="#/browse/${esc(a.browseId)}">${esc(a.name)}</a>`).join(", ")}</div>` : h.strapline ? `<div class="by">${esc(h.strapline)}</div>` : ""}
        ${h.subtitle ? `<div class="meta">${esc(h.subtitle)}</div>` : ""}
        ${h.description ? `<div class="desc" data-act="desc">${esc(h.description)}</div>` : ""}
        <div class="btns">
          ${tracks.length ? `<button class="cta" data-act="playall" data-l="${L}">${icon("play")}${isArtist ? "Top-Songs abspielen" : "Abspielen"}</button><button class="cta ghost" data-act="shuffleall" data-l="${L}">${icon("shuffle")}Zufällig</button>` : ""}
          ${h.title ? `<button class="cta ghost ${isSaved(id) ? "on" : ""}" data-act="save" data-r="${reg(subj)}">${icon(isSaved(id) ? "heart" : "heart-o")}${isSaved(id) ? "Gespeichert" : "Speichern"}</button>` : ""}
        </div>
      </div>
    </section>`;
  }
  for (const s of data.sections) {
    if (s.layout === "list" || s.layout === "loose") {
      const isAlbum = id.startsWith("MPRE");
      html += (s.title ? sectionHead(s.title, s.more) : `<div style="height:22px"></div>`) + listPanel(s.items, { cols: isAlbum || s.items.length <= 6 ? 1 : 2, thumbs: !isAlbum, leads: isAlbum ? (it, i) => it.index || pad2(i + 1) : undefined, limit: isAlbum ? 100 : 20 });
    } else if (s.layout === "grid" || s.layout === "carousel") html += carousel(s);
  }
  if (!html) html = `<section class="panel"><div class="empty"><b>Hier gibt es nichts</b>Diese Seite ist leer.</div></section>`;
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
      : `<section class="panel"><div class="empty"><b>Noch keine Lieblingssongs</b>Klick bei einem Song auf das Herz, dann landet er hier. Gespeichert wird nur in diesem Browser.</div></section>`;
  else if (tab === "saved" || tab === "artists") {
    const items = lib.saved.filter((s) => (tab === "artists" ? s.type === "artist" : s.type !== "artist"));
    body = items.length
      ? `<div class="libgrid">${items.map((it) => card(it)).join("")}</div>`
      : `<section class="panel"><div class="empty"><b>Noch nichts gespeichert</b>Auf Album-, Playlist- und Künstlerseiten gibt es den Button „Speichern“.</div></section>`;
  } else body = historyPanel(500) + (lib.history.length ? `<div style="text-align:center;margin-top:14px"><button class="cta ghost" data-act="clearhistory">Verlauf löschen</button></div>` : "");
  view.innerHTML = `<section class="block"><div class="tabs">${tabs.map(([k, t]) => `<button class="${k === tab ? "on" : ""}" onclick="location.hash='#/library/${k}'">${esc(t)}</button>`).join("")}</div>${body}</section>`;
}

// ---------- Router ----------
let routeToken = 0;
async function route() {
  const hash = decodeURIComponent(location.hash.slice(1) || "/");
  const [, page = "", ...rest] = hash.split("/");
  const arg = rest.join("/");
  const token = ++routeToken;
  REG = [];
  LISTS = [];
  clearInterval(heroTimer);
  document.querySelectorAll("[data-nav]").forEach((a) => a.classList.remove("active"));
  const nav = page === "" ? "home" : page === "library" ? "library" : arg === "FEmusic_charts" ? "charts" : arg === "FEmusic_new_releases" ? "new" : null;
  if (nav) document.querySelectorAll(`[data-nav="${nav}"]`).forEach((a) => a.classList.add("active"));
  if (page !== "search") closeSearch(false);
  toggleMenu(false);
  toggleApps(false);

  window.scrollTo(0, 0);
  if (page === "library") {
    document.title = "Bibliothek – MuzicStream";
    return pageLibrary(arg || "songs");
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

// ---------- Klicks ----------
function openItem(item, el) {
  if (!item) return;
  if (item.type === "song") {
    const l = el?.dataset.l;
    if (l != null && LISTS[l]) return playList(LISTS[l], +el.dataset.p);
    return playRadio(item);
  }
  const id = item.browseId || item.playlistId;
  if (id) location.hash = "#/browse/" + id;
}

document.addEventListener("click", (e) => {
  const actEl = e.target.closest("[data-act]");
  const itemEl = e.target.closest("[data-r]");
  const item = itemEl ? REG[+itemEl.dataset.r] : null;

  if (actEl) {
    const act = actEl.dataset.act;
    e.stopPropagation();
    switch (act) {
      case "fav":
        return item && (toggleFavSong(item), (actEl.innerHTML = icon(isFavSong(item.videoId) ? "heart" : "heart-o")), actEl.classList.toggle("on", isFavSong(item.videoId)));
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
        const on = isSaved(keyOf(item));
        actEl.classList.toggle("on", on);
        actEl.innerHTML = icon(on ? "heart" : "heart-o") + (on ? "Gespeichert" : "Speichern");
        return;
      }
      case "desc":
        return actEl.classList.toggle("open");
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

  if (itemEl && itemEl.closest("#qList")) return jumpTo(+itemEl.dataset.qi);
  if (item) openItem(item, itemEl);
});
document.addEventListener("keydown", (e) => {
  if (e.key === "Enter" && e.target.matches?.("[data-r]")) e.target.click();
});

// ---------- Suche ----------
const nav = $("nav");
const q = $("q");
const sug = $("suggest");
let sugSel = -1;
let sugTimer;

function openSearch() {
  nav.classList.add("searching");
  q.focus();
  q.select();
}
function closeSearch(blur = true) {
  nav.classList.remove("searching");
  sug.classList.remove("open");
  if (blur) q.blur();
}
$("searchBtn").onclick = openSearch;

// Mobil-Menü (unter 992 px)
function toggleMenu(force) {
  const open = force ?? !$("mnav").classList.contains("open");
  $("mnav").classList.toggle("open", open);
  $("menuBtn").setAttribute("aria-expanded", open);
}
$("menuBtn").onclick = () => toggleMenu();

// Raster-Menü (TV-Serien, Filme, Animes)
function toggleApps(force) {
  const open = force ?? !$("appsMenu").classList.contains("open");
  $("appsMenu").classList.toggle("open", open);
  $("appsBtn").setAttribute("aria-expanded", open);
}
$("appsBtn").onclick = (e) => {
  e.stopPropagation();
  toggleApps();
};
document.addEventListener("click", (e) => {
  if (!e.target.closest("#appsMenu")) toggleApps(false);
});
document.addEventListener("keydown", (e) => e.key === "Escape" && toggleApps(false));
$("searchClose").onclick = () => closeSearch();
$("searchForm").onsubmit = (e) => {
  e.preventDefault();
  const sel = sug.querySelector(".sel");
  const term = (sel ? sel.dataset.s : q.value).trim();
  if (!term) return;
  sug.classList.remove("open");
  q.blur();
  location.hash = "#/search/" + encodeURIComponent(term);
};
q.addEventListener("input", () => {
  clearTimeout(sugTimer);
  sugSel = -1;
  const term = q.value.trim();
  if (!term) return sug.classList.remove("open");
  sugTimer = setTimeout(async () => {
    try {
      const { suggestions } = await api("suggest?q=" + encodeURIComponent(term));
      if (q.value.trim() !== term) return;
      sug.innerHTML = suggestions.map((s) => `<button type="button" data-s="${esc(s)}">${icon("search")}<span class="ell">${esc(s)}</span></button>`).join("");
      sug.classList.toggle("open", suggestions.length > 0);
    } catch {}
  }, 180);
});
q.addEventListener("keydown", (e) => {
  const btns = [...sug.querySelectorAll("button")];
  if (e.key === "Escape") return closeSearch();
  if (!btns.length || !sug.classList.contains("open")) return;
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    sugSel += e.key === "ArrowDown" ? 1 : -1;
    if (sugSel >= btns.length) sugSel = -1;
    if (sugSel < -1) sugSel = btns.length - 1;
    btns.forEach((b, i) => b.classList.toggle("sel", i === sugSel));
  }
});
sug.addEventListener("mousedown", (e) => {
  const b = e.target.closest("[data-s]");
  if (!b) return;
  e.preventDefault();
  q.value = b.dataset.s;
  sug.classList.remove("open");
  location.hash = "#/search/" + encodeURIComponent(b.dataset.s);
  q.blur();
});
q.addEventListener("blur", () => setTimeout(() => sug.classList.remove("open"), 120));

// ---------- Player ----------
const P = {
  queue: [],
  index: -1,
  shuffle: store.get("shuffle", false),
  repeat: store.get("repeat", "off"), // off | all | one
  radioFor: null, // videoId, für den gerade Radio nachgeladen wird
  errors: 0,
  restoreAt: 0,
};
const current = () => P.queue[P.index];

function persistQueue() {
  store.set("queue", { queue: P.queue.slice(0, 300).map(slim), index: P.index, time: audio.currentTime || 0 });
}

function load(i, autoplay = true, { retry = false } = {}) {
  if (i < 0 || i >= P.queue.length) return;
  P.index = i;
  const t = current();
  if (!retry) P.retried = false;
  // Der Server holt die Audio-URL per yt-dlp; ?r= erzwingt beim Retry eine neue Anfrage
  audio.src = "/api/stream?id=" + encodeURIComponent(t.videoId) + (retry ? "&r=" + Date.now() : "");
  $("bPlay").classList.add("loading");
  if (autoplay) {
    audio.play().catch(() => {});
    if (!retry) {
      lib.history = [{ item: slim(t), at: Date.now() }, ...lib.history.filter((h, k) => k > 0 || h.item.videoId !== t.videoId)].slice(0, 500);
      saveLib();
    }
  }
  renderNow();
  renderQueue();
  markPlaying();
  persistQueue();
  maybeExtend();
  setTimeout(prefetchNext, 4000);
}

// Lässt den Server die Stream-URL des nächsten Songs schon holen
const prefetched = new Set();
function prefetchNext() {
  if (P.shuffle) return;
  const n = P.queue[P.index + 1];
  if (!n?.videoId || prefetched.has(n.videoId)) return;
  prefetched.add(n.videoId);
  fetch("/api/prefetch?id=" + encodeURIComponent(n.videoId)).catch(() => {});
}

function failed(t) {
  $("bPlay").classList.remove("loading");
  P.errors++;
  toast(`„${t.title}“ konnte nicht geladen werden`);
  if (P.errors < 3) setTimeout(next, 1200);
  else toast("Mehrere Songs hintereinander fehlgeschlagen");
}

function playList(items, start = 0) {
  if (!items?.length) return;
  P.queue = items.map(slim);
  P.radioFor = null;
  load(Math.max(0, start));
}

async function playRadio(item) {
  P.queue = [slim(item)];
  P.radioFor = null;
  load(0);
  extendWithRadio(item.videoId, true);
}

async function extendWithRadio(videoId, replaceRest = false) {
  if (P.radioFor === videoId) return;
  P.radioFor = videoId;
  try {
    const { items } = await api("next?id=" + encodeURIComponent(videoId));
    const have = new Set(P.queue.map((t) => t.videoId));
    const add = items.filter((t) => !have.has(t.videoId)).map(slim);
    if (replaceRest) P.queue = [...P.queue.slice(0, P.index + 1), ...add];
    else P.queue.push(...add);
    renderQueue();
    persistQueue();
    prefetchNext();
  } catch (e) {
    P.radioFor = null;
  }
}

// Autoplay: kurz vor Ende der Warteschlange ähnliche Songs anhängen
function maybeExtend() {
  if (P.repeat !== "off") return;
  if (P.queue.length - P.index <= 2 && current()) extendWithRadio(current().videoId);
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
  if (!audio.getAttribute("src")) {
    load(P.index, true);
    return;
  }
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

// ---------- Player-Anzeige ----------
function renderNow() {
  const t = current();
  $("pTitle").textContent = t ? t.title : "Nichts läuft";
  $("pArtist").innerHTML = t
    ? t.artists?.length
      ? t.artists.map((a) => `<a href="#/browse/${esc(a.browseId)}">${esc(a.name)}</a>`).join(", ")
      : esc(artistName(t))
    : "Such dir einen Song aus";
  $("pArt").style.backgroundImage = t?.thumb ? `url("${t.thumb}")` : "";
  syncFavs();
  if (t && "mediaSession" in navigator) {
    navigator.mediaSession.metadata = new MediaMetadata({
      title: t.title,
      artist: artistName(t),
      album: t.album?.name || "",
      artwork: t.thumb ? [{ src: t.thumb, sizes: "544x544" }] : [],
    });
  }
  document.title = t && !audio.paused ? `${t.title} · ${artistName(t)}` : document.title;
}

function syncFavs() {
  const t = current();
  const on = t && isFavSong(t.videoId);
  $("pFav").classList.toggle("on", !!on);
  $("pFav").innerHTML = icon(on ? "heart" : "heart-o");
}

function markPlaying() {
  const id = current()?.videoId;
  document.querySelectorAll("#view .row[data-r]").forEach((r) => r.classList.toggle("playing", REG[+r.dataset.r]?.videoId === id));
}

function renderQueue() {
  const list = $("qList");
  if (!P.queue.length) {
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
  list.querySelectorAll(".row").forEach((el) => {
    const qi = +el.dataset.qi;
    el.classList.toggle("playing", qi === P.index);
    if (qi === P.index) el.querySelector(".acts").remove();
  });
}

function toggleQueue(force) {
  const q = $("queue");
  const open = force ?? !q.classList.contains("open");
  q.classList.toggle("open", open);
  q.setAttribute("aria-hidden", !open);
  $("bQueue").classList.toggle("on", open);
  if (open) {
    renderQueue();
    q.querySelector(".row.playing")?.scrollIntoView({ block: "center" });
  }
}

function syncModes() {
  $("bShuffle").classList.toggle("on", P.shuffle);
  $("bRepeat").classList.toggle("on", P.repeat !== "off");
  $("bRepeat").classList.toggle("one", P.repeat === "one");
  $("bRepeat").title = { off: "Wiederholen: aus", all: "Alle wiederholen", one: "Einen Song wiederholen" }[P.repeat];
  audio.loop = P.repeat === "one";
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
$("pArt").onclick = () => toggleQueue();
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
  $("bPlay").innerHTML = icon(audio.paused ? "play" : "pause");
  if ("mediaSession" in navigator) navigator.mediaSession.playbackState = audio.paused ? "paused" : "playing";
};
audio.addEventListener("play", setPlayIcon);
audio.addEventListener("pause", () => {
  setPlayIcon();
  persistQueue();
});
audio.addEventListener("playing", () => {
  $("bPlay").classList.remove("loading");
  P.errors = 0;
  renderNow();
});
audio.addEventListener("waiting", () => $("bPlay").classList.add("loading"));
audio.addEventListener("canplay", () => {
  $("bPlay").classList.remove("loading");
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
audio.addEventListener("error", () => {
  if (!audio.getAttribute("src") || !current()) return;
  // Einmal neu versuchen (z. B. Verbindung kurz weg), dann aufgeben
  if (!P.retried) {
    P.retried = true;
    P.restoreAt = audio.currentTime || P.restoreAt;
    load(P.index, true, { retry: true });
    return;
  }
  failed(current());
});

let lastSave = 0;
audio.addEventListener("timeupdate", () => {
  if (dragging !== "seek") paintSeek(audio.currentTime);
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
  if (audio.buffered.length && audio.duration) $("buf").style.width = (audio.buffered.end(audio.buffered.length - 1) / audio.duration) * 100 + "%";
});
audio.addEventListener("durationchange", () => ($("tDur").textContent = fmt(audio.duration)));

function paintSeek(t) {
  const d = audio.duration || 0;
  const pct = d ? (t / d) * 100 : 0;
  $("seekFill").style.width = pct + "%";
  $("mFill").style.width = pct + "%";
  $("tCur").textContent = fmt(t);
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
const saved = store.get("queue", null);
if (saved?.queue?.length) {
  P.queue = saved.queue;
  P.index = Math.min(Math.max(saved.index, 0), P.queue.length - 1);
  P.restoreAt = saved.time || 0;
  renderNow();
  paintSeek(0);
  $("tCur").textContent = fmt(P.restoreAt);
  $("tDur").textContent = current()?.duration || "0:00";
}
renderQueue();
route();
