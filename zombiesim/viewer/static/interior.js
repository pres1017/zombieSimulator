"use strict";
// Interiors and cutaways (overhaul task 9).
//
// A building with its roof off (the one selected, or the one the followed person is in) shows the
// sim's own rooms: rooms.py lays every floor out (a house has a living room, a kitchen, bedrooms; a
// hospital wards off a corridor; a church its nave), /api/rooms hands the same layout to the viewer,
// and the frames say which room each person and each of the dead is in. Each room is furnished by
// what it is, and its people sit, lie or stand in it.
//
// What is the sim's and what is ours: the building, the floor and the room are the sim's. The spot in
// the room (a seat, a bed, a patch of clear floor) is ours, chosen by id so that it holds from frame
// to frame. The furniture is ours too, made from the room's name, the same every time.
//
// One floor is open at a time: the floors below it stand whole, the floors above are lifted off, and
// the walls in front are cut down to the waist so the rooms can be seen. [ and ] change the floor.

const RM_HUB = 1, RM_LOCK = 2, RM_BED = 4, RM_BIG = 8, RM_HOME = 32;
const CUT_H = 1.05;                   // the walls in front, cut down to the waist
const ROOM_H = 2.75;                  // a room's height, for the walls behind

// ------------------------------------------------------------------ the sim's rooms
function roomPlan(i) {
  if (!S.roomPlans) S.roomPlans = new Map();
  if (S.roomPlans.has(i)) return S.roomPlans.get(i);
  S.roomPlans.set(i, null);
  fetch(`/api/rooms?b=${i}`).then((r) => (r.ok ? r.json() : null))
    .then((o) => S.roomPlans.set(i, (o && o[i]) || fallbackRooms(i)))
    .catch(() => S.roomPlans.set(i, fallbackRooms(i)));
  return null;
}
// an older server with no rooms: a plain layout of the same shape
function fallbackRooms(i) {
  const floors = Math.max(1, S.blds[i * 10 + 3]), t = S.blds[i * 10 + 2];
  const home = t === 0 || t === 2 || t === 3;
  const one = home
    ? [{ name: "living room", flags: RM_HUB | RM_BIG | RM_HOME, rect: [0, 0, 0.58, 1] }, { name: "kitchen", flags: 64, rect: [0.58, 0, 1, 0.5] },
      { name: "bedroom", flags: RM_BED | RM_LOCK, rect: [0.58, 0.5, 1, 1] }]
    : [{ name: "main room", flags: RM_HUB | RM_BIG, rect: [0, 0, 1, 0.7] }, { name: "back room", flags: RM_LOCK | RM_BED, rect: [0, 0.7, 1, 1] }];
  return Array.from({ length: floors }, () => one);
}

// what a room is, for its furniture and its floor
function roomStyle(name, kind) {
  const n = (name || "").toLowerCase();
  if (/^apartment \d/.test(n) || n === "apartment upstairs") return "flat";
  if (/bedroom|bunk room|resident room|^room \d/.test(n)) return "bed";
  if (/bath|restroom/.test(n)) return "bath";
  if (n === "kitchen") return kind === "restaurant" || kind === "fire" ? "galley" : "kitchen";
  if (/break room|cafeteria|dining room|fellowship hall/.test(n)) return "dining";
  if (/living room|day room/.test(n)) return "living";
  if (/waiting room|lobby/.test(n)) return "waiting";
  if (/emergency room|ward|patient rooms|exam room|nurse's office|operating room/.test(n)) return n.includes("operating") ? "theatre" : "ward";
  if (/nurses' station|front desk/.test(n)) return "desk";
  if (/classroom/.test(n)) return "class";
  if (n === "gym") return "gym";
  if (/nave|choir loft/.test(n)) return "nave";
  if (/conference/.test(n)) return "conf";
  if (/office|studio|transmitter/.test(n)) return "office";
  if (/shop floor|sales floor|showroom|^store$/.test(n)) return "shop";
  if (/holding cells/.test(n)) return "cells";
  if (/apparatus bay/.test(n)) return "bay";
  if (/factory floor|^warehouse$|loading dock|mezzanine/.test(n)) return "ware";
  if (/pharmacy|dispensary|supply|linen|stockroom|storage|cooler|cold store|tool crib|closet|vault|armory|attic|vestry/.test(n)) return "store";
  if (/hallway|corridor|landing|walkway|stairwell|mudroom/.test(n)) return "hall";
  if (n === "bunker") return "bunker";
  if (n === "shed") return kind === "barn" ? "barn" : "shed";
  if (n === "main room") return kind === "barn" ? "barn" : kind === "shed" ? "shed" : "generic";
  if (n === "back room") return kind === "barn" ? "barn" : "store";
  return "generic";
}

const FL_WOOD = [[156, 112, 72], [138, 98, 62], [170, 130, 88], [150, 120, 86]];
const FL_CARPET = [[150, 140, 124], [118, 124, 138], [140, 112, 100], [122, 134, 112], [160, 150, 136]];
const FL_TILE = [212, 208, 198], FL_LINO = [194, 206, 200], FL_CONC = [150, 150, 146], FL_MAPLE = [204, 162, 108], FL_DIRT = [128, 108, 80];
const PAINT = {
  house: [[232, 226, 212], [218, 224, 226], [226, 218, 196], [206, 216, 204], [236, 232, 224], [224, 208, 196]],
  hospital: [[230, 236, 234]], clinic: [[230, 236, 234]], nursing: [[232, 228, 214]], church: [[236, 228, 212]],
  warehouse: [[176, 178, 176]], barn: [[132, 96, 70]], shed: [[150, 132, 108]], school: [[224, 216, 190]],
  sheriff: [[214, 214, 204]], fire: [[214, 210, 200]], office: [[226, 226, 222]],
};
function floorOf(style, kind, i, k) {
  const inst = /hospital|clinic|nursing|school|sheriff|office|radio|water/.test(kind);
  switch (style) {
    case "living": return hsh(i, 201) < 0.6 ? pickC(FL_WOOD, i, 202) : pickC(FL_CARPET, i, 203);
    case "bed": case "flat": return inst ? FL_LINO : hsh(i * 3 + k, 204) < 0.5 ? pickC(FL_CARPET, i, 205 + k) : pickC(FL_WOOD, i, 202);
    case "kitchen": case "bath": case "galley": return FL_TILE;
    case "dining": return kind === "restaurant" ? pickC(FL_WOOD, i, 202) : FL_LINO;
    case "hall": return inst ? FL_LINO : kind === "warehouse" || kind === "barn" ? FL_CONC : pickC(FL_WOOD, i, 202);
    case "ward": case "theatre": case "desk": case "waiting": case "class": return kind === "church" ? pickC(FL_CARPET, i, 206) : FL_LINO;
    case "gym": return FL_MAPLE;
    case "nave": return pickC(FL_WOOD, i, 207);
    case "office": case "conf": return [128, 132, 140];
    case "shop": return kind === "warehouse" || kind === "gas" ? FL_CONC : FL_TILE;
    case "cells": case "bay": case "ware": case "store": case "bunker": return FL_CONC;
    case "barn": return FL_DIRT;
    case "shed": return [140, 120, 92];
    default: return pickC(FL_WOOD, i, 202);
  }
}

// ------------------------------------------------------------------ the frame rooms are laid out in
// x along the street front (left to right seen from the street), y from the front wall to the back, metres
function roomFrame(R, pts) {
  let ux = R.F.ax, uy = R.F.ay;
  if (R.fe && R.fe.k >= 0) {
    const a = pts[R.fe.k], b = pts[(R.fe.k + 1) % pts.length], l = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1;
    ux = (b[0] - a[0]) / l; uy = (b[1] - a[1]) / l;
  }
  const vx = -uy, vy = ux;                      // inward: left of the front wall on a counter-clockwise outline
  const cx = R.F.cx, cy = R.F.cy;
  let x0 = 1e9, x1 = -1e9, y0 = 1e9, y1 = -1e9;
  for (const p of pts) {
    const x = (p[0] - cx) * ux + (p[1] - cy) * uy, y = (p[0] - cx) * vx + (p[1] - cy) * vy;
    x0 = Math.min(x0, x); x1 = Math.max(x1, x); y0 = Math.min(y0, y); y1 = Math.max(y1, y);
  }
  const M = (x, y) => [cx + (x0 + x) * ux + (y0 + y) * vx, cy + (x0 + x) * uy + (y0 + y) * vy];
  return { M, w: x1 - x0, d: y1 - y0, ux, uy, vx, vy, pts };
}

// ------------------------------------------------------------------ furnishing a room
// items in the room's own metres: boxes {x0,y0,x1,y1,z0,z1,c,top}, flats {flat:[[x,y]..],c} and
// spots {x,y,pose,fx,fy,z} where someone can sit, lie or stand
function furnish(st, kind, i, k, w, d, crowd) {
  const items = [], spots = [];
  const r = (n) => hsh(i * 131 + k * 17, n);
  const box = (x0, y0, x1, y1, z1, c, top, z0) => {
    if (x1 - x0 < 0.05 || y1 - y0 < 0.05 || x0 < 0.05 || y0 < 0.05 || x1 > w - 0.05 || y1 > d - 0.05) return false;
    items.push({ x0, y0, x1, y1, z0: z0 || 0, z1, c, top }); return true;
  };
  const flat = (x0, y0, x1, y1, c) => items.push({ flat: [[x0, y0], [x1, y0], [x1, y1], [x0, y1]], c });
  const seat = (x, y, fx, fy) => spots.push({ x, y, pose: "sit", fx, fy });
  const bedAt = (x0, y0, x1, y1, sheet, alongX) => {
    if (!box(x0, y0, x1, y1, 0.42, [120, 86, 58], [232, 230, 222])) return;
    // the blanket over the foot two-thirds, the pillow at the head (the back wall, or the far end)
    if (alongX) { items.push({ x0: x0 + (x1 - x0) * 0.33, y0, x1, y1, z0: 0.42, z1: 0.5, c: sheet }); box(x0 + 0.08, y0 + 0.12, x0 + 0.45, y1 - 0.12, 0.56, [240, 238, 232]); }
    else { items.push({ x0, y0, x1, y1: y1 - (y1 - y0) * 0.33, z0: 0.42, z1: 0.5, c: sheet }); box(x0 + 0.12, y1 - 0.45, x1 - 0.12, y1 - 0.08, 0.56, [240, 238, 232]); }
    const n = (alongX ? y1 - y0 : x1 - x0) > 1.3 ? 2 : 1;
    for (let j = 0; j < n; j++) {
      const t = (j + 0.5) / n;
      spots.push(alongX ? { x: (x0 + x1) / 2, y: y0 + (y1 - y0) * t, pose: "bed", fx: 0, fy: 1, z: 0.5, ex: (x0 + x1) / 2, ey: y0 - 0.25 }
        : { x: x0 + (x1 - x0) * t, y: (y0 + y1) / 2, pose: "bed", fx: 1, fy: 0, z: 0.5, ex: x0 + (x1 - x0) * t, ey: y0 - 0.25 });
    }
  };
  const SOFA = [[96, 110, 140], [140, 90, 70], [90, 120, 90], [150, 140, 120], [110, 96, 120]];
  const SHEETS = [[96, 120, 168], [168, 96, 96], [120, 150, 110], [200, 186, 150], [140, 120, 170]];
  const WOODC = [116, 82, 52], WHITE = [228, 226, 220], METAL = [132, 138, 144], DARK = [44, 44, 48];
  const chairsAround = (cx, cy, hw, hd, c) => {
    for (const [x, y, fx, fy] of [[cx, cy - hd - 0.35, 0, 1], [cx, cy + hd + 0.35, 0, -1], [cx - hw - 0.35, cy, 1, 0], [cx + hw + 0.35, cy, -1, 0]]) {
      if (box(x - 0.2, y - 0.2, x + 0.2, y + 0.2, 0.45, c)) {
        seat(x, y, fx, fy);
        const bx0 = fx > 0 ? x - 0.2 : fx < 0 ? x + 0.12 : x - 0.2, bx1 = fx > 0 ? x - 0.12 : x + 0.2;
        const by0 = fy > 0 ? y - 0.2 : fy < 0 ? y + 0.12 : y - 0.2, by1 = fy > 0 ? y - 0.12 : y + 0.2;
        box(bx0, by0, bx1, by1, 0.9, c);
      }
    }
  };
  const shelfRow = (x0, y0, x1, y1, z1, c, goods) => {
    if (box(x0, y0, x1, y1, z1, c, [176, 180, 184])) items[items.length - 1].goods = [pickC(goods, i, 300 + items.length), pickC(goods, i, 301 + items.length), pickC(goods, i, 302 + items.length)];
  };
  const GOODS = [[196, 84, 60], [220, 180, 70], [70, 130, 180], [90, 160, 90], [230, 228, 220], [180, 110, 150]];
  switch (st) {
    case "living": {
      const c = pickC(SOFA, i, 211), sl = Math.min(2.3, w - 1.4);
      flat(w * 0.18, d * 0.22, w * 0.82, d * 0.72, pickC([[150, 60, 50], [70, 80, 110], [170, 150, 110], [90, 110, 80]], i, 212));
      if (sl > 1 && d > 2.6) {
        box(w / 2 - sl / 2, d - 0.95, w / 2 + sl / 2, d - 0.42, 0.44, c);
        box(w / 2 - sl / 2, d - 0.42, w / 2 + sl / 2, d - 0.12, 0.86, c);
        const n = sl > 1.8 ? 3 : 2;
        for (let j = 0; j < n; j++) seat(w / 2 - sl / 2 + (j + 0.5) * sl / n, d - 0.68, 0, -1);
        box(w / 2 - 0.55, d - 2.0, w / 2 + 0.55, d - 1.45, 0.42, WOODC);
      }
      if (box(w / 2 - 0.8, 0.15, w / 2 + 0.8, 0.55, 0.5, [86, 64, 46])) box(w / 2 - 0.55, 0.28, w / 2 + 0.55, 0.38, 1.12, DARK, [20, 20, 24], 0.5);
      if (w > 4 && d > 3) { if (box(0.25, d * 0.45, 1.05, d * 0.45 + 0.8, 0.44, pickC(SOFA, i, 213))) { box(0.15, d * 0.45, 0.32, d * 0.45 + 0.8, 0.85, pickC(SOFA, i, 213)); seat(0.68, d * 0.45 + 0.4, 1, 0); } }
      if (w > 5) box(w - 0.45, 0.9, w - 0.12, Math.min(d - 1.2, 2.4), 1.8, [104, 76, 50], pickC(GOODS, i, 214));
      break;
    }
    case "kitchen": case "galley": {
      const top = st === "galley" ? [190, 194, 196] : pickC([[210, 200, 180], [60, 60, 62], [190, 180, 160]], i, 220);
      const cab = st === "galley" ? [176, 180, 184] : pickC([[236, 232, 222], [150, 116, 80], [120, 140, 150]], i, 221);
      box(0.12, d - 0.66, w - 1.0, d - 0.1, 0.9, cab, top);
      box(w - 0.9, d - 0.78, w - 0.15, d - 0.1, 1.8, st === "galley" ? [200, 204, 206] : WHITE);
      if (w > 3.2) items.push({ x0: w * 0.35, y0: d - 0.6, x1: w * 0.35 + 0.6, y1: d - 0.12, z0: 0.9, z1: 0.92, c: DARK });
      if (st === "galley" && d > 3.5) box(w * 0.25, d / 2 - 0.45, w * 0.75, d / 2 + 0.45, 0.9, [186, 190, 194], [208, 210, 212]);
      else if (w > 2.4 && d > 2.8) {
        const cx = w / 2, cy = Math.max(1.2, (d - 0.7) / 2);
        if (box(cx - 0.6, cy - 0.45, cx + 0.6, cy + 0.45, 0.75, WOODC, [150, 112, 74])) chairsAround(cx, cy, 0.6, 0.45, [100, 72, 46]);
      }
      break;
    }
    case "dining": {
      const long = kind === "school" || kind === "church" || kind === "nursing";
      const tw = long ? 1.2 : 0.45, td = long ? 0.4 : 0.45, gx = long ? 3.2 : 2.2, gy = long ? 2.0 : 2.2;
      for (let x = 1.2 + tw; x < w - tw - 0.6; x += gx) for (let y = 1.2 + td; y < d - td - 0.6; y += gy) {
        if (!box(x - tw, y - td, x + tw, y + td, 0.75, long ? [196, 192, 182] : WOODC, long ? [210, 206, 196] : null)) continue;
        if (long) for (let j = -1; j <= 1; j += 2) for (let q = -1; q <= 1; q += 2) { const sx = x + j * tw * 0.5, sy = y + q * (td + 0.32); if (box(sx - 0.2, sy - 0.18, sx + 0.2, sy + 0.18, 0.45, [80, 110, 150])) seat(sx, sy, 0, -q); }
        else chairsAround(x, y, tw, td, [90, 64, 40]);
      }
      if (kind === "restaurant" && w > 5) box(0.15, d - 0.8, w * 0.45, d - 0.15, 1.05, [110, 70, 44], [150, 110, 70]);
      break;
    }
    case "bed": case "flat": {
      const sheet = pickC(SHEETS, i * 7 + k, 230);
      const bunk = /bunk|resident/.test(kind) || kind === "fire" || kind === "nursing";
      const motel = kind === "motel";
      const single = bunk || (w < 2.6 && d < 3.6) || (!motel && hsh(i * 5 + k, 231) < 0.35 && k > 0);
      if (kind === "fire" || (kind === "bunker")) {
        for (let x = 0.3; x + 0.95 < w - 0.2; x += 1.5) bedAt(x, d - 2.2, x + 0.95, d - 0.15, [110, 120, 90]);
      } else if (d >= 2.5) {
        const bw = single ? 0.95 : 1.55, x0 = Math.max(0.3, Math.min(w - bw - 0.3, w * (0.3 + 0.4 * hsh(i * 3 + k, 232)) - bw / 2));
        bedAt(x0, d - 2.15, x0 + bw, d - 0.12, sheet);
        if (single && !bunk && w > 3) bedAt(Math.min(w - 1.25, x0 + 1.9), d - 2.15, Math.min(w - 0.3, x0 + 2.85), d - 0.12, pickC(SHEETS, i * 7 + k, 233));
        box(x0 - 0.55, d - 0.55, x0 - 0.1, d - 0.12, 0.55, [110, 80, 52]);
        if (w > 3 && d > 3.6) box(w - 0.6, 0.3, w - 0.12, 1.4, 1.1, [120, 88, 58]);
      } else if (w >= 2.5) bedAt(0.15, 0.3, 2.25, Math.min(d - 0.15, 1.85), sheet, true);
      if (st === "flat" && d > 4 && w > 3) {
        if (box(0.3, 0.4, 1.9, 0.95, 0.44, pickC(SOFA, i * 3 + k, 234))) { seat(0.75, 0.7, 0, 1); seat(1.45, 0.7, 0, 1); }
        if (box(w - 1.4, 0.5, w - 0.5, 1.3, 0.75, WOODC)) chairsAround(w - 0.95, 0.9, 0.45, 0.4, [100, 72, 46]);
      }
      break;
    }
    case "bath": {
      if (w > 1.8 && d > 1.2) box(0.12, d - 0.82, Math.min(1.75, w - 0.7), d - 0.1, 0.55, WHITE, [196, 214, 222]);
      box(w - 0.6, 0.25, w - 0.15, 0.85, 0.45, WHITE);
      if (w > 1.5) box(w - 0.6, d - 0.6, w - 0.12, d - 0.12, 0.85, WHITE, [226, 232, 236]);
      break;
    }
    case "ward": case "theatre": {
      const sheet = [92, 164, 164];
      if (st === "theatre") {
        box(w / 2 - 0.4, d / 2 - 1.0, w / 2 + 0.4, d / 2 + 1.0, 0.9, [140, 150, 156], [96, 160, 150]);
        spots.push({ x: w / 2, y: d / 2, pose: "bed", fx: 1, fy: 0, z: 0.95, ex: w / 2 - 0.8, ey: d / 2 });
        box(w / 2 + 0.9, d / 2 - 0.3, w / 2 + 1.5, d / 2 + 0.3, 0.95, METAL);
        box(0.2, d - 0.6, w - 0.2, d - 0.12, 1.4, [190, 196, 200]);
        break;
      }
      // beds with their heads to the back wall (and the front, in a deep room), a curtain between
      const rows = d > 6.5 ? 2 : 1;
      for (let row = 0; row < rows; row++) {
        const y0 = row === 0 ? d - 2.25 : 0.15, y1 = row === 0 ? d - 0.12 : 2.28;
        for (let x = 0.4; x + 0.95 < w - 0.3; x += 2.3) {
          if (!box(x, y0, x + 0.95, y1, 0.55, [176, 184, 190], [236, 238, 236])) continue;
          items.push({ x0: x, y0: row ? y0 + 0.75 : y0, x1: x + 0.95, y1: row ? y1 : y1 - 0.75, z0: 0.55, z1: 0.62, c: sheet });
          const hy = row ? y0 + 0.25 : y1 - 0.25;
          box(x + 1.1, hy - 0.04, x + 1.16, hy + 0.04, 1.85, METAL);
          if (x + 2.15 < w - 0.2 && box(x + 1.55, y0 + 0.1, x + 1.6, y1 - 0.1, 1.75, [186, 214, 224])) items[items.length - 1].alpha = 0.55;
          spots.push({ x: x + 0.47, y: (y0 + y1) / 2, pose: "bed", fx: 0, fy: row ? 1 : -1, z: 0.6, ex: x + 1.35, ey: (y0 + y1) / 2 });
          if (box(x + 1.15, row ? y1 - 0.55 : y0 + 0.15, x + 1.5, row ? y1 - 0.15 : y0 + 0.55, 0.45, [120, 150, 170])) seat(x + 1.32, row ? y1 - 0.35 : y0 + 0.35, -1, 0);
        }
      }
      break;
    }
    case "desk": {
      box(w * 0.2, d * 0.45, w * 0.8, d * 0.45 + 0.65, 1.05, [176, 170, 160], [206, 202, 194]);
      box(w * 0.2 - 0.65, d * 0.45, w * 0.2, d * 0.45 + 1.6, 1.05, [176, 170, 160], [206, 202, 194]);
      for (let x = w * 0.3; x < w * 0.75; x += 1.3) if (box(x - 0.22, d * 0.45 + 0.9, x + 0.22, d * 0.45 + 1.3, 0.48, [60, 64, 72])) seat(x, d * 0.45 + 1.1, 0, -1);
      box(0.15, d - 0.5, Math.min(w - 0.15, 2.6), d - 0.12, 1.3, [150, 156, 160]);
      break;
    }
    case "waiting": {
      const c = kind === "hospital" || kind === "clinic" ? [74, 120, 160] : pickC(SOFA, i, 240);
      for (let x = 0.5; x < w - 0.5; x += 0.62) if (box(x - 0.25, d - 0.65, x + 0.25, d - 0.15, 0.46, c)) seat(x, d - 0.42, 0, -1);
      for (let y = 1.0; y < d - 1.0; y += 0.62) if (box(0.15, y - 0.25, 0.65, y + 0.25, 0.46, c)) seat(0.42, y, 1, 0);
      if (w > 4 && d > 3) box(w / 2 - 0.5, d / 2 - 0.35, w / 2 + 0.5, d / 2 + 0.35, 0.42, WOODC);
      if (w > 5) box(w - 2.3, 0.6, w - 0.4, 1.2, 1.05, [150, 120, 90], [196, 186, 170]);
      break;
    }
    case "class": {
      box(w * 0.25, d - 0.14, w * 0.75, d - 0.08, 2.1, [44, 70, 56], null, 0.9);
      box(w / 2 - 0.7, d - 1.7, w / 2 + 0.7, d - 1.0, 0.75, WOODC);
      for (let y = 0.9; y < d - 2.6; y += 1.2) for (let x = 0.7; x < w - 0.6; x += 1.1) {
        if (box(x - 0.32, y + 0.05, x + 0.32, y + 0.5, 0.7, [176, 150, 110])) { box(x - 0.2, y - 0.35, x + 0.2, y - 0.02, 0.44, [70, 100, 150]); seat(x, y - 0.18, 0, 1); }
      }
      break;
    }
    case "gym": {
      // the court painted on the floor; bleachers down one side; cots when it is a shelter
      items.push({ lines: [[[1, 1], [w - 1, 1], [w - 1, d - 1], [1, d - 1], [1, 1]], [[w / 2, 1], [w / 2, d - 1]]], c: [236, 232, 220] });
      for (let j = 0; j < 3; j++) box(0.15, d - 0.6 - j * 0.6, Math.min(w - 0.15, 14), d - 0.15 - j * 0.6 + (j ? 0 : 0), 0.45 * (3 - j), [150, 140, 128], [176, 166, 150]);
      if (crowd > 6) for (let y = 1.2; y < d - 3.0; y += 2.4) for (let x = 0.8; x + 0.75 < w - 0.6; x += 1.25) {
        if (box(x, y, x + 0.75, y + 1.9, 0.4, [96, 110, 76], [120, 136, 92])) spots.push({ x: x + 0.37, y: y + 0.95, pose: "bed", fx: 0, fy: -1, z: 0.42, ex: x + 1.0, ey: y + 0.95 });
      }
      break;
    }
    case "nave": {
      // the altar at the back on a step, pews in two blocks either side of the aisle, a runner up the aisle
      const loft = kind !== "church";
      const pd = Math.min(3.2, d * 0.28);
      if (!loft) {
        box(0.15, d - pd, w - 0.15, d - 0.12, 0.32, [130, 92, 62], [150, 50, 46]);
        box(w / 2 - 0.85, d - pd * 0.62, w / 2 + 0.85, d - pd * 0.62 + 0.7, 1.05, [236, 232, 222], null, 0.32);
        box(w / 2 + 1.6, d - pd + 0.35, w / 2 + 2.2, d - pd + 0.9, 1.25, [110, 76, 50], null, 0.32);
        box(w / 2 - 0.07, d - 0.2, w / 2 + 0.07, d - 0.12, 2.6, [190, 160, 90], null, 0.6);
        box(w / 2 - 0.5, d - 0.2, w / 2 + 0.5, d - 0.12, 2.15, [190, 160, 90], null, 2.0);
      }
      const aisle = Math.min(1.6, w * 0.16);
      flat(w / 2 - aisle * 0.35, 0.3, w / 2 + aisle * 0.35, d - pd, [140, 40, 40]);
      for (let y = 1.0; y < d - pd - 0.9; y += 1.0) {
        for (const [a, b] of [[0.5, w / 2 - aisle / 2], [w / 2 + aisle / 2, w - 0.5]]) {
          if (b - a < 0.8) continue;
          if (!box(a, y, b, y + 0.42, 0.45, [120, 80, 50])) continue;
          box(a, y - 0.1, b, y + 0.02, 0.92, [104, 70, 44]);
          for (let x = a + 0.3; x < b - 0.2; x += 0.62) seat(x, y + 0.2, 0, 1);
        }
      }
      break;
    }
    case "office": case "conf": {
      if (st === "conf" && w > 3 && d > 2.6) {
        const tl = Math.max(1.2, w - 2.4);
        if (box(w / 2 - tl / 2, d / 2 - 0.55, w / 2 + tl / 2, d / 2 + 0.55, 0.75, [96, 70, 46]))
          for (let x = w / 2 - tl / 2 + 0.4; x < w / 2 + tl / 2; x += 0.8) for (const q of [-1, 1]) {
            const y = d / 2 + q * 0.85;
            if (box(x - 0.22, y - 0.22, x + 0.22, y + 0.22, 0.48, [50, 54, 60])) seat(x, y, 0, -q);
          }
        break;
      }
      for (let y = 1.1; y < d - 0.9; y += 2.3) for (let x = 0.4; x + 1.4 < w - 0.3; x += 2.1) {
        if (!box(x, y, x + 1.4, y + 0.7, 0.74, [176, 164, 140], [196, 186, 164])) continue;
        box(x + 0.5, y + 0.45, x + 0.9, y + 0.55, 1.1, DARK, null, 0.74);
        if (box(x + 0.48, y - 0.55, x + 0.92, y - 0.1, 0.48, [50, 54, 60])) seat(x + 0.7, y - 0.32, 0, 1);
      }
      for (let x = 0.3; x < Math.min(w - 0.3, 3); x += 0.55) box(x, d - 0.6, x + 0.48, d - 0.12, 1.3, [150, 154, 158]);
      break;
    }
    case "shop": {
      const front = kind === "gunshop" ? 1.6 : Math.min(3.2, d * 0.3);
      if (kind === "gunshop") {
        // glass cases in a U and the long guns racked along the back wall
        box(1.0, front, w - 1.0, front + 0.6, 0.95, [120, 96, 70], [168, 196, 204]);
        box(1.0, front + 0.6, 1.6, d - 1.4, 0.95, [120, 96, 70], [168, 196, 204]);
        box(w - 1.6, front + 0.6, w - 1.0, d - 1.4, 0.95, [120, 96, 70], [168, 196, 204]);
        box(0.3, d - 0.3, w - 0.3, d - 0.12, 2.1, [96, 66, 42], null, 0.8);
        items.push({ rack: true, x0: 0.4, x1: w - 0.4, y: d - 0.32, z0: 1.0, z1: 1.95 });
        break;
      }
      const sh = kind === "pharmacy" ? 1.3 : 1.5;
      for (let x = 1.2; x + 0.9 < w - 1.0; x += 2.5) shelfRow(x, front, x + 0.9, d - 1.6, sh, [150, 154, 158], GOODS);
      box(0.15, d - 0.75, w - 0.15, d - 0.12, kind === "pharmacy" ? 1.05 : 1.9, kind === "grocery" || kind === "gas" ? [170, 200, 214] : [150, 154, 158], kind === "pharmacy" ? [200, 196, 186] : null);
      for (let x = 0.8; x < Math.min(w - 1.0, 9); x += 2.6) box(x, 0.6, x + 0.7, Math.min(front - 0.6, 2.4), 0.92, [80, 84, 90], [60, 64, 70]);
      break;
    }
    case "cells": {
      const y = d * 0.45;
      items.push({ bars: true, x0: 0.15, x1: w - 0.15, y, z1: 2.3 });
      for (let x = 0.2; x + 1.9 < w - 0.1; x += 2.6) bedAt(x, d - 0.85, x + 1.9, d - 0.15, [140, 146, 140], true);
      if (w > 3) for (let x = 2.4; x < w - 0.3; x += 2.6) box(x, y, x + 0.08, d - 0.12, 2.3, [100, 104, 110]);
      break;
    }
    case "bay": {
      for (let x = 0.8; x + 2.5 < w - 0.6; x += 4.2) {
        if (!box(x, 0.8, x + 2.5, Math.min(d - 1.2, 9.0), 2.2, [178, 36, 32], [196, 44, 38], 0.4)) continue;
        box(x, 0.8, x + 2.5, 2.6, 2.9, [178, 36, 32], [190, 190, 186], 0.4);
        box(x - 0.02, 0.7, x + 2.52, 0.82, 2.4, [60, 70, 80], null, 1.6);
      }
      for (let y = 1.0; y < d - 1.0; y += 0.7) box(w - 0.6, y, w - 0.12, y + 0.6, 1.9, [150, 150, 140]);
      break;
    }
    case "ware": {
      // pallet racking in rows, crates in the open by the doors
      const rackH = Math.min(3.2, ROOM_H);
      for (let x = 1.4; x + 1.1 < w - 1.2; x += 3.6) {
        if (!box(x, Math.min(4, d * 0.3), x + 1.1, d - 1.0, rackH, [176, 132, 84], [168, 128, 82])) continue;
        box(x - 0.06, Math.min(4, d * 0.3) - 0.06, x + 1.16, Math.min(4, d * 0.3) + 0.04, rackH + 0.15, [214, 110, 40]);
      }
      for (let j = 0; j < Math.min(8, w * d / 60); j++) {
        const x = 0.8 + r(250 + j) * (w - 2.4), y = 0.6 + r(260 + j) * Math.min(2.4, d * 0.25);
        box(x, y, x + 1.1, y + 1.1, 0.15 + (r(270 + j) < 0.6 ? 1.0 : 0.5), [168, 128, 82], [184, 144, 96]);
      }
      break;
    }
    case "store": case "bunker": {
      box(0.12, d - 0.55, w - 0.12, d - 0.12, 1.9, METAL, pickC(GOODS, i * 3 + k, 280));
      if (d > 2) box(0.12, 0.5, 0.55, d - 0.7, 1.9, METAL, pickC(GOODS, i * 3 + k, 281));
      for (let j = 0; j < Math.min(5, w * d / 6); j++) {
        const x = 0.8 + r(282 + j) * Math.max(0.1, w - 2), y = 0.4 + r(287 + j) * Math.max(0.1, d - 1.6);
        box(x, y, x + 0.55, y + 0.45, 0.45, [176, 136, 88]);
      }
      if (st === "bunker") for (let x = 0.8; x + 0.75 < w - 0.3; x += 1.3) if (box(x, 0.4, x + 0.75, 2.3, 0.4, [96, 110, 76])) spots.push({ x: x + 0.37, y: 1.35, pose: "bed", fx: 0, fy: -1, z: 0.42, ex: x + 1.0, ey: 1.35 });
      break;
    }
    case "barn": {
      for (let j = 0; j < Math.min(14, w * d / 14); j++) {
        const x = 0.4 + r(300 + j) * Math.max(0.1, w * 0.45 - 1.2), y = 0.4 + r(320 + j) * Math.max(0.1, d - 1.0);
        const h = r(340 + j) < 0.5 ? 0.5 : 1.0;
        box(x, y, x + 1.2, y + 0.55, h, [206, 176, 96], [222, 194, 112]);
      }
      for (let y = 0.3; y + 3 < d; y += 3.2) box(w - 3.0, y, w - 2.9, y + 3, 1.35, [120, 88, 60]);
      break;
    }
    case "shed": {
      box(0.12, d - 0.65, Math.min(w - 0.12, 2.4), d - 0.12, 0.9, [130, 96, 64], [150, 114, 78]);
      if (w > 2) box(w - 0.5, 0.3, w - 0.12, d - 0.8, 1.7, METAL, pickC(GOODS, i, 290));
      box(0.5, 0.4, 1.4, 1.5, 0.7, [60, 110, 60]);
      break;
    }
    case "hall": break;
    default: {
      if (w > 2.4 && d > 2.4 && box(w / 2 - 0.6, d / 2 - 0.4, w / 2 + 0.6, d / 2 + 0.4, 0.75, WOODC)) chairsAround(w / 2, d / 2, 0.6, 0.4, [100, 72, 46]);
      box(0.12, d - 0.5, Math.min(w - 0.12, 2.2), d - 0.12, 1.8, [110, 82, 56], pickC(GOODS, i * 3 + k, 295));
    }
  }
  return { items, spots };
}

// ------------------------------------------------------------------ a floor's plan, in the building's frame
function innerOf(i, R, pts) {
  const plan = roomPlan(i);
  if (R.inner && R.inner.plan === plan) return R.inner;
  R.inner = { plan, fr: roomFrame(R, pts), floors: [] };
  return R.inner;
}
function innerFloor(IN, i, R, fl, crowd) {
  const key = fl * 4 + (crowd > 6 ? 1 : 0);
  if (IN.floors[key]) return IN.floors[key];
  const fr = IN.fr, W = fr.w, D = fr.d, kind = R.kind;
  const rooms = IN.plan ? IN.plan[Math.min(fl, IN.plan.length - 1)] || [] : [];
  const inFoot = (x, y) => inPoly(...fr.M(x, y), fr.pts);
  const out = { rooms: [], walls: [], stairs: null, paint: pickC(PAINT[kind] || PAINT[kind === "house_big" || kind === "farm" || kind === "cabin" || kind === "apartment" || kind === "motel" ? "house" : "office"] || PAINT.house, i, 209) };
  const floors = Math.max(1, S.blds[i * 10 + 3]);
  rooms.forEach((rm, k) => {
    const [a, b, c, d] = rm.rect, x0 = a * W, y0 = b * D, x1 = c * W, y1 = d * D;
    const st = roomStyle(rm.name, kind);
    const f = furnish(st, kind, i * 7 + fl, k, x1 - x0, y1 - y0, crowd);
    // into the building's frame; whatever falls outside an irregular outline is left out
    const items = [], spots = [];
    for (const it of f.items) {
      if (it.flat) { items.push({ ...it, flat: it.flat.map(([x, y]) => [x + x0, y + y0]) }); continue; }
      if (it.lines) { items.push({ ...it, lines: it.lines.map((l) => l.map(([x, y]) => [x + x0, y + y0])) }); continue; }
      if (it.bars || it.rack) { items.push({ ...it, x0: it.x0 + x0, x1: it.x1 + x0, y: it.y + y0 }); continue; }
      const o = { ...it, x0: it.x0 + x0, x1: it.x1 + x0, y0: it.y0 + y0, y1: it.y1 + y0 };
      if (!inFoot(o.x0, o.y0) || !inFoot(o.x1, o.y0) || !inFoot(o.x1, o.y1) || !inFoot(o.x0, o.y1)) continue;
      items.push(o);
    }
    for (const sp of f.spots) {
      const o = { ...sp, x: sp.x + x0, y: sp.y + y0 };
      if (o.ex != null) { o.ex += x0; o.ey += y0; }
      if (inFoot(o.x, o.y)) spots.push(o);
    }
    out.rooms.push({ name: rm.name, flags: rm.flags, st, x0, y0, x1, y1, mat: floorOf(st, kind, i, k), items, spots, free: null });
  });
  // the walls between rooms, each line once (a room's right and back sides), with a door to each room
  // on the far side of it
  const near = (p, q) => Math.abs(p - q) < 1e-3;
  for (const A of out.rooms) {
    if (A.x1 < W - 0.05) {
      const gaps = [];
      for (const B of out.rooms) if (near(B.x0, A.x1)) { const lo = Math.max(A.y0, B.y0), hi = Math.min(A.y1, B.y1); if (hi - lo > 1.2) gaps.push((lo + hi) / 2 + (hsh(i, B.x0 * 13 + B.y0) - 0.5) * (hi - lo - 1.2) * 0.6); }
      out.walls.push({ x0: A.x1, y0: A.y0, x1: A.x1, y1: A.y1, gaps });
    }
    if (A.y1 < D - 0.05) {
      const gaps = [];
      for (const B of out.rooms) if (near(B.y0, A.y1)) { const lo = Math.max(A.x0, B.x0), hi = Math.min(A.x1, B.x1); if (hi - lo > 1.2) gaps.push((lo + hi) / 2 + (hsh(i, B.x0 * 7 + B.y1) - 0.5) * (hi - lo - 1.2) * 0.6); }
      out.walls.push({ x0: A.x0, y0: A.y1, x1: A.x1, y1: A.y1, gaps });
    }
  }
  // the stairs: in the stairwell or the landing, else the hub, at its far end
  if (floors > 1 && out.rooms.length) {
    const hub = out.rooms.find((r) => /stairwell|landing/.test(r.name)) || out.rooms.find((r) => r.flags & RM_HUB) || out.rooms[0];
    const rw = hub.x1 - hub.x0, rd = hub.y1 - hub.y0;
    const along = rd >= 3.4 || rd >= rw;           // the flight runs toward the back, else along the front
    const L = Math.min(3.2, (along ? rd : rw) - 0.3), Wd = Math.min(2.2, (along ? rw : rd) - 0.2);
    if (L > 1.5 && Wd > 0.9) {
      const s = along ? { x0: hub.x1 - Wd - 0.1, x1: hub.x1 - 0.1, y0: hub.y1 - L - 0.1, y1: hub.y1 - 0.1, along }
        : { x0: hub.x1 - L - 0.1, x1: hub.x1 - 0.1, y0: hub.y1 - Wd - 0.1, y1: hub.y1 - 0.1, along };
      s.up = fl < floors - 1; s.down = fl > 0;
      if (inFoot(s.x0, s.y0) && inFoot(s.x1, s.y1) && inFoot(s.x0, s.y1) && inFoot(s.x1, s.y0)) {
        out.stairs = s;
        for (const rm of out.rooms) { rm.items = rm.items.filter((it) => it.flat || it.lines || it.bars || it.rack || it.x1 < s.x0 || it.x0 > s.x1 || it.y1 < s.y0 || it.y0 > s.y1); rm.spots = rm.spots.filter((p) => p.x < s.x0 - 0.2 || p.x > s.x1 + 0.2 || p.y < s.y0 - 0.2 || p.y > s.y1 + 0.2); }
      }
    }
  }
  IN.floors[key] = out;
  return out;
}

// clear floor in a room to stand on: a jittered grid around the furniture, closer packed in a crowd
function freeSpots(IN, i, rm, n, stairs) {
  const sp = Math.max(0.42, Math.min(0.85, Math.sqrt(Math.max(1, (rm.x1 - rm.x0) * (rm.y1 - rm.y0)) / Math.max(1, n * 1.6))));
  const q = Math.round(sp * 20);
  if (rm.free && rm.freeQ === q) return rm.free;
  const fr = IN.fr, out = [];
  const blocked = (x, y) => {
    for (const it of rm.items) if (it.x0 != null && !it.bars && !it.rack && it.y0 != null && x > it.x0 - 0.25 && x < it.x1 + 0.25 && y > it.y0 - 0.25 && y < it.y1 + 0.25) return true;
    if (stairs && x > stairs.x0 - 0.3 && x < stairs.x1 + 0.3 && y > stairs.y0 - 0.3 && y < stairs.y1 + 0.3) return true;
    return !inPoly(...fr.M(x, y), fr.pts);
  };
  for (let y = rm.y0 + 0.4; y < rm.y1 - 0.3; y += sp) for (let x = rm.x0 + 0.4; x < rm.x1 - 0.3; x += sp) {
    const jx = x + (hsh(i * 3 + out.length, 401) - 0.5) * sp * 0.5, jy = y + (hsh(i * 5 + out.length, 402) - 0.5) * sp * 0.5;
    if (!blocked(jx, jy)) out.push({ x: jx, y: jy, pose: null });
  }
  if (!out.length) out.push({ x: (rm.x0 + rm.x1) / 2, y: (rm.y0 + rm.y1) / 2, pose: null });
  // in no order, so a few people stand about the room rather than fill it from the front
  out.forEach((p, j) => { p.o = hsh(i * 7 + j, 403); });
  out.sort((a, b) => a.o - b.o);
  rm.free = out; rm.freeQ = q;
  return out;
}

// ------------------------------------------------------------------ which floor is open
function cutFloorOf(i, st, floors, byFl) {
  if (floors <= 1) return 0;
  const clamp = (v) => Math.max(0, Math.min(floors - 1, v | 0));
  if (S.cutOver && S.cutOver.b === i) return clamp(S.cutOver.fl);
  const fe = S.followId >= 0 ? followedEnt() : null;          // the followed person, or what they became
  if (fe && fe.b === i) return clamp(fe.fl);
  // else where it matters most: the living and the dead together, then the most people
  let best = 0, bs = -1;
  for (let fl = 0; fl < floors; fl++) {
    const c = byFl[fl];
    if (!c) continue;
    const sc = (c.h && c.z ? 1e6 : 0) + c.h * 10 + c.z;
    if (sc > bs) { bs = sc; best = fl; }
  }
  return best;
}
function stepCutFloor(d) {
  const c = S.cutLast;
  if (!c) return;
  S.cutOver = { b: c.b, fl: Math.max(0, Math.min(c.floors - 1, c.fl + d)) };
}

// the light indoors: the day's, or by night the lamps (or candles) if anyone is home
function innerMul(i, occ, powered, dark) {
  const m = (S.L || NO_LIGHT).mul;
  if (dark < 0.05) return m;
  const sh = shineOf(i, occ, powered);
  if (!sh || !sh[0]) return m.map((v) => Math.max(v, 0.3));
  const cand = sh[0] === CANDLE, a = Math.min(1, dark * (cand ? 0.75 : 0.95));
  const W = cand ? [0.8, 0.58, 0.4] : [1.0, 0.88, 0.7];
  return m.map((v, j) => v * (1 - a) + W[j] * a);
}
function inRGB(c, mul, m) {
  return `rgb(${Math.min(255, Math.round(c[0] * mul * m[0]))},${Math.min(255, Math.round(c[1] * mul * m[1]))},${Math.min(255, Math.round(c[2] * mul * m[2]))})`;
}

// ------------------------------------------------------------------ drawing the cutaway
// called by drawBuilding3D for a building with its roof off; returns what picks it
function drawCutaway(g, i, R, pts, f, dark, lit, br) {
  const s = S.view.s, T = S.T, A = S.A, st = f < 0.5 ? S.A : S.B;
  const floors = Math.max(1, S.blds[i * 10 + 3]);
  // who is in it, floor by floor
  const byFl = [];
  const at = (fl) => byFl[fl] || (byFl[fl] = { h: 0, z: 0, hs: [], zs: [] });
  for (let p = 0; p < st.hl.length; p++) if (st.hb[p] === i && (st.hl[p] || (A.hl[p] && f < 0.55))) { const c = at(Math.min(floors - 1, Math.max(0, st.hf[p]))); c.h++; c.hs.push(p); }
  for (let z = 0; z < st.zl.length; z++) if (st.zl[z] && st.zb[z] === i) { const c = at(Math.min(floors - 1, Math.max(0, st.zf[z]))); c.z++; c.zs.push(z); }
  const fl = cutFloorOf(i, st, floors, byFl), zf = fl * FLOOR_M;
  S.cutLast = { b: i, fl, floors };
  const here = byFl[fl] || { h: 0, z: 0, hs: [], zs: [] };
  const IN = innerOf(i, R, pts), FLp = innerFloor(IN, i, R, fl, here.h + here.z), fr = IN.fr;
  const occ = S.hasB ? A.bocc[i] : 0;
  const powered = typeof lit === "boolean" ? lit : !!lit[i];
  const m = innerMul(i, occ, powered, dark);
  const ground = pts.map((p) => P(p[0], p[1], 0));
  const topZ = zf + CUT_H, top = pts.map((p) => P(p[0], p[1], topZ));
  const pick = [top, ground];
  const tone = (nx, ny) => faceTone(nx, ny, 0);
  // the floors below: whole, their windows and doors
  const fronts = [], backs = [];
  for (let k = 0; k < pts.length; k++) {
    const k2 = (k + 1) % pts.length, ex = pts[k2][0] - pts[k][0], ey = pts[k2][1] - pts[k][1], len = Math.hypot(ex, ey);
    if (len < 0.01) continue;
    const nx = ey / len, ny = -ex / len;
    (T.b * nx - T.d * ny > 0 ? fronts : backs).push({ k, k2, nx, ny, len });
  }
  const glass = litRGB([52, 66, 76], 1), door = frontDoor(i, R, pts);
  if (zf > 0) for (const w of fronts) {
    const q = [ground[w.k], ground[w.k2], P(pts[w.k2][0], pts[w.k2][1], zf), P(pts[w.k][0], pts[w.k][1], zf)];
    poly(g, q); const wc = wallStyle(R, w.k, w.nx, w.ny); g.fillStyle = wc[0]; g.fill(); if (wc[1]) { g.fillStyle = wc[1]; g.fill(); }
    pick.push(q);
    if (s > 1.2 && w.len * s > 5) drawOpenings(g, i, R, w.k, pts[w.k][0], pts[w.k][1], pts[w.k2][0], pts[w.k2][1], w.len, zf, s, null, glass, false);
  }
  // the open floor
  const slab = pts.map((p) => P(p[0], p[1], zf));
  poly(g, slab); g.fillStyle = inRGB(FL_CONC, 0.8, m); g.fill();
  const rq = (x0, y0, x1, y1, z) => [fr.M(x0, y0), fr.M(x1, y0), fr.M(x1, y1), fr.M(x0, y1)].map((w) => P(w[0], w[1], z));
  g.save(); poly(g, slab); g.clip();
  for (const rm of FLp.rooms) {
    const q = rq(rm.x0, rm.y0, rm.x1, rm.y1, zf);
    poly(g, q); g.fillStyle = inRGB(rm.mat, 0.92, m); g.fill();
    if (s > 5) {                        // boards, or tiles
      const tiled = rm.mat === FL_TILE || rm.mat === FL_LINO || rm.mat === FL_CONC, stp = tiled ? (rm.mat === FL_CONC ? 2.4 : 0.6) : 0.2;
      if ((rm.x1 - rm.x0) / stp < 80) {
        g.strokeStyle = inRGB(rm.mat, tiled ? 0.84 : 0.8, m); g.lineWidth = Math.max(0.4, 0.02 * s);
        g.beginPath();
        for (let x = rm.x0 + stp; x < rm.x1 - 0.01; x += stp) { const a = P(...fr.M(x, rm.y0), zf), b = P(...fr.M(x, rm.y1), zf); g.moveTo(a[0], a[1]); g.lineTo(b[0], b[1]); }
        if (tiled) for (let y = rm.y0 + stp; y < rm.y1 - 0.01; y += stp) { const a = P(...fr.M(rm.x0, y), zf), b = P(...fr.M(rm.x1, y), zf); g.moveTo(a[0], a[1]); g.lineTo(b[0], b[1]); }
        g.stroke();
      }
    }
    for (const it of rm.items) {
      if (it.flat) { poly(g, it.flat.map(([x, y]) => P(...fr.M(x, y), zf + 0.01))); g.fillStyle = inRGB(it.c, 0.9, m); g.fill(); }
      else if (it.lines && s > 2) {
        g.strokeStyle = inRGB(it.c, 0.9, m); g.lineWidth = Math.max(0.6, 0.06 * s); g.beginPath();
        for (const l of it.lines) l.forEach(([x, y], j) => { const v = P(...fr.M(x, y), zf + 0.01); if (j) g.lineTo(v[0], v[1]); else g.moveTo(v[0], v[1]); });
        g.stroke();
      }
    }
  }
  // a stairwell going down: a dark well with its treads
  const ss = FLp.stairs;
  if (ss && ss.down) {
    const half = ss.along ? [ss.x0 + (ss.x1 - ss.x0) / 2, ss.y0, ss.x1, ss.y1] : [ss.x0, ss.y0 + (ss.y1 - ss.y0) / 2, ss.x1, ss.y1];
    poly(g, rq(half[0], half[1], half[2], half[3], zf + 0.01)); g.fillStyle = inRGB([40, 36, 32], 1, m); g.fill();
    g.strokeStyle = inRGB([90, 82, 72], 1, m); g.lineWidth = Math.max(0.5, 0.04 * s); g.beginPath();
    const n = 8;
    for (let j = 1; j < n; j++) {
      const t = j / n;
      const a = ss.along ? fr.M(half[0], half[1] + (half[3] - half[1]) * t) : fr.M(half[0] + (half[2] - half[0]) * t, half[1]);
      const b = ss.along ? fr.M(half[2], half[1] + (half[3] - half[1]) * t) : fr.M(half[0] + (half[2] - half[0]) * t, half[3]);
      const pa = P(a[0], a[1], zf + 0.01), pb = P(b[0], b[1], zf + 0.01); g.moveTo(pa[0], pa[1]); g.lineTo(pb[0], pb[1]);
    }
    g.stroke();
  }
  drawFloorScars(g, i, fr, zf, m);
  // where the door gave way: the door on the floor and splinters
  if (br && fl === 0 && door) {
    const [dx, dy] = door.p;
    const c = [door.p[0] - door.nx * 1.1, door.p[1] - door.ny * 1.1];
    const ca = Math.cos(door.a + 0.5), sa = Math.sin(door.a + 0.5);
    const slabQ = [[-0.5, -0.9], [0.5, -0.9], [0.5, 0.9], [-0.5, 0.9]].map(([u, v]) => P(c[0] + u * ca - v * sa, c[1] + u * sa + v * ca, zf + 0.04));
    poly(g, slabQ); g.fillStyle = inRGB([104, 72, 48], 0.9, m); g.fill();
    g.fillStyle = inRGB([150, 116, 80], 1, m);
    for (let j = 0; j < 9; j++) {
      const a = hsh(i, 500 + j) * 6.28, d = 0.3 + 1.6 * hsh(i, 520 + j);
      const q = P(dx - door.nx * d * 0.8 + Math.cos(a) * 0.5, dy - door.ny * d * 0.8 + Math.sin(a) * 0.5, zf + 0.02);
      g.fillRect(q[0] - 0.12 * s, q[1] - 0.03 * s, 0.24 * s, 0.06 * s);
    }
  }
  g.restore();
  // the walls behind, from inside: the room's paint and its windows letting the day in
  const roomTop = Math.min(ROOM_H, Math.max(1.4, R.eave - zf - 0.2));
  const sky = dark > 0.4 ? [78, 90, 116] : [196, 214, 226];
  for (const w of backs) {
    const a = pts[w.k], b = pts[w.k2];
    const q = [P(a[0], a[1], zf), P(b[0], b[1], zf), P(b[0], b[1], zf + roomTop), P(a[0], a[1], zf + roomTop)];
    poly(g, q); g.fillStyle = inRGB(FLp.paint, tone(-w.nx, -w.ny) * 1.02, m); g.fill();
    const win = R.win;
    if (win && win[0] !== "none" && s > 1.5 && R.kind !== "warehouse") {
      const n = Math.max(1, Math.floor(w.len / win[1])), ww = win[2], z0 = zf + Math.min(win[4], 1.2), z1 = Math.min(zf + roomTop - 0.25, z0 + win[3]);
      g.fillStyle = litRGB(sky, 1);
      for (let j = 0; j < n; j++) {
        const u = (j + 0.5) * w.len / n;
        if (u - ww / 2 < 0.3 || u + ww / 2 > w.len - 0.3) continue;
        const ex = (b[0] - a[0]) / w.len, ey = (b[1] - a[1]) / w.len;
        poly(g, [P(a[0] + ex * (u - ww / 2), a[1] + ey * (u - ww / 2), z0), P(a[0] + ex * (u + ww / 2), a[1] + ey * (u + ww / 2), z0),
          P(a[0] + ex * (u + ww / 2), a[1] + ey * (u + ww / 2), z1), P(a[0] + ex * (u - ww / 2), a[1] + ey * (u - ww / 2), z1)]);
        g.fill();
      }
    }
    // the front door, when the street side is the far side: seen from within, shut or broken open
    if (fl === 0 && door && door.k === w.k) {
      const ex = (b[0] - a[0]) / w.len, ey = (b[1] - a[1]) / w.len, u0 = door.u - door.w / 2, u1 = door.u + door.w / 2, dh = Math.min(roomTop - 0.2, 2.1);
      const dq = [P(a[0] + ex * u0, a[1] + ey * u0, zf), P(a[0] + ex * u1, a[1] + ey * u1, zf), P(a[0] + ex * u1, a[1] + ey * u1, zf + dh), P(a[0] + ex * u0, a[1] + ey * u0, zf + dh)];
      poly(g, dq);
      g.fillStyle = br ? litRGB(dark > 0.4 ? [24, 28, 36] : [120, 132, 110], 1) : litRGB(R.kind === "church" ? [110, 70, 50] : pickC([[110, 74, 52], [60, 70, 90], [140, 40, 36], [60, 80, 60], [226, 222, 214]], i, 56), 0.85);
      g.fill();
      if (br) {
        g.strokeStyle = litRGB([150, 116, 80], 1); g.lineWidth = Math.max(1, 0.1 * s); g.beginPath();
        for (const [p, sgn] of [[dq[0], 1], [dq[1], -1]]) for (let j = 0; j < 5; j++) {
          const yy = p[1] - (0.2 + 0.38 * j) * S.k * s;
          g.moveTo(p[0], yy); g.lineTo(p[0] + sgn * (0.1 + 0.22 * hsh(i, 560 + j)) * s, yy - 0.08 * s);
        }
        g.stroke();
      }
    }
    g.strokeStyle = inRGB(FLp.paint, 0.7, m); g.lineWidth = Math.max(0.6, 0.06 * s);
    g.beginPath(); g.moveTo(q[3][0], q[3][1]); g.lineTo(q[2][0], q[2][1]); g.stroke();
  }
  // everything standing in the rooms, far to near: furniture, the walls between rooms, the stairs, people
  const draw = [];
  const depth = (x, y) => P(...fr.M(x, y), zf)[1];
  const detail = s >= 2.2;
  for (const rm of FLp.rooms) for (const it of rm.items) {
    if (it.flat || it.lines) continue;
    if (!detail && (it.z1 - (it.z0 || 0)) < 1.2) continue;
    if (it.bars || it.rack) draw.push([depth((it.x0 + it.x1) / 2, it.y), 0, it]);
    else draw.push([depth((it.x0 + it.x1) / 2, (it.y0 + it.y1) / 2), 0, it]);
  }
  for (const wl of FLp.walls) {
    // in pieces, so the sort puts each piece among what stands beside it; the doorways left open
    const len = Math.hypot(wl.x1 - wl.x0, wl.y1 - wl.y0), ex = (wl.x1 - wl.x0) / len, ey = (wl.y1 - wl.y0) / len;
    const cuts = [[0, len]];
    for (const gp of wl.gaps) {
      const t = (wl.x0 === wl.x1 ? gp - wl.y0 : gp - wl.x0), hw = 0.5;
      for (let j = cuts.length - 1; j >= 0; j--) { const [a, b] = cuts[j]; if (t + hw <= a || t - hw >= b) continue; cuts.splice(j, 1, ...[[a, t - hw], [t + hw, b]].filter(([p, q]) => q - p > 0.05)); }
    }
    for (const [a, b] of cuts) for (let u = a; u < b - 0.01; u += 1.2) {
      const v = Math.min(b, u + 1.2);
      const seg = [wl.x0 + ex * u, wl.y0 + ey * u, wl.x0 + ex * v, wl.y0 + ey * v];
      if (!inPoly(...fr.M((seg[0] + seg[2]) / 2, (seg[1] + seg[3]) / 2), pts)) continue;   // past an irregular outline
      draw.push([depth((seg[0] + seg[2]) / 2, (seg[1] + seg[3]) / 2), 1, seg]);
    }
  }
  if (ss && ss.up) draw.push([depth((ss.x0 + ss.x1) / 2, (ss.y0 + ss.y1) / 2), 2, ss]);
  // the people and the dead, each in their room (the sim's), at a spot in it (ours)
  const placed = placeInside(IN, FLp, i, st, here, f);
  S.cutPlaced = placed;
  for (const pl of placed) draw.push([P(pl.wx, pl.wy, zf)[1] + 0.01, 3, pl]);
  draw.sort((a, b) => a[0] - b[0]);
  // the followed figure: a room wall standing in front of it is drawn see-through, so it is never hidden
  const fpl = placed.find((pl) => isFollowed(pl.who, pl.id));
  const fq = fpl ? [P(fpl.wx, fpl.wy, zf + fpl.z), P(fpl.wx, fpl.wy, zf + fpl.z + BODY_M)] : null;
  const fd = fpl ? P(fpl.wx, fpl.wy, zf)[1] + 0.01 : 0;
  const masks = (q, d) => {
    if (!fq || d <= fd) return false;
    const x0 = Math.min(...q.map((p) => p[0])), x1 = Math.max(...q.map((p) => p[0])), y0 = Math.min(...q.map((p) => p[1])), y1 = Math.max(...q.map((p) => p[1]));
    const r = 0.5 * s;
    return fq[0][0] + r > x0 && fq[0][0] - r < x1 && fq[0][1] > y0 && fq[1][1] < y1;
  };
  const sideN = [[-fr.vx, -fr.vy], [fr.ux, fr.uy], [fr.vx, fr.vy], [-fr.ux, -fr.uy]];
  const sideTone = sideN.map(([nx, ny]) => (T.b * nx - T.d * ny > 0 ? tone(nx, ny) * 0.95 : 0));
  const topTone = faceTone(0, 0, 1);
  const boxQ = (it) => {
    if (it.y0 == null) return null;
    const q = [];
    for (const [x, y] of [[it.x0, it.y0], [it.x1, it.y0], [it.x1, it.y1], [it.x0, it.y1]]) {
      const w = fr.M(x, y);
      q.push(P(w[0], w[1], zf + (it.z0 || 0)), P(w[0], w[1], zf + it.z1));
    }
    return q;
  };
  for (const [d, kind, it] of draw) {
    if (kind === 0) {
      const q = fq && it.z1 > 0.6 ? boxQ(it) : null;
      g.globalAlpha = q && masks(q, d) ? 0.3 : 1;
      drawInBox(g, fr, it, zf, m, sideTone, topTone, s);
      g.globalAlpha = 1;
    }
    else if (kind === 1) {
      const a = fr.M(it[0], it[1]), b = fr.M(it[2], it[3]);
      const q = [P(a[0], a[1], zf), P(b[0], b[1], zf), P(b[0], b[1], zf + CUT_H), P(a[0], a[1], zf + CUT_H)];
      g.globalAlpha = masks(q, d) ? 0.28 : 1;
      const nx = -(b[1] - a[1]), ny = b[0] - a[0], l = Math.hypot(nx, ny) || 1;
      poly(g, q); g.fillStyle = inRGB(FLp.paint, tone(Math.abs(nx / l), Math.abs(ny / l)) * 0.97, m); g.fill();
      g.strokeStyle = inRGB(FLp.paint, 1.08, m); g.lineWidth = Math.max(1, 0.12 * s);
      g.beginPath(); g.moveTo(q[3][0], q[3][1]); g.lineTo(q[2][0], q[2][1]); g.stroke();
      g.globalAlpha = 1;
    } else if (kind === 2) drawStairsUp(g, fr, it, zf, m, s);
    else drawPlaced(g, it, f, zf);
  }
  // the walls in front: whole up to the floor, then cut down to the waist; the front door in its gap
  for (const w of fronts) {
    const a = pts[w.k], b = pts[w.k2];
    const wc = wallStyle(R, w.k, w.nx, w.ny);
    const ex = (b[0] - a[0]) / w.len, ey = (b[1] - a[1]) / w.len;
    let spans = [[0, w.len]];
    const isDoor = fl === 0 && door && door.k === w.k;
    if (isDoor) spans = [[0, door.u - door.w / 2], [door.u + door.w / 2, w.len]].filter(([p, q]) => q - p > 0.05);
    for (const [u0, u1] of spans) {
      const q = [P(a[0] + ex * u0, a[1] + ey * u0, zf), P(a[0] + ex * u1, a[1] + ey * u1, zf), P(a[0] + ex * u1, a[1] + ey * u1, topZ), P(a[0] + ex * u0, a[1] + ey * u0, topZ)];
      poly(g, q); g.fillStyle = wc[0]; g.fill(); if (wc[1]) { g.fillStyle = wc[1]; g.fill(); }
      pick.push(q);
      // the cut: the wall's thickness, pale, along its top
      g.strokeStyle = inRGB(FLp.paint, 1.1, m); g.lineWidth = Math.max(1.2, 0.2 * s);
      g.beginPath(); g.moveTo(q[3][0], q[3][1]); g.lineTo(q[2][0], q[2][1]); g.stroke();
    }
    if (zf > 0 && s > 1.2) {                     // where one floor sits on the next
      const p0 = P(a[0], a[1], zf), p1 = P(b[0], b[1], zf);
      g.strokeStyle = "rgba(30,28,26,0.45)"; g.lineWidth = Math.max(1, 0.18 * s);
      g.beginPath(); g.moveTo(p0[0], p0[1]); g.lineTo(p1[0], p1[1]); g.stroke();
    }
    if (isDoor) {
      const u0 = door.u - door.w / 2, u1 = door.u + door.w / 2;
      const q = [P(a[0] + ex * u0, a[1] + ey * u0, 0), P(a[0] + ex * u1, a[1] + ey * u1, 0), P(a[0] + ex * u1, a[1] + ey * u1, CUT_H), P(a[0] + ex * u0, a[1] + ey * u0, CUT_H)];
      if (br) {
        // broken in: the frame splintered, nothing in it
        g.strokeStyle = litRGB([150, 116, 80], 1); g.lineWidth = Math.max(1, 0.1 * s);
        g.beginPath();
        for (const [p, sgn] of [[q[0], 1], [q[1], -1]]) for (let j = 0; j < 4; j++) {
          const yy = p[1] - (0.15 + 0.22 * j) * S.k * s;
          g.moveTo(p[0], yy); g.lineTo(p[0] + sgn * (0.12 + 0.2 * hsh(i, 540 + j)) * s, yy - 0.06 * s);
        }
        g.stroke();
      } else {
        poly(g, q); g.fillStyle = litRGB(R.kind === "church" ? [110, 70, 50] : pickC([[110, 74, 52], [60, 70, 90], [140, 40, 36], [60, 80, 60], [226, 222, 214]], i, 56), 1); g.fill();
        if (S.hasB && S.blds[i * 10 + 4] > 0 && A.bhp[i] > S.blds[i * 10 + 4] && s > 2) {
          g.strokeStyle = litRGB([168, 132, 92], 1); g.lineWidth = Math.max(1, 0.18 * s);
          g.beginPath(); g.moveTo(q[0][0] - 0.1 * s, q[0][1] - 0.3 * s * S.k); g.lineTo(q[1][0] + 0.1 * s, q[1][1] - 0.5 * s * S.k);
          g.moveTo(q[0][0] - 0.1 * s, q[0][1] - 0.8 * s * S.k); g.lineTo(q[1][0] + 0.1 * s, q[1][1] - 0.7 * s * S.k); g.stroke();
        }
      }
    }
  }
  // room names (analytical), the floor and who is elsewhere in the building
  if (!S.cine && s >= 5) {
    g.font = "600 10px system-ui, sans-serif"; g.textAlign = "center";
    for (const rm of FLp.rooms) {
      const c = P(...fr.M((rm.x0 + rm.x1) / 2, rm.y0 + 0.35), zf);
      g.fillStyle = "rgba(20,22,24,0.55)"; g.fillText(rm.name, c[0] + 1, c[1] + 1);
      g.fillStyle = "rgba(255,255,255,0.85)"; g.fillText(rm.name, c[0], c[1]);
    }
  }
  if (floors > 1 && s > 1.5) {
    let tx = 0, ty = 1e9;
    for (const q of top) { tx += q[0]; ty = Math.min(ty, q[1]); }
    tx /= top.length;
    let other = 0;
    byFl.forEach((c, k) => { if (c && k !== fl) other += c.h + c.z; });
    const label = `${fl === 0 ? "Ground floor" : `Floor ${fl + 1}`} of ${floors}` + (other ? ` · ${other} on other floors` : "") + "  [ ]";
    g.font = "600 11px system-ui, sans-serif"; g.textAlign = "center";
    g.strokeStyle = "rgba(10,13,12,0.75)"; g.lineWidth = 3; g.lineJoin = "round";
    g.strokeText(label, tx, ty - 10); g.fillStyle = "rgba(255,255,255,0.92)"; g.fillText(label, tx, ty - 10);
  }
  return { pick, top };
}

// the front door: which wall, where along it, how wide (as drawOpenings puts it)
function frontDoor(i, R, pts) {
  const k = R.fe && R.fe.k;
  if (k == null || k < 0) return null;
  const a = pts[k], b = pts[(k + 1) % pts.length], len = Math.hypot(b[0] - a[0], b[1] - a[1]);
  if (len < 2) return null;
  const kind = R.kind, mid = len / 2, shop = R.win && R.win[0] === "shop";
  let u = mid, w = 1.0;
  if (kind === "church") w = 2.0;
  else if (shop || /hospital|clinic|office|school|sheriff/.test(kind)) w = 1.8;
  else if (kind === "warehouse" || kind === "fire" || kind === "barn") w = kind === "barn" ? 3.6 : 3.4;
  else u = mid + (hsh(i, 55) - 0.5) * len * 0.3;
  const ex = (b[0] - a[0]) / len, ey = (b[1] - a[1]) / len;
  return { k, u, w, p: [a[0] + ex * u, a[1] + ey * u], nx: ey, ny: -ex, a: Math.atan2(ey, ex) };
}

function drawInBox(g, fr, b, zf, m, sideTone, topTone, s) {
  if (b.bars) {
    const a = fr.M(b.x0, b.y), c = fr.M(b.x1, b.y), n = Math.max(2, Math.round((b.x1 - b.x0) / 0.14));
    g.strokeStyle = inRGB([70, 74, 80], 1, m); g.lineWidth = Math.max(0.6, 0.04 * s); g.beginPath();
    for (let j = 0; j <= n; j++) { const t = j / n, x = a[0] + (c[0] - a[0]) * t, y = a[1] + (c[1] - a[1]) * t, p = P(x, y, zf), q = P(x, y, zf + Math.min(b.z1, CUT_H + 1.2)); g.moveTo(p[0], p[1]); g.lineTo(q[0], q[1]); }
    const p0 = P(a[0], a[1], zf + Math.min(b.z1, CUT_H + 1.2)), p1 = P(c[0], c[1], zf + Math.min(b.z1, CUT_H + 1.2));
    g.moveTo(p0[0], p0[1]); g.lineTo(p1[0], p1[1]);
    g.stroke();
    return;
  }
  if (b.rack) {
    g.strokeStyle = inRGB([40, 36, 34], 1, m); g.lineWidth = Math.max(0.8, 0.05 * s); g.beginPath();
    for (let x = b.x0; x < b.x1; x += 0.22) { const w = fr.M(x, b.y), p = P(w[0], w[1], zf + b.z0), q = P(w[0], w[1], zf + b.z1); g.moveTo(p[0], p[1]); g.lineTo(q[0] + 0.03 * s, q[1]); }
    g.stroke();
    return;
  }
  const c = [fr.M(b.x0, b.y0), fr.M(b.x1, b.y0), fr.M(b.x1, b.y1), fr.M(b.x0, b.y1)];
  const z0 = zf + (b.z0 || 0), z1 = zf + b.z1;
  const lo = c.map((w) => P(w[0], w[1], z0)), hi = c.map((w) => P(w[0], w[1], z1));
  if (b.alpha) g.globalAlpha = b.alpha;
  for (let k = 0; k < 4; k++) {
    if (!sideTone[k]) continue;
    const k2 = (k + 1) % 4;
    poly(g, [lo[k], lo[k2], hi[k2], hi[k]]); g.fillStyle = inRGB(b.c, sideTone[k], m); g.fill();
    if (b.goods && s > 2) {
      // what is on the shelves: a band of goods on each of three shelves
      for (let j = 0; j < 3; j++) {
        const za = z0 + 0.12 + j * (z1 - z0 - 0.15) / 3, zb = za + (z1 - z0 - 0.15) / 3 * 0.7;
        const wa = c[k], wb = c[k2];
        poly(g, [P(wa[0], wa[1], za), P(wb[0], wb[1], za), P(wb[0], wb[1], zb), P(wa[0], wa[1], zb)]);
        g.fillStyle = inRGB(b.goods[j], sideTone[k], m); g.fill();
      }
    }
  }
  poly(g, hi); g.fillStyle = inRGB(b.top || b.c, topTone * (b.top ? 1 : 1.04), m); g.fill();
  if (s > 6 && b.z1 - (b.z0 || 0) > 0.3) { g.strokeStyle = "rgba(20,18,16,0.25)"; g.lineWidth = 0.6; g.stroke(); }
  if (b.alpha) g.globalAlpha = 1;
}

function drawStairsUp(g, fr, ss, zf, m, s) {
  // a flight rising toward the back of the hall, cut off where the walls are
  const half = ss.down ? (ss.along ? [ss.x0, ss.y0, ss.x0 + (ss.x1 - ss.x0) / 2, ss.y1] : [ss.x0, ss.y0, ss.x1, ss.y0 + (ss.y1 - ss.y0) / 2]) : [ss.x0, ss.y0, ss.x1, ss.y1];
  const n = 16, rise = FLOOR_M / n, shown = Math.ceil((CUT_H + 0.5) / rise);
  const side = [0, 0, 0, 0].map((_, k) => { const N = [[-fr.vx, -fr.vy], [fr.ux, fr.uy], [fr.vx, fr.vy], [-fr.ux, -fr.uy]][k]; return S.T.b * N[0] - S.T.d * N[1] > 0 ? faceTone(N[0], N[1], 0) * 0.92 : 0; });
  const top = faceTone(0, 0, 1);
  for (let j = Math.min(n, shown) - 1; j >= 0; j--) {
    const t0 = j / n;
    const b = ss.along ? { x0: half[0], x1: half[2], y0: half[1] + (half[3] - half[1]) * t0, y1: half[3], z0: 0, z1: (j + 1) * rise, c: [150, 124, 92] }
      : { x0: half[0] + (half[2] - half[0]) * t0, x1: half[2], y0: half[1], y1: half[3], z0: 0, z1: (j + 1) * rise, c: [150, 124, 92] };
    drawInBox(g, fr, b, zf, m, side, top, 0);
  }
}

// ------------------------------------------------------------------ who goes where in a room
function placeInside(IN, FLp, i, st, here, f) {
  const fr = IN.fr, rooms = FLp.rooms, out = [];
  if (!rooms.length) return out;
  const nR = rooms.length, hubK = Math.max(0, rooms.findIndex((r) => r.flags & RM_HUB));
  const hr = (minuteOf(S.tick) % 1440) / 60, night = hr >= 22 || hr < 6;
  const byRoom = rooms.map(() => ({ h: [], z: [] }));
  const roomH = (p) => {
    let r = S.hasRooms ? st.hr[p] : -1;
    if (r < 0 || r >= nR) {                    // an old run: the room is ours, by id, among those that do not lock
      const open = rooms.map((rm, k) => k).filter((k) => !(rooms[k].flags & RM_LOCK));
      r = open.length ? open[Math.floor(hsh(p, 601) * open.length)] : 0;
    }
    return r;
  };
  for (const p of here.hs) byRoom[roomH(p)].h.push(p);
  for (const z of here.zs) { let r = S.hasRooms ? st.zr[z] : -1; if (r < 0 || r >= nR) r = hubK; byRoom[r].z.push(z); }
  const door = frontDoor(i, IN.fr && arch(i), IN.fr.pts);
  rooms.forEach((rm, k) => {
    const { h, z } = byRoom[k];
    if (!h.length && !z.length) return;
    const free = freeSpots(IN, i, rm, h.length + z.length, FLp.stairs);
    const used = new Set();
    // the dead: in from the door side of the room, toward whoever is in it
    const entry = (() => {
      if (door && rm.y0 < 0.1) { const lx = (door.p[0] - fr.M(0, 0)[0]) * fr.ux + (door.p[1] - fr.M(0, 0)[1]) * fr.uy; if (lx > rm.x0 && lx < rm.x1) return [lx, rm.y0]; }
      return [(rm.x0 + rm.x1) / 2, rm.y0];
    })();
    const byEntry = free.map((sp, j) => [Math.hypot(sp.x - entry[0], sp.y - entry[1]) + hsh(j, 610) * 0.6, j]).sort((a, b) => a[0] - b[0]);
    let hx = 0, hy = 0;
    const humanSpots = [];
    // the living: a bed at night, a seat by day, else clear floor; the same spot while the room holds
    const beds = rm.spots.filter((s) => s.pose === "bed"), seats = rm.spots.filter((s) => s.pose === "sit");
    const ward = rm.st === "ward" || rm.st === "theatre";
    const pools = night ? [beds, seats, free] : ward ? [beds, seats, free] : [seats, free, beds];
    const all = [].concat(...pools);
    const taken = new Set();
    const L = Math.max(1, Math.min(all.length, Math.max(h.length, pools[0].length)));
    for (const p of h.slice().sort((a, b) => a - b)) {
      let j = Math.floor(hsh(p, 620) * L), tries = 0;
      while (taken.has(all[j]) && tries++ < all.length) j = (j + 1) % all.length;
      const sp = all[j];
      taken.add(sp);
      if (pools[2].includes(sp)) used.add(sp);
      humanSpots.push([p, sp]);
      hx += sp.x; hy += sp.y;
    }
    if (h.length) { hx /= h.length; hy /= h.length; }
    let e = 0;
    const zSpots = [];
    for (const zid of z.slice().sort((a, b) => a - b)) {
      while (e < byEntry.length && used.has(free[byEntry[e][1]])) e++;
      const sp = e < byEntry.length ? free[byEntry[e++][1]] : { x: entry[0] + (hsh(zid, 630) - 0.5), y: entry[1] + 0.4 + hsh(zid, 631) };
      used.add(sp);
      zSpots.push([zid, sp]);
    }
    const toW = (x, y) => fr.M(x, y);
    const dirW = (dx, dy) => [dx * fr.ux + dy * fr.vx, dx * fr.uy + dy * fr.vy];
    for (const [p, sp] of humanSpots) {
      let pose = null, fx = sp.fx || 0, fy = sp.fy || 0, x = sp.x, y = sp.y, zz = 0, act = "idle";
      if (sp.pose === "sit") pose = "sit";
      else if (sp.pose === "bed") {
        if (night || (ward && hsh(p, 640) < 0.7) || st.hi[p]) { pose = "lie"; zz = sp.z; }
        else { pose = "sit"; x = sp.ex; y = sp.ey; }
      } else if (night && hsh(p, 641) < 0.55 && (rm.flags & RM_HOME || here.h > 6) && !ward) pose = "lie";
      if (z.length) {                          // the dead in the room: face them; fight if that is what they do
        let best = null, bd = 1e9;
        for (const [, q] of zSpots) { const d = Math.hypot(q.x - x, q.y - y); if (d < bd) { bd = d; best = q; } }
        if (best) { fx = best.x - x; fy = best.y - y; }
        if (st.ha[p] === 6) { act = "fight"; pose = null; zz = 0; }
        else if (pose === "lie" && !st.hi[p]) { pose = null; zz = 0; }
      } else if (!sp.pose) { fx = (rm.x0 + rm.x1) / 2 - x + (hsh(p, 642) - 0.5) * 2; fy = (rm.y0 + rm.y1) / 2 - y + (hsh(p, 643) - 0.5) * 2; }
      const w = toW(x, y), d = dirW(fx, fy);
      out.push({ who: "h", id: p, wx: w[0], wy: w[1], z: zz, hint: { pose, fx: d[0], fy: d[1], act }, ring: z.length > 0 });
    }
    for (const [zid, sp] of zSpots) {
      let fx = 0, fy = 1, act = "idle";
      if (h.length) {
        fx = hx - sp.x; fy = hy - sp.y;
        let near = 1e9;
        for (const [, q] of humanSpots) near = Math.min(near, Math.hypot(q.x - sp.x, q.y - sp.y));
        act = near < 1.3 ? "attack" : "idle";
      } else { const a = hsh(zid, 650) * 6.283; fx = Math.cos(a); fy = Math.sin(a); }
      const w = toW(sp.x, sp.y), d = dirW(fx, fy);
      out.push({ who: "z", id: zid, wx: w[0], wy: w[1], z: 0, hint: { pose: null, fx: d[0], fy: d[1], act }, ring: h.length > 0 });
    }
  });
  return out;
}

function drawPlaced(g, pl, f, zf) {
  const s = S.view.s, st = f < 0.5 ? S.A : S.B;
  // occupants and intruders told apart at a glance: a pale ring under the living, a red one under the dead
  if (pl.ring && s > 2.5) {
    const q = P(pl.wx, pl.wy, zf + pl.z), r = Math.max(3, 0.42 * s);
    g.strokeStyle = pl.who === "z" ? "rgba(214,52,40,0.8)" : "rgba(170,220,255,0.75)"; g.lineWidth = Math.max(1, 0.06 * s);
    g.beginPath(); g.ellipse(q[0], q[1], r, r * 0.5 * Math.max(0.3, S.k), 0, 0, Math.PI * 2); g.stroke();
  }
  let pk;
  if (pl.who === "h") {
    const col = S.showInf && st.hi[pl.id] ? INF_COL : S.cine ? null : "#5cb3ff";
    pk = drawFigure(g, pl.wx, pl.wy, "h", pl.id, col, f, 0, 0, zf + pl.z, pl.hint);
    if (isFollowed("h", pl.id)) { const q = P(pl.wx, pl.wy, zf + pl.z); S.followDrawn = [q[0], q[1], pk.box[1]]; S.followDrawnW = [pl.wx, pl.wy]; }
  } else {
    pk = drawFigure(g, pl.wx, pl.wy, "z", pl.id, null, f, S.zkind ? S.zkind[pl.id] : 0, st.zcr[pl.id], zf, pl.hint);
    if (isFollowed("z", pl.id)) { const q = P(pl.wx, pl.wy, zf + pl.z); S.followDrawn = [q[0], q[1], pk.box[1]]; S.followDrawnW = [pl.wx, pl.wy]; }
  }
  S.pickInside.push(pk);
}
