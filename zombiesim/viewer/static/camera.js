"use strict";
// The story camera. Following someone, it picks a shot from what is happening to them and frames
// them with what matters around them: the undead closing in, the building they are holed up in and
// the crowd at its walls. Shots change only when the story does (a shot is held for a while unless
// something worse happens), and the camera eases between them rather than jumping.
//
// Dragging the map hands the camera to the viewer; zooming keeps it following but leaves the zoom
// to them. "Follow cam" (or following someone new) gives it back.

const SHOTS = {
  //            px/m range        how much of the screen the framing may fill
  county:       { s: [0, 0.05], fill: 0.9, pri: 0 },
  neighborhood: { s: [0.3, 1.0], fill: 0.8, pri: 1 },
  street:       { s: [1.8, 4.5], fill: 0.72, pri: 2 },
  building:     { s: [4.0, 11], fill: 0.78, pri: 3 },
  character:    { s: [9, 16], fill: 0.62, pri: 4 },
};
const CAM_HOLD = 2.2;          // seconds a shot is held before a calmer one may replace it
const CAM_EASE_POS = 0.55, CAM_EASE_ZOOM = 0.9;   // seconds, roughly, to close most of the gap
// moments seen up close: a bite, a death, a rising, a reunion
const CLOSE_KINDS = new Set(["bitten", "death", "turned", "rose", "scratched", "amputation", "together", "found_child",
  "held_door", "help", "breakdown", "brawl", "grief", "confess", "talked_down", "special_down", "bitten_outside", "mistaken"]);
const WIDE_KINDS = new Set(["route_incident", "turned_outside", "escaped", "returned", "evacuate", "roadblock_overrun"]);

function camState() {
  if (!S.cam) S.cam = { manual: false, manualZoom: false, shot: null, since: 0, hint: null, s: null, cx: null, cy: null, why: "" };
  return S.cam;
}
// the viewer took the camera
function camManual(zoomOnly) {
  const C = camState();
  if (!zoomOnly && typeof releaseFinalShot === "function") releaseFinalShot();
  if (zoomOnly) C.manualZoom = true; else { C.manual = true; S.followCam = false; }
  const b = $("cam");
  if (b && !zoomOnly) b.classList.remove("on");
}
function camAuto() {
  const C = camState();
  C.manual = false; C.manualZoom = false; C.shot = null; S.followCam = true;
}

// the undead near (x, y) within r metres, outdoors, now
function threatsNear(x, y, r, f) {
  const A = S.A, out = [];
  const r2 = r * r;
  for (let i = 0; i < A.zl.length; i++) {
    if (!A.zl[i] || A.zb[i] >= 0) continue;
    const dx = A.zx[i] - x, dy = A.zy[i] - y;
    if (dx * dx + dy * dy > r2) continue;
    const p = posZ(i, f);
    if (p) out.push(p);
  }
  return out;
}
// what is happening to the followed person: the shot, and the points it must show
function storyShot(fp, f) {
  const C = camState(), A = S.A, id = S.followId;
  const st = f < 0.5 ? S.A : S.B;
  const ent0 = followedEnt();
  // indoors, aim at the figure the cutaway drew (in their room), not the frame's point for the building
  const aim = ent0 && ent0.b >= 0 && S.followDrawnW ? S.followDrawnW : fp;
  const pts = [[aim[0], aim[1], 1.8]];
  let shot = "street", why = "walking";
  // their own recent moments
  let recent = null;
  if (S.person) for (const e of S.person.timeline) {
    if (e.t > S.tick) break;
    if (e.t >= S.tick - 6 && (CLOSE_KINDS.has(e.k) || WIDE_KINDS.has(e.k))) recent = e;
  }
  const b = ent0 ? ent0.b : -1;                       // the person's building, or the one what they became is in
  if (b >= 0) {
    // inside: the building, and whoever is at its walls
    const Bl = S.blds, bx = Bl[b * 10], by = Bl[b * 10 + 1];
    for (const p of footprint(b)) pts.push([p[0], p[1], bHeight(b)]);
    const press = A.bpress[b], zin = A.bzin[b];
    const near = threatsNear(bx, by, Math.max(Bl[b * 10 + 7], Bl[b * 10 + 8]) / 2 + 14, f);
    for (const p of near) pts.push([p[0], p[1], 1.8]);
    shot = "building"; why = press ? `${press} at the walls` : zin ? "the undead inside" : "inside";
  } else {
    const near = threatsNear(fp[0], fp[1], 45, f);
    const close = near.filter((p) => Math.hypot(p[0] - fp[0], p[1] - fp[1]) < 9);
    if (S.hasB && st.hcar[id] && !fp[2]) { shot = "neighborhood"; why = "driving"; }
    else if (close.length) { shot = "character"; why = "the undead within reach"; for (const p of close) pts.push([p[0], p[1], 1.8]); }
    else if (near.length) { shot = "street"; why = `${near.length} of the undead near`; for (const p of near) pts.push([p[0], p[1], 1.8]); }
    else if (fp[2]) { shot = "street"; why = "one of the undead now"; }
  }
  if (recent && CLOSE_KINDS.has(recent.k) && b < 0) { shot = "character"; why = recent.k.replace(/_/g, " "); }
  if (recent && WIDE_KINDS.has(recent.k)) { shot = "neighborhood"; why = recent.k.replace(/_/g, " "); }
  if (S.reel && S.reel.focus) pts.push([S.reel.focus[0], S.reel.focus[1], 1.8]);   // someone else's action in this scene
  if (C.hint && S.tick <= C.hint.until) shot = C.hint.shot;
  return { shot, why, pts };
}
// the zoom that fits points (world, with a height) around a centre inside fill of the screen
function fitScale(pts, cx, cy, fill, range) {
  // framed as the fully tilted view will show it
  const th = S.heading, q = 0.5, k = 1;
  const a = Math.cos(th), c = Math.sin(th), b = -q * Math.sin(th), d = q * Math.cos(th);
  let mx = 1e-3, my = 1e-3, up = 1e-3;
  for (const [x, y, z] of pts) {
    const u = x - cx, v = -(y - cy);
    const X = a * u + c * v, Y = b * u + d * v;
    mx = Math.max(mx, Math.abs(X));
    my = Math.max(my, Math.abs(Y));
    up = Math.max(up, -Y + (z || 0) * k);
  }
  const s = Math.min(S.W * fill / 2 / mx, S.H * fill / 2 / Math.max(my, up));
  return Math.max(range[0], Math.min(range[1], s));
}
// a story about a place, a group or the county: frame where its current action happened, as it asks
function recordCamera(dt) {
  const C = camState(), a = S.reel && S.reel.aim;
  if (C.manual || !a) return;
  let cx, cy, s;
  if (a.shot === "county" || a.x == null) {
    cx = S.meta.width / 2; cy = S.meta.height / 2;
    s = Math.min(S.W / S.meta.width, S.H / S.meta.height) * 0.96;
  } else {
    cx = a.x; cy = a.y;
    const sh = { cutaway: "building", exterior: "building", building: "building", street: "street", neighborhood: "neighborhood" }[a.shot] || "street";
    if (sh === "building" && a.b != null && a.b >= 0) {
      const pts = footprint(a.b).map((p) => [p[0], p[1], bHeight(a.b)]);
      s = fitScale(pts, cx, cy, a.shot === "exterior" ? 0.45 : 0.7, [2.5, SHOTS.building.s[1]]);
    } else s = Math.sqrt(SHOTS[sh].s[0] * SHOTS[sh].s[1]);
  }
  if (C.manualZoom) s = S.view.s;
  const kp = 1 - Math.exp(-dt / (CAM_EASE_POS / 3)), kz = 1 - Math.exp(-dt / (CAM_EASE_ZOOM / 3));
  const far = Math.hypot(cx - S.view.cx, cy - S.view.cy) * S.view.s > Math.max(S.W, S.H) * 1.5;
  if (far) { S.view.cx = cx; S.view.cy = cy; }
  else { S.view.cx += (cx - S.view.cx) * kp; S.view.cy += (cy - S.view.cy) * kp; }
  if (!C.manualZoom && !S.zoomAnim) S.view.s = Math.exp(Math.log(S.view.s) + (Math.log(s) - Math.log(S.view.s)) * (far ? 1 : kz));
}
// one step of the camera: called every frame while following with the follow cam on
function storyCamera(dt, fp) {
  const C = camState();
  if (C.manual || !fp || !S.followCam) return;
  const f = frac();
  const want = storyShot(fp, f);
  const now = performance.now() / 1000;
  // hold a shot: calmer shots wait out CAM_HOLD, more urgent ones cut in at once
  if (!C.shot || want.shot === C.shot ||
      SHOTS[want.shot].pri > SHOTS[C.shot].pri || now - C.since > CAM_HOLD) {
    if (want.shot !== C.shot) { C.shot = want.shot; C.since = now; }
  }
  C.why = want.why;
  const sh = SHOTS[C.shot];
  // centre between the protagonist and what threatens them, the protagonist kept well in frame
  let x0 = 1e9, y0 = 1e9, x1 = -1e9, y1 = -1e9;
  for (const [x, y] of want.pts) { x0 = Math.min(x0, x); y0 = Math.min(y0, y); x1 = Math.max(x1, x); y1 = Math.max(y1, y); }
  let cx = (x0 + x1) / 2, cy = (y0 + y1) / 2;
  if (C.shot !== "building") { cx = cx * 0.6 + want.pts[0][0] * 0.4; cy = cy * 0.6 + want.pts[0][1] * 0.4; }
  let s = C.shot === "county" ? Math.min(S.W / S.meta.width, S.H / S.meta.height) * 0.96 : fitScale(want.pts, cx, cy, sh.fill, sh.s);
  if (C.manualZoom) s = S.view.s;
  // a new target only for a real change, so a crowd shuffling at the edge doesn't breathe the zoom
  if (C.s == null || Math.abs(Math.log(s / C.s)) > 0.12 || C.lastShot !== C.shot) C.s = s;
  C.lastShot = C.shot;
  C.cx = cx; C.cy = cy;
  const kp = 1 - Math.exp(-dt / (CAM_EASE_POS / 3)), kz = 1 - Math.exp(-dt / (CAM_EASE_ZOOM / 3));
  // a long way off (a seek, a new person): cut rather than slide across the county
  const far = Math.hypot(cx - S.view.cx, cy - S.view.cy) * S.view.s > Math.max(S.W, S.H) * 1.5;
  if (far) { S.view.cx = cx; S.view.cy = cy; }
  else { S.view.cx += (cx - S.view.cx) * kp; S.view.cy += (cy - S.view.cy) * kp; }
  if (!C.manualZoom && !S.zoomAnim) S.view.s = Math.exp(Math.log(S.view.s) + (Math.log(C.s) - Math.log(S.view.s)) * (far ? 1 : kz));
}
