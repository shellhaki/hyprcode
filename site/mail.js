// The hello email, and the private link in it that takes someone off the list.

const FROM = "HyprCode <hyprcode@envisecrets.com>";
// We share a Resend account with Envi. This stops a flood of sign-ups from using up its emails.
const MOST_PER_DAY = 50;

/** Sends one hello email. The person is on the list even if this fails. */
export async function sendHello(env, email, site) {
  if (!env.RESEND_API_KEY || !env.LINK_KEY) return;
  try {
    const { sent } = await env.DB.prepare(
      "INSERT INTO mail_days (day, sent) VALUES (date('now'), 1) ON CONFLICT (day) DO UPDATE SET sent = sent + 1 RETURNING sent",
    ).first();
    if (sent > MOST_PER_DAY) return console.warn("Hello email skipped: daily limit reached");

    const leave = `${site}/leave?t=${await seal(env, email)}`;
    const response = await fetch(env.RESEND_URL ?? "https://api.resend.com/emails", {
      method: "POST",
      headers: { authorization: `Bearer ${env.RESEND_API_KEY}`, "content-type": "application/json" },
      body: JSON.stringify({
        from: FROM,
        to: [email],
        subject: "You’re on the HyprCode list",
        text: text(leave),
        html: html(leave),
        headers: { "List-Unsubscribe": `<${leave}>`, "List-Unsubscribe-Post": "List-Unsubscribe=One-Click" },
      }),
    });
    if (!response.ok) console.error(`Hello email failed with status ${response.status}`);
  } catch {
    console.error("Hello email failed");
  }
}

const text = (leave) => `You’re on the HyprCode list.

HyprCode is a fast coding app for your agents. We’ll email you once more, when it’s out.

Changed your mind, or didn’t sign up? Leave the list:
${leave}
`;

const html = (leave) => `<!doctype html>
<html lang="en">
<body style="margin:0;padding:40px 24px;background:#ffffff;color:#0a0a0a;font:16px/1.6 -apple-system,'Segoe UI',sans-serif">
<div style="max-width:460px;margin:0 auto">
<p style="margin:0 0 24px;font-size:30px;font-weight:700;letter-spacing:-1px">HyprCode</p>
<p style="margin:0 0 16px">You’re on the list.</p>
<p style="margin:0 0 32px">HyprCode is a fast coding app for your agents. We’ll email you once more, when it’s out.</p>
<p style="margin:0;font-size:14px;color:#5a5a5a">Changed your mind, or didn’t sign up? <a href="${leave}" style="color:#5a5a5a">Leave the list</a>.</p>
</div>
</body>
</html>`;

async function key(env) {
  const bytes = Uint8Array.fromBase64(env.LINK_KEY);
  return crypto.subtle.importKey("raw", bytes, "AES-GCM", false, ["encrypt", "decrypt"]);
}

/** Encrypts the address, so the link does not show it and cannot be made up. */
async function seal(env, email) {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const sealed = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, await key(env), new TextEncoder().encode(email));
  const all = new Uint8Array([...iv, ...new Uint8Array(sealed)]);
  return all.toBase64({ alphabet: "base64url", omitPadding: true });
}

/** Returns the address in a link, or null when the link is not one of ours. */
export async function unseal(env, token) {
  try {
    const all = Uint8Array.fromBase64(token, { alphabet: "base64url" });
    const plain = await crypto.subtle.decrypt({ name: "AES-GCM", iv: all.slice(0, 12) }, await key(env), all.slice(12));
    return new TextDecoder().decode(plain);
  } catch {
    return null;
  }
}
