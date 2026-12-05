"use strict";
// zombiesim viewer: replays a run's hourly frames on a map, with a follow-cam
// side panel built from the event log. Everything comes from the local server.

const $ = (id) => document.getElementById(id);
const S = {
  meta: null, roads: null, blds: null, water: null, waterCanvas: null, names: [],
  view: { cx: 0, cy: 0, s: 0.02 }, W: 0, H: 0, dpr: 1,
  tick: 0, maxTick: 0, playing: false, speed: 1,
  days: new Map(), dayLoads: new Map(),
  A: null, B: null, need: -1, busy: false,
  followId: -1, person: null, followCam: true, trail: [],
  evBlocks: new Map(), evLoads: new Map(),
  showInf: false, showEv: true, showBld: false,
  base: null, baseKey: "", lastUi: 0, lastPanelTick: -1e9, hoverId: null,
};
const EV_BLOCK = 72;
const MARK_COLOR = {
  bitten: "#ff5a4a", death: "#9aa0a6", turned: "#d0473a", rose: "#d0473a", crash: "#ffd166",
  drowned: "#4ea8de", escaped: "#ffffff", lure: "#b5e48c", offroad: "#ffd166", breach: "#ff8c42",
  help: "#6cc48a", led_out: "#6cc48a", raid: "#c77dff", decoy: "#4cc9f0", harvest_start: "#ffd166",
  bunker: "#e9c46a", radio_help: "#e9c46a", isolate: "#bdb2ff", locked_away: "#bdb2ff",
  turned_back: "#ffd166", turned_back_cordon: "#ffd166", enclave: "#e9c46a", exiled: "#bdb2ff",
};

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

// ------------------------------------------------------------------ loading
async function getJSON(u) { const r = await fetch(u); if (!r.ok) throw new Error(u + " " + r.status); return r.json(); }
async function getBin(u) { const r = await fetch(u); if (!r.ok) throw new Error(u + " " + r.status); return r.arrayBuffer(); }

function loadDay(d) {
  if (S.days.has(d)) return Promise.resolve(S.days.get(d));
  if (S.dayLoads.has(d)) return S.dayLoads.get(d);
  const p = getBin(`/api/day/${d}`).then((buf) => {
    const a = new Int32Array(buf);
    let p = 0;
    const n = a[p++] || 0;
    const frames = [];
    for (let i = 0; i < n; i++) {
      const t = a[p++], nh = a[p++], nz = a[p++];
      const h = a.subarray(p, p + nh * 6); p += nh * 6;
      const z = a.subarray(p, p + nz * 5); p += nz * 5;
      frames.push({ t, h, z });
    }
    const day = { d, frames };
    S.days.set(d, day);
    S.dayLoads.delete(d);
    if (S.days.size > 8) {               // keep memory bounded
      for (const k of S.days.keys()) { if (Math.abs(k - d) > 3) { S.days.delete(k); break; } }
    }
    return day;
  });
  S.dayLoads.set(d, p);
  return p;
}

function newState() {
  const N = S.meta.population, M = S.meta.max_zombies;
  return {
    t: -1, hx: new Float32Array(N), hy: new Float32Array(N), ha: new Int8Array(N), hi: new Uint8Array(N), hl: new Uint8Array(N),
    zx: new Float32Array(M), zy: new Float32Array(M), zs: new Int8Array(M), zl: new Uint8Array(M),
  };
}
function resetState(s) { s.hl.fill(0); s.zl.fill(0); }
function copyState(dst, src) {
  dst.t = src.t;
  dst.hx.set(src.hx); dst.hy.set(src.hy); dst.ha.set(src.ha); dst.hi.set(src.hi); dst.hl.set(src.hl);
  dst.zx.set(src.zx); dst.zy.set(src.zy); dst.zs.set(src.zs); dst.zl.set(src.zl);
}
function applyFrame(s, fr) {
  const h = fr.h, z = fr.z;
  for (let k = 0; k < h.length; k += 6) {
    const id = h[k];
    s.hx[id] = h[k + 1]; s.hy[id] = h[k + 2]; s.ha[id] = h[k + 3]; s.hi[id] = h[k + 4]; s.hl[id] = h[k + 5];
  }
  for (let k = 0; k < z.length; k += 5) {
    const id = z[k];
    if (id >= s.zx.length) continue;
    s.zx[id] = z[k + 1]; s.zy[id] = z[k + 2]; s.zs[id] = z[k + 3]; s.zl[id] = z[k + 4];
  }
  s.t = fr.t;
}

// Build the state at frame tick ft (a multiple of snap) from scratch.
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

// Make A = frame at or before tick, B = the next frame.
async function ensureFrames(tick) {
  const fa = Math.min(Math.floor(tick / snap()) * snap(), lastFrameTick());
  if (S.A.t === fa && S.B.t >= fa) return;
  if (S.busy) { S.need = tick; return; }
  S.busy = true;
  try {
    if (S.B.t === fa && S.A.t === fa - snap()) {
      const tmp = S.A; S.A = S.B; S.B = tmp;          // step forward one frame
    } else if (S.A.t !== fa) {
      await buildAt(S.A, fa);
    }
    const fb = Math.min(fa + snap(), lastFrameTick());
    if (fb === fa) { copyState(S.B, S.A); }
    else if (dayOf(fb) === dayOf(fa)) {
      const day = await loadDay(dayOf(fb));
      const fr = day.frames.find((f) => f.t === fb);
      copyState(S.B, S.A);
      if (fr) applyFrame(S.B, fr); else S.B.t = fb;
    } else {
      await buildAt(S.B, fb);                         // first frame of the next day is a full snapshot
    }
    // read ahead
    loadDay(dayOf(fb) + 1).catch(() => {});
  } finally {
    S.busy = false;
    $("loading").classList.add("hidden");
  }
  if (S.need >= 0) { const n = S.need; S.need = -1; ensureFrames(n); }
}
const lastFrameTick = () => Math.floor(S.maxTick / snap()) * snap();

// ------------------------------------------------------------------ events
function evBlock(b) {
  if (S.evBlocks.has(b)) return S.evBlocks.get(b);
  if (!S.evLoads.has(b) && b >= 0 && b * EV_BLOCK <= S.maxTick) {
    S.evLoads.set(b, getJSON(`/api/events?t0=${b * EV_BLOCK}&t1=${b * EV_BLOCK + EV_BLOCK - 1}`).then((r) => {
      S.evBlocks.set(b, r); S.evLoads.delete(b); S.lastPanelTick = -1e9;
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
  S.W = c.clientWidth; S.H = c.clientHeight;
  c.width = Math.round(S.W * S.dpr); c.height = Math.round(S.H * S.dpr);
  const cv = $("curve");
  cv.width = Math.round(cv.clientWidth * S.dpr); cv.height = Math.round(cv.clientHeight * S.dpr);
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
  const x = wx(px), y = wy(py);
  S.view.s = Math.max(0.004, Math.min(8, S.view.s * f));
  S.view.cx = x - (px - S.W / 2) / S.view.s;
  S.view.cy = y + (py - S.H / 2) / S.view.s;
}

function buildWater() {
  const m = S.meta, nx = m.water_nx, ny = m.water_ny;
  const c = document.createElement("canvas");
  c.width = nx; c.height = ny;
  const g = c.getContext("2d");
  const img = g.createImageData(nx, ny);
  for (let iy = 0; iy < ny; iy++) {
    const row = (ny - 1 - iy) * nx;
    for (let ix = 0; ix < nx; ix++) {
      const v = S.water[iy * nx + ix];
      if (!v) continue;
      const o = (row + ix) * 4;
      if (v >= 2) { img.data[o] = 26; img.data[o + 1] = 52; img.data[o + 2] = 86; }
      else { img.data[o] = 44; img.data[o + 1] = 88; img.data[o + 2] = 128; }
      img.data[o + 3] = 255;
    }
  }
  g.putImageData(img, 0, 0);
  S.waterCanvas = c;
}

const ROAD_STYLE = {
  0: ["#9c8758", 2.4], 1: ["#7f7152", 1.7], 2: ["#3d4449", 0.9], 3: ["#343b40", 0.7], 4: ["#30363a", 0.6],
};
function drawBase() {
  const key = [S.view.cx, S.view.cy, S.view.s, S.W, S.H, S.showBld].join(",");
  if (key === S.baseKey && S.base) return;
  S.baseKey = key;
  if (!S.base) S.base = document.createElement("canvas");
  const c = S.base;
  c.width = Math.round(S.W * S.dpr); c.height = Math.round(S.H * S.dpr);
  const g = c.getContext("2d");
  g.setTransform(S.dpr, 0, 0, S.dpr, 0, 0);
  g.fillStyle = "#121613"; g.fillRect(0, 0, S.W, S.H);
  const m = S.meta;
  g.fillStyle = "#151a16"; g.fillRect(sx(0), sy(m.height), m.width * S.view.s, m.height * S.view.s);
  g.imageSmoothingEnabled = true;
  g.drawImage(S.waterCanvas, sx(0), sy(m.height), m.width * S.view.s, m.height * S.view.s);
  // towns as soft patches
  for (const t of m.towns) {
    g.fillStyle = "rgba(120,120,110,0.07)";
    g.beginPath(); g.arc(sx(t.x), sy(t.y), Math.max(2, t.r * S.view.s), 0, Math.PI * 2); g.fill();
  }
  // roads, minor first
  const R = S.roads, s = S.view.s;
  for (const cls of [4, 3, 2, 1, 0]) {
    if (cls === 3 && s < 0.03) continue;
    const [col, w] = ROAD_STYLE[cls];
    g.strokeStyle = col; g.lineWidth = Math.max(0.5, w * Math.min(1.6, Math.max(0.6, s * 40)));
    g.beginPath();
    for (let k = 0; k < R.length; k += 5) {
      const c0 = R[k + 4] % 10;
      if (c0 !== cls) continue;
      g.moveTo(sx(R[k]), sy(R[k + 1])); g.lineTo(sx(R[k + 2]), sy(R[k + 3]));
    }
    g.stroke();
  }
  // bridges
  g.strokeStyle = "#b9a77a"; g.lineWidth = 2.5;
  g.beginPath();
  for (let k = 0; k < R.length; k += 5) if (R[k + 4] >= 10) { g.moveTo(sx(R[k]), sy(R[k + 1])); g.lineTo(sx(R[k + 2]), sy(R[k + 3])); }
  g.stroke();
  // buildings when close enough (or asked for)
  if (S.showBld || s > 0.12) {
    const B = S.blds, r = Math.max(0.8, Math.min(3, s * 8));
    g.fillStyle = "#3a4239";
    g.beginPath();
    for (let k = 0; k < B.length; k += 3) {
      const x = sx(B[k]), y = sy(B[k + 1]);
      if (x < -5 || y < -5 || x > S.W + 5 || y > S.H + 5) continue;
      g.rect(x - r / 2, y - r / 2, r, r);
    }
    g.fill();
  }
  // places
  g.font = "12px system-ui, sans-serif"; g.textAlign = "center";
  for (const t of m.towns) {
    const big = !t.hamlet;
    if (!big && s < 0.02) continue;
    g.fillStyle = big ? "rgba(230,230,220,0.85)" : "rgba(200,200,190,0.6)";
    g.font = big ? "600 13px system-ui, sans-serif" : "11px system-ui, sans-serif";
    g.fillText(t.name, sx(t.x), sy(t.y) - Math.max(10, t.r * s) - 4);
  }
  g.font = "11px system-ui, sans-serif"; g.textAlign = "left";
  const label = { hospital: "Hospital", gunshop: "Gun shop", depot: "Food depot", sheriff: "Sheriff", island_cabin: "Island cabin",
    marina: "Marina", radio_station: "Radio station", main_pharmacy: "Pharmacy" };
  for (const [k, p] of Object.entries(m.pois)) {
    if (!label[k]) continue;
    if (s < 0.025 && !["hospital", "depot", "island_cabin"].includes(k)) continue;
    const x = sx(p.x), y = sy(p.y);
    g.fillStyle = "#e9c46a"; g.beginPath(); g.moveTo(x, y - 5); g.lineTo(x + 4, y); g.lineTo(x, y + 5); g.lineTo(x - 4, y); g.fill();
    g.fillStyle = "rgba(233,196,106,0.85)"; g.fillText(label[k], x + 7, y + 4);
  }
}

// ------------------------------------------------------------------ render
function frac() {
  if (S.B.t <= S.A.t) return 0;
  return Math.max(0, Math.min(1, (S.tick - S.A.t) / (S.B.t - S.A.t)));
}
function posH(i, f) {
  const A = S.A, B = S.B;
  const a = A.hl[i], b = B.hl[i];
  if (a && b) return [A.hx[i] + (B.hx[i] - A.hx[i]) * f, A.hy[i] + (B.hy[i] - A.hy[i]) * f];
  if (a && f < 0.5) return [A.hx[i], A.hy[i]];
  if (b && f >= 0.5) return [B.hx[i], B.hy[i]];
  return null;
}
function posZ(i, f) {
  const A = S.A, B = S.B;
  const a = A.zl[i], b = B.zl[i];
  if (a && b) return [A.zx[i] + (B.zx[i] - A.zx[i]) * f, A.zy[i] + (B.zy[i] - A.zy[i]) * f];
  if (a && f < 0.5) return [A.zx[i], A.zy[i]];
  if (b && f >= 0.5) return [B.zx[i], B.zy[i]];
  return null;
}

function render() {
  const c = $("map"), g = c.getContext("2d");
  drawBase();
  g.setTransform(1, 0, 0, 1, 0, 0);
  g.drawImage(S.base, 0, 0);
  g.setTransform(S.dpr, 0, 0, S.dpr, 0, 0);
  if (!S.A || S.A.t < 0) return;
  const f = frac(), s = S.view.s;
  const r = Math.max(1.1, Math.min(4, s * 30));
  const W = S.W, H = S.H;
  const A = S.A, B = S.B;
  // the dead
  g.fillStyle = "rgba(208,71,58,0.85)";
  g.beginPath();
  const M = A.zl.length;
  for (let i = 0; i < M; i++) {
    if (!A.zl[i] && !B.zl[i]) continue;
    const p = posZ(i, f); if (!p) continue;
    const x = sx(p[0]), y = sy(p[1]);
    if (x < -4 || y < -4 || x > W + 4 || y > H + 4) continue;
    g.rect(x - r / 2, y - r / 2, r, r);
  }
  g.fill();
  // the living (and, if asked, the bitten whose timers only the sim can see)
  const N = A.hl.length;
  const inf = [];
  g.fillStyle = "#5cb3ff";
  g.beginPath();
  for (let i = 0; i < N; i++) {
    if (!A.hl[i] && !B.hl[i]) continue;
    const p = posH(i, f); if (!p) continue;
    const x = sx(p[0]), y = sy(p[1]);
    if (x < -4 || y < -4 || x > W + 4 || y > H + 4) continue;
    if (S.showInf && (A.hi[i] || B.hi[i])) { inf.push(x, y); continue; }
    g.rect(x - r / 2, y - r / 2, r, r);
  }
  g.fill();
  if (inf.length) {
    g.fillStyle = "#ffa23a"; g.beginPath();
    for (let k = 0; k < inf.length; k += 2) g.rect(inf[k] - r / 2 - 0.5, inf[k + 1] - r / 2 - 0.5, r + 1, r + 1);
    g.fill();
  }
  // event ripples from the last few hours
  if (S.showEv) {
    const span = 36;
    const marks = eventsBetween(Math.max(0, S.tick - span), S.tick, "markers");
    for (const m of marks) {
      const age = (S.tick - m[0]) / span;
      if (age < 0 || age > 1) continue;
      const x = sx(m[2]), y = sy(m[3]);
      if (x < -30 || y < -30 || x > W + 30 || y > H + 30) continue;
      g.strokeStyle = MARK_COLOR[m[1]] || "#fff";
      g.globalAlpha = (1 - age) * 0.8;
      g.lineWidth = 1.2;
      g.beginPath(); g.arc(x, y, 3 + age * 16, 0, Math.PI * 2); g.stroke();
    }
    g.globalAlpha = 1;
  }
  // the followed person (or what they became)
  const fp = followedPos();
  if (fp) {
    const x = sx(fp[0]), y = sy(fp[1]);
    if (S.trail.length && S.playing) {
      g.strokeStyle = "rgba(255,255,255,0.35)"; g.lineWidth = 1.5; g.beginPath();
      S.trail.forEach((p, k) => { const tx = sx(p[0]), ty = sy(p[1]); k ? g.lineTo(tx, ty) : g.moveTo(tx, ty); });
      g.lineTo(x, y); g.stroke();
    }
    g.strokeStyle = fp[2] ? "#ff8a7a" : "#ffffff"; g.lineWidth = 2;
    g.beginPath(); g.arc(x, y, 9, 0, Math.PI * 2); g.stroke();
    g.fillStyle = "rgba(255,255,255,0.9)"; g.font = "600 12px system-ui, sans-serif"; g.textAlign = "left";
    g.fillText(S.person ? S.person.name + (fp[2] ? " (dead)" : "") : "", x + 13, y - 8);
  }
}

// Where is the followed person now? Returns [x, y, isZombie] or null.
function followedPos() {
  const id = S.followId;
  if (id < 0 || !S.A || S.A.t < 0) return null;
  const f = frac();
  const p = posH(id, f);
  if (p) return [p[0], p[1], false];
  const z = S.person && S.person.zombie;
  if (z !== null && z !== undefined && z >= 0) {
    const q = posZ(z, f);
    if (q) return [q[0], q[1], true];
  }
  return S.lastPos || null;
}

// ------------------------------------------------------------------ main loop
let lastTs = 0;
function loop(ts) {
  const dt = Math.min(0.1, (ts - lastTs) / 1000 || 0);
  lastTs = ts;
  if (S.playing && !S.busy && S.A && S.A.t >= 0) {
    S.tick = Math.min(S.maxTick, S.tick + S.speed * (60 / dtMin()) * dt);
    if (S.tick >= S.maxTick) setPlaying(false);
  }
  ensureFrames(S.tick);
  const fp = followedPos();
  if (fp) {
    S.lastPos = fp;
    if (S.followCam) {
      S.view.cx += (fp[0] - S.view.cx) * 0.15;
      S.view.cy += (fp[1] - S.view.cy) * 0.15;
    }
    const last = S.trail[S.trail.length - 1];
    if (!last || Math.hypot(last[0] - fp[0], last[1] - fp[1]) > 40) { S.trail.push([fp[0], fp[1]]); if (S.trail.length > 400) S.trail.shift(); }
  }
  render();
  if (ts - S.lastUi > 120) { S.lastUi = ts; updateUi(); }
  requestAnimationFrame(loop);
}

function setPlaying(p) { S.playing = p; $("play").textContent = p ? "Pause" : "Play"; }
function seek(t) {
  S.tick = Math.max(0, Math.min(S.maxTick, t));
  S.trail = [];
  ensureFrames(S.tick);
}

// ------------------------------------------------------------------ panel: header, curve
function updateUi() {
  $("clock").textContent = clockStr(S.tick);
  $("slider").value = Math.round((S.tick / S.maxTick) * 1000);
  if (S.A && S.A.t >= 0) {
    let liv = 0, inf = 0, dead = 0;
    const A = S.A;
    for (let i = 0; i < A.hl.length; i++) if (A.hl[i]) { if (A.hi[i]) inf++; else liv++; }
    for (let i = 0; i < A.zl.length; i++) if (A.zl[i]) dead++;
    $("n-living").textContent = liv.toLocaleString();
    $("n-dead").textContent = dead.toLocaleString();
    $("n-inf").textContent = inf.toLocaleString();
  }
  drawCurve();
  if (Math.abs(S.tick - S.lastPanelTick) >= 6) {
    S.lastPanelTick = S.tick;
    updatePersonNow();
    if ($("tab-events").classList.contains("on")) renderEvents();
  }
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
  const zmax = Math.max(1, ...cur.map((r) => r.zombies));
  const X = (t) => (t / S.maxTick) * W;
  const line = (key, col, max) => {
    g.strokeStyle = col; g.lineWidth = 1.5 * S.dpr; g.beginPath();
    g.moveTo(0, H - (key === "living" ? pop : 0) / max * (H - 2));
    for (const r of cur) g.lineTo(X(r.tick), H - (r[key] / max) * (H - 2));
    g.stroke();
  };
  // utilities and power
  g.fillStyle = "rgba(233,196,106,0.5)";
  for (const d of [S.meta.power_fail_day, S.meta.water_fail_day]) {
    if (d == null) continue;
    g.fillRect(X(d * S.meta.ticks_per_day), 0, S.dpr, H);
  }
  line("living", "#5cb3ff", pop);
  line("zombies", "#d0473a", Math.max(zmax, pop * 0.5));
  g.fillStyle = "#ffffff";
  g.fillRect(X(S.tick) - S.dpr / 2, 0, S.dpr, H);
}

// ------------------------------------------------------------------ stories
async function loadStories() {
  try {
    const top = await getJSON("/api/top");
    const el = $("tab-stories");
    el.innerHTML = "";
    const intro = document.createElement("div");
    intro.className = "pad muted";
    intro.textContent = "Lives the story miner ranked highest. Click one to follow them.";
    el.appendChild(intro);
    for (const r of top) {
      const d = document.createElement("div");
      d.className = "story";
      const alive = r.fate === "alive" || r.fate.startsWith("escaped");
      const ch = Object.entries(r.changes || {}).map(([k, v]) => `<span class="chip warm">${k} ${Math.round(v[0])}→${Math.round(v[1])}</span>`).join("");
      const mo = (r.moments || []).slice(0, 5).map(([k]) => `<span class="chip">${k.replace(/_/g, " ")}</span>`).join("");
      d.innerHTML = `<div class="nm">${esc(r.name)} <span class="muted">${r.age}, ${esc(r.job)}</span></div>
        <div class="sub"><span class="${alive ? "fate-alive" : "fate-dead"}">${esc(r.fate)}</span> after ${r.days.toFixed(1)} days
        · ${r.kills} kills${r.saves ? ` · saved ${r.saves}` : ""}</div><div class="chips">${ch}${mo}</div>`;
      d.onclick = () => follow(r.id, true);
      el.appendChild(d);
    }
  } catch (e) {
    $("tab-stories").innerHTML = `<div class="pad muted">Could not mine stories: ${esc(String(e))}</div>`;
  }
}

// ------------------------------------------------------------------ person
async function follow(id, jumpToStart) {
  S.followId = id;
  S.trail = [];
  S.followCam = true;
  showTab("person");
  $("tab-person").innerHTML = `<div class="pad muted">Loading…</div>`;
  const p = await getJSON(`/api/person/${id}`);
  if (S.followId !== id) return;
  S.person = p;
  if (jumpToStart && p.timeline.length) {
    // start an hour before their first moment that matters
    const first = p.timeline.find((e) => !["aware", "learn"].includes(e.k)) || p.timeline[0];
    seek(Math.max(0, first.t - 12));
  }
  if (S.view.s < 0.06) S.view.s = 0.08;
  renderPerson();
}

function renderPerson() {
  const p = S.person;
  if (!p) return;
  const L = p.life || {};
  const fate = L.alive ? "Alive at the end" : L.escaped ? "Got out of the county" : (L.death ? cap(L.death) : "");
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
      <div class="btns"><button id="cam" class="${S.followCam ? "on" : ""}">Follow cam</button><button id="unfollow">Stop following</button>${p.home_xy ? `<button id="gohome">Show home</button>` : ""}</div>
    </div>
    <div class="sec" id="now"></div>
    <div class="sec"><h3>Stats (start → end)</h3>${statRows}<div class="chips" style="margin-top:8px">${traits}</div></div>
    <div class="sec" id="trust"></div>
    <div class="sec"><h3>Life</h3></div>
    <div class="tl" id="timeline"></div>`;
  $("cam").onclick = () => { S.followCam = !S.followCam; $("cam").classList.toggle("on", S.followCam); };
  $("unfollow").onclick = () => { S.followId = -1; S.person = null; S.lastPos = null; $("tab-person").innerHTML = `<div class="pad muted">Not following anyone.</div>`; };
  if (p.home_xy) $("gohome").onclick = () => { S.followCam = false; $("cam").classList.remove("on"); S.view.cx = p.home_xy[0]; S.view.cy = p.home_xy[1]; };
  $("tab-person").scrollTop = 0;
  const tl = $("timeline");
  const frag = document.createDocumentFragment();
  p.timeline.slice(0, 3000).forEach((e, k) => {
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

function updatePersonNow() {
  const p = S.person;
  if (!p || !$("now")) return;
  const t = S.tick;
  // what they are doing (from the frames) and the last decision they made
  let doing = "";
  if (S.A && S.A.t >= 0) {
    const id = p.id;
    if (S.A.hl[id]) doing = (S.meta.actions[S.A.ha[id]] || "").replace(/_/g, " ");
    else if (p.zombie != null && S.A.zl[p.zombie]) doing = "walking with the dead";
    else if (p.life && !p.life.alive && t >= p.life.end_tick) doing = p.life.escaped ? "gone from the county" : "dead";
    else if (!S.A.hl[id]) doing = "not yet in the story";
  }
  let dec = null;
  for (const d of p.decisions) { if (d.t <= t) dec = d; else break; }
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
  // trust in others, as of now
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
  // timeline: dim the future, mark the present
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
  const n = (x, one, many) => `${x} ${x === 1 ? one : many}`;
  if (close) out.push(`<b>${n(close, "of the dead", "of the dead")}</b> right here`);
  if (deadIn && !close) out.push(`${n(deadIn, "of the dead", "of the dead")} inside the building`);
  if (pressure) out.push(`${n(pressure, "of the dead", "of the dead")} pushing on the walls`);
  if (near) out.push(`${near} within about 350 m`);
  else if (far) out.push(`${far} within about a kilometer`);
  if (!close && !near && !far && !pressure && !deadIn) out.push("none of the dead nearby");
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
  if (knowsSound) out.push("knows the dead follow sound");
  if (bitten) out.push("<b>knows they have been bitten</b>");
  if (car) out.push("has a car at hand");
  return out.filter(Boolean);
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
  document.querySelectorAll("#tabs button").forEach((b) => b.classList.toggle("on", b.dataset.tab === name));
  document.querySelectorAll(".tab").forEach((t) => t.classList.toggle("on", t.id === "tab-" + name));
  if (name === "events") renderEvents();
}

function pick(px, py, maxd) {
  if (!S.A || S.A.t < 0) return null;
  const f = frac();
  let best = null, bd = maxd * maxd;
  for (let i = 0; i < S.A.hl.length; i++) {
    if (!S.A.hl[i] && !S.B.hl[i]) continue;
    const p = posH(i, f); if (!p) continue;
    const dx = sx(p[0]) - px, dy = sy(p[1]) - py, d = dx * dx + dy * dy;
    if (d < bd) { bd = d; best = { kind: "h", id: i }; }
  }
  for (let i = 0; i < S.A.zl.length; i++) {
    if (!S.A.zl[i] && !S.B.zl[i]) continue;
    const p = posZ(i, f); if (!p) continue;
    const dx = sx(p[0]) - px, dy = sy(p[1]) - py, d = dx * dx + dy * dy;
    if (d < bd * 0.6) { bd = d; best = { kind: "z", id: i }; }
  }
  return best;
}

function bindInput() {
  const c = $("map");
  let drag = null, moved = false;
  c.addEventListener("mousedown", (e) => { drag = { x: e.clientX, y: e.clientY, cx: S.view.cx, cy: S.view.cy }; moved = false; c.classList.add("dragging"); });
  window.addEventListener("mouseup", async (e) => {
    c.classList.remove("dragging");
    if (drag && !moved) {
      const r = c.getBoundingClientRect();
      const hit = pick(e.clientX - r.left, e.clientY - r.top, 8);
      if (hit && hit.kind === "h") follow(hit.id, false);
      else if (hit && hit.kind === "z") {
        const z = await getJSON(`/api/zombie/${hit.id}`);
        if (z.person != null) follow(z.person, false);
      }
    }
    drag = null;
  });
  window.addEventListener("mousemove", (e) => {
    const r = c.getBoundingClientRect();
    if (drag) {
      const dx = e.clientX - drag.x, dy = e.clientY - drag.y;
      if (Math.abs(dx) + Math.abs(dy) > 3) { moved = true; S.followCam = false; const b = $("cam"); if (b) b.classList.remove("on"); }
      S.view.cx = drag.cx - dx / S.view.s;
      S.view.cy = drag.cy + dy / S.view.s;
      return;
    }
    const px = e.clientX - r.left, py = e.clientY - r.top;
    const hv = $("hover");
    if (px < 0 || py < 0 || px > r.width || py > r.height || S.view.s < 0.05) { hv.classList.add("hidden"); return; }
    const hit = pick(px, py, 6);
    if (!hit) { hv.classList.add("hidden"); return; }
    hv.classList.remove("hidden");
    hv.style.left = px + "px"; hv.style.top = py + "px";
    if (hit.kind === "h") {
      const act = (S.meta.actions[S.A.ha[hit.id]] || "").replace(/_/g, " ");
      hv.textContent = `${S.names[hit.id] || "#" + hit.id} · ${act}${S.showInf && S.A.hi[hit.id] ? " · bitten" : ""}`;
    } else hv.textContent = "one of the dead (click to see who)";
  });
  c.addEventListener("wheel", (e) => {
    e.preventDefault();
    const r = c.getBoundingClientRect();
    zoomAt(e.clientX - r.left, e.clientY - r.top, Math.exp(-e.deltaY * 0.0015));
  }, { passive: false });
  $("zoom-in").onclick = () => zoomAt(S.W / 2, S.H / 2, 1.6);
  $("zoom-out").onclick = () => zoomAt(S.W / 2, S.H / 2, 1 / 1.6);
  $("zoom-fit").onclick = () => { S.followCam = false; fitView(); };
  $("play").onclick = () => setPlaying(!S.playing);
  $("speed").onchange = (e) => { S.speed = +e.target.value; };
  $("back-hour").onclick = () => seek(S.tick - 12);
  $("fwd-hour").onclick = () => seek(S.tick + 12);
  $("back-day").onclick = () => seek(S.tick - 288);
  $("fwd-day").onclick = () => seek(S.tick + 288);
  $("slider").oninput = (e) => seek((+e.target.value / 1000) * S.maxTick);
  $("curve").onclick = (e) => { const r = e.target.getBoundingClientRect(); seek(((e.clientX - r.left) / r.width) * S.maxTick); };
  $("t-inf").onchange = (e) => { S.showInf = e.target.checked; $("legend-inf").classList.toggle("hidden", !S.showInf); };
  $("t-events").onchange = (e) => { S.showEv = e.target.checked; };
  $("t-bld").onchange = (e) => { S.showBld = e.target.checked; S.baseKey = ""; };
  document.querySelectorAll("#tabs button").forEach((b) => { b.onclick = () => showTab(b.dataset.tab); });
  window.addEventListener("keydown", (e) => {
    if (e.target.tagName === "INPUT" && e.target.type !== "range" && e.target.type !== "checkbox") return;
    if (e.code === "Space") { e.preventDefault(); setPlaying(!S.playing); }
    else if (e.code === "ArrowRight") seek(S.tick + (e.shiftKey ? 288 : 12));
    else if (e.code === "ArrowLeft") seek(S.tick - (e.shiftKey ? 288 : 12));
  });
  window.addEventListener("resize", resize);
  // search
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
  S.water = new Uint8Array(water);
  S.names = names;
  S.maxTick = S.meta.ticks;
  S.A = newState(); S.B = newState();
  $("county").textContent = S.meta.name;
  $("seed").textContent = `· seed ${S.meta.seed} · ${S.meta.population.toLocaleString()} people`;
  document.title = `${S.meta.name}, seed ${S.meta.seed}`;
  buildWater();
  resize();
  fitView();
  bindInput();
  await ensureFrames(0);
  requestAnimationFrame(loop);
  loadStories();
}
boot().catch((e) => { $("loading").textContent = "Could not load the run: " + e; console.error(e); });
