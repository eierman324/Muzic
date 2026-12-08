import type { Context } from "hono";
import { d1, type Db, migrate } from "./db";

export type Env = {
  BACKEND_NAME?: string;
  BACKEND_CONTACT?: string;
  /** Resend key and sender address for login codes (mail.ts) */
  RESEND_API_KEY?: string;
  MAIL_FROM?: string;
  /** Cloudflare D1 binding */
  DB?: D1Database;
  /** SQLite database, set by server.ts (Bun, Docker) and the tests */
  db?: Db;
};

// Loose on purpose: the helpers below are used by apps with different `Variables`
export type C = Context<any>;

/** Setting from Cloudflare `vars`/secrets or the environment (Bun, Docker). */
export function setting(c: C, key: "BACKEND_NAME" | "BACKEND_CONTACT" | "RESEND_API_KEY" | "MAIL_FROM"): string | undefined {
  return (c.env as Env | undefined)?.[key] || (globalThis as any).process?.env?.[key] || undefined;
}

export const backendName = (c: C) => setting(c, "BACKEND_NAME") ?? "MuzicStream Backend";

/** Database of this backend; null without one (then there are no accounts). */
export function database(c: C): Promise<Db> | null {
  const env = c.env as Env | undefined;
  if (env?.DB) return migrate(d1(env.DB), "d1");
  if (env?.db) return migrate(env.db);
  return null;
}
