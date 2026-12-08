// Start with Bun: bun src/server.ts (port from PORT, default 8790; database file from DB_PATH).
import app from "./index";
import { sqlite } from "./sqlite";

const port = Number(process.env.PORT) || 8790;
const db = sqlite(process.env.DB_PATH || "data/muzic.db");
console.log(`MuzicStream backend on http://localhost:${port}`);

export default { port, fetch: (req: Request) => app.fetch(req, { db }) };
