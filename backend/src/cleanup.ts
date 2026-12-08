// Daily cleanup (Cloudflare cron trigger, or a timer in server.ts): expired codes and sessions, and
// accounts unused for two years. Their owners get a notice by mail 30 days before.

import { deleteUser, emailOf } from "./accounts";
import type { Db } from "./db";
import { type MailConfig, sendInactive } from "./mail";

const DAY = 24 * 60 * 60 * 1000;
export const INACTIVE = 730 * DAY;
export const NOTICE = 30 * DAY;
const SESSION_IDLE = 365 * DAY;
// Mails per run, so one run stays short; the rest follow the next day
const BATCH = 50;

export async function cleanup(db: Db, mail: MailConfig, now = Date.now()) {
  await db.run("DELETE FROM login_codes WHERE expires < ? AND window < ?", now - DAY, now - DAY);
  await db.run("DELETE FROM sessions WHERE seen < ?", now - SESSION_IDLE);

  // Accounts from before the `seen` column count from their creation
  const last = "COALESCE(seen, created)";
  let warned = 0;
  const toWarn = await db.all<{ id: string }>(`SELECT id FROM users WHERE warned IS NULL AND ${last} < ? LIMIT ?`, now - INACTIVE + NOTICE, BATCH);
  for (const u of toWarn) {
    const email = await emailOf(db, u.id);
    if (email) {
      try {
        await sendInactive(mail, email, new Date(now + NOTICE));
      } catch (e) {
        console.error(`Cleanup: notice to ${u.id} failed: ${e}`);
        continue; // no notice, no deletion: try again tomorrow
      }
    }
    await db.run("UPDATE users SET warned = ? WHERE id = ?", now, u.id);
    warned++;
  }

  // Only after the notice period, however long ago the last use was
  const toDelete = await db.all<{ id: string }>(`SELECT id FROM users WHERE warned IS NOT NULL AND warned < ? AND ${last} < ?`, now - NOTICE, now - INACTIVE);
  for (const u of toDelete) await deleteUser(db, u.id, await emailOf(db, u.id));
  return { warned, deleted: toDelete.length };
}
