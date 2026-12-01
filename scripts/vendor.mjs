// Kopiert die Browser-Builds von youtubei.js und bgutils-js nach public/vendor.
// Nach einem Update (npm install youtubei.js@x bgutils-js@y) einfach `npm run vendor` ausführen.
import { cpSync, rmSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";

const out = "public/vendor";
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
const yt = readFileSync("node_modules/youtubei.js/bundle/browser.js", "utf8").replace(/\/\/# sourceMappingURL=.*$/m, "");
writeFileSync(`${out}/youtubei.js`, yt);
cpSync("node_modules/bgutils-js/dist", `${out}/bgutils`, { recursive: true, filter: (f) => !f.endsWith(".map") && !f.endsWith(".d.ts") });

const v = (p) => JSON.parse(readFileSync(`node_modules/${p}/package.json`, "utf8")).version;
const versions = { "youtubei.js": v("youtubei.js"), "bgutils-js": v("bgutils-js") };
writeFileSync(`${out}/versions.json`, JSON.stringify(versions, null, 2) + "\n");
console.log(`youtubei.js ${versions["youtubei.js"]}, bgutils-js ${versions["bgutils-js"]} → ${out}`);
