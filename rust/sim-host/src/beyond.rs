//! Roads beyond the county: the map is a rectangle about it, and the roads that lead out of the
//! county end at its line, in the middle of a field. They are drawn on from there to the edge of the
//! map. Only drawn: nobody in the run knows of them, who drives out is gone at the county's line.

use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

use sim_core::state::generated::World;

type P = (f32, f32);

/// m from one corner to the next, how far back a road tells which way it goes, and how much it turns
/// at a corner at most.
const STEP: f32 = 150.0;
const BACK: f32 = 1200.0;
const TURN: f32 = 0.10;
/// Ways out so near each other, that go nearly the same way, go on side by side.
const BESIDE: f32 = 700.0;

/// Stretches of road like those of `Map::roads`.
pub fn roads(w: &World) -> Vec<([f32; 4], u8)> {
    let (width, height) = (w.width as f32, w.height as f32);
    let xy = |n: i32| (w.node_x.data[n as usize], w.node_y.data[n as usize]);
    let to_edge = |p: P| [width - p.0, height - p.1, p.0, p.1];
    let mut next: HashMap<i32, Vec<(i32, u8)>> = HashMap::new();
    for e in 0..w.e_u.data.len() {
        let kind = w.e_class.data[e].max(0) as u8;
        next.entry(w.e_u.data[e]).or_default().push((w.e_v.data[e], kind));
        next.entry(w.e_v.data[e]).or_default().push((w.e_u.data[e], kind));
    }
    // which way each of them goes: from some way back, along the straightest road of its kind
    let mut out: Vec<(P, f32, u8)> = vec![];
    for x in &w.exits {
        let (node, kind) = (x.node as i32, x.cls.unwrap_or(2) as u8);
        let end = xy(node);
        if to_edge(end).iter().any(|d| *d < 5.0) {
            continue;
        }
        let (mut at, mut from, mut gone) = (node, -1, 0.0);
        while gone < BACK {
            let ahead = |n: i32| {
                let (p, q) = (xy(at), xy(n));
                let l = (q.0 - p.0).hypot(q.1 - p.1).max(0.1);
                let so_far = (p.0 - end.0, p.1 - end.1);
                let far = so_far.0.hypot(so_far.1).max(0.1);
                if gone == 0.0 {
                    1.0
                } else {
                    ((q.0 - p.0) * so_far.0 + (q.1 - p.1) * so_far.1) / (l * far)
                }
            };
            let of = next.get(&at).into_iter().flatten().filter(|n| n.0 != from && n.1 == kind);
            let Some(n) = of.map(|n| n.0).max_by(|a, b| ahead(*a).total_cmp(&ahead(*b))).filter(|n| ahead(*n) > 0.5)
            else {
                break;
            };
            let (p, q) = (xy(at), xy(n));
            gone += (q.0 - p.0).hypot(q.1 - p.1).max(0.1);
            (from, at) = (at, n);
        }
        let p = xy(at);
        if gone > 0.0 {
            out.push((end, (end.1 - p.1).atan2(end.0 - p.0), kind));
        }
    }
    // (both sides of a freeway and the roads along it keep together: as the greatest of them goes)
    let ways: Vec<f32> = out
        .iter()
        .map(|a| {
            let near =
                |b: &&(P, f32, u8)| (a.0 .0 - b.0 .0).hypot(a.0 .1 - b.0 .1) < BESIDE && off(b.1, a.1).abs() < 0.45;
            out.iter().filter(near).min_by_key(|b| b.2).map_or(a.1, |b| b.1)
        })
        .collect();
    let mut all = vec![];
    for (&(end, _, kind), &way) in out.iter().zip(&ways) {
        // the edge it comes to soonest
        let ahead = |k: usize| off(k as f32 * FRAC_PI_2, way).cos().max(0.15);
        let edges = to_edge(end);
        let to = (0..4).min_by(|&a, &b| (edges[a] / ahead(a)).total_cmp(&(edges[b] / ahead(b)))).unwrap_or(0);
        let to = to as f32 * FRAC_PI_2;
        let (mut p, mut a) = (end, way);
        for n in 0..1000 {
            // straight on, unless that leads far around
            let wrong = off(to, a);
            a += (wrong.abs() - 0.6).clamp(0.0, TURN).copysign(wrong);
            let mut q = (p.0 + a.cos() * STEP, p.1 + a.sin() * STEP);
            // a lesser road ends at the first of the county that it comes to
            let met = (kind > 1 && n > 2).then(|| meets(w, q)).flatten();
            if let Some(m) = met {
                q = m;
            }
            // (a little over the edge, so that no end is seen)
            all.push(([p.0, p.1, q.0, q.1], kind));
            if met.is_some() || q.0 < 0.0 || q.1 < 0.0 || q.0 > width || q.1 > height {
                break;
            }
            p = q;
        }
    }
    all
}

/// How far to turn from one direction to another, -PI to PI.
fn off(to: f32, from: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}

/// A place on the county's roads within a step.
fn meets(w: &World, p: P) -> Option<P> {
    let far = |k: &usize| (w.node_x.data[*k] - p.0).hypot(w.node_y.data[*k] - p.1);
    let near = (0..w.node_x.data.len()).filter(|k| far(k) < STEP);
    near.min_by(|a, b| far(a).total_cmp(&far(b))).map(|k| (w.node_x.data[k], w.node_y.data[k]))
}
