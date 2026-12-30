//! How a car got from one place to another between two ticks: the quickest way by road.
//!
//! A tick is five minutes, and most drives in town begin and end inside one. The engine keeps no
//! trace of the roads taken, so for the eye they are found again here. It is a guess at a detail
//! (which street), never told as a fact and never seen by the engine.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use sim_core::state::generated::World;

const SQUARE: f32 = 500.0;
/// Nodes looked at before giving a drive up: a straight line then.
const MOST: usize = 6000;

pub struct Ways {
    x: Vec<f32>,
    y: Vec<f32>,
    /// Edges out of node n: `at[n]..at[n + 1]`.
    at: Vec<u32>,
    to: Vec<u32>,
    /// m over the road's speed.
    cost: Vec<f32>,
    /// Of the fastest road, in the unit of `cost`.
    top: f32,
    near: HashMap<(i32, i32), Vec<u32>>,
}

/// A number to sort by.
#[derive(PartialEq)]
pub(crate) struct By(pub f32);
impl Eq for By {}
impl PartialOrd for By {
    fn partial_cmp(&self, o: &By) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for By {
    fn cmp(&self, o: &By) -> std::cmp::Ordering {
        self.0.total_cmp(&o.0)
    }
}

impl Ways {
    pub fn read(w: &World) -> Ways {
        let (x, y) = (w.node_x.data.clone(), w.node_y.data.clone());
        Ways::new(x, y, &w.e_u.data, &w.e_v.data, &w.e_speed.data)
    }

    pub fn new(x: Vec<f32>, y: Vec<f32>, u: &[i32], v: &[i32], speed: &[f32]) -> Ways {
        let n = x.len();
        let mut at = vec![0u32; n + 1];
        u.iter().for_each(|&u| at[u as usize + 1] += 1);
        (0..n).for_each(|k| at[k + 1] += at[k]);
        let mut next = at.clone();
        let (mut to, mut cost) = (vec![0; u.len()], vec![0.0; u.len()]);
        for ((&u, &v), &speed) in u.iter().zip(v).zip(speed) {
            let (u, v) = (u as usize, v as usize);
            let k = next[u] as usize;
            next[u] += 1;
            (to[k], cost[k]) = (v as u32, (x[u] - x[v]).hypot(y[u] - y[v]) / speed.max(1.0));
        }
        let mut near: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for k in 0..n {
            near.entry(square(x[k], y[k])).or_default().push(k as u32);
        }
        let top = speed.iter().copied().fold(1.0, f32::max);
        Ways { x, y, at, to, cost, top, near }
    }

    fn nearest(&self, x: f32, y: f32) -> Option<u32> {
        let (i, j) = square(x, y);
        let around = (-1..=1).flat_map(|a| (-1..=1).map(move |b| (i + a, j + b)));
        let all = around.filter_map(|k| self.near.get(&k)).flatten().copied();
        let d = |k: u32| (self.x[k as usize] - x).hypot(self.y[k as usize] - y);
        all.min_by(|&a, &b| d(a).total_cmp(&d(b)))
    }

    /// How many roads lead away from the crossing at a place (0: none within a meter).
    pub fn meets(&self, x: f32, y: f32) -> usize {
        let Some(n) = self.nearest(x, y).map(|n| n as usize) else { return 0 };
        if (self.x[n] - x).hypot(self.y[n] - y) > 1.0 {
            return 0;
        }
        (self.at[n + 1] - self.at[n]) as usize
    }

    /// The corners on the way from one place to another, both included.
    pub fn between(&self, a: (f32, f32), b: (f32, f32)) -> Vec<(f32, f32)> {
        let straight = vec![a, b];
        let (Some(from), Some(goal)) = (self.nearest(a.0, a.1), self.nearest(b.0, b.1)) else { return straight };
        let (gx, gy) = (self.x[goal as usize], self.y[goal as usize]);
        let left = |n: u32| (self.x[n as usize] - gx).hypot(self.y[n as usize] - gy) / self.top;
        let mut best: HashMap<u32, (f32, u32)> = HashMap::from([(from, (0.0, from))]);
        let mut open = BinaryHeap::from([Reverse((By(left(from)), from))]);
        let mut seen = 0;
        while let Some(Reverse((By(f), n))) = open.pop() {
            if n == goal {
                let mut out = vec![b];
                let mut k = goal;
                loop {
                    out.push((self.x[k as usize], self.y[k as usize]));
                    let back = best[&k].1;
                    if back == k {
                        break;
                    }
                    k = back;
                }
                out.push(a);
                out.reverse();
                return tidy(out);
            }
            let g = best[&n].0;
            if f > g + left(n) + 0.01 {
                continue; // a better way here was found since
            }
            seen += 1;
            if seen > MOST {
                break;
            }
            for e in self.at[n as usize] as usize..self.at[n as usize + 1] as usize {
                let (m, g) = (self.to[e], g + self.cost[e]);
                if best.get(&m).is_none_or(|b| g < b.0) {
                    best.insert(m, (g, n));
                    open.push(Reverse((By(g + left(m)), m)));
                }
            }
        }
        straight
    }
}

/// Without turning back on itself at either end: the node nearest to a car on a road can be
/// behind it.
fn tidy(mut p: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    let back = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| {
        let (u, v) = ((b.0 - a.0, b.1 - a.1), (c.0 - b.0, c.1 - b.1));
        u.0 * v.0 + u.1 * v.1 < -0.7 * u.0.hypot(u.1) * v.0.hypot(v.1)
    };
    if p.len() > 2 && back(p[0], p[1], p[2]) {
        p.remove(1);
    }
    let n = p.len();
    if n > 2 && back(p[n - 3], p[n - 2], p[n - 1]) {
        p.remove(n - 2);
    }
    p
}

fn square(x: f32, y: f32) -> (i32, i32) {
    ((x / SQUARE).floor() as i32, (y / SQUARE).floor() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drive_goes_by_road_around_the_block() {
        // a square with one side missing: from one corner to the next, the long way round
        let (x, y) = (vec![0.0, 100.0, 100.0, 0.0], vec![0.0, 0.0, 100.0, 100.0]);
        let w = Ways::new(x, y, &[0, 1, 2, 1, 2, 3], &[1, 2, 3, 0, 1, 2], &[10.0; 6]);
        let p = w.between((-5.0, 0.0), (0.0, 105.0));
        assert_eq!(p, [(-5.0, 0.0), (0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0), (0.0, 105.0)]);
        // nowhere near a road there is nothing better than a straight line
        assert_eq!(w.between((9000.0, 0.0), (0.0, 0.0)).len(), 2);
    }

    #[test]
    fn a_car_does_not_first_back_up() {
        let w = Ways::new(vec![0.0, 100.0, 200.0], vec![0.0; 3], &[0, 1, 1, 2], &[1, 2, 0, 1], &[10.0; 4]);
        assert_eq!(w.between((40.0, 0.0), (160.0, 0.0)), [(40.0, 0.0), (100.0, 0.0), (160.0, 0.0)]);
    }
}
