//! Parents and young children who are not together: where the children wait, the word that is left when somebody
//! takes them on, and how it reaches those who look for them.
//!
//! An outbreak that becomes known on a school day finds most children away from home. Whoever comes for one of theirs
//! takes them along, alarm or no alarm ([`gather`]). A child waits where their own people would come for them, for as
//! long as a grown-up stays there too ([`waiting`]); whoever goes on with other people's children leaves word where to
//! ([`leave_word`]). A parent looks first where the child was when they learned of it all, then where they hear the
//! child has gone, from those who stayed or over the phone; where nobody can tell them, they go home ([`place`]).
//! Nobody ever knows a whereabouts they have not seen or been told.

use super::decide::{self, World};
use super::encounter::{M_INSIDE, M_VEHICLE};
use super::outcome::M_ESCAPED;
use super::{emit, news, perceive, recovery, routine, Ev, Run};
use crate::error::Result;
use crate::rng::Generator;
use crate::state::codec::Dict;
use crate::state::generated::Sim;

/// A child of theirs under this age is looked for as a child (as [`decide::family_apart`] has it).
pub(super) const YOUNG: i16 = 16;
/// ...and under this age stays with whoever minds them.
const MINDED: i16 = 13;
/// Old enough to answer a phone and say where they are.
const ANSWERS: i16 = 10;
/// Nobody knows any more: home, then, and wait.
const NO_IDEA: i64 = -1;
/// They were taken out of the county.
const OUT_OF_COUNTY: i64 = -2;

/// Ticks between the moments of the plans that are looked at.
const SCAN: i64 = 6;
/// The hour of the morning when they go and look again.
const AGAIN: f64 = 8.0;

type Pairs = Dict<(i64, i64), i64>;

fn get(d: &Option<Pairs>, k: (i64, i64)) -> Option<i64> {
    let d = &d.as_ref()?.0;
    d.binary_search_by_key(&k, |x| x.0).ok().map(|at| d[at].1)
}

fn put(d: &mut Option<Pairs>, k: (i64, i64), v: i64) {
    let d = &mut d.get_or_insert_with(|| Dict(vec![])).0;
    match d.binary_search_by_key(&k, |x| x.0) {
        Ok(at) => d[at].1 = v,
        Err(at) => d.insert(at, (k, v)),
    }
}

/// The outbreak has reached `p`'s days.
fn in_it(r: &Run, p: usize) -> bool {
    r.snap.sim.H.aware.data[p] && recovery::life(&r.snap.sim, p) != recovery::ORDINARY
}

/// The grown-ups of the family a child lives with.
fn own_people(r: &Run, k: usize) -> impl Iterator<Item = usize> + '_ {
    let h = &r.snap.sim.H;
    h.hh_members[h.hh.data[k] as usize].iter().map(|&q| q as usize).filter(move |&q| {
        q != k && h.age.data[q] >= 18 && !h.dependent.data[q] && h.alive.data[q] && perceive::is_kin(r, q, k)
    })
}

/// The young children of the family `i` lives with.
fn own_young(r: &Run, i: usize) -> impl Iterator<Item = usize> + '_ {
    let h = &r.snap.sim.H;
    h.hh_members[h.hh.data[i] as usize]
        .iter()
        .map(|&m| m as usize)
        .filter(move |&m| m != i && h.age.data[m] < YOUNG && h.alive.data[m] && perceive::is_kin(r, i, m))
}

/// Where the week's plans had `m` at `tick`, home if on the road.
fn planned(r: &Run, m: usize, tick: i64) -> i32 {
    match r.plans.as_deref().map(|p| p.want(m, tick).0) {
        Some(routine::Loc::In(b)) => b,
        _ => r.snap.sim.H.home.data[m],
    }
}

/// `i` has had `m` with them since the outbreak reached them. That another parent has is no news to `i`: they go on
/// looking where they would until they see the child or are told. (A save of engine 14 or 15 only says that one of the
/// family has.)
fn had(s: &Sim, i: i64, m: i64) -> bool {
    get(&s.reunited, (i, m)).is_some() || s.rejoined.as_ref().is_some_and(|x| x.0.binary_search(&m).is_ok())
}

/// Where `i` would look for `m`, a young child of the family: where they have heard the child is; else where the
/// child was when `i` learned of the outbreak, if `i` has not had the child with them since; else home. None: the days
/// are ordinary for `i`, or `m` is no young child of theirs.
pub(super) fn place(r: &Run, i: usize, m: usize) -> Option<i32> {
    let s = &r.snap.sim;
    if !in_it(r, i) || s.H.age.data[m] >= YOUNG || s.H.age.data[i] < 18 || !perceive::is_kin(r, i, m) {
        return None;
    }
    let home = s.H.home.data[m];
    Some(match get(&s.whereabouts, (i as i64, m as i64)) {
        Some(b) if b >= 0 => b as i32,
        Some(_) => home,
        None if had(s, i as i64, m as i64) => home,
        None => planned(r, m, i64::from(s.H.aware_tick.data[i])),
    })
}

/// Has `i` heard that `m` is out of the county?
pub(super) fn is_out(r: &Run, i: usize, m: usize) -> bool {
    get(&r.snap.sim.whereabouts, (i as i64, m as i64)) == Some(OUT_OF_COUNTY)
}

/// Is there a place, other than where they are, where `i` would look for a young child of theirs who is not with them?
pub(super) fn has_a_lead(r: &Run, i: usize) -> bool {
    let h = &r.snap.sim.H;
    h.age.data[i] >= 18
        && !h.dependent.data[i]
        && in_it(r, i)
        && own_young(r, i).any(|m| is_missed(r, i, m) && place(r, i, m).is_some_and(|b| b >= 0 && b != h.b.data[i]))
}

/// Whether `i` would go and look for `m`, one of their own under 16: not with them, not out of the county as far as they
/// have heard, and not out for an ordinary day.
pub(super) fn is_missed(r: &Run, i: usize, m: usize) -> bool {
    let h = &r.snap.sim.H;
    h.mode.data[m] != M_ESCAPED
        && !decide::seen_with(r, i, m)
        && !(h.aware.data[m] && recovery::life(&r.snap.sim, m) == recovery::ORDINARY)
        && !is_out(r, i, m)
}

/// `p` is where young children of theirs are who know of the outbreak: they hear of it from them if they had not, and
/// the children go with them from now on, whoever took them in meanwhile.
pub(super) fn gather(r: &mut Run, w: &mut World, p: usize) -> Result<()> {
    perceive::kin_ready(r);
    let h = &r.snap.sim.H;
    let b = h.b.data[p];
    let aware = h.aware.data[p];
    if b < 0
        || h.age.data[p] < 18
        || h.dependent.data[p]
        || h.asleep.data[p]
        || h.mode.data[p] != M_INSIDE
        || (aware && !in_it(r, p))
    {
        return Ok(());
    }
    let mine = h.group.data[p];
    let kids: Vec<usize> = own_young(r, p)
        .filter(|&k| {
            h.b.data[k] == b
                && h.mode.data[k] == M_INSIDE
                && in_it(r, k)
                && !(mine >= 0 && h.group.data[k] == mine)
                && !r.snap.sim.actions.isolated.data[k]
        })
        .collect();
    if kids.is_empty() {
        return Ok(());
    }
    if mine >= 0 {
        if decide::group_of(r, w, p).is_some_and(|x| x.kind != "raid") {
            for k in kids {
                decide::join_quiet(r, w, i64::from(mine), k)?;
            }
        }
        return Ok(());
    }
    let hh = r.snap.sim.H.hh.data[p];
    for &k in &kids {
        let led_by = decide::group_of(r, w, k).map_or(-1, |x| x.leader);
        if led_by >= 0 && r.snap.sim.H.hh.data[led_by as usize] != hh {
            decide::leave_group(r, w, k, true, "")?;
        }
    }
    if aware {
        emit::family_group(r, p, emit::Src::local(perceive::HOW_TOLD));
    } else {
        // (it brings the family together)
        let src = emit::Src { from: kids[0] as i64, ..emit::Src::local(perceive::HOW_TOLD) };
        emit::make_aware_src(r, p, src, None)?;
    }
    w.reindex_groups(r);
    Ok(())
}

/// Where the week's plans last had `m` away from home in the day before `tick`.
fn last_out(r: &Run, m: usize, tick: i64) -> Option<i32> {
    let home = r.snap.sim.H.home.data[m];
    let day = r.snap.sim.ticks_per_day;
    (0..=day / SCAN).map(|k| planned(r, m, tick - k * SCAN)).find(|&b| b >= 0 && b != home)
}

/// `i` is at home and a young child of theirs should be, but is not: they must still be where they were that day.
pub(super) fn think(r: &mut Run, i: usize) {
    let h = &r.snap.sim.H;
    if h.age.data[i] < 18 || h.b.data[i] < 0 || h.b.data[i] != h.home.data[i] || !in_it(r, i) {
        return;
    }
    let knew = i64::from(h.aware_tick.data[i]);
    let missed: Vec<(usize, i32)> = own_young(r, i)
        .filter(|&m| {
            r.snap.sim.H.home.data[m] == h.home.data[i]
                && get(&r.snap.sim.whereabouts, (i as i64, m as i64)).is_none()
                && !decide::seen_with(r, i, m)
                && place(r, i, m) == Some(h.home.data[i])
                && !had(&r.snap.sim, i as i64, m as i64)
        })
        .filter_map(|m| last_out(r, m, knew).map(|b| (m, b)))
        .collect();
    for (m, b) in missed {
        put(&mut r.snap.sim.whereabouts, (i as i64, m as i64), i64::from(b));
    }
}

/// `p`, who knows of nothing yet, is where a child of theirs should have been fetched from, and the child is gone: those
/// who are there, or the word that was left, tell them why.
pub(super) fn missed(r: &mut Run, w: &mut World, p: usize) -> Result<()> {
    perceive::kin_ready(r);
    let h = &r.snap.sim.H;
    let (b, tick) = (h.b.data[p], r.snap.sim.tick);
    if h.aware.data[p] || h.age.data[p] < 18 || h.dependent.data[p] || b < 0 || b == h.home.data[p] {
        return Ok(());
    }
    let kids: Vec<usize> = own_young(r, p)
        .filter(|&k| in_it(r, k) && r.snap.sim.H.b.data[k] != b && r.snap.sim.H.mode.data[k] != M_ESCAPED)
        .filter(|&k| last_out(r, k, tick) == Some(b))
        .collect();
    if kids.is_empty() {
        return Ok(());
    }
    let word = kids.iter().any(|&k| get(&r.snap.sim.word_left, (k as i64, i64::from(b))).is_some());
    let h = &r.snap.sim.H;
    let tells = |q: &usize| *q != p && h.aware.data[*q] && !h.asleep.data[*q] && h.age.data[*q] >= ANSWERS;
    let by = w.people_in_now(r, b).into_iter().find(tells);
    if by.is_none() && !word {
        return Ok(());
    }
    let src = emit::Src { from: by.map_or(-1, |q| q as i64), ..emit::Src::local(perceive::HOW_TOLD) };
    emit::make_aware_src(r, p, src, None)?;
    w.reindex_groups(r);
    for k in kids {
        put(&mut r.snap.sim.whereabouts, (p as i64, k as i64), i64::from(b));
    }
    look_around(r, p, b);
    Ok(())
}

/// Of `party`, whom `i` would lead out of `b`: the children of others who wait here for their own people instead. A
/// child waits where they were when the outbreak reached them, or at home, while nothing threatens them there and a
/// grown-up stays who is not of the party.
pub(super) fn waiting(r: &Run, w: &World, i: usize, b: i32, party: &[usize]) -> Vec<usize> {
    let mut kids: Vec<usize> = party.iter().copied().filter(|&k| expects_own(r, i, b, k)).collect();
    if kids.is_empty() {
        return kids;
    }
    let stays = |q: usize| q != i && !party.contains(&q) && minds(r, q);
    if !w.people_in_now(r, b).into_iter().any(stays) {
        kids.clear();
    }
    kids
}

/// `k` is a child somewhere their own people would come for them, in no danger there.
fn waits_here(r: &Run, k: usize, b: i32) -> bool {
    let s = &r.snap.sim;
    let h = &s.H;
    if b < 0 || h.b.data[k] != b || h.age.data[k] >= MINDED || !in_it(r, k) {
        return false;
    }
    if s.z_in_b.data[b as usize] > 0 || s.b_pressure.data[b as usize] > 0 || s.threat.data[k] >= 1.0 {
        return false;
    }
    if b != h.home.data[k] && b != planned(r, k, i64::from(h.aware_tick.data[k])) {
        return false;
    }
    own_people(r, k).any(|q| !news::knows(r, k, q))
}

/// A grown-up who can look after the children in the building they are in.
fn minds(r: &Run, q: usize) -> bool {
    let h = &r.snap.sim.H;
    h.age.data[q] >= 18
        && !h.dependent.data[q]
        && h.aware.data[q]
        && !r.snap.sim.actions.isolated.data[q]
        && !(h.infected.data[q] && h.knows_bitten.data[q])
}

/// `k` is somebody else's child, waiting in `b` for their own people, of whom none is there yet.
pub(super) fn expects_own(r: &Run, i: usize, b: i32, k: usize) -> bool {
    let h = &r.snap.sim.H;
    h.hh.data[k] != h.hh.data[i] && waits_here(r, k, b) && own_people(r, k).all(|q| h.b.data[q] != b)
}

/// A child old enough to go somewhere by themselves, but who stays: their people will come for them here, or are here
/// and will take them along, and there is a grown-up to wait with.
pub(super) fn stays_put(r: &Run, w: &World, k: usize) -> bool {
    let b = r.snap.sim.H.b.data[k];
    // (whom grown-ups look to decides for them too, a child or not)
    let leads = r.snap.sim.H.group.data[k] >= 0
        && decide::group_of(r, w, k).is_some_and(|x| x.leader == k as i64 && x.members.len() > 1);
    !leads && waits_here(r, k, b) && w.people_in(b).into_iter().any(|q| r.snap.sim.H.b.data[q] == b && minds(r, q))
}

/// `i` sets out with `party` from where the children of others stay behind ([`waiting`]): they are no longer of `i`'s
/// group, and it is on record who has them now.
pub(super) fn leave_waiting(r: &mut Run, w: &mut World, i: usize, party: &[usize]) -> Result<()> {
    let b = r.snap.sim.H.b.data[i];
    let Some(gr) = decide::group_of(r, w, i).filter(|x| b >= 0 && x.leader == i as i64) else { return Ok(()) };
    let h = &r.snap.sim.H;
    let stay: Vec<usize> = gr
        .members
        .iter()
        .map(|&k| k as usize)
        .filter(|&k| k != i && !party.contains(&k) && h.b.data[k] == b && expects_own(r, i, b, k))
        .collect();
    if stay.is_empty() {
        return Ok(());
    }
    for &k in &stay {
        decide::leave_group(r, w, k, true, "")?;
    }
    let ids = |v: &[usize]| format!("[{}]", v.iter().map(|k| k.to_string()).collect::<Vec<_>>().join(","));
    let mut ev = Ev::new("stays_waiting").i("a", i as i64).i("b", stay[0] as i64);
    if stay.len() > 1 {
        ev = ev.raw("also", ids(&stay[1..]));
    }
    r.log(ev.i("bld", i64::from(b)));
    Ok(())
}

/// `i` sets out from where they are with `party`, to building `to` (-1: `out` of the county, or nowhere in particular):
/// for every child among them who is with none of their own, word is left where they are off to. Nobody stops for that
/// with the dead at the door, but whoever stays in there has seen them go.
pub(super) fn leave_word(r: &mut Run, w: &World, i: usize, party: &[usize], to: i32, out: bool) {
    let from = r.snap.sim.H.b.data[i];
    if from < 0 || (to < 0 && !out) {
        return;
    }
    let kids: Vec<usize> = std::iter::once(i)
        .chain(party.iter().copied())
        .filter(|&k| r.snap.sim.H.age.data[k] < YOUNG && in_it(r, k) && r.snap.sim.H.b.data[k] == from)
        .filter(|&k| !own_people(r, k).any(|q| q == i || party.contains(&q)))
        .collect();
    if kids.is_empty() {
        return;
    }
    let (s, f) = (&r.snap.sim, from as usize);
    let sees = |q: usize| q != i && !party.contains(&q) && s.H.aware.data[q] && s.H.age.data[q] >= ANSWERS;
    if (s.z_in_b.data[f] > 0 || s.b_pressure.data[f] > 0) && !w.people_in_now(r, from).into_iter().any(sees) {
        return;
    }
    let to = if out { OUT_OF_COUNTY } else { i64::from(to) };
    for k in kids {
        put(&mut r.snap.sim.word_left, (k as i64, i64::from(from)), to);
        // (what was left there when they went from there once is out of date)
        drop_word(r, k, to);
    }
}

/// `i` has come to `b`: of the young children they thought to find there and do not, they read or are told where
/// those have gone, or nobody knows.
pub(super) fn look_around(r: &mut Run, i: usize, b: i32) {
    if r.snap.sim.H.age.data[i] < 18 || !in_it(r, i) {
        return;
    }
    let sought: Vec<usize> = own_young(r, i)
        .filter(|&m| {
            r.snap.sim.H.mode.data[m] != M_ESCAPED
                && !decide::seen_with(r, i, m)
                && place(r, i, m) == Some(b)
                && get(&r.snap.sim.whereabouts, (i as i64, m as i64)).is_none_or(|x| x >= 0)
        })
        .collect();
    // (siblings who were together went the same way)
    let mut found: Vec<(i64, Vec<usize>)> = vec![];
    for m in sought {
        let to = get(&r.snap.sim.word_left, (m as i64, i64::from(b))).unwrap_or(NO_IDEA);
        put(&mut r.snap.sim.whereabouts, (i as i64, m as i64), to);
        match found.iter_mut().find(|x| x.0 == to) {
            Some(x) => x.1.push(m),
            None => found.push((to, vec![m])),
        }
    }
    for (to, kids) in found {
        // (home is where they would wait for them: no news that the child is not there)
        if to == NO_IDEA && b == r.snap.sim.H.home.data[i] {
            continue;
        }
        let ev = if to == NO_IDEA { Ev::new("no_sign") } else { Ev::new("word_of") };
        log(r, ev, i, &kids, i64::from(b), to, "left");
    }
}

fn log(r: &mut Run, ev: Ev, i: usize, kids: &[usize], b: i64, to: i64, how: &str) {
    let mut ev = ev.i("a", i as i64).i("b", kids[0] as i64);
    if kids.len() > 1 {
        let also: Vec<String> = kids[1..].iter().map(|k| k.to_string()).collect();
        ev = ev.raw("also", format!("[{}]", also.join(",")));
    }
    if b >= 0 {
        ev = ev.i("bld", b);
    }
    if to == OUT_OF_COUNTY {
        ev = ev.raw("out", "true".into());
    } else if to >= 0 {
        ev = ev.i("to", to);
    }
    if to != NO_IDEA {
        ev = ev.s("how", how);
    }
    r.log(ev);
}

/// `k` is in `b`, or on the way there: word left there that they had gone holds no longer.
fn drop_word(r: &mut Run, k: usize, b: i64) {
    if let Some(d) = &mut r.snap.sim.word_left {
        d.0.retain(|x| x.0 != (k as i64, b));
    }
}

/// Every hour: children found by their own people where both are, and calls to those of their people who are not with
/// them, while the phones work.
pub(super) fn hourly(r: &mut Run, w: &mut Option<World>, g: &mut Generator) -> Result<()> {
    perceive::kin_ready(r);
    let kids: Vec<usize> = {
        let h = &r.snap.sim.H;
        (0..h.n as usize)
            .filter(|&k| h.age.data[k] < YOUNG && h.alive.data[k] && h.mode.data[k] != M_ESCAPED && in_it(r, k))
            .collect()
    };
    if kids.is_empty() {
        return Ok(());
    }
    look_again(r);
    let phones = perceive::phones_ok(r);
    let through = perceive::call_goes_through(r)?;
    // the buildings where a grown-up could come to the phone
    let mut answered = vec![];
    if phones {
        let s = &r.snap.sim;
        answered = vec![false; s.world.b.x.data.len()];
        for p in 0..s.H.n as usize {
            if s.H.alive.data[p] && s.H.b.data[p] >= 0 && s.H.age.data[p] >= YOUNG && s.H.aware.data[p] {
                answered[s.H.b.data[p] as usize] |= !s.H.asleep.data[p];
            }
        }
    }
    // who hears where whom is: (parent, place, children)
    let mut calls: Vec<(usize, i64, Vec<usize>)> = vec![];
    for k in kids {
        let own: Vec<usize> = own_people(r, k).filter(|&q| r.snap.sim.H.mode.data[q] != M_ESCAPED).collect();
        let h = &r.snap.sim.H;
        let b = h.b.data[k];
        let beside = |q: usize| {
            (b >= 0 && h.b.data[q] == b)
                || (h.mode.data[k] == M_VEHICLE && h.veh.data[k] >= 0 && h.veh.data[q] == h.veh.data[k])
        };
        let with: Vec<usize> = own.iter().copied().filter(|&q| beside(q)).collect();
        if !with.is_empty() {
            let know: Vec<usize> = with.iter().copied().filter(|&q| in_it(r, q)).collect();
            for &q in &with {
                let h = &r.snap.sim.H;
                if h.group.data[q] < 0 || h.group.data[q] != h.group.data[k] {
                    let w = super::social::world(r, w)?;
                    gather(r, w, q)?;
                }
            }
            for q in know {
                rejoin(r, q, k);
            }
        }
        let h = &r.snap.sim.H;
        let b = h.b.data[k];
        if !phones || b < 0 || !(answered[b as usize] || (h.age.data[k] >= ANSWERS && !h.asleep.data[k])) {
            continue;
        }
        let ask: Vec<usize> = own
            .into_iter()
            .filter(|q| !with.contains(q))
            .filter(|&q| hears(r, q) && place(r, q, k) != Some(b))
            .collect();
        for q in ask {
            if g.random() < through {
                match calls.iter_mut().find(|x| x.0 == q && x.1 == i64::from(b)) {
                    Some(x) => x.2.push(k),
                    None => calls.push((q, i64::from(b), vec![k])),
                }
            }
        }
    }
    for (q, b, kids) in calls {
        for &k in &kids {
            put(&mut r.snap.sim.whereabouts, (q as i64, k as i64), b);
        }
        log(r, Ev::new("word_of"), q, &kids, -1, b, "phone");
        // (once it is over there is no hurry: they fetch the child when the roads are safe, `recovery`)
        r.snap.sim.H.decide_now.data[q] |= r.snap.sim.recovery.on_tick < 0;
    }
    Ok(())
}

/// `q` would answer a call about a child.
fn hears(r: &Run, q: usize) -> bool {
    !r.snap.sim.H.asleep.data[q] && in_it(r, q)
}

/// In the morning, whoever waits at home and knows of nowhere to look goes back to where the child was last: somebody
/// may have come there who knows.
fn look_again(r: &mut Run) {
    if !(AGAIN..AGAIN + 1.0).contains(&r.hour()) {
        return;
    }
    let s = &mut r.snap.sim;
    let Some(mut d) = s.whereabouts.take() else { return };
    d.0.retain(|&((p, k), b)| {
        let once = had(s, p, k);
        let (h, p) = (&mut s.H, p as usize);
        let waits = h.alive.data[p] && h.mode.data[p] == M_INSIDE && h.b.data[p] == h.home.data[p];
        let goes = b == NO_IDEA && waits && !once && s.threat.data[p] < 1.0;
        h.decide_now.data[p] |= goes;
        !goes
    });
    s.whereabouts = Some(d);
}

/// `q` has `k`, a child of theirs, with them again: where `q` had heard they were is no longer where `q` would look. The
/// others of the family have not heard of it.
fn rejoin(r: &mut Run, q: usize, k: usize) {
    let (pair, b, tick) = ((q as i64, k as i64), i64::from(r.snap.sim.H.b.data[k]), r.snap.sim.tick);
    let s = &mut r.snap.sim;
    if get(&s.reunited, pair).is_none() {
        put(&mut s.reunited, pair, tick);
    }
    if let Some(d) = &mut s.whereabouts {
        d.0.retain(|x| x.0 != pair);
    }
    drop_word(r, k, b);
}
