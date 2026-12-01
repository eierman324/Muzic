// Statusseite: prüft Schritt für Schritt, ob MuzicStream gerade funktioniert.
// Läuft im Browser des Besuchers, weil Token und Entschlüsselung dort passieren.

import * as resolver from "./resolver.js";

const TEST_ID = "Jb6gcoR266U"; // Daft Punk – Around the World (Song, nicht Musikvideo)
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s ?? "").replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);

const ctx = {};
const CHECKS = [
  {
    group: "Worker",
    name: "Startseite laden",
    run: async () => {
      const r = await fetch("/api/home");
      const j = await r.json();
      if (!r.ok) throw new Error(j.error || r.status);
      return ["ok", `${j.sections.length} Abschnitte`];
    },
  },
  {
    group: "Worker",
    name: "Suche",
    run: async () => {
      const r = await fetch("/api/search?q=" + encodeURIComponent("daft punk"));
      const j = await r.json();
      if (!r.ok) throw new Error(j.error || r.status);
      const n = j.sections.reduce((a, s) => a + s.items.length, 0);
      return [n ? "ok" : "warn", `${n} Treffer`];
    },
  },
  {
    group: "Worker",
    name: "YouTube-Proxy",
    run: async () => {
      const r = await resolver.proxyFetch("https://music.youtube.com/");
      await r.body?.cancel();
      return [r.ok ? "ok" : "fail", `HTTP ${r.status}`];
    },
  },
  {
    group: "Wiedergabe (in diesem Browser)",
    name: "Innertube-Sitzung + Player-Skript",
    run: async () => {
      const yt = await resolver.innertube();
      ctx.yt = yt;
      const p = yt.session.player;
      if (!p) return ["fail", "Player-Skript nicht geladen"];
      return ["ok", `Player ${p.player_id || "?"}, sts ${p.signature_timestamp || "?"}`];
    },
  },
  {
    group: "Wiedergabe (in diesem Browser)",
    name: "BotGuard + Integrity-Token",
    run: async () => {
      ctx.minter = (await resolver.createMinter()).minter;
      return ["ok", "Browser von Google akzeptiert"];
    },
  },
  {
    group: "Wiedergabe (in diesem Browser)",
    name: "PO-Token erzeugen",
    run: async () => {
      if (!ctx.minter) return ["fail", "übersprungen (kein BotGuard)"];
      const t = await ctx.minter.mintAsWebsafeString(TEST_ID);
      return [t?.length > 50 ? "ok" : "warn", `${t?.length || 0} Zeichen`];
    },
  },
  {
    group: "Wiedergabe (in diesem Browser)",
    name: "Song auflösen + entschlüsseln",
    run: async () => {
      resolver.forget(TEST_ID);
      const s = await resolver.resolve(TEST_ID);
      ctx.source = s;
      return ["ok", `über ${s.client}, ${s.mime}, ${Math.round((s.length || 0) / 1024)} KB`];
    },
  },
  {
    group: "Wiedergabe (in diesem Browser)",
    name: "Vollständiger Stream (nach dem 1. MB)",
    run: async () => {
      if (!ctx.source) return ["fail", "übersprungen (keine URL)"];
      const r = await fetch("/api/stream?u=" + encodeURIComponent(ctx.source.url), { headers: { Range: "bytes=1500000-1599999" } });
      const len = (await r.arrayBuffer()).byteLength;
      if (r.status === 206 && len === 100000) return ["ok", "206, Daten kommen vollständig"];
      return ["fail", `HTTP ${r.status}, ${len} Bytes – YouTube lehnt den Stream ab`];
    },
  },
  {
    group: "Server-Clients (Fallback ohne Browser-Token)",
    name: "Clients von der Worker-IP",
    run: async () => {
      const r = await fetch("/api/debug?id=" + TEST_ID);
      const j = await r.json();
      const full = j.clients.filter((c) => c.fullStreamWorks).map((c) => c.client);
      const detail = j.clients.map((c) => `${c.client}: ${c.fullStreamWorks ? "voll" : c.ok ? "nur 1. MB" : c.error}`).join(" · ");
      return [full.length ? "ok" : "warn", detail];
    },
  },
];

const results = [];
let running = false;

function render() {
  let html = "";
  let group = "";
  CHECKS.forEach((c, i) => {
    if (c.group !== group) {
      group = c.group;
      html += `<div class="grp">${esc(group)}</div>`;
    }
    const r = results[i] || { state: "" };
    html += `<div class="check"><span class="dot ${r.state}"></span><div><b>${esc(c.name)}</b>${r.detail ? `<div class="det">${esc(r.detail)}</div>` : ""}</div><span class="ms">${r.ms != null ? r.ms + " ms" : ""}</span></div>`;
  });
  $("checks").innerHTML = html;
  $("log").textContent = resolver.resolverLog().join("\n") || "–";
}

function overall() {
  const play = results.slice(3, 8);
  const anyFail = results.some((r) => r?.state === "fail");
  const playOk = play.length === 5 && play.every((r) => r?.state === "ok");
  const serverOk = results[8]?.state === "ok";
  const el = $("overall");
  el.className = "overall " + (playOk ? "ok" : serverOk ? "warn" : anyFail ? "fail" : "warn");
  $("ovTitle").textContent = playOk ? "Alles funktioniert" : serverOk ? "Eingeschränkt" : "Wiedergabe gestört";
  $("ovSub").textContent = playOk
    ? "Suche und Wiedergabe laufen in diesem Browser."
    : serverOk
      ? "Browser-Token klappt nicht, aber der Server-Fallback liefert Streams."
      : "Songs lassen sich gerade nicht abspielen. Die roten Punkte zeigen, wo es hakt.";
}

async function runAll() {
  if (running) return;
  running = true;
  results.length = 0;
  Object.keys(ctx).forEach((k) => delete ctx[k]);
  $("overall").className = "overall run";
  $("ovTitle").textContent = "Prüfe …";
  for (let i = 0; i < CHECKS.length; i++) {
    results[i] = { state: "run" };
    render();
    const t0 = performance.now();
    try {
      const [state, detail] = await CHECKS[i].run();
      results[i] = { state, detail };
    } catch (e) {
      results[i] = { state: "fail", detail: e.message || String(e) };
    }
    results[i].ms = Math.round(performance.now() - t0);
    render();
  }
  overall();
  $("meta").innerHTML = `Geprüft ${new Date().toLocaleString("de-DE")} · <code>${esc(navigator.userAgent)}</code>${window.VERSIONS ? ` · youtubei.js ${esc(window.VERSIONS["youtubei.js"])} · bgutils-js ${esc(window.VERSIONS["bgutils-js"])}` : ""}`;
  running = false;
}

$("rerun").onclick = runAll;
$("copy").onclick = async () => {
  const lines = CHECKS.map((c, i) => `[${(results[i]?.state || "-").toUpperCase()}] ${c.name}: ${results[i]?.detail || ""} (${results[i]?.ms ?? "-"} ms)`);
  const txt = `MuzicStream Status ${new Date().toISOString()}\n${navigator.userAgent}\n\n${lines.join("\n")}\n\nProtokoll:\n${resolver.resolverLog().join("\n")}`;
  try {
    await navigator.clipboard.writeText(txt);
    $("copy").textContent = "Kopiert ✓";
  } catch {
    $("log").textContent = txt;
  }
  setTimeout(() => ($("copy").textContent = "Bericht kopieren"), 2000);
};

try {
  window.VERSIONS = await (await fetch("/vendor/versions.json")).json();
} catch {}
runAll();
