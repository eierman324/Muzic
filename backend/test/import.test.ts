// bun test – full album and artist pages (web player answers, trimmed), import from other services, matching.
import { afterEach, expect, mock, test } from "bun:test";
import { parseApplePlaylist, parseLink, parseSoundcloud, parseYoutubePlaylist } from "../src/import";
import { app } from "../src/index";
import { best, score } from "../src/match";
import { song } from "../src/song";
import { parseAlbum, parseArtist, NotFound } from "../src/spotify";

const realFetch = globalThis.fetch;
afterEach(() => (globalThis.fetch = realFetch));
const RICK = { name: "Rick Astley", link: "https://open.spotify.com/artist/0gxyHStUsqpMadRV0Di1Qt" };

test("album and artist from the web player", () => {
  const al = parseAlbum("6eUW0wxWtzkFdaEFsTJto6", require("./fixtures/pathfinder-album.json").data.albumUnion);
  if (al?.type !== "album") throw al;
  expect(al).toMatchObject({ title: "Whenever You Need Somebody", artists: [RICK], year: 1987 });
  expect(al.songs.length).toBe(2);
  expect(al.songs[0]).toMatchObject({ title: "Never Gonna Give You Up", artists: [RICK], album: { name: al.title, link: al.link }, dur: 214, thumb: al.thumb });

  const ar = parseArtist("0gxyHStUsqpMadRV0Di1Qt", require("./fixtures/pathfinder-artist.json").data.artistUnion);
  if (ar?.type !== "artist") throw ar;
  expect(ar.name).toBe("Rick Astley");
  expect(ar.songs[0]).toMatchObject({ title: "Never Gonna Give You Up - 2022 Remaster", artists: [RICK], dur: 214 });
  expect(ar.albums?.map((a) => [a.type, a.year])).toEqual([["album", 2026], ["single", 2026]]);
  expect(ar.albums?.[0].link).toBe("https://open.spotify.com/album/2WlZ6L68eq4Wy7QUSI2ffK");
  expect(ar.related?.[0]).toMatchObject({ name: "Culture Club", link: "https://open.spotify.com/artist/6kz53iCdBSqhQCZ21CoLcc" });

  // Unknown ID: 404; unknown shape: null, then the embed page is used
  expect(() => parseAlbum("x", { __typename: "NotFound" })).toThrow(NotFound);
  expect(parseArtist("x", {})).toBeNull();
});

test("import links: only the supported services", () => {
  const ok: [string, object][] = [
    ["https://www.deezer.com/en/playlist/908622995", { source: "deezer", kind: "playlist", id: "908622995" }],
    ["deezer.com/album/302127", { source: "deezer", kind: "album", id: "302127" }],
    ["https://music.youtube.com/playlist?list=PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI", { source: "youtube", kind: "playlist" }],
    ["https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PLx", { source: "youtube", kind: "video", id: "dQw4w9WgXcQ" }],
    ["https://youtu.be/dQw4w9WgXcQ", { source: "youtube", kind: "video", id: "dQw4w9WgXcQ" }],
    ["https://music.apple.com/us/album/x/1773292758?i=1773293184", { source: "apple", kind: "song", id: "1773293184", country: "us" }],
    ["https://music.apple.com/de/playlist/todays-hits/pl.f4d106fed2bd41149aaacabb233eb5eb", { source: "apple", kind: "playlist", country: "de" }],
    ["https://soundcloud.com/rick-astley-official/sets/the-best", { source: "soundcloud", path: "rick-astley-official/sets/the-best" }],
    ["https://link.deezer.com/s/abc", { source: "short", url: "https://link.deezer.com/s/abc" }],
    ["https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M", { source: "spotify", kind: "playlist" }],
  ];
  for (const [l, want] of ok) expect(parseLink(l)).toMatchObject(want);
  for (const bad of [
    "https://evil.org/playlist/1",
    "https://deezer.com.evil.org/track/1",
    "https://www.deezer.com/track/1/../../x",
    "https://music.apple.com/us/album/x/1@evil.org",
    "https://www.youtube.com/watch?v=short",
    "https://www.youtube.com/watch?list=RDdQw4w9WgXcQ",
    "https://soundcloud.com/a/b/c/d",
    "https://user:pw@soundcloud.com/a/b",
    "ftp://deezer.com/track/1",
  ])
    expect(parseLink(bad)).toBeNull();
});

test("import: YouTube, Apple Music and SoundCloud pages (trimmed)", () => {
  const lockup = (id: string, title: string, channel: string, time: string) => ({
    lockupViewModel: {
      contentId: id,
      contentType: "LOCKUP_CONTENT_TYPE_VIDEO",
      contentImage: { thumbnailViewModel: { overlays: [{ thumbnailBottomOverlayViewModel: { badges: [{ thumbnailBadgeViewModel: { text: time } }] } }] } },
      metadata: { lockupMetadataViewModel: { title: { content: title }, metadata: { contentMetadataViewModel: { metadataRows: [{ metadataParts: [{ text: { content: channel } }] }] } } } },
    },
  });
  const yt = parseYoutubePlaylist(
    { metadata: { playlistMetadataRenderer: { title: "Mix" } }, contents: { list: [lockup("dQw4w9WgXcQ", "Never Gonna Give You Up", "Rick Astley - Topic", "3:33"), { continuationItemViewModel: {} }] } },
    (v) => `https://music.youtube.com/watch?v=${v}`,
  );
  expect(yt).toEqual({ title: "Mix", thumb: undefined, source: "youtube", truncated: true, items: [{ title: "Never Gonna Give You Up", artist: "Rick Astley", dur: 213, link: "https://music.youtube.com/watch?v=dQw4w9WgXcQ" }] });

  const server = { data: [{ sections: [{ items: [{ id: "track-lockup - pl.1 - 1", title: "BbY WOW", artistName: "KAROL G", duration: 225835, tertiaryLinks: [{ title: "Album" }], contentDescriptor: { url: "https://music.apple.com/us/song/1" } }] }] }] };
  const am = parseApplePlaylist(
    `<script id=schema:music-playlist type="application/ld+json">{"name":"Today’s Hits","numTracks":2,"author":{"name":"Apple Music Hits"}}</script>` +
      `<script type="application/json" id="serialized-server-data">${JSON.stringify(server)}</script>`,
  );
  expect(am).toMatchObject({ title: "Today’s Hits", owner: "Apple Music Hits", truncated: true, items: [{ title: "BbY WOW", artist: "KAROL G", album: "Album", dur: 226 }] });

  const set = {
    kind: "playlist",
    title: "Best Of",
    track_count: 13,
    user: { username: "Rick Astley" },
    tracks: [
      { kind: "track", title: "Never Gonna Give You Up", permalink_url: "https://soundcloud.com/r/n", duration: 30000, full_duration: 213603, user: { username: "rick" }, publisher_metadata: { artist: "Rick Astley", isrc: "GBARL9300135" } },
      { id: 2, kind: "track" },
    ],
  };
  const sc = parseSoundcloud(`<script>window.__sc_hydration = ${JSON.stringify([{ hydratable: "playlist", data: set }])};</script>`);
  expect(sc).toMatchObject({ title: "Best Of", truncated: true, items: [{ title: "Never Gonna Give You Up", artist: "Rick Astley", dur: 214, isrc: "GBARL9300135" }] });
});

test("matching: title, artist, duration", () => {
  const s = (title: string, artist: string, dur: number) => song(`https://open.spotify.com/track/${title.length}`, { title, artists: [{ name: artist }], dur });
  const studio = s("Never Gonna Give You Up", "Rick Astley", 214);
  const live = s("Never Gonna Give You Up - Live", "Rick Astley", 260);
  const video = { title: "Rick Astley - Never Gonna Give You Up (Official Video) (4K Remaster)", artist: "Rick Astley" };
  expect(score(studio, video)).toBe(3);
  expect(score(studio, { ...video, artist: "Someone" })).toBe(3); // the artist is in the title
  expect(score(studio, { title: "Never Gonna Give You Up", artist: "Someone Else" })).toBe(0);
  expect(score(studio, { title: "Together Forever", artist: "Rick Astley" })).toBe(0);
  expect(best([live, studio], { title: "Never Gonna Give You Up", artist: "Rick Astley", dur: 213 }, 3)).toBe(studio);
  expect(best([live, studio], { title: "Never Gonna Give You Up (Live)", artist: "Rick Astley" }, 3)).toBe(live);
  expect(best([studio], { title: "Something", artist: "Rick Astley" }, 3)).toBeNull();
});

test("API: import from Deezer, match", async () => {
  expect((await app.request("/v1/import")).status).toBe(400);
  expect((await app.request("/v1/import?link=https://evil.org/x")).status).toBe(400);
  const track = (id: number, title: string) => ({ id, title, duration: 213, isrc: "GBARL9300135", link: `https://www.deezer.com/track/${id}`, artist: { name: "Rick Astley" } });
  const seen: string[] = [];
  globalThis.fetch = mock(async (url: string | URL | Request) => {
    const u = String(url);
    seen.push(u);
    if (u === "https://api.deezer.com/album/302127") return Response.json({ title: "Best", artist: { name: "Rick Astley" }, cover_xl: "c" });
    if (u === "https://api.deezer.com/album/302127/tracks?limit=100") return Response.json({ data: [track(1, "A")], next: "https://api.deezer.com/album/302127/tracks?limit=100&index=100" });
    if (u === "https://api.deezer.com/album/302127/tracks?limit=100&index=100") return Response.json({ data: [track(2, "B")] });
    return new Response("", { status: 500 });
  }) as unknown as typeof fetch;
  const r = (await (await app.request("/v1/import?link=https://www.deezer.com/de/album/302127")).json()) as any;
  expect(r).toEqual({
    title: "Best",
    owner: "Rick Astley",
    thumb: "c",
    source: "deezer",
    truncated: false,
    items: ["A", "B"].map((t, i) => ({ title: t, artist: "Rick Astley", album: "Best", dur: 213, isrc: "GBARL9300135", link: `https://www.deezer.com/track/${i + 1}` })),
  });

  expect((await app.request("/v1/match", { method: "POST", body: "{}" })).status).toBe(400);
  expect((await app.request("/v1/match", { method: "POST", body: JSON.stringify({ items: new Array(21).fill({}) }) })).status).toBe(400);
  // Spotify fails here: such items are null
  const m = await app.request("/v1/match", { method: "POST", body: JSON.stringify({ items: [{ title: "A", artist: "Rick Astley" }] }) });
  expect(await m.json()).toEqual({ songs: [null] });
});
