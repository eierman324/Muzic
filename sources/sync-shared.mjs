// Keeps the shared parts of all sources identical.
// The master copy is sources/commons: the SHARED block of commons.rs (from "// ==== SHARED ====" to the end)
// and everything from "[dependencies]" to the end of its Cargo.toml.
//
//   node sources/sync-shared.mjs          copy the shared parts into every other source
//   node sources/sync-shared.mjs --check  only check, exit code 1 if a source differs (used by CI)

import { readdirSync, readFileSync, writeFileSync, existsSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(fileURLToPath(import.meta.url));
const check = process.argv.includes("--check");
const MASTER = "commons";

const parts = [
  { file: (name) => `${name}.rs`, marker: "// ==== SHARED ====" },
  { file: () => "Cargo.toml", marker: "[dependencies]" },
];

const tail = (text, marker, path) => {
  const i = text.indexOf(marker);
  if (i < 0) throw new Error(`${path}: marker "${marker}" missing`);
  return [text.slice(0, i), text.slice(i)];
};

const sources = readdirSync(root, { withFileTypes: true })
  .filter((d) => d.isDirectory() && existsSync(join(root, d.name, "Cargo.toml")))
  .map((d) => d.name);

let differ = 0;
for (const { file, marker } of parts) {
  const masterPath = join(root, MASTER, file(MASTER));
  const [, shared] = tail(readFileSync(masterPath, "utf8"), marker, masterPath);
  for (const name of sources.filter((s) => s !== MASTER)) {
    const path = join(root, name, file(name));
    const [head, own] = tail(readFileSync(path, "utf8"), marker, path);
    if (own === shared) continue;
    differ++;
    if (check) console.error(`${name}/${file(name)} differs from ${MASTER}/${file(MASTER)}`);
    else {
      writeFileSync(path, head + shared);
      console.log(`updated ${name}/${file(name)}`);
    }
  }
}
if (check && differ) {
  console.error("Run: node sources/sync-shared.mjs");
  process.exit(1);
}
if (!differ) console.log(`shared parts identical in ${sources.length} sources`);
