//! Enclaves (`Social.daily`): people who have settled in a building that can be held, under a
//! leader with a gate policy; once a day, what the leader decides.
//!
//! Leaders plan on what they could know: a crowd of the dead within sight of the walls
//! (`decide::SEE_M`), places their people have heard of and what such places usually hold, never
//! what is on a shelf across the county. A leader who isn't home makes no plans, and one who
//! isn't fit to go sends the best of the others out in their place.

use std::collections::{BTreeMap, BTreeSet};

use super::decide::{self, ftf, Errand, World, A_ISOLATE, A_RAID};
use super::errands::count;
use super::raids::{street_dead, PATCH_M};
use super::rule::{self, alive_members, at, grp, grp_mut, Motion};
use super::scarcity;
use super::social::{f1, food_days, kf, trust_now, Tally};
use super::undead::{trust_adjust, Z_PRESS};
use super::{surplus, Ev, Run};
use crate::error::Result;
use crate::init::py::py_round;
use crate::rng::Generator;
use crate::state::generated::SocialSafePlacesVal;

const J_DEPUTY: i8 = 5;
/// as far as anyone goes to trade, m
const FAR_TO_TRADE: f64 = 25_000.0;
/// days before a place someone found bare is thought of again
pub(crate) const BARE_DAYS: i64 = 14;
/// what a raid needs to expect to find, person-days
const WORTH_RAIDING: f64 = 150.0;
/// what anyone supposes an enclave has put by, person-days
const ENCLAVE_STORES: f64 = 300.0;

/// `Social.daily`
pub(crate) fn daily(r: &mut Run, g: &mut Generator, t: &mut Tally) -> Result<()> {
    r.ensure_b_tree();
    let mut w = World::new(r)?;
    form(r, &mut w, t)?;
    rule::daily(r, &mut w, g, t)?;
    scarcity::daily(r, &mut w, g, t)?;
    let ids: Vec<i64> = r.snap.sim.social.groups.0.iter().filter(|(_, x)| x.kind == "enclave").map(|x| x.0).collect();
    for gid in ids {
        if w.gix.contains_key(&gid) {
            policy(r, &mut w, g, gid, t)?;
        }
    }
    dissent(r, &mut w, g, t)?;
    w.save_shun(r);
    super::perceive::recount_occupancy(r);
    Ok(())
}

// ------------------------------------------------------------------ forming

/// `Social._form_enclaves`
fn form(r: &mut Run, w: &mut World, t: &mut Tally) -> Result<()> {
    if r.snap.sim.recovery.on_tick >= 0 {
        return Ok(()); // the trucks are back: nobody digs in any more
    }
    let settle = kf(r, "social.enclave_settle_days")?;
    if decide::days_elapsed(r) < settle {
        return Ok(());
    }
    let min_size = kf(r, "social.enclave_min_size")?;
    let min_hh = kf(r, "social.enclave_min_households")? as usize;
    let min_food = kf(r, "social.enclave_min_food_days")?;
    let mut by_b: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
    {
        let h = &r.snap.sim.H;
        for p in 0..h.n as usize {
            // (someone bitten and hiding it is taken for one of them)
            let bitten = h.infected.data[p] && h.knows_bitten.data[p] && !r.snap.sim.actions.concealed.data[p];
            let inside = h.mode.data[p] == super::encounter::M_INSIDE && h.b.data[p] >= 0;
            if h.alive.data[p] && h.aware.data[p] && inside && !bitten {
                by_b.entry(h.b.data[p]).or_default().push(p);
            }
        }
    }
    for (b, mut ppl) in by_b {
        let bu = b as usize;
        if (ppl.len() as f64) < min_size
            || w.safe_places.contains_key(&i64::from(b))
            || r.snap.sim.b_breached.data[bu]
            || !r.snap.sim.social._enclave_types.0.contains(&i64::from(r.snap.sim.world.b.r#type.data[bu]))
        {
            continue;
        }
        // an enclave most of whose people are here now has moved here; a party out on a raid, or
        // people whose enclave is somewhere else, are passing through
        let mut heads: BTreeMap<i64, usize> = BTreeMap::new();
        for &p in &ppl {
            *heads.entry(i64::from(r.snap.sim.H.group.data[p])).or_default() += 1;
        }
        let moved = heads.iter().find_map(|(&gid, &n)| {
            grp(r, w, gid).filter(|x| x.kind == "enclave" && 2 * n > alive_members(r, x).len()).map(|x| x.gid)
        });
        ppl.retain(|&p| {
            let gid = i64::from(r.snap.sim.H.group.data[p]);
            Some(gid) == moved || !grp(r, w, gid).is_some_and(|x| x.kind == "enclave" || x.kind == "raid")
        });
        let h = &r.snap.sim.H;
        let hhs: BTreeSet<i32> = ppl.iter().map(|&p| h.hh.data[p]).collect();
        let since = settle * r.snap.sim.ticks_per_day as f64 * 0.3;
        let away = ppl.iter().filter(|&&p| h.home.data[p] != b).count() as f64;
        let settled =
            ppl.iter().filter(|&&p| (r.snap.sim.tick - i64::from(h.action_tick.data[p])) as f64 > since).count();
        // people sheltering together, not an apartment block of neighbors; most of them here a
        // while; and enough food to make staying a plan rather than a wait
        if (ppl.len() as f64) < min_size
            || hhs.len() < min_hh
            || away < min_size * 0.6
            || (settled as f64) < ppl.len() as f64 * 0.5
            || (moved.is_none() && food_days(r, &ppl, i64::from(b)) < min_food)
        {
            continue;
        }
        let gid = match moved {
            Some(gid) => {
                let old = grp(r, w, gid).unwrap().base_b;
                r.snap.sim.social.safe_places.0.retain(|(k, _)| *k != old);
                w.safe_places.remove(&old);
                let name = super::emit::building_label(r, i64::from(b));
                let gr = grp_mut(r, w, gid);
                gr.base_b = i64::from(b);
                gr.name = name;
                gid
            }
            None => {
                let mut cand: Vec<(usize, f64)> = ppl
                    .iter()
                    .filter(|&&p| !h.dependent.data[p])
                    .map(|&p| {
                        let sc = f1(&h.leadership, p)
                            + 0.5 * f1(&h.nerve, p)
                            + if h.job.data[p] == J_DEPUTY { 2.0 } else { 0.0 }
                            + if h.home.data[p] == b { 2.0 } else { 0.0 };
                        (p, sc - decide::youth(h.age.data[p]))
                    })
                    .collect();
                if cand.is_empty() {
                    continue; // children and the bedridden: nobody to lead them
                }
                decide::first_in_line(h, &mut cand);
                let l = decide::first_max(&cand);
                let name = super::emit::building_label(r, i64::from(b));
                let gid = decide::form_group_x(r, w, "enclave", l, &[], i64::from(b), &name, "")?;
                let h = &r.snap.sim.H;
                let gate = if f1(&h.compassion, l) < 6.0 { 6.0 } else { 0.0 };
                // broadcasting takes a transmitter and a leader who wants people (or their skills)
                let set = r.snap.sim.world.b.radio.data[bu] >= 2 || h.radio.data[l] == 2;
                let broadcast = set && (f1(&h.sociability, l) >= 5.5 || gate > 0.0);
                let gr = grp_mut(r, w, gid);
                gr.gate_skill = gate;
                gr.broadcast = broadcast;
                gid
            }
        };
        for &p in &ppl {
            if i64::from(r.snap.sim.H.group.data[p]) != gid {
                decide::join_group(r, w, gid, p)?;
            }
        }
        let gr = grp(r, w, gid).unwrap();
        let (gate, leader, size) = (gr.gate_skill, gr.leader, gr.members.len());
        let sp = &mut r.snap.sim.social.safe_places.0;
        sp.push((i64::from(b), SocialSafePlacesVal { gid, gate }));
        w.safe_places.insert(i64::from(b), gate);
        t.enclaves += 1;
        r.log(
            Ev::new("enclave").i("g", gid).i("a", leader).i("bld", i64::from(b)).i("size", size as i64).f("gate", gate),
        );
    }
    Ok(())
}

// ------------------------------------------------------------------ policy

/// `Social._enclave_policy`
fn policy(r: &mut Run, w: &mut World, g: &mut Generator, gid: i64, t: &mut Tally) -> Result<()> {
    let tick = r.snap.sim.tick;
    let tpd = r.snap.sim.ticks_per_day;
    let gr = grp(r, w, gid).unwrap();
    let members = alive_members(r, gr);
    if members.is_empty() {
        decide::dissolve(r, w, gid);
        return Ok(());
    }
    let (l, b) = (gr.leader as usize, gr.base_b);
    if !at(r, l, b) || gr.away_leader >= 0 {
        return Ok(()); // nobody to decide anything: whoever minds the place keeps things as they are
    }
    let here: Vec<usize> = members.iter().copied().filter(|&m| at(r, m, b)).collect();
    let days = food_days(r, &members, b);
    // leaders who know what noise does impose discipline
    if r.snap.sim.H.knows_sound_rule.data[l] && !gr.quiet {
        let no_engines = f1(&r.snap.sim.H.nerve, l) < 8.0;
        let gr = grp_mut(r, w, gid);
        gr.quiet = true;
        gr.no_engines = no_engines;
        r.log(
            Ev::new("rules")
                .i("g", gid)
                .i("a", l as i64)
                .raw("quiet", "true".into())
                .raw("no_engines", no_engines.to_string()),
        );
    }
    // the gate tightens as food per head drops (with some give either side, and no loosening
    // within a few days of tightening: a raid's haul or a week's eating shouldn't flip the rule)
    let gr = grp(r, w, gid).unwrap();
    let old = gr.gate_skill;
    if days < 120.0 && f1(&r.snap.sim.H.compassion, l) < 7.5 {
        let new = if days < 35.0 || rule::style(r, w.gix[&gid]) == "fear" {
            7.0 // (rule by fear: nobody gets in who isn't useful)
        } else if days > 55.0 || old < 6.0 {
            6.0
        } else {
            old
        };
        let recent = tick - gr.gate_tick.unwrap_or(-1_000_000_000) < 4 * tpd;
        if new != old && !(new < old && recent) {
            let gr = grp_mut(r, w, gid);
            gr.gate_skill = new;
            gr.gate_tick = Some(tick);
            r.log(Ev::new("gate_policy").i("g", gid).i("a", l as i64).f("skill", new));
        }
    }
    let gate = grp(r, w, gid).unwrap().gate_skill;
    if let Some(sp) = r.snap.sim.social.safe_places.0.iter_mut().find(|x| x.0 == b && x.1.gid == gid) {
        sp.1.gate = gate;
        w.safe_places.insert(b, gate);
    }
    let day = r.day();
    let h = &r.snap.sim.H;
    // running short: a leader who'd rather not fight sends someone to trade with another first
    if days < r.cfg.f_opt("social.trade_food_days_threshold", 30.0)?
        && members.len() >= 6
        && day >= 8
        && tick >= grp(r, w, gid).unwrap().next_trade_tick.unwrap_or(0)
        && (f1(&h.violence, l) < 6.0 || f1(&h.compassion, l) >= 6.0)
        && plan_trade(r, w, g, gid, &here, days)?
    {
        t.trades += 1;
        return Ok(());
    }
    // strong enough, and the dead are close: go out and clear them
    if plan_clearing(r, w, g, gid, &here, days, day)? {
        t.clearings += 1;
        return Ok(());
    }
    // raid when food will run out and someone knows where there is more
    let gr = grp(r, w, gid).unwrap();
    if days < kf(r, "social.raid_food_days_threshold")?
        && gr.raids < 6
        && members.len() >= 8
        && day >= 10
        && tick >= gr.next_raid_tick
        && plan_raid(r, w, g, gid, &here, days)?
    {
        t.raids += 1;
    }
    Ok(())
}

/// Fit for work outside the walls (`Intents._able`): grown, well, and not already out.
pub(crate) fn able(r: &Run, p: usize) -> bool {
    let s = &r.snap.sim;
    let h = &s.H;
    !h.dependent.data[p]
        && (16..=70).contains(&h.age.data[p])
        && h.mobile.data[p]
        && h.aware.data[p]
        && !(h.infected.data[p] && h.knows_bitten.data[p])
        && f1(&h.injury, p) < 4.0
        && !s.actions.isolated.data[p]
        && h.action.data[p] != A_ISOLATE
        && !s.intents.of.0.iter().any(|(k, _)| *k == p as i64)
}

/// Every place one of `people` has heard of.
fn heard_of(r: &Run, w: &World, people: &[usize]) -> BTreeSet<i64> {
    people.iter().flat_map(|&m| w.known(r, m).iter().copied()).collect()
}

/// Places where one of `people` lately found (or heard there was) no `what`.
fn no_luck_at(r: &Run, people: &[usize], what: i64) -> BTreeSet<i64> {
    let since = r.snap.sim.tick - BARE_DAYS * r.snap.sim.ticks_per_day;
    people
        .iter()
        .filter_map(|&m| decide::bare_of(r, m))
        .flat_map(|d| d.iter().filter(|x| x.0 .1 == what && x.1 > since).map(|x| x.0 .0))
        .collect()
}

fn dist_b(r: &Run, a: i64, b: i64) -> f64 {
    let wb = &r.snap.sim.world.b;
    let (a, b) = (a as usize, b as usize);
    (ftf(wb.x.data[a]) - ftf(wb.x.data[b])).hypot(ftf(wb.y.data[a]) - ftf(wb.y.data[b]))
}

/// Who leads a party out: the enclave's leader if they are fit to go, else the most natural
/// leader among those going.
fn party_lead(r: &Run, l: usize, party: &[usize]) -> usize {
    if party.contains(&l) {
        return l;
    }
    let h = &r.snap.sim.H;
    let sc: Vec<(usize, f64)> = party.iter().map(|&m| (m, f1(&h.leadership, m) + 0.5 * f1(&h.nerve, m))).collect();
    decide::first_max(&sc)
}

/// Somebody grown and able stays: with those who can't look after themselves, and to keep the
/// place theirs (an enclave whose last member goes out with a party is no more).
fn leaves_someone(r: &Run, here: &[usize], party: &[usize]) -> bool {
    let h = &r.snap.sim.H;
    let grown = |m: usize| h.age.data[m] >= 18 && !h.dependent.data[m] && h.mobile.data[m];
    here.iter().any(|&m| !party.contains(&m) && grown(m))
}

/// The party leaves as a group of its own; whoever minds the place meanwhile isn't news.
#[allow(clippy::too_many_arguments)]
fn send_out(
    r: &mut Run,
    w: &mut World,
    g: &mut Generator,
    gid: i64,
    lead: usize,
    party: &[usize],
    tgt: i64,
    clear: Option<i64>,
) -> Result<()> {
    let gr = grp(r, w, gid).unwrap();
    let (l, base) = (gr.leader, gr.base_b);
    let (name, what) = match clear {
        Some(_) => (format!("clearing party from {}", gr.name), "clearing party"),
        None => (format!("raid from {}", gr.name), ""),
    };
    r.hush_leaders = true;
    let id = decide::form_group_x(r, w, "raid", lead, party, base, &name, what);
    r.hush_leaders = false;
    let id = id?;
    if lead as i64 == l && w.gix.contains_key(&gid) {
        grp_mut(r, w, gid).away_leader = l;
    }
    let kills0 = party.iter().map(|&m| i64::from(r.snap.sim.H.kills.data[m])).sum();
    let raid = grp_mut(r, w, id);
    raid.parent = gid;
    raid.target_b = tgt;
    raid.raid_state = "out".into();
    raid.party0 = party.iter().map(|&m| m as i64).collect();
    raid.leader0 = lead as i64;
    raid.kills0 = kills0;
    if let Some(n) = clear {
        raid.mission = "clear".into();
        raid.target_n = n;
    }
    decide::start(r, w, g, lead, A_RAID, tgt as i32, &mut decide::Tally::default())
}

/// `Social._clear_power`: what one person brings to a fight with the dead.
fn clear_power(r: &Run, m: usize) -> f64 {
    let h = &r.snap.sim.H;
    if h.gun.data[m] > 0 && h.ammo.data[m] >= 10 {
        1.0 + f1(&h.firearm, m) / 4.0
    } else {
        f1(&h.melee, m) / 6.0
    }
}

/// `Social._plan_clearing`: an enclave that feels strong goes out to kill the crowd of dead
/// nearest its walls. The fewer they are against the party and the bolder the leader, the
/// likelier; they judge the crowd by eye, so sometimes they take on more than they think.
fn plan_clearing(
    r: &mut Run,
    w: &mut World,
    g: &mut Generator,
    gid: i64,
    here: &[usize],
    days: f64,
    day: i64,
) -> Result<bool> {
    let tick = r.snap.sim.tick;
    let tpd = r.snap.sim.ticks_per_day;
    let gr = grp(r, w, gid).unwrap();
    let (l, base, score) = (gr.leader as usize, gr.base_b, gr.clear_score);
    if !r.cfg.b_opt("social.clearing", true)?
        || (day as f64) < r.cfg.f_opt("social.clear_min_day", 4.0)?
        || tick < gr.next_clear_tick
    {
        return Ok(false);
    }
    let h = &r.snap.sim.H;
    let fit = |m: usize| able(r, m) && f1(&h.fitness, m) >= 4.0 && f1(&h.nerve, m) >= 5.0;
    let mut party: Vec<usize> = here.iter().copied().filter(|&m| fit(m)).collect();
    if party.len() < 4 {
        return Ok(false);
    }
    let goes = party.contains(&l);
    party.sort_by(|&a, &b| clear_power(r, b).total_cmp(&clear_power(r, a))); // stable
    if goes {
        party.retain(|&m| m != l);
        party.insert(0, l);
    }
    party.truncate(8);
    while party.len() > 4 && !leaves_someone(r, here, &party) {
        party.pop();
    }
    let strength: f64 = party.iter().map(|&m| clear_power(r, m)).sum();
    if strength < 3.0 || !leaves_someone(r, here, &party) {
        return Ok(false);
    }
    // the thickest of the dead they can see from the walls, and those at the walls themselves
    let wb = &r.snap.sim.world.b;
    let (bx, by) = (ftf(wb.x.data[base as usize]), ftf(wb.y.data[base as usize]));
    let mut patches: BTreeMap<(i64, i64), Vec<(f64, f64)>> = BTreeMap::new();
    let mut pressing = 0;
    for (k, x, y) in street_dead(r).filter(|&(_, x, y)| (x - bx).hypot(y - by) < decide::SEE_M) {
        patches.entry(((x / PATCH_M).floor() as i64, (y / PATCH_M).floor() as i64)).or_default().push((x, y));
        let z = &r.snap.sim.Z;
        pressing += i64::from(z.state.data[k] == Z_PRESS && i64::from(z.tb.data[k]) == base);
    }
    let Some(patch) = patches.into_values().reduce(|a, b| if b.len() > a.len() { b } else { a }) else {
        return Ok(false);
    };
    if patch.len() < 3 {
        return Ok(false); // a straggler or two isn't worth the risk of going out
    }
    let size = patch.len() as f64;
    let seen = size * g.normal(0.0, 0.4)?.exp();
    // what they've learned of the dead out there: easy to put down, or not
    let confidence = strength * 5.0 / seen.max(1.0) * (0.25 * score).exp().clamp(0.3, 3.0);
    let h = &r.snap.sim.H;
    let bold = (f1(&h.nerve, l) + 0.5 * f1(&h.violence, l) + 0.3 * f1(&h.leadership, l)) / 10.0;
    let urge = 1.0 + if pressing >= 3 { 0.8 } else { 0.0 } + if days < 20.0 { 0.5 } else { 0.0 };
    let p = if confidence >= 0.9 { (0.12 * confidence.min(3.0) * bold * urge).min(0.5) } else { 0.0 };
    grp_mut(r, w, gid).next_clear_tick = tick + tpd; // think about it again tomorrow
    if g.random() >= p {
        return Ok(false);
    }
    let (tx, ty) = (patch.iter().map(|z| z.0).sum::<f64>() / size, patch.iter().map(|z| z.1).sum::<f64>() / size);
    let near = r.b_tree.as_ref().expect("b_tree").query([tx, ty], 4, f64::INFINITY);
    let nb = r.snap.sim.world.n_b as usize;
    let Some(tgt) = near.iter().map(|x| x.1).find(|&c| c < nb && c as i64 != base) else { return Ok(false) };
    let tgt = tgt as i64;
    grp_mut(r, w, gid).next_clear_tick = tick + 2 * tpd;
    if rule::style(r, w.gix[&gid]) == "council" {
        let ok = rule::vote(r, w, g, gid, Motion { what: "clearing", about: -1, target: tgt }, |r, m| {
            f1(&r.snap.sim.H.nerve, m) / 10.0 + if pressing >= 3 { 0.2 } else { 0.0 }
        })?;
        if !ok {
            return Ok(false);
        }
    }
    let lead = party_lead(r, l, &party);
    let mut ev = Ev::new("clear_planned")
        .i("g", gid)
        .i("a", l as i64)
        .i("bld", tgt)
        .raw("party", format!("{party:?}"))
        .i("n", size as i64)
        .i("seen", seen.round() as i64)
        .f("strength", py_round(strength, 1));
    if pressing > 0 {
        ev = ev.i("pressing", pressing);
    }
    r.log(ev);
    send_out(r, w, g, gid, lead, &party, tgt, Some(size as i64))?;
    Ok(true)
}

/// with less than this left, someone goes to ask at the nearest enclave without having heard that it
/// has anything
const BLIND_DAYS: f64 = 10.0;

/// `Social._plan_trade`: someone goes to another enclave with what can be spared (ammunition,
/// medicine, clean water, a skill). The goods leave the stores with them.
fn plan_trade(r: &mut Run, w: &mut World, g: &mut Generator, gid: i64, here: &[usize], days: f64) -> Result<bool> {
    let tick = r.snap.sim.tick;
    let tpd = r.snap.sim.ticks_per_day;
    let gr = grp(r, w, gid).unwrap();
    let (l, b) = (gr.leader as usize, gr.base_b);
    // another enclave they have heard of: the nearer, and the better the leader thinks of its
    // leader, the likelier (Python compared their stores)
    let tried = no_luck_at(r, here, decide::TRADE);
    let mut best: Option<(i64, i64, f64)> = None;
    // (for the log: how many of those they could go to have anything to sell, whatever anyone has
    // heard; and how many they haven't heard of do)
    let (mut sellers, mut stocked) = (0, 0);
    let known = heard_of(r, w, here);
    for c in known.difference(&tried).copied() {
        let Some(g2) = r.snap.sim.social.safe_places.0.iter().find(|x| x.0 == c).map(|x| x.1.gid) else { continue };
        let Some(l2) = grp(r, w, g2).filter(|x| x.kind == "enclave" && g2 != gid).map(|x| x.leader as usize) else {
            continue;
        };
        let d = dist_b(r, c, b);
        if d > FAR_TO_TRADE {
            continue;
        }
        sellers += 1;
        stocked += i64::from(surplus::spare(r, w, g2) > 0.0);
        let mut s = (1.0 + trust_now(r, l, l2)?) / (1.0 + d / 5000.0);
        // the latest anyone here has heard of what they have: worth the walk, more so when it is
        // fresh; or nothing to spare, and nobody goes for a while
        if let Some(rep) = surplus::latest(r, here, c) {
            let age = (tick - rep.0) as f64 / tpd as f64;
            if rep.1 > 0 {
                s *= 1.0 + 5.0 * 0.5f64.powf(age / 7.0);
            } else if age < 7.0 {
                continue;
            }
        }
        // on nobody's word it is a long walk to a door that likely has nothing: only for the desperate
        if days >= BLIND_DAYS && surplus::latest(r, here, c).is_none_or(|x| x.1 <= 0) {
            continue;
        }
        if best.is_none_or(|x| s > x.2) {
            best = Some((c, g2, s));
        }
    }
    let Some((to, partner, _)) = best else { return Ok(false) };
    let cand: Vec<(usize, f64)> = {
        let h = &r.snap.sim.H;
        here.iter()
            .copied()
            .filter(|&m| m != l && able(r, m) && decide::can_leave(r, w, here, m))
            .map(|m| (m, f1(&h.sociability, m) + 0.5 * f1(&h.nerve, m) + g.random()))
            .collect()
    };
    if cand.is_empty() {
        return Ok(false);
    }
    grp_mut(r, w, gid).next_trade_tick = Some(tick + 3 * tpd);
    let runner = decide::first_max(&cand);
    let bu = b as usize;
    let wb = &r.snap.sim.world.b;
    // jugs, as many as one back carries
    let kg = (decide::carry_kg(r, runner)? - decide::load_kg(r, runner)?).max(0.0);
    let jugs = (kg / r.cfg.f("humans.carry.water_kg")?).min(40.0).floor();
    let water = jugs >= 1.0 && decide::has_water(r, bu) && !decide::has_water(r, to as usize);
    let (kind, amount) = if wb.ammo.data[bu] >= 150.0 {
        ("ammo", 100.0)
    } else if wb.meds.data[bu] >= 8.0 {
        ("meds", 6.0)
    } else if water {
        ("water", jugs)
    } else {
        ("work", 0.0)
    };
    match kind {
        "ammo" => r.snap.sim.world.b.ammo.data[bu] -= amount as f32,
        "meds" => r.snap.sim.world.b.meds.data[bu] -= amount as f32,
        _ => {} // (a well or a tap that runs: nothing to take from the shelf)
    }
    let others: Vec<usize> = here.iter().copied().filter(|&m| m != runner).collect();
    let offer = Some((kind.to_string(), amount));
    let unheard: Vec<i64> =
        r.snap.sim.social.safe_places.0.iter().filter(|x| !known.contains(&x.0)).map(|x| x.1.gid).collect();
    let unheard = unheard
        .into_iter()
        .filter(|&g2| {
            grp(r, w, g2).is_some_and(|x| x.kind == "enclave" && dist_b(r, x.base_b, b) <= FAR_TO_TRADE)
                && surplus::spare(r, w, g2) > 0.0
        })
        .count() as i64;
    let mut note = vec![("sellers", sellers), ("stocked", stocked), ("unheard", unheard)];
    count(r, "trade_sent", 1);
    count(r, "trade_sellers", sellers);
    count(r, "trade_stocked", stocked);
    count(r, "trade_unheard", unheard);
    if let Some(rep) = surplus::latest(r, here, to).filter(|x| x.1 > 0) {
        count(r, "trade_on_word", 1);
        note.extend([("word", rep.1), ("word_days", (tick - rep.0) / tpd)]);
        if rep.2 >= 0 {
            note.push(("word_from", rep.2));
        }
    }
    let e = Errand {
        what: "trade",
        base: b as i32,
        src: to as i32,
        people: &others,
        left: days,
        offer,
        partner: Some(partner),
        note,
        ..Default::default()
    };
    decide::open_errand(r, w, g, runner, e, &mut decide::Tally::default())?;
    Ok(true)
}

/// `Social._plan_raid`: hungry, and someone knows of a place that ought to have food.
fn plan_raid(r: &mut Run, w: &mut World, g: &mut Generator, gid: i64, here: &[usize], days: f64) -> Result<bool> {
    let tick = r.snap.sim.tick;
    let tpd = r.snap.sim.ticks_per_day;
    let gr = grp(r, w, gid).unwrap();
    let (l, base) = (gr.leader as usize, gr.base_b);
    // what such places usually hold, picked over as the days go by; not where one of them has
    // been and found nothing left
    let bare = no_luck_at(r, here, decide::FOOD);
    let left = (-decide::days_elapsed(r) / 7.0).exp();
    let mut best: Option<(i64, f64)> = None;
    for c in heard_of(r, w, here) {
        // (people who wouldn't trade may well have something)
        let known_enclave = w.safe_places.contains_key(&c);
        if c == base || (!known_enclave && bare.contains(&c)) {
            continue;
        }
        let food =
            if known_enclave { ENCLAVE_STORES } else { decide::expected_stock(r, c as usize, false, false) * left }
                + 30.0 * f64::from(r.snap.sim.world.b.hens.data[c as usize]);
        let d = dist_b(r, c, base);
        if food < WORTH_RAIDING || d > 30_000.0 {
            continue;
        }
        let s = food / (1.0 + d / 5000.0);
        if best.is_none_or(|x| s > x.1) {
            best = Some((c, s));
        }
    }
    let Some((tgt, _)) = best else { return Ok(false) };
    // the leader weighs it: the hungrier, the more likely
    let thr = kf(r, "social.raid_food_days_threshold")?;
    let h = &r.snap.sim.H;
    let want = 0.1 + 0.7 * (thr - days) / thr + f1(&h.violence, l) / 20.0 - f1(&h.compassion, l) / 25.0;
    if g.random() > want.min(0.9) {
        return Ok(false);
    }
    let h = &r.snap.sim.H;
    let mut party: Vec<usize> =
        here.iter().copied().filter(|&m| m != l && able(r, m) && f1(&h.fitness, m) >= 5.0).collect();
    party.sort_by(|&a, &b| f1(&h.fitness, b).total_cmp(&f1(&h.fitness, a)));
    party.truncate(7);
    if able(r, l) {
        party.insert(0, l);
    }
    // the person who told everyone about the place is brought along
    let src = here.iter().copied().find(|&m| !party.contains(&m) && able(r, m) && w.known(r, m).contains(&tgt));
    if !party.iter().any(|&m| w.known(r, m).contains(&tgt)) {
        party.extend(src);
    }
    while party.len() > 2 && !leaves_someone(r, here, &party) {
        // (whoever knows the way goes)
        let last = party.len() - 1;
        let guide = party.iter().filter(|&&m| w.known(r, m).contains(&tgt)).count() == 1
            && w.known(r, party[last]).contains(&tgt);
        party.remove(if guide { last - 1 } else { last });
    }
    if party.len() < 2 || !leaves_someone(r, here, &party) {
        return Ok(false);
    }
    r.log(
        Ev::new("raid_planned")
            .i("g", gid)
            .i("a", l as i64)
            .i("bld", tgt)
            .raw("party", format!("{party:?}"))
            .f("food_days", py_round(days, 1)),
    );
    // the party has its say: the kind-hearted, the frightened, and those who don't trust the
    // leader object; starving people argue less
    let mut objectors = vec![];
    for &m in party.iter().filter(|&&m| m != l) {
        let tr = trust_now(r, m, l)?;
        let h = &r.snap.sim.H;
        if f1(&h.compassion, m) >= 6.5 || f1(&h.nerve, m) < 4.0 || tr < 4.0 {
            objectors.push(m);
        }
    }
    let hunger = ((thr - days) / thr).clamp(0.0, 1.0);
    let off = if rule::style(r, w.gix[&gid]) == "council" {
        // a council puts it to everyone, not just the party
        !rule::vote(r, w, g, gid, Motion { what: "raid", about: -1, target: tgt }, |r, m| {
            let h = &r.snap.sim.H;
            0.25 + 0.6 * hunger + f1(&h.violence, m) / 20.0 - f1(&h.compassion, m) / 25.0
        })?
    } else {
        let share = objectors.len() as f64 / (party.len() - 1) as f64;
        let kind = 0.4 + f1(&r.snap.sim.H.compassion, l) / 15.0;
        !objectors.is_empty() && g.random() < share * kind * (1.0 - 0.6 * hunger)
    };
    if off {
        grp_mut(r, w, gid).next_raid_tick = tick + 3 * tpd;
        r.log(
            Ev::new("raid_end")
                .i("g", gid)
                .i("a", l as i64)
                .i("bld", tgt)
                .s("outcome", "called_off")
                .raw("objectors", format!("{objectors:?}")),
        );
        for m in objectors {
            trust_adjust(r, m as i64, l as i64, 0.5, "listened to us")?;
        }
        return Ok(false);
    }
    let gap = r.cfg.f_opt("social.raid_gap_days", 5.0)? as i64;
    let lead = party_lead(r, l, &party);
    let gr = grp_mut(r, w, gid);
    gr.next_raid_tick = tick + gap * tpd;
    gr.raids += 1;
    send_out(r, w, g, gid, lead, &party, tgt, None)?;
    Ok(true)
}

/// `Social._dissent`: members whose trust in the leader has collapsed leave.
fn dissent(r: &mut Run, w: &mut World, g: &mut Generator, t: &mut Tally) -> Result<()> {
    let ids: Vec<i64> = r.snap.sim.social.groups.0.iter().map(|x| x.0).collect();
    for gid in ids {
        let Some(gr) = grp(r, w, gid).filter(|x| x.kind != "raid") else { continue };
        let (l, members) = (gr.leader, gr.members.clone());
        let p = if rule::style(r, w.gix[&gid]) == "fear" { 0.1 } else { 0.3 };
        for m in members {
            let mu = m as usize;
            let h = &r.snap.sim.H;
            if m == l || h.dependent.data[mu] || h.age.data[mu] < 13 || !h.alive.data[mu] {
                continue;
            }
            if trust_now(r, mu, l as usize)? < 1.5 && g.random() < p {
                decide::leave_group(r, w, mu, false, "lost trust in leader")?;
                t.dissent += 1;
            }
        }
    }
    Ok(())
}
