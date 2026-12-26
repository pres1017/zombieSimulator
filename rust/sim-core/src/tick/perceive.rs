//! C4a: the occupancy recount, perception and knowledge (`Sim._recount_occupancy`,
//! `Sim._perceive`, `Know.tick`), with the clock fixed; stops before refuge updates and routines.
//!
//! Python is the baseline, not the specification (docs/rust-migration-priorities.md). The stage
//! keeps the engine's mechanics (waking, the threat score, fear, talk, the broadcast, family on the
//! phone, the night's sleep) and changes how people come to know things, so that every person's
//! knowledge has a source they could have had:
//!
//! - what is wrong nearby and what the authorities said are separate: only an official channel
//!   (a TV or radio with power, a battery radio while the station is on air, the phone alert while
//!   the network holds) or someone who has heard it passes on the evacuation order and the cordon;
//! - seeing the dead (on your floor, or outdoors in your cell), hearing them (pounding at the
//!   walls, the dead on another floor, a scream, a gunshot, a siren, a door giving way) and being
//!   told (on the same floor, by phone, by family) are recorded as different evidence
//!   (`sim.aware_how`, `sim.aware_from`);
//! - being told needs a teller who is there: on the same floor, awake. Nobody learns from the
//!   address alone, and with no channel and nobody to tell them, nobody learns at all;
//! - family means the typed ties (`sim.ties`), wherever the relatives are; unrelated housemates
//!   are not family. On starts without ties the household stands in (documented as unknown).
//!
//! Draws come from `sim.rng` in this stage's own order (native determinism, not Python's order).

use crate::tick::hash::HashMap;

use super::emit::{self, Src};
use super::{field, recovery, Run};
use crate::error::Result;
use crate::rng::Generator;
use crate::state::codec::Nd;

const M_INSIDE: i8 = 0;
const M_VEHICLE: i8 = 2;
const M_ESCAPED: i8 = 3;
const B_BUNKER: i8 = 22;
const A_STAY: i8 = 1;
const A_FORTIFY: i8 = 2;
const A_FLEE: i8 = 5;
const A_HIDE: i8 = 7;
const A_ISOLATE: i8 = 20;
const A_CONCEAL: i8 = 21;
const A_FOLLOW: i8 = 23;
const A_BUNKER: i8 = 26;
const Z_INSIDE: i8 = 5;
const Z_CONTAINED: i8 = 6;
/// `ai.FLEE_COMMIT_TICKS`
const FLEE_COMMIT_TICKS: i32 = 6;

/// How someone first learned that something is wrong (`sim.aware_how`).
pub(crate) const HOW_UNKNOWN: i8 = 0;
pub(crate) const HOW_SAW: i8 = 1;
pub(crate) const HOW_HEARD: i8 = 2;
pub(crate) const HOW_DOG: i8 = 3;
pub(crate) const HOW_TOLD: i8 = 4;
pub(crate) const HOW_PHONE: i8 = 5;
pub(crate) const HOW_ALERT: i8 = 6;
pub(crate) const HOW_FAMILY: i8 = 7;
const HOW_NAMES: [&str; 8] = ["unknown", "saw", "heard", "dog", "told", "phone", "alert", "family"];

pub(crate) fn how_code(how: &str) -> i8 {
    HOW_NAMES.iter().position(|&h| h == how).map_or(HOW_UNKNOWN, |k| k as i8)
}

pub(crate) fn how_name(how: i8) -> &'static str {
    HOW_NAMES.get(how as usize).copied().unwrap_or("unknown")
}

/// First-hand evidence: they saw or heard it themselves (or the dog did).
pub(crate) fn firsthand(how: i8) -> bool {
    matches!(how, HOW_SAW | HOW_HEARD | HOW_DOG)
}

/// Family contacts per person from `sim.ties` (kin and guardian/ward ties, any address); an index
/// rebuilt on first use, not state.
pub(crate) struct KinIndex {
    start: Vec<usize>,
    items: Vec<u32>,
}

/// pop::Rel codes that make family: partner 0, parent 1, guardian 2, grandparent 3, sibling 4,
/// half-sibling 5, step-sibling 6 (not housemate 7, not named-after 8).
fn family_rel(code: i8) -> bool {
    (0..=6).contains(&code)
}

impl KinIndex {
    fn build(n: usize, ties: &(Nd<i32, 1>, Nd<i32, 1>, Nd<i8, 1>)) -> KinIndex {
        let mut lists: Vec<Vec<u32>> = vec![vec![]; n];
        for k in 0..ties.0.data.len() {
            if !family_rel(ties.2.data[k]) {
                continue;
            }
            let (a, b) = (ties.0.data[k] as usize, ties.1.data[k] as usize);
            if a < n && b < n && a != b {
                lists[a].push(b as u32);
                lists[b].push(a as u32);
            }
        }
        let mut start = vec![0usize; n + 1];
        let mut items = vec![];
        for (p, mut l) in lists.into_iter().enumerate() {
            l.sort_unstable();
            l.dedup();
            items.extend(l);
            start[p + 1] = items.len();
        }
        KinIndex { start, items }
    }

    fn of(&self, p: usize) -> &[u32] {
        &self.items[self.start[p]..self.start[p + 1]]
    }
}

/// A person's family, sorted: from the typed ties when the start has them; otherwise (kinship
/// unknown) the people they live with and their partner, as the engine has it.
pub(crate) fn family_of(r: &mut Run, i: usize) -> Vec<usize> {
    let n = r.snap.sim.H.n as usize;
    if let Some(t) = &r.snap.sim.ties {
        if r.kin_ix.is_none() {
            r.kin_ix = Some(KinIndex::build(n, t));
        }
        return r.kin_ix.as_ref().unwrap().of(i).iter().map(|&m| m as usize).collect();
    }
    let h = &r.snap.sim.H;
    let mut out: Vec<usize> =
        h.hh_members[h.hh.data[i] as usize].iter().map(|&m| m as usize).filter(|&m| m != i).collect();
    let p = r.snap.sim.mood.partner.data[i];
    if p >= 0 && !out.contains(&(p as usize)) {
        out.push(p as usize);
    }
    out.sort_unstable();
    out
}

/// Build the family index now (if the start has typed ties), so that `is_kin` can read it.
pub(crate) fn kin_ready(r: &mut Run) {
    if r.kin_ix.is_none() {
        if let Some(t) = &r.snap.sim.ties {
            r.kin_ix = Some(KinIndex::build(r.snap.sim.H.n as usize, t));
        }
    }
}

/// Is `m` family of `i` by a typed tie (or their partner)? Without typed ties (a legacy start,
/// kinship unknown), the household stands in: anyone asked about is taken as family.
pub(crate) fn is_kin(r: &Run, i: usize, m: usize) -> bool {
    if r.snap.sim.mood.partner.data[i] == m as i32 {
        return true;
    }
    match (&r.snap.sim.ties, &r.kin_ix) {
        (Some(_), Some(ix)) => ix.of(i).binary_search(&(m as u32)).is_ok(),
        (Some(_), None) => panic!("kin_ready first"),
        (None, _) => true,
    }
}

/// `Sim._recount_occupancy`: the living inside each building, as they stand now.
pub(crate) fn recount_occupancy(r: &mut Run) {
    let s = &mut r.snap.sim;
    let nb = s.world.n_b as usize;
    let mut occ = vec![0i32; nb];
    let h = &s.H;
    for i in 0..h.n as usize {
        if h.alive.data[i] && h.mode.data[i] == M_INSIDE && h.b.data[i] >= 0 {
            occ[h.b.data[i] as usize] += 1;
        }
    }
    s.b_occ = Nd { shape: [nb], data: occ };
    s._pidx = None;
}

/// Who can receive the official message here: a TV or radio with power in the building they are
/// in, or a battery radio while the station is on air.
pub(crate) fn has_set(r: &Run, i: usize) -> bool {
    let s = &r.snap.sim;
    let h = &s.H;
    let b = h.b.data[i];
    (b >= 0 && h.mode.data[i] == M_INSIDE && s.util.b_power.data[b as usize])
        || (h.radio.data[i] > 0 && s.tick < s.radio_off_tick)
}

pub(crate) fn phones_ok(r: &Run) -> bool {
    let s = &r.snap.sim;
    s.util.grid_down_tick.is_none_or(|g| s.tick < g + 6)
}

/// The odds that a call gets through while the phones work: before the alert not every call is
/// answered, and some hours after it the network is swamped.
pub(crate) fn call_goes_through(r: &Run) -> Result<f64> {
    let s = &r.snap.sim;
    let overload = r.cfg.f("time.phones_overload_hours")? * 60.0 / s.dt_min;
    Ok(if s.alert_tick < 0 {
        0.5
    } else if ((s.tick - s.alert_tick) as f64) < overload {
        0.9
    } else {
        0.25
    })
}

/// The stage: occupancy, perception, then knowledge (when `know.enabled`).
pub(crate) fn perceive_stage(r: &mut Run, g: &mut Generator) -> Result<()> {
    recount_occupancy(r);
    // many families band together in one tick (the alert): keep the join index for the stage
    // instead of rebuilding it for every new group
    r.joined_ix = Some(r.snap.sim.social.joined.as_ref().map(emit::index_of).unwrap_or_default());
    let done = perceive(r, g);
    r.joined_ix = None;
    done?;
    if r.cfg.b("know.enabled")? {
        know_tick(r, g)?;
    }
    Ok(())
}

fn snd(r: &Run, name: &str) -> i16 {
    r.snap.sim.SND.0.iter().find(|(k, _)| k == name).map_or(-1, |(_, v)| *v as i16)
}

/// Per (building, floor): the first teller, the first with the evacuation order, the first with
/// the cordon.
type Tellers = (usize, Option<usize>, Option<usize>);

/// Calls that go through in one tick (the network's capacity, as the engine had it).
const MAX_CALLS: usize = 5000;

/// `Sim._perceive`, with the sources of knowledge made explicit (see the module notes).
fn perceive(r: &mut Run, g: &mut Generator) -> Result<()> {
    let n = r.snap.sim.H.n as usize;
    let tick = r.snap.sim.tick;
    {
        let s = &mut r.snap.sim;
        s.aware_how.get_or_insert_with(|| Nd { shape: [n], data: vec![HOW_UNKNOWN; n] });
        s.aware_from.get_or_insert_with(|| Nd { shape: [n], data: vec![-1; n] });
    }
    let alarming = [snd(r, "scream"), snd(r, "gunshot"), snd(r, "siren"), snd(r, "breach")];
    // the dead inside as they are now, by (building, floor) and by building: the undead stage's
    // recount (`z_in_b`) was taken before this tick's entries, so a newcomer downstairs would
    // otherwise hide one already upstairs (C4a review)
    let mut zf: HashMap<(i32, i8), i32> = HashMap::default();
    let mut zb: HashMap<i32, i32> = HashMap::default();
    {
        let z = &r.snap.sim.Z;
        for k in 0..z.n as usize {
            if z.alive.data[k] && z.b.data[k] >= 0 && z.state.data[k] == Z_INSIDE {
                *zf.entry((z.b.data[k], z.floor.data[k])).or_insert(0) += 1;
                *zb.entry(z.b.data[k]).or_insert(0) += 1;
            }
        }
    }
    let mut threat = vec![0f32; n];
    let mut same = vec![0i32; n];
    let mut other_floor = vec![false; n];
    let mut press = vec![0i32; n];
    let mut outd = vec![false; n];
    let mut alive_v = vec![false; n];
    let mut loud = vec![0f32; n];
    let mut kind = vec![-1i16; n];
    let mut cell3 = vec![0f32; n];
    let mut moan = vec![0f32; n];
    {
        let s = &r.snap.sim;
        let h = &s.H;
        let zn = super::z_near(s);
        for i in 0..n {
            let alive = h.alive.data[i] && h.mode.data[i] != M_ESCAPED;
            alive_v[i] = alive;
            let b = h.b.data[i];
            let inside = alive && b >= 0 && h.mode.data[i] == M_INSIDE;
            let c = field::cell_of_f32(&s.sound, h.x.data[i], h.y.data[i]);
            loud[i] = s.sound.level.data[c];
            kind[i] = s.sound.kind.data[c];
            moan[i] = s.moan.level.data[c];
            cell3[i] = s.z_cnt3.data[c];
            if inside {
                let bu = b as usize;
                same[i] = zf.get(&(b, h.floor.data[i])).copied().unwrap_or(0);
                let in_b = zb.get(&b).copied().unwrap_or(0);
                other_floor[i] = in_b > same[i];
                press[i] = if s.world.b.r#type.data[bu] != B_BUNKER { s.b_pressure.data[bu] } else { 0 };
                threat[i] = same[i] as f32 * 3.0 + in_b as f32 * 0.3 + press[i] as f32 * 0.04;
            } else if alive {
                outd[i] = true;
                threat[i] = cell3[i] * 2.0 + zn.data[c] * 0.15;
            }
        }
    }
    // waking up: the dead on your floor, pounding at the walls, a loud noise; outdoors, any danger
    {
        let h = &mut r.snap.sim.H;
        for i in 0..n {
            if !(h.asleep.data[i] && alive_v[i]) {
                continue;
            }
            let wake = same[i] > 0
                || (outd[i] && threat[i] > 0.0)
                || (press[i] > 3 && g.random() < 0.4)
                || (loud[i] > 0.45 && g.random() < 0.35);
            if wake {
                h.asleep.data[i] = false;
            }
        }
    }
    // becoming aware from what they see or hear themselves
    let mut new: Vec<(usize, i8)> = vec![];
    {
        let h = &r.snap.sim.H;
        for i in 0..n {
            if !alive_v[i] || h.asleep.data[i] || h.aware.data[i] {
                continue;
            }
            let how = if same[i] > 0 || (outd[i] && cell3[i] > 0.0) {
                HOW_SAW
            } else if press[i] > 2
                || (other_floor[i] && g.random() < 0.5)
                || (loud[i] > 0.4 && alarming.contains(&kind[i]) && g.random() < 0.2)
            {
                HOW_HEARD
            } else {
                continue;
            };
            new.push((i, how));
        }
    }
    for (i, how) in new {
        emit::make_aware_src(r, i, Src::local(how), Some(g))?;
    }
    let phones = phones_ok(r);
    let alert = r.snap.sim.alert_tick;
    if alert >= 0 {
        // the alert: a TV or radio (0.5 a tick), or only the phone alert (0.3); with neither,
        // nothing (they hear it later from someone who has)
        // the cordon as it stands after this tick's world update: once lifted, no channel
        // announces it any more (a receipt from before stays)
        let cordon_on = r.snap.sim.traffic.cordon;
        // reaching anyone awake who is missing an order in force: the unaware, and the aware who
        // learned of the danger some other way (a dog, a noise) and have not had the word yet
        let mut heard = vec![];
        for i in 0..n {
            let s = &r.snap.sim;
            let h = &s.H;
            if !alive_v[i] || h.asleep.data[i] {
                continue;
            }
            if h.aware.data[i] && h.heard_evac.data[i] && (!cordon_on || s.cordon_heard.data[i]) {
                continue;
            }
            let p = if has_set(r, i) {
                0.5
            } else if phones {
                0.3
            } else {
                continue;
            };
            if g.random() < p {
                heard.push(i);
            }
        }
        for i in heard {
            let src = Src { how: HOW_ALERT, from: -1, evac: true, cordon: cordon_on };
            if r.snap.sim.H.aware.data[i] {
                emit::learn_orders(r, i, src);
            } else {
                emit::make_aware_src(r, i, src, Some(g))?;
            }
        }
        // the phone alert wakes people at night until the network goes
        if phones {
            let h = &mut r.snap.sim.H;
            for i in 0..n {
                if alive_v[i] && h.asleep.data[i] && !h.aware.data[i] && g.random() < 0.08 {
                    h.asleep.data[i] = false;
                }
            }
        }
        // the station repeats the evacuation order (and later the cordon) for those with a set
        let (radio_on, cordon) = {
            let s = &r.snap.sim;
            (tick < s.radio_off_tick, s.traffic.cordon)
        };
        if radio_on && tick % 6 == 0 {
            for i in 0..n {
                if !alive_v[i] || !r.snap.sim.H.aware.data[i] || r.snap.sim.H.asleep.data[i] || !has_set(r, i) {
                    continue;
                }
                let evac = !r.snap.sim.H.heard_evac.data[i] && g.random() < 0.25;
                let co = cordon && !r.snap.sim.cordon_heard.data[i] && g.random() < 0.25;
                if evac || co {
                    emit::learn_orders(r, i, Src { how: HOW_ALERT, from: -1, evac, cordon: co });
                }
            }
        }
    }
    // phone calls to family, wherever they are
    if phones && tick % 2 == 0 {
        let s = &r.snap.sim;
        let ah = s.aware_how.as_ref().unwrap();
        let callers: Vec<usize> = (0..n)
            .filter(|&i| {
                let h = &s.H;
                alive_v[i]
                    && h.aware.data[i]
                    && !h.asleep.data[i]
                    && i64::from(h.aware_tick.data[i]) >= tick - 6
                    && !h.dependent.data[i]
                    && (alert >= 0 || firsthand(ah.data[i]))
            })
            .collect();
        // the network carries so many calls a tick: past that, whose call goes through rotates
        // with the tick (deterministic, and no one is always last in line)
        let callers: Vec<usize> = if callers.len() > MAX_CALLS {
            let at = ((tick / 2) as usize).wrapping_mul(MAX_CALLS) % callers.len();
            callers.iter().cycle().skip(at).take(MAX_CALLS).copied().collect()
        } else {
            callers
        };
        let p_ok = call_goes_through(r)?;
        for i in callers {
            let (evac, cordon) = (r.snap.sim.H.heard_evac.data[i], r.snap.sim.cordon_heard.data[i]);
            for m in family_of(r, i) {
                let s = &r.snap.sim;
                let h = &s.H;
                if !h.alive.data[m] || h.mode.data[m] == M_ESCAPED {
                    continue;
                }
                // an aware relative is called only if the caller has news for them
                let news = (evac && !h.heard_evac.data[m]) || (cordon && !s.cordon_heard.data[m]);
                if h.aware.data[m] && !news {
                    continue;
                }
                if g.random() < p_ok {
                    r.snap.sim.H.asleep.data[m] = false;
                    // (nobody rings someone in the same building: they go and tell them)
                    let h = &r.snap.sim.H;
                    let near = h.b.data[i] >= 0 && h.b.data[m] == h.b.data[i];
                    let src = Src { how: if near { HOW_TOLD } else { HOW_PHONE }, from: i as i64, evac, cordon };
                    if r.snap.sim.H.aware.data[m] {
                        emit::learn_orders(r, m, src);
                    } else {
                        emit::make_aware_src(r, m, src, Some(g))?;
                    }
                }
            }
        }
    }
    // word of mouth: someone awake on the same floor who knows (before the alert, only those who
    // saw or heard it themselves are believed); the official word passes the same way
    {
        let s = &r.snap.sim;
        let h = &s.H;
        let ah = s.aware_how.as_ref().unwrap();
        // per (building, floor): the first teller, and the first who has the official word
        let mut tellers: HashMap<(i32, i8), Tellers> = HashMap::default();
        for i in 0..n {
            let inside = alive_v[i] && h.b.data[i] >= 0 && h.mode.data[i] == M_INSIDE;
            if !inside || !h.aware.data[i] || h.asleep.data[i] || (alert < 0 && !firsthand(ah.data[i])) {
                continue;
            }
            let e = tellers.entry((h.b.data[i], h.floor.data[i])).or_insert((i, None, None));
            if h.heard_evac.data[i] && e.1.is_none() {
                e.1 = Some(i);
            }
            if s.cordon_heard.data[i] && e.2.is_none() {
                e.2 = Some(i);
            }
        }
        let p_tell = if alert >= 0 { 0.4 } else { 0.15 };
        // each listener hears one person, and only what that person knows
        let mut told = vec![];
        let mut relay: Vec<(usize, Src)> = vec![];
        for i in 0..n {
            let inside = alive_v[i] && h.b.data[i] >= 0 && h.mode.data[i] == M_INSIDE;
            if !inside || h.asleep.data[i] {
                continue;
            }
            let Some(&(first, ev, co)) = tellers.get(&(h.b.data[i], h.floor.data[i])) else { continue };
            if !h.aware.data[i] {
                if g.random() < p_tell {
                    let t = ev.unwrap_or(first);
                    told.push((i, t, h.heard_evac.data[t], s.cordon_heard.data[t]));
                }
                continue;
            }
            // already aware: each order they lack, from someone here who has it
            if let Some(t) = ev.filter(|&t| t != i && !h.heard_evac.data[i]) {
                if g.random() < p_tell {
                    relay.push((i, Src { how: HOW_TOLD, from: t as i64, evac: true, cordon: false }));
                }
            }
            if let Some(t) = co.filter(|&t| t != i && !s.cordon_heard.data[i]) {
                if g.random() < p_tell {
                    relay.push((i, Src { how: HOW_TOLD, from: t as i64, evac: false, cordon: true }));
                }
            }
        }
        for (i, from, evac, cordon) in told {
            emit::make_aware_src(r, i, Src { how: HOW_TOLD, from: from as i64, evac, cordon }, Some(g))?;
        }
        for (i, src) in relay {
            emit::learn_orders(r, i, src);
        }
    }
    // fear, the reaction to rising threat, the day's tally
    {
        let found = super::mind::Found::new(r);
        let s = &mut r.snap.sim;
        let h = &mut s.H;
        for i in 0..n {
            if !alive_v[i] {
                continue;
            }
            let awake = !h.asleep.data[i];
            let bit = if h.infected.data[i] && h.knows_bitten.data[i] { 3.0 } else { 0.0 };
            let target = (threat[i] * 1.4 + bit + if awake { moan[i] * 4.0 } else { 0.0 }).min(10.0);
            let mut f = (h.fear.data[i] * 0.985).max(target);
            if h.aware.data[i] {
                f = f.max(0.8);
            }
            h.fear.data[i] = f;
            let mut rising = h.aware.data[i] && threat[i] > s.threat_prev.data[i] + 0.5;
            if h.action.data[i] == A_FLEE
                && h.moving.data[i]
                && (tick as i32 - h.action_tick.data[i]) < FLEE_COMMIT_TICKS
            {
                rising = false;
            }
            // (nor does anybody go on as before with one of them on their floor)
            let sits_by = same[i] > 0 && awake && h.aware.data[i];
            // (nor stays in hiding once it has found them)
            let act = h.action.data[i];
            let given_away = awake && super::decide::GOES_TO_GROUND.contains(&act) && found.has(h, i);
            if rising || given_away || sits_by && [A_STAY, A_FOLLOW, A_FORTIFY].contains(&act) {
                h.decide_now.data[i] = true;
            }
        }
        for i in 0..n {
            if threat[i] > 0.5 {
                s.threats_today.data[i] += 1.0 / 12.0;
            }
        }
        s.threat_prev = Nd { shape: [n], data: threat.clone() };
        s.threat = Nd { shape: [n], data: threat.clone() };
    }
    // the aware sleep at night when it is calm, and get up in the morning
    let hr = r.hour();
    let night = !(5.5..22.5).contains(&hr);
    // (whoever lives ordinary days again keeps their own hours: `routine`)
    let back: Vec<bool> = (0..n).map(|i| recovery::life(&r.snap.sim, i) == recovery::ORDINARY).collect();
    let h = &mut r.snap.sim.H;
    if night {
        for i in 0..n {
            let inside = alive_v[i] && h.b.data[i] >= 0 && h.mode.data[i] == M_INSIDE;
            if inside
                && h.aware.data[i]
                && !back[i]
                && !h.asleep.data[i]
                && threat[i] == 0.0
                && h.fear.data[i] < 5.0
                && [A_STAY, A_HIDE, A_FOLLOW, A_FORTIFY, A_ISOLATE, A_CONCEAL, A_BUNKER].contains(&h.action.data[i])
                && g.random() < 0.25
            {
                h.asleep.data[i] = true;
            }
        }
    } else if (5.5..7.5).contains(&hr) {
        for i in 0..n {
            if h.asleep.data[i] && h.aware.data[i] && !back[i] && g.random() < 0.3 {
                h.asleep.data[i] = false;
            }
        }
    }
    Ok(())
}

/// `Know.tick`, every other tick: putting one down teaches where to hit them; talk on the same
/// floor; family on the phone; the broadcast on a set that works. `_loved_ones` and `_bites`
/// start actions: going to a turned loved one, sitting with the feverish (ported with decisions,
/// C4d.2).
fn know_tick(r: &mut Run, g: &mut Generator) -> Result<()> {
    let tick = r.snap.sim.tick;
    if tick % 2 != 0 {
        return Ok(());
    }
    let n = r.snap.sim.H.n as usize;
    let c = (r.cfg.f("know.talk_p")?, r.cfg.f("know.phone_p")?, r.cfg.f("know.broadcast_p")?);
    let (confirm_h, head_h, head_share) =
        (r.cfg.f("know.confirm_hours")?, r.cfg.f("know.head_broadcast_hours")?, r.cfg.f("know.head_broadcast_share")?);
    let phones = phones_ok(r);
    let alert = r.snap.sim.alert_tick;
    let dt_min = r.snap.sim.dt_min;
    let awake: Vec<bool> = {
        let h = &r.snap.sim.H;
        (0..n).map(|i| h.alive.data[i] && h.mode.data[i] != M_ESCAPED && h.aware.data[i] && !h.asleep.data[i]).collect()
    };
    let bel: Vec<f64> = {
        let h = &r.snap.sim.H;
        (0..n).map(|i| 0.35 + 0.6 * (1.0 - f64::from(h.independence.data[i]) / 10.0)).collect()
    };
    // putting one down
    {
        let s = &mut r.snap.sim;
        for i in 0..n {
            let alive = s.H.alive.data[i] && s.H.mode.data[i] != M_ESCAPED;
            if alive && s.H.kills.data[i] > 0 && s.know.level.data[i] < 3 {
                if s.know.level.data[i] < 2 {
                    s.know.fight_only.data[i] = true;
                }
                s.know.level.data[i] = 3;
            }
        }
    }
    // talk: someone awake on the same floor who knows more, a step at a time
    {
        let s = &mut r.snap.sim;
        let mut fmax: HashMap<(i32, i8), i8> = HashMap::default();
        for i in 0..n {
            if awake[i] && s.H.b.data[i] >= 0 && s.H.mode.data[i] == M_INSIDE {
                let e = fmax.entry((s.H.b.data[i], s.H.floor.data[i])).or_insert(0);
                *e = (*e).max(s.know.level.data[i]);
            }
        }
        for i in 0..n {
            if !(awake[i] && s.H.b.data[i] >= 0 && s.H.mode.data[i] == M_INSIDE) {
                continue;
            }
            let here = fmax[&(s.H.b.data[i], s.H.floor.data[i])];
            if s.know.level.data[i] < here && g.random() < c.0 * bel[i] {
                s.know.level.data[i] += 1;
                s.know.fight_only.data[i] = false;
            }
        }
    }
    // family on the phone, while the phones work: the most any awake relative knows
    if phones {
        let lv0 = r.snap.sim.know.level.data.clone();
        for i in 0..n {
            if !awake[i] {
                continue;
            }
            let best = family_of(r, i).into_iter().filter(|&m| awake[m]).map(|m| lv0[m]).max().unwrap_or(0);
            let k = &mut r.snap.sim.know;
            if k.level.data[i] < best && g.random() < c.1 * bel[i] {
                k.level.data[i] += 1;
                k.fight_only.data[i] = false;
            }
        }
    }
    // the broadcast, for anyone with a set that works: first "violent disturbances, stay
    // indoors"; after confirm_hours what it is (2); after head_broadcast_hours, aim for the head
    if alert >= 0 {
        let since = (tick - alert) as f64;
        for i in 0..n {
            if !awake[i] || !has_set(r, i) || g.random() >= c.2 * bel[i] {
                continue;
            }
            let k = &mut r.snap.sim.know;
            if since >= confirm_h * 60.0 / dt_min {
                if k.level.data[i] < 2 {
                    k.level.data[i] = 2;
                }
                k.fight_only.data[i] = false;
            }
            if since >= head_h * 60.0 / dt_min && k.level.data[i] == 2 && g.random() < head_share {
                k.level.data[i] = 3;
            }
        }
    }
    loved_ones(r, g)?;
    bites(r, g)?;
    Ok(())
}

/// `Know._loved_ones`: someone who sees a husband, a wife, a child, a parent who has turned may
/// go to them: not knowing, to help; knowing a bite turns you, only the most attached, and
/// rarely. One roll per (relative, turned) pair.
fn loved_ones(r: &mut Run, g: &mut Generator) -> Result<()> {
    let tick = r.snap.sim.tick;
    let (loved_days, reach, loved_p) =
        (r.cfg.f("know.loved_days")?, r.cfg.f("know.loved_m")?, r.cfg.f("know.loved_p")?);
    let f = |k: &str| r.cfg.get(k).and_then(serde_json::Value::as_f64).unwrap_or(0.6);
    let (k_danger, k_rules) = (f("know.loved_knows_danger"), f("know.loved_knows_rules"));
    let recent: Vec<usize> = {
        let s = &r.snap.sim;
        let z = &s.Z;
        let span = (loved_days * s.ticks_per_day as f64) as i64;
        (0..z.n as usize)
            .filter(|&k| {
                z.alive.data[k]
                    && z.person.data[k] >= 0
                    && z.state.data[k] != Z_CONTAINED
                    && tick - i64::from(z.turned_tick.data[k]) < span
            })
            .collect()
    };
    if recent.is_empty() {
        return Ok(());
    }
    let mut w = None;
    let mut moved = false;
    for k in recent {
        let p = r.snap.sim.Z.person.data[k] as usize;
        let (zb, zf) = (r.snap.sim.Z.b.data[k], r.snap.sim.Z.floor.data[k]);
        for q in family_of(r, p) {
            let s = &r.snap.sim;
            let (h, z) = (&s.H, &s.Z);
            if s.know.rolled.0.contains(&(q as i64, k as i64))
                || !h.alive.data[q]
                || h.asleep.data[q]
                || !h.aware.data[q]
                || h.dependent.data[q]
                || !h.mobile.data[q]
                || h.mode.data[q] == M_VEHICLE
                || h.mode.data[q] == M_ESCAPED
            {
                continue;
            }
            let seen = if zb >= 0 {
                h.b.data[q] == zb && h.floor.data[q] == zf && h.mode.data[q] == M_INSIDE
            } else {
                h.b.data[q] < 0
                    && f64::from(h.x.data[q] - z.x.data[k]).hypot(f64::from(h.y.data[q] - z.y.data[k])) < reach
            };
            if !seen {
                continue;
            }
            r.snap.sim.know.rolled.0.push((q as i64, k as i64));
            let lv = r.snap.sim.know.level.data[q];
            let pr = loved_p * f64::from(r.snap.sim.H.attachment.data[q]) / 10.0
                * match lv {
                    ..=1 => 1.6,
                    2 => k_danger,
                    _ => k_rules,
                };
            if g.random() >= pr {
                continue;
            }
            super::decide::go_to(r, g, &mut w, q, k)?;
            moved = true;
            let mut ev = super::Ev::new("went_to_turned").i("a", q as i64).i("b", p as i64).i("z", k as i64);
            if zb >= 0 {
                ev = ev.i("bld", i64::from(zb));
            }
            if r.snap.sim.know.level.data[q] >= 2 {
                ev = ev.raw("knew", "true".into());
            }
            r.log(ev);
        }
    }
    if moved {
        recount_occupancy(r);
    }
    Ok(())
}

/// `Know.fatal_known`: do they know a bite turns you?
fn fatal_known(r: &Run, i: usize) -> bool {
    r.snap.sim.know.level.data[i] >= 2 && !r.snap.sim.know.fight_only.data[i]
}

/// `Know._bites`: the ones who think it's only a bite: the fever, who sits with them, and who
/// sees it for what it is.
fn bites(r: &mut Run, g: &mut Generator) -> Result<()> {
    let tick = r.snap.sim.tick;
    {
        let s = &mut r.snap.sim;
        let h = &s.H;
        s.know.carer.0.retain(|&(q, p)| {
            let (q, p) = (q as usize, p as usize);
            h.alive.data[p] && h.alive.data[q] && h.b.data[q] == h.b.data[p]
        });
    }
    if r.snap.sim.know.shrugged.0.is_empty() {
        return Ok(());
    }
    let fever_at = r.cfg.f("know.fever_at")?;
    let mut moved = false;
    let ids: Vec<i64> = r.snap.sim.know.shrugged.0.iter().map(|x| x.0).collect();
    for p64 in ids {
        let p = p64 as usize;
        {
            let s = &mut r.snap.sim;
            if !s.H.alive.data[p] || s.H.mode.data[p] == M_ESCAPED || !s.H.infected.data[p] {
                s.know.shrugged.0.retain(|x| x.0 != p64);
                s.know.fever.0.retain(|&x| x != p64);
                continue;
            }
        }
        let b = r.snap.sim.H.b.data[p];
        let here: Vec<usize> = if r.snap.sim.H.mode.data[p] == M_INSIDE {
            let kin = family_of(r, p);
            let h = &r.snap.sim.H;
            kin.into_iter()
                .filter(|&q| {
                    b >= 0
                        && h.b.data[q] == b
                        && h.alive.data[q]
                        && h.mode.data[q] == M_INSIDE
                        && !h.asleep.data[q]
                        && h.aware.data[q]
                        && !h.dependent.data[q]
                })
                .collect()
        } else {
            vec![]
        };
        let in_fever = r.snap.sim.know.fever.0.contains(&p64);
        if in_fever {
            // someone who knows what a bite means sees the fever for what it is
            if let Some(&by) = here.iter().find(|&&q| fatal_known(r, q)) {
                realise(r, p, by as i64);
                continue;
            }
            if r.snap.sim.H.mode.data[p] == M_INSIDE && r.snap.sim.threat.data[p] == 0.0 {
                r.snap.sim.H.asleep.data[p] = true; // drifting in and out
            }
        }
        if fatal_known(r, p) {
            realise(r, p, -1);
            continue;
        }
        let feverish = {
            let s = &r.snap.sim;
            let t0 = s.know.shrugged.0.iter().find(|x| x.0 == p64).map_or(-1, |x| x.1);
            t0 >= 0 && (tick - t0) as f64 >= fever_at * (i64::from(s.H.turn_tick.data[p]) - t0).max(1) as f64
        };
        if !in_fever && feverish {
            r.snap.sim.know.fever.0.push(p64);
            let mut ev = super::Ev::new("fever").i("a", p64);
            if b >= 0 {
                ev = ev.i("bld", i64::from(b));
                if b == r.snap.sim.H.home.data[p] {
                    ev = ev.raw("home", "true".into());
                }
            }
            let ev = ev.room(super::rooms::sick_room(r, p)?);
            r.log(ev);
            let free: Vec<usize> = here
                .iter()
                .copied()
                .filter(|&q| !r.snap.sim.know.carer.0.iter().any(|x| x.0 == q as i64) && !fatal_known(r, q))
                .collect();
            if !free.is_empty() {
                let h = &r.snap.sim.H;
                let score = |q: usize| f64::from(h.attachment.data[q]) + f64::from(h.compassion.data[q]);
                let q = free.iter().copied().fold(free[0], |a, x| if score(x) > score(a) { x } else { a });
                r.snap.sim.know.carer.0.push((q as i64, p64));
                if r.snap.sim.H.floor.data[q] != r.snap.sim.H.floor.data[p] {
                    let fl = r.snap.sim.H.floor.data[p];
                    super::decide::move_inside_pub(r, g, q, b, fl)?;
                    moved = true;
                }
                // actions.start(q, A_STAY): inside, nothing more to it
                let s = &mut r.snap.sim;
                s.actions.commute.data[q] = false;
                if s.H.action.data[q] != super::decide::A_STAY {
                    s.H.action_tick.data[q] = tick as i32;
                }
                s.H.action.data[q] = super::decide::A_STAY;
                s.H.target_b.data[q] = -1;
                s.H.next_decide.data[q] = (tick + 24) as i32;
                r.log(super::Ev::new("sat_with").i("a", q as i64).i("b", p64).i("bld", i64::from(b)));
            }
        }
    }
    if moved {
        recount_occupancy(r);
    }
    Ok(())
}

/// `Know._realise`: now they know what the bite means.
fn realise(r: &mut Run, p: usize, by: i64) {
    let s = &mut r.snap.sim;
    let p64 = p as i64;
    s.know.shrugged.0.retain(|x| x.0 != p64);
    s.know.fever.0.retain(|&x| x != p64);
    s.H.knows_bitten.data[p] = true;
    s.H.asleep.data[p] = false;
    s.H.decide_now.data[p] = true;
    let b = s.H.b.data[p];
    let mut ev = if by >= 0 {
        // raise_to(p, 2, "told")
        s.know.fight_only.data[p] = false;
        if s.know.level.data[p] < 2 {
            s.know.level.data[p] = 2;
        }
        super::Ev::new("recognised_bite").i("a", by).i("b", p64)
    } else {
        super::Ev::new("realises_bite").i("a", p64)
    };
    if b >= 0 {
        ev = ev.i("bld", i64::from(b));
    }
    r.log(ev);
}
