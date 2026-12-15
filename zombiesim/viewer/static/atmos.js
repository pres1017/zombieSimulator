"use strict";
// The mood of the place on the screen (overhaul task 12). No scripted scares and no red wash: how far
// things have gone where the camera is looking sets a few quiet effects, and they follow the sim.
//
//   dread, 0 to 1, from what is in view: the dead against the living, deaths in the last day, all the
//   deaths there have been, and how many of the homes stand empty after it. Opening hours read 0;
//   a town that fell reads high even when its streets are quiet; a refuge's lit windows still show.
//
// The effects, cinematic only: colour drains a little, a haze gathers in the distance, the corners
// darken a little, and dust hangs in the light. Zoomed out over the county, the places where people
// died are washed grey, so towns that fell and towns that held can be told apart at a glance.

function dreadTarget() {
  const A = S.A, H = S.hist;
  if (!A || A.t < 0) return 0;
  const cx = S.view.cx, cy = S.view.cy, R = Math.max(150, Math.min(4000, Math.max(S.W, S.H) / S.view.s * 0.6)), R2 = R * R;
  let z = 0, h = 0;
  for (let i = 0; i < A.zl.length; i++) if (A.zl[i]) { const dx = A.zx[i] - cx, dy = A.zy[i] - cy; if (dx * dx + dy * dy < R2) z++; }
  for (let i = 0; i < A.hl.length; i++) if (A.hl[i]) { const dx = A.hx[i] - cx, dy = A.hy[i] - cy; if (dx * dx + dy * dy < R2) h++; }
  let recent = 0, total = 0;
  const tpd = S.meta.ticks_per_day || 288;
  if (H) for (const sc of H.scars) {
    if (sc[0] > A.t) break;
    if (sc[3] === 0) continue;
    const dx = sc[1] - cx, dy = sc[2] - cy;
    if (dx * dx + dy * dy > R2) continue;
    total++;
    if (A.t - sc[0] < tpd) recent++;
  }
  // the homes in view that stand empty after what happened there
  let homes = 0, empty = 0;
  const B = S.blds;
  if (H && B) for (let i = 0, n = 0; i < S.nb && n < 600; i++) {
    const t = B[i * 10 + 2];
    if (t !== 0 && t !== 1 && t !== 2 && t !== 3) continue;
    const dx = B[i * 10] - cx, dy = B[i * 10 + 1] - cy;
    if (dx * dx + dy * dy > R2) continue;
    n++; homes++;
    const st = bState(i);
    if (st && st.aband != null) empty++;
  }
  const zf = Math.min(1, z / Math.max(6, h * 0.6 + 6));
  const d = 0.3 * zf + 0.25 * Math.min(1, recent / 6) + 0.15 * Math.min(1, total / 25) + 0.3 * Math.min(1, homes ? 2.2 * empty / homes : 0);
  return Math.max(0, Math.min(1, d));
}

// eased toward the target, recomputed a few times a second (and at once after a seek)
function dreadNow() {
  const now = performance.now(), A = S.A;
  if (!S.atm) S.atm = { d: 0, target: 0, at: 0, t: -1, last: now };
  const a = S.atm;
  const moved = a.cx == null || Math.hypot(S.view.cx - a.cx, S.view.cy - a.cy) * S.view.s > 200 || Math.abs(Math.log(S.view.s / a.s)) > 0.3;
  if (now - a.at > 400 || (A && Math.abs(A.t - a.t) > 12) || moved) {
    const jump = (A && Math.abs(A.t - a.t) > 36) || moved;
    a.target = dreadTarget(); a.at = now; a.t = A ? A.t : -1; a.cx = S.view.cx; a.cy = S.view.cy; a.s = S.view.s;
    if (jump) a.d = a.target;                       // a seek or a new place: no slow fade from the old one
  }
  const dt = Math.min(0.5, (now - a.last) / 1000); a.last = now;
  a.d += (a.target - a.d) * Math.min(1, dt / 2.5);
  return a.d;
}

function drawAtmos(g) {
  if (!S.cine || !S.A || S.A.t < 0) return;
  const d = dreadNow(), W = S.W, H = S.H, L = S.L || NO_LIGHT, night = L.night || 0;
  g.save();
  // early on, a touch of warmth; later the colour goes out of it
  if (d < 0.15 && night < 0.5) {
    g.globalCompositeOperation = "soft-light"; g.fillStyle = `rgba(255,196,130,${0.12 * (1 - d / 0.15) * (1 - night)})`; g.fillRect(0, 0, W, H);
  }
  if (d > 0.05) {
    g.globalCompositeOperation = "saturation"; g.fillStyle = `rgba(128,128,128,${Math.min(0.4, 0.4 * d)})`; g.fillRect(0, 0, W, H);
  }
  g.globalCompositeOperation = "source-over";
  // haze in the distance (the top of a tilted view), heavier as things fall apart
  if (S.k > 0.2) {
    const hc = night > 0.5 ? [22, 26, 38] : [176, 180, 182], a = (0.05 + 0.18 * d) * Math.min(1, 3 / S.view.s);   // the farther it reaches, the more haze
    const gr = g.createLinearGradient(0, 0, 0, H * 0.6);
    gr.addColorStop(0, `rgba(${hc[0]},${hc[1]},${hc[2]},${a})`); gr.addColorStop(1, `rgba(${hc[0]},${hc[1]},${hc[2]},0)`);
    g.fillStyle = gr; g.fillRect(0, 0, W, H * 0.6);
  }
  // the corners closing in, a little
  const vg = g.createRadialGradient(W / 2, H / 2, Math.min(W, H) * 0.35, W / 2, H / 2, Math.hypot(W, H) * 0.6);
  vg.addColorStop(0, "rgba(0,0,0,0)"); vg.addColorStop(1, `rgba(4,6,8,${0.12 + 0.3 * d})`);
  g.fillStyle = vg; g.fillRect(0, 0, W, H);
  // dust hanging in daylight where it is bad
  if (d > 0.35 && night < 0.4 && S.view.s > 1) {
    const n = Math.round(40 * (d - 0.35)), tm = performance.now() / 1000;
    g.fillStyle = `rgba(236,226,206,${0.25 * (1 - night)})`;
    for (let j = 0; j < n; j++) {
      const x = ((hsh(j, 901) * W + tm * (6 + 8 * hsh(j, 902))) % W + W) % W;
      const y = (hsh(j, 903) * H + Math.sin(tm * 0.4 + j) * 12 + H) % H;
      g.fillRect(x, y, 1.4, 1.4);
    }
  }
  g.restore();
}

// zoomed out: where people died, the ground washed grey (counted up to now, so seeking back clears it)
function drawCollapseWash(g) {
  const H = S.hist, A = S.A, s = S.view.s;
  if (!S.cine || !H || !A || s > 0.6) return;
  const cell = 600;
  if (!S.washC || S.washT !== A.t) {
    const m = new Map();
    for (const sc of H.scars) { if (sc[0] > A.t) break; if (sc[3] === 0) continue; const k = Math.floor(sc[2] / cell) * 100000 + Math.floor(sc[1] / cell); m.set(k, (m.get(k) || 0) + 1); }
    S.washC = m; S.washT = A.t;
  }
  for (const [k, n] of S.washC) {
    const cy = Math.floor(k / 100000) * cell, cx = (k % 100000) * cell;
    const a = Math.min(0.45, 0.1 + n / 40);
    const x0 = sx(cx - cell * 0.2), y0 = sy(cy + cell * 1.2), x1 = sx(cx + cell * 1.2), y1 = sy(cy - cell * 0.2);
    const r = Math.abs(x1 - x0) / 2, mx = (x0 + x1) / 2, my = (y0 + y1) / 2;
    if (!inV(mx, my, r)) continue;
    for (const [op, c, k] of [["saturation", "128,128,128", 1.8], ["source-over", "52,50,48", 0.9]]) {
      const gr = g.createRadialGradient(mx, my, 0, mx, my, r);
      gr.addColorStop(0, `rgba(${c},${Math.min(0.85, a * k)})`); gr.addColorStop(1, `rgba(${c},0)`);
      g.globalCompositeOperation = op; g.fillStyle = gr; g.fillRect(mx - r, my - r, 2 * r, 2 * r);
    }
  }
  g.globalCompositeOperation = "source-over";
}
