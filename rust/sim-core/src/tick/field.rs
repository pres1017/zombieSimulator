//! `sound.Field` (zombiesim/sound.py): the sound, light and moan fields. Emitters collect
//! during a tick (`emit`, `emit_many`) and `build` stamps them: each emitter reaches the cells
//! within its range with a loudness falling to zero at the range's edge, and each cell keeps the
//! loudest one and where it came from.
//!
//! Python's rules kept here (each one decides which source a listener follows):
//! - groups by range, in first-seen order: the single emitters' ranges (as float32, ascending)
//!   first, then the batches in emission order; a batch's range keeps its float64 value;
//! - a range shorter than 0.75 of a cell reaches only its own cell, at reduced loudness;
//! - loudness is float32 throughout (numpy keeps float32 against Python floats);
//! - a cell's winner is the **last** stamp (group order, then emitter, then offset) within 1e-7
//!   of the cell's maximum, so ties go to the later emitter;
//! - a rebuild zeroes `level` and `sb` only in the cells the previous build touched; `sx`, `sy`
//!   and `kind` keep stale values in silent cells (they are read only where `level > 0`).

use crate::state::codec::Nd;
use crate::state::generated::Field;

fn nd1<T>(v: Vec<T>) -> Nd<T, 1> {
    Nd { shape: [v.len()], data: v }
}

/// `Field.emit`: one pending emitter.
pub fn emit(f: &mut Field, x: f64, y: f64, rng_m: f64, loud: f64, kind: i64, src_b: i64) {
    f.ex.push(x);
    f.ey.push(y);
    f.er.push(rng_m);
    f.el.push(loud);
    f.eb.push(src_b);
    f.ek.push(kind);
}

/// `Field.emit_many`: a batch of emitters with one range and kind (xs, ys and louds as float32;
/// one loudness broadcasts).
pub fn emit_many(
    f: &mut Field,
    xs: Vec<f32>,
    ys: Vec<f32>,
    rng_m: f64,
    louds: Louds,
    kind: i64,
    src_b: Option<Vec<i32>>,
) {
    if xs.is_empty() {
        return;
    }
    let n = xs.len();
    let louds = match louds {
        Louds::One(l) => vec![l; n],
        Louds::Each(v) => v,
    };
    let sb = src_b.unwrap_or_else(|| vec![-1; n]);
    f.batches.push((nd1(xs), nd1(ys), rng_m, nd1(louds), nd1(sb), kind));
}

/// The loudness argument of `emit_many`.
pub enum Louds {
    One(f32),
    Each(Vec<f32>),
}

/// `Field.clear_emitters`
pub fn clear_emitters(f: &mut Field) {
    f.ex.clear();
    f.ey.clear();
    f.er.clear();
    f.el.clear();
    f.eb.clear();
    f.ek.clear();
    f.batches.clear();
}

/// `Field._disk`: the cells within `r_m` of a cell's corner, cached by radius in cells in
/// first-use order (the cache is part of the state).
fn disk(f: &mut Field, r_m: f64) -> (Vec<i32>, Vec<i32>, Vec<f32>) {
    let cell = f.cell as f64;
    let rc = (r_m / cell).ceil() as i64;
    if let Some((_, (dx, dy, d))) = f._offsets.0.iter().find(|(k, _)| *k == rc) {
        return (dx.data.clone(), dy.data.clone(), d.data.clone());
    }
    let (mut dx, mut dy, mut dd) = (vec![], vec![], vec![]);
    for y in -rc..=rc {
        for x in -rc..=rc {
            let d = (x as f64).hypot(y as f64) * cell;
            if d <= rc as f64 * cell + 1e-6 {
                dx.push(x as i32);
                dy.push(y as i32);
                dd.push(d as f32);
            }
        }
    }
    f._offsets.0.push((rc, (nd1(dx.clone()), nd1(dy.clone()), nd1(dd.clone()))));
    (dx, dy, dd)
}

/// One range class: (xs, ys, louds, source buildings, kinds) per contributing part.
type Part = (Vec<f32>, Vec<f32>, Vec<f32>, Vec<i32>, Vec<i16>);

/// `Field.build`: stamp every pending emitter. Returns the number of emitters.
pub fn build(f: &mut Field) -> usize {
    for &c in &f._touched.data {
        f.level.data[c as usize] = 0.0;
        f.sb.data[c as usize] = -1;
    }
    // groups by range, keyed by the float64 value, in first-seen order
    let mut groups: Vec<(f64, Vec<Part>)> = vec![];
    let add = |groups: &mut Vec<(f64, Vec<Part>)>, r: f64, p: Part| match groups.iter_mut().find(|g| g.0 == r) {
        Some(g) => g.1.push(p),
        None => groups.push((r, vec![p])),
    };
    if !f.ex.is_empty() {
        let rs: Vec<f32> = f.er.iter().map(|&r| r as f32).collect();
        let mut uniq = rs.clone();
        uniq.sort_by(|a, b| a.total_cmp(b));
        uniq.dedup();
        for r in uniq {
            let m: Vec<usize> = (0..rs.len()).filter(|&i| rs[i] == r).collect();
            let p: Part = (
                m.iter().map(|&i| f.ex[i] as f32).collect(),
                m.iter().map(|&i| f.ey[i] as f32).collect(),
                m.iter().map(|&i| f.el[i] as f32).collect(),
                m.iter().map(|&i| f.eb[i] as i32).collect(),
                m.iter().map(|&i| f.ek[i] as i16).collect(),
            );
            add(&mut groups, f64::from(r), p);
        }
    }
    for (xs, ys, r, ls, bs, k) in std::mem::take(&mut f.batches) {
        let n = xs.data.len();
        add(&mut groups, r, (xs.data, ys.data, ls.data, bs.data, vec![k as i16; n]));
    }
    if f.record_min_range > 0.0 {
        for (r, parts) in &groups {
            if *r >= f.record_min_range {
                for p in parts {
                    let mut rows = Vec::with_capacity(p.0.len() * 4);
                    for i in 0..p.0.len() {
                        rows.extend([p.0[i], p.1[i], *r as f32, f32::from(p.4[i])]);
                    }
                    f.recorded.push(Nd { shape: [p.0.len(), 4], data: rows });
                }
            }
        }
    }
    let n_em: usize = groups.iter().flat_map(|g| &g.1).map(|p| p.0.len()).sum();
    if n_em == 0 {
        f._touched = nd1(vec![]);
        clear_emitters(f);
        return 0;
    }
    let cell = f.cell as f64;
    let (nx, ny) = (f.nx, f.ny);
    // every stamp in Python's order: (cell, level, x, y, building, kind)
    let mut stamps: Vec<(i64, f32, f32, f32, i32, i16)> = vec![];
    for (r, parts) in &groups {
        let r = *r;
        let (dx, dy, fall): (Vec<i32>, Vec<i32>, Vec<f32>) = if r < cell * 0.75 {
            (vec![0], vec![0], vec![(1.0 - cell * 0.5 / r.max(1.0)).max(0.15) as f32])
        } else {
            let (dx, dy, dd) = disk(f, r);
            let rf = r as f32;
            let fo = f.falloff;
            // the base in float32 as numpy has it; the power in float64, rounded once to float32.
            // numpy's own float32 power (its SIMD loop) can be 1 ulp off that: see the C2 doc
            let fall = dd.iter().map(|&d| f64::from((1.0f32 - d / rf).clamp(0.0, 1.0)).powf(fo) as f32).collect();
            (dx, dy, fall)
        };
        for p in parts {
            for i in 0..p.0.len() {
                let cx = (p.0[i] / cell as f32) as i32;
                let cy = (p.1[i] / cell as f32) as i32;
                for o in 0..dx.len() {
                    let (gx, gy) = (i64::from(cx + dx[o]), i64::from(cy + dy[o]));
                    let lev = p.2[i] * fall[o];
                    if gx >= 0 && gx < nx && gy >= 0 && gy < ny && lev > 0.0 {
                        stamps.push((gy * nx + gx, lev, p.0[i], p.1[i], p.3[i], p.4[i]));
                    }
                }
            }
        }
    }
    for s in &stamps {
        let l = &mut f.level.data[s.0 as usize];
        // np.maximum.at: a NaN wins and stays
        if s.1.is_nan() || s.1 > *l {
            *l = s.1;
        }
    }
    for s in &stamps {
        let c = s.0 as usize;
        if s.1 >= f.level.data[c] - 1e-7f32 {
            f.sx.data[c] = s.2;
            f.sy.data[c] = s.3;
            f.sb.data[c] = s.4;
            f.kind.data[c] = s.5;
        }
    }
    f._touched = nd1(stamps.iter().map(|s| s.0).collect());
    clear_emitters(f);
    n_em
}

/// `Field.cells` for one point: the cell holding (x, y), clamped to the grid.
pub fn cell_of(f: &Field, x: f64, y: f64) -> usize {
    let cell = f.cell as f64;
    let cx = ((x / cell).trunc() as i64).clamp(0, f.nx - 1);
    let cy = ((y / cell).trunc() as i64).clamp(0, f.ny - 1);
    (cy * f.nx + cx) as usize
}

/// `Field.cells` for float32 arrays: `(xs / cell).astype(int64)` clipped.
pub fn cell_of_f32(f: &Field, x: f32, y: f32) -> usize {
    let cell = f.cell as f32;
    let cx = ((x / cell) as i64).clamp(0, f.nx - 1);
    let cy = ((y / cell) as i64).clamp(0, f.ny - 1);
    (cy * f.nx + cx) as usize
}

/// One pending emitter, as `build` will read it: (x, y, range, loudness, kind, source building).
pub type Emitter = (f32, f32, f64, f32, i64, i32);

/// The pending emitters in build order (single emitters by ascending float32 range, then the
/// batches), for tracing what reaches a cell.
pub fn pending(f: &Field) -> Vec<Emitter> {
    let mut out = vec![];
    let mut idx: Vec<usize> = (0..f.ex.len()).collect();
    idx.sort_by(|&a, &b| (f.er[a] as f32).total_cmp(&(f.er[b] as f32)));
    for i in idx {
        out.push((f.ex[i] as f32, f.ey[i] as f32, f64::from(f.er[i] as f32), f.el[i] as f32, f.ek[i], f.eb[i] as i32));
    }
    for (xs, ys, r, ls, bs, k) in &f.batches {
        for i in 0..xs.data.len() {
            out.push((xs.data[i], ys.data[i], *r, ls.data[i], *k, bs.data[i]));
        }
    }
    out
}

/// The loudness emitter `e` stamps on cell `c` of field `f` (0 when it does not reach it), by
/// the rules of `build`.
pub fn level_at(f: &Field, e: &Emitter, c: usize) -> f32 {
    let cell = f.cell as f64;
    let (gx, gy) = ((c as i64 % f.nx) as i32, (c as i64 / f.nx) as i32);
    let (cx, cy) = ((e.0 / cell as f32) as i32, (e.1 / cell as f32) as i32);
    let r = e.2;
    let fall = if r < cell * 0.75 {
        if (gx, gy) != (cx, cy) {
            return 0.0;
        }
        (1.0 - cell * 0.5 / r.max(1.0)).max(0.15) as f32
    } else {
        let rc = (r / cell).ceil() as i64;
        let (dx, dy) = (i64::from(gx - cx), i64::from(gy - cy));
        if dx.abs() > rc || dy.abs() > rc {
            return 0.0;
        }
        let d = (dx as f64).hypot(dy as f64) * cell;
        if d > rc as f64 * cell + 1e-6 {
            return 0.0;
        }
        f64::from((1.0f32 - d as f32 / r as f32).clamp(0.0, 1.0)).powf(f.falloff) as f32
    };
    e.3 * fall
}
