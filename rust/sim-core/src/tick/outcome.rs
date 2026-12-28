//! Phase 3 C5.1: deaths and turning.
//!
//! `Sim.kill` and everything a death sets off (the building's count, a car left without anyone at
//! the wheel, a group's leader replaced, an errand ended, guilt, grief and who hears of it, the
//! body queued to rise), `Wounds.hurt` (harm on one part of the body), and the turning stage of
//! stage 5: after the recount, the bitten turn when their time comes (`Sim._turning`: the new
//! dead are `Zombies.spawn`ed and `Specials.on_rise` decides what they are; someone ready may put
//! one down as it rises; whoever is there watches it happen) and the killed rise when due
//! (`sim.reanimate`). See docs/engine-phase3-c5.md.

use super::decide::{self, World};
use super::emit::{self, Src};
use super::undead::counter_add;
use super::{perceive, Ev, Run};
use crate::error::Result;
use crate::history::WAS_THERE;
use crate::init::py::py_round;
use crate::rng::Generator;

const M_INSIDE: i8 = 0;
const M_WALK: i8 = 1;
const M_VEHICLE: i8 = 2;
pub(crate) const M_ESCAPED: i8 = 3;
const M_DEAD: i8 = 4;
const V_MOVING: i8 = 1;
const V_STUCK: i8 = 2;
const V_OFFROAD: i8 = 3;
const V_ABANDONED: i8 = 4;
const Z_IDLE: i8 = 0;
const Z_INSIDE: i8 = 5;
const Z_CONTAINED: i8 = 6;

pub(crate) const D_TURNED: i8 = 1;
pub(crate) const D_KILLED: i8 = 2;
pub(crate) const D_STARVED: i8 = 3;
pub(crate) const D_THIRST: i8 = 4;
pub(crate) const D_WOUND: i8 = 5;
pub(crate) const D_ILLNESS: i8 = 6;
pub(crate) const D_CRASH: i8 = 7;

/// `D_NAMES`: how each cause of death reads in the log.
pub(crate) fn death_name(cause: i8) -> &'static str {
    match cause {
        1 => "turned",
        2 => "killed by the undead",
        3 => "starved",
        4 => "dehydration",
        5 => "infected wound",
        6 => "untreated illness",
        7 => "car crash",
        8 => "killed by the living",
        _ => "alive",
    }
}

// `body.py` parts and wound stages
const HEAD: usize = 0;
const TORSO: usize = 1;
const W_OK: i8 = 0;
const W_OPEN: i8 = 1;
const W_INFECTED: i8 = 2;
const W_NECROTIC: i8 = 3;
const W_LOST: i8 = 4;

// specials.py kinds
const ORDINARY: i8 = 0;
const BRUTE: i8 = 1;
const HOWLER: i8 = 2;
const LURKER: i8 = 3;
const RUNNER: i8 = 4;

fn kind_name(k: i8) -> &'static str {
    match k {
        BRUTE => "brute",
        HOWLER => "howler",
        LURKER => "lurker",
        RUNNER => "runner",
        _ => "ordinary",
    }
}

fn rd(v: f64) -> i64 {
    py_round(v, 0) as i64
}

/// What the stage did, for its report.
#[derive(Default)]
pub(crate) struct Tally {
    pub turned: u64,
    pub contained: u64,
    pub put_down: u64,
    pub witnesses: u64,
    pub rose: u64,
    pub specials: u64,
    pub car_fights: u64,
    pub deaths: u64,
}

impl Tally {
    pub fn changes(&self) -> Vec<String> {
        let mut out = vec![];
        let mut put = |k: &str, v: u64| {
            if v > 0 {
                out.push(format!("turning.{k}: {v}"));
            }
        };
        put("turned", self.turned);
        put("contained", self.contained);
        put("put_down_rising", self.put_down);
        put("witnesses", self.witnesses);
        put("rose", self.rose);
        put("specials", self.specials);
        put("car_fights", self.car_fights);
        put("deaths", self.deaths);
        out
    }
}

// ------------------------------------------------------------------ death

/// Who grieves: family (1), a bond (2), the partner (4), as bits.
const G_FAMILY: u8 = 1;
const G_BOND: u8 = 2;
pub(crate) const G_PARTNER: u8 = 4;
/// Who shut them out or left them behind that day: no tie, but it is on their mind.
const G_GUILT: u8 = 8;

fn mood_on(r: &Run) -> Result<bool> {
    r.cfg.b_opt("mood.enabled", true)
}

fn bonds_of(r: &Run, p: usize) -> Vec<i64> {
    let mut v: Vec<i64> =
        r.snap.sim.social.bonds.0.iter().find(|(k, _)| *k == p as i64).map(|(_, s)| s.0.clone()).unwrap_or_default();
    v.sort_unstable();
    v
}

fn household(r: &Run, p: usize) -> Vec<i64> {
    let h = &r.snap.sim.H;
    let hh = h.hh.data[p];
    if hh < 0 {
        return vec![];
    }
    h.hh_members.get(hh as usize).cloned().unwrap_or_default()
}

/// `Sim._griefs`: who will grieve `p`, and as what, in the log's order (the household, relatives
/// living elsewhere, bonds by id, the partner). All of the family counts: also those who don't
/// know yet that anything is wrong (Python forgot them, and nobody ever told them), and a mother
/// or a brother in another house.
fn griefs(r: &mut Run, p: usize) -> Result<Vec<(usize, u8)>> {
    let mood = mood_on(r)?;
    let mut out = vec![];
    if mood {
        let mut family: Vec<usize> = household(r, p).into_iter().map(|m| m as usize).collect();
        for m in super::perceive::family_of(r, p) {
            if !family.contains(&m) {
                family.push(m);
            }
        }
        let h = &r.snap.sim.H;
        out.extend(family.into_iter().filter(|&m| m != p && h.alive.data[m]).map(|m| (m, G_FAMILY)));
    }
    let h = &r.snap.sim.H;
    for q in bonds_of(r, p) {
        if h.alive.data[q as usize] {
            out.push((q as usize, G_BOND));
        }
    }
    if mood {
        let q = r.snap.sim.mood.partner.data[p];
        if q >= 0 && h.alive.data[q as usize] {
            out.push((q as usize, G_PARTNER));
        }
    }
    Ok(out)
}

pub(crate) fn add_shock(r: &mut Run, q: usize, key: &str, dflt: f64) -> Result<()> {
    let c = r.cfg.f_opt(&format!("mood.{key}"), dflt)?;
    let s = &mut r.snap.sim.mood.shock.data[q];
    *s = (f64::from(*s) + c).min(10.0) as f32;
    Ok(())
}

pub(crate) fn add_fear(r: &mut Run, q: usize, v: f64) {
    let f = &mut r.snap.sim.H.fear.data[q];
    *f = (f64::from(*f) + v).min(10.0) as f32;
}

/// Who shut `p` out or left them behind within the day, and has the heart to be sorry for it. They feel
/// it once they know of the death (`grieve`), if they ever do. What they did is noted until then.
fn to_blame(r: &mut Run, p: usize) -> Option<usize> {
    let (tick, tpd) = (r.snap.sim.tick, r.snap.sim.ticks_per_day);
    let k = r.snap.sim.intents.shut_out.0.iter().position(|(k, _)| *k == p as i64)?;
    let (t0, q) = (r.snap.sim.intents.shut_out.0[k].1 .0, r.snap.sim.intents.shut_out.0[k].1 .1 as usize);
    let h = &r.snap.sim.H;
    if tick - t0 < tpd && h.alive.data[q] && h.compassion.data[q] >= 4.0 {
        return Some(q);
    }
    r.snap.sim.intents.shut_out.0.remove(k);
    None
}

/// `q` knows that whoever they shut out or left behind is dead. `line`: who and over whom, with how they know.
fn feel_guilt(r: &mut Run, q: usize, p: usize, line: Ev) {
    let tick = r.snap.sim.tick;
    let all = &mut r.snap.sim.intents.shut_out.0;
    let Some(k) = all.iter().position(|(k, v)| *k == p as i64 && v.1 == q as i64) else { return };
    let why = all.remove(k).1 .2;
    let g = &mut r.snap.sim.intents.guilt.0;
    let val = (tick, p as i64, why.clone());
    match g.iter_mut().find(|(k, _)| *k == q as i64) {
        Some(e) => e.1 = val,
        None => g.push((q as i64, val)),
    }
    r.log(line.s("why", &why));
}

/// `Intents.on_death`: an errand ends; and, without word of mouth (`news`), someone who shut `p` out
/// within the day feels it and friends grieve at once.
fn intents_on_death(r: &mut Run, p: usize, news: bool) -> Result<()> {
    super::walk::arrival::close_errand(r, p, "died")?;
    if !news {
        if let Some(q) = to_blame(r, p) {
            feel_guilt(r, q, p, Ev::new("guilt").i("a", q as i64).i("b", p as i64));
        }
        for q in bonds_of(r, p) {
            if r.snap.sim.H.alive.data[q as usize] {
                r.log(Ev::new("grief").i("a", q).i("b", p as i64));
                add_fear(r, q as usize, 2.0);
            }
        }
    }
    Ok(())
}

/// `Mood.on_death`: without word of mouth the household and friends take the shock at once; a
/// partner is a partner no more.
fn mood_on_death(r: &mut Run, p: usize, news: bool) -> Result<()> {
    if !mood_on(r)? {
        return Ok(());
    }
    if !news {
        for m in household(r, p) {
            let m = m as usize;
            let h = &r.snap.sim.H;
            if m != p && h.alive.data[m] && h.aware.data[m] {
                add_shock(r, m, "grief_family", 3.0)?;
            }
        }
        for q in bonds_of(r, p) {
            let q = q as usize;
            let h = &r.snap.sim.H;
            if h.alive.data[q] && h.hh.data[q] != h.hh.data[p] {
                add_shock(r, q, "grief_bond", 2.0)?;
            }
        }
    }
    let q = r.snap.sim.mood.partner.data[p];
    if q >= 0 {
        let q = q as usize;
        r.snap.sim.mood.partner.data[q] = -1;
        r.snap.sim.mood.partner.data[p] = -1;
        if r.snap.sim.H.alive.data[q] && !news {
            add_shock(r, q, "grief_partner", 4.0)?;
            // a bond's grief is logged already
            if !bonds_of(r, q).contains(&(p as i64)) {
                r.log(Ev::new("grief").i("a", q as i64).i("b", p as i64).raw("partner", "true".into()));
            }
        }
    }
    Ok(())
}

/// `News.witnesses`: the living who see `p` die: the same building, or near enough outdoors.
pub(super) fn witnesses(r: &mut Run, p: usize) -> Result<Vec<usize>> {
    let b = r.snap.sim.H.b.data[p];
    if b >= 0 {
        let h_alive = |r: &Run, q: usize| r.snap.sim.H.alive.data[q];
        let ppl = emit::people_in(r, i64::from(b));
        return Ok(ppl.into_iter().map(|q| q as usize).filter(|&q| q != p && h_alive(r, q)).collect());
    }
    let rr = r.cfg.f_opt("news.there_m", 80.0)?;
    let h = &r.snap.sim.H;
    let (px, py) = (h.x.data[p], h.y.data[p]);
    Ok((0..h.n as usize)
        .filter(|&q| {
            h.alive.data[q] && h.mode.data[q] != M_ESCAPED && h.b.data[q] < 0 && q != p && {
                let (dx, dy) = (h.x.data[q] - px, h.y.data[q] - py);
                f64::from(dx * dx + dy * dy) <= rr * rr
            }
        })
        .collect())
}

fn sorted_insert(v: &mut Vec<i64>, x: i64) {
    if let Err(k) = v.binary_search(&x) {
        v.insert(k, x);
    }
}

/// `News._grieve`: `q` knows of `p`'s death now: the shock, the fear and the line in their story.
/// `teller`: who told them (-1: they found out where it happened); None for those who were there.
/// `phone`: word came by phone.
pub(crate) fn grieve(r: &mut Run, q: usize, p: usize, kinds: u8, teller: Option<i64>, phone: bool) -> Result<()> {
    knows_now(r, q, p, teller.unwrap_or(i64::from(WAS_THERE)));
    let (hq, hp) = (r.snap.sim.H.hh.data[q], r.snap.sim.H.hh.data[p]);
    if mood_on(r)? {
        if kinds & G_FAMILY != 0 {
            add_shock(r, q, "grief_family", 3.0)?;
        }
        if kinds & G_BOND != 0 && hq != hp {
            add_shock(r, q, "grief_bond", 2.0)?;
        }
        if kinds & G_PARTNER != 0 {
            add_shock(r, q, "grief_partner", 4.0)?;
        }
    }
    if kinds & G_BOND != 0 {
        add_fear(r, q, 2.0);
    }
    let told = |r: &Run, mut ev: Ev| {
        if let Some(by) = teller {
            let s = &r.snap.sim;
            let (t0, turned) =
                s.news.r#where.0.iter().find(|x| x.0 == p as i64).map_or((s.tick, false), |x| (x.1 .0, x.1 .2));
            ev = ev.i("heard", by).i("late", s.tick - t0).s("news", if turned { "turned" } else { "dead" });
            let b = s.H.b.data[q];
            if b >= 0 {
                ev = ev.i("bld", i64::from(b));
            }
            if phone {
                ev = ev.raw("phone", "true".into());
            }
        }
        ev
    };
    let grief = kinds & (G_BOND | G_PARTNER) != 0 || (kinds & G_FAMILY != 0 && teller.is_some());
    if grief {
        let mut ev = Ev::new("grief").i("a", q as i64).i("b", p as i64);
        if kinds & G_PARTNER != 0 && kinds & G_BOND == 0 {
            ev = ev.raw("partner", "true".into());
        }
        r.log(told(r, ev));
    }
    if kinds & G_GUILT != 0 {
        // (how they came to know is said once)
        let how = |ev| if grief { ev } else { told(r, ev) };
        let line = how(Ev::new("guilt").i("a", q as i64).i("b", p as i64));
        feel_guilt(r, q, p, line);
    }
    Ok(())
}

/// `q` knows `p` is dead, and can tell others. `by`: who told them, or how they know.
pub(crate) fn knows_now(r: &mut Run, q: usize, p: usize, by: i64) {
    let kn = &mut r.snap.sim.news.knows.0;
    let new = match kn.iter_mut().find(|(k, _)| *k == p as i64) {
        Some((_, s)) => {
            let n = s.0.len();
            sorted_insert(&mut s.0, q as i64);
            s.0.len() > n
        }
        None => {
            kn.push((p as i64, crate::state::codec::Set(vec![q as i64])));
            true
        }
    };
    if let (true, Some(rec)) = (new, &mut r.recorder) {
        rec.learned(r.snap.sim.tick, q as i64, p, by as i32);
    }
}

/// The kinds of tie a save names ([`kind_names`]), back again.
pub(crate) fn kinds_of(names: &[String]) -> u8 {
    names.iter().fold(0, |k, x| {
        k | match x.as_str() {
            "bond" => G_BOND,
            "partner" => G_PARTNER,
            "guilt" => G_GUILT,
            _ => G_FAMILY,
        }
    })
}

fn kind_names(kinds: u8) -> Vec<String> {
    // a Python set of strings, kept sorted here
    let mut v = vec![];
    if kinds & G_BOND != 0 {
        v.push("bond".to_string());
    }
    if kinds & G_FAMILY != 0 {
        v.push("family".to_string());
    }
    if kinds & G_GUILT != 0 {
        v.push("guilt".to_string());
    }
    if kinds & G_PARTNER != 0 {
        v.push("partner".to_string());
    }
    v
}

/// `News.died`: where and how `p` died; those there know now and grieve, the rest wait for word.
fn news_died(r: &mut Run, p: usize, griefs: &[(usize, u8)]) -> Result<()> {
    let tick = r.snap.sim.tick;
    let b = i64::from(r.snap.sim.H.b.data[p]);
    let turned = r.snap.sim.H.death.data[p] == D_TURNED;
    {
        let w = &mut r.snap.sim.news.r#where.0;
        match w.iter_mut().find(|(k, _)| *k == p as i64) {
            Some(e) => e.1 = (tick, b, turned),
            None => w.push((p as i64, (tick, b, turned))),
        }
    }
    let mut there: Vec<i64> = witnesses(r, p)?.into_iter().map(|q| q as i64).collect();
    there.sort_unstable();
    there.dedup();
    if let Some(rec) = &mut r.recorder {
        there.iter().for_each(|&q| rec.learned(tick, q, p, WAS_THERE));
    }
    {
        let kn = &mut r.snap.sim.news.knows.0;
        let set = crate::state::codec::Set(there.clone());
        match kn.iter_mut().find(|(k, _)| *k == p as i64) {
            Some(e) => e.1 = set,
            None => kn.push((p as i64, set)),
        }
    }
    // by person, in the order they first appear
    let mut by_q: Vec<(usize, u8)> = vec![];
    for &(q, k) in griefs {
        match by_q.iter_mut().find(|(x, _)| *x == q) {
            Some(e) => e.1 |= k,
            None => by_q.push((q, k)),
        }
    }
    for (q, kinds) in by_q {
        if there.binary_search(&(q as i64)).is_ok() {
            grieve(r, q, p, kinds, None, false)?;
        } else {
            let pend = &mut r.snap.sim.news.pending.0;
            let k = match pend.iter().position(|(x, _)| *x == q as i64) {
                Some(k) => k,
                None => {
                    pend.push((q as i64, crate::state::codec::Dict(vec![])));
                    pend.len() - 1
                }
            };
            let inner = &mut pend[k].1 .0;
            let j = match inner.iter().position(|(x, _)| *x == p as i64) {
                Some(j) => j,
                None => {
                    inner.push((p as i64, crate::state::codec::Set(vec![])));
                    inner.len() - 1
                }
            };
            let s = &mut inner[j].1 .0;
            for name in kind_names(kinds) {
                if !s.contains(&name) {
                    s.push(name);
                }
            }
            s.sort();
        }
    }
    Ok(())
}

/// How one of the dead killed someone: it decides whether they get up again.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Wound {
    /// Teeth: they rise as often as a bite carries it.
    Bitten,
    /// Nails: they rise as often as a scratch carries it.
    Scratched,
    /// A brute's grip, which carries nothing: they rise only if they were infected already.
    Crushed,
}

impl Wound {
    fn name(self) -> &'static str {
        match self {
            Wound::Bitten => "bitten",
            Wound::Scratched => "scratched",
            Wound::Crushed => "crushed",
        }
    }
}

/// `p` is killed outright by one of the dead, `z`.
pub(crate) fn kill_by(
    r: &mut Run,
    g: &mut Generator,
    w: &mut Option<World>,
    p: usize,
    z: i64,
    how: Wound,
) -> Result<bool> {
    die(r, g, w, p, D_KILLED, z, Some(how))
}

/// `Sim.kill`: `p` dies of `cause` (`by_zombie`: the one that did it, or -1). Returns false for
/// someone already dead or out of the county. `w`: the decision context for group changes,
/// built here on first need when the caller has none.
pub(crate) fn kill(
    r: &mut Run,
    g: &mut Generator,
    w: &mut Option<World>,
    p: usize,
    cause: i8,
    by_zombie: i64,
) -> Result<bool> {
    die(r, g, w, p, cause, by_zombie, None)
}

fn die(
    r: &mut Run,
    g: &mut Generator,
    w: &mut Option<World>,
    p: usize,
    cause: i8,
    by_zombie: i64,
    how: Option<Wound>,
) -> Result<bool> {
    {
        let h = &r.snap.sim.H;
        if !h.alive.data[p] || h.mode.data[p] == M_ESCAPED {
            return Ok(false);
        }
    }
    let tick = r.snap.sim.tick;
    let b = {
        let s = &mut r.snap.sim;
        s.H.alive.data[p] = false;
        s.H.death.data[p] = cause;
        s.H.death_tick.data[p] = tick as i32;
        let b = s.H.b.data[p];
        if s.H.mode.data[p] == M_INSIDE && b >= 0 {
            s.b_occ.data[b as usize] -= 1;
        }
        let v = s.H.veh.data[p];
        if v >= 0 {
            if let Some(k) = s.V.occ.0.iter().position(|(x, _)| *x == i64::from(v)) {
                let occ = &mut s.V.occ.0[k].1;
                if let Some(j) = occ.iter().position(|&q| q == p as i64) {
                    occ.remove(j);
                    if occ.is_empty() {
                        s.V.occ.0.remove(k);
                        let vu = v as usize;
                        if matches!(s.V.state.data[vu], V_MOVING | V_STUCK | V_OFFROAD) {
                            s.V.state.data[vu] = V_ABANDONED;
                            s.V.speed.data[vu] = 0.0;
                            s.traffic.active.0.retain(|&x| x != i64::from(v));
                        }
                    }
                }
            }
            s.H.veh.data[p] = -1;
        }
        s.H.mode.data[p] = M_DEAD;
        s.H.moving.data[p] = false;
        s.actions.tow.data[p] = -1;
        b
    };
    let news = r.snap.sim.news.on;
    let mut gr = if news { Some(griefs(r, p)?) } else { None };
    if let Some(gr) = &mut gr {
        gr.extend(to_blame(r, p).map(|q| (q, G_GUILT)));
    }
    if r.snap.sim.H.group.data[p] >= 0 {
        if w.is_none() {
            *w = Some(World::new(r)?);
        }
        decide::leave_group_g(r, w.as_mut().unwrap(), Some(g), p, true, "")?;
    }
    intents_on_death(r, p, news)?;
    mood_on_death(r, p, news)?;
    if let Some(gr) = gr {
        news_died(r, p, &gr)?;
    }
    let (x, y) = (f64::from(r.snap.sim.H.x.data[p]), f64::from(r.snap.sim.H.y.data[p]));
    let place = emit::describe_place(r, x, y);
    let mut ev = Ev::new("death").i("a", p as i64).s("cause", death_name(cause));
    if b >= 0 {
        ev = ev.i("bld", i64::from(b));
    }
    ev = ev.i("x", rd(x)).i("y", rd(y)).s("place", &place);
    if by_zombie >= 0 {
        let z = by_zombie as usize;
        ev = ev.i("z", by_zombie).i("zp", i64::from(r.snap.sim.Z.person.data[z]));
        if r.snap.sim.Z.horde.data[z] >= 0 {
            ev = ev.i("h", i64::from(r.snap.sim.Z.horde.data[z]));
        }
    }
    if let Some(how) = how {
        ev = ev.s("how", how.name());
    }
    r.log(ev);
    r.seen(p, &[]);
    // the infected get up again, and those the dead kill if what killed them carried it
    if cause != D_TURNED {
        let infected = r.snap.sim.H.infected.data[p];
        let rises = infected
            || cause == D_KILLED
                && match how {
                    Some(w @ (Wound::Bitten | Wound::Scratched)) => {
                        super::encounter::carries(r, g, w == Wound::Scratched)?
                    }
                    Some(Wound::Crushed) => false,
                    // (killed by them, but nothing says how)
                    None => g.random() < r.cfg.f("infection.reanimate_prob")?,
                };
        if rises {
            let (lo, hi) = r.cfg.pair("infection.reanimate_delay_min")?;
            let t = tick + ((g.uniform(lo, hi)? / r.snap.sim.dt_min) as i64).max(1);
            let fl = i64::from(r.snap.sim.H.floor.data[p]);
            r.snap.sim.reanimate.push((t, p as i64, x, y, i64::from(b), fl));
        }
    }
    Ok(true)
}

// ------------------------------------------------------------------ wounds

/// `Wounds.level`: the 0-10 injury a body's parts add up to (a stump, healed over, is not a fresh
/// wound). In float32, as the engine computes it.
fn injury_level(r: &Run, p: usize) -> f32 {
    let h = &r.snap.sim.H;
    let st = &h.pstage.data[p * 6..p * 6 + 6];
    let part = &h.part.data[p * 6..p * 6 + 6];
    let d: Vec<f32> = (0..6).map(|k| if st[k] == W_LOST { 0.25 } else { part[k] }).collect();
    let mut lv = 10.0f32 * (0.9f32 * d[HEAD] + 0.7f32 * d[TORSO] + 0.22f32 * (d[2] + d[3] + d[4] + d[5]));
    let inf = st.iter().filter(|&&s| s == W_INFECTED).count() as f32;
    let nec = st.iter().filter(|&&s| s == W_NECROTIC).count() as f32;
    lv += 1.2f32 * inf + 2.5f32 * nec;
    lv.min(10.0)
}

/// `Wounds.sync`
pub(crate) fn sync_wounds(r: &mut Run, p: usize) {
    let lv = injury_level(r, p);
    let h = &mut r.snap.sim.H;
    h.injury.data[p] = lv;
    h.wound_inf.data[p] = h.pstage.data[p * 6..p * 6 + 6].iter().any(|&s| s == W_INFECTED || s == W_NECROTIC);
}

/// `Wounds.absorb`: an injury or an infection noted on the summary only: put it on the body.
pub(crate) fn absorb(r: &mut Run, g: &mut Generator, p: usize) -> Result<()> {
    let extra = f64::from(r.snap.sim.H.injury.data[p]) - f64::from(injury_level(r, p));
    let inf = r.snap.sim.H.wound_inf.data[p];
    if extra > 0.05 {
        hurt(r, g, p, extra, None, 0.0)?;
    }
    let h = &mut r.snap.sim.H;
    let range = p * 6..p * 6 + 6;
    if inf && !h.pstage.data[range.clone()].iter().any(|&s| s == W_INFECTED || s == W_NECROTIC) {
        let k = range.clone().find(|&i| h.part.data[i] > 0.0 && h.pstage.data[i] < W_LOST).unwrap_or(p * 6 + TORSO);
        h.pstage.data[k] = W_INFECTED;
    }
    sync_wounds(r, p);
    Ok(())
}

/// `Wounds.hurt`: harm on the 0-10 scale (a crash, a beating, a fall) on one part (`part`, or a
/// likely one), maybe dirty. Returns the part, or -1 for the dead or no harm.
pub(crate) fn hurt(
    r: &mut Run,
    g: &mut Generator,
    p: usize,
    amount: f64,
    part: Option<usize>,
    dirty: f64,
) -> Result<i64> {
    if !r.snap.sim.H.alive.data[p] || amount <= 0.0 {
        return Ok(-1);
    }
    let k = match part {
        Some(k) => k,
        None => g.choice_p(&[0.05, 0.35, 0.15, 0.15, 0.15, 0.15])?,
    };
    let wt = match k {
        HEAD => 9.0,
        TORSO => 7.0,
        _ => 2.2,
    };
    {
        let h = &mut r.snap.sim.H;
        let i = p * 6 + k;
        h.part.data[i] = (f64::from(h.part.data[i]) + amount / wt).min(1.0) as f32;
        if h.pstage.data[i] == W_OK {
            h.pstage.data[i] = W_OPEN;
        }
    }
    if dirty > 0.0 && g.random() < dirty && r.snap.sim.H.pstage.data[p * 6 + k] < W_INFECTED {
        let h = &mut r.snap.sim.H;
        h.pstage.data[p * 6 + k] = W_INFECTED;
        h.pclock.data[p * 6 + k] = 0.0;
    }
    sync_wounds(r, p);
    Ok(k as i64)
}

/// `body.PARTS`: how each part reads in the log.
pub(crate) const PARTS: [&str; 6] = ["head", "torso", "left arm", "right arm", "left leg", "right leg"];

/// `Wounds.strike`: weapon damage `dmg` on one part of person `p`. Returns "dead", "down" (out
/// of the fight), "maimed" (a limb), or "".
pub(crate) fn strike_person(r: &mut Run, a: &super::arms::Arms, p: usize, part: usize, dmg: f64) -> &'static str {
    let mx = a.h_part_max(r, p, part);
    let d = {
        let h = &mut r.snap.sim.H;
        let i = p * 6 + part;
        h.part.data[i] = (f64::from(h.part.data[i]) + dmg / mx).min(1.0) as f32;
        if h.pstage.data[i] == W_OK {
            h.pstage.data[i] = W_OPEN;
        }
        h.part.data[i]
    };
    sync_wounds(r, p);
    let vital = part == HEAD || part == TORSO;
    if vital && d >= 1.0 {
        "dead"
    } else if vital && d >= 0.6 {
        "down"
    } else if !vital && d >= 1.0 {
        "maimed"
    } else {
        ""
    }
}

// ------------------------------------------------------------------ the dead get up

/// `Zombies.spawn`: a new one of the dead in the next slot.
pub(crate) fn spawn(r: &mut Run, x: f64, y: f64, b: i64, floor: i64, person: i64, tick: i64) -> Result<usize> {
    let z = &mut r.snap.sim.Z;
    let i = z.n as usize;
    if z.n >= z.cap {
        crate::bail!("zombie capacity exceeded ({} slots)", z.cap);
    }
    z.n += 1;
    z.x.data[i] = x as f32;
    z.y.data[i] = y as f32;
    z.alive.data[i] = true;
    z.b.data[i] = b as i32;
    z.floor.data[i] = floor as i8;
    z.state.data[i] = if b >= 0 { Z_INSIDE } else { Z_IDLE };
    z.person.data[i] = person as i32;
    z.turned_tick.data[i] = tick as i32;
    z.tb.data[i] = -1;
    z.th.data[i] = -1;
    z.interest.data[i] = 0.0;
    z.cond.data[i] = 1.0;
    z.kind.data[i] = 0;
    z.hp.data[i] = 1.0;
    z.crawl.data[i] = false;
    z.frail.data[i] = z._frail.data[i];
    z.fed_t.data[i] = tick as i32;
    z.restless.data[i] = z._restless.data[i];
    z.body.data[i] = 1.0;
    z.stride.data[i] = 1.0;
    for k in 0..6 {
        z.dmg.data[i * 6 + k] = 0.0;
    }
    z.gear.data[i] = 0;
    Ok(i)
}

/// How often somebody too weak to walk in life rises unable to. What held most of them back (illness, pain, breath)
/// is nothing to the undead; a broken body still is (Phase 3G; before, all of them crawled).
const STILL_LAME: f64 = 0.25;

/// `Specials.body`: what the body it rose in can still do: strength, pace, and whether it walks.
fn rise_body(r: &mut Run, u: &mut Generator, z: usize, p: i64, mauled: bool) -> Result<()> {
    if !r.cfg.b_opt("specials.body.enabled", true)? || p < 0 {
        return Ok(());
    }
    let p = p as usize;
    let (age, fit, st, mobile) = {
        let h = &r.snap.sim.H;
        (f64::from(h.age.data[p]), f64::from(h.fitness.data[p]), f64::from(h.strength.data[p]), h.mobile.data[p])
    };
    let (lo, hi) = (r.cfg.f_opt("specials.body.min", 0.35)?, r.cfg.f_opt("specials.body.max", 1.6)?);
    r.snap.sim.Z.body.data[z] = (st / 5.0).powf(0.8).clamp(lo, hi) as f32;
    let mut pace = 0.8 + 0.04 * fit;
    pace *= if age < 10.0 {
        0.75
    } else if age < 15.0 {
        0.9
    } else if age < 65.0 {
        1.0
    } else if age < 80.0 {
        0.85
    } else {
        0.7
    };
    r.snap.sim.Z.stride.data[z] = pace.clamp(0.5, 1.25) as f32;
    let uu = u.random();
    let frail_age = r.cfg.f_opt("specials.body.frail_age", 75.0)?;
    let weak = !mobile || age >= r.cfg.f_opt("specials.body.crawl_age", 88.0)?;
    let mut lame = weak && uu < STILL_LAME;
    lame |= age >= frail_age
        && uu < STILL_LAME * r.cfg.f_opt("specials.body.frail_crawl", 0.5)? * (age - frail_age).min(13.0) / 13.0;
    lame |= mauled && uu < r.cfg.f_opt("specials.body.mauled_crawl", 0.2)?;
    if lame && !r.snap.sim.Z.crawl.data[z] {
        r.snap.sim.Z.crawl.data[z] = true;
        counter_add(r, "rose_crawling", 1);
    }
    Ok(())
}

/// `Specials.on_rise`: a body has just risen as `z`: what it is. Draws from the specials' own
/// generators (turning specials off changes nothing else).
pub(crate) fn on_rise(r: &mut Run, z: usize, p: i64, mauled: bool) -> Result<i8> {
    let mut g = Generator::from_state(r.snap.sim.specials.rng.into());
    let mut u = Generator::from_state(r.snap.sim.specials._u.into());
    let res = on_rise_with(r, &mut g, &mut u, z, p, mauled);
    r.snap.sim.specials.rng = g.state().into();
    r.snap.sim.specials._u = u.state().into();
    res
}

fn on_rise_with(r: &mut Run, g: &mut Generator, u: &mut Generator, z: usize, p: i64, mauled: bool) -> Result<i8> {
    let roll = g.random();
    rise_body(r, u, z, p, mauled)?;
    if p >= 0 {
        r.snap.sim.Z.gear.data[z] = r.snap.sim.H.gear.data[p as usize];
    }
    if !r.cfg.b_opt("specials.enabled", true)? || p < 0 {
        return Ok(ORDINARY);
    }
    let pu = p as usize;
    let (age, fit) = (f64::from(r.snap.sim.H.age.data[pu]), f64::from(r.snap.sim.H.fitness.data[pu]));
    let crawl = r.snap.sim.Z.crawl.data[z];
    let walks = if crawl { 0.0 } else { 1.0 };
    let ten = if age >= 10.0 { 1.0 } else { 0.0 };
    let walked = if age >= 4.0 { 1.0 } else { 0.0 }; // (an infant lies in wait for nobody)
    let w = [
        (
            BRUTE,
            r.cfg.f_opt("specials.brute", 0.0)? * crate::start::systems::brute_w(&r.snap.sim.H, pu)
                / r.snap.sim.specials._brute_norm
                * walks,
        ),
        (HOWLER, r.cfg.f_opt("specials.howler", 0.0)? * ten),
        (LURKER, r.cfg.f_opt("specials.lurker", 0.0)? * walked),
        (
            RUNNER,
            r.cfg.f_opt("specials.runner", 0.0)? * ten * (fit / 5.0) * if age < 40.0 { 1.5 } else { 0.5 } * walks
                / r.cfg.f_opt("specials.runner_usual", 1.0)?,
        ),
    ];
    // (the ordinary ones stand for the rest, however large the shares a player set: a body suited to
    // two kinds is not owed both)
    let shares = ["brute", "howler", "lurker", "runner"].map(|k| r.cfg.f_opt(&format!("specials.{k}"), 0.0));
    let mut plain = 1.0;
    for s in shares {
        plain -= s?;
    }
    let all = plain.max(0.0) + w.iter().map(|x| x.1).sum::<f64>();
    let mut acc = 0.0;
    let mut kind = ORDINARY;
    for (k, pk) in w {
        acc += pk / all;
        if roll < acc {
            kind = k;
            break;
        }
    }
    if kind == ORDINARY {
        return Ok(kind);
    }
    let s = &mut r.snap.sim;
    s.Z.kind.data[z] = kind;
    match s.specials.counts.0.iter_mut().find(|(k, _)| *k == i64::from(kind)) {
        Some(e) => e.1 += 1,
        None => s.specials.counts.0.push((i64::from(kind), 1)),
    }
    // every special is tracked from the moment it rises
    let b = s.Z.b.data[z];
    let (zx, zy) = (f64::from(s.Z.x.data[z]), f64::from(s.Z.y.data[z]));
    let rec = crate::state::generated::SpecialsRecVal {
        kind: i64::from(kind),
        person: p,
        born: s.tick,
        kills: 0,
        bitten: 0,
        breaches: vec![],
        howls: 0,
    };
    match s.specials.rec.0.iter_mut().find(|(k, _)| *k == z as i64) {
        Some(e) => e.1 = rec,
        None => s.specials.rec.0.push((z as i64, rec)),
    }
    let mut ev = Ev::new("special").i("z", z as i64).i("a", p).s("kind", kind_name(kind));
    if b >= 0 {
        ev = ev.i("bld", i64::from(b));
    }
    r.log(ev.i("x", rd(zx)).i("y", rd(zy)));
    Ok(kind)
}

/// `Know.raise_to`
pub(crate) fn raise_to(r: &mut Run, i: usize, lv: i8, via: &str, log: bool) {
    let k = &mut r.snap.sim.know;
    if lv >= 2 && via != "fight" {
        k.fight_only.data[i] = false;
    }
    if k.level.data[i] < lv {
        if via == "fight" && k.level.data[i] < 2 {
            k.fight_only.data[i] = true;
        }
        k.level.data[i] = lv;
        if log {
            r.log(Ev::new("understands").i("a", i as i64).i("level", i64::from(lv)).s("via", via));
        }
    }
}

/// `Sim._watching_turn`: someone who knows `p` was bitten (they saw it, or `p` told them) and
/// knows what a bite does, awake and able, right there as `p` dies, may be ready to put it down
/// as it rises. Family find it harder. Returns who did it, or -1.
fn watching_turn(r: &mut Run, g: &mut Generator, p: usize, b: i32, fl: i8, x: f32, y: f32) -> Result<i64> {
    if !r.cfg.b_opt("watch_turn.enabled", false)? || !r.cfg.b("know.enabled")? {
        return Ok(-1);
    }
    if !(r.snap.sim.bite_seen.data[p] || r.snap.sim.actions.confessed.data[p]) {
        return Ok(-1);
    }
    let cand: Vec<usize> = if b >= 0 {
        let ppl = emit::people_in(r, i64::from(b));
        let h = &r.snap.sim.H;
        ppl.into_iter().map(|q| q as usize).filter(|&q| q != p && h.floor.data[q] == fl).collect()
    } else {
        // in the street only someone on foot there can reach it (not from behind a wall or a
        // window, nor from a car: a fight in a car is C5.2's)
        let out_m = r.cfg.f_opt("watch_turn.out_m", 20.0)?;
        let h = &r.snap.sim.H;
        (0..h.n as usize)
            .filter(|&q| {
                q != p
                    && h.alive.data[q]
                    && h.mode.data[q] == M_WALK
                    && h.b.data[q] < 0
                    && f64::from((h.x.data[q] - x).hypot(h.y.data[q] - y)) < out_m
            })
            .collect()
    };
    let s = &r.snap.sim;
    let (h, lv) = (&s.H, &s.know.level.data);
    let ready: Vec<usize> = cand
        .into_iter()
        .filter(|&q| {
            h.alive.data[q]
                && !h.asleep.data[q]
                && !h.dependent.data[q]
                && h.mobile.data[q]
                && h.age.data[q] >= 13
                && !h.infected.data[q]
                && lv[q] >= 2
                && h.mode.data[q] != M_VEHICLE
        })
        .collect();
    if ready.is_empty() {
        return Ok(-1);
    }
    let rules: Vec<usize> = ready.iter().copied().filter(|&q| lv[q] >= 3).collect();
    let mut pr = if rules.is_empty() {
        r.cfg.f_opt("watch_turn.p_danger", 0.4)?
    } else {
        r.cfg.f_opt("watch_turn.p_rules", 0.75)?
    };
    let hp = h.hh.data[p];
    if hp >= 0 && ready.iter().all(|&q| h.hh.data[q] == hp) {
        pr *= r.cfg.f_opt("watch_turn.kin_mult", 0.6)?;
    }
    if g.random() >= pr {
        return Ok(-1);
    }
    let pool = if rules.is_empty() { &ready } else { &rules };
    let mut best = pool[0];
    let score = |q: usize| f64::from(h.nerve.data[q] + h.melee.data[q]);
    for &q in &pool[1..] {
        if score(q) > score(best) {
            best = q;
        }
    }
    Ok(best as i64)
}

/// Stage 5's recount, after everyone has moved: who is inside where, and the dead outdoors by
/// cell (`_recount_zombies(full=False)`).
pub(crate) fn recount_stage5(r: &mut Run) {
    perceive::recount_occupancy(r);
    super::undead::recount_zombies_with(r, false);
}

/// `Sim._turning`: the bitten whose time has come die and get up; then the bodies due rise.
fn turning(r: &mut Run, g: &mut Generator, w: &mut Option<World>, t: &mut Tally) -> Result<()> {
    let tick = r.snap.sim.tick;
    let due: Vec<usize> = {
        let h = &r.snap.sim.H;
        (0..h.n as usize)
            .filter(|&p| {
                h.alive.data[p]
                    && h.infected.data[p]
                    && h.mode.data[p] != M_ESCAPED
                    && i64::from(h.turn_tick.data[p]) <= tick
            })
            .collect()
    };
    let scratch_wise = r.cfg.b_opt("infection.scratch_wise", false)?;
    let know_on = r.cfg.b("know.enabled")?;
    let refuge_on = r.cfg.b_opt("refuge.enabled", false)?;
    let saw_p = if know_on { r.cfg.f("know.saw_turn_p")? } else { 0.0 };
    for p in due {
        // (one already dead this tick, in a fight in the same car, does not turn twice)
        if !r.snap.sim.H.alive.data[p] {
            continue;
        }
        let (x, y, b, fl, v, iso, was_inside) = {
            let s = &r.snap.sim;
            let h = &s.H;
            (
                h.x.data[p],
                h.y.data[p],
                h.b.data[p],
                h.floor.data[p],
                h.veh.data[p],
                s.actions.isolated.data[p],
                h.mode.data[p] == M_INSIDE,
            )
        };
        let watcher = if iso { -1 } else { watching_turn(r, g, p, if was_inside { b } else { -1 }, fl, x, y)? };
        let room = super::rooms::room_of(r, p)?;
        kill(r, g, w, p, D_TURNED, -1)?;
        t.deaths += 1;
        t.turned += 1;
        counter_add(r, "turned", 1);
        let zb = if b >= 0 && was_inside { i64::from(b) } else { -1 };
        let z = spawn(r, f64::from(x), f64::from(y), zb, i64::from(fl), p as i64, tick)?;
        if on_rise(r, z, p as i64, false)? != ORDINARY {
            t.specials += 1;
        }
        if iso {
            r.snap.sim.Z.state.data[z] = Z_CONTAINED;
            t.contained += 1;
        }
        let (bitten_at, scratch) = {
            let h = &r.snap.sim.H;
            (h.bitten_tick.data[p], h.scratched_tick.data[p] == h.bitten_tick.data[p])
        };
        let mut ev = Ev::new("turned").i("a", p as i64).i("z", z as i64);
        if b >= 0 {
            ev = ev.i("bld", i64::from(b));
        }
        if iso {
            ev = ev.raw("contained", "true".into());
        }
        ev = ev.i("x", rd(f64::from(x))).i("y", rd(f64::from(y))).i("bitten_at", i64::from(bitten_at)).room(room);
        if watcher >= 0 {
            ev = ev.i("put_down_by", watcher);
        }
        if scratch {
            ev = ev.raw("scratch", "true".into());
        }
        r.log(ev);
        r.seen(p, &[]);
        if scratch && b >= 0 && scratch_wise {
            // they won't call one "only a scratch" again
            let ppl = emit::people_in(r, i64::from(b));
            let seen = r.snap.sim.seen_scratch_turn.get_or_insert_with(|| crate::state::codec::Set(vec![]));
            for q in ppl {
                sorted_insert(&mut seen.0, q);
            }
        }
        if watcher >= 0 {
            // they knew it was coming, and were ready: it goes down as it gets up
            let in_b = if was_inside { b } else { -1 };
            super::arms::put_down(r, &[z], &Default::default(), 0, in_b);
            let wu = watcher as usize;
            r.snap.sim.H.kills.data[wu] += 1;
            r.snap.sim.H.recent_kills.data[wu] += 1.0;
            counter_add(r, "put_down_turning", 1);
            t.put_down += 1;
            let mut ev = Ev::new("put_down_turning").i("a", watcher).i("b", p as i64);
            if b >= 0 && was_inside {
                ev = ev.i("bld", i64::from(b));
            }
            r.log(ev.i("x", rd(f64::from(x))).i("y", rd(f64::from(y))));
            r.seen(p, &[watcher]);
        }
        if refuge_on && b >= 0 && was_inside {
            if let Some((_, pl)) = r.snap.sim.refuge.places.0.iter_mut().find(|(k, _)| *k == i64::from(b)) {
                if pl.open {
                    pl.turned.push(p as i64);
                }
            }
        }
        // whoever is there watches it happen
        let wit: Vec<usize> = if b >= 0 && was_inside {
            let ppl = emit::people_in(r, i64::from(b));
            let h = &r.snap.sim.H;
            ppl.into_iter().map(|q| q as usize).filter(|&q| !h.asleep.data[q]).collect()
        } else {
            let h = &r.snap.sim.H;
            (0..h.n as usize)
                .filter(|&q| {
                    // in the street: those out there (on foot or in a car); nobody indoors sees
                    // it without a line of sight, which is not modelled here
                    h.alive.data[q]
                        && h.mode.data[q] != M_ESCAPED
                        && h.mode.data[q] != M_INSIDE
                        && !h.asleep.data[q]
                        && (h.x.data[q] - x).hypot(h.y.data[q] - y) < 60.0
                })
                .collect()
        };
        t.witnesses += wit.len() as u64;
        for q in wit {
            r.snap.sim.saw_turn.data[q] = true;
            emit::make_aware_src(r, q, Src::local(perceive::HOW_SAW), Some(&mut *g))?;
            if know_on && g.random() < saw_p {
                raise_to(r, q, 2, "saw_turn", true);
            }
        }
        if v >= 0 {
            // turned in a car: the others are in there with it (`combat.resolve`, one by one)
            let riders: Vec<usize> = r
                .snap
                .sim
                .V
                .occ
                .0
                .iter()
                .find(|(k, _)| *k == i64::from(v))
                .map(|(_, o)| o.iter().map(|&q| q as usize).collect())
                .unwrap_or_default();
            if !riders.is_empty() {
                t.car_fights += 1;
                let mut c = super::encounter::Ctx::new(r)?;
                c.w = w.take();
                for q in riders {
                    super::encounter::resolve(r, g, &mut c, q, &[z])?;
                    if r.snap.sim.H.alive.data[q] && r.snap.sim.H.veh.data[q] == v {
                        decide::leave_vehicle(r, g, q, v as usize)?;
                        r.snap.sim.H.decide_now.data[q] = true;
                    }
                }
                *w = c.w.take();
            }
        }
    }
    // the dead the dead killed get up when their time comes
    if !r.snap.sim.reanimate.is_empty() {
        let items = std::mem::take(&mut r.snap.sim.reanimate);
        let mut keep = vec![];
        for item in items {
            let (td, p, x, y, b, fl) = item;
            if td <= tick {
                let z = spawn(r, x, y, b, fl, p, tick)?;
                let mauled = r.snap.sim.H.death.data[p as usize] == D_KILLED;
                if on_rise(r, z, p, mauled)? != ORDINARY {
                    t.specials += 1;
                }
                t.rose += 1;
                let mut ev = Ev::new("rose").i("a", p).i("z", z as i64);
                if b >= 0 {
                    ev = ev.i("bld", b);
                }
                r.log(ev.i("x", rd(x)).i("y", rd(y)));
                r.seen(p as usize, &[]);
            } else {
                keep.push(item);
            }
        }
        r.snap.sim.reanimate = keep;
    }
    Ok(())
}

/// The `drowned` line at the end of `Sim.step` (the engine never fills `drowned_this_tick`: the
/// dead don't drown; kept so a filled list is counted and told).
pub(crate) fn drowned_log(r: &mut Run) {
    let ids: Vec<i64> = r.snap.sim.drowned_this_tick.iter().flat_map(|a| a.data.iter().copied()).collect();
    if ids.is_empty() {
        return;
    }
    counter_add(r, "drowned", ids.len() as i64);
    let z = ids[0] as usize;
    let (x, y) = (f64::from(r.snap.sim.Z.x.data[z]), f64::from(r.snap.sim.Z.y.data[z]));
    r.log(Ev::new("drowned").i("n", ids.len() as i64).i("x", rd(x)).i("y", rd(y)));
}

/// The stage: stage 5's recount (the living inside, the dead per cell; z_near and z_far keep
/// the undead stage's), then `_turning`. Watch and encounters come before `_turning` in
/// `Sim.step`; they are C5.2's.
pub(crate) fn turning_stage(r: &mut Run, g: &mut Generator, recount: bool) -> Result<Tally> {
    let mut t = Tally::default();
    if recount {
        recount_stage5(r);
    }
    let mut w: Option<World> = None;
    turning(r, g, &mut w, &mut t)?;
    Ok(t)
}
