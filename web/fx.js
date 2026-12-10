// Equalizer and effects (#66), like Riff's audio engine (Web Audio API): 10-band EQ with presets,
// normalization, crossfade, speed, pitch, reverb, echo, distortion and mono. Saved per device.
// Same settings and presets as desktop/crates/muzic-core/src/fx.rs.
// Effects need the source to allow CORS (audio.crossOrigin = "anonymous"); the graph is only built
// once an effect is switched on.

const KEY = "ms:audioFx";
export const BANDS = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
export const PRESETS = {
  Flat: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
  "Bass boost": [6, 5, 4, 2, 0.5, 0, 0, 0, 0, 0],
  "Treble boost": [0, 0, 0, 0, 0, 0.5, 2, 4, 5, 6],
  Vocal: [-2, -2, -1, 1, 3, 4, 3.5, 2, 0, -1],
  Speech: [-6, -4, -1, 2, 4, 4, 3, 1, -2, -4],
  Rock: [4.5, 3.5, 2, 0.5, -1, -0.5, 1, 2.5, 3.5, 4],
  Pop: [-1, 0.5, 2, 3.5, 3.5, 2, 0.5, -0.5, -1, -1],
  Electronic: [4.5, 4, 1.5, 0, -1.5, 1.5, 0.5, 1.5, 4, 4.5],
  Classical: [4, 3, 2, 1.5, -1, -1, 0, 2, 3, 3.5],
  Jazz: [3, 2, 1, 2, -1.5, -1.5, 0, 1.5, 2.5, 3],
  "Hip-hop": [5, 4.5, 1.5, 3, -1, -1, 1.5, -0.5, 1.5, 3],
  Loudness: [5, 3.5, 0, 0, -2, 0, -1, -3, 4, 1],
};
// The current stream comes in real time, one at a time (e.g. a source that streams in real time): no crossfade, no other tempo
let exclusive = false;
const DEFAULT = { eq: PRESETS.Flat, preset: "Flat", custom: [], normalize: false, crossfade: 0, speed: 1, pitch: 0, reverb: 0, echo: 0, distortion: 0, mono: false, boost: false };

export let fx = { ...DEFAULT, ...JSON.parse(localStorage.getItem(KEY) || "{}") };
const save = () => localStorage.setItem(KEY, JSON.stringify(fx));

let audio;
let onNext;
let g = null; // the Web Audio graph, once built
let gain = 1; // volume above 100 % (audio.volume stops at 1)

/** Hooks the effects to the player's audio element; `next` starts the next song (crossfade). */
export function init(el, next) {
  audio = el;
  onNext = next;
  audio.addEventListener("loadstart", () => (fading = false));
  audio.addEventListener("timeupdate", crossfadeTick);
  apply();
}

const needsGraph = () => gain > 1 || fx.eq.some((v) => v) || fx.normalize || fx.crossfade > 0 || fx.reverb || fx.echo || fx.distortion || fx.mono;

function build() {
  const ctx = new AudioContext();
  // From now on the audio must come with CORS; a loaded song is fetched again at the same time
  if (audio.crossOrigin !== "anonymous") {
    audio.crossOrigin = "anonymous";
    const src = audio.getAttribute("src");
    if (src) {
      const t = audio.currentTime;
      const playing = !audio.paused;
      audio.src = src;
      audio.currentTime = t;
      if (playing) audio.play().catch(() => {});
    }
  }
  const node = (n) => n;
  const source = ctx.createMediaElementSource(audio);
  const mono = ctx.createGain();
  const eq = BANDS.map((f) => {
    const b = ctx.createBiquadFilter();
    b.type = "peaking";
    b.frequency.value = f;
    b.Q.value = 1.1;
    return b;
  });
  const dry = ctx.createGain();
  const shaper = ctx.createWaveShaper();
  shaper.oversample = "none";
  const distGain = ctx.createGain();
  // Riff: delay 300 ms, feedback 0.35
  const delay = ctx.createDelay(1);
  delay.delayTime.value = 0.3;
  const feedback = ctx.createGain();
  feedback.gain.value = 0.35;
  const delayGain = ctx.createGain();
  const conv = ctx.createConvolver();
  conv.buffer = impulse(ctx, 2.5, 3);
  const revGain = ctx.createGain();
  const master = ctx.createGain();
  const comp = ctx.createDynamicsCompressor();
  const makeup = ctx.createGain();
  const fade = ctx.createGain();
  const vol = ctx.createGain();
  source.connect(mono);
  [mono, ...eq].reduce((a, b) => (a.connect(b), b));
  const out = eq[eq.length - 1];
  out.connect(dry).connect(master);
  out.connect(shaper).connect(distGain).connect(master);
  out.connect(delay);
  delay.connect(feedback).connect(delay);
  delay.connect(delayGain).connect(master);
  out.connect(conv).connect(revGain).connect(master);
  master.connect(comp).connect(makeup).connect(fade).connect(vol).connect(ctx.destination);
  node(g = { ctx, mono, eq, shaper, distGain, delayGain, revGain, comp, makeup, fade, vol });
  audio.addEventListener("play", () => ctx.state === "suspended" && ctx.resume());
  // A running context keeps the output open, and many devices hiss while it is; off while nothing plays
  for (const e of ["pause", "ended", "emptied"]) audio.addEventListener(e, () => ctx.state === "running" && ctx.suspend());
  if (audio.paused) ctx.suspend();
}

/**
 * Decodes an audio file and renders it with the current equalizer and effects (no crossfade,
 * no volume) into a WAV file (32-bit float, lossless after the effects).
 * shortcut: speed also shifts the pitch here (no time stretching offline); fine for now.
 */
export async function renderWav(data) {
  const rate = fx.speed * Math.pow(2, fx.pitch / 12);
  const src = await new AudioContext().decodeAudioData(data);
  const tail = (fx.reverb ? 2.5 : 0) + (fx.echo ? 3 : 0);
  const ctx = new OfflineAudioContext(2, Math.ceil((src.duration / rate + tail) * src.sampleRate), src.sampleRate);
  const node = ctx.createBufferSource();
  node.buffer = src;
  node.playbackRate.value = rate;
  const mono = ctx.createGain();
  mono.channelCount = fx.mono ? 1 : 2;
  mono.channelCountMode = fx.mono ? "explicit" : "max";
  const eq = BANDS.map((hz, i) => {
    const b = ctx.createBiquadFilter();
    b.type = "peaking";
    b.frequency.value = hz;
    b.Q.value = 1.1;
    b.gain.value = fx.eq[i] || 0;
    return b;
  });
  const master = ctx.createGain();
  node.connect(mono);
  [mono, ...eq].reduce((a, b) => (a.connect(b), b));
  const out = eq[eq.length - 1];
  out.connect(master);
  if (fx.distortion) {
    const sh = Object.assign(ctx.createWaveShaper(), { curve: distortionCurve(fx.distortion) });
    const dg = ctx.createGain();
    dg.gain.value = (fx.distortion / 100) * 0.75;
    out.connect(sh).connect(dg).connect(master);
  }
  if (fx.echo) {
    const delay = ctx.createDelay(1);
    delay.delayTime.value = 0.3;
    const fb = ctx.createGain();
    fb.gain.value = 0.35;
    const dg = ctx.createGain();
    dg.gain.value = fx.echo / 100;
    out.connect(delay);
    delay.connect(fb).connect(delay);
    delay.connect(dg).connect(master);
  }
  if (fx.reverb) {
    const conv = ctx.createConvolver();
    conv.buffer = impulse(ctx, 2.5, 3);
    const rg = ctx.createGain();
    rg.gain.value = fx.reverb / 100;
    out.connect(conv).connect(rg).connect(master);
  }
  let end = master;
  if (fx.normalize) {
    const c = ctx.createDynamicsCompressor();
    [c.threshold.value, c.knee.value, c.ratio.value, c.attack.value, c.release.value] = [-24, 12, 4, 0.01, 0.25];
    const mk = ctx.createGain();
    mk.gain.value = 1.6;
    end = end.connect(c).connect(mk);
  }
  end.connect(ctx.destination);
  node.start();
  return wav(await ctx.startRendering());
}

/** AudioBuffer → WAV (IEEE float). */
export function wav(buf) {
  const ch = buf.numberOfChannels;
  const n = buf.length;
  const v = new DataView(new ArrayBuffer(44 + n * ch * 4));
  const str = (o, s) => [...s].forEach((c, i) => v.setUint8(o + i, c.charCodeAt(0)));
  str(0, "RIFF");
  v.setUint32(4, 36 + n * ch * 4, true);
  str(8, "WAVEfmt ");
  v.setUint32(16, 16, true);
  v.setUint16(20, 3, true); // IEEE float
  v.setUint16(22, ch, true);
  v.setUint32(24, buf.sampleRate, true);
  v.setUint32(28, buf.sampleRate * ch * 4, true);
  v.setUint16(32, ch * 4, true);
  v.setUint16(34, 32, true);
  str(36, "data");
  v.setUint32(40, n * ch * 4, true);
  const data = [...Array(ch)].map((_, c) => buf.getChannelData(c));
  for (let i = 0, o = 44; i < n; i++) for (let c = 0; c < ch; c++, o += 4) v.setFloat32(o, data[c][i], true);
  return new Blob([v], { type: "audio/wav" });
}

/** Reverb impulse: decaying noise (as Riff's `_createReverbImpulse`). */
function impulse(ctx, secs, decay) {
  const n = Math.floor(ctx.sampleRate * secs);
  const buf = ctx.createBuffer(2, n, ctx.sampleRate);
  for (let c = 0; c < 2; c++) {
    const d = buf.getChannelData(c);
    for (let i = 0; i < n; i++) d[i] = (Math.random() * 2 - 1) * Math.pow(1 - i / n, decay);
  }
  return buf;
}

function distortionCurve(amount) {
  const k = amount * 4;
  const n = 1024;
  const c = new Float32Array(n);
  for (let i = 0; i < n; i++) {
    const x = (i * 2) / n - 1;
    c[i] = ((3 + k) * x * 20 * (Math.PI / 180)) / (Math.PI + k * Math.abs(x));
  }
  return c;
}

/** Applies the settings (builds the graph when an effect is on). */
export function apply() {
  if (!audio) return;
  // Pitch as in Riff: playback faster/slower without keeping the pitch
  const shift = Math.pow(2, fx.pitch / 12);
  audio.preservesPitch = fx.pitch === 0;
  // An exclusive stream comes in real time: it cannot play faster or slower
  audio.playbackRate = exclusive ? 1 : fx.speed * shift;
  if (!g && needsGraph()) build();
  if (!g) return;
  const t = g.ctx.currentTime;
  g.eq.forEach((b, i) => b.gain.setTargetAtTime(fx.eq[i] || 0, t, 0.02));
  g.vol.gain.setTargetAtTime(gain, t, 0.02);
  g.mono.channelCount = fx.mono ? 1 : 2;
  g.mono.channelCountMode = fx.mono ? "explicit" : "max";
  g.shaper.curve = distortionCurve(fx.distortion);
  g.distGain.gain.value = (fx.distortion / 100) * 0.75;
  g.delayGain.gain.value = fx.echo / 100;
  g.revGain.gain.value = fx.reverb / 100;
  const c = g.comp;
  if (fx.normalize) {
    c.threshold.value = -24;
    c.knee.value = 12;
    c.ratio.value = 4;
    c.attack.value = 0.01;
    c.release.value = 0.25;
    g.makeup.gain.value = 1.6;
  } else {
    c.threshold.value = 0;
    c.ratio.value = 1;
    g.makeup.gain.value = 1;
  }
}

export function set(changes) {
  Object.assign(fx, changes);
  save();
  apply();
}
export const presets = () => ({ ...PRESETS, ...Object.fromEntries(fx.custom) });
export function usePreset(name) {
  const p = presets()[name];
  if (p) set({ eq: [...p], preset: name });
}
export function savePreset(name) {
  name = name.trim();
  if (!name || PRESETS[name]) return;
  set({ custom: [...fx.custom.filter(([n]) => n !== name), [name, [...fx.eq]]], preset: name });
}
export function deletePreset(name) {
  set({ custom: fx.custom.filter(([n]) => n !== name), preset: fx.preset === name ? "" : fx.preset });
}
export const reset = () => set({ ...DEFAULT, custom: fx.custom, boost: fx.boost });
/** Volume factor above 1 (up to 10); needs the graph, so the source must allow CORS. */
export function setGain(x) {
  if (x === gain) return;
  gain = x;
  apply();
}
// Marks the button: only effects that change the song itself; EQ, normalize, mono and crossfade stay unmarked
export const active = () => fx.speed !== 1 || fx.pitch !== 0 || fx.reverb > 0 || fx.echo > 0 || fx.distortion > 0;

// ---------- Crossfade (as in Riff: the old song plays on in a second element and fades out) ----------
let fading = false;
export const setExclusive = (on) => {
  exclusive = on;
  apply();
};
function crossfadeTick() {
  const x = exclusive ? 0 : fx.crossfade;
  const dur = audio.duration;
  if (!g || !x || fading || audio.paused || audio.loop || !isFinite(dur) || dur < Math.max(2 * x, 20) || audio.currentTime < dur - x) return;
  fading = true;
  const tail = new Audio();
  tail.crossOrigin = "anonymous";
  tail.src = audio.currentSrc;
  tail.currentTime = audio.currentTime;
  tail.volume = audio.volume;
  tail.playbackRate = audio.playbackRate;
  tail.play().catch(() => {});
  const start = performance.now();
  const v0 = tail.volume;
  const timer = setInterval(() => {
    const f = Math.min(1, (performance.now() - start) / (x * 1000));
    tail.volume = v0 * (1 - f);
    if (f >= 1) {
      clearInterval(timer);
      tail.pause();
      tail.src = "";
    }
  }, 50);
  // The new song comes in
  const t = g.ctx.currentTime;
  g.fade.gain.cancelScheduledValues(t);
  g.fade.gain.setValueAtTime(0.0001, t);
  g.fade.gain.exponentialRampToValueAtTime(1, t + x);
  onNext();
}
