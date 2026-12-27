//! Taking the county back: help from outside, and the survivors who join it.
//!
//! Where the rest of the state holds, it doesn't only seal the county line. Some days after the
//! alert (`recovery.guard_day`; never, unless that is set) the Guard comes in by the evacuation
//! road and takes the county back town by town, each with the country nearest to it. Every morning
//! patrols go out in the towns they hold and the one they are at: the streets first, then house by
//! house, which is slower. A town whose streets are clear is held, and they go on to the nearest
//! that is not.
//!
//! How much they get done depends on the county. Survivors in the towns they hold go out with them:
//! grown-ups on their feet and steady enough, who carry a gun or have lived through an encounter.
//! They are counted, not moved: nobody is singled out, and nobody is hurt doing it.
//!
//! It ends with the all-clear (`needs::all_clear`), whose patrols take over, or when the state
//! outside starts to come apart and wants its soldiers back.

use crate::tick::hash::HashMap;
use std::collections::BTreeMap;

use super::encounter::lived;
use super::social::f1;
use super::{arms, recovery, Ev, Run};
use crate::error::Result;
use crate::rng::Generator;

const M_ESCAPED: i8 = 3;
const Z_CONTAINED: i8 = 6;

fn c(r: &Run, k: &str, d: f64) -> Result<f64> {
    r.cfg.f_opt(&format!("recovery.{k}"), d)
}

/// Is this town one the Guard holds, or is at?
pub(crate) fn held(r: &Run, town: i64) -> bool {
    r.snap.sim.recovery.front.as_ref().is_some_and(|f| f.1.contains(&town))
}

/// 06:00, until the all-clear.
pub(crate) fn daily(r: &mut Run) -> Result<()> {
    let day = c(r, "guard_day", -1.0)?;
    let s = &r.snap.sim;
    if day < 0.0 || s.recovery.on_tick >= 0 || s.alert_tick < 0 || s.world.towns.is_empty() {
        return Ok(());
    }
    let holds = s.util.mode != "collapse" && s.util.stress < r.cfg.f("outside.strained_at")?;
    let here = s.recovery.front.is_some();
    if here && !holds {
        r.snap.sim.recovery.front = None;
        if r.snap.sim.traffic.cordon {
            r.snap.sim.cordon_end_tick = r.snap.sim.tick + 1;
        }
        r.log(Ev::new("guard_out").s("note", "the state calls the Guard away: it is needed elsewhere"));
        return Ok(());
    }
    if !here && (!holds || ((s.tick - s.alert_tick) as f64) < day * s.ticks_per_day as f64) {
        return Ok(());
    }
    recovery::town_ix(r);
    if !here {
        let first = nearest_to_exit(r);
        r.snap.sim.recovery.front = Some((r.snap.sim.tick, vec![first]));
        // (the line is held until it is over)
        if r.snap.sim.cordon_end_tick > r.snap.sim.tick {
            r.snap.sim.cordon_end_tick = i64::from(i32::MAX);
        }
        r.log(recovery::said(r, "guard_in", first));
    }
    let mut g = Generator::from_state(r.snap.sim.recovery.rng.into());
    let res = patrols(r, &mut g);
    r.snap.sim.recovery.rng = g.state().into();
    res
}

/// The town where the evacuation road leaves the county.
fn nearest_to_exit(r: &Run) -> i64 {
    let w = &r.snap.sim.world;
    let at = w.exits.get(w.evac_exit.max(0) as usize).map_or(0, |e| e.node as usize);
    i64::from(recovery::nearest_town(&r.snap.sim, f1(&w.node_x, at), f1(&w.node_y, at)))
}

/// How many go out with the Guard, in each of the towns it holds.
fn volunteers(r: &Run) -> BTreeMap<i64, i64> {
    let s = &r.snap.sim;
    let h = &s.H;
    let fit = |p: usize| {
        h.alive.data[p]
            && h.mode.data[p] != M_ESCAPED
            && h.aware.data[p]
            && h.age.data[p] >= 18
            && h.mobile.data[p]
            && h.injury.data[p] < 3.0
            && !h.knows_bitten.data[p]
            && h.nerve.data[p] >= 4.0
            && (h.gun.data[p] > 0 || lived(s, p) > 0)
    };
    let mut out = BTreeMap::new();
    for p in (0..h.n as usize).filter(|&p| fit(p)) {
        let town = i64::from(recovery::nearest_town(s, f1(&h.x, p), f1(&h.y, p)));
        if held(r, town) {
            *out.entry(town).or_default() += 1;
        }
    }
    out
}

/// A morning's patrols. The state sends more to a bigger county: what is set is one company, for
/// up to `guard_company` people. With several they go on the same morning from a town that is clear.
fn patrols(r: &mut Run, g: &mut Generator) -> Result<()> {
    let size = (r.snap.sim.H.n as f64 / c(r, "guard_company", 10_000.0)?).max(1.0);
    let mut out = 0;
    for _ in 0..size as usize {
        match sweep(r, g, size, out)? {
            Some(n) => out += n,
            None => break,
        }
    }
    Ok(())
}

/// The towns they hold, with what is left of the day after putting down `out`. How many more, if
/// the streets are clear and they are going on.
fn sweep(r: &mut Run, g: &mut Generator, size: f64, out: usize) -> Result<Option<usize>> {
    let from_towns = volunteers(r);
    let with = from_towns.values().sum::<i64>() as usize;
    let most = (c(r, "guard_per_day", 60.0)? * size + c(r, "guard_volunteer", 0.3)? * with as f64) as usize;
    let most = most.saturating_sub(out);
    let in_houses = (most as f64 * c(r, "guard_houses", 0.35)?) as usize;
    // the dead where the Guard is: in the streets, and behind doors
    let (mut streets, mut houses) = (vec![], vec![]);
    let z = &r.snap.sim.Z;
    for k in (0..z.n as usize).filter(|&k| z.alive.data[k]) {
        if held(r, i64::from(recovery::nearest_town(&r.snap.sim, f1(&z.x, k), f1(&z.y, k)))) {
            let shut = z.b.data[k] >= 0 || z.state.data[k] == Z_CONTAINED;
            if shut { &mut houses } else { &mut streets }.push(k);
        }
    }
    let clear = streets.len() < most;
    let mut done = [0i64; 2];
    let mut by_town: BTreeMap<i64, [i64; 2]> = BTreeMap::new();
    for (n, (from, most)) in [(&streets, most), (&houses, in_houses)].into_iter().enumerate() {
        let k = from.len().min(most);
        if k > 0 {
            let zs: Vec<usize> =
                g.choice_without_replacement(from.len(), k, true)?.into_iter().map(|j| from[j as usize]).collect();
            for &k in &zs {
                let z = &r.snap.sim.Z;
                let town = i64::from(recovery::nearest_town(&r.snap.sim, f1(&z.x, k), f1(&z.y, k)));
                by_town.entry(town).or_default()[n] += 1;
            }
            arms::put_down(r, &zs, &HashMap::default(), 0, -1);
            done[n] = k as i64;
        }
    }
    r.snap.sim.recovery.swept += done[0];
    r.snap.sim.recovery.houses += done[1];
    let front = *r.snap.sim.recovery.front.as_ref().expect("they are here").1.last().expect("somewhere");
    // told town by town: what was done there, and who of that town went out
    let z = &r.snap.sim.Z;
    let left = z.alive.data[..z.n as usize].iter().filter(|&&a| a).count() as i64;
    for (town, [streets, houses]) in by_town {
        let ev = recovery::said(r, "sweep", town).i("streets", streets).i("houses", houses);
        r.log(ev.i("volunteers", from_towns.get(&town).copied().unwrap_or(0)).i("left", left));
    }
    if !clear {
        return Ok(None);
    }
    go_on(r, front, with);
    Ok(Some((done[0] + done[1]) as usize))
}

/// The streets here are clear: on to the nearest town that is not theirs yet.
fn go_on(r: &mut Run, front: i64, with: usize) {
    let s = &r.snap.sim;
    let t = &s.world.towns;
    let mine = &s.recovery.front.as_ref().expect("they are here").1;
    let far = |a: i64, b: usize| (t[a as usize].x - t[b].x).hypot(t[a as usize].y - t[b].y);
    let next = (0..t.len()).filter(|&b| !mine.contains(&(b as i64))).min_by(|&a, &b| {
        let d = |b: usize| mine.iter().map(|&m| far(m, b)).fold(f64::MAX, f64::min);
        d(a).total_cmp(&d(b))
    });
    let Some(next) = next else { return };
    let ev = recovery::said(r, "town_retaken", front).i("volunteers", with as i64);
    r.log(ev.s("to", &r.snap.sim.world.towns[next].name));
    r.snap.sim.recovery.front.as_mut().expect("they are here").1.push(next as i64);
}
