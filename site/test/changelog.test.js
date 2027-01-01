import { test } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";

const read = (path) => readFile(new URL(path, import.meta.url), "utf8");

test("the page's changelog starts with the newest released version", async () => {
  const [changelog, page] = await Promise.all([
    read("../../crates/monocode-gpui/CHANGELOG.md"),
    read("../public/index.html"),
  ]);
  const [, version, date] = changelog.match(/^## \[(\d+\.\d+\.\d+)\] - (\S+)/m);
  const [, shown, shownDate] = page.match(/<section>\s*<h3>([\d.]+)<\/h3><time datetime="([^"]+)"/);
  assert.deepEqual([shown, shownDate], [version, date]);
});
