// node --test web/listfile.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { parseList, itemSong } from "./listfile.js";

test("m3u", () => {
  const items = parseList("#EXTM3U\n#EXTINF:214,Rick Astley - Never Gonna Give You Up\nmusic/rick.mp3\nC:\\Music\\Queen - Bohemian Rhapsody.flac\n");
  assert.deepEqual(items[0], { title: "Never Gonna Give You Up", artist: "Rick Astley", dur: 214 });
  assert.deepEqual(items[1], { title: "Bohemian Rhapsody", artist: "Queen" });
});

test("csv", () => {
  const [a] = parseList('Link,Track Name,Artist Name(s),Album Name,Duration (ms),ISRC\nhttps://www.deezer.com/track/3135556,"Never Gonna Give You Up",Rick Astley,Whenever You Need Somebody,213573,GBARL9300135\n');
  assert.equal(a.link, "https://www.deezer.com/track/3135556");
  assert.equal(a.isrc, "GBARL9300135");
  assert.ok(Math.abs(a.dur - 213.573) < 0.01);
  const [b] = parseList('Titel;Interpret;Dauer\n"Song; mit Semikolon";Band;3:35\n');
  assert.deepEqual(b, { title: "Song; mit Semikolon", artist: "Band", dur: 215 });
});

test("Exportify: the track URI is the link, the song comes without a lookup", () => {
  const [it] = parseList('Track URI,Track Name,Artist Name(s),Duration (ms)\nspotify:track:7xLbQTeLpeqlxxTPLSiM20,"aç bleiben","Pashanim;RB030",123640\n');
  assert.equal(it.link, "https://open.spotify.com/track/7xLbQTeLpeqlxxTPLSiM20");
  assert.equal(it.artist, "Pashanim");
  const s = itemSong(it, (d) => `${Math.round(d)}s`);
  assert.deepEqual([s.type, s.title, s.artists[0].name, s.duration, s.alts.length], ["song", "aç bleiben", "Pashanim", "124s", 0]);
  assert.equal(itemSong({ title: "No link", artist: "x" }), null);
});
