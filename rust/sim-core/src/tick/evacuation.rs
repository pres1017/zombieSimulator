//! Phase 3 C5.3: what happens to those who got out (`zombiesim/evacuation.py`, `Evacuation.step`).
//!
//! Someone who crossed the county line carrying a bite turns out there when their time comes.
//! On the road (`travel_hours`) they may bite those who left with them; a turning may end up in
//! the news as an incident on that route: it closes for a while, the other exits start
//! screening, and one party that left by it lately may be sent back. No bodies are made on the
//! map. The dice are the evacuation's own (`evacuation.rng`).

use super::{Ev, Run};
use crate::error::Result;
use crate::init::py::py_round;
use crate::rng::Generator;

const M_WALK: i8 = 1;
const M_ESCAPED: i8 = 3;
const A_STAY: i8 = 1;
const ADULT_AGE: i16 = 18;

#[derive(Default)]
pub(crate) struct Tally {
    pub turned_outside: u64,
    pub bitten_outside: u64,
    pub incidents: u64,
    pub returned: u64,
}

impl Tally {
    pub fn changes(&self) -> Vec<String> {
        [
            ("turned_outside", self.turned_outside),
            ("bitten_outside", self.bitten_outside),
            ("incidents", self.incidents),
            ("returned", self.returned),
        ]
        .iter()
        .filter(|x| x.1 > 0)
        .map(|(k, v)| format!("evacuation.{k}: {v}"))
        .collect()
    }
}

/// `heapq.heappop` for a queue kept by `walk::heappush`: the least item (the queue is a set of
/// distinct tuples, so which heap layout is left behind does not matter).
fn pop_due(q: &mut Vec<(i64, String, i64, i64)>, tick: i64) -> Option<(i64, String, i64, i64)> {
    let k = (0..q.len()).min_by(|&a, &b| q[a].cmp(&q[b]))?;
    if q[k].0 > tick {
        return None;
    }
    let item = q.remove(k);
    q.sort(); // (a sorted list is a heap)
    Some(item)
}

/// `Evacuation.ticks`
fn ticks(r: &Run, key: &str, default: f64) -> Result<i64> {
    let hours = r.cfg.f_opt(&format!("evacuation.{key}"), default)?;
    Ok((py_round(hours * 60.0 / r.snap.sim.dt_min, 0) as i64).max(1))
}

fn push(r: &mut Run, item: (i64, String, i64, i64)) {
    super::walk::heappush(&mut r.snap.sim.evacuation.queue, item);
}

pub(crate) fn step(r: &mut Run) -> Result<Tally> {
    let mut t = Tally::default();
    let tick = r.snap.sim.tick;
    if !r.snap.sim.evacuation.queue.iter().any(|q| q.0 <= tick) {
        return Ok(t);
    }
    let mut g = Generator::from_state(r.snap.sim.evacuation.rng.into());
    let res = due(r, &mut g, &mut t);
    r.snap.sim.evacuation.rng = g.state().into();
    res.map(|_| t)
}

fn due(r: &mut Run, g: &mut Generator, t: &mut Tally) -> Result<()> {
    let tick = r.snap.sim.tick;
    while let Some((_, kind, p, left)) = pop_due(&mut r.snap.sim.evacuation.queue, tick) {
        // someone who came back and left again has a newer departure: the old one is void
        let Some((at, name, party)) =
            r.snap.sim.evacuation.departures.0.iter().find(|(k, _)| *k == p).map(|x| x.1.clone())
        else {
            continue;
        };
        if at != left {
            continue;
        }
        match kind.as_str() {
            "report" => report(r, g, p, &name, t)?,
            "return" => send_back(r, &name, &party, left, t),
            _ => turned_outside(r, g, p, &name, &party, left, t)?,
        }
    }
    Ok(())
}

fn turned_outside(
    r: &mut Run,
    g: &mut Generator,
    p: i64,
    name: &str,
    party: &[i64],
    left: i64,
    t: &mut Tally,
) -> Result<()> {
    let tick = r.snap.sim.tick;
    let pu = p as usize;
    {
        let h = &mut r.snap.sim.H;
        if !(h.mode.data[pu] == M_ESCAPED && h.alive.data[pu] && h.infected.data[pu]) {
            return Ok(());
        }
        h.alive.data[pu] = false;
        h.death.data[pu] = super::outcome::D_TURNED;
        h.death_tick.data[pu] = tick as i32;
    }
    t.turned_outside += 1;
    let travelling = tick - left < ticks(r, "travel_hours", 3.0)?;
    let ev = Ev::new("turned_outside").i("a", p).s("exit", name).raw("travelling", travelling.to_string());
    r.log(ev.i("left", left));
    if !r.cfg.b_or("evacuation.consequences", true)? {
        return Ok(());
    }
    if travelling {
        let chance = r.cfg.f_opt("evacuation.companion_chance", 0.25)?;
        for &q in party {
            let qu = q as usize;
            let h = &r.snap.sim.H;
            if h.mode.data[qu] != M_ESCAPED || !h.alive.data[qu] || h.infected.data[qu] || g.random() >= chance {
                continue;
            }
            // (teeth in a car are teeth: the run's own odds say whether they carry it)
            if !super::encounter::carries(r, g, false)? {
                continue;
            }
            let c = |k: &str| r.cfg.f(&format!("infection.{k}"));
            let minutes = g
                .lognormal(c("timer_median_min")?.ln(), c("timer_sigma")?)?
                .clamp(c("timer_min_min")?, c("timer_max_min")?);
            let at = tick + (py_round(minutes / r.snap.sim.dt_min, 0) as i64).max(1);
            let h = &mut r.snap.sim.H;
            h.infected.data[qu] = true;
            h.bitten_tick.data[qu] = tick as i32;
            h.turn_tick.data[qu] = at as i32;
            r.log(Ev::new("bitten_outside").i("a", q).i("b", p).s("exit", name));
            push(r, (at, "turn".into(), q, left));
            t.bitten_outside += 1;
        }
    }
    if g.random() < r.cfg.f_opt("evacuation.incident_chance", 0.45)? {
        let at = tick + ticks(r, "report_hours", 6.0)?;
        push(r, (at, "report".into(), p, left));
    }
    Ok(())
}

/// `Evacuation._report`: the route closes, the others screen, and maybe a party is sent back.
fn report(r: &mut Run, g: &mut Generator, p: i64, name: &str, t: &mut Tally) -> Result<()> {
    let tick = r.snap.sim.tick;
    let stress = r.cfg.f_opt("evacuation.stress_per_incident", 0.045)?;
    let until = tick + ticks(r, "closure_hours", 12.0)?;
    let screen = tick + ticks(r, "screen_hours", 24.0)?;
    {
        let ev = &mut r.snap.sim.evacuation;
        ev.incidents += 1;
        ev.pressure = (ev.pressure + stress).min(1.0);
        match ev.closed.0.iter_mut().find(|(k, _)| k == name) {
            Some(x) => x.1 = until,
            None => ev.closed.0.push((name.to_string(), until)),
        }
        ev.screen_until = screen;
    }
    t.incidents += 1;
    let note = format!(
        "An evacuation center along {name} reports an outbreak. The route closes and other exits begin screening."
    );
    let e = Ev::new("route_incident").i("a", p).s("exit", name).i("until", until).i("screening", screen);
    r.log(e.s("note", &note));
    // one displaced travelling party an incident, at most: real evacuees, never copies
    if g.random() >= r.cfg.f_opt("evacuation.return_chance", 0.35)? {
        return Ok(());
    }
    let since = tick - 2 * r.snap.sim.ticks_per_day;
    let ev = &r.snap.sim.evacuation;
    let back = ev.departures.0.iter().rev().find(|(q, (at, route, party))| {
        route == name && *at >= since && !ev.returned.0.contains(q) && can_return(r, party, *at)
    });
    if let Some(&(q, (at, _, _))) = back.as_ref() {
        let (q, at) = (*q, *at);
        let when = tick + ticks(r, "return_hours", 4.0)?;
        push(r, (when, "return".into(), q, at));
    }
    Ok(())
}

/// `Evacuation._can_return`: all of them out, well, and out on the same trip, with a grown-up.
fn can_return(r: &Run, party: &[i64], left: i64) -> bool {
    let h = &r.snap.sim.H;
    let back = &r.snap.sim.evacuation.returned.0;
    party.iter().all(|&q| {
        let i = q as usize;
        h.mode.data[i] == M_ESCAPED
            && h.alive.data[i]
            && !h.infected.data[i]
            && !back.contains(&q)
            && i64::from(h.escaped_tick.data[i]) == left
    }) && leader_of(r, party).is_some()
}

fn leader_of(r: &Run, party: &[i64]) -> Option<usize> {
    let h = &r.snap.sim.H;
    party.iter().map(|&q| q as usize).find(|&i| !h.dependent.data[i] && h.age.data[i] >= ADULT_AGE)
}

/// `Evacuation._return`: the party is back at the line where its leader crossed it.
fn send_back(r: &mut Run, name: &str, party: &[i64], left: i64, t: &mut Tally) {
    if !can_return(r, party, left) {
        return;
    }
    let Some(lead) = leader_of(r, party) else { return };
    let tick = r.snap.sim.tick;
    let rest = tick + r.snap.sim.ticks_per_day;
    let (x, y) = (r.snap.sim.H.x.data[lead], r.snap.sim.H.y.data[lead]);
    for &q in party {
        let i = q as usize;
        let s = &mut r.snap.sim;
        let ev = &mut s.evacuation;
        match ev.rest_until.0.iter_mut().find(|(k, _)| *k == q) {
            Some(e) => e.1 = rest,
            None => ev.rest_until.0.push((q, rest)),
        }
        ev.returned.0.push(q);
        ev.returned.0.sort_unstable();
        let h = &mut s.H;
        h.mode.data[i] = M_WALK;
        h.escaped_tick.data[i] = -1;
        h.action.data[i] = A_STAY;
        h.action_tick.data[i] = tick as i32;
        h.target_b.data[i] = -1;
        h.moving.data[i] = false;
        h.aware.data[i] = true;
        h.decide_now.data[i] = true;
        h.asleep.data[i] = false;
        h.rode.data[i] = -1;
        h.x.data[i] = x;
        h.y.data[i] = y;
        s.actions.tow.data[i] = if h.dependent.data[i] { lead as i32 } else { -1 };
        s.actions.walked_out.0.retain(|&k| k != q);
        t.returned += 1;
        let (rx, ry) = (py_round(f64::from(x), 0) as i64, py_round(f64::from(y), 0) as i64);
        r.log(Ev::new("returned").i("a", q).s("exit", name).i("x", rx).i("y", ry));
    }
}
