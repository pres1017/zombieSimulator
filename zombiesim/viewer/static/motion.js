"use strict";
// How the living and the dead move between frames, close in. Frames are 5 minutes apart. The sim
// moves a walker in a straight line between them (the dead don't path: they go through buildings),
// and one of the dead that is idle stands perfectly still until it drifts off or hears something.
// Close in, that reads as a swarm of insects. So, for drawing only:
//  - a walker's straight line between two frames is bent around the buildings in its way;
//  - the idle dead shuffle about where they stand, and the living shift their weight;
//  - the dead pressing on a building throw themselves at its wall;
//  - the dead chasing someone within reach lunge at them, and the living fight back: a swing, or
//    a muzzle flash where a gun went off near them.
// None of it moves anyone more than a step or two from where the sim has them (a detour bends the
// path, both ends stay put), and the small motions fade out at fast playback, where they'd only blur.

const MOTION_S = 0.35;      // px per metre: closer than this
const REACH_M = 3.0;        // within this of one of the dead, the living are fighting it
const GUN_M = 70;           // a fighter this close to a gunshot (sounds are kept one per 100 m) fired it
const SHOT_RANGE_M = 60;    // and was shooting at the nearest of the dead this close
const BG_CELL = 50;         // the building grid for routing

function hsh(i, k) { const x = Math.sin(i * 12.9898 + k * 78.233) * 43758.5453; return x - Math.floor(x); }
function motionOn() { return S.view.s >= MOTION_S && !S.rawPos; }
// how much of the small motion shows at this playback speed: all of it in real time, a fifth at 1 min/s
function smallAmp() { return 1 / (1 + Math.max(0, S.speed * 3600 - 1) / 15); }

// ------------------------------------------------------------------ buildings in the way
function convexHull(pts) {
  const p = pts.slice().sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  if (p.length < 3) return p;
  const cr = (o, a, b) => (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
  const lo = [], up = [];
  for (const q of p) { while (lo.length >= 2 && cr(lo[lo.length - 2], lo[lo.length - 1], q) <= 0) lo.pop(); lo.push(q); }
  for (let k = p.length - 1; k >= 0; k--) { const q = p[k]; while (up.length >= 2 && cr(up[up.length - 2], up[up.length - 1], q) <= 0) up.pop(); up.push(q); }
  lo.pop(); up.pop();
  return lo.concat(up);                       // counter-clockwise
}
function buildGrid() {
  const g = new Map();
  S.hulls = new Array(S.nb);
  for (let i = 0; i < S.nb; i++) {
    const t = S.blds[i * 10 + 2];
    if (B_HIDDEN.has(t) || t === 24) continue;
    const pts = footprint(i);
    if (pts.length < 3) continue;
    let x0 = 1e9, y0 = 1e9, x1 = -1e9, y1 = -1e9;
    for (const p of pts) { x0 = Math.min(x0, p[0]); y0 = Math.min(y0, p[1]); x1 = Math.max(x1, p[0]); y1 = Math.max(y1, p[1]); }
    for (let cy = Math.floor((y0 - 2) / BG_CELL); cy <= Math.floor((y1 + 2) / BG_CELL); cy++)
      for (let cx = Math.floor((x0 - 2) / BG_CELL); cx <= Math.floor((x1 + 2) / BG_CELL); cx++) {
        const key = cy * 100000 + cx;
        let l = g.get(key); if (!l) g.set(key, (l = []));
        l.push(i);
      }
  }
  S.bgrid = g;
}
// a building's outline made convex and a little bigger: `test` is what a path must not cross, `path`
// the corners it goes round by (a step further out)
function hullOf(i) {
  let h = S.hulls[i];
  if (h) return h;
  const pts = convexHull(footprint(i));
  let cx = 0, cy = 0;
  for (const p of pts) { cx += p[0]; cy += p[1]; }
  cx /= pts.length; cy /= pts.length;
  const grow = (m) => pts.map((p) => { const dx = p[0] - cx, dy = p[1] - cy, d = Math.hypot(dx, dy) || 1; return [p[0] + dx / d * m, p[1] + dy / d * m]; });
  h = { test: grow(0.6), path: grow(1.3), cx, cy };
  S.hulls[i] = h;
  return h;
}
// the part [tEnter, tLeave] of the segment p->q inside a convex counter-clockwise polygon, or null
function clipSeg(px, py, qx, qy, H) {
  let tE = 0, tL = 1;
  const dx = qx - px, dy = qy - py;
  for (let k = 0; k < H.length; k++) {
    const a = H[k], b = H[(k + 1) % H.length];
    const nx = b[1] - a[1], ny = a[0] - b[0];
    const num = nx * (a[0] - px) + ny * (a[1] - py), den = nx * dx + ny * dy;
    if (den === 0) { if (num < 0) return null; continue; }
    const t = num / den;
    if (den > 0) { if (t < tL) tL = t; } else if (t > tE) tE = t;
    if (tE >= tL) return null;
  }
  return [tE, tL];
}
function insideHull(x, y, H) {
  for (let k = 0; k < H.length; k++) {
    const a = H[k], b = H[(k + 1) % H.length];
    if ((b[1] - a[1]) * (x - a[0]) + (a[0] - b[0]) * (y - a[1]) > 0) return false;
  }
  return true;
}
function buildingsNear(x0, y0, x1, y1) {
  const out = new Set();
  if (!S.bgrid) return out;
  for (let cy = Math.floor(Math.min(y0, y1) / BG_CELL); cy <= Math.floor(Math.max(y0, y1) / BG_CELL); cy++)
    for (let cx = Math.floor(Math.min(x0, x1) / BG_CELL); cx <= Math.floor(Math.max(x0, x1) / BG_CELL); cx++) {
      const l = S.bgrid.get(cy * 100000 + cx);
      if (l) for (const i of l) out.add(i);
    }
  return out;
}
// the first building the leg p->q walks through (not one it starts or ends in: a door), or -1
function firstHit(p, q) {
  const len = Math.hypot(q[0] - p[0], q[1] - p[1]);
  if (len < 1) return -1;
  let best = -1, bt = 2;
  for (const i of buildingsNear(p[0], p[1], q[0], q[1])) {
    const H = hullOf(i).test;
    if (insideHull(p[0], p[1], H) || insideHull(q[0], q[1], H)) continue;
    const c = clipSeg(p[0], p[1], q[0], q[1], H);
    if (c && (c[1] - c[0]) * len > 0.3 && c[0] < bt) { bt = c[0]; best = i; }
  }
  return best;
}
// the shortest way from p to q round building i: over its corners, never through it
function around(p, q, i) {
  const h = hullOf(i), nodes = [p, q, ...h.path], n = nodes.length;
  const ok = (a, b) => {
    const c = clipSeg(a[0], a[1], b[0], b[1], h.test);
    return !c || (c[1] - c[0]) * Math.hypot(b[0] - a[0], b[1] - a[1]) < 0.05;
  };
  const dist = new Array(n).fill(Infinity), prev = new Array(n).fill(-1), done = new Array(n).fill(false);
  dist[0] = 0;
  for (;;) {
    let u = -1;
    for (let k = 0; k < n; k++) if (!done[k] && dist[k] < Infinity && (u < 0 || dist[k] < dist[u])) u = k;
    if (u < 0 || u === 1) break;
    done[u] = true;
    for (let v = 0; v < n; v++) {
      if (done[v] || v === u) continue;
      const d = dist[u] + Math.hypot(nodes[v][0] - nodes[u][0], nodes[v][1] - nodes[u][1]);
      if (d < dist[v] && ok(nodes[u], nodes[v])) { dist[v] = d; prev[v] = u; }
    }
  }
  if (prev[1] < 0) return null;
  const out = [];
  for (let v = 1; v >= 0; v = prev[v]) out.push(nodes[v]);
  return out.reverse();
}
// a walk from a to b round whatever stands in the way
function route(a, b) {
  let pts = [a, b];
  for (let pass = 0; pass < 6 && pts.length < 24; pass++) {
    let changed = false;
    for (let k = 0; k < pts.length - 1; k++) {
      const i = firstHit(pts[k], pts[k + 1]);
      if (i < 0) continue;
      const det = around(pts[k], pts[k + 1], i);
      if (!det || det.length < 3) continue;
      pts.splice(k, 2, ...det);
      changed = true;
      break;
    }
    if (!changed) break;
  }
  const cum = [0];
  for (let k = 1; k < pts.length; k++) cum.push(cum[k - 1] + Math.hypot(pts[k][0] - pts[k - 1][0], pts[k][1] - pts[k - 1][1]));
  return { pts, cum };
}
function routeAt(r, f) {
  const L = r.cum[r.cum.length - 1], d = L * Math.max(0, Math.min(1, f));
  let k = 1;
  while (k < r.cum.length - 1 && r.cum[k] < d) k++;
  const seg = r.cum[k] - r.cum[k - 1] || 1, u = (d - r.cum[k - 1]) / seg;
  const a = r.pts[k - 1], b = r.pts[k];
  return [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u, (b[0] - a[0]) / seg, (b[1] - a[1]) / seg, d];
}
// routes and walls hold for one pair of frames
function motionCaches() {
  if (S.routeT !== S.A.t || S.routeTB !== S.B.t || !S.routes) { S.routes = new Map(); S.walls = new Map(); S.routeT = S.A.t; S.routeTB = S.B.t; }
}
function cachedRoute(key, ax, ay, bx, by) {
  motionCaches();
  let r = S.routes.get(key);
  if (!r) { r = route([ax, ay], [bx, by]); S.routes.set(key, r); }
  return r;
}

// ------------------------------------------------------------------ small motions
// a slow shuffle about a point: two sways at their own pace for each of them
function shuffle(i, k, amp) {
  const t = S.animT, a = hsh(i, k) * 6.283, b = hsh(i, k + 1) * 6.283;
  const w1 = 0.05 + 0.05 * hsh(i, k + 2), w2 = 0.11 + 0.06 * hsh(i, k + 3);
  return [amp * (0.65 * Math.sin(w1 * t + a) + 0.35 * Math.sin(w2 * t + b)),
    amp * (0.65 * Math.cos(1.3 * w1 * t + b) + 0.35 * Math.sin(0.8 * w2 * t + a))];
}
// a repeated blow: 0 most of the time, rising sharply to 1 once every period seconds
function blow(i, period) {
  const ph = (S.animT / period + hsh(i, 9)) % 1;
  return Math.pow(Math.max(0, Math.sin(ph * Math.PI * 2)), 4);
}
// the wall of the building one of the dead is pressing on: the nearest point of the nearest outline
function wallOf(i, x, y) {
  motionCaches();
  let w = S.walls.get(i);
  if (w) return w;
  let best = null, bd = 30;
  for (const b of buildingsNear(x - 30, y - 30, x + 30, y + 30)) {
    const pts = footprint(b);
    for (let k = 0; k < pts.length; k++) {
      const p = pts[k], q = pts[(k + 1) % pts.length];
      const ex = q[0] - p[0], ey = q[1] - p[1], L2 = ex * ex + ey * ey || 1;
      const u = Math.max(0, Math.min(1, ((x - p[0]) * ex + (y - p[1]) * ey) / L2));
      const cx = p[0] + ex * u, cy = p[1] + ey * u, d = Math.hypot(cx - x, cy - y);
      if (d < bd) { const L = Math.sqrt(L2); bd = d; best = [cx, cy, ex / L, ey / L, u * L, (1 - u) * L]; }
    }
  }
  w = best ? [best[0] - x, best[1] - y] : [0, 0];
  const L = Math.hypot(w[0], w[1]);
  // [toward the wall (unit), how far, along the wall (unit), how far it runs each way from here]
  w = L > 0.01 ? [w[0] / L, w[1] / L, L, best[2], best[3], best[4], best[5]] : [0, 0, 0, 0, 0, 0, 0];
  S.walls.set(i, w);
  return w;
}

// who is fighting whom this frame (in view, close in): the dead within reach of the living, and the
// living that fired the gunshots heard here
function motionFrame(f) {
  S.fightZ = new Map(); S.fightH = new Map();
  if (!motionOn() || !S.A || S.A.t < 0) return;
  S.rawPos = true;
  const A = S.A, B = S.B, st = f < 0.5 ? A : B;
  const cell = 10, grid = new Map(), hs = [];
  for (let i = 0; i < A.hl.length; i++) {
    if ((!A.hl[i] && !B.hl[i]) || !hOut(i, f) || (S.hasB && st.hcar[i])) continue;
    const p = posH(i, f); if (!p) continue;
    if (!inV(sx(p[0]), sy(p[1]), 120)) continue;
    hs.push([i, p[0], p[1]]);
    const key = Math.floor(p[1] / cell) * 100000 + Math.floor(p[0] / cell);
    let l = grid.get(key); if (!l) grid.set(key, (l = [])); l.push(hs.length - 1);
  }
  const zs = [];
  if (hs.length) {
    for (let z = 0; z < A.zl.length; z++) {
      if ((!A.zl[z] && !B.zl[z]) || !zOut(z, f)) continue;
      const p = posZ(z, f); if (!p) continue;
      if (!inV(sx(p[0]), sy(p[1]), 120)) continue;
      zs.push([z, p[0], p[1]]);
      let best = -1, bd = REACH_M;
      const gx = Math.floor(p[0] / cell), gy = Math.floor(p[1] / cell);
      for (let dy = -1; dy <= 1; dy++) for (let dx = -1; dx <= 1; dx++) {
        const l = grid.get((gy + dy) * 100000 + gx + dx);
        if (l) for (const k of l) { const d = Math.hypot(hs[k][1] - p[0], hs[k][2] - p[1]); if (d < bd) { bd = d; best = k; } }
      }
      if (best < 0) continue;
      const h = hs[best];
      // the sim can have them on the very same spot: they're drawn an arm's length apart, facing
      const ang = bd > 0.05 ? Math.atan2(p[1] - h[2], p[0] - h[1]) : hsh(z, 3) * 6.283;
      S.fightZ.set(z, [h[1], h[2], ang, bd]);
      const cur = S.fightH.get(h[0]);
      if (!cur || bd < cur.d) S.fightH.set(h[0], { x: p[0], y: p[1], d: bd, ang, shoot: false });
    }
  }
  // gunshots: the fighter nearest each one fired it, at the nearest of the dead in range
  if (hs.length && zs.length && S.meta.sound_kinds) {
    const gun = S.meta.sound_kinds.indexOf("gunshot");
    for (const s of soundsBetween(A.t, B.t)) {
      if (s[4] !== gun) continue;
      let best = null, bd = GUN_M;
      for (const h of hs) {
        const d = Math.hypot(h[1] - s[1], h[2] - s[2]);
        if (d < bd && (st.ha[h[0]] === S.fightId || S.fightH.has(h[0]))) { bd = d; best = h; }
      }
      if (!best) continue;
      let tz = null, td = SHOT_RANGE_M;
      for (const z of zs) { const d = Math.hypot(z[1] - best[1], z[2] - best[2]); if (d < td) { td = d; tz = z; } }
      if (tz) S.fightH.set(best[0], { x: tz[1], y: tz[2], d: td, shoot: true });
    }
  }
  S.rawPos = false;
}

// where one of the dead is drawn: its frame position, routed round buildings when walking, shuffling
// when idle, lunging at a wall or at someone
function moveZ(i, f, p) {
  if (!inV(sx(p[0]), sy(p[1]), 80)) return p;
  const A = S.A, B = S.B;
  if (A.zl[i] && B.zl[i] && A.zb[i] < 0 && B.zb[i] < 0 && Math.hypot(B.zx[i] - A.zx[i], B.zy[i] - A.zy[i]) > 2) {
    const r = cachedRoute("z" + i, A.zx[i], A.zy[i], B.zx[i], B.zy[i]);
    const q = routeAt(r, f);
    return [q[0], q[1]];
  }
  const amp = smallAmp(), st = (f < 0.5 ? A : B).zs[i];
  const fz = S.fightZ && S.fightZ.get(i);
  if (fz) {
    const ux = Math.cos(fz[2]), uy = Math.sin(fz[2]);          // from them to it
    const k = Math.max(0, 1.2 - fz[3]) / 2 - 0.6 * blow(i, 1.3) * amp;
    return [p[0] + ux * k, p[1] + uy * k];
  }
  if (st === 4) {
    // pressing on a building is at its wall: those the sim left standing back are drawn up to it, a
    // row or two deep, throwing themselves at it
    const w = wallOf(i, p[0], p[1]);
    const stand = 0.5 + 2.2 * hsh(i, 8), step = Math.max(0, w[2] - stand);
    const k = step + 0.45 * blow(i, 1.6 + hsh(i, 5)) * amp;
    // spread along the wall rather than piled on one spot (the sim puts a crowd at one point)
    let along = (hsh(i, 9) * 2 - 1) * 6;
    along = along < 0 ? Math.max(along, -Math.max(0, w[5] - 0.4)) : Math.min(along, Math.max(0, w[6] - 0.4));
    return [p[0] + w[0] * k + w[3] * along, p[1] + w[1] * k + w[4] * along];
  }
  if (A.zcr[i]) return p;                 // a crawler lies where it is
  const o = shuffle(i, 1, 1.6 * amp);
  return [p[0] + o[0], p[1] + o[1]];
}
// where one of the living is drawn: routed round buildings on a straight walk, shifting their weight
// standing, stepping in and out when fighting
function moveH(i, f, p, bent) {
  if (!inV(sx(p[0]), sy(p[1]), 80)) return p;
  const A = S.A, B = S.B, st = f < 0.5 ? A : B;
  if (S.hasB && st.hcar[i]) return p;
  if (!bent && A.hl[i] && B.hl[i] && A.hb[i] < 0 && B.hb[i] < 0 && Math.hypot(B.hx[i] - A.hx[i], B.hy[i] - A.hy[i]) > 2) {
    const r = cachedRoute("h" + i, A.hx[i], A.hy[i], B.hx[i], B.hy[i]);
    const q = routeAt(r, f);
    return [q[0], q[1]];
  }
  if (bent) return p;
  const amp = smallAmp(), fh = S.fightH && S.fightH.get(i);
  if (fh && !fh.shoot) {
    const ux = Math.cos(fh.ang), uy = Math.sin(fh.ang);
    const k = -Math.max(0, 1.2 - fh.d) / 2 + 0.35 * (blow(i, 1.1) - 0.3) * amp;
    return [p[0] + ux * k, p[1] + uy * k];
  }
  const o = shuffle(i, 11, 0.35 * amp);
  return [p[0] + o[0], p[1] + o[1]];
}

// how a figure stands this moment: which way it faces (world unit vector), what it's doing, how far
// into a blow, how far it has walked (for its step)
function poseOf(who, id, f, x, y) {
  const A = S.A, B = S.B;
  const out = { fx: 0, fy: 0, act: "idle", pulse: 0, walked: 0 };
  const moving = who === "z" ? A.zl[id] && B.zl[id] && Math.hypot(B.zx[id] - A.zx[id], B.zy[id] - A.zy[id]) > 2
    : A.hl[id] && B.hl[id] && Math.hypot(B.hx[id] - A.hx[id], B.hy[id] - A.hy[id]) > 2;
  const fight = who === "z" ? S.fightZ && S.fightZ.get(id) : S.fightH && S.fightH.get(id);
  if (fight) {
    if (who === "z" || !fight.shoot) {                 // face each other
      const a = who === "z" ? fight[2] + Math.PI : fight.ang;
      out.fx = Math.cos(a); out.fy = Math.sin(a);
    } else {
      const L = Math.hypot(fight.x - x, fight.y - y) || 1;
      out.fx = (fight.x - x) / L; out.fy = (fight.y - y) / L;
    }
    out.act = who === "z" ? "attack" : fight.shoot ? "shoot" : "fight";
    out.pulse = who === "z" ? blow(id, 1.3) : fight.shoot ? blow(id, 0.9 + hsh(id, 6)) : blow(id, 1.1);
    return out;
  }
  if (moving) {
    const p0 = who === "z" ? posZ(id, Math.max(0, f - 0.01)) : posH(id, Math.max(0, f - 0.01));
    const p1 = who === "z" ? posZ(id, Math.min(1, f + 0.01)) : posH(id, Math.min(1, f + 0.01));
    if (p0 && p1) { const L = Math.hypot(p1[0] - p0[0], p1[1] - p0[1]) || 1; out.fx = (p1[0] - p0[0]) / L; out.fy = (p1[1] - p0[1]) / L; }
    const r = S.routes && S.routes.get(who + id);
    const d = who === "z" ? Math.hypot(B.zx[id] - A.zx[id], B.zy[id] - A.zy[id]) : Math.hypot(B.hx[id] - A.hx[id], B.hy[id] - A.hy[id]);
    out.walked = (r ? r.cum[r.cum.length - 1] : d) * f;
    out.act = "walk";
    return out;
  }
  if (who === "z" && (f < 0.5 ? A : B).zs[id] === 4) {
    const w = wallOf(id, x, y);
    out.fx = w[0]; out.fy = w[1]; out.act = "bang"; out.pulse = blow(id, 1.6 + hsh(id, 5));
    return out;
  }
  // standing: facing the way they're shuffling, a slow step now and then
  const a = shuffle(id, who === "z" ? 1 : 11, 1), b = shuffleAt(id, who === "z" ? 1 : 11, S.animT + 0.5);
  const L = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1;
  out.fx = (b[0] - a[0]) / L; out.fy = (b[1] - a[1]) / L;
  out.walked = S.animT * 0.25 * smallAmp();
  return out;
}
function shuffleAt(i, k, t) {
  const save = S.animT; S.animT = t;
  const o = shuffle(i, k, 1);
  S.animT = save;
  return o;
}
