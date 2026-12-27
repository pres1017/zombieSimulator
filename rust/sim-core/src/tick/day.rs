//! The end of a whole tick (`Sim.step`'s last lines): the clock moves on, and once a day the
//! county is counted (`Sim._record_day`): a line of the curve, how far people understand what is
//! going on (`Know.daily`), and whether either side has run out (`Sim._check_ending`).
//!
//! Frames and live output (`snap.maybe`, `Sim._live`) belong to milestone D.

use super::encounter::know_on;
use super::{Ev, Run};
use crate::error::Result;
use crate::state::generated::{SimCurveItem, SimEnded};

const M_ESCAPED: i8 = 3;
const M_DEAD: i8 = 4;

pub(crate) fn close(r: &mut Run) -> Result<()> {
    super::outcome::drowned_log(r);
    let s = &mut r.snap.sim;
    s.tick += 1;
    r.snap.meta.tick = s.tick;
    if s.tick % s.ticks_per_day == 0 {
        record(r)?;
    }
    Ok(())
}

/// How things stand (`Sim.census` and the rest of a line of the curve).
pub(crate) fn census(r: &Run) -> SimCurveItem {
    let s = &r.snap.sim;
    let h = &s.H;
    let count = |f: &dyn Fn(usize) -> bool| (0..h.n as usize).filter(|&p| f(p)).count() as i64;
    let away = |p: usize| h.mode.data[p] == M_ESCAPED;
    let (alive, infected) = (&h.alive.data, &h.infected.data);
    SimCurveItem {
        day: r.day(),
        tick: s.tick,
        living: count(&|p| alive[p] && !infected[p] && !away(p)),
        infected: count(&|p| alive[p] && infected[p] && !away(p)),
        dead: count(&|p| h.mode.data[p] == M_DEAD),
        escaped: count(&away),
        escaped_healthy: count(&|p| away(p) && alive[p] && !infected[p]),
        escaped_infected: count(&|p| away(p) && alive[p] && infected[p]),
        turned_outside: count(&|p| away(p) && !alive[p]),
        returned: s.evacuation.returned.0.len() as i64,
        outside_incidents: s.evacuation.incidents,
        zombies: s.Z.alive.data[..s.Z.n as usize].iter().filter(|&&a| a).count() as i64,
        groups: s.social.groups.0.len() as i64,
        enclaves: s.social.groups.0.iter().filter(|x| x.1.kind == "enclave").count() as i64,
        aware: count(&|p| alive[p] && h.aware.data[p] && !away(p)),
    }
}

fn record(r: &mut Run) -> Result<()> {
    let c = census(r);
    let ev = Ev::new("day").i("day", c.day).i("tick", c.tick).i("living", c.living).i("infected", c.infected);
    let ev = ev.i("dead", c.dead).i("escaped", c.escaped).i("escaped_healthy", c.escaped_healthy);
    let ev = ev.i("escaped_infected", c.escaped_infected).i("turned_outside", c.turned_outside);
    let ev = ev.i("returned", c.returned).i("outside_incidents", c.outside_incidents).i("zombies", c.zombies);
    r.log(ev.i("groups", c.groups).i("enclaves", c.enclaves).i("aware", c.aware));
    if know_on(r)? {
        let s = &r.snap.sim;
        let mut n = [0i64; 4];
        for p in (0..s.H.n as usize).filter(|&p| s.H.alive.data[p] && s.H.mode.data[p] != M_ESCAPED) {
            n[(s.know.level.data[p].max(0) as usize).min(3)] += 1;
        }
        r.log(Ev::new("understanding").raw("n", serde_json::json!(n).to_string()));
    }
    ending(r, &c)?;
    r.snap.sim.curve.push(c);
    Ok(())
}

/// Has either side run out? (Nobody infected left to turn, either, here or on the road out.)
fn ending(r: &mut Run, c: &SimCurveItem) -> Result<()> {
    let s = &r.snap.sim;
    if s.ended.is_some()
        || !s.evacuation.queue.is_empty()
        || c.infected > 0
        || c.day < 1
        || !r.cfg.b_opt("run.outbreak", true)?
        || super::origin::to_come(r)?
    {
        return Ok(());
    }
    let outcome = if c.living == 0 {
        "wiped_out"
    } else if c.zombies == 0 {
        "zombies_gone"
    } else {
        return Ok(());
    };
    r.snap.sim.ended = Some(SimEnded { outcome: outcome.into(), day: c.day });
    let ev = Ev::new("outcome").s("outcome", outcome).i("day", c.day);
    r.log(ev.i("living", c.living).i("escaped", c.escaped));
    Ok(())
}

/// Is there nothing left to run (`Sim.run`'s own two stops): nobody left on either side, or the
/// outcome is known and the run was told to stop there?
pub(crate) fn over(r: &Run) -> Result<bool> {
    let s = &r.snap.sim;
    if !s.evacuation.queue.is_empty() {
        return Ok(false);
    }
    if s.ended.is_some() && r.cfg.b_opt("run.stop_when_decided", false)? {
        return Ok(true);
    }
    let h = &s.H;
    let anyone = (0..h.n as usize).any(|p| h.alive.data[p] && h.mode.data[p] != M_ESCAPED);
    Ok(!anyone && !s.Z.alive.data[..s.Z.n as usize].iter().any(|&a| a))
}
