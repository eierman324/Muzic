// Login codes by mail through Resend (https://resend.com/docs/api-reference/emails/send-email).
// Without RESEND_API_KEY the code is only written to the log, for trying a backend out locally.

export type MailConfig = { key?: string; from?: string; name: string };

export async function sendCode(cfg: MailConfig, to: string, code: string): Promise<void> {
  if (!cfg.key) {
    console.log(`Login code for ${to}: ${code} (RESEND_API_KEY is not set, no mail sent)`);
    return;
  }
  const r = await fetch("https://api.resend.com/emails", {
    method: "POST",
    headers: { Authorization: `Bearer ${cfg.key}`, "Content-Type": "application/json" },
    body: JSON.stringify({
      from: `${cfg.name} <${cfg.from || "noreply@muzic.stream"}>`,
      to: [to],
      subject: `${code} – your login code / dein Anmeldecode`,
      text: [
        `Your login code for ${cfg.name}: ${code}`,
        "It is valid for 10 minutes. If you did not ask for it, you can ignore this mail.",
        "",
        `Dein Anmeldecode für ${cfg.name}: ${code}`,
        "Er gilt 10 Minuten. Wenn du ihn nicht angefordert hast, kannst du diese Mail ignorieren.",
      ].join("\n"),
    }),
  });
  if (!r.ok) throw new Error(`Resend: HTTP ${r.status} ${await r.text().catch(() => "")}`);
}
