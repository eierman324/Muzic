// Spotify metadata: songs, albums, artists and playlists from the public embed pages
// (open.spotify.com/embed/…, no login), search over the web player (vendor/idhs.ts).

import { searchDesktop } from "./vendor/idhs";
import { type Kind, type Named, type Song, song, spotifyLink, uriLink } from "./song";

export type Meta =
  | { type: "song"; song: Song; year?: number }
  | { type: "album"; link: string; title: string; artists: Named[]; thumb?: string; year?: number; songs: Song[] }
  | { type: "artist"; link: string; name: string; thumb?: string; songs: Song[] }
  | { type: "playlist"; link: string; title: string; owner?: string; thumb?: string; songs: Song[]; truncated: boolean };

export class NotFound extends Error {}

/** Most songs an embed page lists; longer playlists are cut. */
export const EMBED_LIMIT = 100;
const NEXT_DATA = /<script id="__NEXT_DATA__"[^>]*>(.+?)<\/script>/s;

type Img = { url?: string; maxWidth?: number; width?: number | null };
const biggest = (imgs: Img[] | undefined) =>
  (imgs ?? []).reduce<Img | undefined>((b, i) => (!b || (i.maxWidth ?? i.width ?? 0) > (b.maxWidth ?? b.width ?? 0) ? i : b), undefined)?.url;
const year = (iso: string | undefined) => (iso ? new Date(iso).getUTCFullYear() || undefined : undefined);
const secs = (ms: unknown) => (typeof ms === "number" && ms > 0 ? Math.round(ms / 1000) : undefined);

/** The entity on an embed page (`props.pageProps.state.data.entity`, searched for in case it moves). */
function findEntity(o: unknown, depth = 0): any {
  if (depth > 8 || !o || typeof o !== "object") return null;
  const obj = o as Record<string, unknown>;
  if (typeof obj.name === "string" && typeof obj.uri === "string" && typeof obj.type === "string") return obj;
  for (const v of Object.values(obj)) {
    const r = findEntity(v, depth + 1);
    if (r) return r;
  }
  return null;
}

export function parseEmbed(kind: Kind, id: string, html: string): Meta {
  const json = html.match(NEXT_DATA)?.[1];
  if (!json) throw new Error("Spotify: embed page without data");
  // Spotify answers unknown IDs with 200 and a page without the entity
  const e = findEntity(JSON.parse(json));
  if (!e || e.type !== kind) throw new NotFound();
  const link = spotifyLink(kind, id);
  const thumb = biggest(e.visualIdentity?.image) ?? biggest(e.coverArt?.sources);
  // List entries have the artists only as one text (`subtitle`), without links.
  // shortcut: one artist entry with the whole text; split once the player needs single artists here.
  const listSongs = (album?: Named, cover?: string): Song[] =>
    (e.trackList ?? []).flatMap((t: any) => {
      const l = uriLink(t.uri);
      return l && t.title
        ? [song(l, { title: t.title, artists: t.subtitle ? [{ name: t.subtitle }] : [], album, dur: secs(t.duration), thumb: cover, explicit: !!t.isExplicit })]
        : [];
    });

  switch (kind) {
    case "track":
      return {
        type: "song",
        year: year(e.releaseDate?.isoString),
        song: song(link, {
          title: e.name,
          artists: (e.artists ?? []).map((a: any) => ({ name: a.name, link: uriLink(a.uri) })),
          dur: secs(e.duration),
          thumb,
          explicit: !!e.isExplicit,
        }),
      };
    case "album": {
      const artists = e.subtitle ? [{ name: e.subtitle }] : [];
      return { type: "album", link, title: e.name, artists, thumb, year: year(e.releaseDate?.isoString), songs: listSongs({ name: e.name, link }, thumb) };
    }
    case "artist":
      return { type: "artist", link, name: e.name, thumb, songs: listSongs() };
    case "playlist": {
      const songs = listSongs();
      return { type: "playlist", link, title: e.name, owner: e.subtitle || undefined, thumb, songs, truncated: songs.length >= EMBED_LIMIT };
    }
  }
}

export async function meta(kind: Kind, id: string): Promise<Meta> {
  const res = await fetch(`https://open.spotify.com/embed/${kind}/${id}`, { signal: AbortSignal.timeout(10_000) });
  if (res.status === 404) throw new NotFound();
  if (!res.ok) throw new Error(`Spotify embed: HTTP ${res.status}`);
  return parseEmbed(kind, id, await res.text());
}

export interface Results {
  songs: Song[];
  albums: { link: string; title: string; artists: Named[]; thumb?: string; year?: number }[];
  artists: { link: string; name: string; thumb?: string }[];
  playlists: { link: string; title: string; owner?: string; thumb?: string }[];
}

const items = (list: any) => (Array.isArray(list?.items) ? list.items : []);
const named = (list: any): Named[] => items(list).map((a: any) => ({ name: a.profile?.name, link: uriLink(a.uri) })).filter((a: Named) => a.name);

/** Search results of the web player in our format. Items without a Spotify link are left out. */
export function mapSearch(s: any): Results {
  const data = (list: any) => items(list).map((i: any) => i?.item?.data ?? i?.data ?? i?.track ?? i).filter((d: any) => uriLink(d?.uri) && (d.name || d.profile?.name));
  return {
    songs: data(s.tracksV2 ?? s.tracks).map((t: any) =>
      song(uriLink(t.uri)!, {
        title: t.name,
        artists: named(t.artists),
        album: t.albumOfTrack?.name ? { name: t.albumOfTrack.name, link: uriLink(t.albumOfTrack.uri) } : undefined,
        dur: secs(t.duration?.totalMilliseconds),
        thumb: biggest(t.albumOfTrack?.coverArt?.sources),
        explicit: t.contentRating?.label === "EXPLICIT",
      }),
    ),
    albums: data(s.albumsV2 ?? s.albums).map((a: any) => ({
      link: uriLink(a.uri)!,
      title: a.name,
      artists: named(a.artists),
      thumb: biggest(a.coverArt?.sources),
      year: a.date?.year,
    })),
    artists: data(s.artists).map((a: any) => ({ link: uriLink(a.uri)!, name: a.profile.name, thumb: biggest(a.visuals?.avatarImage?.sources) })),
    playlists: data(s.playlists).map((p: any) => ({
      link: uriLink(p.uri)!,
      title: p.name,
      owner: p.ownerV2?.data?.name,
      thumb: biggest(p.images?.items?.[0]?.sources),
    })),
  };
}

export const search = async (q: string, limit: number) => mapSearch(await searchDesktop(q, limit));
