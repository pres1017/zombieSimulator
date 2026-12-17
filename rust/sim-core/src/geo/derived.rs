//! What the engine derives from a World before the first tick, as `derived.*` columns of a
//! B3 stage file (tools/phase3/export_stage.py `derived`): the rebuilt indexes (edge_of,
//! out_edges_sorted, out_ptr), the water distance grid, `b_near_water`, and the answers of
//! node_tree, b_tree and the nearest-road index to export_stage.py's fixed query script.

use std::collections::HashMap;

use super::kdtree::KdTree;
use super::map::water_cell;
use super::roadindex::RoadIndex;
use super::World;
use crate::error::Result;
use crate::state::codec::Out;

/// export_stage.py GRID: the query grid is GRID x GRID cell centres over the county.
const GRID: usize = 48;
/// export_stage.py BALL_R: the single-point query_ball_point radii.
const BALL_R: [f64; 2] = [300.0, 1500.0];

/// `{(int(u), int(v)): i for i, (u, v) in enumerate(zip(e_u, e_v))}` as (keys, values) in the
/// dict's order: a repeated key keeps its first place and takes its last index.
pub fn edge_of(e_u: &[i32], e_v: &[i32]) -> (Vec<(i64, i64)>, Vec<i64>) {
    let mut pos: HashMap<(i32, i32), usize> = HashMap::with_capacity(e_u.len());
    let (mut keys, mut vals) = (Vec::with_capacity(e_u.len()), Vec::with_capacity(e_u.len()));
    for (i, (&u, &v)) in e_u.iter().zip(e_v).enumerate() {
        match pos.get(&(u, v)) {
            Some(&p) => vals[p] = i as i64,
            None => {
                pos.insert((u, v), keys.len());
                keys.push((u as i64, v as i64));
                vals.push(i as i64);
            }
        }
    }
    (keys, vals)
}

/// `np.argsort(a, kind="stable")`.
pub fn argsort_stable(a: &[i32]) -> Vec<i64> {
    let mut idx: Vec<i64> = (0..a.len() as i64).collect();
    idx.sort_by_key(|&i| a[i as usize]);
    idx
}

/// `np.searchsorted(sorted, values)` (side="left"): for each value, the first index whose
/// element is not less than it.
pub fn searchsorted_left(sorted: &[i64], values: &[i64]) -> Vec<i64> {
    values.iter().map(|v| sorted.partition_point(|x| x < v) as i64).collect()
}

/// `World.out_edges_sorted` and `World.out_ptr`.
pub fn out_edges(e_u: &[i32], n_nodes: usize) -> (Vec<i64>, Vec<i64>) {
    let order = argsort_stable(e_u);
    let sorted: Vec<i64> = order.iter().map(|&i| e_u[i as usize] as i64).collect();
    let nodes: Vec<i64> = (0..=n_nodes as i64).collect();
    let ptr = searchsorted_left(&sorted, &nodes);
    (order, ptr)
}

fn tree_of(x: &[f32], y: &[f32]) -> KdTree {
    KdTree::new(x.iter().zip(y).map(|(&a, &b)| [a as f64, b as f64]).collect())
}

/// `tree.query(points, k, distance_upper_bound=ub)`, flattened row-major: (distances, indices).
fn query_many(t: &KdTree, pts: &[[f64; 2]], k: usize, ub: f64) -> (Vec<f64>, Vec<i64>) {
    let (mut d, mut i) = (Vec::with_capacity(pts.len() * k), Vec::with_capacity(pts.len() * k));
    for p in pts {
        for (dd, ii) in t.query(*p, k, ub) {
            d.push(dd);
            i.push(ii as i64);
        }
    }
    (d, i)
}

/// Ragged lists as (offsets = cumsum([0] + lens), flat values), both int64.
fn ragged(lists: &[Vec<usize>]) -> (Vec<i64>, Vec<i64>) {
    let mut o = vec![0i64];
    let mut v = vec![];
    for l in lists {
        o.push(o[o.len() - 1] + l.len() as i64);
        v.extend(l.iter().map(|&k| k as i64));
    }
    (o, v)
}

/// Append every `derived.*` column, named and typed as export_stage.py writes them.
pub fn columns(w: &World, o: &mut Out) -> Result<()> {
    let (keys, vals) = edge_of(&w.e_u.data, &w.e_v.data);
    o.put("derived.edge_of_u".into(), keys.iter().map(|k| k.0).collect::<Vec<i64>>());
    o.put("derived.edge_of_v".into(), keys.iter().map(|k| k.1).collect::<Vec<i64>>());
    o.put("derived.edge_of_e".into(), vals);
    let (order, ptr) = out_edges(&w.e_u.data, w.node_x.data.len());
    o.put("derived.out_edges_sorted".into(), order);
    o.put("derived.out_ptr".into(), ptr);

    // dist = distance_transform_edt(~water) * water_cell
    let wc = water_cell(w);
    let (ny, nx) = (w.water.shape[0], w.water.shape[1]);
    let land: Vec<bool> = w.water.data.iter().map(|&b| !b).collect();
    let dist: Vec<f64> = super::edt::edt(&land, ny, nx)?.into_iter().map(|d| d * wc).collect();
    // bx = clip((b["x"] / water_cell).astype(int), 0, nx - 1): float32 division (NEP 50)
    let wc32 = wc as f32;
    let cell = |v: f32, n: usize| -> usize { ((v / wc32) as i64).clamp(0, n as i64 - 1) as usize };
    let near: Vec<u8> =
        w.b.x
            .data
            .iter()
            .zip(&w.b.y.data)
            .map(|(&x, &y)| u8::from(dist[cell(y, ny) * nx + cell(x, nx)] <= 300.0))
            .collect();
    o.put("derived.water_dist".into(), dist);
    o.put("derived.b_near_water".into(), near);
    index_answers(w, o)
}

/// export_stage.py `index_answers`: the spatial indexes' answers to the fixed query script.
fn index_answers(w: &World, o: &mut Out) -> Result<()> {
    let step = w.width / GRID as f64;
    let gx: Vec<f64> = (0..GRID).map(|i| (i as f64 + 0.5) * step).collect();
    let step_y = w.height / GRID as f64;
    let gy: Vec<f64> = (0..GRID).map(|i| (i as f64 + 0.5) * step_y).collect();
    let grid: Vec<[f64; 2]> = gy.iter().flat_map(|&y| gx.iter().map(move |&x| [x, y])).collect();
    let bxy: Vec<[f64; 2]> = w.b.x.data.iter().zip(&w.b.y.data).map(|(&x, &y)| [x as f64, y as f64]).collect();
    let nxy: Vec<[f64; 2]> = w.node_x.data.iter().zip(&w.node_y.data).map(|(&x, &y)| [x as f64, y as f64]).collect();
    let node_tree = tree_of(&w.node_x.data, &w.node_y.data);
    let b_tree = tree_of(&w.b.x.data, &w.b.y.data);
    let put = |o: &mut Out, name: &str, (d, i): (Vec<f64>, Vec<i64>)| {
        o.put(format!("derived.index.{name}_d"), d);
        o.put(format!("derived.index.{name}_i"), i);
    };
    let grid_b: Vec<[f64; 2]> = grid.iter().chain(&bxy).copied().collect();
    put(o, "node_k1", query_many(&node_tree, &grid_b, 1, f64::INFINITY));
    put(o, "node_k60", query_many(&node_tree, &grid, 60, 3000.0));
    let grid_n: Vec<[f64; 2]> = grid.iter().chain(&nxy).copied().collect();
    put(o, "b_k8", query_many(&b_tree, &grid_n, 8, f64::INFINITY));
    put(o, "b_k1ub", query_many(&b_tree, &nxy, 1, 60.0));
    for r in BALL_R {
        let lists: Vec<Vec<usize>> = grid.iter().map(|p| b_tree.query_ball_point(*p, r)).collect();
        let (off, v) = ragged(&lists);
        o.put(format!("derived.index.b_ball{}_o", r as i64), off);
        o.put(format!("derived.index.b_ball{}_i", r as i64), v);
    }
    // a many-point query_ball_point sorts each list
    let lists: Vec<Vec<usize>> = bxy
        .iter()
        .step_by(7)
        .map(|p| {
            let mut l = b_tree.query_ball_point(*p, 120.0);
            l.sort_unstable();
            l
        })
        .collect();
    let (off, v) = ragged(&lists);
    o.put("derived.index.b_ballmany_o".into(), off);
    o.put("derived.index.b_ballmany_i".into(), v);
    let (nx_, ny_, eu, ev) = (&w.node_x.data, &w.node_y.data, &w.e_u.data, &w.e_v.data);
    let road = RoadIndex::new(nx_, ny_, eu, ev, &w.e_len.data, 40.0)?;
    let (mut xy, mut rest) = (Vec::with_capacity(grid.len() * 2), Vec::with_capacity(grid.len() * 2));
    for p in &grid {
        let (e, px, py, t) = road.nearest(nx_, ny_, eu, ev, p[0], p[1])?;
        xy.extend([e as f64, px]);
        rest.extend([py, t]);
    }
    o.put("derived.index.road_xy".into(), xy);
    o.put("derived.index.road_rest".into(), rest);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_of_keeps_first_place_and_last_index() {
        let (k, v) = edge_of(&[0, 1, 0, 2, 1], &[1, 0, 1, 0, 0]);
        assert_eq!(k, vec![(0, 1), (1, 0), (2, 0)]);
        assert_eq!(v, vec![2, 4, 3]);
    }

    #[test]
    fn out_edges_stable_and_searchsorted_left() {
        // np.argsort([2, 0, 2, 1, 0], kind="stable") = [1, 4, 3, 0, 2]
        let (order, ptr) = out_edges(&[2, 0, 2, 1, 0], 4);
        assert_eq!(order, vec![1, 4, 3, 0, 2]);
        // np.searchsorted([0, 0, 1, 2, 2], [0, 1, 2, 3, 4]) = [0, 2, 3, 5, 5]
        assert_eq!(ptr, vec![0, 2, 3, 5, 5]);
        assert_eq!(searchsorted_left(&[1, 3, 3, 7], &[0, 1, 2, 3, 4, 7, 8]), vec![0, 0, 1, 1, 3, 3, 4]);
        assert_eq!(searchsorted_left(&[], &[0, 5]), vec![0, 0]);
    }
}
