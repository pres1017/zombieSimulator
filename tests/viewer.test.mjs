// Run with node --test tests/viewer.test.mjs. Hold the initial network request
// open so the viewer's pure replay functions can be exercised without a DOM.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";

const context = vm.createContext({ fetch: () => new Promise(() => {}) });
for (const file of ["iso", "motion", "light", "terrain", "arch", "pawn", "interior", "vehicle", "history", "atmos", "camera", "app"]) {
  const source = readFileSync(new URL(`../zombiesim/viewer/static/${file}.js`, import.meta.url), "utf8");
  vm.runInContext(source, context, { filename: file });
}
const { S, storyScenes, latestAt, lastFrameTick, drawCurve } =
  vm.runInContext("({ S, storyScenes, latestAt, lastFrameTick, drawCurve })", context);
S.meta = { start_hour: 0, tick_minutes: 5, snap_every: 1, population: 100, curve: [] };
S.maxTick = 28800;

const event = (t, k, actor = 11, other = null) => ({ t, k, actor, other, text: k });
const story = (timeline, life) => storyScenes({ id: 11, name: "Lee", timeline, life }, 28799);

test("the outcome survives heavy repetition and maps to an existing frame", () => {
  const events = Array.from({ length: 30 }, (_, j) => event(j * 200, "breach"));
  const scenes = story([...events, event(12000, "death", 9)], { alive: true });
  assert.equal(scenes.filter((e) => e.k === "breach").length, 1);
  assert.equal(scenes.at(-1).k, "ending");
  assert.equal(scenes.at(-1).t, lastFrameTick());
  assert.ok(scenes.length <= 8);
});

test("a merged turn keeps its time and the report follows the departure", () => {
  const scenes = story([event(12, "escaped"), event(15, "turned_outside"), event(87, "route_incident")],
    { outside_fate: "turned outside" });
  assert.equal(scenes[0].t, 12);
  assert.equal(scenes[0].through, 15);
  assert.match(scenes[0].text, /01:15.*turned_outside/);
  assert.equal(scenes.at(-1).k, "route_incident");
  assert.match(scenes.at(-1).text, /turned outside/);
});

test("a return interrupts the outside status and a second escape is the ending", () => {
  const rows = [[10, "away"], [55, null], [110, "away"]];
  assert.equal(latestAt(rows, 9), undefined);
  assert.equal(latestAt(rows, 10)[1], "away");
  assert.equal(latestAt(rows, 55)[1], null);
  assert.equal(latestAt(rows, 111)[1], "away");
  const scenes = story([event(10, "escaped"), event(55, "returned"), event(110, "escaped")],
    { outside_fate: "escaped healthy" });
  assert.deepEqual(Array.from(scenes, (e) => e.t), [10, 55, 110]);
});

test("identical living, undead and outside counts are at the same height", () => {
  const heights = [];
  const g = { clearRect() {}, beginPath() {}, moveTo() {}, lineTo(x, y) { heights.push(y); }, stroke() {}, fillRect() {} };
  context.document = { getElementById: () => ({ width: 300, height: 40, getContext: () => g }) };
  S.meta.curve = [{ tick: 288, living: 20, zombies: 20, escaped: 20 }];
  drawCurve();
  assert.equal(heights.length, 3);
  assert.equal(new Set(heights).size, 1);
});
