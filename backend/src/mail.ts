// Mails through Resend (https://resend.com/docs/api-reference/emails/send-email): login codes and
// the notice before an inactive account is deleted. Every mail is English and German, as text and HTML.
// Without RESEND_API_KEY the mail is only written to the log, for trying a backend out locally.

export type MailConfig = { key?: string; from?: string; name: string };

type Mail = { subject: string; en: string[]; de: string[]; code?: string };

const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

function html(name: string, m: Mail): string {
  const para = (lines: string[]) => lines.map((l) => `<p style="margin:0 0 12px">${esc(l)}</p>`).join("");
  const code = m.code
    ? `<p style="margin:8px 0 20px;font-size:32px;font-weight:700;letter-spacing:6px;font-family:Consolas,Menlo,monospace;color:#111">${esc(m.code)}</p>`
    : "";
  const block = (lines: string[], lang: string) => `<div lang="${lang}">${para(lines.slice(0, 1))}${code}${para(lines.slice(1))}</div>`;
  return `<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"></head><body style="margin:0;background:#f4f4f5;font-family:-apple-system,Segoe UI,Roboto,Helvetica,Arial,sans-serif;color:#27272a;font-size:15px;line-height:1.5">
<div style="max-width:520px;margin:0 auto;padding:32px 16px">
<div style="font-size:20px;font-weight:800;color:#ef4444;margin-bottom:20px">${esc(name)}</div>
<div style="background:#fff;border-radius:12px;padding:24px 24px 12px">${block(m.en, "en")}<hr style="border:0;border-top:1px solid #e4e4e7;margin:12px 0 20px">${block(m.de, "de")}</div>
<p style="font-size:12px;color:#71717a;margin:16px 4px 0">This is an automatic mail, replies are not read. · Dies ist eine automatische Mail, Antworten werden nicht gelesen.</p>
</div></body></html>`;
}

async function send(cfg: MailConfig, to: string, m: Mail): Promise<void> {
  const text = [...m.en, "", ...m.de].join("\n");
  if (!cfg.key) {
    console.log(`Mail to ${to}: ${m.subject}\n${text}\n(RESEND_API_KEY is not set, no mail sent)`);
    return;
  }
  const r = await fetch("https://api.resend.com/emails", {
    method: "POST",
    headers: { Authorization: `Bearer ${cfg.key}`, "Content-Type": "application/json" },
    body: JSON.stringify({ from: `${cfg.name} <${cfg.from || "noreply@muzic.stream"}>`, to: [to], subject: m.subject, text, html: html(cfg.name, m) }),
  });
  if (!r.ok) throw new Error(`Resend: HTTP ${r.status} ${await r.text().catch(() => "")}`);
}

export function sendCode(cfg: MailConfig, to: string, code: string): Promise<void> {
  if (!cfg.key) {
    console.log(`Login code for ${to}: ${code} (RESEND_API_KEY is not set, no mail sent)`);
    return Promise.resolve();
  }
  return send(cfg, to, {
    subject: `${code} – your login code / dein Anmeldecode`,
    code,
    en: [`Your login code for ${cfg.name}:`, "It is valid for 10 minutes. If you did not ask for it, you can ignore this mail."],
    de: [`Dein Anmeldecode für ${cfg.name}:`, "Er gilt 10 Minuten. Wenn du ihn nicht angefordert hast, kannst du diese Mail ignorieren."],
  });
}

/** Notice that an account unused for a long time will be deleted on `date` unless the owner logs in or syncs. */
export function sendInactive(cfg: MailConfig, to: string, date: Date): Promise<void> {
  const d = (l: string) => date.toLocaleDateString(l, { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });
  return send(cfg, to, {
    subject: `Your ${cfg.name} account will be deleted / Dein Konto wird gelöscht`,
    en: [
      `Your account at ${cfg.name} has not been used for almost two years.`,
      `To keep no data longer than needed, we will delete it with your synced library on ${d("en-US")}.`,
      "To keep it, simply open MuzicStream while logged in (or log in again). Your library on your devices is not affected either way.",
    ],
    de: [
      `Dein Konto bei ${cfg.name} wurde fast zwei Jahre nicht genutzt.`,
      `Damit wir keine Daten länger als nötig speichern, löschen wir es samt deiner synchronisierten Bibliothek am ${d("de-DE")}.`,
      "Um es zu behalten, öffne MuzicStream einfach angemeldet (oder melde dich neu an). Deine Bibliothek auf deinen Geräten bleibt so oder so erhalten.",
    ],
  });
}
