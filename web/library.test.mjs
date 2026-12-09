// node web/library.test.mjs
import assert from "node:assert/strict";
import { applyRecords, exportLibrary, importLibrary, toRecords, upgrade } from "./library.js";
import { songLink, idOf } from "./songid.js";

const song = (srcId, url, id) => {
  const link = songLink(url, id);
  return {
    type: "song",
    key: idOf(link),
    link,
    title: `Song ${id}`,
    artists: [{ name: "A", ref: `artist~${srcId}~a~1` }],
    subtitle: "A",
    dur: 100,
    alts: [{ src: srcId, id }],
  };
};

// Same source, different local numbers on the two devices
const aSrc = [{ id: "s1", url: "https://x.org/" }, { id: "s2", url: "https://gone.org/" }];
const bSrc = [{ id: "q9", url: "https://x.org/" }];
const a = {
  songs: [song("s1", "https://x.org/", "1"), song("s2", "https://gone.org/", "3")],
  saved: [{ type: "album", ref: "album~s1~al1", title: "Album", subtitle: "A", thumb: "c" }],
  history: [{ item: song("s1", "https://x.org/", "2"), at: 50_000 }],
};
const file = exportLibrary(a, aSrc, 100_000);
assert.ok(file.includes('"artist~https://x.org/~a~1"'), file);

const b = { songs: [], saved: [], history: [{ item: song("q9", "https://x.org/", "9"), at: 80_000 }] };
const stats = importLibrary(file, b, bSrc, { fmtDur: (d) => (d ? "1:40" : undefined) });
assert.deepEqual(stats, { favorites: 2, saved: 1, history: 1, playlists: 0, songs: 0 });
assert.equal(b.songs[0].alts[0].src, "q9");
assert.equal(b.songs[0].artists[0].ref, "artist~q9~a~1");
assert.equal(b.songs[0].duration, "1:40");
// The source of the second song is unknown on device B: no location, still a favorite
assert.equal(b.songs[1].alts.length, 0);
assert.deepEqual(b.saved[0], { type: "album", ref: "album~q9~al1", title: "Album", subtitle: "A", label: "album", thumb: "c", src: "q9", addedAt: 100_000 });
// Newest first
assert.deepEqual(b.history.map((h) => h.at), [80_000, 50_000]);

// A second import adds nothing
assert.deepEqual(importLibrary(file, b, bSrc), { favorites: 0, saved: 0, history: 0, playlists: 0, songs: 0 });
assert.throws(() => importLibrary('{"x":1}', b, bSrc));
assert.throws(() => importLibrary("not json", b, bSrc));

// Spotify pages (refs from the backend) keep their address in the file
const sp = { songs: [], saved: [{ type: "album", ref: "album~spotify~6eUW0wxWtzkFdaEFsTJto6", title: "W", subtitle: "", thumb: "c" }], history: [] };
const spFile = exportLibrary(sp, aSrc, 100_000);
assert.ok(spFile.includes('"album~https://open.spotify.com/~6eUW0wxWtzkFdaEFsTJto6"'), spFile);
const sp2 = { songs: [], saved: [], history: [] };
importLibrary(spFile, sp2, bSrc);
assert.equal(sp2.saved[0].ref, "album~spotify~6eUW0wxWtzkFdaEFsTJto6");

// Playlists: an unknown uid is added, a known one gets the missing songs
const pl = { uid: "u1", name: "Mix", createdAt: 7_000, songs: [song("s1", "https://x.org/", "1"), song("s1", "https://x.org/", "2")] };
const plFile = exportLibrary({ songs: [], saved: [], history: [], playlists: [pl] }, aSrc, 100_000);
const c = { songs: [], saved: [], history: [], playlists: [{ uid: "u1", name: "Mein Mix", createdAt: 1, songs: [song("q9", "https://x.org/", "2")] }] };
assert.deepEqual(importLibrary(plFile, c, bSrc), { favorites: 0, saved: 0, history: 0, playlists: 0, songs: 1 });
assert.deepEqual(c.playlists[0].songs.map((t) => t.title), ["Song 2", "Song 1"]);
const d = { songs: [], saved: [], history: [] };
assert.equal(importLibrary(plFile, d, bSrc).playlists, 1);
assert.deepEqual([d.playlists[0].name, d.playlists[0].createdAt, d.playlists[0].songs[0].alts[0].src], ["Mix", 7_000, "q9"]);

// Sync records: device A → backend → device B (other local source numbers)
{
  const libA = { songs: [{ ...song("s1", "https://x.org/", "1"), addedAt: 5_000 }], saved: [{ type: "album", ref: "album~s1~al1", title: "Al", subtitle: "", thumb: "c" }], history: [{ item: song("s1", "https://x.org/", "2"), at: 9_000 }], playlists: [{ uid: "u1", name: "Mix", createdAt: 1_000, songs: [song("s1", "https://x.org/", "1")] }] };
  const recs = toRecords(libA, aSrc);
  assert.deepEqual([...recs.keys()].map((k) => k.split("/")[0]), ["favorites", "saved", "playlists", "history"]);
  assert.ok(recs.has("saved/album~https://x.org/~al1"));
  assert.equal(recs.get(`favorites/${libA.songs[0].key}`).data.at, 5);
  const libB = { songs: [], saved: [], history: [], playlists: [{ uid: "u1", name: "Mix", createdAt: 1_000, songs: [song("q9", "https://x.org/", "7")] }] };
  const done = applyRecords(libB, [...recs.values()], bSrc, { merge: true });
  assert.equal(done.length, 4);
  assert.equal(libB.songs[0].alts[0].src, "q9");
  assert.equal(libB.saved[0].ref, "album~q9~al1");
  assert.equal(libB.history[0].at, 9_000);
  // First sync: songs of both sides stay in the playlist
  assert.deepEqual(libB.playlists[0].songs.map((t) => t.title), ["Song 1", "Song 7"]);
  // Back on device B the records are the same as on device A
  assert.deepEqual(toRecords(libB, bSrc).get(`favorites/${libA.songs[0].key}`), recs.get(`favorites/${libA.songs[0].key}`));
  // Later changes replace, deletions remove
  applyRecords(libB, [{ collection: "playlists", id: "u1", updated: 2, data: { ...recs.get("playlists/u1").data, name: "Neu" } }, { collection: "saved", id: "album~https://x.org/~al1", updated: 2, deleted: true }], bSrc);
  assert.deepEqual([libB.playlists[0].name, libB.playlists[0].songs.length, libB.saved.length], ["Neu", 1, 0]);
}

// Old keys
const old = { key: "s1~7", title: "T", alts: [{ src: "s1", id: "7" }] };
assert.equal(upgrade(old, aSrc).link, "https://x.org/track/7");
assert.equal(upgrade(old, aSrc).key, idOf("https://x.org/track/7"));
assert.equal(upgrade({ ...old, key: "s5~7" }, aSrc).key, "s5~7");
const fresh = song("s1", "https://x.org/", "1");
assert.equal(upgrade(fresh, aSrc), fresh);
// Own equalizer presets
const pa = { songs: [], saved: [], history: [], eqPresets: [["Mine", Array(10).fill(2)]] };
const pr = toRecords(pa, aSrc).get("settings/eqPreset:Mine");
assert.deepEqual(pr.data, { name: "Mine", eq: Array(10).fill(2) });
const pb = { songs: [], saved: [], history: [], eqPresets: [["Other", Array(10).fill(0)]] };
applyRecords(pb, [pr], bSrc);
assert.deepEqual(pb.eqPresets.map(([n]) => n), ["Other", "Mine"]);
applyRecords(pb, [{ collection: "settings", id: "eqPreset:Mine", updated: 2, deleted: true }], bSrc);
assert.deepEqual(pb.eqPresets.map(([n]) => n), ["Other"]);

console.log("library: ok");
