// Signs updates in the Minisign format, which the app checks with its built-in key.
import { createHash, createPrivateKey, createPublicKey, sign } from "node:crypto";

/** The public key as the app expects it, and the id that ties signatures to it. */
function publicKey(privateKey) {
  const raw = Buffer.from(createPublicKey(privateKey).export({ format: "jwk" }).x, "base64url");
  const id = createHash("sha256").update(raw).digest().subarray(0, 8);
  const line = Buffer.concat([Buffer.from("Ed"), id, raw]).toString("base64");
  const text = `untrusted comment: HyprCode update key\n${line}\n`;
  return { id, text: Buffer.from(text).toString("base64") };
}

export const publicKeyOf = (pem) => publicKey(createPrivateKey(pem)).text;

export function signUpdate(pem, bytes, name) {
  const key = createPrivateKey(pem);
  const hash = createHash("blake2b512").update(bytes).digest();
  const signature = sign(null, hash, key);
  const comment = `file:${name}`;
  const proof = sign(null, Buffer.concat([signature, Buffer.from(comment)]), key);
  const line = Buffer.concat([Buffer.from("ED"), publicKey(key).id, signature]).toString("base64");
  const text = `untrusted comment: HyprCode update\n${line}\ntrusted comment: ${comment}\n${proof.toString("base64")}\n`;
  return Buffer.from(text).toString("base64");
}
