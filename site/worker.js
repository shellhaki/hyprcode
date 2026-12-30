// Saves an email address for the "Tell me when it's out" form, and nothing else.
// Never log the address or the request.
import { sendHello, unseal } from "./mail.js";

const MAX_BODY = 2000;
const LOOKS_LIKE_EMAIL = /^[^\s@<>"',;:\\()[\]]+@[a-z0-9-]+(\.[a-z0-9-]+)*\.[a-z][a-z0-9-]+$/;

const REPLIES = {
  200: "You’re on the list. We’ll email you when HyprCode is out.",
  400: "That email address doesn’t look right. Go back, check it and try again.",
  403: "Please use the form on the HyprCode page.",
  429: "Too many tries. Wait a minute, then try again.",
  500: "We couldn’t save that. Go back and try again.",
};

export default {
  async fetch(request, env, context) {
    const { pathname } = new URL(request.url);
    if (pathname === "/leave") return leave(request, env);
    if (pathname !== "/api/notify") {
      return new Response("Not found", { status: 404 });
    }
    if (request.method !== "POST") {
      return new Response("Use POST", { status: 405, headers: { allow: "POST" } });
    }
    return reply(request, await join(request, env, context));
  },
};

/** Returns the HTTP status. A repeated address gets 200 too, so nobody can find out who joined. */
async function join(request, env, context) {
  const site = new URL(request.url).origin;
  const origin = request.headers.get("origin");
  if (origin && origin !== site) return 403;

  const visitor = request.headers.get("cf-connecting-ip") ?? "unknown";
  const { success } = await env.LIMIT.limit({ key: visitor });
  if (!success) return 429;

  const email = await readEmail(request);
  if (!email) return 400;

  try {
    const { meta } = await env.DB.prepare("INSERT OR IGNORE INTO waitlist (email) VALUES (?)").bind(email).run();
    // Only new people get the email, and the reply does not wait for it.
    if (meta.changes) context.waitUntil(sendHello(env, email, site));
    return 200;
  } catch {
    console.error("Could not save to the waitlist");
    return 500;
  }
}

/**
 * The link in our emails. Opening it only shows a button, because mail scanners open links too.
 * The button, or the "unsubscribe" button in a mail app, sends a POST.
 */
async function leave(request, env) {
  const email = await unseal(env, new URL(request.url).searchParams.get("t") ?? "");
  const headers = { "content-type": "text/html; charset=utf-8", "cache-control": "no-store", "referrer-policy": "no-referrer" };
  if (!email) return new Response(page("This link doesn’t work. Copy the whole link from the email and try again."), { status: 400, headers });

  if (request.method === "GET") {
    const form = `<form method="post"><div class="field"><button>Leave the list</button></div></form>`;
    return new Response(page("Leave the HyprCode list? We’ll delete your email address.", form), { headers });
  }
  if (request.method !== "POST") return new Response("Use GET or POST", { status: 405, headers: { allow: "GET, POST" } });

  try {
    await env.DB.prepare("DELETE FROM waitlist WHERE email = ?").bind(email).run();
    return new Response(page("Done. Your email address is deleted."), { headers });
  } catch {
    console.error("Could not delete from the waitlist");
    return new Response(page("We couldn’t do that. Go back and try again."), { status: 500, headers });
  }
}

/** The page sends JSON. Without JavaScript, the browser sends a normal form. */
async function readEmail(request) {
  // Browsers always send the length, so a missing one is refused as well.
  const length = Number(request.headers.get("content-length"));
  if (!length || length > MAX_BODY) return null;

  const type = request.headers.get("content-type") ?? "";
  const body = await request.text();
  let email;
  if (type.startsWith("application/json")) {
    try {
      email = JSON.parse(body)?.email;
    } catch {
      return null;
    }
  } else if (type.startsWith("application/x-www-form-urlencoded")) {
    email = new URLSearchParams(body).get("email");
  }
  if (typeof email !== "string") return null;

  email = email.trim().toLowerCase();
  return email.length <= 254 && LOOKS_LIKE_EMAIL.test(email) ? email : null;
}

function reply(request, status) {
  const message = REPLIES[status];
  const headers = { "cache-control": "no-store" };
  if ((request.headers.get("accept") ?? "").includes("text/html")) {
    headers["content-type"] = "text/html; charset=utf-8";
    return new Response(page(message), { status, headers });
  }
  return Response.json({ message }, { status, headers });
}

/** Shown after a form sent without JavaScript, and for leaving the list. */
function page(message, more = "") {
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">
<title>HyprCode waitlist</title>
<link rel="icon" href="/favicon.svg" type="image/svg+xml">
<link rel="stylesheet" href="/style.css">
</head>
<body>
<main>
  <h1>HyprCode</h1>
  <p class="about">${message}</p>
  ${more}
  <p><a href="/">Back to the page</a></p>
</main>
</body>
</html>`;
}
