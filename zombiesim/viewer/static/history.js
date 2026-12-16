"use strict";
// What the outbreak leaves behind (overhaul task 8). Nothing here wears with the days alone: every mark
// comes from something the sim recorded, at the tick it happened, so seeking back takes it away again.
//
//   /api/history  scars: bites, deaths, the bodies of those killed or put down, where and when
//                 vacated: when the last of a home's residents was gone (dead, turned, fled, at a refuge)
//   meta.places   breaches, refuges and enclaves, cleared buildings
//   the frames    who is in each building now, its barricade, whether it is broken
//
// A building is then intact, reinforced (boarded), damaged (windows out, from the deaths and the
// breach), breached (the door gone, debris in front of it), abandoned (empty after all that: the
// door left open, grime on the walls from the day it was left), reoccupied (people back in a building
// that was broken into or left: a searched mark on the door, fresh boards) or a settlement (a refuge
// or an enclave while it holds: sandbags, a message on the roof).

async function loadHistory() {
  let h;
  try { h = await getJSON("/api/history"); } catch (e) { h = { scars: [], vacated: {} }; }
  const scars = (h.scars || []).slice().sort((a, b) => a[0] - b[0]);
  const vac = new Map(Object.entries(h.vacated || {}).map(([b, t]) => [+b, t]));
  const byB = new Map();
  for (const sc of scars) if (sc[4] >= 0) { if (!byB.has(sc[4])) byB.set(sc[4], []); byB.get(sc[4]).push(sc); }
  // the places: first breach, refuge and enclave spans, clearances
  const pl = new Map();
  const at = (b) => pl.get(b) || (pl.set(b, { breach: null, hold: [], clear: null }), pl.get(b));
  const open = new Map();
  for (const [t, k, b] of (S.meta && S.meta.places) || []) {
    if (b == null || b < 0) continue;
    const P0 = at(b);
    if (k === "breach") { if (P0.breach == null) P0.breach = t; }
    else if (k === "refuge_named" || k === "enclave") { if (!open.has(b)) { const span = [t, null, k === "enclave" ? "enclave" : "refuge"]; P0.hold.push(span); open.set(b, span); } }
    else if (k === "refuge_fell" || k === "refuge_closed" || k === "group_end") { const sp = open.get(b); if (sp) { sp[1] = t; open.delete(b); } }
    else if (k === "clear") { if (P0.clear == null) P0.clear = t; }
    else if (k === "restored") { (P0.mended || (P0.mended = [])).push(t); }
  }
  S.hist = { scars, vac, byB, pl };
  S.bstate = new Map(); S.bstateT = -1;
}

// a building's state at the frame's tick, cached for the frame
function bState(i) {
  const H = S.hist, A = S.A;
  if (!H || !A || A.t < 0) return null;
  if (S.bstateT !== A.t) { S.bstate.clear(); S.bstateT = A.t; }
  let st = S.bstate.get(i);
  if (st) return st;
  const t = A.t, tpd = S.meta.ticks_per_day || 288;
  const P0 = H.pl.get(i), sc = H.byB.get(i), vt = H.vac.get(i);
  let deaths = 0, lastDeath = -1;
  if (sc) for (const s of sc) { if (s[0] > t) break; if (s[3] !== 0) { deaths++; lastDeath = s[0]; } }
  const breach = P0 && P0.breach != null && P0.breach <= t ? P0.breach : null;
  const mended = !!(P0 && P0.mended && breach != null && P0.mended.some((m) => m >= breach && m <= t));   // restore.py
  const occ = S.hasB ? A.bocc[i] : 0;
  const vac = vt != null && vt <= t ? vt : null;
  let settle = null, settleDays = 0;
  if (P0) for (const sp of P0.hold) if (sp[0] <= t && (sp[1] == null || t < sp[1])) { settle = sp[2]; settleDays = (t - sp[0]) / tpd; }
  const hurt = breach != null || deaths > 0;
  // left: nobody in it now, and either its people are all gone or it was broken into
  const since = Math.max(vac ?? -1, breach ?? -1, lastDeath);
  const aband = !occ && !settle && (vac != null || hurt) && since >= 0 ? (t - since) / tpd : null;
  const reocc = (!!occ || mended) && (vac != null || breach != null) && !settle;
  st = {
    breach: breach != null, deaths, settle, settleDays, aband: mended && !occ ? null : aband, reocc, mended,
    cleared: P0 && P0.clear != null && P0.clear <= t,
    // windows out: a share for each death inside, more once the door went in
    broken: Math.min(0.7, deaths * 0.08 + (breach != null ? 0.25 : 0)),
    // grime from the day it was left, not from the day the run began
    wear: aband != null ? Math.min(0.3, 0.06 + aband * 0.035) : 0,
  };
  S.bstate.set(i, st);
  return st;
}

// in front of a broken-in door: planks, glass, the door itself; a smear where it was a fight
function drawDoorDebris(g, i, R, pts, st) {
  const s = S.view.s;
  if (s < 1.6 || typeof frontDoor !== "function") return;
  const d = frontDoor(i, R, pts);
  if (!d || !vFaceN(d.nx, d.ny)) return;
  const ox = d.p[0] + d.nx * 0.9, oy = d.p[1] + d.ny * 0.9;
  if (st.deaths) {
    const q = P(ox + d.nx * 0.6, oy + d.ny * 0.6, 0), r = (0.7 + 0.2 * Math.min(4, st.deaths)) * s;
    g.fillStyle = "rgba(78,30,24,0.55)"; g.beginPath(); g.ellipse(q[0], q[1], r, r * 0.45, 0.3, 0, Math.PI * 2); g.fill();
  }
  if (st.breach) {
    const ca = Math.cos(d.a + 0.4), sa = Math.sin(d.a + 0.4);
    const slab = [[-0.5, -1], [0.5, -1], [0.5, 1], [-0.5, 1]].map(([u, v]) => P(ox + d.nx * 0.5 + u * ca - v * sa, oy + d.ny * 0.5 + u * sa + v * ca, 0.04));
    poly(g, slab); g.fillStyle = litRGB([104, 72, 48], 0.85); g.fill();
    g.fillStyle = litRGB([160, 124, 86], 1);
    for (let j = 0; j < 7; j++) {
      const a = hsh(i, 800 + j) * 6.28, r = 0.4 + 1.4 * hsh(i, 820 + j);
      const q = P(ox + Math.cos(a) * r, oy + Math.sin(a) * r, 0.02);
      g.fillRect(q[0] - 0.16 * s, q[1] - 0.03 * s, 0.32 * s, Math.max(1, 0.06 * s));
    }
    if (s > 3) {
      g.fillStyle = "rgba(210,226,236,0.7)";
      for (let j = 0; j < 10; j++) { const a = hsh(i, 840 + j) * 6.28, r = 0.3 + 1.2 * hsh(i, 860 + j), q = P(ox + Math.cos(a) * r, oy + Math.sin(a) * r, 0.02); g.fillRect(q[0], q[1], Math.max(1, 0.05 * s), Math.max(1, 0.05 * s)); }
    }
  }
}
function vFaceN(nx, ny) { return S.T.b * nx - S.T.d * ny > 0; }

// a small box on the ground (a cart, a crate, a case), turned by a, shaded by the light
function groundBox(g, cx, cy, a, l, w, z0, z1, rgb, alpha = 1) {
  const ca = Math.cos(a), sa = Math.sin(a);
  const c = [[-l, -w], [l, -w], [l, w], [-l, w]].map(([u, v]) => [cx + u * ca - v * sa, cy + u * sa + v * ca]);
  for (let k = 0; k < 4; k++) {                 // the two sides that face the camera
    const p = c[k], q = c[(k + 1) % 4], nx = q[1] - p[1], ny = -(q[0] - p[0]);
    if (!vFaceN(nx, ny)) continue;
    poly(g, [P(p[0], p[1], z0), P(q[0], q[1], z0), P(q[0], q[1], z1), P(p[0], p[1], z1)]);
    g.fillStyle = litRGB(rgb, k % 2 ? 0.62 : 0.78, alpha); g.fill();
  }
  poly(g, c.map(([x, y]) => P(x, y, z1))); g.fillStyle = litRGB(rgb, 1, alpha); g.fill();
}
// a shopping cart: a wire basket on a frame, drawn as its outline
function drawCart(g, cx, cy, a, s) {
  const ca = Math.cos(a), sa = Math.sin(a), L = 0.5, W = 0.32;
  const c = [[-L, -W], [L, -W], [L, W], [-L, W]].map(([u, v]) => [cx + u * ca - v * sa, cy + u * sa + v * ca]);
  g.strokeStyle = litRGB([176, 182, 188], 1, 0.95); g.lineWidth = Math.max(0.7, 0.045 * s);
  g.beginPath();
  for (const z of [0.45, 0.95]) c.forEach(([x, y], k) => { const q = P(x, y, z); if (k) g.lineTo(q[0], q[1]); else g.moveTo(q[0], q[1]); });
  for (const [x, y] of c) { const p = P(x, y, 0.12), q = P(x, y, 0.95); g.moveTo(p[0], p[1]); g.lineTo(q[0], q[1]); }
  g.stroke();
  poly(g, c.map(([x, y]) => P(x, y, 0.45))); g.fillStyle = litRGB([150, 156, 162], 1, 0.35); g.fill();
}

// what people dropped or left in front of a place they ran from or were dragged out of: carts and spilled
// stock at a store, cases, bags and clothes at a home. How much goes with what the log recorded there (the
// deaths, the breach); where each thing lies comes from the building's id, so it is the same every time.
const STORE_KINDS = new Set(["grocery", "store", "pharmacy", "warehouse", "gas", "restaurant"]);
function drawLeftBehind(g, i, R, pts, st) {
  const s = S.view.s;
  if (s < 1.4) return;
  const d = frontDoor(i, R, pts);
  if (!d || !vFaceN(d.nx, d.ny)) return;
  const store = STORE_KINDS.has(R.kind);
  const n = Math.min(store ? 14 : 7, (store ? 4 : 2) + Math.round(Math.sqrt(st.deaths) * 1.5) + (st.breach ? 3 : 0));
  const ex = -d.ny, ey = d.nx;
  for (let j = 0; j < n; j++) {
    const u = (hsh(i, 900 + j) - 0.5) * (d.w + (store ? 9 : 5)), v = (store ? 1.2 : 2.6) + hsh(i, 920 + j) * (store ? 6 : 4);
    const x = d.p[0] + ex * u + d.nx * v, y = d.p[1] + ey * u + d.ny * v, a = hsh(i, 940 + j) * 6.28;
    if (store && j % 3 === 0) { drawCart(g, x, y, a, s); continue; }
    const kind = hsh(i, 960 + j);
    if (store) groundBox(g, x, y, a, 0.32, 0.24, 0, 0.36, kind < 0.5 ? [170, 140, 100] : [196, 188, 170]);       // a case of stock, a carton
    else if (kind < 0.35) groundBox(g, x, y, a, 0.42, 0.28, 0, 0.62, pickRGB(i * 7 + j, [[70, 96, 150], [150, 52, 44], [60, 120, 90], [196, 160, 60]]));   // a suitcase
    else if (kind < 0.7) groundBox(g, x, y, a, 0.3, 0.22, 0, 0.42, [96, 84, 70]);                              // a bag
    else {                                                                                                     // clothes, a blanket
      const q = P(x, y, 0.01), r = 0.65 * s;
      g.fillStyle = litRGB(pickRGB(i * 11 + j, [[150, 120, 160], [70, 100, 150], [190, 180, 150]]), 1, 0.85);
      g.beginPath(); g.ellipse(q[0], q[1], r, r * 0.4, a, 0, Math.PI * 2); g.fill();
    }
  }
}
const pickRGB = (k, a) => a[Math.floor(hsh(k, 980) * a.length)];

// the ground worn bare in front of a refuge's door, more the longer people have come and gone through it
function drawWornEntry(g, i, R, pts, st) {
  const s = S.view.s;
  if (s < 1.2 || !st.settleDays) return;
  const d = frontDoor(i, R, pts);
  if (!d || !vFaceN(d.nx, d.ny)) return;
  const w = Math.min(1, 0.25 + st.settleDays / 6);
  const q = P(d.p[0] + d.nx * 2.6, d.p[1] + d.ny * 2.6, 0.01), r = (1.6 + d.w * 0.6 + 1.6 * w) * s;
  g.fillStyle = `rgba(92,74,52,${0.25 + 0.35 * w})`;
  g.beginPath(); g.ellipse(q[0], q[1], r, r * Math.max(0.35, 1 - 0.5 * S.k) * 0.7, d.a, 0, Math.PI * 2); g.fill();
  // a path out to the road
  const a = P(d.p[0] + d.nx * 0.6, d.p[1] + d.ny * 0.6, 0.01), b = P(d.p[0] + d.nx * 9, d.p[1] + d.ny * 9, 0.01);
  g.strokeStyle = `rgba(92,74,52,${0.2 + 0.3 * w})`; g.lineWidth = Math.max(1, 1.1 * s); g.lineCap = "round";
  g.beginPath(); g.moveTo(a[0], a[1]); g.lineTo(b[0], b[1]); g.stroke(); g.lineCap = "butt";
}

// back in a building that was broken into: the doorway boarded up again with new planks
function drawRepairedDoor(g, i, R, pts) {
  const s = S.view.s;
  if (s < 1.6) return;
  const d = frontDoor(i, R, pts);
  if (!d || !vFaceN(d.nx, d.ny)) return;
  const ex = -d.ny, ey = d.nx, h = 2.1, o = 0.06;
  g.fillStyle = litRGB([206, 172, 120], 1);
  for (let j = 0; j < 3; j++) {
    const z0 = 0.4 + j * 0.6, tilt = (hsh(i, 990 + j) - 0.5) * 0.5;
    const a0 = [d.p[0] - ex * (d.w / 2 + 0.15) + d.nx * o, d.p[1] - ey * (d.w / 2 + 0.15) + d.ny * o];
    const a1 = [d.p[0] + ex * (d.w / 2 + 0.15) + d.nx * o, d.p[1] + ey * (d.w / 2 + 0.15) + d.ny * o];
    poly(g, [P(a0[0], a0[1], z0 - tilt), P(a1[0], a1[1], z0 + tilt), P(a1[0], a1[1], z0 + tilt + 0.2), P(a0[0], a0[1], z0 - tilt + 0.2)]);
    g.fill();
  }
  void h;
}

// a searched building: the X sprayed beside its door (date, team, what was found), once someone came back
function drawSearchMark(g, i, R, pts) {
  const s = S.view.s;
  if (s < 2.4) return;
  const d = frontDoor(i, R, pts);
  if (!d || !vFaceN(d.nx, d.ny)) return;
  const ex = -d.ny, ey = d.nx;          // along the wall
  const u = d.w / 2 + 0.7, c = [d.p[0] + ex * u + d.nx * 0.02, d.p[1] + ey * u + d.ny * 0.02];
  const a = P(c[0] - ex * 0.35, c[1] - ey * 0.35, 1.9), b = P(c[0] + ex * 0.35, c[1] + ey * 0.35, 1.2);
  const a2 = P(c[0] - ex * 0.35, c[1] - ey * 0.35, 1.2), b2 = P(c[0] + ex * 0.35, c[1] + ey * 0.35, 1.9);
  g.strokeStyle = "rgba(232,110,40,0.9)"; g.lineWidth = Math.max(1, 0.07 * s);
  g.beginPath(); g.moveTo(a[0], a[1]); g.lineTo(b[0], b[1]); g.moveTo(a2[0], a2[1]); g.lineTo(b2[0], b2[1]); g.stroke();
}

// a refuge or an enclave: sandbags across the front, and a word painted on the roof for anyone flying over
function drawSettlement(g, i, R, pts, st) {
  const s = S.view.s;
  if (s < 1.2) return;
  const d = frontDoor(i, R, pts);
  if (d && vFaceN(d.nx, d.ny) && s > 2) {
    const ex = -d.ny, ey = d.nx;
    g.fillStyle = litRGB([176, 160, 120], 0.95); g.strokeStyle = litRGB([120, 104, 76], 1); g.lineWidth = Math.max(0.5, 0.04 * s);
    for (let row = 0; row < 2; row++) for (let j = -4; j <= 4; j++) {
      if (Math.abs(j) < 2 && row === 0) continue;
      const u = j * 0.62 + row * 0.31, c = P(d.p[0] + ex * u + d.nx * 2.2, d.p[1] + ey * u + d.ny * 2.2, 0.18 + row * 0.3);
      g.beginPath(); g.ellipse(c[0], c[1], 0.33 * s, 0.17 * s, 0, 0, Math.PI * 2); g.fill(); g.stroke();
    }
  }
  if (R.faces.length && s > 1.2) {
    const c = P(R.F.cx, R.F.cy, R.eave + 0.3), word = st.settle === "refuge" ? "HELP" : "SOS";
    g.save();
    g.font = `800 ${Math.round(Math.max(9, Math.min(60, (R.F.u1 - R.F.u0) * s * 0.22)))}px system-ui, sans-serif`;
    g.textAlign = "center"; g.textBaseline = "middle";
    g.translate(c[0], c[1]); g.scale(1, Math.max(0.35, 1 - 0.5 * S.k));
    g.fillStyle = litRGB([236, 232, 220], 0.95); g.globalAlpha = 0.85;
    g.fillText(word, 0, 0);
    g.restore();
  }
}

// the marks on the ground: blood where someone was bitten, a pool where someone died, and the bodies of
// those who did not get up again; fresh red going brown over the days since
function drawScars(g) {
  const H = S.hist, A = S.A, s = S.view.s;
  if (!H || !A || s < 0.8) return;
  const t = A.t, tpd = S.meta.ticks_per_day || 288, sc = H.scars;
  for (let k = 0; k < sc.length; k++) {
    const [t0, x, y, kind, b, who] = sc[k];
    if (t0 > t) break;
    if (b >= 0) continue;                                  // indoors: the cutaway shows those
    if (!inV(sx(x), sy(y), 20)) continue;
    const age = Math.min(1, (t - t0) / (2 * tpd));
    const cr = Math.round(118 - 46 * age), cg = Math.round(14 + 22 * age), cb = Math.round(12 + 16 * age);
    const q = P(x, y, 0), r = (kind === 0 ? 0.45 : 0.9) * s * (0.8 + 0.4 * hsh(k, 870));
    g.fillStyle = `rgba(${cr},${cg},${cb},${(0.62 - 0.2 * age) * (S.L ? Math.max(0.5, 1 - S.L.night * 0.5) : 1)})`;
    g.beginPath(); g.ellipse(q[0], q[1], r, r * Math.max(0.35, 1 - 0.5 * S.k), hsh(k, 871) * 3, 0, Math.PI * 2); g.fill();
    if (kind === 0 && s > 3) for (let j = 0; j < 4; j++) {
      const a = hsh(k, 872 + j) * 6.28, d = (0.5 + 0.6 * hsh(k, 876 + j)) * s;
      g.beginPath(); g.arc(q[0] + Math.cos(a) * d, q[1] + Math.sin(a) * d * 0.6, Math.max(0.8, 0.08 * s), 0, Math.PI * 2); g.fill();
    }
    if ((kind === 1 || kind === 3) && s > 2.2) drawBody(g, x, y, who, k);
  }
}
function drawBody(g, x, y, who, k) {
  const s = S.view.s, a = hsh(k, 880) * 6.283, ca = Math.cos(a), sa = Math.sin(a);
  const L = typeof lookFor === "function" && who >= 0 ? lookFor("h", who) : null, C = L ? lookCols(L) : null;
  const at = (u) => P(x + ca * u, y + sa * u, 0.08);
  const hips = at(0), chest = at(0.55), head = at(0.85), feet = at(-0.85);
  g.lineCap = "round";
  g.strokeStyle = C ? C.pants : litRGB([60, 64, 80], 1); g.lineWidth = Math.max(1.5, 0.26 * s);
  g.beginPath(); g.moveTo(hips[0], hips[1]); g.lineTo(feet[0], feet[1]); g.stroke();
  g.strokeStyle = C ? C.shirt : litRGB([120, 110, 100], 1); g.lineWidth = Math.max(2, 0.38 * s);
  g.beginPath(); g.moveTo(hips[0], hips[1]); g.lineTo(chest[0], chest[1]); g.stroke();
  g.fillStyle = C ? C.skin : litRGB([200, 170, 140], 1);
  g.beginPath(); g.arc(head[0], head[1], Math.max(1.2, 0.13 * s), 0, Math.PI * 2); g.fill();
}

// in a cutaway: the stains on the floor where people died in there
function drawFloorScars(g, i, fr, zf, m) {
  const H = S.hist, A = S.A, s = S.view.s;
  if (!H || !A) return;
  const sc = H.byB.get(i);
  if (!sc) return;
  for (const [t0, , , kind, , who] of sc) {
    if (t0 > A.t) break;
    const rx = 0.15 + 0.7 * hsh(who, 890), ry = 0.15 + 0.7 * hsh(who, 891);
    const w = fr.M(rx * fr.w, ry * fr.d);
    if (!inPoly(w[0], w[1], fr.pts)) continue;
    const q = P(w[0], w[1], zf + 0.01), r = (kind === 0 ? 0.4 : 0.8) * s;
    g.fillStyle = "rgba(96,24,20,0.55)";
    g.beginPath(); g.ellipse(q[0], q[1], r, r * Math.max(0.35, 1 - 0.5 * S.k), hsh(who, 892) * 3, 0, Math.PI * 2); g.fill();
    if ((kind === 1 || kind === 3) && s > 2.2) drawBody(g, w[0], w[1], who, who);
  }
}
