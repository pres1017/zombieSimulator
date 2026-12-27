//! How an outbreak begins, and when (Phase 4C).
//!
//! Five beginnings (`run.origin`), or one of them by lot that the run keeps to itself
//! (`surprise`). How bad the undead are is the severity's; where and among whom it begins is
//! this, and may be all the difference: an outbreak that dies out on a county road is one too.
//!
//! - `emergency_room`: a man with a bite is brought to the hospital, and others are bitten at home;
//! - `closed_doors`: people of different households are bitten, all at home;
//! - `one_shift`: people who are at work together are;
//! - `county_line`: undead from next door walk in by one road, in groups, hours apart;
//! - `patient_zero`: one person carries it and lives on as usual until it shows. Always one,
//!   whatever the severity.
//!
//! `run.outbreak_after_min` leaves the county that long to itself first: an ordinary day. All of it
//! follows from the seed and the state of the county at that moment.

use super::{outcome, Ev, Run};
use crate::bail;
use crate::error::Result;
use crate::init::py::Py;
use crate::rng::Generator;
use crate::state::generated::Humans;

pub const ORIGINS: [&str; 5] = ["emergency_room", "closed_doors", "one_shift", "county_line", "patient_zero"];
/// One of [`ORIGINS`] by lot, and a player is not told which.
pub const SURPRISE: &str = "surprise";

const M_INSIDE: i8 = 0;

/// Which beginning a run has, from what was asked for.
pub fn of(asked: &str, seed: u64) -> Result<&'static str> {
    if asked == SURPRISE {
        return Ok(ORIGINS[Generator::new(&[seed, 73]).integers(0, ORIGINS.len() as i64)? as usize]);
    }
    match ORIGINS.iter().find(|o| **o == asked) {
        Some(o) => Ok(o),
        None => bail!("run.origin: no outbreak begins {asked:?} (there are: {}, {SURPRISE})", ORIGINS.join(", ")),
    }
}

/// What a configuration asks for: the beginning, and how many ticks of ordinary life come first.
pub fn asked(cfg: &Py, dt_min: f64) -> Result<(String, i64)> {
    let origin = match cfg.path("run.origin") {
        None | Some(Py::None) => ORIGINS[0].to_string(),
        Some(Py::Str(s)) => s.clone(),
        Some(v) => bail!("run.origin: expected a name, got {v:?}"),
    };
    let after = match cfg.path("run.outbreak_after_min") {
        None | Some(Py::None) => 0.0,
        Some(v) => v.as_f64().unwrap_or(f64::NAN),
    };
    if !(0.0..=7.0 * 1440.0).contains(&after) {
        bail!("run.outbreak_after_min: up to a week of minutes, not {after}");
    }
    Ok((origin, (after / dt_min).ceil() as i64))
}

/// Is the first of them in hospital when the run starts? Then the start itself puts him there
/// (`start::build`, whose log says so in its first line); any other beginning is this module's, and so
/// is one a player is not told of.
pub fn at_the_start(cfg: &Py) -> Result<bool> {
    let (origin, after) = asked(cfg, 1.0)?;
    of(&origin, 0)?; // (a name nobody knows is refused before anything is made)
    Ok(origin == ORIGINS[0] && after == 0)
}

/// How long the infection takes, minutes.
pub(crate) struct Course {
    pub med: f64,
    pub sigma: f64,
    pub lo: f64,
    pub hi: f64,
    pub dt_min: f64,
}

/// `p` carries it from this tick on, and thinks nothing of it. How long they have, minutes.
fn infect(h: &mut Humans, g: &mut Generator, c: &Course, p: usize, tick: i64) -> Result<f64> {
    let timer = g.lognormal(c.med.ln(), c.sigma)?.clamp(c.lo, c.hi);
    h.infected.data[p] = true;
    h.bitten_tick.data[p] = tick as i32;
    h.turn_tick.data[p] = (tick + (crate::start::pyops::round_half_even(timer / c.dt_min) as i64).max(1)) as i32;
    h.notable.data[p] = true;
    Ok(timer)
}

/// A grown-up who is at home, and well.
fn at_home(h: &Humans, p: usize) -> bool {
    h.alive.data[p]
        && (18..70).contains(&h.age.data[p])
        && h.mobile.data[p]
        && !h.patient.data[p]
        && !h.infected.data[p]
        && h.mode.data[p] == M_INSIDE
        && h.b.data[p] >= 0
        && h.b.data[p] == h.home.data[p]
}

/// `n` grown-ups at home, of different households, are bitten.
pub(crate) fn bite_at_home(
    h: &mut Humans,
    g: &mut Generator,
    c: &Course,
    n: usize,
    tick: i64,
) -> Result<Vec<(usize, f64)>> {
    let mut out = vec![];
    let mut all: Vec<usize> = (0..h.n as usize).filter(|&p| at_home(h, p)).collect();
    while out.len() < n && !all.is_empty() {
        let p = all[g.integers(0, all.len() as i64)? as usize];
        all.retain(|&q| h.hh.data[q] != h.hh.data[p]);
        out.push((p, infect(h, g, c, p, tick)?));
    }
    Ok(out)
}

struct Asked {
    origin: &'static str,
    /// Whether the player knows which.
    told: bool,
    at: i64,
    first: usize,
    seed: u64,
}

fn plan(r: &Run) -> Result<Option<Asked>> {
    if !r.cfg.b_opt("run.outbreak", true)? {
        return Ok(None);
    }
    let s = &r.snap.sim;
    let name = r.cfg.get("run.origin").and_then(serde_json::Value::as_str).unwrap_or(ORIGINS[0]);
    let seed = s.seed as u64;
    Ok(Some(Asked {
        origin: of(name, seed)?,
        told: name != SURPRISE,
        at: (r.cfg.f_opt("run.outbreak_after_min", 0.0)? / s.dt_min).ceil() as i64,
        first: r.cfg.f_opt("infection.first_cases", 1.0)?.max(1.0) as usize,
        seed,
    }))
}

/// The tick it begins at, if it is to.
pub fn begins(r: &Run) -> Result<Option<i64>> {
    Ok(plan(r)?.map(|a| a.at))
}

/// Is any of it still to come? Then the county is not out of it, however quiet.
pub(crate) fn to_come(r: &Run) -> Result<bool> {
    let Some(a) = plan(r)? else { return Ok(false) };
    let last = match a.origin {
        "county_line" => groups(&a, r.snap.sim.dt_min)?.last().map_or(a.at, |g| g.0),
        _ => a.at,
    };
    Ok(r.snap.sim.tick <= last)
}

/// Whatever of the beginning is due this tick.
pub(super) fn step(r: &mut Run) -> Result<()> {
    let Some(a) = plan(r)? else { return Ok(()) };
    let t = r.snap.sim.tick;
    if t < a.at || (a.origin != "county_line" && t > a.at) {
        return Ok(());
    }
    if a.origin == "county_line" {
        return walk_in(r, &a);
    }
    if a.origin == ORIGINS[0] && a.told && a.at == 0 {
        return Ok(()); // (as the run started: `start::build`)
    }
    let c = |k: &str| r.cfg.f(&format!("infection.{k}"));
    let mut course = Course {
        med: c("timer_median_min")?,
        sigma: c("timer_sigma")?,
        lo: c("timer_min_min")?,
        hi: c("timer_max_min")?,
        dt_min: r.snap.sim.dt_min,
    };
    let mut g = Generator::new(&[a.seed, 71]);
    let mut ev = Ev::new("outbreak").s("origin", a.origin);
    let who = match a.origin {
        "closed_doors" => bite_at_home(&mut r.snap.sim.H, &mut g, &course, a.first, t)?,
        "one_shift" => match busy_place(r, &mut g, a.first)? {
            Some(b) => {
                let h = &mut r.snap.sim.H;
                let mut all: Vec<usize> = (0..h.n as usize).filter(|&p| on_shift(h, p, b)).collect();
                let mut out = vec![];
                while out.len() < a.first && !all.is_empty() {
                    let p = all.swap_remove(g.integers(0, all.len() as i64)? as usize);
                    out.push((p, infect(h, &mut g, &course, p, t)?));
                }
                out
            }
            // (nobody is at work anywhere: a holiday, or a county of farms)
            None => bite_at_home(&mut r.snap.sim.H, &mut g, &course, a.first, t)?,
        },
        "patient_zero" => {
            // (a slow case: there is a life to be seen before it shows)
            (course.med, course.sigma, course.lo, course.hi) = (600.0, 0.6, 120.0, 1800.0);
            let one = bite_at_home(&mut r.snap.sim.H, &mut g, &course, 1, t)?;
            r.snap.sim.patient_zero = one.first().map_or(-1, |x| x.0 as i64);
            one
        }
        _ => {
            if let Some(p) = to_hospital(r, &mut g)? {
                let b = r.snap.sim.H.b.data[p];
                ev = ev.i("a", p as i64).i("bld", i64::from(b));
                let timer = r.cfg.f("infection.patient_zero_timer_min")?;
                let h = &mut r.snap.sim.H;
                h.infected.data[p] = true;
                h.bitten_tick.data[p] = t as i32;
                let k = (crate::start::pyops::round_half_even(timer / course.dt_min) as i64).max(1);
                h.turn_tick.data[p] = (t + k) as i32;
                h.notable.data[p] = true;
                (r.snap.sim.patient_zero, r.snap.sim.hosp.patient_zero) = (p as i64, p as i64);
            }
            bite_at_home(&mut r.snap.sim.H, &mut g, &course, a.first - 1, t)?
        }
    };
    r.log(ev.i("n", who.len() as i64));
    for (p, timer) in who {
        let h = &r.snap.sim.H;
        let (b, x, y) = (h.b.data[p], h.x.data[p], h.y.data[p]);
        let ev = Ev::new("bitten").i("a", p as i64).i("z", -1).i("bld", i64::from(b));
        r.log(ev.i("timer_min", timer.round() as i64).i("x", x.round() as i64).i("y", y.round() as i64));
    }
    Ok(())
}

/// At work in `b`, grown up and well.
fn on_shift(h: &Humans, p: usize, b: i32) -> bool {
    h.alive.data[p]
        && h.mode.data[p] == M_INSIDE
        && h.b.data[p] == b
        && h.work.data[p] == b
        && h.home.data[p] != b
        && (16..75).contains(&h.age.data[p])
        && !h.patient.data[p]
        && !h.infected.data[p]
}

/// A place where people are at work together now, not the hospital: the more of them, the likelier.
fn busy_place(r: &Run, g: &mut Generator, first: usize) -> Result<Option<i32>> {
    let (h, w) = (&r.snap.sim.H, &r.snap.sim.world);
    let hosp = w.pois.0.iter().find(|p| p.0 == "hospital").map_or(-1, |p| p.1 as i32);
    let mut by = std::collections::BTreeMap::<i32, i64>::new();
    for p in 0..h.n as usize {
        let b = h.b.data[p];
        if b >= 0 && b != hosp && on_shift(h, p, b) {
            *by.entry(b).or_default() += 1;
        }
    }
    // enough of them that not everyone there is bitten; else the largest there is
    let enough = by.values().copied().max().unwrap_or(0).min(2 * first as i64);
    let all: Vec<(i32, i64)> = by.into_iter().filter(|x| x.1 >= enough).collect();
    let sum: i64 = all.iter().map(|x| x.1).sum();
    if sum == 0 {
        return Ok(None);
    }
    let mut k = g.integers(0, sum)?;
    for (b, n) in all {
        k -= n;
        if k < 0 {
            return Ok(Some(b));
        }
    }
    Ok(None)
}

/// An ambulance fetches a man from his home to the emergency room.
fn to_hospital(r: &mut Run, g: &mut Generator) -> Result<Option<usize>> {
    let s = &mut r.snap.sim;
    let Some(b) = s.world.pois.0.iter().find(|p| p.0 == "hospital").map(|p| p.1 as usize) else { return Ok(None) };
    let h = &mut s.H;
    let all: Vec<usize> = (0..h.n as usize)
        .filter(|&p| {
            at_home(h, p) && h.male.data[p] && (25..=60).contains(&h.age.data[p]) && h.work.data[p] != b as i32
        })
        .collect();
    if all.is_empty() {
        return Ok(None);
    }
    let p = all[g.integers(0, all.len() as i64)? as usize];
    (h.x.data[p], h.y.data[p]) = (s.world.b.x.data[b], s.world.b.y.data[b]);
    h.b.data[p] = b as i32;
    h.floor.data[p] = 0;
    h.asleep.data[p] = false;
    h.moving.data[p] = false;
    h.patient.data[p] = true;
    Ok(Some(p))
}

/// The groups that come in: at which tick, how many. Half again as many in all as an outbreak of that
/// severity has first cases, three to five at a time, one to four hours apart.
fn groups(a: &Asked, dt_min: f64) -> Result<Vec<(i64, usize)>> {
    let mut g = Generator::new(&[a.seed, 72]);
    let mut left = (a.first * 3).div_ceil(2).max(4);
    let mut t = a.at;
    let mut out = vec![];
    while left > 0 {
        let n = (g.integers(3, 6)? as usize).min(left);
        // (never one alone at the end)
        let n = if left - n < 2 { left } else { n };
        out.push((t, n));
        left -= n;
        t += (g.uniform(60.0, 240.0)? / dt_min).round() as i64;
    }
    Ok(out)
}

/// The road they come by, the same for all of them: not the one people are told to leave by, if
/// there is another.
fn road_in(r: &Run, seed: u64) -> Result<Option<usize>> {
    let w = &r.snap.sim.world;
    let main = |k: &usize| w.exits[*k].minor != Some(true);
    let mut all: Vec<usize> = (0..w.exits.len()).filter(|k| main(k) && *k as i64 != w.evac_exit).collect();
    if all.is_empty() {
        all = (0..w.exits.len()).collect();
    }
    if all.is_empty() {
        return Ok(None);
    }
    Ok(Some(all[Generator::new(&[seed, 74]).integers(0, all.len() as i64)? as usize]))
}

fn walk_in(r: &mut Run, a: &Asked) -> Result<()> {
    let t = r.snap.sim.tick;
    let all = groups(a, r.snap.sim.dt_min)?;
    let Some(k) = all.iter().position(|x| x.0 == t) else { return Ok(()) };
    let Some(exit) = road_in(r, a.seed)? else { return Ok(()) };
    if k == 0 {
        let n = all.iter().map(|x| x.1).sum::<usize>();
        r.log(Ev::new("outbreak").s("origin", a.origin).i("n", n as i64).i("groups", all.len() as i64));
    }
    let w = &r.snap.sim.world;
    let node = w.exits[exit].node as usize;
    let at = |n: usize| (f64::from(w.node_x.data[n]), f64::from(w.node_y.data[n]));
    let (x, y) = at(node);
    // along the road, inward: to the other end of the longest stretch that begins here
    let ends = w.e_u.data.iter().zip(&w.e_v.data).zip(&w.e_len.data).filter_map(|((&u, &v), &l)| {
        let other = if u as usize == node { v } else { u };
        (u as usize == node || v as usize == node).then_some((other as usize, l))
    });
    let (cx, cy) = match ends.max_by(|p, q| p.1.total_cmp(&q.1)) {
        Some((o, _)) => at(o),
        None => (w.width / 2.0, w.height / 2.0),
    };
    let (wide, high, name) = (w.width, w.height, w.exits[exit].name.clone());
    let l = (cx - x).hypot(cy - y).max(1.0);
    let (dx, dy) = ((cx - x) / l, (cy - y) / l);
    let mut g = Generator::new(&[a.seed, 75, k as u64]);
    for j in 0..all[k].1 {
        let along = (10.0 + 6.0 * j as f64 + g.uniform(0.0, 4.0)?).min(l);
        let side = g.uniform(-4.0, 4.0)?;
        let (px, py) = (x + dx * along - dy * side, y + dy * along + dx * side);
        outcome::spawn(r, px.clamp(0.0, wide), py.clamp(0.0, high), -1, 0, -1, t)?;
    }
    let ev = Ev::new("walked_in").i("n", all[k].1 as i64).i("group", k as i64 + 1).s("exit", &name);
    r.log(ev.i("x", x.round() as i64).i("y", y.round() as i64));
    Ok(())
}
