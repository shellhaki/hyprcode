// Runs the real server on this computer with a throwaway database and a pretend Resend.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { mkdtempSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";

const site = join(import.meta.dirname, "..");
const wrangler = join(site, "node_modules/.bin/wrangler");
const data = mkdtempSync(join(tmpdir(), "hyprcode-waitlist-"));
const PORT = 8794;
const URL = `http://127.0.0.1:${PORT}`;
const MAIL_PORT = 8795;
const mails = [];
let server;
let mailServer;
let visitors = 0;

function database(...args) {
  return execFileSync(wrangler, ["d1", ...args, "--local", "--persist-to", data], { cwd: site, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
}

function saved() {
  const [{ results }] = JSON.parse(database("execute", "hyprcode-waitlist", "--json", "--command", "SELECT * FROM waitlist ORDER BY email"));
  return results;
}

/** Each call is a new visitor unless told otherwise, so the limit does not get in the way. */
function post(body, headers = {}) {
  return fetch(`${URL}/api/notify`, {
    method: "POST",
    headers: { "content-type": "application/json", "cf-connecting-ip": `10.0.0.${++visitors}`, ...headers },
    body: typeof body === "string" ? body : JSON.stringify(body),
  });
}

before(async () => {
  database("migrations", "apply", "hyprcode-waitlist");
  mailServer = createServer(async (request, response) => {
    let body = "";
    for await (const part of request) body += part;
    mails.push({ key: request.headers.authorization, ...JSON.parse(body) });
    response.end("{}");
  }).listen(MAIL_PORT, "127.0.0.1");
  const vars = { RESEND_URL: `http://127.0.0.1:${MAIL_PORT}`, RESEND_API_KEY: "test", LINK_KEY: randomBytes(32).toString("base64") };
  const varFlags = Object.entries(vars).flatMap(([name, value]) => ["--var", `${name}:${value}`]);
  server = spawn(wrangler, ["dev", "--port", String(PORT), "--inspector-port", "0", "--persist-to", data, ...varFlags], { cwd: site, stdio: "ignore" });
  for (let tries = 0; tries < 120; tries++) {
    try {
      if ((await fetch(URL)).ok) return;
    } catch {
      // Not listening yet.
    }
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
  throw new Error("The server did not start");
});

after(async () => {
  if (server) {
    server.kill();
    await new Promise((resolve) => server.once("exit", resolve));
  }
  mailServer?.close();
  rmSync(data, { recursive: true, force: true });
});

test("saves an address once, gives repeats the same answer, and stores nothing else", async () => {
  const first = await post({ email: "sam@example.com" });
  const second = await post({ email: "  SAM@Example.com " });
  assert.equal(first.status, 200);
  assert.equal(second.status, 200);
  assert.equal(await first.text(), await second.text());
  assert.deepEqual(saved(), [{ email: "sam@example.com" }]);
});

test("refuses bad addresses and bad requests, and saves none of them", async () => {
  const before = saved();
  const long = `${"a".repeat(250)}@example.com`;
  for (const email of ["", "hello", "a@b", "a b@example.com", "a@example.com,b@example.com", "<a@example.com>", long, 7, null, ["a@example.com"]]) {
    assert.equal((await post({ email })).status, 400, String(email));
  }
  for (const body of ["{", "null", "[]", JSON.stringify({ email: "big@example.com", more: "x".repeat(3000) })]) {
    assert.equal((await post(body)).status, 400, body.slice(0, 20));
  }
  assert.equal((await post("big@example.com", { "content-type": "text/plain" })).status, 400);
  assert.deepEqual(saved(), before);
});

test("answers a form sent without JavaScript with a page", async () => {
  const form = { "content-type": "application/x-www-form-urlencoded", accept: "text/html,*/*" };
  const good = await post("email=noscript%2Btag%40example.com", form);
  assert.equal(good.status, 200);
  assert.match(good.headers.get("content-type"), /text\/html/);
  assert.match(await good.text(), /You’re on the list/);
  assert.ok(saved().some(({ email }) => email === "noscript+tag@example.com"));

  const bad = await post("email=%3Cscript%3E", form);
  assert.equal(bad.status, 400);
  assert.doesNotMatch(await bad.text(), /<script/);
});

test("refuses other websites and other methods", async () => {
  assert.equal((await post({ email: "other@example.com" }, { origin: "https://evil.example" })).status, 403);
  assert.equal((await fetch(`${URL}/api/notify`)).status, 405);
  assert.equal((await fetch(`${URL}/api/other`)).status, 404);
  assert.ok(!saved().some(({ email }) => email === "other@example.com"));
});

test("stops one visitor after ten tries in a minute", async () => {
  const statuses = [];
  // Twenty-two tries, because the minute may turn over part way through.
  for (let n = 0; n < 22; n++) statuses.push((await post({ email: "hello" }, { "cf-connecting-ip": "10.9.9.9" })).status);
  assert.ok(statuses.includes(429), statuses.join());
  assert.equal((await post({ email: "hello" })).status, 400);
});

async function mailTo(email) {
  for (let tries = 0; tries < 40; tries++) {
    const found = mails.filter(({ to }) => to[0] === email);
    if (found.length) return found;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  throw new Error(`No email to ${email}`);
}

test("emails new people once, with a link that takes them off the list", async () => {
  await post({ email: "lee@example.com" });
  const [mail] = await mailTo("lee@example.com");
  await post({ email: "lee@example.com" });
  await new Promise((resolve) => setTimeout(resolve, 300));
  assert.equal((await mailTo("lee@example.com")).length, 1);
  assert.equal(mail.key, "Bearer test");
  assert.match(mail.from, /@envisecrets\.com>$/);

  const link = mail.text.match(/https?:\S+/)[0];
  assert.ok(mail.html.includes(link) && mail.headers["List-Unsubscribe"] === `<${link}>`);
  assert.doesNotMatch(link, /lee|example\.com/);
  // The local server answers under the real domain, so bring the link back to this computer.
  const local = link.replace("https://hyprcode.tech", URL).replace("http://hyprcode.tech", URL);
  assert.ok(local.startsWith(URL));
  const onList = () => saved().some(({ email }) => email === "lee@example.com");

  assert.match(await (await fetch(local)).text(), /<button>Leave the list/);
  assert.ok(onList(), "opening the link must not remove anyone");
  assert.equal((await fetch(local.slice(0, -4) + "AAAA", { method: "POST" })).status, 400);
  assert.equal((await fetch(`${URL}/leave`, { method: "POST" })).status, 400);
  assert.ok(onList());
  assert.equal((await fetch(local, { method: "POST" })).status, 200);
  assert.ok(!onList());
});

test("stops emailing at the daily limit but still saves the address", async () => {
  database("execute", "hyprcode-waitlist", "--command", "UPDATE mail_days SET sent = 50");
  assert.equal((await post({ email: "late@example.com" })).status, 200);
  await new Promise((resolve) => setTimeout(resolve, 400));
  assert.ok(!mails.some(({ to }) => to[0] === "late@example.com"));
  assert.ok(saved().some(({ email }) => email === "late@example.com"));
});

test("does not serve the server's own files", async () => {
  for (const path of ["/worker.js", "/mail.js", "/wrangler.toml", "/package.json", "/migrations/0001_waitlist.sql"]) {
    assert.equal((await fetch(URL + path)).status, 404, path);
  }
});
