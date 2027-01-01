import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash, createPublicKey, generateKeyPairSync, verify } from "node:crypto";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { notesFor, packages, writeFeed } from "./update-feed.mjs";

test("notes are the changelog of one version", () => {
  const changelog = "# Log\n\n## [0.1.4] - 2027-01-02\n\n- New\n\n## [0.1.3] - 2027-01-01\n\n- Old\n";
  assert.equal(notesFor(changelog, "0.1.4"), "- New");
  assert.equal(notesFor(changelog, "0.1.3"), "- Old");
  assert.throws(() => notesFor(changelog, "0.1.5"));
});

test("the feed and each package carry a signature of their own bytes", async () => {
  const { privateKey } = generateKeyPairSync("ed25519");
  const pem = privateKey.export({ type: "pkcs8", format: "pem" });
  const signed = (signature, bytes) => {
    const [, line] = Buffer.from(signature, "base64").toString().split("\n");
    const hash = createHash("blake2b512").update(bytes).digest();
    return verify(null, hash, createPublicKey(privateKey), Buffer.from(line, "base64").subarray(10));
  };
  const folder = await mkdtemp(join(tmpdir(), "hyprcode-feed-"));
  try {
    for (const file of Object.values(packages)) await writeFile(join(folder, file), file);
    await writeFeed(folder, pem, "0.1.4", "- New");
    const feed = JSON.parse(await readFile(join(folder, "latest.json"), "utf8"));
    const payload = Buffer.from(feed.payload, "base64");
    assert(signed(feed.signature, payload));
    assert(!signed(feed.signature, Buffer.concat([payload, Buffer.from(" ")])));
    const { version, platforms } = JSON.parse(payload);
    assert.equal(version, "0.1.4");
    for (const [target, file] of Object.entries(packages)) {
      assert(platforms[target].url.endsWith(`/v0.1.4/${file}`));
      assert(signed(platforms[target].signature, Buffer.from(file)));
    }
  } finally {
    await rm(folder, { recursive: true });
  }
});
