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
