//! Phase 3 C5.3: hunger, thirst and the day's upkeep (`Sim._needs`).
//!
//! Every tick everyone still in the county gets a little hungrier and thirstier. Four times a
//! day (`_eat_drink`) people share what they carry with their group, eat it or the building's
//! stores, and drink from the tap; people caught outside stop in somewhere near
//! (`Supplies.stop_in`). At 06:00 (`_daily`) the dead rot, the county's supply line runs
//! (`Supplies.daily`), the state looks at whether it is over (`Recovery.daily`), wounds heal or
//! go bad (`Wounds.daily`, `Wounds.treat`), illness and radio batteries take their toll, and
//! what people lived through yesterday changes them. The social half of the day
//! (`Social.daily`, `Mood.daily`) belongs to the social stage (C5.4).

use crate::tick::hash::HashMap;
use std::collections::{BTreeMap, BTreeSet};

use super::decide::{self, World};
use super::outcome::{self, D_ILLNESS, D_STARVED, D_THIRST, D_WOUND, PARTS};
use super::undead::{self, counter_add};
use super::{arms, comeback, field, recovery, Ev, Run};
use crate::error::Result;
use crate::geo::kdtree::KdTree;
use crate::init::py::py_round;
use crate::rng::Generator;

const M_INSIDE: i8 = 0;
const M_WALK: i8 = 1;
const M_VEHICLE: i8 = 2;
const M_ESCAPED: i8 = 3;
const Z_CONTAINED: i8 = 6;
const A_STAY: i8 = 1;
const YOUNG: i16 = 13; // under this, anyone in the building feeds them

// building types (constants.py)
const HOUSES: [i8; 4] = [0, 1, 2, 3]; // house, apartment, farmhouse, cabin
const FOOD_SHOPS: [i8; 5] = [4, 5, 17, 18, 14]; // grocery, store, gas, restaurant, depot
const HOMES: [i8; 6] = [0, 1, 2, 3, 21, 8]; // where people eat where they live
const HOMEY: [i8; 9] = [0, 1, 2, 3, 5, 17, 18, 16, 15]; // somewhere with a knife or a bat to hand

// wound stages (body.py)
const HEAD: usize = 0;
const TORSO: usize = 1;
const W_OK: i8 = 0;
const W_OPEN: i8 = 1;
const W_INFECTED: i8 = 2;
const W_NECROTIC: i8 = 3;
const W_LOST: i8 = 4;
const PART_WEIGHT: [f64; 6] = [9.0, 7.0, 2.2, 2.2, 2.2, 2.2];

/// a meal, in days of food or water
const MEAL: f64 = 0.25;
/// Days of food a head in a building from which the hungry eat their fill.
const PLENTY: f64 = 3.0;

#[derive(Default)]
pub(crate) struct Tally {
    pub fed: u64,
    pub hungry: u64,
    pub drank: u64,
    pub dry: u64,
    pub shared: u64,
    pub stopped_in: u64,
    pub thirst: u64,
    pub starved: u64,
    pub illness: u64,
    pub wounds: u64,
    pub treated: u64,
    pub healed: u64,
    pub went_bad: u64,
    pub rotted: u64,
    pub armed: u64,
    pub learned: u64,
}

impl Tally {
    pub fn changes(&self) -> Vec<String> {
        [
            ("fed", self.fed),
            ("went_hungry", self.hungry),
            ("drank", self.drank),
            ("went_dry", self.dry),
            ("shared", self.shared),
            ("stopped_in", self.stopped_in),
            ("deaths_thirst", self.thirst),
            ("deaths_starved", self.starved),
            ("deaths_illness", self.illness),
            ("deaths_wounds", self.wounds),
            ("treated", self.treated),
            ("wounds_healed", self.healed),
            ("wounds_went_bad", self.went_bad),
            ("rotted", self.rotted),
            ("armed", self.armed),
            ("learned_sound", self.learned),
        ]
        .iter()
        .filter(|x| x.1 > 0)
        .map(|(k, v)| format!("needs.{k}: {v}"))
        .collect()
    }
}

fn here(r: &Run, p: usize) -> bool {
    let h = &r.snap.sim.H;
    h.alive.data[p] && h.mode.data[p] != M_ESCAPED
}

fn inside(r: &Run, p: usize) -> bool {
    let h = &r.snap.sim.H;
    h.mode.data[p] == M_INSIDE && h.b.data[p] >= 0
}

/// `Sim._needs`
pub(crate) fn step(r: &mut Run, g: &mut Generator) -> Result<Tally> {
    let mut t = Tally::default();
    let n = r.snap.sim.H.n as usize;
    let dt = r.snap.sim.dt_min;
    let dd = (dt / 1440.0) as f32;
    for p in 0..n {
        if here(r, p) {
            let h = &mut r.snap.sim.H;
            h.hunger.data[p] += dd;
            h.thirst.data[p] += dd;
        }
    }
    let m = r.minute().rem_euclid(1440.0);
    if ((m as i64) % 360) < dt as i64 {
        eat_drink(r, g, &mut t)?;
    }
    let mut w: Option<World> = None;
    if (m - 360.0).abs() < dt / 2.0 {
        daily(r, g, &mut w, &mut t)?;
    }
    if r.snap.sim.tick % 12 == 6 {
        recovery::hourly(r)?;
    }
    let (dry, starved) = (r.cfg.f("humans.thirst_death_days")?, r.cfg.f("humans.hunger_death_days")?);
    for (cause, limit) in [(D_THIRST, dry), (D_STARVED, starved)] {
        let h = &r.snap.sim.H;
        let need = if cause == D_THIRST { &h.thirst.data } else { &h.hunger.data };
        let gone: Vec<usize> = (0..n).filter(|&p| f64::from(need[p]) > limit && here(r, p)).collect();
        for p in gone {
            if outcome::kill(r, g, &mut w, p, cause, -1)? {
                *(if cause == D_THIRST { &mut t.thirst } else { &mut t.starved }) += 1;
            }
        }
    }
    Ok(t)
}

// ------------------------------------------------------------------ meals

#[derive(Clone, Copy, PartialEq)]
enum What {
    Food,
    Water,
}

/// Someone whose day is an ordinary one: they have not heard, or have put it behind them, and the
/// services run.
fn ordinary(r: &Run, p: usize) -> bool {
    recovery::ordinary(&r.snap.sim, p) && r.snap.sim.util.water_on
}

/// `Sim._share`: those with plenty give to those who need a meal and have none, within the same
/// group (or household) under one roof; with `kids`, anyone in the building gives to the young.
/// What there is to spare is split evenly over the need, and taken from the givers pro rata.
fn share(r: &mut Run, what: What, kids: bool, t: &mut Tally) {
    let s = &r.snap.sim;
    let h = &s.H;
    let (have, need) = match what {
        What::Food => (&h.food.data, &h.hunger.data),
        What::Water => (&h.water.data, &h.thirst.data),
    };
    let key = |p: usize| -> (i64, i32) {
        let b = h.b.data[p];
        let who = match (kids, h.group.data[p]) {
            (true, _) => 0,
            (false, gr) if gr >= 0 => i64::from(gr),
            _ => h.n + i64::from(h.hh.data[p]),
        };
        (who, b)
    };
    let ids = 0..h.n as usize;
    let takers: Vec<usize> = ids
        .clone()
        .filter(|&p| {
            here(r, p)
                && inside(r, p)
                && f64::from(need[p]) > MEAL
                && f64::from(have[p]) < MEAL
                && (!kids || h.age.data[p] < YOUNG)
        })
        .collect();
    if takers.is_empty() {
        return;
    }
    let mut pool: HashMap<(i64, i32), (f64, f64)> = HashMap::default(); // (wanted, spare)
    for &p in &takers {
        pool.entry(key(p)).or_default().0 += MEAL;
    }
    let hoards = r.cfg.b_or("scarcity.enabled", false).unwrap_or(false);
    let mut givers = vec![];
    for p in ids {
        if f64::from(have[p]) > 2.0 * MEAL
            && here(r, p)
            && inside(r, p)
            // (a hoarder keeps their food to themselves)
            && !(what == What::Food && hoards && i64::from(s.scarcity.hoard_until.data[p]) > s.tick)
        {
            if let Some(e) = pool.get_mut(&key(p)) {
                e.1 += f64::from(have[p]) - MEAL;
                givers.push(p);
            }
        }
    }
    let mut set: Vec<(usize, f32)> = vec![];
    for &p in &takers {
        let (want, spare) = pool[&key(p)];
        let got = (spare / want).min(1.0) * MEAL;
        if got > 0.0 {
            set.push((p, (f64::from(have[p]) + got) as f32));
            t.shared += 1;
        }
    }
    for &p in &givers {
        let (want, spare) = pool[&key(p)];
        let part = (f64::from(have[p]) - MEAL) * (want.min(spare) / spare);
        set.push((p, (f64::from(have[p]) - part) as f32));
    }
    let h = &mut r.snap.sim.H;
    let have = if what == What::Food { &mut h.food.data } else { &mut h.water.data };
    for (p, v) in set {
        have[p] = v;
    }
}

/// `Sim._eat_drink`
fn eat_drink(r: &mut Run, g: &mut Generator, t: &mut Tally) -> Result<()> {
    stop_in(r, t)?;
    share(r, What::Water, false, t);
    share(r, What::Food, false, t);
    // nobody eats in front of a hungry child: anyone in the building with plenty gives them some
    share(r, What::Water, true, t);
    share(r, What::Food, true, t);

    let n = r.snap.sim.H.n as usize;
    let nb = r.snap.sim.world.n_b as usize;
    let meal = MEAL as f32;
    // eat: what they carry first, then the building's stores, short commons shared evenly
    // (who, what the pack gave, what they want from the stores on top)
    let mut rest: Vec<(usize, f64, f64)> = vec![];
    let mut demand = vec![0.0f64; nb];
    let rations = r.cfg.b_or("scarcity.enabled", false)?;
    for p in 0..n {
        if !here(r, p) || r.snap.sim.H.hunger.data[p] <= 0.0 {
            continue;
        }
        if ordinary(r, p) && !inside(r, p) {
            // an ordinary day out on the road: a packed lunch, or something bought on the way
            // (Python fed nobody out of doors, and a road crew went hungry two meals a day)
            let h = &mut r.snap.sim.H;
            h.hunger.data[p] = (h.hunger.data[p] - meal).max(0.0);
            h.thirst.data[p] = 0.0;
            t.fed += 1;
            continue;
        }
        if r.snap.sim.H.food.data[p] >= meal {
            let h = &mut r.snap.sim.H;
            h.food.data[p] -= meal;
            h.hunger.data[p] = (h.hunger.data[p] - meal).max(0.0);
            t.fed += 1;
            continue;
        }
        // less than a meal in the pack (a share of too little) is eaten as far as it goes, and
        // the stores make up the rest of this meal, never a second one (Python left it uneaten)
        let bite = f64::from(r.snap.sim.H.food.data[p]).max(0.0);
        if bite > 0.0 {
            let h = &mut r.snap.sim.H;
            h.food.data[p] = 0.0;
            h.hunger.data[p] = (f64::from(h.hunger.data[p]) - bite).max(0.0) as f32;
        }
        if inside(r, p) {
            let s = &r.snap.sim;
            let b = s.H.b.data[p];
            // a rationed group takes less from its stores
            let c = &s.scarcity;
            let rationed = rations && c.ration_g.data[p] == s.H.group.data[p] && c.ration_b.data[p] == b;
            let part = if rationed { f64::from(c.ration.data[p]) } else { 1.0 };
            // whoever has gone short eats up to twice as much while the stores are far from low
            // (one meal each time only keeps hunger where it is: people stayed as hungry for good
            // in a full house as the day they came to it)
            let plenty = part >= 1.0
                && f64::from(s.world.b.food.data[b as usize]) > PLENTY * f64::from(s.b_occ.data[b as usize].max(1));
            let short = f64::from(s.H.hunger.data[p]) - (MEAL - bite);
            let more = if plenty { short.clamp(0.0, MEAL) } else { 0.0 };
            let want = (part * MEAL - bite).max(0.0) + more;
            demand[b as usize] += want;
            rest.push((p, bite, want));
        } else {
            *(if bite > MEAL / 2.0 { &mut t.fed } else { &mut t.hungry }) += 1;
        }
    }
    let frac = |have: &[f32], demand: &[f64]| -> Vec<f64> {
        demand.iter().zip(have).map(|(&d, &h)| if d > 0.0 { (f64::from(h) / d).clamp(0.0, 1.0) } else { 0.0 }).collect()
    };
    let fr = frac(&r.snap.sim.world.b.food.data, &demand);
    for (p, bite, want) in rest {
        // (at work where nothing is stocked, they bring or buy their lunch)
        let lunch = ordinary(r, p);
        let h = &mut r.snap.sim.H;
        let f = if lunch { 1.0 } else { fr[h.b.data[p] as usize] };
        h.hunger.data[p] = (f64::from(h.hunger.data[p]) - f * want).max(0.0) as f32;
        *(if bite + f * want > (bite + want) / 2.0 { &mut t.fed } else { &mut t.hungry }) += 1;
    }
    take(&mut r.snap.sim.world.b.food.data, &demand, &fr);

    // drink: the tap, or the building's stored water; then what they carry
    let taps: Vec<bool> = (0..nb).map(|b| decide::has_water(r, b)).collect();
    demand.iter_mut().for_each(|x| *x = 0.0);
    let mut stored = vec![];
    for p in 0..n {
        if !here(r, p) || r.snap.sim.H.thirst.data[p] <= 0.0 || !inside(r, p) {
            continue;
        }
        let b = r.snap.sim.H.b.data[p] as usize;
        if taps[b] {
            r.snap.sim.H.thirst.data[p] = 0.0;
            t.drank += 1;
        } else {
            demand[b] += MEAL;
            stored.push(p);
        }
    }
    let fr = frac(&r.snap.sim.world.b.water.data, &demand);
    // the part of this drink the stores have given
    let mut had = vec![0.0f64; n];
    for p in stored {
        let h = &mut r.snap.sim.H;
        let f = fr[h.b.data[p] as usize];
        had[p] = f;
        h.thirst.data[p] = (f64::from(h.thirst.data[p]) - f * MEAL * 4.0).max(0.0) as f32;
    }
    take(&mut r.snap.sim.world.b.water.data, &demand, &fr);
    for p in 0..n {
        if !here(r, p) {
            continue;
        }
        let h = &mut r.snap.sim.H;
        if h.thirst.data[p] > 0.0 && h.water.data[p] > 0.0 {
            // a full drink ends the thirst, part of one that part of it (Python left less than a
            // full drink in the pack). What the stores gave counts towards this drink; if they
            // gave a full one and it was not enough, the pack gives what the rest is worth
            let thirst = f64::from(h.thirst.data[p]);
            let (left, all) = if had[p] < 1.0 {
                ((1.0 - had[p]) * MEAL, MEAL)
            } else {
                (MEAL * thirst.min(1.0), MEAL * thirst.min(1.0))
            };
            let sip = f64::from(h.water.data[p]).min(left);
            h.water.data[p] = (f64::from(h.water.data[p]) - sip) as f32;
            h.thirst.data[p] = (thirst * (1.0 - sip / all)).max(0.0) as f32;
        }
        t.dry += u64::from(h.thirst.data[p] > 1.0);
    }
    // households that know what is coming fill the bath while the taps still run
    if r.snap.sim.util.water_on {
        let s = &r.snap.sim;
        let bs: BTreeSet<usize> = (0..n)
            .filter(|&p| here(r, p) && inside(r, p) && s.H.aware.data[p] && s.H.action.data[p] == A_STAY)
            .map(|p| s.H.b.data[p] as usize)
            .filter(|&b| !s.b_filled.data[b] && HOUSES.contains(&s.world.b.r#type.data[b]))
            .collect();
        for b in bs {
            if g.random() < 0.35 {
                r.snap.sim.world.b.water.data[b] += 14.0;
                r.snap.sim.b_filled.data[b] = true;
            }
        }
    }
    Ok(())
}

fn take(have: &mut [f32], demand: &[f64], frac: &[f64]) {
    for b in 0..have.len() {
        if demand[b] > 0.0 {
            have[b] = (f64::from(have[b]) - demand[b] * frac[b]).max(0.0) as f32;
        }
    }
}

// ------------------------------------------------------------------ the supply line

/// `Supplies._calm`: none of the dead within ~800 m of the building, its doors whole, none inside.
pub(crate) fn calm(r: &Run, b: usize) -> bool {
    let s = &r.snap.sim;
    let wb = &s.world.b;
    let c = field::cell_of_f32(&s.sound, wb.x.data[b], wb.y.data[b]);
    super::z_far(s).data[c] == 0.0 && !s.b_breached.data[b] && s.z_in_b.data[b] == 0
}

/// `Supplies.stop_in`: people out in a calm street (or in a building with nothing), thirsty or
/// hungry, at the nearest calm place that has it: a tap, a store, a gas station.
fn stop_in(r: &mut Run, t: &mut Tally) -> Result<()> {
    if !r.cfg.b_or("supplies.enabled", true)? {
        return Ok(());
    }
    let reach = r.cfg.f_opt("supplies.stop_in_m", 500.0)?;
    let who: Vec<usize> = (0..r.snap.sim.H.n as usize)
        .filter(|&p| {
            let s = &r.snap.sim;
            let h = &s.H;
            let (hungry, thirsty) = (h.hunger.data[p] > 1.0, h.thirst.data[p] > 0.5);
            if !(hungry || thirsty) || !h.alive.data[p] {
                return false;
            }
            let out = matches!(h.mode.data[p], M_WALK | M_VEHICLE);
            let bare = || {
                let b = h.b.data[p] as usize;
                let wb = &s.world.b;
                (hungry && wb.food.data[b] < 1.0 && h.food.data[p] < 0.25)
                    || (thirsty && wb.water.data[b] < 1.0 && h.water.data[p] < 0.25 && !decide::has_water(r, b))
            };
            (out || (inside(r, p) && bare()))
                && super::z_far(s).data[field::cell_of_f32(&s.sound, h.x.data[p], h.y.data[p])] == 0.0
        })
        .collect();
    if who.is_empty() {
        return Ok(());
    }
    r.ensure_b_tree();
    for p in who {
        let (x, y) = (f64::from(r.snap.sim.H.x.data[p]), f64::from(r.snap.sim.H.y.data[p]));
        let wb = &r.snap.sim.world.b;
        let mut near: Vec<(f64, usize)> = r
            .b_tree
            .as_ref()
            .expect("b_tree")
            .query_ball_point([x, y], reach)
            .into_iter()
            .map(|b| ((f64::from(wb.x.data[b]) - x).hypot(f64::from(wb.y.data[b]) - y), b))
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let near: Vec<usize> = near.into_iter().map(|x| x.1).filter(|&b| calm(r, b)).collect();
        let mut stopped = false;
        if r.snap.sim.H.thirst.data[p] > 0.5 {
            if near.iter().any(|&b| decide::has_water(r, b)) {
                let h = &mut r.snap.sim.H;
                h.thirst.data[p] = 0.0;
                h.water.data[p] = h.water.data[p].max(1.0);
                stopped = true;
            } else if let Some(&b) = near.iter().find(|&&b| r.snap.sim.world.b.water.data[b] >= 1.0) {
                r.snap.sim.world.b.water.data[b] -= 1.0;
                r.snap.sim.H.thirst.data[p] = 0.0;
                stopped = true;
            }
        }
        if r.snap.sim.H.hunger.data[p] > 1.0 {
            let wb = &r.snap.sim.world.b;
            let shop = near.iter().find(|&&b| FOOD_SHOPS.contains(&wb.r#type.data[b]) && wb.food.data[b] >= 1.0);
            if let Some(&b) = shop {
                let eat = r.snap.sim.world.b.food.data[b].min(2.0);
                r.snap.sim.world.b.food.data[b] -= eat;
                let h = &mut r.snap.sim.H;
                h.hunger.data[p] = (h.hunger.data[p] - eat).max(0.0);
                stopped = true;
            }
        }
        t.stopped_in += u64::from(stopped);
    }
    Ok(())
}

/// `Supplies._level`: how well trucks still get through (0-1): the rest of Texas, times the
/// people left to run the shops (or, after the all-clear, relief), halved by a sealed county line.
fn supply_level(r: &Run) -> Result<f64> {
    let s = &r.snap.sim;
    let outside = if s.util.mode == "collapse" {
        if s.alert_tick < 0 {
            1.0
        } else {
            (1.0 - (s.tick - s.alert_tick) as f64 / (3.0 * s.ticks_per_day as f64)).max(0.0)
        }
    } else {
        let (lo, hi) = (r.cfg.f("outside.strained_at")?, r.cfg.f("outside.grid_fails_at")?);
        (1.0 - (s.util.stress - lo) / (hi - lo).max(1e-6)).clamp(0.0, 1.0)
    };
    let h = &s.H;
    let n = h.n as usize;
    let gone =
        (0..n).filter(|&p| (!h.alive.data[p] || h.infected.data[p]) && h.mode.data[p] != M_ESCAPED).count() as f64;
    let closes = r.cfg.f_opt("supplies.county_loss_closes", 0.35)?;
    let mut local = (1.0 - gone / (n.max(1) as f64) / closes).clamp(0.0, 1.0);
    if s.recovery.on_tick >= 0 {
        // relief brings its own hands: it doesn't take shopkeepers to unload the Guard's trucks
        local = local.max(r.cfg.f_opt("recovery.relief_level", 0.6)?);
    }
    let sealed = s.cordon_tick >= 0 && s.cordon_tick <= s.tick && s.tick < s.cordon_end_tick;
    Ok(outside * local * if sealed { 0.5 } else { 1.0 })
}

fn tree_of(r: &Run, bs: &[i64]) -> KdTree {
    let wb = &r.snap.sim.world.b;
    KdTree::new(bs.iter().map(|&b| [f64::from(wb.x.data[b as usize]), f64::from(wb.y.data[b as usize])]).collect())
}

/// `Supplies.daily`: shelves restock, homes shop, prescriptions refill.
fn supplies_daily(r: &mut Run) -> Result<()> {
    if !r.cfg.b_or("supplies.enabled", true)? {
        return Ok(());
    }
    let lvl = supply_level(r)?;
    r.snap.sim.supplies.level = lvl;
    let shops: Vec<usize> = r.snap.sim.supplies.shops.data.iter().map(|&b| b as usize).collect();
    let open: Vec<bool> = shops.iter().map(|&b| calm(r, b)).collect();
    let pharm: Vec<usize> = r.snap.sim.supplies.pharm.data.iter().map(|&b| b as usize).collect();
    let pharm_open: Vec<bool> = pharm.iter().map(|&b| calm(r, b)).collect();
    let mut restocked = 0.0;
    if lvl > 0.0 && !shops.is_empty() {
        let mut rate = r.cfg.f_opt("supplies.restock_per_day", 0.35)? * lvl;
        if r.snap.sim.recovery.on_tick >= 0 {
            rate = (rate * r.cfg.f_opt("recovery.restock_mult", 3.0)?).min(1.0);
            // relief trucks
        }
        let s = &mut r.snap.sim;
        let wb = &mut s.world.b;
        let refill = |have: &mut f32, shelf: f64| -> f64 {
            let add = (shelf - f64::from(*have)).max(0.0) * rate;
            *have = (f64::from(*have) + add) as f32;
            add
        };
        for (k, &b) in shops.iter().enumerate().filter(|x| open[x.0]) {
            restocked += refill(&mut wb.food.data[b], s.supplies.shelf_food.data[k]);
            refill(&mut wb.water.data[b], s.supplies.shelf_water.data[k]);
            if f64::from(wb.food.data[b]) > 0.2 * s.supplies.shelf_food.data[k] {
                s.supplies.empty.data[k] = false;
            }
        }
        for (k, &b) in pharm.iter().enumerate().filter(|x| pharm_open[x.0]) {
            refill(&mut wb.chronic.data[b], s.supplies.shelf_chronic.data[k]);
        }
    }
    let bought = shopping(r, &shops, &open)?;
    prescriptions(r, &pharm, &pharm_open)?;
    let bare = |r: &Run, k: usize| {
        f64::from(r.snap.sim.world.b.food.data[shops[k]]) < 0.05 * r.snap.sim.supplies.shelf_food.data[k]
    };
    let mut told = 0;
    for k in 0..shops.len() {
        if bare(r, k) && !r.snap.sim.supplies.empty.data[k] {
            r.snap.sim.supplies.empty.data[k] = true;
            // an ordinary day's empty shelf isn't news
            if r.snap.sim.alert_tick >= 0 && told < 20 {
                told += 1;
                r.log(Ev::new("shelves_empty").i("bld", shops[k] as i64).f("level", lvl));
            }
        }
    }
    let empty = (0..shops.len()).filter(|&k| bare(r, k)).count() as i64;
    let day = r.day();
    let (re, bo) = (py_round(restocked, 0) as i64, py_round(bought, 0) as i64);
    r.snap.sim.supplies.bought += bought;
    r.snap.sim.supplies.days.push((day, py_round(lvl, 3), re, bo));
    r.log(Ev::new("supply").f("level", lvl).i("restocked", re).i("bought", bo).i("empty", empty));
    Ok(())
}

/// `Supplies._homes`: homes someone is living in; once relief is in, anywhere people shelter.
fn lived_in(r: &Run) -> Vec<usize> {
    let s = &r.snap.sim;
    let h = &s.H;
    let relief = s.recovery.on_tick >= 0;
    let home = |b: usize| HOMES.contains(&s.world.b.r#type.data[b]);
    let mut out: BTreeSet<usize> =
        (0..s.world.n_b as usize).filter(|&b| s.b_occ.data[b] > 0 && (relief || home(b))).collect();
    for (p, &b) in h.home.data.iter().enumerate() {
        // a household still going to work and back
        if b >= 0 && recovery::ordinary(s, p) && here(r, p) && home(b as usize) {
            out.insert(b as usize);
        }
    }
    out.into_iter().filter(|&b| calm(r, b)).collect()
}

/// `Supplies._shopping`: every lived-in home in a calm street tops up from the nearest shops
/// that have it, in no fixed order; food bought, in days of food for one.
fn shopping(r: &mut Run, shops: &[usize], open: &[bool]) -> Result<f64> {
    if shops.is_empty() {
        return Ok(0.0);
    }
    let homes = lived_in(r);
    let days = if r.snap.sim.alert_tick >= 0 {
        r.cfg.f_opt("supplies.panic_days", 14.0)?
    } else {
        r.cfg.f_opt("supplies.pantry_days", 7.0)?
    };
    let mut live_at: HashMap<usize, i32> = HashMap::default();
    for p in 0..r.snap.sim.H.n as usize {
        if here(r, p) && r.snap.sim.H.home.data[p] >= 0 {
            *live_at.entry(r.snap.sim.H.home.data[p] as usize).or_insert(0) += 1;
        }
    }
    let wants: Vec<(usize, f64, f64)> = homes
        .into_iter()
        .filter_map(|b| {
            let s = &r.snap.sim;
            let n = f64::from(s.b_occ.data[b].max(live_at.get(&b).copied().unwrap_or(0)).max(1));
            let food = n * days - f64::from(s.world.b.food.data[b]);
            let water = if decide::has_water(r, b) { 0.0 } else { n * 3.0 - f64::from(s.world.b.water.data[b]) };
            (food > 0.3 * n * days || water > n).then_some((b, food.max(0.0), water.max(0.0)))
        })
        .collect();
    if wants.is_empty() {
        return Ok(0.0);
    }
    let tree = tree_of(r, &r.snap.sim.supplies.shops.data);
    let far = r.cfg.f_opt("supplies.shop_km", 30.0)? * 1000.0;
    let mut g = Generator::from_state(r.snap.sim.supplies.rng.into());
    let order = g.permutation(wants.len());
    r.snap.sim.supplies.rng = g.state().into();
    let mut total = 0.0;
    let wb = &mut r.snap.sim.world.b;
    for k in order {
        let (home, mut food, mut water) = wants[k as usize];
        let at = [f64::from(wb.x.data[home]), f64::from(wb.y.data[home])];
        for (d, j) in tree.query(at, shops.len().min(12), far) {
            if !d.is_finite() || (food <= 0.0 && water <= 0.0) {
                break;
            }
            let s = shops[j];
            if !open[j] || s == home {
                continue;
            }
            let buy = |have: &mut Vec<f32>, need: &mut f64| -> f64 {
                let take = need.min(f64::from(have[s]));
                have[s] = (f64::from(have[s]) - take).max(0.0) as f32;
                have[home] = (f64::from(have[home]) + take) as f32;
                *need -= take;
                take
            };
            total += buy(&mut wb.food.data, &mut food);
            buy(&mut wb.water.data, &mut water);
        }
    }
    Ok(total)
}

/// `Supplies._prescriptions`: a month of pills from the nearest calm pharmacy that has them.
fn prescriptions(r: &mut Run, pharm: &[usize], open: &[bool]) -> Result<()> {
    if pharm.is_empty() {
        return Ok(());
    }
    let who: Vec<usize> = (0..r.snap.sim.H.n as usize)
        .filter(|&p| {
            let h = &r.snap.sim.H;
            h.chronic.data[p]
                && h.alive.data[p]
                && h.chronic_days.data[p] < 5.0
                && inside(r, p)
                && calm(r, h.b.data[p] as usize)
        })
        .collect();
    if who.is_empty() {
        return Ok(());
    }
    let tree = tree_of(r, &r.snap.sim.supplies.pharm.data);
    let far = r.cfg.f_opt("supplies.shop_km", 30.0)? * 1000.0;
    for p in who {
        let s = &mut r.snap.sim;
        let at = [f64::from(s.H.x.data[p]), f64::from(s.H.y.data[p])];
        for (d, j) in tree.query(at, pharm.len().min(4), far) {
            if !d.is_finite() {
                break;
            }
            let take = s.world.b.chronic.data[pharm[j]].min(30.0);
            if open[j] && take >= 1.0 {
                s.world.b.chronic.data[pharm[j]] -= take;
                s.H.chronic_days.data[p] += take;
                break;
            }
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ 06:00

/// `Sim._daily`, but for its social half (`Social.daily`, `Mood.daily`: C5.4).
fn daily(r: &mut Run, g: &mut Generator, w: &mut Option<World>, t: &mut Tally) -> Result<()> {
    let n = r.snap.sim.H.n as usize;
    let (tick, tpd) = (r.snap.sim.tick, r.snap.sim.ticks_per_day);
    r.snap.sim.noises.retain(|x| x.0 > tick - 2 * tpd);
    decay(r, t)?;
    comeback::daily(r)?;
    recovery_daily(r, w)?;
    recovery::daily(r, w)?;
    supplies_daily(r)?;
    radio_batteries(r, g)?;
    line_open_news(r, g);
    // without their pills
    for p in 0..n {
        if !here(r, p) || !r.snap.sim.H.chronic.data[p] {
            continue;
        }
        let b = r.snap.sim.H.b.data[p];
        let s = &mut r.snap.sim;
        if s.H.chronic_days.data[p] >= 1.0 {
            s.H.chronic_days.data[p] -= 1.0;
        } else if b >= 0 && s.world.b.chronic.data[b as usize] >= 1.0 {
            s.world.b.chronic.data[b as usize] -= 1.0;
        } else if g.random() < 0.06 && outcome::kill(r, g, w, p, D_ILLNESS, -1)? {
            t.illness += 1;
        }
    }
    wounds(r, g, w, t)?;
    // a scratch that never turned: they wait it out, and then they know
    let wait = (r.cfg.f("infection.timer_max_min")? / r.snap.sim.dt_min) as i64 + 12;
    for p in 0..n {
        let h = &mut r.snap.sim.H;
        let at = i64::from(h.scratched_tick.data[p]);
        if at < 0 || h.infected.data[p] || tick - at <= wait || !h.alive.data[p] || h.mode.data[p] == M_ESCAPED {
            continue;
        }
        h.scratched_tick.data[p] = -1;
        let days = py_round((tick - at) as f64 / tpd as f64, 1);
        r.log(Ev::new("scratch_clean").i("a", p as i64).f("days", days));
    }
    // whoever is still empty-handed takes a knife from the kitchen, a bat from the garage
    for p in 0..n {
        let s = &r.snap.sim;
        let h = &s.H;
        if h.melee_w.data[p] == 0
            && h.aware.data[p]
            && h.age.data[p] >= 12
            && !h.dependent.data[p]
            && here(r, p)
            && inside(r, p)
            && HOMEY.contains(&s.world.b.r#type.data[h.b.data[p] as usize])
            && g.random() < 0.35
        {
            let m = if g.random() < 0.6 {
                1
            } else if g.random() < 0.5 {
                2
            } else {
                3
            };
            r.snap.sim.H.melee_w.data[p] = m;
            t.armed += 1;
        }
    }
    // hens lay for people who tend them
    for b in 0..r.snap.sim.world.n_b as usize {
        let s = &mut r.snap.sim;
        if s.world.b.hens.data[b] > 0 && s.b_occ.data[b] > 0 {
            s.world.b.food.data[b] += f32::from(s.world.b.hens.data[b]) / 45.0;
        }
    }
    lived_through(r, g, t);
    radio_pairs(r);
    r.snap.sim.help_calls.retain(|c| tick - c.tick < tpd);
    // the enclaves' day (`Social.daily`), and a fresh context for whatever dies after it: groups
    // have formed, split and ended
    let mut st = super::social::Tally::default();
    super::enclave::daily(r, g, &mut st)?;
    r.stage_deferred.extend(st.changes());
    *w = None;
    super::mood::daily(r)?;
    Ok(())
}

/// What yesterday taught them: that the dead go by sound; nerve from coming through, lost to
/// terror; kills fading; yesterday's threats forgotten.
fn lived_through(r: &mut Run, g: &mut Generator, t: &mut Tally) {
    let n = r.snap.sim.H.n as usize;
    let mut learned = vec![];
    for p in 0..n {
        if !here(r, p) {
            continue;
        }
        let threats = f64::from(r.snap.sim.threats_today.data[p]);
        let h = &mut r.snap.sim.H;
        let nerve = f64::from(h.nerve.data[p]);
        if threats > 0.0 && !h.knows_sound_rule.data[p] {
            let tired = (1.0 - f64::from(h.recent_kills.data[p]) / 40.0).max(0.2);
            if g.random() < 0.06 * (f64::from(h.survival.data[p]) + nerve) / 10.0 * tired {
                h.knows_sound_rule.data[p] = true;
                learned.push(p);
            }
        }
        // (a few points over a hundred days, slower the higher it already is)
        if threats > 0.0 && h.aware.data[p] {
            h.nerve.data[p] = (nerve + 0.03 * threats.min(2.0) * (1.0 - nerve / 12.0)).min(10.0) as f32;
        }
        if h.fear.data[p] > 8.0 {
            h.nerve.data[p] = (h.nerve.data[p] - 0.03).max(0.5);
        }
    }
    t.learned += learned.len() as u64;
    for &p in learned.iter().take(200) {
        r.log(Ev::new("learn_rule").i("a", p as i64).s("via", "experience"));
    }
    r.snap.sim.H.recent_kills.data.iter_mut().for_each(|x| *x *= 0.6);
    r.snap.sim.threats_today.data.iter_mut().for_each(|x| *x = 0.0);
}

/// `zombies.decay`: the dead rot; legs give out, then the body.
fn decay(r: &mut Run, t: &mut Tally) -> Result<()> {
    let hl = r.cfg.f_opt("zombies.decay_halflife_days", 0.0)?;
    let nz = r.snap.sim.Z.n as usize;
    if hl <= 0.0 || !r.snap.sim.Z.alive.data[..nz].iter().any(|&a| a) {
        return Ok(());
    }
    // `legs_odds`: the chance the legs go first, and the condition at which they do, by kind
    let mut odds = vec![];
    for name in ["", ".brute", ".howler", ".lurker", ".runner"] {
        let (mut p, mut at) = (r.cfg.f_opt("zombies.legs_fail", 0.0)?, r.cfg.f_opt("zombies.legs_cond", 0.45)?);
        if !name.is_empty() {
            p = r.cfg.f_opt(&format!("specials.legs_fail{name}"), p)?;
            at = r.cfg.f_opt(&format!("specials.legs_cond{name}"), at)?;
        }
        odds.push((p, at));
    }
    let collapse = r.cfg.f_opt("zombies.decay_collapse", 0.12)?;
    let (tick, tpd) = (r.snap.sim.tick, r.snap.sim.ticks_per_day as f64);
    let z = &mut r.snap.sim.Z;
    let (mut legs, mut crawling, mut gone, mut n, mut sum) = (0, 0, 0, 0u32, 0.0);
    for k in 0..nz {
        if !z.alive.data[k] {
            continue;
        }
        let age = (tick - i64::from(z.turned_tick.data[k])) as f64 / tpd;
        let cond = 0.5f64.powf(age / (hl * f64::from(z.frail.data[k])));
        z.cond.data[k] = cond as f32;
        let (p, at) = odds.get(z.kind.data[k] as usize).copied().unwrap_or(odds[0]);
        if !z.crawl.data[k] && cond < at && f64::from(z._legs_u.data[k]) < p {
            z.crawl.data[k] = true;
            legs += 1;
        }
        crawling += i64::from(z.crawl.data[k]);
        n += 1;
        sum += cond;
        if cond < collapse {
            z.alive.data[k] = false;
            gone += 1;
        }
    }
    if legs > 0 {
        counter_add(r, "legs_gone", legs);
        r.log(Ev::new("legs_gone").i("n", legs).i("crawling", crawling));
    }
    if gone > 0 {
        counter_add(r, "rotted", gone);
        t.rotted += gone as u64;
        let left = i64::from(n) - gone;
        r.log(Ev::new("rotted").i("n", gone).i("left", left).f("mean_cond", sum / f64::from(n)));
    }
    Ok(())
}

// ------------------------------------------------------------------ is it over?

/// `Recovery.daily`
fn recovery_daily(r: &mut Run, w: &mut Option<World>) -> Result<()> {
    if !r.cfg.b_or("recovery.enabled", true)? {
        return Ok(());
    }
    if r.snap.sim.recovery.on_tick < 0 {
        all_clear(r)?;
    }
    if r.snap.sim.recovery.on_tick >= 0 {
        let mut g = Generator::from_state(r.snap.sim.recovery.rng.into());
        let res = relief(r, &mut g, w);
        r.snap.sim.recovery.rng = g.state().into();
        res?;
    }
    Ok(())
}

fn free_dead(r: &Run) -> Vec<usize> {
    let z = &r.snap.sim.Z;
    (0..z.n as usize).filter(|&k| z.alive.data[k] && z.b.data[k] < 0 && z.state.data[k] != Z_CONTAINED).collect()
}

/// `Recovery._check`: days running with hardly any of the dead free and hardly anyone bitten.
fn all_clear(r: &mut Run) -> Result<()> {
    let c = |r: &Run, k: &str, d: f64| r.cfg.f_opt(&format!("recovery.{k}"), d);
    let s = &r.snap.sim;
    let since = (s.tick - s.alert_tick) as f64;
    if s.alert_tick < 0 || since < c(r, "min_days", 5.0)? * s.ticks_per_day as f64 {
        return Ok(());
    }
    if s.util.mode == "collapse" || s.util.stress >= r.cfg.f("outside.strained_at")? {
        r.snap.sim.recovery.calm_days = 0;
        return Ok(());
    }
    let n = s.H.n as usize;
    let living = (0..n).filter(|&p| here(r, p)).count();
    let bitten = (0..n).filter(|&p| here(r, p) && s.H.infected.data[p]).count();
    let free = free_dead(r).len();
    let limit = c(r, "free_dead_min", 30.0)?.max(c(r, "free_dead_frac", 0.002)? * living as f64);
    let quiet = free as f64 <= limit && bitten as f64 <= c(r, "bitten_max", 5.0)?;
    let need = c(r, "calm_days", 3.0)? as i64;
    let rec = &mut r.snap.sim.recovery;
    rec.calm_days = if quiet { rec.calm_days + 1 } else { 0 };
    if rec.calm_days < need {
        return Ok(());
    }
    let tick = r.snap.sim.tick;
    r.snap.sim.recovery.on_tick = tick;
    r.log(
        Ev::new("all_clear")
            .i("free", free as i64)
            .i("living", living as i64)
            .s("note", "the state calls the outbreak contained: the relief trucks come in"),
    );
    if r.snap.sim.traffic.cordon {
        r.snap.sim.traffic.cordon = false;
        r.snap.sim.cordon_end_tick = tick;
        r.log(Ev::new("cordon_lifted").s("note", "the soldiers on the county line stand down"));
    }
    for (_, gr) in r.snap.sim.social.groups.0.iter_mut().filter(|x| x.1.kind == "enclave") {
        gr.gate_skill = 0.0;
    }
    for p in 0..n {
        if here(r, p) {
            let h = &mut r.snap.sim.H;
            h.fear.data[p] = h.fear.data[p].min(4.0);
            h.decide_now.data[p] = true;
        }
    }
    Ok(())
}

/// `Recovery._relief`: the Guard, antibiotics, fear easing, and the enclaves standing down.
fn relief(r: &mut Run, g: &mut Generator, w: &mut Option<World>) -> Result<()> {
    let c = |r: &Run, k: &str, d: f64| r.cfg.f_opt(&format!("recovery.{k}"), d);
    let mut sweep = |r: &mut Run, from: Vec<usize>, most: f64| -> Result<i64> {
        let k = from.len().min(most as usize);
        if k > 0 {
            let zs: Vec<usize> =
                g.choice_without_replacement(from.len(), k, true)?.into_iter().map(|j| from[j as usize]).collect();
            arms::put_down(r, &zs, &HashMap::default(), 0, -1);
        }
        Ok(k as i64)
    };
    let from = free_dead(r);
    let most = c(r, "sweep_per_day", 40.0)?;
    let streets = sweep(r, from, most)?;
    let z = &r.snap.sim.Z;
    let shut: Vec<usize> = (0..z.n as usize)
        .filter(|&k| z.alive.data[k] && (z.b.data[k] >= 0 || z.state.data[k] == Z_CONTAINED))
        .collect();
    let most = c(r, "houses_per_day", 10.0)?;
    let houses = sweep(r, shut, most)?;
    r.snap.sim.recovery.swept += streets;
    r.snap.sim.recovery.houses += houses;
    if streets + houses > 0 {
        let z = &r.snap.sim.Z;
        let left = z.alive.data[..z.n as usize].iter().filter(|&&a| a).count() as i64;
        let mut ev = Ev::new("sweep");
        if streets > 0 {
            ev = ev.i("streets", streets);
        }
        if houses > 0 {
            ev = ev.i("houses", houses);
        }
        r.log(ev.i("left", left));
    }
    let (treat, ease) = (c(r, "treat_p", 0.5)?, c(r, "fear_ease", 0.85)? as f32);
    for p in 0..r.snap.sim.H.n as usize {
        if !here(r, p) {
            continue;
        }
        r.snap.sim.H.fear.data[p] *= ease;
        if r.snap.sim.H.wound_inf.data[p] && g.random() < treat {
            antibiotics(r, p);
            r.snap.sim.recovery.treated += 1;
        }
    }
    let p = c(r, "stand_down_p", 0.15)?;
    let enclaves: Vec<i64> = r.snap.sim.social.groups.0.iter().filter(|x| x.1.kind == "enclave").map(|x| x.0).collect();
    for gid in enclaves {
        if g.random() >= p {
            continue;
        }
        let gr = &r.snap.sim.social.groups.0.iter().find(|x| x.0 == gid).expect("group").1;
        let alive = |m: i64| r.snap.sim.H.alive.data[m as usize];
        let mut ev = Ev::new("stand_down").i("g", gid);
        if alive(gr.leader) {
            ev = ev.i("a", gr.leader);
        }
        if gr.base_b >= 0 {
            ev = ev.i("bld", gr.base_b);
        }
        let ev = ev.i("n", gr.members.iter().filter(|&&m| alive(m)).count() as i64);
        r.log(ev);
        if w.is_none() {
            *w = Some(World::new(r)?);
        }
        decide::dissolve(r, w.as_mut().expect("world"), gid);
        // the place is nobody's safe place now
        r.snap.sim.social.safe_places.0.retain(|(_, v)| v.gid != gid);
        r.snap.sim.recovery.stood_down += 1;
    }
    Ok(())
}

// ------------------------------------------------------------------ wounds

/// Antibiotics: the infections back off (gangrene doesn't).
fn antibiotics(r: &mut Run, p: usize) {
    for st in &mut r.snap.sim.H.pstage.data[p * 6..p * 6 + 6] {
        if *st == W_INFECTED {
            *st = W_OPEN;
        }
    }
    outcome::sync_wounds(r, p);
}

/// The day's wounds: dressed by a medic if there is one with them, then a day of healing or of
/// going bad (`Wounds.daily`); some die of it.
fn wounds(r: &mut Run, g: &mut Generator, w: &mut Option<World>, t: &mut Tally) -> Result<()> {
    let n = r.snap.sim.H.n as usize;
    let hurt: Vec<usize> = (0..n)
        .filter(|&p| {
            let h = &r.snap.sim.H;
            (h.injury.data[p] > 0.0 || h.wound_inf.data[p] || h.pstage.data[p * 6..p * 6 + 6].iter().any(|&s| s > 0))
                && here(r, p)
        })
        .collect();
    if hurt.is_empty() {
        return Ok(());
    }
    let mut medics: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
    for q in 0..n {
        if is_medic(r, q) {
            medics.entry(r.snap.sim.H.b.data[q]).or_default().push(q);
        }
    }
    for p in hurt {
        if !r.snap.sim.H.alive.data[p] {
            continue;
        }
        if inside(r, p) {
            let there = medics.get(&r.snap.sim.H.b.data[p]).map_or(&[][..], |v| &v[..]);
            if let Some(m) = best_medic(r, there, p) {
                treat(r, g, w, m, p, t)?;
                if !r.snap.sim.H.alive.data[p] {
                    continue;
                }
            }
        }
        // (the bitten turn before a wound can kill them)
        if a_day_of_wounds(r, g, p, t)? && !r.snap.sim.H.infected.data[p] && outcome::kill(r, g, w, p, D_WOUND, -1)? {
            t.wounds += 1;
        }
    }
    Ok(())
}

pub(crate) fn is_medic(r: &Run, q: usize) -> bool {
    let h = &r.snap.sim.H;
    h.medical.data[q] >= 6.0 && h.aware.data[q] && h.alive.data[q] && inside(r, q)
}

fn best_medic(r: &Run, there: &[usize], p: usize) -> Option<usize> {
    let h = &r.snap.sim.H;
    let mut best: Option<usize> = None;
    for &q in there {
        if q != p && h.alive.data[q] && best.is_none_or(|b| h.medical.data[q] > h.medical.data[b]) {
            best = Some(q);
        }
    }
    best
}

/// `Wounds.daily`: one day of a person's wounds. True if the blood goes bad and they die of it.
fn a_day_of_wounds(r: &mut Run, g: &mut Generator, p: usize, t: &mut Tally) -> Result<bool> {
    let c = |k: &str, d: f64| r.cfg.f_opt(&format!("wounds.{k}"), d);
    let (infect, heal, fight_off, worse) = (
        c("infect_per_point", 0.04)?,
        c("heal_per_day", 0.035)?,
        c("fight_off_per_day", 0.15)?,
        c("infected_worse_points", 0.9)?,
    );
    let (sepsis_days, necrosis_days) = (c("sepsis_days", 3.0)?, c("necrosis_days", 6.0)?);
    let (sepsis, sepsis_black) = (c("sepsis_per_day", 0.2)?, c("sepsis_per_day", 0.3)?);
    outcome::absorb(r, g, p)?;
    let mut died = false;
    for k in 0..6 {
        let i = p * 6 + k;
        let h = &mut r.snap.sim.H;
        let st = h.pstage.data[i];
        if st == W_OK || st == W_LOST {
            continue;
        }
        let d = f64::from(h.part.data[i]);
        h.pclock.data[i] += 1.0;
        let days = f64::from(h.pclock.data[i]);
        let mut news = None;
        if st == W_OPEN {
            // the odds go with how bad it is on the 0-10 scale: a gashed arm less than a torn belly
            if g.random() < infect * d * PART_WEIGHT[k] {
                h.pstage.data[i] = W_INFECTED;
                h.pclock.data[i] = 0.0;
                t.went_bad += 1;
                news = Some("wound_infected");
            } else {
                h.part.data[i] = (d - heal).max(0.0) as f32;
                if h.part.data[i] <= 0.0 {
                    h.pstage.data[i] = W_OK;
                    h.pclock.data[i] = 0.0;
                    t.healed += 1;
                }
            }
        } else if st == W_INFECTED {
            let pts = d * PART_WEIGHT[k];
            if pts < 6.0 && g.random() < fight_off * (1.0 - pts / 10.0) {
                h.pstage.data[i] = W_OPEN; // the body fights it off
                h.pclock.data[i] = 0.0;
                continue;
            }
            h.part.data[i] = (d + worse / PART_WEIGHT[k]).min(1.0) as f32;
            if k == HEAD || k == TORSO {
                // in the gut or the head it runs its course: days of fever, then the blood
                died |= h.part.data[i] >= 1.0 && days >= sepsis_days && g.random() < sepsis;
            } else if days >= necrosis_days {
                h.pstage.data[i] = W_NECROTIC;
                h.pclock.data[i] = 0.0;
                news = Some("necrosis");
            }
        } else {
            died |= days >= sepsis_days && g.random() < sepsis_black; // it spreads into the blood
        }
        if let Some(kind) = news {
            h.decide_now.data[p] = true;
            r.log(Ev::new(kind).i("a", p as i64).s("part", PARTS[k]));
        }
    }
    outcome::sync_wounds(r, p);
    Ok(died)
}

/// `Sim._treat_here`: someone who came looking for care in building `b`: the best medic there,
/// or their own hands if they know how and have the medicine.
pub(crate) fn treat_here(r: &mut Run, g: &mut Generator, w: &mut Option<World>, p: usize, b: i32) -> Result<()> {
    let there: Vec<usize> =
        (0..r.snap.sim.H.n as usize).filter(|&q| r.snap.sim.H.b.data[q] == b && is_medic(r, q)).collect();
    if let Some(m) = best_medic(r, &there, p) {
        return treat(r, g, w, m, p, &mut Tally::default());
    }
    let h = &mut r.snap.sim.H;
    if h.meds.data[p] > 0 && h.wound_inf.data[p] && h.medical.data[p] >= 3.0 {
        h.meds.data[p] -= 1;
        antibiotics(r, p);
    }
    Ok(())
}

/// `Sim._treat` (with `Wounds.treat`): cleans and dresses every wound; with medicine, beats
/// infections back; a limb gone black comes off, and not everyone lives through that.
fn treat(r: &mut Run, g: &mut Generator, w: &mut Option<World>, medic: usize, p: usize, t: &mut Tally) -> Result<()> {
    let tick = r.snap.sim.tick;
    // a wound is dressed, then left to heal: no re-dressing it every half hour
    let last = i64::from(r.snap.sim.last_treated.data[p]);
    if tick - last < r.snap.sim.ticks_per_day / 4 && !r.snap.sim.H.wound_inf.data[p] {
        return Ok(());
    }
    outcome::absorb(r, g, p)?;
    let b = r.snap.sim.H.b.data[medic];
    let (infected, meds) = {
        let s = &mut r.snap.sim;
        let infected = s.H.pstage.data[p * 6..p * 6 + 6].contains(&W_INFECTED);
        let shelf = b >= 0 && s.world.b.meds.data[b as usize] >= 1.0;
        let meds = s.H.meds.data[medic] > 0 || s.H.meds.data[p] > 0 || shelf;
        if infected && meds {
            if s.H.meds.data[p] > 0 {
                s.H.meds.data[p] -= 1;
            } else if s.H.meds.data[medic] > 0 {
                s.H.meds.data[medic] -= 1;
            } else {
                s.world.b.meds.data[b as usize] -= 1.0;
            }
        }
        (infected, meds)
    };
    let skill = f64::from(r.snap.sim.H.medical.data[medic]);
    let able = r.cfg.f_opt("wounds.amputate_skill", 6.0)?;
    let risk =
        r.cfg.f_opt("wounds.amputation_death", 0.08)? * if infected && meds { 0.5 } else { 1.5 } * (1.4 - skill / 10.0);
    let mut lost = vec![];
    let mut died = false;
    // what was done for a wound: a limb long gone, or an infection with no medicine, is no care
    let mut cared = false;
    for k in 0..6 {
        let i = p * 6 + k;
        let h = &mut r.snap.sim.H;
        match h.pstage.data[i] {
            W_OPEN => {
                cared = true;
                h.part.data[i] = (h.part.data[i] - 0.15).max(0.0);
                if h.part.data[i] <= 0.0 {
                    h.pstage.data[i] = W_OK;
                }
            }
            W_INFECTED if meds => {
                cared = true;
                h.pstage.data[i] = W_OPEN;
                h.pclock.data[i] = 0.0;
                h.part.data[i] = (h.part.data[i] - 0.1).max(0.0);
            }
            W_NECROTIC if skill >= able => {
                cared = true;
                h.pstage.data[i] = W_LOST;
                h.part.data[i] = 1.0;
                h.pclock.data[i] = 0.0;
                lost.push(k);
                if g.random() < risk {
                    died = true;
                    break;
                }
            }
            _ => {}
        }
    }
    outcome::sync_wounds(r, p);
    if !cared {
        return Ok(());
    }
    r.snap.sim.last_treated.data[p] = tick as i32;
    t.treated += 1;
    for k in lost {
        counter_add(r, "amputations", 1);
        let ev = Ev::new("amputation").i("a", medic as i64).i("b", p as i64).s("part", PARTS[k]);
        r.log(ev.i("bld", i64::from(b)).raw("meds", meds.to_string()));
        if !died {
            let why = if k >= 4 { "took off my leg" } else { "took off my arm" };
            undead::trust_adjust(r, p as i64, medic as i64, 2.0, why)?;
            super::walk::owe(r, p, medic, "saved my life");
        }
    }
    if died {
        if outcome::kill(r, g, w, p, D_WOUND, -1)? {
            t.wounds += 1;
        }
        return Ok(());
    }
    let h = &mut r.snap.sim.H;
    h.medical.data[medic] = (h.medical.data[medic] + 0.02).min(10.0);
    undead::trust_adjust(r, p as i64, medic as i64, 1.2, "treated me")?;
    undead::trust_adjust(r, medic as i64, p as i64, 0.4, "treated them")
}

// ------------------------------------------------------------------ radios

/// `Sim._radio_batteries`: once any of the power has gone, radios last as long as their
/// batteries; somewhere with power or a generator tops them up.
fn radio_batteries(r: &mut Run, g: &mut Generator) -> Result<()> {
    let n = r.snap.sim.H.n as usize;
    let u = &r.snap.sim.util;
    let all_on = u.grid_up && u.f_on.data.iter().all(|&x| x) && !u.f_shed.data.iter().any(|&x| x);
    if all_on && r.snap.sim.radio_batt.is_none() {
        return Ok(());
    }
    let mut batt = match r.snap.sim.radio_batt.take() {
        Some(b) => b,
        None => {
            let mut b = crate::state::codec::Nd { shape: [n], data: vec![0.0f32; n] };
            for p in 0..n {
                if r.snap.sim.H.alive.data[p] && r.snap.sim.H.radio.data[p] > 0 {
                    b.data[p] = g.uniform(2.0, 12.0)? as f32;
                }
            }
            b
        }
    };
    for p in 0..n {
        let s = &r.snap.sim;
        if !s.H.alive.data[p] || s.H.radio.data[p] <= 0 {
            continue;
        }
        batt.data[p] -= 1.0;
        if inside(r, p) {
            let b = s.H.b.data[p] as usize;
            if s.b_gen_on.data[b] || s.util.b_power.data[b] {
                batt.data[p] = batt.data[p].max(3.0);
            }
        }
        if batt.data[p] <= 0.0 {
            if s.H.radio.data[p] >= 2 {
                r.log(Ev::new("radio_dead").i("a", p as i64));
            }
            r.snap.sim.H.radio.data[p] = 0;
        }
    }
    r.snap.sim.radio_batt = Some(batt);
    Ok(())
}

/// `Sim._line_open_news`: the cordon is gone, and word gets around that you can walk out: by
/// radio first, then from people under the same roof who have heard.
fn line_open_news(r: &mut Run, g: &mut Generator) {
    let s = &r.snap.sim;
    if s.traffic.cordon || s.cordon_end_tick < 0 || s.tick < s.cordon_end_tick {
        return;
    }
    let n = s.H.n as usize;
    let told: BTreeSet<i32> = (0..n)
        .filter(|&p| s.H.alive.data[p] && s.line_open_heard.data[p] && inside(r, p))
        .map(|p| s.H.b.data[p])
        .collect();
    let mut new = vec![];
    for p in 0..n {
        if !here(r, p) || !s.H.aware.data[p] || s.line_open_heard.data[p] {
            continue;
        }
        let u = g.random();
        let likely = s.H.radio.data[p] > 0 || (inside(r, p) && told.contains(&s.H.b.data[p]));
        if u < if likely { 0.5 } else { 0.05 } {
            new.push(p);
        }
    }
    if new.is_empty() {
        return;
    }
    for &p in &new {
        r.snap.sim.line_open_heard.data[p] = true;
    }
    let people = super::encounter::jl(new.iter().take(10).map(|p| p.to_string()));
    r.log(Ev::new("news").s("what", "line_open").i("n", new.len() as i64).raw("people", people));
}

/// `Sim._radio_pairs`: family apart who can both talk.
fn radio_pairs(r: &mut Run) {
    let s = &r.snap.sim;
    let h = &s.H;
    let mut by_hh: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
    for p in 0..h.n as usize {
        let set = h.b.data[p] >= 0 && s.world.b.radio.data[h.b.data[p].max(0) as usize] >= 2;
        if here(r, p) && h.aware.data[p] && (h.radio.data[p] >= 2 || set) {
            by_hh.entry(h.hh.data[p]).or_default().push(p);
        }
    }
    let known: BTreeSet<(i64, i64)> = s.social.radio_pairs.0.iter().copied().collect();
    let mut new = vec![];
    for ppl in by_hh.values() {
        for (k, &a) in ppl.iter().enumerate() {
            for &b in &ppl[k + 1..] {
                if h.b.data[a] != h.b.data[b] && !known.contains(&(a as i64, b as i64)) {
                    new.push((a as i64, b as i64));
                }
            }
        }
    }
    for (a, b) in new {
        r.snap.sim.social.radio_pairs.0.push((a, b));
        r.log(Ev::new("radio_pair").i("a", a).i("b", b));
    }
    r.snap.sim.social.radio_pairs.0.sort_unstable();
}
