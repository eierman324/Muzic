// Songs in the format of docs/SONG-FORMAT.md, and Spotify links.

export type Kind = "track" | "album" | "artist" | "playlist";

export interface Named {
  name: string;
  link?: string;
}

export interface Song {
  id: string;
  link: string;
  title: string;
  artists: Named[];
  album?: Named;
  dur?: number;
  thumb?: string;
  explicit?: boolean;
  isrc?: string;
  alts: never[];
}

/** ID of a normalized link: base64url without padding of the link without `https://`. */
export function idOf(link: string): string {
  const bytes = new TextEncoder().encode(link.replace(/^https:\/\//, ""));
  return btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

const LINK = /^(?:https?:\/\/)?open\.spotify\.com\/(?:intl-[a-z]{2}(?:-[a-z]{2})?\/)?(track|album|artist|playlist)\/([A-Za-z0-9]{22})(?:[/?#]|$)/i;
const URI = /^spotify:(track|album|artist|playlist):([A-Za-z0-9]{22})$/;

/** `{kind, id}` of a Spotify link or URI, null for anything else. Only such IDs ever reach Spotify. */
export function parseSpotify(input: string): { kind: Kind; id: string } | null {
  const m = input.trim().match(LINK) ?? input.trim().match(URI);
  return m ? { kind: m[1].toLowerCase() as Kind, id: m[2] } : null;
}

export const spotifyLink = (kind: Kind, id: string) => `https://open.spotify.com/${kind}/${id}`;

/** `spotify:track:X` → `https://open.spotify.com/track/X` */
export function uriLink(uri: string | undefined): string | undefined {
  const p = uri && parseSpotify(uri);
  return p ? spotifyLink(p.kind, p.id) : undefined;
}

export function song(link: string, s: Omit<Song, "id" | "link" | "alts">): Song {
  return { id: idOf(link), link, ...s, alts: [] };
}

/** Text for comparing titles and names: lower case, no accents, letters and digits only. */
export const norm = (s: string) =>
  s.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");
