// Database for accounts and sync: Cloudflare D1 on Workers, SQLite (sqlite.ts) with Bun and Docker.
// Both speak SQLite, so the same SQL runs on both.

export interface Db {
  all<T>(sql: string, ...args: unknown[]): Promise<T[]>;
  first<T>(sql: string, ...args: unknown[]): Promise<T | null>;
  run(sql: string, ...args: unknown[]): Promise<{ changes: number }>;
}

export function d1(db: D1Database): Db {
  const st = (sql: string, args: unknown[]) => db.prepare(sql).bind(...args);
  return {
    all: async <T>(sql: string, ...args: unknown[]) => (await st(sql, args).all<T>()).results,
    first: <T>(sql: string, ...args: unknown[]) => st(sql, args).first<T>(),
    run: async (sql, ...args) => ({ changes: (await st(sql, args).run()).meta.changes ?? 0 }),
  };
}

// Applied at start (IF NOT EXISTS), so a one-click deploy needs no migration step.
// shortcut: no migration history; add a schema version table with the first change to an existing table.
const SCHEMA = [
  `CREATE TABLE IF NOT EXISTS users (id TEXT PRIMARY KEY, created INTEGER NOT NULL, seq INTEGER NOT NULL DEFAULT 0)`,
  `CREATE TABLE IF NOT EXISTS identities (provider TEXT NOT NULL, subject TEXT NOT NULL, user_id TEXT NOT NULL, PRIMARY KEY (provider, subject))`,
  `CREATE INDEX IF NOT EXISTS identities_user ON identities (user_id)`,
  // One row per address: the latest code, wrong tries, and mails sent in the current hour
  `CREATE TABLE IF NOT EXISTS login_codes (email TEXT PRIMARY KEY, hash TEXT NOT NULL, expires INTEGER NOT NULL, tries INTEGER NOT NULL, sent INTEGER NOT NULL, window INTEGER NOT NULL)`,
  `CREATE TABLE IF NOT EXISTS sessions (id TEXT PRIMARY KEY, hash TEXT NOT NULL UNIQUE, user_id TEXT NOT NULL, device TEXT NOT NULL, created INTEGER NOT NULL, seen INTEGER NOT NULL)`,
  `CREATE INDEX IF NOT EXISTS sessions_user ON sessions (user_id)`,
  `CREATE TABLE IF NOT EXISTS records (user_id TEXT NOT NULL, collection TEXT NOT NULL, id TEXT NOT NULL, data TEXT, updated INTEGER NOT NULL, deleted INTEGER NOT NULL DEFAULT 0, seq INTEGER NOT NULL, PRIMARY KEY (user_id, collection, id))`,
  `CREATE INDEX IF NOT EXISTS records_seq ON records (user_id, seq)`,
  // Where sources hosted on the users' devices run now (tunnel address), for their fixed addresses
  `CREATE TABLE IF NOT EXISTS source_index (user_id TEXT NOT NULL, id TEXT NOT NULL, url TEXT NOT NULL, updated INTEGER NOT NULL, PRIMARY KEY (user_id, id))`,
];

// Columns added later; "duplicate column" on a database that has them already is expected.
const COLUMNS = [
  // Last login or sync (ms) and when the notice before deleting an inactive account went out
  `ALTER TABLE users ADD COLUMN seen INTEGER`,
  `ALTER TABLE users ADD COLUMN warned INTEGER`,
];

const ready = new Set<unknown>();

/** Creates the tables once per database object and process. */
export async function migrate(db: Db, key: unknown = db): Promise<Db> {
  if (!ready.has(key)) {
    for (const s of SCHEMA) await db.run(s);
    for (const s of COLUMNS) await db.run(s).catch((e) => {
      if (!/duplicate column/i.test(String(e?.message ?? e))) throw e;
    });
    ready.add(key);
  }
  return db;
}
