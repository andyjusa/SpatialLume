import assert from "node:assert/strict";
import { readFile, readdir } from "node:fs/promises";
import test from "node:test";

test("builds the SpatialLume Tauri frontend", async () => {
  const html = await readFile(new URL("../dist/index.html", import.meta.url), "utf8");
  assert.match(html, /<title>SpatialLume<\/title>/);
  assert.match(html, /<div id="root"><\/div>/);

  const assetsDir = new URL("../dist/assets/", import.meta.url);
  const names = await readdir(assetsDir);
  const scripts = names.filter((name) => name.endsWith(".js"));
  assert.ok(scripts.length > 0, "Vite must emit a JavaScript bundle");
  const bundle = await readFile(new URL(scripts[0], assetsDir), "utf8");
  assert.match(bundle, /SpatialLume/);
  assert.match(bundle, /RUST CORE/);
  assert.match(bundle, /api_request/);
  assert.doesNotMatch(bundle, /localhost:3000/);
});
