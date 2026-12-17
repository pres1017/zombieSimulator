//! `scipy.ndimage.distance_transform_edt` (no sampling): for each true cell, the Euclidean
//! distance in cells to the nearest false cell; 0 on false cells.
//!
//! scipy finds each cell's nearest background cell (an exact feature transform) and returns
//! `sqrt(dy*dy + dx*dx)` in float64. The squared distance is an exact integer whichever of
//! several equally near cells it picks, and sqrt is correctly rounded, so any exact
//! transform gives the same bits. This one is Felzenszwalb and Huttenlocher's two passes on
//! integer squared distances (columns, then the lower envelope of parabolas along rows).

use crate::bail;
use crate::error::Result;

const INF: i64 = i64::MAX / 4;

/// `distance_transform_edt(mask)` of a row-major `ny x nx` grid. A grid with no false cell
/// is refused (scipy returns a meaningless answer there; no caller makes one).
pub fn edt(mask: &[bool], ny: usize, nx: usize) -> Result<Vec<f64>> {
    if mask.len() != ny * nx {
        bail!("edt: {} cells for a {ny} x {nx} grid", mask.len());
    }
    if !mask.contains(&false) && !mask.is_empty() {
        bail!("edt: the grid has no background cell");
    }
    // pass 1: squared distance to the nearest background cell in the same column
    let mut g = vec![INF; ny * nx];
    for x in 0..nx {
        let mut last: Option<usize> = None;
        for y in 0..ny {
            if !mask[y * nx + x] {
                last = Some(y);
            }
            if let Some(l) = last {
                g[y * nx + x] = ((y - l) as i64).pow(2);
            }
        }
        let mut last: Option<usize> = None;
        for y in (0..ny).rev() {
            if !mask[y * nx + x] {
                last = Some(y);
            }
            if let Some(l) = last {
                let d = ((l - y) as i64).pow(2);
                if d < g[y * nx + x] {
                    g[y * nx + x] = d;
                }
            }
        }
    }
    // pass 2: along each row, min over columns q of g[q] + (x - q)^2
    let mut out = vec![0.0f64; ny * nx];
    let mut v = vec![0usize; nx];
    let mut z = vec![0.0f64; nx + 1];
    for y in 0..ny {
        let f = &g[y * nx..(y + 1) * nx];
        let mut k: isize = -1;
        for q in 0..nx {
            if f[q] >= INF {
                continue;
            }
            loop {
                if k < 0 {
                    k = 0;
                    v[0] = q;
                    z[0] = f64::NEG_INFINITY;
                    z[1] = f64::INFINITY;
                    break;
                }
                let p = v[k as usize];
                let s = ((f[q] + (q * q) as i64) - (f[p] + (p * p) as i64)) as f64 / (2.0 * (q as f64 - p as f64));
                if s <= z[k as usize] {
                    k -= 1;
                    continue;
                }
                k += 1;
                v[k as usize] = q;
                z[k as usize] = s;
                z[k as usize + 1] = f64::INFINITY;
                break;
            }
        }
        let mut j = 0usize;
        for x in 0..nx {
            let d2 = if k < 0 {
                INF
            } else {
                while z[j + 1] < x as f64 {
                    j += 1;
                }
                let p = v[j];
                f[p] + ((x as i64) - (p as i64)).pow(2)
            };
            out[y * nx + x] = if mask[y * nx + x] { (d2 as f64).sqrt() } else { 0.0 };
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::edt;
    use crate::rng::Generator;

    #[test]
    fn matches_brute_force_on_random_grids() {
        let mut g = Generator::new(&[5, 6]);
        for case in 0..60 {
            let (ny, nx) = (1 + g.integers(0, 40).unwrap() as usize, 1 + g.integers(0, 40).unwrap() as usize);
            let p = [0.02, 0.3, 0.9, 0.995][case % 4];
            let mut m: Vec<bool> = (0..ny * nx).map(|_| g.random() > p).collect();
            m[g.integers(0, (ny * nx) as i64).unwrap() as usize] = false;
            let got = edt(&m, ny, nx).unwrap();
            for y in 0..ny {
                for x in 0..nx {
                    let mut best = i64::MAX;
                    for yy in 0..ny {
                        for xx in 0..nx {
                            if !m[yy * nx + xx] {
                                best = best.min((y as i64 - yy as i64).pow(2) + (x as i64 - xx as i64).pow(2));
                            }
                        }
                    }
                    let want = if m[y * nx + x] { (best as f64).sqrt() } else { 0.0 };
                    assert_eq!(got[y * nx + x].to_bits(), want.to_bits(), "case {case} cell {y},{x}");
                }
            }
        }
    }
}
