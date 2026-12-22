//! Parties sent out by an enclave (`Social.raid_watch`, `resolve_raid`, `resolve_clearing`,
//! `raid_returned`): to take what others have, or to kill the dead near the walls.
//!
//! A party is a group of its own (`kind == "raid"`) from the gate and back. Every one ends in
//! exactly one `raid_end` (or `clear_end`). What it takes is carried by the party
//! (`social.raid_loads`) and reaches the stores only when it is home, as much of it as those who
//! got back can carry (Python put it on the enclave's shelves the moment it was taken).

use super::decide::{self, ftf, Group, World, A_GUARD, A_RAID};
use super::encounter::{self, Ctx, M_VEHICLE};
use super::gunfight::{self, D_HUMAN};
use super::outcome;
use super::rule::{self, alive_members, grp, grp_mut};
use super::social::{f1, trust_now};
use super::undead::{counter_add, trust_adjust, trust_adjust_x};
use super::watch::trust_set;
use super::{Ev, Run};
use crate::error::Result;
use crate::rng::Generator;
use crate::state::codec::Dict;

/// to reach the target, or they give up
const OUT_DAYS: f64 = 1.5;
/// to get home once they've turned for home, or they scatter
const BACK_DAYS: f64 = 1.5;
/// times the dead can drive them off course
const MAX_DETOURS: i64 = 5;
/// those this close to the leader are with the party, m
const WITH_M: f64 = 150.0;
/// the ground a clearing party is sent to clear, m
pub(crate) const PATCH_M: f64 = 300.0;
/// a hen's worth of food, person-days, and its weight in a sack, kg
const HEN_FOOD: f64 = 6.0;
const HEN_KG: f64 = 2.5;

/// A party's burden: food, hens (as food), medicine, chronic medicine.
type Load = (f64, f64, f64, f64);

/// Still out, or on the way home.
pub(crate) fn is_out(g: &Group) -> bool {
    g.kind == "raid" && (g.raid_state == "out" || g.raid_state == "returning")
}

fn put_load(r: &mut Run, gid: i64, l: Load) {
    let d = &mut r.snap.sim.social.raid_loads.get_or_insert_with(|| Dict(vec![])).0;
    match d.iter_mut().find(|x| x.0 == gid) {
        Some(x) => x.1 = l,
        None => d.push((gid, l)),
    }
}

fn take_load(r: &mut Run, gid: i64) -> Load {
    let Some(d) = r.snap.sim.social.raid_loads.as_mut() else { return Load::default() };
    d.0.iter().position(|x| x.0 == gid).map(|k| d.0.remove(k).1).unwrap_or_default()
}

/// The party's living, with their leader now.
fn present(r: &Run, g: &Group) -> Vec<usize> {
    let h = &r.snap.sim.H;
    let l = g.leader as usize;
    alive_members(r, g)
        .into_iter()
        .filter(|&m| {
            let d = (ftf(h.x.data[m]) - ftf(h.x.data[l])).hypot(ftf(h.y.data[m]) - ftf(h.y.data[l]));
            m == l || (h.b.data[m] == h.b.data[l] && h.mode.data[m] == h.mode.data[l] && d < WITH_M)
        })
        .collect()
}

fn alive_of(r: &Run, party: &[i64]) -> (Vec<i64>, Vec<i64>) {
    party.iter().partition(|&&m| r.snap.sim.H.alive.data[m as usize])
}

fn ids(v: &[usize]) -> String {
    format!("{v:?}")
}

/// Set the party's leader going to `b`.
fn send(r: &mut Run, w: &mut World, g: &mut Generator, gid: i64, b: i64) -> Result<()> {
    let Some(gr) = grp(r, w, gid) else { return Ok(()) };
    let l = gr.leader as usize;
    if r.snap.sim.H.alive.data[l] {
        decide::start(r, w, g, l, A_RAID, b as i32, &mut decide::Tally::default())?;
    }
    Ok(())
}

/// `Social.raid_watch`: keep the parties moving, and end the ones that can't go on.
pub(crate) fn watch(r: &mut Run, w: &mut World, g: &mut Generator) -> Result<()> {
    let tick = r.snap.sim.tick;
    let tpd = r.snap.sim.ticks_per_day as f64;
    let out: Vec<i64> = r.snap.sim.social.groups.0.iter().filter(|(_, x)| is_out(x)).map(|x| x.0).collect();
    for gid in out {
        let Some(gr) = grp(r, w, gid) else { continue };
        let dead = alive_of(r, &gr.party0).1;
        let l = gr.leader as usize;
        if gr.raid_state == "out" {
            let why = if !r.snap.sim.H.alive.data[gr.leader0 as usize] {
                "lost_leader"
            } else if dead.len() >= gr.party0.len().div_ceil(2).max(2) {
                "losses"
            } else if (tick - gr.created) as f64 > OUT_DAYS * tpd {
                "too_long"
            } else if gr.detours > MAX_DETOURS {
                "cut_off"
            } else {
                ""
            };
            if !why.is_empty() {
                let (base, target) = (gr.base_b, gr.target_b);
                turn_home(r, w, gid, why);
                let mut ev = Ev::new("raid_turn_back").i("g", gid).i("a", l as i64).i("bld", target).s("why", why);
                if !dead.is_empty() {
                    ev = ev.raw("lost", format!("{dead:?}"));
                }
                r.log(ev);
                send(r, w, g, gid, base)?;
                continue;
            }
        } else if (tick - gr.turn_tick) as f64 > BACK_DAYS * tpd {
            scattered(r, w, gid)?;
            continue;
        }
        // the leader got pulled away (fled, hid, sheltered for the night): back on course once
        // it's quiet
        let h = &r.snap.sim.H;
        if !h.alive.data[l] || r.snap.sim.threat.data[l] >= 1.0 || h.moving.data[l] || h.mode.data[l] == M_VEHICLE {
            continue;
        }
        let gr = grp(r, w, gid).unwrap();
        let goal = if gr.raid_state == "out" { gr.target_b } else { gr.base_b };
        if i64::from(h.b.data[l]) == goal {
            arrived(r, w, g, gid, goal)?;
            continue;
        }
        grp_mut(r, w, gid).detours += 1;
        send(r, w, g, gid, goal)?;
    }
    Ok(())
}

/// The party is at its goal: the fight, the clearing, or home.
pub(crate) fn arrived(r: &mut Run, w: &mut World, g: &mut Generator, gid: i64, b: i64) -> Result<()> {
    let gr = grp(r, w, gid).unwrap();
    if gr.raid_state == "out" && b == gr.target_b {
        if gr.mission == "clear" {
            resolve_clearing(r, w, g, gid, b)?;
        } else {
            resolve_raid(r, w, g, gid, b)?;
        }
    } else if is_out(gr) && b == gr.base_b {
        returned(r, w, g, gid)?;
    }
    Ok(())
}

fn turn_home(r: &mut Run, w: &World, gid: i64, why: &str) {
    let tick = r.snap.sim.tick;
    let gr = grp_mut(r, w, gid);
    gr.raid_state = "returning".into();
    gr.why_back = why.into();
    gr.turn_tick = tick;
}

/// A party that lost its way home is still the enclave's: each makes their own way back, with
/// what they had on their back (`_raid_end("scattered")`, `Rule.scattered`).
fn scattered(r: &mut Run, w: &mut World, gid: i64) -> Result<()> {
    let gr = grp(r, w, gid).unwrap();
    let (parent, party) = (gr.parent, alive_members(r, gr));
    share_load(r, gid, &party)?;
    end(r, w, gid, "scattered", false);
    decide::dissolve(r, w, gid);
    if grp(r, w, parent).is_some() {
        for m in party {
            if r.snap.sim.H.group.data[m] < 0 {
                decide::join_quiet(r, w, parent, m)?;
                r.snap.sim.H.decide_now.data[m] = true;
            }
        }
    }
    Ok(())
}

/// The party ends while it is out: everyone dead, or the last of them gone their own way
/// (called as the group dissolves).
pub(crate) fn fell_apart(r: &mut Run, w: &World, gid: i64) {
    let Some(gr) = grp(r, w, gid).filter(|x| is_out(x)) else { return };
    let alive: Vec<usize> = alive_of(r, &gr.party0).0.iter().map(|&m| m as usize).collect();
    let outcome = if alive.is_empty() { "wiped_out" } else { "fell_apart" };
    // (what can't be shared out is lost: the configuration was read when the stage began)
    let _ = share_load(r, gid, &alive);
    end(r, w, gid, outcome, false);
}

/// What the party carried, among `people`, as much as each can take.
fn share_load(r: &mut Run, gid: i64, people: &[usize]) -> Result<()> {
    let (food, hens, meds, chronic) = take_load(r, gid);
    if people.is_empty() || food + hens + meds + chronic <= 0.0 {
        return Ok(());
    }
    let n = people.len() as f64;
    for (k, &m) in people.iter().enumerate() {
        let kg = (decide::carry_kg(r, m)? - decide::load_kg(r, m)?).max(0.0);
        let get = ((food + hens) / n).min(kg / r.cfg.f("humans.carry.food_kg")?);
        let h = &mut r.snap.sim.H;
        h.food.data[m] = (ftf(h.food.data[m]) + get) as f32;
        if k == 0 {
            h.meds.data[m] += meds as i16;
        }
        if h.chronic.data[m] {
            h.chronic_days.data[m] = (ftf(h.chronic_days.data[m]) + chronic / n) as f32;
        }
    }
    Ok(())
}

/// `Social._raid_end`: the one line every party ends with, and what the enclave makes of it.
fn end(r: &mut Run, w: &World, gid: i64, outcome: &str, home_gone: bool) {
    let tick = r.snap.sim.tick;
    let half_day = r.snap.sim.ticks_per_day / 2;
    let gr = grp_mut(r, w, gid);
    if gr.raid_state == "done" {
        return;
    }
    gr.raid_state = "done".into();
    let gr = grp(r, w, gid).unwrap();
    let (alive, lost) = alive_of(r, &gr.party0);
    let kills = party_kills(r, gr);
    let clear = gr.mission == "clear";
    let mut ev = Ev::new(if clear { "clear_end" } else { "raid_end" })
        .i("g", gr.parent)
        .i("a", gr.leader)
        .i("bld", gr.target_b)
        .s("outcome", outcome);
    if !gr.why_back.is_empty() {
        ev = ev.s("why", &gr.why_back);
    }
    ev = ev.raw("party", format!("{alive:?}"));
    if !lost.is_empty() {
        ev = ev.raw("lost", format!("{lost:?}"));
    }
    if clear {
        ev = ev.i("kills", kills).i("n", gr.target_n);
    }
    if gr.raided && (!clear || gr.haul >= 0.5) {
        ev = ev.i("food", gr.haul.round() as i64);
    }
    if gr.hens > 0 {
        ev = ev.i("hens", gr.hens);
    }
    ev = ev.i("hours", ((tick - gr.created) as f64 * r.snap.sim.dt_min / 60.0).round() as i64);
    if home_gone {
        ev = ev.raw("home_gone", "true".into());
    }
    let (parent, party, shaken) = (gr.parent, gr.party0.len() as f64, r.cfg.f_opt("rule.shaken_days", 0.0));
    if w.gix.contains_key(&parent) {
        let on = rule::on(r);
        let home = grp_mut(r, w, parent);
        if on && !lost.is_empty() {
            home.shaken_until = tick + (shaken.unwrap_or(0.0) as i64) * half_day * 2;
        }
        if clear {
            home.clear_score += 0.5 * kills as f64 / party.max(1.0) - 1.5 * lost.len() as f64;
            if lost.is_empty() && kills >= 3 {
                home.next_clear_tick = home.next_clear_tick.min(tick + half_day);
            }
        }
    }
    r.log(ev);
}

/// The dead the party has put down since it set out.
fn party_kills(r: &Run, g: &Group) -> i64 {
    g.party0.iter().map(|&m| i64::from(r.snap.sim.H.kills.data[m as usize])).sum::<i64>() - g.kills0
}

/// `Sim.party_room_kg`: the party's spare carrying, the vehicles they came in counted once each.
fn party_room_kg(r: &Run, party: &[usize], b: i64) -> Result<f64> {
    let mut kg = 0.0;
    let mut seen = vec![];
    for &m in party {
        kg += (decide::carry_kg(r, m)? - decide::load_kg(r, m)?).max(0.0);
        let v = r.snap.sim.H.rode.data[m];
        let vv = &r.snap.sim.V;
        if v >= 0 && !seen.contains(&v) && i64::from(vv.b.data[v as usize]) == b && vv.state.data[v as usize] == 0 {
            seen.push(v);
            kg += super::walk::arrival::vehicle_kg(r, v as usize);
        }
    }
    Ok(kg)
}

/// `Social.resolve_raid`: the party is at the target's door.
fn resolve_raid(r: &mut Run, w: &mut World, g: &mut Generator, gid: i64, b: i64) -> Result<()> {
    let bu = b as usize;
    let gr = grp(r, w, gid).unwrap();
    let (l, parent) = (gr.leader as usize, gr.parent);
    let party = present(r, gr);
    let defenders: Vec<usize> = w
        .people_in_now(r, b as i32)
        .into_iter()
        .filter(|&p| {
            let of = i64::from(r.snap.sim.H.group.data[p]);
            of != gid && of != parent // (their own people, sheltering there)
        })
        .collect();
    let violent = f1(&r.snap.sim.H.violence, l) >= 6.5;
    let mut killed: Vec<usize> = vec![];
    let mut fight = None;
    let (x, y) = (ftf(r.snap.sim.world.b.x.data[bu]), ftf(r.snap.sim.world.b.y.data[bu]));
    if !defenders.is_empty() {
        // who stands and fights: the armed and the steady. A violent party comes in shooting; a
        // quiet one is met at the door only by someone with a gun and the nerve to use it
        let h = &r.snap.sim.H;
        let gun = |d: usize| h.gun.data[d] > 0 && h.ammo.data[d] > 0;
        let able: Vec<usize> = defenders
            .iter()
            .copied()
            .filter(|&d| h.aware.data[d] && !h.asleep.data[d] && !h.dependent.data[d] && h.mobile.data[d])
            .collect();
        let armed: Vec<usize> = able.iter().copied().filter(|&d| gun(d) && decide::nerve_eff(r, d) >= 5.5).collect();
        let steady = |d: usize| decide::nerve_eff(r, d) >= 5.0 && (gun(d) || h.melee_w.data[d] > 0);
        let stand: Vec<usize> = able.iter().copied().filter(|&d| steady(d)).collect();
        let watched = defenders.iter().any(|&d| h.action.data[d] == A_GUARD) || w.safe_places.contains_key(&b);
        let mut c = Ctx::new(r)?;
        c.w = Some(std::mem::take(w));
        let res = (|| -> Result<()> {
            if violent || (!armed.is_empty() && g.random() < 0.5) {
                // someone on watch sees them coming across the yard; otherwise it starts at the door
                let d0 = if watched && !armed.is_empty() { 120.0 } else { 4.0 };
                let who = if violent { &stand } else { &armed };
                let f = gunfight::skirmish(r, g, &mut c, (&party, who), d0, true, 0.6, l)?;
                killed.extend(f.dead.iter().filter(|d| defenders.contains(d)));
                if f.fired {
                    encounter::gunshot(r, x, y, b, l as i64)?;
                }
                fight = Some(f);
            }
            let repelled = fight.as_ref().is_some_and(|f| f.broke == Some(0));
            let shooter = party.iter().copied().find(|&m| {
                let h = &r.snap.sim.H;
                h.alive.data[m] && h.gun.data[m] > 0 && h.ammo.data[m] > 0
            });
            if violent && !repelled {
                // and the ones who didn't fight (children are let be: Python shot them too)
                for &d in &defenders {
                    let h = &r.snap.sim.H;
                    if h.alive.data[d] && !stand.contains(&d) && h.age.data[d] >= 13 && g.random() < 0.35 {
                        killed.push(d);
                        outcome::kill(r, g, &mut c.w, d, D_HUMAN, -1)?;
                        if let Some(s) = shooter.filter(|&s| r.snap.sim.H.ammo.data[s] > 0) {
                            r.snap.sim.H.ammo.data[s] -= 1;
                            encounter::fired(r, "people", 1);
                            encounter::gunshot(r, x, y, b, s as i64)?;
                        }
                    }
                }
            }
            Ok(())
        })();
        *w = c.w.take().unwrap_or_default();
        res?;
        let f = fight.as_ref();
        if f.is_some_and(|f| f.broke == Some(0)) {
            return repelled(r, w, g, gid, b, l, &defenders, &party, f.unwrap());
        }
    }
    let party: Vec<usize> = party.into_iter().filter(|&m| r.snap.sim.H.alive.data[m]).collect();
    // what they can carry: their backs and whatever they drove; hens in sacks with what room is left
    let fkg = r.cfg.f("humans.carry.food_kg")?;
    let mut room = party_room_kg(r, &party, b)?;
    let wb = &mut r.snap.sim.world.b;
    let food = (ftf(wb.food.data[bu]) * 0.85).min(room / fkg).max(0.0);
    room -= food * fkg;
    let hens = i64::from(wb.hens.data[bu]).min((room.max(0.0) / HEN_KG) as i64);
    let (meds, chronic) = (ftf(wb.meds.data[bu]), ftf(wb.chronic.data[bu]));
    wb.food.data[bu] = (ftf(wb.food.data[bu]) - food) as f32;
    wb.hens.data[bu] -= hens as i16;
    wb.meds.data[bu] = 0.0;
    wb.chronic.data[bu] = 0.0;
    put_load(r, gid, (food, hens as f64 * HEN_FOOD, meds, chronic));
    let Some(gr) = grp(r, w, gid) else { return Ok(()) };
    let lost = alive_of(r, &gr.party0).1;
    let mut ev = Ev::new("raid")
        .i("g", gid)
        .i("a", l as i64)
        .i("bld", b)
        .i("food", food.round() as i64)
        .i("hens", hens)
        .i("meds", meds.round() as i64)
        .raw("defenders", ids(&defenders))
        .raw("killed", ids(&killed))
        .raw("party", ids(&party));
    if !lost.is_empty() {
        ev = ev.raw("lost", format!("{lost:?}"));
    }
    if let Some(f) = &fight {
        ev = ev.i("shots", f.shots);
    }
    r.log(ev);
    hold_against(r, &defenders, &party)?;
    for &d in &defenders {
        // relatives and friends in the party: the worst betrayal
        for &m in &party {
            if r.snap.sim.H.alive.data[d] && (r.snap.sim.H.hh.data[m] == r.snap.sim.H.hh.data[d]) {
                trust_set(r, d, m, 1.0, "betrayed", false)?;
            }
        }
    }
    let boss = grp(r, w, gid).map_or(l, |x| x.leader as usize);
    for &m in &party {
        for &d in &defenders {
            trust_adjust_x(r, m as i64, d as i64, -0.5, "raided them", true)?;
        }
        if f1(&r.snap.sim.H.compassion, m) >= 7.0 && m != boss {
            trust_adjust(r, m as i64, boss as i64, -2.5, "made me raid")?;
        }
        // they know what they left behind
        super::walk::arrival::mark_dry(r, w, m, bu);
    }
    counter_add(r, "raids", 1);
    turn_home(r, w, gid, "");
    let gr = grp_mut(r, w, gid);
    gr.raided = true;
    gr.haul = food;
    gr.hens = hens;
    let base = gr.base_b;
    send(r, w, g, gid, base)
}

/// Those raided won't trust any of the party again.
fn hold_against(r: &mut Run, defenders: &[usize], party: &[usize]) -> Result<()> {
    for &d in defenders {
        for &m in party {
            if r.snap.sim.H.alive.data[d] {
                let v = trust_now(r, d, m)?.min(1.0);
                trust_set(r, d, m, v, "raided", true)?;
            }
        }
    }
    Ok(())
}

/// `Social._repelled`: the people inside fought them off; nothing taken, the dead and the
/// wounded to carry home.
#[allow(clippy::too_many_arguments)]
fn repelled(
    r: &mut Run,
    w: &mut World,
    g: &mut Generator,
    gid: i64,
    b: i64,
    l: usize,
    defenders: &[usize],
    party: &[usize],
    f: &gunfight::Fight,
) -> Result<()> {
    counter_add(r, "raids_repelled", 1);
    let killed: Vec<usize> = f.dead.iter().copied().filter(|p| defenders.contains(p)).collect();
    let lost: Vec<usize> = party.iter().copied().filter(|&m| !r.snap.sim.H.alive.data[m]).collect();
    let mut ev =
        Ev::new("raid_repelled").i("g", gid).i("a", l as i64).i("bld", b).raw("defenders", ids(defenders));
    for (k, v) in [("killed", &killed), ("lost", &lost), ("down", &f.down)] {
        if !v.is_empty() {
            ev = ev.raw(k, ids(v));
        }
    }
    r.log(ev.i("shots", f.shots));
    hold_against(r, defenders, party)?;
    for &d in defenders {
        for &q in defenders {
            if d != q && r.snap.sim.H.alive.data[d] && r.snap.sim.H.alive.data[q] {
                trust_adjust_x(r, d as i64, q as i64, 0.8, "held the door with me", true)?;
            }
        }
    }
    // (nobody left to go home: the party ended with the last of them)
    if let Some(base) = grp(r, w, gid).map(|x| x.base_b) {
        turn_home(r, w, gid, "repelled");
        send(r, w, g, gid, base)?;
    }
    Ok(())
}

/// `Social.resolve_clearing`: the party has been over the ground: what is left of the crowd, and
/// anything worth carrying from a house nobody lives in any more.
fn resolve_clearing(r: &mut Run, w: &mut World, g: &mut Generator, gid: i64, b: i64) -> Result<()> {
    let bu = b as usize;
    let gr = grp(r, w, gid).unwrap();
    let l = gr.leader;
    let party = present(r, gr);
    let kills = party_kills(r, gr);
    let (x, y) = (ftf(r.snap.sim.world.b.x.data[bu]), ftf(r.snap.sim.world.b.y.data[bu]));
    let left = street_dead(r).filter(|&(_, zx, zy)| (zx - x).hypot(zy - y) < PATCH_M).count();
    let mut took = 0.0;
    if w.people_in_now(r, b as i32).iter().all(|&p| i64::from(r.snap.sim.H.group.data[p]) == gid) {
        let room = party_room_kg(r, &party, b)? / r.cfg.f("humans.carry.food_kg")?;
        let store = &mut r.snap.sim.world.b.food.data[bu];
        took = (ftf(*store) * 0.85).min(room).max(0.0);
        *store = (ftf(*store) - took) as f32;
        put_load(r, gid, (took, 0.0, 0.0, 0.0));
    }
    let mut ev =
        Ev::new("clear").i("g", gid).i("a", l).i("bld", b).i("kills", kills).i("left", left as i64);
    if took >= 0.5 {
        ev = ev.i("food", took.round() as i64);
    }
    r.log(ev.raw("party", ids(&party)));
    turn_home(r, w, gid, "");
    let gr = grp_mut(r, w, gid);
    gr.raided = true;
    gr.haul = took;
    let base = gr.base_b;
    send(r, w, g, gid, base)
}

/// The dead in the open (not the ones locked away): which, and where.
pub(crate) fn street_dead(r: &Run) -> impl Iterator<Item = (usize, f64, f64)> + '_ {
    let z = &r.snap.sim.Z;
    (0..z.n as usize)
        .filter(|&k| z.alive.data[k] && z.b.data[k] < 0 && z.state.data[k] != super::undead::Z_CONTAINED)
        .map(|k| (k, ftf(z.x.data[k]), ftf(z.y.data[k])))
}

/// `Social.raid_returned`: home: the load onto the shelves, the party back among the others,
/// and what they all think of it.
fn returned(r: &mut Run, w: &mut World, g: &mut Generator, gid: i64) -> Result<()> {
    let gr = grp(r, w, gid).unwrap();
    let (parent, base, clear, lead) = (gr.parent, gr.base_b, gr.mission == "clear", gr.leader as usize);
    let (party0, raided, kills) = (gr.party0.clone(), gr.raided, party_kills(r, gr));
    let members = alive_members(r, gr);
    let here = present(r, gr);
    // as much as those who got back can carry (dearest first)
    let (food, hens, meds, chronic) = take_load(r, gid);
    let mut can = party_room_kg(r, &here, base)? / r.cfg.f("humans.carry.food_kg")?;
    let food = food.min(can);
    can -= food;
    let hens = ((hens / HEN_FOOD).min(can.max(0.0) * r.cfg.f("humans.carry.food_kg")? / HEN_KG)).floor();
    {
        let wb = &mut r.snap.sim.world.b;
        let bu = base as usize;
        wb.food.data[bu] = (ftf(wb.food.data[bu]) + food + hens * HEN_FOOD) as f32;
        wb.meds.data[bu] = (ftf(wb.meds.data[bu]) + meds) as f32;
        wb.chronic.data[bu] = (ftf(wb.chronic.data[bu]) + chronic) as f32;
        let gr = grp_mut(r, w, gid);
        gr.haul = food;
        gr.hens = hens as i64;
    }
    let home = w.gix.contains_key(&parent);
    end(r, w, gid, if raided { "home" } else { "home_empty" }, !home);
    decide::dissolve(r, w, gid);
    if !home {
        return Ok(());
    }
    for &m in &members {
        decide::join_quiet(r, w, parent, m)?;
    }
    rule::came_home(r, w, g, parent)?;
    let gr = grp(r, w, parent).unwrap();
    let (boss, at_home) = (gr.leader as usize, alive_members(r, gr));
    if clear {
        // back with the dead thinned out: the people who stayed think better of the ones who went
        let lost = alive_of(r, &party0).1.len();
        if kills > 0 {
            for &m in &at_home {
                if !party0.contains(&(m as i64)) {
                    let by = if lost == 0 { 0.6 } else { 0.2 };
                    trust_adjust(r, m as i64, lead as i64, by, "cleared the undead")?;
                }
            }
        }
        for &m in &members {
            if m != lead {
                let by = if lost > 0 { -1.5 * lost as f64 } else { 0.4 };
                trust_adjust(r, m as i64, lead as i64, by, "the clearing")?;
            }
        }
        return Ok(());
    }
    if !raided {
        return Ok(()); // (nobody was robbed: nothing to be ashamed of)
    }
    // members who disapprove may walk out
    for m in at_home {
        let h = &r.snap.sim.H;
        if m == boss || h.age.data[m] < 13 || f1(&h.compassion, m) < 7.0 {
            continue;
        }
        trust_adjust(r, m as i64, boss as i64, -2.0, "the raid")?;
        if trust_now(r, m, boss)? < 3.0 && g.random() < 0.6 {
            decide::leave_group(r, w, m, false, "disgusted by the raid")?;
            r.log(Ev::new("walked_out").i("a", m as i64).i("g", parent).s("why", "raid"));
        }
    }
    Ok(())
}
