//! `zombiesim/sight.py`: line of sight across the county, for shooting at range. A coarse grid
//! (`sight.cell_m`) of the buildings (how much of each cell is under a roof, how
//! tall the tallest roof is); a line from an eye to a target is walked cell by cell, and
//! wherever it runs below a cell's roofs the buildings may stand in the way, as likely as they
//! cover it. Past the buildings, tree lines and the lie of the ground take their share
//! (`sight.clutter_m`). A chance, not a ray cast. The grid is part of the run's state
//! (`sim.watch.sight`), built by the start.

use super::Run;

pub(crate) const FLOOR_M: f64 = 3.2;
pub(crate) const EYE_M: f64 = 1.6;

/// `Sight.p_clear` on the run's grid (`sim.watch.sight`, built at the start): the chance the
/// line from an eye at (x0, y0), h0 m up, to a target at (x1, y1), h1 m up, is clear. The
/// first 20 m (their own building and yard) and the last 8 m don't count.
pub(crate) fn p_clear(r: &Run, x0: f64, y0: f64, h0: f64, x1: f64, y1: f64, h1: f64) -> f64 {
    let sg = &r.snap.sim.watch.sight;
    let (skip0, skip1) = (20.0, 8.0);
    let d = (x1 - x0).hypot(y1 - y0);
    if d <= skip0 + skip1 {
        return 1.0;
    }
    let cell_ix = |x: f64, y: f64| {
        let cx = ((x / sg.cell).floor() as i64).clamp(0, sg.nx - 1);
        let cy = ((y / sg.cell).floor() as i64).clamp(0, sg.ny - 1);
        (cy * sg.nx + cx) as usize
    };
    let n = ((d - skip0 - skip1) / sg.cell).floor() as i64 + 1;
    let block = sg.block as f32;
    let mut p = 1.0f32;
    for k in 0..n {
        let t = (skip0 + (k as f64 + 0.5) * ((d - skip0 - skip1) / n as f64)) / d;
        let i = cell_ix(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
        let line = h0 + (h1 - h0) * t;
        if f64::from(sg.roof.data[i]) > line {
            p *= 1.0 - (block * sg.cover.data[i]).min(0.95);
        }
    }
    // tree lines, fences, the lie of the ground: less of it in the way from up high
    let lift = 1.0 + (h0 - EYE_M).max(0.0) / 6.0;
    f64::from(p) * (-d / (sg.clutter * lift)).exp()
}

/// `sight.eye_height`: how high person `i`'s eyes are: on the ground or at a window on their
/// floor.
pub(crate) fn eye_height(r: &Run, i: usize) -> f64 {
    let h = &r.snap.sim.H;
    if h.b.data[i] < 0 || h.mode.data[i] != 0 {
        return EYE_M;
    }
    f64::from(h.floor.data[i]) * FLOOR_M + EYE_M
}
