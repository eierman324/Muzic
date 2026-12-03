// Muzic-Quellen für offene Kataloge als Cloudflare Worker (docs/SOURCE-API.md).
// Ein Code, mehrere Deploys: die Variable CATALOG wählt den Katalog (siehe wrangler.toml).
// Audio läuft nie über den Worker, /stream liefert die URL des Katalogs.

import { sameTrack } from "./match.js";
import { commons, musopen } from "./commons.js";
import audius from "./audius.js";

const CATALOGS = { commons, musopen, audius };

const CORS = {
  "Access-Control-Allow-Origin": "*",
  "Access-Control-Allow-Headers": "Authorization, Content-Type",
  "Access-Control-Allow-Methods": "GET, POST, OPTIONS",
};

const json = (data, status = 200) => new Response(JSON.stringify(data), { status, headers: { ...CORS, "Content-Type": "application/json; charset=utf-8" } });
const notFound = (what) => json({ error: `${what} nicht gefunden` }, 404);

async function route(req, env, cat) {
  const url = new URL(req.url);
  const seg = url.pathname.split("/").filter(Boolean).map(decodeURIComponent);
  const has = (f) => cat.features.includes(f);

  if (url.pathname === "/muzic.json")
    return json({
      muzic: 1,
      name: env.NAME || cat.name,
      short: env.SHORT || cat.short,
      description: cat.description,
      auth: "none",
      features: cat.features,
      formats: cat.formats,
      contact: env.CONTACT,
    });

  switch (seg[0]) {
    case "search": {
      const q = (url.searchParams.get("q") || "").trim();
      return json(q ? await cat.search(q) : { tracks: [], albums: [], artists: [], playlists: [] });
    }
    case "track": {
      const r = await cat.track(seg[1]);
      return r ? json({ track: r.track, formats: r.formats.map(({ url, ...f }) => f) }) : notFound("Song");
    }
    case "stream": {
      if (req.method !== "POST") return json({ error: "Nur POST" }, 405);
      const { format = 0 } = await req.json().catch(() => ({}));
      const r = await cat.track(seg[1]);
      if (!r) return notFound("Song");
      const f = r.formats[format] ?? r.formats[0];
      return json({ url: f.url, mime: f.mime, codec: f.codec, bitrate: f.bitrate, expires: Math.floor(Date.now() / 1000) + 3600 });
    }
    case "album": {
      if (!has("album")) break;
      const r = await cat.album(seg[1]);
      return r ? json(r) : notFound("Album");
    }
    case "artist": {
      if (!has("artist")) break;
      const r = await cat.artist(seg[1]);
      return r ? json(r) : notFound("Künstler");
    }
    case "home":
      if (has("home")) return json({ sections: await cat.home() });
      break;
    case "lookup": {
      if (req.method !== "POST") return json({ error: "Nur POST" }, 405);
      const { tracks = [] } = await req.json().catch(() => ({}));
      const results = await Promise.all(
        tracks.slice(0, 25).map(async (w) => {
          const want = { ...w, artists: (w.artists || []).map((a) => (typeof a === "string" ? { name: a } : a)) };
          const hits = await cat.findTracks(`${want.title} ${want.artists[0]?.name ?? ""}`.trim());
          return hits.find((t) => sameTrack(t, want)) ?? null;
        }),
      );
      return json({ results });
    }
  }
  return json({ error: "Unbekannter Endpunkt" }, 404);
}

export default {
  async fetch(req, env) {
    if (req.method === "OPTIONS") return new Response(null, { status: 204, headers: CORS });
    const cat = CATALOGS[env.CATALOG];
    if (!cat) return json({ error: `CATALOG muss einer von ${Object.keys(CATALOGS).join(", ")} sein` }, 500);
    try {
      return await route(req, env, cat);
    } catch (e) {
      console.error(e);
      return json({ error: e.message }, e.status || 500);
    }
  },
};
