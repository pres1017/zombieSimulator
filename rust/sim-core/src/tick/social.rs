//! The living among themselves, hour by hour (`Sim._social`): talk of places, lost children,
//! nights in abandoned cars, whoever is holding a door, the radio at eight, calls for help.
//!
//! What people pass on is what they could know: a place they have heard of and what such places
//! usually hold (`decide::expected_stock`), not what is on its shelves now.

use crate::tick::hash::HashMap;
use std::collections::BTreeMap;

use super::decide::{self, ftf, World, A_WAIT_CAR};
use super::encounter::{self, BRUTE, M_INSIDE, M_VEHICLE, M_WALK};
use super::outcome::{self, Wound};
use super::raids;
use super::undead::{trust_adjust, trust_of, Z_CONTAINED, Z_PRESS};
use super::walk::owe;
use super::{apart, errands, mood, news, perceive, recovery, scout, surplus, Ev, Run};
use crate::error::Result;
use crate::rng::Generator;
use crate::state::codec::{Dict, Nd, Set};
use crate::state::generated::{RestoreJobsVal, SimHelpCallsItem};

const M_ESCAPED: i8 = 3;
const V_ABANDONED: i8 = 4;
/// the most who start talking in one building in an hour
const TALKERS: usize = 20;
/// how far a grown-up takes in a child alone, and how far a child gets to a door, m
const FOUND_M: f64 = 300.0;
const CHILD_WALK_M: f64 = 1500.0;
/// how far relatives must trust each other to throw in together
const KIN_TRUST: f64 = 4.0;
/// a leader at least this kind tells strangers on the air what there is to trade for
const OPEN_HANDED: f64 = 4.0;
/// the dead in the cells around a building before its people call for help
const CALL_AT: i64 = 250;

/// What the social stage (and the social half of 06:00) did.
#[derive(Default)]
pub(crate) struct Tally {
    pub told: u64,
    pub rules_learned: u64,
    pub found: u64,
    pub sheltering: u64,
    pub guarded: u64,
    pub taken_in: u64,
    pub car_nights: u64,
    pub doors: u64,
    pub restored: u64,
    pub broadcasts: u64,
    pub check_ins: u64,
    pub calls: u64,
    pub enclaves: u64,
    pub trades: u64,
    pub clearings: u64,
    pub raids: u64,
    pub dissent: u64,
    pub challenges: u64,
    pub after_succession: u64,
    pub thefts: u64,
    pub cast_out: u64,
    pub turned_out: u64,
    pub splits: u64,
    pub breakdowns: u64,
    pub talks: u64,
    pub talked_down: u64,
    pub brawls: u64,
    pub brawl_shots: u64,
    pub couples: u64,
    pub rejoined: u64,
    pub sent_out: u64,
    pub back_on_course: u64,
    pub gave_up: u64,
    pub scouts: u64,
    pub heard_of_death: u64,
    pub word_by_phone: u64,
    pub families_joined: u64,
    pub told_of_surplus: u64,
}

impl Tally {
    pub fn changes(&self) -> Vec<String> {
        let all = [
            ("told", self.told),
            ("rules_learned", self.rules_learned),
            ("found", self.found),
            ("sheltering", self.sheltering),
            ("guarded", self.guarded),
            ("taken_in", self.taken_in),
            ("car_nights", self.car_nights),
            ("doors", self.doors),
            ("restored", self.restored),
            ("broadcasts", self.broadcasts),
            ("check_ins", self.check_ins),
            ("calls", self.calls),
            ("enclaves", self.enclaves),
            ("trades", self.trades),
            ("clearings", self.clearings),
            ("raids", self.raids),
            ("dissent", self.dissent),
            ("challenges", self.challenges),
            ("after_succession", self.after_succession),
            ("thefts", self.thefts),
            ("cast_out", self.cast_out),
            ("turned_out", self.turned_out),
            ("splits", self.splits),
            ("breakdowns", self.breakdowns),
            ("talks", self.talks),
            ("talked_down", self.talked_down),
            ("brawls", self.brawls),
            ("brawl_shots", self.brawl_shots),
            ("couples", self.couples),
            ("rejoined", self.rejoined),
            ("sent_out", self.sent_out),
            ("back_on_course", self.back_on_course),
            ("gave_up", self.gave_up),
            ("scouts", self.scouts),
            ("heard_of_death", self.heard_of_death),
            ("word_by_phone", self.word_by_phone),
            ("families_joined", self.families_joined),
            ("told_of_surplus", self.told_of_surplus),
        ];
        all.iter().filter(|x| x.1 > 0).map(|(k, v)| format!("social.{k}: {v}")).collect()
    }
}

// ------------------------------------------------------------------ shared by the group modules

pub(crate) fn f1(a: &Nd<f32, 1>, i: usize) -> f64 {
    f64::from(a.data[i])
}

pub(crate) fn kf(r: &Run, key: &str) -> Result<f64> {
    r.cfg.f(key)
}

/// `Social.get` through the run's index of rows.
pub(crate) fn trust_now(r: &mut Run, i: usize, j: usize) -> Result<f64> {
    trust_of(r, i as i64, j as i64)
}

/// Food a head: the stores at `b` and what `people` carry.
pub(crate) fn food_days(r: &Run, people: &[usize], b: i64) -> f64 {
    let packs: f64 = people.iter().map(|&m| ftf(r.snap.sim.H.food.data[m])).sum();
    (ftf(r.snap.sim.world.b.food.data[b as usize]) + packs) / people.len().max(1) as f64
}

// ------------------------------------------------------------------ the stage

/// The decision context, built when something this tick needs it.
pub(crate) fn world<'a>(r: &mut Run, w: &'a mut Option<World>) -> Result<&'a mut World> {
    if w.is_none() {
        r.ensure_b_tree();
        *w = Some(World::new(r)?);
    }
    Ok(w.as_mut().unwrap())
}

/// `Sim._social`
pub(crate) fn step(r: &mut Run, g: &mut Generator) -> Result<Tally> {
    let mut t = Tally::default();
    let mut w = None;
    let tick = r.snap.sim.tick;
    if tick % 12 == 0 {
        gossip(r, &mut w, g, &mut t)?;
    }
    if tick % 6 == 3 && r.snap.sim.social.groups.0.iter().any(|(_, x)| raids::is_out(x)) {
        let w = world(r, &mut w)?;
        raids::watch(r, w, g)?;
    }
    if tick % 6 == 1 {
        strays(r, &mut w, g, &mut t)?;
    }
    if tick % 12 == 2 {
        guardians(r, &mut w, &mut t)?;
        apart::hourly(r, &mut w, g)?;
    }
    if tick % 12 == 7 && super::emit::is_night(r) {
        car_shelter(r, &mut w, &mut t)?;
    }
    if tick % 12 == 9 {
        families(r, &mut w, &mut t)?;
    }
    if mood::on(r)? {
        if tick % 12 == 4 {
            mood::hourly(r, &mut w, g, &mut t)?;
        }
        if tick % 6 == 3 {
            mood::together(r, &mut w, &mut t)?;
        }
        if tick % 36 == 20 {
            mood::talk(r, &mut w, g, &mut t)?;
        }
    }
    if !r.snap.sim.door_holders.0.is_empty() {
        doors(r, &mut w, g, &mut t)?;
    }
    if r.snap.sim.restore.on && tick % 12 == 5 && !super::emit::is_night(r) {
        restore(r, &mut t)?;
    }
    errands::step(r, &mut w, g, &mut t)?;
    scout::step(r, &mut w, g, &mut t)?;
    if r.snap.sim.news.on && tick % (r.cfg.f_opt("news.every_ticks", 6.0)? as i64).max(1) == 0 {
        news::step(r, g, &mut t)?;
        // (whoever learned only now that something is wrong may have gathered their family)
        if let Some(w) = &mut w {
            w.reindex_groups(r);
        }
    }
    if (r.snap.sim.start_min + tick as f64 * r.snap.sim.dt_min).rem_euclid(1440.0) == 20.0 * 60.0 {
        radio_hour(r, &mut w, g, &mut t)?;
    }
    if tick % 12 == 6 {
        calls_for_help(r, &mut t);
    }
    if let Some(w) = w {
        w.save_shun(r);
        super::perceive::recount_occupancy(r);
    }
    Ok(t)
}

// ------------------------------------------------------------------ talk

/// `Social.gossip`: people sharing a building talk about places they know.
fn gossip(r: &mut Run, w: &mut Option<World>, g: &mut Generator, t: &mut Tally) -> Result<()> {
    let p = kf(r, "social.gossip_prob_per_hour")?;
    let mut by_b: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
    let h = &r.snap.sim.H;
    for i in 0..h.n as usize {
        if h.alive.data[i]
            && h.aware.data[i]
            && h.b.data[i] >= 0
            && h.mode.data[i] == M_INSIDE
            && !h.asleep.data[i]
            && !h.dependent.data[i]
        {
            by_b.entry(h.b.data[i]).or_default().push(i);
        }
    }
    for ppl in by_b.into_values().filter(|x| x.len() > 1) {
        let sociability = &r.snap.sim.H.sociability;
        let talk: Vec<usize> = ppl.iter().copied().filter(|&i| g.random() < p * f1(sociability, i) / 5.0).collect();
        for i in talk.into_iter().take(TALKERS) {
            let j = ppl[g.integers(0, ppl.len() as i64)? as usize];
            if i != j {
                let w = world(r, w)?;
                tell(r, w, g, i, j, "talk", t)?;
                t.told_of_surplus += surplus::pass_on(r, w, i, j);
            }
        }
    }
    Ok(())
}

/// `Social.interesting`: how worth mentioning a place is (food, safety), by repute.
fn interesting(r: &Run, w: &World, b: i64) -> f64 {
    let bu = b as usize;
    let wb = &r.snap.sim.world.b;
    (decide::expected_stock(r, bu, false, false) / 300.0).min(1.0)
        + if w.safe_places.contains_key(&b) { 1.5 } else { 0.0 }
        + if wb.hens.data[bu] > 0 { 0.5 } else { 0.0 }
        + if wb.well.data[bu] { 0.5 } else { 0.0 }
}

/// `Social._tell`: a place `i` knows of, and that the dead go by sound.
fn tell(r: &mut Run, w: &mut World, g: &mut Generator, i: usize, j: usize, via: &str, t: &mut Tally) -> Result<()> {
    let places: Vec<(i64, f64)> = w.known(r, i).iter().map(|&c| (c, interesting(r, w, c))).collect();
    if places.iter().any(|x| x.1 >= 0.5) {
        let mut u = g.random() * places.iter().map(|x| x.1).sum::<f64>();
        let pick = places.iter().find(|x| {
            u -= x.1;
            u < 0.0
        });
        let &(c, worth) = pick.unwrap_or_else(|| places.iter().rfind(|x| x.1 > 0.0).unwrap());
        if decide::learn_quiet(r, w, j, c) {
            t.told += 1;
            if via != "talk" || worth >= 1.5 {
                r.log(Ev::new("learn").i("a", j as i64).i("bld", c).s("via", via).i("b", i as i64));
            }
        }
    }
    let knows = &r.snap.sim.H.knows_sound_rule.data;
    if knows[i] && !knows[j] && g.random() < 0.5 {
        r.snap.sim.H.knows_sound_rule.data[j] = true;
        t.rules_learned += 1;
        r.log(Ev::new("learn_rule").i("a", j as i64).i("b", i as i64).s("via", via));
    }
    Ok(())
}

// ------------------------------------------------------------------ children

/// `Sim._strays`: young children outdoors with nobody leading them: taken along by a grown-up
/// close by (their own first; no more than three strangers' children each), or they make for the
/// nearest door on their own.
fn strays(r: &mut Run, w: &mut Option<World>, g: &mut Generator, t: &mut Tally) -> Result<()> {
    let (lost, grown) = {
        let s = &r.snap.sim;
        let h = &s.H;
        let out = |p: usize| h.alive.data[p] && h.mode.data[p] == M_WALK;
        let n = h.n as usize;
        // (an ordinary day has no strays: a child walked to school and not yet at the door)
        let lost: Vec<usize> = (0..n)
            .filter(|&p| {
                out(p)
                    && h.dependent.data[p]
                    && h.mobile.data[p]
                    && h.aware.data[p]
                    && !h.moving.data[p]
                    && s.actions.tow.data[p] < 0
            })
            .collect();
        if lost.is_empty() {
            return Ok(());
        }
        let grown: Vec<usize> = (0..n)
            .filter(|&p| out(p) && !h.dependent.data[p] && h.age.data[p] >= 16 && h.aware.data[p] && h.rode.data[p] < 0)
            .collect();
        (lost, grown)
    };
    let mut load: HashMap<i32, usize> = HashMap::default();
    for &l in r.snap.sim.actions.tow.data.iter().filter(|&&l| l >= 0) {
        *load.entry(l).or_default() += 1;
    }
    for c in lost {
        let ci = c as i64;
        let (x, y) = (f1(&r.snap.sim.H.x, c), f1(&r.snap.sim.H.y, c));
        if let Err(at) = r.snap.sim._stray_logged.0.binary_search(&ci) {
            r.snap.sim._stray_logged.0.insert(at, ci);
            r.log(Ev::new("stranded").i("a", ci).i("x", x.round() as i64).i("y", y.round() as i64));
        }
        let h = &r.snap.sim.H;
        let mut taker: Option<(usize, bool, f64)> = None;
        for &p in &grown {
            let d = (f1(&h.x, p) - x).hypot(f1(&h.y, p) - y);
            let fam = h.hh.data[p] == h.hh.data[c];
            if d >= FOUND_M || !h.alive.data[p] || !(fam || load.get(&(p as i32)).copied().unwrap_or(0) < 3) {
                continue;
            }
            if taker.is_none_or(|(_, f, bd)| (fam && !f) || (fam == f && d < bd)) {
                taker = Some((p, fam, d));
            }
        }
        let Some((p, fam, _)) = taker else {
            let w = world(r, w)?;
            let b = decide::nearest_shelter(r, w, c, false)?;
            if b >= 0 {
                let wb = &r.snap.sim.world.b;
                let d = (f1(&wb.x, b as usize) - x).hypot(f1(&wb.y, b as usize) - y);
                if d < CHILD_WALK_M {
                    let mut dt = decide::Tally::default();
                    decide::travel(r, w, g, c, decide::Dest::B(b), false, false, &mut dt)?;
                    t.sheltering += 1;
                }
            }
            continue;
        };
        // (someone led by another goes where that one goes, and so does the child)
        *load.entry(p as i32).or_default() += 1;
        {
            let s = &mut r.snap.sim;
            let h = &mut s.H;
            h.moving.data[c] = true;
            h.rode.data[c] = -1;
            h.target_b.data[c] = h.target_b.data[p];
            h.dest_x.data[c] = h.dest_x.data[p];
            h.dest_y.data[c] = h.dest_y.data[p];
        }
        let known = world(r, w)?;
        decide::lead(r, known, p, c);
        let gid = i64::from(r.snap.sim.H.group.data[p]);
        if gid >= 0 && gid != i64::from(r.snap.sim.H.group.data[c]) {
            let w = world(r, w)?;
            if super::rule::grp(r, w, gid).is_some_and(|x| x.kind != "raid") {
                decide::join_quiet(r, w, gid, c)?;
            }
        }
        let mut ev = Ev::new("found_child").i("a", p as i64).i("b", ci);
        if fam {
            ev = ev.raw("family", "true".into());
        }
        r.log(ev);
        owe(r, c, p, "found me");
        trust_adjust(r, ci, p as i64, 3.0, "found me")?;
        t.found += 1;
    }
    Ok(())
}

/// `Sim._guardians`: children under 13 stay with their own. One with a grown-up of the household
/// in the same building or car is in that grown-up's group; one with nobody of their own there is
/// taken in by the group sheltering with them, so they share its food.
fn guardians(r: &mut Run, w: &mut Option<World>, t: &mut Tally) -> Result<()> {
    if r.snap.sim.social.groups.0.is_empty() {
        return Ok(());
    }
    let mut joins: Vec<(usize, i64, bool)> = vec![];
    {
        let s = &r.snap.sim;
        let h = &s.H;
        let kinds: HashMap<i64, &str> = s.social.groups.0.iter().map(|(k, x)| (*k, x.kind.as_str())).collect();
        // (a place: a building, or a car)
        let place = |p: usize| {
            if h.b.data[p] >= 0 {
                Some((0, h.b.data[p]))
            } else if h.veh.data[p] >= 0 {
                Some((1, h.veh.data[p]))
            } else {
                None
            }
        };
        let mut own: HashMap<(i32, (i32, i32)), i64> = HashMap::default();
        let mut groups: HashMap<i32, BTreeMap<i64, usize>> = HashMap::default();
        let mut kids = vec![];
        for p in 0..h.n as usize {
            if !h.alive.data[p] || h.mode.data[p] == M_ESCAPED {
                continue;
            }
            let Some(at) = place(p) else { continue };
            // (a child who knows nothing of all this is where they always are at this hour)
            if h.age.data[p] < 13 {
                if h.aware.data[p] && recovery::life(s, p) != recovery::ORDINARY {
                    kids.push((p, at));
                }
            } else if h.age.data[p] >= 16 && !h.dependent.data[p] {
                let gid = i64::from(h.group.data[p]);
                own.entry((h.hh.data[p], at)).or_insert(gid);
                if at.0 == 0 && kinds.get(&gid).is_some_and(|&k| k != "raid") {
                    *groups.entry(at.1).or_default().entry(gid).or_default() += 1;
                }
            }
        }
        for (k, at) in kids {
            let mine = i64::from(h.group.data[k]);
            if let Some(&gid) = own.get(&(h.hh.data[k], at)) {
                if gid >= 0 && gid != mine && kinds.get(&gid).is_some_and(|&x| x != "raid") {
                    joins.push((k, gid, false));
                }
            } else if at.0 == 0 {
                let Some(gs) = groups.get(&at.1).filter(|gs| !gs.contains_key(&mine)) else { continue };
                let most = gs.values().max().unwrap();
                joins.push((k, *gs.iter().find(|x| x.1 == most).unwrap().0, true));
            }
        }
    }
    for (k, gid, stranger) in joins {
        let w = world(r, w)?;
        if super::rule::grp(r, w, gid).is_none() {
            continue; // (its last member a child who went to another)
        }
        decide::join_quiet(r, w, gid, k)?;
        t.guarded += 1;
        let ki = k as i64;
        if !stranger {
            continue;
        }
        if let Err(at) = r.snap.sim._taken_in.0.binary_search(&ki) {
            r.snap.sim._taken_in.0.insert(at, ki);
            t.taken_in += 1;
            let l = super::rule::grp(r, w, gid).unwrap().leader;
            let mut ev = Ev::new("took_in");
            if r.snap.sim.H.alive.data[l as usize] {
                ev = ev.i("a", l);
            }
            let b = i64::from(r.snap.sim.H.b.data[k]);
            r.log(ev.i("b", ki).i("bld", b).raw("child", "true".into()));
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ nights out, doors held

/// `Sim._car_shelter`: outside at night with no door that will open: spend it locked in a car
/// left on the road.
fn car_shelter(r: &mut Run, w: &mut Option<World>, t: &mut Tally) -> Result<()> {
    let s = &r.snap.sim;
    let h = &s.H;
    let out: Vec<usize> = (0..h.n as usize)
        .filter(|&p| {
            h.alive.data[p]
                && h.aware.data[p]
                && h.mode.data[p] == M_WALK
                && !h.moving.data[p]
                && !h.dependent.data[p]
                && s.actions.tow.data[p] < 0
                && s.threat.data[p] < 1.0
        })
        .collect();
    if out.is_empty() {
        return Ok(());
    }
    let mut free: Vec<usize> = (0..s.V.n as usize)
        .filter(|&v| s.V.state.data[v] == V_ABANDONED && !s.V.occ.0.iter().any(|(k, _)| *k == v as i64))
        .collect();
    if free.is_empty() {
        return Ok(());
    }
    let w = world(r, w)?;
    for p in out {
        let (x, y) = (f1(&r.snap.sim.H.x, p), f1(&r.snap.sim.H.y, p));
        let b = decide::nearest_shelter(r, w, p, false)?;
        let door = b >= 0 && {
            let wb = &r.snap.sim.world.b;
            (f1(&wb.x, b as usize) - x).hypot(f1(&wb.y, b as usize) - y) < 400.0
        };
        if door && w.refused(r, p).len() < 3 {
            continue;
        }
        let s = &r.snap.sim;
        let with: Vec<usize> = (0..s.H.n as usize)
            .filter(|&f| s.actions.tow.data[f] == p as i32 && s.H.alive.data[f] && s.H.mode.data[f] == M_WALK)
            .collect();
        let near = free
            .iter()
            .enumerate()
            .filter(|(_, &v)| with.len() < super::routine::seats(s.V.kind.data[v]))
            .map(|(k, &v)| (k, (f1(&s.V.x, v) - x).hypot(f1(&s.V.y, v) - y)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let Some((k, _)) = near.filter(|n| n.1 <= 250.0) else { continue };
        let v = free.remove(k);
        let s = &mut r.snap.sim;
        let party: Vec<usize> = std::iter::once(p).chain(with.iter().copied()).collect();
        s.V.occ.0.push((v as i64, party.iter().map(|&q| q as i64).collect()));
        for &q in &party {
            s.actions.tow.data[q] = -1;
            s.H.rode.data[q] = -1;
            s.H.veh.data[q] = v as i32;
            s.H.mode.data[q] = M_VEHICLE;
            s.H.moving.data[q] = false;
            s.H.target_b.data[q] = -1;
            s.H.x.data[q] = s.V.x.data[v];
            s.H.y.data[q] = s.V.y.data[v];
        }
        s.H.action.data[p] = A_WAIT_CAR;
        s.H.action_tick.data[p] = s.tick as i32;
        s.H.decide_now.data[p] = false;
        s.H.next_decide.data[p] = (s.tick + 72) as i32;
        let (vx, vy, fuel) = (f1(&s.V.x, v), f1(&s.V.y, v), s.V.fuel.data[v].round() as i64);
        let place = super::emit::describe_place(r, vx, vy);
        let mut ev = Ev::new("car_shelter").i("a", p as i64).i("v", v as i64);
        if !with.is_empty() {
            ev = ev.raw("people", format!("{with:?}"));
        }
        r.log(ev.i("fuel", fuel).s("place", &place));
        t.car_nights += 1;
    }
    Ok(())
}

/// `Sim._doors`: when time is up, the one holding a door pays for it, or doesn't.
fn doors(r: &mut Run, w: &mut Option<World>, g: &mut Generator, t: &mut Tally) -> Result<()> {
    let tick = r.snap.sim.tick;
    for (b, (p, _, others)) in r.snap.sim.door_holders.0.clone() {
        let (bu, pu) = (b as usize, p as usize);
        let h = &r.snap.sim.H;
        let there = h.alive.data[pu] && i64::from(h.b.data[pu]) == b;
        if tick < i64::from(r.snap.sim.b_hold_until.data[bu]) {
            if there {
                continue;
            }
            r.snap.sim.b_hold_until.data[bu] = tick as i32;
        }
        r.snap.sim.door_holders.0.retain(|x| x.0 != b);
        let h = &r.snap.sim.H;
        let got_out: Vec<usize> =
            others.iter().map(|&q| q as usize).filter(|&q| h.alive.data[q] && i64::from(h.b.data[q]) != b).collect();
        // the dead at the door, or in already; none any more, and they walk away from it
        let z = &r.snap.sim.Z;
        let near = |at_door: bool| {
            (0..z.n as usize).find(|&k| {
                z.alive.data[k]
                    && z.state.data[k] != Z_CONTAINED
                    && if at_door {
                        z.state.data[k] == Z_PRESS && i64::from(z.tb.data[k]) == b
                    } else {
                        i64::from(z.b.data[k]) == b
                    }
            })
        };
        let outcome = if !h.alive.data[pu] {
            "died"
        } else if let Some(zz) = near(true).or_else(|| near(false)).filter(|_| there) {
            let u = g.random();
            if u < 0.5 {
                let how = if r.snap.sim.Z.kind.data[zz] == BRUTE {
                    Wound::Crushed
                } else {
                    encounter::teeth_or_nails(g, r.cfg.f_opt("encounter.bite_share", 0.6)?)
                };
                outcome::kill_by(r, g, w, pu, zz as i64, how)?;
                "died"
            } else if u < 0.75 && !r.snap.sim.H.infected.data[pu] {
                encounter::bite(r, g, pu, zz as i64, false)?;
                if r.snap.sim.H.alive.data[pu] {
                    "bitten"
                } else {
                    "died"
                }
            } else {
                "lived"
            }
        } else {
            "lived"
        };
        t.doors += 1;
        r.log(
            Ev::new("held_door_end")
                .i("a", p)
                .i("bld", b)
                .s("outcome", outcome)
                .raw("got_out", format!("{:?}", &got_out[..got_out.len().min(20)]))
                .i("n_out", got_out.len() as i64),
        );
        for q in got_out {
            owe(r, q, pu, "held the door");
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ making a building whole

/// `Restore.hourly` (opt-in, `restore.on`): people back inside a broken-into building rehang and
/// board its door. Its dice are its own (`sim.restore.rng`).
fn restore(r: &mut Run, t: &mut Tally) -> Result<()> {
    let mut g = Generator::from_state(r.snap.sim.restore.rng.into());
    for b in r.snap.sim.restore.jobs.0.iter().map(|x| x.0).collect::<Vec<_>>() {
        restore_work(r, &mut g, b, t)?;
    }
    r.snap.sim.restore.rng = g.state().into();
    let s = &r.snap.sim;
    let re = &s.restore;
    let dead_there = |b: usize| s.z_in_b.data[b] > 0 || s.b_pressure.data[b] > 0;
    let mut starts = vec![];
    for b in 0..s.world.n_b as usize {
        let bi = b as i64;
        if !s.b_breached.data[b]
            || i64::from(s.b_occ.data[b]) < re.min_hands
            || dead_there(b)
            || re.jobs.0.iter().any(|x| x.0 == bi)
            || re.tried.0.iter().any(|x| x.0 == bi && s.tick - x.1 < re.cooldown)
        {
            continue;
        }
        let h = &s.H;
        let here: Vec<usize> = (0..h.n as usize)
            .filter(|&p| h.alive.data[p] && h.b.data[p] == b as i32 && h.mode.data[p] == M_INSIDE)
            .collect();
        let crew: Vec<usize> =
            here.iter().copied().filter(|&p| h.age.data[p] >= 16 && h.injury.data[p] < 6.0).collect();
        if (crew.len() as i64) < re.min_hands {
            continue;
        }
        let lead = handiest(r, &crew);
        if f1(&h.mechanic, lead) >= re.min_skill && f1(&s.world.b.food, b) >= re.min_food_days * here.len() as f64 {
            starts.push((bi, lead, crew));
        }
    }
    for (b, lead, crew) in starts {
        r.log(Ev::new("restore_start").i("a", lead as i64).i("bld", b).raw("people", format!("{crew:?}")));
        let job = RestoreJobsVal {
            t0: r.snap.sim.tick,
            lead: lead as i64,
            crew: crew.into_iter().map(|p| p as i64).collect(),
        };
        r.snap.sim.restore.jobs.0.push((b, job));
    }
    Ok(())
}

fn handiest(r: &Run, crew: &[usize]) -> usize {
    decide::first_max(&crew.iter().map(|&p| (p, f1(&r.snap.sim.H.mechanic, p))).collect::<Vec<_>>())
}

fn restore_work(r: &mut Run, g: &mut Generator, b: i64, t: &mut Tally) -> Result<()> {
    let bu = b as usize;
    let s = &r.snap.sim;
    let job = s.restore.jobs.0.iter().find(|x| x.0 == b).unwrap().1.clone();
    let here: Vec<usize> = job
        .crew
        .iter()
        .map(|&p| p as usize)
        .filter(|&p| s.H.alive.data[p] && i64::from(s.H.b.data[p]) == b && s.H.mode.data[p] == M_INSIDE)
        .collect();
    let why = if s.z_in_b.data[bu] > 0 || s.b_pressure.data[bu] > 0 {
        "the undead came"
    } else if (here.len() as i64) < s.restore.min_hands {
        "the crew left"
    } else {
        ""
    };
    let mut fail = why;
    let took = s.tick - job.t0;
    if fail.is_empty() {
        let (x, y) = (f1(&s.world.b.x, bu), f1(&s.world.b.y, bu));
        encounter::noise(r, "hammering", x, y, b, job.lead)?;
        if took < r.snap.sim.restore.hours * 12 {
            return Ok(());
        }
        let lead = if here.contains(&(job.lead as usize)) { job.lead as usize } else { handiest(r, &here) };
        let re = &r.snap.sim.restore;
        let p = (re.p_base + re.p_per_skill * (f1(&r.snap.sim.H.mechanic, lead) - re.min_skill)).clamp(0.1, 0.95);
        if g.random() >= p {
            fail = "the work did not hold";
        } else {
            let s = &mut r.snap.sim;
            s.b_breached.data[bu] = false;
            s.b_open.data[bu] = false;
            s.b_hp.data[bu] = s.b_hp.data[bu].max((f1(&s.world.b.hp, bu) * s.restore.hp_frac) as f32);
            s.restore.done += 1;
            t.restored += 1;
            r.log(
                Ev::new("restored")
                    .i("a", lead as i64)
                    .i("bld", b)
                    .raw("people", format!("{here:?}"))
                    .f("hours", crate::init::py::py_round(took as f64 / 12.0, 1)),
            );
        }
    }
    let tick = r.snap.sim.tick;
    let re = &mut r.snap.sim.restore;
    re.jobs.0.retain(|x| x.0 != b);
    if !fail.is_empty() {
        re.failed += 1;
        match re.tried.0.iter_mut().find(|x| x.0 == b) {
            Some(x) => x.1 = tick,
            None => re.tried.0.push((b, tick)),
        }
        r.log(Ev::new("restore_failed").i("a", job.lead).i("bld", b).s("why", fail));
    }
    Ok(())
}

// ------------------------------------------------------------------ radio

/// Someone who can talk as well as listen: a two-way of their own, or the building's.
pub(crate) fn two_way(r: &Run, p: usize) -> bool {
    let h = &r.snap.sim.H;
    h.radio.data[p] >= 2 || (h.b.data[p] >= 0 && r.snap.sim.world.b.radio.data[h.b.data[p] as usize] >= 2)
}

/// `Social.radio_hour`, at 20:00: enclaves broadcast, and those apart check in with each other.
fn radio_hour(r: &mut Run, w: &mut Option<World>, g: &mut Generator, t: &mut Tally) -> Result<()> {
    let tick = r.snap.sim.tick;
    let on_air: Vec<i64> =
        r.snap.sim.social.groups.0.iter().filter(|(_, x)| x.kind == "enclave" && x.broadcast).map(|x| x.0).collect();
    let listeners: Vec<usize> = if on_air.is_empty() {
        vec![]
    } else {
        let s = &r.snap.sim;
        let h = &s.H;
        (0..h.n as usize)
            .filter(|&p| {
                let set = h.b.data[p] >= 0 && s.world.b.radio.data[h.b.data[p] as usize] >= 1;
                h.alive.data[p]
                    && h.mode.data[p] != M_ESCAPED
                    && h.aware.data[p]
                    && !h.asleep.data[p]
                    && (h.radio.data[p] >= 1 || set)
            })
            .collect()
    };
    for gid in on_air {
        let w = world(r, w)?;
        let gr = super::rule::grp(r, w, gid).unwrap();
        let (b, l, gate) = (gr.base_b, gr.leader as usize, gr.gate_skill);
        let bu = b as usize;
        let s = &r.snap.sim;
        // the set in the building needs power; a handheld needs batteries
        let own = s.H.radio.data[l] >= 2 && super::rule::at(r, l, b);
        if !s.util.b_power.data[bu] && !s.b_gen_on.data[bu] && !own {
            super::rule::grp_mut(r, w, gid).broadcast = false;
            r.log(Ev::new("broadcast_lost").i("g", gid).i("a", l as i64).i("bld", b));
            continue;
        }
        // somebody has to be there to talk
        let voice = super::rule::alive_members(r, gr)
            .into_iter()
            .any(|m| super::rule::at(r, m, b) && !s.H.asleep.data[m] && !s.H.dependent.data[m]);
        if !voice {
            continue;
        }
        // a leader who would deal with strangers says what there is to trade for (one who means
        // to rob whoever comes says so too: nobody can hear the difference)
        let open = f1(&s.H.compassion, l) >= OPEN_HANDED || f1(&s.H.violence, l) >= 7.5;
        let spare = surplus::spare(r, w, gid).max(0.0) as i64;
        let (mut n, mut first) = (0, 0);
        for &p in &listeners {
            // not everyone is tuned in on a given night
            if g.random() >= 0.25 || i64::from(r.snap.sim.H.group.data[p]) == gid {
                continue;
            }
            n += i64::from(decide::learn_quiet(r, w, p, b));
            let knew = surplus::heard(r, p, b).is_some_and(|x| x.1 > 0);
            if open && surplus::hear(r, p, b, (tick, spare, l as i64)) {
                t.told_of_surplus += 1;
                first += i64::from(!knew && spare > 0);
            }
        }
        if n + first > 0 {
            t.broadcasts += 1;
            let mut ev = Ev::new("broadcast").i("g", gid).i("a", l as i64).i("bld", b).i("heard", n).f("gate", gate);
            if first > 0 {
                ev = ev.i("spare", spare).i("told", first);
            }
            r.log(ev);
        }
    }
    // two-way pairs: family or trusted contacts apart from each other
    for (a, b) in r.snap.sim.social.radio_pairs.0.clone() {
        let (au, bu) = (a as usize, b as usize);
        let there =
            |r: &Run, p: usize| r.snap.sim.H.alive.data[p] && r.snap.sim.H.mode.data[p] != M_ESCAPED && two_way(r, p);
        if !there(r, au) || !there(r, bu) {
            // one end stops answering: the other is left listening to static, and doesn't know why
            // (`why` is the log's, not theirs)
            for (x, y) in [(au, bu), (bu, au)] {
                let key = (x as i64, y as i64);
                let silent = r.snap.sim.social._silent.get_or_insert_with(|| Set(vec![]));
                let Err(at) = silent.0.binary_search(&key) else { continue };
                if there(r, x) {
                    r.snap.sim.social._silent.as_mut().unwrap().0.insert(at, key);
                    let h = &r.snap.sim.H;
                    let why = if !h.alive.data[y] {
                        "dead"
                    } else if h.mode.data[y] == M_ESCAPED {
                        "escaped"
                    } else {
                        "batteries"
                    };
                    r.log(Ev::new("radio_silent").i("a", key.0).i("b", key.1).s("why", why));
                }
            }
            continue;
        }
        if trust_now(r, au, bu)? < 2.5 || trust_now(r, bu, au)? < 2.5 {
            continue; // stopped answering
        }
        let w = world(r, w)?;
        for (x, y) in [(au, bu), (bu, au)] {
            tell(r, w, g, x, y, "radio", t)?;
        }
        for (x, y) in [(au, bu), (bu, au)] {
            // where they are is the first thing they say
            let at = i64::from(r.snap.sim.H.b.data[x]);
            if at >= 0 && decide::learn_quiet(r, w, y, at) {
                r.log(Ev::new("learn").i("a", y as i64).i("bld", at).s("via", "radio").i("b", x as i64));
            }
            trust_adjust(r, x as i64, y as i64, 0.15, "radio")?;
        }
        t.check_ins += 1;
    }
    Ok(())
}

/// The hourly calls for help over the radio, from places the dead are closing in on.
fn calls_for_help(r: &mut Run, t: &mut Tally) {
    let tick = r.snap.sim.tick;
    let tpd = r.snap.sim.ticks_per_day;
    let mut calls = vec![];
    {
        let s = &r.snap.sim;
        let h = &s.H;
        for (gid, gr) in &s.social.groups.0 {
            let l = gr.leader as usize;
            let b = h.b.data[l];
            if !h.alive.data[l] || h.asleep.data[l] || b < 0 || h.mode.data[l] != M_INSIDE || !two_way(r, l) {
                continue;
            }
            let bu = b as usize;
            let c = decide::cell(r, f1(&s.world.b.x, bu), f1(&s.world.b.y, bu));
            let last = s._last_call.as_ref().and_then(|d| d.0.iter().find(|x| x.0 == i64::from(b)).map(|x| x.1));
            let z = decide::z_far(r, c);
            let again = calls.iter().any(|x: &(i64, usize, i64, i64)| x.2 == i64::from(b));
            if z > CALL_AT && !again && last.is_none_or(|at| tick - at > 3 * tpd) {
                calls.push((*gid, l, i64::from(b), z));
            }
        }
    }
    for (gid, l, b, z) in calls {
        let s = &mut r.snap.sim;
        s.help_calls.push(SimHelpCallsItem { tick, caller: l as i64, b });
        let last = &mut s._last_call.get_or_insert_with(|| Dict(vec![])).0;
        match last.iter_mut().find(|x| x.0 == b) {
            Some(x) => x.1 = tick,
            None => last.push((b, tick)),
        }
        let un = &mut s._unanswered.get_or_insert_with(|| Dict(vec![])).0;
        let n = match un.iter_mut().find(|x| x.0 == b) {
            Some(x) => {
                x.1 += 1; // (reset when someone comes)
                x.1
            }
            None => {
                un.push((b, 1));
                1
            }
        };
        let mut ev = Ev::new("radio_help").i("a", l as i64).i("bld", b).i("zombies_near", z);
        if n > 1 {
            ev = ev.i("again", n);
        }
        r.log(ev);
        t.calls += 1;
        let h = &mut r.snap.sim.H;
        for p in 0..h.n as usize {
            if h.alive.data[p]
                && h.aware.data[p]
                && !h.asleep.data[p]
                && h.radio.data[p] >= 2
                && p != l
                && i64::from(h.group.data[p]) != gid
            {
                h.decide_now.data[p] = true;
            }
        }
    }
}

/// Relatives under one roof who trust each other keep one group: the one that is on its own, or
/// whose own few are all here, joins the family's larger one. (Those who learned of the outbreak
/// minutes apart, or found each other days later, stayed strangers to each other's plans.)
fn families(r: &mut Run, w: &mut Option<World>, t: &mut Tally) -> Result<()> {
    let mut pairs: Vec<(usize, usize)> = vec![];
    for p in 0..r.snap.sim.H.n as usize {
        let here = |r: &Run, q: usize| {
            let h = &r.snap.sim.H;
            h.alive.data[q] && h.aware.data[q] && h.b.data[q] >= 0 && h.mode.data[q] == M_INSIDE
        };
        if !here(r, p) || r.snap.sim.H.group.data[p] < 0 {
            continue;
        }
        for q in perceive::family_of(r, p) {
            let h = &r.snap.sim.H;
            let (gp, gq) = (h.group.data[p], h.group.data[q]);
            if here(r, q) && h.b.data[p] == h.b.data[q] && gp != gq && (gq < 0 || p < q) {
                pairs.push((p, q));
            }
        }
    }
    if pairs.is_empty() {
        return Ok(());
    }
    let w = world(r, w)?;
    for (p, q) in pairs {
        // (an earlier pair may have brought these two together, or ended a group)
        let group = |r: &Run, x: usize| i64::from(r.snap.sim.H.group.data[x]);
        let (gp, gq) = (group(r, p), group(r, q));
        let kind = |gid: i64| super::rule::grp(r, w, gid).is_some_and(|x| x.kind == "family");
        if gp == gq || gp < 0 || !kind(gp) || (gq >= 0 && !kind(gq)) {
            continue;
        }
        let members = |gid: i64, x: usize| match super::rule::grp(r, w, gid) {
            Some(g) => g.members.iter().map(|&m| m as usize).filter(|&m| r.snap.sim.H.alive.data[m]).collect(),
            None => vec![x],
        };
        let (of_p, of_q) = (members(gp, p), members(gq, q));
        // (the smaller moves; of two alike, the one that formed later)
        let q_moves = gq < 0 || (of_q.len(), -gq) < (of_p.len(), -gp);
        let (movers, to) = if q_moves { (of_q, gp) } else { (of_p, gq) };
        let grp = super::rule::grp(r, w, to).expect("a group");
        let (leader, base) = (grp.leader as usize, grp.base_b);
        let b = r.snap.sim.H.b.data[p];
        let tied = |m: usize| {
            let s = &r.snap.sim;
            s.H.b.data[m] != b
                || s.actions.isolated.data[m]
                || s.intents.of.0.iter().any(|x| x.0 == m as i64)
                || (base >= 0 && super::scarcity::barred_from(r, m, base))
        };
        if movers.iter().any(|&m| tied(m)) {
            continue;
        }
        let (mover, kin) = if q_moves { (q, p) } else { (p, q) };
        let mut trusted = true;
        for (a, c) in [(mover, leader), (leader, mover), (mover, kin), (kin, mover)] {
            trusted &= a == c || decide::trust(r, w, a, c)? >= KIN_TRUST;
        }
        if !trusted {
            continue;
        }
        // (whoever led them comes last: nobody takes over for a moment)
        let led = if q_moves { gq } else { gp };
        let old = super::rule::grp(r, w, led).map(|g| g.leader as usize);
        for m in movers.iter().copied().filter(|&m| Some(m) != old).chain(old) {
            decide::join_group(r, w, to, m)?;
        }
        t.families_joined += 1;
    }
    Ok(())
}
