//! Phase 3 C5.2: encounters between the living and the dead (`zombiesim/combat.py`), the
//! bite itself (`Sim.bite`, `Sim._infect`, `Know.on_bitten`), what a fight leaves behind
//! (`Sim.near_miss`, `Sim.survived_threat`, the "kill" line) and the stealth that lets the
//! careful get past or walk away (`Stealth.notices`, `slipped`, `break_away`).
//!
//! A fight is everyone in the scene against all the dead in it: outdoors, the people within
//! contact range of the same dead (and anyone standing with them); indoors, everyone on the
//! floor. Before contact, out in the open, the armed shoot at the dead coming for them
//! (`approach`). Each tick of contact is four rounds: the living strike (the dice in arms.rs),
//! then every one of the dead still standing and not staggered lunges, and a lunge that lands
//! is a grab: someone free may pull it off, otherwise it bites or scratches, or with enough of
//! them on one person, kills. Whoever is held after that fights on until they are loose or dead
//! (`HELD_ROUNDS`). See docs/engine-phase3-c5.md.

use crate::tick::hash::HashMap;
use std::collections::BTreeMap;

use super::arms::{self, Arms, Target, Weapon};
use super::blows::{act, Arm, Blow, Came, Deed, How, NOBODY};
use super::decide::{self, World};
use super::field;
use super::outcome::{self, Wound, PARTS};
use super::undead::{self, counter_add, ZCfg};
use super::{emit, exits, walls};
use super::{Ev, Run};
use crate::error::Result;
use crate::init::py::py_round;
use crate::rng::Generator;
use crate::state::codec::Nd;
use crate::state::generated::Sim;

pub(crate) const M_INSIDE: i8 = 0;
pub(crate) const M_WALK: i8 = 1;
pub(crate) const M_VEHICLE: i8 = 2;
const V_MOVING: i8 = 1;
const Z_PURSUE: i8 = 2;
const Z_PRESS: i8 = 4;
const Z_INSIDE: i8 = 5;
const Z_CONTAINED: i8 = 6;

const B_BUNKER: i8 = 22;

const A_FLEE: i8 = 5;
const A_FIGHT: i8 = 6;
const A_HIDE: i8 = 7;
const A_FREEZE: i8 = 8;
const A_HELP: i8 = 13;
const A_RAID: i8 = 25;
const A_GUARD: i8 = 29;
const A_APPROACH: i8 = 32;

pub(crate) const BRUTE: i8 = 1;
const HOWLER: i8 = 2;
const LURKER: i8 = 3;
const RUNNER: i8 = 4;

/// a grown-up this near a child outdoors has them behind their back
const BESIDE_M: f32 = 15.0;
/// rounds of a fight in one tick of contact
const ROUNDS: usize = 4;
/// So many more there are at most for whoever is still held after those (`encounter.held_rounds`). They go on
/// struggling, whoever is free helps them, the undead bite, and nothing else happens, until every grip is broken or
/// they are dead: no fight ends with somebody held, as nothing remembers that afterwards. Each of these rounds hurts,
/// so that it seldom takes more than a few. If it comes to the very last one all the same, whoever has not got loose
/// when the undead have their turn in it is overpowered.
const HELD_ROUNDS: f64 = 12.0;
/// From this injury on (0 to 10) each wound may be the last: so much likelier for every point more.
const TORN_FROM: f64 = 3.0;
const TORN: f64 = 0.1;
/// To get a hand on somebody is easier than to get the teeth in: `Side.p_lunge` is how often one of the
/// undead hurts somebody on their own, and about three in four who are held come to that.
const GRABS: f64 = 1.35;
/// Of their chance to hit, what is left to somebody with a gun when one of the undead reaches for them.
const PRESSED: f64 = 0.7;
/// The same for one who fires at one of the undead that has hold of somebody.
const CAREFUL: f64 = 0.6;
/// How often somebody held puts their pistol to the body of what holds them, rather than wrestle.
const POINT_BLANK: f64 = 0.35;
/// Each further one that has hold of somebody leaves them this much of their chance to get loose.
const EACH_MORE: f64 = 0.55;
/// Pulling with both hands and nothing else to do, against pulling in passing (`Side.pull`).
const HELPS: f64 = 1.7;
/// the least chance, per round, that a brute gets hold of whoever it goes for
const BRUTE_LUNGE: f64 = 0.25;
/// so many of the undead can get at one person in the open at once, if there are others to go for
const AROUND: usize = 4;
/// Those no farther than this from one another, in the distance of a contact, get into the same fight in the open.
const JOINS: f64 = 2.0;
/// with so many people, one after the other, one of the undead can fight in a tick
const IN_A_TICK: u8 = 3;
/// How often somebody who has gone down, and is fed on for one more round, does not live through it.
const EATEN: f64 = 0.5;

pub(crate) fn kind_name(k: i8) -> Option<&'static str> {
    match k {
        BRUTE => Some("brute"),
        HOWLER => Some("howler"),
        LURKER => Some("lurker"),
        RUNNER => Some("runner"),
        _ => None,
    }
}

fn rd(v: f64) -> i64 {
    py_round(v, 0) as i64
}

fn f32min10(v: f32, add: f32) -> f32 {
    (v + add).min(10.0)
}

/// A JSON list of already-encoded items.
pub(crate) fn jl<I: IntoIterator<Item = String>>(items: I) -> String {
    format!("[{}]", items.into_iter().collect::<Vec<_>>().join(","))
}

fn jopt_i(v: Option<i64>) -> String {
    v.map_or("null".into(), |x| x.to_string())
}

fn jopt_s(v: Option<&str>) -> String {
    v.map_or("null".into(), |x| format!("\"{x}\""))
}

/// What the stage did, for its report.
#[derive(Default)]
pub(crate) struct Tally {
    pub fights: u64,
    pub indoor_fights: u64,
    pub approaches: u64,
    pub put_down: u64,
    pub bitten: u64,
    pub scratched: u64,
    pub killed: u64,
    pub slipped: u64,
    pub broke_away: u64,
    pub near_misses: u64,
    pub car_fights: u64,
    pub exit_fights: u64,
    pub watchers: u64,
    pub watch_shots: u64,
    pub sniped: u64,
    pub warned_off: u64,
    pub strangers_shot: u64,
    pub mistaken: u64,
}

impl Tally {
    pub fn changes(&self) -> Vec<String> {
        let mut out = vec![];
        let mut put = |k: &str, v: u64| {
            if v > 0 {
                out.push(format!("encounters.{k}: {v}"));
            }
        };
        put("fights", self.fights);
        put("indoor_fights", self.indoor_fights);
        put("approaches", self.approaches);
        put("put_down", self.put_down);
        put("bitten", self.bitten);
        put("scratched", self.scratched);
        put("killed", self.killed);
        put("slipped", self.slipped);
        put("broke_away", self.broke_away);
        put("near_misses", self.near_misses);
        put("car_fights", self.car_fights);
        put("exit_fights", self.exit_fights);
        put("watchers", self.watchers);
        put("watch_shots", self.watch_shots);
        put("sniped", self.sniped);
        put("warned_off", self.warned_off);
        put("strangers_shot", self.strangers_shot);
        put("mistaken", self.mistaken);
        out
    }
}

/// The stage's working set: the dice, the undead's config, and the decision context a death
/// may need (built on first need).
pub(crate) struct Ctx {
    pub a: Arms,
    pub zc: ZCfg,
    pub w: Option<World>,
    pub t: Tally,
}

impl Ctx {
    pub fn new(r: &Run) -> Result<Ctx> {
        Ok(Ctx { a: Arms::new(&r.cfg)?, zc: ZCfg::read(&r.cfg)?, w: None, t: Tally::default() })
    }
}

// ------------------------------------------------------------------ noise and counters

/// `Sim.fired`: rounds fired (counters rounds_fired and rounds_<kind>).
pub(crate) fn fired(r: &mut Run, kind: &str, n: i64) {
    counter_add(r, "rounds_fired", n);
    counter_add(r, &format!("rounds_{kind}"), n);
}

pub(crate) fn noise(r: &mut Run, what: &str, x: f64, y: f64, b: i64, who: i64) -> Result<()> {
    let (rr, loud) = r.cfg.pair(&format!("sound.{what}"))?;
    let kind = emit::snd(r, what);
    field::emit(&mut r.snap.sim.sound, x, y, rr, loud, kind, b);
    let tick = r.snap.sim.tick;
    // `Sim.note_noise`: who made it, where (a horde it draws can be traced back to them)
    r.snap.sim.noises.push((tick, x, y, kind, who, b));
    if b >= 0 {
        r.snap.sim.b_noise_tick.data[b as usize] = tick as i32;
    }
    Ok(())
}

/// `Sim.gunshot`
pub(crate) fn gunshot(r: &mut Run, x: f64, y: f64, b: i64, who: i64) -> Result<()> {
    let (rr, loud) = r.cfg.pair("sound.gunshot")?;
    let kind = emit::snd(r, "gunshot");
    field::emit(&mut r.snap.sim.sound, x, y, rr, loud, kind, b);
    counter_add(r, "shots", 1);
    let tick = r.snap.sim.tick;
    r.snap.sim.noises.push((tick, x, y, kind, who, b));
    if b >= 0 {
        r.snap.sim.b_noise_tick.data[b as usize] = tick as i32;
    }
    Ok(())
}

/// `Sim.scream`
pub(crate) fn scream(r: &mut Run, x: f64, y: f64, b: i64, who: i64) -> Result<()> {
    noise(r, "scream", x, y, b, who)
}

fn xy(r: &Run, i: usize) -> (f64, f64) {
    (f64::from(r.snap.sim.H.x.data[i]), f64::from(r.snap.sim.H.y.data[i]))
}

/// `Sim.near_miss`
pub(crate) fn near_miss(r: &mut Run, i: usize, n: usize) {
    r.snap.sim.H.near_miss.data[i] += 1;
    counter_add(r, "near_misses", 1);
    if r.snap.sim.H.aware.data[i] && n >= 3 {
        r.log(Ev::new("near_miss").i("a", i as i64).i("n", n as i64));
    }
}

/// `Sim.survived_threat` (and `Know.survived`: living through one teaches where to hit them).
pub(crate) fn survived_threat(r: &mut Run, i: usize) -> Result<()> {
    {
        let h = &mut r.snap.sim.H;
        h.threats_survived.data[i] += 1.0;
        h.fear.data[i] = (f64::from(h.fear.data[i]) + 1.0).min(10.0) as f32;
        h.aware.data[i] = true;
    }
    lived_through(r, i)?;
    if know_on(r)? {
        let h = &r.snap.sim.H;
        let lv = if h.threats_survived.data[i] >= 2.0 || h.kills.data[i] > 0 { 3 } else { 2 };
        outcome::raise_to(r, i, lv, "fight", true);
    }
    Ok(())
}

/// One more encounter behind them, unless it is still the one they were in: contact has to have
/// been broken off for a while (`encounter.lived_gap_min`), so a night at a besieged door is one.
fn lived_through(r: &mut Run, i: usize) -> Result<()> {
    let gap = r.cfg.f_opt("encounter.lived_gap_min", 60.0)?;
    let s = &mut r.snap.sim;
    let n = s.H.n as usize;
    if s.met.is_none() {
        // a run from before these were counted knows only the ticks of contact: about two hours each
        let of = |t: &f32| if *t > 1.0 { 1 + (*t / 24.0) as i32 } else { 0 };
        s.met = Some(Nd { shape: [n], data: s.H.threats_survived.data.iter().map(of).collect() });
        s.met_tick = Some(Nd { shape: [n], data: vec![-1; n] });
    }
    let last = &mut s.met_tick.as_mut().expect("made with met").data[i];
    if *last < 0 || (s.tick - i64::from(*last)) as f64 * s.dt_min >= gap {
        s.met.as_mut().expect("made above").data[i] += 1;
    }
    *last = s.tick as i32;
    Ok(())
}

/// How many separate encounters with the dead `i` has lived through.
pub fn lived(s: &Sim, i: usize) -> i32 {
    s.met.as_ref().map_or(0, |m| m.data[i])
}

/// What living through encounters is worth: a lunge lands 1/this as often. Each teaches less than
/// the one before. A small child has only what the most practised of its household beside it does.
pub fn practice(r: &Run, i: usize) -> Result<f64> {
    let s = &r.snap.sim;
    let mut n = lived(s, i);
    if s.H.dependent.data[i] {
        let with = |q: usize| {
            let h = &s.H;
            let grown =
                h.alive.data[q] && !h.dependent.data[q] && !h.asleep.data[q] && h.mode.data[q] == h.mode.data[i];
            grown
                && h.b.data[q] == h.b.data[i]
                && (h.b.data[i] >= 0 || (h.x.data[q] - h.x.data[i]).hypot(h.y.data[q] - h.y.data[i]) <= BESIDE_M)
        };
        let kin = s.H.hh_members.get(s.H.hh.data[i].max(0) as usize).map_or(&[][..], |v| &v[..]);
        n = kin.iter().map(|&q| q as usize).filter(|&q| with(q)).map(|q| lived(s, q)).max().unwrap_or(0);
    }
    if n <= 0 {
        return Ok(1.0);
    }
    let (most, half) = (r.cfg.f_opt("encounter.lived_k", 3.0)?, r.cfg.f_opt("encounter.lived_half", 15.0)?);
    Ok(1.0 + most * f64::from(n) / (f64::from(n) + half))
}

/// `Sim.on_zombies_destroyed`: the "kill" line, and the tallies on the one who did it.
pub(crate) fn credit_kills(r: &mut Run, i: usize, n: usize) {
    {
        let h = &mut r.snap.sim.H;
        h.kills.data[i] += n as i32;
        h.recent_kills.data[i] += n as f32;
    }
    let b = r.snap.sim.H.b.data[i];
    let mut ev = Ev::new("kill").i("a", i as i64).i("n", n as i64);
    if b >= 0 {
        ev = ev.i("bld", i64::from(b));
    }
    r.log(ev);
}

// ------------------------------------------------------------------ what each knows

pub(crate) fn know_on(r: &Run) -> Result<bool> {
    r.cfg.b("know.enabled")
}

/// `Know.head`: they know to go for the head.
fn know_head(r: &Run, i: usize) -> bool {
    r.snap.sim.know.level.data[i] >= 3
}

/// Whether they go for the head: what they know, or (without `know`) a day of everyone knowing.
pub(crate) fn goes_for_head(r: &Run, i: usize) -> Result<bool> {
    if know_on(r)? {
        Ok(know_head(r, i))
    } else {
        let s = &r.snap.sim;
        Ok(s.alert_tick >= 0 && s.tick - s.alert_tick > 24)
    }
}

/// `Know.frail`
fn frail(r: &Run, i: usize) -> Result<bool> {
    let h = &r.snap.sim.H;
    Ok(f64::from(h.age.data[i]) >= r.cfg.f("know.frail_age")?
        || f64::from(h.fitness.data[i]) < r.cfg.f("know.frail_fitness")?)
}

/// `Know.on_bitten`: a bite, before they know what a bite means: most tell themselves it's
/// only a bite.
fn on_bitten(r: &mut Run, g: &mut Generator, p: usize) -> Result<()> {
    let k = &r.snap.sim.know;
    if k.level.data[p] >= 2 && !k.fight_only.data[p] {
        return Ok(());
    }
    if g.random() >= r.cfg.f("know.shrug_p")? {
        return Ok(());
    }
    let tick = r.snap.sim.tick;
    let sh = &mut r.snap.sim.know.shrugged.0;
    match sh.iter_mut().find(|(q, _)| *q == p as i64) {
        Some(e) => e.1 = tick,
        None => sh.push((p as i64, tick)),
    }
    let b = r.snap.sim.H.b.data[p];
    let mut ev = Ev::new("shrugs_off").i("a", p as i64);
    if b >= 0 {
        ev = ev.i("bld", i64::from(b));
    }
    r.log(ev);
    Ok(())
}

// ------------------------------------------------------------------ the bite

fn zp_of(r: &Run, z: i64) -> Option<i64> {
    if z < 0 {
        return None;
    }
    let p = r.snap.sim.Z.person.data[z as usize];
    (p >= 0).then_some(i64::from(p))
}

/// Whether a bite, or a scratch, carries it: the same odds whether they live through it or not, and
/// whatever the strain.
pub(crate) fn carries(r: &Run, g: &mut Generator, scratch: bool) -> Result<bool> {
    let scratches = r.cfg.f_opt("infection.scratch_carries", f64::NAN)?;
    let p = match (scratch, scratches.is_nan()) {
        // (a run from before the rule has no such setting, and a bite's odds as its strain had them)
        (true, true) => 0.25,
        (false, true) => 1.0,
        (true, false) => scratches,
        (false, false) => r.cfg.f_opt("infection.bite_infect_prob", 1.0)?,
    };
    Ok(p >= 1.0 || g.random() < p)
}

/// `Sim.bite`: the dead's teeth (or nails, `scratch`) in person `p`. [`carries`] says
/// whether they are infected.
pub(crate) fn bite(r: &mut Run, g: &mut Generator, p: usize, z: i64, scratch: bool) -> Result<()> {
    if r.snap.sim.H.infected.data[p] {
        return Ok(());
    }
    let tick = r.snap.sim.tick;
    if scratch {
        // nails, not teeth: a shallower wound, dirtier, and it only sometimes carries it. They
        // know they were scratched; they don't know what that means yet.
        r.snap.sim.H.scratched_tick.data[p] = tick as i32;
        let amount = g.uniform(0.4, 1.2)?;
        let part = g.choice_p(&[0.08, 0.22, 0.3, 0.3, 0.05, 0.05])?;
        let dirty = r.cfg.f_opt("infection.scratch_dirty", 0.4)?;
        let k = outcome::hurt(r, g, p, amount, Some(part), dirty)?;
        counter_add(r, "scratches", 1);
        let carries = carries(r, g, true)?;
        // who knows better: a nurse or a doctor, or anyone who has watched a scratch turn someone
        let wise = r.cfg.b_opt("infection.scratch_wise", false)?
            && (f64::from(r.snap.sim.H.medical.data[p]) >= r.cfg.f_opt("infection.scratch_wise_medical", 7.0)?
                || r.snap.sim.seen_scratch_turn.as_ref().is_some_and(|s| s.0.contains(&(p as i64))));
        let (x, y) = xy(r, p);
        let b = r.snap.sim.H.b.data[p];
        let mut ev = Ev::new("scratched").i("a", p as i64).i("z", z);
        if b >= 0 {
            ev = ev.i("bld", i64::from(b));
        }
        ev = ev.s("part", PARTS[k.max(0) as usize]).i("x", rd(x)).i("y", rd(y));
        if let Some(zp) = zp_of(r, z) {
            ev = ev.i("zp", zp);
        }
        if wise {
            ev = ev.raw("wise", "true".into());
        }
        r.log(ev);
        r.seen(p, &[]);
        let h = &mut r.snap.sim.H;
        h.fear.data[p] = f32min10(h.fear.data[p], 3.0);
        h.aware.data[p] = true;
        h.decide_now.data[p] = true;
        if carries {
            infect(r, g, p, z, wise, true)?;
        }
        return Ok(());
    }
    let dirty = r.cfg.f_opt("infection.bite_dirty", 0.2)?;
    if !carries(r, g, false)? {
        // torn skin and blood, but this one doesn't carry it: they won't know that for hours
        let part = bite_part(g)?;
        outcome::hurt(r, g, p, 1.5, Some(part), dirty)?;
        let h = &mut r.snap.sim.H;
        h.fear.data[p] = f32min10(h.fear.data[p], 4.0);
        h.aware.data[p] = true;
        h.decide_now.data[p] = true;
        counter_add(r, "clean_bites", 1);
        let b = r.snap.sim.H.b.data[p];
        let mut ev = Ev::new("bite_clean").i("a", p as i64).i("z", z);
        if b >= 0 {
            ev = ev.i("bld", i64::from(b));
        }
        if let Some(zp) = zp_of(r, z) {
            ev = ev.i("zp", zp);
        }
        r.log(ev);
        r.seen(p, &[]);
        return Ok(());
    }
    let part = bite_part(g)?;
    outcome::hurt(r, g, p, 1.5, Some(part), dirty)?;
    let knows = !r.snap.sim.H.asleep.data[p];
    infect(r, g, p, z, knows, false)
}

/// What one of the dead that has hold of someone does to them.
pub(crate) fn teeth_or_nails(g: &mut Generator, p_bite: f64) -> Wound {
    if g.random() < p_bite.clamp(0.2, 0.97) {
        Wound::Bitten
    } else {
        Wound::Scratched
    }
}

/// `Sim._bite_part`: where the teeth go: a forearm held up, the neck and shoulder, a calf.
fn bite_part(g: &mut Generator) -> Result<usize> {
    g.choice_p(&[0.12, 0.3, 0.2, 0.2, 0.09, 0.09])
}

/// `Sim._infect`: it's in them; the timer starts.
fn infect(r: &mut Run, g: &mut Generator, p: usize, z: i64, knows: bool, scratch: bool) -> Result<()> {
    let tick = r.snap.sim.tick;
    let (med, sigma) = (r.cfg.f("infection.timer_median_min")?, r.cfg.f("infection.timer_sigma")?);
    let (lo, hi) = (r.cfg.f("infection.timer_min_min")?, r.cfg.f("infection.timer_max_min")?);
    let m = g.lognormal(med.ln(), sigma)?.clamp(lo, hi);
    let dt = r.snap.sim.dt_min;
    {
        let h = &mut r.snap.sim.H;
        h.infected.data[p] = true;
        h.bitten_tick.data[p] = tick as i32;
        h.turn_tick.data[p] = (tick + (py_round(m / dt, 0) as i64).max(1)) as i32;
        // a bite they know what it means; a scratch they tell themselves is only a scratch
        h.knows_bitten.data[p] = knows;
        h.aware.data[p] = true;
        h.fear.data[p] = f32min10(h.fear.data[p], 4.0);
        h.decide_now.data[p] = true;
    }
    if scratch {
        counter_add(r, "scratch_infections", 1);
        return Ok(());
    }
    counter_add(r, "bites", 1);
    let (x, y) = xy(r, p);
    let b = r.snap.sim.H.b.data[p];
    let mut ev = Ev::new("bitten").i("a", p as i64).i("z", z);
    if b >= 0 {
        ev = ev.i("bld", i64::from(b));
    }
    ev = ev.i("timer_min", rd(m)).i("x", rd(x)).i("y", rd(y)).room(super::rooms::room_of(r, p)?);
    if z >= 0 {
        let h = r.snap.sim.Z.horde.data[z as usize];
        if h >= 0 {
            ev = ev.i("h", i64::from(h));
        }
        let zp = r.snap.sim.Z.person.data[z as usize];
        if zp >= 0 {
            ev = ev.i("zp", i64::from(zp));
        }
    }
    r.log(ev);
    r.seen(p, &[]);
    if know_on(r)? {
        on_bitten(r, g, p)?;
    }
    Ok(())
}

// ------------------------------------------------------------------ stealth

/// `Stealth.slipped`: log a careful person getting past the undead unseen (once in a few hours
/// each); `key` is the person (or -1 - person for walking away, `broke_away`).
fn slip_gap_ok(r: &mut Run, key: i64) -> Result<bool> {
    let tick = r.snap.sim.tick;
    let gap = r.cfg.f_opt("stealth.log_gap_ticks", 36.0)? as i64;
    let st = &mut r.snap.sim.stealth.slipped_t.0;
    let t = st.iter().find(|(k, _)| *k == key).map_or(-1_000_000_000, |e| e.1);
    if tick - t < gap {
        return Ok(false);
    }
    match st.iter_mut().find(|(k, _)| *k == key) {
        Some(e) => e.1 = tick,
        None => st.push((key, tick)),
    }
    Ok(true)
}

fn slipped(r: &mut Run, c: &mut Ctx, i: usize, n: usize) -> Result<()> {
    c.t.slipped += 1;
    if !slip_gap_ok(r, i as i64)? {
        return Ok(());
    }
    counter_add(r, "slipped_past", 1);
    let (x, y) = xy(r, i);
    let mut ev = Ev::new("slipped_past").i("a", i as i64).i("n", n as i64).i("x", rd(x)).i("y", rd(y));
    if r.snap.sim.stealth.scouting.data[i] {
        ev = ev.raw("scout", "true".into());
    }
    if emit::is_night(r) {
        ev = ev.raw("night", "true".into());
    }
    r.log(ev);
    Ok(())
}

/// `combat._unseen`: if everyone in `side` is moving carefully, the dead within contact range
/// that aren't already after them may not notice them at all (`Stealth.notices`, with the
/// side's worst multiplier: company counts against them). Drops those from `zs`/`d`; returns
/// how many missed them.
fn unseen(
    r: &Run,
    c: &Ctx,
    g: &mut Generator,
    side: &[usize],
    zs: &mut Vec<usize>,
    d: &mut Vec<f64>,
    contact: f64,
) -> Result<usize> {
    if !side.iter().all(|&q| undead::st_careful(r, q)) {
        return Ok(0);
    }
    let company = side.len() as i64 - 1;
    let m = side.iter().map(|&q| undead::st_mult(r, &c.zc, q, company)).fold(f64::NEG_INFINITY, f64::max);
    let near: Vec<bool> = d.iter().map(|&x| x <= contact).collect();
    let n_near = near.iter().filter(|&&x| x).count();
    if n_near == 0 || n_near as f64 >= r.cfg.f_opt("stealth.crowd_n", 5.0)? {
        return Ok(0); // a crowd that close: some of them see you
    }
    let zz = &r.snap.sim.Z;
    let cand: Vec<usize> = (0..zs.len())
        .filter(|&k| {
            let (z, th) = (zs[k], zz.th.data[zs[k]]);
            let after = th >= 0 && side.contains(&(th as usize)) && zz.state.data[z] == Z_PURSUE;
            near[k] && !after
        })
        .collect();
    if cand.is_empty() {
        return Ok(0);
    }
    // `Stealth.notices`, every one graded: certain within half the reach, fading to none at it
    let reach = contact * m;
    let mut miss = vec![];
    for &k in &cand {
        let dk = d[k];
        let sees = dk <= reach && g.random() < ((reach - dk) / (0.5 * reach).max(1e-6)).clamp(0.0, 1.0);
        if !sees {
            miss.push(k);
        }
    }
    if miss.is_empty() {
        return Ok(0);
    }
    let n = miss.len();
    let mut k = 0;
    zs.retain(|_| {
        let keep = !miss.contains(&k);
        k += 1;
        keep
    });
    let mut k = 0;
    d.retain(|_| {
        let keep = !miss.contains(&k);
        k += 1;
        keep
    });
    Ok(n)
}

/// `Stealth.break_away`: noticed by one or two of the slow undead, out in the open, someone
/// careful and able walks away instead of fighting (`stealth.evade`).
fn break_away(r: &mut Run, c: &mut Ctx, g: &mut Generator, side: &[usize], close: &[usize]) -> Result<bool> {
    let cf = &r.cfg;
    if !cf.b_opt("stealth.evade.enabled", false)? || close.is_empty() {
        return Ok(false);
    }
    if close.len() as f64 > cf.f_opt("stealth.evade.max_n", 2.0)? {
        return Ok(false);
    }
    let fleeing_ok = cf.b_opt("stealth.evade.fleeing", false)?;
    let load_days = cf.f_opt("stealth.load_days", 6.0)?;
    let laden_p = match cf.get("stealth.evade.laden_p") {
        None | Some(serde_json::Value::Null) => None,
        Some(v) => Some(super::cfg::CfgView::num_of(v, "stealth.evade.laden_p")?),
    };
    let (min_fit, max_inj) = (cf.f_opt("stealth.evade.min_fitness", 3.0)?, cf.f_opt("stealth.evade.max_injury", 4.0)?);
    let s = &r.snap.sim;
    let h = &s.H;
    let ok = side.iter().all(|&q| {
        let fleeing = h.action.data[q] == A_FLEE && fleeing_ok;
        h.aware.data[q]
            && h.mode.data[q] == M_WALK
            && (h.knows_sound_rule.data[q] || s.stealth.scouting.data[q] || fleeing)
    });
    if !ok {
        return Ok(false);
    }
    if side.iter().any(|&q| matches!(h.action.data[q], A_FIGHT | A_GUARD | A_HELP | A_APPROACH | A_RAID)) {
        return Ok(false);
    }
    let laden = side.iter().any(|&q| f64::from(h.food.data[q] + h.water.data[q]) > load_days);
    if side.iter().any(|&q| f64::from(h.fitness.data[q]) < min_fit || f64::from(h.injury.data[q]) >= max_inj)
        || (laden && laden_p.is_none())
    {
        return Ok(false);
    }
    // someone to carry or lead along: no slipping off
    let tow = &s.actions.tow.data;
    if side.iter().any(|&q| tow[q] >= 0) || tow.iter().any(|&t| t >= 0 && side.contains(&(t as usize))) {
        return Ok(false);
    }
    if close.iter().any(|&z| s.Z.kind.data[z] == RUNNER) {
        return Ok(false); // a runner: nobody walks away from that
    }
    let pace = undead::pace(r, &c.zc, close);
    let zmax =
        close.iter().zip(&pace).map(|(&z, &p)| c.zc.pursue * p * undead::gait(r, &c.zc, z)).fold(f64::MIN, f64::max);
    let mut mine = f64::INFINITY;
    for &q in side {
        mine = mine.min(decide::walk_speed(r, q)?);
    }
    let ev = |k: &str, d: f64| r.cfg.f_opt(&format!("stealth.evade.{k}"), d);
    if zmax >= ev("pace_ratio", 1.1)? * mine {
        return Ok(false);
    }
    let h = &r.snap.sim.H;
    let fit_min = side.iter().map(|&q| f64::from(h.fitness.data[q])).fold(f64::INFINITY, f64::min);
    let lv_min = side.iter().map(|&q| undead::st_level(r, &c.zc, q)).fold(f64::INFINITY, f64::min);
    let mut p = ev("base", 0.45)? + ev("fit_w", 0.03)? * fit_min + ev("stealth_w", 0.02)? * lv_min
        - ev("per_extra", 0.2)? * (close.len() as f64 - 1.0)
        - ev("per_person", 0.1)? * (side.len() as f64 - 1.0);
    if laden {
        p -= laden_p.unwrap_or(0.0);
    }
    if side.iter().map(|&q| h.fear.data[q]).fold(f32::MIN, f32::max) >= 8.0 {
        p -= ev("panic", 0.15)?; // blind panic: they run, but not well
    }
    let night = emit::is_night(r);
    if night {
        p += ev("night", 0.1)?;
    }
    if g.random() >= p.clamp(0.0, ev("max_p", 0.85)?) {
        return Ok(false);
    }
    // a step away from them, and on with where they were going
    let zz = &r.snap.sim.Z;
    let n = close.len() as f64;
    let cx = close.iter().map(|&z| f64::from(zz.x.data[z])).sum::<f64>() / n;
    let cy = close.iter().map(|&z| f64::from(zz.y.data[z])).sum::<f64>() / n;
    let step = ev("step_m", 40.0)?;
    for &q in side {
        let h = &mut r.snap.sim.H;
        let (dx, dy) = (f64::from(h.x.data[q]) - cx, f64::from(h.y.data[q]) - cy);
        let nn = dx.hypot(dy).max(1.0);
        h.x.data[q] = (f64::from(h.x.data[q]) + dx / nn * step) as f32;
        h.y.data[q] = (f64::from(h.y.data[q]) + dy / nn * step) as f32;
    }
    counter_add(r, "broke_away", 1);
    c.t.broke_away += 1;
    let i0 = side[0];
    if slip_gap_ok(r, -1 - i0 as i64)? {
        let (x, y) = xy(r, i0);
        let mut e = Ev::new("broke_away").i("a", i0 as i64);
        if side.len() > 1 {
            e = e.raw("people", jl(side[1..].iter().map(|q| q.to_string())));
        }
        e = e.i("n", close.len() as i64).i("x", rd(x)).i("y", rd(y));
        if night {
            e = e.raw("night", "true".into());
        }
        if r.snap.sim.stealth.scouting.data[i0] {
            e = e.raw("scout", "true".into());
        }
        r.log(e);
    }
    Ok(true)
}

// ------------------------------------------------------------------ the stage

/// The encounters stage: stage 5's recount, then the watch looks out, then the living and the
/// dead meet.
pub(crate) fn encounter_stage(r: &mut Run, g: &mut Generator) -> Result<Tally> {
    outcome::recount_stage5(r);
    let mut c = Ctx::new(r)?;
    super::watch::step(r, g, &mut c)?;
    encounters(r, g, &mut c)?;
    super::mind::startle(r, g, &c.zc)?;
    Ok(c.t)
}

// ------------------------------------------------------------------ encounters

/// `combat.ZombieIndex`: the outdoor dead by sound cell, (cell, id) in order.
pub(crate) struct ZIndex(Vec<(usize, usize)>);

impl ZIndex {
    pub fn new(r: &Run) -> ZIndex {
        let f = &r.snap.sim.sound;
        let z = &r.snap.sim.Z;
        let mut v: Vec<(usize, usize)> = (0..z.n as usize)
            .filter(|&k| z.alive.data[k] && z.b.data[k] < 0 && z.state.data[k] != Z_CONTAINED)
            .map(|k| (field::cell_of_f32(f, z.x.data[k], z.y.data[k]), k))
            .collect();
        v.sort();
        ZIndex(v)
    }

    /// The dead within `reach` m of (x, y), in index order.
    pub fn within(&self, r: &Run, x: f64, y: f64, reach: f64) -> Vec<usize> {
        let (f, z) = (&r.snap.sim.sound, &r.snap.sim.Z);
        let cell = |v: f64, n: i64| ((v / f.cell as f64) as i64).clamp(0, n - 1);
        let (x0, x1) = (cell(x - reach, f.nx), cell(x + reach, f.nx));
        let mut out = vec![];
        for yy in cell(y - reach, f.ny)..=cell(y + reach, f.ny) {
            let lo = self.0.partition_point(|e| e.0 < (yy * f.nx + x0) as usize);
            let hi = self.0.partition_point(|e| e.0 <= (yy * f.nx + x1) as usize);
            out.extend(self.0[lo..hi].iter().map(|e| e.1));
        }
        out.retain(|&k| (f64::from(z.x.data[k]) - x).hypot(f64::from(z.y.data[k]) - y) <= reach);
        out
    }

    /// The dead in the 3x3 cells around (x, y), in index order.
    pub fn near(&self, r: &Run, x: f64, y: f64) -> Vec<usize> {
        let f = &r.snap.sim.sound;
        let cell = f.cell as f64;
        let (cx, cy) = ((x / cell) as i64, (y / cell) as i64);
        let mut out = vec![];
        for dy in -1..=1 {
            let yy = cy + dy;
            if yy < 0 || yy >= f.ny {
                continue;
            }
            let lo_c = (yy * f.nx + (cx - 1).max(0)) as usize;
            let hi_c = (yy * f.nx + (cx + 1).min(f.nx - 1)) as usize;
            let lo = self.0.partition_point(|e| e.0 < lo_c);
            let hi = self.0.partition_point(|e| e.0 <= hi_c);
            out.extend(self.0[lo..hi.max(lo)].iter().map(|e| e.1));
        }
        out
    }
}

/// Who of a group in the open has which of the undead in plain view, and how far off, m. A fight is between two
/// at a time: that one of a group can be got at says nothing of those with a house before them.
struct Lines(HashMap<usize, Vec<(usize, f64)>>);

impl Lines {
    /// (farther off than `most` nothing asks)
    fn new(r: &Run, people: &[usize], zs: &[usize], most: f64) -> Lines {
        let (h, zz) = (&r.snap.sim.H, &r.snap.sim.Z);
        let line = |z: usize, p: usize| {
            let (zx, zy, x, y) = (zz.x.data[z], zz.y.data[z], h.x.data[p], h.y.data[p]);
            let d = f64::from((zx - x).hypot(zy - y));
            (d <= most && !super::mind::hidden(r, zx, zy, x, y)).then_some((p, d))
        };
        Lines(zs.iter().map(|&z| (z, people.iter().filter_map(|&p| line(z, p)).collect())).collect())
    }

    fn between(&self, z: usize, p: usize) -> Option<f64> {
        self.0.get(&z)?.iter().find(|e| e.0 == p).map(|e| e.1)
    }

    /// How far the nearest is that one of the undead has before it.
    fn nearest(&self, z: usize) -> Option<f64> {
        self.0.get(&z)?.iter().map(|e| e.1).min_by(f64::total_cmp)
    }

    /// Whether somebody has any of `zs` before them within `reach` m.
    fn any(&self, p: usize, zs: &[usize], reach: f64) -> bool {
        zs.iter().any(|&z| self.between(z, p).is_some_and(|d| d <= reach))
    }
}

/// `combat.encounters`: every fight this tick, outdoors then indoors floor by floor.
pub(crate) fn encounters(r: &mut Run, g: &mut Generator, c: &mut Ctx) -> Result<()> {
    let zn = r.snap.sim.Z.n as usize;
    r.snap.sim.Z.bites_this_tick.data[..zn].iter_mut().for_each(|x| *x = 0);
    let nh = r.snap.sim.H.n as usize;
    let mut in_fight = vec![false; nh];
    let mut used_list: Vec<usize> = vec![];
    let contact = r.cfg.f("encounter.contact_m")?;
    let reach = r.cfg.f_opt("encounter.approach_m", 150.0)?;
    let near_miss_m = r.cfg.f("story.near_miss_m")?;
    let max_att = r.cfg.f("encounter.max_attackers")? as usize;
    let most = reach.max(2.0 * contact).max(near_miss_m + contact);
    let stealth_on = r.snap.sim.stealth.on;

    // ------------------------------------------------------------ outdoors
    let vis = undead::visible_humans(r);
    if !vis.is_empty() {
        super::walls::ensure_tree(r);
        let cells: Vec<usize> = {
            let s = &r.snap.sim;
            vis.iter().map(|&i| field::cell_of_f32(&s.sound, s.H.x.data[i], s.H.y.data[i])).collect()
        };
        let mut cand: Vec<usize> =
            vis.iter().zip(&cells).filter(|(_, &cc)| r.snap.sim.z_cnt3.data[cc] > 0.0).map(|(&i, _)| i).collect();
        if !cand.is_empty() {
            let zi = ZIndex::new(r);
            g.shuffle(&mut cand);
            // who else is standing nearby: people in the same cell can join a fight
            let mut by_cell: HashMap<usize, Vec<usize>> = HashMap::default();
            for (&i, &cc) in vis.iter().zip(&cells) {
                by_cell.entry(cc).or_default().push(i);
            }
            for i in cand {
                {
                    let h = &r.snap.sim.H;
                    if !h.alive.data[i] || h.b.data[i] >= 0 || in_fight[i] {
                        continue;
                    }
                }
                let (hx, hy) = (r.snap.sim.H.x.data[i], r.snap.sim.H.y.data[i]);
                let near = zi.near(r, f64::from(hx), f64::from(hy));
                if near.is_empty() {
                    continue;
                }
                // the people with them: within twice contact range, on foot, not already in a fight
                let mut side: Vec<usize> = {
                    let s = &r.snap.sim;
                    let cc = field::cell_of_f32(&s.sound, hx, hy);
                    let mut side = vec![i];
                    for &q in by_cell.get(&cc).map_or(&[][..], |v| &v[..]) {
                        let h = &s.H;
                        if q != i
                            && !in_fight[q]
                            && h.alive.data[q]
                            && h.b.data[q] < 0
                            && f64::from((h.x.data[q] - hx).hypot(h.y.data[q] - hy)) <= JOINS * contact
                            && !super::mind::hidden(r, hx, hy, h.x.data[q], h.y.data[q])
                        {
                            side.push(q);
                        }
                    }
                    side
                };
                // how far each of the dead is from the nearest of them: contact with any one of
                // the side is contact for the side (Python measures from `i` alone, so someone
                // standing with `i` could be taken out of the tick's fights by `i`'s turn with
                // the dead on them unfought; review of #24). One that has had its fill at a door is out of
                // it, and so is, for now, whoever has none of them before them (they have a turn of their own)
                let s = &r.snap.sim;
                let free = |&z: &usize| s.Z.alive.data[z] && !s.scratch_used.data[z] && !has_enough(r, z);
                let near: Vec<usize> = near.into_iter().filter(free).collect();
                let lines = Lines::new(r, &side, &near, most);
                side.retain(|&q| lines.any(q, &near, most));
                if side.first() != Some(&i) {
                    continue;
                }
                let (mut zs, mut d): (Vec<usize>, Vec<f64>) =
                    near.into_iter().filter_map(|z| Some((z, lines.nearest(z)?))).unzip();
                let close_of = |zs: &[usize], d: &[f64]| -> Vec<usize> {
                    zs.iter().zip(d).filter(|(_, &x)| x <= contact).map(|(&z, _)| z).collect()
                };
                let mut close = close_of(&zs, &d);
                // moving carefully, they may get past the undead that haven't seen them
                let mut slip = 0;
                if stealth_on {
                    slip = unseen(r, c, g, &side, &mut zs, &mut d, contact)?;
                    if slip > 0 {
                        close = close_of(&zs, &d);
                        if zs.is_empty() {
                            slipped(r, c, i, slip)?;
                            continue;
                        }
                    }
                }
                // one or two of the slow undead, and someone careful and able simply walks away
                if stealth_on && !close.is_empty() {
                    let within2: Vec<usize> =
                        zs.iter().zip(&d).filter(|(_, &x)| x <= 2.0 * contact).map(|(&z, _)| z).collect();
                    if break_away(r, c, g, &side, &within2)? {
                        side.iter().for_each(|&q| in_fight[q] = true);
                        continue;
                    }
                }
                // the dead coming at them across open ground: the armed get to shoot first
                let mut far: Vec<usize> = (0..zs.len()).filter(|&k| d[k] > contact && d[k] <= reach).collect();
                far.sort_by(|&a, &b| d[a].total_cmp(&d[b]));
                if !far.is_empty() {
                    let coming: Vec<usize> = far.iter().map(|&k| zs[k]).collect();
                    let after = {
                        let zz = &r.snap.sim.Z;
                        coming.iter().any(|&z| {
                            let th = zz.th.data[z];
                            (th >= 0 && side.contains(&(th as usize))) || zz.state.data[z] == Z_PURSUE
                        })
                    };
                    if after || !close.is_empty() {
                        approach(r, g, c, &side, &coming, (&lines, reach))?;
                        if close.is_empty() {
                            side.iter().for_each(|&q| in_fight[q] = true);
                            continue;
                        }
                    }
                }
                close.retain(|&z| r.snap.sim.Z.alive.data[z]);
                if close.is_empty() {
                    let missed =
                        |z: &&usize| lines.between(**z, i).is_some_and(|d| d > contact && d <= near_miss_m + contact);
                    let nm = zs.iter().filter(missed).count();
                    if slip > 0 {
                        slipped(r, c, i, slip)?;
                    } else if nm > 0 && r.snap.sim.H.aware.data[i] {
                        near_miss(r, i, nm);
                        c.t.near_misses += 1;
                    }
                    continue;
                }
                close.truncate(max_att * side.len());
                for &z in &close {
                    r.snap.sim.scratch_used.data[z] = true;
                }
                used_list.extend(&close);
                side.iter().for_each(|&q| in_fight[q] = true);
                c.t.fights += 1;
                // (those who can lend a hand)
                side.retain(|&q| lines.any(q, &close, JOINS * contact));
                fight(r, g, c, &side, &close, Some(&lines))?;
            }
        }
    }

    // ------------------------------------------------------------ indoors, per floor
    let groups: Vec<(i32, i8, Vec<usize>)> = {
        let s = &r.snap.sim;
        let zz = &s.Z;
        let mut zin: Vec<(i64, usize)> = (0..zn)
            .filter(|&z| zz.alive.data[z] && zz.b.data[z] >= 0 && zz.state.data[z] == Z_INSIDE)
            .filter(|&z| s.b_occ.data[zz.b.data[z] as usize] > 0)
            .map(|z| (i64::from(zz.b.data[z]) * 8 + i64::from(zz.floor.data[z]), z))
            .collect();
        zin.sort(); // by key, then id: numpy's stable argsort of ids in order
        let mut out: Vec<(i32, i8, Vec<usize>)> = vec![];
        for (k, z) in zin {
            let (b, fl) = ((k / 8) as i32, (k % 8) as i8);
            match out.last_mut() {
                Some(e) if e.0 == b && e.1 == fl => e.2.push(z),
                _ => out.push((b, fl, vec![z])),
            }
        }
        out
    };
    for (b, fl, zs) in groups {
        let people: Vec<usize> = emit::people_in(r, i64::from(b))
            .into_iter()
            .map(|p| p as usize)
            .filter(|&p| r.snap.sim.H.floor.data[p] == fl && !in_fight[p])
            .collect();
        if people.is_empty() {
            continue;
        }
        let mut zs: Vec<usize> = zs.into_iter().filter(|&z| r.snap.sim.Z.alive.data[z] && !has_enough(r, z)).collect();
        zs.truncate(max_att * people.len());
        if !zs.is_empty() {
            people.iter().for_each(|&q| in_fight[q] = true);
            c.t.indoor_fights += 1;
            fight(r, g, c, &people, &zs, None)?;
        }
    }
    for z in used_list {
        r.snap.sim.scratch_used.data[z] = false;
    }
    Ok(())
}

/// `combat.resolve`: one person and the dead on them (stepping out of a door, a turn in a car).
pub(crate) fn resolve(r: &mut Run, g: &mut Generator, c: &mut Ctx, i: usize, attackers: &[usize]) -> Result<()> {
    fight(r, g, c, &[i], attackers, None)
}

/// Whether one of the undead has its hands full for the rest of the tick: it has somebody, who still lives,
/// or has gone for one after the other already. Whoever else comes by gets past it.
fn has_enough(r: &Run, z: usize) -> bool {
    r.fought.get(&z).is_some_and(|(n, of)| *n >= IN_A_TICK || of.is_some_and(|p| r.snap.sim.H.alive.data[p]))
}

/// `Actions.exit_building`: `i` leaves building `b` on foot. The dead inside on the way down
/// (everyone below or on their floor; someone who knows the building meets only those on
/// their own floor, and from an upper floor a third of them, by the back stairs), up to six, and
/// some of those pressing at the walls that have not got somebody yet (fewer at night, half for someone who knows the sound
/// rule or the building, or as stealth lets a careful one slip out) are met at the door. They
/// step out beside it and fight whoever is there. True if they come through alive.
pub(crate) fn exit_building(r: &mut Run, g: &mut Generator, c: &mut Ctx, i: usize) -> Result<DoorFight> {
    let mut out = DoorFight::default();
    let mut b = r.snap.sim.H.b.data[i];
    if b < 0 {
        out.alive = true;
        return Ok(out);
    }
    // out of the count where they were (`move_inside` to the floor above, then out the door)
    r.snap.sim.b_occ.data[b as usize] -= 1;
    if r.snap.sim.world.b.r#type.data[b as usize] == B_BUNKER {
        // up the hatch into the building above first
        b = r.snap.sim.world.b.parent.data[b as usize];
        r.snap.sim.H.b.data[i] = b;
        r.snap.sim.H.floor.data[i] = 0;
    }
    let bu = b as usize;
    let fl = r.snap.sim.H.floor.data[i];
    let knows = {
        let h = &r.snap.sim.H;
        h.work.data[i] == b || h.home.data[i] == b
    };
    let mut attackers: Vec<usize> = vec![];
    if r.snap.sim.z_in_b.data[bu] > 0 {
        let s = &r.snap.sim;
        let z = &s.Z;
        let mut on_path: Vec<usize> = (0..z.n as usize)
            .filter(|&k| z.alive.data[k] && z.b.data[k] == b && z.state.data[k] != Z_CONTAINED)
            .filter(|&k| if knows { z.floor.data[k] == fl } else { z.floor.data[k] <= fl })
            .filter(|&k| !has_enough(r, k))
            .collect();
        if knows && fl > 0 && s.world.b.floors.data[bu] > 1 {
            on_path.truncate(on_path.len() / 3); // the back stairwell
        }
        on_path.truncate(6);
        out.inside = on_path.len();
        attackers = on_path;
        r.snap.sim.b_open.data[bu] = true;
    }
    // the way out: with the dead at the walls, by the door that fewest of them are at
    let walls_on = r.snap.sim.walls.on;
    let press = i64::from(r.snap.sim.b_pressure.data[bu]);
    let door = if walls_on {
        let at = if press > 0 { exits::pressing(r, bu) } else { Default::default() };
        exits::way_out(r, bu, &at, knows)?
    } else {
        0
    };
    if press > 0 {
        let pz: Vec<usize> = {
            let z = &r.snap.sim.Z;
            (0..z.n as usize)
                .filter(|&k| z.alive.data[k] && z.state.data[k] == Z_PRESS && z.tb.data[k] == b && !has_enough(r, k))
                .collect()
        };
        // (by the door with the fewest of them, and of those there some get at whoever comes out)
        let z = &r.snap.sim.Z;
        let side_of = |k: usize| walls::side(r, bu, f64::from(z.x.data[k]), f64::from(z.y.data[k]));
        let mut pz: Vec<usize> = pz.into_iter().filter(|&k| !walls_on || side_of(k) == door).collect();
        // (in a county without outlines nobody knows who is at which side: twice as many are not there)
        let per = if emit::is_night(r) { 2 } else { 1 } * if walls_on { 2 } else { 4 };
        let mut k = pz.len().div_ceil(per).min(6);
        if r.snap.sim.stealth.on {
            let there = !pz.is_empty() && k > 0;
            pz = at_the_door(r, g, c, i, pz, k, knows)?;
            k = pz.len();
            out.slipped = there && k == 0;
        } else if r.snap.sim.H.knows_sound_rule.data[i] || knows {
            k /= 2;
        }
        out.at_door = k.min(pz.len());
        attackers.extend(pz.into_iter().take(k));
    }
    let (x, y) = if walls_on {
        exits::outside(r, bu, door, g)?
    } else {
        let wb = &r.snap.sim.world.b;
        let (bx, by) = (f64::from(wb.x.data[bu]), f64::from(wb.y.data[bu]));
        (bx + g.uniform(-15.0, 15.0)?, by + g.uniform(-15.0, 15.0)?)
    };
    {
        let h = &mut r.snap.sim.H;
        h.b.data[i] = -1;
        h.mode.data[i] = M_WALK;
        h.floor.data[i] = 0;
        (h.x.data[i], h.y.data[i]) = (x as f32, y as f32);
    }
    if walls_on && out.at_door > 0 {
        // (they stand at the same wall, but a shed or the house next door can be between: that one gets there too late)
        walls::ensure_tree(r);
        let z = &r.snap.sim.Z;
        let mut at_door = attackers.split_off(out.inside);
        at_door.retain(|&k| !super::mind::hidden(r, z.x.data[k], z.y.data[k], x as f32, y as f32));
        out.at_door = at_door.len();
        attackers.extend(at_door);
    }
    if !attackers.is_empty() {
        out.fought = true;
        resolve(r, g, c, i, &attackers)?;
    }
    out.alive = r.snap.sim.H.alive.data[i];
    Ok(out)
}

/// What happened at the door ([`exit_building`]).
#[derive(Default, Debug, Clone, Copy)]
pub(crate) struct DoorFight {
    /// came out alive
    pub alive: bool,
    /// met anyone at all
    pub fought: bool,
    /// the dead met on the way down, and at the door
    pub inside: usize,
    pub at_door: usize,
    /// slipped past the dead at the walls (stealth)
    pub slipped: bool,
}

/// `Stealth.at_the_door`: of the `pz` pressing at the walls, which (`k` at most) get to `i` as
/// they step out. Surrounded (`stealth.wall_crowd` or more) there is no slipping out: the door
/// opens into them (half, for someone who knows the building). With one or two there, someone
/// careful may get out unnoticed: each of them notices as it would at a few meters.
fn at_the_door(
    r: &mut Run,
    g: &mut Generator,
    c: &mut Ctx,
    i: usize,
    pz: Vec<usize>,
    k: usize,
    knows: bool,
) -> Result<Vec<usize>> {
    if pz.is_empty() || k == 0 {
        return Ok(vec![]);
    }
    let careful = {
        let s = &r.snap.sim;
        s.stealth.scouting.data[i] || (s.H.aware.data[i] && s.H.knows_sound_rule.data[i])
    };
    if pz.len() as f64 >= r.cfg.f_opt("stealth.wall_crowd", 3.0)?.trunc() || !careful {
        let k2 = if knows { (k / 2).max(1) } else { k };
        return Ok(pz.into_iter().take(k2).collect());
    }
    let m = (1.15 - 0.06 * undead::st_level(r, &c.zc, i)).clamp(0.35, 1.5);
    let q = (1.4 * m - 0.4).clamp(0.15, 1.0);
    let n = k.min(pz.len());
    let mut seen = vec![];
    for &z in &pz[..n] {
        if g.random() < q {
            seen.push(z);
        }
    }
    if seen.is_empty() {
        slipped(r, c, i, pz.len())?;
    }
    Ok(seen)
}

/// `combat.approach`: the dead are coming across open ground: whoever has a gun and the nerve
/// shoots while they close, a round of fire for every ~40 m they still have to cover (fewer at
/// night, and not past what they can see). Each fires at those they have before them, within `reach` m, the
/// nearest first. The rest are met up close.
fn approach(
    r: &mut Run,
    g: &mut Generator,
    c: &mut Ctx,
    people: &[usize],
    zs: &[usize],
    (lines, reach): (&Lines, f64),
) -> Result<()> {
    let night = emit::is_night(r);
    let see = if night { r.cfg.f_opt("encounter.approach_see_night_m", 40.0)? } else { 1e9 };
    let mut shooters: Vec<(usize, Weapon)> = vec![];
    for &i in people.iter().filter(|&&i| lines.any(i, zs, reach)) {
        let h = &r.snap.sim.H;
        if !(h.alive.data[i] && h.gun.data[i] > 0 && h.ammo.data[i] > 0 && h.aware.data[i] && !h.asleep.data[i]) {
            continue;
        }
        if matches!(h.action.data[i], A_HIDE | A_FREEZE) || decide::nerve_eff(r, i) < 4.5 {
            continue;
        }
        if let Some(w) = c.a.gun(h.gun.data[i]) {
            shooters.push((i, w.clone()));
        }
    }
    if shooters.is_empty() {
        return Ok(());
    }
    c.t.approaches += 1;
    let tough = r.cfg.f_opt("encounter.zombie_toughness", 1.0)?;
    let contact = r.cfg.f("encounter.contact_m")?;
    let per_round = r.cfg.f_opt("encounter.approach_m_per_round", 40.0)?;
    let mut targets: Vec<(usize, Target)> = vec![];
    let mut down: Vec<usize> = vec![];
    let mut by: HashMap<usize, Vec<usize>> = HashMap::default();
    let mut fired_by: Vec<usize> = vec![];
    let mut got: Vec<(usize, usize)> = vec![];
    let mut n_shot: HashMap<usize, i64> = HashMap::default();
    let mut n_thr: HashMap<usize, i64> = HashMap::default();
    let page = r.clash(How::Approach, -1, people, zs);
    for (i, w) in &shooters {
        let i = *i;
        let arm = Arm::of(&w.name);
        let known = goes_for_head(r, i)?;
        let fa = f64::from(r.snap.sim.H.firearm.data[i]);
        let (shaky, steady_aim) =
            if c.a.nerves { c.a.steady(r, i) } else { (if r.snap.sim.H.fear.data[i] > 6.0 { 0.8 } else { 1.0 }, 1.0) };
        let arms_out = f64::from(arms::limbs_out(r, i).0);
        let mut mag = (if w.mag > 0 { w.mag } else { 999 }).min(i64::from(r.snap.sim.H.ammo.data[i]));
        let shots = w.shots + if w.per_skill > 0.0 { (fa / w.per_skill).floor() as i64 } else { 0 };
        let mut before: Vec<(usize, f64)> = zs.iter().filter_map(|&z| Some((z, lines.between(z, i)?))).collect();
        before.retain(|e| e.1 <= reach);
        before.sort_by(|a, b| a.1.total_cmp(&b.1));
        for (z, d) in before {
            if !r.snap.sim.Z.alive.data[z] || down.contains(&z) || d > see.min(w.max_m) {
                continue;
            }
            let aim = c.a.aim(w, fa, if known { 1.0 } else { 0.3 }, d, night) * steady_aim;
            let rounds = ((((d - contact) / per_round) as i64) + 1).clamp(1, 4);
            let p_hit = c.a.to_hit(w, fa, d, false) * shaky * (1.0 - 0.3 * arms_out);
            let ti = match targets.iter().position(|e| e.0 == z) {
                Some(t) => t,
                None => {
                    targets.push((z, Target::new(r, &c.a, z, tough)));
                    targets.len() - 1
                }
            };
            'rounds: for _ in 0..rounds {
                for _ in 0..shots {
                    if r.snap.sim.H.ammo.data[i] <= 0 || mag <= 0 {
                        break;
                    }
                    r.snap.sim.H.ammo.data[i] -= 1;
                    fired(r, "approach", 1);
                    mag -= 1;
                    if !fired_by.contains(&i) {
                        fired_by.push(i);
                    }
                    *n_shot.entry(i).or_default() += 1;
                    if g.random() >= p_hit {
                        r.blow(page, act(0, Deed::Shot, Came::Nothing, arm, i, z));
                    } else {
                        let pen = c.a.pen_at(w, d);
                        let s = arms::strike(r, g, &c.a, &mut targets[ti].1, w, aim, pen, 1.0)?;
                        r.blow(page, act(0, Deed::Shot, s.came(), arm, i, z));
                        if s.through {
                            by.entry(z).or_default().push(i);
                            *n_thr.entry(i).or_default() += 1;
                        }
                        if s.crip && !r.snap.sim.Z.crawl.data[z] {
                            r.snap.sim.Z.crawl.data[z] = true;
                            counter_add(r, "crippled", 1);
                        }
                        if s.down {
                            down.push(z);
                            match got.iter_mut().find(|e| e.0 == i) {
                                Some(e) => e.1 += 1,
                                None => got.push((i, 1)),
                            }
                            break;
                        }
                    }
                }
                if down.contains(&z) || mag <= 0 || r.snap.sim.H.ammo.data[i] <= 0 {
                    break 'rounds;
                }
            }
            if mag <= 0 || r.snap.sim.H.ammo.data[i] <= 0 {
                break;
            }
        }
    }
    fired_by.sort_unstable();
    for &i in &fired_by {
        let (x, y) = xy(r, i);
        let b = i64::from(r.snap.sim.H.b.data[i]);
        gunshot(r, x, y, b, i as i64)?;
    }
    arms::put_down(r, &down, &by, fired_by.len(), -1);
    c.t.put_down += down.len() as u64;
    for &(i, k) in &got {
        credit_kills(r, i, k);
    }
    let (x0, y0) = xy(r, people[0]);
    if !fired_by.is_empty() {
        let guns: HashMap<usize, &str> = shooters.iter().map(|(i, w)| (*i, w.name.as_str())).collect();
        let s = &r.snap.sim;
        let p = jl(fired_by.iter().map(|&i| {
            let k = got.iter().find(|e| e.0 == i).map_or(0, |e| e.1);
            let gear = s.H.gear.data[i];
            format!(
                "[{i},\"{}\",{},{},{},null,{}]",
                guns[&i],
                n_shot.get(&i).copied().unwrap_or(0),
                n_thr.get(&i).copied().unwrap_or(0),
                k,
                jopt_i((gear != 0).then_some(i64::from(gear)))
            )
        }));
        let zl = jl(targets.iter().map(|(z, _)| zline(r, *z, down.contains(z), s.Z.crawl.data[*z], &by, None)));
        let mut ev = Ev::new("combat")
            .s("ph", "shoot")
            .raw("people", jl(fired_by.iter().map(|i| i.to_string())))
            .raw("p", p)
            .raw("z", zl);
        if night {
            ev = ev.raw("night", "true".into());
        }
        r.log(ev.i("x", rd(x0)).i("y", rd(y0)));
    }
    if !down.is_empty() && (down.len() >= 3 || down.iter().any(|&z| r.snap.sim.Z.kind.data[z] != 0)) {
        let ppl = jl(people.iter().take(8).map(|p| p.to_string()));
        r.log(
            Ev::new("held_off")
                .raw("people", ppl)
                .i("down", down.len() as i64)
                .i("n", zs.len() as i64)
                .i("x", rd(x0))
                .i("y", rd(y0)),
        );
    }
    Ok(())
}

/// One of the dead in a combat line: [z, kind, "down"/"crippled", who got through, who it got
/// hold of, gear].
fn zline(r: &Run, z: usize, down: bool, crip: bool, by: &HashMap<usize, Vec<usize>>, held: Option<usize>) -> String {
    let zz = &r.snap.sim.Z;
    let mut who: Vec<usize> = by.get(&z).cloned().unwrap_or_default();
    who.sort_unstable();
    who.dedup();
    let state = if down {
        Some("down")
    } else if crip {
        Some("crippled")
    } else {
        None
    };
    let gear = zz.gear.data[z];
    format!(
        "[{z},{},{},{},{},{}]",
        jopt_s(kind_name(zz.kind.data[z])),
        jopt_s(state),
        if who.is_empty() { "null".into() } else { jl(who.iter().map(|p| p.to_string())) },
        jopt_i(held.map(|p| p as i64)),
        jopt_i((gear != 0).then_some(i64::from(gear)))
    )
}

/// `combat._Side`: one person in a fight: what they do and how well, worked out once.
struct Side {
    i: usize,
    fights: bool,
    gun: bool,
    w: Weapon,
    shots: i64,
    p_hit: f64,
    aim: f64,
    p_lunge: f64,
    pull: f64,
    /// dead
    out: bool,
    /// bitten or scratched in this fight
    hurt: bool,
    /// out from the pain, on the ground, and alive
    down: bool,
    /// one of the undead came for them in the round before
    pressed: bool,
    /// how likely they get loose from a single pair of hands in one round
    loose: f64,
    kills: usize,
    was_aware: bool,
    awake: bool,
    fired: i64,
    focus: bool,
    mag: i64,
    reloading: i64,
    skill: f64,
    dark: f64,
    shaky: f64,
    arms_out: f64,
    hits: i64,
    how: &'static str,
    used: Option<String>,
}

impl Side {
    fn new(r: &mut Run, c: &Ctx, i: usize, vig: f64) -> Result<Side> {
        let act = r.snap.sim.H.action.data[i];
        let nerve = decide::nerve_eff(r, i);
        let awake = !r.snap.sim.H.asleep.data[i];
        r.snap.sim.H.asleep.data[i] = false;
        let night = emit::is_night(r);
        let h = &r.snap.sim.H;
        let was_aware = h.aware.data[i];
        let mut fights = matches!(act, A_FIGHT | A_GUARD | A_APPROACH)
            || (awake && was_aware && nerve >= 5.0 && !matches!(act, A_HIDE | A_FREEZE | A_FLEE));
        if h.dependent.data[i] || !h.mobile.data[i] {
            fights = false;
        }
        // people who have never faced one try to restrain it, or shoot it in the chest; after
        // living through one (or a day of everyone knowing) they go for the head
        let kn = know_on(r)?;
        let known = goes_for_head(r, i)?;
        let skill = if known {
            1.0
        } else {
            (r.cfg.f("encounter.first_contact_kill_mult")? + 0.2 * f64::from(h.threats_survived.data[i])).min(1.0)
        };
        let shaky = if h.fear.data[i] > 6.0 { 0.8 } else { 1.0 };
        let dark = if night { 0.75 } else { 1.0 };
        let arms_out = f64::from(arms::limbs_out(r, i).0);
        let gun = fights && h.gun.data[i] > 0 && h.ammo.data[i] > 0;
        let fights = (fights && skill >= 0.5) || gun;
        let mut s = Side {
            i,
            fights,
            gun,
            w: c.a.melee(0).clone(),
            shots: 1,
            p_hit: 0.0,
            aim: 0.0,
            p_lunge: 0.0,
            pull: 0.0,
            out: false,
            hurt: false,
            down: false,
            pressed: false,
            loose: 0.0,
            kills: 0,
            was_aware,
            awake,
            fired: 0,
            focus: false,
            mag: 0,
            reloading: 0,
            skill,
            dark,
            shaky,
            arms_out,
            hits: 0,
            how: "",
            used: None,
        };
        s.arm(r, c);
        // who turns on the brute when there is one: the steady, and anyone holding a heavy gun
        s.focus = nerve >= 5.0 || (s.gun && s.w.pen >= 50.0);
        s.used = s.fights.then(|| s.w.name.clone());
        let h = &r.snap.sim.H;
        let me = f64::from(h.melee.data[i]);
        let cf = |k: &str| r.cfg.f(&format!("encounter.{k}"));
        // how likely a lunge at them lands: the same situations as always, per round now
        let mode = h.mode.data[i];
        let mut p = if !awake {
            cf("bite_asleep")?
        } else if mode == M_VEHICLE && r.snap.sim.V.state.data[h.veh.data[i].max(0) as usize] == V_MOVING {
            cf("bite_vehicle")?
        } else if mode == M_VEHICLE {
            cf("bite_vehicle")? * 3.0
        } else if !was_aware {
            cf("bite_unaware")?
        } else if s.fights {
            cf("bite_fight")? * (1.35 - me / 12.0)
        } else if act == A_FLEE || mode == M_WALK {
            cf("bite_flee")? * (1.45 - f64::from(h.fitness.data[i]) / 9.0)
        } else if act == A_FREEZE {
            cf("bite_flee")? * 1.6
        } else if act == A_HIDE {
            cf("bite_flee")?
        } else {
            cf("bite_flee")? * 1.2
        };
        if !h.mobile.data[i] || h.dependent.data[i] {
            p = p.max(0.5);
        }
        if kn {
            if act == A_APPROACH {
                p = p.max(r.cfg.f("know.restrain_bite")?); // arms around one, trying to hold it down
            }
            if frail(r, i)? {
                p *= r.cfg.f("know.frail_mult")?;
            }
        }
        p *= r.cfg.f_opt("encounter.bite_mult", 1.0)? * vig;
        // they have lived through this before: they keep something between them and it, never turn
        // their back in a doorway, don't let it get a hand on them. Not when asleep, or caught unaware.
        if awake && was_aware {
            p /= practice(r, i)?;
        }
        let p = p.clamp(0.01, 0.95);
        s.p_lunge = 1.0 - (1.0 - p).powf(1.0 / ROUNDS as f64);
        // a free fighter beside them pulls one off: strength and nerve
        s.pull = if s.fights { (0.08 + 0.04 * me + 0.02 * f64::from(h.fitness.data[i])).min(0.6) } else { 0.0 };
        // getting loose: a strong body, some practice, something hard in the hand
        if s.awake && h.mobile.data[i] && !h.dependent.data[i] {
            let (fit, ne) = (f64::from(h.fitness.data[i]), nerve);
            let grip = if s.gun || s.w.name != "fists" { 0.08 } else { 0.0 };
            s.loose = 0.30 + 0.035 * (fit - 5.0) + 0.025 * (me - 5.0) + 0.01 * (ne - 5.0) + grip;
            s.loose = (s.loose * if was_aware { 1.0 } else { 0.7 }).clamp(0.05, 0.7);
        }
        if s.arms_out > 0.0 {
            let less = 0.5f64.powf(s.arms_out);
            s.pull *= less;
            s.loose *= less;
        }
        Ok(s)
    }

    /// on their feet and still fighting
    fn able(&self) -> bool {
        self.fights && !self.out && !self.hurt
    }

    /// `_Side.arm`: what's in their hands, and how well they use it up close.
    fn arm(&mut self, r: &Run, c: &Ctx) {
        let h = &r.snap.sim.H;
        let i = self.i;
        let gun_w = if self.gun { c.a.gun(h.gun.data[i]) } else { None };
        let sk = if let Some(w) = gun_w {
            self.w = w.clone();
            let sk = f64::from(h.firearm.data[i]);
            self.shots = w.shots + if w.per_skill > 0.0 { (sk / w.per_skill).floor() as i64 } else { 0 };
            self.mag = (if w.mag > 0 { w.mag } else { 999 }).min(i64::from(h.ammo.data[i]));
            sk
        } else {
            self.gun = false;
            // the unaware fight with whatever is in their hands: nothing
            self.w = c.a.melee(if self.was_aware { h.melee_w.data[i] } else { 0 }).clone();
            self.shots = 1;
            self.mag = 0;
            f64::from(h.melee.data[i])
        };
        let (mut shaky, mut steady_aim) = (self.shaky, 1.0);
        if self.gun && c.a.nerves {
            // a gun in shaking hands (arms.nerves)
            (shaky, steady_aim) = c.a.steady(r, i);
        }
        self.p_hit = c.a.to_hit(&self.w, sk, 0.0, true) * self.dark * shaky * (1.0 - 0.3 * self.arms_out);
        self.aim = c.a.aim(&self.w, sk, self.skill, 0.0, emit::is_night(r)) * steady_aim;
    }
}

/// Whom one of the undead goes for in the open: the nearest of `of`, but not before they are clearly
/// nearer than the one it is after. Nobody, if there is nobody.
fn goes_for(r: &Run, z: usize, now: Option<usize>, of: impl Iterator<Item = usize>) -> Option<usize> {
    let s = &r.snap.sim;
    let far = |p: usize| (s.H.x.data[p] - s.Z.x.data[z]).hypot(s.H.y.data[p] - s.Z.y.data[z]);
    of.map(|p| (far(p) * if now == Some(p) { super::mind::NEARER as f32 } else { 1.0 }, p))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|e| e.1)
}

/// What struggling and helping in a round did to the undead.
#[derive(Default)]
struct Undone {
    /// held up for this round
    off: Vec<usize>,
    lame: Vec<usize>,
    down: Vec<usize>,
    /// (one of the undead, who hit it)
    hit: Vec<(usize, usize)>,
    /// people who have used up their round
    busy: Vec<usize>,
    /// whoever got one of the undead off somebody it had hold of: who, off whom, how often, and which line says so
    freed: Vec<(usize, usize, i64, usize)>,
}

impl Undone {
    /// `a` got `z` off `b`, by hand or with a blow. That is on record once for each two of a fight, at the moment it
    /// was first so: among the bites and the deaths of that fight, as they followed each other.
    fn freed(&mut self, r: &mut Run, a: usize, b: usize, z: usize, hand: bool) {
        if let Some(f) = self.freed.iter_mut().find(|f| (f.0, f.1) == (a, b)) {
            f.2 += 1;
            let line = &mut r.snap.meta.events[f.3];
            let end = line.rfind(',').expect("how often is the last it says");
            line.truncate(end);
            line.push_str(&format!(",\"n\":{}}}", f.2));
            return;
        }
        let ev = Ev::new("pulled_off").i("a", a as i64).i("b", b as i64).i("z", z as i64);
        self.freed.push((a, b, 1, r.snap.meta.events.len()));
        r.log(ev.s("how", if hand { "hands" } else { "blow" }).i("n", 1));
    }

    /// Into the fight's own lists.
    fn settle(
        &mut self,
        gone: &mut Vec<usize>,
        staggered: &mut Vec<usize>,
        crippled: &mut Vec<usize>,
        hit_by: &mut HashMap<usize, Vec<usize>>,
    ) {
        gone.append(&mut self.down);
        staggered.append(&mut self.off);
        for (z, by) in self.hit.drain(..) {
            hit_by.entry(z).or_default().push(by);
        }
        for z in self.lame.drain(..) {
            if !crippled.contains(&z) {
                crippled.push(z);
            }
        }
    }

    /// A blow to one that has hold of somebody. Whether it lets go.
    #[allow(clippy::too_many_arguments)]
    fn strike(
        &mut self,
        r: &mut Run,
        g: &mut Generator,
        a: &arms::Arms,
        page: super::blows::Page,
        (round, deed): (usize, Deed),
        s: &mut Side,
        z: usize,
        (p_hit, aim): (f64, f64),
        tg: &mut HashMap<usize, Target>,
    ) -> Result<bool> {
        let arm = Arm::of(&s.w.name);
        if g.random() >= p_hit {
            r.blow(page, act(round, deed, Came::Nothing, arm, s.i, z));
            return Ok(false);
        }
        let st = arms::strike(r, g, a, tg.get_mut(&z).unwrap(), &s.w, aim, s.w.pen, 1.0)?;
        r.blow(page, act(round, deed, st.came(), arm, s.i, z));
        if st.through {
            self.hit.push((z, s.i));
            s.hits += 1;
        }
        if st.crip {
            self.lame.push(z);
        }
        if st.down {
            self.down.push(z);
            s.kills += 1;
        } else if st.stag || st.crip {
            self.off.push(z);
        }
        Ok(st.down || st.stag || st.crip)
    }
}

/// Somebody held tries to get loose, from one of those who have them. Nobody takes aim like that: one with a
/// pistol may put it to the body, whoever has a long gun or a tool can only pry with it.
#[allow(clippy::too_many_arguments)]
fn struggle(
    r: &mut Run,
    g: &mut Generator,
    c: &Ctx,
    page: super::blows::Page,
    round: usize,
    s: &mut Side,
    holds: &mut BTreeMap<usize, usize>,
    tg: &mut HashMap<usize, Target>,
    kind: &HashMap<usize, i8>,
    out: &mut Undone,
) -> Result<()> {
    out.busy.push(s.i);
    if s.loose <= 0.0 {
        return Ok(());
    }
    // (off the easiest to get rid of first: a brute last)
    let mut by: Vec<usize> = holds.iter().filter(|h| *h.1 == s.i).map(|h| *h.0).collect();
    by.sort_by_key(|z| kind[z] == BRUTE);
    let (z, n) = (by[0], by.len());
    let pistol = s.able() && s.gun && s.w.name == "handgun" && s.mag > 0 && r.snap.sim.H.ammo.data[s.i] > 0;
    if pistol && g.random() < POINT_BLANK {
        r.snap.sim.H.ammo.data[s.i] -= 1;
        fired(r, "close", 1);
        s.mag -= 1;
        s.fired += 1;
        // (against the body: hard to miss, and seldom the head)
        let how = (0.7 * s.shaky, 0.3 * s.aim);
        if out.strike(r, g, &c.a, page, (round, Deed::Shot), s, z, how, tg)? {
            holds.remove(&z);
        }
        return Ok(());
    }
    let mut p = s.loose * EACH_MORE.powi(n as i32 - 1) * if s.hurt { 0.7 } else { 1.0 };
    if kind[&z] == BRUTE {
        p *= 0.15;
    } else {
        p /= undead::vigor(r, z).clamp(0.6, 1.4);
        if r.snap.sim.Z.crawl.data[z] {
            p *= 1.4;
        }
        p *= 1.0 + 0.3 * f64::from(tg[&z].arms_gone());
    }
    let free = g.random() < p.min(0.85);
    r.blow(page, act(round, Deed::Struggle, if free { Came::Staggered } else { Came::Nothing }, Arm::Hands, s.i, z));
    if free {
        holds.remove(&z);
        out.off.push(z);
    }
    Ok(())
}

/// Somebody free goes to the help of `of`, who is held by `z`: with a blade or a club at it, or by pulling.
#[allow(clippy::too_many_arguments)]
fn help(
    r: &mut Run,
    g: &mut Generator,
    c: &Ctx,
    page: super::blows::Page,
    round: usize,
    s: &mut Side,
    (of, z): (usize, usize),
    holds: &mut BTreeMap<usize, usize>,
    tg: &mut HashMap<usize, Target>,
    kind: &HashMap<usize, i8>,
    out: &mut Undone,
) -> Result<()> {
    if !s.gun && s.w.name != "fists" && g.random() < 0.6 {
        let how = (s.p_hit, s.aim);
        if out.strike(r, g, &c.a, page, (round, Deed::Swing), s, z, how, tg)? {
            holds.remove(&z);
            out.freed(r, s.i, of, z, false);
        }
        return Ok(());
    }
    // (a brute lets go only for several)
    let p = (HELPS * s.pull).min(0.85) * if kind[&z] == BRUTE { 0.35 } else { 1.0 };
    let off = g.random() < p;
    let came = if off { Came::Staggered } else { Came::Nothing };
    r.blow(page, Blow { of: of as u32, ..act(round, Deed::Pull, came, Arm::Hands, s.i, z) });
    if off {
        holds.remove(&z);
        out.off.push(z);
        out.freed(r, s.i, of, z, true);
    }
    Ok(())
}

/// `combat.fight`: the people against the dead on them, four rounds, and more for whoever is held then. (Phase
/// 3G: a lunge that lands takes hold. The teeth follow a round later, unless they get loose or are helped.)
/// `lines`: in the open, who has whom before them. Whatever one does to another there, they can see each other
/// and are near enough.
fn fight(
    r: &mut Run,
    g: &mut Generator,
    c: &mut Ctx,
    people: &[usize],
    attackers: &[usize],
    lines: Option<&Lines>,
) -> Result<()> {
    let indoors = lines.is_none();
    let people: Vec<usize> = people.iter().copied().filter(|&p| r.snap.sim.H.alive.data[p]).collect();
    let zs: Vec<usize> = attackers.iter().copied().filter(|&z| r.snap.sim.Z.alive.data[z]).collect();
    if people.is_empty() || zs.is_empty() {
        return Ok(());
    }
    if indoors {
        super::rooms::gather(r, &people, &zs)?;
    }
    let near = JOINS * r.cfg.f("encounter.contact_m")?;
    let sees = |z: usize, p: usize| lines.is_none_or(|l| l.between(z, p).is_some());
    let meets = |z: usize, p: usize| lines.is_none_or(|l| l.between(z, p).is_some_and(|d| d <= near));
    let vig = zs.iter().map(|&z| undead::vigor(r, z)).sum::<f64>() / zs.len() as f64;
    let tough = r.cfg.f_opt("encounter.zombie_toughness", 1.0)?;
    let mut sides: Vec<Side> = vec![];
    for &p in &people {
        sides.push(Side::new(r, c, p, vig)?);
    }
    // those who fight go first; the rest are who the dead reach first
    {
        let h = &r.snap.sim.H;
        sides.sort_by(|a, b| (!a.fights, -h.melee.data[a.i]).partial_cmp(&(!b.fights, -h.melee.data[b.i])).unwrap());
    }
    let mut tg: HashMap<usize, Target> = zs.iter().map(|&z| (z, Target::new(r, &c.a, z, tough))).collect();
    let kind: HashMap<usize, i8> = zs.iter().map(|&z| (z, r.snap.sim.Z.kind.data[z])).collect();
    let brutes: Vec<usize> = zs.iter().copied().filter(|z| kind[z] == BRUTE).collect();
    let mut gone: Vec<usize> = vec![];
    let mut hit_by: HashMap<usize, Vec<usize>> = HashMap::default();
    let mut broke: Vec<usize> = vec![];
    if !brutes.is_empty() {
        // the sight of one: people without much nerve drop what they're doing and run, unless
        // they have a gun in their hands and people beside them
        let company = sides.iter().filter(|s| s.fights).count() >= 3;
        for s in sides.iter_mut() {
            let ne = decide::nerve_eff(r, s.i);
            if !s.fights || ne >= 6.5 {
                continue;
            }
            let p_break = (if company && s.gun { 0.15 } else { 0.5 }) + if ne < 4.0 { 0.2 } else { 0.0 };
            if g.random() < p_break {
                s.fights = false;
                s.gun = false;
                s.p_lunge = (s.p_lunge * 1.3).min(0.9);
                broke.push(s.i);
            }
        }
    }
    let house = if indoors { r.snap.sim.H.b.data[people[0]] } else { -1 };
    let page = r.clash(How::Close, house, &people, &zs);
    for &i in &broke {
        r.blow(page, act(0, Deed::Break, Came::Nothing, Arm::Hands, i, NOBODY));
    }
    let focus_p = r.cfg.f_opt("encounter.focus_brute", 0.75)?;
    let brute_pin = r.cfg.f_opt("encounter.brute_pin", 0.3)?;
    let bite_share = r.cfg.f_opt("encounter.bite_share", 0.6)?;
    let kill_extra = r.cfg.f("encounter.kill_outright_per_extra")?;
    let pick = |g: &mut Generator, s: &Side, standing: &[usize]| -> Result<usize> {
        if !brutes.is_empty() && s.focus {
            if let Some(&b) = standing.iter().find(|z| kind[*z] == BRUTE) {
                if g.random() < focus_p {
                    return Ok(b);
                }
            }
        }
        Ok(standing[g.integers(0, standing.len() as i64)? as usize])
    };
    let mut staggered: Vec<usize> = vec![];
    let mut undone = Undone::default();
    let mut crippled: Vec<usize> = vec![];
    let (mut bitten, mut scratched, mut killed): (Vec<usize>, Vec<usize>, Vec<usize>) = (vec![], vec![], vec![]);
    let mut got_hold: HashMap<usize, usize> = HashMap::default();
    // whom each of the undead is after
    let mut goal: HashMap<usize, usize> = {
        let zz = &r.snap.sim.Z;
        let of =
            |&z: &usize| usize::try_from(zz.th.data[z]).ok().filter(|_| zz.state.data[z] == Z_PURSUE).map(|p| (z, p));
        zs.iter().filter_map(of).collect()
    };
    // who has hold of whom: what lands is a grab first, and the teeth come in the round after, unless
    // they get loose or somebody gets it off them
    let mut holds: BTreeMap<usize, usize> = BTreeMap::new();
    // (those still held after the four rounds have more, in which nothing else happens: see `HELD_ROUNDS`)
    let last_round = ROUNDS - 1 + r.cfg.f_opt("encounter.held_rounds", HELD_ROUNDS)?.clamp(1.0, 100.0) as usize;
    // (how much worse another bite makes it in those, of what it does before: as much, unless somebody tries it out)
    let held_hurt = r.cfg.f_opt("encounter.held_hurt", 1.0)?.clamp(0.0, 1.0);
    let mut till = 0;
    for round in 0..=last_round {
        let (only_held, last) = (round >= ROUNDS, round == last_round);
        let standing: Vec<usize> = zs.iter().copied().filter(|z| !gone.contains(z)).collect();
        if standing.is_empty() || only_held && holds.is_empty() {
            break;
        }
        till = round;
        let worse = if only_held { held_hurt } else { 1.0 };
        for s in sides.iter_mut() {
            if !s.out && !s.down && holds.values().any(|p| *p == s.i) {
                struggle(r, g, c, page, round, s, &mut holds, &mut tg, &kind, &mut undone)?;
            }
        }
        undone.settle(&mut gone, &mut staggered, &mut crippled, &mut hit_by);
        let caught: Vec<usize> = sides.iter().map(|s| s.i).filter(|i| holds.values().any(|p| p == i)).collect();
        // (whoever got loose has had their round, too)
        let busy: Vec<usize> = std::mem::take(&mut undone.busy);
        // ---- the living attack
        // hand to hand: everyone picks who to go for first, so the ones on the same brute can
        // help each other
        let mut swing_at: HashMap<usize, usize> = HashMap::default();
        for s in &sides {
            if s.able() && !s.gun && !only_held && !busy.contains(&s.i) {
                let before: Vec<usize> = standing.iter().copied().filter(|&z| meets(z, s.i)).collect();
                if !before.is_empty() {
                    swing_at.insert(s.i, pick(g, s, &before)?);
                }
            }
        }
        let mut on_brute: HashMap<usize, usize> = HashMap::default();
        for z in swing_at.values() {
            if kind[z] == BRUTE {
                *on_brute.entry(*z).or_default() += 1;
            }
        }
        #[allow(clippy::needless_range_loop)] // sides[k].arm needs the run alongside
        for k in 0..sides.len() {
            if !sides[k].able() || busy.contains(&sides[k].i) {
                continue;
            }
            // somebody beside them is held: get it off them, by hand or with what they carry
            let me = sides[k].i;
            // (whoever holds them, a brute last)
            let holder = |p: usize| {
                let by = holds.iter().filter(|h| *h.1 == p && meets(*h.0, me)).map(|h| *h.0);
                by.min_by_key(|z| (kind[z] == BRUTE, *z)).map(|z| (p, z))
            };
            let next: Vec<(usize, usize)> = caught.iter().copied().filter(|p| *p != me).filter_map(holder).collect();
            if !next.is_empty() && (only_held || g.random() < if sides[k].gun { 0.5 } else { 0.85 }) {
                let of = next[k % next.len()];
                help(r, g, c, page, round, &mut sides[k], of, &mut holds, &mut tg, &kind, &mut undone)?;
                undone.settle(&mut gone, &mut staggered, &mut crippled, &mut hit_by);
                continue;
            }
            if only_held {
                continue;
            }
            if sides[k].gun && sides[k].reloading > 0 {
                sides[k].reloading -= 1; // thumbing rounds in while they come
                let arm = Arm::of(&sides[k].w.name);
                r.blow(page, act(round, Deed::Reload, Came::Nothing, arm, sides[k].i, NOBODY));
                continue;
            }
            // (with one reaching for them there is time for half as many shots, and worse ones)
            let hurried = sides[k].gun && sides[k].pressed;
            for _ in 0..if hurried { (sides[k].shots + 1) / 2 } else { sides[k].shots } {
                let before = |z: &usize| !gone.contains(z) && meets(*z, me);
                let mut standing: Vec<usize> = zs.iter().copied().filter(before).collect();
                // nobody fires into a struggle while there is anything else to fire at
                if sides[k].gun && standing.iter().any(|z| !holds.contains_key(z)) {
                    standing.retain(|z| !holds.contains_key(z));
                }
                if standing.is_empty() {
                    break;
                }
                let si = sides[k].i;
                let z = if sides[k].gun {
                    if r.snap.sim.H.ammo.data[si] <= 0 {
                        // dry: club them with it, or whatever's to hand
                        sides[k].gun = false;
                        sides[k].arm(r, c);
                        break;
                    }
                    if sides[k].mag <= 0 {
                        let s = &mut sides[k];
                        s.mag = (if s.w.mag > 0 { s.w.mag } else { 999 }).min(i64::from(r.snap.sim.H.ammo.data[si]));
                        s.reloading = (s.w.reload - 1).max(0);
                        let arm = Arm::of(&s.w.name);
                        r.blow(page, act(round, Deed::Reload, Came::Nothing, arm, si, NOBODY));
                        break;
                    }
                    let z = pick(g, &sides[k], &standing)?;
                    r.snap.sim.H.ammo.data[si] -= 1;
                    fired(r, "close", 1);
                    sides[k].mag -= 1;
                    sides[k].fired += 1;
                    z
                } else {
                    match swing_at.get(&si) {
                        Some(&z) if !gone.contains(&z) => z,
                        _ => pick(g, &sides[k], &standing)?,
                    }
                };
                let (deed, arm) = (if sides[k].gun { Deed::Shot } else { Deed::Swing }, Arm::of(&sides[k].w.name));
                let mut p_hit = sides[k].p_hit * if hurried { PRESSED } else { 1.0 };
                if sides[k].gun && holds.contains_key(&z) {
                    p_hit *= CAREFUL;
                }
                if g.random() >= p_hit {
                    r.blow(page, act(round, deed, Came::Nothing, arm, si, z));
                    continue;
                }
                let (w, aim) = (sides[k].w.clone(), sides[k].aim);
                let st = arms::strike(r, g, &c.a, tg.get_mut(&z).unwrap(), &w, aim, w.pen, 1.0)?;
                r.blow(page, act(round, deed, st.came(), arm, si, z));
                if st.through {
                    hit_by.entry(z).or_default().push(si);
                    sides[k].hits += 1;
                }
                if st.stag && !staggered.contains(&z) {
                    staggered.push(z);
                }
                if st.crip && !crippled.contains(&z) {
                    crippled.push(z);
                }
                if st.down {
                    gone.push(z);
                    sides[k].kills += 1;
                }
                if st.down || st.stag || st.crip {
                    holds.remove(&z);
                }
            }
        }
        // ---- the dead attack
        let standing: Vec<usize> = zs.iter().copied().filter(|z| !gone.contains(z) && !staggered.contains(z)).collect();
        staggered.clear();
        let mut targets: Vec<usize> = (0..sides.len()).filter(|&k| !sides[k].out).collect();
        if standing.is_empty() || targets.is_empty() {
            continue;
        }
        // indoors nobody knows who stands where: they go for whoever is easiest to reach first, then
        // spread out over the rest. In the open each goes for the nearest.
        targets.sort_by(|&a, &b| sides[b].p_lunge.partial_cmp(&sides[a].p_lunge).unwrap());
        let mut on: Vec<(usize, Vec<usize>)> = vec![];
        let ids: Vec<usize> = targets.iter().map(|&t| sides[t].i).collect();
        let room = AROUND.max(standing.len().div_ceil(ids.len()));
        for (&z, &p) in &holds {
            match on.iter_mut().find(|e| e.0 == p) {
                Some(e) => e.1.push(z),
                None => on.push((p, vec![z])),
            }
        }
        sides.iter_mut().for_each(|s| s.pressed = false);
        for (k, &z) in standing.iter().filter(|z| !only_held && !holds.contains_key(z)).enumerate() {
            let who = if indoors {
                Some(ids[k % ids.len()])
            } else {
                let full = |p: usize| on.iter().any(|e| e.0 == p && e.1.len() >= room);
                goes_for(r, z, goal.get(&z).copied(), ids.iter().copied().filter(|&p| meets(z, p) && !full(p)))
            };
            // (nobody it can get at)
            let Some(who) = who else { continue };
            goal.insert(z, who);
            match on.iter_mut().find(|e| e.0 == who) {
                Some(e) => e.1.push(z),
                None => on.push((who, vec![z])),
            }
        }
        let on_list = |who: usize| -> Vec<usize> { on.iter().find(|e| e.0 == who).map_or(vec![], |e| e.1.clone()) };
        for &ks in &targets {
            let si = sides[ks].i;
            let theirs = on_list(si);
            // (a brute first)
            let mut teeth: Vec<usize> = theirs.iter().copied().filter(|z| holds.contains_key(z)).collect();
            teeth.sort_by_key(|z| kind[z] != BRUTE);
            for &z in theirs.iter().filter(|z| !teeth.contains(z)) {
                sides[ks].pressed = true;
                let mut p = sides[ks].p_lunge * GRABS;
                if sides[ks].down {
                    p = 0.9; // (there is nothing to keep it off)
                } else if !teeth.is_empty() {
                    p *= 1.5; // they can't ward off another
                }
                if r.snap.sim.Z.crawl.data[z] || crippled.contains(&z) {
                    p *= 0.6; // from the floor: ankles, if you're careless
                }
                let ag = tg[&z].arms_gone();
                if ag > 0 {
                    p *= 1.0 - 0.3 * f64::from(ag); // fewer hands to get hold of you with
                }
                if kind[&z] == BRUTE {
                    p = (p * 1.5).max(BRUTE_LUNGE); // skill doesn't keep it off you...
                    if let Some(&nb) = on_brute.get(&z) {
                        if nb >= 2 {
                            // ...but several people hanging off it do
                            p *= (1.0 - brute_pin * (nb as f64 - 1.0)).max(0.3);
                        }
                    }
                } else if kind[&z] == LURKER && round == 0 {
                    p *= 3.0; // nobody saw it there
                }
                let caught = g.random() < p.min(0.9);
                let came = if caught { Came::Held } else { Came::Nothing };
                r.blow(page, act(round, Deed::Lunge, came, Arm::Hands, z, si));
                if caught {
                    holds.insert(z, si);
                }
            }
            let Some(&biter) = teeth.first() else { continue };
            if sides[ks].down {
                // ---- they feed. Whoever is dragged off in time lives, with what the bite gave them
                if last || g.random() < EATEN {
                    outcome::kill_by(r, g, &mut c.w, si, biter as i64, Wound::Bitten)?;
                    r.blow(page, act(round, Deed::Feed, Came::Killed, Arm::Hands, biter, si));
                    killed.push(si);
                    bitten.retain(|&p| p != si);
                    holds.retain(|_, p| *p != si);
                    sides[ks].out = true;
                    sides[ks].how = "killed";
                    c.t.killed += 1;
                    if let Some((_, rc)) = r.snap.sim.specials.rec.0.iter_mut().find(|(k, _)| *k == biter as i64) {
                        rc.kills += 1;
                    }
                } else {
                    outcome::hurt(r, g, si, worse, None, 0.2)?;
                    r.blow(page, act(round, Deed::Feed, Came::Torn, Arm::Hands, biter, si));
                }
                continue;
            }
            got_hold.insert(biter, si);
            r.snap.sim.Z.kills.data[biter] += 1;
            let n_on = theirs.len();
            // whoever is bitten or scratched has done with fighting for now, but is still somebody to go for
            sides[ks].hurt = true;
            let was_bitten = r.snap.sim.H.infected.data[si];
            let (x, y) = xy(r, si);
            let b = i64::from(r.snap.sim.H.b.data[si]);
            scream(r, x, y, b, si as i64)?;
            let mut p_dead = 1.0 - (1.0 - kill_extra).powi(n_on.saturating_sub(2) as i32);
            if !r.snap.sim.H.mobile.data[si] || !sides[ks].awake {
                p_dead = p_dead.max(0.35);
            }
            // (and the less there is left of somebody, the sooner it is the end of them)
            let torn = f64::from(r.snap.sim.H.injury.data[si]) - TORN_FROM;
            p_dead = 1.0 - (1.0 - p_dead) * (1.0 - (TORN * torn).clamp(0.0, 1.0));
            if kind[&biter] == BRUTE {
                p_dead = p_dead.max(0.85); // what it gets hold of, it crushes
            }
            // teeth or nails: the more of them on you, the more it holds you still, the likelier the
            // teeth; one with no arms left can only bite
            let p_bite = if tg[&biter].arms_gone() >= 2 {
                1.0
            } else {
                let h = &r.snap.sim.H;
                bite_share
                    + 0.12 * n_on.saturating_sub(1) as f64
                    + if !sides[ks].awake || !h.mobile.data[si] { 0.3 } else { 0.0 }
                    - 0.03 * (f64::from(h.melee.data[si]) - 5.0)
            };
            let mut was_killed = false;
            // (only a brute kills somebody who is still on their feet. With the others it is the pain that puts them
            // out, and then they are fed on)
            // (in the very last round they are overpowered, whatever the dice say)
            let done_for = g.random() < p_dead || last;
            let felled = done_for && kind[&biter] != BRUTE;
            if done_for && !felled {
                outcome::kill_by(r, g, &mut c.w, si, biter as i64, Wound::Crushed)?;
                killed.push(si);
                bitten.retain(|&p| p != si);
                scratched.retain(|&p| p != si);
                was_killed = true;
                holds.retain(|_, p| *p != si);
                sides[ks].out = true;
                sides[ks].how = "killed";
                c.t.killed += 1;
            } else {
                let scratch = !felled && teeth_or_nails(g, p_bite) == Wound::Scratched;
                if !was_bitten {
                    bite(r, g, si, biter as i64, scratch)?;
                    let h = &r.snap.sim.H;
                    let looks =
                        |o: usize| indoors || !super::mind::hidden(r, h.x.data[o], h.y.data[o], x as f32, y as f32);
                    let seen = sides.iter().any(|o| o.i != si && !o.out && o.awake && h.alive.data[o.i] && looks(o.i));
                    if !scratch && seen {
                        r.snap.sim.bite_seen.data[si] = true; // the others saw the teeth go in (watch_turn)
                    }
                    if scratch {
                        if !scratched.contains(&si) {
                            scratched.push(si);
                        }
                        c.t.scratched += 1;
                        sides[ks].how = "scratched";
                    } else {
                        scratched.retain(|&p| p != si);
                        bitten.push(si);
                        c.t.bitten += 1;
                        sides[ks].how = "bitten";
                    }
                } else {
                    if sides[ks].how.is_empty() {
                        sides[ks].how = "torn";
                    }
                    // bitten already: torn up worse
                    outcome::hurt(r, g, si, worse * if scratch { 0.8 } else { 2.0 }, None, 0.2)?;
                }
            }
            let came = match sides[ks].how {
                "killed" => Came::Killed,
                _ if felled => Came::Felled,
                _ if was_bitten => Came::Torn,
                "scratched" => Came::Scratched,
                _ => Came::Bitten,
            };
            r.blow(page, act(round, Deed::Bite, came, Arm::Hands, biter, si));
            if felled {
                sides[ks].down = true;
                if last {
                    // (nobody is left who could still get it off them)
                    outcome::kill_by(r, g, &mut c.w, si, biter as i64, Wound::Bitten)?;
                    r.blow(page, act(round, Deed::Feed, Came::Killed, Arm::Hands, biter, si));
                    was_killed = true;
                    killed.push(si);
                    bitten.retain(|&p| p != si);
                    holds.retain(|_, p| *p != si);
                    sides[ks].out = true;
                    sides[ks].how = "killed";
                    c.t.killed += 1;
                }
            }
            if matches!(kind[&biter], BRUTE | HOWLER) {
                // `Specials.struck`
                if let Some((_, rc)) = r.snap.sim.specials.rec.0.iter_mut().find(|(k, _)| *k == biter as i64) {
                    if was_killed {
                        rc.kills += 1;
                    } else {
                        rc.bitten += 1;
                    }
                }
            }
        }
    }
    debug_assert!(holds.is_empty(), "a fight is over and somebody is held: {holds:?}");
    // ---- what's left
    // (whoever still lies there is dragged off by those who stand, or left to the undead)
    for ks in (0..sides.len()).filter(|&k| sides[k].down && !sides[k].out).collect::<Vec<_>>() {
        let si = sides[ks].i;
        let over = zs.iter().copied().find(|z| !gone.contains(z) && meets(*z, si));
        let (x, y) = xy(r, si);
        match over.filter(|_| !sides.iter().any(|o| o.able())) {
            Some(z) => {
                outcome::kill_by(r, g, &mut c.w, si, z as i64, Wound::Bitten)?;
                r.blow(page, act(till, Deed::Feed, Came::Killed, Arm::Hands, z, si));
                killed.push(si);
                bitten.retain(|&p| p != si);
                (sides[ks].out, sides[ks].how) = (true, "killed");
                c.t.killed += 1;
            }
            None => {
                let b = i64::from(r.snap.sim.H.b.data[si]);
                let ev = Ev::new("went_down").i("a", si as i64);
                let ev = if b >= 0 { ev.i("bld", b) } else { ev };
                r.log(ev.i("x", rd(x)).i("y", rd(y)));
                r.seen(si, &[]);
                counter_add(r, "went_down", 1);
            }
        }
    }
    for &z in &zs {
        let e = r.fought.entry(z).or_default();
        *e = (e.0.saturating_add(1), got_hold.get(&z).copied());
    }
    let dead_z: Vec<usize> = zs.iter().copied().filter(|z| gone.contains(z)).collect();
    let new_crawl: Vec<usize> =
        crippled.iter().copied().filter(|z| !gone.contains(z) && !r.snap.sim.Z.crawl.data[*z]).collect();
    if !new_crawl.is_empty() {
        for &z in &new_crawl {
            r.snap.sim.Z.crawl.data[z] = true;
        }
        counter_add(r, "crippled", new_crawl.len() as i64);
    }
    let shooters: Vec<usize> = sides.iter().filter(|s| s.fired > 0).map(|s| s.i).collect();
    let in_b = if indoors { r.snap.sim.H.b.data[people[0]] } else { -1 };
    arms::put_down(r, &dead_z, &hit_by, shooters.len(), in_b);
    c.t.put_down += dead_z.len() as u64;
    let shots: i64 = sides.iter().map(|s| s.fired).sum();
    for &i in &shooters {
        let (x, y) = xy(r, i);
        let b = i64::from(r.snap.sim.H.b.data[i]);
        gunshot(r, x, y, b, i as i64)?;
    }
    let left: Vec<usize> = zs.iter().copied().filter(|z| !gone.contains(z)).collect();
    for s in &sides {
        let i = s.i;
        if s.kills > 0 {
            credit_kills(r, i, s.kills);
        }
        if !r.snap.sim.H.alive.data[i] || s.hurt {
            continue;
        }
        let near = left.iter().filter(|&&z| sees(z, i)).count();
        if near > 0 {
            if g.random() < 0.15 {
                let amount = g.uniform(0.5, 3.0)?;
                outcome::hurt(r, g, i, amount, None, 0.05)?;
            }
            near_miss(r, i, near);
        }
        survived_threat(r, i)?;
    }
    // those still standing keep after the nearest of whoever is left before them (in a house: whoever they went
    // for last, to follow them out). One that sees nobody stays with what it was about
    let alive: Vec<usize> = people.iter().copied().filter(|&p| r.snap.sim.H.alive.data[p]).collect();
    if !alive.is_empty() {
        for &z in &left {
            let last = goal.get(&z).copied().filter(|p| alive.contains(p));
            let p = if indoors {
                Some(last.unwrap_or(alive[0]))
            } else {
                goes_for(r, z, last, alive.iter().copied().filter(|&p| sees(z, p)))
            };
            let Some(p) = p else { continue };
            super::mind::after(r, z, p);
            if !indoors {
                r.snap.sim.Z.state.data[z] = Z_PURSUE;
                r.snap.sim.Z.tb.data[z] = -1;
            }
        }
    }
    // every fight, blow by blow in sum, for the combat histories (logging rolls no dice)
    for s in sides.iter_mut() {
        if s.how.is_empty() && broke.contains(&s.i) {
            s.how = "broke";
        }
    }
    let night = emit::is_night(r);
    let (x0, y0) = xy(r, people[0]);
    {
        let h = &r.snap.sim.H;
        let nz = |v: i64| jopt_i((v != 0).then_some(v));
        let p = jl(sides.iter().map(|s| {
            format!(
                "[{},{},{},{},{},{},{}]",
                s.i,
                jopt_s(s.used.as_deref()),
                nz(s.fired),
                nz(s.hits),
                nz(s.kills as i64),
                jopt_s((!s.how.is_empty()).then_some(s.how)),
                nz(i64::from(h.gear.data[s.i]))
            )
        }));
        let zl = jl(zs
            .iter()
            .map(|&z| zline(r, z, gone.contains(&z), crippled.contains(&z), &hit_by, got_hold.get(&z).copied())));
        let mut ev = Ev::new("combat")
            .s("ph", "close")
            .raw("people", jl(sides.iter().map(|s| s.i.to_string())))
            .raw("p", p)
            .raw("z", zl);
        if in_b >= 0 {
            ev = ev.i("bld", i64::from(in_b)).i("fl", i64::from(h.floor.data[people[0]]));
        }
        if night {
            ev = ev.raw("night", "true".into());
        }
        r.log(ev.i("x", rd(x0)).i("y", rd(y0)));
    }
    // a fight worth a line of its own: several people standing together against a crowd, or a
    // lot of the dead put down
    let fought = sides.iter().filter(|s| s.fights).count();
    let mut sp: Vec<(&str, i64)> = vec![];
    for z in &zs {
        if let Some(nm) = kind_name(kind[z]) {
            match sp.iter_mut().find(|e| e.0 == nm) {
                Some(e) => e.1 += 1,
                None => sp.push((nm, 1)),
            }
        }
    }
    let lurked = sp.iter().any(|e| e.0 == "lurker") && (!bitten.is_empty() || !killed.is_empty());
    if (fought >= 2 && zs.len() >= 6) || dead_z.len() >= 6 || !brutes.is_empty() || lurked {
        let mut arms_n: Vec<(String, i64)> = vec![];
        for s in sides.iter().filter(|s| s.fights) {
            match arms_n.iter_mut().find(|e| e.0 == s.w.name) {
                Some(e) => e.1 += 1,
                None => arms_n.push((s.w.name.clone(), 1)),
            }
        }
        let ids = |v: &[usize]| jl(v.iter().map(|p| p.to_string()));
        let obj = |v: Vec<(String, i64)>| {
            format!("{{{}}}", v.iter().map(|(k, n)| format!("\"{k}\":{n}")).collect::<Vec<_>>().join(","))
        };
        let mut ev = Ev::new("fight")
            .raw("people", ids(&people[..people.len().min(12)]))
            .i("n", zs.len() as i64)
            .i("down", dead_z.len() as i64)
            .i("shots", shots);
        if !bitten.is_empty() {
            ev = ev.raw("bitten", ids(&bitten));
        }
        if !scratched.is_empty() {
            ev = ev.raw("scratched", ids(&scratched));
        }
        if !killed.is_empty() {
            ev = ev.raw("dead", ids(&killed));
        }
        if !sp.is_empty() {
            ev = ev.raw("specials", obj(sp.iter().map(|(k, n)| (k.to_string(), *n)).collect()));
        }
        if !broke.is_empty() {
            ev = ev.raw("broke", ids(&broke));
        }
        if !arms_n.is_empty() {
            ev = ev.raw("arms", obj(arms_n));
        }
        let kills: Vec<(String, i64)> =
            sides.iter().filter(|s| s.kills > 0).map(|s| (s.i.to_string(), s.kills as i64)).collect();
        if !kills.is_empty() {
            ev = ev.raw("kills", obj(kills));
        }
        if indoors && in_b >= 0 {
            ev = ev.i("bld", i64::from(in_b));
        }
        r.log(ev.i("x", rd(x0)).i("y", rd(y0)));
    }
    Ok(())
}
