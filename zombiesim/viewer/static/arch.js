"use strict";
// Buildings that say what they are. From each mapped outline, its floors and its use, a building is
// given a kind (house, barn, church, hospital, store...), roof, colours and details: a porch and a
// door on the side that faces its road, a steeple, an emergency canopy, garage bays, pumps under a
// canopy. Everything is fixed by the building's id, worked out once and kept, so a building looks
// the same all run, from any side. Nothing here changes the footprint, its place or its floors.

const B_NODRAW = new Set([22]);          // bunkers: underground
const ROOF_PITCH = { house: 0.62, farm: 0.7, cabin: 0.9, church: 1.0, barn: 0.75, shed: 0.42, nursing: 0.5, restaurant: 0.5, motel: 0.4, clinic: 0.45 };
const ROOF_RISE = { house: 3.4, house_big: 3.6, farm: 3.8, cabin: 3.4, church: 7.5, barn: 5.5, shed: 1.6, nursing: 3, restaurant: 2.6, motel: 2.4, clinic: 2.6 };
const C = {   // daylight colours
  siding: [[214, 208, 190], [190, 202, 200], [222, 212, 178], [186, 178, 166], [204, 184, 156], [176, 190, 174], [226, 222, 214], [168, 178, 194]],
  brick: [[164, 92, 72], [150, 84, 66], [176, 112, 86], [140, 100, 82]],
  shingle: [[88, 82, 80], [68, 70, 76], [104, 84, 70], [82, 90, 98], [116, 102, 90], [92, 72, 66]],
  tin: [[150, 156, 160], [168, 170, 168], [142, 96, 76], [120, 126, 132]],
  stucco: [[214, 204, 182], [198, 196, 188], [222, 214, 196], [190, 178, 160]],
  sign: [[176, 48, 40], [36, 92, 150], [40, 120, 80], [196, 140, 40], [110, 60, 120], [30, 30, 34]],
};
const pickC = (a, i, k) => a[Math.floor(hsh(i, k) * a.length)];
const jit = (c, i, k, amt) => c.map((v, j) => Math.max(0, Math.min(255, v + Math.round((hsh(i, k + j) - 0.5) * amt))));

// what a building is, from its use, its size and the landmarks the map names
function archKind(i) {
  const t = S.blds[i * 10 + 2], area = Math.abs(polyArea(footprint(i)));
  const role = S.poiRole && S.poiRole.get(i);
  if (role === "hospital") return "hospital";
  if (role === "sheriff") return "sheriff";
  if (role === "fire_station") return "fire";
  if (role === "main_pharmacy") return "pharmacy";
  if (role === "radio_station") return "radio";
  if (role === "water_plant") return "water";
  if (role === "marina") return "marina";
  if (role === "gunshop") return "gunshop";
  switch (t) {
    case 0: return area > 420 ? "house_big" : "house";
    case 1: return "apartment";
    case 2: return "farm";
    case 3: return "cabin";
    case 4: return "grocery";
    case 5: return area > 1800 ? "warehouse" : "store";
    case 6: return "pharmacy";
    case 7: return "gunshop";
    case 8: return "hospital";
    case 9: return "clinic";
    case 10: return "school";
    case 11: return "church";
    case 12: return "office";
    case 13: case 14: return "warehouse";
    case 15: return "sheriff";
    case 16: return "fire";
    case 17: return "gas";
    case 18: return "restaurant";
    case 19: return "radio";
    case 20: return "motel";
    case 21: return "nursing";
    case 23: return area > 220 ? "barn" : "shed";
    case 24: return "dock";
    default: return "store";
  }
}
function polyArea(pts) {
  let a = 0;
  for (let k = 0; k < pts.length; k++) { const p = pts[k], q = pts[(k + 1) % pts.length]; a += p[0] * q[1] - q[0] * p[1]; }
  return a / 2;
}

// a building's frame: its long axis, extents and how nearly a rectangle it is
function archFrame(i, pts) {
  const a = S.blds[i * 10 + 6];
  let ax = Math.cos(a), ay = Math.sin(a);
  let u0 = 1e9, u1 = -1e9, v0 = 1e9, v1 = -1e9, cx = 0, cy = 0;
  for (const p of pts) { cx += p[0]; cy += p[1]; }
  cx /= pts.length; cy /= pts.length;
  for (const p of pts) {
    const u = (p[0] - cx) * ax + (p[1] - cy) * ay, v = -(p[0] - cx) * ay + (p[1] - cy) * ax;
    u0 = Math.min(u0, u); u1 = Math.max(u1, u); v0 = Math.min(v0, v); v1 = Math.max(v1, v);
  }
  // the long axis along u
  if (v1 - v0 > u1 - u0) { [ax, ay] = [-ay, ax]; [u0, u1, v0, v1] = [v0, v1, -u1, -u0]; }
  const rect = Math.abs(polyArea(pts)) / Math.max(1, (u1 - u0) * (v1 - v0));
  const W = (u, v) => [cx + u * ax - v * ay, cy + u * ay + v * ax];
  return { cx, cy, ax, ay, u0, u1, v0, v1, rect, W };
}

// a face: 3D points, its outward normal, its colour, how it's lit
function mkFace(p, col, flat) {
  const [a, b, c] = [p[0], p[1], p[2]];
  const ux = b[0] - a[0], uy = b[1] - a[1], uz = b[2] - a[2], vx = c[0] - a[0], vy = c[1] - a[1], vz = c[2] - a[2];
  let nx = uy * vz - uz * vy, ny = uz * vx - ux * vz, nz = ux * vy - uy * vx;
  const l = Math.hypot(nx, ny, nz) || 1;
  nx /= l; ny /= l; nz /= l;
  return { p, n: [nx, ny, nz], col, flat };
}
// roofs: a gable or hip over a near-rectangle, else hipped toward a smaller copy of the outline
function roofFaces(F, pts, eave, pitchK, col, hip, maxRise) {
  const out = [], gables = [];
  const hv = (F.v1 - F.v0) / 2, vm = (F.v0 + F.v1) / 2, o = 0.35;
  const R = eave + Math.min(hv * pitchK, maxRise || 4);
  if (F.rect > 0.82 && pts.length <= 8) {
    const P3 = (u, v, z) => { const w = F.W(u, v); return [w[0], w[1], z]; };
    const ua = F.u0 - o, ub = F.u1 + o, va = F.v0 - o, vb = F.v1 + o;
    const ri = hip ? Math.min(hv, (F.u1 - F.u0) / 2 - 0.2) : 0;
    const ra = F.u0 + ri, rb = F.u1 - ri;
    out.push(mkFace([P3(ua, va, eave), P3(ub, va, eave), P3(hip ? rb : ub, vm, R), P3(hip ? ra : ua, vm, R)], col));
    out.push(mkFace([P3(ub, vb, eave), P3(ua, vb, eave), P3(hip ? ra : ua, vm, R), P3(hip ? rb : ub, vm, R)], col));
    if (hip) {
      out.push(mkFace([P3(ua, vb, eave), P3(ua, va, eave), P3(ra, vm, R)], col));
      out.push(mkFace([P3(ub, va, eave), P3(ub, vb, eave), P3(rb, vm, R)], col));
    } else {
      gables.push(mkFace([P3(F.u0, F.v1, eave), P3(F.u0, F.v0, eave), P3(F.u0, vm, R)], null));
      gables.push(mkFace([P3(F.u1, F.v0, eave), P3(F.u1, F.v1, eave), P3(F.u1, vm, R)], null));
    }
    for (const f of out) if (f.n[2] < 0) { f.p.reverse(); f.n = f.n.map((v) => -v); }
    for (const f of gables) {
      const c = [(f.p[0][0] + f.p[1][0]) / 2 - F.cx, (f.p[0][1] + f.p[1][1]) / 2 - F.cy];
      if (f.n[0] * c[0] + f.n[1] * c[1] < 0) { f.p.reverse(); f.n = f.n.map((v) => -v); }
    }
    return { faces: out, gables, top: R };
  }
  // an irregular outline: each edge slopes up to the outline shrunk toward its middle; kept low
  // where the outline folds in (an L or a T), so its slopes cannot cross
  const concave = Math.abs(polyArea(pts)) < 0.9 * Math.abs(polyArea(convexHull(pts)));
  const Rl = concave ? eave + Math.min(R - eave, 1.1) : R;
  const k = concave ? 0.7 : 0.42, inner = pts.map((p) => [F.cx + (p[0] - F.cx) * k, F.cy + (p[1] - F.cy) * k, Rl]);
  for (let j = 0; j < pts.length; j++) {
    const j2 = (j + 1) % pts.length;
    const f = mkFace([[pts[j][0], pts[j][1], eave], [pts[j2][0], pts[j2][1], eave], inner[j2], inner[j]], col);
    if (f.n[2] < 0) { f.p.reverse(); f.n = f.n.map((v) => -v); }
    out.push(f);
  }
  out.push(mkFace(inner.slice(), col, true));
  return { faces: out, gables, top: Rl };
}

// an oriented box as faces: centre (x, y), axis (ax, ay), half sizes, from z0 to z1
function boxFaces(x, y, ax, ay, hw, hd, z0, z1, col, topCol) {
  const c = [[-hw, -hd], [hw, -hd], [hw, hd], [-hw, hd]].map(([u, v]) => [x + u * ax - v * ay, y + u * ay + v * ax]);
  const f = [];
  for (let k = 0; k < 4; k++) {
    const a = c[k], b = c[(k + 1) % 4];
    const face = mkFace([[a[0], a[1], z0], [b[0], b[1], z0], [b[0], b[1], z1], [a[0], a[1], z1]], col);
    // outward: away from the box's middle
    if (face.n[0] * ((a[0] + b[0]) / 2 - x) + face.n[1] * ((a[1] + b[1]) / 2 - y) < 0) { face.p.reverse(); face.n = face.n.map((v) => -v); }
    f.push(face);
  }
  const top = mkFace(c.map((p) => [p[0], p[1], z1]), topCol || col, true);
  if (top.n[2] < 0) { top.p.reverse(); top.n = top.n.map((v) => -v); }
  f.push(top);
  return f;
}
// a flat slab (porch roof, canopy, deck), raised to z, thickness th
function slabFaces(F, u0, u1, v0, v1, z, th, col) {
  const c = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]].map(([u, v]) => F.W(u, v));
  const ux = (u0 + u1) / 2, vx = (v0 + v1) / 2, m = F.W(ux, vx);
  const d = F.ax, e = F.ay;
  return boxFaces(m[0], m[1], d, e, (u1 - u0) / 2, (v1 - v0) / 2, z - th, z, col);
}

// which footprint edge faces the road: its index, and where along it the door goes
function frontEdge(i, pts) {
  let fa = null;
  if (S.bfront) fa = S.bfront[i * 2];
  const fx = fa == null ? -Math.sin(S.blds[i * 10 + 6]) : Math.cos(fa), fy = fa == null ? Math.cos(S.blds[i * 10 + 6]) : Math.sin(fa);
  let best = -1, bd = -2, blen = 0;
  for (let k = 0; k < pts.length; k++) {
    const a = pts[k], b = pts[(k + 1) % pts.length];
    const ex = b[0] - a[0], ey = b[1] - a[1], len = Math.hypot(ex, ey);
    if (len < 1.5) continue;
    const d = (ey / len) * fx + (-ex / len) * fy;
    // a long wall that faces the road beats a short one that faces it a little better
    const score = d + Math.min(0.3, len / 60);
    if (score > bd) { bd = score; best = k; blen = len; }
  }
  return { k: best, fx, fy, len: blen };
}

// what is on the walls: [kind of window, spacing m, width, height, sill]; doors; a storefront
const WIN = {
  house: ["res", 3.6, 1.0, 1.15, 0.95], house_big: ["res", 3.4, 1.0, 1.15, 0.95], farm: ["res", 3.8, 0.9, 1.2, 0.95],
  cabin: ["res", 4.2, 0.8, 0.9, 1.0], nursing: ["res", 3.0, 1.1, 1.1, 0.95], motel: ["res", 3.2, 0.9, 0.9, 1.1],
  apartment: ["res", 2.8, 1.1, 1.2, 0.9], school: ["band", 2.0, 1.5, 1.4, 0.9], hospital: ["band", 2.0, 1.4, 1.3, 1.0],
  clinic: ["band", 2.4, 1.3, 1.2, 1.0], office: ["band", 1.8, 1.4, 1.5, 0.8], sheriff: ["res", 2.8, 1.0, 1.4, 1.0],
  church: ["tall", 3.2, 0.7, 2.8, 1.0], store: ["shop", 3.0, 1.0, 1.0, 1.4], grocery: ["shop", 3.0, 1.0, 1.0, 1.4],
  pharmacy: ["shop", 3.0, 1.0, 1.0, 1.4], gunshop: ["shop", 3.0, 0.9, 0.9, 1.4], restaurant: ["shop", 3.0, 1.2, 1.2, 1.0],
  gas: ["shop", 3.0, 1.0, 1.0, 1.4], warehouse: ["high", 8.0, 1.4, 0.6, 4.2], fire: ["res", 3.0, 1.0, 1.0, 1.2],
  radio: ["res", 3.0, 0.9, 0.9, 1.1], water: ["high", 6.0, 1.0, 0.6, 2.6], barn: ["none"], shed: ["none"], dock: ["none"], marina: ["shop", 3.0, 1.0, 1.0, 1.2],
};

// everything about how building i looks, worked out once
function arch(i) {
  if (!S.archC || S.archC.length !== S.nb) S.archC = new Array(S.nb);
  let A = S.archC[i];
  if (A) return A;
  const Bl = S.blds, pts = footprint(i);
  const kind = archKind(i), floors = Math.max(1, Bl[i * 10 + 3]);
  const F = archFrame(i, pts);
  const fe = frontEdge(i, pts);
  let wall, roof, trim = [236, 232, 222], accent = null;
  switch (kind) {
    case "house": case "house_big":
      wall = hsh(i, 30) < 0.22 ? pickC(C.brick, i, 31) : pickC(C.siding, i, 31); roof = pickC(C.shingle, i, 32); break;
    case "farm": wall = hsh(i, 30) < 0.6 ? [226, 222, 210] : pickC(C.siding, i, 31); roof = pickC(C.tin, i, 32); break;
    case "cabin": wall = [138, 98, 66]; roof = [72, 84, 64]; trim = [96, 70, 50]; break;
    case "barn": wall = hsh(i, 30) < 0.55 ? [150, 62, 48] : [146, 140, 128]; roof = pickC(C.tin, i, 32); trim = [222, 216, 204]; break;
    case "shed": wall = hsh(i, 30) < 0.5 ? [160, 164, 166] : [132, 110, 86]; roof = pickC(C.tin, i, 32); break;
    case "apartment": wall = hsh(i, 30) < 0.5 ? pickC(C.brick, i, 31) : pickC(C.stucco, i, 31); roof = [112, 112, 112]; break;
    case "nursing": wall = [218, 210, 192]; roof = [96, 92, 90]; trim = [120, 150, 160]; break;
    case "motel": wall = [222, 206, 170]; roof = [120, 110, 100]; accent = [60, 120, 140]; break;
    case "hospital": wall = [228, 228, 222]; roof = [176, 178, 178]; trim = [60, 130, 140]; accent = [204, 40, 40]; break;
    case "clinic": wall = [222, 224, 220]; roof = [120, 124, 128]; trim = [70, 110, 160]; accent = [204, 40, 40]; break;
    case "church": wall = hsh(i, 30) < 0.5 ? [232, 228, 218] : pickC(C.brick, i, 31); roof = [70, 66, 66]; trim = [240, 238, 232]; break;
    case "school": wall = [168, 94, 72]; roof = [150, 150, 146]; trim = [232, 220, 190]; accent = [40, 70, 120]; break;
    case "fire": wall = [150, 66, 54]; roof = [130, 130, 128]; trim = [236, 232, 222]; accent = [196, 40, 34]; break;
    case "sheriff": wall = [204, 188, 152]; roof = [132, 126, 116]; trim = [232, 226, 212]; accent = [40, 56, 96]; break;
    case "pharmacy": wall = [214, 206, 188]; roof = [140, 140, 136]; accent = [40, 140, 80]; break;
    case "grocery": wall = [200, 192, 176]; roof = [150, 150, 148]; accent = [184, 44, 38]; break;
    case "gunshop": wall = [150, 140, 120]; roof = [110, 108, 104]; accent = [30, 30, 34]; break;
    case "gas": wall = [232, 232, 228]; roof = [190, 190, 188]; accent = hsh(i, 33) < 0.5 ? [190, 40, 36] : [30, 90, 160]; break;
    case "restaurant": wall = pickC(C.stucco, i, 31); roof = [120, 70, 60]; accent = pickC(C.sign, i, 33); break;
    case "warehouse": wall = jit([150, 158, 164], i, 34, 18); roof = [176, 178, 176]; trim = [110, 116, 122]; break;
    case "office": wall = pickC(C.stucco, i, 31); roof = [140, 140, 140]; trim = [70, 90, 110]; break;
    case "radio": wall = [200, 198, 190]; roof = [140, 140, 140]; break;
    case "water": wall = [190, 192, 186]; roof = [150, 152, 150]; break;
    case "dock": case "marina": wall = [130, 104, 78]; roof = [110, 88, 66]; break;
    default: wall = pickC(C.stucco, i, 31); roof = [146, 144, 140]; accent = pickC(C.sign, i, 33);
  }
  wall = jit(wall, i, 40, 12); roof = jit(roof, i, 43, 10);
  const pitchK = ROOF_PITCH[kind === "house_big" ? "house" : kind];
  const pitched = pitchK != null && F.v1 - F.v0 < 26;
  const eave = kind === "dock" ? 0.6 : kind === "shed" ? 2.4 : kind === "barn" ? 4.2 : pitched ? floors * FLOOR_M + 0.3 : floors * FLOOR_M + 1.0;
  A = { kind, wall, roof, trim, accent, F, fe, eave, top: eave, faces: [], gables: [], parts: [], win: WIN[kind] || WIN.store, floors };
  if (pitched) {
    const r = roofFaces(F, pts, eave, pitchK, roof, kind === "house_big" || kind === "nursing" || (kind === "house" && hsh(i, 35) < 0.35), ROOF_RISE[kind]);
    A.faces = r.faces; A.gables = r.gables; A.top = r.top;
  } else {
    // a flat roof inside a low parapet
    A.faces = [mkFace(pts.map((p) => [p[0], p[1], eave]), roof, true)];
    if (A.faces[0].n[2] < 0) { A.faces[0].p.reverse(); A.faces[0].n = A.faces[0].n.map((v) => -v); }
    A.parapet = kind !== "dock";
  }
  archDetails(i, A, pts);
  S.archC[i] = A;
  return A;
}

// the extras that make a kind of building that kind: [faces, where they stand] (drawn before or
// after the building by where they stand)
function archDetails(i, A, pts) {
  const F = A.F, fe = A.fe, kind = A.kind, P2 = A.parts;
  const add = (faces, x, y) => P2.push({ faces, x, y });
  const fk = fe.k;
  // the front wall's frame: along it (tx, ty), out from it (fx, fy), its middle (mx, my)
  let tx = 1, ty = 0, nx = 0, ny = -1, mx = F.cx, my = F.cy, flen = 0;
  if (fk >= 0) {
    const a = pts[fk], b = pts[(fk + 1) % pts.length];
    flen = Math.hypot(b[0] - a[0], b[1] - a[1]);
    tx = (b[0] - a[0]) / flen; ty = (b[1] - a[1]) / flen; nx = ty; ny = -tx;
    mx = (a[0] + b[0]) / 2; my = (a[1] + b[1]) / 2;
  }
  A.front = { tx, ty, nx, ny, mx, my, len: flen };
  const at = (along, out) => [mx + tx * along + nx * out, my + ty * along + ny * out];
  const box = (along, out, hw, hd, z0, z1, col, top) => { const [x, y] = at(along, out); add(boxFaces(x, y, tx, ty, hw, hd, z0, z1, col, top), x, y); };
  const post = (along, out, z1, col) => box(along, out, 0.09, 0.09, 0, z1, col);
  const roofUnits = (n, col) => {
    for (let k = 0; k < n; k++) {
      const u = F.u0 + (F.u1 - F.u0) * (0.2 + 0.6 * hsh(i, 70 + k)), v = F.v0 + (F.v1 - F.v0) * (0.25 + 0.5 * hsh(i, 80 + k));
      const [x, y] = F.W(u, v);
      add(boxFaces(x, y, F.ax, F.ay, 0.9 + hsh(i, 90 + k), 0.7, A.eave, A.eave + 1.0, col || [168, 170, 172]), x, y);
    }
  };
  if (fk < 0) return;
  switch (kind) {
    case "house": case "house_big": case "farm": case "nursing": {
      if (hsh(i, 50) < (kind === "farm" ? 0.85 : 0.6) && flen > 6) {          // a porch
        const w = Math.min(flen * 0.7, 9) / 2, d = kind === "farm" ? 2.4 : 1.9, z = 2.6;
        const [x, y] = at(0, d / 2);
        add(boxFaces(x, y, tx, ty, w, d / 2, 0, 0.3, litSafe([150, 130, 106])), x, y);
        add(boxFaces(x, y, tx, ty, w + 0.2, d / 2 + 0.2, z, z + 0.18, A.roof), x, y);
        post(-w + 0.2, d - 0.15, z, A.trim); post(w - 0.2, d - 0.15, z, A.trim);
      }
      if ((kind === "house" || kind === "house_big") && hsh(i, 51) < 0.35) {    // a chimney
        const [x, y] = F.W(F.u0 + (F.u1 - F.u0) * 0.2, (F.v0 + F.v1) / 2 + 0.8);
        add(boxFaces(x, y, F.ax, F.ay, 0.45, 0.45, A.eave, A.top + 0.6, [150, 90, 72]), x, y);
      }
      break;
    }
    case "cabin": {
      const [x, y] = F.W(F.u1 - 0.8, (F.v0 + F.v1) / 2);
      add(boxFaces(x, y, F.ax, F.ay, 0.5, 0.5, 0, A.top + 0.7, [120, 116, 110]), x, y);     // a stone chimney
      const w = Math.min(flen * 0.8, 8) / 2;
      const [px, py] = at(0, 1.2);
      add(boxFaces(px, py, tx, ty, w, 1.2, 0, 0.5, [128, 96, 66]), px, py);                   // a deck
      break;
    }
    case "church": {                                                    // a steeple at the front
      const [x, y] = at(0, -2.2);
      const h0 = A.eave + 3.5;
      add(boxFaces(x, y, tx, ty, 1.6, 1.6, 0, h0, A.wall, A.trim), x, y);
      add(boxFaces(x, y, tx, ty, 1.2, 1.2, h0, h0 + 2.2, A.trim), x, y);
      const top = h0 + 2.2, sp = [];
      const c4 = [[-1.3, -1.3], [1.3, -1.3], [1.3, 1.3], [-1.3, 1.3]].map(([u, v]) => [x + u * tx - v * ty, y + u * ty + v * tx, top]);
      for (let k = 0; k < 4; k++) {
        const f = mkFace([c4[k], c4[(k + 1) % 4], [x, y, top + 6.5]], [60, 58, 60]);
        if (f.n[0] * ((c4[k][0] + c4[(k + 1) % 4][0]) / 2 - x) + f.n[1] * ((c4[k][1] + c4[(k + 1) % 4][1]) / 2 - y) < 0) { f.p.reverse(); f.n = f.n.map((v) => -v); }
        sp.push(f);
      }
      add(sp, x, y);
      add([], x, y); A.cross = [x, y, top + 6.5];
      break;
    }
    case "hospital": {                                                  // the emergency entrance, under a canopy
      const w = Math.min(flen * 0.35, 9) / 2, d = 6;
      const [x, y] = at(flen * 0.18, d / 2);
      add(boxFaces(x, y, tx, ty, w, d / 2, 3.8, 4.2, [236, 236, 232], [222, 222, 218]), x, y);
      post(flen * 0.18 - w + 0.3, d - 0.3, 3.8, [200, 200, 196]); post(flen * 0.18 + w - 0.3, d - 0.3, 3.8, [200, 200, 196]);
      // the plant on the roof grows with the building: air handlers, and a lift motor room or two
      const big = (F.u1 - F.u0) * (F.v1 - F.v0);
      roofUnits(Math.min(14, 4 + Math.floor(big / 900)), [190, 192, 194]);
      for (let k = 0; k < Math.min(3, Math.floor(big / 2500)); k++) {
        const [x, y] = F.W(F.u0 + (F.u1 - F.u0) * (0.3 + 0.4 * hsh(i, 96 + k)), F.v0 + (F.v1 - F.v0) * (0.3 + 0.4 * hsh(i, 98 + k)));
        add(boxFaces(x, y, F.ax, F.ay, 2.6, 2.0, A.eave, A.eave + 3.0, [206, 206, 200], [184, 186, 186]), x, y);
      }
      A.sign = { along: -flen * 0.18, z: A.eave - 1.9, w: Math.min(16, flen * 0.35), h: 1.6, col: [236, 236, 232], mark: "cross", text: "HOSPITAL" };
      A.helipad = F.u1 - F.u0 > 40;
      A.roofCross = F.u1 - F.u0 > 25;                                 // read from the air: a red cross on the roof
      break;
    }
    case "clinic":
      A.sign = { along: 0, z: Math.min(A.eave - 0.8, 3.2), w: Math.min(6, flen * 0.4), h: 0.8, col: [236, 236, 232], mark: "cross", text: "CLINIC" };
      roofUnits(1);
      break;
    case "pharmacy":
      A.sign = { along: 0, z: 3.4, w: Math.min(8, flen * 0.5), h: 0.9, col: A.accent, mark: "gcross", text: "PHARMACY" };
      roofUnits(2);
      break;
    case "grocery":
      A.sign = { along: 0, z: 3.6, w: Math.min(14, flen * 0.6), h: 1.2, col: A.accent, text: "GROCERY" };
      roofUnits(Math.min(10, 4 + Math.floor((F.u1 - F.u0) * (F.v1 - F.v0) / 700))); box(flen * 0.38, 3, 1.4, 1.2, 0, 1.3, [120, 124, 120]);   // a dumpster round the side
      break;
    case "store": case "gunshop": case "restaurant":
      A.sign = { along: 0, z: 3.3, w: Math.min(9, flen * 0.55), h: 0.9, col: A.accent || pickC(C.sign, i, 33), text: kind === "gunshop" ? "GUNS" : kind === "restaurant" ? "CAFE" : null };
      if (kind === "restaurant" || hsh(i, 52) < 0.4) box(0, 0.8, Math.min(flen * 0.35, 5), 0.8, 2.5, 2.7, A.accent || [150, 50, 40]);   // an awning
      roofUnits(1 + Math.floor(hsh(i, 53) * 2));
      break;
    case "gas": {                                                       // pumps under a canopy, out by the road
      // out front if there is room before the road, else beside the shop or behind it: wherever
      // the whole canopy stays clear of the road
      const w = Math.min(10, Math.max(6, flen * 0.7)) / 2, sd = hsh(i, 36) < 0.5 ? -1 : 1;
      let depth = 0;
      for (const p of pts) depth = Math.max(depth, -((p[0] - mx) * nx + (p[1] - my) * ny));
      const side = flen / 2 + w + 1.2;
      const cand = [[0, 7], [0, 4.5], [sd * side, 3], [-sd * side, 3], [sd * side, -depth / 2], [-sd * side, -depth / 2], [0, -depth - 4.5]];
      let al = 0, d = 4.5, room = -1e9;
      for (const [a, o] of cand) {             // the first with room for it all, else the roomiest
        const [x, y] = at(a, o), r = roadEdgeDist(x, y) - Math.hypot(w, 3) - 0.8;
        if (r > room) { room = r; al = a; d = o; }
        if (r > 0) break;
      }
      const [x, y] = at(al, d);
      add(boxFaces(x, y, tx, ty, w, 3.0, 4.6, 5.3, [238, 238, 234], A.accent), x, y);
      for (const s of [-1, 1]) for (const q of [-1, 1]) post(al + s * (w - 0.6), d + q * 2.0, 4.6, [210, 210, 206]);
      for (const s of [-0.5, 0.5]) box(al + s * w, d, 0.35, 0.5, 0, 1.5, [200, 60, 50], [230, 230, 226]);
      A.sign = { along: 0, z: 3.0, w: Math.min(6, flen * 0.5), h: 0.7, col: A.accent, text: "FUEL" };
      break;
    }
    case "fire": {
      A.bays = 2 + Math.floor(hsh(i, 54) * 2);
      A.sign = { along: 0, z: A.eave - 0.9, w: Math.min(10, flen * 0.6), h: 0.7, col: [236, 232, 222], text: "FIRE DEPT" };
      break;
    }
    case "sheriff": {
      A.sign = { along: 0, z: Math.min(A.eave - 0.8, 3.6), w: Math.min(10, flen * 0.6), h: 0.8, col: A.accent, text: "SHERIFF" };
      const [x, y] = at(flen * 0.3, 5);                                 // a flagpole
      add(boxFaces(x, y, tx, ty, 0.07, 0.07, 0, 9, [210, 210, 206]), x, y);
      add(boxFaces(...at(flen * 0.3 + 0.9, 5), tx, ty, 0.8, 0.03, 7.6, 8.8, [178, 40, 44]), ...at(flen * 0.3 + 0.9, 5));
      break;
    }
    case "school":
      A.sign = { along: 0, z: Math.min(A.eave - 0.8, 3.4), w: Math.min(10, flen * 0.4), h: 0.8, col: A.trim, text: "SCHOOL" };
      roofUnits(3);
      break;
    case "warehouse":
      A.doors = 1 + Math.min(4, Math.floor(flen / 14));
      roofUnits(Math.min(6, 2 + Math.floor((F.u1 - F.u0) / 25)), [180, 182, 184]);
      break;
    case "office": case "apartment": case "motel":
      roofUnits(kind === "office" ? 2 : 1);
      if (kind === "apartment") A.balconies = true;
      break;
    case "radio": {                                                     // a lattice mast
      const [x, y] = F.W(F.u1 + 6, 0);
      A.mast = [x, y, 38];
      add([], x, y);
      break;
    }
    case "water": {                                                     // tanks beside the plant
      for (let k = 0; k < 3; k++) {
        const [x, y] = F.W(F.u1 + 7 + k * 9, (hsh(i, 60 + k) - 0.5) * 4);
        A.tanks = A.tanks || [];
        A.tanks.push([x, y, 3.6, 4 + 2 * hsh(i, 63 + k)]);
        add([], x, y);
      }
      break;
    }
    case "barn":
      A.bigDoor = true;
      break;
    case "marina": case "dock": {                                       // a pier out from the front
      const L = 14;
      const [x, y] = at(0, L / 2);
      add(boxFaces(x, y, tx, ty, 1.2, L / 2, 0.2, 0.6, [146, 118, 86]), x, y);
      break;
    }
  }
}
// a colour that is just a colour (kept as a hook if details later want their own light)
function litSafe(c) { return c; }

// ------------------------------------------------------------------ drawing
// is a face toward the viewer: its normal against the direction the screen looks from
function faceVisible(n) {
  const T = S.T, k = S.k;
  return -T.c * k * n[0] - T.a * k * n[1] + T.det * n[2] > 1e-6;
}
// how bright a face is: the sun's side by day, the north-west at night
function faceTone(nx, ny, nz) {
  const L = S.L || NO_LIGHT;
  const flat = 0.7 + 0.1 * (ny - nx) / Math.SQRT2 * (1 - nz) + 0.22 * nz;
  if (!L.sunK) return flat * 0.96;
  const ca = Math.cos(L.sunAlt), sa = Math.sin(L.sunAlt);
  const d = Math.max(0, nx * L.sun[0] * ca + ny * L.sun[1] * ca + nz * sa);
  return flat * (1 - L.sunK) + (0.56 + 0.52 * d) * L.sunK;
}
function drawFace(g, f, col, out) {
  if (!faceVisible(f.n)) return false;
  const p = f.p;
  g.beginPath();
  let q = P(p[0][0], p[0][1], p[0][2]);
  g.moveTo(q[0], q[1]);
  if (out) out.push(q);
  for (let k = 1; k < p.length; k++) { q = P(p[k][0], p[k][1], p[k][2]); g.lineTo(q[0], q[1]); if (out) out.push(q); }
  g.closePath();
  const key = (S.L || NO_LIGHT).key;
  if (f._k !== key || f._c !== col) {      // its colour under this light, kept while the light holds
    f._k = key; f._c = col;
    f._fs = litWarm(col || f.col, faceTone(f.n[0], f.n[1], f.n[2]), f.n[2] < 0.9 ? sunWarm(f.n[0], f.n[1]) * (1 - f.n[2]) : 0);
  }
  g.fillStyle = f._fs;
  g.fill();
  return true;
}
// a sign on the front wall: a panel, a cross, a word when close enough to read
function drawSign(g, A, s) {
  const sg = A.sign, fr = A.front;
  if (!sg || s < 1.2) return;
  const x0 = fr.mx + fr.tx * (sg.along - sg.w / 2) + fr.nx * 0.08, y0 = fr.my + fr.ty * (sg.along - sg.w / 2) + fr.ny * 0.08;
  const x1 = x0 + fr.tx * sg.w, y1 = y0 + fr.ty * sg.w;
  if (!faceVisible([fr.nx, fr.ny, 0])) return;
  const q = [P(x0, y0, sg.z), P(x1, y1, sg.z), P(x1, y1, sg.z + sg.h), P(x0, y0, sg.z + sg.h)];
  poly(g, q);
  g.fillStyle = litRGB(sg.col, 1);
  g.fill();
  const cx = (q[0][0] + q[2][0]) / 2, cy = (q[0][1] + q[2][1]) / 2, hgt = Math.abs(q[2][1] - q[1][1]);
  if (sg.mark === "cross" || sg.mark === "gcross") {
    const r = hgt * 0.38, cxx = sg.text && s > 3 ? (q[0][0] * 0.82 + q[1][0] * 0.18) : cx, cyy = sg.text && s > 3 ? (q[0][1] * 0.82 + q[1][1] * 0.18) - hgt / 2 : cy;
    g.fillStyle = sg.mark === "gcross" ? "#f2f2ee" : litRGB(A.accent || [204, 40, 40], 1);
    g.fillRect(cxx - r, cyy - r / 3, 2 * r, 2 * r / 3);
    g.fillRect(cxx - r / 3, cyy - r, 2 * r / 3, 2 * r);
  }
  if (sg.text && s > 3) {
    const fs = Math.max(7, Math.min(16, hgt * 0.62));
    g.font = `700 ${fs}px system-ui, sans-serif`; g.textAlign = "center";
    const dark = sg.col[0] + sg.col[1] + sg.col[2] > 450;
    g.fillStyle = dark ? litRGB([40, 44, 48], 1) : "rgba(250,248,240,0.92)";
    g.fillText(sg.text, cx + (sg.mark ? hgt * 0.4 : 0), cy + fs * 0.35);
  }
}
// openings on one wall: windows by the building's kind, doors and storefronts on the front.
// (ax, ay) to (bx, by) is the wall, n its outward normal; lit is the night window colour or null
function drawOpenings(g, i, A, k, ax, ay, bx, by, len, h, s, winLit, glass, boarded) {
  const isFront = k === A.fe.k, w = A.win, kind = A.kind;
  const ex = (bx - ax) / len, ey = (by - ay) / len;
  const quad = (u0, u1, z0, z1) => {
    const p0 = P(ax + ex * u0, ay + ey * u0, z0), p1 = P(ax + ex * u1, ay + ey * u1, z0);
    const p2 = P(ax + ex * u1, ay + ey * u1, z1), p3 = P(ax + ex * u0, ay + ey * u0, z1);
    g.beginPath(); g.moveTo(p0[0], p0[1]); g.lineTo(p1[0], p1[1]); g.lineTo(p2[0], p2[1]); g.lineTo(p3[0], p3[1]); g.closePath();
    return p0;
  };
  const lit = (u, fl) => winLit && hsh(i * 31 + k, fl * 7 + Math.round(u)) >= 0.25;
  const style = w[0];
  // the front: a door, a storefront, bays
  let skip0 = -1, skip1 = -1;
  if (isFront && s > 1.2) {
    const mid = len / 2;
    if (style === "shop" || kind === "hospital" || kind === "clinic" || kind === "office" || kind === "school" || kind === "sheriff") {
      const half = style === "shop" ? Math.min(len * 0.38, 7) : 1.4;
      quad(mid - half, mid + half, 0.15, style === "shop" ? 2.6 : 2.4);
      g.fillStyle = winLit ? winLit : litRGB([96, 124, 140], 1);
      g.fill();
      g.strokeStyle = litRGB([60, 64, 68], 1); g.lineWidth = Math.max(0.6, 0.08 * s); g.stroke();
      skip0 = mid - half - 0.5; skip1 = mid + half + 0.5;
    } else if (kind === "fire" || kind === "warehouse") {
      const n = kind === "fire" ? A.bays : A.doors, dw = kind === "fire" ? 3.4 : 4.0, gap = Math.min(len / n, dw + 1.6);
      for (let j = 0; j < n; j++) {
        const c = mid + (j - (n - 1) / 2) * gap;
        quad(c - dw / 2, c + dw / 2, 0, kind === "fire" ? 3.6 : 4.2);
        g.fillStyle = litRGB(kind === "fire" ? [232, 230, 224] : [104, 110, 116], 1); g.fill();
        g.strokeStyle = litRGB(kind === "fire" ? A.accent : [80, 84, 88], 1); g.lineWidth = Math.max(0.8, 0.12 * s); g.stroke();
      }
      skip0 = mid - n * gap / 2; skip1 = mid + n * gap / 2;
    } else if (kind === "barn" || kind === "shed") {
      const dw = kind === "barn" ? 3.6 : 1.4;
      quad(mid - dw / 2, mid + dw / 2, 0, kind === "barn" ? 3.6 : 2.0);
      g.fillStyle = litRGB(kind === "barn" ? [120, 46, 36] : [90, 84, 78], 0.85); g.fill();
      if (kind === "barn" && s > 2) { g.strokeStyle = litRGB(A.trim, 1); g.lineWidth = Math.max(0.6, 0.1 * s); g.stroke(); }
      return;
    } else {
      // a front door, off centre in a house
      const c = kind === "church" ? mid : mid + (hsh(i, 55) - 0.5) * len * 0.3, dw = kind === "church" ? 2.0 : 1.0;
      quad(c - dw / 2, c + dw / 2, 0, kind === "church" ? 3.0 : 2.1);
      // the door: shut, left open, or broken in (history.js)
      g.fillStyle = A.broken ? "rgb(16,14,12)" : A.ajar ? litRGB([34, 30, 26], 1) : litRGB(kind === "church" ? [110, 70, 50] : pickC([[110, 74, 52], [60, 70, 90], [140, 40, 36], [60, 80, 60], [226, 222, 214]], i, 56), 1);
      g.fill();
      if (A.broken && s > 2) { g.strokeStyle = litRGB([150, 116, 80], 1); g.lineWidth = Math.max(0.8, 0.1 * s); g.stroke(); }
      skip0 = c - dw / 2 - 0.4; skip1 = c + dw / 2 + 0.4;
    }
  }
  if (style === "none" || s < 1.2 && !winLit) return;
  // windows, a row on each floor: the dark ones, the lit ones and the boards each one path
  const sp = w[1], ww = w[2], wh = w[3], sill = w[4];
  const n = Math.max(1, Math.floor(len / sp));
  const rows = style === "high" ? 1 : A.floors;
  const far = s < 1.6, pg = new Path2D(), pl = new Path2D(), pk = new Path2D(), pb = boarded && s > 2 ? new Path2D() : null;
  let ng = 0, nl = 0, nk = 0;
  for (let fl = 0; fl < rows; fl++) {
    const z0 = fl * FLOOR_M + sill, z1 = z0 + wh;
    if (z1 > h - 0.15) break;
    if (style === "shop" && fl === 0 && !isFront && hsh(i * 7 + k, 3) < 0.6) continue;
    for (let j = 0; j < n; j++) {
      const u = (j + 0.5) * len / n;
      if (fl === 0 && u > skip0 && u < skip1) continue;
      if (u - ww / 2 < 0.3 || u + ww / 2 > len - 0.3) continue;
      const out = A.brokenFrac > 0 && hsh(i * 31 + k, fl * 17 + j + 5) < A.brokenFrac;   // put in
      const on = !out && lit(u, fl), path = out ? pk : on ? pl : pg;
      if (out) nk++; else if (on) nl++; else ng++;
      if (far) {                         // far: a dot of light or glass
        const q = P(ax + ex * u, ay + ey * u, (z0 + z1) / 2), sz = Math.max(1.1, 0.9 * s);
        path.rect(q[0] - sz / 2, q[1] - sz / 2, sz, sz * 1.2);
        continue;
      }
      const p0 = P(ax + ex * (u - ww / 2), ay + ey * (u - ww / 2), z0), p1 = P(ax + ex * (u + ww / 2), ay + ey * (u + ww / 2), z0);
      const dz = (z1 - z0) * S.k * s;
      path.moveTo(p0[0], p0[1]); path.lineTo(p1[0], p1[1]); path.lineTo(p1[0], p1[1] - dz); path.lineTo(p0[0], p0[1] - dz); path.closePath();
      if (pb && fl === 0) {
        // planks nailed across, past the frame on both sides and a little askew
        const ox = (p1[0] - p0[0]) * 0.18, oy = (p1[1] - p0[1]) * 0.18;
        for (const [fz, tw] of [[0.3, 0.06], [0.72, -0.05]]) {
          const y = -dz * fz, t = dz * tw;
          pb.moveTo(p0[0] - ox, p0[1] - oy + y + t); pb.lineTo(p1[0] + ox, p1[1] + oy + y - t);
        }
      }
    }
  }
  if (ng) { g.fillStyle = glass; g.fill(pg); }
  if (nk) {                                  // the panes gone: dark holes with a jag of glass left in them
    g.fillStyle = "rgb(14,14,16)"; g.fill(pk);
    if (!far) { g.strokeStyle = "rgba(200,214,222,0.55)"; g.lineWidth = Math.max(0.5, 0.05 * s); g.stroke(pk); }
  }
  if (nl) { g.fillStyle = winLit; g.fill(pl); }
  if (!far && s > 3) {
    g.strokeStyle = litRGB(A.trim, 0.95); g.lineWidth = Math.max(0.6, 0.09 * s);
    if (ng) g.stroke(pg);
    if (nl) g.stroke(pl);
  }
  if (pb) { g.strokeStyle = litRGB([168, 132, 92], 1); g.lineWidth = Math.max(1, 0.22 * s); g.stroke(pb); }
  // balconies: a slab and a rail at each upper floor, between the windows
  if (A.balconies && s > 2 && (k % 2 === 0 || isFront)) {
    for (let fl = 1; fl < A.floors; fl++) {
      for (let j = 0; j < n; j += 2) {
        const u = (j + 0.5) * len / n, z = fl * FLOOR_M;
        const nx = ey, ny = -ex, d = 1.1;
        const a0 = [ax + ex * (u - 1), ay + ey * (u - 1)], a1 = [ax + ex * (u + 1), ay + ey * (u + 1)];
        const p = [P(a0[0], a0[1], z), P(a1[0], a1[1], z), P(a1[0] + nx * d, a1[1] + ny * d, z), P(a0[0] + nx * d, a0[1] + ny * d, z)];
        poly(g, p); g.fillStyle = litRGB([170, 168, 162], 0.9); g.fill();
        const r = [P(a0[0] + nx * d, a0[1] + ny * d, z + 1), P(a1[0] + nx * d, a1[1] + ny * d, z + 1)];
        g.strokeStyle = litRGB([60, 62, 66], 1); g.lineWidth = Math.max(0.6, 0.08 * s);
        g.beginPath(); g.moveTo(p[3][0], p[3][1]); g.lineTo(r[0][0], r[0][1]); g.lineTo(r[1][0], r[1][1]); g.lineTo(p[2][0], p[2][1]); g.stroke();
      }
    }
  }
}
// extras that are not faces: a radio mast, water tanks, a church's cross, a helipad
function drawSpecials(g, A, s, dark) {
  if (A.mast) {
    const [x, y, h] = A.mast, b = P(x, y, 0), t = P(x, y, h), w = Math.max(1, 0.5 * s);
    g.strokeStyle = litRGB([190, 70, 60], 1); g.lineWidth = Math.max(0.8, 0.12 * s);
    g.beginPath(); g.moveTo(b[0] - w, b[1]); g.lineTo(t[0], t[1]); g.lineTo(b[0] + w, b[1]);
    for (let k = 1; k < 8; k++) { const q = P(x, y, h * k / 8), r = w * (1 - k / 8); g.moveTo(q[0] - r, q[1]); g.lineTo(q[0] + r, q[1]); }
    g.stroke();
    if (dark > 0.1) { g.fillStyle = `rgba(255,60,40,${0.5 + 0.5 * Math.sin(performance.now() / 500)})`; g.beginPath(); g.arc(t[0], t[1], Math.max(1.5, 0.3 * s), 0, Math.PI * 2); g.fill(); }
  }
  if (A.tanks) for (const [x, y, r, h] of A.tanks) {
    const b = P(x, y, 0), t = P(x, y, h), R = r * s, ry = R * (1 - 0.5 * S.k);
    g.fillStyle = litRGB([196, 198, 194], 0.82);
    g.fillRect(b[0] - R, t[1], 2 * R, b[1] - t[1]);
    g.beginPath(); g.ellipse(b[0], b[1], R, ry, 0, 0, Math.PI); g.fill();
    g.fillStyle = litRGB([210, 212, 208], 1);
    g.beginPath(); g.ellipse(t[0], t[1], R, ry, 0, 0, Math.PI * 2); g.fill();
  }
  if (A.cross && s > 1.5) {
    const [x, y, z] = A.cross, q = P(x, y, z), r = Math.max(2, 0.7 * s);
    g.strokeStyle = litRGB([236, 232, 220], 1); g.lineWidth = Math.max(1, 0.15 * s);
    g.beginPath(); g.moveTo(q[0], q[1]); g.lineTo(q[0], q[1] - 2 * r); g.moveTo(q[0] - r * 0.6, q[1] - r * 1.4); g.lineTo(q[0] + r * 0.6, q[1] - r * 1.4); g.stroke();
  }
}

// how tall a building stands, roof included (for its shadow)
function archTop(i) {
  const A = arch(i);
  return A.eave + (A.top - A.eave) * 0.6;
}
