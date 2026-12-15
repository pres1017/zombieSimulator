"use strict";
// Light through the day. The map is drawn in daylight colours and the hour's light multiplies
// everything that doesn't shine on its own: cool and dim at night, rosy at dawn, white at noon, gold
// toward sunset. What does shine (windows, porch and street lamps, floodlights, generators) is
// drawn after, unlit, so night leaves islands of light where the simulation has power and people.
//
// Nothing here changes the run: it reads the clock, the grid's feeders (power.json), who is in each
// building, and what each building has (bflags.bin), and draws.

// [hour, light (r, g, b multiplier), night (how much lamps and windows show), shadow strength]
const LIGHT_KEYS = [
  [0.0, [0.29, 0.33, 0.52], 1.00, 0.00],
  [4.9, [0.30, 0.34, 0.52], 1.00, 0.00],
  [5.8, [0.44, 0.47, 0.64], 0.80, 0.05],   // first grey
  [6.5, [0.72, 0.72, 0.86], 0.40, 0.22],   // dawn: cool, the sun's side of things rosy (sunWarm)
  [7.4, [0.94, 0.92, 0.90], 0.08, 0.34],   // morning
  [9.5, [1.00, 0.98, 0.94], 0.00, 0.38],
  [12.5, [1.04, 1.03, 1.00], 0.00, 0.34],  // midday: the brightest, the shortest shadows
  [15.5, [1.00, 0.96, 0.88], 0.00, 0.38],  // afternoon
  [18.0, [1.00, 0.88, 0.72], 0.05, 0.42],  // golden hour
  [19.0, [0.88, 0.64, 0.58], 0.30, 0.30],  // sunset
  [19.8, [0.50, 0.46, 0.64], 0.70, 0.10],  // twilight
  [20.8, [0.31, 0.34, 0.53], 1.00, 0.00],  // night
  [24.0, [0.29, 0.33, 0.52], 1.00, 0.00],
];
const PHASE_NAMES = [[5.8, "night"], [6.9, "dawn"], [10.5, "morning"], [14.5, "midday"], [17.8, "afternoon"],
  [19.3, "sunset"], [20.6, "twilight"], [24, "night"]];
const SUNRISE = 6.4, SUNSET = 19.6, SUN_MAX = 68 * Math.PI / 180;   // a Texas spring
const NO_LIGHT = { mul: [1, 1, 1], night: 0, shadow: 0, sun: [0, 0], sunAlt: 0, sunK: 0, shadowLen: 0, phase: "day", hour: 12, key: -1 };

// the light at tick t: interpolated through the day, never stepped
function lightAt(t) {
  if (!S.showNight) return NO_LIGHT;
  const h = (minuteOf(t) % 1440) / 60;
  let k = 1;
  while (k < LIGHT_KEYS.length - 1 && LIGHT_KEYS[k][0] < h) k++;
  const a = LIGHT_KEYS[k - 1], b = LIGHT_KEYS[k];
  let u = (h - a[0]) / Math.max(1e-6, b[0] - a[0]);
  u = u * u * (3 - 2 * u);
  const mix = (p, q) => p + (q - p) * u;
  const L = { mul: [0, 1, 2].map((j) => mix(a[1][j], b[1][j])), night: mix(a[2], b[2]), shadow: mix(a[3], b[3]), hour: h };
  L.phase = PHASE_NAMES.find(([e]) => h < e)[1];
  // the sun: up in the east, round by the south, down in the west
  const day = (h - SUNRISE) / (SUNSET - SUNRISE);
  if (day > 0 && day < 1) {
    const az = (90 + 180 * day) * Math.PI / 180;          // from north, clockwise
    L.sunAlt = SUN_MAX * Math.sin(Math.PI * day);
    L.sun = [Math.sin(az), Math.cos(az)];                  // toward the sun, on the ground (x east, y north)
    L.sunK = Math.min(1, Math.sin(Math.PI * day) * 2.2);   // how directional the light is
    L.shadowLen = Math.min(3.2, 1 / Math.tan(Math.max(0.12, L.sunAlt)));
  } else {
    L.sunAlt = 0; L.sun = [-0.7, 0.7]; L.sunK = 0; L.shadowLen = 0;   // moonlight from the north-west, flat
  }
  // the light to the nearest few minutes: colours worked out under it can be kept till it moves on
  L.key = Math.round(h * 12);
  return L;
}
// a colour lit by the hour's light; mul darkens or lightens it (wall facing), alpha optional
function litRGB(c, mul, alpha, L) {
  const m = (L || S.L || NO_LIGHT).mul;
  const r = Math.min(255, Math.round(c[0] * mul * m[0])), g = Math.min(255, Math.round(c[1] * mul * m[1])), b = Math.min(255, Math.round(c[2] * mul * m[2]));
  return alpha == null ? `rgb(${r},${g},${b})` : `rgba(${r},${g},${b},${alpha})`;
}
// a colour lit by the hour's light with the low sun's warm light (alpha warm) laid over it: one fill
function litWarm(c, mul, warm) {
  const m = (S.L || NO_LIGHT).mul, w = warm > 0.02 ? warm : 0, W = [255, 168, 112];
  const ch = (j) => Math.round(Math.min(255, c[j] * mul * m[j]) * (1 - w) + W[j] * w);
  return `rgb(${ch(0)},${ch(1)},${ch(2)})`;
}
// how bright a wall facing (nx, ny) is: lit by the sun when it's up, from the north-west at night
function sunTone(nx, ny) {
  const L = S.L || NO_LIGHT;
  const flat = 0.67 + 0.13 * (ny - nx) / Math.SQRT2;          // the old fixed light
  if (!L.sunK) return flat * 0.96;
  const d = Math.max(0, nx * L.sun[0] + ny * L.sun[1]) * Math.cos(L.sunAlt);
  return flat * (1 - L.sunK) + (0.6 + 0.48 * d) * L.sunK;
}
// low sun: the walls facing it catch a warm light (rose at dawn, gold toward sunset); an alpha for it
function sunWarm(nx, ny) {
  const L = S.L || NO_LIGHT;
  if (!L.sunK) return 0;
  const d = Math.max(0, nx * L.sun[0] + ny * L.sun[1]);
  return d * L.sunK * Math.max(0, 1 - Math.sin(L.sunAlt) * 2.2) * 0.42;
}
function roofTone() {
  const L = S.L || NO_LIGHT;
  return 0.9 + 0.14 * Math.sin(L.sunAlt || 0);
}
// multiply what's drawn so far by the light (call after the ground, before what stands up)
function applyLight(g, L) {
  if (!L || L === NO_LIGHT) return;
  g.save();
  g.setTransform(S.dpr, 0, 0, S.dpr, 0, 0);
  g.globalCompositeOperation = "multiply";
  const m = L.mul.map((v) => Math.round(Math.min(1, v) * 255));
  g.fillStyle = `rgb(${m[0]},${m[1]},${m[2]})`;
  g.fillRect(0, 0, S.W, S.H);
  if (L.mul[0] > 1) {                                           // midday: a touch brighter than the palette
    g.globalCompositeOperation = "lighter";
    g.fillStyle = `rgba(255,252,240,${Math.min(0.08, (L.mul[0] - 1) * 1.4)})`;
    g.fillRect(0, 0, S.W, S.H);
  }
  g.restore();
}

// ------------------------------------------------------------------ what shines
// a soft round glow, drawn once and stamped with drawImage (cheaper than a gradient per light)
let _glow = null;
function glowSprite() {
  if (_glow) return _glow;
  const c = document.createElement("canvas");
  c.width = c.height = 64;
  const g = c.getContext("2d");
  const gr = g.createRadialGradient(32, 32, 0, 32, 32, 32);
  gr.addColorStop(0, "rgba(255,255,255,1)"); gr.addColorStop(0.25, "rgba(255,255,255,0.55)");
  gr.addColorStop(0.6, "rgba(255,255,255,0.16)"); gr.addColorStop(1, "rgba(255,255,255,0)");
  g.fillStyle = gr; g.fillRect(0, 0, 64, 64);
  _glow = c;
  return c;
}
// tinted copies of the glow, one per colour
const _glowTint = new Map();
function glowOf(col) {
  let c = _glowTint.get(col);
  if (c) return c;
  c = document.createElement("canvas");
  c.width = c.height = 64;
  const g = c.getContext("2d");
  g.drawImage(glowSprite(), 0, 0);
  g.globalCompositeOperation = "source-in";
  g.fillStyle = col; g.fillRect(0, 0, 64, 64);
  _glowTint.set(col, c);
  return c;
}
const WARM = "rgb(255,196,120)", CANDLE = "rgb(255,150,70)", SODIUM = "rgb(255,176,96)", COOL = "rgb(214,228,255)";

// which feeder a point is on (power.json: 2 km cells, sorted keys)
function feederAt(x, y) {
  const P = S.power;
  if (!P) return -1;
  const key = Math.floor(y / P.cell) * P.nxc + Math.floor(x / P.cell);
  let lo = 0, hi = P.keys.length;
  while (lo < hi) { const m = (lo + hi) >> 1; if (P.keys[m] < key) lo = m + 1; else hi = m; }
  return lo < P.keys.length && P.keys[lo] === key ? lo : -1;
}
// is the power on at (x, y), or in building i, at the current hour
function poweredAt(x, y, ps) {
  if (!ps) return powerOn(S.tick);
  if (!ps.grid) return false;
  const f = feederAt(x, y);
  return f < 0 ? true : !!ps.fon[f];
}

// how a building shines tonight: 0 dark, else [window colour, window strength, ground glow radius m, glow colour, glow strength]
// powered and occupied: warm windows; occupied without power: a candle or a lantern, or a generator's
// full light; powered and empty: a porch light at a house, the lot lights at a business that is still open
const B_LIT_BIZ = new Set([4, 5, 6, 7, 8, 9, 13, 14, 15, 16, 17, 18, 19, 20]);
function shineOf(i, occ, powered) {
  const t = S.blds[i * 10 + 2];
  const gen = S.bflags && (S.bflags[i] & 1);
  if (occ) {
    if (powered || gen) return [WARM, 0.95, 9 + Math.min(14, occ * 1.2), WARM, 0.36];
    return [CANDLE, 0.45 + 0.15 * hsh(i, 91), 5, CANDLE, 0.2];
  }
  if (!powered) return null;
  if (B_LIT_BIZ.has(t)) {
    // a business left lit at night, until the town has emptied out around it
    return [WARM, 0.55, 22, SODIUM, 0.4];
  }
  if (B_RES.has(t) && hsh(i, 92) < 0.5) return [null, 0, 4 + 3 * hsh(i, 93), WARM, 0.24];     // a porch light
  return null;
}

// street lights in town: every ~40 m along town streets, on the feeder under them; built once
function buildLamps() {
  const R = S.roads, out = [];
  const towns = S.meta.towns || [];
  for (let k = 0; k < R.length; k += 5) {
    const cls = R[k + 4] % 10;
    if (cls < 1 || cls > 4) continue;
    const x0 = R[k], y0 = R[k + 1], x1 = R[k + 2], y1 = R[k + 3];
    const mx = (x0 + x1) / 2, my = (y0 + y1) / 2;
    const town = towns.find((t) => (t.x - mx) ** 2 + (t.y - my) ** 2 < (t.r * 0.95) ** 2);
    if (!town) continue;
    const len = Math.hypot(x1 - x0, y1 - y0), n = Math.floor(len / 42);
    const nx = -(y1 - y0) / (len || 1), ny = (x1 - x0) / (len || 1), off = cls <= 2 ? 7 : 5;
    for (let j = 0; j < n; j++) {
      const u = (j + 0.5 + (hsh(k, j) - 0.5) * 0.3) / n, side = (j + k) % 2 ? 1 : -1;
      const x = x0 + (x1 - x0) * u + nx * off * side, y = y0 + (y1 - y0) * u + ny * off * side;
      out.push(x, y, feederAt(x, y));
    }
  }
  S.lamps = new Float32Array(out);
}

// window light on the ground round each building, at a night's strength of `night`
function buildingGlows(g, night, lit) {
  const A = S.A, Bl = S.blds, s = S.view.s;
  const each = typeof lit !== "boolean";
  const far = s < 0.25;                          // town scale and out: a point of light per building
  for (let i = 0; i < S.nb; i++) {
    const t = Bl[i * 10 + 2];
    if (t === 22) continue;
    const x = sx(Bl[i * 10]), y = sy(Bl[i * 10 + 1]);
    if (!inV(x, y, 60)) continue;
    const powered = each ? !!lit[i] : lit;
    const sh = shineOf(i, A.bocc[i], powered);
    if (!sh) continue;
    const size = Math.max(Bl[i * 10 + 7], Bl[i * 10 + 8]);
    let r = (size / 2 + sh[2]) * s;
    if (far) r = Math.max(r, sh[1] > 0.6 ? 2.6 : 1.6);
    const a = sh[4] * night * (far ? 1.6 : 1);
    if (a < 0.01 || r < 0.6) continue;
    g.globalAlpha = Math.min(1, a);
    g.drawImage(glowOf(sh[3]), x - r, y - r, 2 * r, 2 * r);
  }
}
// ground glows: window light spilling onto the ground, porch and street lamps. Drawn on the ground
// (flat-screen coordinates through groundT when tilted), after the light, before what stands up
function drawGroundGlows(g, L, ps, lit) {
  if (!L || L.night < 0.02 || !S.hasB) return;
  const s = S.view.s;
  g.save();
  g.globalCompositeOperation = "lighter";
  if (s < 0.25 && !(S.k > 0) && typeof document !== "undefined") {
    // town scale and out: thousands of points of light, the same until the frame or the view
    // changes; drawn once at full night into their own layer, then laid on at the night's strength
    const key = [S.A.t, S.view.cx, S.view.cy, s, S.W, S.H, S.dpr].join(",");
    let C = S.glowLayer;
    if (!C || C.key !== key || C.lit !== lit || C.nb !== S.nb) {
      const c = C ? C.c : document.createElement("canvas");
      c.width = Math.round(S.W * S.dpr); c.height = Math.round(S.H * S.dpr);
      const cg = c.getContext("2d");
      cg.setTransform(S.dpr, 0, 0, S.dpr, 0, 0);
      cg.globalCompositeOperation = "lighter";
      buildingGlows(cg, 1, lit);
      C = S.glowLayer = { c, key, lit, nb: S.nb };
    }
    g.setTransform(1, 0, 0, 1, 0, 0);
    g.globalAlpha = Math.min(1, L.night);
    g.drawImage(C.c, 0, 0);
    g.setTransform(S.dpr, 0, 0, S.dpr, 0, 0);
  } else buildingGlows(g, L.night, lit);
  if (S.lamps && s > 0.12) {
    const Lp = S.lamps, r = Math.max(2, 13 * s);
    g.globalAlpha = Math.min(1, 0.5 * L.night);
    const img = glowOf(SODIUM);
    for (let k = 0; k < Lp.length; k += 3) {
      const x = sx(Lp[k]), y = sy(Lp[k + 1]);
      if (!inV(x, y, r)) continue;
      const f = Lp[k + 2];
      if (ps ? !ps.grid || (f >= 0 && !ps.fon[f]) : !powerOn(S.tick)) continue;
      g.drawImage(img, x - r, y - r, 2 * r, 2 * r);
    }
  }
  g.restore();
}

// ------------------------------------------------------------------ shadows
// a building's shadow on the ground: the hull of its outline and the outline moved along the sun's
// shadow by its height (an L-shaped house casts a slightly fuller shadow than it should). Kept in
// metres per building and made again only when the sun has moved
let _shKey = "", _shCache = null;
function shadowHull(i, ex, ey) {
  let c = _shCache[i];
  if (c) return c;
  const h = archTop(i), pts = footprint(i), all = [];
  for (const p of pts) { all.push(p, [p[0] + ex * h, p[1] + ey * h]); }
  const hull = convexHull(all);
  // an L, a T or a star: its hull would shade its own courtyards. The exact shadow instead: the
  // outline, the outline moved, and each wall swept, all turned the same way so they add up.
  if (pts.length > 4 && Math.abs(polyArea(pts)) < 0.86 * Math.abs(polyArea(convexHull(pts)))) {
    const ccw = (q) => (polyArea(q) < 0 ? q.reverse() : q);
    c = [ccw(pts.slice()), ccw(pts.map((p) => [p[0] + ex * h, p[1] + ey * h]))];
    for (let k = 0; k < pts.length; k++) {
      const p = pts[k], q = pts[(k + 1) % pts.length];
      c.push(ccw([p, q, [q[0] + ex * h, q[1] + ey * h], [p[0] + ex * h, p[1] + ey * h]]));
    }
  } else c = [hull];
  _shCache[i] = c;
  return c;
}
// every building's shadow in view, in flat-screen coordinates (the caller sets groundT when tilted)
function drawShadows(g, L) {
  if (!L || L.shadow < 0.02 || !L.shadowLen || S.view.s < 0.3) return;
  const Bl = S.blds, s = S.view.s;
  // metres of shadow per metre of height, rounded so the cache lasts a few minutes of sun
  const ex = Math.round(-L.sun[0] * L.shadowLen * 40) / 40, ey = Math.round(-L.sun[1] * L.shadowLen * 40) / 40;
  const key = ex + "," + ey;
  if (key !== _shKey || !_shCache || _shCache.length !== S.nb) { _shKey = key; _shCache = new Array(S.nb); }
  g.fillStyle = `rgba(12,16,34,${L.shadow})`;
  g.beginPath();
  for (let i = 0; i < S.nb; i++) {
    const t = Bl[i * 10 + 2];
    if (B_NODRAW.has(t)) continue;
    const x = sx(Bl[i * 10]), y = sy(Bl[i * 10 + 1]);
    if (!inV(x, y, (Math.max(Bl[i * 10 + 7], Bl[i * 10 + 8]) + 12 * L.shadowLen) * s)) continue;
    if (footprint(i).length < 3) continue;
    for (const H of shadowHull(i, ex, ey)) {
      g.moveTo(sx(H[0][0]), sy(H[0][1]));
      for (let k = 1; k < H.length; k++) g.lineTo(sx(H[k][0]), sy(H[k][1]));
      g.closePath();
    }
  }
  g.fill();
}
// the screen offset of a shadow cast by something h metres tall standing at (x, y), tilted view
function shadowVec(x, y, h) {
  const L = S.L;
  if (!L || !L.shadowLen) return null;
  const a = P(x, y, 0), b = P(x - L.sun[0] * L.shadowLen * h, y - L.sun[1] * L.shadowLen * h, 0);
  return [b[0] - a[0], b[1] - a[1]];
}

// figures stay readable at night: the light on them never drops below half
// the undead darker than the living, so they part even in grey
const ZOMBIE_SKIN = [150, 156, 130], ZOMBIE_DOT = [92, 98, 80], HUMAN_DOT = [242, 232, 206];
function pawnRGB(c, alpha, mul) {
  const L = S.L || NO_LIGHT, m = L.mul.map((v) => Math.max(0.5, v)), k = mul == null ? 1 : mul;
  const r = Math.min(255, Math.round(c[0] * k * m[0])), g = Math.min(255, Math.round(c[1] * k * m[1])), b = Math.min(255, Math.round(c[2] * k * m[2]));
  return alpha == null ? `rgb(${r},${g},${b})` : `rgba(${r},${g},${b},${alpha})`;
}
