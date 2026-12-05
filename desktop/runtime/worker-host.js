// Startet eine Muzic-Quelle, die als Cloudflare Worker geschrieben ist (z. B. sources/open),
// als lokalen Server unter Deno. Aufruf (aus der Desktop-App):
//   deno run --allow-net --allow-env --allow-read worker-host.js <pfad/zu/index.js>
// Umgebung: PORT, WORKER_ENV (JSON mit den Worker-Variablen, z. B. {"CATALOG":"commons"}).

const [entry] = Deno.args;
if (!entry) {
  console.error("Aufruf: worker-host.js <worker-modul>");
  Deno.exit(2);
}

const url = /^[a-z]+:/i.test(entry) && !/^[a-z]:[\\/]/i.test(entry) ? entry : new URL(`file:///${entry.replace(/\\/g, "/").replace(/^\/+/, "")}`).href;
const worker = (await import(url)).default;
const env = JSON.parse(Deno.env.get("WORKER_ENV") || "{}");
const ctx = { waitUntil() {}, passThroughOnException() {} };
const port = Number(Deno.env.get("PORT")) || 8787;

Deno.serve(
  {
    hostname: "127.0.0.1",
    port,
    onListen: ({ port }) => console.log(`muzic-source listening ${port}`),
  },
  async (req) => {
    try {
      return await worker.fetch(req, env, ctx);
    } catch (e) {
      console.error(e);
      return new Response(JSON.stringify({ error: String(e?.message || e) }), {
        status: 500,
        headers: { "Content-Type": "application/json", "Access-Control-Allow-Origin": "*" },
      });
    }
  },
);
