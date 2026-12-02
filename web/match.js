// Referenz-Umsetzung des Abgleichs aus docs/SOURCE-API.md, Abschnitt 7.
// Wird von der Website und von den Quellen in sources/ genutzt (dort als Kopie).

const DROP = /\b(feat|ft|with|official|video|audio|lyrics?|visuali[sz]er|hd|4k|remaster(ed)?)\b/;
const KEEP = /\b(live|remix|mix|edit|acoustic|instrumental|version|sped up|slowed|cover|karaoke)\b/;

export function norm(text) {
  let s = String(text ?? "")
    .toLowerCase()
    .normalize("NFKD")
    .replace(/[̀-ͯ]/g, "");
  // Klammerzusätze: Versionen behalten, Beiwerk entfernen, sonst Inhalt behalten
  s = s.replace(/[(\[]([^)\]]*)[)\]]/g, (_, inner) => (KEEP.test(inner) ? ` ${inner} ` : DROP.test(inner) ? " " : ` ${inner} `));
  s = s.replace(/\s(feat\.?|ft\.?|featuring)\s.*$/, "");
  return s
    .replace(/&/g, " and ")
    .replace(/[^\p{L}\p{N} ]+/gu, " ")
    .replace(/\s+/g, " ")
    .trim();
}

const primaryArtist = (t) => (Array.isArray(t.artists) ? t.artists[0]?.name ?? t.artists[0] : t.artist) ?? "";

/** Sind a und b derselbe Song? (Regeln aus Abschnitt 7) */
export function sameTrack(a, b) {
  if (a.isrc && b.isrc) return a.isrc.toUpperCase() === b.isrc.toUpperCase();
  if (a.ytId && b.ytId) return a.ytId === b.ytId;
  if (norm(a.title) !== norm(b.title)) return false;
  if (norm(primaryArtist(a)) !== norm(primaryArtist(b))) return false;
  if (a.duration && b.duration) return Math.abs(a.duration - b.duration) <= 3;
  return true;
}

/** Grober Schlüssel zum Vorsortieren (Titel + Hauptkünstler) */
export const bucketKey = (t) => norm(t.title) + "|" + norm(primaryArtist(t));
