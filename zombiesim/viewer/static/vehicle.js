"use strict";
// Vehicles (overhaul task 10).
//
// What the sim knows about a car on the screen: who is in it (the frames' in-a-car flag), where it is
// and which way it is going, and, from the events, where cars were left on the road (and by whom, in
// which vehicle) and where the sheriff put his roadblocks. Everything else is ours, fixed by id:
// what kind of car (a deputy drives a cruiser, a farmer a pickup, the rest by the vehicle's or the
// driver's id), its colour, and how a car left on the road wears: the door left open, a window
// smashed, the dust that settles on it day by day after it was left.

const CAR_COLS = [[232, 232, 228], [232, 232, 228], [176, 180, 184], [176, 180, 184], [40, 42, 46], [40, 42, 46], [96, 100, 106],
  [150, 36, 32], [40, 58, 104], [52, 76, 60], [196, 184, 156], [110, 40, 46], [64, 110, 160], [196, 150, 60]];
// kinds: length, width, height, cabin from and to (fractions of the length from the back), body height
const CAR_KINDS = {
  sedan: { L: 4.6, W: 1.8, H: 1.42, c0: 0.28, c1: 0.7, b: 0.86 },
  suv: { L: 4.8, W: 1.9, H: 1.78, c0: 0.12, c1: 0.72, b: 1.0 },
  pickup: { L: 5.4, W: 2.0, H: 1.84, c0: 0.42, c1: 0.74, b: 1.02, bed: true },
  van: { L: 5.2, W: 2.0, H: 2.1, c0: 0.05, c1: 0.82, b: 1.1 },
  cruiser: { L: 4.9, W: 1.86, H: 1.45, c0: 0.28, c1: 0.7, b: 0.86, police: true },
};

function carKind(key, driver) {
  const job = driver >= 0 && typeof traitsOf === "function" ? traitsOf(driver).job : "";
  if (job === "sheriff's deputy") return "cruiser";
  if (job === "farmer") return hsh(key, 701) < 0.8 ? "pickup" : "suv";
  const r = hsh(key, 702);
  return r < 0.46 ? "sedan" : r < 0.72 ? "suv" : r < 0.94 ? "pickup" : "van";
}
function carColor(key, kind) {
  if (kind === "cruiser") return [236, 236, 232];
  return CAR_COLS[Math.floor(hsh(key, 703) * CAR_COLS.length)];
}

// the way the road runs at (x, y): the nearest segment's direction (cars are left along the road)
function roadDirAt(x, y) {
  if (!S.roads || typeof roadGrid !== "function") return null;
  const G = roadGrid(), R = S.roads, cx = Math.floor(x / ROAD_CELL), cy = Math.floor(y / ROAD_CELL);
  let best = 1e9, dir = null;
  for (let i = cx - 1; i <= cx + 1; i++) for (let j = cy - 1; j <= cy + 1; j++) {
    const a = G.cells.get(j * G.nx + i);
    if (!a) continue;
    for (const k of a) {
      const x0 = R[k], y0 = R[k + 1], dx = R[k + 2] - x0, dy = R[k + 3] - y0, l2 = dx * dx + dy * dy || 1;
      const u = Math.max(0, Math.min(1, ((x - x0) * dx + (y - y0) * dy) / l2));
      const d = Math.hypot(x - x0 - u * dx, y - y0 - u * dy);
      if (d < best) { best = d; dir = Math.atan2(dy, dx); }
    }
  }
  return best < 40 ? dir : null;
}

// the cars left on the road, each kept: its kind, colour, which way it points, what happened to it
function abandonedCar(t, x, y, v, a) {
  if (!S.carMemo) S.carMemo = new Map();
  const key = v != null && v >= 0 ? v : Math.round(x) * 7919 + Math.round(y);
  let c = S.carMemo.get(key);
  if (c) return c;
  const kind = carKind(key, a == null ? -1 : a);
  const rd = roadDirAt(x, y);
  const ang = (rd == null ? hsh(key, 704) * 6.283 : rd + (hsh(key, 705) < 0.5 ? 0 : Math.PI)) + (hsh(key, 706) - 0.5) * 0.5;
  c = { key, kind, col: carColor(key, kind), ang, door: hsh(key, 707) < 0.45 ? (hsh(key, 708) < 0.5 ? 1 : -1) : 0,
    smashed: hsh(key, 709) < 0.4, crumple: hsh(key, 710) < 0.18, flat: hsh(key, 711) < 0.3, t0: t };
  S.carMemo.set(key, c);
  return c;
}

// the face of a box toward the camera, and its light
function vFace(nx, ny) { return S.T.b * nx - S.T.d * ny > 0; }

// a vehicle at (x, y) pointing along ang: the people in it (driver id, -1 for an empty one), its state
// "moving", "stuck" (in a queue, braking), "left" (abandoned), "post" (a roadblock)
function drawVehicle(g, x, y, ang, kind, col, state, opt, dark, key) {
  const s = S.view.s, K = CAR_KINDS[kind] || CAR_KINDS.sedan;
  const co = Math.cos(ang), si = Math.sin(ang);
  const W = (u, v) => [x + u * co - v * si, y + u * si + v * co];
  const Pz = (u, v, z) => { const w = W(u, v); return P(w[0], w[1], z); };
  const L2 = K.L / 2 * (opt.crumple ? 0.92 : 1), W2 = K.W / 2, tilt = opt.flat ? 0.08 : 0;
  // the colour as the light has it; a car left out grows dull and dusty with the days
  let c = col;
  if (opt.age > 0) { const d = Math.min(0.55, 0.12 + opt.age * 0.07); c = c.map((v, j) => v * (1 - d) + [150, 138, 116][j] * d); }
  const tone = (nx, ny, nz) => faceTone(nx, ny, nz || 0);
  const fill = (pts, cc, t) => { poly(g, pts); g.fillStyle = litRGB(cc, t); g.fill(); };
  const sides = [[0, -1], [1, 0], [0, 1], [-1, 0]];              // right, front, left, back in (u, v)
  const nW = ([a, b]) => [a * co - b * si, a * si + b * co];
  // under it: its shadow, and at night the pool of its headlights on the road ahead
  const sh = [Pz(-L2 - 0.2, -W2 - 0.2, 0), Pz(L2 + 0.2, -W2 - 0.2, 0), Pz(L2 + 0.2, W2 + 0.2, 0), Pz(-L2 - 0.2, W2 + 0.2, 0)];
  poly(g, sh); g.fillStyle = "rgba(8,10,14,0.35)"; g.fill();
  const lights = (state === "moving" || state === "stuck") && dark > 0.25;
  if (lights && s > 0.6) {
    const a = Pz(L2 + 1, 0, 0), b = Pz(L2 + 14, 0, 0), r = 7 * s;
    const gr = g.createRadialGradient(a[0], a[1], 0, (a[0] + b[0]) / 2, (a[1] + b[1]) / 2, r);
    gr.addColorStop(0, `rgba(255,236,190,${0.55 * dark})`); gr.addColorStop(1, "rgba(255,236,190,0)");
    g.save(); g.globalCompositeOperation = "lighter"; g.fillStyle = gr;
    g.beginPath(); g.moveTo(a[0], a[1]);
    const l = Pz(L2 + 14, -4, 0), rr = Pz(L2 + 14, 4, 0), l0 = Pz(L2 + 0.5, -0.8, 0), r0 = Pz(L2 + 0.5, 0.8, 0);
    g.moveTo(l0[0], l0[1]); g.lineTo(l[0], l[1]); g.lineTo(rr[0], rr[1]); g.lineTo(r0[0], r0[1]); g.closePath(); g.fill();
    g.restore();
  }
  if (s < 1.6) {                                    // far out: a box in its colour
    const bt = [Pz(-L2, -W2, K.b), Pz(L2, -W2, K.b), Pz(L2, W2, K.b), Pz(-L2, W2, K.b)];
    const bb = [Pz(-L2, -W2, 0.25), Pz(L2, -W2, 0.25), Pz(L2, W2, 0.25), Pz(-L2, W2, 0.25)];
    for (let k = 0; k < 4; k++) { const n = nW(sides[k]); if (!vFace(n[0], n[1])) continue; const k2 = (k + 1) % 4; fill([bb[k], bb[k2], bt[k2], bt[k]], c, tone(n[0], n[1]) * 0.9); }
    fill(bt, c, tone(0, 0, 1));
    return boxOf(bt.concat(bb));
  }
  // wheels: dark, at the corners, peeking out under the body
  g.fillStyle = litRGB([24, 24, 26], 1);
  for (const [u, v] of [[L2 * 0.62, -W2], [L2 * 0.62, W2], [-L2 * 0.62, -W2], [-L2 * 0.62, W2]]) {
    const n = nW([0, Math.sign(v)]);
    if (!vFace(n[0], n[1])) continue;
    const r = 0.36, q = [Pz(u - r, v, 0), Pz(u + r, v, 0), Pz(u + r, v, (opt.flat && u > 0 ? 0.42 : 0.62)), Pz(u - r, v, 0.62)];
    poly(g, q); g.fill();
  }
  // the body: a box from the axles to the bonnet, rounded a little at the ends
  const z0 = 0.3, zb = K.b;
  const body = (u0, u1, v0, v1, za, zt, cc, topC) => {
    const lo = [Pz(u0, v0, za), Pz(u1, v0, za + tilt), Pz(u1, v1, za + tilt), Pz(u0, v1, za)];
    const hi = [Pz(u0, v0, zt), Pz(u1, v0, zt + tilt), Pz(u1, v1, zt + tilt), Pz(u0, v1, zt)];
    for (let k = 0; k < 4; k++) {
      const n = nW(sides[k]);
      if (!vFace(n[0], n[1])) continue;
      const k2 = (k + 1) % 4;
      fill([lo[k], lo[k2], hi[k2], hi[k]], cc, tone(n[0], n[1]) * 0.92);
    }
    fill(hi, topC || cc, tone(0, 0, 1));
    return { lo, hi };
  };
  const B = body(-L2, L2, -W2, W2, z0, zb, c);
  if (K.bed) {                                       // the pickup's bed: open, dark inside
    const q = [Pz(-L2 + 0.15, -W2 + 0.12, zb), Pz(L2 * (K.c0 * 2 - 1) - 0.1, -W2 + 0.12, zb), Pz(L2 * (K.c0 * 2 - 1) - 0.1, W2 - 0.12, zb), Pz(-L2 + 0.15, W2 - 0.12, zb)];
    fill(q, c.map((v) => v * 0.45), 1);
  }
  // the cabin: glass all round, the roof in the body's colour (a light bar on a cruiser)
  const u0 = -L2 + K.L * K.c0, u1 = -L2 + K.L * K.c1, cv = W2 - 0.1, H = K.H;
  const glass = opt.smashed ? [150, 160, 168] : dark > 0.4 && opt.inside ? [120, 110, 80] : [44, 58, 70];
  const lo = [Pz(u0, -cv, zb), Pz(u1, -cv, zb), Pz(u1, cv, zb), Pz(u0, cv, zb)];
  const hi = [Pz(u0 + 0.25, -cv + 0.1, H), Pz(u1 - 0.35, -cv + 0.1, H), Pz(u1 - 0.35, cv - 0.1, H), Pz(u0 + 0.25, cv - 0.1, H)];
  for (let k = 0; k < 4; k++) {
    const n = nW(sides[k]);
    if (!vFace(n[0], n[1])) continue;
    const k2 = (k + 1) % 4;
    fill([lo[k], lo[k2], hi[k2], hi[k]], glass, tone(n[0], n[1]) * (k === 1 ? 1.05 : 0.95));
    if (opt.smashed && s > 3 && (k === 0 || k === 2)) {   // a window put in: crazed glass
      const m = [(lo[k][0] + hi[k2][0]) / 2, (lo[k][1] + hi[k2][1]) / 2];
      g.strokeStyle = "rgba(235,240,245,0.8)"; g.lineWidth = Math.max(0.6, 0.04 * s); g.beginPath();
      for (let j = 0; j < 6; j++) { const a = j * 1.05 + key; g.moveTo(m[0], m[1]); g.lineTo(m[0] + Math.cos(a) * 0.3 * s, m[1] + Math.sin(a) * 0.18 * s); }
      g.stroke();
    }
  }
  fill(hi, c, tone(0, 0, 1) * 1.02);
  if (K.police) {
    // the cruiser: black doors on white, a light bar that flashes while it is on duty
    const dq = [Pz(-0.9, -W2 - 0.01, z0 + 0.05), Pz(0.9, -W2 - 0.01, z0 + 0.05), Pz(0.9, -W2 - 0.01, zb - 0.05), Pz(-0.9, -W2 - 0.01, zb - 0.05)];
    const dq2 = [Pz(-0.9, W2 + 0.01, z0 + 0.05), Pz(0.9, W2 + 0.01, z0 + 0.05), Pz(0.9, W2 + 0.01, zb - 0.05), Pz(-0.9, W2 + 0.01, zb - 0.05)];
    for (const [q, sg] of [[dq, -1], [dq2, 1]]) { const n = nW([0, sg]); if (vFace(n[0], n[1])) fill(q, [30, 32, 36], 1); }
    const on = opt.siren, ph = Math.floor(performance.now() / 260 + key) % 2;
    const bar = (v0, v1, cc) => { const q = [Pz(-0.2, v0, H), Pz(0.2, v0, H), Pz(0.2, v1, H + 0.12), Pz(-0.2, v1, H + 0.12)]; poly(g, q); g.fillStyle = cc; g.fill(); return q; };
    const red = on && ph === 0 ? "rgb(255,60,50)" : litRGB([120, 30, 30], 1), blue = on && ph === 1 ? "rgb(70,120,255)" : litRGB([30, 40, 110], 1);
    const qa = bar(-0.6, 0, red), qb = bar(0, 0.6, blue);
    if (on) {
      const q = ph === 0 ? qa : qb, cx = (q[0][0] + q[2][0]) / 2, cy = (q[0][1] + q[2][1]) / 2, r = (4 + 6 * dark) * s;
      const gr = g.createRadialGradient(cx, cy, 0, cx, cy, r);
      gr.addColorStop(0, ph === 0 ? "rgba(255,50,40,0.55)" : "rgba(60,110,255,0.55)"); gr.addColorStop(1, "rgba(0,0,0,0)");
      g.save(); g.globalCompositeOperation = "lighter"; g.fillStyle = gr; g.beginPath(); g.arc(cx, cy, r, 0, Math.PI * 2); g.fill(); g.restore();
    }
  }
  // lights: white in front, red behind; lit when it runs, the brake lights bright when it sits in a queue
  if (s > 2) {
    const front = nW([1, 0]), back = nW([-1, 0]);
    const lamp = (u, v, cc) => { const q = Pz(u, v, zb - 0.22); g.fillStyle = cc; g.beginPath(); g.ellipse(q[0], q[1], Math.max(1, 0.16 * s), Math.max(0.8, 0.09 * s), 0, 0, Math.PI * 2); g.fill(); };
    const run = state === "moving" || state === "stuck";
    if (vFace(front[0], front[1])) for (const v of [-W2 + 0.3, W2 - 0.3]) {
      if (opt.crumple && v < 0) continue;
      lamp(L2 + 0.01, v, run && dark > 0.2 ? "rgb(255,248,220)" : litRGB([214, 214, 200], 1));
    }
    if (vFace(back[0], back[1])) for (const v of [-W2 + 0.25, W2 - 0.25]) lamp(-L2 - 0.01, v, state === "stuck" ? "rgb(255,40,30)" : run && dark > 0.2 ? "rgb(220,40,30)" : litRGB([140, 30, 28], 1));
    if (run && dark > 0.2) {
      // the glow around the lamps
      g.save(); g.globalCompositeOperation = "lighter";
      for (const [u, cc, r] of [[L2 + 0.2, "rgba(255,240,200,0.35)", 1.1], [-L2 - 0.2, state === "stuck" ? "rgba(255,40,30,0.45)" : "rgba(255,40,30,0.25)", 0.9]]) {
        const q = Pz(u, 0, zb - 0.22), R = r * s * 1.4;
        const gr = g.createRadialGradient(q[0], q[1], 0, q[0], q[1], R);
        gr.addColorStop(0, cc); gr.addColorStop(1, "rgba(0,0,0,0)"); g.fillStyle = gr;
        g.beginPath(); g.arc(q[0], q[1], R, 0, Math.PI * 2); g.fill();
      }
      g.restore();
    }
  }
  // left in a hurry: a door hanging open
  const dn = opt.door ? nW([0, opt.door]) : null;
  if (opt.door && s > 2.5 && vFace(dn[0], dn[1])) {
    const v = opt.door * W2, hinge = 0.55, len = 1.05, open = 0.9;
    const a = W(hinge, v), b = W(hinge - len * Math.cos(open), v + opt.door * len * Math.sin(open));
    const q = [P(a[0], a[1], z0 + 0.05), P(b[0], b[1], z0 + 0.05), P(b[0], b[1], H - 0.1), P(a[0], a[1], H - 0.1)];
    poly(g, q); g.fillStyle = litRGB(c, 0.8); g.fill();
    g.strokeStyle = litRGB([30, 34, 40], 1); g.lineWidth = Math.max(0.5, 0.04 * s); g.stroke();
  }
  return boxOf([...B.lo, ...B.hi, ...hi]);
}
function boxOf(pts) {
  let x0 = 1e9, y0 = 1e9, x1 = -1e9, y1 = -1e9;
  for (const q of pts) { x0 = Math.min(x0, q[0]); y0 = Math.min(y0, q[1]); x1 = Math.max(x1, q[0]); y1 = Math.max(y1, q[1]); }
  return [x0, y0, x1, y1];
}

// a car with people in it, from the frames: its heading from the way it goes (the road's when it sits)
function drawMovingCar(g, i, x, y, f, dark) {
  const A = S.A, B = S.B;
  const p0 = posH(i, Math.max(0, f - 0.03)), p1 = posH(i, Math.min(1, f + 0.03));
  const d = Math.hypot(B.hx[i] - A.hx[i], B.hy[i] - A.hy[i]);
  let ang;
  if (p0 && p1 && Math.hypot(p1[0] - p0[0], p1[1] - p0[1]) > 0.05) ang = Math.atan2(p1[1] - p0[1], p1[0] - p0[0]);
  else if (d > 0.5) ang = Math.atan2(B.hy[i] - A.hy[i], B.hx[i] - A.hx[i]);
  else {
    const rd = roadDirAt(x, y);
    ang = rd == null ? hsh(i, 712) * 6.283 : rd + (hsh(i, 713) < 0.5 ? 0 : Math.PI);
  }
  const kind = carKind(i, i), col = carColor(i, kind);
  const stuck = d < 8 * snap();                       // barely moved in the frame: sitting in a queue
  const box = drawVehicle(g, x, y, ang, kind, col, stuck ? "stuck" : "moving", { inside: true, siren: kind === "cruiser" && !stuck }, dark, i % 97);
  return { kind: "h", id: i, box };
}

// a car left on the road (meta.abandoned [t, x, y, until, v, driver])
function drawLeftCar(g, it, dark) {
  const [t, x, y, , v, a] = it;
  const c = abandonedCar(t, x, y, v, a);
  const age = Math.max(0, (S.A.t - t) * (S.meta.tick_minutes || 5) / 1440);
  drawVehicle(g, x, y, c.ang, c.kind, c.col, "left", { door: c.door, smashed: c.smashed && age > 0.3, crumple: c.crumple, flat: c.flat && age > 1, age }, dark, c.key % 97);
}

// a sheriff's roadblock (meta.roadblocks [t, x, y, until]): two cruisers across the road, sawhorses,
// the lights going while it holds; dark and left once it is overrun
function drawRoadblock(g, rb, dark) {
  const [t, x, y, until] = rb, A = S.A;
  if (A.t < t) return;
  const holding = until == null || A.t < until;
  const rd = roadDirAt(x, y) ?? 0, key = Math.round(x * 3 + y);
  const nx = -Math.sin(rd), ny = Math.cos(rd);
  for (const sg of [-1, 1]) {
    const cx = x + nx * sg * 2.6, cy = y + ny * sg * 2.6;
    drawVehicle(g, cx, cy, rd + Math.PI / 2 + sg * 0.35, "cruiser", [236, 236, 232], holding ? "post" : "left",
      { siren: holding, door: holding ? 0 : sg, age: holding ? 0 : Math.max(0, (A.t - until) * (S.meta.tick_minutes || 5) / 1440) }, dark, (key + sg) & 63);
  }
  if (S.view.s > 2.5) {                         // sawhorses: striped boards on legs, across the lane
    const s = S.view.s;
    for (const off of [-6, 6]) {
      const a = [x + Math.cos(rd) * off - nx * 1.6, y + Math.sin(rd) * off - ny * 1.6], b = [x + Math.cos(rd) * off + nx * 1.6, y + Math.sin(rd) * off + ny * 1.6];
      const qa = P(a[0], a[1], 0.9), qb = P(b[0], b[1], 0.9), ga = P(a[0], a[1], 0), gb = P(b[0], b[1], 0);
      g.strokeStyle = litRGB([60, 60, 60], 1); g.lineWidth = Math.max(0.6, 0.06 * s);
      g.beginPath(); g.moveTo(ga[0], ga[1]); g.lineTo(qa[0], qa[1]); g.moveTo(gb[0], gb[1]); g.lineTo(qb[0], qb[1]); g.stroke();
      g.lineWidth = Math.max(1.5, 0.22 * s);
      for (let j = 0; j < 6; j++) {
        const u0 = j / 6, u1 = (j + 1) / 6;
        g.strokeStyle = litRGB(j % 2 ? [236, 236, 230] : [214, 96, 40], 1);
        g.beginPath(); g.moveTo(qa[0] + (qb[0] - qa[0]) * u0, qa[1] + (qb[1] - qa[1]) * u0); g.lineTo(qa[0] + (qb[0] - qa[0]) * u1, qa[1] + (qb[1] - qa[1]) * u1); g.stroke();
      }
    }
  }
}
