//! `scipy.spatial.cKDTree` (scipy 1.18.1) for 2-D points: the same answers, ties and order.
//!
//! PLACEHOLDER: brute force with the right interface. Distances are right; the order of
//! ball queries and of equal-distance neighbours is not yet scipy's.

pub struct KdTree {
    pts: Vec<[f64; 2]>,
}

impl KdTree {
    /// `cKDTree(points)` with the defaults (leafsize 16, balanced, compact).
    pub fn new(points: Vec<[f64; 2]>) -> KdTree {
        KdTree { pts: points }
    }

    pub fn len(&self) -> usize {
        self.pts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pts.is_empty()
    }

    /// `tree.query(x, k, distance_upper_bound=ub)`: k (distance, index) pairs nearest first,
    /// padded with `(inf, len())` where fewer than k lie within `ub`.
    pub fn query(&self, x: [f64; 2], k: usize, ub: f64) -> Vec<(f64, usize)> {
        let mut all: Vec<(f64, usize)> = self
            .pts
            .iter()
            .enumerate()
            .map(|(i, p)| (((p[0] - x[0]).powi(2) + (p[1] - x[1]).powi(2)).sqrt(), i))
            .filter(|(d, _)| *d < ub)
            .collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        all.truncate(k);
        while all.len() < k {
            all.push((f64::INFINITY, self.pts.len()));
        }
        all
    }

    /// `tree.query_ball_point(x, r)` for one point: indices within r, in the tree's order
    /// (a many-point call sorts each list; sort the result for that).
    pub fn query_ball_point(&self, x: [f64; 2], r: f64) -> Vec<usize> {
        (0..self.pts.len())
            .filter(|&i| {
                let p = self.pts[i];
                (p[0] - x[0]).powi(2) + (p[1] - x[1]).powi(2) <= r * r
            })
            .collect()
    }
}
