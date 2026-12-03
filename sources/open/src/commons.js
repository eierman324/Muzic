// Kataloge auf Basis von Wikimedia Commons: Audiodateien, nur gemeinfrei oder CC0.
// "Musopen" ist dieselbe Suche, beschränkt auf die Kategorie Musopen (Studioaufnahmen des Vereins).

import { getJson, isFree, codecOf, plain } from "./util.js";

const API = "https://commons.wikimedia.org/w/api.php";
const MIN_SECONDS = 30; // Aussprache-Schnipsel und Klangbeispiele raus

const PROPS = "prop=videoinfo&viprop=url|size|mime|derivatives|extmetadata&viextmetadatafilter=License|LicenseShortName|Artist|ObjectName";
const query = (params) => getJson(`${API}?action=query&format=json&formatversion=2&${PROPS}&${params}`).then((d) => d.query?.pages ?? []);

// Das Feld "Artist" ist oft ein ganzer Satz mit Anmerkungen; nur den ersten Satz behalten
const artistName = (html) => plain(html).split(/(?<=[a-z)\]])\. (?=[A-Z])/)[0].replace(/\.$/, "").slice(0, 80) || "Unbekannt";

const kbps = (bits, secs) => (bits && secs ? Math.round(bits / secs / 1000) : null);

/** Commons-Seite -> { track, formats } oder null, wenn nicht frei oder kein Musikstück */
function toEntry(page) {
  const i = page.videoinfo?.[0];
  if (!i) return null;
  const m = i.extmetadata ?? {};
  const license = m.License?.value || m.LicenseShortName?.value;
  if (!isFree(license) || !(i.duration >= MIN_SECONDS)) return null;

  const formats = [];
  const add = (url, mime, bitrate) => {
    const codec = codecOf(mime.split(";")[0]);
    if (codec && !formats.some((f) => f.codec === codec)) formats.push({ codec, bitrate, mime: mime.split(";")[0], url });
  };
  add(i.url.split("?")[0], i.mime, kbps(i.size * 8, i.duration));
  for (const d of i.derivatives ?? []) add(d.src, d.type, d.bandwidth ? Math.round(d.bandwidth / 1000) : null);
  if (!formats.length) return null; // z. B. MIDI ohne Umwandlung
  formats.sort((a, b) => (b.codec === "flac") - (a.codec === "flac") || (b.bitrate ?? 0) - (a.bitrate ?? 0));

  const id = page.title.replace(/^File:/, "");
  return {
    track: {
      id,
      type: "track",
      title: plain(m.ObjectName?.value) || id.replace(/\.[^.]+$/, ""),
      artists: [{ name: artistName(m.Artist?.value) }],
      duration: Math.round(i.duration),
      license: /^cc0/i.test(license) ? "CC0" : "PD",
      origin: i.descriptionurl,
    },
    formats,
  };
}

const entries = (pages) => pages.sort((a, b) => (a.index ?? 0) - (b.index ?? 0)).map(toEntry).filter(Boolean);

const catalog = ({ filter, home, ...meta }) => {
  async function findTracks(q) {
    const pages = await query(`generator=search&gsrnamespace=6&gsrlimit=50&gsrsearch=${encodeURIComponent(`filetype:audio ${filter} ${q}`)}`);
    return entries(pages).slice(0, 30).map((e) => e.track);
  }
  return {
    ...meta,
    features: ["search", "home", "lookup"],
    formats: [{ codec: "flac" }, { codec: "vorbis" }, { codec: "mp3" }],
    findTracks,
    async search(q) {
      return { tracks: await findTracks(q), albums: [], artists: [], playlists: [] };
    },
    async track(id) {
      const [page] = await query(`titles=${encodeURIComponent(`File:${id}`)}`);
      return page && !page.missing ? toEntry(page) : null;
    },
    async home() {
      return [{ title: home.title, items: entries(await query(home.params)).slice(0, 40).map((e) => e.track) }];
    },
  };
};

export const commons = catalog({
  name: "Wikimedia Commons (gemeinfrei)",
  short: "WIKI",
  description: "Gemeinfreie und CC0-Aufnahmen von Wikimedia Commons: Klassik, Volkslieder, historische Aufnahmen.",
  // nur Musik (keine Reden, Tierstimmen …); Musopen hat eine eigene Quelle
  filter: '-deepcat:Musopen deepcat:"Audio files of music"',
  home: {
    title: "Zufällig aus dem Archiv",
    // Strukturdaten: Status gemeinfrei oder Lizenz CC0, damit nach dem Filter genug übrig bleibt
    params: "generator=search&gsrnamespace=6&gsrlimit=50&gsrsort=random&gsrsearch=" + encodeURIComponent('filetype:audio -deepcat:Musopen deepcat:"Audio files of music" haswbstatement:P6216=Q19652|P275=Q6938433'),
  },
});

export const musopen = catalog({
  name: "Musopen (gemeinfrei)",
  short: "MUSO",
  description: "Klassik-Aufnahmen der gemeinnützigen Organisation Musopen, gemeinfrei oder CC0, über Wikimedia Commons.",
  filter: "deepcat:Musopen",
  home: { title: "Aus dem Musopen-Archiv", params: "generator=search&gsrnamespace=6&gsrlimit=100&gsrsort=random&gsrsearch=" + encodeURIComponent("filetype:audio deepcat:Musopen") },
});