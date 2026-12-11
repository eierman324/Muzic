// node web/songid.test.mjs – the same cases as the tests in desktop/crates/muzic-core/src/songid.rs
import assert from "node:assert/strict";
import { normalizeLink, idOf, linkOf, songLink, isOldKey } from "./songid.js";

const cases = [
  ["https://open.spotify.com/intl-de/track/4uLU6hMCjMI75M1A2tKUQC?si=abc", "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC"],
  ["http://WWW.YouTube.com/watch?v=dQw4w9WgXcQ&list=x#t=3", "https://music.youtube.com/watch?v=dQw4w9WgXcQ"],
  ["https://youtu.be/dQw4w9WgXcQ?t=1", "https://music.youtube.com/watch?v=dQw4w9WgXcQ"],
  ["https://m.audius.co/artist/song/", "https://audius.co/artist/song"],
  ["https://commons.wikimedia.org/wiki/File:A_B.ogg", "https://commons.wikimedia.org/wiki/File:A_B.ogg"],
  ["https://deezer.com/track/3135553?utm_source=x", "https://www.deezer.com/track/3135553"],
  ["https://music.apple.com/de/album/one-more-time/697194953?i=697195462&uo=4", "https://music.apple.com/de/album/one-more-time/697194953?i=697195462"],
];
for (const [input, want] of cases) assert.equal(normalizeLink(input), want, input);
assert.equal(normalizeLink("ftp://x/y"), null);

const link = "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC";
assert.equal(idOf(link), "b3Blbi5zcG90aWZ5LmNvbS90cmFjay80dUxVNmhNQ2pNSTc1TTFBMnRLVVFD");
for (const l of [link, "https://a.b/c", "https://a.b/cd", "https://a.b/cde", "https://x.org/track/%C3%A4%20b"]) assert.equal(linkOf(idOf(l)), l);
assert.ok(!idOf(link).includes("~") && isOldKey("s1abc~42"));

assert.equal(songLink("https://s.org/audius/", "1", "https://audius.co/a/b?x=1"), "https://audius.co/a/b");
assert.equal(songLink("https://s.org/", "1", null, "dQw4w9WgXcQ"), "https://music.youtube.com/watch?v=dQw4w9WgXcQ");
assert.equal(songLink("http://localhost:8787", "a b/c", null, null), "https://localhost:8787/track/a%20b%2Fc");
// Characters encodeURIComponent keeps but Rust encodes
assert.equal(songLink("https://s.org/", "a~b(c)", null, null), "https://s.org/track/a%7Eb%28c%29");
console.log("songid: ok");
