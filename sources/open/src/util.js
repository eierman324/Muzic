// Gemeinsame Helfer für die Kataloge.

const UA = "Muzic-Source/1.0 (+https://github.com/eierman324/Muzic)";

/** JSON von einer Upstream-API holen, eine Stunde im Cloudflare-Cache. */
export async function getJson(url) {
  const res = await fetch(url, { headers: { "User-Agent": UA, Accept: "application/json" }, cf: { cacheTtl: 3600, cacheEverything: true } });
  if (!res.ok) throw Object.assign(new Error(`Upstream ${res.status}: ${new URL(url).host}`), { status: 502 });
  return res.json();
}

/** Nur gemeinfrei (Public Domain, PD-Mark) oder CC0. Alles andere, auch fehlende Angaben, ist nicht frei. */
export function isFree(license) {
  const s = String(license ?? "").trim().toLowerCase();
  return /creativecommons\.org\/publicdomain\/(zero|mark)\//.test(s) || /^(cc0|cc-zero|public domain|pd$|pd-)/.test(s);
}

const CODECS = { "audio/mpeg": "mp3", "audio/mp3": "mp3", "audio/ogg": "vorbis", "application/ogg": "vorbis", "audio/opus": "opus", "audio/flac": "flac", "audio/x-flac": "flac", "audio/mp4": "aac", "audio/aac": "aac" };
/** Codec nach SOURCE-API zu einem MIME-Typ, undefined wenn der Standard ihn nicht kennt. */
export const codecOf = (mime) => CODECS[String(mime).toLowerCase()];

/** "123.4" oder "2:03" oder "1:02:03" in Sekunden */
export function seconds(v) {
  if (v == null || v === "") return undefined;
  const n = String(v).split(":").reduce((acc, p) => acc * 60 + Number(p), 0);
  return Number.isFinite(n) ? Math.round(n) : undefined;
}

/** HTML-Schnipsel (z. B. Commons-Metadaten) zu reinem Text */
export const plain = (html) =>
  String(html ?? "")
    .replace(/<[^>]*>/g, " ")
    .replace(/&amp;/g, "&")
    .replace(/&quot;/g, '"')
    .replace(/&#0?39;/g, "'")
    .replace(/&nbsp;/g, " ")
    .replace(/\s+/g, " ")
    .trim();
