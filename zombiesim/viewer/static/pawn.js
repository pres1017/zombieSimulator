"use strict";
// People and the undead as small figures (cinematic mode; analytical keeps iso.js drawFigure).
//
// Who someone is sets how they look: their age, sex, build and job come from the run (looks.bin),
// so a nurse wears scrubs, a deputy his tan shirt and hat, a farmer jeans and a straw hat, a child
// is small with a backpack. Everything else (skin, hair, colours) is fixed by their id, so a person
// looks the same all run. One of the dead keeps the clothes and hair of who they were, greyed,
// torn and stained, and moves like the dead: hunched, head down, arms out, a dragging step.
//
// The figure is a jointed body seen from the side (or from the front or back when they face the
// camera); the pose comes from what they are doing (motion.js poseOf) and how far they have moved,
// so feet keep pace with the ground and nobody steps in time with anyone else.

// job codes, as the server sends them (server.py LOOK_JOBS)
const JOBS = ["", "factory worker", "student", "farmer", "unemployed", "retired", "store clerk", "hospital orderly",
  "nurse", "office worker", "teacher", "sheriff's deputy", "doctor", "cook", "firefighter", "mechanic",
  "water plant operator", "pharmacist", "gun shop owner"];

async function loadLooks() {
  try {
    const b = await getBin("/api/looks.bin");
    const [n, nz] = new Int32Array(b, 0, 2);
    S.lookP = new Uint8Array(b, 8, n * 4);
    S.zPerson = new Int32Array(b, 8 + n * 4, nz);
    S.pZombie = new Map();
    S.zPerson.forEach((p, z) => { if (p >= 0) S.pZombie.set(p, z); });
  } catch (e) { S.lookP = null; S.zPerson = null; S.pZombie = new Map(); }   // older server
  S.pawnLooks = new Map();
}

// age, sex, job and weight: from the run, else made up from the id (older runs)
function traitsOf(id) {
  const L = S.lookP;
  if (L && id * 4 + 3 < L.length && L[id * 4] > 0) return { age: L[id * 4], male: !!L[id * 4 + 1], job: JOBS[L[id * 4 + 2]] || "", weight: L[id * 4 + 3] };
  const age = 6 + Math.floor(hsh(id, 201) * 80);
  return { age, male: hsh(id, 202) < 0.5, job: age < 18 ? "student" : age > 66 ? "retired" : "", weight: 0 };
}

const P_SKIN = [[241, 208, 180], [228, 188, 154], [206, 160, 122], [172, 124, 90], [134, 94, 66], [98, 68, 48]];
const P_HAIR = [[40, 30, 24], [72, 48, 30], [116, 80, 46], [190, 156, 104], [28, 24, 22], [126, 60, 34], [96, 70, 50]];
const TEES = [[178, 62, 56], [62, 94, 140], [88, 120, 82], [216, 208, 188], [58, 60, 68], [198, 152, 80], [120, 84, 124],
  [84, 138, 150], [228, 226, 220], [150, 102, 72], [206, 124, 90], [72, 90, 62], [44, 56, 96], [164, 170, 176]];
const KIDS = [[234, 120, 60], [86, 168, 220], [240, 200, 70], [204, 90, 150], [108, 188, 108], [230, 70, 70], [130, 110, 210]];
const JEANS = [[58, 72, 104], [70, 86, 120], [46, 54, 78], [92, 106, 132]];
const SLACKS = [[72, 68, 62], [42, 44, 48], [114, 104, 84], [88, 92, 98], [60, 52, 44], [150, 136, 108]];
const SCRUBS = [[70, 140, 150], [60, 92, 152], [112, 82, 140], [88, 150, 122]];
const DRESS = [[150, 60, 70], [70, 90, 140], [86, 120, 96], [180, 150, 100], [60, 60, 70]];
const pickOf = (a, id, k) => a[Math.floor(hsh(id, k) * a.length)];

// what someone wears and how they're built, worked out once
function makeLook(id, zid) {
  const t = traitsOf(id), h = (k) => hsh(id, k), job = t.job;
  const child = t.age < 13, teen = t.age >= 13 && t.age < 18, old = t.age >= 65;
  // height (m) and build (how wide, 1 = average)
  let ht = t.male ? 1.76 + (h(210) - 0.5) * 0.14 : 1.63 + (h(210) - 0.5) * 0.12;
  if (child) ht = 0.78 + t.age * 0.066;
  else if (teen) ht = ht - (18 - t.age) * 0.03;
  if (t.age > 72) ht -= 0.03;
  const bmi = t.weight ? t.weight / (ht * ht) : 21 + h(211) * 8;
  const build = Math.max(0.78, Math.min(1.45, 0.8 + (bmi - 21) * 0.045)) * (t.male ? 1.06 : 0.96);
  const L = {
    ht, build, age: t.age, male: t.male, job, child,
    skin: pickOf(P_SKIN, id, 61), hair: pickOf(P_HAIR, id, 64), hairStyle: "short",
    shirt: pickOf(child || teen ? KIDS : TEES, id, 62), pants: pickOf(JEANS, id, 63), shoes: [46, 42, 40],
    longSleeve: h(212) < 0.35, hat: null, coat: null, vest: null, apron: null, pack: null, glasses: false, dress: false, plaid: null,
  };
  // hair: greying with age; men may be bald; women longer
  if (t.age > 62) L.hair = h(213) < 0.5 ? [182, 180, 174] : [212, 210, 204];
  else if (t.age > 45 && h(213) < 0.35) L.hair = [128, 124, 118];
  if (t.male) L.hairStyle = t.age > 38 && h(214) < 0.28 ? "bald" : h(214) < 0.85 ? "short" : "long";
  else L.hairStyle = h(214) < 0.5 ? "long" : h(214) < 0.78 ? "bob" : h(214) < 0.92 ? "tail" : "short";
  L.glasses = t.age > 44 ? h(215) < 0.45 : h(215) < 0.1;
  if (child || teen) { if (h(216) < 0.55) L.pack = pickOf([[180, 52, 50], [52, 82, 160], [62, 62, 64], [204, 142, 42], [70, 130, 80]], id, 217); }
  switch (job) {
    case "nurse": case "hospital orderly": { const c = pickOf(SCRUBS, id, 220); L.shirt = c; L.pants = c; L.longSleeve = false; L.shoes = [224, 224, 220]; break; }
    case "doctor": case "pharmacist": L.shirt = [180, 204, 226]; L.pants = pickOf(SLACKS, id, 221); L.coat = [238, 238, 234]; L.longSleeve = true; break;
    case "sheriff's deputy": L.shirt = [180, 158, 110]; L.pants = [88, 72, 52]; L.hat = { type: "cowboy", col: h(222) < 0.6 ? [196, 176, 134] : [74, 58, 42] }; L.shoes = [36, 30, 26]; break;
    case "firefighter": L.shirt = [40, 52, 82]; L.pants = [44, 48, 62]; L.shoes = [30, 30, 32]; L.longSleeve = false; break;
    case "farmer":
      L.plaid = pickOf([[150, 52, 46], [62, 102, 72], [70, 92, 142], [160, 120, 60]], id, 223); L.shirt = L.plaid; L.longSleeve = h(224) < 0.6;
      if (h(225) < 0.4) L.overalls = [62, 84, 124];
      L.hat = h(226) < 0.5 ? { type: "cowboy", col: [210, 188, 134] } : h(226) < 0.8 ? { type: "cap", col: pickOf([[60, 96, 60], [170, 50, 44], [210, 200, 170], [50, 60, 90]], id, 227) } : null;
      L.shoes = [92, 66, 44]; break;
    case "factory worker":
      L.shirt = pickOf([[112, 118, 126], [54, 66, 92], [150, 138, 110], [96, 100, 80]], id, 228); L.pants = pickOf([[48, 52, 60], [70, 74, 80], ...JEANS], id, 229);
      if (h(230) < 0.4) L.vest = h(231) < 0.6 ? [222, 232, 70] : [238, 134, 50];
      if (h(232) < 0.25) L.hat = { type: "cap", col: pickOf([[40, 40, 44], [140, 40, 40], [40, 70, 130]], id, 233) };
      L.shoes = [70, 54, 40]; break;
    case "store clerk": L.shirt = pickOf([[170, 42, 42], [40, 82, 160], [42, 112, 72]], id, 234); L.pants = [176, 158, 120]; L.longSleeve = false; break;
    case "office worker": case "teacher":
      L.shirt = pickOf([[214, 222, 232], [232, 228, 216], [190, 206, 224], [222, 206, 206], [160, 120, 130], [90, 110, 90]], id, 235);
      L.pants = pickOf(SLACKS, id, 236); L.longSleeve = true; L.shoes = [40, 34, 30];
      if (!t.male && h(237) < 0.35) { L.dress = true; L.pants = pickOf(DRESS, id, 238); L.shirt = L.pants; }
      break;
    case "retired":
      L.shirt = pickOf([[150, 140, 120], [120, 130, 150], [170, 150, 140], [110, 120, 100], [200, 196, 186]], id, 239);
      L.pants = pickOf([[170, 156, 128], [92, 94, 100], [120, 110, 96]], id, 240); L.longSleeve = h(241) < 0.6;
      if (t.male && h(242) < 0.35) L.hat = { type: "cap", col: pickOf([[60, 80, 60], [50, 60, 90], [140, 120, 90]], id, 243) };
      if (!t.male && h(244) < 0.3) { L.dress = true; L.pants = pickOf(DRESS, id, 245); L.shirt = L.pants; }
      break;
    case "cook": L.shirt = [232, 230, 224]; L.pants = [52, 52, 56]; L.apron = h(246) < 0.5 ? [236, 234, 228] : [42, 42, 44]; break;
    case "mechanic": L.shirt = pickOf([[72, 88, 112], [90, 90, 86]], id, 247); L.pants = L.shirt; L.longSleeve = true; L.shoes = [40, 36, 32]; break;
    case "water plant operator": L.shirt = [96, 112, 130]; L.pants = [60, 64, 72]; L.vest = [222, 232, 70]; break;
    case "gun shop owner": L.shirt = [98, 102, 72]; L.hat = { type: "cap", col: [96, 100, 70] }; break;
    default: if (!child && !teen && !t.male && h(248) < 0.12) { L.dress = true; L.pants = pickOf(DRESS, id, 249); L.shirt = L.pants; }
  }
  if (zid == null) return L;
  // one of the dead: the same clothes and hair, the colour gone out of them, torn and stained
  const z = zid, rot = 0.6 + 0.3 * hsh(z, 65), mix = (c, d, u) => c.map((v, j) => v + (d[j] - v) * u);
  // darker than the living in value as well as hue, so the two still read apart in grey and at night
  L.skin = mix(L.skin, [118, 128, 100], rot);
  for (const part of ["shirt", "pants", "coat", "vest", "apron", "pack", "overalls", "plaid"]) if (L[part]) L[part] = mix(L[part], [92, 88, 78], 0.45).map((v) => v * 0.7);
  if (L.hat && hsh(z, 250) < 0.6) L.hat = null;
  L.hair = mix(L.hair, [84, 82, 76], 0.35);
  L.glasses = L.glasses && hsh(z, 251) < 0.3;
  L.torn = true; L.stain = hsh(z, 252) < 0.75;
  L.lean = 0.22 + 0.2 * hsh(z, 253);              // how bent over
  L.tilt = (hsh(z, 254) - 0.5) * 0.9;             // the head's tilt
  L.armUp = hsh(z, 255);                          // how high the arms reach (one may hang)
  return L;
}
function lookFor(who, id) {
  const key = who === "z" ? -1 - id : id;
  let L = S.pawnLooks && S.pawnLooks.get(key);
  if (L) return L;
  if (!S.pawnLooks) S.pawnLooks = new Map();
  if (who === "z") {
    const p = S.zPerson && id < S.zPerson.length ? S.zPerson[id] : -1;
    L = makeLook(p >= 0 ? p : 100000 + id, id);
  } else L = makeLook(id, null);
  S.pawnLooks.set(key, L);
  return L;
}
// a look's colours as strings, under this hour's light
function lookCols(L) {
  const key = (S.L || NO_LIGHT).key;
  if (L._k === key) return L._c;
  const c = {};
  for (const part of ["skin", "hair", "shirt", "pants", "shoes", "coat", "vest", "apron", "pack", "overalls", "plaid"]) if (L[part]) c[part] = pawnRGB(L[part]);
  if (L.hat) c.hat = pawnRGB(L.hat.col);
  for (const part of ["skin", "shirt", "pants", "coat"]) if (L[part]) c[part + "D"] = pawnRGB(L[part].map((v) => v * 0.78));
  c.outline = "rgba(14,16,20,0.5)";
  c.stain = pawnRGB([70, 34, 30], 0.9);
  c.dark = pawnRGB(L.skin.map((v) => v * 0.55));
  L._k = key; L._c = c;
  return c;
}

// ------------------------------------------------------------------ poses
// A pose: angles in radians (0 = straight down for limbs, straight up for the torso, + forward),
// in body heights. Legs and arms: [near, far].
function gaitPose(kind, ph, amp) {
  const sn = Math.sin(ph), sf = Math.sin(ph + Math.PI), cn = Math.cos(ph), cf = Math.cos(ph + Math.PI);
  const P0 = { lean: 0, head: 0, hipDrop: 0, thigh: [0, 0], shin: [0, 0], arm: [0, 0], fore: [-0.15, -0.15] };
  if (kind === "walk" || kind === "limp") {
    const a = 0.36 * amp;
    P0.thigh = [a * sn, a * sf];
    P0.shin = [a * sn - 0.55 * amp * Math.max(0, cn), a * sf - 0.55 * amp * Math.max(0, cf)];
    P0.arm = [0.32 * amp * sn, 0.32 * amp * sf]; P0.fore = [P0.arm[0] - 0.3, P0.arm[1] - 0.3];
    P0.lean = 0.04;
    if (kind === "limp") {                       // the far leg stiff, a dip on it
      P0.thigh[1] *= 0.35; P0.shin[1] = P0.thigh[1];
      P0.hipDrop = 0.03 * Math.max(0, -sn); P0.lean = 0.1; P0.head = 0.1;
    }
  } else if (kind === "run") {
    const a = 0.7 * amp;
    P0.thigh = [a * sn + 0.15, a * sf + 0.15];
    P0.shin = [P0.thigh[0] - 1.25 * Math.max(0, cn) - 0.3, P0.thigh[1] - 1.25 * Math.max(0, cf) - 0.3];
    P0.arm = [0.85 * sn, 0.85 * sf]; P0.fore = [P0.arm[0] - 1.5, P0.arm[1] - 1.5];
    P0.lean = 0.26;
  } else if (kind === "shamble") {               // the dead: short dragging steps, one foot lagging
    const a = 0.24 * amp;
    P0.thigh = [a * sn, a * 0.55 * sf];
    P0.shin = [a * sn - 0.3 * Math.max(0, cn), a * 0.55 * sf - 0.1];
    P0.hipDrop = 0.025 * Math.max(0, sf);
  } else if (kind === "lope") {                  // a runner: long low bounds
    const a = 0.8 * amp;
    P0.thigh = [a * sn + 0.3, a * sf + 0.3];
    P0.shin = [P0.thigh[0] - 1.3 * Math.max(0, cn) - 0.4, P0.thigh[1] - 1.3 * Math.max(0, cf) - 0.4];
    P0.lean = 0.62;
  }
  return P0;
}

// ------------------------------------------------------------------ drawing
const _pt = (o, ux, uy, x, y) => [o[0] + x * ux, o[1] - y * uy];
function limb(g, a, b, c, w, col) {
  g.strokeStyle = col; g.lineWidth = w;
  g.beginPath(); g.moveTo(a[0], a[1]); g.lineTo(b[0], b[1]); if (c) g.lineTo(c[0], c[1]); g.stroke();
}

// a body between two screen points, w0 wide at the first and w1 at the second
function torso(g, a, b, w0, w1, col) {
  const dx = b[0] - a[0], dy = b[1] - a[1], l = Math.hypot(dx, dy) || 1, nx = -dy / l, ny = dx / l;
  g.fillStyle = col;
  g.beginPath();
  g.moveTo(a[0] + nx * w0 / 2, a[1] + ny * w0 / 2); g.lineTo(b[0] + nx * w1 / 2, b[1] + ny * w1 / 2);
  g.arc(b[0], b[1], w1 / 2, Math.atan2(ny, nx), Math.atan2(ny, nx) + Math.PI, dx * ny - dy * nx > 0);
  g.lineTo(a[0] - nx * w0 / 2, a[1] - ny * w0 / 2);
  g.closePath(); g.fill();
}
// a person or one of the dead at (x, y) (floor height z0); returns what was drawn, for picking
function drawPawn(g, x, y, who, id, f, kind, crawl, z0, inside) {
  const s = S.view.s, k = S.k || 0.0001, A = S.A, B = S.B;
  const L = lookFor(who, id), C = lookCols(L), zed = who === "z";
  const brute = zed && kind === 1, howler = zed && kind === 2, lurker = zed && kind === 3, runner = zed && kind === 4;
  const big = brute ? 1.28 : 1;
  const Hs = Math.max(6, L.ht * s * 1.12) * big;    // body height on the screen: a touch larger than life, more so far out
  const V = Hs * k;                                 // how far up the screen it reaches
  const G = P(x, y, z0 || 0);
  // what they're doing, which way they face
  let act = "idle", pulse = 0, walked = 0, fx = 0, fy = 0;
  // indoors the cutaway says how they sit or stand and which way they face (interior.js)
  const hint = inside && typeof inside === "object" ? inside : null;
  if (!inside) { const p = poseOf(who, id, f, x, y); act = p.act; pulse = p.pulse; walked = p.walked; fx = p.fx; fy = p.fy; }
  else if (hint) { act = hint.act || "idle"; fx = hint.fx; fy = hint.fy; if (act !== "idle") pulse = 0.5 + 0.5 * Math.sin((S.animT || 0) * 5 + id); }
  const T = S.T;
  let scx = T.a * fx - T.c * fy, scy = T.b * fx - T.d * fy;
  if (Math.abs(scx) + Math.abs(scy) < 0.05) { scx = hsh(id, 7) < 0.5 ? -0.8 : 0.8; scy = 0.3; }
  const sl = Math.hypot(scx, scy) || 1; scx /= sl; scy /= sl;
  const side = Math.abs(scx) > 0.38 || zed, dir = scx < 0 ? -1 : 1, front = scy > 0;
  const st = f < 0.5 ? A : B;
  // living or dying, rising from the dead
  let fall = 0, alpha = 1;
  if (!zed && A.hl[id] && !B.hl[id]) {
    fall = Math.max(0, Math.min(1, (f - 0.1) / 0.32));
    const z = S.pZombie && S.pZombie.get(id);
    if (f > 0.55) { if (z != null && !A.zl[z] && B.zl[z]) return { kind: who, id, box: [G[0], G[1], G[0], G[1]] }; alpha = Math.max(0, 1 - (f - 0.55) / 0.45); }
  }
  let rise = 1;
  if (zed && !A.zl[id] && B.zl[id] && S.zPerson && S.zPerson[id] >= 0) {
    const p = S.zPerson[id], start = A.hl[p] && !B.hl[p] ? 0.5 : 0.1;
    if (f < start) return { kind: who, id, box: [G[0], G[1], G[0], G[1]] };
    rise = Math.max(0, Math.min(1, (f - start - 0.12) / 0.3));
  }
  // the gait, from how fast they really go
  const secs = snap() * (S.meta.tick_minutes || 5) * 60;
  let speed = 0;
  if (act === "walk") {
    const d = zed ? Math.hypot(B.zx[id] - A.zx[id], B.zy[id] - A.zy[id]) : Math.hypot(B.hx[id] - A.hx[id], B.hy[id] - A.hy[id]);
    const r = S.routes && S.routes.get(who + id);
    speed = (r ? r.cum[r.cum.length - 1] : d) / secs;
  }
  const ha = zed ? -1 : st.ha[id], hurt = !zed && st.hi[id];
  let gait = "stand";
  if (act === "walk") gait = zed ? (runner ? "lope" : "shamble") : hurt ? "limp" : (speed > 2.4 || ha === 5) ? "run" : "walk";
  const stride = { walk: 1.45, limp: 1.2, run: 2.7, shamble: 1.0, lope: 2.6 }[gait] || 1.4;
  // steps keep pace with the ground; played fast, where that would be a blur, a steady quick step instead
  const cps = S.playing ? speed * S.speed * 3600 / (stride * L.ht) : 0;
  const ph = cps > 2.6 ? performance.now() / 1000 * 2.3 * (0.9 + 0.2 * hsh(id, 8)) * 6.283 + hsh(id, 9) * 6.283
    : walked / (stride * L.ht) * Math.PI * 2 + hsh(id, 9) * 6.283;
  const P0 = gaitPose(gait, ph, 1);
  const tm = S.animT || 0, idl = Math.sin(tm * (0.7 + 0.4 * hsh(id, 10)) + id);   // a slow sway, each their own
  // what the rest of the body does
  let pose = "stand";
  if (!zed) {
    if (act === "fight" || act === "shoot") pose = act;
    else if (gait === "stand") {
      if ([13, 27, 30].includes(ha)) pose = "kneel";
      else if (ha === 7 || ha === 8) pose = "crouch";
      else if ([9, 15, 28].includes(ha)) pose = "bend";
      else if (hint) pose = hint.pose || "stand";
      else if (inside) {
        const hr = (minuteOf(S.tick) % 1440) / 60;
        pose = (hr >= 22 || hr < 6) && hsh(id, 11) < 0.75 ? "lie" : hsh(id, 12) < 0.35 ? "sit" : "stand";
      }
    }
  } else {
    if (crawl) pose = "crawl";
    else if (act === "bang") pose = "press";
    else if (act === "attack") pose = "lunge";
    else if (lurker) pose = "lurk";
  }
  if (fall > 0 || rise < 1) pose = "lie";
  // body proportions in body heights
  const bw = L.build * (brute ? 1.55 : 1), child = L.child;
  const headR = (child ? 0.095 : 0.074) * (brute ? 0.8 : 1);
  const hipH = 0.52, torsoL = child ? 0.27 : 0.3, thighL = 0.255, shinL = 0.25, upL = 0.17, foreL = 0.16;
  // the pose, in body heights, x forward (side view), y up
  let lean = P0.lean, headT = P0.head, hipY = hipH - P0.hipDrop, hipX = 0;
  let thigh = P0.thigh.slice(), shin = P0.shin.slice(), arm = P0.arm.slice(), fore = P0.fore.slice();
  if (gait === "stand" && !zed) { arm = [0.05 + 0.02 * idl, -0.04]; fore = [-0.12, -0.15]; lean = 0.01 * idl; }
  if (zed) {
    lean += L.lean * (runner ? 0.4 : 1) + 0.04 * idl; headT += 0.25 + L.tilt * 0.4;
    const up = -(1.25 + 0.2 * L.armUp) - (gait !== "stand" ? 0.08 * Math.sin(ph * 0.5) : 0.06 * idl);
    arm = [up + 0.15 * Math.sin(tm * 1.3 + id), L.armUp < 0.3 ? -0.05 + 0.1 * idl : up + 0.12];
    fore = [arm[0] - 0.05, arm[1] - 0.05];
    if (gait === "stand") { thigh = [0.06, -0.05]; shin = [0.0, -0.05]; }
    if (runner && gait !== "stand") { arm = [0.5, -0.4]; fore = [1.1, 0.4]; }
    if (brute) { arm = [-0.55 + 0.1 * idl, -0.35]; fore = [arm[0] - 0.4, arm[1] - 0.4]; lean += 0.08; }
    if (howler) {                                 // head thrown back to howl, arms flung up
      const hw = 0.5 + 0.5 * Math.sin(tm * 2.2 + id);
      headT = -0.7 * hw; arm = [-2.4 * hw - 0.6, -2.1 * hw - 0.4]; fore = [arm[0] - 0.3, arm[1] - 0.2]; lean = 0.08;
    }
  }
  if (pose === "press") {
    lean = 0.3 + 0.12 * pulse; arm = [-1.9 - 0.4 * pulse, -1.7 - 0.3 * pulse]; fore = [arm[0] - 0.2, arm[1] - 0.2];
    thigh = [-0.15, 0.2]; shin = [-0.2, 0.1];
  } else if (pose === "lunge") {
    lean = 0.42 + 0.3 * pulse; arm = [-1.4 - 0.2 * pulse, -1.2]; fore = [arm[0], arm[1]]; thigh = [0.3, -0.35]; shin = [0.1, -0.35];
  } else if (pose === "lurk") {
    hipY = 0.32; lean = 0.75; thigh = [1.25, 1.1]; shin = [-0.25, -0.3]; arm = [-0.3, -0.1]; fore = [-0.5, -0.4]; headT = 0.1;
  } else if (pose === "kneel") {
    hipY = 0.3; lean = 0.22; thigh = [1.5, 0.15]; shin = [0, -1.45]; arm = [-0.6, -0.9]; fore = [-0.2, -0.5]; headT = 0.3;
  } else if (pose === "crouch") {
    hipY = 0.27; lean = 0.42; thigh = [1.3, 1.2]; shin = [-0.2, -0.25]; arm = [-0.9, -0.8]; fore = [0.6, 0.7]; headT = 0.15;
  } else if (pose === "bend") {
    lean = 1.15 + 0.05 * idl; arm = [-0.05, 0.08]; fore = [0, 0.1]; headT = 0.1; thigh = [-0.08, 0.08]; shin = [-0.08, 0.08];
  } else if (pose === "sit") {
    hipY = 0.27; lean = -0.05; thigh = [1.55, 1.5]; shin = [0.05, 0.1]; arm = [-0.5, -0.4]; fore = [-1.4, -1.2];
  } else if (pose === "fight") {
    const a = (110 - 130 * pulse) * Math.PI / 180;
    arm = [-(Math.PI - a) + 0.2, -0.4]; fore = [arm[0], 0.3]; lean = 0.08 + 0.1 * pulse; thigh = [0.3, -0.25]; shin = [0.1, -0.3];
  } else if (pose === "shoot") {
    arm = [-1.5, -1.45]; fore = [-1.55, -1.5]; thigh = [0.2, -0.2]; shin = [0.15, -0.2];
  }
  // joints, in body heights
  const hip = [hipX, hipY];
  const neck = [hip[0] + Math.sin(lean) * torsoL, hip[1] + Math.cos(lean) * torsoL];
  const ha2 = lean + headT;
  const head = [neck[0] + Math.sin(ha2) * (headR + 0.025) + (howler ? Math.sin(lean) * 0.05 : 0), neck[1] + Math.cos(ha2) * (headR + 0.025) + (howler ? 0.04 : 0)];
  const sh = [neck[0] - Math.sin(lean) * 0.03, neck[1] - Math.cos(lean) * 0.03];
  const knee = [0, 1].map((j) => [hip[0] + Math.sin(thigh[j]) * thighL, hip[1] - Math.cos(thigh[j]) * thighL]);
  const foot = [0, 1].map((j) => [knee[j][0] + Math.sin(shin[j]) * shinL, knee[j][1] - Math.cos(shin[j]) * shinL]);
  // arms: 0 hangs straight down, negative swings forward and up, positive back
  const elb = [0, 1].map((j) => [sh[0] - Math.sin(arm[j]) * upL, sh[1] - Math.cos(arm[j]) * upL]);
  const hand = [0, 1].map((j) => [elb[j][0] - Math.sin(fore[j]) * foreL, elb[j][1] - Math.cos(fore[j]) * foreL]);
  // feet on the ground (the hips bob with the stride)
  if (pose !== "lie" && pose !== "crawl") {
    const low = Math.min(foot[0][1], foot[1][1], pose === "kneel" ? knee[0][1] : 9);
    const dy = -low;
    for (const p of [hip, neck, head, sh, ...knee, ...foot, ...elb, ...hand]) p[1] += dy;
  }
  // the screen frame: x forward along the facing (foreshortened when they face the camera), y up
  const ux = Hs * (side ? Math.max(0.45, Math.abs(scx)) : 1) * dir, uy = V;
  let rot = 0;                                      // lying: the body turned flat along the ground
  if (pose === "lie") rot = fall > 0 ? fall * Math.PI / 2 : rise < 1 ? (1 - rise) * Math.PI / 2 : Math.PI / 2;
  // rising from the dead: it jerks on the ground first, then comes up in fits
  if (rise < 1) rot = Math.max(0, Math.min(Math.PI / 2, rot + (rise > 0 ? 0.12 * Math.sin(performance.now() / 70 + id) : 0.04 * Math.sin(performance.now() / 45 + id))));
  const to = rot ? (p) => {
    // turned about the feet, then laid along the screen (no tilt squash once flat)
    const c = Math.cos(rot), sn = Math.sin(rot);
    const xx = p[0] * c + p[1] * sn, yy = -p[0] * sn + p[1] * c;
    return [G[0] + xx * Hs * dir, G[1] - yy * (V * c + Hs * 0.35 * sn) - (z0 ? 0 : 0)];
  } : (p) => _pt(G, ux, uy, p[0], p[1]);
  const prevA = g.globalAlpha;
  g.globalAlpha = prevA * alpha * (lurker ? 0.62 : 1);
  g.lineCap = "round"; g.lineJoin = "round";
  const w = (m) => Math.max(1, m * Hs * bw);       // a limb's width on the screen
  // shadow: under the feet, and the sun's along the ground
  if (!inside || V > 4) {
    const rw = Math.max(2, 0.17 * Hs * bw) * (pose === "lie" || pose === "crawl" ? 2.4 : 1);
    g.fillStyle = "rgba(6,10,14,0.38)";
    g.beginPath(); g.ellipse(G[0] + (pose === "lie" ? dir * Hs * 0.45 : 0), G[1], rw, rw * 0.4, 0, 0, Math.PI * 2); g.fill();
    const sv = S.L && S.L.shadowLen && !inside && pose !== "lie" ? shadowVec(x, y, L.ht * big) : null;
    if (sv) { g.strokeStyle = `rgba(10,14,28,${0.5 * S.L.shadow})`; g.lineWidth = w(0.13); g.beginPath(); g.moveTo(G[0], G[1]); g.lineTo(G[0] + sv[0], G[1] + sv[1]); g.stroke(); }
  }
  let box;
  if (pose === "crawl") {
    // down on its belly, pulling itself on its arms, the legs dragging
    const pull = Math.sin(ph);
    const hp = [G[0] - dir * Hs * 0.3, G[1] - V * 0.06], nk = [G[0] + dir * Hs * 0.08, G[1] - V * 0.1];
    const hd = [nk[0] + dir * Hs * 0.1, nk[1] - V * 0.06];
    limb(g, hp, [hp[0] - dir * Hs * 0.45, G[1]], null, w(0.08), C.pants);
    limb(g, hp, nk, null, w(0.16), C.shirt);
    limb(g, nk, [nk[0] + dir * Hs * (0.22 + 0.08 * pull), G[1] - V * 0.02], null, w(0.06), C.skin);
    g.fillStyle = C.skin; g.beginPath(); g.arc(hd[0], hd[1], Math.max(1.2, headR * Hs), 0, Math.PI * 2); g.fill();
    if (C.hair && L.hairStyle !== "bald") { g.fillStyle = C.hair; g.beginPath(); g.arc(hd[0], hd[1], Math.max(1.2, headR * Hs), Math.PI, Math.PI * 2); g.fill(); }
    box = [G[0] - Hs * 0.8, G[1] - V * 0.3, G[0] + Hs * 0.5, G[1] + 2];
    g.globalAlpha = prevA;
    return { kind: who, id, box };
  }
  const tiny = V < 9 && !rot;
  const near = 0, far = 1;
  if (!side && !rot) {
    // facing the camera or away: legs side by side, arms at the sides
    const o = (dx, p) => [G[0] + dx * Hs * bw, G[1] - p[1] * V];
    const lift0 = Math.max(0, Math.sin(ph)) * 0.05, lift1 = Math.max(0, -Math.sin(ph)) * 0.05;
    const hipY2 = hip[1], neckY = neck[1], headY = head[1];
    const legs = [[o(-0.045, [0, hipY2]), o(-0.05, [0, lift0])], [o(0.045, [0, hipY2]), o(0.05, [0, lift1])]];
    if (L.dress) { g.fillStyle = C.pants; g.beginPath(); g.moveTo(...o(-0.08, [0, hipY2 + 0.05])); g.lineTo(...o(0.08, [0, hipY2 + 0.05])); g.lineTo(...o(0.1, [0, hipY2 - 0.2])); g.lineTo(...o(-0.1, [0, hipY2 - 0.2])); g.fill(); }
    for (const [a, b] of legs) limb(g, a, b, null, w(0.075), L.dress ? C.skin : C.pants);
    if (V > 12) { g.fillStyle = C.shoes; for (const [, b] of legs) g.fillRect(b[0] - w(0.04), b[1] - w(0.03), w(0.08), w(0.05)); }
    const tw = 0.19 * bw;
    torso(g, o(0, [0, hipY2 - 0.02]), o(0, [0, neckY - 0.03]), Math.max(1.4, tw * Hs * 0.85), Math.max(1.4, tw * Hs), C.shirt);
    if (L.overalls && !tiny) limb(g, o(0, [0, hipY2]), o(0, [0, neckY - 0.08]), null, Math.max(1, tw * Hs * 0.6), C.overalls);
    if (L.coat && !tiny) { limb(g, o(-0.065, [0, neckY - 0.03]), o(-0.075, [0, hipY2 - 0.12]), null, w(0.07), C.coat); limb(g, o(0.065, [0, neckY - 0.03]), o(0.075, [0, hipY2 - 0.12]), null, w(0.07), C.coat); }
    if (L.vest && !tiny) limb(g, o(0, [0, neckY - 0.05]), o(0, [0, hipY2 + 0.08]), null, Math.max(1, tw * Hs * 0.8), C.vest);
    if (L.apron && !tiny && front) limb(g, o(0, [0, hipY2 + 0.12]), o(0, [0, hipY2 - 0.15]), null, Math.max(1, tw * Hs * 0.7), C.apron);
    if (L.pack && !tiny && !front) limb(g, o(0, [0, neckY - 0.06]), o(0, [0, hipY2 + 0.1]), null, Math.max(1, tw * Hs * 0.75), C.pack);
    const sw = Math.sin(ph) * (gait === "stand" ? 0 : 0.04);
    const armCol = L.longSleeve || L.coat ? (C.coat || C.shirt) : C.skin;
    for (const sd of [-1, 1]) {
      const a = o(sd * 0.125 * bw, [0, neckY - 0.05]), b = o(sd * 0.145 * bw, [0, hipY2 - 0.03 + sd * sw]);
      if (!tiny && !(L.longSleeve || L.coat)) { const m = [(a[0] + b[0]) / 2, (a[1] * 0.6 + b[1] * 0.4)]; limb(g, a, m, null, w(0.055), C.shirt); limb(g, m, b, null, w(0.05), C.skin); }
      else limb(g, a, b, null, w(0.055), armCol);
    }
    drawHead(g, L, C, [G[0], G[1] - headY * V], Math.max(1.3, headR * Hs), V, front ? "front" : "back", 0, zed, howler);
    box = [G[0] - Hs * 0.2, G[1] - (headY + headR) * V - 2, G[0] + Hs * 0.2, G[1] + 2];
    g.globalAlpha = prevA;
    return { kind: who, id, box };
  }
  // seen from the side: the far arm and leg, the body, the near leg, the head, the near arm
  const pp = (p) => to(p);
  const sleeve = L.longSleeve || L.coat;
  const armTo = (j, col) => {
    const a = pp(sh), e = pp(elb[j]), h = pp(hand[j]), skin = j ? C.skinD : C.skin;
    if (tiny) { limb(g, a, h, null, w(0.05), zed ? skin : col); return; }
    limb(g, a, e, null, w(0.058), col);
    limb(g, e, h, null, w(0.052), sleeve ? col : skin);
    if (sleeve && V > 14) { g.fillStyle = C.skin; g.beginPath(); g.arc(h[0], h[1], w(0.03), 0, Math.PI * 2); g.fill(); }
  };
  const legTo = (j) => {
    const a = pp(hip), kk = pp(knee[j]), ft = pp(foot[j]);
    limb(g, a, kk, ft, w(0.08), L.dress ? (j ? C.skinD : C.skin) : (j ? C.pantsD : C.pants));
    if (!tiny && V > 12) { g.strokeStyle = C.shoes; g.lineWidth = w(0.05); g.beginPath(); g.moveTo(ft[0], ft[1]); g.lineTo(ft[0] + dir * Hs * 0.06 * (rot ? 0.3 : 1), ft[1]); g.stroke(); }
  };
  // an outline round the figure up close, so figures in a crowd stay apart
  if (V >= 16 && !rot) {
    g.strokeStyle = C.outline; g.lineWidth = w(0.17) + 1.6;
    g.beginPath(); const a = pp(hip), n = pp(neck); g.moveTo(a[0], a[1]); g.lineTo(n[0], n[1]); g.stroke();
    g.lineWidth = w(0.08) + 1.6;
    for (let j = 0; j < 2; j++) { g.beginPath(); const p = [pp(hip), pp(knee[j]), pp(foot[j])]; g.moveTo(...p[0]); g.lineTo(...p[1]); g.lineTo(...p[2]); g.stroke(); }
  }
  armTo(far, sleeve ? (C.coatD || C.shirtD) : C.shirtD);
  legTo(far);
  if (L.dress && !tiny) { const a = pp([hip[0], hip[1] + 0.06]), b = pp([hip[0] - 0.08, hip[1] - 0.2]), c = pp([hip[0] + 0.1, hip[1] - 0.2]); g.fillStyle = C.pants; g.beginPath(); g.moveTo(...a); g.lineTo(...b); g.lineTo(...c); g.closePath(); g.fill(); }
  legTo(near);
  // the body: a pack on the back, the shirt, a coat, a vest, an apron
  const tW = (child ? 0.15 : 0.16) * bw * (brute ? 1.15 : 1);
  if (L.pack && !tiny) limb(g, pp([hip[0] - 0.06, hip[1] + 0.12]), pp([neck[0] - 0.07, neck[1] - 0.06]), null, w(0.1), C.pack);
  if (tiny) limb(g, pp([hip[0], hip[1] + 0.02]), pp([neck[0], neck[1] - 0.01]), null, Math.max(1.4, tW * Hs), C.shirt);
  else torso(g, pp([hip[0], hip[1] - 0.03]), pp([neck[0], neck[1] - 0.02]), tW * Hs * 0.9, tW * Hs * 1.05, C.shirt);
  if (!tiny) {
    if (L.overalls) limb(g, pp([hip[0] + 0.02, hip[1]]), pp([neck[0] + 0.01, neck[1] - 0.09]), null, Math.max(1, tW * Hs * 0.55), C.overalls);
    if (L.coat) limb(g, pp([neck[0] - 0.02, neck[1] - 0.02]), pp([hip[0] - 0.02, hip[1] - 0.14]), null, Math.max(1, tW * Hs * 1.05), C.coat);
    if (L.vest) limb(g, pp([hip[0] + 0.01, hip[1] + 0.07]), pp([neck[0], neck[1] - 0.05]), null, Math.max(1, tW * Hs * 0.85), C.vest);
    if (L.apron) limb(g, pp([hip[0] + 0.05, hip[1] + 0.1]), pp([hip[0] + 0.06, hip[1] - 0.16]), null, Math.max(1, tW * Hs * 0.5), C.apron);
    if (L.plaid && V > 16) {                       // a check on the shirt
      g.strokeStyle = "rgba(20,20,24,0.35)"; g.lineWidth = 1;
      const a = pp([hip[0], hip[1] + 0.1]), b = pp([neck[0], neck[1] - 0.05]);
      g.beginPath(); for (let q = 0.25; q < 1; q += 0.25) { const m = [a[0] + (b[0] - a[0]) * q, a[1] + (b[1] - a[1]) * q]; g.moveTo(m[0] - tW * Hs * 0.45, m[1]); g.lineTo(m[0] + tW * Hs * 0.45, m[1]); } g.stroke();
    }
    if (L.torn && V > 12) {                        // a ragged hem, a stain
      const a = pp([hip[0], hip[1] + 0.02]);
      g.strokeStyle = C.dark; g.lineWidth = 1;
      g.beginPath(); for (let q = -2; q <= 2; q++) { g.moveTo(a[0] + q * tW * Hs * 0.18, a[1]); g.lineTo(a[0] + q * tW * Hs * 0.18 + 1, a[1] + (q % 2 ? 2 : 0.5)); } g.stroke();
      if (L.stain) { g.fillStyle = C.stain; const m = pp([(hip[0] + neck[0]) / 2 + 0.03, (hip[1] + neck[1]) / 2 + 0.04]); g.beginPath(); g.ellipse(m[0], m[1], tW * Hs * 0.3, tW * Hs * 0.22, 0.4, 0, Math.PI * 2); g.fill(); }
    }
  }
  drawHead(g, L, C, pp(head), Math.max(1.3, headR * Hs * (tiny ? 1.15 : 1)), V, rot ? "side" : "side", dir, zed, howler, ha2);
  armTo(near, sleeve ? (C.coat || C.shirt) : C.shirt);
  // what's in their hands
  if (pose === "fight" && !tiny) { const hd = pp(hand[0]), e = pp(elb[0]); g.strokeStyle = pawnRGB([150, 130, 100]); g.lineWidth = w(0.035); g.beginPath(); g.moveTo(hd[0], hd[1]); g.lineTo(hd[0] + (hd[0] - e[0]) * 1.6, hd[1] + (hd[1] - e[1]) * 1.6); g.stroke(); }
  if (pose === "shoot") {
    const hd = pp(hand[0]);
    g.strokeStyle = "rgba(30,30,32,0.95)"; g.lineWidth = w(0.03); g.beginPath(); g.moveTo(hd[0], hd[1]); g.lineTo(hd[0] + dir * Hs * 0.14, hd[1] - V * 0.01); g.stroke();
    if (pulse > 0.55) {
      const R = Math.max(2, V * 0.09), ex = hd[0] + dir * Hs * 0.18, ey = hd[1] - V * 0.01;
      g.fillStyle = "#fff3b0"; g.beginPath();
      for (let q = 0; q < 8; q++) { const a = q * Math.PI / 4, rr = q % 2 ? R * 0.45 : R; g.lineTo(ex + Math.cos(a) * rr, ey + Math.sin(a) * rr); }
      g.closePath(); g.fill();
    }
  }
  if (howler && !tiny) {                          // the howl: a faint ring from the open mouth
    const ph2 = (performance.now() / 900 + id * 0.13) % 1, hp = pp(head);
    g.strokeStyle = `rgba(225,220,200,${0.3 * (1 - ph2)})`; g.lineWidth = 1;
    g.beginPath(); g.arc(hp[0], hp[1], headR * Hs * (1.5 + 3 * ph2), 0, Math.PI * 2); g.stroke();
  }
  const hp = pp(head);
  box = [Math.min(G[0], hp[0]) - Hs * 0.3, Math.min(hp[1], G[1]) - headR * Hs * 2, Math.max(G[0], hp[0]) + Hs * 0.3, G[1] + 2];
  g.globalAlpha = prevA;
  return { kind: who, id, box };
}

// a head: skin, hair by style, a hat, glasses, a face up close
function drawHead(g, L, C, c, r, V, view, dir, zed, howler, ang) {
  g.fillStyle = C.skin;
  g.beginPath(); g.arc(c[0], c[1], r, 0, Math.PI * 2); g.fill();
  const hairOn = C.hair && L.hairStyle !== "bald";
  if (hairOn) {
    g.fillStyle = C.hair;
    g.beginPath();
    if (view === "back") g.arc(c[0], c[1], r, 0, Math.PI * 2);
    else if (view === "front") g.arc(c[0], c[1] - r * 0.1, r * 1.02, Math.PI * 1.02, Math.PI * 1.98);
    else { g.arc(c[0] - dir * r * 0.1, c[1] - r * 0.1, r * 1.02, dir > 0 ? Math.PI * 0.95 : Math.PI * 1.55, dir > 0 ? Math.PI * 1.75 : Math.PI * 2.35); g.lineTo(c[0] - dir * r * 0.2, c[1]); }
    g.fill();
    if ((L.hairStyle === "long" || L.hairStyle === "tail" || L.hairStyle === "bob") && r > 1.8) {
      const len = L.hairStyle === "long" ? 1.6 : L.hairStyle === "bob" ? 0.9 : 1.3;
      if (view === "side") { g.beginPath(); g.ellipse(c[0] - dir * r * 0.65, c[1] + r * len * 0.35, r * 0.42, r * len * 0.6, 0, 0, Math.PI * 2); g.fill(); }
      else if (view === "back") { g.beginPath(); g.ellipse(c[0], c[1] + r * len * 0.4, r * 0.9, r * len * 0.55, 0, 0, Math.PI * 2); g.fill(); }
      else { g.beginPath(); g.ellipse(c[0] - r * 0.85, c[1] + r * 0.5, r * 0.3, r * len * 0.5, 0, 0, Math.PI * 2); g.ellipse(c[0] + r * 0.85, c[1] + r * 0.5, r * 0.3, r * len * 0.5, 0, 0, Math.PI * 2); g.fill(); }
    }
  }
  if (L.hat && C.hat) {
    g.fillStyle = C.hat; g.strokeStyle = C.hat;
    if (L.hat.type === "cowboy") {
      g.lineWidth = Math.max(1, r * 0.35); g.beginPath(); g.moveTo(c[0] - r * 1.55, c[1] - r * 0.55); g.lineTo(c[0] + r * 1.55, c[1] - r * 0.55); g.stroke();
      g.beginPath(); g.ellipse(c[0], c[1] - r * 0.85, r * 0.85, r * 0.5, 0, Math.PI, Math.PI * 2); g.fill();
      g.fillRect(c[0] - r * 0.85, c[1] - r * 0.9, r * 1.7, r * 0.38);
    } else {
      g.beginPath(); g.arc(c[0], c[1] - r * 0.15, r * 1.04, Math.PI, Math.PI * 2); g.fill();
      if (view === "side") { g.lineWidth = Math.max(1, r * 0.3); g.beginPath(); g.moveTo(c[0], c[1] - r * 0.25); g.lineTo(c[0] + dir * r * 1.6, c[1] - r * 0.2); g.stroke(); }
    }
  }
  if (r < 3) return;
  // a face: eyes, glasses; the dead's eyes are sunk dark, a howler's mouth open
  const eye = zed ? "rgba(20,18,16,0.85)" : "rgba(30,24,20,0.85)", er = Math.max(0.5, r * (zed ? 0.17 : 0.11));
  if (view === "front") {
    g.fillStyle = eye; g.beginPath(); g.arc(c[0] - r * 0.35, c[1] - r * 0.05, er, 0, Math.PI * 2); g.arc(c[0] + r * 0.35, c[1] - r * 0.05, er, 0, Math.PI * 2); g.fill();
    if (L.glasses) { g.strokeStyle = "rgba(30,30,34,0.8)"; g.lineWidth = Math.max(0.5, r * 0.08); g.beginPath(); g.arc(c[0] - r * 0.35, c[1] - r * 0.05, r * 0.24, 0, Math.PI * 2); g.moveTo(c[0] + r * 0.59, c[1] - r * 0.05); g.arc(c[0] + r * 0.35, c[1] - r * 0.05, r * 0.24, 0, Math.PI * 2); g.stroke(); }
    if (zed && howler) { g.fillStyle = "rgba(30,14,12,0.9)"; g.beginPath(); g.ellipse(c[0], c[1] + r * 0.45, r * 0.25, r * 0.3, 0, 0, Math.PI * 2); g.fill(); }
  } else if (view === "side") {
    g.fillStyle = eye; g.beginPath(); g.arc(c[0] + dir * r * 0.5, c[1] - r * 0.05, er, 0, Math.PI * 2); g.fill();
    if (L.glasses) { g.strokeStyle = "rgba(30,30,34,0.8)"; g.lineWidth = Math.max(0.5, r * 0.08); g.beginPath(); g.moveTo(c[0] + dir * r * 0.75, c[1] - r * 0.05); g.lineTo(c[0] + dir * r * 0.05, c[1] - r * 0.1); g.stroke(); }
    if (zed && howler) { g.fillStyle = "rgba(30,14,12,0.9)"; g.beginPath(); g.ellipse(c[0] + dir * r * 0.6, c[1] + r * 0.4, r * 0.22, r * 0.28, 0, 0, Math.PI * 2); g.fill(); }
  }
}
