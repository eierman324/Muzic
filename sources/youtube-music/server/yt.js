// YouTube-Music-InnerTube-Client und Parser (Startseite, Suche, Alben, Künstler, Radio).
// Die Audio-URLs kommen nicht von hier, sondern von yt-dlp (siehe ytdlp.js).

const HL = "de";
const GL = "DE";
const WEB_UA =
  "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

const WEB_REMIX = { clientName: "WEB_REMIX", clientVersion: "1.20241127.01.00", hl: HL, gl: GL };

export class YtError extends Error {
  constructor(message, status = 502) {
    super(message);
    this.status = status;
  }
}

async function music(endpoint, body) {
  const res = await fetch(`https://music.youtube.com/youtubei/v1/${endpoint}?prettyPrint=false`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      "User-Agent": WEB_UA,
      Origin: "https://music.youtube.com",
      Referer: "https://music.youtube.com/",
    },
    body: JSON.stringify({ context: { client: WEB_REMIX }, ...body }),
  });
  if (!res.ok) throw new YtError(`YouTube Music antwortet mit ${res.status}`);
  return res.json();
}

// ---------- Hilfsfunktionen ----------

const txt = (t) => (t?.runs ? t.runs.map((r) => r.text).join("") : t?.simpleText ?? "");

function bigThumb(url) {
  if (!url) return null;
  if (url.startsWith("//")) url = "https:" + url;
  // lh3/yt3-Bilder lassen sich über den Größen-Suffix hochskalieren
  if (/googleusercontent\.com|ggpht\.com/.test(url)) return url.replace(/=w\d+-h\d+.*$/, "=w544-h544-l90-rj");
  return url;
}

function thumbOf(o) {
  const list =
    o?.musicThumbnailRenderer?.thumbnail?.thumbnails ||
    o?.croppedSquareThumbnailRenderer?.thumbnail?.thumbnails ||
    o?.thumbnail?.thumbnails ||
    o?.thumbnails;
  return list?.length ? bigThumb(list[list.length - 1].url) : null;
}

function nav(ep) {
  if (!ep) return {};
  if (ep.watchEndpoint) return { videoId: ep.watchEndpoint.videoId, playlistId: ep.watchEndpoint.playlistId };
  if (ep.watchPlaylistEndpoint) return { playlistId: ep.watchPlaylistEndpoint.playlistId };
  if (ep.browseEndpoint) {
    const pt = ep.browseEndpoint.browseEndpointContextSupportedConfigs?.browseEndpointContextMusicConfig?.pageType || "";
    return { browseId: ep.browseEndpoint.browseId, kind: pt.replace("MUSIC_PAGE_TYPE_", "").toLowerCase() };
  }
  return {};
}

const LABELS = new Set(["Song", "Titel", "Video", "Album", "Single", "EP", "Künstler", "Artist", "Playlist", "Episode", "Podcast", "Profil"]);
const isDuration = (s) => /^\d{1,2}(:\d{2}){1,2}$/.test(s);

const explicit = (r) =>
  (r.badges || r.subtitleBadges || []).some((b) => b.musicInlineBadgeRenderer?.icon?.iconType === "MUSIC_EXPLICIT_BADGE");

function artistsFrom(runs = []) {
  return runs
    .filter((r) => nav(r.navigationEndpoint).kind === "artist")
    .map((r) => ({ name: r.text, browseId: r.navigationEndpoint.browseEndpoint.browseId }));
}

function finish(item) {
  if (item.videoId) item.type = "song";
  else if (item.browseId) item.type = item.kind || "browse";
  else if (item.playlistId) item.type = "playlist";
  else return null;
  delete item.kind;
  if (!item.title) return null;
  return item;
}

// ---------- Item-Parser ----------

function twoRow(r) {
  const n = nav(r.navigationEndpoint);
  const subRuns = r.subtitle?.runs || [];
  const parts = txt(r.subtitle).split(" • ").filter(Boolean);
  const label = LABELS.has(parts[0]) ? parts.shift() : undefined;
  return finish({
    ...n,
    title: txt(r.title),
    subtitle: parts.join(" • "),
    label,
    artists: artistsFrom(subRuns),
    thumb: thumbOf(r.thumbnailRenderer),
    explicit: explicit(r),
  });
}

function responsive(r) {
  const cols = (r.flexColumns || []).map((c) => c.musicResponsiveListItemFlexColumnRenderer?.text);
  const titleRun = cols[0]?.runs?.[0];
  const videoId =
    r.playlistItemData?.videoId ||
    titleRun?.navigationEndpoint?.watchEndpoint?.videoId ||
    r.overlay?.musicItemThumbnailOverlayRenderer?.content?.musicPlayButtonRenderer?.playNavigationEndpoint?.watchEndpoint?.videoId;
  const n = videoId ? { videoId } : nav(r.navigationEndpoint);
  const subRuns = cols.slice(1).flatMap((c) => c?.runs || []);
  let parts = cols
    .slice(1)
    .map(txt)
    .filter(Boolean)
    .join(" • ")
    .split(" • ")
    .filter(Boolean);
  const label = LABELS.has(parts[0]) ? parts.shift() : undefined;
  let duration = txt(r.fixedColumns?.[0]?.musicResponsiveListItemFixedColumnRenderer?.text);
  const durIdx = parts.findIndex(isDuration);
  if (durIdx >= 0) {
    duration ||= parts[durIdx];
    parts.splice(durIdx, 1);
  }
  // Wiedergaben-/Hörerzahlen aus dem Untertitel entfernen
  parts = parts.filter((p) => !/(Aufrufe|Wiedergaben|Hörer|views|plays)/i.test(p));
  return finish({
    ...n,
    title: txt(cols[0]),
    subtitle: parts.join(" • "),
    label,
    artists: artistsFrom(subRuns),
    album: subRuns.filter((x) => nav(x.navigationEndpoint).kind === "album").map((x) => ({ name: x.text, browseId: x.navigationEndpoint.browseEndpoint.browseId }))[0],
    duration: duration || undefined,
    index: txt(r.index) || undefined,
    thumb: thumbOf(r.thumbnail),
    explicit: explicit(r),
  });
}

function cardShelf(r) {
  const n = nav(r.title?.runs?.[0]?.navigationEndpoint || r.onTap);
  const parts = txt(r.subtitle).split(" • ").filter(Boolean);
  const label = LABELS.has(parts[0]) ? parts.shift() : undefined;
  return finish({
    ...n,
    title: txt(r.title),
    subtitle: parts.filter((p) => !isDuration(p)).join(" • "),
    duration: parts.find(isDuration),
    label,
    artists: artistsFrom(r.subtitle?.runs),
    thumb: thumbOf(r.thumbnail),
    explicit: explicit(r),
  });
}

function itemOf(c) {
  if (c.musicTwoRowItemRenderer) return twoRow(c.musicTwoRowItemRenderer);
  if (c.musicResponsiveListItemRenderer) return responsive(c.musicResponsiveListItemRenderer);
  return null;
}

// ---------- Sektionen finden ----------

function sectionsOf(root) {
  const out = [];
  const walk = (o) => {
    if (!o || typeof o !== "object") return;
    if (Array.isArray(o)) return o.forEach(walk);
    for (const [k, v] of Object.entries(o)) {
      if (k === "musicCarouselShelfRenderer") {
        const h = v.header?.musicCarouselShelfBasicHeaderRenderer;
        out.push({ title: txt(h?.title), strapline: txt(h?.strapline) || undefined, more: nav(h?.moreContentButton?.buttonRenderer?.navigationEndpoint || h?.title?.runs?.[0]?.navigationEndpoint), layout: "carousel", items: (v.contents || []).map(itemOf).filter(Boolean) });
      } else if (k === "musicShelfRenderer") {
        out.push({ title: txt(v.title), more: nav(v.bottomEndpoint), layout: "list", items: (v.contents || []).map(itemOf).filter(Boolean) });
      } else if (k === "musicPlaylistShelfRenderer") {
        out.push({ title: "", layout: "list", items: (v.contents || []).map(itemOf).filter(Boolean) });
      } else if (k === "gridRenderer") {
        out.push({ title: txt(v.header?.gridHeaderRenderer?.title), layout: "grid", items: (v.items || []).map(itemOf).filter(Boolean) });
      } else if (k === "musicCardShelfRenderer") {
        const top = cardShelf(v);
        const rest = (v.contents || []).map(itemOf).filter(Boolean);
        out.push({ title: "Top-Ergebnis", layout: "top", items: top ? [top, ...rest] : rest });
      } else if (k === "itemSectionRenderer" && (v.contents || []).some((c) => c.musicResponsiveListItemRenderer || c.musicTwoRowItemRenderer)) {
        // Neueres Suchlayout: lose Treffer ohne Shelf-Überschrift
        const items = v.contents.map(itemOf).filter(Boolean);
        const last = out[out.length - 1];
        if (last?.layout === "loose") last.items.push(...items);
        else out.push({ title: "Ergebnisse", layout: "loose", items });
        walk(v.contents.filter((c) => !c.musicResponsiveListItemRenderer && !c.musicTwoRowItemRenderer));
      } else if (k === "musicImmersiveHeaderRenderer" || k === "musicResponsiveHeaderRenderer" || k === "musicDetailHeaderRenderer" || k === "musicVisualHeaderRenderer") {
        continue; // Header werden separat gelesen
      } else {
        walk(v);
      }
    }
  };
  walk(root);
  return out.filter((s) => s.items.length);
}

function headerOf(root) {
  let found = null;
  const walk = (o) => {
    if (found || !o || typeof o !== "object") return;
    if (Array.isArray(o)) return o.forEach(walk);
    for (const k of ["musicResponsiveHeaderRenderer", "musicImmersiveHeaderRenderer", "musicDetailHeaderRenderer", "musicVisualHeaderRenderer", "musicEditablePlaylistDetailHeaderRenderer"]) {
      if (o[k]) {
        const h = o[k].header?.musicResponsiveHeaderRenderer || o[k];
        found = {
          title: txt(h.title),
          subtitle: [txt(h.subtitle), txt(h.secondSubtitle)].filter(Boolean).join(" • "),
          strapline: txt(h.straplineTextOne) || undefined,
          artists: artistsFrom(h.straplineTextOne?.runs),
          description: txt(h.description?.musicDescriptionShelfRenderer?.description) || txt(h.description) || undefined,
          thumb: thumbOf(h.thumbnail) || thumbOf(h.foregroundThumbnail),
        };
        return;
      }
    }
    Object.values(o).forEach(walk);
  };
  walk(root);
  return found;
}

// ---------- Öffentliche Funktionen ----------

export async function home() {
  const [h, charts] = await Promise.all([
    music("browse", { browseId: "FEmusic_home" }),
    music("browse", { browseId: "FEmusic_charts", formData: { selectedValues: [GL] } }).catch(() => null),
  ]);
  return { sections: [...sectionsOf(h), ...(charts ? sectionsOf(charts).map((s) => ({ ...s, chart: true })) : [])] };
}

// Gefilterte Suchen (nur Songs / nur Videos). Nur diese Antworten enthalten Länge und Album;
// die allgemeine Suche lässt beides bei normalen Treffern inzwischen weg.
const FILTER = { songs: "EgWKAQIIAWoKEAkQBRAKEAMQBA==", videos: "EgWKAQIQAWoKEAkQChAFEAMQBA==" };

export async function search(query) {
  if (!query?.trim()) throw new YtError("Suchbegriff fehlt", 400);
  const q = query.trim();
  const filtered = (params) =>
    music("search", { query: q, params })
      .then((r) => sectionsOf(r).flatMap((s) => s.items).filter((i) => i.type === "song" && i.videoId))
      .catch(() => null);
  const [r, songs, videos] = await Promise.all([music("search", { query: q }), filtered(FILTER.songs), filtered(FILTER.videos)]);

  // Länge und Album aus den gefilterten Treffern übernehmen
  const extra = new Map([...(videos || []), ...(songs || [])].map((i) => [i.videoId, i]));
  const enrich = (i) => {
    const e = i.videoId && extra.get(i.videoId);
    if (e) {
      i.duration ||= e.duration;
      i.album ||= e.album;
    }
    return i;
  };

  // Treffer nach Typ gruppieren (YouTube liefert sie je nach Layout gemischt)
  const groups = [
    ["Songs", (i) => i.type === "song" && i.label !== "Video"],
    ["Künstler", (i) => i.type === "artist"],
    ["Alben", (i) => i.type === "album"],
    ["Playlists", (i) => i.type === "playlist"],
    ["Videos", (i) => i.type === "song" && i.label === "Video"],
  ];
  const sections = [];
  const seen = new Set();
  const key = (i) => i.videoId || i.browseId || i.playlistId;
  const all = sectionsOf(r);
  for (const s of all) {
    if (s.layout === "top") {
      s.items.forEach((i) => (enrich(i), seen.add(key(i))));
      sections.push(s);
    }
  }
  const restSeen = new Set(seen);
  const rest = all.filter((s) => s.layout !== "top").flatMap((s) => s.items).filter((i) => !restSeen.has(key(i)) && restSeen.add(key(i)));
  // Songs/Videos aus den gefilterten Suchen; nur das Top-Ergebnis und schon gezeigte Treffer auslassen
  const fresh = (list, label) => (list || []).filter((i) => !seen.has(i.videoId) && seen.add(i.videoId)).map((i) => ({ ...i, label }));
  for (const [title, test] of groups) {
    let items;
    if (title === "Songs" && songs?.length) items = fresh(songs, "Titel");
    else if (title === "Videos" && videos?.length) items = fresh(videos, "Video");
    else items = rest.filter(test).map(enrich);
    if (items.length) sections.push({ title, layout: title === "Songs" || title === "Videos" ? "list" : "carousel", items });
  }
  return { query, sections };
}

export async function suggest(query) {
  if (!query?.trim()) return { suggestions: [] };
  const r = await music("music/get_search_suggestions", { input: query });
  const out = [];
  const walk = (o) => {
    if (!o || typeof o !== "object") return;
    if (Array.isArray(o)) return o.forEach(walk);
    if (o.searchSuggestionRenderer) out.push(txt(o.searchSuggestionRenderer.suggestion));
    else Object.values(o).forEach(walk);
  };
  walk(r);
  return { suggestions: out.slice(0, 8) };
}

export async function browse(browseId) {
  if (!/^[\w-]{2,80}$/.test(browseId || "")) throw new YtError("Ungültige ID", 400);
  // Playlist-IDs (PL…, RD…, OLAK…) brauchen das VL-Präfix
  const id = /^(PL|RD|OLAK|LRYR)/.test(browseId) ? "VL" + browseId : browseId;
  const r = await music("browse", { browseId: id });
  const header = headerOf(r);
  const sections = sectionsOf(r);
  // Album-Tracks haben kein eigenes Cover: Header-Cover übernehmen
  if (header?.thumb) for (const s of sections) for (const it of s.items) if (!it.thumb) it.thumb = header.thumb;
  if (header?.artists?.length) for (const s of sections) for (const it of s.items) if (!it.artists?.length) it.artists = header.artists;
  return { header, sections };
}

export async function upNext(videoId, playlistId) {
  if (!/^[\w-]{11}$/.test(videoId || "")) throw new YtError("Ungültige Video-ID", 400);
  const r = await music("next", {
    videoId,
    playlistId: playlistId || "RDAMVM" + videoId,
    isAudioOnly: true,
    enablePersistentPlaylistPanel: true,
    tunerSettingValue: "AUTOMIX_SETTING_NORMAL",
  });
  const out = [];
  const walk = (o) => {
    if (!o || typeof o !== "object") return;
    if (Array.isArray(o)) return o.forEach(walk);
    const p = o.playlistPanelVideoRenderer;
    if (p) {
      const byline = txt(p.longBylineText).split(" • ");
      out.push({
        type: "song",
        videoId: p.videoId,
        title: txt(p.title),
        subtitle: byline.filter((x) => !/^\d{4}$/.test(x) && !/(Aufrufe|Likes|views)/i.test(x)).join(" • "),
        artists: artistsFrom(p.longBylineText?.runs),
        duration: txt(p.lengthText) || undefined,
        thumb: thumbOf(p.thumbnail),
      });
      return;
    }
    Object.values(o).forEach(walk);
  };
  walk(r);
  const seen = new Set();
  return { items: out.filter((x) => x.videoId && !seen.has(x.videoId) && seen.add(x.videoId)) };
}
