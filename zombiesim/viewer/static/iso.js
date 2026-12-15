"use strict";
// The isometric close-up. Zoomed out, the map is flat and top-down (app.js). Zoomed in past
// TILT_S0 pixels a metre, the view tilts: the ground turns 45 degrees and is squashed to half its
// height, buildings stand up by their floors, and the living and the dead are small upright figures.
//
// The tilt of the ground is an affine map of the flat screen, so everything drawn on the ground
// (roads, water, rings, ripples) is drawn exactly as when flat, through a canvas transform
// (groundT). Only what stands up (buildings, figures, tracers from a roof) and text is projected
// point by point (P). With no tilt the transform is the identity: the flat map is unchanged.

const TILT_S0 = 1.5, TILT_S1 = 3.0;   // px per metre: the tilt starts, and is full
const FLOOR_M = 3.2;                  // a storey, as the sight lines count it (sight.py)
const BODY_M = 1.75;
const HEADING0 = Math.PI / 4;         // the usual view: turned 45 degrees, looking from the south-west
// walls are lit from the north-west, as the hill shading is: brighter the more a wall faces it
const wallTone = (nx, ny) => 0.67 + 0.13 * (ny - nx) / Math.SQRT2;

// ------------------------------------------------------------------ the projection
function tiltTarget(s) {
  if (S.tiltMode === "flat") return 0;
  const lo = S.tiltMode === "early" ? 0.35 : TILT_S0, hi = S.tiltMode === "early" ? 0.7 : TILT_S1;
  const t = Math.max(0, Math.min(1, (Math.log(s) - Math.log(lo)) / (Math.log(hi) - Math.log(lo))));
  return t * t * (3 - 2 * t);
}
// move the tilt toward where the zoom wants it (a short ease, so a button press doesn't jump),
// and the heading toward where Q/E sent it; returns whether either changed
function updateTilt(dt) {
  const tgt = tiltTarget(S.view.s);
  let changed = false;
  if (S.k !== tgt) {
    S.k = Math.abs(tgt - S.k) < 0.004 ? tgt : S.k + (tgt - S.k) * Math.min(1, dt / 0.12);
    changed = true;
  }
  if (S.heading !== S.headTarget) {
    const d = S.headTarget - S.heading;
    S.heading = Math.abs(d) < 0.002 ? S.headTarget : S.heading + d * Math.min(1, dt / 0.12);
    changed = true;
  }
  // keep the heading within half a turn of the usual view, so a tilt never spins far; only
  // when fully tilted or flat, where a whole turn either way looks the same
  if (S.heading === S.headTarget && (S.k === 1 || S.k === 0) && Math.abs(S.heading - HEADING0) > Math.PI) {
    const turns = Math.round((S.heading - HEADING0) / (2 * Math.PI));
    S.heading -= turns * 2 * Math.PI; S.headTarget = S.heading;
  }
  computeT();
  if (changed) updateCompass();
  return changed;
}
// turn the view (tilted only): by a step, or straight to a heading
function turnView(step, to) {
  if (S.k <= 0) return;
  S.headTarget = to != null ? to : Math.round((S.headTarget + step) / (Math.PI / 4)) * (Math.PI / 4);
}
// the compass: which way north is on screen; shown only while tilted
function updateCompass() {
  const b = $("compass");
  if (!b) return;
  b.classList.toggle("hidden", S.k <= 0);
  const T = S.T;
  b.firstChild.style.transform = `rotate(${Math.atan2(-T.c, T.d)}rad)`;
}
// the ground's map: screen = centre + M (flat - centre), M = [[a, c], [b, d]]
function computeT() {
  const k = S.k, th = k * S.heading, q = 1 - 0.5 * k;
  const co = k ? Math.cos(th) : 1, si = k ? Math.sin(th) : 0;
  const T = S.T;
  T.a = co; T.c = si; T.b = -q * si; T.d = q * co; T.det = T.a * T.d - T.b * T.c;
  // the part of the flat map the tilted screen shows
  if (!k) { S.fx0 = 0; S.fy0 = 0; S.fx1 = S.W; S.fy1 = S.H; return; }
  let x0 = 1e9, y0 = 1e9, x1 = -1e9, y1 = -1e9;
  // the screen and a little beyond it, more below, for what stands up from just off its bottom
  for (const [X, Y] of [[-40, -40], [S.W + 40, -40], [-40, S.H + 120], [S.W + 40, S.H + 120]]) {
    const [u, v] = invM(X - S.W / 2, Y - S.H / 2);
    x0 = Math.min(x0, u); y0 = Math.min(y0, v); x1 = Math.max(x1, u); y1 = Math.max(y1, v);
  }
  S.fx0 = Math.floor(S.W / 2 + x0); S.fy0 = Math.floor(S.H / 2 + y0);
  S.fx1 = Math.ceil(S.W / 2 + x1); S.fy1 = Math.ceil(S.H / 2 + y1);
}
function invM(u, v) {
  const T = S.T;
  return [(T.d * u - T.c * v) / T.det, (-T.b * u + T.a * v) / T.det];
}
// world metres (and height z) -> screen pixels
function P(x, y, z) {
  const T = S.T, s = S.view.s;
  const u = (x - S.view.cx) * s, v = -(y - S.view.cy) * s;
  return [S.W / 2 + T.a * u + T.c * v, S.H / 2 + T.b * u + T.d * v - (z || 0) * S.k * s];
}
// a screen point -> the world point on the ground under it
function toWorld(X, Y) {
  const [u, v] = invM(X - S.W / 2, Y - S.H / 2);
  return [S.view.cx + u / S.view.s, S.view.cy - v / S.view.s];
}
// is a flat-screen point (sx, sy) within the part of the map on screen
function inV(x, y, m) { return x >= S.fx0 - m && y >= S.fy0 - m && x <= S.fx1 + m && y <= S.fy1 + m; }
// draw on the ground: flat-screen coordinates, tilted
function groundT(g) {
  const T = S.T, dp = S.dpr, W2 = S.W / 2, H2 = S.H / 2;
  g.setTransform(dp * T.a, dp * T.b, dp * T.c, dp * T.d, dp * (W2 - T.a * W2 - T.c * H2), dp * (H2 - T.b * W2 - T.d * H2));
}
// text upright on the screen, at a world point
function screenText(g, text, x, y, z, dx, dy) {
  const [X, Y] = P(x, y, z);
  g.save();
  g.setTransform(S.dpr, 0, 0, S.dpr, 0, 0);
  g.fillText(text, X + (dx || 0), Y + (dy || 0));
  g.restore();
}
function cycleTilt() {
  S.tiltMode = { auto: "early", early: "flat", flat: "auto" }[S.tiltMode];
  const b = $("tilt");
  b.textContent = { auto: "3D", early: "3D+", flat: "2D" }[S.tiltMode];
  b.title = { auto: "Close in, the view tilts and buildings stand up (click: tilt sooner)",
    early: "The view tilts sooner, from town scale (click: never tilt)",
    flat: "Always top-down (click: tilt when close in)" }[S.tiltMode];
  b.classList.toggle("on", S.tiltMode !== "flat");
}

// ------------------------------------------------------------------ the tilted frame
function renderTilted() {
  S.pick3d = []; S.pickInside = [];
  const c = $("map"), g = c.getContext("2d");
  drawBase();
  g.setTransform(1, 0, 0, 1, 0, 0);
  g.fillStyle = "#101310"; g.fillRect(0, 0, c.width, c.height);
  groundT(g);
  g.imageSmoothingEnabled = true;
  g.drawImage(S.base, S.fx0, S.fy0, S.fx1 - S.fx0, S.fy1 - S.fy0);
  if (!S.A || S.A.t < 0) return;
  const f = frac();
  motionFrame(f);
  const dark = S.showNight ? darkness(S.tick) : 0;
  const ps = powerState(S.tick);
  const lit = ps ? ps.b : powerOn(S.tick);
  if (dark > 0) {
    g.setTransform(S.dpr, 0, 0, S.dpr, 0, 0);
    g.fillStyle = `rgba(4,8,24,${0.38 * dark})`;
    g.fillRect(0, 0, S.W, S.H);
    groundT(g);
  }
  if (S.showSound) drawSounds(g);
  if (S.showEv) drawRipples(g);
  drawSelection(g);
  drawFollow(g, f);
  g.setTransform(S.dpr, 0, 0, S.dpr, 0, 0);
  drawScene3D(g, f, dark, lit);
  drawFollowOnTop(g, f);
  if (S.showEv) drawTracers3D(g);
  const names = drawPlaceLabels(g, (x, y) => P(x, y, 0));
  if (S.showCap) drawCaptions(g, names);
}

// ------------------------------------------------------------------ buildings
const ROOF = { res: [75, 93, 82], other: [90, 79, 107], inst: [107, 85, 80] };
function bGroup(t) { return B_RES.has(t) ? "res" : B_INST.has(t) ? "inst" : "other"; }
function bHeight(i) {
  const t = S.blds[i * 10 + 2];
  if (t === 22) return 0;                      // a bunker: underground
  if (t === 23 || t === 24) return 2.6;        // a shed, a dock
  return Math.max(1, S.blds[i * 10 + 3]) * FLOOR_M + 1.0;
}
// a building's outline in metres, counter-clockwise (y up); cached
function footprint(i) {
  if (!S.fpCache) S.fpCache = new Array(S.nb);
  let pts = S.fpCache[i];
  if (pts) return pts;
  if (S.polyPtr) {
    const p0 = S.polyPtr[i + 1], p1 = S.polyPtr[i + 2], Q = S.polyXY;
    pts = [];
    for (let p = p0; p < p1; p++) pts.push([Q[p * 2], Q[p * 2 + 1]]);
    if (pts.length > 2 && pts[0][0] === pts[pts.length - 1][0] && pts[0][1] === pts[pts.length - 1][1]) pts.pop();
  } else {
    const B = S.blds, x = B[i * 10], y = B[i * 10 + 1], w = B[i * 10 + 7] / 2, h = B[i * 10 + 8] / 2, a = B[i * 10 + 6];
    const co = Math.cos(a), si = Math.sin(a);
    pts = [[-w, -h], [w, -h], [w, h], [-w, h]].map(([u, v]) => [x + u * co - v * si, y + u * si + v * co]);
  }
  let area = 0;
  for (let k = 0; k < pts.length; k++) { const p = pts[k], q = pts[(k + 1) % pts.length]; area += p[0] * q[1] - q[0] * p[1]; }
  if (area < 0) pts.reverse();
  S.fpCache[i] = pts;
  return pts;
}
function rgb(c, mul, dark, alpha) {
  const n = 0.38 * dark, f = mul * (1 - n);
  const r = Math.round(c[0] * f + 4 * n), g = Math.round(c[1] * f + 8 * n), b = Math.round(c[2] * f + 24 * n);
  return alpha == null ? `rgb(${r},${g},${b})` : `rgba(${r},${g},${b},${alpha})`;
}
function poly(g, pts) {
  g.beginPath();
  g.moveTo(pts[0][0], pts[0][1]);
  for (let k = 1; k < pts.length; k++) g.lineTo(pts[k][0], pts[k][1]);
  g.closePath();
}
// the buildings in view and everyone outdoors, far to near, so what's in front hides what's behind
function drawScene3D(g, f, dark, lit) {
  const A = S.A, B = S.B, s = S.view.s, Bl = S.blds;
  const items = [];
  const pickList = [];
  const showB = s > 0.06;
  const fid = S.followId >= 0 && S.hasB ? (f < 0.5 ? A : B).hb[S.followId] : -1;
  if (showB) {
    for (let i = 0; i < S.nb; i++) {
      const t = Bl[i * 10 + 2];
      if (B_HIDDEN.has(t)) continue;
      const fx = sx(Bl[i * 10]), fy = sy(Bl[i * 10 + 1]);
      if (!inV(fx, fy, Math.max(Bl[i * 10 + 7], Bl[i * 10 + 8]) * s)) continue;
      const pts = footprint(i);
      let d = -1e9;
      for (const p of pts) { const q = P(p[0], p[1], 0); if (q[1] > d) d = q[1]; }
      items.push([d, 0, i]);
      // Cosmetic shade trees, set behind houses. Stable placement while panning or replaying.
      if (s > .8 && B_RES.has(t) && hsh(i, 50) < .52) {
        const ang = Bl[i * 10 + 6], off = Bl[i * 10 + 8] / 2 + 4, side = (hsh(i, 51) - .5) * 12;
        const x = Bl[i * 10] - Math.sin(ang) * off + Math.cos(ang) * side;
        const y = Bl[i * 10 + 1] + Math.cos(ang) * off + Math.sin(ang) * side;
        const m = S.meta, cell = Math.floor(y / m.water_cell) * m.water_nx + Math.floor(x / m.water_cell);
        if (x > 0 && y > 0 && x < m.width && y < m.height && !S.water[cell]) items.push([P(x, y, 0)[1], 4, i, x, y]);
      }
    }
  }
  // figures
  const N = A.hl.length, M = A.zl.length, zk = S.zkind;
  for (let i = 0; i < N; i++) {
    if (!A.hl[i] && !B.hl[i]) continue;
    if (!hOut(i, f)) continue;
    const p = posH(i, f); if (!p) continue;
    if (!inV(sx(p[0]), sy(p[1]), 10)) continue;
    const q = P(p[0], p[1], 0);
    items.push([q[1], 1, i, p[0], p[1]]);
  }
  for (let i = 0; i < M; i++) {
    if (!A.zl[i] && !B.zl[i]) continue;
    if (!zOut(i, f)) continue;
    const p = posZ(i, f); if (!p) continue;
    if (!inV(sx(p[0]), sy(p[1]), 10)) continue;
    const q = P(p[0], p[1], 0);
    items.push([q[1], 2, i, p[0], p[1]]);
  }
  if (s > .7) for (const [t, x, y, until] of S.meta.abandoned || []) {
    if (t > A.t) break;
    if ((until === null || A.t < until) && inV(sx(x), sy(y), 8 * s)) items.push([P(x, y, 0)[1], 3, -1, x, y]);
  }
  items.sort((a, b) => a[0] - b[0]);
  const seenCar = new Set();
  for (const it of items) {
    if (it[1] === 4) {
      const [, , id, x, y] = it, [u, v] = P(x, y, 0), [cx, cy] = P(x, y, 3.8);
      const r = (1.6 + hsh(id, 53) * 1.2) * s;
      g.fillStyle = "#090f1266"; g.beginPath(); g.ellipse(u, v, r, r * .55, 0, 0, 2 * Math.PI); g.fill();
      g.strokeStyle = "#4d4235"; g.lineWidth = Math.max(1, s * .34);
      g.beginPath(); g.moveTo(u, v); g.lineTo(cx, cy); g.stroke();
      for (let j = 0; j < 3; j++) {
        g.fillStyle = rgb([57, 81 + 12 * hsh(id, 54), 53], .63 + .22 * j, dark);
        g.beginPath(); g.arc(cx - j * r * .13, cy - j * r * .19, r * (1 - j * .19), 0, 2 * Math.PI); g.fill();
      }
    } else if (it[1] === 3) {
      drawCar3D(g, -1, it[3], it[4], f, dark);
    } else if (it[1] === 0) {
      const i = it[2];
      const cut = i === S.selB || i === fid;
      const pk = drawBuilding3D(g, i, dark, lit, cut, f);
      if (pk) pickList.push(pk);
    } else if (it[1] === 1) {
      const i = it[2], st = f < 0.5 ? A : B;
      if (S.hasB && st.hcar[i]) {
        const key = Math.round(it[3] / 3) * 100000 + Math.round(it[4] / 3);
        if (seenCar.has(key)) continue;
        seenCar.add(key);
        const pk = drawCar3D(g, i, it[3], it[4], f, dark);
        pickList.push(pk);
        continue;
      }
      const col = S.showInf && (A.hi[i] || B.hi[i]) ? INF_COL : "#5cb3ff";
      pickList.push(drawFigure(g, it[3], it[4], "h", i, col, f));
    } else {
      const i = it[2];
      const kind = zk ? zk[i] : 0;
      pickList.push(drawFigure(g, it[3], it[4], "z", i, null, f, kind, A.zcr[i]));
    }
  }
  S.pick3d = pickList;
}

function drawBuilding3D(g, i, dark, lit, cut, f) {
  const A = S.A, Bl = S.blds, s = S.view.s;
  const t = Bl[i * 10 + 2], floors = Math.max(1, Bl[i * 10 + 3]);
  const pts = footprint(i);
  if (pts.length < 3) return null;
  const hFull = bHeight(i);
  const h = cut ? Math.min(hFull, 1.1) : hFull;
  const ground = pts.map((p) => P(p[0], p[1], 0));
  const roof = pts.map((p) => P(p[0], p[1], h));
  const occ = S.hasB ? A.bocc[i] : 0, pr = S.hasB ? A.bpress[i] : 0, zin = S.hasB ? A.bzin[i] : 0, br = S.hasB ? A.bbr[i] : 0;
  const binf = bittenIn(), inf = binf ? binf[i] : 0;
  const base = ROOF[bGroup(t)].map((v, j) => v + Math.round((hsh(i, 13) - 0.5) * 23 + (hsh(i, j) - 0.5) * 9));
  const start = Bl[i * 10 + 4];
  const boarded = S.hasB && start > 0 && A.bhp[i] > start;
  const damaged = br || S.hasB && start > 0 && start < 1e8 && A.bhp[i] < 0.45 * start;
  // the dead pressing on it: a red glow around its foot
  if (pr) {
    poly(g, ground);
    g.strokeStyle = pressCol(Math.min(0.9, 0.3 + pr / 60));
    g.lineWidth = Math.min(8, 1.5 + Math.sqrt(pr) / 1.5);
    g.stroke();
  }
  const T = S.T, walls = [];
  const lights = dark > 0 && occ;
  const powered = typeof lit === "boolean" ? lit : !!lit[i];
  for (let k = 0; k < pts.length; k++) {
    const k2 = (k + 1) % pts.length;
    const ex = pts[k2][0] - pts[k][0], ey = pts[k2][1] - pts[k][1];
    const len = Math.hypot(ex, ey);
    if (len < 0.01) continue;
    const nx = ey / len, ny = -ex / len;                       // outward, for a counter-clockwise outline
    const scy = T.b * nx - T.d * ny;                           // where the wall faces, on screen
    if (scy <= 0) continue;                                    // away from us
    const tone = wallTone(nx, ny);
    const quad = [ground[k], ground[k2], roof[k2], roof[k]];
    poly(g, quad);
    g.fillStyle = rgb(base, tone, dark);
    g.fill();
    walls.push(quad);
    // lit windows, a row on each floor, where people are inside after dark
    if ((lights || s > 1.4) && !cut && len * s > 6) {
      const n = Math.max(1, Math.floor(len / 4));
      const wsz = Math.max(1.2, 0.9 * s * S.k);
      g.fillStyle = !lights ? "rgba(9,22,28,0.52)" : powered ? `rgba(255,214,140,${0.75 * dark})` : `rgba(255,190,110,${0.35 * dark})`;
      for (let fl = 0; fl < floors; fl++) {
        const z = fl * FLOOR_M + 1.6;
        if (z > h) break;
        for (let w = 0; w < n; w++) {
          const u = (w + 0.5) / n;
          const q = P(pts[k][0] + ex * u, pts[k][1] + ey * u, z);
          g.fillRect(q[0] - wsz / 2, q[1] - wsz / 2, wsz, wsz);
          if (boarded && fl === 0 && s > 2) {
            g.strokeStyle = "#ba9263"; g.lineWidth = Math.max(1, wsz * 0.28);
            g.beginPath(); g.moveTo(q[0] - wsz, q[1] + wsz * 0.4); g.lineTo(q[0] + wsz, q[1] - wsz * 0.4); g.stroke();
          }
        }
      }
    }
  }
  if (cut) {
    drawInside(g, i, pts, f, dark);
  } else {
    poly(g, roof);
    let col = rgb(base, 1.0, dark);
    g.fillStyle = col;
    g.fill();
    if (zin || occ) {
      g.fillStyle = zin && occ ? "rgba(208,71,58,0.6)" : zin ? "rgba(120,40,36,0.6)" : `rgba(255,205,120,${0.32 + 0.25 * dark})`;
      g.fill();
    }
    if (s > 1.1 && roof.length >= 4) {
      g.save(); g.clip();
      const mid = (a, b) => [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
      const u = mid(roof[0], roof[1]), v = mid(roof[2], roof[3]), center = mid(u, v);
      if (B_RES.has(t) && roof.length === 4) {
        poly(g, [u, roof[1], roof[2], v]); g.fillStyle = "rgba(16,24,34,.22)"; g.fill();
        g.beginPath(); g.moveTo(...u); g.lineTo(...v);
        g.strokeStyle = "rgba(255,233,189,.36)"; g.lineWidth = Math.min(2, s / 2); g.stroke();
      } else {
        const w = s * 1.7;
        g.fillStyle = "rgba(19,24,31,.44)"; g.fillRect(center[0], center[1], w, w * 0.72);
        g.fillStyle = "rgba(209,204,191,.48)"; g.fillRect(center[0], center[1] - w * .25, w, w * .65);
      }
      if (damaged) {
        g.fillStyle = "#271f1dbd"; g.beginPath();
        for (let j = 0; j < 12; ++j) {
          const r = (0.6 + 2.7 * hsh(i, j)) * s;
          g.lineTo(center[0] + r * Math.cos(j * Math.PI / 6), center[1] + r * Math.sin(j * Math.PI / 6) * .75);
        }
        g.closePath(); g.fill();
      }
      g.restore(); poly(g, roof);
    }
    g.strokeStyle = rgb(base, 1.25, dark, 0.6);
    g.lineWidth = 0.6;
    g.stroke();
  }
  if (br) { poly(g, roof); g.setLineDash([3, 2]); g.strokeStyle = BREACH_COL; g.lineWidth = 1.6; g.stroke(); g.setLineDash([]); }
  if (inf && !cut) { poly(g, roof); g.strokeStyle = infCol(Math.min(0.95, 0.55 + inf / 10)); g.lineWidth = Math.min(3.5, 1.5 + inf / 4); g.stroke(); }
  if (s > 0.9 && (occ || zin || pr || inf) && (!cut || S.selB === i)) {
    let top = 1e9, cx = 0;
    for (const q of roof) { if (q[1] < top) top = q[1]; cx += q[0]; }
    buildingBadge(cx / roof.length, top - 2, i, occ, zin, pr, inf);
  }
  return { kind: "b", i, polys: [roof, ground, ...walls] };
}

// a building with its roof off: its floors, and who is on each (the sim knows the floor, not the
// room, so they stand in a grid on it)
function drawInside(g, i, pts, f, dark) {
  const st = f < 0.5 ? S.A : S.B, Bl = S.blds;
  const floors = Math.max(1, Bl[i * 10 + 3]);
  const cx = Bl[i * 10], cy = Bl[i * 10 + 1], ang = Bl[i * 10 + 6];
  const fw = Math.max(4, Bl[i * 10 + 7]), fd = Math.max(4, Bl[i * 10 + 8]);
  const by = new Map();
  for (let p = 0; p < st.hl.length; p++) if (st.hl[p] && st.hb[p] === i) {
    const fl = Math.min(floors - 1, Math.max(0, st.hf[p]));
    if (!by.has(fl)) by.set(fl, []);
    by.get(fl).push(["h", p]);
  }
  for (let z = 0; z < st.zl.length; z++) if (st.zl[z] && st.zb[z] === i) {
    const fl = Math.min(floors - 1, Math.max(0, st.zf[z]));
    if (!by.has(fl)) by.set(fl, []);
    by.get(fl).push(["z", z]);
  }
  const co = Math.cos(ang), si = Math.sin(ang), gap = 1.3;
  const cols = Math.max(1, Math.floor((fw - 1) / gap));
  for (let fl = 0; fl < floors; fl++) {
    const zf = fl * FLOOR_M;
    if (fl > 0) {                     // an upper floor: a pale slab where it would be
      poly(g, pts.map((p) => P(p[0], p[1], zf)));
      g.fillStyle = "rgba(200,200,190,0.16)"; g.fill();
      g.strokeStyle = "rgba(230,230,220,0.35)"; g.lineWidth = 0.8; g.stroke();
    }
    const who = by.get(fl) || [];
    const rows = Math.ceil(who.length / cols);
    // back rows first
    const spots = who.map((w, k) => {
      const r = Math.floor(k / cols), c = k % cols;
      const u = (c - (Math.min(cols, who.length) - 1) / 2) * gap, v = ((rows - 1) / 2 - r) * gap * Math.min(1, (fd - 1) / Math.max(1, rows * gap));
      const x = cx + u * co - v * si, y = cy + u * si + v * co;
      return [P(x, y, zf)[1], w, x, y];
    }).sort((a, b) => a[0] - b[0]);
    for (const [, w, x, y] of spots) {
      if (w[0] === "h") S.pickInside.push(drawFigure(g, x, y, "h", w[1], S.showInf && st.hi[w[1]] ? INF_COL : "#5cb3ff", f, 0, 0, zf, true));
      else S.pickInside.push(drawFigure(g, x, y, "z", w[1], null, f, S.zkind ? S.zkind[w[1]] : 0, st.zcr[w[1]], zf, true));
    }
  }
}

function drawCar3D(g, i, x, y, f, dark) {
  const A = S.A, B = S.B;
  const parked = i < 0;
  const p0 = !parked && posH(i, Math.max(0, f - 0.03)), p1 = !parked && posH(i, Math.min(1, f + 0.03));
  const ang = parked ? Math.PI * hsh(x, y) : p0 && p1 && (p0[0] !== p1[0] || p0[1] !== p1[1]) ? Math.atan2(p1[1] - p0[1], p1[0] - p0[0])
    : Math.atan2(B.hy[i] - A.hy[i], B.hx[i] - A.hx[i]);
  const co = Math.cos(ang), si = Math.sin(ang), L = 2.3, Wd = 0.95, h = 1.45;
  const pts = [[-L, -Wd], [L, -Wd], [L, Wd], [-L, Wd]].map(([u, v]) => [x + u * co - v * si, y + u * si + v * co]);
  const ground = pts.map((p) => P(p[0], p[1], 0)), top = pts.map((p) => P(p[0], p[1], h));
  const T = S.T, col = parked ? [124, 108, 88] : [159, 211, 255];
  for (let k = 0; k < 4; k++) {
    const k2 = (k + 1) % 4, ex = pts[k2][0] - pts[k][0], ey = pts[k2][1] - pts[k][1], len = Math.hypot(ex, ey);
    const nx = ey / len, ny = -ex / len;
    if (T.b * nx - T.d * ny <= 0) continue;
    poly(g, [ground[k], ground[k2], top[k2], top[k]]);
    g.fillStyle = rgb(col, wallTone(nx, ny) - 0.06, dark);
    g.fill();
  }
  poly(g, top); g.fillStyle = rgb(col, 1, dark); g.fill();
  if (S.view.s > 1.4) {
    const glass = (u, v) => P(x + u * co - v * si, y + u * si + v * co, h);
    poly(g, [glass(.6, -.82), glass(1.35, -.82), glass(1.35, .82), glass(.6, .82)]);
    g.fillStyle = parked ? "#292c29" : "#445b67"; g.fill();
  }
  let x0 = 1e9, y0 = 1e9, x1 = -1e9, y1 = -1e9;
  for (const q of ground.concat(top)) { x0 = Math.min(x0, q[0]); y0 = Math.min(y0, q[1]); x1 = Math.max(x1, q[0]); y1 = Math.max(y1, q[1]); }
  return { kind: "h", id: i, box: [x0, y0, x1, y1] };
}

// ------------------------------------------------------------------ figures
// a person or one of the dead, standing at (x, y) (on floor height z0). Walking, they step: the
// pose changes with the distance walked, not the time, and they lean the way they're going. What
// they're doing (motion.js poseOf) sets their arms: the dead reach, and throw them at a wall; the
// living swing at the dead within reach, or fire (a flash at the muzzle).
function drawFigure(g, x, y, who, id, col, f, kind, crawl, z0, inside) {
  const s = S.view.s, k = S.k;
  const A = S.A, B = S.B;
  const big = who === "z" && kind === 1 ? 1.7 : 1;
  const H = Math.max(7, BODY_M * s) * big;              // a little larger than life when far out, to read
  const G = P(x, y, z0 || 0);
  let dir = 0, phase = 0, act = "idle", pulse = 0;
  if (!inside) {
    const pose = poseOf(who, id, f, x, y);
    const T = S.T, scx = T.a * pose.fx - T.c * pose.fy;
    dir = Math.abs(scx) > 0.05 ? Math.sign(scx) : hsh(id, 7) < 0.5 ? -1 : 1;
    act = pose.act; pulse = pose.pulse;
    if (act === "walk") phase = Math.sin(pose.walked * Math.PI / 0.8);
  }
  const lift = H * k;                                   // how far up the screen the figure reaches
  const w = Math.max(1.6, 0.45 * s * big);
  let fill = col, stroke = null;
  if (who === "z") {
    fill = "#d0473a";
    if (kind === 1) { fill = "#3a0a07"; stroke = "rgba(255,140,66,0.9)"; }
    else if (act === "bang" && !kind) fill = PRESS_COL;
    else if (kind === 4) fill = "#ff3b2f";
    else if (kind === 3) { fill = null; stroke = "rgba(208,71,58,0.55)"; }
  }
  let box;
  if (crawl) {                                          // down on the ground, dragging itself
    const L = Math.max(5, 1.6 * s);
    g.fillStyle = "rgba(150,40,32,0.95)";
    g.beginPath(); g.ellipse(G[0], G[1] - w * 0.3, L / 2, Math.max(1.2, w * 0.45), 0, 0, Math.PI * 2); g.fill();
    box = [G[0] - L / 2, G[1] - w, G[0] + L / 2, G[1] + w];
  } else {
    if (kind === 1) {                                   // a brute's ember
      const pulse = 0.55 + 0.25 * Math.sin(performance.now() / 260);
      const R = lift * 0.9 + 4;
      const glow = g.createRadialGradient(G[0], G[1] - lift / 2, 0, G[0], G[1] - lift / 2, R);
      glow.addColorStop(0, `rgba(255,96,40,${0.5 * pulse})`); glow.addColorStop(1, "rgba(255,96,40,0)");
      g.fillStyle = glow; g.fillRect(G[0] - R, G[1] - lift / 2 - R, 2 * R, 2 * R);
    }
    const hip = G[1] - lift * 0.48, sh = G[1] - lift * 0.8, headY = G[1] - lift * 0.9;
    const LEAN = { walk: who === "z" ? 0.1 : 0.05, idle: who === "z" ? 0.03 : 0, attack: 0.1 + 0.12 * pulse,
      bang: 0.08 + 0.14 * pulse, fight: 0.05 + 0.08 * pulse, shoot: 0.02 };
    const lean = dir * lift * (LEAN[act] || 0);
    const spread = w * (0.34 + 0.75 * Math.abs(phase));
    if (lift > 6) {
      g.fillStyle = "rgba(4,9,13,.48)";
      g.beginPath(); g.ellipse(G[0], G[1], w * .95, w * .38, 0, 0, 2 * Math.PI); g.fill();
    }
    g.lineCap = "round";
    // legs
    g.strokeStyle = fill || stroke; g.lineWidth = Math.max(1, w * 0.45);
    g.beginPath();
    g.moveTo(G[0] - spread / 2, G[1]); g.lineTo(G[0] + lean * 0.3, hip);
    g.lineTo(G[0] + spread / 2, G[1]);
    g.stroke();
    // body
    g.lineWidth = Math.max(1.4, w);
    g.beginPath(); g.moveTo(G[0] + lean * 0.3, hip); g.lineTo(G[0] + lean, sh); g.stroke();
    g.lineWidth = Math.max(0.8, w * 0.35);
    const SX = G[0] + lean, SY = sh + lift * 0.04;      // the shoulder
    if (who === "z" && kind !== 3) {
      if (act === "bang") {                             // both arms up, thrown at the wall
        const rx = dir * lift * (0.14 + 0.1 * pulse), ry = lift * (0.1 + 0.12 * pulse);
        g.beginPath(); g.moveTo(SX, SY); g.lineTo(SX + rx, SY - ry); g.moveTo(SX, SY + lift * 0.03); g.lineTo(SX + rx * 0.9, SY - ry * 0.7); g.stroke();
      } else if (act !== "idle") {                      // the dead reach ahead, further when they lunge
        const rx = dir * lift * 0.22 * (act === "attack" ? 1 + 0.5 * pulse : 1);
        g.beginPath(); g.moveTo(SX, SY); g.lineTo(SX + rx, SY - lift * 0.02); g.stroke();
      }
    } else if (who === "h" && act === "fight") {        // a swing: raised behind, brought down in front
      const a = (110 - 130 * pulse) * Math.PI / 180, L = lift * 0.3;
      const ex = SX + dir * Math.cos(a) * L, ey = SY - Math.sin(a) * L;
      g.beginPath(); g.moveTo(SX, SY); g.lineTo(ex, ey); g.stroke();
      g.strokeStyle = "#c9c2b0"; g.lineWidth = Math.max(0.8, w * 0.3);   // what they hit with
      g.beginPath(); g.moveTo(ex, ey); g.lineTo(ex + dir * Math.cos(a) * L * 0.6, ey - Math.sin(a) * L * 0.6); g.stroke();
      g.strokeStyle = fill || stroke;
    } else if (who === "h" && act === "shoot") {        // arms out level; a flash at the muzzle
      const ex = SX + dir * lift * 0.3, ey = SY - lift * 0.02;
      g.beginPath(); g.moveTo(SX, SY); g.lineTo(ex, ey); g.stroke();
      if (pulse > 0.55) {
        const R = Math.max(2, lift * 0.09);
        g.fillStyle = "#fff3b0";
        g.beginPath();
        for (let k = 0; k < 8; k++) { const a = k * Math.PI / 4, rr = k % 2 ? R * 0.45 : R; g.lineTo(ex + dir * R * 0.6 + Math.cos(a) * rr, ey + Math.sin(a) * rr); }
        g.closePath(); g.fill();
      }
    }
    if (who === "h" && (act === "walk" || act === "idle") && lift > 5) {
      g.strokeStyle = "#cee7ff"; g.lineWidth = Math.max(.9, w * .3);
      g.beginPath(); g.moveTo(SX - .42 * w, SY); g.lineTo(SX - .55 * w - phase * w * .55, hip);
      g.moveTo(SX + .42 * w, SY); g.lineTo(SX + .55 * w + phase * w * .55, hip); g.stroke();
      stroke = "#162432";
    }
    // head
    const r = Math.max(1.2, lift * 0.1, w * 0.55);
    g.beginPath(); g.arc(G[0] + lean * 1.1, headY - r * 0.3, r, 0, Math.PI * 2);
    if (fill) { g.fillStyle = fill; g.fill(); }
    if (stroke) { g.strokeStyle = stroke; g.lineWidth = 1; g.stroke(); }
    if (kind === 2) {                                   // a howler: the ring of its howl
      const ph = (performance.now() / 900 + id * 0.13) % 1;
      g.strokeStyle = `rgba(255,209,102,${0.8 * (1 - ph)})`; g.lineWidth = 1;
      g.beginPath(); g.arc(G[0] + lean, headY, r * (1.5 + 3 * ph), 0, Math.PI * 2); g.stroke();
    }
    box = [G[0] - w * 1.5, headY - r * 2, G[0] + w * 1.5, G[1] + 2];
  }
  return { kind: who, id, box };
}

// the followed person over whatever stands in front of them: a faint silhouette, and their name
function drawFollowOnTop(g, f) {
  const fp = followedPos();
  if (!fp || !S.person) return;
  const st = f < 0.5 ? S.A : S.B, id = S.person.id;
  const inside = S.hasB && !fp[2] && st.hb[id] >= 0;
  if (!inside) {
    g.globalAlpha = 0.45;
    if (fp[2]) {
      const z = S.person.zombie;
      drawFigure(g, fp[0], fp[1], "z", z, null, f, S.zkind ? S.zkind[z] : 0, st.zcr[z]);
    } else drawFigure(g, fp[0], fp[1], "h", id, "#ffffff", f);
    g.globalAlpha = 1;
  }
  g.fillStyle = "rgba(255,255,255,0.9)"; g.font = "600 12px system-ui, sans-serif"; g.textAlign = "left";
  const name = S.person.name + (fp[2] ? " (dead)" : inside ? " (inside)" : "");
  const q = P(fp[0], fp[1], inside ? bHeight(st.hb[id]) : BODY_M);
  g.fillText(name, q[0] + 13, q[1] - 8);
}

// a shot from a roof or a window, from where the shooter stands to where it hit
function drawTracers3D(g) {
  const span = 36;
  for (const m of eventsBetween(Math.max(0, S.tick - span), S.tick, "markers")) {
    if (m.length <= 6) continue;
    const age = (S.tick - m[0]) / span;
    if (age < 0 || age > 0.35) continue;
    const a = P(m[2], m[3], m.length > 7 ? m[7] : 1.6), b = P(m[5], m[6], 1.2);
    g.strokeStyle = MARK_COLOR[m[1]] || "#fff";
    g.globalAlpha = (1 - age / 0.35) * 0.9;
    g.lineWidth = 1.4; g.setLineDash([6, 4]);
    g.beginPath(); g.moveTo(a[0], a[1]); g.lineTo(b[0], b[1]); g.stroke();
    g.setLineDash([]);
    g.beginPath(); g.arc(b[0], b[1], 2 + age * 10, 0, Math.PI * 2); g.stroke();
  }
  g.globalAlpha = 1;
}

// ------------------------------------------------------------------ picking what was drawn
function inPoly(px, py, pts) {
  let inside = false;
  for (let a = 0, b = pts.length - 1; a < pts.length; b = a++) {
    const [xa, ya] = pts[a], [xb, yb] = pts[b];
    if ((ya > py) !== (yb > py) && px < ((xb - xa) * (py - ya)) / (yb - ya) + xa) inside = !inside;
  }
  return inside;
}
// the nearest thing to the viewer under (px, py): a figure, a car or a building (front to back)
function pick3D(px, py) {
  for (const it of S.pickInside || []) {
    const b = it.box;
    if (px >= b[0] - 3 && px <= b[2] + 3 && py >= b[1] - 3 && py <= b[3] + 3) return it;
  }
  const L = S.pick3d || [];
  for (let k = L.length - 1; k >= 0; k--) {
    const it = L[k];
    if (it.kind === "b") { if (it.polys.some((p) => inPoly(px, py, p))) return it; continue; }
    const b = it.box;
    if (px >= b[0] - 3 && px <= b[2] + 3 && py >= b[1] - 3 && py <= b[3] + 3) return it;
  }
  return null;
}
