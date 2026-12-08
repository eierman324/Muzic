// Start with Bun: bun src/server.ts (port from PORT, default 8790).
import app from "./index";

const port = Number(process.env.PORT) || 8790;
console.log(`MuzicStream backend on http://localhost:${port}`);

export default { port, fetch: app.fetch };
