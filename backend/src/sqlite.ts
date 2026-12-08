// SQLite database for Bun and Docker (see db.ts). Not part of the Worker bundle.
import { Database } from "bun:sqlite";
import { mkdirSync } from "node:fs";
import { dirname } from "node:path";
import type { Db } from "./db";

export function sqlite(path = ":memory:"): Db {
  if (path !== ":memory:") mkdirSync(dirname(path), { recursive: true });
  const d = new Database(path, { create: true, strict: true });
  d.exec("PRAGMA journal_mode = WAL; PRAGMA busy_timeout = 5000;");
  const q = (sql: string) => d.query(sql);
  return {
    all: async <T>(sql: string, ...args: unknown[]) => q(sql).all(...(args as any[])) as T[],
    first: async <T>(sql: string, ...args: unknown[]) => (q(sql).get(...(args as any[])) as T) ?? null,
    run: async (sql, ...args) => ({ changes: q(sql).run(...(args as any[])).changes }),
  };
}
