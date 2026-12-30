//! Hunger strains a group, and can break it (`zombiesim/scarcity.py`).
//!
//! Once a day, for every enclave and band of four or more with its leader at home: rations (cut
//! sooner by careful leaders; a kind one eats last, one who rules by fear feeds their own
//! first), trust lost in the leader by the hungry, food stolen and somebody blamed for it,
//! mouths turned out by a hard leader with almost nothing left, and splits when the leader has
//! lost the room.

use super::decide::{self, World, A_GO_RURAL, A_SEEK_SAFE};
use super::outcome;
use super::rule::{self, alive_members, at, grp, grp_mut, place, sample, standing, Motion};
use super::social::{f1, food_days, kf, trust_now, Tally};
use super::undead::trust_adjust;
use super::walk::{left_out, FOR_GOOD};
use super::{Ev, Run};
use crate::error::Result;
use crate::rng::Generator;

pub(crate) fn on(r: &Run) -> bool {
    r.cfg.b_opt("scarcity.enabled", false).unwrap_or(false)
}

/// `Scarcity.daily`
pub(crate) fn daily(r: &mut Run, w: &mut World, g: &mut Generator, t: &mut Tally) -> Result<()> {
    if !on(r) {
        return Ok(());
    }
    let ids: Vec<i64> = r.snap.sim.social.groups.0.iter().map(|x| x.0).collect();
    for gid in ids {
        if grp(r, w, gid).is_some_and(|x| x.kind == "enclave" || x.kind == "band") {
            group_day(r, w, g, gid, t)?;
        }
    }
    Ok(())
}

/// A group at home, today.
struct Home {
    gid: i64,
    l: usize,
    b: i64,
    here: Vec<usize>,
    /// 14 and over, able, not the leader
    adults: Vec<usize>,
    days: f64,
}

fn group_day(r: &mut Run, w: &mut World, g: &mut Generator, gid: i64, t: &mut Tally) -> Result<()> {
    let gr = grp(r, w, gid).unwrap();
    let l = gr.leader as usize;
    let members = alive_members(r, gr);
    let b = place(r, gr);
    if members.len() < 4 || b < 0 || gr.away_leader >= 0 {
        return Ok(()); // (a leader out with a party: the food is shared as they left it)
    }
    let here: Vec<usize> = members.iter().copied().filter(|&m| at(r, m, b)).collect();
    if here.len() < 4 || !here.contains(&l) {
        return Ok(());
    }
    let days = food_days(r, &members, b);
    let h = &r.snap.sim.H;
    let adults = here.iter().copied().filter(|&m| m != l && !h.dependent.data[m] && h.age.data[m] >= 14).collect();
    let a = Home { gid, l, b, here, adults, days };
    let level = rations(r, w, &a)?;
    strain(r, w, &a)?;
    if level < 1.0 || days < kf(r, "scarcity.theft_below_days")? {
        theft(r, w, g, &a, t)?;
    }
    if grp(r, w, gid).is_none() || mouths(r, w, g, &a, t)? {
        return Ok(());
    }
    split(r, w, g, &a, level, t)
}

/// `Scarcity._rations`: the share of a meal each takes from the stores.
fn rations(r: &mut Run, w: &World, a: &Home) -> Result<f64> {
    let h = &r.snap.sim.H;
    let start =
        kf(r, "scarcity.ration_start_days")? + kf(r, "scarcity.ration_per_leadership")? * f1(&h.leadership, a.l);
    let old = grp(r, w, a.gid).unwrap().ration;
    let mut level = match a.days {
        d if d >= start => 1.0,
        d if d >= start / 2.0 => 0.75,
        _ => 0.5,
    };
    if level > old && a.days < start * 1.3 {
        level = old; // not loosened again on the first good day
    }
    let eats_last = level < 1.0 && f1(&h.compassion, a.l) >= kf(r, "scarcity.eats_last_compassion")?;
    {
        let gr = grp_mut(r, w, a.gid);
        gr.ration = level;
        gr.eats_last = eats_last;
    }
    if level != old {
        let mut ev =
            Ev::new("rations").i("g", a.gid).i("a", a.l as i64).i("bld", a.b).f("level", level).f("food_days", a.days);
        if eats_last {
            ev = ev.raw("eats_last", "true".into());
        }
        r.log(ev.i("n", a.here.len() as i64));
    }
    let fear = rule::style(r, w.gix[&a.gid]) == "fear";
    let s = &mut r.snap.sim;
    for &m in &a.here {
        // rule by fear: the leader's own don't go short
        let own = fear && !eats_last && s.H.hh.data[m] == s.H.hh.data[a.l];
        let last = eats_last && m == a.l;
        s.scarcity.ration.data[m] = (if own { 1.0 } else { level } * if last { 0.5 } else { 1.0 }) as f32;
        s.scarcity.ration_g.data[m] = a.gid as i32;
        s.scarcity.ration_b.data[m] = a.b as i32;
    }
    Ok(level)
}

/// `Scarcity._strain`: the hungry lose trust in the leader; less when the leader goes hungry
/// too.
fn strain(r: &mut Run, w: &World, a: &Home) -> Result<()> {
    let tick = r.snap.sim.tick;
    let week = 5 * r.snap.sim.ticks_per_day;
    let l = a.l;
    let hl = f1(&r.snap.sim.H.hunger, l);
    let eats_last = grp(r, w, a.gid).unwrap().eats_last;
    let council = rule::style(r, w.gix[&a.gid]) == "council";
    let (thanks, per_day) = (kf(r, "scarcity.eats_last_trust")?, kf(r, "scarcity.strain_trust_per_day")?);
    for &m in &a.adults {
        if eats_last && tick - i64::from(r.snap.sim.scarcity.fed_note.data[m]) > week {
            r.snap.sim.scarcity.fed_note.data[m] = tick as i32;
            trust_adjust(r, m as i64, l as i64, thanks, "goes hungry so we can eat")?;
        }
        let h = f1(&r.snap.sim.H.hunger, m);
        if h < 0.75 {
            continue;
        }
        let (k, why) = if hl < 0.25 && h >= 1.0 && !eats_last {
            (2.5, "the leader eats while we go hungry")
        } else if hl >= 0.6 * h || eats_last {
            (0.35, "hungry, and so is the leader")
        } else if council {
            (0.5, "hungry, though we share alike")
        } else {
            (1.0, "hungry under their rule")
        };
        let d = per_day * h.min(3.0) * k * (1.3 - f1(&r.snap.sim.H.compassion, m) / 15.0).max(0.2);
        trust_adjust(r, m as i64, l as i64, -d, why)?;
    }
    Ok(())
}

/// `Scarcity._theft`: some help themselves; food goes missing, and the leader blames someone.
fn theft(r: &mut Run, w: &mut World, g: &mut Generator, a: &Home, t: &mut Tally) -> Result<()> {
    let bu = a.b as usize;
    let store = |r: &Run| f64::from(r.snap.sim.world.b.food.data[bu]);
    if store(r) < 1.0 || a.adults.is_empty() {
        return Ok(());
    }
    let tick = r.snap.sim.tick;
    let until = tick + (kf(r, "scarcity.hoard_days")? * r.snap.sim.ticks_per_day as f64) as i64;
    let base = kf(r, "scarcity.theft_base")?;
    let mut took: Vec<(usize, f64)> = vec![];
    for &m in &a.adults {
        if took.len() >= 2 || store(r) < 1.0 {
            break;
        }
        let h = &r.snap.sim.H;
        let child = a.here.iter().copied().find(|&k| h.age.data[k] < 13 && h.hh.data[k] == h.hh.data[m]);
        let temper =
            0.5 + (10.0 - f1(&h.compassion, m)) / 10.0 + f1(&h.independence, m) / 20.0 + f1(&h.violence, m) / 20.0;
        let p = base * (1.0 + f1(&h.hunger, m).min(3.0)) * temper * if child.is_some() { 2.0 } else { 1.0 };
        if g.random() >= p {
            continue;
        }
        let amt = (store(r) * 0.5).min(g.uniform(1.5, 4.0)?);
        let to = child.unwrap_or(m);
        let s = &mut r.snap.sim;
        s.world.b.food.data[bu] = (f64::from(s.world.b.food.data[bu]) - amt) as f32;
        s.H.food.data[to] = (f64::from(s.H.food.data[to]) + amt) as f32;
        s.scarcity.hoard_until.data[m] = until as i32;
        s.scarcity.hoard_until.data[to] = until as i32;
        took.push((m, amt));
        t.thefts += 1;
        let mut ev = Ev::new("stole_food")
            .i("a", m as i64)
            .i("g", a.gid)
            .i("bld", a.b)
            .f("food", amt)
            .s("why", if child.is_some() { "for their child" } else { "hoarding" });
        if let Some(c) = child {
            ev = ev.i("b", c as i64);
        }
        r.log(ev);
    }
    if took.is_empty() {
        return Ok(());
    }
    let total: f64 = took.iter().map(|x| x.1).sum();
    if g.random() >= (total / 2.0).min(1.0) * kf(r, "scarcity.notice_prob")? {
        return Ok(());
    }
    // the thief, or else whoever has the fewest friends
    let thief = decide::first_max(&took);
    let l = a.l;
    let sharp = kf(r, "scarcity.blame_right_base")? + 0.04 * (f1(&r.snap.sim.H.leadership, l) - 4.0).max(0.0);
    let mut blamed = thief;
    if g.random() >= sharp {
        let hh = &r.snap.sim.H.hh.data;
        let others: Vec<usize> = a.adults.iter().copied().filter(|&m| m != thief && hh[m] != hh[l]).collect();
        if !others.is_empty() {
            let some = sample(g, &others, 12)?;
            let judges = sample(g, &a.here, 16)?;
            let mut st = vec![];
            for m in some {
                st.push((m, -standing(r, m, &judges)?));
            }
            blamed = decide::first_max(&st);
        }
    }
    let right = blamed == thief;
    let council = rule::style(r, w.gix[&a.gid]) == "council";
    let kind = f1(&r.snap.sim.H.compassion, l);
    let own = r.snap.sim.H.hh.data[blamed] == r.snap.sim.H.hh.data[l];
    let mut cast =
        !council && !own && kind < kf(r, "scarcity.harsh_compassion")? && g.random() < 0.5 + (5.0 - kind) / 10.0;
    let mut ev = Ev::new("food_missing")
        .i("g", a.gid)
        .i("a", l as i64)
        .i("b", blamed as i64)
        .i("bld", a.b)
        .f("food", total)
        .raw("right", right.to_string())
        .i("thief", thief as i64);
    if cast {
        ev = ev.raw("cast_out", "true".into());
    }
    r.log(ev);
    for &o in &a.here {
        if o == blamed || o == l || r.snap.sim.H.dependent.data[o] {
            continue;
        }
        // they believe it if they trust the leader more than the accused
        if trust_now(r, o, l)? - trust_now(r, o, blamed)? > -1.0 {
            trust_adjust(r, o as i64, blamed as i64, -1.2, "took food")?;
        }
    }
    if !right {
        trust_adjust(r, blamed as i64, l as i64, -2.5, "blamed me for the food")?;
    }
    if council && !own {
        let m = Motion { what: "cast_out", about: blamed as i64, target: -1 };
        cast = rule::vote(r, w, g, a.gid, m, |r, m| {
            let h = &r.snap.sim.H;
            if h.hh.data[m] == h.hh.data[blamed] {
                0.0
            } else {
                (10.0 - f1(&h.compassion, m)) / 12.0 + 0.1 * f1(&h.hunger, m).min(3.0)
            }
        })?;
    }
    if cast {
        cast_out(r, w, g, a.gid, l, a.b, &[blamed], "the food")?;
        t.cast_out += 1;
    }
    Ok(())
}

/// `Scarcity._mouths`: a hard leader with almost nothing left turns out those the group values
/// least.
fn mouths(r: &mut Run, w: &mut World, g: &mut Generator, a: &Home, t: &mut Tally) -> Result<bool> {
    let tick = r.snap.sim.tick;
    let l = a.l;
    let council = rule::style(r, w.gix[&a.gid]) == "council";
    let kind = f1(&r.snap.sim.H.compassion, l) >= kf(r, "scarcity.harsh_compassion")?;
    let last = grp(r, w, a.gid).unwrap().turn_out_tick;
    if a.days >= kf(r, "scarcity.turn_out_days")?
        || a.here.len() < 6
        || (kind && !council)
        || tick - last < 4 * r.snap.sim.ticks_per_day
    {
        return Ok(false);
    }
    let mut cand = vec![];
    for &m in &a.adults {
        // (someone cast out over the food a moment ago has gone already)
        let gone = i64::from(r.snap.sim.H.group.data[m]) != a.gid;
        let tr = trust_now(r, l, m)?;
        let h = &r.snap.sim.H;
        if !gone && h.hh.data[m] != h.hh.data[l] && tr < 6.0 {
            let skill =
                [&h.farming, &h.medical, &h.mechanic, &h.firearm].iter().map(|x| f1(x, m)).fold(0.0f64, f64::max);
            cand.push((m, tr + 0.3 * skill));
        }
    }
    if cand.is_empty() {
        return Ok(false);
    }
    grp_mut(r, w, a.gid).turn_out_tick = tick;
    cand.sort_by(|x, y| x.1.partial_cmp(&y.1).unwrap());
    let worst: Vec<usize> = cand.iter().take(2).map(|x| x.0).collect();
    if council {
        let out: Vec<i32> = worst.iter().map(|&m| r.snap.sim.H.hh.data[m]).collect();
        let m = Motion { what: "turn_out", about: worst[0] as i64, target: -1 };
        let ok = rule::vote(r, w, g, a.gid, m, |r, m| {
            let h = &r.snap.sim.H;
            if out.contains(&h.hh.data[m]) {
                0.0
            } else {
                (10.0 - f1(&h.compassion, m)) / 14.0 + 0.1 * f1(&h.hunger, m).min(3.0)
            }
        })?;
        if !ok {
            return Ok(false);
        }
    }
    let gone = cast_out(r, w, g, a.gid, l, a.b, &worst, "mouths")?;
    t.turned_out += gone.len() as u64;
    for &o in &a.adults {
        if !gone.contains(&o) && f1(&r.snap.sim.H.compassion, o) >= 6.0 {
            trust_adjust(r, o as i64, l as i64, -1.0, "turned people out")?;
        }
    }
    Ok(true)
}

/// Is the gate at `b` shut to `p` for now?
pub(crate) fn barred_from(r: &Run, p: usize, b: i64) -> bool {
    let d = &r.snap.sim.scarcity.barred.0;
    let until = d.iter().find(|x| x.0 == p as i64).and_then(|x| x.1 .0.iter().find(|x| x.0 == b)).map(|x| x.1);
    until.is_some_and(|t| t > r.snap.sim.tick)
}

/// The gate stays shut to `people` for `days`, and they know better than to ask.
fn bar(r: &mut Run, w: &mut World, people: &[usize], b: i64, days: f64) {
    let until = r.snap.sim.tick + (days * r.snap.sim.ticks_per_day as f64) as i64;
    for &m in people {
        let barred = &mut r.snap.sim.scarcity.barred.0;
        let at = match barred.iter().position(|x| x.0 == m as i64) {
            Some(k) => k,
            None => {
                barred.push((m as i64, crate::state::codec::Dict(vec![])));
                barred.len() - 1
            }
        };
        let d = &mut barred[at].1 .0;
        match d.iter_mut().find(|x| x.0 == b) {
            Some(x) => x.1 = until,
            None => d.push((b, until)),
        }
        w.shut(r, m as i64, b, FOR_GOOD);
    }
}

/// `Scarcity._cast_out`: `people` and their families in the group leave, and aren't let back in.
#[allow(clippy::too_many_arguments)]
pub(crate) fn cast_out(
    r: &mut Run,
    w: &mut World,
    g: &mut Generator,
    gid: i64,
    l: usize,
    b: i64,
    people: &[usize],
    why: &str,
) -> Result<Vec<usize>> {
    let hh = &r.snap.sim.H.hh.data;
    let hhs: Vec<i32> = people.iter().map(|&p| hh[p]).collect();
    // (a family member away on an errand hears of it when they come back to a shut gate)
    let gone: Vec<usize> =
        alive_members(r, grp(r, w, gid).unwrap()).into_iter().filter(|&m| hhs.contains(&hh[m]) && m != l).collect();
    if gone.is_empty() {
        return Ok(gone);
    }
    let mut ev = Ev::new("cast_out").i("a", people[0] as i64).i("b", l as i64).i("g", gid).i("bld", b).s("why", why);
    if gone.len() > 1 {
        ev = ev.raw("people", format!("{gone:?}"));
    }
    r.log(ev);
    bar(r, w, &gone, b, kf(r, "scarcity.barred_cast_out_days")?);
    let said = if why == "the food" { "threw them out" } else { "turned them out to save food" };
    for &m in &gone {
        decide::leave_group(r, w, m, true, "")?;
        left_out(r, m, l, said);
        trust_adjust(r, m as i64, l as i64, -3.0, "threw us out")?;
    }
    let here: Vec<usize> = gone.iter().copied().filter(|&m| at(r, m, b)).collect();
    if !here.is_empty() {
        if here.len() > 1 {
            decide::form_group_x(r, w, "band", people[0], &here, -1, "", "cast out together")?;
        }
        go(r, w, g, people[0], &here, b)?;
    }
    Ok(gone)
}

/// `Scarcity._go`: out of the building together, for somewhere they know, or the farms, or the
/// nearest roof; with nowhere to go, out of the gate all the same.
fn go(r: &mut Run, w: &mut World, g: &mut Generator, lead: usize, people: &[usize], b: i64) -> Result<()> {
    let (sp, _) = decide::best_safe_place(r, w, lead);
    let mut to = (sp, A_SEEK_SAFE);
    if to.0 < 0 || i64::from(to.0) == b {
        to = (decide::rural_target(r, w, g, lead)?, A_GO_RURAL);
    }
    if to.0 < 0 || i64::from(to.0) == b {
        to = (decide::nearest_shelter(r, w, lead, false)?, A_SEEK_SAFE);
    }
    if to.0 >= 0 && i64::from(to.0) != b {
        let mut dt = decide::Tally::default();
        decide::start(r, w, g, lead, to.1, to.0, &mut dt)?;
    }
    for &m in people {
        // (dead at the door, or away with the leader: nothing more to do)
        if at(r, m, b) && r.snap.sim.H.mobile.data[m] {
            super::walk::left_outside(r, g, m, b as i32)?;
            // (those who are a group of their own by now, `parting`, are led by one of them)
            let group = &r.snap.sim.H.group.data;
            if m != lead && r.snap.sim.H.alive.data[lead] && group[m] == group[lead] {
                decide::lead(r, w, lead, m);
            }
        }
        r.snap.sim.H.decide_now.data[m] = true;
    }
    Ok(())
}

/// `Scarcity._split`: when the leader has lost the room, the member most trusted instead leaves
/// with everyone who trusts them more, and their families.
fn split(r: &mut Run, w: &mut World, g: &mut Generator, a: &Home, level: f64, t: &mut Tally) -> Result<()> {
    let tick = r.snap.sim.tick;
    let l = a.l;
    let mine = |r: &Run, m: usize| i64::from(r.snap.sim.H.group.data[m]) == a.gid && at(r, m, a.b);
    let here: Vec<usize> = a.here.iter().copied().filter(|&m| mine(r, m)).collect();
    let gap = kf(r, "scarcity.split_gap_days")? as i64 * r.snap.sim.ticks_per_day;
    if here.len() < kf(r, "scarcity.split_min_size")? as usize || tick - grp(r, w, a.gid).unwrap().split_tick < gap {
        return Ok(());
    }
    let adults: Vec<usize> =
        a.adults.iter().copied().filter(|&m| mine(r, m) && r.snap.sim.H.age.data[m] >= 16).collect();
    if adults.len() < 5 {
        return Ok(());
    }
    let support = standing(r, l, &adults)?;
    let hunger = adults.iter().map(|&m| f1(&r.snap.sim.H.hunger, m).min(3.0)).sum::<f64>() / adults.len() as f64;
    let strain = (1.0 - level) * 2.0 + (5.0 - support).max(0.0) / 3.0 + hunger / 3.0;
    if strain < 0.5 {
        return Ok(());
    }
    let judges = sample(g, &adults, 20)?;
    let mut rivals = vec![];
    for &m in &adults {
        if r.snap.sim.H.hh.data[m] != r.snap.sim.H.hh.data[l] && trust_now(r, m, l)? < 4.5 {
            let st = standing(r, m, &judges)?;
            let h = &r.snap.sim.H;
            rivals.push((m, st + 0.4 * f1(&h.leadership, m) + 0.2 * f1(&h.nerve, m)));
        }
    }
    if rivals.is_empty() {
        return Ok(());
    }
    let rv = decide::first_max(&rivals);
    let (mut core, mut trust) = (vec![], 0.0);
    for &m in &adults {
        let tl = trust_now(r, m, l)?;
        if m != rv && r.snap.sim.H.hh.data[m] != r.snap.sim.H.hh.data[l] && trust_now(r, m, rv)? > tl + 0.5 {
            core.push(m);
            trust += tl;
        }
    }
    if core.len() < 2 {
        return Ok(());
    }
    let hh = &r.snap.sim.H.hh.data;
    let hhs: Vec<i32> = core.iter().chain([&rv]).map(|&m| hh[m]).collect();
    let faction: Vec<usize> = here.iter().copied().filter(|&m| hhs.contains(&hh[m]) && m != l).collect();
    if faction.len() as f64 > 0.7 * here.len() as f64 {
        return Ok(());
    }
    let council = rule::style(r, w.gix[&a.gid]) == "council";
    let k = if council { kf(r, "rule.council_split_factor")? } else { 1.0 };
    if g.random() >= kf(r, "scarcity.split_prob")? * strain * k {
        return Ok(());
    }
    t.splits += 1;
    do_split(r, w, g, a.gid, l, rv, a.b, &here, &faction, a.days, trust / core.len() as f64, "")
}

/// `Scarcity.do_split`: `rv` walks out of `l`'s group with `faction`, taking a share of the food
/// (or fighting over it).
#[allow(clippy::too_many_arguments)]
pub(crate) fn do_split(
    r: &mut Run,
    w: &mut World,
    g: &mut Generator,
    gid: i64,
    l: usize,
    rv: usize,
    b: i64,
    here: &[usize],
    faction: &[usize],
    days: f64,
    trust: f64,
    why: &str,
) -> Result<()> {
    grp_mut(r, w, gid).split_tick = r.snap.sim.tick;
    let store = f64::from(r.snap.sim.world.b.food.data[b as usize]);
    let mut share = store * faction.len() as f64 / here.len() as f64;
    let v = &r.snap.sim.H.violence;
    let fought = (f1(v, l) >= 6.0 || f1(v, rv) >= 6.0) && g.random() < 0.5;
    if fought {
        share *= 0.5;
        for p in [l, rv] {
            let amount = g.uniform(0.5, 2.0)?;
            outcome::hurt(r, g, p, amount, None, 0.0)?;
        }
        trust_adjust(r, l as i64, rv as i64, -2.0, "fought over the food")?;
        trust_adjust(r, rv as i64, l as i64, -2.0, "fought over the food")?;
    }
    // each takes what they can carry of it (what won't fit stays on the shelf)
    let (each, mut taken) = (share / faction.len() as f64, 0.0);
    for &m in faction {
        let kg = (decide::carry_kg(r, m)? - decide::load_kg(r, m)?).max(0.0);
        let get = each.min(kg / r.cfg.f("humans.carry.food_kg")?);
        let f = &mut r.snap.sim.H.food.data[m];
        *f = (f64::from(*f) + get) as f32;
        taken += get;
    }
    r.snap.sim.world.b.food.data[b as usize] = (store - taken).max(0.0) as f32;
    let g2 = decide::form_group_x(r, w, "band", rv, faction, -1, "", "split")?;
    let mut ev = Ev::new("split")
        .i("g", gid)
        .i("g2", g2)
        .i("a", rv as i64)
        .i("b", l as i64)
        .i("bld", b)
        .raw("members", format!("{faction:?}"))
        .i("n", faction.len() as i64)
        .i("left", (here.len() - faction.len()) as i64)
        .f("food", taken);
    if fought {
        ev = ev.raw("fought", "true".into());
    }
    ev = ev.f("food_days", days).f("trust", trust);
    if !why.is_empty() {
        ev = ev.s("why", why);
    }
    r.log(ev);
    for &m in faction {
        if !r.snap.sim.H.dependent.data[m] && r.snap.sim.H.age.data[m] >= 14 {
            trust_adjust(r, m as i64, l as i64, -0.8, "split from them")?;
        }
    }
    trust_adjust(r, l as i64, rv as i64, -2.0, "split the group")?;
    bar(r, w, faction, b, kf(r, "scarcity.barred_split_days")?);
    go(r, w, g, rv, faction, b)
}
