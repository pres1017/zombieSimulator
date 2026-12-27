//! `zombiesim/walls.py`: where people and the dead *stand* respects building footprints.
//!
//! The footprints (`sim.walls.cx/cy/c/s/hw/hd/rmax`) are stored state; the KD-tree over the
//! centres is rebuilt on first use, as Python rebuilds it on restore.

use super::undead::{Z_IDLE, Z_PRESS};
use super::Run;
use crate::error::Result;
use crate::geo::kdtree::KdTree;
use crate::rng::Generator;
use crate::state::codec::Nd;

const M_WALK: i8 = 1;
/// The few buildings with a corner farther than this from their middle, m, are asked one by one when one looks past
/// what stands about.
const FAR_CORNER: f64 = 40.0;

struct Foot<'a> {
    cx: &'a [f64],
    cy: &'a [f64],
    c: &'a [f64],
    s: &'a [f64],
    hw: &'a [f64],
    hd: &'a [f64],
}

impl Foot<'_> {
    fn local(&self, x: f64, y: f64, b: usize) -> (f64, f64) {
        let (dx, dy) = (x - self.cx[b], y - self.cy[b]);
        (dx * self.c[b] + dy * self.s[b], -dx * self.s[b] + dy * self.c[b])
    }
    fn world(&self, u: f64, v: f64, b: usize) -> (f64, f64) {
        (self.cx[b] + u * self.c[b] - v * self.s[b], self.cy[b] + u * self.s[b] + v * self.c[b])
    }
}

pub(super) fn ensure_tree(r: &mut Run) {
    let w = &r.snap.sim.walls;
    let n = w.cx.as_ref().map_or(0, |a| a.data.len());
    if r.walls_tree.as_ref().is_some_and(|t| t.len() == n) {
        return;
    }
    let (cx, cy) = (w.cx.as_ref(), w.cy.as_ref());
    let pts = match (cx, cy) {
        (Some(cx), Some(cy)) => cx.data.iter().zip(&cy.data).map(|(&x, &y)| [x, y]).collect(),
        _ => vec![],
    };
    r.walls_tree = Some(KdTree::new(pts));
    let ft = foot(r);
    let large = (0..ft.hw.len()).filter(|&b| ft.hw[b].hypot(ft.hd[b]) > FAR_CORNER).collect();
    r.walls_large = large;
}

fn foot(r: &Run) -> Foot<'_> {
    let w = &r.snap.sim.walls;
    fn d(a: &Option<Nd<f64, 1>>) -> &[f64] {
        a.as_ref().map_or(&[][..], |a| &a.data[..])
    }
    Foot { cx: d(&w.cx), cy: d(&w.cy), c: d(&w.c), s: d(&w.s), hw: d(&w.hw), hd: d(&w.hd) }
}

/// `Walls.push_out(x, y, skip)`: points standing inside a footprint (other than `skip`, per
/// point) are moved out through the nearer face. Returns float64 (x, y) and the moved mask.
pub(super) fn push_out(r: &mut Run, xs: &[f64], ys: &[f64], skip: Option<&[i32]>) -> (Vec<f64>, Vec<f64>, Vec<bool>) {
    let (mut x, mut y) = (xs.to_vec(), ys.to_vec());
    let mut moved = vec![false; x.len()];
    if !r.snap.sim.walls.on || x.is_empty() {
        return (x, y, moved);
    }
    ensure_tree(r);
    let margin = 1.0;
    let rmax = r.snap.sim.walls.rmax.unwrap_or(0.0);
    let n = r.snap.sim.walls.n.unwrap_or(0) as usize;
    let tree = r.walls_tree.as_ref().unwrap();
    let ft = foot(r);
    // one query for all points first (as the engine does), then the k columns in order
    let idx: Vec<Vec<usize>> =
        (0..x.len()).map(|i| tree.query([x[i], y[i]], 3, rmax).into_iter().map(|q| q.1).collect()).collect();
    #[allow(clippy::needless_range_loop)] // the k columns outermost, in the engine's order
    for col in 0..3 {
        for i in 0..x.len() {
            let bi = idx[i][col];
            if bi >= n || skip.is_some_and(|s| i64::from(s[i]) == bi as i64) {
                continue;
            }
            let (u, v) = ft.local(x[i], y[i], bi);
            let (pu, pv) = (ft.hw[bi] - u.abs(), ft.hd[bi] - v.abs());
            if !(pu > 0.0 && pv > 0.0) {
                continue;
            }
            let su = if u >= 0.0 { 1.0 } else { -1.0 };
            let sv = if v >= 0.0 { 1.0 } else { -1.0 };
            let (u2, v2) = if pu <= pv { (su * (ft.hw[bi] + margin), v) } else { (u, sv * (ft.hd[bi] + margin)) };
            let (nx, ny) = ft.world(u2, v2, bi);
            x[i] = nx;
            y[i] = ny;
            moved[i] = true;
        }
    }
    (x, y, moved)
}

/// Whether a building stands between two places outdoors ([`ensure_tree`] first). One that either of them
/// is at, or in, by its outline does not count.
pub(super) fn between(r: &Run, p: [f64; 2], q: [f64; 2]) -> bool {
    !crossed(r, p, q).is_empty()
}

/// The buildings a straight line outdoors goes through, by number.
fn crossed(r: &Run, p: [f64; 2], q: [f64; 2]) -> Vec<usize> {
    let Some(tree) = r.walls_tree.as_ref().filter(|_| r.snap.sim.walls.on) else { return vec![] };
    let (ft, half) = (foot(r), 0.5 * (q[0] - p[0]).hypot(q[1] - p[1]));
    let mid = [0.5 * (p[0] + q[0]), 0.5 * (p[1] + q[1])];
    let corner = |b: usize| ft.hw[b].hypot(ft.hd[b]);
    let mut near = tree.query_ball_point(mid, half + r.snap.sim.walls.rmax.unwrap_or(0.0).min(FAR_CORNER));
    near.retain(|&b| corner(b) <= FAR_CORNER);
    let reaches = |b: usize| (ft.cx[b] - mid[0]).hypot(ft.cy[b] - mid[1]) <= half + corner(b);
    near.extend(r.walls_large.iter().copied().filter(|&b| reaches(b)));
    near.sort_unstable();
    let through = |b: usize| {
        let ((u0, v0), (u1, v1)) = (ft.local(p[0], p[1], b), ft.local(q[0], q[1], b));
        let at = |u: f64, v: f64| u.abs() <= ft.hw[b] && v.abs() <= ft.hd[b];
        if at(u0, v0) || at(u1, v1) {
            return false;
        }
        // the part of the line that is within its walls, one way and the other
        let (mut from, mut to) = (0.0f64, 1.0f64);
        for (a, d, w) in [(u0, u1 - u0, ft.hw[b]), (v0, v1 - v0, ft.hd[b])] {
            if d.abs() < 1e-9 {
                if a.abs() > w {
                    return false;
                }
                continue;
            }
            let (s, t) = ((-w - a) / d, (w - a) / d);
            from = from.max(s.min(t));
            to = to.min(s.max(t));
        }
        from < to
    };
    near.retain(|&b| through(b));
    near
}

/// Half of building `b` along its two axes, m.
pub(super) fn half(r: &Run, b: usize) -> (f64, f64) {
    let ft = foot(r);
    (ft.hw[b], ft.hd[b])
}

/// The side of building `b` that a place outside lies on: 0 and 1 across its long axis, 2 and 3 along it.
pub(super) fn side(r: &Run, b: usize, x: f64, y: f64) -> usize {
    let ft = foot(r);
    let (u, v) = ft.local(x, y, b);
    // (how far out it is, not how far along the wall)
    if u.abs() - ft.hw[b] > v.abs() - ft.hd[b] {
        2 + usize::from(u > 0.0)
    } else {
        usize::from(v > 0.0)
    }
}

/// The side of building `b` that looks towards a place, however far off.
pub(super) fn towards(r: &Run, b: usize, x: f64, y: f64) -> usize {
    let (u, v) = foot(r).local(x, y, b);
    if u.abs() > v.abs() {
        2 + usize::from(u > 0.0)
    } else {
        usize::from(v > 0.0)
    }
}

/// `out` m before side `e` of building `b`, `along` m from its middle.
pub(super) fn before(r: &Run, b: usize, e: usize, along: f64, out: f64) -> (f64, f64) {
    let ft = foot(r);
    let s = if e % 2 == 1 { 1.0 } else { -1.0 };
    if e < 2 {
        ft.world(along, s * (ft.hd[b] + out), b)
    } else {
        ft.world(s * (ft.hw[b] + out), along, b)
    }
}

/// How much longer the way from `p` to `q` is around what stands between, m: past each building the shorter
/// half of its breadth, there and back in part ([`ensure_tree`] first). One that either of them is at does not count.
pub(super) fn around(r: &Run, p: [f64; 2], q: [f64; 2]) -> f64 {
    let ft = foot(r);
    crossed(r, p, q).iter().map(|&b| ft.hw[b].min(ft.hd[b])).sum()
}

fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

/// `Walls.at_wall(b, fx, fy, rng)`: points just outside building(s) b, on the side facing (fx, fy).
/// Draws, whatever the points: uniform(-1, 1, n), uniform(0.5, 3, n), normal(0, 3, n) twice.
pub(super) fn at_wall(
    r: &mut Run,
    b: &[i64],
    fx: &[f64],
    fy: &[f64],
    g: &mut Generator,
) -> Result<(Vec<f64>, Vec<f64>)> {
    if !r.snap.sim.walls.on || b.is_empty() {
        return Ok((fx.to_vec(), fy.to_vec()));
    }
    let spread = 3.0;
    let n = b.len();
    let ft = foot(r);
    let mut uni = vec![0.0; n];
    g.uniform_fill(-1.0, 1.0, &mut uni)?;
    let mut u = vec![0.0; n];
    let mut v = vec![0.0; n];
    for k in 0..n {
        let bk = b[k] as usize;
        let (uu, vv) = ft.local(fx[k], fy[k], bk);
        let dc = uu.abs() < 1e-3 && vv.abs() < 1e-3;
        let uu = if dc { uni[k] * ft.hw[bk] + 1e-3 } else { uu };
        let t = 1.0 / (uu.abs() / ft.hw[bk]).max(vv.abs() / ft.hd[bk]).max(1e-6);
        u[k] = uu * t;
        v[k] = vv * t;
    }
    let mut out = vec![0.0; n];
    g.uniform_fill(0.5, spread, &mut out)?;
    let mut nu = vec![0.0; n];
    let mut nv = vec![0.0; n];
    for k in 0..n {
        let bk = b[k] as usize;
        nu[k] = if u[k].abs() / ft.hw[bk] >= v[k].abs() / ft.hd[bk] { sign(u[k]) } else { 0.0 };
        nv[k] = if nu[k] == 0.0 { sign(v[k]) } else { 0.0 };
    }
    let mut ju = vec![0.0; n];
    g.normal_fill(0.0, spread, &mut ju)?;
    let mut jv = vec![0.0; n];
    g.normal_fill(0.0, spread, &mut jv)?;
    let mut wx = vec![0.0; n];
    let mut wy = vec![0.0; n];
    for k in 0..n {
        let bk = b[k] as usize;
        let su = if nu[k] == 0.0 { 1.0 } else { 0.0 };
        let sv = if nv[k] == 0.0 { 1.0 } else { 0.0 };
        let uu = u[k] + nu[k] * out[k] + su * ju[k];
        let vv = v[k] + nv[k] * out[k] + sv * jv[k];
        (wx[k], wy[k]) = ft.world(uu, vv, bk);
    }
    Ok((wx, wy))
}

/// `zombies.sweep_walls` (hourly, at tick % 12 == 9): nobody standing outdoors stands on a roof.
pub(super) fn sweep_walls(r: &mut Run) {
    if !r.snap.sim.walls.on {
        return;
    }
    let cap = r.snap.sim.Z.cap as usize;
    if r.snap.sim._swept.as_ref().is_none_or(|l| l.0.data.len() < cap) {
        let nan = || Nd { shape: [cap], data: vec![f32::NAN; cap] };
        r.snap.sim._swept = Some((nan(), nan()));
    }
    let ids: Vec<usize> = {
        let s = &r.snap.sim;
        let z = &s.Z;
        let last = s._swept.as_ref().unwrap();
        (0..z.n as usize)
            .filter(|&i| {
                let st = z.state.data[i];
                z.alive.data[i]
                    && z.b.data[i] < 0
                    && (st == Z_IDLE || st == Z_PRESS)
                    && (z.x.data[i] != last.0.data[i] || z.y.data[i] != last.1.data[i])
            })
            .collect()
    };
    if !ids.is_empty() {
        let xs: Vec<f64> = ids.iter().map(|&i| f64::from(r.snap.sim.Z.x.data[i])).collect();
        let ys: Vec<f64> = ids.iter().map(|&i| f64::from(r.snap.sim.Z.y.data[i])).collect();
        let (x, y, _) = push_out(r, &xs, &ys, None);
        let s = &mut r.snap.sim;
        let last = s._swept.as_mut().unwrap();
        for (k, &i) in ids.iter().enumerate() {
            s.Z.x.data[i] = x[k] as f32;
            s.Z.y.data[i] = y[k] as f32;
            last.0.data[i] = s.Z.x.data[i];
            last.1.data[i] = s.Z.y.data[i];
        }
    }
    let hs: Vec<usize> = {
        let h = &r.snap.sim.H;
        (0..h.n as usize).filter(|&i| h.alive.data[i] && h.mode.data[i] == M_WALK && !h.moving.data[i]).collect()
    };
    if !hs.is_empty() {
        let h = &r.snap.sim.H;
        let xs: Vec<f64> = hs.iter().map(|&i| f64::from(h.x.data[i])).collect();
        let ys: Vec<f64> = hs.iter().map(|&i| f64::from(h.y.data[i])).collect();
        let skip: Vec<i32> = hs.iter().map(|&i| h.target_b.data[i]).collect();
        let (x, y, mv) = push_out(r, &xs, &ys, Some(&skip));
        let h = &mut r.snap.sim.H;
        for (k, &i) in hs.iter().enumerate() {
            if mv[k] {
                h.x.data[i] = x[k] as f32;
                h.y.data[i] = y[k] as f32;
            }
        }
    }
}
