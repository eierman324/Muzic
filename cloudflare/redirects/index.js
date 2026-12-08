// TEMPORARY: the addresses under eierman.cc from before the rename. Delete this worker when the
// transition is over (see README.md); nothing else depends on it.
//
// - muzic-<name>.eierman.cc: answered by source.muzic.stream/<name>/ (proxied, not redirected:
//   browsers don't follow redirects on CORS preflights). The apps rewrite the stored address themselves.
// - muzic.eierman.cc: temporary redirects (302, never 301) to muzic.stream. The home page goes through
//   a small page that hands the browser's saved data (localStorage) to muzic.stream/import.html.
const SOURCES = {
  "muzic-wikimedia.eierman.cc": "wikimedia",
  "muzic-musopen.eierman.cc": "musopen",
  "muzic-audius.eierman.cc": "audius",
};

export default {
  async fetch(req, env) {
    const url = new URL(req.url);
    const name = SOURCES[url.hostname];
    if (name) return env.GATEWAY.fetch(new Request(`https://source.muzic.stream/${name}${url.pathname}${url.search}`, req));
    if (url.pathname !== "/" && url.pathname !== "/index.html") {
      return Response.redirect(`https://muzic.stream${url.pathname}${url.search}`, 302);
    }
    return new Response(PAGE, { headers: { "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-store", "Referrer-Policy": "origin" } });
  },
};

// import.html accepts data only from this origin (Referer). Without saved data (or without
// CompressionStream) it simply goes on to muzic.stream, keeping the #/route.
const PAGE = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="robots" content="noindex"><title>MuzicStream</title></head>
<body style="font:16px system-ui,sans-serif;background:#192332;color:#e7eef6;display:grid;place-items:center;min-height:100vh;margin:0">
<p>MuzicStream is now at <a style="color:#fff" href="https://muzic.stream/">muzic.stream</a> …</p>
<script type="module">
let to = "https://muzic.stream/" + location.hash;
try {
  const data = {};
  for (let i = 0; i < localStorage.length; i++) {
    const k = localStorage.key(i);
    if (k.startsWith("ms:")) data[k] = localStorage.getItem(k);
  }
  if (Object.keys(data).length) {
    const z = new Blob([JSON.stringify(data)]).stream().pipeThrough(new CompressionStream("deflate-raw"));
    const bytes = new Uint8Array(await new Response(z).arrayBuffer());
    let bin = "";
    for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
    to = "https://muzic.stream/import.html#" + btoa(bin).replace(/\\+/g, "-").replace(/\\//g, "_").replace(/=+$/, "");
  }
} catch {}
location.replace(to);
</script>
</body></html>`;
