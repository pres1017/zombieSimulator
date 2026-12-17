//! `world.py::RoadIndex` and `World.nearest_road_point`: the nearest point on any road.
//!
//! Points every 40 m along each edge go in a KD-tree; a query takes the 6 nearest points,
//! the set of their edges, and projects onto each edge in the order Python iterates that set
//! (a strict `<` keeps the first of equally near edges, so the order is part of the answer).

use super::kdtree::KdTree;
use crate::bail;
use crate::error::Result;

pub struct RoadIndex {
    pub tree: KdTree,
    /// the edge of each point
    pub es: Vec<i32>,
}

impl RoadIndex {
    /// `RoadIndex(node_x, node_y, e_u, e_v, e_len, step)`, the arithmetic in numpy's types:
    /// k = max(2, int64(e_len / step) + 1) points per edge at t = i * (1 / (k - 1)) (the last
    /// 1.0), at `x_u + float64(float32(x_v - x_u)) * t`.
    pub fn new(
        node_x: &[f32],
        node_y: &[f32],
        e_u: &[i32],
        e_v: &[i32],
        e_len: &[f32],
        step: f64,
    ) -> Result<RoadIndex> {
        if e_u.len() != e_v.len() || e_u.len() != e_len.len() {
            bail!("RoadIndex: edge columns of different lengths");
        }
        let node = |n: i32| -> Result<usize> {
            let len = node_x.len() as i64;
            let i = n as i64;
            if i < -len || i >= len {
                bail!("RoadIndex: edge end {n} is not a node");
            }
            Ok(if i < 0 { (i + len) as usize } else { i as usize })
        };
        let mut pts = vec![];
        let mut es = vec![];
        for e in 0..e_u.len() {
            let k = ((e_len[e] as f64 / step) as i64 + 1).max(2);
            let inv = 1.0 / (k - 1) as f64;
            let (u, v) = (node(e_u[e])?, node(e_v[e])?);
            let (xu, yu) = (node_x[u], node_y[u]);
            let (dx, dy) = ((node_x[v] - xu) as f64, (node_y[v] - yu) as f64);
            for i in 0..k {
                let t = if i == k - 1 { 1.0 } else { i as f64 * inv };
                pts.push([xu as f64 + dx * t, yu as f64 + dy * t]);
                es.push(e as i32);
            }
        }
        Ok(RoadIndex { tree: KdTree::new(pts), es })
    }

    /// `nearest(x, y)`: (edge, px, py, t), t running 0..1 from e_u to e_v.
    pub fn nearest(
        &self,
        node_x: &[f32],
        node_y: &[f32],
        e_u: &[i32],
        e_v: &[i32],
        x: f64,
        y: f64,
    ) -> Result<(i64, f64, f64, f64)> {
        let ks = self.tree.query([x, y], 6, f64::INFINITY);
        let edges = py_set_order(ks.iter().filter(|&&(_, k)| k < self.es.len()).map(|&(_, k)| self.es[k] as u64));
        let mut best: Option<(f64, i64, f64, f64, f64)> = None;
        let at = |a: &[f32], i: i32| a[if i < 0 { (i as i64 + a.len() as i64) as usize } else { i as usize }] as f64;
        for e in edges {
            let (u, v) = (e_u[e as usize], e_v[e as usize]);
            let (ax, ay) = (at(node_x, u), at(node_y, u));
            let (dx, dy) = (at(node_x, v) - ax, at(node_y, v) - ay);
            let l2 = dx * dx + dy * dy;
            let t = if l2 <= 0.0 { 0.0 } else { py_min(1.0, py_max(0.0, ((x - ax) * dx + (y - ay) * dy) / l2)) };
            let (px, py) = (ax + dx * t, ay + dy * t);
            let d2 = py_sq(px - x) + py_sq(py - y);
            if best.is_none_or(|b| d2 < b.0) {
                best = Some((d2, e as i64, px, py, t));
            }
        }
        match best {
            Some((_, e, px, py, t)) => Ok((e, px, py, t)),
            None => bail!("nearest_road_point: the map has no roads"),
        }
    }
}

/// Python's `min(a, b)`: b only when b < a.
fn py_min(a: f64, b: f64) -> f64 {
    if b < a {
        b
    } else {
        a
    }
}

/// Python's `max(a, b)`: b only when b > a.
fn py_max(a: f64, b: f64) -> f64 {
    if b > a {
        b
    } else {
        a
    }
}

/// Python's `x ** 2` on a float: C `pow(x, 2.0)` (the exponent hidden so that the compiler
/// calls libm's pow, as CPython does, instead of turning it into x * x).
fn py_sq(x: f64) -> f64 {
    x.powf(std::hint::black_box(2.0))
}

/// The iteration order of a CPython (3.13) set built by adding these non-negative ints in
/// turn (`{... for ...}`): an int hashes to itself, the table starts at 8 slots, probes
/// linearly up to 9 slots when they fit then by `i = i * 5 + 1 + (perturb >>= 5)`, and grows
/// to 4x the used count once it is 3/5 full.
pub fn py_set_order(items: impl IntoIterator<Item = u64>) -> Vec<u64> {
    const LINEAR_PROBES: usize = 9;
    fn slot(table: &[Option<u64>], h: u64) -> (usize, bool) {
        let mask = table.len() - 1;
        let mut perturb = h;
        let mut i = (h as usize) & mask;
        loop {
            let probes = if i + LINEAR_PROBES <= mask { LINEAR_PROBES } else { 0 };
            for (j, e) in table.iter().enumerate().skip(i).take(probes + 1) {
                match *e {
                    None => return (j, false),
                    Some(k) if k == h => return (j, true),
                    _ => {}
                }
            }
            perturb >>= 5;
            i = (i.wrapping_mul(5).wrapping_add(1).wrapping_add(perturb as usize)) & mask;
        }
    }
    let mut table: Vec<Option<u64>> = vec![None; 8];
    let mut used = 0usize;
    for h in items {
        let (j, present) = slot(&table, h);
        if present {
            continue;
        }
        table[j] = Some(h);
        used += 1;
        let mask = table.len() - 1;
        if used * 5 >= mask * 3 {
            let minused = if used > 50_000 { used * 2 } else { used * 4 };
            let mut size = 8usize;
            while size <= minused {
                size <<= 1;
            }
            let old = std::mem::replace(&mut table, vec![None; size]);
            for k in old.into_iter().flatten() {
                let (j, _) = slot(&table, k);
                table[j] = Some(k);
            }
        }
    }
    table.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::py_set_order;

    #[test]
    fn set_order_matches_cpython() {
        // list({x for x in s}) from CPython 3.13
        let cases: [(&[u64], &[u64]); 6] = [
            (&[5, 13, 21], &[13, 21, 5]),
            (&[0, 8, 16, 24, 32, 40], &[0, 32, 8, 40, 16, 24]),
            (&[58000, 3, 11, 19, 27], &[3, 11, 58000, 19, 27]),
            (&[7, 15, 23, 31, 39, 47], &[39, 7, 15, 47, 23, 31]),
            (&[100, 200, 300, 400, 500, 600], &[100, 200, 300, 400, 500, 600]),
            (&[1, 9, 17, 25, 33, 41], &[1, 33, 9, 41, 17, 25]),
        ];
        for (input, want) in cases {
            assert_eq!(py_set_order(input.iter().copied()), want, "{input:?}");
        }
    }

    #[test]
    fn set_order_repeats_and_small_sets() {
        assert_eq!(py_set_order([3u64, 3, 3]), vec![3]);
        assert_eq!(py_set_order([9u64, 1, 9, 1]), vec![9, 1]);
        assert_eq!(py_set_order([2u64, 1, 0]), vec![0, 1, 2]);
        assert!(py_set_order([]).is_empty());
    }
}
