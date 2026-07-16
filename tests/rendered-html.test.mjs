import assert from "node:assert/strict";
import test from "node:test";

async function render() {
  const workerUrl = new URL("../dist/server/index.js", import.meta.url);
  workerUrl.searchParams.set("test", `${process.pid}-${Date.now()}`);
  const { default: worker } = await import(workerUrl.href);
  return worker.fetch(new Request("http://localhost/", { headers: { accept: "text/html" } }), { ASSETS: { fetch: async () => new Response("Not found", { status:404 }) } }, { waitUntil(){}, passThroughOnException(){} });
}

test("server renders the RGB control console", async () => {
  const response=await render(); assert.equal(response.status,200); assert.match(response.headers.get("content-type")??"",/^text\/html\b/i);
  const html=await response.text(); assert.match(html,/SpatialLume/); assert.match(html,/SPATIAL RGB · LCD · RUST CONTROL/); assert.match(html,/TL-M10 VISION · SPATIAL RGB/); assert.match(html,/LCD 스튜디오 · 펌프 제어/); assert.match(html,/Telemetry Grid/); assert.match(html,/GPU 온도/); assert.match(html,/실장치 제어 대기/); assert.doesNotMatch(html,/2D LAYOUT|조명 레이어|Your site is taking shape|react-loading-skeleton/);
  assert.match(await (await render()).text(), /NOVA|3D Nova Vortex/);
});
