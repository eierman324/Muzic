// Katalog Audius: aktuelle Musik unabhängiger Künstler über die öffentliche Audius-API.
// Nicht gemeinfrei: Die Rechte bleiben bei den Künstlern, abgespielt wird über die API,
// die Audius für fremde Apps anbietet. Die Audio-URL zeigt direkt auf Audius.

import { getJson } from "./util.js";

const API = "https://api.audius.co/v1";
const APP = "app_name=muzic";
const get = (path, params = "") => getJson(`${API}${path}?${APP}${params}`).then((d) => d.data);
const enc = encodeURIComponent;

// Nur frei abspielbare Tracks: keine gelöschten, gesperrten oder Bezahl-Tracks
const playable = (t) => t && t.is_streamable && !t.is_delete && !t.is_stream_gated && t.access?.stream !== false;

const toTrack = (t, album) => ({
  id: t.id,
  type: "track",
  title: t.title,
  artists: [{ id: t.user.id, name: t.user.name }],
  album,
  duration: t.duration,
  cover: t.artwork?.["480x480"],
  isrc: t.isrc || undefined,
  origin: `https://audius.co${t.permalink}`,
});
const tracks = (list, album) => (list ?? []).filter(playable).map((t) => toTrack(t, album));

const toAlbum = (p) => ({ id: p.id, type: "album", title: p.playlist_name, artists: [{ id: p.user?.id, name: p.user?.name }], cover: p.artwork?.["480x480"] });
const toArtist = (u) => ({ id: u.id, type: "artist", name: u.name, cover: u.profile_picture?.["480x480"] });

const findTracks = async (q) => tracks(await get("/tracks/search", `&limit=30&query=${enc(q)}`));

export default {
  name: "Audius",
  short: "AUD",
  description: "Aktuelle Musik unabhängiger Künstler von Audius. Nicht gemeinfrei: Die Rechte liegen bei den Künstlern, abgespielt wird über die offene Audius-API.",
  features: ["search", "home", "album", "artist", "lookup"],
  formats: [{ codec: "mp3", bitrate: 320 }],
  findTracks,
  async search(q) {
    const [t, users, lists] = await Promise.all([findTracks(q), get("/users/search", `&limit=6&query=${enc(q)}`), get("/playlists/search", `&limit=20&query=${enc(q)}`)]);
    return { tracks: t, albums: (lists ?? []).filter((p) => p.is_album).map(toAlbum), artists: (users ?? []).map(toArtist), playlists: [] };
  },
  async track(id) {
    const t = await get(`/tracks/${enc(id)}`).catch(() => null);
    if (!playable(t)) return null;
    // Stabile API-URL; sie leitet bei jedem Aufruf frisch zum Speicher weiter
    return { track: toTrack(t), formats: [{ codec: "mp3", bitrate: 320, mime: "audio/mpeg", url: `${API}/tracks/${enc(id)}/stream?${APP}` }] };
  },
  async album(id) {
    const [p] = (await get(`/playlists/${enc(id)}`).catch(() => null)) ?? [];
    if (!p) return null;
    const album = toAlbum(p);
    return { album, tracks: tracks(await get(`/playlists/${enc(id)}/tracks`), { id: album.id, title: album.title }) };
  },
  async artist(id) {
    const u = await get(`/users/${enc(id)}`).catch(() => null);
    if (!u) return null;
    const [t, albums] = await Promise.all([get(`/users/${enc(id)}/tracks`, "&limit=30&sort=plays"), get(`/users/${enc(id)}/albums`, "&limit=20").catch(() => [])]);
    return {
      artist: toArtist(u),
      sections: [
        { title: "Beliebte Songs", items: tracks(t) },
        { title: "Alben", items: (albums ?? []).map(toAlbum) },
      ].filter((s) => s.items.length),
    };
  },
  async home() {
    const [top, underground] = await Promise.all([get("/tracks/trending", "&limit=30"), get("/tracks/trending/underground", "&limit=30")]);
    return [
      { title: "Gerade angesagt", items: tracks(top) },
      { title: "Neu entdecken", items: tracks(underground) },
    ];
  },
};
