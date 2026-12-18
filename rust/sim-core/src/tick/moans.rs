//! `zombies.build_moans` (zombiesim/zombies.py): crowds of the dead outdoors moan, every third
//! tick, into their own field. Each 500 m block whose dead count (each weighted by how fresh its
//! last sign of the living is) reaches `zombies.moan_min_crowd` and is a local peak of its 3x3
//! neighbourhood emits one moan from the crowd's weighted centre; range and loudness grow with
//! the crowd summed over the neighbouring blocks. The moan's range in tens of metres rides in
//! the field's kind slot. On other ticks the field from the last build stands.

use super::field::{self, Louds};
use super::Run;
use crate::error::Result;
use crate::start::pyops::{floordiv_f32, round_half_even};

const Z_CONTAINED: i8 = 6;

/// `zombies.hope_of`: 1 while a sign of the living is fresh, fading over `hope_days` after it.
fn hope(tick: i64, fed_t: i32, tpd: i64, hope_days: f64) -> f32 {
    let days = (tick - i64::from(fed_t)) as f64 / tpd as f64;
    (-(days.max(0.0)) / hope_days).exp() as f32
}

pub(super) fn build_moans(r: &mut Run) -> Result<()> {
    let sim = &r.snap.sim;
    if sim.tick % 3 != 0 {
        return Ok(()); // the field from the last build stands
    }
    let min_crowd = r.cfg.f("zombies.moan_min_crowd")?;
    let z = &sim.Z;
    let n = z.n as usize;
    let out: Vec<usize> =
        (0..n).filter(|&i| z.alive.data[i] && z.b.data[i] < 0 && z.state.data[i] != Z_CONTAINED).collect();
    if min_crowd <= 0.0 || out.is_empty() {
        field::build(&mut r.snap.sim.moan);
        return Ok(());
    }
    let hope_days = r.cfg.f_or("zombies.hope_days", 1.0)?;
    let (base, per, max_m) =
        (r.cfg.f("zombies.moan_base_m")?, r.cfg.f("zombies.moan_per_sqrt_m")?, r.cfg.f("zombies.moan_max_m")?);
    let blk = 500.0f64;
    let nbx = (sim.world.width / blk).ceil() as i64;
    let nby = (sim.world.height / blk).ceil() as i64;
    let nb = (nbx * nby) as usize;
    let mut cnt = vec![0.0f64; nb];
    let mut wx = vec![0.0f64; nb];
    let mut wy = vec![0.0f64; nb];
    for &i in &out {
        let (x, y) = (z.x.data[i], z.y.data[i]);
        let h = hope(sim.tick, z.fed_t.data[i], sim.ticks_per_day, hope_days);
        // float32 // a Python float stays float32
        let ky = (floordiv_f32(y, blk as f32) as i64).clamp(0, nby - 1);
        let kx = (floordiv_f32(x, blk as f32) as i64).clamp(0, nbx - 1);
        let k = (ky * nbx + kx) as usize;
        cnt[k] += f64::from(h);
        wx[k] += f64::from(x * h);
        wy[k] += f64::from(y * h);
    }
    let grid: Vec<f32> = cnt.iter().map(|&c| c as f32).collect();
    let at = |g: &[f32], y: i64, x: i64| {
        if y < 0 || y >= nby || x < 0 || x >= nbx {
            0.0
        } else {
            g[(y * nbx + x) as usize]
        }
    };
    let mut big = vec![];
    for y in 0..nby {
        for x in 0..nbx {
            let k = (y * nbx + x) as usize;
            // scipy maximum_filter(size=3, mode="constant", cval=0)
            let mut mx = f32::NEG_INFINITY;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    mx = mx.max(at(&grid, y + dy, x + dx));
                }
            }
            if cnt[k] >= min_crowd && grid[k] >= mx {
                big.push((y, x, k));
            }
        }
    }
    let mut moans: Vec<(f32, f32, f32, f32)> = vec![]; // (range, x, y, loud)
    for &(y, x, k) in &big {
        // _box3: the nine shifted planes summed in this order, in float32
        let mut c = 0.0f32;
        for (dy, dx) in [(-1, -1), (-1, 0), (-1, 1), (0, -1), (0, 0), (0, 1), (1, -1), (1, 0), (1, 1)] {
            c += at(&grid, y + dy, x + dx);
        }
        let own = cnt[k] as f32;
        let cx = wx[k] / f64::from(own);
        let cy = wy[k] / f64::from(own);
        let rng_m = (max_m as f32).min(base as f32 + per as f32 * c.sqrt());
        let rng_m = round_half_even(f64::from(rng_m / 100.0f32)) as f32 * 100.0f32;
        let loud = 0.6f32.min(0.12f32 + 0.07f32 * c.ln());
        moans.push((rng_m, cx as f32, cy as f32, loud));
    }
    let mut ranges: Vec<f32> = moans.iter().map(|m| m.0).collect();
    ranges.sort_by(|a, b| a.total_cmp(b));
    ranges.dedup();
    let f = &mut r.snap.sim.moan;
    for rg in ranges {
        let m: Vec<&(f32, f32, f32, f32)> = moans.iter().filter(|m| m.0 == rg).collect();
        let kind = (rg / 10.0).floor() as i64;
        field::emit_many(
            f,
            m.iter().map(|m| m.1).collect(),
            m.iter().map(|m| m.2).collect(),
            f64::from(rg),
            Louds::Each(m.iter().map(|m| m.3).collect()),
            kind,
            None,
        );
    }
    field::build(f);
    Ok(())
}
