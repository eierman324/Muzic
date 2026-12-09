// bun test – fixtures are real embed pages (trimmed to 3 songs) and Deezer answers.
import { afterEach, expect, mock, test } from "bun:test";
import { idOf as webIdOf } from "../../web/songid.js";
import { pick } from "../src/deezer";
import { app } from "../src/index";
import { idOf, parseSpotify } from "../src/song";
import { mapSearch, NotFound, parseEmbed } from "../src/spotify";
import { generateTotp } from "../src/vendor/idhs";
import { bestVideo, similarity } from "../src/vendor/youtube";

const page = (kind: string) => `<script id="__NEXT_DATA__" type="application/json">${JSON.stringify(require(`./fixtures/embed-${kind}.json`))}</script>`;
const realFetch = globalThis.fetch;
afterEach(() => (globalThis.fetch = realFetch));

test("song ID is the same as in the players", () => {
  const link = "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC";
  expect(idOf(link)).toBe("b3Blbi5zcG90aWZ5LmNvbS90cmFjay80dUxVNmhNQ2pNSTc1TTFBMnRLVVFD");
  for (const l of [link, "https://a.b/c", "https://a.b/cd", "https://x.org/track/%C3%A4"]) expect(idOf(l)).toBe(webIdOf(l));
});

test("only Spotify links are accepted", () => {
  expect(parseSpotify("https://open.spotify.com/intl-de/track/4uLU6hMCjMI75M1A2tKUQC?si=x")).toEqual({ kind: "track", id: "4uLU6hMCjMI75M1A2tKUQC" });
  expect(parseSpotify("spotify:album:6eUW0wxWtzkFdaEFsTJto6")).toEqual({ kind: "album", id: "6eUW0wxWtzkFdaEFsTJto6" });
  for (const bad of ["https://evil.org/track/4uLU6hMCjMI75M1A2tKUQC", "https://open.spotify.com/track/../x", "https://open.spotify.com/episode/4uLU6hMCjMI75M1A2tKUQC"])
    expect(parseSpotify(bad)).toBeNull();
});

test("embed pages", () => {
  const t = parseEmbed("track", "4uLU6hMCjMI75M1A2tKUQC", page("track"));
  expect(t).toMatchObject({
    type: "song",
    year: 1987,
    song: {
      id: "b3Blbi5zcG90aWZ5LmNvbS90cmFjay80dUxVNmhNQ2pNSTc1TTFBMnRLVVFD",
      title: "Never Gonna Give You Up",
      artists: [{ name: "Rick Astley", link: "https://open.spotify.com/artist/0gxyHStUsqpMadRV0Di1Qt" }],
      dur: 214,
      explicit: false,
    },
  });
  expect(t.type === "song" && t.song.thumb).toContain("ab67616d0000b273"); // the 640 px cover

  const a = parseEmbed("album", "6eUW0wxWtzkFdaEFsTJto6", page("album"));
  if (a.type !== "album") throw a;
  expect(a.title).toBe("Whenever You Need Somebody");
  expect(a.songs[0]).toMatchObject({ link: "https://open.spotify.com/track/4PTG3Z6ehGkBFwjybzWkR8", artists: [{ name: "Rick Astley" }], dur: 214, album: { name: a.title } });
  expect(a.songs[0].thumb).toBe(a.thumb!);

  const ar = parseEmbed("artist", "0gxyHStUsqpMadRV0Di1Qt", page("artist"));
  expect(ar.type === "artist" && ar.songs.length).toBe(3);
  const p = parseEmbed("playlist", "37i9dQZF1DXcBWIGoYBM5M", page("playlist"));
  expect(p).toMatchObject({ type: "playlist", title: "Today’s Top Hits", owner: "Spotify", truncated: false });

  expect(() => parseEmbed("album", "4uLU6hMCjMI75M1A2tKUQC", page("track"))).toThrow(NotFound);
  expect(() => parseEmbed("track", "x", "<html></html>")).toThrow("without data");
});

test("Deezer hit: same title, closest duration", () => {
  const h = (id: number, title: string, duration: number, artist = "Rick Astley") => ({ id, title, duration, artist: { name: artist } });
  const hits = [h(1, "Never Gonna Give You Up", 211), h(2, "Never Gonna Give You Up (Cake Mix)", 347), h(3, "Never Gonna Give You Up", 213), h(4, "Never Gonna Give You Up", 213, "Someone")];
  expect(pick(hits, "Never Gonna Give You Up", "Rick Astley", 214)?.id).toBe(3);
  expect(pick(hits, "Never Gonna Give You Up", "Rick Astley")?.id).toBe(1);
  expect(pick(hits, "Never Gonna Give You Up", "Rick Astley", 300)).toBeUndefined();
  expect(pick([h(5, "Café del Mar - Remastered", 200)], "Cafe Del Mar (Remastered)", "rick astley", 201)?.id).toBe(5);
});

test("TOTP", async () => {
  // Same code within one 30 s window, a new one after it
  expect(await generateTotp(1_700_000_010, "abc")).toMatch(/^\d{6}$/);
  expect(await generateTotp(1_700_000_010, "abc")).toBe(await generateTotp(1_700_000_039, "abc"));
  expect(await generateTotp(1_700_000_010, "abc")).not.toBe(await generateTotp(1_700_000_040, "abc"));
});

test("API: manifest, input checks, resolve", async () => {
  expect(await (await app.request("/")).json()).toMatchObject({ muzicBackend: 1, features: expect.arrayContaining(["search", "meta", "resolve", "import"]) });
  expect((await app.request("/v1/search")).status).toBe(400);
  expect((await app.request("/v1/meta?link=https://evil.org/")).status).toBe(400);
  expect((await app.request("/v1/resolve?link=https://open.spotify.com/album/6eUW0wxWtzkFdaEFsTJto6")).status).toBe(400);

  const seen: string[] = [];
  globalThis.fetch = mock(async (url: string | URL | Request) => {
    const u = String(url);
    seen.push(u);
    if (u.endsWith("/0000000000000000000000")) return new Response("", { status: 404 });
    if (u.startsWith("https://open.spotify.com/embed/track/")) return new Response(page("track"));
    if (u.startsWith("https://api.deezer.com/search"))
      return Response.json({ data: [{ id: 3786023472, title: "Never Gonna Give You Up", duration: 213, artist: { name: "Rick Astley" }, album: { title: "Whenever You Need Somebody" } }] });
    if (u === "https://api.deezer.com/track/3786023472") return Response.json({ isrc: "GBARL9300135", release_date: "1987-11-12" });
    return new Response("", { status: 500 });
  }) as unknown as typeof fetch;

  const r = await app.request("/v1/resolve?link=https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC");
  expect(r.status).toBe(200);
  expect(await r.json()).toEqual({
    id: "b3Blbi5zcG90aWZ5LmNvbS90cmFjay80dUxVNmhNQ2pNSTc1TTFBMnRLVVFD",
    link: "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC",
    isrc: "GBARL9300135",
    deezer: "https://www.deezer.com/track/3786023472",
  });
  // The second call comes from the cache
  await app.request("/v1/resolve?link=spotify:track:4uLU6hMCjMI75M1A2tKUQC");
  expect(seen.length).toBe(3);

  expect((await app.request("/v1/meta?link=https://open.spotify.com/album/6eUW0wxWtzkFdaEFsTJto6")).status).toBe(502);

  // Several songs at once: unknown IDs are listed in `missing`, invalid ones are dropped
  expect((await app.request("/v1/tracks?ids=x")).status).toBe(400);
  const t = (await (await app.request("/v1/tracks?ids=4uLU6hMCjMI75M1A2tKUQC,0000000000000000000000,bad")).json()) as any;
  expect([t.songs.map((s: any) => s.title), t.missing]).toEqual([["Never Gonna Give You Up"], ["0000000000000000000000"]]);
});

test("search answer (shape of a real answer, trimmed)", () => {
  const cover = (w: number) => ({ url: `https://i.scdn.co/image/c${w}`, width: w, height: w });
  const r = mapSearch({
    tracks: {
      items: [
        {
          track: {
            uri: "spotify:track:4PTG3Z6ehGkBFwjybzWkR8",
            name: "Never Gonna Give You Up",
            album: { uri: "spotify:album:6eUW0wxWtzkFdaEFsTJto6", name: "Whenever You Need Somebody", coverArt: { sources: [cover(300), cover(64), cover(640)] } },
            artists: { items: [{ uri: "spotify:artist:0gxyHStUsqpMadRV0Di1Qt", profile: { name: "Rick Astley" } }] },
            contentRating: { label: "NONE" },
            duration: { totalMilliseconds: 213573 },
          },
        },
        { track: { __typename: "NotFound" } },
      ],
    },
    playlists: {
      items: [{ name: "Rick Astley | Greatest Hits", uri: "spotify:playlist:19RcUUR4b9oxhcREqD8Xoq", images: { items: [{ sources: [{ url: "https://i.scdn.co/image/p", width: null }] }] }, owner: { name: "martinalton12345" } }],
    },
  });
  expect(r.songs).toEqual([
    {
      id: idOf("https://open.spotify.com/track/4PTG3Z6ehGkBFwjybzWkR8"),
      link: "https://open.spotify.com/track/4PTG3Z6ehGkBFwjybzWkR8",
      title: "Never Gonna Give You Up",
      artists: [{ name: "Rick Astley", link: "https://open.spotify.com/artist/0gxyHStUsqpMadRV0Di1Qt" }],
      album: { name: "Whenever You Need Somebody", link: "https://open.spotify.com/album/6eUW0wxWtzkFdaEFsTJto6" },
      dur: 214,
      thumb: "https://i.scdn.co/image/c640",
      explicit: false,
      alts: [],
    },
  ]);
  expect(r.playlists).toEqual([{ link: "https://open.spotify.com/playlist/19RcUUR4b9oxhcREqD8Xoq", title: "Rick Astley | Greatest Hits", owner: "martinalton12345", thumb: "https://i.scdn.co/image/p" }]);
  expect(r.albums).toEqual([]);
});

test("YouTube link as idonthavespotify finds it", async () => {
  expect(similarity("healed", "sealed")).toBe(0.8);
  const items = [
    { id: { videoId: "aaaaaaaaaaa" }, snippet: { title: "Cooking with Rick", channelTitle: "Food" } },
    { id: { videoId: "dQw4w9WgXcQ" }, snippet: { title: "Rick Astley - Never Gonna Give You Up (Official Video)", channelTitle: "Rick Astley" } },
  ];
  expect(bestVideo(items, "Never Gonna Give You Up Rick Astley")).toBe("dQw4w9WgXcQ");
  expect(bestVideo(items.slice(0, 1), "Never Gonna Give You Up Rick Astley")).toBeNull();

  // Without a key the endpoint is off
  expect((await app.request("/v1/youtube?link=https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC")).status).toBe(501);
  globalThis.fetch = mock(async (url: string | URL | Request) => {
    const u = String(url);
    if (u.startsWith("https://open.spotify.com/embed/track/")) return new Response(page("track"));
    if (u.startsWith("https://www.googleapis.com/youtube/v3/search?")) return Response.json({ items });
    return new Response("", { status: 500 });
  }) as unknown as typeof fetch;
  const env = { YOUTUBE_API_KEY: "test" };
  expect(((await (await app.request("/")).json()) as any).features).not.toContain("youtube");
  expect(((await (await app.request("/", {}, env)).json()) as any).features).toContain("youtube");
  const r = await app.request("/v1/youtube?link=https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC", {}, env);
  expect(await r.json()).toEqual({ ytId: "dQw4w9WgXcQ" });
});
