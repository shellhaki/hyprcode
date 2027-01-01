// Writes latest.json, the signed list that tells installed apps about a release:
//   HYPRCODE_UPDATE_KEY=... node scripts/update-feed.mjs FOLDER_WITH_THE_RELEASE_FILES
import { readFile, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { publicKeyOf, signUpdate } from "./update-signing.mjs";

const root = new URL("../", import.meta.url);
export const packages = {
  "darwin-aarch64-app": "HyprCode-macOS-arm64.tar.gz",
  "linux-x86_64-binary": "HyprCode-Linux-x64.tar.gz",
  "windows-x86_64-binary": "HyprCode-Windows-x64.tar.gz",
};

/** What the app shows after the update: the changelog of this version. */
export function notesFor(changelog, version) {
  const start = changelog.indexOf(`## [${version}]`);
  if (start < 0) throw new Error(`The changelog has nothing about ${version}`);
  const end = changelog.indexOf("\n## [", start + 1);
  return changelog.slice(changelog.indexOf("\n", start), end < 0 ? undefined : end).trim();
}

export async function writeFeed(folder, pem, version, notes) {
  const platforms = {};
  for (const [target, file] of Object.entries(packages)) {
    platforms[target] = {
      url: `https://github.com/shellhaki/hyprcode/releases/download/v${version}/${file}`,
      signature: signUpdate(pem, await readFile(join(folder, file)), file),
    };
  }
  const payload = Buffer.from(
    JSON.stringify({ app_id: "com.hyprcode.app", channel: "native-preview", version, notes, platforms }),
  );
  const feed = { payload: payload.toString("base64"), signature: signUpdate(pem, payload, "latest.json") };
  await writeFile(join(folder, "latest.json"), JSON.stringify(feed));
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const pem = process.env.HYPRCODE_UPDATE_KEY;
  if (!pem) throw new Error("HYPRCODE_UPDATE_KEY is missing");
  // Apps in use only trust this key. Signing with another one would strand them.
  if (publicKeyOf(pem) !== (await readFile(new URL("scripts/update-key.txt", root), "utf8")).trim())
    throw new Error("HYPRCODE_UPDATE_KEY does not belong to scripts/update-key.txt");
  const { version } = JSON.parse(await readFile(new URL("package.json", root), "utf8"));
  const changelog = await readFile(new URL("crates/monocode-gpui/CHANGELOG.md", root), "utf8");
  await writeFeed(process.argv[2], pem, version, notesFor(changelog, version));
}
