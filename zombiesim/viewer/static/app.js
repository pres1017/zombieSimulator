"use strict";
// zombiesim viewer: replays a run's frames on a map, with a follow-cam side
// panel built from the event log and an interior view of any building.

const $ = (id) => document.getElementById(id);
const S = {
  meta: null, roads: null, blds: null, nb: 0, water: null, waterCanvas: null, names: [],
  view: { cx: 0, cy: 0, s: 0.02 }, W: 0, H: 0, dpr: 1,
  tick: 0, maxTick: 0, playing: false, speed: 0.25,
  days: new Map(), dayLoads: new Map(), hc: 6, zc: 5, hasB: false,
  A: null, B: null, need: -1, busy: false,
  followId: -1, person: null, followCam: true, trail: [], back: [], next: null,
  selB: -1, building: null,
  evBlocks: new Map(), evLoads: new Map(),
  showInf: true, showEv: true, showSound: true, showHeat: true, showNight: true, showCap: true, reel: null,
  elev: null, shade: null, showTerrain: true, exag: 4,
  base: null, baseKey: "", lastUi: 0, lastPanelTick: -1e9,
  fields: null,
  gen: 0, rate: 0, rateHist: [], capped: 0,   // a live run: data generation, arrival rate (sim min/s), speed cap
  // the isometric close-up (iso.js): how far tilted (0 flat .. 1), the ground's map, the flat map's
  // part on screen, a world point to hold under the cursor while the tilt changes, what was drawn where
  k: 0, tiltMode: "auto", T: { a: 1, b: 0, c: 0, d: 1, det: 1 }, fx0: 0, fy0: 0, fx1: 0, fy1: 0,
  anchor: null, pick3d: null, pickInside: [], fpCache: null, zoomAnim: null,
  animT: 0, rawPos: false, fightZ: null, fightH: null, fightId: -1, bgrid: null, hulls: null,   // motion.js
  heading: HEADING0, headTarget: HEADING0,
  mode: "cinematic", cine: true, L: null, bflags: null, lamps: null, cam: null,   // light.js, camera.js   // which way the tilted view is turned (Q/E, right-drag)
};
const EV_BLOCK = 72;
const MAX_ZOOM = 20;        // px per metre: a person about 35 px tall
const LIVE_MARGIN = 6;      // a live run never plays closer than this (30 sim minutes) to the newest data
const LIVE_LAG = 24;        // and, keeping up with it, aims to be this far (2 sim hours) behind
const MARK_COLOR = {
  bitten: "#ff5a4a", death: "#9aa0a6", turned: "#d0473a", rose: "#d0473a", crash: "#ffd166",
  drowned: "#4ea8de", escaped: "#ffffff", lure: "#b5e48c", offroad: "#ffd166", breach: "#ff8c42",
  help: "#6cc48a", led_out: "#6cc48a", raid: "#c77dff", decoy: "#4cc9f0", harvest_start: "#ffd166",
  bunker: "#e9c46a", radio_help: "#e9c46a", isolate: "#bdb2ff", locked_away: "#bdb2ff",
  turned_back: "#ffd166", turned_back_cordon: "#ffd166", enclave: "#e9c46a", exiled: "#bdb2ff",
  brawl: "#f28482", breakdown: "#cdb4db", together: "#ffafcc", talked_down: "#a8dadc", breakup: "#cdb4db",
  sniped: "#fff3b0", shot_stranger: "#ff4d6d", mistaken: "#ff4d6d", warned_off: "#ffd166", raid_repelled: "#c77dff",
  scratched: "#ff9f80", amputation: "#cdb4db", turned_from_door: "#ffd166", held_off: "#fff3b0",
};
const SOUND_STYLE = {   // kind name -> [color, label]
  gunshot: ["#ffffff", "gunshot"], generator: ["#ffb347", "generator"], combine: ["#ffe066", "combine"],
  air_horn: ["#4cc9f0", "air horn"], tin_cans: ["#b5e48c", "tin cans"], car_alarm: ["#ff8c42", "car alarm"],
  siren: ["#7aa2ff", "siren"], dog_bark: ["#c9a27a", "dog"], engine_idle: ["#8a939b", ""], engine_moving: ["#8a939b", ""],
};
// building categories by type id (see constants.py)
const B_RES = new Set([0, 1, 2, 3, 21]), B_INST = new Set([8, 9, 10, 11, 12, 13, 14, 15, 16, 19]);
const B_HIDDEN = new Set([22, 23]);   // bunkers and sheds live under/beside others

// ------------------------------------------------------------------ time
const dtMin = () => S.meta.tick_minutes;
const snap = () => S.meta.snap_every;
const minuteOf = (t) => S.meta.start_hour * 60 + t * dtMin();
const dayOf = (t) => Math.floor(minuteOf(t) / 1440);
function clockStr(t, short) {
  const m = minuteOf(t);
  const d = Math.floor(m / 1440), hh = Math.floor((m % 1440) / 60), mm = Math.floor(m % 60);
  const hm = String(hh).padStart(2, "0") + ":" + String(mm).padStart(2, "0");
  return short ? `d${d} ${hm}` : `Day ${d} · ${hm}`;
}
function darkness(t) {
  const h = (minuteOf(t) % 1440) / 60;
  // full dark 20:30-05:30, twilight ramps either side
  if (h >= 20.5 || h < 5.5) return 1;
  if (h >= 18.5) return (h - 18.5) / 2;
  if (h < 7.5) return 1 - (h - 5.5) / 2;
  return 0;
}
// which buildings have power at tick t (runs with power.json); cached per hour
function powerState(t) {
  const P = S.power;
  if (!P) return null;
  const hr = Math.floor(t * S.meta.tick_minutes / 60);
  if (S.powerCache && S.powerCache.hr === hr) return S.powerCache;
  const nf = P.keys.length;
  const fon = new Uint8Array(nf).fill(1);
  let grid = true;
  for (const o of P.outages) {
    if (o[1] <= t && (o[2] === null || t < o[2])) { if (o[0] < 0) grid = false; else fon[o[0]] = 0; }
  }
  const b = new Uint8Array(S.nb);
  let on = 0;
  if (grid) for (let i = 0; i < S.nb; i++) { b[i] = fon[P.bf[i]]; on += b[i]; }
  let water = true;
  for (const w of P.water_off || []) if (w[0] <= t && (w[1] === null || t < w[1])) water = false;
  S.powerCache = { hr, b, share: on / S.nb, grid, water, fon };
  return S.powerCache;
}
const PHASES = [[0.55, "collapsing"], [0.35, "in a full emergency"], [0.15, "strained"], [0, "holding"]];
function utilLine(t) {
  const ps = powerState(t), u = S.meta.utilities;
  if (!ps || !u) return "";
  const day = Math.floor(t / S.meta.ticks_per_day);
  const rec = u.daily.length ? u.daily[Math.max(0, Math.min(u.daily.length - 1, day))] : null;
  const st = rec ? rec.stress : 0;
  const texas = PHASES.find(([a]) => st >= a)[1];
  const power = ps.grid ? `power ${Math.round(ps.share * 100)}%` : "no grid";
  return `${power} · town water ${ps.water ? "on" : "off"} · rest of Texas ${texas}`;
}
const powerOn = (t) => S.meta.power_fail_day == null || t < S.meta.power_fail_day * S.meta.ticks_per_day;

// ------------------------------------------------------------------ loading
async function getJSON(u) { const r = await fetch(u); if (!r.ok) throw new Error(u + " " + r.status); return r.json(); }
async function getBin(u) { const r = await fetch(u); if (!r.ok) throw new Error(u + " " + r.status); return r.arrayBuffer(); }

function loadDay(d) {
  if (S.days.has(d)) return Promise.resolve(S.days.get(d));
  if (S.dayLoads.has(d)) return S.dayLoads.get(d);
  const gen = S.gen;
  const p = getBin(`/api/day/${d}`).then((buf) => {
    const day = { d, frames: parseFrames(buf) };
    if (gen === S.gen) S.days.set(d, day);
    if (S.dayLoads.get(d) === p) S.dayLoads.delete(d);
    if (S.days.size > 8) {
      for (const k of S.days.keys()) { if (Math.abs(k - d) > 3) { S.days.delete(k); break; } }
    }
    return day;
  });
  S.dayLoads.set(d, p);
  return p;
}

function parseFrames(buf) {
  const a = new Int32Array(buf);
  let p = 0;
  const n = a[p++] || 0, hc = a[p++] || 6, zc = a[p++] || 5, bc = a[p++] || 6, sc = a[p++] || 4, pc = a[p++] || 3;
  if (n) { S.hc = hc; S.zc = zc; S.hasB = hc >= 9; S.hasRooms = hc >= 10; }
  const frames = [];
  for (let i = 0; i < n; i++) {
    const t = a[p++], nh = a[p++], nz = a[p++], nb = a[p++], ns = a[p++], nc = a[p++];
    const h = a.subarray(p, p + nh * hc); p += nh * hc;
    const z = a.subarray(p, p + nz * zc); p += nz * zc;
    const b = a.subarray(p, p + nb * bc); p += nb * bc;
    const s = a.subarray(p, p + ns * sc); p += ns * sc;
    const c = a.subarray(p, p + nc * pc); p += nc * pc;    // corners turned since the last frame
    frames.push({ t, h, z, b, s, c, hc, zc, bc, sc });
  }
  return frames;
}
// a live run's newest day: fetch only the frames after the last one held, and add them on
async function extendDay(d) {
  const day = S.days.get(d);
  if (!day || !day.frames.length) { S.days.delete(d); return; }
  const last = day.frames[day.frames.length - 1].t;
  const more = parseFrames(await getBin(`/api/day/${d}?after=${last}`));
  if (S.days.get(d) !== day) return;
  for (const fr of more) if (fr.t > day.frames[day.frames.length - 1].t) day.frames.push(fr);
}

function newState() {
  const N = S.meta.population, M = S.meta.max_zombies, NB = S.nb;
  return {
    t: -1,
    hx: new Float32Array(N), hy: new Float32Array(N), ha: new Int8Array(N), hi: new Uint8Array(N), hl: new Uint8Array(N),
    hb: new Int32Array(N).fill(-1), hf: new Int8Array(N), hcar: new Uint8Array(N), hr: new Int16Array(N).fill(-1),
    zx: new Float32Array(M), zy: new Float32Array(M), zs: new Int8Array(M), zl: new Uint8Array(M),
    zb: new Int32Array(M).fill(-1), zf: new Int8Array(M), zcr: new Uint8Array(M), zr: new Int16Array(M).fill(-1),
    bocc: new Int32Array(NB), bpress: new Int32Array(NB), bhp: new Float32Array(NB), bbr: new Uint8Array(NB), bzin: new Int32Array(NB),
  };
}
function resetState(s) {
  s.hl.fill(0); s.zl.fill(0); s.hb.fill(-1); s.zb.fill(-1); s.hr.fill(-1); s.zr.fill(-1); s.hcar.fill(0); s.zcr.fill(0);
  s.bocc.fill(0); s.bpress.fill(0); s.bbr.fill(0); s.bzin.fill(0);
  for (let i = 0; i < S.nb; i++) s.bhp[i] = S.blds[i * 10 + 4];
}
function copyState(dst, src) {
  for (const k of ["hx", "hy", "ha", "hi", "hl", "hb", "hf", "hcar", "hr", "zx", "zy", "zs", "zl", "zb", "zf", "zcr", "zr", "bocc", "bpress", "bhp", "bbr", "bzin"]) dst[k].set(src[k]);
  dst.t = src.t;
}
function applyFrame(s, fr) {
  const h = fr.h, z = fr.z, b = fr.b, hc = fr.hc, zc = fr.zc, bc = fr.bc;
  for (let k = 0; k < h.length; k += hc) {
    const id = h[k];
    s.hx[id] = h[k + 1]; s.hy[id] = h[k + 2]; s.ha[id] = h[k + 3]; s.hi[id] = h[k + 4]; s.hl[id] = h[k + 5];
    if (hc >= 9) { s.hb[id] = h[k + 6]; s.hf[id] = h[k + 7]; s.hcar[id] = h[k + 8]; }
    if (hc >= 10) s.hr[id] = h[k + 9];        // the room (rooms.py), when the run had interiors on
  }
  for (let k = 0; k < z.length; k += zc) {
    const id = z[k];
    if (id >= s.zx.length) continue;
    s.zx[id] = z[k + 1]; s.zy[id] = z[k + 2]; s.zs[id] = z[k + 3]; s.zl[id] = z[k + 4];
    if (zc >= 7) { s.zb[id] = z[k + 5]; s.zf[id] = z[k + 6]; }
    if (zc >= 8) s.zcr[id] = z[k + 7];
    if (zc >= 9) s.zr[id] = z[k + 8];
  }
  for (let k = 0; k < b.length; k += bc) {
    const id = b[k];
    s.bocc[id] = b[k + 1]; s.bpress[id] = b[k + 2]; s.bhp[id] = b[k + 3]; s.bbr[id] = b[k + 4]; s.bzin[id] = b[k + 5];
  }
  s.t = fr.t;
}

async function buildAt(st, ft) {
  const day = await loadDay(dayOf(ft));
  resetState(st);
  if (!day.frames.length) { st.t = ft; return; }
  for (const fr of day.frames) {
    if (fr.t > ft) break;
    applyFrame(st, fr);
  }
  st.t = ft;
}

// move a state to frame ft: forward through the same day's frames when it can, else rebuild the day
async function advanceTo(st, ft) {
  if (st.t < 0 || st.t > ft || dayOf(st.t) !== dayOf(ft)) return buildAt(st, ft);
  const day = await loadDay(dayOf(ft));
  for (const fr of day.frames) {
    if (fr.t <= st.t) continue;
    if (fr.t > ft) break;
    applyFrame(st, fr);
  }
  st.t = ft;
}

async function ensureFrames(tick) {
  const fa = Math.min(Math.floor(tick / snap()) * snap(), lastFrameTick());
  if (S.A.t === fa && S.B.t >= fa) return;
  if (S.busy) { S.need = tick; return; }
  S.busy = true;
  try {
    if (S.B.t === fa && S.A.t === fa - snap()) {
      const tmp = S.A; S.A = S.B; S.B = tmp;
    } else if (S.A.t !== fa) {
      await advanceTo(S.A, fa);
    }
    const fb = Math.min(fa + snap(), lastFrameTick());
    if (fb === fa) { copyState(S.B, S.A); }
    else if (dayOf(fb) === dayOf(fa)) {
      const day = await loadDay(dayOf(fb));
      const fr = day.frames.find((f) => f.t === fb);
      copyState(S.B, S.A);
      if (fr) applyFrame(S.B, fr); else S.B.t = fb;
    } else {
      await buildAt(S.B, fb);
    }
    loadDay(dayOf(fb) + 1).catch(() => {});
  } finally {
    S.busy = false;
    $("loading").classList.add("hidden");
  }
  if (S.need >= 0) { const n = S.need; S.need = -1; ensureFrames(n); }
}
const lastFrameTick = () => Math.floor(Math.max(0, S.maxTick - 1) / snap()) * snap();

// sounds recorded in frames whose time is within (t0, t1]
function soundsBetween(t0, t1) {
  const out = [];
  for (let d = dayOf(Math.max(0, t0)); d <= dayOf(t1); d++) {
    const day = S.days.get(d);
    if (!day) continue;
    for (const fr of day.frames) {
      if (fr.t <= t0 || fr.t > t1 || !fr.s.length) continue;
      for (let k = 0; k < fr.s.length; k += fr.sc) out.push([fr.t, fr.s[k], fr.s[k + 1], fr.s[k + 2], fr.s[k + 3]]);
    }
  }
  return out;
}

// ------------------------------------------------------------------ events
function evBlock(b) {
  if (S.evBlocks.has(b)) return S.evBlocks.get(b);
  if (!S.evLoads.has(b) && b >= 0 && b * EV_BLOCK <= S.maxTick) {
    const gen = S.gen;
    S.evLoads.set(b, getJSON(`/api/events?t0=${b * EV_BLOCK}&t1=${b * EV_BLOCK + EV_BLOCK - 1}`).then((r) => {
      if (gen === S.gen) S.evBlocks.set(b, r);
      S.evLoads.delete(b); S.lastPanelTick = -1e9;
    }).catch(() => S.evLoads.delete(b)));
  }
  return null;
}
function eventsBetween(t0, t1, key) {
  const out = [];
  for (let b = Math.floor(t0 / EV_BLOCK); b <= Math.floor(t1 / EV_BLOCK); b++) {
    const blk = evBlock(b);
    if (!blk) continue;
    for (const e of blk[key]) { const t = key === "markers" ? e[0] : e.t; if (t >= t0 && t <= t1) out.push(e); }
  }
  return out;
}

// ------------------------------------------------------------------ view
function resize() {
  const c = $("map");
  S.dpr = window.devicePixelRatio || 1;
  const fitOf = (W, H) => S.meta ? Math.min(W / S.meta.width, H / S.meta.height) : 0;
  const before = S.W && S.H ? fitOf(S.W, S.H) : 0;
  S.W = c.clientWidth; S.H = c.clientHeight;
  // as much of the county in view as before: fitted stays fitted, zoomed in stays as close
  if (before > 0 && S.view && S.view.s) S.view.s *= fitOf(S.W, S.H) / before;
  c.width = Math.round(S.W * S.dpr); c.height = Math.round(S.H * S.dpr);
  const cv = $("curve");
  cv.width = Math.round(cv.clientWidth * S.dpr); cv.height = Math.round(cv.clientHeight * S.dpr);
  computeT();
  S.baseKey = "";
  drawCurve();
}
function fitView() {
  const m = S.meta;
  S.view.cx = m.width / 2; S.view.cy = m.height / 2;
  S.view.s = Math.min(S.W / m.width, S.H / m.height) * 0.96;
}
const sx = (x) => (x - S.view.cx) * S.view.s + S.W / 2;
const sy = (y) => S.H / 2 - (y - S.view.cy) * S.view.s;
const wx = (px) => (px - S.W / 2) / S.view.s + S.view.cx;
const wy = (py) => S.view.cy - (py - S.H / 2) / S.view.s;
function zoomAt(px, py, f) {
  const [x, y] = toWorld(px, py);
  S.view.s = Math.max(0.004, Math.min(MAX_ZOOM, S.view.s * f));
  // keep that point under the cursor, now and while the tilt eases to its new angle
  S.anchor = { X: px, Y: py, x, y };
  holdAnchor();
}
function holdAnchor() {
  const a = S.anchor;
  if (!a) return;
  const [u, v] = invM(a.X - S.W / 2, a.Y - S.H / 2);
  S.view.cx = a.x - u / S.view.s;
  S.view.cy = a.y + v / S.view.s;
}
// the zoom buttons glide rather than jump, so the tilt can be seen to come on
function zoomGlide(f) {
  S.zoomAnim = { from: S.view.s, to: Math.max(0.004, Math.min(MAX_ZOOM, S.view.s * f)), t: 0 };
}

// water from the 50 m grid, drawn at its true width with the corners rounded, in a slate blue
// that can't be mistaken for the living
// hill shading: light from the north-west, the ground's slope exaggerated (Navarro is prairie: about
// 100 m between its highest and lowest ground), drawn once at grid size and scaled up smoothly
function buildShade() {
  const m = S.meta, nx = m.water_nx, ny = m.water_ny, E = S.elev, cell = m.water_cell, k = S.exag;
  const c = document.createElement("canvas");
  c.width = nx; c.height = ny;
  const g = c.getContext("2d");
  const img = g.createImageData(nx, ny);
  const at = (ix, iy) => E[Math.min(ny - 1, Math.max(0, iy)) * nx + Math.min(nx - 1, Math.max(0, ix))];
  const alt = Math.PI / 4, lx = -Math.cos(alt) / Math.SQRT2, ly = Math.cos(alt) / Math.SQRT2, lz = Math.sin(alt);
  for (let iy = 0; iy < ny; iy++) for (let ix = 0; ix < nx; ix++) {
    const dx = ((at(ix + 1, iy) - at(ix - 1, iy)) / (2 * cell)) * k;      // rise to the east
    const dy = ((at(ix, iy + 1) - at(ix, iy - 1)) / (2 * cell)) * k;      // rise to the north
    const n = Math.hypot(dx, dy, 1);
    const d = ((-dx * lx - dy * ly + lz) / n) - lz;                        // lit (+) or in shade (-), flat = 0
    const o = ((ny - 1 - iy) * nx + ix) * 4;                               // north at the top
    const v = d > 0 ? 255 : 0;
    img.data[o] = v; img.data[o + 1] = v; img.data[o + 2] = v;
    img.data[o + 3] = Math.min(150, Math.abs(d) * (d > 0 ? 420 : 520));
  }
  g.putImageData(img, 0, 0);
  S.shade = c;
}

function buildWater() {
  const m = S.meta, nx = m.water_nx, ny = m.water_ny;
  const K = Math.max(1, Math.min(4, Math.floor(4096 / Math.max(nx, ny))));
  const wet = new Float32Array(nx * ny), deep = new Float32Array(nx * ny);
  // a light [1 4 1] blur rounds the grid's corners; with the edge at 0.42 a creek one cell wide
  // still draws about one cell wide
  const at = (ix, iy) => S.water[Math.min(ny - 1, Math.max(0, iy)) * nx + Math.min(nx - 1, Math.max(0, ix))];
  for (let iy = 0; iy < ny; iy++) for (let ix = 0; ix < nx; ix++) {
    let w = 0, d = 0;
    for (let dy = -1; dy <= 1; dy++) for (let dx = -1; dx <= 1; dx++) {
      const k = (dx ? 1 : 4) * (dy ? 1 : 4), v = at(ix + dx, iy + dy);
      if (v) w += k; if (v >= 2) d += k;
    }
    wet[iy * nx + ix] = w / 36; deep[iy * nx + ix] = d / 36;
  }
  S.wetF = wet; S.deepF = deep;
  const W = nx * K, H = ny * K;
  const c = document.createElement("canvas");
  c.width = W; c.height = H;
  const g = c.getContext("2d");
  const img = g.createImageData(W, H);
  const bil = (a, gx, gy) => {
    const x0 = Math.max(0, Math.min(nx - 1, Math.floor(gx))), y0 = Math.max(0, Math.min(ny - 1, Math.floor(gy)));
    const x1 = Math.min(nx - 1, x0 + 1), y1 = Math.min(ny - 1, y0 + 1);
    const fx = Math.max(0, Math.min(1, gx - x0)), fy = Math.max(0, Math.min(1, gy - y0));
    return (a[y0 * nx + x0] * (1 - fx) + a[y0 * nx + x1] * fx) * (1 - fy) + (a[y1 * nx + x0] * (1 - fx) + a[y1 * nx + x1] * fx) * fy;
  };
  for (let oy = 0; oy < H; oy++) {
    const gy = (oy + 0.5) / K - 0.5, row = (H - 1 - oy) * W;
    for (let ox = 0; ox < W; ox++) {
      const gx = (ox + 0.5) / K - 0.5;
      const v = bil(wet, gx, gy);
      if (v < 0.36) continue;
      const a = Math.min(1, (v - 0.36) / 0.12), dp = Math.min(1, Math.max(0, (bil(deep, gx, gy) - 0.3) * 3));
      const o = (row + ox) * 4;
      img.data[o] = 58 - 20 * dp; img.data[o + 1] = 100 - 24 * dp; img.data[o + 2] = 122 - 16 * dp;
      img.data[o + 3] = 255 * a;
    }
  }
  g.putImageData(img, 0, 0);
  S.waterCanvas = c;
}

// fields behind each farmhouse, oriented with its road (deterministic, from the building id)
function buildFields() {
  const out = [];
  for (let i = 0; i < S.nb; i++) {
    if (S.blds[i * 10 + 2] !== 2) continue;
    const x = S.blds[i * 10], y = S.blds[i * 10 + 1], a = S.blds[i * 10 + 6];
    const r1 = ((i * 2654435761) >>> 0) / 4294967296, r2 = ((i * 40503 + 7) % 1000) / 1000;
    out.push([x, y, a, 180 + r1 * 220, 120 + r2 * 160, r1 < 0.5 ? 0 : 1]);
  }
  S.fields = out;
}

// a building's shape: its real outline on maps built from OpenStreetMap, else a rectangle along its road
function bShape(g, i) {
  if (S.polyPtr) {
    const p0 = S.polyPtr[i + 1], p1 = S.polyPtr[i + 2], P = S.polyXY;
    g.moveTo(sx(P[p0 * 2]), sy(P[p0 * 2 + 1]));
    for (let p = p0 + 1; p < p1; p++) g.lineTo(sx(P[p * 2]), sy(P[p * 2 + 1]));
    g.closePath();
    return;
  }
  const B = S.blds;
  rotRect(g, B[i * 10], B[i * 10 + 1], B[i * 10 + 7], B[i * 10 + 8], B[i * 10 + 6]);
}

function rotRect(g, x, y, w, h, a) {
  const c = Math.cos(a), s = Math.sin(a);
  const hw = w / 2, hh = h / 2;
  // world -> screen with y flipped
  const pts = [[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]].map(([u, v]) => [sx(x + u * c - v * s), sy(y + u * s + v * c)]);
  g.moveTo(pts[0][0], pts[0][1]);
  for (let k = 1; k < 4; k++) g.lineTo(pts[k][0], pts[k][1]);
  g.closePath();
}

// daylight colours: the hour's light (light.js) darkens and tints them
const ROAD_STYLE = {
  0: ["#5d5c58", 2.6, 12], 1: ["#62615d", 1.9, 9], 2: ["#686864", 1.1, 7], 3: ["#6f6e69", 0.9, 6], 4: ["#7a7568", 0.7, 4],
  5: ["rgba(150,128,92,0.42)", 0.6, 1.8],   // farm tracks and driveways
};
const ROAD_EDGE = { 0: "#8f8a7c", 1: "#8a8679", 2: "#85816f" };   // shoulders on the bigger roads, close in
const GROUND = "#66704a", OFFMAP = "#262a22", TOWN_GROUND = "rgba(150,138,112,0.22)";
// the water's edge, traced cell by cell over the softened grid (marching squares, clipped polygons)
function waterPath(g, F, thr) {
  const m = S.meta, nx = m.water_nx, ny = m.water_ny, cw = m.width / nx, ch = m.height / ny;
  const [wx0, wy0, wx1, wy1] = baseBounds(0);          // the part of the map the base covers
  const x0 = Math.max(0, Math.floor(wx0 / cw - 1)), x1 = Math.min(nx - 2, Math.ceil(wx1 / cw));
  const y0 = Math.max(0, Math.floor(wy0 / ch - 1)), y1 = Math.min(ny - 2, Math.ceil(wy1 / ch));
  g.beginPath();
  const cx = [0, 1, 1, 0], cy = [0, 0, 1, 1];
  for (let iy = y0; iy <= y1; iy++) for (let ix = x0; ix <= x1; ix++) {
    const v = [F[iy * nx + ix], F[iy * nx + ix + 1], F[(iy + 1) * nx + ix + 1], F[(iy + 1) * nx + ix]];
    if (v[0] < thr && v[1] < thr && v[2] < thr && v[3] < thr) continue;
    let first = true;
    for (let k = 0; k < 4; k++) {
      const a = v[k], b = v[(k + 1) & 3];
      const px = (ix + cx[k] + 0.5) * cw, py = (iy + cy[k] + 0.5) * ch;
      if (a >= thr) { const X = sx(px), Y = sy(py); if (first) { g.moveTo(X, Y); first = false; } else g.lineTo(X, Y); }
      if ((a >= thr) !== (b >= thr)) {
        const t = (thr - a) / (b - a);
        const qx = (ix + cx[k] + (cx[(k + 1) & 3] - cx[k]) * t + 0.5) * cw, qy = (iy + cy[k] + (cy[(k + 1) & 3] - cy[k]) * t + 0.5) * ch;
        const X = sx(qx), Y = sy(qy); if (first) { g.moveTo(X, Y); first = false; } else g.lineTo(X, Y);
      }
    }
    g.closePath();
  }
}
function drawWaterVector(g) {
  // a muddy bank, the shallows paler at the edge, then deep water
  const s = S.view.s;
  g.strokeStyle = "rgba(146,132,98,0.6)"; g.lineWidth = Math.max(1, 4 * s); waterPath(g, S.wetF, 0.42); g.stroke();
  g.fillStyle = "rgb(58,100,122)"; g.fill();
  g.save(); g.clip();
  g.strokeStyle = "rgba(96,140,146,0.55)"; g.lineWidth = Math.max(1, 7 * s); g.stroke();
  g.strokeStyle = "rgba(120,160,160,0.5)"; g.lineWidth = Math.max(0.6, 2 * s); g.stroke();
  g.restore();
  g.fillStyle = "rgb(40,78,104)"; waterPath(g, S.deepF, 0.42); g.fill();
}
// the map underneath: drawn flat, and redrawn only when the view moves. Tilted, it covers the part
// of the flat map the tilted screen shows (fx0..fx1, fy0..fy1, bigger than the screen), at a
// resolution capped so the canvas stays a sane size
// Panning keeps the base: the first time the view pans off it, it is drawn again with a margin
// round the view; then it is only shifted until the view leaves the margin, and when it does, what
// is still good is copied across pixel for pixel and only the strips newly in view are drawn.
// S.baseAt holds the view it was drawn for and the flat-screen rect it covered then.
function drawBase() {
  const tilted = S.k > 0, s = S.view.s;
  const key = [S.view.s, S.W, S.H, S.k, S.k ? S.heading : 0].join(",");
  const B0 = S.baseAt;
  let ox = 0, oy = 0;
  if (key === S.baseKey && S.base && B0) {
    ox = B0.x0 + (B0.cx - S.view.cx) * s; oy = B0.y0 + (S.view.cy - B0.cy) * s;      // its corner now
    if (S.fx0 >= ox && S.fy0 >= oy && S.fx1 <= ox + (B0.x1 - B0.x0) && S.fy1 <= oy + (B0.y1 - B0.y0)) return;
  }
  // the margin only when the view has panned (a zoom or a turn redraws at once, at the screen's size)
  const panned = key === S.baseKey && !!S.base && !!B0;
  S.baseKey = key;
  const keep = [S.fx0, S.fy0, S.fx1, S.fy1];
  const bw0 = S.fx1 - S.fx0, bh0 = S.fy1 - S.fy0;
  // the resolution the view alone would get; the margin adds pixels rather than blurring the ground
  const bs = tilted ? Math.min(S.dpr, Math.sqrt(9e6 / (bw0 * bh0))) : S.dpr;
  // a margin of up to a quarter each side, within a pixel budget (much bigger and the browser stops
  // keeping the canvas on the GPU, and every frame pays to draw it)
  const mf = panned ? Math.max(0, Math.min(0.25, (Math.sqrt(7.5e6 / (bs * bs * bw0 * bh0)) - 1) / 2)) : 0;
  const mx = bw0 * mf, my = bh0 * mf;
  let x0 = S.fx0 - mx, y0 = S.fy0 - my;
  // panned: on the old base's pixel grid, so its pixels copy across exactly
  if (panned) { x0 = ox + Math.floor((x0 - ox) * bs) / bs; y0 = oy + Math.floor((y0 - oy) * bs) / bs; }
  const pw = Math.ceil((S.fx1 + mx - x0) * bs), ph = Math.ceil((S.fy1 + my - y0) * bs);
  const old = S.base;
  const c = panned ? (S.baseSpare || document.createElement("canvas")) : (S.base || document.createElement("canvas"));
  c.width = pw; c.height = ph;
  const g = c.getContext("2d");
  S.baseScale = bs;
  S.baseAt = { cx: S.view.cx, cy: S.view.cy, x0, y0, x1: x0 + pw / bs, y1: y0 + ph / bs };
  // what has to be drawn, in the new base's pixels: all of it, or what the old one doesn't cover
  let strips = [[0, 0, pw, ph]];
  if (panned) {
    const ax = Math.round((ox - x0) * bs), ay = Math.round((oy - y0) * bs);
    const bx = ax + old.width, by = ay + old.height;
    if (ax < pw && ay < ph && bx > 0 && by > 0) {
      g.drawImage(old, ax, ay);
      const my0 = Math.max(0, ay), my1 = Math.min(ph, by);
      strips = [[0, 0, pw, my0], [0, my1, pw, ph], [0, my0, Math.max(0, ax), my1], [Math.min(pw, bx), my0, pw, my1]]
        .filter((r) => r[2] > r[0] && r[3] > r[1]);
    }
    S.baseSpare = old;
    S.base = c;
  } else S.base = c;
  try {
    for (const [a, b, e, f] of strips) {
      g.save();
      if (strips.length > 1 || panned) { g.beginPath(); g.rect(a, b, e - a, f - b); g.clip(); }
      g.setTransform(bs, 0, 0, bs, -x0 * bs, -y0 * bs);
      // culled as if the whole base were drawn (what reaches into a strip from outside it must
      // still be drawn), clipped to the strip so only its pixels are filled
      S.fx0 = x0; S.fy0 = y0; S.fx1 = x0 + pw / bs; S.fy1 = y0 + ph / bs;
      drawBaseLayers(g);
      g.restore();
    }
  } finally { [S.fx0, S.fy0, S.fx1, S.fy1] = keep; }
}
// the base where the view is now: flat, pixel for pixel; tilted, through the ground's transform
function drawBaseImage(g) {
  const B = S.baseAt, s = S.view.s;
  const x = B.x0 + (B.cx - S.view.cx) * s, y = B.y0 + (S.view.cy - B.cy) * s;
  if (S.k > 0) { g.drawImage(S.base, x, y, B.x1 - B.x0, B.y1 - B.y0); return; }
  g.setTransform(1, 0, 0, 1, 0, 0);
  g.drawImage(S.base, Math.round(x * S.dpr), Math.round(y * S.dpr));
}
function drawBaseLayers(g) {
  const m = S.meta, s = S.view.s;
  g.fillStyle = OFFMAP; g.fillRect(S.fx0, S.fy0, S.fx1 - S.fx0, S.fy1 - S.fy0);
  if (S.polyPtr) drawGroundLayer(g);       // the ground, fields, yards and lots (terrain.js)
  else { g.fillStyle = GROUND; g.fillRect(sx(0), sy(m.height), m.width * s, m.height * s); }       // the ground, fields, yards and lots (terrain.js)
  // fields around farms (invented maps)
  if (S.fields) {
    const cols = ["rgba(70,82,48,0.32)", "rgba(88,78,50,0.28)"];
    for (const ci of [0, 1]) {
      g.fillStyle = cols[ci]; g.beginPath();
      for (const f of S.fields) {
        if (f[5] !== ci) continue;
        const x = sx(f[0]), y = sy(f[1]);
        if (!inV(x, y, 60)) continue;
        // set back from the road, behind the house
        const off = f[4] * 0.6;
        rotRect(g, f[0] - Math.sin(f[2]) * off, f[1] + Math.cos(f[2]) * off, f[3], f[4], f[2]);
      }
      g.fill();
    }
  }
  if (S.shade && S.showTerrain && !S.polyPtr) {     // (on real maps it is laid into the ground)
    g.imageSmoothingEnabled = true;
    g.drawImage(S.shade, sx(0), sy(m.height), m.width * s, m.height * s);
  }
  if (s * m.width / m.water_nx < 8 || !S.wetF) {
    drawGrid(g, S.waterCanvas);
  } else {
    drawWaterVector(g);        // close in, trace the banks so they stay sharp
  }
  for (const t of m.towns) {
    g.fillStyle = TOWN_GROUND;
    g.beginPath(); g.arc(sx(t.x), sy(t.y), Math.max(2, t.r * s * 1.05), 0, Math.PI * 2); g.fill();
  }
  // roads: casing first when zoomed in, so streets read as streets between building blocks
  const R = S.roads;
  const zoomed = s > 0.25;
  if (s > 0.9) {             // shoulders: a paler edge either side of the bigger roads
    for (const cls of [2, 1, 0]) {
      g.strokeStyle = ROAD_EDGE[cls]; g.lineWidth = (ROAD_STYLE[cls][2] + 2.4) * s; g.lineCap = "round";
      g.beginPath();
      for (let k = 0; k < R.length; k += 5) {
        if (R[k + 4] % 10 !== cls) continue;
        g.moveTo(sx(R[k]), sy(R[k + 1])); g.lineTo(sx(R[k + 2]), sy(R[k + 3]));
      }
      g.stroke();
    }
  }
  for (const cls of [5, 4, 3, 2, 1, 0]) {
    if (cls === 3 && s < 0.03) continue;
    if (cls === 5 && s < 0.2) continue;
    const [col, w, realW] = ROAD_STYLE[cls];
    g.strokeStyle = col;
    g.lineWidth = zoomed ? Math.max(1, realW * s) : Math.max(0.5, w * Math.min(1.6, Math.max(0.6, s * 40)));
    g.lineCap = "round";
    g.beginPath();
    for (let k = 0; k < R.length; k += 5) {
      if (R[k + 4] % 10 !== cls) continue;
      g.moveTo(sx(R[k]), sy(R[k + 1])); g.lineTo(sx(R[k + 2]), sy(R[k + 3]));
    }
    g.stroke();
  }
  // edge lines on the highways, close in
  if (s > 1.6) {
    g.strokeStyle = "rgba(232,230,220,0.55)"; g.lineWidth = Math.max(0.8, 0.15 * s);
    g.beginPath();
    for (let k = 0; k < R.length; k += 5) {
      const cls = R[k + 4] % 10;
      if (cls > 1 || R[k + 4] >= 10) continue;
      const dx = R[k + 2] - R[k], dy = R[k + 3] - R[k + 1], l = Math.hypot(dx, dy) || 1, o = ROAD_STYLE[cls][2] / 2 - 0.5;
      const ox = -dy / l * o, oy = dx / l * o;
      g.moveTo(sx(R[k] + ox), sy(R[k + 1] + oy)); g.lineTo(sx(R[k + 2] + ox), sy(R[k + 3] + oy));
      g.moveTo(sx(R[k] - ox), sy(R[k + 1] - oy)); g.lineTo(sx(R[k + 2] - ox), sy(R[k + 3] - oy));
    }
    g.stroke();
  }
  // centre lines on the highways, close in
  if (s > 1.2) {
    g.strokeStyle = "rgba(226,190,90,0.75)"; g.lineWidth = Math.max(1, 0.25 * s); g.setLineDash([3 * s, 4 * s]);
    g.beginPath();
    for (let k = 0; k < R.length; k += 5) {
      if (R[k + 4] % 10 > 1) continue;
      g.moveTo(sx(R[k]), sy(R[k + 1])); g.lineTo(sx(R[k + 2]), sy(R[k + 3]));
    }
    g.stroke(); g.setLineDash([]);
  }
  g.strokeStyle = "#9a968c"; g.lineWidth = zoomed ? Math.max(2, 10 * s) : 2.5;
  g.beginPath();
  for (let k = 0; k < R.length; k += 5) if (R[k + 4] >= 10) { g.moveTo(sx(R[k]), sy(R[k + 1])); g.lineTo(sx(R[k + 2]), sy(R[k + 3])); }
  g.stroke();
  // building footprints, by use
  if (s > 0.06) {
    const B = S.blds;
    const groups = [["#857a70", B_RES], ["#8a8a88", null], ["#93776a", B_INST]];
    for (const [col, set] of groups) {
      g.fillStyle = col; g.beginPath();
      for (let i = 0; i < S.nb; i++) {
        const t = B[i * 10 + 2];
        if (B_NODRAW.has(t)) continue;
        const inSet = set === null ? !B_RES.has(t) && !B_INST.has(t) : set.has(t);
        if (!inSet) continue;
        const x = sx(B[i * 10]), y = sy(B[i * 10 + 1]);
        const w = B[i * 10 + 7], d = B[i * 10 + 8];
        if (!inV(x, y, 8 + Math.hypot(w, d) * s / 2)) continue;     // a big one reaches in from further off
        if (w * s < 2) { const r = Math.max(1, w * s); g.rect(x - r / 2, y - r / 2, r, r); }
        else bShape(g, i);
      }
      g.fill();
    }
  }
}

// town names, landmarks and the attribution, upright on the screen; proj(x, y) -> screen point
function drawPlaceLabels(g, proj) {
  const m = S.meta, s = S.view.s;
  // places; landmark labels below keep clear of town names and of each other
  const placed = [];
  const free = (x0, y0, x1, y1) => placed.every((r) => x1 < r[0] || x0 > r[2] || y1 < r[1] || y0 > r[3]);
  g.textAlign = "center";
  // drawn over the dots: a dark halo keeps them readable on a crowd
  g.lineJoin = "round"; g.lineWidth = 3; g.strokeStyle = "rgba(10,13,12,0.8)";
  for (const t of m.towns) {
    const big = !t.hamlet;
    if (!big && s < 0.02) continue;
    g.fillStyle = big ? "rgba(230,230,220,0.85)" : "rgba(200,200,190,0.6)";
    g.font = big ? "600 13px system-ui, sans-serif" : "11px system-ui, sans-serif";
    const [X, Y0] = proj(t.x, t.y), Y = Y0 - Math.max(10, t.r * s) - 4, tw = g.measureText(t.name).width;
    if (!free(X - tw / 2 - 2, Y - 12, X + tw / 2 + 2, Y + 3)) continue;
    S.townHits.push({ t, X, Y, tw });
    g.strokeText(t.name, X, Y);
    g.fillText(t.name, X, Y);
    placed.push([X - tw / 2 - 2, Y - 12, X + tw / 2 + 2, Y + 3]);
  }
  // Towns have first claim on their names. Fit one badge per cluster before the landmarks.
  g.save();
  g.font = "600 11px system-ui, sans-serif";
  const shown = [];
  for (const { x, y, text, danger, peak } of S.badges.sort((a, b) => b.rank - a.rank)) {
    if (x < 0 || x > S.W || y < 0 || y > S.H || shown.length >= 35) continue;
    if (peak && shown.some(([u, v]) => Math.hypot(x - u, y - v) < 115)) continue;
    const w = g.measureText(text).width + 12;
    const col = danger ? "#ffaf98" : "#f5d898";
    for (const [dx, dy] of peak ? [[52, -34], [-52, -34], [50, 34], [-50, 34]] : [[0, -8], [0, -26]]) {
      const X = x + dx, Y = y + dy, l = X - w / 2, r = l + w;
      if (l < 3 || r > S.W - 3 || Y < 12 || Y > S.H - 12 || !free(l - 3, Y - 11, r + 3, Y + 11)) continue;
      if (peak || dy < -10) {
        g.strokeStyle = col; g.lineWidth = 1;
        g.beginPath(); g.moveTo(x, y); g.lineTo(X, Y); g.stroke();
      }
      g.fillStyle = "#121619ef"; g.beginPath(); g.roundRect(l, Y - 9, w, 18, 5); g.fill();
      g.fillStyle = col; g.fillText(text, X, Y + 4);
      placed.push([l, Y - 9, r, Y + 9]);
      shown.push([x, y]);
      break;
    }
  }
  g.restore();
  if (m.attribution) {
    g.font = "10px system-ui, sans-serif"; g.textAlign = "right";
    g.fillStyle = "rgba(200,200,190,0.55)";
    g.fillText(m.attribution.replace("(c)", "\u00a9"), S.W - 8, S.H - 8);
  }
  g.font = "11px system-ui, sans-serif"; g.textAlign = "left";
  const label = { hospital: "Hospital", gunshop: "Gun shop", depot: "Food depot", sheriff: "Sheriff", island_cabin: "Island cabin",
    marina: "Marina", radio_station: "Radio station", main_pharmacy: "Pharmacy", water_plant: "Water plant" };
  // landmarks that share a corner get their labels stacked rather than printed over each other
  for (const [k, p] of Object.entries(m.pois)) {
    if (!label[k]) continue;
    if (s < 0.06 && !["hospital", "depot", "island_cabin"].includes(k)) continue;
    if (S.cine && s > 0.9) continue;          // close in, the buildings say what they are
    const [x, y] = proj(p.x, p.y);
    g.fillStyle = "#e9c46a"; g.beginPath(); g.moveTo(x, y - 5); g.lineTo(x + 4, y); g.lineTo(x, y + 5); g.lineTo(x - 4, y); g.fill();
    const tw = g.measureText(label[k]).width;
    for (const dy of [0, 13, -13, 26, -26]) {
      const ty = y + 4 + dy;
      if (!free(x + 6, ty - 10, x + 8 + tw, ty + 2)) continue;
      placed.push([x + 6, ty - 10, x + 8 + tw, ty + 2]);
      if (dy) { g.strokeStyle = "rgba(233,196,106,0.4)"; g.lineWidth = 1; g.beginPath(); g.moveTo(x + 4, y); g.lineTo(x + 6, ty - 4); g.stroke(); }
      g.strokeStyle = "rgba(10,13,12,0.8)"; g.lineWidth = 3; g.strokeText(label[k], x + 7, ty);
      g.fillStyle = "rgba(233,196,106,0.85)"; g.fillText(label[k], x + 7, ty);
      break;
    }
  }
  return placed.map((r) => [r[0], r[1], r[2] - r[0], r[3] - r[1]]);   // as [x, y, w, h], for the captions to keep clear of
}

// ------------------------------------------------------------------ render
function frac() {
  if (S.B.t <= S.A.t) return 0;
  return Math.max(0, Math.min(1, (S.tick - S.A.t) / (S.B.t - S.A.t)));
}
function outdoorH(st, i) { return st.hl[i] && st.hb[i] < 0; }
// the corners people turned on the way to frame t: id -> [start, end) rows of that frame's corner list
function bendsAt(t) {
  if (S.bendT === t) return S.bendMap;
  const day = S.days.get(dayOf(t));
  if (!day) return null;
  S.bendT = t; S.bendMap = null;
  const fr = day.frames.find((x) => x.t === t);
  if (fr && fr.c && fr.c.length) {
    const m = new Map(), c = fr.c;
    for (let k = 0; k < c.length; k += 3) { const e = m.get(c[k]); if (e) e[1] = k + 3; else m.set(c[k], [k, k + 3]); }
    S.bendMap = { m, c };
  }
  return S.bendMap;
}
// a point fraction f of the way along x0,y0 -> corners -> x1,y1, at an even pace
function alongPath(x0, y0, c, k0, k1, x1, y1, f) {
  let total = 0, px = x0, py = y0;
  for (let k = k0; k <= k1; k += 3) {
    const qx = k < k1 ? c[k + 1] : x1, qy = k < k1 ? c[k + 2] : y1;
    total += Math.hypot(qx - px, qy - py); px = qx; py = qy;
  }
  let want = total * f; px = x0; py = y0;
  for (let k = k0; k <= k1; k += 3) {
    const qx = k < k1 ? c[k + 1] : x1, qy = k < k1 ? c[k + 2] : y1;
    const d = Math.hypot(qx - px, qy - py);
    if (d >= want && d > 0) return [px + (qx - px) * want / d, py + (qy - py) * want / d];
    want -= d; px = qx; py = qy;
  }
  return [x1, y1];
}
// where someone is at fraction f between frames; close in, motion.js bends their walk round buildings
// and adds the small motions between frames
function posH(i, f) {
  const A = S.A, B = S.B;
  const a = A.hl[i], b = B.hl[i];
  let p = null, bent = false;
  if (a && b) {
    const bm = B.t > A.t ? bendsAt(B.t) : null, e = bm && bm.m.get(i);
    if (e) { p = alongPath(A.hx[i], A.hy[i], bm.c, e[0], e[1], B.hx[i], B.hy[i], f); bent = true; }
    else p = [A.hx[i] + (B.hx[i] - A.hx[i]) * f, A.hy[i] + (B.hy[i] - A.hy[i]) * f];
  } else if (a && f < 0.5) p = [A.hx[i], A.hy[i]];
  else if (b && f >= 0.5) p = [B.hx[i], B.hy[i]];
  return p && motionOn() ? moveH(i, f, p, bent) : p;
}
function posZ(i, f) {
  const A = S.A, B = S.B;
  const a = A.zl[i], b = B.zl[i];
  let p = null;
  if (a && b) p = [A.zx[i] + (B.zx[i] - A.zx[i]) * f, A.zy[i] + (B.zy[i] - A.zy[i]) * f];
  else if (a && f < 0.5) p = [A.zx[i], A.zy[i]];
  else if (b && f >= 0.5) p = [B.zx[i], B.zy[i]];
  return p && motionOn() ? moveZ(i, f, p) : p;
}
// is this person visibly outdoors at fraction f between frames?
function hOut(i, f) {
  if (!S.hasB) return true;
  const st = f < 0.5 ? S.A : S.B;
  return st.hb[i] < 0;
}
// brutes: twice the size, near-black, with a pulsing ember glow, visible at any zoom
function drawBrutes(g, b, r) {
  const R = Math.max(3.2, r * 1.9);
  const pulse = 0.55 + 0.25 * Math.sin(performance.now() / 260);
  g.save();
  for (let k = 0; k < b.length; k += 3) {
    const x = b[k], y = b[k + 1], low = b[k + 2];
    const w = low ? R * 1.4 : R, h = low ? R * 0.55 : R;
    const glow = g.createRadialGradient(x, y, 0, x, y, R * 2.4);
    glow.addColorStop(0, `rgba(255,96,40,${0.55 * pulse})`);
    glow.addColorStop(1, "rgba(255,96,40,0)");
    g.fillStyle = glow;
    g.fillRect(x - R * 2.4, y - R * 2.4, R * 4.8, R * 4.8);
    g.fillStyle = "#3a0a07";
    g.fillRect(x - w / 2, y - h / 2, w, h);
    g.strokeStyle = `rgba(255,140,66,${0.6 + 0.3 * pulse})`;
    g.lineWidth = 1;
    g.strokeRect(x - w / 2, y - h / 2, w, h);
  }
  g.restore();
}

function zOut(i, f) {
  if (!S.hasB) return true;
  const st = f < 0.5 ? S.A : S.B;
  return st.zb[i] < 0;
}

function render() {
  S.followDrawnW = S.followDrawn ? S.followDrawnW : null;   // where the cutaway put them last frame (the camera's aim)
  S.badges = []; S.townHits = []; S.followDrawn = null;
  if (S.k > 0) { renderTilted(); return; }
  S.pick3d = null; S.pickInside = [];
  const c = $("map"), g = c.getContext("2d");
  drawBase();
  g.setTransform(1, 0, 0, 1, 0, 0);
  drawBaseImage(g);
  g.setTransform(S.dpr, 0, 0, S.dpr, 0, 0);
  if (!S.A || S.A.t < 0) return;
  const f = frac(), s = S.view.s;
  const W = S.W, H = S.H;
  const A = S.A, B = S.B;
  motionFrame(f);
  const L = S.L = lightAt(S.tick), dark = L.night;
  const ps = powerState(S.tick);
  const lit = ps ? ps.b : powerOn(S.tick);
  drawShadows(g, L);
  applyLight(g, L);
  drawGroundGlows(g, L, ps, lit);
  drawCollapseWash(g);
  const infMarks = drawBuildingsLive(g, dark, lit);
  const cine = S.cine;
  const ZCOL = cine ? pawnRGB(ZOMBIE_DOT, 0.95) : "rgba(208,71,58,0.85)";

  // the dead: a heat map of crowds when zoomed out, dots when closer
  const r = Math.max(1.1, Math.min(4 + Math.max(0, Math.min(2.5, (s - 0.5) * 2.5)), s * 30));   // a little larger at street level
  const M = A.zl.length;
  const heat = S.showHeat && s < 0.09;
  let grid = null, gw = 0, gh = 0;
  const cell = 250;
  if (heat) { gw = Math.ceil(S.meta.width / cell); gh = Math.ceil(S.meta.height / cell); grid = new Float32Array(gw * gh); }
  g.fillStyle = ZCOL;
  g.beginPath();
  const crawlers = [], brutes = [], others = [], lurkers = [], pressers = [];
  const zk = S.zkind;
  for (let i = 0; i < M; i++) {
    if (!A.zl[i] && !B.zl[i]) continue;
    if (!zOut(i, f)) continue;
    const p = posZ(i, f); if (!p) continue;
    if (grid) { const gx = Math.min(gw - 1, Math.max(0, Math.floor(p[0] / cell))), gy = Math.min(gh - 1, Math.max(0, Math.floor(p[1] / cell))); grid[gy * gw + gx]++; }
    const x = sx(p[0]), y = sy(p[1]);
    if (!inV(x, y, 4)) continue;
    if (zk && zk[i] === 1) { brutes.push(x, y, A.zcr[i]); continue; }
    if (zk && (zk[i] === 2 || zk[i] === 4) && !A.zcr[i]) { others.push(x, y, zk[i]); continue; }
    if (zk && zk[i] === 3 && !A.zcr[i]) { lurkers.push(x, y); continue; }
    if (A.zcr[i]) { crawlers.push(x, y); continue; }
    if ((f < 0.5 ? A : B).zs[i] === 4) { pressers.push(x, y); continue; }
    g.rect(x - r / 2, y - r / 2, r, r);
  }
  g.fill();
  if (pressers.length) {
    // pressing on a wall: the same as the building's outline when it's under siege
    const rp = r * 1.15;
    g.fillStyle = cine ? ZCOL : PRESS_COL;
    g.beginPath();
    for (let k = 0; k < pressers.length; k += 2) g.rect(pressers[k] - rp / 2, pressers[k + 1] - rp / 2, rp, rp);
    g.fill();
  }
  if (crawlers.length) {
    // the crippled: low and flat, a darker red, dragging along behind the crowd
    g.fillStyle = cine ? pawnRGB([96, 100, 82], 0.9) : "rgba(150,40,32,0.9)";
    g.beginPath();
    for (let k = 0; k < crawlers.length; k += 2) g.rect(crawlers[k] - r * 0.6, crawlers[k + 1] - r * 0.2, r * 1.2, r * 0.45);
    g.fill();
  }
  if (lurkers.length) {
    // lurkers: barely there, a dim outline you notice only when you look
    g.strokeStyle = cine ? pawnRGB(ZOMBIE_SKIN, 0.4) : "rgba(208,71,58,0.45)";
    g.lineWidth = 1;
    g.beginPath();
    for (let k = 0; k < lurkers.length; k += 2) g.rect(lurkers[k] - r / 2, lurkers[k + 1] - r / 2, r, r);
    g.stroke();
  }
  for (let k = 0; k < others.length; k += 3) {
    const x = others[k], y = others[k + 1];
    if (others[k + 2] === 4) {
      // runners: a streak
      g.fillStyle = cine ? ZCOL : "#ff3b2f";
      g.fillRect(x - r * 0.35, y - r * 0.75, r * 0.7, r * 1.5);
    } else {
      // howlers: a ring that pulses outward
      const ph = (performance.now() / 900 + k * 0.13) % 1;
      g.strokeStyle = cine ? `rgba(220,214,190,${0.4 * (1 - ph)})` : `rgba(255,209,102,${0.8 * (1 - ph)})`;
      g.lineWidth = 1;
      g.beginPath(); g.arc(x, y, r * (0.8 + 2.2 * ph), 0, Math.PI * 2); g.stroke();
      g.fillStyle = cine ? ZCOL : "#d0473a";
      g.fillRect(x - r / 2, y - r / 2, r, r);
    }
  }
  if (brutes.length) drawBrutes(g, brutes, r);
  if (grid) drawHordes(g, grid, gw, gh, cell);

  // the living outdoors (and in cars); people inside show as their building's glow
  const N = A.hl.length;
  const inf = [], cars = [];
  g.fillStyle = cine ? pawnRGB(HUMAN_DOT, 1) : "#5cb3ff";
  g.beginPath();
  for (let i = 0; i < N; i++) {
    if (!A.hl[i] && !B.hl[i]) continue;
    if (!hOut(i, f)) continue;
    const p = posH(i, f); if (!p) continue;
    const x = sx(p[0]), y = sy(p[1]);
    if (!inV(x, y, 6)) continue;
    const st = f < 0.5 ? A : B;
    if (S.hasB && st.hcar[i]) { cars.push(i, x, y); continue; }
    if (S.showInf && (A.hi[i] || B.hi[i])) { inf.push(x, y); continue; }
    g.rect(x - r / 2, y - r / 2, r, r);
  }
  g.fill();
  if (cars.length) {
    // one rectangle per car (people in the same car share a spot)
    const seen = new Set();
    g.fillStyle = cine ? pawnRGB([196, 192, 182], 1) : "#9fd3ff"; g.beginPath();
    const L = Math.max(3.5, 5 * s), Wd = Math.max(2, 2.2 * s);
    for (let k = 0; k < cars.length; k += 3) {
      const i = cars[k], x = cars[k + 1], y = cars[k + 2];
      const key = Math.round(x) * 10000 + Math.round(y);
      if (seen.has(key)) continue;
      seen.add(key);
      // point along the stretch of road it is on now, not the straight line between frames
      const p0 = posH(i, Math.max(0, f - 0.03)), p1 = posH(i, Math.min(1, f + 0.03));
      const ang = p0 && p1 && (p0[0] !== p1[0] || p0[1] !== p1[1])
        ? Math.atan2(-(p1[1] - p0[1]), p1[0] - p0[0]) : Math.atan2(-(B.hy[i] - A.hy[i]), B.hx[i] - A.hx[i]);
      const ca = Math.cos(ang), sa = Math.sin(ang);
      g.moveTo(x + ca * L - sa * Wd, y + sa * L + ca * Wd);
      g.lineTo(x + ca * L + sa * Wd, y + sa * L - ca * Wd);
      g.lineTo(x - ca * L + sa * Wd, y - sa * L - ca * Wd);
      g.lineTo(x - ca * L - sa * Wd, y - sa * L + ca * Wd);
      g.closePath();
    }
    g.fill();
  }

  if (S.showSound) drawSounds(g);
  if (S.showEv) drawRipples(g);
  drawFightsFlat(g);
  drawBittenMarks(g, infMarks);
  // the bitten outdoors; these and the marks go over sounds and ripples so they read at a glance
  if (inf.length) {
    const R = r + 2;
    g.fillStyle = INF_COL; g.strokeStyle = "rgba(10,13,12,0.85)"; g.lineWidth = 1; g.beginPath();
    for (let k = 0; k < inf.length; k += 2) g.rect(inf[k] - R / 2, inf[k + 1] - R / 2, R, R);
    g.fill(); g.stroke();
  }
  drawSelection(g);
  drawFollow(g, f);
  drawAtmos(g);
  const names = drawPlaceLabels(g, (x, y) => [sx(x), sy(y)]);
  if (S.showCap) drawCaptions(g, names);
}

// close in on the flat map: a spark where someone is fighting one of the dead, a flash where they fire
function drawFightsFlat(g) {
  if (!S.fightH || !S.fightH.size) return;
  const fp = (id) => posH(id, frac());
  for (const [id, fh] of S.fightH) {
    const p = fp(id); if (!p) continue;
    const x = sx(p[0]), y = sy(p[1]), tx = sx(fh.x), ty = sy(fh.y);
    if (fh.shoot) {
      if (blow(id, 0.9 + hsh(id, 6)) < 0.5) continue;
      g.strokeStyle = "rgba(255,236,170,0.9)"; g.lineWidth = 1;
      g.beginPath(); g.moveTo(x, y); g.lineTo(x + (tx - x) * 0.25, y + (ty - y) * 0.25); g.stroke();
      g.fillStyle = "#fff3b0"; g.beginPath(); g.arc(x, y, 2.5, 0, Math.PI * 2); g.fill();
    } else if (blow(id, 1.1) > 0.5) {
      const mx = (x + tx) / 2, my = (y + ty) / 2;
      g.strokeStyle = "rgba(255,255,255,0.85)"; g.lineWidth = 1;
      g.beginPath();
      for (let k = 0; k < 4; k++) { const a = k * Math.PI / 4 + hsh(id, k); g.moveTo(mx - Math.cos(a) * 3, my - Math.sin(a) * 3); g.lineTo(mx + Math.cos(a) * 3, my + Math.sin(a) * 3); }
      g.stroke();
    }
  }
}

// ------------------------------------------------------------------ stories on the map
// how much a moment matters (the story miner's weights, roughly): the bigger, the likelier it gets a caption
const BEAT = {
  turned_outside: 16, bitten_outside: 11, returned: 10, screened: 6, route_incident: 11,
  refuge_fell: 13, food_missing: 5, reached_refuge: 5, held_door: 18, decoy: 16, special_down: 14, death: 10, turned: 9, bitten: 8, help: 8, breach: 7, escaped: 7,
  isolate: 6, locked_away: 6, exiled: 6, enclave: 6, left_behind: 6, led_out: 6, raid: 6, challenge: 6, split: 6,
  cast_out: 6, found_child: 5, confess: 5, walk_out: 5, walked_out: 5, clear: 5, radio_help: 5, raid_end: 4,
  grief: 4, guilt: 4, rule: 4, theft: 4, bunker: 4, bond: 3, lure: 3, offroad: 3, harvest_start: 3, fight: 3,
  raid_planned: 3, vote: 3, ration: 3, roadblock_overrun: 6, crash: 3, rules: 2, gate_policy: 1, took_in: 2,
  breakdown: 7, brawl: 6, talked_down: 5, together: 5, breakup: 4,
  mistaken: 12, raid_repelled: 9, shot_stranger: 8, amputation: 7, scratched: 3, warned_off: 4, sniped: 2, held_off: 3,
};
const CAP_HOLD = 30;            // ticks a caption stays up (2.5 hours of the run)

function wrapText(g, text, maxW, maxLines) {
  const words = String(text).split(/\s+/), lines = [];
  let cur = "";
  for (const w of words) {
    const t = cur ? cur + " " + w : w;
    if (g.measureText(t).width > maxW && cur) {
      lines.push(cur); cur = w;
      if (lines.length === maxLines) break;
    } else cur = t;
  }
  if (lines.length < maxLines && cur) lines.push(cur);
  else if (cur && lines.length === maxLines) lines[maxLines - 1] = lines[maxLines - 1].replace(/[ ,.;:]*$/, "") + "…";
  return lines;
}

function bubble(g, x, y, lines, alpha, strong, placed, avoid) {
  const lh = strong ? 16 : 14, padX = 8, padY = 5;
  const w = Math.max(...lines.map((l) => g.measureText(l).width)) + padX * 2, h = lines.length * lh + padY * 2;
  let bx = Math.min(S.W - w - 6, Math.max(6, x - w / 2)), by = y - h - 16;
  // step out of the way of captions already up
  const taken = placed ? placed.concat(avoid || []) : null;
  for (let k = 0; k < 4 && placed; k++) {
    const hit = taken.find((r) => bx < r[0] + r[2] && bx + w > r[0] && by < r[1] + r[3] && by + h > r[1]);
    if (!hit) break;
    by = hit[1] - h - 4;
  }
  if (by < 4) by = y + 16;
  if (placed && !strong && taken.some((r) => bx < r[0] + r[2] && bx + w > r[0] && by < r[1] + r[3] && by + h > r[1])) return false;
  if (placed) placed.push([bx, by, w, h]);
  g.globalAlpha = alpha;
  g.strokeStyle = strong ? "rgba(233,196,106,0.9)" : "rgba(200,200,190,0.55)";
  g.lineWidth = 1;
  g.beginPath(); g.moveTo(x, y - 4); g.lineTo(Math.min(bx + w - 6, Math.max(bx + 6, x)), by + h); g.stroke();
  g.fillStyle = strong ? "rgba(20,18,10,0.92)" : "rgba(14,17,15,0.86)";
  g.beginPath(); if (g.roundRect) g.roundRect(bx, by, w, h, 5); else g.rect(bx, by, w, h); g.fill(); g.stroke();
  g.fillStyle = strong ? "#f4e7c3" : "#d9dcd6";
  lines.forEach((l, k) => g.fillText(l, bx + padX, by + padY + (k + 1) * lh - 4));
  g.globalAlpha = 1;
}

function drawCaptions(g, names) {
  const placed = [];
  // keep clear of the protagonist: a box over their figure
  const fpos = followedPos();
  if (fpos) {
    const [X, Y] = S.followDrawn || P(fpos[0], fpos[1], 0);
    const h = Math.max(24, BODY_M * S.view.s * S.k + 12);
    names = (names || []).concat([[X - 16, Y - h, 32, h + 8]]);
  }

  g.textAlign = "left";
  // the followed person's own moments, over their head
  const fp = followedPos();
  let mine = null;
  if (fp && S.person && !S.reel) {
    for (const e of S.person.timeline) {
      if (e.t > S.tick) break;
      if (e.t >= S.tick - CAP_HOLD && BEAT[e.k]) mine = e;
    }
    if (mine) {
      g.font = "600 13px system-ui, sans-serif";
      const age = (S.tick - mine.t) / CAP_HOLD;
      const q = S.followDrawn ? [S.followDrawn[0], S.followDrawn[2]] : P(fp[0], fp[1], 2.2);
      bubble(g, q[0], q[1] - 8, wrapText(g, reelText(mine), 300, 3), Math.min(1, 1.6 - age), true, placed, names);
    }
  }
  // the county's headlines, where they happen: the weightiest few in view
  const hs = eventsBetween(Math.max(0, S.tick - CAP_HOLD), S.tick, "headlines").filter((h) => h.x != null && h.t <= S.tick);
  const cand = [];
  for (const h of hs) {
    const [x, y] = P(h.x, h.y, 0);
    if (x < 0 || y < 0 || x > S.W || y > S.H) continue;
    if (mine && h.a === S.followId && Math.abs(h.t - mine.t) < 3) continue;
    if (S.cine && (BEAT[h.k] || 2) < 6) continue;           // cinematic: only the moments that matter
    const age = (S.tick - h.t) / CAP_HOLD;
    cand.push([(BEAT[h.k] || 2) * (1.2 - age), h, x, y, age]);
  }
  cand.sort((a, b) => b[0] - a[0]);
  g.font = "12px system-ui, sans-serif";
  const most = S.cine ? (fp || S.reel ? 1 : 2) : S.reel ? 2 : S.view.s < 0.05 ? 2 : 4;   // the whole county: a couple, not a pile
  // the same thing said twice (a crowd of one kind of event at one place) shows once
  const said = new Set();
  let shown = 0;
  for (const [, h, x, y, age] of cand) {
    if (shown >= most) break;
    const key = h.k + "/" + Math.round(h.x / 150) + "/" + Math.round(h.y / 150);
    if (said.has(key)) continue;
    said.add(key);
    const save = placed.length;
    if (bubble(g, x, y, wrapText(g, reelText(h), 240, 2), Math.min(0.95, 1.5 - age), false, placed, names) === false) continue;
    g.fillStyle = MARK_COLOR[h.k] || "#e9c46a";
    g.beginPath(); g.arc(x, y, 3, 0, Math.PI * 2); g.fill();
    shown += placed.length > save ? 1 : 0;
  }
}

// ------------------------------------------------------------------ a life as a highlight reel
// A reel is a few scenes; a scene is a connected run of moments (a decision, what it needed, what came of
// it), each kept as its own timed action with its tick, subject and place, so the caption and the camera
// change when the action happens. Repeats of one kind of moment make one scene, chores and folded
// duplicates none, and the ending is always kept.
const REEL_SCENES = 8, SCENE_ACTS = 7;
const SCENE_GAP = 8;            // ticks between two moments of one scene (40 minutes of the run)
const SCENE_SPAN = 48;          // the longest a scene may run (4 hours)
const OUTCOME_KINDS = ["death", "turned", "escaped", "turned_outside", "route_incident", "returned"];
// moments the reel weighs beyond BEAT: seeing someone turn is what the rest follows from
function beatWeight(e) {
  if (e.k === "understands") return e.via === "saw_turn" ? 6 : 0;
  if (e.k === "death" && e.cause === "turned") return 0;        // the turn says it
  return BEAT[e.k] || 0;
}
// one person, one tick, two lines that say one thing: keep the second (help over group_formed, ...)
const SAME_MOMENT = { group_formed: "help", aware: "understands", death: "turned" };
function reelText(e) { return S.cine === false ? e.text : (e.cap || e.text); }

function storyScenes(p, end) {
  const tl = p.timeline || [];
  const byKey = new Set(tl.map((e) => `${e.t}/${e.k}/${e.actor}`));
  const seen = new Set();
  const events = [];
  for (const e of tl) {
    const w = beatWeight(e);
    if (!w) continue;
    if (SAME_MOMENT[e.k] && byKey.has(`${e.t}/${SAME_MOMENT[e.k]}/${e.actor}`)) continue;
    const dup = `${e.t}/${e.k}/${e.actor}/${e.other}/${e.bld}/${e.text}`;
    if (seen.has(dup)) continue;                                   // the same report twice
    seen.add(dup);
    events.push({ ...e, w, text: reelText(e) });
  }
  // what each moment followed from, by the people and things the log names
  const prior = new Map();
  for (const e of events) {
    const a = e.actor, b = e.other;
    const key = { cast_out: `food_missing/${e.g}/${b}/${a}/${e.t}`, guilt: `left_behind/${a}/${b}`, raid_end: `raid_planned/${e.g}`,
      turned_outside: `escaped/${a}`, returned: `escaped/${a}`, route_incident: `turned_outside/${a}`,
      turned: `bitten/${a}`, refuge_fell: `reached_refuge/${e.bld}`, led_out: `help/${a}` }[e.k];
    if (key && !/undefined|null/.test(key)) e.cause = prior.get(key);
    const id = e.k === "left_behind" ? `${a}/${b}` : e.k === "raid_planned" ? e.g : e.k === "reached_refuge" ? e.bld : a;
    prior.set(`${e.k}/${id}`, e);
    if (e.k === "food_missing") prior.set(`food_missing/${e.g}/${a}/${b}/${e.t}`, e);
    if (e.cause) e.w += 9;
  }
  // connected runs of moments: close in time and tied by who or where
  const same = (x, y) => x != null && x === y;
  const related = (e, sc) => sc.ev.some((o) => same(o.actor, e.actor) || same(o.actor, e.other) || same(o.other, e.actor) ||
    o === e.cause || same(o.bld, e.bld) || (o.people || []).includes(e.actor) || (e.people || []).includes(o.actor));
  const scenesAll = [];
  for (const e of events) {
    const sc = scenesAll.at(-1);
    if (sc && e.t - sc.through <= SCENE_GAP && e.t - sc.t <= SCENE_SPAN && related(e, sc)) {
      sc.ev.push(e); sc.through = e.t;
    } else scenesAll.push({ t: e.t, through: e.t, ev: [e] });
  }
  for (const sc of scenesAll) {
    const kinds = new Map();
    for (const e of sc.ev) kinds.set(e.k, Math.max(kinds.get(e.k) || 0, e.w));
    sc.w = [...kinds.values()].reduce((x, y) => x + y, 0);
    sc.pivot = sc.ev.reduce((x, y) => (y.w > x.w ? y : x));
  }
  const L = p.life || {};
  const final = events.findLast((e) => e.actor === p.id && OUTCOME_KINDS.includes(e.k));
  const endT = Math.min(end, lastFrameTick());
  let ending = null;
  if (L.alive || !final || final.k === "returned") {
    const text = L.alive ? `${p.name} is still alive in the county at the end of the run.`
      : L.outside_fate ? `${p.name} ended the run outside the county. ${cap(L.outside_fate)}.`
      : `The record stops here, at ${clockStr(endT, true)}; it does not say what became of ${p.name}.`;
    ending = { t: endT, through: endT, w: 0, ending: true, ev: [{ t: endT, k: "ending", text, actor: p.id, subject: p.id }] };
  }
  const home = (e) => scenesAll.find((sc) => sc.ev.includes(e));
  const chosen = [], kinds = new Set();
  const room = () => REEL_SCENES - chosen.length - (ending ? 1 : 0);
  function include(sc) {
    if (!sc || chosen.includes(sc) || room() <= 0) return;
    chosen.push(sc);
    kinds.add(sc.pivot.k);
    for (const e of sc.ev) if (e.cause) include(home(e.cause));
  }
  if (final && final !== ending) include(home(final));
  for (const sc of scenesAll.slice().sort((a, b) => b.w - a.w || a.t - b.t)) {
    if (room() <= 0) break;
    if (ending && sc.t > ending.t) continue;
    if (kinds.has(sc.pivot.k)) continue;                       // one scene for each kind of turning point
    include(sc);
  }
  if (ending) chosen.push(ending);
  const out = [];
  for (const sc of chosen.sort((a, b) => a.t - b.t)) {
    let ev = sc.ev;
    if (ev.length > SCENE_ACTS) {                              // the pivot, its causes, the outcome; then the weightiest
      const must = new Set([sc.pivot, ev.at(-1), ...ev.map((e) => e.cause).filter((c) => ev.includes(c))]);
      const rest = ev.filter((e) => !must.has(e)).sort((a, b) => b.w - a.w).slice(0, Math.max(0, SCENE_ACTS - must.size));
      ev = ev.filter((e) => must.has(e) || rest.includes(e));
    }
    const acts = ev.map((e) => ({ t: e.t, k: e.k, text: e.text, subject: e.subject ?? e.actor, other: e.other,
      bld: e.bld ?? null, x: e.x ?? null, y: e.y ?? null, id: e.id ?? null }));
    const text = acts.map((a, j) => (j ? `  ${clockStr(a.t, true)}  ` : "") + a.text).join("");
    out.push({ t: acts[0].t, through: acts.at(-1).t, text, k: acts[0].k, pivot: sc.pivot ? sc.pivot.k : "ending", acts });
  }
  if (L.outside_fate && final && out.length) out.at(-1).text += `  Outcome: ${L.outside_fate}.`;
  return out;
}
// the action a scene shows at a tick: the last one that has happened (the first, before any has)
function reelAct(scene, tick) {
  const A = scene.acts || [];
  let k = 0;
  for (let j = 0; j < A.length; j++) if (A[j].t <= tick) k = j;
  return k;
}

async function playStory(id) {
  stopReel(true);
  await follow(id, false);
  const p = S.person;
  if (!p || p.id !== id || S.followId !== id) return;
  const scenes = storyScenes(p, Math.max(0, S.maxTick - 1));
  S.reel = { id, name: p.name, beats: scenes, k: -1, speed0: S.speed };
  $("reel").classList.remove("hidden");
  nextBeat(1);
}

const ACT_DWELL = 1.8;          // seconds the clock holds on a new action so its caption can be read
function nextBeat(step) {
  const R = S.reel;
  if (!R) return;
  R.k = Math.max(0, R.k + step);
  if (R.k >= R.beats.length) { stopReel(); return; }
  if (R.record) { recordBeat(); return; }
  const b = R.beats[R.k], last = R.k === R.beats.length - 1;
  const duration = (last || b.through > b.t ? 12 : 9) * 5 / dtMin();
  R.until = Math.min(S.maxTick, Math.max(b.t + 5, b.through + 1));
  const start = Math.max(0, Math.min(b.t, R.until - duration));
  seek(start, true);
  S.speed = 0.083333; $("speed").value = "0.083333";
  S.followCam = true;
  R.snap = true;
  R.act = -1; R.dwell = 0;
  releaseFinalShot();
  // each scene opens a little wide (the first one wider still, to set the place), then the camera closes in
  R.shot = ["route_incident", "turned_outside"].includes(b.k) || R.k === 0 ? "neighborhood" : "street";
  R.hold = ["route_incident", "turned_outside"].includes(b.k) ? 12 : R.k === 0 ? 4 : 2;
  R.hold = Math.min(R.hold, Math.max(0.5, b.t - start - 0.3));   // wide for the lead-in only: the first action is seen close
  camAuto();
  setPlaying(true);
  showReel();
}
// the reel's card: the scene, its actions so far (the newest bright), and the controls
function showReel() {
  const R = S.reel;
  if (!R) return;
  const b = R.beats[R.k], last = R.k === R.beats.length - 1;
  const A = b.acts || [{ t: b.t, text: b.text }];
  const upto = Math.max(0, R.act);
  const lines = A.map((a, j) => j > upto ? "" : `<div class="act${j === upto ? " now" : ""}"><span class="ck">${clockStr(a.t, true)}</span> ${esc(a.text)}</div>`).join("");
  const tail = last && b.text.includes("Outcome:") ? `<div class="act">${esc(b.text.slice(b.text.indexOf("Outcome:")))}</div>` : "";
  $("reel").innerHTML = `<div class="hd"><b>${esc(R.name)}</b> &middot; ${R.record ? `${esc(b.title)} &middot; ` : ""}${R.k + 1} of ${R.beats.length} &middot; ${clockStr(b.t, false)}</div>
    <div class="tx">${lines}${tail}</div>
    <div class="bt"><button id="reel-prev" ${R.k ? "" : "disabled"}>Back</button><button id="reel-next">${last ? "Finish" : "Next"}</button><button id="reel-stop">Stop</button></div>`;
  $("reel-prev").onclick = () => nextBeat(-1);
  $("reel-next").onclick = () => nextBeat(1);
  $("reel-stop").onclick = () => stopReel();
}
// the clock has reached a scene's next action: show it, point the camera at it, and hold a moment
function reelStep(now) {
  const R = S.reel;
  if (!R) return false;
  if (R.record) return recordStep(now);
  const b = R.beats[R.k], A = b.acts || [];
  const k = A.length ? reelAct(b, S.tick) : -1;
  if (A.length && A[0].t > S.tick) return false;
  if (k > R.act) {
    R.act = R.act < 0 ? 0 : R.act + 1;                 // one at a time, even when several share a tick
    R.dwell = now + ACT_DWELL * 1000;
    const a = A[R.act];
    R.focus = a && a.subject !== S.followId && a.x != null ? [a.x, a.y] : null;
    showReel();
    return true;
  }
  return now < R.dwell;
}

function stopReel(quiet) {
  const R = S.reel;
  if (!R) return;
  S.reel = null;
  S.zoomAnim = null;
  if (R.record) S.selB = R.selB0;
  S.speed = R.speed0;
  $("speed").value = String(R.speed0);
  $("reel").classList.add("hidden");
  if (!quiet) setPlaying(false);
}

// the dead pressing on a building, and the outline of one they've broken into
const PRESS_COL = "#ff6f91";
const pressCol = (a) => `rgba(255,111,145,${a})`;
const BREACH_COL = "rgba(255,236,200,0.95)";
// a deep orange, well apart from the amber of occupied buildings and the red of the dead
const INF_COL = "#ff7a00";
const infCol = (a) => `rgba(255,122,0,${a})`;
// how many of the bitten (still alive) are in each building, counted once per frame
let _binf = null, _binfT = null, _binfS = null;
function bittenIn() {
  const A = S.A;
  if (!S.showInf || !S.hasB) return null;
  if (_binfS === A && _binfT === A.t) return _binf;
  if (!_binf || _binf.length !== S.nb) _binf = new Int32Array(S.nb);
  _binf.fill(0);
  for (let i = 0; i < A.hl.length; i++) if (A.hl[i] && A.hi[i] && A.hb[i] >= 0) _binf[A.hb[i]]++;
  _binfS = A; _binfT = A.t;
  return _binf;
}
// a building's numbers over it, in words a glance can read
function bldCounts(occ, zin, pr, inf) {
  const parts = [];
  if (occ) parts.push(`${occ} inside`);
  if (inf) parts.push(`${inf} bitten`);
  if (zin) parts.push(`${zin} undead in`);
  if (pr) parts.push(`${pr} at the walls`);
  return parts;
}
// buildings with something going on: people sheltering, the dead pressing or inside
function buildingBadge(x, y, i, occ, zin, pr, inf) {
  const danger = !!(zin || pr || inf || S.A.bbr[i]);
  const detail = danger || i === S.selB;
  const text = detail ? bldCounts(occ, zin, pr, inf).join(" / ") : String(occ);
  S.badges.push({ x, y, danger, text: danger ? "\u25b2 " + text : text,
    rank: (i === S.selB ? 10000 : 0) + (danger ? 1000 : 0) + occ + zin + pr });
}

function drawBuildingsLive(g, dark, lit) {
  const s = S.view.s, A = S.A, B = S.blds;
  if (!S.hasB || S.cine) return;      // cinematic: the lights, the crowds and the damage tell it
  const close = s > 0.06;
  const binf = bittenIn(), infAt = [];
  for (let i = 0; i < S.nb; i++) {
    const occ = A.bocc[i], pr = A.bpress[i], zin = A.bzin[i], inf = binf ? binf[i] : 0;
    if (!occ && !pr && !zin && !A.bbr[i]) continue;
    const x = sx(B[i * 10]), y = sy(B[i * 10 + 1]);
    if (!inV(x, y, 40)) continue;
    if (close) {
      const w = B[i * 10 + 7], d = B[i * 10 + 8], a = B[i * 10 + 6];
      g.beginPath(); bShape(g, i);
      if (zin && occ) g.fillStyle = "rgba(208,71,58,0.75)";          // the dead are inside with them
      else if (zin) g.fillStyle = "rgba(120,40,36,0.7)";
      else if (occ) g.fillStyle = "rgba(255,205,120,0.55)";
      else g.fillStyle = "rgba(0,0,0,0)";
      g.fill();
      if (pr) { g.strokeStyle = pressCol(Math.min(0.9, 0.3 + pr / 60)); g.lineWidth = Math.min(6, 1 + Math.sqrt(pr) / 2); g.stroke(); }
      if (A.bbr[i]) { g.setLineDash([3, 2]); g.strokeStyle = BREACH_COL; g.lineWidth = 1.5; g.stroke(); g.setLineDash([]); }
      if (inf) infAt.push(x, y, inf, Math.max(5, Math.max(w, d) * s / 2 + 3));   // a ring, drawn on top later
      if (s > 0.9 && (occ || zin || pr || inf)) buildingBadge(x, y - Math.max(6, d * s / 2), i, occ, zin, pr, inf);
    } else if (occ) {
      const rr = Math.min(4, 0.8 + Math.sqrt(occ) * 0.5);
      g.fillStyle = zin ? "rgba(208,71,58,0.9)" : "rgba(255,205,120,0.75)";
      g.fillRect(x - rr / 2, y - rr / 2, rr, rr);
      if (inf) infAt.push(x, y, inf, 0);
    }
  }
  return infAt;
}
// buildings with the bitten in them, drawn over the dead's heat map and the night so they read at a
// glance: zoomed out an orange dot, closer an orange ring round the building
function drawBittenMarks(g, m) {
  if (!m || !m.length) return;
  for (let k = 0; k < m.length; k += 4) {
    const x = m[k], y = m[k + 1], inf = m[k + 2], ring = m[k + 3];
    g.beginPath();
    if (ring) {
      g.arc(x, y, ring, 0, Math.PI * 2);
      g.strokeStyle = "rgba(10,13,12,0.7)"; g.lineWidth = Math.min(3.5, 1.5 + inf / 4) + 2; g.stroke();
      g.strokeStyle = infCol(Math.min(1, 0.7 + inf / 10)); g.lineWidth = Math.min(3.5, 1.5 + inf / 4); g.stroke();
    } else {
      g.arc(x, y, Math.min(8, 4 + Math.sqrt(inf)) / 2, 0, Math.PI * 2);
      g.fillStyle = INF_COL; g.fill();
      g.strokeStyle = "rgba(10,13,12,0.9)"; g.lineWidth = 1.2; g.stroke();
    }
  }
}

// at night: occupied buildings glow while the power is on (and faintly after: candles, generators)
// lit may be one flag for the whole county, or a per-building array (some neighborhoods dark)
function drawLights(g, dark, lit) {
  if (!S.hasB) return;
  const A = S.A, B = S.blds, s = S.view.s;
  const close = s > 0.06;
  const each = typeof lit !== "boolean";
  // [has power, occupied, alpha]: porch and street lights where the power is on, windows where people are
  const passes = each ? [[1, 0, 0.1], [1, 1, 0.55], [0, 1, 0.18]] : [[lit ? 1 : 0, 1, lit ? 0.55 : 0.18]];
  for (const [pw, oc, al] of passes) {
    g.fillStyle = `rgba(255,214,140,${al * dark})`;
    g.beginPath();
    for (let i = 0; i < S.nb; i++) {
      if ((A.bocc[i] ? 1 : 0) !== oc) continue;
      if (each && lit[i] !== pw) continue;
      const x = sx(B[i * 10]), y = sy(B[i * 10 + 1]);
      if (!inV(x, y, 40)) continue;
      if (close) bShape(g, i);
      else { const rr = oc ? 1.6 : 0.9; g.moveTo(x + rr, y); g.arc(x, y, rr, 0, Math.PI * 2); }
    }
    g.fill();
  }
}

// crowds of the dead: a heat map, plus a label and a moan halo for the big ones
function drawHordes(g, grid, gw, gh, cell) {
  const s = S.view.s;
  const px = cell * s;
  for (let gy = 0; gy < gh; gy++) {
    for (let gx = 0; gx < gw; gx++) {
      const n = grid[gy * gw + gx];
      if (n < 3) continue;
      const x = sx(gx * cell), y = sy((gy + 1) * cell);
      if (x < -px || y < -px || x > S.W || y > S.H) continue;
      g.fillStyle = `rgba(208,71,58,${Math.min(0.75, 0.08 + n / 60)})`;
      g.fillRect(x, y, px + 0.5, px + 0.5);
    }
  }
  // label local peaks of crowds (sum over 3x3 cells)
  g.font = "600 11px system-ui, sans-serif"; g.textAlign = "center";
  for (let gy = 1; gy < gh - 1; gy++) {
    for (let gx = 1; gx < gw - 1; gx++) {
      const c0 = grid[gy * gw + gx];
      if (c0 < 20) continue;
      let sum = 0, peak = true;
      for (let dy = -1; dy <= 1; dy++) for (let dx = -1; dx <= 1; dx++) {
        const v = grid[(gy + dy) * gw + gx + dx];
        sum += v;
        if (v > c0 || (v === c0 && (dy < 0 || (dy === 0 && dx < 0)))) peak = false;
      }
      if (!peak || sum < 120) continue;
      const cx = (gx + 0.5) * cell, cy = (gy + 0.5) * cell;
      const moan = Math.min(2000, 150 + 25 * Math.sqrt(sum));
      g.strokeStyle = "rgba(208,71,58,0.35)"; g.setLineDash([4, 4]); g.lineWidth = 1;
      g.beginPath(); g.arc(sx(cx), sy(cy), moan * s, 0, Math.PI * 2); g.stroke(); g.setLineDash([]);
      S.badges.push({ x: sx(cx), y: sy(cy), rank: sum, peak: true, danger: true,
        text: `\u25b2 ${Math.round(sum).toLocaleString()} undead` });
    }
  }
}

// rings at a sound's real range: why the dead turn
function drawSounds(g) {
  const kinds = S.meta.sound_kinds || [];
  if (!kinds.length) return;
  const span = Math.max(snap() * 2, Math.round(30 / dtMin()));   // rings linger about half an hour
  const snd = soundsBetween(S.tick - span, S.tick + 0.001);
  const s = S.view.s;
  g.textAlign = "left"; g.font = "10px system-ui, sans-serif";
  for (const [t, x, y, rng, k] of snd) {
    const name = kinds[k] || "";
    const st = SOUND_STYLE[name];
    if (!st) continue;
    // dogs and idling engines are everywhere: faint, and only labelled up close
    const minor = name.startsWith("engine") || name === "dog_bark";
    if (minor && s < 0.8) continue;      // dogs and engines only at street level: elsewhere they drown out the rest
    const age = Math.max(0, Math.min(1, (S.tick - t + snap()) / (span + snap())));
    const X = sx(x), Y = sy(y), R = rng * s;
    if (X + R < S.fx0 || Y + R < S.fy0 || X - R > S.fx1 || Y - R > S.fy1) continue;
    g.strokeStyle = st[0];
    g.globalAlpha = (minor ? 0.06 : 0.55) * (1 - age * 0.7);
    g.lineWidth = 1;
    g.beginPath(); g.arc(X, Y, R, 0, Math.PI * 2); g.stroke();
    if (st[1] && (minor ? s > 2.5 : s > 0.02)) {
      g.globalAlpha = 0.85 * (1 - age * 0.6); g.fillStyle = st[0];
      if (S.k) screenText(g, st[1], x, y, 0, 4, -4); else g.fillText(st[1], X + 4, Y - 4);
    }
  }
  g.globalAlpha = 1;
}

// cinematic: only the moments that change a life get a ripple, and a quieter one
const CINE_MARKS = new Set(["death", "turned", "rose", "bitten", "breach", "crash", "drowned", "escaped", "together", "mistaken", "amputation"]);
function drawRipples(g) {
  const span = 36;
  const marks = eventsBetween(Math.max(0, S.tick - span), S.tick, "markers");
  for (const m of marks) {
    const age = (S.tick - m[0]) / span;
    if (age < 0 || age > 1) continue;
    if (S.cine && (S.view.s < 0.15 || !CINE_MARKS.has(m[1]) && m.length <= 6)) continue;   // the county: the lights tell it
    const x = sx(m[2]), y = sy(m[3]);
    if (!inV(x, y, 30)) continue;
    g.strokeStyle = MARK_COLOR[m[1]] || "#fff";
    if (m.length > 6 && !S.k) {     // (tilted, drawn from the shooter's height: drawTracers3D)
      // a shot across the map: a tracer from the shooter to where it went, fading fast
      const tx = sx(m[5]), ty = sy(m[6]);
      if (age < 0.35) {
        g.globalAlpha = (1 - age / 0.35) * 0.9;
        g.lineWidth = 1.4;
        g.setLineDash([6, 4]);
        g.beginPath(); g.moveTo(x, y); g.lineTo(tx, ty); g.stroke();
        g.setLineDash([]);
        g.beginPath(); g.arc(tx, ty, 2 + age * 10, 0, Math.PI * 2); g.stroke();
      }
    }
    if (S.cine && !CINE_MARKS.has(m[1])) continue;
    g.globalAlpha = (1 - age) * (S.cine ? 0.45 : 0.8);
    g.lineWidth = 1.2;
    g.beginPath(); g.arc(x, y, 3 + age * 16, 0, Math.PI * 2); g.stroke();
  }
  g.globalAlpha = 1;
}

function drawSelection(g) {
  if (S.selB < 0) return;
  const B = S.blds, i = S.selB;
  g.strokeStyle = "#e9c46a"; g.lineWidth = 2;
  g.beginPath();
  if (B[i * 10 + 7] * S.view.s > 3) { g.lineWidth = 3; bShape(g, i); }
  else g.arc(sx(B[i * 10]), sy(B[i * 10 + 1]), 8, 0, Math.PI * 2);
  g.stroke();
}

function drawFollow(g, f) {
  const fp = followedPos();
  if (!fp) return;
  const x = sx(fp[0]), y = sy(fp[1]);
  if (S.trail.length && S.playing) {
    g.strokeStyle = "rgba(255,255,255,0.35)"; g.lineWidth = 1.5; g.beginPath();
    S.trail.forEach((p, k) => { const tx = sx(p[0]), ty = sy(p[1]); k ? g.lineTo(tx, ty) : g.moveTo(tx, ty); });
    g.lineTo(x, y); g.stroke();
  }
  // where they are heading
  const dec = currentDecision();
  if (dec && dec.tgt_xy && !fp[2]) {
    const tx = sx(dec.tgt_xy[0]), ty = sy(dec.tgt_xy[1]);
    if (Math.hypot(tx - x, ty - y) > 14) {
      g.strokeStyle = "rgba(233,196,106,0.7)"; g.setLineDash([5, 5]); g.lineWidth = 1.5;
      g.beginPath(); g.moveTo(x, y); g.lineTo(tx, ty); g.stroke(); g.setLineDash([]);
      g.beginPath(); g.arc(tx, ty, 5, 0, Math.PI * 2); g.stroke();
    }
  }
  const ent = followedEnt(), indoors = !!ent && ent.b >= 0;
  if (indoors && S.k > 0.5) return;      // tilted, the ring goes on the figure drawn inside (drawFollowOnTop)
  g.strokeStyle = fp[2] ? "#ff8a7a" : "#ffffff"; g.lineWidth = S.cine ? 1.5 : 2;
  g.beginPath(); g.arc(x, y, S.k > 0.5 ? Math.max(6, 0.7 * S.view.s) : 9, 0, Math.PI * 2); g.stroke();
  g.fillStyle = "rgba(255,255,255,0.9)"; g.font = "600 12px system-ui, sans-serif"; g.textAlign = "left";
  const where = indoors ? " (inside)" : "";
  const name = S.person ? S.person.name + (fp[2] ? " (dead)" : where) : "";
  if (!S.k) g.fillText(name, x + 13, y - 8);     // (tilted, drawn over the buildings: drawFollowOnTop)
}

// What the camera, the cutaway, the ring and the label all follow, for the frame being drawn: the person,
// or (once they turn) what they became, with the building, floor and room the frames put it in. Someone
// who died and did not rise keeps their last place for a final shot, until the scene changes or the
// viewer takes the camera (releaseFinalShot).
function followedEnt() {
  const id = S.followId;
  if (id < 0 || !S.A || S.A.t < 0) return null;
  const key = `${id}/${S.tick}/${S.A.t}/${S.B.t}/${S.animT}/${S.finalOff}`;
  if (S.folKey === key) return S.fol;
  const f = frac(), st = f < 0.5 ? S.A : S.B;
  let ent = null;
  const p = posH(id, f);
  if (p) {
    ent = { kind: "h", id, b: S.hasB ? st.hb[id] : -1, fl: S.hasB ? st.hf[id] : 0, room: S.hasRooms ? st.hr[id] : -1,
      x: p[0], y: p[1], dead: false };
  } else {
    const z = S.person ? S.person.zombie : null;
    const q = z != null && z >= 0 ? posZ(z, f) : null;            // zombie 0 is a zombie (patient zero)
    if (q) ent = { kind: "z", id: z, b: S.hasB ? st.zb[z] : -1, fl: S.hasB ? st.zf[z] : 0, room: S.hasRooms ? st.zr[z] : -1,
      x: q[0], y: q[1], dead: true };
    else if (!latestAt(S.person?.crossings || [], S.tick)?.[1] && !S.finalOff && S.lastEnt && S.lastEnt.pid === id)
      ent = { ...S.lastEnt, kind: "gone", dead: true };
  }
  if (ent && ent.kind !== "gone") { S.lastEnt = { ...ent, pid: id }; S.finalOff = false; }
  S.folKey = key; S.fol = ent;
  return ent;
}
function releaseFinalShot() { if (S.fol && S.fol.kind === "gone") S.finalOff = true; S.folKey = null; }
// [x, y, dead] of what is followed (older callers)
function followedPos() {
  const e = followedEnt();
  return e ? [e.x, e.y, e.dead] : null;
}
// was this drawn figure the followed one? (the cutaway and the street both ask)
function isFollowed(who, id) {
  const e = S.fol;
  return !!e && id === e.id && (who === "h" ? e.kind === "h" : e.kind === "z");
}

function drawScale() {
  const s = S.view.s;
  const target = 110 / s;                         // meters for ~110 px
  const pow = Math.pow(10, Math.floor(Math.log10(target)));
  const m = [1, 2, 5, 10].map((k) => k * pow).filter((v) => v <= target).pop() || pow;
  $("scaleline").style.width = `${m * s}px`;
  $("scaletext").textContent = m >= 1000 ? `${m / 1000} km` : `${m} m`;
}

// ------------------------------------------------------------------ main loop
let lastTs = 0;
function loop(ts) {
  const dt = Math.min(0.1, (ts - lastTs) / 1000 || 0);
  lastTs = ts;
  if (S.playing && !S.busy && S.A && S.A.t >= 0) {
    if (S.meta.live && !S.reel) {
      // near the newest data, no faster than it arrives; at the edge, wait for more rather than stop
      // within a day of the newest data, steer for a lag of LIVE_LAG: keep pace with the data as it
      // arrives, a little faster when further back, slower when close
      let sp = S.speed;
      S.capped = 0;
      const lag = S.maxTick - 1 - S.tick;
      if (S.rate > 0 && lag < S.meta.ticks_per_day) {
        const cap = Math.max(5 / 60, (S.rate / 60) * Math.min(1.5, Math.max(0.3, lag / LIVE_LAG)));
        if (sp > cap) { sp = cap; S.capped = cap; }
      }
      const end = Math.max(0, S.maxTick - 1 - LIVE_MARGIN);
      if (S.tick < end) S.tick = Math.min(end, S.tick + sp * (60 / dtMin()) * dt);
    } else if (!(S.reel && reelStep(ts))) {
      S.tick = Math.min(S.maxTick, S.tick + S.speed * (60 / dtMin()) * dt);
      if (S.tick >= S.maxTick) setPlaying(false);
    }
    if (S.reel && S.tick >= S.reel.until && ts >= S.reel.dwell && S.reel.act >= (S.reel.beats[S.reel.k].acts || [0]).length - 1) {
      if (S.reel.k === S.reel.beats.length - 1) setPlaying(false);
      else nextBeat(1);
    }
  }
  ensureFrames(S.tick);
  if (S.playing) S.animT += dt * Math.min(20, S.speed * 3600);   // motion.js: its clock, at most 20x real time
  if (S.zoomAnim) {
    const z = S.zoomAnim;
    z.t = Math.min(1, z.t + dt / (z.duration || 0.25));
    const e = z.t * z.t * (3 - 2 * z.t);
    zoomAt(S.W / 2, S.H / 2, Math.exp(Math.log(z.from) + (Math.log(z.to) - Math.log(z.from)) * e) / S.view.s);
    if (z.t >= 1) S.zoomAnim = null;
  }
  if (updateTilt(dt)) holdAnchor(); else S.anchor = null;
  const fp = followedPos();
  if (S.reel?.snap && !S.busy && S.A && Math.abs(S.A.t - S.tick) < 12) {
    // a new scene: the story camera takes it from here, held to the scene's shot for a moment
    const C = camState();
    C.hint = S.reel.shot ? { shot: S.reel.shot, until: S.tick + (S.reel.hold || 2) } : null;
    if (!fp && S.person) {
      const focus = S.person.timeline.findLast((e) => e.t <= S.tick && e.x != null);
      if (focus) { S.view.cx = focus.x; S.view.cy = focus.y; }
    }
    S.reel.snap = false;
  }
  if (!fp && S.reel?.record && S.followCam) recordCamera(dt);
  if (fp) {
    if (S.followCam && S.A && S.A.t >= 0) storyCamera(dt, fp);
    const last = S.trail[S.trail.length - 1];
    if (!last || Math.hypot(last[0] - fp[0], last[1] - fp[1]) > 25) { S.trail.push([fp[0], fp[1]]); if (S.trail.length > 600) S.trail.shift(); }
  }
  render();
  if (ts - S.lastUi > 120) { S.lastUi = ts; updateUi(); }
  requestAnimationFrame(loop);
}

function setPlaying(p) {
  if (p && S.reel && S.tick >= S.reel.until && S.reel.k === S.reel.beats.length - 1) stopReel(true);
  S.playing = p;
  $("play").textContent = p ? "Pause" : "Play";
}
function seek(t, story = false) {
  if (!story && S.reel) stopReel();
  S.tick = Math.max(0, Math.min(S.maxTick, t));
  S.trail = [];
  ensureFrames(S.tick);
}

// ------------------------------------------------------------------ panel: header, curve
function updateUi() {
  $("clock").textContent = clockStr(S.tick);
  $("util").textContent = utilLine(S.tick);
  $("slider").value = Math.round((S.tick / span()) * 1000);
  drawScale();
  if (S.meta.live) liveBadge();
  if (S.A && S.A.t >= 0) {
    let liv = 0, inf = 0, dead = 0;
    const A = S.A;
    for (let i = 0; i < A.hl.length; i++) if (A.hl[i]) { if (A.hi[i]) inf++; else liv++; }
    for (let i = 0; i < A.zl.length; i++) if (A.zl[i]) dead++;
    $("n-living").textContent = liv.toLocaleString();
    $("n-dead").textContent = dead.toLocaleString();
    $("n-inf").textContent = inf.toLocaleString();
    const [, well, bitten, turned] = latestAt(S.meta.outside || [], A.t) || [0, 0, 0, 0];
    const out = well + bitten + turned;
    const died = S.meta.population - liv - inf - out;
    const outside = `${out.toLocaleString()} outside &middot; ${died.toLocaleString()} died locally` +
      (out ? `<small>Outside &middot; ${well.toLocaleString()} healthy / ${bitten} infected / ${turned} turned</small>` : "");
    if (outside !== S.lastOutside) {
      $("outside").innerHTML = outside;
      S.lastOutside = outside;
    }
  }
  drawCurve();
  if (Math.abs(S.tick - S.lastPanelTick) >= (S.playing ? 2 : 0.01) || S.lastFrameUi !== S.A?.t) {
    S.lastPanelTick = S.tick;
    S.lastFrameUi = S.A?.t;
    updatePersonNow();
    if ($("tab-events").classList.contains("on")) renderEvents();
    if ($("tab-building").classList.contains("on")) updateBuildingNow();
  }
}

function latestAt(rows, tick) {
  let lo = 0, hi = rows.length;
  while (lo < hi) {
    const m = (lo + hi) >>> 1;
    if (rows[m][0] <= tick) lo = m + 1; else hi = m;
  }
  return rows[lo - 1];
}

function drawCurve() {
  const c = $("curve");
  if (!S.meta || !c.width) return;
  const g = c.getContext("2d");
  const W = c.width, H = c.height;
  g.clearRect(0, 0, W, H);
  const cur = S.meta.curve;
  if (!cur.length) return;
  const pop = S.meta.population;
  const scale = Math.max(pop, ...cur.map((r) => r.zombies));
  const X = (t) => (t / span()) * W;
  if (S.meta.live) {            // not written yet
    g.fillStyle = "rgba(255,255,255,0.05)";
    g.fillRect(X(S.maxTick), 0, W - X(S.maxTick), H);
  }
  const line = (key, col, max) => {
    g.strokeStyle = col; g.lineWidth = 1.5 * S.dpr; g.beginPath();
    g.moveTo(0, H - (key === "living" ? pop : 0) / max * (H - 2));
    for (const r of cur) g.lineTo(X(r.tick), H - (r[key] / max) * (H - 2));
    g.stroke();
  };
  g.fillStyle = "rgba(233,196,106,0.5)";
  for (const d of [S.meta.power_fail_day, S.meta.water_fail_day]) {
    if (d == null) continue;
    g.fillRect(X(d * S.meta.ticks_per_day), 0, S.dpr, H);
  }
  line("living", "#5cb3ff", scale);
  line("zombies", "#d0473a", scale);
  if (cur[0].escaped != null) line("escaped", "#e9c46a", scale);
  g.fillStyle = "#ffffff";
  g.fillRect(X(S.tick) - S.dpr / 2, 0, S.dpr, H);
}

// ------------------------------------------------------------------ stories
// The Stories tab: People (the miner's ranked lives, or the story index while a run is live), Groups,
// Places and the County. Short lists first; a story's scenes come on demand, and play as a reel.
const STORY_SCOPES = [["people", "People"], ["groups", "Groups"], ["places", "Places"], ["county", "County"]];
async function loadStories(scope) {
  if (scope) S.storyScope = scope;
  scope = S.storyScope || (S.storyScope = "people");
  const el = $("tab-stories");
  const bar = `<div class="scopes">${STORY_SCOPES.map(([k, w]) => `<button data-scope="${k}" class="${k === scope ? "on" : ""}">${w}</button>`).join("")}</div>`;
  const wire = () => el.querySelectorAll("button[data-scope]").forEach((b) => { b.onclick = () => { S.storyOpen = null; loadStories(b.dataset.scope); }; });
  if (S.storyOpen) return;                               // a story is open: a live refresh leaves it be
  try {
    if (scope === "people" && !S.meta.live) {
      const top = await getJSON("/api/top");
      if (S.storyScope !== scope || S.storyOpen) return;
      el.innerHTML = bar;
      wire();
      const intro = document.createElement("div");
      intro.className = "pad muted";
      intro.textContent = "Lives the story miner ranked highest. Click one to follow them, or play their story: the camera jumps from moment to moment.";
      el.appendChild(intro);
      for (const r of top) {
        const d = document.createElement("div");
        d.className = "story";
        const alive = r.fate === "alive" || r.fate.startsWith("escaped");
        const ch = Object.entries(r.changes || {}).map(([k, v]) => `<span class="chip warm">${k} ${Math.round(v[0])}→${Math.round(v[1])}</span>`).join("");
        const mo = (r.moments || []).slice(0, 5).map(([k]) => `<span class="chip">${k.replace(/_/g, " ")}</span>`).join("");
        d.innerHTML = `<div class="nm">${esc(r.name)} <span class="muted">${r.age}, ${esc(r.job)}</span></div>
          <div class="sub"><span class="${alive ? "fate-alive" : "fate-dead"}">${esc(r.fate)}</span> after ${r.days.toFixed(1)} days
          · ${r.kills} kills${r.saves ? ` · saved ${r.saves}` : ""}</div><div class="chips">${ch}${mo}</div>
          <button class="reelbtn">▶ Play their story</button>`;
        d.onclick = () => follow(r.id, true);
        d.querySelector(".reelbtn").onclick = (ev) => { ev.stopPropagation(); playStory(r.id); };
        el.appendChild(d);
      }
      return;
    }
    const L = await getJSON(`/api/stories?scope=${scope}`);
    if (S.storyScope !== scope || S.storyOpen) return;
    const intro = {
      people: "Lives with something to tell, so far. Click one to follow them, or play their story.",
      groups: "Groups: the people led out together, enclaves, families and bands. Who held them together, and what became of them.",
      places: "Places where people sheltered, and what happened there.",
      county: "What happened to the whole county: the water, the power, the way out, the news.",
    }[scope];
    el.innerHTML = `${bar}<div class="pad muted">${intro}${L.live ? ` The run is still going: these go to ${clockStr(L.upto, false)}.` : ""}</div>` +
      (L.stories.length ? L.stories.map((r) => `<div class="story" data-id="${esc(r.id)}"><div class="nm">${esc(r.title)}</div>
        <div class="sub">${esc(r.summary)}</div><button class="reelbtn">▶ Play</button></div>`).join("")
        : `<div class="pad muted">Nothing in this run yet${scope === "county" ? " (no record of the county's utilities or roads)" : ""}.</div>`);
    wire();
    el.querySelectorAll(".story[data-id]").forEach((d) => {
      const id = d.dataset.id;
      d.onclick = () => (id.startsWith("person:") ? follow(+id.slice(7), true) : openRecord(id));
      d.querySelector(".reelbtn").onclick = (ev) => { ev.stopPropagation(); id.startsWith("person:") ? playStory(+id.slice(7)) : playRecord(id); };
    });
  } catch (e) {
    el.innerHTML = `${bar}<div class="pad muted">Could not load stories: ${esc(String(e))}</div>`;
    wire();
  }
}
async function getRecord(id) { return getJSON(`/api/story/${encodeURIComponent(id)}`); }
// one story's detail: its scenes, each action with its time, and the people in it
async function openRecord(id) {
  S.storyOpen = id;
  const el = $("tab-stories");
  el.innerHTML = `<div class="pad muted">Loading…</div>`;
  let rec;
  try { rec = await getRecord(id); } catch (e) { S.storyOpen = null; loadStories(); return; }
  if (S.storyOpen !== id) return;
  const people = (rec.entities.people || []).slice(0, 24);
  const names = people.map((p) => (rec.names || {})[p] || `#${p}`);
  const out = Object.entries(rec.outcomes || {}).filter(([, v]) => v).map(([k, v]) => `<span class="chip">${esc(k.replace(/_/g, " "))} ${v}</span>`).join("");
  el.innerHTML = `<div class="card"><div class="btns"><button id="rec-back">&larr; All ${esc(rec.scope)}</button><button id="rec-play">▶ Play</button></div>
      <h2>${esc(rec.title)}</h2><div class="sub">${esc(rec.summary)}</div><div class="chips">${out}</div>
      ${rec.live ? `<div class="sub muted">The run is still going: this goes to ${clockStr(rec.upto, false)}.</div>` : ""}</div>` +
    rec.scenes.map((sc, j) => `<div class="sec"><h3>${esc(sc.title)}</h3>${sc.acts.map((a) =>
      `<div class="ev" data-t="${a.t}" data-j="${j}"><span class="t">${clockStr(a.t, true)}</span><span>${esc(a.text)}</span></div>`).join("")}</div>`).join("") +
    (people.length ? `<div class="sec"><h3>People in it</h3><div class="chips">${people.map((p, j) =>
      `<a href="#" class="chip" data-id="${p}">${esc(names[j])}</a>`).join("")}${(rec.entities.people || []).length > people.length ? ` <span class="muted">and ${rec.entities.people.length - people.length} more</span>` : ""}</div></div>` : "");
  $("rec-back").onclick = () => { S.storyOpen = null; loadStories(); };
  $("rec-play").onclick = () => playRecord(rec);
  el.querySelectorAll(".ev[data-j]").forEach((d) => { d.onclick = () => playRecord(rec, +d.dataset.j); });
  el.querySelectorAll("a[data-id]").forEach((a) => { a.onclick = (ev) => { ev.preventDefault(); follow(+a.dataset.id, true); }; });
}
// a group's, a place's or the county's story as a reel: nobody is followed; each action is shown where it
// happened, framed as the story asks (outside the building, a cutaway into it, the neighbourhood, the county)
async function playRecord(recOrId, from = 0) {
  const rec = typeof recOrId === "string" ? await getRecord(recOrId) : recOrId;
  stopReel(true);
  if (!rec || !rec.scenes || !rec.scenes.length) return;
  S.followId = -1; S.person = null; S.lastEnt = null; S.folKey = null;
  const beats = rec.scenes.map((sc) => ({ ...sc, through: Math.max(...sc.acts.map((a) => a.t)) }));
  S.reel = { id: rec.id, record: rec, name: rec.title, beats, k: from - 1, speed0: S.speed, selB0: S.selB, aim: null };
  $("reel").classList.remove("hidden");
  nextBeat(1);
}
const RECORD_RUN = 3;          // ticks the clock runs on from each action of a record before it jumps to the next
function recordBeat() {
  const R = S.reel, b = R.beats[R.k];
  R.until = Math.min(S.maxTick, b.through + RECORD_RUN);
  R.act = -1; R.dwell = 0;
  seek(Math.max(0, b.acts[0].t - 2), true);
  S.speed = 0.083333; $("speed").value = "0.083333";
  camAuto();
  setPlaying(true);
  showReel();
}
function recordAct(j, now) {
  const R = S.reel, a = R.beats[R.k].acts[j];
  R.act = j;
  R.dwell = now + ACT_DWELL * 1000;
  if (a.t > S.tick + 12 || a.t < S.tick - 1) seek(Math.max(0, a.t - 2), true);   // a later action: jump to it
  if (a.x != null || a.shot === "county") R.aim = { x: a.x, y: a.y, b: a.bld, shot: a.shot || "street" };
  S.selB = a.shot === "cutaway" && a.bld != null && a.bld >= 0 ? a.bld : R.selB0;
  showReel();
}
function recordStep(now) {
  const R = S.reel, A = R.beats[R.k].acts;
  if (R.act < 0) { recordAct(0, now); return true; }
  if (now < R.dwell) return true;
  if (R.act < A.length - 1 && S.tick >= Math.min(A[R.act].t + RECORD_RUN, A[R.act + 1].t)) { recordAct(R.act + 1, now); return true; }
  return false;
}

// ------------------------------------------------------------------ person
async function follow(id, jumpToStart) {
  stopReel(true);
  S.lastEnt = null; S.finalOff = false; S.folKey = null;
  S.followId = id;
  S.trail = [];
  camAuto();
  showTab("person");
  $("tab-person").innerHTML = `<div class="pad muted">Loading…</div>`;
  const p = await getJSON(`/api/person/${id}`);
  if (S.followId !== id) return;
  p.crossings = p.timeline.filter((e) => e.actor === id && ["escaped", "returned", "turned_outside", "bitten_outside"].includes(e.k))
    .map((e) => [e.t, e.k === "returned" ? null : e.k === "turned_outside" ? "turned outside" :
      e.infected || e.k === "bitten_outside" ? "outside, infected" : "outside, healthy"]);
  S.person = p;
  if (jumpToStart && p.timeline.length) {
    const first = p.timeline.find((e) => !["aware", "learn"].includes(e.k)) || p.timeline[0];
    seek(Math.max(0, first.t - 12));
  }
  if (S.view.s < 0.06) S.view.s = 0.12;
  renderPerson();
}

function currentDecision() {
  const p = S.person;
  if (!p) return null;
  let dec = null;
  for (const d of p.decisions) { if (d.t <= S.tick) dec = d; else break; }
  return dec;
}

function renderPerson() {
  const p = S.person;
  if (!p) return;
  const L = p.life || {};
  const fate = L.outside_fate ? cap(L.outside_fate) : L.alive ? "Alive at the end" : L.escaped ? "Got out of the county" : (L.death ? cap(L.death) : "");
  const statRows = Object.keys(p.stats).map((k) => {
    const a = p.stats[k], b = L.stats1 ? L.stats1[k] : a;
    return `<div class="stat"><span>${k}</span><div class="bar"><i style="width:${a * 10}%"></i><i class="now" style="width:${b * 10}%;opacity:${Math.abs(b - a) >= 0.5 ? 0.85 : 0}"></i></div>
      <span class="v">${Math.round(a)}${Math.abs(b - a) >= 0.5 ? ` → <b>${Math.round(b)}</b>` : ""}</span></div>`;
  }).join("");
  const traits = Object.entries(p.traits).map(([k, v]) => `<span class="chip">${k.replace("_", " ")} ${k === "trust_rate" ? v.toFixed(2) : v.toFixed(1)}</span>`).join("");
  $("tab-person").innerHTML = `
    <div class="card">
      <h2>${esc(p.name)}</h2>
      <div class="sub">${p.age}, ${esc(p.job)} · home: ${esc(p.home)}${p.work && p.work !== p.home ? `<br>works at ${esc(p.work)}` : ""}</div>
      <div class="sub">${esc(fate)}${L.days != null ? ` after ${L.days} days` : ""}${L.kills ? ` · ${L.kills} kills` : ""}${L.saves ? ` · saved ${L.saves}` : ""}${L.dist_km ? ` · walked ${L.dist_km} km` : ""}</div>
      ${S.back.length ? `<div class="btns"><button id="goback">&larr; Back to ${esc(S.back.at(-1).name)}</button></div>` : ""}
      <div class="btns"><button id="cam" class="${S.followCam ? "on" : ""}">Follow cam</button><button id="unfollow">Stop following</button>${p.home_xy ? `<button id="gohome">Show home</button>` : ""}<button id="inside">Inside</button><button id="reelme">▶ Play story</button></div>
    </div>
    <div class="sec" id="now"></div>
    <div class="sec" id="next"></div>
    <div class="sec"><h3>Stats (start → end)</h3>${statRows}<div class="chips" style="margin-top:8px">${traits}</div></div>
    <div class="sec" id="trust"></div>
    <div class="sec" id="combat"></div>
    <div class="sec"><h3>Life</h3></div>
    <div class="tl" id="timeline"></div>`;
  $("cam").onclick = () => { if (S.followCam) camManual(false); else camAuto(); $("cam").classList.toggle("on", S.followCam); };
  $("reelme").onclick = () => playStory(p.id);
  if ($("goback")) $("goback").onclick = () => goBack();
  renderNext(p);
  $("unfollow").onclick = () => { stopReel(); S.followId = -1; S.person = null; S.lastEnt = null; S.folKey = null; $("tab-person").innerHTML = `<div class="pad muted">Not following anyone.</div>`; };
  if (p.home_xy) $("gohome").onclick = () => { camManual(false); S.view.cx = p.home_xy[0]; S.view.cy = p.home_xy[1]; };
  $("inside").onclick = () => {
    const b = S.hasB && S.A.t >= 0 ? S.A.hb[p.id] : -1;
    if (b >= 0) selectBuilding(b); else showTab("building");
  };
  $("tab-person").scrollTop = 0;
  renderCombat(p);
  const tl = $("timeline");
  const frag = document.createDocumentFragment();
  p.timeline.slice(0, 3000).forEach((e) => {
    const d = document.createElement("div");
    d.className = `item k-${e.k}`;
    d.dataset.t = e.t;
    d.innerHTML = `<span class="t">${clockStr(e.t, true)}</span><span class="x">${esc(e.text)}</span>`;
    d.onclick = () => { seek(e.t); if (e.x != null) { S.followCam = false; S.view.cx = e.x; S.view.cy = e.y; } };
    frag.appendChild(d);
  });
  tl.appendChild(frag);
  S.lastPanelTick = -1e9;
  updatePersonNow();
}

// ------------------------------------------------------------------ what happened next
// The people a life touched (whom they led out, family, debts, who took over, who met what they became),
// each with what became of them as of the newest record. Retrospective by design: kept out of the reel's
// captions, and marked "later" when it is still ahead of the replay clock.
const NEXT_KIND = { rescue: "led out", family: "family", succession: "took over", encounter: "met what they became",
  bond: "close to them", debt: "owed them", errand: "went out for them" };
const FATE_CLASS = { dead: "fate-dead", alive: "fate-alive", outside: "fate-out", unknown: "fate-unknown" };
async function renderNext(p) {
  const el = $("next");
  if (!el) return;
  let n;
  try { n = await getJSON(`/api/next/${p.id}`); } catch (e) { el.innerHTML = ""; return; }
  if (S.followId !== p.id || !$("next")) return;
  S.next = n;
  const later = (f) => f && f.t != null && f.t > S.tick ? ` <span class="muted">(later)</span>` : "";
  const row = (r) => `<div class="nx" data-id="${r.id}"><span class="${FATE_CLASS[r.fate.status] || ""}">&#9679;</span>
    <a href="#" data-id="${r.id}">${esc(r.name)}</a> <span class="muted">${NEXT_KIND[r.kind] || r.kind}</span><div class="sub">${esc(r.fate_text)}${later(r.fate)}</div></div>`;
  const byId = new Map(n.people.map((r) => [r.id, r]));
  const parts = [];
  for (const g of n.groups) {
    const rows = g.people.map((id) => byId.get(id)).filter(Boolean).sort((x, y) => (x.fate.t ?? 1e12) - (y.fate.t ?? 1e12));
    const counts = Object.entries(g.counts).map(([k, v]) => `<span class="chip ${FATE_CLASS[k]}">${v} ${k}</span>`).join("");
    parts.push(`<div class="grp"><div>${esc(g.text)}</div><div class="sub">${esc(g.summary)}</div><div class="chips">${counts}</div>
      <details><summary>The ${rows.length}</summary>${rows.map(row).join("")}</details></div>`);
  }
  if (n.links.length) parts.push(`<div class="grp"><div class="sub">Among them</div>${n.links.map((l) =>
    `<div class="nx">${esc(l.text)}${l.t > S.tick ? ` <span class="muted">(later)</span>` : ""}</div>`).join("")}</div>`);
  const inGroup = new Set(n.groups.flatMap((g) => g.people));
  const others = n.people.filter((r) => !inGroup.has(r.id));
  if (others.length) {
    const shown = others.slice(0, 12);
    parts.push(`<div class="grp">${shown.map(row).join("")}${others.length > 12 ? `<details><summary>${others.length - 12} more</summary>${others.slice(12).map(row).join("")}</details>` : ""}</div>`);
  }
  if (!parts.length) parts.push(`<div class="muted">The record ties nobody else to ${esc(p.name)}'s story.</div>`);
  el.innerHTML = `<h3>What happened next? <span class="muted">to ${esc(n.upto_clock)}${n.live ? ", run still going" : ""}</span></h3>${parts.join("")}
    <div class="sub end">${esc(n.ending.text)}</div>`;
  el.querySelectorAll("a[data-id]").forEach((a) => { a.onclick = (ev) => { ev.preventDefault(); followFrom(+a.dataset.id); }; });
}
// follow someone from a story, remembering where we were so Back can return to it
function followFrom(id) {
  if (S.person) S.back.push({ id: S.person.id, name: S.person.name, tick: S.tick, view: { ...S.view }, heading: S.heading,
    reel: S.reel ? { k: S.reel.k } : null, cam: S.followCam });
  if (S.back.length > 20) S.back.shift();
  follow(id, false);
}
async function goBack() {
  const b = S.back.pop();
  if (!b) return;
  await follow(b.id, false);
  if (b.reel) { await playStory(b.id); nextBeat(b.reel.k - S.reel.k); setPlaying(false); }
  seek(b.tick, !!b.reel);
  S.view = { ...b.view }; S.heading = S.headTarget = b.heading;
  if (!b.cam) camManual(false);
}

// ------------------------------------------------------------------ combat history
const FIGHT_HOW = { bitten: "bitten", scratched: "scratched", killed: "killed", torn: "torn up", broke: "broke and ran", rose: "died and rose in it",
  fought: "came through", "": "came through" };
const fmtMins = (m) => m < 90 ? `${m} min` : `${Math.floor(m / 60)} h${m % 60 ? ` ${m % 60} min` : ""}`;
const LIVING_KIND = { mistaken: "shot at, taken for the undead", shot_stranger: "shooting at the gate", warned_off: "warning shots",
  brawl: "a fight", raid: "a raid", raid_repelled: "a raid fought off" };
function livingLine(f) {
  const bad = ["killed", "shot down", "badly hurt", "hit", "beaten"].includes(f.how);
  return `<span class="t">${clockStr(f.t, true)}</span><span><span class="chip living">the living</span> ${esc(LIVING_KIND[f.kind] || f.kind)}` +
    ` · <span class="muted">${esc(f.role)}</span>${f.how ? ` · <b class="${bad ? "bad" : ""}">${esc(f.how)}</b>` : ""}` +
    `${f.where ? ` <span class="muted">· ${esc(f.where)}</span>` : ""}${f.night ? ` <span class="muted">· night</span>` : ""}</span>`;
}
function fightLine(f) {
  if (f.side === "living") return livingLine(f);
  const vs = f.ph === "shoot" ? `fired on ${f.n_z} of the undead` : `${f.n_p} ${f.n_p === 1 ? "person" : "people"} vs ${f.n_z} of the undead`;
  const end = f.side === "dead" ? `as one of the undead: ${f.how || "walked on"}` : (FIGHT_HOW[f.how] ?? f.how);
  const bad = f.side === "alive" && ["bitten", "scratched", "killed", "torn", "rose"].includes(f.how);
  const mins = (f.t1 - f.t) * dtMin();
  return `<span class="t">${clockStr(f.t, true)}</span><span>${vs}${f.down ? `, ${f.down} put down` : ""}` +
    `${f.kills ? ` (${f.kills} by them)` : ""} · <b class="${bad ? "bad" : f.side === "dead" ? "deadside" : ""}">${esc(end)}</b>` +
    `${mins ? ` <span class="muted">· ${fmtMins(mins)}</span>` : ""}` +
    `${f.where ? ` <span class="muted">· ${esc(f.where)}</span>` : ""}${f.night ? ` <span class="muted">· night</span>` : ""}</span>`;
}
function renderCombat(p) {
  const box = $("combat");
  if (!box) return;
  const fs = p.combat || [];
  if (!fs.length) { box.innerHTML = `<h3>Combat</h3><div class="muted">${S.meta.has_combat === false ? "This run was recorded before fights were logged; re-run it to see combat histories." : "No fights on record."}</div>`; return; }
  const alive = fs.filter((f) => f.side === "alive");
  const nLiving = fs.filter((f) => f.side === "living").length;
  const kills = alive.reduce((a, f) => a + f.kills, 0);
  const many = fs.length > 25;
  box.innerHTML = `<h3>Combat (${fs.length} fight${fs.length > 1 ? "s" : ""}${kills ? `, ${kills} of the undead put down` : ""}${nLiving ? `, ${nLiving} with the living` : ""})</h3>
    <div id="fights">${(many ? fs.slice(-25) : fs).map((f) => `<div class="fight" data-n="${fs.indexOf(f)}"><div class="fl">${fightLine(f)}</div></div>`).join("")}</div>
    ${many ? `<button id="allfights" class="mini">Show all ${fs.length}</button>` : ""}`;
  const wire = () => box.querySelectorAll(".fight .fl").forEach((d) => { d.onclick = () => openFight(d.parentElement, fs[+d.parentElement.dataset.n]); });
  wire();
  if (many) $("allfights").onclick = () => {
    $("fights").innerHTML = fs.map((f, n) => `<div class="fight" data-n="${n}"><div class="fl">${fightLine(f)}</div></div>`).join("");
    $("allfights").remove();
    wire();
  };
}
async function openFight(el, f) {
  seek(Math.max(0, f.t - 1));
  if (f.x != null) { S.followCam = false; const c = $("cam"); if (c) c.classList.remove("on"); S.view.cx = f.x; S.view.cy = f.y; if (S.view.s < 0.5) S.view.s = 0.8; }
  const open = el.querySelector(".fd");
  if (open) { open.remove(); el.classList.remove("open"); return; }
  el.classList.add("open");
  const d = document.createElement("div");
  d.className = "fd";
  d.innerHTML = `<div class="muted">Loading…</div>`;
  el.appendChild(d);
  const r = await getJSON(`/api/combat/${f.ids.join(",")}`);
  if (r.error) { d.innerHTML = `<div class="muted">${esc(r.error)}</div>`; return; }
  if (r.living) { openLiving(d, r); return; }
  const who = (x) => x ? `<span class="who" data-id="${x.id}">${esc(x.name)}</span>` : "";
  const aj = (x) => x.age == null ? "" : ` <span class="muted">${x.age}${x.age < 16 && x.job === "unemployed" ? "" : `, ${esc(x.job)}`}</span>`;
  const gear = (g) => g && g.length ? ` <span class="chip">${g.map(esc).join(", ")}</span>` : "";
  const skill = (x) => x.melee != null ? `<span class="muted">melee ${Math.round(x.melee)} · firearm ${Math.round(x.firearm)} · nerve ${Math.round(x.nerve)}</span>` : "";
  const span = r.ticks > 1 ? ` · ${r.ticks} rounds of contact over ${fmtMins((r.t1 - r.t) * dtMin() + dtMin())}` : "";
  let h = `<div class="muted">${r.ph === "shoot" ? "Shooting as they came on" : "Up close"}${r.where ? ` · ${esc(r.where)}` : " · in the open"}` +
    `${r.floor != null ? `, floor ${r.floor + 1}` : ""}${r.night ? " · at night" : ""}${span}</div>`;
  h += `<h4>The living (${r.people.length})</h4>`;
  const hurt = (x) => ["killed", "bitten", "torn", "scratched", "rose"].includes(x.how);
  const by = (x) => (hurt(x) ? 1e6 : 0) + x.kills * 1000 + x.hits * 10 + x.shots + (x.weapon ? 1 : 0);
  const idle = r.people.filter((x) => x.how === "did not fight");
  for (const x of r.people.filter((x) => x.how !== "did not fight").sort((a, b) => by(b) - by(a))) {
    const did = [x.weapon ? esc(x.weapon) : "no weapon", x.shots ? `${x.shots} shot${x.shots > 1 ? "s" : ""}` : "",
      x.hits ? `${x.hits} hit${x.hits > 1 ? "s" : ""} through` : "", x.kills ? `${x.kills} put down` : ""].filter(Boolean).join(" · ");
    const bad = hurt(x);
    h += `<div class="fe"><div>${who(x)}${aj(x)} · <b class="${bad ? "bad" : ""}">${esc(FIGHT_HOW[x.how] ?? x.how)}</b>${gear(x.gear)}</div>
      <div class="sm">${did}</div><div class="sm">${skill(x)}</div></div>`;
  }
  if (idle.length) h += `<div class="fe"><div class="sm"><span class="muted">Not fighting, unhurt:</span> ${idle.map(who).join(", ")}</div></div>`;
  h += `<h4>The undead (${r.dead.length})</h4>`;
  for (const z of r.dead) {
    const was = z.was ? `once ${who(z.was)}${aj(z.was)}` : `<span class="muted">#${z.z}, no name on record</span>`;
    const end = z.end === "down" ? "put down" : z.end;
    const by = z.by.length ? ` · hit by ${z.by.map(who).join(", ")}` : "";
    h += `<div class="fe"><div>${z.kind !== "ordinary" ? `<b>${esc(z.kind)}</b>, ` : ""}${was}${gear(z.gear)}</div>
      <div class="sm"><b class="${z.end === "down" ? "" : "bad"}">${esc(end)}</b>${by}${z.got ? ` · got hold of ${who(z.got)}` : ""}</div></div>`;
  }
  d.innerHTML = h;
  d.querySelectorAll(".who").forEach((w) => { w.onclick = (ev) => { ev.stopPropagation(); follow(+w.dataset.id, false); }; });
}

function openLiving(d, r) {
  const who = (x) => `<span class="who" data-id="${x.id}">${esc(x.name)}</span>`;
  const aj = (x) => x.age == null ? "" : ` <span class="muted">${x.age}${x.age < 16 && x.job === "unemployed" ? "" : `, ${esc(x.job)}`}</span>`;
  const skill = (x) => x.melee != null ? `<span class="muted">melee ${Math.round(x.melee)} · firearm ${Math.round(x.firearm)} · nerve ${Math.round(x.nerve)}</span>` : "";
  const bits = [r.where ? esc(r.where) : "in the open", r.night ? "at night" : "", r.d != null ? `${r.d} m` : "",
    r.shots ? `${r.shots} shots` : "", r.food ? `${r.food} days of food taken` : ""].filter(Boolean);
  let h = `<div class="muted">${bits.join(" · ")}</div><div class="sm">${esc(r.text)}</div>`;
  const order = (x) => (x.how === "killed" ? 0 : x.how ? 1 : 2);
  h += `<h4>Who was in it (${r.people.length})</h4>`;
  for (const x of r.people.slice().sort((a, b) => order(a) - order(b))) {
    const bad = ["killed", "shot down", "badly hurt", "hit", "beaten"].includes(x.how);
    h += `<div class="fe"><div>${who(x)}${aj(x)} · <span class="muted">${esc(x.role)}</span>${x.how ? ` · <b class="${bad ? "bad" : ""}">${esc(x.how)}</b>` : ""}</div>
      <div class="sm">${skill(x)}</div></div>`;
  }
  d.innerHTML = h;
  d.querySelectorAll(".who").forEach((w) => { w.onclick = (ev) => { ev.stopPropagation(); follow(+w.dataset.id, false); }; });
}

function updatePersonNow() {
  const p = S.person;
  if (!p || !$("now")) return;
  const t = S.tick;
  let doing = "";
  if (S.A && S.A.t >= 0) {
    const id = p.id;
    if (S.A.hl[id]) {
      doing = (S.meta.actions[S.A.ha[id]] || "").replace(/_/g, " ");
      if (S.hasB) doing += S.A.hcar[id] ? " · in a car" : S.A.hb[id] >= 0 ? ` · inside, floor ${S.A.hf[id] + 1}` : " · outdoors";
    }
    else if (p.zombie != null && S.A.zl[p.zombie]) doing = "walking with the undead";
    else if (latestAt(p.crossings, t)?.[1]) doing = latestAt(p.crossings, t)[1];
    else if (p.life && !p.life.alive && t >= p.life.end_tick) doing = p.life.escaped ? "gone from the county" : "dead";
    else doing = "not yet in the story";
  }
  const dec = currentDecision();
  let html = `<h3>Now · ${esc(doing)}</h3>`;
  if (dec) {
    const max = Math.max(...dec.opts.map((o) => o[1]), 0.01);
    html += `<div class="muted" style="margin-bottom:6px">Last decision ${clockStr(dec.t, true)}: nerve ${dec.ne} (fear ${dec.fear}), danger ${dec.danger}${dec.odd ? " · an unlikely pick" : ""}</div>`;
    for (const [name, sc] of dec.opts) {
      html += `<div class="opt ${name === dec.pick ? "pick" : ""}"><span class="lbl">${name.replace(/_/g, " ")}</span>
        <div class="bar"><i style="width:${(sc / max) * 100}%"></i></div><span class="s">${sc.toFixed(1)}</span></div>`;
    }
    dec.cut.forEach((name, k) => {
      const need = dec.need && dec.need[k] != null ? `needs ${dec.need[k]}` : "cut";
      html += `<div class="opt cut"><span class="lbl">${name.replace(/_/g, " ")}</span><div class="bar"><i style="width:0"></i></div><span class="s">${need}</span></div>`;
    });
    if (dec.cut.length) html += `<div class="why">Struck through: options that scored well but needed more nerve than fear left them (nerve ${dec.ne}).</div>`;
    if (dec.tgt) html += `<div class="why">Heading for ${esc(dec.tgt)}.</div>`;
    const why = whyLines(dec.w);
    if (why.length) html += `<h3 style="margin-top:10px">Why</h3><ul class="whylist">${why.map((l) => `<li>${l}</li>`).join("")}</ul>`;
  } else {
    html += `<div class="muted">No decisions yet: still living their ordinary evening.</div>`;
  }
  $("now").innerHTML = html;
  const cur = new Map();
  for (const e of p.trust) {
    if (e.t > t) break;
    if (e.a === p.id) cur.set(e.b, e);
  }
  const rows = [...cur.values()].sort((a, b) => b.v - a.v);
  let th = `<h3>Trust in others (${rows.length})</h3>`;
  if (!rows.length) th += `<div class="muted">Nobody has moved their trust yet.</div>`;
  const show = rows.length > 12 ? rows.slice(0, 8).concat(rows.slice(-4)) : rows;
  for (const e of show) {
    th += `<div class="trust"><span class="who" data-id="${e.b}" title="${esc(e.why || "")}">${esc(e.name)} <span class="muted">· ${esc(e.why || "")}</span></span>
      <div class="bar"><i class="${e.v < 3 ? "low" : ""}" style="width:${e.v * 10}%"></i></div><span class="s">${e.v.toFixed(0)}</span></div>`;
  }
  $("trust").innerHTML = th;
  $("trust").querySelectorAll(".who").forEach((w) => { w.onclick = () => follow(+w.dataset.id, false); });
  const items = $("timeline").children;
  let nowEl = null;
  for (const it of items) {
    const et = +it.dataset.t;
    it.classList.toggle("future", et > t);
    it.classList.remove("now");
    if (et <= t) nowEl = it;
  }
  if (nowEl) {
    nowEl.classList.add("now");
    if (S.playing) nowEl.scrollIntoView({ block: "nearest" });
  }
}

// What fed a decision, in words. Field order matches AI.WHY_FIELDS in ai.py.
function whyLines(w) {
  if (!w || w.length < 17) return [];
  const [close, near, far, pressure, deadIn, foodDays, waterDays, hunger, thirst, injury, family, group, here, night, knowsSound, bitten, car] = w;
  const out = [];
  const n = (x) => `${x} of the undead`;
  if (close) out.push(`<b>${n(close)}</b> right here`);
  if (deadIn && !close) out.push(`${n(deadIn)} inside the building`);
  if (pressure) out.push(`${n(pressure)} pushing on the walls`);
  if (near) out.push(`${near} within about 350 m`);
  else if (far) out.push(`${far} within about a kilometer`);
  if (!close && !near && !far && !pressure && !deadIn) out.push("none of the undead nearby");
  const food = foodDays < 0.5 ? "no food" : `food for ${foodDays} days`;
  if (waterDays >= 99) out.push(`${food} at hand; water from a tap, well or the lake`);
  else if (foodDays < 0.5 && waterDays < 0.5) out.push("<b>no food or water at hand</b>");
  else out.push(`${food} and ${waterDays < 0.5 ? "no water" : `water for ${waterDays} days`} at hand`);
  if (hunger >= 0.5) out.push(`hungry (${hunger} days short)`);
  if (thirst >= 0.5) out.push(`<b>thirsty</b> (${thirst} days short)`);
  if (injury >= 1) out.push(`injured (${injury}/10)`);
  if (family === 2) out.push("<b>a child of theirs is somewhere else</b>");
  else if (family === 1) out.push("family somewhere else");
  out.push(["on their own", "following someone", "leading a group", "living in an enclave", "running an enclave"][group] || "");
  if (here > 1) out.push(`${here} people in the building`);
  if (night) out.push("night");
  if (knowsSound) out.push("knows the undead follow sound");
  if (bitten) out.push("<b>knows they have been bitten</b>");
  if (car) out.push("has a car at hand");
  return out.filter(Boolean);
}

// ------------------------------------------------------------------ building interiors
async function selectBuilding(b) {
  // a bunker belongs to the building above it
  const parent = S.blds[b * 10 + 9];
  if (parent >= 0 && S.blds[b * 10 + 2] === 22) b = parent;
  S.selB = b;
  S.building = null;
  $("interior").classList.add("hidden");
  showTab("building");
  $("tab-building").innerHTML = `<div class="pad muted">Loading…</div>`;
  const building = await getJSON(`/api/building/${b}`);
  if (S.selB !== b) return;
  S.building = building;
  S.building.bunker = -1;
  for (let i = 0; i < S.nb; i++) if (S.blds[i * 10 + 9] === b) { S.building.bunker = i; break; }
  renderBuilding();
}

function renderBuilding() {
  const bd = S.building;
  if (!bd) return;
  $("tab-building").innerHTML = `
    <div class="card">
      <div class="bhead"><h2>${esc(cap(bd.name))}</h2></div>
      <div class="sub">${esc(bd.type)} · ${bd.floors} floor${bd.floors > 1 ? "s" : ""} · room for ${bd.cap}${bd.bunker >= 0 ? " · a sealed bunker underneath" : ""}</div>
      <div class="btns"><button id="b-go">Show on map</button><button id="b-expand">Floor plan</button><button id="b-close">Close</button></div>
    </div>
    <div class="sec" id="b-now"></div>
    <div class="sec"><h3>What happened here</h3><div id="b-events"></div></div>
    ${bd.residents.length ? `<div class="sec"><h3>Lives here</h3><div class="names">${bd.residents.map((r) => `<span data-id="${r.id}">${esc(r.name)}</span>`).join(", ")}</div></div>` : ""}`;
  $("floor-close").click();
  $("b-expand").disabled = !S.hasB;
  $("b-expand").onclick = () => {
    $("floor-name").textContent = cap(bd.name);
    $("floor-select").innerHTML = '<option value="auto">Auto</option>';
    $("interior").classList.remove("hidden");
    updateBuildingNow();
  };
  $("b-go").onclick = () => { S.followCam = false; S.view.cx = bd.x; S.view.cy = bd.y; if (S.view.s < 0.5) S.view.s = 0.8; };
  $("b-close").onclick = () => { $("floor-close").click(); S.selB = -1; S.building = null; $("tab-building").innerHTML = `<div class="pad muted">Zoom in and click a building to see inside.</div>`; };
  const ev = $("b-events");
  ev.innerHTML = bd.events.length ? bd.events.filter((e, i) => i >= bd.events.length - 120 || ["refuge_fell", "refuge_toll"].includes(e.k)).reverse().map((e) =>
    `<div class="ev" data-t="${e.t}" data-a="${e.a ?? ""}"><span class="t">${clockStr(e.t, true)}</span><span>${esc(e.text)}</span></div>`).join("")
    : `<div class="muted">Nothing on record.</div>`;
  ev.querySelectorAll(".ev").forEach((d) => { d.onclick = () => seek(+d.dataset.t); });
  $("tab-building").querySelectorAll(".names span").forEach((s) => { s.onclick = () => follow(+s.dataset.id, false); });
  updateBuildingNow();
}

// floor by floor: who is where right now, and where the dead are
function updateBuildingNow() {
  const bd = S.building;
  if (!bd || !$("b-now") || !S.A || S.A.t < 0) return;
  const A = S.A, b = bd.id;
  if (!S.hasB) { $("b-now").innerHTML = `<div class="muted">This run was recorded before interiors were saved; re-run it to see inside.</div>`; return; }
  const levels = new Map();     // floor -> {people:[], dead:0, rooms: room -> {people:[], dead:0}}
  const add = (fl) => { if (!levels.has(fl)) levels.set(fl, { people: [], dead: 0, rooms: new Map() }); return levels.get(fl); };
  const inRoom = (L, r) => { if (!L.rooms.has(r)) L.rooms.set(r, { people: [], dead: 0 }); return L.rooms.get(r); };
  const plans = S.hasRooms && bd.rooms;
  for (let f = 0; f < bd.floors; f++) add(f);
  const bunker = bd.bunker;
  if (bunker >= 0) add(-1);
  for (let i = 0; i < A.hl.length; i++) {
    if (!A.hl[i]) continue;
    if (A.hb[i] === b) { const L = add(A.hf[i]); L.people.push(i); if (plans) inRoom(L, A.hr[i]).people.push(i); }
    else if (bunker >= 0 && A.hb[i] === bunker) add(-1).people.push(i);
  }
  for (let z = 0; z < A.zl.length; z++) {
    if (!A.zl[z]) continue;
    if (A.zb[z] === b) { const L = add(A.zf[z]); L.dead++; if (plans) inRoom(L, A.zr[z]).dead++; }
  }
  const hp0 = S.blds[b * 10 + 4], hp = A.bhp[b], pr = A.bpress[b];
  const frac = hp0 > 0 && hp0 < 1e8 ? Math.max(0, Math.min(1, hp / (hp0 * 2.5))) : 1;
  let html = `<h3>Now</h3>`;
  html += `<div class="meter"><div class="muted">Barricade ${A.bbr[b] ? "<b style='color:var(--bad)'>broken</b>" : `${Math.round(hp)}`} ${A.bbr[b] ? "" : `/ ${Math.round(hp0)} at start`}</div>
    <div class="bar"><i class="hp ${frac < 0.3 || A.bbr[b] ? "low" : ""}" style="width:${A.bbr[b] ? 0 : frac * 100}%"></i></div></div>`;
  html += `<div class="floors">`;
  const order = [...levels.keys()].sort((x, y) => y - x);
  for (const fl of order) {
    const L = levels.get(fl);
    const label = fl === -1 ? "Bunker" : fl === 0 ? "Ground" : `Floor ${fl + 1}`;
    if (plans && fl >= 0 && plans[Math.min(fl, plans.length - 1)]) {
      html += `<div class="fl"><span class="lv">${label}</span>${floorPlan(plans[Math.min(fl, plans.length - 1)], L, b)}</div>`;
      continue;
    }
    const cls = ["room", L.dead && L.people.length ? "danger" : "", fl === -1 ? "sealed" : ""].join(" ");
    const dots = L.people.map((i) => `<i class="pp ${S.showInf && A.hi[i] ? "inf" : ""}" data-id="${i}" title="${esc(S.names[i] || "#" + i)}"></i>`).join("")
      + "<i class='zz'></i>".repeat(Math.min(L.dead, 60)) + (L.dead > 60 ? `<span class="muted">+${L.dead - 60}</span>` : "");
    html += `<div class="fl"><span class="lv">${label}</span><div class="${cls}">${dots || "<span class='muted'>empty</span>"}</div></div>`;
  }
  html += `</div>`;
  if (pr) html += `<div class="outside">${pr} of the undead pressing on the walls outside</div>`;
  const ppl = [].concat(...order.map((fl) => levels.get(fl).people));
  if (ppl.length) html += `<div class="names">Inside: ${ppl.slice(0, 40).map((i) => `<span data-id="${i}">${esc(S.names[i] || "#" + i)}</span>`).join(", ")}${ppl.length > 40 ? ` and ${ppl.length - 40} more` : ""}</div>`;
  $("b-now").innerHTML = html;
  if (!$("interior").classList.contains("hidden")) {
    const selector = $("floor-select");
    const floors = $("b-now").querySelectorAll(".fl");
    if (selector.options.length === 1) order.forEach((fl, idx) =>
      selector.add(new Option(floors[idx].querySelector(".lv").textContent, fl)));
    const risk = (fl) => {
      const L = levels.get(fl);
      const contact = [...L.rooms.values()].some((r) => r.dead && r.people.length);
      return (contact ? 4 : L.people.length && L.dead ? 3 : fl === 0 && pr ? 2 : L.people.length ? 1 : 0) * 1e6
        + L.dead * 1000 + L.people.length;
    };
    const fl = selector.value === "auto" ? order.reduce((x, y) => risk(x) > risk(y) ? x : y) : +selector.value;
    const L = levels.get(fl), copy = floors[order.indexOf(fl)].cloneNode(true);
    copy.querySelector(".lv").textContent += `  /  ${L.people.length} living, ${L.dead} undead inside, ${pr} outside`;
    $("floor-view").replaceChildren(copy);
    copy.querySelectorAll("[data-id]").forEach((el) => { el.onclick = () => follow(+el.dataset.id, false); });
  }
  $("b-now").querySelectorAll("[data-id]").forEach((el) => { el.onclick = () => follow(+el.dataset.id, false); });
}

// one floor drawn from above (rooms.py): the street front along the bottom, each room with who is in it
const R_LOCK = 2;
function floorPlan(rooms, L, b) {
  const dots = (R, max) => R.people.slice(0, max).map((i) => `<i class="pp ${S.showInf && S.A.hi[i] ? "inf" : ""}" data-id="${i}" title="${esc(S.names[i] || "#" + i)}"></i>`).join("")
    + "<i class='zz'></i>".repeat(Math.min(R.dead, max)) + (R.people.length > max || R.dead > max ? `<span class="muted">+</span>` : "");
  const fw = S.blds[b * 10 + 7] || 12, fd = S.blds[b * 10 + 8] || 10;
  const ratio = Math.max(rooms.length > 7 ? 0.75 : 0.5, Math.min(1.0, fd / fw));
  let h = `<div class="plan" style="aspect-ratio:${(1 / ratio).toFixed(3)}">`;
  rooms.forEach((r, k) => {
    const [x0, y0, x1, y1] = r.rect, R = L.rooms.get(k) || { people: [], dead: 0 };
    const cls = ["rm", R.dead && R.people.length ? "danger" : R.dead ? "dead" : R.people.length ? "lit" : "", r.flags & R_LOCK ? "lock" : ""].join(" ");
    h += `<div class="${cls}" style="left:${x0 * 100}%;top:${(1 - y1) * 100}%;width:${(x1 - x0) * 100}%;height:${(y1 - y0) * 100}%" title="${esc(r.name)}">`
      + `<span class="rn">${esc(r.name)}</span><div class="occ">${dots(R, 24)}</div></div>`;
  });
  h += `</div>`;
  const lost = L.rooms.get(-1);                       // inside, but no room recorded (should not happen)
  if (lost && (lost.people.length || lost.dead)) h += `<div class="room">${dots(lost, 30)}</div>`;
  return `<div>${h}</div>`;
}

// ------------------------------------------------------------------ events tab
function renderEvents() {
  const el = $("tab-events");
  const t1 = S.tick, t0 = Math.max(0, t1 - 288);
  const hs = eventsBetween(t0, t1, "headlines").sort((a, b) => b.t - a.t);
  if (!hs.length) { el.innerHTML = `<div class="pad muted">Nothing notable in the last 24 hours (or still loading).</div>`; return; }
  el.innerHTML = `<div class="pad muted">The last 24 hours, newest first. Click to go there.</div>` + hs.slice(0, 150).map((h, k) =>
    `<div class="ev" data-k="${k}"><span class="t">${clockStr(h.t, true)}</span><span>${esc(h.text)}</span></div>`).join("");
  el.querySelectorAll(".ev").forEach((d) => {
    const h = hs[+d.dataset.k];
    d.onclick = () => {
      seek(h.t);
      if (h.x != null) { S.followCam = false; S.view.cx = h.x; S.view.cy = h.y; if (S.view.s < 0.08) S.view.s = 0.15; }
      if (h.a != null && h.a >= 0) follow(h.a, false);
    };
  });
}

// ------------------------------------------------------------------ helpers & input
function esc(s) { return String(s ?? "").replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c])); }
function cap(s) { return s ? s[0].toUpperCase() + s.slice(1) : s; }
function showTab(name) {
  if (name !== "building") $("interior").classList.add("hidden");
  document.querySelectorAll("#tabs button").forEach((b) => b.classList.toggle("on", b.dataset.tab === name));
  document.querySelectorAll(".tab").forEach((t) => t.classList.toggle("on", t.id === "tab-" + name));
  if (name === "events") renderEvents();
  if (name === "building") updateBuildingNow();
}

function pick(px, py, maxd) {
  if (!S.A || S.A.t < 0) return null;
  if (S.k > 0) {                       // tilted: what was drawn there, nearest first
    const it = pick3D(px, py);
    return it && it.kind !== "b" ? { kind: it.kind, id: it.id } : null;
  }
  const f = frac();
  let best = null, bd = maxd * maxd;
  for (let i = 0; i < S.A.hl.length; i++) {
    if (!S.A.hl[i] && !S.B.hl[i]) continue;
    if (!hOut(i, f)) continue;
    const p = posH(i, f); if (!p) continue;
    const dx = sx(p[0]) - px, dy = sy(p[1]) - py, d = dx * dx + dy * dy;
    if (d < bd) { bd = d; best = { kind: "h", id: i }; }
  }
  for (let i = 0; i < S.A.zl.length; i++) {
    if (!S.A.zl[i] && !S.B.zl[i]) continue;
    if (!zOut(i, f)) continue;
    const p = posZ(i, f); if (!p) continue;
    const dx = sx(p[0]) - px, dy = sy(p[1]) - py, d = dx * dx + dy * dy;
    if (d < bd * 0.6) { bd = d; best = { kind: "z", id: i }; }
  }
  return best;
}
function pickBuilding(px, py) {
  if (S.k > 0) { const it = pick3D(px, py); return it && it.kind === "b" ? it.i : -1; }
  const x = wx(px), y = wy(py), B = S.blds;
  let best = -1, bd = 1e18;
  for (let i = 0; i < S.nb; i++) {
    if (B_NODRAW.has(B[i * 10 + 2])) continue;
    const dx = B[i * 10] - x, dy = B[i * 10 + 1] - y, d = dx * dx + dy * dy;
    const reach = Math.max(B[i * 10 + 7], B[i * 10 + 8]) * 0.6 + 6 / S.view.s;
    if (d < reach * reach && d < bd) { bd = d; best = i; }
  }
  return best;
}

// ------------------------------------------------------------------ cinematic and analytical
// Cinematic: natural colours, the lights and the crowds tell it, captions only for what matters.
// Analytical: every diagnostic the viewer has. Only what is drawn changes, never the run or the clock.
const MODE_TOGGLES = { "t-inf": "showInf", "t-sound": "showSound", "t-heat": "showHeat" };
function setMode(m) {
  S.mode = m === "analytical" ? "analytical" : "cinematic";
  S.cine = S.mode === "cinematic";
  for (const [id, key] of Object.entries(MODE_TOGGLES)) {
    S[key] = !S.cine;
    const el = typeof document !== "undefined" && $(id);
    if (el) el.checked = S[key];
  }
  if (typeof document === "undefined") return;
  try { localStorage.setItem("zs-mode", S.mode); } catch (e) { /* private window */ }
  document.body.classList.toggle("cine", S.cine);
  document.querySelectorAll("#modes button").forEach((b) => b.classList.toggle("on", b.dataset.mode === S.mode));
  const li = $("legend-inf"); if (li) li.classList.toggle("hidden", !S.showInf);
  S.baseKey = "";
}

function bindInput() {
  $("legend-toggle").onclick = (e) => {
    const compact = $("legend").classList.toggle("compact");
    e.target.setAttribute("aria-expanded", String(!compact));
    e.target.textContent = compact ? "Key +" : "Key -";
  };
  $("floor-close").onclick = () => $("interior").classList.add("hidden");
  $("floor-select").onchange = updateBuildingNow;
  $("curve").onmousemove = (e) => {
    const t = (e.clientX - e.target.getBoundingClientRect().left) / e.target.clientWidth * span();
    const r = S.meta.curve.findLast((row) => row.tick <= t);
    e.target.title = r ? `${clockStr(r.tick)} | ${r.living} uninfected / ${r.infected} infected / ${r.zombies} undead / ${r.escaped} outside` : "Daily counts on one scale";
  };
  const c = $("map");
  let drag = null, moved = false, turn = null;
  // right-drag turns the tilted view about the centre of the screen
  c.addEventListener("contextmenu", (e) => e.preventDefault());
  c.addEventListener("mousedown", (e) => {
    if (e.button === 2) { if (S.k > 0) { turn = { x: e.clientX, h: S.heading }; S.anchor = null; c.classList.add("dragging"); } return; }
    if (e.button !== 0) return;
    S.anchor = null; S.zoomAnim = null; drag = { x: e.clientX, y: e.clientY, cx: S.view.cx, cy: S.view.cy }; moved = false; c.classList.add("dragging");
  });
  window.addEventListener("mouseup", async (e) => {
    c.classList.remove("dragging");
    if (turn) { turn = null; return; }
    if (drag && !moved) {
      const r = c.getBoundingClientRect();
      const px = e.clientX - r.left, py = e.clientY - r.top;
      const hit = pick(px, py, 8);
      if (hit && hit.kind === "h") follow(hit.id, false);
      else if (hit && hit.kind === "z") {
        const z = await getJSON(`/api/zombie/${hit.id}`);
        if (z.person != null) follow(z.person, false);
      } else if (S.view.s > 0.06) {
        const b = pickBuilding(px, py);
        if (b >= 0) selectBuilding(b);
      }
    }
    drag = null;
  });
  window.addEventListener("mousemove", (e) => {
    const r = c.getBoundingClientRect();
    if (turn) {
      S.heading = S.headTarget = turn.h - (e.clientX - turn.x) * 0.008;
      computeT(); updateCompass();
      return;
    }
    if (drag) {
      const dx = e.clientX - drag.x, dy = e.clientY - drag.y;
      if (Math.abs(dx) + Math.abs(dy) > 3) { if (!moved && S.followId >= 0) camManual(false); moved = true; S.followCam = false; }
      const [u, v] = invM(dx, dy);     // the screen's move, back on the flat map
      S.view.cx = drag.cx - u / S.view.s;
      S.view.cy = drag.cy + v / S.view.s;
      return;
    }
    const px = e.clientX - r.left, py = e.clientY - r.top;
    const hv = $("hover");
    const town = S.townHits?.find(({ X, Y, tw }) => Math.abs(px - X) <= tw / 2 + 3 && Math.abs(py - Y + 5) < 10);
    if (town && S.A && S.A.t >= 0) {
      const { x, y, r: radius, name } = town.t, A = S.A;
      const near = (u, v) => (u - x) ** 2 + (v - y) ** 2 <= radius ** 2;
      let alive = 0, undead = 0, infected = 0;
      for (let j = 0; j < A.hl.length; ++j) if (A.hl[j] && near(A.hx[j], A.hy[j])) {
        alive++;
        if (A.hi[j]) infected++;
      }
      for (let j = 0; j < A.zl.length; ++j) if (A.zl[j] && near(A.zx[j], A.zy[j])) undead++;
      hv.textContent = `${name} / ${alive} living (${infected} infected) / ${undead} undead`;
      hv.classList.remove("hidden");
      hv.style.left = Math.max(0, Math.min(px, S.W - hv.offsetWidth - 20)) + "px";
      hv.style.top = Math.max(20, py - 20) + "px";
      return;
    }
    if (px < 0 || py < 0 || px > r.width || py > r.height || S.view.s < 0.05) { hv.classList.add("hidden"); return; }
    const hit = pick(px, py, 6);
    let text = null;
    if (hit && hit.kind === "h") {
      const act = (S.meta.actions[S.A.ha[hit.id]] || "").replace(/_/g, " ");
      text = `${S.names[hit.id] || "#" + hit.id} · ${act}${S.showInf && S.A.hi[hit.id] ? " · bitten" : ""}`;
    } else if (hit) text = "one of the undead (click to see who)";
    else if (S.view.s > 0.06 && S.hasB) {
      const b = pickBuilding(px, py);
      if (b >= 0 && (S.A.bocc[b] || S.A.bzin[b] || S.A.bpress[b])) {
        const parts = [];
        if (S.A.bocc[b]) parts.push(`${S.A.bocc[b]} inside`);
        if (S.A.bzin[b]) parts.push(`${S.A.bzin[b]} of the undead inside`);
        if (S.A.bpress[b]) parts.push(`${S.A.bpress[b]} pressing outside`);
        text = parts.join(" · ") + " (click to look inside)";
      }
    }
    if (!text) { hv.classList.add("hidden"); return; }
    hv.classList.remove("hidden");
    hv.style.left = px + "px"; hv.style.top = py + "px";
    hv.textContent = text;
  });
  c.addEventListener("wheel", (e) => {
    e.preventDefault();
    const r = c.getBoundingClientRect();
    if (S.followId >= 0 && S.followCam) camManual(true);      // the zoom is theirs; the camera still follows
    zoomAt(e.clientX - r.left, e.clientY - r.top, Math.exp(-e.deltaY * 0.0015));
  }, { passive: false });
  $("zoom-in").onclick = () => { if (S.followId >= 0) camManual(true); zoomGlide(1.6); };
  $("zoom-out").onclick = () => { if (S.followId >= 0) camManual(true); zoomGlide(1 / 1.6); };
  $("zoom-fit").onclick = () => { S.followCam = false; S.zoomAnim = null; S.anchor = null; fitView(); };
  $("tilt").onclick = cycleTilt;
  $("compass").onclick = () => turnView(0, HEADING0);
  $("play").onclick = () => setPlaying(!S.playing);
  $("speed").onchange = (e) => { S.speed = +e.target.value; };
  $("back-hour").onclick = () => seek(S.tick - 12);
  $("fwd-hour").onclick = () => seek(S.tick + 12);
  $("back-day").onclick = () => seek(S.tick - 288);
  $("fwd-day").onclick = () => seek(S.tick + 288);
  $("slider").oninput = (e) => seek((+e.target.value / 1000) * span());
  $("curve").onclick = (e) => { const r = e.target.getBoundingClientRect(); seek(((e.clientX - r.left) / r.width) * span()); };
  $("live").onclick = goLive;
  $("t-inf").onchange = (e) => { S.showInf = e.target.checked; $("legend-inf").classList.toggle("hidden", !S.showInf); };
  $("t-events").onchange = (e) => { S.showEv = e.target.checked; };
  $("t-cap").onchange = (e) => { S.showCap = e.target.checked; };
  $("t-sound").onchange = (e) => { S.showSound = e.target.checked; };
  $("t-heat").onchange = (e) => { S.showHeat = e.target.checked; };
  $("t-night").onchange = (e) => { S.showNight = e.target.checked; };
  document.querySelectorAll("#modes button").forEach((b) => { b.onclick = () => setMode(b.dataset.mode); });
  $("t-terrain").onchange = (e) => { S.showTerrain = e.target.checked; S.baseKey = ""; };
  $("exag").onchange = (e) => { S.exag = +e.target.value; buildShade(); S.baseKey = ""; };
  document.querySelectorAll("#tabs button").forEach((b) => { b.onclick = () => showTab(b.dataset.tab); });
  window.addEventListener("keydown", (e) => {
    if (e.key === "Escape") $("floor-close").click();
    if (e.target.tagName === "SELECT") return;
    if (e.target.tagName === "INPUT" && e.target.type !== "range" && e.target.type !== "checkbox") return;
    if (e.code === "Space") { e.preventDefault(); setPlaying(!S.playing); }
    else if (e.code === "ArrowRight") seek(S.tick + (e.shiftKey ? 288 : 12));
    else if (e.code === "ArrowLeft") seek(S.tick - (e.shiftKey ? 288 : 12));
    else if (e.code === "KeyT") cycleTilt();
    else if (e.code === "KeyM") setMode(S.cine ? "analytical" : "cinematic");
    else if (e.code === "BracketLeft") stepCutFloor(-1);
    else if (e.code === "BracketRight") stepCutFloor(1);
    else if (e.code === "KeyQ") turnView(Math.PI / 4);
    else if (e.code === "KeyE") turnView(-Math.PI / 4);
  });
  window.addEventListener("resize", resize);
  let timer = null;
  $("search").addEventListener("input", (e) => {
    clearTimeout(timer);
    const q = e.target.value;
    timer = setTimeout(async () => {
      const res = $("results");
      if (!q.trim()) { res.classList.add("hidden"); return; }
      const list = await getJSON(`/api/search?q=${encodeURIComponent(q)}`);
      res.innerHTML = list.length ? list.map((r) => `<div data-id="${r.id}">${esc(r.name)} <span class="muted">#${r.id}</span></div>`).join("") : `<div class="muted">Nobody by that name</div>`;
      res.classList.remove("hidden");
      res.querySelectorAll("[data-id]").forEach((d) => { d.onclick = () => { res.classList.add("hidden"); $("search").value = ""; follow(+d.dataset.id, true); }; });
    }, 200);
  });
}

// ------------------------------------------------------------------ boot
async function boot() {
  S.meta = await getJSON("/api/meta");
  const [roads, blds, water, names] = await Promise.all([
    getBin("/api/roads.bin"), getBin("/api/buildings.bin"), getBin("/api/water.bin"), getJSON("/api/names")]);
  S.roads = new Float32Array(roads);
  S.blds = new Float32Array(blds);
  S.nb = S.blds.length / 10;
  S.water = new Uint8Array(water);
  S.names = names;
  if (S.meta.has_power) S.power = await getJSON("/api/power");
  try { S.bflags = new Uint8Array(await getBin("/api/bflags.bin")); } catch (e) { S.bflags = null; }   // older server
  try { S.bfront = new Float32Array(await getBin("/api/bfront.bin")); } catch (e) { S.bfront = null; }
  await loadLooks();
  await loadHistory();
  S.poiRole = new Map(Object.entries(S.meta.pois || {}).map(([k, p]) => [p.id, k]));
  if (S.meta.polys) {
    // real outlines: int32 n, int32 ptr[n+1], float32 xy (ptr kept with its header offset: entry i+1)
    const pb = await getBin("/api/polys.bin");
    const n = new Int32Array(pb, 0, 1)[0];
    S.polyPtr = new Int32Array(pb, 0, n + 2);
    S.polyXY = new Float32Array(pb, (n + 2) * 4);
  }
  S.maxTick = S.meta.ticks;
  S.A = newState(); S.B = newState();
  // which of the dead are something worse (from the run's `special` events)
  S.zkind = new Uint8Array(S.A.zl.length);
  await loadSpecials();
  $("county").textContent = S.meta.name;
  $("seed").textContent = `· seed ${S.meta.seed} · ${S.meta.population.toLocaleString()} people`;
  document.title = `${S.meta.name}, seed ${S.meta.seed}`;
  buildWater();
  if (S.meta.has_elev) {
    S.elev = new Float32Array(await getBin("/api/elev.bin"));
    buildShade();
    document.querySelector(".terrain-only").classList.remove("hidden");
  }
  if (!S.meta.polys) buildFields();   // invented fields only on invented maps
  buildGrid();
  buildLamps();
  setMode(localStorage.getItem("zs-mode") || "cinematic");
  const fa = Object.entries(S.meta.actions || {}).find(([, v]) => v === "fight");
  S.fightId = fa ? +fa[0] : -1;
  resize();
  fitView();
  bindInput();
  await ensureFrames(0);
  requestAnimationFrame(loop);
  loadStories();
  if (S.meta.live) startLive();
}

// ------------------------------------------------------------------ a run still going
// the timeline's length: where a live run means to stop, else where it stopped
function span() { return (S.meta && S.meta.live && S.meta.planned_ticks) || S.maxTick; }
async function loadSpecials() {
  try { for (const [z, k] of await getJSON("/api/specials")) if (z < S.zkind.length) S.zkind[z] = k; } catch (e) { /* older server */ }
}
function fmtSpeed(h) { return h < 1 / 60 ? `${Math.round(h * 3600)} s/s` : h < 1 ? `${Math.round(h * 60)} min/s` : `${+h.toFixed(1)} h/s`; }
function startLive() {
  $("live").classList.remove("hidden");
  $("livestate").classList.remove("hidden");
  S.rateHist = [[performance.now(), S.maxTick]];
  setTimeout(pollLive, 2000);
}
function goLive() {
  seek(Math.max(0, S.maxTick - 1 - LIVE_LAG));
  setPlaying(true);
}
async function pollLive() {
  let m;
  try { m = await getJSON("/api/meta"); } catch (e) { setTimeout(pollLive, 4000); return; }
  const old = S.maxTick;
  const now = performance.now();
  if (m.ticks > old || !m.live) {
    loadLooks();            // the newly dead: who they were (pawn.js)
    loadHistory();          // and what they left behind (history.js)
    // frames and events at the old edge were partial: load them again
    S.gen++;                // loads under way hold the old edge: used, not kept
    const d0 = dayOf(Math.max(0, old - 1));
    for (const d of [...S.days.keys()]) if (d >= d0) extendDay(d).catch(() => S.days.delete(d));
    for (const d of [...S.dayLoads.keys()]) if (d >= d0) S.dayLoads.delete(d);
    for (const b of [...S.evBlocks.keys()]) if ((b + 1) * EV_BLOCK > old) S.evBlocks.delete(b);
    S.lastPanelTick = -1e9;
    if (old <= 0) { S.A.t = -1; S.B.t = -1; }    // opened before the first hour was written
    loadSpecials();
  }
  S.meta = m;
  S.maxTick = m.ticks;
  S.rateHist.push([now, m.ticks]);
  while (S.rateHist.length > 2 && now - S.rateHist[0][0] > 60000) S.rateHist.shift();
  const [t0, k0] = S.rateHist[0];
  if (now - t0 > 3000) S.rate = ((m.ticks - k0) * dtMin()) / ((now - t0) / 1000);
  if (m.live) { setTimeout(pollLive, 2000); return; }
  // the run has finished: from here it's like any other
  $("live").classList.add("hidden");
  $("livestate").classList.add("hidden");
  if (m.has_power) { try { S.power = await getJSON("/api/power"); } catch (e) { /* drawn without */ } }
  loadStories();
}
function liveBadge() {
  const el = $("livestate");
  const behind = S.maxTick - 1 - S.tick;
  const arriving = S.rate > 0 ? ` · arriving at ${fmtSpeed(S.rate / 60)}` : "";
  if (!S.meta.running) {
    el.innerHTML = `<span class="muted">The run stopped writing at ${clockStr(S.maxTick - 1)} without finishing.</span>`;
  } else if (behind <= LIVE_LAG * 2) {
    el.innerHTML = `<span class="livedot">● LIVE</span>${S.capped ? ` · held to ${fmtSpeed(S.capped)}` : ""}${arriving}`;
  } else {
    const h = (behind * dtMin()) / 60;
    el.innerHTML = `The run is at ${clockStr(S.maxTick - 1)} · ${h < 48 ? `${h.toFixed(1)} h` : `${(h / 24).toFixed(1)} days`} behind${arriving}`;
  }
}
boot().catch((e) => { $("loading").textContent = "Could not load the run: " + e; console.error(e); });
