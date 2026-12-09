// Lists English UI strings that have no German translation yet.
// Run: node scripts/i18n-missing.mjs   (exit code 1 when something is missing)
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

const root = new URL("..", import.meta.url).pathname.replace(/^\/(\w:)/, "$1");
const read = (p) => readFileSync(join(root, p), "utf8");
const unq = (s) => JSON.parse(`"${s}"`);
let missing = 0;

function report(name, used, known) {
  const miss = [...used].filter((s) => !known.has(s) && /[a-z]/i.test(s)).sort();
  miss.forEach((s) => console.log(`${name}: ${JSON.stringify(s)}`));
  missing += miss.length;
}

// Desktop: t!("...") and tr("...") in muzic-app, DE table in i18n.rs
{
  const dir = "desktop/crates/muzic-app/src";
  const de = read(`${dir}/i18n.rs`);
  const known = new Set([...de.matchAll(/^\s*\("((?:[^"\\]|\\.)*)",\s*"/gm)].map((m) => unq(m[1])));
  const used = new Set();
  for (const f of readdirSync(join(root, dir)).filter((f) => f.endsWith(".rs") && f !== "i18n.rs"))
    for (const m of read(`${dir}/${f}`).matchAll(/\b(?:t!|tr)\(\s*"((?:[^"\\]|\\.)*)"/g)) used.add(unq(m[1]));
  report("desktop", used, known);
}

// Web: t("...")/tr("...") in the JS modules, DE object in i18n.js
{
  const de = read("web/i18n.js");
  const body = de.slice(de.indexOf("const DE = {"), de.indexOf("\n};", de.indexOf("const DE = {")));
  const known = new Set([...body.matchAll(/^\s*("(?:[^"\\]|\\.)*"|[\w$]+)\s*:/gm)].map((m) => (m[1][0] === '"' ? JSON.parse(m[1]) : m[1])));
  const used = new Set();
  for (const f of readdirSync(join(root, "web")).filter((f) => f.endsWith(".js") && !f.includes(".test.") && f !== "i18n.js"))
    for (const m of read(`web/${f}`).matchAll(/\b(?:t|tr)\(\s*"((?:[^"\\]|\\.)*)"/g)) used.add(unq(m[1]));
  report("web", used, known);
}

if (missing) {
  console.log(`\n${missing} missing`);
  process.exit(1);
}
console.log("all translated");
