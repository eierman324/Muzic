import type { Context } from "hono";
import { d1, type Db, migrate } from "./db";

export type Env = {
  BACKEND_NAME?: string;
  BACKEND_CONTACT?: string;
  /** Resend key and sender address for login codes (mail.ts) */
  RESEND_API_KEY?: string;
  MAIL_FROM?: string;
  /** YouTube Data API key: YouTube links for songs the sources don't find (vendor/youtube.ts) */
  YOUTUBE_API_KEY?: string;
  /** Musixmatch user token (from its desktop app), for when Musixmatch refuses anonymous tokens (vendor/riff.ts) */
  MUSIXMATCH_TOKEN?: string;
  /** Lyrics not to serve (reported by rights holders): `artist - title` entries separated by `;` or new lines */
  LYRICS_BLOCK?: string;
  /** Origin of the fixed source addresses (`/user/…`), e.g. https://source.muzic.stream; default: this backend */
  SOURCE_INDEX_URL?: string;
  /** Cloudflare D1 binding */
  DB?: D1Database;
  /** SQLite database, set by server.ts (Bun, Docker) and the tests */
  db?: Db;
};

// Loose on purpose: the helpers below are used by apps with different `Variables`
export type C = Context<any>;

/** Setting from Cloudflare `vars`/secrets or the environment (Bun, Docker). */
export function setting(c: C, key: Key): string | undefined {
  return envSetting(c.env as Env | undefined, key);
}

type Key = "BACKEND_NAME" | "BACKEND_CONTACT" | "RESEND_API_KEY" | "MAIL_FROM" | "YOUTUBE_API_KEY" | "MUSIXMATCH_TOKEN" | "LYRICS_BLOCK" | "SOURCE_INDEX_URL";
export const envSetting = (env: Env | undefined, key: Key): string | undefined => env?.[key] || (globalThis as any).process?.env?.[key] || undefined;

export const backendName = (c: C) => setting(c, "BACKEND_NAME") ?? "MuzicStream Backend";

/** Mail settings (mail.ts) outside a request, e.g. for the daily cleanup. */
export const mailConfig = (env: Env | undefined) => ({ key: envSetting(env, "RESEND_API_KEY"), from: envSetting(env, "MAIL_FROM"), name: envSetting(env, "BACKEND_NAME") ?? "MuzicStream Backend" });

/** Database of this backend; null without one (then there are no accounts). */
export function database(c: C): Promise<Db> | null {
  return databaseOf(c.env as Env | undefined);
}

export function databaseOf(env: Env | undefined): Promise<Db> | null {
  if (env?.DB) return migrate(d1(env.DB), "d1");
  if (env?.db) return migrate(env.db);
  return null;
}
