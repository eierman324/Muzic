// Reference implementation of the matching from docs/SOURCE-API.md, section 7.
// Used by the website and by the sources in sources/ (as a copy there).

const DROP = /\b(feat|ft|with|official|video|audio|lyrics?|visuali[sz]er|hd|4k|remaster(ed)?)\b/;
const KEEP = /\b(live|remix|mix|edit|acoustic|instrumental|version|sped up|slowed|cover|karaoke)\b/;

export function norm(text) {
  let s = String(text ?? "")
    .toLowerCase()
    .normalize("NFKD")
    .replace(/[̀-ͯ]/g, "");
  // Bracketed additions: keep versions, drop fluff, otherwise keep the content
  s = s.replace(/[(\[]([^)\]]*)[)\]]/g, (_, inner) => (KEEP.test(inner) ? ` ${inner} ` : DROP.test(inner) ? " " : ` ${inner} `));
  s = s.replace(/\s(feat\.?|ft\.?|featuring)\s.*$/, "");
  return s
    .replace(/&/g, " and ")
    .replace(/[^\p{L}\p{N} ]+/gu, " ")
    .replace(/\s+/g, " ")
    .trim();
}

const primaryArtist = (t) => (Array.isArray(t.artists) ? t.artists[0]?.name ?? t.artists[0] : t.artist) ?? "";

/** Are a and b the same song? (rules from section 7) */
export function sameTrack(a, b) {
  if (a.isrc && b.isrc) return a.isrc.toUpperCase() === b.isrc.toUpperCase();
  if (a.ytId && b.ytId) return a.ytId === b.ytId;
  if (norm(a.title) !== norm(b.title)) return false;
  if (norm(primaryArtist(a)) !== norm(primaryArtist(b))) return false;
  if (a.duration && b.duration) return Math.abs(a.duration - b.duration) <= 3;
  return true;
}

/** Rough key for pre-sorting (title + main artist) */
export const bucketKey = (t) => norm(t.title) + "|" + norm(primaryArtist(t));
