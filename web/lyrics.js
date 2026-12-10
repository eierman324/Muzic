// Lyrics in the full-screen player (#31), from sources with the `lyrics` feature (docs/SOURCE-API.md).
// Word-synced lyrics light up word by word, line-synced line by line; a click on a line seeks there.

import * as S from "./sources.js";
import { t as tr } from "./i18n.js";

const KEY = "ms:lyricsPick"; // chosen candidate per song ("wrong lyrics" → next one)
const picks = JSON.parse(localStorage.getItem(KEY) || "{}");

const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

let box, now, seek; // container, () => ms, (ms) => void
let song = null;
let data = null;
let token = 0;
let active = -1;
let userScroll = 0;
let raf = 0;

/** Sets up the lyrics view in `el`; `getMs` reads the playback position, `seekMs` jumps. */
export function init(el, getMs, seekMs) {
  box = el;
  now = getMs;
  seek = seekMs;
  box.addEventListener("click", (e) => {
    if (e.target.closest("[data-next]")) return next();
    const line = e.target.closest("[data-t]");
    if (line) seek(+line.dataset.t);
  });
  // The user scrolls: no automatic scrolling for a moment
  box.addEventListener("wheel", () => (userScroll = Date.now()), { passive: true });
  box.addEventListener("touchmove", () => (userScroll = Date.now()), { passive: true });
}

/** Shows the lyrics of `s` (loads them when the song changed). */
export async function show(s) {
  if (!box) return;
  if (s && s.key === song?.key) return data !== undefined && render();
  song = s;
  data = undefined;
  active = -1;
  const my = ++token;
  if (!s) return (box.innerHTML = "");
  if (!S.has("lyrics")) return msg(tr("Lyrics need a source with the lyrics feature"));
  msg(tr("Loading lyrics …"));
  box.classList.add("wait"); // the player stays centred until they are there
  try {
    const r = await S.lyrics(s, picks[s.key] || 0);
    if (my !== token) return;
    data = r;
  } catch {
    if (my !== token) return;
    data = null;
  }
  render();
}

async function next() {
  if (!song || !data) return;
  const n = (data.n + 1) % Math.max(1, data.candidates);
  picks[song.key] = n;
  localStorage.setItem(KEY, JSON.stringify(picks));
  data = undefined;
  const s = song;
  song = null;
  show(s);
}

function msg(text) {
  box.classList.remove("wait");
  box.innerHTML = `<div class="lyr-empty">${esc(text)}</div>`;
}

function render() {
  if (data === undefined) return;
  box.classList.remove("wait");
  if (!data) return msg(tr("No lyrics available"));
  const foot = `<div class="lyr-foot">${esc(tr("Lyrics: {name}", { name: data.provider }))}${data.candidates > 1 ? ` · <button data-next>${esc(tr("Wrong lyrics? Show other ones"))}</button>` : ""}</div>`;
  const dir = data.rtl ? ` dir="rtl"` : "";
  if (data.sync === "none" || !data.lines?.length) {
    box.innerHTML = `<div class="lyr plain"${dir}>${esc(data.plain || "").replace(/\n/g, "<br>")}</div>${foot}`;
    return;
  }
  box.innerHTML =
    `<div class="lyr ${data.sync}"${dir}>` +
    data.lines
      .map((l) => `<p data-t="${l.t}">${l.words?.length ? l.words.map((w, k) => `<span data-w="${w.t}" style="--d:${Math.max(0, (l.words[k + 1]?.t ?? w.end ?? w.t + 300) - w.t)}ms">${esc(w.text)}</span>`).join("") : esc(l.text) || "♪"}</p>`)
      .join("") +
    `</div>${foot}`;
  active = -1;
  tick();
}

/** Highlights the current line (and word); runs every frame while the view is visible. */
function tick() {
  cancelAnimationFrame(raf);
  if (!data?.lines?.length || data.sync === "none" || !box.isConnected || box.offsetParent === null) return;
  const ms = now();
  const lines = data.lines;
  let i = -1;
  for (let k = 0; k < lines.length && lines[k].t <= ms + 150; k++) i = k;
  const ps = box.querySelectorAll(".lyr p");
  if (i !== active) {
    ps[active]?.classList.remove("on");
    ps.forEach((p, k) => p.classList.toggle("past", k < i));
    active = i;
    const p = ps[i];
    if (p) {
      p.classList.add("on");
      // Scroll only the lyrics box (scrollIntoView would move the whole page too)
      if (Date.now() - userScroll > 3000) box.scrollTo({ top: p.offsetTop - box.clientHeight * 0.3, behavior: "smooth" });
    }
  }
  if (data.sync === "word" && ps[i]) {
    // Each word lights up as a whole once it is sung
    for (const w of ps[i].children) w.classList.toggle("sung", ms >= +w.dataset.w);
  }
  raf = requestAnimationFrame(tick);
}

/** Restart the highlight loop (after the view became visible or playback continued). */
export const resume = () => tick();
