import { test } from "node:test";
import assert from "node:assert/strict";
import { isFree, seconds, plain } from "../src/util.js";

test("isFree lässt nur PD und CC0 durch", () => {
  for (const ok of ["Public domain", "CC0", "CC0 1.0", "PD-old", "pd", "http://creativecommons.org/publicdomain/zero/1.0/", "https://creativecommons.org/publicdomain/mark/1.0/"]) assert.ok(isFree(ok), ok);
  for (const no of ["CC BY 3.0", "CC BY-SA 4.0", "http://creativecommons.org/licenses/by/3.0/", "", null, undefined, "GFDL", "Copyrighted"]) assert.ok(!isFree(no), String(no));
});

test("seconds versteht Zahlen und Uhrzeiten", () => {
  assert.equal(seconds("123.6"), 124);
  assert.equal(seconds("2:03"), 123);
  assert.equal(seconds("1:02:03"), 3723);
  assert.equal(seconds(""), undefined);
});

test("plain entfernt HTML", () => {
  assert.equal(plain('<bdi><a href="x">Fr&eacute; Chopin</a></bdi> &amp; Co'), "Fr&eacute; Chopin & Co");
});
