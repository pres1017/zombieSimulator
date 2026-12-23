//! What arriving sets off (`Sim.arrive_at_building` after the door): an enclave's gate, an
//! errand's stop (`Intents.arrived`; for a trade, what the other enclave's leader says to it),
//! scavenging (`Sim._loot`), medicine taken where someone went for treatment, the care itself
//! (`Sim._treat_here`), and a raiding or clearing party at its goal or home (`raids::arrived`).

use super::{left_out, owe, Tally, FOR_GOOD};
use crate::error::Result;
use crate::init::py::py_round;
use crate::rng::Generator;
use crate::state::codec::Dict;
use crate::tick::decide::{self, ftf, World, A_ERRAND, A_RAID, A_SCAVENGE, A_SEEK_MEDICAL, A_STAY};
use crate::tick::errands::count;
use crate::tick::{surplus, Ev, Run};

const B_FARMHOUSE: i8 = 2;
const B_CABIN: i8 = 3;
const B_GUNSHOP: i8 = 7;
const B_SHERIFF: i8 = 15;
const V_PARKED: i8 = 0;
/// less than this of a day's food or water isn't worth picking up
const SCRAP: f64 = 0.05;
/// `social.STAT_KEYS`
const STATS: usize = 6;

fn round1(x: f64) -> f64 {
    py_round(x, 1)
}

/// What a raiding party is doing at `b`, if it is one of its places (the target or home).
pub(super) fn raiding(r: &Run, w: &World, p: usize, b: i32) -> bool {
    decide::group_of(r, w, p)
        .is_some_and(|g| g.kind == "raid" && (g.target_b == i64::from(b) || g.base_b == i64::from(b)))
}

/// Is `p` a runner sent to trade with whoever holds `b`?
pub(super) fn trading(r: &Run, p: usize, b: i32) -> bool {
    r.snap
        .sim
        .intents
        .of
        .0
        .iter()
        .any(|(q, e)| *q == p as i64 && e.what == "trade" && e.stage == "out" && e.src == i64::from(b))
}

/// An enclave's gate at `b`: whether p was let in, or None if there is no gate for them.
pub(super) fn at_gate(r: &mut Run, w: &mut World, g: &mut Generator, p: usize, b: i32) -> Result<Option<bool>> {
    let Some(sp) = r.snap.sim.social.safe_places.0.iter().find(|(k, _)| *k == i64::from(b)).map(|x| x.1.gid) else {
        return Ok(None);
    };
    let Some(&k) = w.gix.get(&sp) else { return Ok(None) };
    let mine = r.snap.sim.H.group.data[p];
    if i64::from(mine) == sp {
        return Ok(None);
    }
    if mine >= 0 && w.gix.get(&i64::from(mine)).is_some_and(|&mk| r.snap.sim.social.groups.0[mk].1.parent == sp) {
        return Ok(None);
    }
    gate(r, w, g, p, k).map(Some)
}

/// `Social.gate`: someone asks to be let into an enclave; the leader's rule decides.
fn gate(r: &mut Run, w: &mut World, g: &mut Generator, i: usize, k: usize) -> Result<bool> {
    let tick = r.snap.sim.tick;
    let tpd = r.snap.sim.ticks_per_day;
    let (gid, leader, base, gate_skill, family, last_turned) = {
        let gr = &r.snap.sim.social.groups.0[k].1;
        let h = &r.snap.sim.H;
        let family = gr.members.iter().any(|&m| h.hh.data[m as usize] == h.hh.data[i]);
        let last = gr.turned_away.0.iter().find(|(q, _)| *q == i as i64).map_or(-1_000_000_000, |x| x.1);
        (gr.gid, gr.leader as usize, gr.base_b, gr.gate_skill, family, last)
    };
    let h = &r.snap.sim.H;
    if !h.alive.data[leader] {
        return Ok(true);
    }
    let stats = [&h.farming, &h.medical, &h.mechanic, &h.firearm, &h.fitness, &h.driving];
    let skill = (0..STATS).map(|s| ftf(stats[s].data[i])).fold(f64::NEG_INFINITY, f64::max);
    let brings = ftf(h.food.data[i]) >= 10.0 || h.ammo.data[i] >= 100 || h.meds.data[i] >= 3;
    let mut ok = family || gate_skill <= 0.0 || skill >= gate_skill || brings || h.age.data[i] < 13;
    if !ok && tick - last_turned < tpd {
        return Ok(false); // asked again the same day: same answer, nothing new to say
    }
    let barred = r
        .snap
        .sim
        .scarcity
        .barred
        .0
        .iter()
        .find(|(q, _)| *q == i as i64)
        .and_then(|(_, m)| m.0.iter().find(|(bb, _)| *bb == base).map(|x| x.1));
    if barred.is_some_and(|until| until > tick) {
        return Ok(false); // they left, or were thrown out, over the food: not back so soon
    }
    if !ok && g.random() < ftf(h.compassion.data[leader]) / 25.0 {
        ok = true;
    }
    if !ok {
        let ta = &mut r.snap.sim.social.groups.0[k].1.turned_away.0;
        match ta.iter_mut().find(|(q, _)| *q == i as i64) {
            Some(e) => e.1 = tick,
            None => ta.push((i as i64, tick)),
        }
    }
    r.log(
        Ev::new("gate")
            .i("a", i as i64)
            .i("g", gid)
            .i("leader", leader as i64)
            .i("bld", base)
            .raw("ok", ok.to_string())
            .f("skill", round1(skill)),
    );
    if ok {
        for q in super::brought(r, w, i, base as i32).into_iter().chain([i]) {
            decide::join_group(r, w, gid, q)?;
        }
        // their partner, at the gate with them, comes in too
        let together = r.cfg.b_opt("mood.enabled", true)? && r.cfg.b_opt("mood.together", false)?;
        let q = if together { r.snap.sim.mood.partner.data[i] } else { -1 };
        if q >= 0 {
            let (h, q) = (&r.snap.sim.H, q as usize);
            let near = (ftf(h.x.data[q]) - ftf(h.x.data[i])).hypot(ftf(h.y.data[q]) - ftf(h.y.data[i])) < 60.0;
            if h.alive.data[q] && i64::from(h.group.data[q]) != gid && h.b.data[q] == h.b.data[i] && near {
                decide::join_group(r, w, gid, q)?;
            }
        }
        // (by id: joining may have ended the group they were in, and moved the others up)
        let members = w.gix.get(&gid).map_or(vec![], |&k| r.snap.sim.social.groups.0[k].1.members.clone());
        for m in members {
            if m != i as i64 {
                crate::tick::undead::trust_adjust_x(r, i as i64, m, 0.3, "let me in", true)?;
            }
        }
        crate::tick::undead::trust_adjust(r, i as i64, leader as i64, 1.0, "let me in")?;
        owe(r, i, leader, "let me in");
    } else {
        crate::tick::undead::trust_adjust(r, i as i64, leader as i64, -2.0, "turned away")?;
        left_out(r, i, leader, "turned them away at the gate");
        crate::tick::undead::counter_add(r, "turned_away", 1);
        w.shun.entry(i as i64).or_default().insert(base, FOR_GOOD);
    }
    Ok(ok)
}

/// After the door: the errand's stop, or what they came for. False if nothing more of the
/// arrival happens (a raid reaching its target: the fight is the whole of it; or a patient who
/// died of the amputation).
pub(super) fn effects(r: &mut Run, w: &mut World, g: &mut Generator, p: usize, b: i32, t: &mut Tally) -> Result<bool> {
    let mut a = r.snap.sim.H.action.data[p];
    if errand_arrived(r, w, g, p, b, t)? {
        a = -1;
    }
    match a {
        A_SCAVENGE => {
            loot(r, w, g, p, b as usize, false)?;
            t.scavenged += 1;
        }
        A_SEEK_MEDICAL => {
            let mut lent = Some(std::mem::take(w));
            let res = crate::tick::needs::treat_here(r, g, &mut lent, p, b);
            *w = lent.unwrap_or_default();
            res?;
            if !r.snap.sim.H.alive.data[p] {
                return Ok(false); // under the saw
            }
            loot(r, w, g, p, b as usize, true)?;
            // nobody there to treat them, and what medicine there was they have now: no use coming
            // back soon (one pharmacy was visited ten times in a morning, six packs each time)
            let staffed = (0..r.snap.sim.H.n as usize)
                .any(|q| q != p && r.snap.sim.H.b.data[q] == b && crate::tick::needs::is_medic(r, q));
            if !staffed && r.snap.sim.last_treated.data[p] != r.snap.sim.tick as i32 {
                mark_bare(r, w, p, b as usize, decide::CARE);
            }
        }
        A_RAID => {
            if let Some(gr) = decide::group_of(r, w, p).filter(|gr| gr.kind == "raid") {
                let (gid, target, base, out) = (gr.gid, gr.target_b, gr.base_b, gr.raid_state == "out");
                let bi = i64::from(b);
                if gr.leader == p as i64 && (bi == base || (out && bi == target)) {
                    crate::tick::raids::arrived(r, w, g, gid, bi)?;
                    // (at the target the fight is the whole of it, and they are on their way again)
                    return Ok(bi == base && r.snap.sim.H.alive.data[p]);
                }
            }
        }
        _ => {}
    }
    Ok(true)
}

fn days_fit(r: &Run, kg: f64, what: &str) -> Result<f64> {
    Ok(kg / r.cfg.f(if what == "food" { "humans.carry.food_kg" } else { "humans.carry.water_kg" })?)
}

/// `Sim.room_kg`: spare carrying, with the car they came in if it is parked at `b`.
fn room_kg(r: &Run, i: usize, b: i32) -> Result<f64> {
    let mut kg = (decide::carry_kg(r, i)? - decide::load_kg(r, i)?).max(0.0);
    if b >= 0 {
        let v = r.snap.sim.H.rode.data[i];
        let vv = &r.snap.sim.V;
        if v >= 0 && vv.b.data[v as usize] == b && vv.state.data[v as usize] == V_PARKED {
            kg += vehicle_kg(r, v as usize);
        }
    }
    Ok(kg)
}

/// What car `v` carries besides its people, kg.
pub(crate) fn vehicle_kg(r: &Run, v: usize) -> f64 {
    let kind = r.snap.sim.V.kind.data[v] as usize;
    r.cfg
        .get("humans.carry.vehicle_kg")
        .and_then(serde_json::Value::as_array)
        .and_then(|a| a.get(kind).and_then(serde_json::Value::as_f64))
        .unwrap_or(0.0)
}

/// Home again, a runner tells those there which places were out of what, and since when, so that
/// nobody else walks there for it.
fn say_what_was_bare(r: &mut Run, w: &mut World, p: usize, k: usize) {
    let e = &r.snap.sim.intents.of.0[k].1;
    let Some(bare) = w.bare.get(&(p as i64)) else { return };
    let bare: Vec<((i64, i64), i64)> =
        bare.iter().filter(|x| *x.1 >= e.since && x.0 .1 != decide::TRADE).map(|x| (*x.0, *x.1)).collect();
    let h = &r.snap.sim.H;
    let told: Vec<usize> = e
        .r#for
        .iter()
        .map(|&q| q as usize)
        .filter(|&q| i64::from(h.b.data[q]) == e.base && h.alive.data[q] && !h.dependent.data[q])
        .take(30)
        .collect();
    for q in told {
        for &((b, what), when) in &bare {
            bare_since(r, w, q, b, what, when);
        }
    }
}

/// Days of food `p` could carry away from `b`.
pub(crate) fn food_room(r: &Run, p: usize, b: i32) -> Result<f64> {
    days_fit(r, room_kg(r, p, b)?, "food")
}

/// Is `p` a scout on the way out?
fn scouting(r: &Run, p: usize) -> bool {
    r.snap.sim.intents.of.0.iter().any(|(q, e)| *q == p as i64 && e.what == "scout" && e.stage == "out")
}

/// `p` found no `what` (more) at `b`.
pub(crate) fn mark_bare(r: &mut Run, w: &mut World, p: usize, b: usize, what: i64) {
    let tick = r.snap.sim.tick;
    bare_since(r, w, p, b as i64, what, tick);
}

/// `p` knows `b` had no `what` at `when`: they don't go back for it for some days
/// (`decide::BARE_DAYS`), and for anything else they may.
fn bare_since(r: &mut Run, w: &mut World, p: usize, b: i64, what: i64, when: i64) {
    let old = r.snap.sim.tick - crate::tick::enclave::BARE_DAYS * r.snap.sim.ticks_per_day;
    let m = w.bare.entry(p as i64).or_default();
    m.retain(|_, t| *t > old);
    let t = m.entry((b, what)).or_insert(when);
    *t = when.max(*t);
    let kept = Dict(m.iter().map(|(k, t)| (*k, *t)).collect());
    let d = &mut r.snap.sim.bare.get_or_insert_with(|| Dict(vec![])).0;
    match d.binary_search_by_key(&(p as i64), |x| x.0) {
        Ok(k) => d[k].1 = kept,
        Err(k) => d.insert(k, (p as i64, kept)),
    }
}

/// `p`, on an errand, has been to `b`: not there again before it ends.
fn been_to(r: &mut Run, p: usize, b: i64) {
    let d = &mut r.snap.sim.intents.stops.get_or_insert_with(|| Dict(vec![])).0;
    match d.binary_search_by_key(&(p as i64), |x| x.0) {
        Ok(k) => d[k].1.push(b),
        Err(k) => d.insert(k, (p as i64, vec![b])),
    }
}

/// `p` had no room for the food there is at `b`: they don't come straight back for it.
fn mark_dry(r: &mut Run, w: &mut World, p: usize, b: usize) {
    let tick = r.snap.sim.tick;
    let dry = &mut r.snap.sim._dry.0;
    let at = match dry.iter().position(|(k, _)| *k == p as i64) {
        Some(at) => at,
        None => {
            dry.push((p as i64, Dict(vec![])));
            dry.len() - 1
        }
    };
    let m = &mut dry[at].1 .0;
    match m.iter_mut().find(|(k, _)| *k == b as i64) {
        Some(e) => e.1 = tick,
        None => m.push((b as i64, tick)),
    }
    w.dry.entry(p as i64).or_default().insert(b as i64, tick);
}

fn water_source(r: &Run, b: usize) -> &'static str {
    let s = &r.snap.sim;
    if s.world.b.well.data[b] {
        "well"
    } else if s.b_near_water.data[b] {
        "creek"
    } else {
        "tap"
    }
}

/// `Sim.pick_gun`: which gun comes out of a building's cabinet.
fn pick_gun(r: &Run, g: &mut Generator, b: usize) -> Result<i8> {
    let p: [f64; 4] = match r.snap.sim.world.b.r#type.data[b] {
        B_SHERIFF => [0.3, 0.05, 0.35, 0.3],
        B_GUNSHOP => [0.35, 0.2, 0.2, 0.25],
        B_FARMHOUSE | B_CABIN => [0.25, 0.4, 0.25, 0.1],
        _ => [0.42, 0.18, 0.25, 0.15],
    };
    Ok(g.choice_p(&p)? as i8 + 1)
}

/// `Sim._loot`: drink, take what fits (water first, then food), guns and ammunition, medicine.
fn loot(r: &mut Run, w: &mut World, g: &mut Generator, p: usize, b: usize, meds_only: bool) -> Result<()> {
    let mut took: Vec<(&str, serde_json::Value)> = vec![];
    let bi = b as i32;
    let put = |took: &mut Vec<(&str, serde_json::Value)>, k: &'static str, v: serde_json::Value| match took
        .iter_mut()
        .find(|x| x.0 == k)
    {
        Some(e) => e.1 = v,
        None => took.push((k, v)),
    };
    if !meds_only {
        let tap = decide::has_water(r, b);
        // drink their fill where they stand
        {
            let s = &mut r.snap.sim;
            if tap {
                s.H.thirst.data[p] = 0.0;
            } else if s.H.thirst.data[p] > 0.0 && s.world.b.water.data[b] > 0.0 {
                let sip = ftf(s.H.thirst.data[p]).min(ftf(s.world.b.water.data[b]));
                s.world.b.water.data[b] = (ftf(s.world.b.water.data[b]) - sip) as f32;
                s.H.thirst.data[p] = (ftf(s.H.thirst.data[p]) - sip) as f32;
            }
        }
        // a pack full of food and no water: leave some food behind for the water
        let (wkg, fkg) = (r.cfg.f("humans.carry.water_kg")?, r.cfg.f("humans.carry.food_kg")?);
        let any_water = tap || r.snap.sim.world.b.water.data[b] > 0.0;
        let room = room_kg(r, p, -1)?;
        if ftf(r.snap.sim.H.water.data[p]) < 2.0 && any_water && room < 2.0 * wkg {
            let drop = (ftf(r.snap.sim.H.food.data[p]) - 3.0).max(0.0).min((2.0 * wkg - room) / fkg);
            if drop > 0.0 {
                let s = &mut r.snap.sim;
                s.H.food.data[p] = (ftf(s.H.food.data[p]) - drop) as f32;
                s.world.b.food.data[b] = (ftf(s.world.b.food.data[b]) + drop) as f32;
            }
        }
        // what fits: their own back, the people with them, the car they came in
        let towed: Vec<usize> = (0..r.snap.sim.H.n as usize)
            .filter(|&m| r.snap.sim.actions.tow.data[m] == p as i32 && r.snap.sim.H.alive.data[m])
            .collect();
        let party_room = |r: &Run| -> Result<f64> {
            let mut kg = room_kg(r, p, bi)?;
            for &m in &towed {
                kg += room_kg(r, m, -1)?;
            }
            Ok(kg)
        };
        let room = party_room(r)?;
        let n_eat = 1.0 + towed.len() as f64;
        let ww = ftf(r.snap.sim.world.b.water.data[b]).min(days_fit(r, room * 0.4, "water")?).min(6.0 * n_eat);
        let mut got_w = 0.0;
        if ww > SCRAP {
            let s = &mut r.snap.sim;
            s.world.b.water.data[b] = (ftf(s.world.b.water.data[b]) - ww) as f32;
            s.H.water.data[p] = (ftf(s.H.water.data[p]) + ww) as f32;
            got_w = ww;
            put(&mut took, "water", round1(ww).into());
        }
        if tap && ftf(r.snap.sim.H.water.data[p]) < 4.0 * n_eat {
            // a pond, a well, a tap that still runs: fill every jug they can carry
            let fill = (4.0 * n_eat - ftf(r.snap.sim.H.water.data[p])).min(days_fit(r, room * 0.4, "water")? - ww);
            if fill > SCRAP {
                let s = &mut r.snap.sim;
                s.H.water.data[p] = (ftf(s.H.water.data[p]) + fill) as f32;
                got_w += fill;
                put(&mut took, "water", round1(got_w).into());
                put(&mut took, "source", water_source(r, b).into());
            }
        }
        let room = party_room(r)?.max(0.0);
        let want = ftf(r.snap.sim.world.b.food.data[b]).min(days_fit(r, room, "food")?);
        if want > SCRAP {
            let s = &mut r.snap.sim;
            s.world.b.food.data[b] = (ftf(s.world.b.food.data[b]) - want) as f32;
            s.H.food.data[p] = (ftf(s.H.food.data[p]) + want) as f32;
            put(&mut took, "food", round1(want).into());
        }
        // what there is none of (left): don't come straight back for that
        if !tap && ftf(r.snap.sim.world.b.water.data[b]) <= SCRAP {
            mark_bare(r, w, p, b, decide::WATER);
        }
        if ftf(r.snap.sim.world.b.food.data[b]) <= SCRAP {
            mark_bare(r, w, p, b, decide::FOOD);
        } else if want <= SCRAP {
            mark_dry(r, w, p, b);
        }
        let (ammo, guns, gun) =
            (ftf(r.snap.sim.world.b.ammo.data[b]), r.snap.sim.world.b.guns.data[b], r.snap.sim.H.gun.data[p]);
        if ammo > 0.0 && (gun != 0 || guns > 0) {
            let a = ammo.min(300.0);
            let pick = if gun == 0 { Some(pick_gun(r, g, b)?) } else { None };
            let s = &mut r.snap.sim;
            s.world.b.ammo.data[b] = (ammo - a) as f32;
            s.H.ammo.data[p] += a as i32;
            put(&mut took, "ammo", (a as i64).into());
            if let Some(k) = pick {
                s.world.b.guns.data[b] -= 1;
                s.H.gun.data[p] = k;
            }
        }
    }
    let s = &mut r.snap.sim;
    if s.world.b.meds.data[b] > 0.0 {
        let m = ftf(s.world.b.meds.data[b]).min(6.0);
        s.world.b.meds.data[b] = (ftf(s.world.b.meds.data[b]) - m) as f32;
        s.H.meds.data[p] += m as i16;
        put(&mut took, "meds", (m as i64).into());
    }
    if s.world.b.chronic.data[b] > 0.0 {
        let c = ftf(s.world.b.chronic.data[b]).min(45.0);
        s.world.b.chronic.data[b] = (ftf(s.world.b.chronic.data[b]) - c) as f32;
        if s.H.chronic.data[p] {
            s.H.chronic_days.data[p] = (ftf(s.H.chronic_days.data[p]) + c) as f32;
        }
        put(&mut took, "chronic", (py_round(c, 0) as i64).into());
    }
    if !took.is_empty() {
        let mut ev = Ev::new("scavenged").i("a", p as i64).i("bld", b as i64);
        for (k, v) in &took {
            ev = ev.raw(k, v.to_string());
        }
        r.log(ev);
        eat_drink(r, p);
    }
    Ok(())
}

/// After a haul: eat and drink if hungry or thirsty.
fn eat_drink(r: &mut Run, p: usize) {
    let h = &mut r.snap.sim.H;
    if h.hunger.data[p] > 0.25 && h.food.data[p] >= 0.5 {
        let eat = h.hunger.data[p].min(h.food.data[p]);
        h.food.data[p] -= eat;
        h.hunger.data[p] -= eat;
    }
    if h.thirst.data[p] > 0.25 && h.water.data[p] >= 0.5 {
        let drink = h.thirst.data[p].min(h.water.data[p]);
        h.water.data[p] -= drink;
        h.thirst.data[p] -= drink;
    }
}

/// `Intents.arrived` for the errands residents open (food and water runs): collect at the
/// source (on to another if it was bare), hand it over at the base. True if the errand
/// handled the arrival (no ordinary looting).
fn errand_arrived(r: &mut Run, w: &mut World, g: &mut Generator, p: usize, b: i32, t: &mut Tally) -> Result<bool> {
    let Some(k) = r.snap.sim.intents.of.0.iter().position(|(q, _)| *q == p as i64) else { return Ok(false) };
    if i64::from(b) == r.snap.sim.intents.of.0[k].1.src && scouting(r, p) {
        crate::tick::scout::arrived(r, w, g, p)?;
        return Ok(true);
    }
    let (stage, src, base, what, tries) = {
        let e = &r.snap.sim.intents.of.0[k].1;
        (e.stage.clone(), e.src, e.base, e.what.clone(), e.tries)
    };
    if stage == "out" && i64::from(b) == src && what == "trade" {
        let got = trade(r, w, g, p, b as usize, k)?;
        let e = &mut r.snap.sim.intents.of.0[k].1;
        e.got = got;
        e.what_got = Some("food".into());
        e.stage = "back".into();
        r.snap.sim.H.target_b.data[p] = base as i32;
        go(r, w, g, p, base as i32)?;
        t.errand_back += 1;
        return Ok(true);
    }
    if stage == "out" && i64::from(b) == src {
        let got = collect(r, p, b as usize, k)?;
        let left = match what.as_str() {
            "food" => ftf(r.snap.sim.world.b.food.data[b as usize]),
            "water" if decide::has_water(r, b as usize) => 1.0,
            "water" => ftf(r.snap.sim.world.b.water.data[b as usize]),
            _ => ftf(r.snap.sim.world.b.chronic.data[b as usize]),
        };
        if left < SCRAP {
            let kind = match what.as_str() {
                "food" => decide::FOOD,
                "water" => decide::WATER,
                _ => decide::MEDS,
            };
            mark_bare(r, w, p, b as usize, kind);
        } else if what == "food" && got < SCRAP {
            mark_dry(r, w, p, b as usize); // (no room for any of it)
        }
        let min_haul = r.cfg.f_opt("humans.run_min_haul", 0.0)?;
        let (short, stops) = {
            let e = &mut r.snap.sim.intents.of.0[k].1;
            if min_haul > 0.0 && (what == "food" || what == "water") {
                // scraps aren't worth the walk home: go on to the next place
                e.got += got;
                let n = e.r#for.len() as f64 + 1.0;
                let full = if what == "food" { 6.0 + 4.0 * n } else { 3.0 + 1.5 * n };
                (e.got < min_haul * full, r.cfg.f_opt("humans.run_max_stops", 3.0)? as i64)
            } else {
                e.got = got;
                (got <= 0.0, 3)
            }
        };
        if short && tries < stops - 1 {
            r.snap.sim.intents.of.0[k].1.tries += 1;
            been_to(r, p, i64::from(b));
            let nxt = decide::find_supplies(r, w, p, what == "water", what == "meds");
            if nxt >= 0 && i64::from(nxt) != base {
                r.snap.sim.intents.of.0[k].1.src = i64::from(nxt);
                r.snap.sim.H.target_b.data[p] = nxt;
                go(r, w, g, p, nxt)?;
                t.errand_on += 1;
                return Ok(true);
            }
        }
        r.snap.sim.intents.of.0[k].1.stage = "back".into();
        r.snap.sim.H.target_b.data[p] = base as i32;
        go(r, w, g, p, base as i32)?;
        t.errand_back += 1;
        return Ok(true);
    }
    if stage == "back" && i64::from(b) == base {
        hand_over(r, p, b as usize, k);
        let (got, brought) = {
            let e = &r.snap.sim.intents.of.0[k].1;
            let alive = e.end.as_ref().filter(|x| x.found.as_deref() == Some("alive"));
            (e.got, alive.and_then(|x| x.about))
        };
        say_what_was_bare(r, w, p, k);
        close_errand(r, p, if got >= SCRAP || what == "scout" { "back" } else { "empty" })?;
        // whoever a scout found and brought home is one of them now
        let gid = i64::from(r.snap.sim.H.group.data[p]);
        if let Some(q) = brought.filter(|&q| gid >= 0 && crate::tick::rule::at(r, q as usize, base)) {
            decide::join_group(r, w, gid, q as usize)?;
        }
        r.snap.sim.H.action.data[p] = A_STAY;
        t.errand_done += 1;
        return Ok(true);
    }
    Ok(false)
}

/// `Intents._trade`: at the other enclave's gate, their leader trades, says no, or takes what was
/// brought. The runner has the goods with them (`offer`): traded or taken, they are the other
/// enclave's; turned down, they go home again. Returns the food got.
fn trade(r: &mut Run, w: &mut World, g: &mut Generator, p: usize, b: usize, k: usize) -> Result<f64> {
    let (offer, partner, people, base) = {
        let e = &r.snap.sim.intents.of.0[k].1;
        (e.offer.clone(), e.partner, e.r#for.clone(), e.base)
    };
    let ev = Ev::new("trade").i("a", p as i64);
    // someone who can speak for them has to be there
    let bi = b as i64;
    let host = w.gix.get(&partner).map(|&gk| &r.snap.sim.social.groups.0[gk].1).and_then(|g2| {
        let l = g2.leader as usize;
        (g2.base_b == bi && crate::tick::rule::at(r, l, bi)).then_some((l, g2.members.clone()))
    });
    let Some((l2, members)) = host else {
        count(r, "trade_nobody", 1);
        mark_bare(r, w, p, b, decide::TRADE);
        r.log(ev.i("bld", bi).s("outcome", "nobody").i("g2", partner));
        return Ok(0.0);
    };
    let heads = members.iter().filter(|&&m| r.snap.sim.H.alive.data[m as usize]).count().max(1) as f64;
    let surplus = ftf(r.snap.sim.world.b.food.data[b]) - surplus::KEEP_DAYS * heads;
    let (kind, amount) = offer.unwrap_or(("work".into(), 0.0));
    let h = &r.snap.sim.H;
    let worth = match kind.as_str() {
        "ammo" => 0.25,
        "meds" => 0.3,
        "water" => 0.2,
        _ => 0.1 + ftf(h.medical.data[p]).max(ftf(h.mechanic.data[p])).max(ftf(h.farming.data[p])) / 40.0,
    };
    let (kindness, violence) = (ftf(h.compassion.data[l2]), ftf(h.violence.data[l2]));
    let trust = crate::tick::undead::trust_of(r, l2 as i64, p as i64)?;
    let adjust = crate::tick::undead::trust_adjust;
    let (pi, li) = (p as i64, l2 as i64);
    let mut food = 0.0;
    let mut theirs = true;
    let outcome = if violence >= 7.5 && g.random() < 0.35 {
        adjust(r, pi, li, -4.0, "robbed me at the gate")?;
        for &q in people.iter().take(30) {
            adjust(r, q, li, -2.0, "robbed us")?;
        }
        "robbed"
    } else if surplus <= 0.0 {
        // nothing beyond what they keep for their own: they say so, and nobody is the worse for it
        theirs = false;
        "no_surplus"
    } else if g.random() > (0.2 + worth + kindness / 25.0 + trust / 25.0).min(0.9) {
        adjust(r, pi, li, -1.0, "wouldn't trade")?;
        theirs = false;
        "turned_down"
    } else {
        let need = 4.0 * (people.len() as f64 + 1.0);
        food = (surplus * 0.3).min(need * 4.0).min(days_fit(r, room_kg(r, p, b as i32)?, "food")?);
        if food <= SCRAP {
            // a deal, but nothing the runner could carry away: they keep what they brought
            food = 0.0;
            theirs = false;
            "no_room"
        } else {
            let s = &mut r.snap.sim;
            s.world.b.food.data[b] = (ftf(s.world.b.food.data[b]) - food) as f32;
            s.H.food.data[p] = (ftf(s.H.food.data[p]) + food) as f32;
            adjust(r, pi, li, 1.5, "traded fairly")?;
            adjust(r, li, pi, 1.0, "traded fairly")?;
            "traded"
        }
    };
    count(r, &format!("trade_{outcome}"), 1);
    if outcome == "robbed" || outcome == "turned_down" || outcome == "no_surplus" {
        mark_bare(r, w, p, b, decide::TRADE);
    }
    // what they were told at the gate, or saw of it: the word they take home
    if outcome != "robbed" && outcome != "turned_down" {
        let left = (surplus - food).max(0.0) as i64;
        surplus::hear(r, p, bi, (r.snap.sim.tick, left, -1));
        // and what each side has heard of the others
        surplus::pass_on(r, w, l2, p);
        surplus::pass_on(r, w, p, l2);
    }
    if theirs {
        put_goods(r, b, &kind, amount);
        r.snap.sim.intents.of.0[k].1.offer = Some((kind.clone(), 0.0));
    }
    let mut ev = ev.i("b", li).i("bld", bi).i("home", base).s("outcome", outcome).s("offer", &kind);
    if food >= 0.05 {
        ev = ev.f("food", round1(food));
    }
    r.log(ev.i("g2", partner));
    Ok(food)
}

/// Goods offered in trade, onto the shelves at `b`.
fn put_goods(r: &mut Run, b: usize, kind: &str, amount: f64) {
    let wb = &mut r.snap.sim.world.b;
    match kind {
        "ammo" => wb.ammo.data[b] += amount as f32,
        "meds" => wb.meds.data[b] += amount as f32,
        "water" => wb.water.data[b] += amount as f32,
        _ => {}
    }
}

/// `Actions.travel` from the stop (a pending trip, as decisions start one).
fn go(r: &mut Run, w: &mut World, g: &mut Generator, p: usize, b: i32) -> Result<()> {
    let mut dt = decide::Tally::default();
    decide::travel_x(r, w, g, p, decide::Dest::B(b), true, false, false, &mut dt)?;
    if r.snap.sim.H.action.data[p] != A_ERRAND {
        r.snap.sim.H.action.data[p] = A_ERRAND;
    }
    Ok(())
}

/// `Intents._collect`
fn collect(r: &mut Run, p: usize, b: usize, k: usize) -> Result<f64> {
    let (what, n, id) = {
        let e = &r.snap.sim.intents.of.0[k].1;
        (e.what.clone(), e.r#for.len() as f64 + 1.0, e.id)
    };
    let room = room_kg(r, p, b as i32)?;
    let tap = decide::has_water(r, b);
    let ev = Ev::new("scavenged").i("a", p as i64).i("bld", b as i64);
    let (got, ev) = if what == "water" {
        let cap = (3.0 + 1.5 * n).min(ftf(r.snap.sim.H.water.data[p]) + days_fit(r, room, "water")?);
        let s = &mut r.snap.sim;
        let got = if tap {
            (cap - ftf(s.H.water.data[p])).max(0.0)
        } else {
            let got = ftf(s.world.b.water.data[b]).min(cap);
            s.world.b.water.data[b] = (ftf(s.world.b.water.data[b]) - got) as f32;
            got
        };
        s.H.water.data[p] = (ftf(s.H.water.data[p]) + got) as f32;
        let src = if tap { water_source(r, b) } else { "stores" };
        (got, ev.f("water", round1(got)).s("source", src))
    } else if what == "food" {
        let cap = (6.0 + 4.0 * n).min(days_fit(r, room, "food")?);
        let s = &mut r.snap.sim;
        let got = ftf(s.world.b.food.data[b]).min(cap).max(0.0);
        s.world.b.food.data[b] = (ftf(s.world.b.food.data[b]) - got) as f32;
        s.H.food.data[p] = (ftf(s.H.food.data[p]) + got) as f32;
        (got, ev.f("food", round1(got)))
    } else {
        let s = &mut r.snap.sim;
        let got = ftf(s.world.b.chronic.data[b]).min(45.0);
        s.world.b.chronic.data[b] = (ftf(s.world.b.chronic.data[b]) - got) as f32;
        (got, ev.f("chronic", py_round(got, 0)))
    };
    r.log(ev.i("errand", id));
    Ok(got)
}

/// `Intents._hand_over`: what the runner brought goes into the base's stores.
fn hand_over(r: &mut Run, p: usize, b: usize, k: usize) {
    // (what nobody would trade for comes home too)
    if let Some((kind, amount)) = r.snap.sim.intents.of.0[k].1.offer.clone() {
        put_goods(r, b, &kind, amount);
    }
    let s = &mut r.snap.sim;
    let (what, got, patient) = {
        let e = &s.intents.of.0[k].1;
        (e.what.clone(), e.got, e.patient)
    };
    if what == "water" {
        let give = (ftf(s.H.water.data[p]) - 1.0).max(0.0);
        s.H.water.data[p] = (ftf(s.H.water.data[p]) - give) as f32;
        s.world.b.water.data[b] = (ftf(s.world.b.water.data[b]) + give) as f32;
    } else if what == "food" || what == "trade" || (what == "scout" && got > 0.0) {
        let give = (ftf(s.H.food.data[p]) - 2.0).max(0.0);
        s.H.food.data[p] = (ftf(s.H.food.data[p]) - give) as f32;
        s.world.b.food.data[b] = (ftf(s.world.b.food.data[b]) + give) as f32;
    } else if got > 0.0 {
        if patient >= 0 && s.H.alive.data[patient as usize] {
            s.H.chronic_days.data[patient as usize] = (ftf(s.H.chronic_days.data[patient as usize]) + got) as f32;
        } else {
            s.world.b.chronic.data[b] = (ftf(s.world.b.chronic.data[b]) + got) as f32;
        }
    }
}

/// `Intents.close` for a run that ended at its base ("back" or "empty") or out of the county
/// ("left"); no errand, nothing.
pub(crate) fn close_errand(r: &mut Run, p: usize, outcome: &str) -> Result<()> {
    let s = &mut r.snap.sim;
    let Some(k) = s.intents.of.0.iter().position(|(q, _)| *q == p as i64) else { return Ok(()) };
    if let Some(d) = &mut s.intents.stops {
        d.0.retain(|x| x.0 != p as i64);
    }
    let e = s.intents.of.0.remove(k).1;
    s.intents.busy.0.retain(|(bk, _)| !(bk.0 == e.base && bk.1 == e.key));
    let days = (s.tick - e.since) as f64 / s.ticks_per_day as f64;
    let scout = e.what == "scout";
    // (home again, with the dead at their heels)
    let chasers = if scout && outcome == "back" { crate::tick::scout::chasers(r, p) } else { 0 };
    let outcome = if chasers > 0 { "chased" } else { outcome };
    let mut ev =
        Ev::new("errand_end").i("a", p as i64).i("id", e.id).s("what", &e.what).s("outcome", outcome).i("bld", e.base);
    if round1(e.got) != 0.0 {
        ev = ev.f("got", round1(e.got));
    }
    ev = ev.f("days", round1(days));
    if scout {
        ev = ev.s("why", e.why.as_deref().unwrap_or(""));
        if let Some(end) = &e.end {
            ev = ev.i("to", end.to);
            for (k, v) in [("about", end.about), ("n", end.n)] {
                if let Some(v) = v {
                    ev = ev.i(k, v);
                }
            }
            if let Some(found) = &end.found {
                ev = ev.s("found", found);
            }
        }
        if chasers > 0 {
            ev = ev.i("chasers", chasers);
        }
        r.log(ev);
        return crate::tick::scout::closed(r, p, &e, outcome);
    }
    r.log(ev);
    let h = &r.snap.sim.H;
    let waiting: Vec<i64> = e
        .r#for
        .iter()
        .copied()
        .filter(|&q| h.alive.data[q as usize] && i64::from(h.b.data[q as usize]) == e.base)
        .take(30)
        .collect();
    if outcome == "back" && e.got > 0.0 {
        let counts = &mut r.snap.sim.intents.counts.0;
        match counts.iter_mut().find(|(k, _)| k == "back") {
            Some(x) => x.1 += 1,
            None => counts.push(("back".into(), 1)),
        }
        let why = format!("came back with {}", e.what);
        for q in waiting {
            crate::tick::undead::trust_adjust_x(r, q, p as i64, 0.8, &why, true)?;
            // errand_end says it
        }
        if e.patient >= 0 && r.snap.sim.H.alive.data[e.patient as usize] {
            owe(r, e.patient as usize, p, "brought medicine");
        }
    }
    Ok(())
}
