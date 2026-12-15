// Visual regression stills for the viewer: open a run in the real page, pin the clock and the camera
// for each scene in scenes.json, and save the map canvas as a PNG.
//
//   python -m zombiesim view runs/visual_review_east_11 --port 8765
//   node tests/visual/shoot.cjs --url http://127.0.0.1:8765 --out shots/after [--only siege] [--mode analytical]
//
// Needs Playwright (npm i -D playwright, or a global install). Stills are 960 x 600 map pixels.
const fs = require("fs");
const path = require("path");
const { chromium } = require("playwright");

const arg = (k, d) => { const i = process.argv.indexOf(`--${k}`); return i > 0 ? process.argv[i + 1] : d; };
const url = arg("url", "http://127.0.0.1:8765");
const out = arg("out", "shots");
const only = arg("only", "");
const mode = arg("mode", "");
const scale = +arg("scale", "1");
const scenes = JSON.parse(fs.readFileSync(path.join(__dirname, "scenes.json"), "utf8")).scenes
  .filter((s) => !only || only.split(",").some((o) => s.name.includes(o)));

(async () => {
  fs.mkdirSync(out, { recursive: true });
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1420, height: 600 }, deviceScaleFactor: scale });
  page.on("pageerror", (e) => console.error("page error:", e.message));
  page.on("console", (m) => { if (m.type() === "error") console.error("console:", m.text()); });
  await page.goto(url);
  await page.waitForFunction(() => typeof S !== "undefined" && S.A && S.A.t >= 0, null, { timeout: 120000 });
  const times = [];
  for (const sc of scenes) {
    const t0 = Date.now();
    await page.evaluate(async ({ sc, mode }) => {
      if (typeof setMode === "function" && mode) setMode(mode);
      setPlaying(false);
      stopReel(true);
      if (sc.follow != null) await follow(sc.follow, false);
      else { S.followId = -1; S.person = null; }
      S.selB = sc.selB ?? -1;
      seek(sc.tick);
      S.trail = [];
      if (sc.camera === "auto" && typeof storyCamera === "function") {
        S.followCam = true;
        S.cam && (S.cam.manual = false);
      } else {
        S.followCam = false;
        if (S.cam) S.cam.manual = true;
        if (sc.s === "fit") fitView();
        else {
          if (sc.cx != null) { S.view.cx = sc.cx; S.view.cy = sc.cy; }
          S.view.s = sc.s;
        }
      }
      S.heading = S.headTarget = sc.heading ?? HEADING0;
      S.zoomAnim = null; S.anchor = null;
    }, { sc, mode });
    // let the frames, the events and any camera move settle
    await page.waitForFunction((t) => !S.busy && S.A.t === Math.floor(t / snap()) * snap(), sc.tick, { timeout: 60000 });
    if (sc.follow != null && sc.camera !== "auto") {
      // centre on the followed person once their position is known
      await page.evaluate((sc) => { const fp = followedPos(); if (fp && sc.cx == null) { S.view.cx = fp[0]; S.view.cy = fp[1]; } }, sc);
    }
    await page.waitForTimeout(sc.camera === "auto" ? 4000 : 900);
    await page.evaluate(() => { S.k = tiltTarget(S.view.s); computeT(); render(); });
    await page.locator("#map").screenshot({ path: path.join(out, `${sc.name}.png`) });
    // render cost: the mean of 20 frames at the scene's camera, in the page
    const ms = await page.evaluate(() => { const t = performance.now(); for (let k = 0; k < 20; k++) render(); return (performance.now() - t) / 20; });
    times.push({ scene: sc.name, render_ms: +ms.toFixed(2) });
    console.log(`${sc.name}  render ${ms.toFixed(1)} ms`);
  }
  fs.writeFileSync(path.join(out, "render-times.json"), JSON.stringify(times, null, 1));
  await browser.close();
})().catch((e) => { console.error(e); process.exit(1); });
