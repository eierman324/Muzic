// source.muzic.stream/<name>/… → the source worker <name>, which sees the rest of the path.
// The source workers have no domain of their own; the bindings are in wrangler.toml.
const SOURCES = { wikimedia: "COMMONS", musopen: "MUSOPEN", audius: "AUDIUS" };

export default {
  async fetch(req, env) {
    const url = new URL(req.url);
    const [, name, ...rest] = url.pathname.split("/");
    if (!SOURCES[name]) return Response.redirect("https://muzic.stream/#/sources", 302);
    if (!rest.length) return Response.redirect(`${url.origin}/${name}/${url.search}`, 308);
    url.pathname = "/" + rest.join("/");
    return env[SOURCES[name]].fetch(new Request(url, req));
  },
};
