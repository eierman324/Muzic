# Cloudflare workers around the domains

| Folder | What | Deploy |
|---|---|---|
| [`gateway/`](gateway/) | `source.muzic.stream`: forwards `/wikimedia/`, `/musopen/` and `/audius/` to the source workers in [`sources/`](../sources/), which have no domain of their own | GitHub Action [`sources.yml`](../.github/workflows/sources.yml), after the sources |
| [`discord/`](discord/) | `discord.muzic.stream`: 302 to the community Discord invite (change `INVITE` in `index.js` when the invite changes) | By hand: `npx wrangler deploy` in the folder |
| [`sources/`](sources/) | `sources.muzic.stream`: page to pick between the GitHub topics for source lists and sources | By hand: `npx wrangler deploy` in the folder |
| [`redirects/`](redirects/) | **Temporary.** The old addresses under `eierman.cc`: `muzic.eierman.cc` redirects to `muzic.stream` (302) and hands over the browser's saved data to [`web/import.html`](../web/import.html); `muzic-wikimedia/-musopen/-audius.eierman.cc` are answered by the gateway | By hand: `npx wrangler deploy` in the folder |

## Ending the transition

The apps rewrite stored source addresses themselves (web: `web/sources.js`, desktop: `moved_url` in `muzic-core`). When the old addresses are no longer needed:

1. `npx wrangler delete` in `redirects/`
2. Delete `web/import.html` and the "Alte Adressen / Old addresses" item in `web/datenschutz.html`
