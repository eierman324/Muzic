// source.muzic.stream/<name>/… → the source worker <name>, which sees the rest of the path.
// The source workers have no domain of their own; the bindings are in wrangler.toml.
// /user/… goes to MuzicStream Hub (backend/), which redirects to sources hosted on devices.
const SOURCES = { wikimedia: "COMMONS", musopen: "MUSOPEN", audius: "AUDIUS", lrclib: "LRCLIB" };

export default {
  async fetch(req, env) {
    const url = new URL(req.url);
    const [, name, ...rest] = url.pathname.split("/");
    // Fixed addresses of sources hosted on users' devices: the hub knows where they run now
    if (name === "user") return env.HUB.fetch(req);
    if (!SOURCES[name]) return Response.redirect("https://muzic.stream/#/sources", 302);
    if (!rest.length) return Response.redirect(`${url.origin}/${name}/${url.search}`, 308);
    url.pathname = "/" + rest.join("/");
    return env[SOURCES[name]].fetch(new Request(url, req));
  },
};
