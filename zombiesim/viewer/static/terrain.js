"use strict";
// The ground between the buildings: what lies near the roads, and (Task 6) the yards, fields,
// trees and poles. Everything is placed from the map and the building ids, the same every time.

// how far a point stands from the nearest road's edge (metres; 60 or more when none is near).
// Farm tracks and driveways (class 5) don't count. A grid of 40 m cells, built once.
const ROAD_CELL = 40;
function roadGrid() {
  if (S.roadG) return S.roadG;
  const R = S.roads, m = S.meta, nx = Math.ceil(m.width / ROAD_CELL) + 1, ny = Math.ceil(m.height / ROAD_CELL) + 1;
  const cells = new Map();
  for (let k = 0; k < R.length; k += 5) {
    if (R[k + 4] % 10 === 5) continue;
    const x0 = Math.min(R[k], R[k + 2]), x1 = Math.max(R[k], R[k + 2]), y0 = Math.min(R[k + 1], R[k + 3]), y1 = Math.max(R[k + 1], R[k + 3]);
    for (let cx = Math.max(0, Math.floor(x0 / ROAD_CELL)); cx <= Math.min(nx - 1, Math.floor(x1 / ROAD_CELL)); cx++)
      for (let cy = Math.max(0, Math.floor(y0 / ROAD_CELL)); cy <= Math.min(ny - 1, Math.floor(y1 / ROAD_CELL)); cy++) {
        const key = cy * nx + cx;
        let a = cells.get(key);
        if (!a) cells.set(key, (a = []));
        a.push(k);
      }
  }
  return (S.roadG = { cells, nx });
}
function roadEdgeDist(x, y) {
  const G = roadGrid(), R = S.roads, cx = Math.floor(x / ROAD_CELL), cy = Math.floor(y / ROAD_CELL);
  let best = 60;
  for (let i = cx - 1; i <= cx + 1; i++) for (let j = cy - 1; j <= cy + 1; j++) {
    const a = G.cells.get(j * G.nx + i);
    if (!a) continue;
    for (const k of a) {
      const x0 = R[k], y0 = R[k + 1], dx = R[k + 2] - x0, dy = R[k + 3] - y0, l2 = dx * dx + dy * dy || 1;
      const u = Math.max(0, Math.min(1, ((x - x0) * dx + (y - y0) * dy) / l2));
      const cls = R[k + 4] % 10, half = ROAD_STYLE[cls][2] / 2 + (cls <= 2 ? 1.2 : 0);
      const d = Math.hypot(x - x0 - dx * u, y - y0 - dy * u) - half;
      if (d < best) best = d;
    }
  }
  return best;
}

// ------------------------------------------------------------------ noise and the lie of the land
// value noise on a unit lattice, smooth, 0..1; the same everywhere for the same seed
function vnoise(x, y, seed) {
  const x0 = Math.floor(x), y0 = Math.floor(y), fx = x - x0, fy = y - y0;
  const u = fx * fx * (3 - 2 * fx), v = fy * fy * (3 - 2 * fy);
  const h = (i, j) => hsh(i * 7919 + j * 104729 % 99991, seed);
  const a = h(x0, y0), b = h(x0 + 1, y0), c = h(x0, y0 + 1), d = h(x0 + 1, y0 + 1);
  return (a + (b - a) * u) * (1 - v) + (c + (d - c) * u) * v;
}
const smooth01 = (e0, e1, x) => { const t = Math.max(0, Math.min(1, (x - e0) / (e1 - e0))); return t * t * (3 - 2 * t); };

// near a creek or the lake (0..1), never in it: the water grid blurred out ~150 m
function buildRiparian() {
  const m = S.meta, nx = m.water_nx, ny = m.water_ny, W = S.water, R = 3;
  const a = new Float32Array(nx * ny), b = new Float32Array(nx * ny);
  for (let iy = 0; iy < ny; iy++) {            // a box blur, rows then columns
    let acc = 0;
    for (let ix = -R; ix < nx + R; ix++) {
      if (ix + R < nx) acc += W[iy * nx + ix + R] ? 1 : 0;
      if (ix - R - 1 >= 0) acc -= W[iy * nx + ix - R - 1] ? 1 : 0;
      if (ix >= 0 && ix < nx) a[iy * nx + ix] = acc;
    }
  }
  for (let ix = 0; ix < nx; ix++) {
    let acc = 0;
    for (let iy = -R; iy < ny + R; iy++) {
      if (iy + R < ny) acc += a[(iy + R) * nx + ix];
      if (iy - R - 1 >= 0) acc -= a[(iy - R - 1) * nx + ix];
      if (iy >= 0 && iy < ny) b[iy * nx + ix] = W[iy * nx + ix] ? 0 : Math.min(1, acc / ((2 * R + 1) ** 2) * 4);
    }
  }
  S.ripF = b;
}
function gridAt(F, x, y) {
  const m = S.meta, ix = Math.floor(x / m.water_cell), iy = Math.floor(y / m.water_cell);
  if (ix < 0 || iy < 0 || ix >= m.water_nx || iy >= m.water_ny) return 0;
  return F[iy * m.water_nx + ix];
}
function townNear(x, y) {
  let t = 0;
  for (const tw of S.meta.towns) { const d = Math.hypot(tw.x - x, tw.y - y) / Math.max(150, tw.r); if (d < 1.4) t = Math.max(t, 1 - d / 1.4); }
  return t;
}
// how wooded a place is: post-oak woods in patches, thicker along the creeks, cleared in town (> 0: woods)
function woodAt(x, y) {
  const n = vnoise(x / 420, y / 420, 7) * 0.65 + vnoise(x / 130, y / 130, 8) * 0.35;
  return n - 0.6 + gridAt(S.ripF, x, y) * 0.5 - townNear(x, y) * 0.3;
}

// the ground's colour, cell by cell (50 m), drawn smoothed under everything: pasture, hay meadow,
// the darker ground under woods, greener bottoms by the water, mown ground in town
function buildGround() {
  if (!S.ripF) buildRiparian();
  const m = S.meta, nx = m.water_nx, ny = m.water_ny, cell = m.water_cell;
  const c = document.createElement("canvas");
  c.width = nx; c.height = ny;
  const g = c.getContext("2d"), img = g.createImageData(nx, ny);
  const PAST = [104, 114, 70], HAY = [138, 132, 84], WOOD = [70, 86, 50], BOTTOM = [86, 112, 62], TOWN = [102, 120, 68];
  for (let iy = 0; iy < ny; iy++) for (let ix = 0; ix < nx; ix++) {
    const x = (ix + 0.5) * cell, y = (iy + 0.5) * cell;
    const dry = smooth01(0.42, 0.72, vnoise(x / 900, y / 900, 3)), fine = (vnoise(x / 220, y / 220, 4) - 0.5) * 16;
    const wd = smooth01(0, 0.2, woodAt(x, y)) * 0.85, rip = S.ripF[iy * nx + ix] * 0.5, tn = smooth01(0.2, 0.7, townNear(x, y)) * 0.6;
    const o = ((ny - 1 - iy) * nx + ix) * 4;
    for (let j = 0; j < 3; j++) {
      let v = PAST[j] + (HAY[j] - PAST[j]) * dry + fine;
      v += (BOTTOM[j] - v) * rip; v += (TOWN[j] - v) * tn; v += (WOOD[j] - v) * wd;
      img.data[o + j] = v;
    }
    img.data[o + 3] = 255;
  }
  g.putImageData(img, 0, 0);
  S.groundC = c;
  // grass up close: specks and tufts, a 20 m tile laid over the ground
  const t = document.createElement("canvas");
  t.width = t.height = 128;
  const tg = t.getContext("2d");
  for (let k = 0; k < 1400; k++) {
    const x = hsh(k, 1) * 128, y = hsh(k, 2) * 128, l = hsh(k, 3) < 0.5;
    tg.fillStyle = l ? `rgba(196,196,128,${0.05 + 0.08 * hsh(k, 4)})` : `rgba(30,44,20,${0.05 + 0.09 * hsh(k, 4)})`;
    tg.fillRect(x, y, 1 + (hsh(k, 5) < 0.3), 1 + 2 * (hsh(k, 6) < 0.4));
  }
  S.grassTile = t;
}

// ------------------------------------------------------------------ fields
// crops behind the farms that grow them, squared with the farmhouse, kept off roads, water, other
// buildings and each other; rows along the long side; a hedgerow down one edge
const CROPS = [[122, 100, 72], [168, 152, 100], [110, 130, 68], [146, 116, 74], [96, 124, 60], [156, 146, 96]];
function buildFarmFields() {
  const out = [], hedge = new Map(), Bl = S.blds;
  const hits = (x, y) => {
    if (gridAt(S.wetF, x, y) > 0.2 || roadEdgeDist(x, y) < 3) return true;
    for (const f of out) if (inPoly(x, y, f.pts)) return true;
    return false;
  };
  for (let i = 0; i < S.nb; i++) {
    if (Bl[i * 10 + 2] !== 2 || !S.bflags || !(S.bflags[i] & 16)) continue;
    const pts = footprint(i);
    if (pts.length < 3) continue;
    const fe = frontEdge(i, pts), a = pts[Math.max(0, fe.k)], b = pts[(Math.max(0, fe.k) + 1) % pts.length];
    const len = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1, tx = (b[0] - a[0]) / len, ty = (b[1] - a[1]) / len, nx = ty, ny = -tx;
    const cx = Bl[i * 10], cy = Bl[i * 10 + 1];
    let W = 110 + 150 * hsh(i, 120), D = 80 + 110 * hsh(i, 121), done = null;
    for (let tries = 0; tries < 5 && !done; tries++, W *= 0.78, D *= 0.78) {
      for (const [ox, back] of [[0, 1], [1, 0], [-1, 0]]) {
        // behind the house, or to one side of it
        const dist = back ? 22 + D / 2 : 22 + W / 2;
        const mx = cx - nx * dist * back + tx * ox * dist, my = cy - ny * dist * back + ty * ox * dist;
        const P4 = (u, v) => [mx + tx * u + nx * v, my + ty * u + ny * v];
        let bad = false;
        for (let su = -2; su <= 2 && !bad; su++) for (let sv = -2; sv <= 2 && !bad; sv++) {
          const [x, y] = P4(su * W / 4.2, sv * D / 4.2);
          if (x < 0 || y < 0 || x > S.meta.width || y > S.meta.height || hits(x, y)) bad = true;
        }
        if (!bad) for (const j of bNear(mx, my, Math.max(W, D) / 2 + 20)) {
          if (j === i) continue;
          const u = (Bl[j * 10] - mx) * tx + (Bl[j * 10 + 1] - my) * ty, v = (Bl[j * 10] - mx) * nx + (Bl[j * 10 + 1] - my) * ny;
          if (Math.abs(u) < W / 2 + 6 && Math.abs(v) < D / 2 + 6) { bad = true; break; }
        }
        if (bad) continue;
        done = { pts: [P4(-W / 2, -D / 2), P4(W / 2, -D / 2), P4(W / 2, D / 2), P4(-W / 2, D / 2)], tx, ty, nx, ny, W, D, mx, my,
          crop: CROPS[Math.floor(hsh(i, 122) * CROPS.length)], rows: hsh(i, 123) < 0.8, id: i };
        break;
      }
    }
    if (!done) continue;
    out.push(done);
    if (hsh(i, 124) < 0.55) {                 // a hedgerow of trees down its far edge
      const e = done.pts[hsh(i, 125) < 0.5 ? 2 : 0], f = done.pts[hsh(i, 125) < 0.5 ? 3 : 1];
      const L = Math.hypot(f[0] - e[0], f[1] - e[1]), n = Math.floor(L / 9);
      for (let k = 0; k < n; k++) {
        if (hsh(i * 13 + k, 126) < 0.25) continue;
        const u = (k + 0.5) / n, x = e[0] + (f[0] - e[0]) * u + (hsh(i + k, 127) - 0.5) * 3, y = e[1] + (f[1] - e[1]) * u + (hsh(i + k, 128) - 0.5) * 3;
        const key = tileKey(x, y);
        if (!hedge.has(key)) hedge.set(key, []);
        hedge.get(key).push(treeAt(x, y, i * 1000 + k, hsh(i, 129) < 0.5 ? "cedar" : "oak"));
      }
    }
  }
  S.farmFields = out;
  S.hedgeTrees = hedge;
}

// ------------------------------------------------------------------ the decor, tile by tile
const TILE = 200;
const tileKey = (x, y) => Math.floor(y / TILE) * 100000 + Math.floor(x / TILE);
function bTiles() {
  if (S.bTile) return S.bTile;
  const M = new Map(), Bl = S.blds;
  for (let i = 0; i < S.nb; i++) {
    const k = tileKey(Bl[i * 10], Bl[i * 10 + 1]);
    if (!M.has(k)) M.set(k, []);
    M.get(k).push(i);
  }
  return (S.bTile = M);
}
// buildings whose middles lie within r of (x, y) (r up to a tile or two)
function bNear(x, y, r) {
  const M = bTiles(), out = [], Bl = S.blds;
  for (let ty = Math.floor((y - r) / TILE); ty <= Math.floor((y + r) / TILE); ty++)
    for (let tx = Math.floor((x - r) / TILE); tx <= Math.floor((x + r) / TILE); tx++)
      for (const i of M.get(ty * 100000 + tx) || []) if (Math.abs(Bl[i * 10] - x) < r && Math.abs(Bl[i * 10 + 1] - y) < r) out.push(i);
  return out;
}
// in or right against a building
function inBuilding(x, y, pad) {
  const Bl = S.blds;
  for (const i of bNear(x, y, 60)) {
    const r = Math.max(Bl[i * 10 + 7], Bl[i * 10 + 8]) / 2 + pad;
    if (Math.abs(Bl[i * 10] - x) < r && Math.abs(Bl[i * 10 + 1] - y) < r) return true;
  }
  return false;
}

// trees: post oak, pecan and elm by the creeks, cedar, mesquite out in the pasture
const TREES = {
  oak: { leaf: [78, 100, 54], r: [3.2, 5.0], h: [4.4, 6.0], trunk: 2.2 },
  pecan: { leaf: [72, 104, 58], r: [4.0, 5.8], h: [7, 9.0], trunk: 4 },
  elm: { leaf: [86, 114, 60], r: [3.6, 5.0], h: [6, 7.5], trunk: 3.4 },
  cedar: { leaf: [60, 84, 62], r: [2.0, 2.9], h: [5, 7.5], cone: true },
  mesquite: { leaf: [118, 126, 78], r: [2.4, 3.6], h: [2.6, 3.4], trunk: 1.6, flat: true },
  crepe: { leaf: [96, 116, 66], r: [1.2, 1.8], h: [2.4, 3.2], trunk: 1.2, bloom: true },
};
function treeAt(x, y, id, sp) {
  const T = TREES[sp];
  return [x, y, sp, T.r[0] + (T.r[1] - T.r[0]) * hsh(id, 140), T.h[0] + (T.h[1] - T.h[0]) * hsh(id, 141), id];
}

const RES_TYPES = new Set([0, 1, 2, 3]), LOT_TYPES = new Set([4, 5, 6, 7, 8, 9, 10, 11, 12, 15, 16, 18, 20, 21]);
function decorTile(tx, ty) {
  if (!S.decor) S.decor = new Map();
  const key = ty * 100000 + tx;
  let D = S.decor.get(key);
  if (D) return D;
  D = { trees: [], poles: [], small: [], yards: [], lots: [], drives: [], walks: [], gardens: [] };
  S.decor.set(key, D);
  const x0 = tx * TILE, y0 = ty * TILE, m = S.meta, Bl = S.blds;
  if (x0 >= m.width || y0 >= m.height || x0 < 0 || y0 < 0) return D;
  // woods and pasture trees, on a jittered 11 m grid
  const G = 11, n = Math.ceil(TILE / G);
  for (let gy = 0; gy < n; gy++) for (let gx = 0; gx < n; gx++) {
    const id = (ty * 4096 + tx) * 400 + gy * n + gx;
    const x = x0 + (gx + hsh(id, 130)) * G, y = y0 + (gy + hsh(id, 131)) * G;
    const w = woodAt(x, y), p = w > 0 ? Math.min(0.85, w * 5) : 0.012 * (1 - townNear(x, y));
    if (hsh(id, 132) >= p) continue;
    if (gridAt(S.wetF, x, y) > 0.25 || roadEdgeDist(x, y) < 2.5 || inBuilding(x, y, 3)) continue;
    const rip = gridAt(S.ripF, x, y), r = hsh(id, 133);
    const sp = w <= 0 ? (r < 0.6 ? "mesquite" : "oak") : rip > 0.3 ? (r < 0.5 ? "pecan" : r < 0.8 ? "elm" : "oak") : (r < 0.58 ? "oak" : r < 0.88 ? "cedar" : "elm");
    const tr = treeAt(x, y, id, sp);
    if (w > 0.08 && sp !== "cedar") tr[3] *= 1.25;        // in the woods the crowns close up
    D.trees.push(tr);
  }
  for (const t of (S.hedgeTrees && S.hedgeTrees.get(key)) || []) D.trees.push(t);
  // yards, drives, walks, fences, shrubs, mailboxes; parking lots for business
  for (const i of bTiles().get(key) || []) {
    const t = Bl[i * 10 + 2];
    if (!RES_TYPES.has(t) && !LOT_TYPES.has(t)) continue;
    const pts = footprint(i);
    if (pts.length < 3) continue;
    const fe = frontEdge(i, pts);
    if (fe.k < 0) continue;
    const a = pts[fe.k], b = pts[(fe.k + 1) % pts.length], flen = Math.hypot(b[0] - a[0], b[1] - a[1]);
    const tx_ = (b[0] - a[0]) / flen, ty_ = (b[1] - a[1]) / flen, nx = ty_, ny = -tx_, mx = (a[0] + b[0]) / 2, my = (a[1] + b[1]) / 2;
    let uL = 1e9, uR = -1e9, back = 0;
    for (const p of pts) { const u = (p[0] - mx) * tx_ + (p[1] - my) * ty_, v = (p[0] - mx) * nx + (p[1] - my) * ny; uL = Math.min(uL, u); uR = Math.max(uR, u); back = Math.min(back, v); }
    const W = (u, v) => [mx + tx_ * u + nx * v, my + ty_ * u + ny * v];
    // how far straight out from (u, 0) the road's edge is (or null past 40 m)
    const toRoad = (u) => { for (let d = 1; d < 40; d += 1) { const [x, y] = W(u, d); if (roadEdgeDist(x, y) < 0.2) return d; } return null; };
    const town = S.bflags && (S.bflags[i] & 128), h = (k) => hsh(i, k);
    if (RES_TYPES.has(t)) {
      const mg = (town ? 5 : 9) + 5 * h(150), fr = toRoad(0);
      const yf = fr != null ? Math.max(1, fr - 1) : mg;
      D.yards.push([W(uL - mg, yf), W(uR + mg, yf), W(uR + mg, back - mg - 4), W(uL - mg, back - mg - 4)]);
      // the drive: down the side away from the front door, out to the road
      const door = (h(55) - 0.5) * flen * 0.3, side = door > 0 ? -1 : 1, du = side * (flen / 2 - 1.7);
      const dr = toRoad(du);
      if (dr != null) {
        const [x0_, y0_] = W(du, -Math.min(6, -back * 0.5)), [x1, y1] = W(du, dr + 1);
        D.drives.push([x0_, y0_, x1, y1, t === 1 ? 5 : 3.1, town ? 0 : 1]);
        const [mx_, my_] = W(du + side * 2.2, dr - 0.8);
        D.small.push(["mail", mx_, my_, Math.atan2(ny, nx), i]);
      }
      if (town) {                               // a walk from the door to the street
        const wr = toRoad(door);
        if (wr != null) { const [p, q] = [W(door, 0.2), W(door, wr)]; D.walks.push([p[0], p[1], q[0], q[1]]); }
      }
      // shrubs along the front
      const ns = Math.floor(flen / 3.2);
      for (let k = 0; k < ns; k++) {
        const u = -flen / 2 + (k + 0.5) * flen / ns;
        if (Math.abs(u - door) < 1.4 || h(160 + k) < 0.35) continue;
        const [x, y] = W(u, 0.9);
        D.small.push(["shrub", x, y, 0.45 + 0.35 * h(170 + k), i * 50 + k]);
      }
      // a fenced back yard
      if (town && ((S.bflags[i] & 4) || h(151) < 0.25)) {
        const st = h(152) < 0.45 ? "wood" : h(152) < 0.85 ? "chain" : "picket";
        const fp = [W(uL - mg + 1, -1), W(uL - mg + 1, back - mg - 3), W(uR + mg - 1, back - mg - 3), W(uR + mg - 1, -1)];
        for (let k = 0; k < 3; k++) D.small.push(["fence", fp[k][0], fp[k][1], fp[k + 1][0], fp[k + 1][1], st, i]);
      }
      // a garden plot out back
      if (h(153) < 0.2 || (S.bflags && (S.bflags[i] & 48) && t !== 2)) {
        const u = (h(154) - 0.5) * flen * 0.6, v = back - 4 - 3 * h(155);
        D.gardens.push([W(u - 3, v), W(u + 3, v), W(u + 3, v - 5), W(u - 3, v - 5)]);
      }
      // yard trees
      const nt = 1 + Math.floor(h(156) * 3);
      for (let k = 0; k < nt; k++) {
        const u = uL - mg * 0.5 + (uR - uL + mg) * h(157 + k), v = back - 2 - (mg + 2) * h(160 + k);
        const [x, y] = W(u, v);
        if (inBuilding(x, y, 1.5) || roadEdgeDist(x, y) < 2) continue;
        const r = h(163 + k);
        D.trees.push(treeAt(x, y, i * 10 + k + 7e6, r < 0.4 ? "oak" : r < 0.65 ? "pecan" : r < 0.82 ? "cedar" : "crepe"));
      }
    } else {
      // a parking lot between the front and the road, else beside it
      const fr = toRoad(0);
      const L = flen / 2 + 3;
      let lot = null;
      if (fr != null && fr > 6) lot = [W(-L, 0.4), W(L, 0.4), W(L, Math.min(fr - 0.3, 24)), W(-L, Math.min(fr - 0.3, 24))];
      else {
        const sd = h(158) < 0.5 ? 1 : -1, u0 = sd > 0 ? uR + 1 : uL - 1, u1 = u0 + sd * Math.min(22, 8 + flen * 0.4);
        const [cx, cy] = W((u0 + u1) / 2, back / 2);
        if (roadEdgeDist(cx, cy) > 4 && !inBuilding(cx, cy, 2)) lot = [W(u0, 0), W(u1, 0), W(u1, back), W(u0, back)];
      }
      if (lot) D.lots.push({ pts: lot, i });
      if (t === 10 && h(159) < 0.9) {          // a school's playing field out back
        const v = back - 40, [cx, cy] = W(0, v);
        if (roadEdgeDist(cx, cy) > 30 && !inBuilding(cx, cy, 25) && gridAt(S.wetF, cx, cy) < 0.2)
          D.gardens.push([W(-45, back - 8), W(45, back - 8), W(45, back - 72), W(-45, back - 72), "pitch"]);
      }
    }
  }
  // poles along the roads (not the farm tracks): every ~45 m, wired one to the next
  const R = S.roads;
  const G2 = roadGrid();
  const seen = new Set();
  for (let cy = Math.floor(y0 / ROAD_CELL); cy < Math.floor((y0 + TILE) / ROAD_CELL); cy++)
    for (let cx = Math.floor(x0 / ROAD_CELL); cx < Math.floor((x0 + TILE) / ROAD_CELL); cx++)
      for (const k of G2.cells.get(cy * G2.nx + cx) || []) {
        if (seen.has(k)) continue;
        seen.add(k);
        const cls = R[k + 4] % 10;
        if (cls < 1 || cls > 4 || R[k + 4] >= 10) continue;
        const ax = R[k], ay = R[k + 1], bx = R[k + 2], by = R[k + 3];
        if (tileKey((ax + bx) / 2, (ay + by) / 2) !== key) continue;     // each segment in one tile only
        const len = Math.hypot(bx - ax, by - ay);
        if (len < 8) continue;
        const ux = (bx - ax) / len, uy = (by - ay) / len, off = ROAD_STYLE[cls][2] / 2 + 3.2;
        const np = Math.max(1, Math.round(len / 45));
        // a short piece of road only sometimes starts with a pole, so curves aren't thick with them
        const startsPole = (q) => { const l = Math.hypot(R[q + 2] - R[q], R[q + 3] - R[q + 1]); return l >= 30 || hsh(q, 135) < l / 45; };
        const joined = k + 5 < R.length && R[k + 5] === bx && R[k + 6] === by && R[k + 9] % 10 === cls && startsPole(k + 5);
        let prev = null;
        for (let j = startsPole(k) ? 0 : 1; j <= np; j++) {
          if (j === np && !joined) break;
          let x, y;
          if (j === np) {                       // where the next piece of road puts its first pole
            const q = k + 5, l2 = Math.hypot(R[q + 2] - R[q], R[q + 3] - R[q + 1]) || 1, vx = (R[q + 2] - R[q]) / l2, vy = (R[q + 3] - R[q + 1]) / l2;
            x = R[q] - vy * off; y = R[q + 1] + vx * off;
          } else { const u = j * len / np; x = ax + ux * u - uy * off; y = ay + uy * u + ux * off; }
          if (gridAt(S.wetF, x, y) > 0.3 || inBuilding(x, y, 1)) { prev = null; continue; }
          if (prev) { prev[3] = x; prev[4] = y; }
          if (j === np) break;
          const p = [x, y, Math.atan2(uy, ux), null, null];
          D.poles.push(p);
          prev = p;
        }
      }
  return D;
}
// the tiles a box of world (x0..x1, y0..y1) covers, built as needed
function decorIn(x0, y0, x1, y1) {
  const out = [];
  for (let ty = Math.floor(y0 / TILE); ty <= Math.floor(y1 / TILE); ty++)
    for (let tx = Math.floor(x0 / TILE); tx <= Math.floor(x1 / TILE); tx++) out.push(decorTile(tx, ty));
  return out;
}

// ------------------------------------------------------------------ drawing: the ground layer
// (into the base canvas, flat-screen coordinates, daylight colours: light.js lights it after)
function baseBounds(pad) {
  return [wx(S.fx0) - pad, wy(S.fy1) - pad, wx(S.fx1) + pad, wy(S.fy0) + pad];
}
// a whole-map grid image, drawn only where the view is (the rest would be filtered for nothing)
function drawGrid(g, cvs) {
  const m = S.meta, s = S.view.s, k = cvs.width / m.width, [x0, y0, x1, y1] = baseBounds(0);
  const a = Math.max(0, Math.floor(x0 * k) - 2), b = Math.min(cvs.width, Math.ceil(x1 * k) + 2);
  const c = Math.max(0, Math.floor((m.height - y1) * k) - 2), d = Math.min(cvs.height, Math.ceil((m.height - y0) * k) + 2);
  if (b <= a || d <= c) return;
  g.imageSmoothingEnabled = true;
  g.drawImage(cvs, a, c, b - a, d - c, sx(a / k), sy(m.height - c / k), (b - a) / k * s, (d - c) / k * s);
}
function pathPoly(g, pts) {
  g.moveTo(sx(pts[0][0]), sy(pts[0][1]));
  for (let k = 1; k < pts.length; k++) if (Array.isArray(pts[k])) g.lineTo(sx(pts[k][0]), sy(pts[k][1]));
  g.closePath();
}
function drawGroundLayer(g) {
  const m = S.meta, s = S.view.s;
  if (!S.groundC) buildGround();
  // the hill shading laid into the ground once, so the ground is one image to draw
  const shaded = S.shade && S.showTerrain;
  if (shaded && !S.groundShaded) {
    const c = document.createElement("canvas");
    c.width = S.groundC.width; c.height = S.groundC.height;
    const cg = c.getContext("2d");
    cg.drawImage(S.groundC, 0, 0); cg.drawImage(S.shade, 0, 0, c.width, c.height);
    S.groundShaded = c;
  }
  drawGrid(g, shaded ? S.groundShaded : S.groundC);
  if (s > 0.7 && (!(S.k > 0) || S.baseScale >= 0.9)) {   // grass up close (where the base is sharp enough to show it)
    const pat = g.createPattern(S.grassTile, "repeat"), k = 20 * s / 128;
    pat.setTransform(new DOMMatrix([k, 0, 0, k, sx(0), sy(0)]));
    g.globalAlpha = Math.min(1, (s - 0.7) / 0.8);
    g.fillStyle = pat; g.fillRect(sx(0), sy(m.height), m.width * s, m.height * s);
    g.globalAlpha = 1;
  }
  // fields: the crop, its rows, a wire fence round it
  if (S.polyPtr && !S.farmFields) buildFarmFields();
  const [x0, y0, x1, y1] = baseBounds(300);
  for (const f of S.farmFields || []) {
    if (f.mx < x0 || f.mx > x1 || f.my < y0 || f.my > y1) continue;
    g.fillStyle = `rgba(${f.crop[0]},${f.crop[1]},${f.crop[2]},0.78)`;
    g.beginPath(); pathPoly(g, f.pts); g.fill();
    if (f.rows && s > 0.5) {
      const sp = s > 2 ? 2.5 : 5, n = Math.floor(f.D / sp);
      g.strokeStyle = "rgba(40,36,22,0.16)"; g.lineWidth = Math.max(0.5, 0.9 * s);
      g.beginPath();
      for (let k = 1; k < n; k++) {
        const v = -f.D / 2 + k * sp, a = [f.mx - f.tx * f.W / 2 + f.nx * v, f.my - f.ty * f.W / 2 + f.ny * v];
        g.moveTo(sx(a[0]), sy(a[1])); g.lineTo(sx(a[0] + f.tx * f.W), sy(a[1] + f.ty * f.W));
      }
      g.stroke();
    }
    if (s > 0.8) {
      g.strokeStyle = "rgba(70,60,44,0.55)"; g.lineWidth = Math.max(0.6, 0.18 * s); g.setLineDash([0.25 * s, 3.2 * s]);
      g.beginPath(); pathPoly(g, f.pts); g.stroke(); g.setLineDash([]);
    }
  }
  if (s < 0.45) return;
  const tiles = decorIn(x0 + 100, y0 + 100, x1 - 100, y1 - 100);
  const fillAll = (list, col, get) => { g.fillStyle = col; g.beginPath(); for (const D of tiles) for (const it of D[list]) pathPoly(g, get ? get(it) : it); g.fill(); };
  fillAll("yards", "rgba(108,136,70,0.45)");
  // gardens (dug soil, green rows) and playing fields
  g.fillStyle = "rgb(110,92,66)"; g.beginPath();
  for (const D of tiles) for (const p of D.gardens) if (p[4] !== "pitch") pathPoly(g, p);
  g.fill();
  g.fillStyle = "rgb(108,130,74)"; g.beginPath();
  for (const D of tiles) for (const p of D.gardens) if (p[4] === "pitch") pathPoly(g, p);
  g.fill();
  if (s > 1.2) {
    g.strokeStyle = "rgba(240,240,232,0.8)"; g.lineWidth = Math.max(0.6, 0.15 * s); g.beginPath();
    for (const D of tiles) for (const p of D.gardens) if (p[4] === "pitch") {
      pathPoly(g, p);
      const a = [(p[0][0] + p[1][0]) / 2, (p[0][1] + p[1][1]) / 2], b = [(p[2][0] + p[3][0]) / 2, (p[2][1] + p[3][1]) / 2];
      g.moveTo(sx(a[0]), sy(a[1])); g.lineTo(sx(b[0]), sy(b[1]));
    }
    g.stroke();
    g.strokeStyle = "rgba(80,120,56,0.9)"; g.lineWidth = Math.max(0.6, 0.45 * s); g.beginPath();
    for (const D of tiles) for (const p of D.gardens) if (p[4] !== "pitch") for (let k = 1; k < 5; k++) {
      const u = k / 5, a = [p[0][0] + (p[1][0] - p[0][0]) * u, p[0][1] + (p[1][1] - p[0][1]) * u], b = [p[3][0] + (p[2][0] - p[3][0]) * u, p[3][1] + (p[2][1] - p[3][1]) * u];
      g.moveTo(sx(a[0]), sy(a[1])); g.lineTo(sx(b[0]), sy(b[1]));
    }
    g.stroke();
  }
  // parking lots, with their stalls painted up close
  fillAll("lots", "rgb(96,96,94)", (l) => l.pts);
  if (s > 1.8) {
    g.strokeStyle = "rgba(230,228,220,0.7)"; g.lineWidth = Math.max(0.5, 0.12 * s); g.beginPath();
    for (const D of tiles) for (const l of D.lots) {
      const [a, b, c] = l.pts, L = Math.hypot(b[0] - a[0], b[1] - a[1]), dep = Math.hypot(c[0] - b[0], c[1] - b[1]);
      if (dep < 8) continue;
      const tx = (b[0] - a[0]) / L, ty = (b[1] - a[1]) / L, nx = (c[0] - b[0]) / dep, ny = (c[1] - b[1]) / dep;
      for (let u = 1.5; u < L - 1; u += 2.7) {
        const p = [a[0] + tx * u + nx * 0.8, a[1] + ty * u + ny * 0.8];
        g.moveTo(sx(p[0]), sy(p[1])); g.lineTo(sx(p[0] + nx * 5), sy(p[1] + ny * 5));
      }
    }
    g.stroke();
  }
  // drives (concrete in town, gravel out of it), one stroke for each kind and width, and walks
  g.lineCap = "butt";
  const dg = new Map();
  for (const D of tiles) for (const d of D.drives) {
    const key = d[5] + "|" + d[4];
    if (!dg.has(key)) dg.set(key, []);
    dg.get(key).push(d);
  }
  for (const [key, list] of dg) {
    g.strokeStyle = key[0] === "0" ? "rgb(164,162,152)" : "rgb(146,134,108)";
    g.lineWidth = Math.max(0.8, list[0][4] * s);
    g.beginPath();
    for (const d of list) { g.moveTo(sx(d[0]), sy(d[1])); g.lineTo(sx(d[2]), sy(d[3])); }
    g.stroke();
  }
  if (s > 1.4) {
    g.strokeStyle = "rgb(184,180,170)"; g.lineWidth = 1.1 * s; g.beginPath();
    for (const D of tiles) for (const w of D.walks) { g.moveTo(sx(w[0]), sy(w[1])); g.lineTo(sx(w[2]), sy(w[3])); }
    g.stroke();
  }
  g.lineCap = "round";
  // seen from straight above, the trees are their crowns and the shade under them
  if (!(S.k > 0) && s > 0.25) {
    const few = s < 0.6;
    g.fillStyle = "rgba(20,28,16,0.35)"; g.beginPath();
    for (const D of tiles) for (const t of D.trees) {
      if (few && hsh(t[5], 142) < 0.5) continue;
      const r = t[3] * (few ? 1.3 : 1) * s;
      g.moveTo(sx(t[0]) + r * 0.5 + r, sy(t[1]) + r * 0.4); g.arc(sx(t[0]) + r * 0.5, sy(t[1]) + r * 0.4, r, 0, Math.PI * 2);
    }
    g.fill();
    const bySp = new Map();
    for (const D of tiles) for (const t of D.trees) {
      if (few && hsh(t[5], 142) < 0.5) continue;
      if (!bySp.has(t[2])) bySp.set(t[2], []);
      bySp.get(t[2]).push(t);
    }
    for (const [sp, list] of bySp) {
      const c = TREES[sp].leaf;
      g.fillStyle = `rgb(${c[0]},${c[1]},${c[2]})`; g.beginPath();
      for (const t of list) { const r = t[3] * (few ? 1.3 : 1) * s; g.moveTo(sx(t[0]) + r, sy(t[1])); g.arc(sx(t[0]), sy(t[1]), r, 0, Math.PI * 2); }
      g.fill();
    }
  }
}

// ------------------------------------------------------------------ drawing: what stands up
// a colour in the hour's light, kept until the light moves on
const _litC = new Map();
let _litCKey = null;
function litC(c, mul, alpha) {
  const key = (S.L || NO_LIGHT).key;
  if (key !== _litCKey) { _litC.clear(); _litCKey = key; }
  const k = c.join(",") + "|" + mul + "|" + alpha;
  let v = _litC.get(k);
  if (!v) { v = litRGB(c, mul, alpha); _litC.set(k, v); }
  return v;
}
// the decor in the tilted view's sort: trees (4), poles (5), the small things (6)
function pushDecorItems(items) {
  const s = S.view.s;
  if (s < 0.8) return;
  const [x0, y0, x1, y1] = baseBounds(10);
  const tiles = decorIn(x0, y0, x1, y1);
  for (const D of tiles) {
    for (const t of D.trees) {
      if (s < 1.2 && hsh(t[5], 142) < 0.35) continue;
      if (!inV(sx(t[0]), sy(t[1]), 12 * s)) continue;
      items.push([P(t[0], t[1], 0)[1], 4, 0, t[0], t[1], t]);
    }
    if (s > 1.0) for (const p of D.poles) if (inV(sx(p[0]), sy(p[1]), 10 * s)) items.push([P(p[0], p[1], 0)[1], 5, 0, p[0], p[1], p]);
    if (s > 1.6) for (const it of D.small) {
      if (!inV(sx(it[1]), sy(it[2]), 20 * s)) continue;
      if (it[0] === "mail" && s < 2.5) continue;
      const d = it[0] === "fence" ? Math.max(P(it[1], it[2], 0)[1], P(it[3], it[4], 0)[1]) : P(it[1], it[2], 0)[1];
      items.push([d, 6, 0, it[1], it[2], it]);
    }
  }
}
function drawTree3D(g, t) {
  const s = S.view.s, [x, y, sp, r, h, id] = t, T = TREES[sp], L = S.L || NO_LIGHT;
  const [u, v] = P(x, y, 0), R = r * s;
  // its shadow on the ground
  const sv = shadowVec(x, y, h * 0.9);
  g.fillStyle = `rgba(12,16,30,${sv ? 0.3 * L.shadow / 0.38 : 0.22})`;
  g.beginPath();
  if (sv) g.ellipse(u + sv[0] * 0.75, v + sv[1] * 0.75, R, R * 0.55, 0, 0, Math.PI * 2);
  else g.ellipse(u, v, R * 0.8, R * 0.45, 0, 0, Math.PI * 2);
  g.fill();
  const vr = Math.floor(hsh(id, 143) * 3), leaf = T.leaf.map((c, j) => c + (vr - 1) * (j === 1 ? 8 : 5));
  // which side the light comes from, on the screen
  const lx = L.sunK ? -(P(x + L.sun[0], y + L.sun[1], 0)[0] - u) / s : -0.6;
  if (T.cone) {
    const [ax, ay] = P(x, y, h), [bx, by] = P(x, y, 0.5);
    g.fillStyle = litC(leaf, 0.95);
    g.beginPath(); g.moveTo(ax, ay); g.lineTo(bx + R, by); g.ellipse(bx, by, R, R * 0.4, 0, 0, Math.PI); g.lineTo(ax, ay); g.fill();
    if (s > 1.6) {
      g.fillStyle = litC(leaf, 0.72);
      g.beginPath(); g.moveTo(ax, ay); g.lineTo(bx, by + R * 0.4); g.lineTo(bx + (lx > 0 ? -R : R), by); g.closePath(); g.fill();
    }
    return;
  }
  const [cx, cy] = P(x, y, h);
  if (s > 1.2) {
    const [tx, ty] = P(x, y, Math.max(0.5, h - r * (T.flat ? 0.2 : 0.7)));
    g.strokeStyle = litC([88, 72, 56], 1); g.lineWidth = Math.max(1, 0.3 * s);
    g.beginPath(); g.moveTo(u, v); g.lineTo(tx, ty); g.stroke();
  }
  const ry = T.flat ? 0.5 : 0.88;
  g.fillStyle = litC(leaf, 0.8);
  g.beginPath(); g.ellipse(cx, cy, R, R * ry, 0, 0, Math.PI * 2); g.fill();
  if (s > 1.2) {                      // the lit crown
    const ox = (lx > 0 ? 1 : -1) * R * 0.18;
    g.fillStyle = litC(leaf, 1.02);
    g.beginPath(); g.ellipse(cx + ox, cy - R * 0.16 * ry, R * 0.72, R * 0.66 * ry, 0, 0, Math.PI * 2); g.fill();
  }
  if (T.bloom && s > 2.5) {
    g.fillStyle = litC([214, 120, 160], 1);
    for (let k = 0; k < 6; k++) g.fillRect(cx + (hsh(id, 150 + k) - 0.5) * R * 1.4, cy + (hsh(id, 160 + k) - 0.5) * R * 1.2 * ry, Math.max(1, 0.3 * s), Math.max(1, 0.3 * s));
  }
}
function drawPole3D(g, p) {
  const s = S.view.s, [x, y, ang, nx2, ny2] = p;
  const H = 8.5, [u, v] = P(x, y, 0), [tu, tv] = P(x, y, H);
  g.strokeStyle = litC([90, 74, 58], 0.9); g.lineWidth = Math.max(1, 0.24 * s);
  g.beginPath(); g.moveTo(u, v); g.lineTo(tu, tv);
  const cxx = -Math.sin(ang) * 1.0, cyy = Math.cos(ang) * 1.0;
  let a = null, b = null;
  if (s > 1.4) {
    a = P(x - cxx, y - cyy, H - 0.6); b = P(x + cxx, y + cyy, H - 0.6);
    g.moveTo(a[0], a[1]); g.lineTo(b[0], b[1]);
  }
  g.stroke();
  if (nx2 != null) {                  // the wires to the next pole, sagging
    g.strokeStyle = "rgba(28,28,30,0.5)"; g.lineWidth = Math.max(0.5, 0.06 * s);
    g.beginPath();
    for (const o of s > 1.4 ? [-1, 1] : [0]) {
      const p0 = P(x + cxx * o, y + cyy * o, H - 0.6), p1 = P(nx2 + cxx * o, ny2 + cyy * o, H - 0.6), pm = P((x + nx2) / 2 + cxx * o, (y + ny2) / 2 + cyy * o, H - 2.2);
      g.moveTo(p0[0], p0[1]); g.quadraticCurveTo(2 * pm[0] - (p0[0] + p1[0]) / 2, 2 * pm[1] - (p0[1] + p1[1]) / 2, p1[0], p1[1]);
    }
    g.stroke();
  }
}
const FENCE = { wood: [[150, 134, 110], 1.8, 1], chain: [[150, 154, 156], 1.2, 0.3], picket: [[232, 228, 216], 1.0, 0.7] };
function drawSmall3D(g, it) {
  const s = S.view.s, kind = it[0];
  if (kind === "shrub") {
    const [, x, y, r, id] = it, [u, v] = P(x, y, r * 0.7), R = r * s;
    g.fillStyle = litC([62 + 10 * hsh(id, 1), 90, 52], 0.85);
    g.beginPath(); g.ellipse(u, v, R, R * 0.8, 0, 0, Math.PI * 2); g.fill();
    if (s > 3) { g.fillStyle = litC([80, 112, 62], 1); g.beginPath(); g.ellipse(u - R * 0.15, v - R * 0.2, R * 0.6, R * 0.45, 0, 0, Math.PI * 2); g.fill(); }
  } else if (kind === "mail") {
    const [, x, y] = it, [u, v] = P(x, y, 0), [tu, tv] = P(x, y, 1.1);
    g.strokeStyle = litC([90, 74, 58], 1); g.lineWidth = Math.max(1, 0.12 * s);
    g.beginPath(); g.moveTo(u, v); g.lineTo(tu, tv); g.stroke();
    g.fillStyle = litC([70, 72, 76], 1);
    g.fillRect(tu - 0.25 * s, tv - 0.3 * s, 0.5 * s, 0.32 * s);
  } else if (kind === "fence") {
    const [, x0, y0, x1, y1, st] = it, [col, h, op] = FENCE[st];
    const len = Math.hypot(x1 - x0, y1 - y0) || 1, nx = (y1 - y0) / len, ny = -(x1 - x0) / len;
    const a = P(x0, y0, 0), b = P(x1, y1, 0), c = P(x1, y1, h), d = P(x0, y0, h);
    g.fillStyle = litC(col, faceTone(Math.abs(nx), Math.abs(ny), 0), op);
    g.beginPath(); g.moveTo(a[0], a[1]); g.lineTo(b[0], b[1]); g.lineTo(c[0], c[1]); g.lineTo(d[0], d[1]); g.closePath(); g.fill();
    g.strokeStyle = litC(col, 0.7, Math.min(1, op + 0.3)); g.lineWidth = Math.max(0.5, 0.08 * s);
    g.beginPath(); g.moveTo(d[0], d[1]); g.lineTo(c[0], c[1]);
    if (s > 2.4) {                    // posts
      const n = Math.floor(len / 2.4);
      for (let k = 0; k <= n; k++) { const t = k / Math.max(1, n); g.moveTo(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t); g.lineTo(d[0] + (c[0] - d[0]) * t, d[1] + (c[1] - d[1]) * t); }
    }
    g.stroke();
  }
}
