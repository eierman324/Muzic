// Start with Bun: bun src/server.ts (port from PORT, default 8790; database file from DB_PATH).
import { cleanup } from "./cleanup";
import { migrate } from "./db";
import { mailConfig } from "./env";
import { app } from "./index";
import { sqlite } from "./sqlite";

const port = Number(process.env.PORT) || 8790;
const db = sqlite(process.env.DB_PATH || "data/muzic.db");
console.log(`MuzicStream backend on http://localhost:${port}`);

// Daily cleanup (expired codes and sessions, inactive accounts), first one a minute after start
const daily = () => migrate(db).then((d) => cleanup(d, mailConfig(undefined))).then((r) => console.log("Cleanup:", r), (e) => console.error("Cleanup failed:", e));
setTimeout(daily, 60_000);
setInterval(daily, 24 * 60 * 60 * 1000);

export default { port, fetch: (req: Request) => app.fetch(req, { db }) };
