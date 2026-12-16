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
const { S, storyScenes, reelAct, latestAt, lastFrameTick, drawCurve } =
  vm.runInContext("({ S, storyScenes, reelAct, latestAt, lastFrameTick, drawCurve })", context);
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

// ------------------------------------------------------------------ task 1: decisions and consequences in a short reel
const hospital = JSON.parse(readFileSync(new URL("./fixtures/story_hospital.json", import.meta.url), "utf8")).people;
const acts = (scenes) => scenes.flatMap((s) => s.acts || []);
const ev = (t, k, actor = 11, more = {}) => ({ id: t * 10 + (more.n || 0), t, k, actor, other: null, text: k, cap: `${k} caption`, ...more });

test("the hospital evacuation plays as one connected sequence, in order", () => {
  const megan = hospital["48610"];
  const scenes = storyScenes(megan, 15671);
  const kinds = acts(scenes).map((a) => a.k);
  const want = ["understands", "help", "bitten", "led_out", "isolate", "turned"];
  let at = -1;
  for (const k of want) {
    const j = kinds.indexOf(k, at + 1);
    assert.ok(j > at, `${k} after ${kinds[at]} in ${kinds.join(",")}`);
    at = j;
  }
  // the rescue, the bite and the turn are one scene, not a bite timer and a transformation
  const s = scenes.find((x) => (x.acts || []).some((a) => a.k === "help"));
  assert.ok(s.acts.some((a) => a.k === "bitten") && s.acts.some((a) => a.k === "turned"));
  // two different things at the same tick both stay
  assert.equal(acts(scenes).filter((a) => a.t === 4).length, 2);
  // each action keeps when, who and where
  for (const a of acts(scenes)) {
    assert.equal(typeof a.t, "number");
    assert.equal(a.subject, 48610);
  }
  assert.ok(acts(scenes).find((a) => a.k === "isolate").bld === 30220);
});

test("cinematic captions name the subject, hide timers and never fold fourteen debts into fourteen lines", () => {
  const scenes = storyScenes(hospital["48610"], 15671);
  const text = scenes.map((s) => s.text).join(" ");
  assert.doesNotMatch(text, /Hidden timer/);
  assert.doesNotMatch(text, /Grace/);                     // Megan did not bite Grace: Lauren did
  assert.ok(acts(scenes).filter((a) => a.k === "owe").length <= 1);
  assert.match(acts(scenes).find((a) => a.k === "bitten").text, /^Megan Diaz is bitten by what had been/);
  // the turn and the death at the same tick are one moment
  assert.equal(acts(scenes).filter((a) => a.t === 10).length, 1);
  // analytical mode keeps the timer
  S.cine = false;
  try { assert.match(storyScenes(hospital["48610"], 15671).map((s) => s.text).join(" "), /Hidden timer/); }
  finally { S.cine = true; }
});

test("a caption changes when its action happens", () => {
  const scene = storyScenes(hospital["48610"], 15671).find((x) => (x.acts || []).length > 3);
  assert.equal(reelAct(scene, scene.t), 0);
  const led = scene.acts.findIndex((a) => a.k === "led_out");
  assert.equal(reelAct(scene, scene.acts[led].t), led);
  assert.equal(reelAct(scene, scene.through + 3), scene.acts.length - 1);
});

test("unrelated close events stay apart and neither is lost", () => {
  // bitten at home; minutes later the refuge they had signed up with falls, across the county
  const tl = [ev(100, "bitten", 11, { bld: 1, x: 0, y: 0 }), ev(103, "refuge_fell", null, { bld: 2, x: 9000, y: 9000 })];
  const scenes = story(tl, { alive: true });
  assert.ok(acts(scenes).some((a) => a.k === "bitten") && acts(scenes).some((a) => a.k === "refuge_fell"));
  const s = scenes.find((x) => (x.acts || []).some((a) => a.k === "bitten"));
  assert.ok(!s.acts.some((a) => a.k === "refuge_fell"));
});

test("duplicates fold, sparse lives still end, and a partial run does not claim survival", () => {
  const dup = story([ev(50, "breach", 11, { bld: 3 }), ev(50, "breach", 11, { bld: 3, n: 1 })], { alive: true });
  assert.equal(acts(dup).filter((a) => a.k === "breach").length, 1);
  const sparse = story([ev(30, "help", 11, { bld: 4 })], null);
  assert.equal(sparse.at(-1).k, "ending");
  assert.doesNotMatch(sparse.at(-1).text, /still alive/);
  assert.match(sparse.at(-1).text, /record/);
  const lived = story([ev(30, "help", 11, { bld: 4 })], { alive: true });
  assert.match(lived.at(-1).text, /still alive/);
});

test("a crowded life keeps its ending", () => {
  const tl = Array.from({ length: 60 }, (_, j) => ev(j * 50, ["help", "breach", "bitten", "raid", "decoy", "mistaken"][j % 6], 11, { bld: j }));
  const scenes = story([...tl, ev(3100, "death", 11, { cause: "bitten" })], { alive: false });
  assert.ok(scenes.length <= 8);
  assert.equal(scenes.at(-1).acts.at(-1).k, "death");
});

// ------------------------------------------------------------------ task 2: one followed thing, through a turn
const { followedEnt, releaseFinalShot, newState } = vm.runInContext("({ followedEnt, releaseFinalShot, newState })", context);
function frames(setA, setB) {
  S.meta = { ...S.meta, population: 20, max_zombies: 20, ticks_per_day: 288, start_hour: 20 };
  S.nb = 4; S.hasB = true; S.hasRooms = true; S.view.s = 0.01; S.rawPos = true;
  S.A = newState(); S.B = newState(); S.A.t = 10; S.B.t = 11; S.tick = 10;
  setA(S.A); setB(S.B);
  S.folKey = null;
}
test("the followed entity is the person, then what they became, in the right building and room", () => {
  S.followId = 7; S.person = { id: 7, zombie: 0, timeline: [] }; S.lastEnt = null; S.finalOff = false;
  const inside = (s) => { s.hl[7] = 1; s.hx[7] = 5; s.hy[7] = 5; s.hb[7] = 2; s.hf[7] = 1; s.hr[7] = 3; };
  frames(inside, inside);
  let e = followedEnt();
  assert.deepEqual([e.kind, e.id, e.b, e.fl, e.room], ["h", 7, 2, 1, 3]);
  // turned: zombie id 0 (a real id) in the same room
  const turned = (s) => { s.zl[0] = 1; s.zx[0] = 5; s.zy[0] = 5; s.zb[0] = 2; s.zf[0] = 1; s.zr[0] = 3; };
  frames(turned, turned);
  e = followedEnt();
  assert.deepEqual([e.kind, e.id, e.b, e.fl, e.room, e.dead], ["z", 0, 2, 1, 3, true]);
  // left the building: the roof is not held open
  const out = (s) => { s.hl[7] = 1; s.hx[7] = 50; s.hy[7] = 5; };
  frames(out, out);
  assert.equal(followedEnt().b, -1);
});
test("a death without a turn holds a final shot until the scene changes", () => {
  S.followId = 7; S.person = { id: 7, zombie: null, timeline: [] }; S.lastEnt = null; S.finalOff = false;
  const alive = (s) => { s.hl[7] = 1; s.hx[7] = 5; s.hy[7] = 5; s.hb[7] = 2; };
  frames(alive, alive);
  followedEnt();
  frames(() => {}, () => {});
  let e = followedEnt();
  assert.equal(e.kind, "gone");
  assert.equal(e.b, 2);
  releaseFinalShot();
  assert.equal(followedEnt(), null);
});
