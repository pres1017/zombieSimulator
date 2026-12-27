//! C3, the undead stage: `Sim.step` from `zombies.step` up to `_recount_occupancy`.
//!
//! In the engine's order: `zombies.step` (hearing, sight, movement, flocking, the dead inside
//! buildings, scent), `zombies.sweep_walls` when `tick % 12 == 9`, `Specials.step` (howls),
//! `Sim._recount_zombies()` (full), `zombies.buildings_step` (pressure, barricade damage,
//! breaches, entry) and `Hordes.step` (every 36 ticks). Every draw on `sim.rng` is made in the
//! engine's order and sizes, and every float is computed in the engine's dtype (numpy's float32
//! where it keeps float32, float64 where it promotes).

use crate::tick::hash::HashMap;

use super::cfg::CfgView;
use super::emit;
use super::field;
use super::hordes;
use super::mind;
use super::walls;
use super::{Ev, Run};
use crate::error::Result;
use crate::geo::kdtree::KdTree;
use crate::rng::Generator;
use crate::state::codec::Nd;

pub(crate) const Z_IDLE: i8 = 0;
pub(crate) const Z_SEEK: i8 = 1;
pub(crate) const Z_PURSUE: i8 = 2;
pub(crate) const Z_DRIFT: i8 = 3;
pub(crate) const Z_PRESS: i8 = 4;
pub(crate) const Z_INSIDE: i8 = 5;
pub(crate) const Z_CONTAINED: i8 = 6;
const M_WALK: i8 = 1;
const M_VEHICLE: i8 = 2;
/// Nearer than this to a place in the open, m, and it is there.
const AT_IT: f64 = 4.0;
const A_FLEE: i8 = 5;
const A_FIGHT: i8 = 6;
const B_BUNKER: i8 = 22;
const BRUTE: i8 = 1;
const HOWLER: i64 = 2;
pub(super) const LURKER: i8 = 3;
const RUNNER: i8 = 4;

/// The `zombies` config the stage reads (float(...) of each, as the engine does).
pub(crate) struct ZCfg {
    pub hear: f64,
    interest_decay: f64,
    pub(super) sight_day: f64,
    pub(super) sight_night: f64,
    moan_ignore_m: f64,
    moan_ignore_frac: f64,
    moan_interest: f64,
    shamble: f64,
    pub(crate) pursue: f64,
    drift: f64,
    arrive: f64,
    follow_prob: f64,
    wander_prob: f64,
    drift_stop: f64,
    drift_noise: f64,
    hope_days: f64,
    restless_max: f64,
    restless_per_day: f64,
    wander_rot: f64,
    cohesion_prob: f64,
    cohesion_r: i64,
    cohesion_min: f64,
    climb: f64,
    enter_rate: f64,
    scent_m: f64,
    scent_p: f64,
    push: f64,
    breach_rate: f64,
    attrition: f64,
    water_pace: f64,
    crawl_pace: f64,
    speed_floor: f64,
    collapse: f64,
    fresh_boost: f64,
    fresh_days: f64,
    // specials
    runner_speed: f64,
    brute_push: f64,
    kind_floor: Vec<(i8, f64)>,
    // stealth
    st_per_trip: f64,
    st_max_trips: i64,
    st_wound: f64,
    st_panic: f64,
    st_load_days: f64,
    st_load: f64,
    st_company: f64,
    st_crowd: f64,
}

impl ZCfg {
    pub(crate) fn read(c: &CfgView) -> Result<ZCfg> {
        let z = |k: &str| c.f(&format!("zombies.{k}"));
        let zo = |k: &str, d: f64| c.f_opt(&format!("zombies.{k}"), d);
        let mut kind_floor = vec![];
        if let Some(serde_json::Value::Object(o)) = c.get("specials.floor") {
            for (name, kid) in [("brute", 1i8), ("howler", 2), ("lurker", 3), ("runner", 4)] {
                if let Some(v) = o.get(name) {
                    kind_floor.push((kid, CfgView::num_of(v, "specials.floor")?));
                }
            }
        }
        Ok(ZCfg {
            hear: z("hear_threshold")?,
            interest_decay: z("interest_decay_per_tick")?,
            sight_day: z("sight_m_day")?,
            sight_night: z("sight_m_night")?,
            moan_ignore_m: z("moan_ignore_m")?,
            moan_ignore_frac: z("moan_ignore_frac")?,
            moan_interest: z("moan_interest")?,
            shamble: z("shamble_mps")?,
            pursue: z("pursue_mps")?,
            drift: z("drift_mps")?,
            arrive: z("arrive_radius_m")?,
            follow_prob: z("follow_prob")?,
            wander_prob: z("spontaneous_wander_prob")?,
            drift_stop: z("drift_stop_prob")?,
            drift_noise: z("drift_noise_rad")?,
            hope_days: zo("hope_days", 1.0)?,
            restless_max: zo("restless_max", 12.0)?,
            restless_per_day: zo("restless_per_day", 4.0)?,
            wander_rot: zo("wander_rot", 0.0)?,
            cohesion_prob: z("cohesion_prob")?,
            cohesion_r: z("cohesion_radius_cells")? as i64,
            cohesion_min: z("cohesion_min_gradient")?,
            climb: z("climb_floor_prob")?,
            enter_rate: z("enter_rate_per_tick")?,
            scent_m: zo("scent_m", 0.0)?,
            scent_p: zo("scent_prob", 0.0)?,
            push: zo("push_strength", 1.0)?,
            breach_rate: z("breach_damage_rate")?,
            attrition: z("attrition_rate")?,
            water_pace: zo("water_pace", 0.3)?,
            crawl_pace: zo("crawl_pace", 0.2)?,
            speed_floor: zo("speed_floor", 0.35)?,
            collapse: zo("decay_collapse", 0.12)?,
            fresh_boost: zo("fresh_boost", 0.0)?,
            fresh_days: zo("fresh_days", 3.0)?,
            runner_speed: c.f_opt("specials.runner_speed", 2.0)?,
            brute_push: c.f_opt("specials.brute_push", 8.0)?,
            kind_floor,
            st_per_trip: c.f_opt("stealth.per_trip", 0.4)?,
            st_max_trips: c.f_opt("stealth.max_trips", 8.0)? as i64,
            st_wound: c.f_opt("stealth.wound_w", 0.3)?,
            st_panic: c.f_opt("stealth.panic_w", 0.3)?,
            st_load_days: c.f_opt("stealth.load_days", 6.0)?,
            st_load: c.f_opt("stealth.load_w", 0.1)?,
            st_company: c.f_opt("stealth.company_w", 0.12)?,
            st_crowd: c.f_opt("stealth.crowd_cell_n", 12.0)?,
        })
    }
}

// ------------------------------------------------------------------------------------------ helpers

/// numpy's comparison of a float32 array with a Python float: the float is cast to float32.
#[inline]
fn f(x: f64) -> f32 {
    x as f32
}

fn normals_f32(g: &mut Generator, scale: f64, n: usize) -> Result<Vec<f32>> {
    let mut v = vec![0.0; n];
    g.normal_fill(0.0, scale, &mut v)?;
    Ok(v.into_iter().map(|x| x as f32).collect())
}

fn randoms(g: &mut Generator, n: usize) -> Vec<f64> {
    let mut v = vec![0.0; n];
    g.random_fill(&mut v);
    v
}

/// `zombies.fresh`: 1 + boost * exp(-age / ticks), in float64; `None` when the boost is off
/// (Python's plain 1.0, which keeps a float32 product float32).
fn fresh(r: &Run, z: usize) -> Option<f64> {
    let zz = &r.snap.sim.Z;
    let (boost, ticks) = zz.fresh_cfg;
    if boost <= 0.0 {
        return None;
    }
    // int32 arithmetic: now (a Python int) minus turned_tick (int32)
    let age = (zz.now as i32).wrapping_sub(zz.turned_tick.data[z]).max(0);
    Some(1.0 + boost * (-f64::from(age) / ticks).exp())
}

/// `zombies.gait`: share of a whole body's pace.
pub(crate) fn gait(r: &Run, c: &ZCfg, z: usize) -> f64 {
    let zz = &r.snap.sim.Z;
    let mut floor = f(c.speed_floor);
    for &(kid, v) in &c.kind_floor {
        if zz.kind.data[z] == kid {
            floor = f(v);
        }
    }
    let col = c.collapse;
    let legs = ((zz.cond.data[z] - f(col)) / f(1.0 - col)).clamp(0.0, 1.0);
    let rest = floor + (1.0 - floor) * legs;
    match fresh(r, z) {
        Some(fr) => fr * f64::from(zz.stride.data[z]) * f64::from(rest),
        None => f64::from(zz.stride.data[z] * rest),
    }
}

/// `zombies.pace`: a runner's or a brute's own pace; a crawler's.
pub(crate) fn pace(r: &Run, c: &ZCfg, ids: &[usize]) -> Vec<f64> {
    let zz = &r.snap.sim.Z;
    let crawl_any = ids.iter().any(|&z| zz.crawl.data[z]);
    ids.iter()
        .map(|&z| {
            if crawl_any && zz.crawl.data[z] {
                return c.crawl_pace;
            }
            match zz.kind.data[z] {
                RUNNER => c.runner_speed,
                BRUTE => 0.8,
                _ => 1.0,
            }
        })
        .collect()
}

/// `zombies.vigor`: grip and weight, float64 (float32 with the fresh boost off).
pub(crate) fn vigor(r: &Run, z: usize) -> f64 {
    let zz = &r.snap.sim.Z;
    let rest = 0.35 + 0.65 * zz.cond.data[z];
    match fresh(r, z) {
        Some(fr) => fr * f64::from(zz.body.data[z]) * f64::from(rest),
        None => f64::from(zz.body.data[z] * rest),
    }
}

/// `World.deep_at` for float64 points (float64 / water_cell, truncated, clipped).
fn deep_at(r: &Run, x: f64, y: f64) -> bool {
    let w = &r.snap.sim.world;
    let wc = water_cell(r);
    let ix = ((x / wc) as i64).clamp(0, w.nx - 1) as usize;
    let iy = ((y / wc) as i64).clamp(0, w.ny - 1) as usize;
    w.deep.data[iy * w.deep.shape[1] + ix]
}

fn water_cell(r: &Run) -> f64 {
    crate::geo::map::water_cell(&r.snap.sim.world)
}

/// `_move_and_drown`: the dead don't drown; deep water slows them to `water_pace`.
fn move_and_drown(r: &mut Run, c: &ZCfg, ids: &[usize], nx: &[f64], ny: &[f64]) {
    let (w, h) = (r.snap.sim.world.width, r.snap.sim.world.height);
    for (k, &z) in ids.iter().enumerate() {
        let (mut x1, mut y1) = (nx[k].clamp(1.0, w - 1.0), ny[k].clamp(1.0, h - 1.0));
        let (x0, y0) = (f64::from(r.snap.sim.Z.x.data[z]), f64::from(r.snap.sim.Z.y.data[z]));
        let mut wet = false;
        for t in [0.25, 0.5, 0.75, 1.0] {
            wet |= deep_at(r, x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
        }
        if wet {
            x1 = x0 + (x1 - x0) * c.water_pace;
            y1 = y0 + (y1 - y0) * c.water_pace;
        }
        r.snap.sim.Z.x.data[z] = x1 as f32;
        r.snap.sim.Z.y.data[z] = y1 as f32;
    }
}

/// `Field.sample` at a float32 point: (level, sx, sy, sb, kind).
fn sample(fl: &crate::state::generated::Field, x: f32, y: f32) -> (f32, f32, f32, i32, i16) {
    let c = field::cell_of_f32(fl, x, y);
    (fl.level.data[c], fl.sx.data[c], fl.sy.data[c], fl.sb.data[c], fl.kind.data[c])
}

// ------------------------------------------------------------------------------------------ the stage

/// The undead stage of one tick (the clock unchanged), drawing `g` (sim.rng).
pub(super) fn undead(r: &mut Run, g: &mut Generator) -> Result<()> {
    let c = ZCfg::read(&r.cfg)?;
    step(r, &c, g)?;
    if r.snap.sim.tick % 12 == 9 {
        walls::sweep_walls(r);
    }
    specials_step(r)?;
    recount_zombies(r);
    buildings_step(r, &c, g)?;
    hordes::step(r)?;
    Ok(())
}

/// `zombies.step`
fn step(r: &mut Run, c: &ZCfg, g: &mut Generator) -> Result<()> {
    let n = r.snap.sim.Z.n as usize;
    if n == 0 {
        return Ok(());
    }
    let tick = r.snap.sim.tick;
    let tpd = r.snap.sim.ticks_per_day;
    {
        let zz = &mut r.snap.sim.Z;
        zz.now = tick;
        zz.fresh_cfg = (c.fresh_boost, (c.fresh_days * tpd as f64).max(1.0));
    }
    mind::ensure(r);
    r.moved.clear();
    r.fought.clear();
    let night = emit::is_night(r);
    let io: Vec<usize> = {
        let zz = &r.snap.sim.Z;
        (0..n).filter(|&z| zz.alive.data[z] && zz.b.data[z] < 0 && zz.state.data[z] != Z_CONTAINED).collect()
    };
    if !io.is_empty() {
        walls::ensure_tree(r);
        let pu: Vec<usize> = io.iter().copied().filter(|&z| r.snap.sim.Z.state.data[z] == Z_PURSUE).collect();
        mind::keep_after(r, &pu, f(mind::keeps_track(r, c)));
        hearing(r, c, g, &io, night)?;
    }
    sight(r, c, g, &io, night)?;
    movement(r, c, g, &io, mind::now_s(r))?;
    drifting(r, c, &io);
    flock(r, c, g)?;
    inside(r, c, g)?;
    scent(r, c, g)?;
    Ok(())
}

fn hearing(r: &mut Run, c: &ZCfg, g: &mut Generator, io: &[usize], night: bool) -> Result<()> {
    let tick = r.snap.sim.tick as i32;
    let ht = f(c.hear);
    let sim = &mut r.snap.sim;
    let zz = &mut sim.Z;
    for &z in io {
        zz.interest.data[z] *= f(c.interest_decay);
    }
    let m = io.len();
    let st: Vec<i8> = io.iter().map(|&z| zz.state.data[z]).collect();
    let smp: Vec<_> = io.iter().map(|&z| sample(&sim.sound, zz.x.data[z], zz.y.data[z])).collect();
    let mut hear = vec![false; m];
    let sharp = mind::sudden(r);
    let start = mind::now_s(r);
    for k in 0..m {
        let z = io[k];
        let zz = &mut r.snap.sim.Z;
        let n = mind::in_field(&r.snap.sim.sound, zz.x.data[z], zz.y.data[z]);
        if n.loud <= if zz.kind.data[z] == LURKER { f(4.0 * c.hear) } else { ht } {
            continue;
        }
        if st[k] == Z_PRESS && n.b >= 0 && n.b == zz.tb.data[z] {
            // more of what holds it there
            zz.interest.data[z] = zz.interest.data[z].max(n.loud);
            zz.fed_t.data[z] = tick;
            continue;
        }
        if mind::heeds(r, g, &sharp, z, &n) {
            mind::go_to(r, g, &sharp, z, &n, start)?;
            hear[k] = true;
        }
    }
    let sim = &mut r.snap.sim;
    let zz = &mut sim.Z;
    if night {
        let quiet: Vec<usize> = (0..m)
            .filter(|&k| !hear[k] && (st[k] == Z_IDLE || st[k] == Z_DRIFT) && smp[k].0 < ht)
            .map(|k| io[k])
            .collect();
        if !quiet.is_empty() {
            let ls: Vec<_> = quiet.iter().map(|&z| sample(&sim.light, zz.x.data[z], zz.y.data[z])).collect();
            let see: Vec<usize> = (0..quiet.len()).filter(|&k| ls[k].0 > ht).collect();
            if !see.is_empty() {
                let jx = normals_f32(g, 15.0, see.len())?;
                let jy = normals_f32(g, 15.0, see.len())?;
                for (j, &k) in see.iter().enumerate() {
                    let z = quiet[k];
                    let (ll, lx, ly, lb, lk) = ls[k];
                    zz.fed_t.data[z] = tick;
                    zz.tx.data[z] = lx + jx[j];
                    zz.ty.data[z] = ly + jy[j];
                    zz.tb.data[z] = lb;
                    zz.interest.data[z] = ll * 0.5f32;
                    zz.state.data[z] = Z_SEEK;
                    zz.lure_k.data[z] = lk;
                    zz.lure_x.data[z] = lx;
                    zz.lure_y.data[z] = ly;
                    zz.lure_t.data[z] = tick;
                    zz.lure_b.data[z] = lb;
                }
            }
        }
    }
    // last of all, a crowd's moan somewhere else
    let calm: Vec<usize> = (0..m)
        .filter(|&k| {
            let s2 = zz.state.data[io[k]];
            !hear[k] && (s2 == Z_IDLE || s2 == Z_DRIFT) && smp[k].0 < ht
        })
        .map(|k| io[k])
        .collect();
    if !calm.is_empty() {
        let ms: Vec<_> = calm.iter().map(|&z| sample(&sim.moan, zz.x.data[z], zz.y.data[z])).collect();
        let go: Vec<usize> = (0..calm.len())
            .filter(|&k| {
                let z = calm[k];
                let (ml, mx, my, _, mk) = ms[k];
                let ignore = f(c.moan_ignore_m).max(f(c.moan_ignore_frac) * f32::from(mk) * 10.0f32);
                let far = (mx - zz.x.data[z]).hypot(my - zz.y.data[z]) > ignore;
                ml > ht && far
            })
            .collect();
        if !go.is_empty() {
            let jx = normals_f32(g, 40.0, go.len())?;
            let jy = normals_f32(g, 40.0, go.len())?;
            for (j, &k) in go.iter().enumerate() {
                let z = calm[k];
                let (ml, mx, my, _, _) = ms[k];
                zz.tx.data[z] = mx + jx[j];
                zz.ty.data[z] = my + jy[j];
                zz.tb.data[z] = -1;
                zz.interest.data[z] = ml * f(c.moan_interest);
                zz.state.data[z] = Z_SEEK;
            }
        }
    }
    Ok(())
}

/// `Sim.visible_humans`: people outdoors on foot (not on a boat, not on the way of a day nothing
/// has disturbed yet), and those in
/// cars going under 3 m/s.
pub(crate) fn visible_humans(r: &Run) -> Vec<usize> {
    let s = &r.snap.sim;
    let h = &s.H;
    (0..h.n as usize)
        .filter(|&i| {
            let round = s.actions.commute.data[i] && !h.aware.data[i];
            let walk = h.alive.data[i] && h.mode.data[i] == M_WALK && !h.boat.data[i] && !round;
            let slow = h.alive.data[i]
                && h.mode.data[i] == M_VEHICLE
                && s.V.speed.data[emit_idx(h.veh.data[i], s.V.speed.data.len())] < 3.0;
            walk || slow
        })
        .collect()
}

fn emit_idx(i: i32, n: usize) -> usize {
    if i < 0 {
        (n as i64 + i64::from(i)) as usize
    } else {
        i as usize
    }
}

/// `_sight`: the dead near people outdoors chase them.
fn sight(r: &mut Run, c: &ZCfg, g: &mut Generator, io: &[usize], night: bool) -> Result<()> {
    let vis = visible_humans(r);
    if vis.is_empty() || io.is_empty() {
        return Ok(());
    }
    let sightm = if night { c.sight_night } else { c.sight_day };
    let (cells, cand) = {
        let s = &r.snap.sim;
        let fl = &s.sound;
        let cells: Vec<usize> = vis.iter().map(|&i| field::cell_of_f32(fl, s.H.x.data[i], s.H.y.data[i])).collect();
        let mut near = vec![false; (fl.nx * fl.ny) as usize];
        for &cc in &cells {
            let (cx, cy) = (cc as i64 % fl.nx, cc as i64 / fl.nx);
            for ddx in -1..=1 {
                for ddy in -1..=1 {
                    let k = (cy + ddy).clamp(0, fl.ny - 1) * fl.nx + (cx + ddx).clamp(0, fl.nx - 1);
                    near[k as usize] = true;
                }
            }
        }
        let cand: Vec<usize> =
            io.iter().copied().filter(|&z| near[field::cell_of_f32(fl, s.Z.x.data[z], s.Z.y.data[z])]).collect();
        (cells, cand)
    };
    if !cand.is_empty() {
        walls::ensure_tree(r);
        let (zz_, tgt): (Vec<usize>, Vec<usize>) = {
            let s = &r.snap.sim;
            let pts: Vec<[f64; 2]> =
                vis.iter().map(|&i| [f64::from(s.H.x.data[i]), f64::from(s.H.y.data[i])]).collect();
            let tree = KdTree::new(pts);
            if s.stealth.on {
                sight_stealth(r, c, g, &tree, &vis, &cells, &cand, sightm)
            } else {
                let track = mind::keeps_track(r, c);
                let whom = |&z: &usize| {
                    let q = tree.query(
                        [f64::from(s.Z.x.data[z]), f64::from(s.Z.y.data[z])],
                        vis.len().min(LOOKS_AT),
                        sightm,
                    );
                    let q: Vec<_> = q.iter().filter(|e| e.0.is_finite()).map(|e| (e.0, vis[e.1])).collect();
                    Some((z, goes_after(r, z, &q, sightm, track)?))
                };
                cand.iter().filter_map(whom).unzip()
            }
        };
        for (&z, &t) in zz_.iter().zip(&tgt) {
            mind::after(r, z, t);
            r.snap.sim.Z.state.data[z] = Z_PURSUE;
            r.snap.sim.Z.tb.data[z] = -1;
        }
    }
    Ok(())
}

/// `Stealth.level`, float64.
pub(crate) fn st_level(r: &Run, c: &ZCfg, i: usize) -> f64 {
    let st = &r.snap.sim.stealth;
    let trips = i64::from(st.trips.data[i]).min(c.st_max_trips);
    (f64::from(st.base.data[i]) + c.st_per_trip * trips as f64).min(10.0)
}

/// `Stealth.careful`
pub(crate) fn st_careful(r: &Run, i: usize) -> bool {
    let s = &r.snap.sim;
    let h = &s.H;
    s.stealth.scouting.data[i]
        || (h.aware.data[i] && h.knows_sound_rule.data[i] && h.mode.data[i] == M_WALK && h.action.data[i] != A_FLEE)
}

/// `Stealth.mult` for one person: how far out the undead notice them, as a share of the usual
/// range (1 for the careless); `company`: how many others are with them.
pub(crate) fn st_mult(r: &Run, c: &ZCfg, i: usize, company: i64) -> f64 {
    if !st_careful(r, i) {
        return 1.0;
    }
    let h = &r.snap.sim.H;
    let mut v = 1.15 - 0.06 * st_level(r, c, i);
    v += f64::from(f(c.st_wound) * h.injury.data[i].min(10.0) / 10.0f32);
    v += f64::from(f(c.st_panic) * ((h.fear.data[i] - 6.0) / 4.0).clamp(0.0, 1.0));
    v += if h.food.data[i] + h.water.data[i] > f(c.st_load_days) { c.st_load } else { 0.0 };
    v += c.st_company * company.clamp(0, 4) as f64;
    v.clamp(0.35, 1.5)
}

/// How many of the nearest people in the open one of the undead looks at.
const LOOKS_AT: usize = 6;

/// Whom one of the undead goes after of those it notices (how far off, and who; the nearest first): the first no
/// wall hides, if it turns to them. One at a wall only turns for somebody close by.
fn goes_after(r: &Run, z: usize, of: &[(f64, usize)], sightm: f64, track: f64) -> Option<usize> {
    let s = &r.snap.sim;
    let (h, zx, zy) = (&s.H, s.Z.x.data[z], s.Z.y.data[z]);
    let most = if s.Z.state.data[z] == Z_PRESS { 0.5 * sightm } else { f64::INFINITY };
    let first = of.iter().find(|&&(d, i)| d <= most && !mind::hidden(r, zx, zy, h.x.data[i], h.y.data[i]));
    first.filter(|e| mind::turns_to(r, z, e.0, track)).map(|e| e.1)
}

/// `_sight_stealth`: each candidate looks at the nearest few people in view and goes after the
/// first it notices.
#[allow(clippy::too_many_arguments)]
fn sight_stealth(
    r: &Run,
    c: &ZCfg,
    g: &mut Generator,
    tree: &KdTree,
    vis: &[usize],
    cells: &[usize],
    cand: &[usize],
    sightm: f64,
) -> (Vec<usize>, Vec<usize>) {
    let s = &r.snap.sim;
    let h = &s.H;
    let nv = vis.len();
    let mut per_cell: HashMap<usize, i64> = HashMap::default();
    for &cc in cells {
        *per_cell.entry(cc).or_default() += 1;
    }
    // Stealth.mult(vis, company)
    let mut m: Vec<f64> = Vec::with_capacity(nv);
    let mut graded: Vec<bool> = Vec::with_capacity(nv);
    for (k, &i) in vis.iter().enumerate() {
        let company = per_cell[&cells[k]] - 1;
        let mut v = 1.15 - 0.06 * st_level(r, c, i);
        v += f64::from(f(c.st_wound) * h.injury.data[i].min(10.0) / 10.0f32);
        v += f64::from(f(c.st_panic) * ((h.fear.data[i] - 6.0) / 4.0).clamp(0.0, 1.0));
        v += if h.food.data[i] + h.water.data[i] > f(c.st_load_days) { c.st_load } else { 0.0 };
        v += c.st_company * company.clamp(0, 4) as f64;
        let v = v.clamp(0.35, 1.5);
        let careful = st_careful(r, i);
        m.push(if careful { v } else { 1.0 });
        graded.push(careful);
    }
    for k in 0..nv {
        if s.z_cnt1.data[cells[k]] >= f(c.st_crowd) {
            m[k] = m[k].max(1.0);
            graded[k] = false;
        }
    }
    let kn = nv.min(LOOKS_AT);
    let qs: Vec<Vec<(f64, usize)>> = cand
        .iter()
        .map(|&z| tree.query([f64::from(s.Z.x.data[z]), f64::from(s.Z.y.data[z])], kn, sightm * 1.5))
        .collect();
    // Stealth.notices over the real (finite) entries in row-major order
    let mut seen = vec![vec![false; kn]; cand.len()];
    let mut flat: Vec<(usize, usize, f64, f64, bool)> = vec![];
    for (a, q) in qs.iter().enumerate() {
        for (b, &(d, k)) in q.iter().enumerate() {
            if d.is_finite() {
                flat.push((a, b, d, sightm * m[k], graded[k]));
            }
        }
    }
    if !flat.is_empty() {
        let any_graded = flat.iter().any(|e| e.4);
        let gi: Vec<usize> = (0..flat.len()).filter(|&j| flat[j].4 && flat[j].2 <= flat[j].3).collect();
        let draws = if any_graded && !gi.is_empty() { randoms(g, gi.len()) } else { vec![] };
        for (j, e) in flat.iter().enumerate() {
            seen[e.0][e.1] = e.2 <= e.3;
            let _ = j;
        }
        if any_graded {
            for (dj, &j) in gi.iter().enumerate() {
                let (_, _, d, reach, _) = flat[j];
                let p = ((reach - d) / (0.5 * reach).max(1e-6)).clamp(0.0, 1.0);
                seen[flat[j].0][flat[j].1] = draws[dj] < p;
            }
        }
    }
    let track = mind::keeps_track(r, c);
    let mut zs = vec![];
    let mut ts = vec![];
    for (a, row) in seen.iter().enumerate() {
        let of: Vec<_> = (0..row.len()).filter(|&b| row[b]).map(|b| (qs[a][b].0, vis[qs[a][b].1])).collect();
        if let Some(p) = goes_after(r, cand[a], &of, sightm, track) {
            zs.push(cand[a]);
            ts.push(p);
        }
    }
    (zs, ts)
}

/// The movement part of `zombies.step`: seekers and pursuers walk to their target; arrivals
/// press on the building (at its walls) or stand idle; drifters drift.
///
/// They walk from second `from` on, or from when each sets off, to the end of the tick.
fn movement(r: &mut Run, c: &ZCfg, g: &mut Generator, io: &[usize], from: f64) -> Result<()> {
    let end = mind::now_s(r) + r.snap.sim.dt_s;
    let mv: Vec<usize> = io
        .iter()
        .copied()
        .filter(|&z| {
            let s = r.snap.sim.Z.state.data[z];
            (s == Z_SEEK || s == Z_PURSUE) && mind::off(r, z) < end
        })
        .collect();
    if !mv.is_empty() {
        let pc = pace(r, c, &mv);
        let mut nx = Vec::with_capacity(mv.len());
        let mut ny = Vec::with_capacity(mv.len());
        let mut left = Vec::with_capacity(mv.len());
        walls::ensure_tree(r);
        for (k, &z) in mv.iter().enumerate() {
            let zz = &r.snap.sim.Z;
            let base = if zz.state.data[z] == Z_PURSUE { c.pursue } else { c.shamble };
            let spd = base * (end - mind::off(r, z).max(from)) * gait(r, c, z) * pc[k];
            let dx = zz.tx.data[z] - zz.x.data[z];
            let dy = zz.ty.data[z] - zz.y.data[z];
            let d = dx.hypot(dy) + 1e-6f32;
            let stepd = f64::from(d).min(spd);
            let (ux, uy) = (dx / d, dy / d);
            // (houses on the way have to be walked around)
            let (x0, y0) = (f64::from(zz.x.data[z]), f64::from(zz.y.data[z]));
            let to = [x0 + f64::from(ux) * stepd, y0 + f64::from(uy) * stepd];
            let stepd = f64::from(d).min(spd - walls::around(r, [x0, y0], to).min(0.6 * spd));
            let zz = &r.snap.sim.Z;
            nx.push(f64::from(zz.x.data[z]) + f64::from(ux) * stepd);
            ny.push(f64::from(zz.y.data[z]) + f64::from(uy) * stepd);
            left.push(f64::from(d) - stepd);
            let zz = &mut r.snap.sim.Z;
            zz.hx.data[z] = ux;
            zz.hy.data[z] = uy;
        }
        // (and nobody stops in one)
        let was: HashMap<usize, (f64, f64)> = {
            let zz = &r.snap.sim.Z;
            mv.iter().map(|&z| (z, (f64::from(zz.x.data[z]), f64::from(zz.y.data[z])))).collect()
        };
        let at: Vec<i32> = mv.iter().map(|&z| r.snap.sim.Z.tb.data[z]).collect();
        let (nx, ny, _) = walls::push_out(r, &nx, &ny, Some(&at));
        move_and_drown(r, c, &mv, &nx, &ny);
        r.moved.extend(&mv);
        let arrived: Vec<usize> = mv
            .iter()
            .enumerate()
            .filter(|&(k, &z)| {
                let zz = &r.snap.sim.Z;
                // (at a house it is there once it is at its wall; in the open it goes all the way)
                let near = if zz.tb.data[z] >= 0 { c.arrive } else { c.arrive.min(AT_IT) };
                left[k] <= near && zz.alive.data[z] && zz.state.data[z] == Z_SEEK
            })
            .map(|(_, &z)| z)
            .collect();
        if !arrived.is_empty() {
            let press: Vec<bool> = arrived.iter().map(|&z| r.snap.sim.Z.tb.data[z] >= 0).collect();
            let pr: Vec<usize> = arrived.iter().zip(&press).filter(|p| *p.1).map(|p| *p.0).collect();
            if !pr.is_empty() {
                let s = &mut r.snap.sim;
                let mut tbp = vec![];
                for &z in &pr {
                    let b = s.Z.tb.data[z] as usize;
                    let t =
                        if s.world.b.r#type.data[b] == B_BUNKER { s.world.b.parent.data[b] } else { s.Z.tb.data[z] };
                    s.Z.tb.data[z] = t;
                    s.Z.state.data[z] = Z_PRESS;
                    tbp.push(i64::from(t));
                }
                if r.snap.sim.walls.on {
                    // (at the side they come from)
                    let (fx, fy): (Vec<f64>, Vec<f64>) = pr.iter().map(|z| was[z]).unzip();
                    let (wx, wy) = walls::at_wall(r, &tbp, &fx, &fy, g)?;
                    for (k, &z) in pr.iter().enumerate() {
                        r.snap.sim.Z.x.data[z] = wx[k] as f32;
                        r.snap.sim.Z.y.data[z] = wy[k] as f32;
                    }
                }
            }
            let idl: Vec<usize> = arrived.iter().zip(&press).filter(|p| !*p.1).map(|p| *p.0).collect();
            for &z in &idl {
                if !mind::arrives(r, g, z)? {
                    r.snap.sim.Z.state.data[z] = Z_IDLE;
                }
            }
            if !idl.is_empty() && r.snap.sim.walls.on {
                let xs: Vec<f64> = idl.iter().map(|&z| f64::from(r.snap.sim.Z.x.data[z])).collect();
                let ys: Vec<f64> = idl.iter().map(|&z| f64::from(r.snap.sim.Z.y.data[z])).collect();
                let (wx, wy, _) = walls::push_out(r, &xs, &ys, None);
                for (k, &z) in idl.iter().enumerate() {
                    r.snap.sim.Z.x.data[z] = wx[k] as f32;
                    r.snap.sim.Z.y.data[z] = wy[k] as f32;
                }
            }
        }
    }
    Ok(())
}

/// Those that turn to a noise in the very tick, from second `from` on.
pub(super) fn walk_on(r: &mut Run, c: &ZCfg, g: &mut Generator, zs: &[usize], from: f64) -> Result<()> {
    movement(r, c, g, zs, from)
}

/// The rest of the movement: drifters drift.
fn drifting(r: &mut Run, c: &ZCfg, io: &[usize]) {
    let dt = r.snap.sim.dt_s;
    let dr: Vec<usize> = io.iter().copied().filter(|&z| r.snap.sim.Z.state.data[z] == Z_DRIFT).collect();
    if !dr.is_empty() {
        let pc = pace(r, c, &dr);
        let mut nx = Vec::with_capacity(dr.len());
        let mut ny = Vec::with_capacity(dr.len());
        for (k, &z) in dr.iter().enumerate() {
            let stepd = c.drift * dt * gait(r, c, z) * pc[k];
            let zz = &r.snap.sim.Z;
            nx.push(f64::from(zz.x.data[z]) + f64::from(zz.hx.data[z]) * stepd);
            ny.push(f64::from(zz.y.data[z]) + f64::from(zz.hy.data[z]) * stepd);
        }
        move_and_drown(r, c, &dr, &nx, &ny);
        for &z in &dr {
            r.snap.sim.Z.drift_ticks.data[z] = r.snap.sim.Z.drift_ticks.data[z].wrapping_add(1);
        }
        r.moved.extend(&dr);
    }
}

/// `box3_at`: each cell's 3x3 sum, clipped at the edge, in the engine's order (dy outer, dx inner).
fn box3_at(gf: &[f32], nx: i64, ny: i64, cells: &[usize]) -> Vec<f32> {
    cells
        .iter()
        .map(|&cc| {
            let (cx, cy) = (cc as i64 % nx, cc as i64 / nx);
            let mut tot: Option<f32> = None;
            for dy in -1..=1 {
                let yy = cy + dy;
                for dx in -1..=1 {
                    let xx = cx + dx;
                    let v = if yy >= 0 && yy < ny && xx >= 0 && xx < nx { gf[(yy * nx + xx) as usize] } else { 0.0 };
                    tot = Some(match tot {
                        None => v,
                        Some(t) => t + v,
                    });
                }
            }
            tot.unwrap_or(0.0)
        })
        .collect()
}

/// `_flock`: idle dead fall in with moving neighbours, the restless wander, drifters align and stop.
fn flock(r: &mut Run, c: &ZCfg, g: &mut Generator) -> Result<()> {
    let s = &r.snap.sim;
    let n = s.Z.n as usize;
    let io: Vec<usize> = (0..n).filter(|&z| s.Z.alive.data[z] && s.Z.b.data[z] < 0).collect();
    if io.is_empty() {
        return Ok(());
    }
    let m = io.len();
    let (nx, ny) = (s.sound.nx, s.sound.ny);
    let ncell = (nx * ny) as usize;
    let st: Vec<i8> = io.iter().map(|&z| s.Z.state.data[z]).collect();
    let cells: Vec<usize> = io.iter().map(|&z| field::cell_of_f32(&s.sound, s.Z.x.data[z], s.Z.y.data[z])).collect();
    // (one that only looks about leads nobody anywhere)
    let goes = |k: usize| matches!(st[k], Z_SEEK | Z_DRIFT | Z_PURSUE) && !mind::looks_about(r, io[k]);
    let movers: Vec<bool> = (0..m).map(goes).collect();
    let mut cnt = vec![0f32; ncell];
    let mut cmv = vec![0f32; ncell];
    let mut shx = vec![0f64; ncell];
    let mut shy = vec![0f64; ncell];
    for k in 0..m {
        cnt[cells[k]] += 1.0;
        if movers[k] {
            cmv[cells[k]] += 1.0;
            shx[cells[k]] += f64::from(s.Z.hx.data[io[k]]);
            shy[cells[k]] += f64::from(s.Z.hy.data[io[k]]);
        }
    }
    let shx: Vec<f32> = shx.into_iter().map(|v| v as f32).collect();
    let shy: Vec<f32> = shy.into_iter().map(|v| v as f32).collect();
    let cnt3 = box3_at(&cnt, nx, ny, &cells);
    let cmv3 = box3_at(&cmv, nx, ny, &cells);
    let hx3 = box3_at(&shx, nx, ny, &cells);
    let hy3 = box3_at(&shy, nx, ny, &cells);
    let frac: Vec<f32> = (0..m).map(|k| cmv3[k] / cnt3[k].max(1.0)).collect();
    let idle: Vec<bool> = st.iter().map(|&x| x == Z_IDLE).collect();
    let rj = randoms(g, m);
    let join: Vec<bool> = (0..m)
        .map(|k| {
            idle[k]
                && cmv3[k] >= 2.0
                && frac[k] > f(0.12)
                && rj[k] < f64::from(f(c.follow_prob) * (frac[k] * 2.5f32).min(1.0))
        })
        .collect();
    let cohere = cohere(r, c, g, &io, &st, &cells, &cnt)?;
    let s = &r.snap.sim;
    let tick = s.tick;
    let tpd = s.ticks_per_day as f64;
    let restless: Vec<f64> = io
        .iter()
        .map(|&z| {
            let days = f64::from((tick as i32).wrapping_sub(s.Z.fed_t.data[z])) / tpd;
            let lost = (days - c.hope_days).max(0.0);
            let rs = 1.0 + f64::from(s.Z.restless.data[z]) * c.restless_max.min(c.restless_per_day * lost);
            rs * f64::from(pow_f32(s.Z.cond.data[z], c.wander_rot))
        })
        .collect();
    let rw = randoms(g, m);
    let wander: Vec<bool> =
        (0..m).map(|k| idle[k] && !join[k] && !cohere[k] && rw[k] < c.wander_prob * restless[k]).collect();
    let mut noise = vec![0.0; m];
    g.normal_fill(0.0, c.drift_noise, &mut noise)?;
    let ang: Vec<f64> = (0..m).map(|k| f64::from(atan2_f32(hy3[k], hx3[k])) + noise[k]).collect();
    let zz = &mut r.snap.sim.Z;
    for k in 0..m {
        if join[k] {
            let z = io[k];
            zz.hx.data[z] = ang[k].cos() as f32;
            zz.hy.data[z] = ang[k].sin() as f32;
            zz.state.data[z] = Z_DRIFT;
            zz.drift_ticks.data[z] = 0;
        }
    }
    let wi: Vec<usize> = (0..m).filter(|&k| wander[k]).map(|k| io[k]).collect();
    if !wi.is_empty() {
        let mut a = vec![0.0; wi.len()];
        g.uniform_fill(0.0, 2.0 * std::f64::consts::PI, &mut a)?;
        for (j, &z) in wi.iter().enumerate() {
            zz.hx.data[z] = a[j].cos() as f32;
            zz.hy.data[z] = a[j].sin() as f32;
            zz.state.data[z] = Z_DRIFT;
            zz.drift_ticks.data[z] = 0;
        }
    }
    let drift: Vec<usize> = (0..m).filter(|&k| st[k] == Z_DRIFT).collect();
    if !drift.is_empty() {
        for &k in &drift {
            let mag = hx3[k].hypot(hy3[k]);
            if mag > 0.5 {
                let z = io[k];
                zz.hx.data[z] = ang[k].cos() as f32;
                zz.hy.data[z] = ang[k].sin() as f32;
            }
        }
        let rs = randoms(g, drift.len());
        for (j, &k) in drift.iter().enumerate() {
            let mut p = f(c.drift_stop) * (1.0f32 + 4.0f32 * (1.0f32 - frac[k]));
            if cnt3[k] <= 3.0 {
                p *= 0.5;
            }
            let p = f64::from(p) / restless[k].min(3.0);
            let z = io[k];
            if rs[j] < p || zz.drift_ticks.data[z] > 288 {
                zz.state.data[z] = Z_IDLE;
            }
        }
    }
    Ok(())
}

/// `np.power(float32, x)`: taken in float64 and rounded once (the reference harness does the
/// same; numpy's own float32 power is not correctly rounded and varies by CPU).
fn pow_f32(b: f32, e: f64) -> f32 {
    f64::from(b).powf(e) as f32
}

/// `np.arctan2` of float32: taken in float64 and rounded once (as the reference harness does;
/// numpy's own float32 arctan2 is up to 3 ulp off and varies by CPU).
fn atan2_f32(y: f32, x: f32) -> f32 {
    f64::from(y).atan2(f64::from(x)) as f32
}

/// `_boxr`: each cell's (2r+1)^2 window sum, float32 summed-area table.
fn boxr(cnt: &[f32], nx: usize, ny: usize, r: i64) -> Vec<f32> {
    let mut s = vec![0f32; (ny + 1) * (nx + 1)];
    // grid.cumsum(0).cumsum(1), float32
    let mut c0 = vec![0f32; ny * nx];
    for x in 0..nx {
        let mut acc = 0f32;
        for y in 0..ny {
            acc += cnt[y * nx + x];
            c0[y * nx + x] = acc;
        }
    }
    for y in 0..ny {
        let mut acc = 0f32;
        for x in 0..nx {
            acc += c0[y * nx + x];
            s[(y + 1) * (nx + 1) + x + 1] = acc;
        }
    }
    let cl = |v: i64, hi: usize| v.clamp(0, hi as i64) as usize;
    let mut out = vec![0f32; ny * nx];
    for y in 0..ny {
        let (y0, y1) = (cl(y as i64 - r, ny), cl(y as i64 + r + 1, ny));
        for x in 0..nx {
            let (x0, x1) = (cl(x as i64 - r, nx), cl(x as i64 + r + 1, nx));
            let at = |yy: usize, xx: usize| s[yy * (nx + 1) + xx];
            out[y * nx + x] = at(y1, x1) - at(y0, x1) - at(y1, x0) + at(y0, x0);
        }
    }
    out
}

/// `_cohere`: idle dead now and then start toward denser crowds (every 6 ticks).
#[allow(clippy::too_many_arguments)]
fn cohere(
    r: &mut Run,
    c: &ZCfg,
    g: &mut Generator,
    io: &[usize],
    st: &[i8],
    cells: &[usize],
    cnt: &[f32],
) -> Result<Vec<bool>> {
    let every = 6;
    let m = io.len();
    if r.snap.sim.tick % every != 0 || c.cohesion_prob <= 0.0 {
        return Ok(vec![false; m]);
    }
    let (nx, ny) = (r.snap.sim.sound.nx as usize, r.snap.sim.sound.ny as usize);
    let rr = c.cohesion_r;
    let d = boxr(cnt, nx, ny, rr);
    let mut gx = vec![0f32; m];
    let mut gy = vec![0f32; m];
    let mut go = vec![false; m];
    let rs = randoms(g, m);
    for k in 0..m {
        let (cx, cy) = ((cells[k] % nx) as i64, (cells[k] / nx) as i64);
        let (xp, xm) = ((cx + rr).min(nx as i64 - 1) as usize, (cx - rr).max(0) as usize);
        let (yp, ym) = ((cy + rr).min(ny as i64 - 1) as usize, (cy - rr).max(0) as usize);
        let (cx, cy) = (cx as usize, cy as usize);
        gx[k] = d[cy * nx + xp] - d[cy * nx + xm];
        gy[k] = d[yp * nx + cx] - d[ym * nx + cx];
        let mag = gx[k].hypot(gy[k]);
        let local = d[cy * nx + cx];
        go[k] = st[k] == Z_IDLE
            && mag >= f(c.cohesion_min)
            && mag > 0.15f32 * local
            && rs[k] < c.cohesion_prob * every as f64;
    }
    let gi: Vec<usize> = (0..m).filter(|&k| go[k]).collect();
    if !gi.is_empty() {
        let mut nz = vec![0.0; gi.len()];
        g.normal_fill(0.0, c.drift_noise, &mut nz)?;
        let zz = &mut r.snap.sim.Z;
        for (j, &k) in gi.iter().enumerate() {
            let a = f64::from(atan2_f32(gy[k], gx[k])) + nz[j];
            let z = io[k];
            zz.hx.data[z] = a.cos() as f32;
            zz.hy.data[z] = a.sin() as f32;
            zz.state.data[z] = Z_DRIFT;
            zz.drift_ticks.data[z] = 0;
        }
    }
    Ok(go)
}

/// `Sim.occupied_floors(b)`: the floors people are on, in the order Python iterates the set.
fn occupied_floors(r: &mut Run, b: i64) -> Vec<i64> {
    let ppl = emit::people_in(r, b);
    py_int_set(ppl.iter().map(|&p| i64::from(r.snap.sim.H.floor.data[p as usize])))
}

/// The iteration order of a CPython set of small non-negative ints built by adding these in turn
/// (open addressing: 9 linear probes, then perturbation; the table grows x4 at 3/5 full).
pub(crate) fn py_int_set(vals: impl Iterator<Item = i64>) -> Vec<i64> {
    fn insert(t: &mut [Option<i64>], v: i64) {
        let mask = t.len() - 1;
        let h = v as u64 as usize;
        let mut perturb = h;
        let mut i = h & mask;
        loop {
            let probes = if i + 9 <= mask { 9 } else { 0 };
            for j in 0..=probes {
                if t[i + j].is_none() {
                    t[i + j] = Some(v);
                    return;
                }
            }
            perturb >>= 5;
            i = (i * 5 + 1 + perturb) & mask;
        }
    }
    let mut t: Vec<Option<i64>> = vec![None; 8];
    let mut used = 0usize;
    for v in vals {
        debug_assert!(v >= 0);
        if t.contains(&Some(v)) {
            continue;
        }
        insert(&mut t, v);
        used += 1;
        if used * 5 >= (t.len() - 1) * 3 {
            let minused = used * 4;
            let mut size = 8;
            while size <= minused {
                size <<= 1;
            }
            let old = std::mem::replace(&mut t, vec![None; size]);
            for x in old.into_iter().flatten() {
                insert(&mut t, x);
            }
        }
    }
    t.into_iter().flatten().collect()
}

/// `_inside`: the dead inside climb toward people, or leave empty buildings through open doors.
fn inside(r: &mut Run, c: &ZCfg, g: &mut Generator) -> Result<()> {
    let n = r.snap.sim.Z.n as usize;
    let ins: Vec<usize> = {
        let zz = &r.snap.sim.Z;
        (0..n).filter(|&z| zz.alive.data[z] && zz.b.data[z] >= 0 && zz.state.data[z] == Z_INSIDE).collect()
    };
    if ins.is_empty() {
        return Ok(());
    }
    let has: Vec<bool> = ins.iter().map(|&z| r.snap.sim.b_occ.data[r.snap.sim.Z.b.data[z] as usize] > 0).collect();
    for (k, &z) in ins.iter().enumerate() {
        if !has[k] {
            continue;
        }
        let b = i64::from(r.snap.sim.Z.b.data[z]);
        let floors = occupied_floors(r, b);
        if floors.is_empty() {
            continue;
        }
        let fz = i64::from(r.snap.sim.Z.floor.data[z]);
        if floors.contains(&fz) {
            continue;
        }
        // min(floors, key=|q - f|): the first of the nearest in iteration order
        let mut tgt = floors[0];
        for &q in &floors[1..] {
            if (q - fz).abs() < (tgt - fz).abs() {
                tgt = q;
            }
        }
        if g.random() < c.climb {
            r.snap.sim.Z.floor.data[z] = (fz + if tgt > fz { 1 } else { -1 }) as i8;
        }
    }
    let empty: Vec<usize> = (0..ins.len()).filter(|&k| !has[k]).map(|k| ins[k]).collect();
    if !empty.is_empty() {
        let e2: Vec<usize> =
            empty.iter().copied().filter(|&z| r.snap.sim.b_open.data[r.snap.sim.Z.b.data[z] as usize]).collect();
        // whoever has just fled the house is gone after
        for &z in &e2 {
            let Some(p) = mind::fled(r, z) else { continue };
            r.snap.sim.Z.b.data[z] = -1;
            r.snap.sim.Z.floor.data[z] = 0;
            mind::after(r, z, p);
            r.snap.sim.Z.state.data[z] = Z_PURSUE;
        }
        let e2: Vec<usize> = e2.into_iter().filter(|&z| r.snap.sim.Z.b.data[z] >= 0).collect();
        if !e2.is_empty() {
            let smp: Vec<_> =
                e2.iter().map(|&z| sample(&r.snap.sim.sound, r.snap.sim.Z.x.data[z], r.snap.sim.Z.y.data[z])).collect();
            let rs = randoms(g, e2.len());
            let go: Vec<bool> = (0..e2.len()).map(|k| smp[k].0 > f(c.hear * 2.0) && rs[k] < 0.25).collect();
            {
                let zz = &mut r.snap.sim.Z;
                for k in 0..e2.len() {
                    if go[k] {
                        let z = e2[k];
                        let (lev, sx, sy, sb, _) = smp[k];
                        zz.b.data[z] = -1;
                        zz.floor.data[z] = 0;
                        zz.state.data[z] = Z_SEEK;
                        zz.tx.data[z] = sx;
                        zz.ty.data[z] = sy;
                        zz.tb.data[z] = sb;
                        zz.interest.data[z] = lev;
                    }
                }
            }
            let stay: Vec<usize> = (0..e2.len()).filter(|&k| !go[k]).map(|k| e2[k]).collect();
            let rs = randoms(g, stay.len());
            let out: Vec<usize> = (0..stay.len()).filter(|&k| rs[k] < 0.004).map(|k| stay[k]).collect();
            if !out.is_empty() {
                let jx = normals_f32(g, 15.0, out.len())?;
                let jy = normals_f32(g, 15.0, out.len())?;
                {
                    let zz = &mut r.snap.sim.Z;
                    for (j, &z) in out.iter().enumerate() {
                        zz.b.data[z] = -1;
                        zz.floor.data[z] = 0;
                        zz.state.data[z] = Z_IDLE;
                        zz.x.data[z] += jx[j];
                        zz.y.data[z] += jy[j];
                    }
                }
                if r.snap.sim.walls.on {
                    let xs: Vec<f64> = out.iter().map(|&z| f64::from(r.snap.sim.Z.x.data[z])).collect();
                    let ys: Vec<f64> = out.iter().map(|&z| f64::from(r.snap.sim.Z.y.data[z])).collect();
                    let (wx, wy, _) = walls::push_out(r, &xs, &ys, None);
                    for (k, &z) in out.iter().enumerate() {
                        r.snap.sim.Z.x.data[z] = wx[k] as f32;
                        r.snap.sim.Z.y.data[z] = wy[k] as f32;
                    }
                }
            }
        }
    }
    Ok(())
}

/// `zombies.scent`: every half hour, the dead standing by an occupied house may know someone's in.
fn scent(r: &mut Run, c: &ZCfg, g: &mut Generator) -> Result<()> {
    if c.scent_m <= 0.0 || c.scent_p <= 0.0 || r.snap.sim.tick % 6 != 0 {
        return Ok(());
    }
    let nb = r.snap.sim.world.n_b as usize;
    if r.snap.sim.b_scent_tick.is_none() {
        r.snap.sim.b_scent_tick = Some(Nd { shape: [nb], data: vec![-1_000_000; nb] });
    }
    let n = r.snap.sim.Z.n as usize;
    let idle: Vec<usize> = {
        let zz = &r.snap.sim.Z;
        (0..n)
            .filter(|&z| {
                zz.alive.data[z] && zz.b.data[z] < 0 && (zz.state.data[z] == Z_IDLE || zz.state.data[z] == Z_DRIFT)
            })
            .collect()
    };
    if idle.is_empty() {
        return Ok(());
    }
    r.ensure_b_tree();
    let mut near: Vec<(usize, usize)> = vec![];
    {
        let tree = r.b_tree.as_ref().unwrap();
        let zz = &r.snap.sim.Z;
        for &z in &idle {
            let q = tree.query([f64::from(zz.x.data[z]), f64::from(zz.y.data[z])], 1, c.scent_m);
            if q[0].0.is_finite() {
                near.push((z, q[0].1));
            }
        }
    }
    if near.is_empty() {
        return Ok(());
    }
    let rs = randoms(g, near.len());
    let tick = r.snap.sim.tick;
    let hit: Vec<(usize, usize)> = near
        .iter()
        .enumerate()
        .filter(|&(k, &(z, b))| r.snap.sim.b_occ.data[b] > 0 && rs[k] < c.scent_p * vigor(r, z))
        .map(|(_, &e)| e)
        .collect();
    let s = &mut r.snap.sim;
    for &(z, b) in &hit {
        s.Z.state.data[z] = Z_SEEK;
        s.Z.tb.data[z] = b as i32;
        s.Z.tx.data[z] = s.world.b.x.data[b];
        s.Z.ty.data[z] = s.world.b.y.data[b];
        s.Z.interest.data[z] = s.Z.interest.data[z].max(f(2.0 * c.hear));
        s.Z.fed_t.data[z] = tick as i32;
    }
    let sc = s.b_scent_tick.as_mut().unwrap();
    for &(_, b) in &hit {
        sc.data[b] = tick;
    }
    Ok(())
}

/// `Specials.step`: a howler after someone screams every `howl_every_ticks`.
fn specials_step(r: &mut Run) -> Result<()> {
    let every = r.cfg.f_opt("specials.howl_every_ticks", 6.0)? as i64;
    if r.snap.sim.specials.rec.0.is_empty() || r.snap.sim.tick % every.max(1) != 0 {
        return Ok(());
    }
    let (r_m, loud) = match r.cfg.get("specials.howl") {
        Some(_) => r.cfg.pair("specials.howl")?,
        None => (1000.0, 0.85),
    };
    let snd = {
        let s = &r.snap.sim.SND.0;
        s.iter().find(|(k, _)| k == "howl").or_else(|| s.iter().find(|(k, _)| k == "scream")).map(|(_, v)| *v)
    };
    let tick = r.snap.sim.tick;
    let keys: Vec<i64> = r.snap.sim.specials.rec.0.iter().map(|(k, _)| *k).collect();
    for z in keys {
        let zi = z as usize;
        if !r.snap.sim.Z.alive.data[zi] {
            r.snap.sim.specials.rec.0.retain(|(k, _)| *k != z);
            continue;
        }
        let kind = r.snap.sim.specials.rec.0.iter().find(|(k, _)| *k == z).unwrap().1.kind;
        if kind != HOWLER {
            continue;
        }
        let s = &r.snap.sim;
        let st = s.Z.state.data[zi];
        let b = i64::from(s.Z.b.data[zi]);
        let after = st == Z_PURSUE || st == Z_PRESS || (st == Z_INSIDE && b >= 0 && s.b_occ.data[b as usize] > 0);
        if !after {
            continue;
        }
        let (x, y) = (f64::from(s.Z.x.data[zi]), f64::from(s.Z.y.data[zi]));
        let snd_k = snd.unwrap_or(0);
        field::emit(&mut r.snap.sim.sound, x, y, r_m, loud, snd_k, b);
        let howl_k = r.snap.sim.SND.0.iter().find(|(k, _)| k == "howl").map_or(-1, |(_, v)| *v);
        r.snap.sim.noises.push((tick, x, y, howl_k, -1, b));
        let rec = &mut r.snap.sim.specials.rec.0.iter_mut().find(|(k, _)| *k == z).unwrap().1;
        rec.howls += 1;
        let (howls, was) = (rec.howls, rec.person);
        if [1, 12, 48].contains(&howls) {
            let mut ev = Ev::new("howl").i("z", z).i("was", was).i("n", howls);
            if b >= 0 {
                ev = ev.i("bld", b);
            }
            r.log(ev.i("x", round_half_even(x)).i("y", round_half_even(y)));
        }
    }
    Ok(())
}

/// Python's `round(x)` to an int (half to even).
pub(crate) fn round_half_even(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// `Sim._recount_zombies(full=True)`: the dead in each building, and outdoors per sound cell with
/// its 3x3, 7x7 and 17x17 neighbourhoods. From here z_near and z_far are arrays of their own.
pub(crate) fn recount_zombies(r: &mut Run) {
    recount_zombies_with(r, true);
}

/// `Sim._recount_zombies(full)`: with `full` false (stage 5), only the counts in buildings, per
/// cell and in each 3x3; z_near and z_far keep the stage-3 counts.
pub(crate) fn recount_zombies_with(r: &mut Run, full: bool) {
    let s = &mut r.snap.sim;
    let n = s.Z.n as usize;
    let nb = s.world.n_b as usize;
    let mut zin = vec![0i32; nb];
    for z in 0..n {
        if s.Z.alive.data[z] && s.Z.b.data[z] >= 0 {
            zin[s.Z.b.data[z] as usize] += 1;
        }
    }
    s.z_in_b = Nd { shape: [nb], data: zin };
    s._zidx = None;
    let (nx, ny) = (s.sound.nx as usize, s.sound.ny as usize);
    let mut cnt = vec![0i32; nx * ny];
    for z in 0..n {
        if s.Z.alive.data[z] && s.Z.b.data[z] < 0 && s.Z.state.data[z] != Z_CONTAINED {
            cnt[field::cell_of_f32(&s.sound, s.Z.x.data[z], s.Z.y.data[z])] += 1;
        }
    }
    // box_sums: window sums clipped at the map's edge from one summed-area table. The counts are
    // whole numbers (exact in float32 below 2**24, as the engine's float32 table is), so integer
    // sums give the very same values in any order.
    let w = nx + 1;
    let mut sat = vec![0i32; (ny + 1) * w];
    for y in 0..ny {
        let mut row = 0i32;
        let (above, here) = sat.split_at_mut((y + 1) * w);
        let above = &above[y * w..];
        for x in 0..nx {
            row += cnt[y * nx + x];
            here[x + 1] = above[x + 1] + row;
        }
    }
    let boxed = |rad: usize, mut out: Vec<f32>| -> Vec<f32> {
        out.clear();
        out.resize(nx * ny, 0.0);
        let x0: Vec<usize> = (0..nx).map(|x| x.saturating_sub(rad)).collect();
        let x1: Vec<usize> = (0..nx).map(|x| (x + rad + 1).min(nx)).collect();
        for y in 0..ny {
            let (y0, y1) = (y.saturating_sub(rad), (y + rad + 1).min(ny));
            let (s0, s1) = (&sat[y0 * w..(y0 + 1) * w], &sat[y1 * w..(y1 + 1) * w]);
            let o = &mut out[y * nx..(y + 1) * nx];
            for x in 0..nx {
                o[x] = (s1[x1[x]] - s0[x1[x]] - s1[x0[x]] + s0[x0[x]]) as f32;
            }
        }
        out
    };
    let k = nx * ny;
    // reuse the arrays' buffers (z_near and z_far get theirs at the first recount)
    if !full && s.z_near.is_none() {
        // (before the first full recount z_near and z_far are the very array z_cnt3: keep them so)
        let c3 = boxed(1, Vec::new());
        s.z_near = Some(Nd { shape: [k], data: s.z_cnt3.data.clone() });
        s.z_far = Some(Nd { shape: [k], data: s.z_cnt3.data.clone() });
        s.z_cnt3 = Nd { shape: [k], data: c3 };
    } else if !full {
        let c3 = boxed(1, std::mem::take(&mut s.z_cnt3.data));
        s.z_cnt3 = Nd { shape: [k], data: c3 };
    }
    if !full {
        let mut c1 = std::mem::take(&mut s.z_cnt1.data);
        c1.clear();
        c1.extend(cnt.iter().map(|&v| v as f32));
        s.z_cnt1 = Nd { shape: [k], data: c1 };
        return;
    }
    let c3 = boxed(1, std::mem::take(&mut s.z_cnt3.data));
    let near = boxed(3, s.z_near.take().map_or_else(Vec::new, |a| a.data));
    let far = boxed(8, s.z_far.take().map_or_else(Vec::new, |a| a.data));
    let mut c1 = std::mem::take(&mut s.z_cnt1.data);
    c1.clear();
    c1.extend(cnt.iter().map(|&v| v as f32));
    s.z_cnt1 = Nd { shape: [k], data: c1 };
    s.z_cnt3 = Nd { shape: [k], data: c3 };
    s.z_near = Some(Nd { shape: [k], data: near });
    s.z_far = Some(Nd { shape: [k], data: far });
}

/// `zombies.buildings_step`: pressure, barricade damage, breaches, and the dead pouring in.
fn buildings_step(r: &mut Run, c: &ZCfg, g: &mut Generator) -> Result<()> {
    let n = r.snap.sim.Z.n as usize;
    let nb = r.snap.sim.world.n_b as usize;
    let tick = r.snap.sim.tick;
    let press: Vec<usize> = {
        let zz = &r.snap.sim.Z;
        (0..n).filter(|&z| zz.alive.data[z] && zz.state.data[z] == Z_PRESS).collect()
    };
    super::exits::spread(r, &press, g)?;
    r.snap.sim.b_pressure.data.iter_mut().for_each(|x| *x = 0);
    if press.is_empty() {
        return Ok(());
    }
    let tb: Vec<usize> = press.iter().map(|&z| r.snap.sim.Z.tb.data[z] as usize).collect();
    let mut pressure = vec![0i64; nb];
    for &b in &tb {
        pressure[b] += 1;
    }
    for b in 0..nb {
        r.snap.sim.b_pressure.data[b] = pressure[b] as i32;
    }
    let kb: Vec<bool> = press.iter().map(|&z| r.snap.sim.Z.kind.data[z] == BRUTE).collect();
    let any_kb = kb.iter().any(|&x| x);
    let mut push = vec![0f64; nb];
    for (k, &z) in press.iter().enumerate() {
        // float64 with the fresh boost on; float32 (vigor is) without it
        let w = match fresh(r, z) {
            Some(_) => {
                let w = vigor(r, z) * c.push;
                if any_kb && kb[k] {
                    w * c.brute_push
                } else {
                    w
                }
            }
            None => {
                let w = vigor(r, z) as f32 * f(c.push);
                f64::from(if any_kb && kb[k] { w * f(c.brute_push) } else { w })
            }
        };
        push[tb[k]] += w;
    }
    let bl: Vec<usize> = (0..nb).filter(|&b| pressure[b] > 0).collect();
    let s = &r.snap.sim;
    let since = |t: i32| (tick as i32).wrapping_sub(t);
    let mut active_m = vec![false; nb];
    let mut stale_m = vec![false; nb];
    let mut any_stale = false;
    for &b in &bl {
        let nt = since(s.b_noise_tick.data[b]);
        let recent = nt < 6;
        let lately = match &s.b_scent_tick {
            None => nt < 24,
            Some(sc) => nt < 24 || tick - sc.data[b] < 36,
        };
        let active = recent || (s.b_occ.data[b] > 0 && lately);
        active_m[b] = active;
        if !active && nt > 36 {
            stale_m[b] = true;
            any_stale = true;
        }
    }
    {
        let zz = &mut r.snap.sim.Z;
        for (k, &z) in press.iter().enumerate() {
            if active_m[tb[k]] {
                zz.fed_t.data[z] = tick as i32;
            }
        }
    }
    if any_stale {
        let rs = randoms(g, press.len());
        let zz = &mut r.snap.sim.Z;
        for (k, &z) in press.iter().enumerate() {
            if stale_m[tb[k]] && rs[k] < 0.08 {
                zz.state.data[z] = Z_IDLE;
                zz.tb.data[z] = -1;
            }
        }
    }
    let ab: Vec<usize> = bl.iter().copied().filter(|&b| active_m[b] && !r.snap.sim.b_breached.data[b]).collect();
    if !ab.is_empty() {
        let mut broke = vec![];
        {
            let s = &mut r.snap.sim;
            for &b in &ab {
                let p = push[b] as f32;
                let hold = s.world.b.hold.data[b];
                let dmg = f(c.breach_rate) * (p - hold).max(0.0) + f(c.attrition) * p * (10.0f32 / hold);
                s.b_hp.data[b] -= dmg;
                if s.b_hp.data[b] <= 0.0 {
                    broke.push(b);
                }
            }
        }
        for b in broke {
            on_breach(r, b, g)?;
            if any_kb {
                let pressers: Vec<usize> = (0..press.len()).filter(|&k| tb[k] == b).map(|k| press[k]).collect();
                specials_breach(r, b, &pressers);
            }
        }
    }
    let s = &r.snap.sim;
    let entry: Vec<usize> = bl
        .iter()
        .copied()
        .filter(|&b| s.b_breached.data[b] && s.b_occ.data[b] > 0 && i64::from(s.b_hold_until.data[b]) <= tick)
        .collect();
    if !entry.is_empty() {
        let mut em = vec![false; nb];
        for &b in &entry {
            em[b] = true;
        }
        // Correction (C3 review P1): only those still pressing on a valid target go in. The pinned
        // engine picks candidates by the target each had before the stale drop, so a presser
        // that gave up (now idle, tb = -1) could "enter" building -1 at the last building's
        // coordinates. A dropped zombie stays idle outside where it stood.
        let mut cand: Vec<usize> = (0..press.len())
            .filter(|&k| em[tb[k]] && s.Z.state.data[press[k]] == Z_PRESS && s.Z.tb.data[press[k]] >= 0)
            .map(|k| press[k])
            .collect();
        if !cand.is_empty() {
            // stable by the current target, then each building's first enter_rate_per_tick
            cand.sort_by_key(|&z| s.Z.tb.data[z]);
            let mut go = vec![];
            let mut k = 0;
            while k < cand.len() {
                let t = s.Z.tb.data[cand[k]];
                let mut j = k;
                while j < cand.len() && s.Z.tb.data[cand[j]] == t {
                    if ((j - k) as f64) < c.enter_rate {
                        go.push(cand[j]);
                    }
                    j += 1;
                }
                k = j;
            }
            let s = &mut r.snap.sim;
            for z in go {
                let b = s.Z.tb.data[z];
                s.Z.b.data[z] = b;
                s.Z.floor.data[z] = 0;
                s.Z.state.data[z] = Z_INSIDE;
                let bi = b as usize; // a candidate's target is valid (filtered above)
                s.Z.x.data[z] = s.world.b.x.data[bi];
                s.Z.y.data[z] = s.world.b.y.data[bi];
            }
        }
    }
    Ok(())
}

pub(crate) fn counter_add(r: &mut Run, k: &str, v: i64) {
    let c = &mut r.snap.sim.counters.0;
    match c.iter_mut().find(|(x, _)| x == k) {
        Some(e) => e.1 += v,
        None => c.push((k.to_string(), v)),
    }
}

/// `Sim.on_breach`: the barricade gives.
fn on_breach(r: &mut Run, b: usize, g: &mut Generator) -> Result<()> {
    let tick = r.snap.sim.tick;
    {
        let s = &mut r.snap.sim;
        s.b_breached.data[b] = true;
        s.b_open.data[b] = true;
    }
    // counters["breaches"] += 1 (the key is there from Sim.__init__)
    counter_add(r, "breaches", 1);
    r.snap.sim.world.b.dogs.data[b] = 0;
    let (rr, loud) = r.cfg.pair("sound.breach")?;
    let kind = r.snap.sim.SND.0.iter().find(|(k, _)| k == "breach").map_or(0, |(_, v)| *v);
    let (bx, by) = (f64::from(r.snap.sim.world.b.x.data[b]), f64::from(r.snap.sim.world.b.y.data[b]));
    field::emit(&mut r.snap.sim.sound, bx, by, rr, loud, kind, b as i64);
    let ppl = emit::people_in(r, b as i64);
    let h = hordes::at_building(r, b as i64);
    let at: Vec<usize> = {
        let zz = &r.snap.sim.Z;
        (0..zz.n as usize)
            .filter(|&z| zz.alive.data[z] && zz.tb.data[z] == b as i32 && zz.state.data[z] == Z_PRESS)
            .collect()
    };
    let drawn = if at.is_empty() { None } else { hordes::drawn_by(r, &at, tick - r.snap.sim.ticks_per_day) };
    let occ = ppl.iter().take(20).map(|p| p.to_string()).collect::<Vec<_>>().join(",");
    let mut ev = Ev::new("breach")
        .i("bld", b as i64)
        .i("pressure", i64::from(r.snap.sim.b_pressure.data[b]))
        .raw("occupants", format!("[{occ}]"))
        .i("n_inside", ppl.len() as i64)
        .s("name", &emit::building_label(r, b as i64));
    if h >= 0 {
        ev = ev.i("h", h);
    }
    if let Some((x, y)) = super::exits::gives(r, b) {
        let m = |v: f64| (v * 10.0).round() / 10.0;
        ev = ev.f("at_x", m(x)).f("at_y", m(y));
    }
    if let Some(d) = drawn {
        ev = ev.raw("drawn", hordes::why_json(&d));
    }
    r.log(ev);
    for &p in &ppl {
        let h = &mut r.snap.sim.H;
        h.decide_now.data[p as usize] = true;
        h.fear.data[p as usize] = (f64::from(h.fear.data[p as usize]) + 4.0).min(10.0) as f32;
    }
    // Mood.on_breach
    if r.cfg.b_opt("mood.enabled", true)? && !ppl.is_empty() {
        let shock = r.cfg.f_opt("mood.breach_shock", 2.0)?;
        let sh = &mut r.snap.sim.mood.shock;
        for &p in &ppl {
            let p = p as usize;
            sh.data[p] = (sh.data[p] + f(shock)).min(10.0);
        }
    }
    hold_door(r, b as i64, &ppl, g)
}

/// `Specials.breach`: a brute at a barricade that gave gets the credit.
fn specials_breach(r: &mut Run, b: usize, pressers: &[usize]) {
    let n = pressers.len() as i64;
    for &z in pressers {
        if r.snap.sim.Z.kind.data[z] != BRUTE {
            continue;
        }
        let zi = z as i64;
        let Some((_, rec)) = r.snap.sim.specials.rec.0.iter_mut().find(|(k, _)| *k == zi) else {
            continue;
        };
        rec.breaches.push(b as i64);
        let (was, kills) = (rec.person, rec.kills);
        r.log(Ev::new("brute_breach").i("z", zi).i("was", was).i("bld", b as i64).i("n", n).i("kills", kills));
    }
}

/// `Intents.sacrifice(i, for_whom)`: 0-10, how far i would go for these people.
pub(crate) fn sacrifice(r: &Run, i: i64, for_whom: &[i64]) -> f64 {
    let s = &r.snap.sim;
    let h = &s.H;
    let iu = i as usize;
    let mut v = f64::from(h.compassion.data[iu]) * 0.6;
    let bonds = s.social.bonds.0.iter().find(|(k, _)| *k == i).map(|(_, v)| &v.0);
    let debts = s.intents.debt.0.iter().find(|(k, _)| *k == i).map(|(_, v)| &v.0);
    for &p in for_whom {
        let pu = p as usize;
        if h.hh.data[pu] == h.hh.data[iu] {
            v += if h.dependent.data[pu] { 3.0 } else { 1.5 };
        }
        if bonds.is_some_and(|b| b.contains(&p)) {
            v += 2.0;
        }
        if debts.is_some_and(|d| d.iter().any(|(k, _)| *k == p)) {
            v += 1.5;
        }
    }
    if let Some((_, gl)) = s.intents.guilt.0.iter().find(|(k, _)| *k == i) {
        if s.tick - gl.0 < 10 * s.ticks_per_day {
            v += 2.0;
        }
    }
    v.min(10.0)
}

/// `Sim._hold_door`: someone puts their back to the broken door so the others get out.
fn hold_door(r: &mut Run, b: i64, ppl: &[i64], g: &mut Generator) -> Result<()> {
    if ppl.len() < 3 {
        return Ok(());
    }
    let cand: Vec<i64> = {
        let h = &r.snap.sim.H;
        ppl.iter()
            .copied()
            .filter(|&p| {
                let p = p as usize;
                !h.dependent.data[p]
                    && h.age.data[p] >= 14
                    && !h.asleep.data[p]
                    && h.mobile.data[p]
                    && f64::from(h.nerve.data[p]) >= 4.0
            })
            .collect()
    };
    if cand.is_empty() {
        return Ok(());
    }
    let (mut best, mut bs) = (-1i64, 0.0f64);
    for &p in &cand {
        let others: Vec<i64> = ppl.iter().copied().filter(|&q| q != p).collect();
        let h = &r.snap.sim.H;
        let pu = p as usize;
        let bitten = h.infected.data[pu] && h.knows_bitten.data[pu];
        let sc = sacrifice(r, p, &others[..others.len().min(20)])
            + 0.3 * f64::from(h.nerve.data[pu])
            + if bitten { 1.5 } else { 0.0 };
        if sc > bs {
            best = p;
            bs = sc;
        }
    }
    let tick = r.snap.sim.tick;
    let tpd = r.snap.sim.ticks_per_day as f64;
    let bu = best.max(0) as usize; // best is set whenever bs >= 8 (the only case that goes on)
    let mut p = (bs - 7.5) / 5.0;
    let bitten = best >= 0 && r.snap.sim.H.infected.data[bu] && r.snap.sim.H.knows_bitten.data[bu];
    if !bitten {
        let days = tick as f64 / tpd;
        let unb = r.cfg.f_opt("hold_door.unbitten", 1.0)?;
        let floor = r.cfg.f_opt("hold_door.floor", 1.0)?;
        let fade = r.cfg.f_opt("hold_door.fade_days", 1e9)?;
        p *= unb * floor.max((-days / fade).exp());
    }
    if bs < 8.0 || g.random() > p {
        return Ok(());
    }
    let others: Vec<i64> = ppl.iter().copied().filter(|&q| q != best).collect();
    let dt_min = r.snap.sim.dt_min;
    let hold = {
        let h = &r.snap.sim.H;
        4 + (f64::from(h.fitness.data[bu]) / 2.0 + f64::from(h.melee.data[bu]) / 3.0) as i64
    };
    {
        let s = &mut r.snap.sim;
        s.b_hold_until.data[b as usize] = (tick + hold) as i32;
        match s.door_holders.0.iter_mut().find(|(k, _)| *k == b) {
            Some(e) => e.1 = (best, tick, others.clone()),
            None => s.door_holders.0.push((b, (best, tick, others.clone()))),
        }
        s.H.action.data[bu] = A_FIGHT;
    }
    let list = others.iter().take(20).map(|q| q.to_string()).collect::<Vec<_>>().join(",");
    let mut ev = Ev::new("held_door")
        .i("a", best)
        .i("bld", b)
        .raw("people", format!("[{list}]"))
        .i("n", others.len() as i64)
        .f("minutes", hold as f64 * dt_min);
    if bitten {
        ev = ev.raw("bitten", "true".into());
    }
    r.log(ev);
    for &q in &others {
        trust_adjust(r, q, best, 2.5, "held the door")?;
        r.snap.sim.H.decide_now.data[q as usize] = true;
    }
    Ok(())
}

/// `Social.base_trust`
pub(crate) fn base_trust(r: &Run, i: i64, j: i64) -> Result<f64> {
    let h = &r.snap.sim.H;
    let (iu, ju) = (i as usize, j as usize);
    if h.hh.data[iu] == h.hh.data[ju] {
        return r.cfg.f("social.family_trust");
    }
    if h.work.data[iu] >= 0 && h.work.data[iu] == h.work.data[ju] {
        return r.cfg.f("social.coworker_trust");
    }
    if h.job.data[ju] == 2 {
        return Ok(r.snap.sim.social.default + 1.5);
    }
    Ok(r.snap.sim.social.default)
}

/// `Social.adjust(i, j, delta, why)` for a rise in trust (the only use here: no drop to track).
pub(crate) fn trust_adjust(r: &mut Run, i: i64, j: i64, delta: f64, why: &str) -> Result<()> {
    trust_adjust_x(r, i, j, delta, why, false)
}

/// `Social.get(i, j)`, with the run's own index of the rows (kept up as rows are added).
pub(crate) fn trust_of(r: &mut Run, i: i64, j: i64) -> Result<f64> {
    let rows = &r.snap.sim.social.trust.rows.0;
    if r.trust_ix.len() != rows.len() {
        r.trust_ix = rows.iter().enumerate().map(|(k, (p, _))| (*p, k)).collect();
    }
    if let Some(&k) = r.trust_ix.get(&i) {
        let (js, vs) = &rows[k].1;
        if let Ok(k) = js.0.binary_search(&(j as i32)) {
            return Ok(vs.0[k]);
        }
    }
    base_trust(r, i, j)
}

/// [`trust_adjust`]; `quiet`: no "trust" event (another event already says it).
pub(crate) fn trust_adjust_x(r: &mut Run, i: i64, j: i64, delta: f64, why: &str, quiet: bool) -> Result<()> {
    if i == j {
        return Ok(());
    }
    let old = trust_of(r, i, j)?;
    let rate = f64::from(r.snap.sim.H.trust_rate.data[i as usize]);
    let new = (old + delta * rate).clamp(0.0, 10.0);
    {
        let t = &mut r.snap.sim.social.trust;
        let at = match r.trust_ix.get(&i).copied() {
            Some(at) => at,
            None => {
                t.rows.0.push((i, (crate::state::codec::PyArr(vec![]), crate::state::codec::PyArr(vec![]))));
                r.trust_ix.insert(i, t.rows.0.len() - 1);
                t.rows.0.len() - 1
            }
        };
        let (js, vs) = &mut t.rows.0[at].1;
        match js.0.binary_search(&(j as i32)) {
            Ok(k) => vs.0[k] = new,
            Err(k) => {
                js.0.insert(k, j as i32);
                vs.0.insert(k, new);
                t.n += 1;
            }
        }
    }
    let drop = old - new;
    if drop > 0.0 {
        // how far it has fallen from where it stood before it started falling (social._drops)
        let drops = r.snap.sim.social._drops.get_or_insert_with(|| crate::state::codec::Dict(vec![]));
        let k = (i, j);
        if r.drops_ix.len() != drops.0.len() {
            r.drops_ix = drops.0.iter().enumerate().map(|(at, (kk, _))| (*kk, at)).collect();
        }
        let peak = match r.drops_ix.get(&k) {
            Some(&at) => {
                let e = &mut drops.0[at];
                e.1 = e.1.max(old);
                e.1
            }
            None => {
                drops.0.push((k, old));
                r.drops_ix.insert(k, drops.0.len() - 1);
                old
            }
        };
        let md = &mut r.snap.sim.H.max_trust_drop.data[i as usize];
        if peak - new > f64::from(*md) {
            *md = (peak - new) as f32;
        }
    }
    if !quiet && ((new - old).abs() >= 0.5 || new.trunc() as i64 != old.trunc() as i64) {
        r.log(Ev::new("trust").i("a", i).i("b", j).f("v", round1(new)).f("d", new - old).s("why", why));
    }
    let bonded = r.snap.sim.social.bonds.0.iter().find(|(k, _)| *k == i).is_some_and(|(_, s)| s.0.contains(&j));
    let hh_diff = r.snap.sim.H.hh.data[i as usize] != r.snap.sim.H.hh.data[j as usize];
    if new >= 7.0 && 7.0 > old && !bonded && hh_diff {
        let back = trust_of(r, j, i)?;
        if back >= 6.0 {
            for (a, bb) in [(i, j), (j, i)] {
                let bonds = &mut r.snap.sim.social.bonds.0;
                match bonds.iter_mut().find(|(k, _)| *k == a) {
                    Some((_, s)) => {
                        if let Err(k) = s.0.binary_search(&bb) {
                            s.0.insert(k, bb);
                        }
                    }
                    None => bonds.push((a, crate::state::codec::Set(vec![bb]))),
                }
            }
            r.log(Ev::new("bond").i("a", i).i("b", j).s("why", why));
        }
    } else if new < 5.0 && 5.0 <= old && bonded {
        for (a, bb) in [(i, j), (j, i)] {
            if let Some((_, s)) = r.snap.sim.social.bonds.0.iter_mut().find(|(k, _)| *k == a) {
                s.0.retain(|&x| x != bb);
            }
        }
        r.log(Ev::new("bond_broken").i("a", i).i("b", j).s("why", why));
    }
    Ok(())
}

/// Python's `round(x, 1)`
fn round1(x: f64) -> f64 {
    crate::init::py::py_round(x, 1)
}

#[cfg(test)]
mod tests {
    use super::py_int_set;

    /// `list({v for v in c})` in CPython 3.13, for these inserts.
    #[test]
    fn small_int_sets_iterate_as_cpython() {
        let cases: &[(&[i64], &[i64])] = &[
            (&[3, 9], &[9, 3]),
            (&[9, 3], &[9, 3]),
            (&[0, 8, 16], &[0, 8, 16]),
            (&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
            (&[11, 2, 7, 5, 13], &[2, 5, 7, 11, 13]),
            (&[1, 9, 17, 25, 33, 41], &[1, 33, 9, 41, 17, 25]),
            (&[40, 8, 0, 16, 24, 32, 48, 56], &[0, 32, 40, 8, 16, 48, 24, 56]),
            (&[37, 35, 20, 37, 39, 38, 3, 18], &[35, 3, 37, 38, 39, 18, 20]),
            (&[11, 15, 25, 32, 23, 6, 27], &[32, 6, 11, 15, 23, 25, 27]),
            (&[8, 21, 13, 36, 2, 19, 35, 17, 5, 31], &[2, 35, 36, 5, 8, 13, 17, 19, 21, 31]),
            (&[39, 37, 14, 29, 38, 22, 37, 23, 7, 18, 24], &[37, 38, 39, 7, 14, 18, 22, 23, 24, 29]),
            (&[28, 16, 37, 8], &[16, 8, 28, 37]),
            (&[3, 5, 20, 19, 19, 19, 34, 20], &[34, 3, 5, 19, 20]),
        ];
        for (ins, want) in cases {
            assert_eq!(py_int_set(ins.iter().copied()), *want, "{ins:?}");
        }
    }
}
