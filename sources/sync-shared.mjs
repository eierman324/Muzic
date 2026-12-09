// Keeps the shared parts of all sources identical and the list of sources up to date.
// The master copy is sources/commons: the SHARED block of commons.rs (from "// ==== SHARED ====" to the end)
// and everything from the line "[dependencies]" to the end of its Cargo.toml.
// From the manifests of all sources it writes sources/sources.json: every source with name, description,
// features, Cloudflare and folder flags. CI builds and releases the sources from it; the desktop app
// downloads them from those releases.
//
//   node sources/sync-shared.mjs          copy the shared parts, write the generated files
//   node sources/sync-shared.mjs --check  only check, exit code 1 if anything differs (used by CI)

import { readdirSync, readFileSync, writeFileSync, existsSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(fileURLToPath(import.meta.url));
const check = process.argv.includes("--check");
const MASTER = "commons";

const parts = [
  { file: (name) => `${name}.rs`, marker: "// ==== SHARED ====" },
  // On a line of its own, so a comment that mentions it does not count
  { file: () => "Cargo.toml", marker: "\n[dependencies]\n" },
];

const read = (path) => readFileSync(path, "utf8").replaceAll("\r\n", "\n");

const tail = (text, marker, path) => {
  const i = text.indexOf(marker);
  if (i < 0) throw new Error(`${path}: marker ${JSON.stringify(marker)} missing`);
  return [text.slice(0, i), text.slice(i)];
};

const sources = readdirSync(root, { withFileTypes: true })
  .filter((d) => d.isDirectory() && existsSync(join(root, d.name, "Cargo.toml")))
  .map((d) => d.name)
  .sort();

let differ = 0;
for (const { file, marker } of parts) {
  const masterPath = join(root, MASTER, file(MASTER));
  const [, shared] = tail(read(masterPath), marker, masterPath);
  for (const name of sources.filter((s) => s !== MASTER)) {
    const path = join(root, name, file(name));
    const [head, own] = tail(read(path), marker, path);
    if (own === shared) continue;
    differ++;
    if (check) console.error(`${name}/${file(name)} differs from ${MASTER}/${file(MASTER)}`);
    else {
      writeFileSync(path, head + shared);
      console.log(`updated ${name}/${file(name)}`);
    }
  }
}

// ---------- generated files ----------

/** The constants of `pub mod manifest` in <name>.rs. */
function manifestOf(name) {
  const path = join(root, name, `${name}.rs`);
  const block = read(path).match(/pub mod manifest \{([\s\S]*?\n)\}/)?.[1];
  if (!block) throw new Error(`${path}: "pub mod manifest" missing`);
  const raw = (key) => {
    const m = block.match(new RegExp(`pub const ${key}: [^=]+= ([\\s\\S]*?);\\n`));
    if (!m) throw new Error(`${path}: manifest::${key} missing`);
    return m[1].trim();
  };
  const strs = (key) => [...raw(key).matchAll(/"((?:[^"\\]|\\.)*)"/g)].map((m) => JSON.parse(`"${m[1]}"`));
  return {
    id: name,
    name: JSON.parse(raw("NAME")),
    short: JSON.parse(raw("SHORT")),
    description: JSON.parse(raw("DESCRIPTION")),
    features: strs("FEATURES"),
    cloudflare: raw("CLOUDFLARE") === "true",
    folder: raw("FOLDER") === "true",
    vars: strs("VARS"),
    port: Number(raw("PORT")),
    ...(/pub const SETUP:/.test(block) && { setup: JSON.parse(raw("SETUP")) }),
  };
}

const manifests = sources.map(manifestOf);

const generated = [
  [join(root, "sources.json"), () => JSON.stringify(manifests, null, 2) + "\n"],
];
for (const [path, make] of generated) {
  const old = existsSync(path) ? read(path) : "";
  const next = make(old);
  if (old === next) continue;
  differ++;
  if (check) console.error(`${path} is out of date`);
  else {
    writeFileSync(path, next);
    console.log(`wrote ${path}`);
  }
}

if (check && differ) {
  console.error("Run: node sources/sync-shared.mjs");
  process.exit(1);
}
if (!differ) console.log(`shared parts and generated files up to date (${sources.length} sources)`);
