//! The subsystem constructors of `Sim.__init__`, one function each, in the reference order.

use crate::bail;
use crate::error::{Error, Result};
use crate::geo::World;
use crate::init::py::Py;
use crate::pop::cast::{Cast, Why};
use crate::pop::sched::{btype as bt, Schedule};
use crate::pop::Population;
use crate::rng::Generator;
use crate::state::codec::{Dict, Nd, Set};
use crate::state::generated as g;

use super::pyops::{self, floats, get_b, get_f, get_i, req_f};
use super::{nd, nd_of, M_INSIDE, M_WALK, V_PARKED};

// legacy job codes read here (zombiesim/constants.py)
const J_DEPUTY: i8 = 5;
const J_FARMER: i8 = 7;
const J_FACTORY: i8 = 11;
const J_FIREFIGHTER: i8 = 18;

/// Python's `TANK` (litres) by vehicle kind.
pub(crate) const TANK: [f64; 3] = [45.0, 70.0, 450.0];
/// `sight.FLOOR_M`
const FLOOR_M: f64 = 3.2;

/// population.generate's belongings: every household's stocks added to its home, once, in
/// household order (the cast keeps them per household so shared buildings never double up).
pub fn add_household_stocks(world: &mut World, cast: &Cast) -> Result<()> {
    let nb = world.n_b as usize;
    let b = &mut world.b;
    for s in &cast.supplies {
        let k = s.home;
        if k < 0 || k as usize >= nb {
            bail!("household {} keeps its stocks in building {k}, which is not on the map", s.household);
        }
        let k = k as usize;
        b.food.data[k] += s.food;
        if s.dogs > 0 {
            b.dogs.data[k] = (b.dogs.data[k] + s.dogs).min(3);
        }
        b.guns.data[k] += s.guns;
        b.ammo.data[k] += s.ammo as f32;
        if s.radio {
            b.radio.data[k] = b.radio.data[k].max(1);
        }
        b.chronic.data[k] += s.chronic;
        b.meds.data[k] += s.meds;
    }
    Ok(())
}

/// `Humans` after population.generate and the marina knowledge.
pub fn humans(pop: &Population, cast: &Cast, job: Vec<i8>, shift: Vec<i8>, work: Vec<i32>) -> g::Humans {
    let n = pop.n();
    let (first, last, age, male, hh, home, members) = pop.b1_columns();
    let r = &cast.residents;
    let s = &cast.start;
    let stat = |k: usize| nd_of(r.iter().map(|x| x.stats[k]).collect::<Vec<f32>>());
    let trait_ = |k: usize| nd_of(r.iter().map(|x| x.traits[k]).collect::<Vec<f32>>());
    let mut stats0 = Vec::with_capacity(n * 10);
    for x in r {
        stats0.extend_from_slice(&x.stats);
    }
    let mut known: Vec<(i64, Set<i64>)> = vec![];
    for &(p, b) in &cast.known {
        match known.last_mut() {
            Some((q, set)) if *q == i64::from(p) => set.0.push(i64::from(b)),
            _ => known.push((i64::from(p), Set(vec![i64::from(b)]))),
        }
    }
    for (_, set) in &mut known {
        set.0.sort_unstable();
        set.0.dedup();
    }
    g::Humans {
        n: n as i64,
        first,
        last,
        age: nd_of(age),
        male: nd_of(male),
        hh: nd_of(hh),
        home: nd_of(home),
        work: nd_of(work),
        job: nd_of(job),
        shift: nd_of(shift),
        dependent: nd_of(r.iter().map(|x| x.dependent).collect()),
        weight: nd_of(r.iter().map(|x| x.weight).collect()),
        strength: nd_of(r.iter().map(|x| x.strength).collect()),
        mobile: nd_of(r.iter().map(|x| x.mobile).collect()),
        patient: nd_of(s.iter().map(|x| x.why.patient()).collect()),
        x: nd_of(s.iter().map(|x| x.x).collect()),
        y: nd_of(s.iter().map(|x| x.y).collect()),
        b: nd_of(s.iter().map(|x| x.building).collect()),
        floor: nd_of(s.iter().map(|x| x.floor).collect()),
        // on the road for mobile work: outdoors, not in any building (commuters are M_WALK too)
        mode: nd_of(s.iter().map(|x| if x.why == Why::Road { M_WALK } else { M_INSIDE }).collect()),
        veh: nd(n, -1),
        rode: nd(n, -1),
        boat: nd(n, false),
        alive: nd(n, true),
        death: nd(n, 0),
        death_tick: nd(n, -1),
        infected: nd(n, false),
        turn_tick: nd(n, -1),
        bitten_tick: nd(n, -1),
        knows_bitten: nd(n, false),
        escaped_tick: nd(n, -1),
        aware: nd(n, false),
        aware_tick: nd(n, -1),
        asleep: nd_of(s.iter().map(|x| x.asleep).collect()),
        fear: nd(n, 0.0),
        knows_sound_rule: nd(n, false),
        heard_evac: nd(n, false),
        action: nd(n, 0),
        action_tick: nd(n, 0),
        target_b: nd(n, -1),
        dest_x: nd(n, 0.0),
        dest_y: nd(n, 0.0),
        next_decide: nd(n, 0),
        decide_now: nd(n, false),
        moving: nd(n, false),
        speed: nd(n, 0.0),
        stuck_ticks: nd(n, 0),
        hunger: nd(n, 0.0),
        thirst: nd(n, 0.0),
        injury: nd(n, 0.0),
        wound_inf: nd(n, false),
        part: Nd { shape: [n, 6], data: vec![0.0; n * 6] },
        pstage: Nd { shape: [n, 6], data: vec![0; n * 6] },
        pclock: Nd { shape: [n, 6], data: vec![0.0; n * 6] },
        scratched_tick: nd(n, -1),
        chronic: nd_of(r.iter().map(|x| x.chronic).collect()),
        chronic_days: nd_of(r.iter().map(|x| x.chronic_days).collect()),
        food: nd(n, 0.0),
        water: nd(n, 0.0),
        gun: nd_of(r.iter().map(|x| x.gun).collect()),
        melee_w: nd_of(r.iter().map(|x| x.melee_w).collect()),
        gear: nd_of(r.iter().map(|x| x.gear).collect()),
        ammo: nd_of(r.iter().map(|x| x.ammo).collect()),
        meds: nd(n, 0),
        radio: nd_of(r.iter().map(|x| x.radio).collect()),
        nerve: stat(0),
        fitness: stat(1),
        firearm: stat(2),
        melee: stat(3),
        medical: stat(4),
        driving: stat(5),
        farming: stat(6),
        mechanic: stat(7),
        leadership: stat(8),
        survival: stat(9),
        compassion: trait_(0),
        sociability: trait_(1),
        trust_rate: trait_(2),
        independence: trait_(3),
        violence: trait_(4),
        attachment: trait_(5),
        group: nd(n, -1),
        kills: nd(n, 0),
        saves: nd(n, 0),
        near_miss: nd(n, 0),
        against_odds: nd(n, 0),
        refused_top: nd(n, 0),
        dist: nd(n, 0.0),
        decisions: nd(n, 0),
        recent_kills: nd(n, 0.0),
        threats_survived: nd(n, 0.0),
        max_trust_drop: nd(n, 0.0),
        notable: nd(n, false),
        stats0: Nd { shape: [n, 10], data: stats0 },
        path: Dict(vec![]),
        known: Dict(known),
        visited: Dict(vec![]),
        hh_members: members,
    }
}

/// `Vehicles(specs, world, rng [seed, 33])`. A car its driver took is parked where the driver
/// is (`V.b` is the building it is parked at); one with a mobile worker on the road is at the
/// roadside (`V.b` -1, kept out of `parked_at`).
pub fn vehicles(world: &World, cast: &Cast, g: &mut Generator) -> Result<g::Vehicles> {
    let vs = &cast.vehicles;
    let n = vs.len();
    let mut ux = vec![0.0; n];
    let mut uy = vec![0.0; n];
    g.uniform_fill(-8.0, 8.0, &mut ux)?;
    g.uniform_fill(-8.0, 8.0, &mut uy)?;
    let mut fuel = Vec::with_capacity(n);
    for v in vs {
        fuel.push((TANK[v.kind.code() as usize] * g.uniform(0.25, 1.0)?) as f32);
    }
    let base = |k: usize| -> (f32, f32) {
        let v = &vs[k];
        if v.at >= 0 {
            (world.b.x.data[v.at as usize], world.b.y.data[v.at as usize])
        } else {
            (v.x, v.y)
        }
    };
    let mut parked: Vec<(i64, Vec<i64>)> = vec![];
    let mut slot: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
    for (k, v) in vs.iter().enumerate() {
        if v.at < 0 {
            continue;
        }
        let key = i64::from(v.at);
        match slot.get(&key) {
            Some(&j) => parked[j].1.push(k as i64),
            None => {
                slot.insert(key, parked.len());
                parked.push((key, vec![k as i64]));
            }
        }
    }
    Ok(g::Vehicles {
        n: n as i64,
        kind: nd_of(vs.iter().map(|v| v.kind.code()).collect()),
        b: nd_of(vs.iter().map(|v| v.at).collect()),
        hh: nd_of(vs.iter().map(|v| v.household as i32).collect()),
        owner: nd_of(vs.iter().map(|v| v.owner as i32).collect()),
        x: nd_of((0..n).map(|k| base(k).0 + ux[k] as f32).collect()),
        y: nd_of((0..n).map(|k| base(k).1 + uy[k] as f32).collect()),
        state: nd(n, V_PARKED),
        edge: nd(n, -1),
        off: nd(n, 0.0),
        fuel: nd_of(fuel),
        engine: nd(n, false),
        speed: nd(n, 0.0),
        stuck: nd(n, 0),
        dest_b: nd(n, -1),
        dest_exit: nd(n, -1),
        ox: nd(n, 0.0),
        oy: nd(n, 0.0),
        route: Dict(vec![]),
        occ: Dict(vec![]),
        parked_at: Dict(parked),
        horn: nd(n, false),
    })
}

/// `Zombies(cap, rng [seed, 44])`: empty slots, with each slot's frailty, legs and restlessness
/// drawn up front.
/// How many of the undead can be nobody from here (`tick::origin`), besides everyone.
pub const STRANGERS: usize = 64;

pub fn zombies(cap: usize, g: &mut Generator) -> Result<g::Zombies> {
    let mut nrm = vec![0.0; cap];
    g.normal_fill(0.0, 1.0, &mut nrm)?;
    let frail: Vec<f32> = nrm.iter().map(|&x| (0.35 * x).exp() as f32).collect();
    let mut legs = vec![0.0; cap];
    g.random_fill(&mut legs);
    let mut u = vec![0.0; cap];
    g.random_fill(&mut u);
    let mut nrm2 = vec![0.0; cap];
    g.normal_fill(0.0, 1.0, &mut nrm2)?;
    let restless: Vec<f32> =
        u.iter().zip(&nrm2).map(|(&u, &x)| if u < 0.3 { 0.1f64 as f32 } else { (0.5 * x).exp() as f32 }).collect();
    Ok(g::Zombies {
        cap: cap as i64,
        n: 0,
        x: nd(cap, 0.0),
        y: nd(cap, 0.0),
        alive: nd(cap, false),
        state: nd(cap, 0),
        tx: nd(cap, 0.0),
        ty: nd(cap, 0.0),
        tb: nd(cap, -1),
        th: nd(cap, -1),
        interest: nd(cap, 0.0),
        b: nd(cap, -1),
        floor: nd(cap, 0),
        hx: nd(cap, 0.0),
        hy: nd(cap, 0.0),
        drift_ticks: nd(cap, 0),
        person: nd(cap, -1),
        turned_tick: nd(cap, 0),
        kills: nd(cap, 0),
        bites_this_tick: nd(cap, 0),
        horde: nd(cap, -1),
        lure_k: nd(cap, -1),
        lure_x: nd(cap, 0.0),
        lure_y: nd(cap, 0.0),
        lure_t: nd(cap, -1_000_000),
        lure_b: nd(cap, -1),
        cond: nd(cap, 1.0),
        _frail: nd_of(frail),
        frail: nd(cap, 1.0),
        kind: nd(cap, 0),
        hp: nd(cap, 1.0),
        crawl: nd(cap, false),
        fed_t: nd(cap, 0),
        _legs_u: nd_of(legs.iter().map(|&x| x as f32).collect()),
        body: nd(cap, 1.0),
        dmg: Nd { shape: [cap, 6], data: vec![0.0; cap * 6] },
        gear: nd(cap, 0),
        stride: nd(cap, 1.0),
        now: 0,
        fresh_cfg: (0.0, 1.0),
        _restless: nd_of(restless),
        restless: nd(cap, 1.0),
    })
}

/// `Specials._brute_w`: how likely `p`'s body is to come back a brute (before the population's
/// average divides it): big, strong, fit working-age adults.
pub(crate) fn brute_w(h: &g::Humans, p: usize) -> f64 {
    let j = h.job.data[p];
    let big = if matches!(j, J_FARMER | J_FIREFIGHTER | J_DEPUTY | J_FACTORY) { 1.5 } else { 1.0 };
    let heft = (0.5f32 * h.fitness.data[p] + 0.5f32 * h.strength.data[p]) / 5.0f32;
    let a = h.age.data[p];
    let ok = (16..=65).contains(&a) && h.mobile.data[p];
    if ok {
        f64::from(heft).powf(2.5) * big
    } else {
        0.0
    }
}

/// `Specials(sim)`: its two generators and the brute weight norm.
pub fn specials(h: &g::Humans, seed: u64) -> g::Specials {
    let n = h.n as usize;
    let sum: f64 = (0..n).map(|p| brute_w(h, p)).sum();
    let mean = if n > 0 { sum / n as f64 } else { f64::NAN };
    g::Specials {
        rng: Generator::new(&[seed, 55]).state().into(),
        _u: Generator::new(&[seed, 56]).state().into(),
        _brute_norm: if mean.is_nan() { 1e-6 } else { mean.max(1e-6) },
        rec: Dict(vec![]),
        counts: Dict((0..5).map(|k| (k, 0)).collect()),
    }
}

fn weapon(name: &str, d: Option<&Py>) -> Result<g::Weapon> {
    let get = |k: &str| d.and_then(|d| d.get(k));
    let f = |k: &str, dv: f64| -> Result<f64> {
        match get(k) {
            None => Ok(dv),
            Some(p) => p.as_f64().ok_or_else(|| Error::new(format!("arms.weapons.{name}.{k} is not a number"))),
        }
    };
    let i_or = |k: &str, dv: i64| -> Result<i64> {
        // int(d.get(k, dv) or 0): a falsy value reads as 0
        match get(k) {
            None => Ok(dv),
            Some(p) if !p.truthy() => Ok(0),
            p => crate::init::stage::int_of(p, k),
        }
    };
    let gun = get("kind").and_then(Py::as_str).unwrap_or("melee") == "gun";
    let rng_of = |b: &str| -> Result<f64> {
        let dflt = if b == "close" { 0.0 } else { -100.0 };
        match get("range").filter(|r| r.truthy()).and_then(|r| r.get(b)) {
            None => Ok(dflt),
            Some(p) => p.as_f64().ok_or_else(|| Error::new(format!("arms.weapons.{name}.range.{b} is not a number"))),
        }
    };
    let per_skill = match get("per_skill") {
        Some(p) if p.truthy() => p.as_f64().ok_or_else(|| Error::new("per_skill"))?,
        _ => 0.0,
    };
    Ok(g::Weapon {
        name: name.into(),
        gun,
        dmg: f("dmg", 2.0)?,
        pen: f("pen", 0.0)?,
        hit: f("hit", 0.0)?,
        shots: match get("shots") {
            None => 1,
            p => crate::init::stage::int_of(p, "shots")?,
        },
        per_skill,
        mag: i_or("mag", 0)?,
        reload: i_or("reload", 1)?,
        cq: f("cq", 0.0)?,
        knock: get("knock").is_some_and(Py::truthy),
        spread: match get("spread") {
            None => 1,
            p => crate::init::stage::int_of(p, "spread")?,
        },
        blunt: get("blunt").is_some_and(Py::truthy),
        rng: (rng_of("close")?, rng_of("medium")?, rng_of("long")?, rng_of("extreme")?),
        max_m: f("max_m", if gun { 60.0 } else { 2.0 })?,
        pen_falloff: f("pen_falloff", 0.0)?,
    })
}

/// `Arms(cfg)`: the weapon table and the dice settings.
pub fn arms(cfg: &Py) -> Result<g::Arms> {
    let mut w: Vec<(String, g::Weapon)> = vec![];
    if let Some(Py::Dict(kv)) = cfg.path("arms.weapons") {
        for (k, d) in kv {
            let Py::Str(name) = k else { bail!("arms.weapons: a key is not a string") };
            let w1 = weapon(name, Some(d).filter(|d| d.truthy()))?;
            match w.iter_mut().find(|(a, _)| a == name) {
                Some(slot) => slot.1 = w1,
                None => w.push((name.clone(), w1)),
            }
        }
    }
    if !w.iter().any(|(k, _)| k == "fists") {
        let fists = Py::Dict(vec![
            (Py::Str("dmg".into()), Py::Int(2)),
            (Py::Str("pen".into()), Py::Int(0)),
            (Py::Str("blunt".into()), Py::Bool(true)),
        ]);
        w.push(("fists".into(), weapon("fists", Some(&fists))?));
    }
    let t2 = |p: &str, d: [f64; 2]| -> Result<(f64, f64)> {
        let v = floats(cfg, p, &d)?;
        if v.len() != 2 {
            bail!("config: {p} needs 2 numbers");
        }
        Ok((v[0], v[1]))
    };
    let bands = floats(cfg, "arms.bands", &[30.0, 100.0, 300.0])?;
    if bands.len() != 3 {
        bail!("config: arms.bands needs 3 numbers");
    }
    let mut loc = floats(cfg, "arms.loc", &[0.08, 0.42, 0.125, 0.125, 0.125, 0.125])?;
    let s: f64 = pairwise_sum(&loc);
    for x in &mut loc {
        *x /= s;
    }
    let bh = floats(cfg, "arms.brute_hp", &[2.5, 2.2, 2.0])?;
    if bh.len() < 3 {
        bail!("config: arms.brute_hp needs 3 numbers");
    }
    let six = |p: &str, d: [f64; 6]| -> Result<Nd<f64, 1>> {
        let v = floats(cfg, p, &d)?;
        if v.len() != 6 {
            bail!("config: {p} needs 6 numbers");
        }
        Ok(nd_of(v))
    };
    let ar = floats(cfg, "arms.aim_range", &[1.0, 1.0, 1.0, 1.0])?;
    if ar.len() != 4 {
        bail!("config: arms.aim_range needs 4 numbers");
    }
    let nv = |k: &str, d: f64| get_f(cfg, &format!("arms.nerves.{k}"), d);
    Ok(g::Arms {
        w: Dict(w),
        bands: (bands[0], bands[1], bands[2]),
        loc: nd_of(loc),
        z_hp: six("arms.zombie_hp", [6.0, 30.0, 10.0, 10.0, 12.0, 12.0])?,
        brute_hp: nd_of(vec![bh[0], bh[1], bh[2], bh[2], bh[2], bh[2]]),
        h_hp: six("arms.human_hp", [8.0, 25.0, 10.0, 10.0, 12.0, 12.0])?,
        z_armor: get_f(cfg, "arms.zombie_armor", 20.0)?,
        brute_armor: get_f(cfg, "arms.brute_armor", 105.0)?,
        brute_armor_fresh: get_f(cfg, "arms.brute_armor_fresh", 10.0)?,
        gear: Dict(vec![
            (1, get_f(cfg, "arms.gear.hardhat", 25.0)?),
            (2, get_f(cfg, "arms.gear.helmet", 40.0)?),
            (4, get_f(cfg, "arms.gear.vest", 45.0)?),
            (8, get_f(cfg, "arms.gear.jacket", 10.0)?),
        ]),
        hit_gun: t2("arms.hit_gun", [30.0, 6.0])?,
        hit_melee: t2("arms.hit_melee", [35.0, 6.0])?,
        aim_gun: t2("arms.aim_gun", [0.05, 0.04])?,
        aim_melee: t2("arms.aim_melee", [0.10, 0.04])?,
        aim_range: (ar[0], ar[1], ar[2], ar[3]),
        aim_night: get_f(cfg, "arms.aim_night", 1.0)?,
        aim_pow: get_f(cfg, "arms.aim_pow", 1.0)?,
        aim_melee_pow: get_f(cfg, "arms.aim_melee_pow", 1.0)?,
        nerves: get_b(cfg, "arms.nerves.enabled", false),
        calm_fear: nv("calm_fear", 3.0)?,
        hit_cut: nv("hit_cut", 0.6)?,
        aim_cut: nv("aim_cut", 0.8)?,
        nerve_w: nv("nerve_w", 0.5)?,
        hard_threats: nv("hardened_threats", 20.0)?,
        hard_kills: nv("hardened_kills", 30.0)?,
        shield_max: nv("shield_max", 0.85)?,
        torso_downs: get_b(cfg, "arms.torso_downs", true),
        _loc_cache: Dict(vec![]),
    })
}

/// numpy's pairwise summation (`np.add.reduce` on a contiguous float64 array).
pub fn pairwise_sum(a: &[f64]) -> f64 {
    const BLOCK: usize = 8;
    let n = a.len();
    if n < BLOCK {
        let mut s = -0.0f64;
        for &x in a {
            s += x;
        }
        return if n == 0 { 0.0 } else { s };
    }
    if n <= 128 {
        let mut r = [0.0f64; 8];
        r.copy_from_slice(&a[..8]);
        let mut i = 8;
        while i < n - (n % 8) {
            for k in 0..8 {
                r[k] += a[i + k];
            }
            i += 8;
        }
        let mut res = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
        while i < n {
            res += a[i];
            i += 1;
        }
        return res;
    }
    let mut n2 = n / 2;
    n2 -= n2 % 8;
    pairwise_sum(&a[..n2]) + pairwise_sum(&a[n2..])
}

/// `Traffic(sim)`: queue capacity per edge in float32, as numpy computes it.
pub fn traffic(world: &World, cfg: &Py) -> Result<g::Traffic> {
    let ne = world.n_edges as usize;
    let dens = req_f(cfg, "traffic.jam_density_veh_per_m")? as f32;
    let cap: Vec<i32> = world
        .e_len
        .data
        .iter()
        .zip(&world.e_lanes.data)
        .map(|(&l, &k)| {
            let v = (l * f32::from(k)) * dens;
            // np.maximum(2, v) then astype(int32)
            let m = if v.is_nan() { v } else { v.max(2.0) };
            m as i32
        })
        .collect();
    let mut exits: Vec<(i64, i64)> = vec![];
    for (k, e) in world.exits.iter().enumerate() {
        match exits.iter_mut().find(|(n, _)| *n == e.node) {
            Some(slot) => slot.1 = k as i64,
            None => exits.push((e.node, k as i64)),
        }
    }
    Ok(g::Traffic {
        q: Dict(vec![]),
        cap: nd_of(cap),
        blocked: nd(ne, false),
        roadblock: nd(ne, false),
        flow_used: nd(ne, 0),
        exit_nodes: Dict(exits),
        cordon: false,
        exited: 0,
        active: Set(vec![]),
    })
}

/// `Field(width, height, cell, falloff, record_min_range)`.
pub fn field(world: &World, cell: i64, falloff: f64, record: f64) -> g::Field {
    let nx = (world.width / cell as f64).ceil() as i64;
    let ny = (world.height / cell as f64).ceil() as i64;
    let n = (nx * ny) as usize;
    g::Field {
        cell,
        record_min_range: record,
        recorded: vec![],
        falloff,
        nx,
        ny,
        level: nd(n, 0.0),
        sx: nd(n, 0.0),
        sy: nd(n, 0.0),
        sb: nd(n, -1),
        kind: nd(n, 0),
        _offsets: Dict(vec![]),
        _touched: nd(0, 0),
        ex: vec![],
        ey: vec![],
        er: vec![],
        el: vec![],
        eb: vec![],
        ek: vec![],
        batches: vec![],
    }
}

fn foot<'a>(world: &'a World, k: &str) -> Option<&'a g::WorldFootValUnion> {
    world.foot.as_ref().and_then(|f| f.0.iter().rev().find(|(a, _)| a == k).map(|(_, v)| v))
}

fn foot_f64(world: &World, k: &str) -> Option<Vec<f64>> {
    match foot(world, k)? {
        g::WorldFootValUnion::V0(a) => Some(a.data.iter().map(|&x| f64::from(x)).collect()),
        g::WorldFootValUnion::V1(a) => Some(a.data.iter().map(|&x| f64::from(u8::from(x))).collect()),
        g::WorldFootValUnion::V2(a) => Some(a.data.iter().map(|&x| f64::from(x)).collect()),
    }
}

/// `Walls(world)`: building footprints for pushing people out of walls (maps with footprints).
pub fn walls(world: &World) -> g::Walls {
    let n = world.n_b as usize;
    let (fw, fd) = (foot_f64(world, "fw"), foot_f64(world, "fd"));
    let on = world.foot.as_ref().is_some_and(|f| !f.0.is_empty())
        && n > 0
        && fw.as_ref().is_some_and(|v| v.len() == n)
        && fd.as_ref().is_some_and(|v| v.len() == n);
    if !on {
        return g::Walls { on: false, cx: None, cy: None, c: None, s: None, hw: None, hd: None, rmax: None, n: None };
    }
    let (fw, fd) = (fw.unwrap(), fd.unwrap());
    let ang = foot_f64(world, "fang").unwrap_or_else(|| vec![0.0; n]);
    let hw: Vec<f64> = fw.iter().map(|&x| (x / 2.0).max(0.5)).collect();
    let hd: Vec<f64> = fd.iter().map(|&x| (x / 2.0).max(0.5)).collect();
    let diag: Vec<f64> = hw.iter().zip(&hd).map(|(&a, &b)| a.hypot(b)).collect();
    let rmax = pyops::percentile(&diag, 99.9).min(200.0);
    g::Walls {
        on: true,
        cx: Some(nd_of(world.b.x.data.iter().map(|&x| f64::from(x)).collect())),
        cy: Some(nd_of(world.b.y.data.iter().map(|&x| f64::from(x)).collect())),
        c: Some(nd_of(ang.iter().map(|a| a.cos()).collect())),
        s: Some(nd_of(ang.iter().map(|a| a.sin()).collect())),
        hw: Some(nd_of(hw)),
        hd: Some(nd_of(hd)),
        rmax: Some(rmax),
        n: Some(n as i64),
    }
}

/// `Sight(world, cfg)`: cover and roof height per sight cell.
pub fn sight(world: &World, cfg: &Py) -> Result<g::Sight> {
    let cell = get_f(cfg, "sight.cell_m", 50.0)?;
    let clutter = get_f(cfg, "sight.clutter_m", 900.0)?;
    let block = get_f(cfg, "sight.block", 1.2)?;
    let nx = (world.width / cell).ceil() as i64;
    let ny = (world.height / cell).ceil() as i64;
    let n = (nx * ny) as usize;
    let mut cover = vec![0.0f32; n];
    let mut roof = vec![0.0f32; n];
    let nb = world.n_b as usize;
    if nb > 0 {
        let b = &world.b;
        let (fw, fd) = match (foot_f64(world, "fw"), foot_f64(world, "fd")) {
            (Some(a), Some(d)) if a.len() == nb && d.len() == nb => (a, d),
            _ => {
                let side: Vec<f64> = b.cap.data.iter().map(|&c| (f64::from(c) * 25.0).max(40.0).sqrt()).collect();
                (side.clone(), side)
            }
        };
        let cells = |x: f64, y: f64| -> usize {
            let cx = (pyops::floordiv_f64(x, cell) as i64).clamp(0, nx - 1);
            let cy = (pyops::floordiv_f64(y, cell) as i64).clamp(0, ny - 1);
            (cy * nx + cx) as usize
        };
        let mut big = vec![];
        for k in 0..nb {
            let h = f64::from(b.floors.data[k]) * FLOOR_M + 1.0;
            let area = fw[k] * fd[k];
            let r = fw[k].max(fd[k]) / 2.0;
            if r <= cell / 2.0 {
                let ci = cells(f64::from(b.x.data[k]), f64::from(b.y.data[k]));
                cover[ci] += (area / (cell * cell)) as f32;
                roof[ci] = roof[ci].max(h as f32);
            } else {
                big.push((k, h, area, r));
            }
        }
        for (k, h, area, r) in big {
            let (x, y) = (f64::from(b.x.data[k]), f64::from(b.y.data[k]));
            let x0 = pyops::floordiv_f64(x - r, cell) as i64;
            let x1 = pyops::floordiv_f64(x + r, cell) as i64;
            let y0 = pyops::floordiv_f64(y - r, cell) as i64;
            let y1 = pyops::floordiv_f64(y + r, cell) as i64;
            let xs: Vec<i64> = (x0.max(0)..=x1.min(nx - 1)).collect();
            let ys: Vec<i64> = (y0.max(0)..=y1.min(ny - 1)).collect();
            if xs.is_empty() || ys.is_empty() {
                continue;
            }
            let share = (area / ((xs.len() * ys.len()) as f64 * cell * cell)) as f32;
            for &yy in &ys {
                for &xx in &xs {
                    let i = (yy * nx + xx) as usize;
                    cover[i] += share;
                    roof[i] = roof[i].max(h as f32);
                }
            }
        }
        for c in &mut cover {
            *c = c.clamp(0.0, 1.0);
        }
    }
    Ok(g::Sight { cell, clutter, block, nx, ny, cover: nd_of(cover), roof: nd_of(roof) })
}

/// `shelter_quality(type, cap)`.
pub fn shelter_quality(world: &World) -> Nd<f32, 1> {
    let q = |t: i8, cap: i32| -> f32 {
        match t {
            bt::HOUSE | bt::FARMHOUSE | bt::SHERIFF | bt::GUNSHOP | bt::BUNKER => 1.0,
            bt::APARTMENT => 0.95,
            bt::CABIN | bt::MOTEL | bt::NURSING => 0.85,
            bt::FIRE => 0.9,
            bt::CHURCH | bt::SCHOOL | bt::OFFICE | bt::HOSPITAL | bt::CLINIC | bt::RADIO | bt::DEPOT => 0.8,
            bt::FACTORY | bt::PHARMACY => 0.7,
            bt::GROCERY | bt::STORE | bt::RESTAURANT => 0.65,
            bt::GAS => 0.5,
            bt::DOCK => 0.05,
            bt::SHED => {
                if cap <= 2 {
                    0.1
                } else if cap <= 6 {
                    0.3
                } else if cap <= 20 {
                    0.45
                } else {
                    0.55
                }
            }
            _ => 1.0,
        }
    };
    nd_of(world.b.r#type.data.iter().zip(&world.b.cap.data).map(|(&t, &c)| q(t, c)).collect())
}

/// `b_near_water`: within 300 m of water at the building's centre (distance_transform_edt).
pub fn near_water(world: &World) -> Result<Nd<bool, 1>> {
    let wc = crate::geo::map::water_cell(world);
    let (ny, nx) = (world.water.shape[0], world.water.shape[1]);
    let land: Vec<bool> = world.water.data.iter().map(|&b| !b).collect();
    let dist = crate::geo::edt::edt(&land, ny, nx)?;
    let wc32 = wc as f32;
    let cell = |v: f32, n: usize| -> usize { ((v / wc32) as i64).clamp(0, n as i64 - 1) as usize };
    Ok(nd_of(
        world
            .b
            .x
            .data
            .iter()
            .zip(&world.b.y.data)
            .map(|(&x, &y)| dist[cell(y, ny) * nx + cell(x, nx)] * wc <= 300.0)
            .collect(),
    ))
}

const RESIDENTIAL: [i8; 5] = [bt::HOUSE, bt::APARTMENT, bt::FARMHOUSE, bt::CABIN, bt::NURSING];

/// `Social(sim)`: who trusts whom starts empty; the well-known places per town.
pub fn social(world: &World, cfg: &Py, n: usize) -> Result<g::Social> {
    let short: [(&str, i64); 24] = [
        ("house", 0),
        ("apartment", 1),
        ("farmhouse", 2),
        ("cabin", 3),
        ("grocery", 4),
        ("store", 5),
        ("pharmacy", 6),
        ("gunshop", 7),
        ("hospital", 8),
        ("clinic", 9),
        ("school", 10),
        ("church", 11),
        ("office", 12),
        ("factory", 13),
        ("depot", 14),
        ("sheriff", 15),
        ("fire", 16),
        ("gas", 17),
        ("restaurant", 18),
        ("motel", 20),
        ("nursing", 21),
        ("shed", 23),
        ("bunker", 22),
        ("radio", 19),
    ];
    let mut enclave: Vec<i64> = match cfg.path("social.enclave_buildings") {
        Some(Py::List(v)) if !v.is_empty() => v
            .iter()
            .map(|x| {
                let s = x.as_str().ok_or_else(|| Error::new("social.enclave_buildings: not a string"))?;
                short
                    .iter()
                    .find(|(k, _)| *k == s)
                    .map(|x| x.1)
                    .ok_or_else(|| Error::new(format!("social.enclave_buildings: unknown building kind {s:?}")))
            })
            .collect::<Result<_>>()?,
        _ => short.iter().map(|x| x.1).collect(),
    };
    enclave.sort_unstable();
    enclave.dedup();
    let public = [bt::HOSPITAL, bt::SHERIFF, bt::GROCERY, bt::PHARMACY, bt::DEPOT];
    let named: std::collections::HashSet<i64> = world.b_names.0.iter().map(|(k, _)| *k).collect();
    let mut known: Vec<(i64, std::collections::BTreeSet<i64>)> = vec![];
    let b = &world.b;
    for bid in 0..world.n_b as usize {
        let t = b.r#type.data[bid];
        if public.contains(&t) || (named.contains(&(bid as i64)) && !RESIDENTIAL.contains(&t)) {
            let town = i64::from(b.town.data[bid]);
            match known.iter_mut().find(|(k, _)| *k == town) {
                Some((_, s)) => {
                    s.insert(bid as i64);
                }
                None => known.push((town, std::collections::BTreeSet::from([bid as i64]))),
            }
        }
    }
    let seat_public: Vec<i64> = known
        .iter()
        .find(|(k, _)| *k == 0)
        .map(|(_, s)| s.iter().copied().filter(|&x| public.contains(&b.r#type.data[x as usize])).collect())
        .unwrap_or_default();
    for (_, s) in &mut known {
        s.extend(seat_public.iter().copied());
    }
    match known.iter_mut().find(|(k, _)| *k == -1) {
        Some((_, s)) => s.extend(seat_public.iter().copied()),
        None => known.push((-1, seat_public.iter().copied().collect())),
    }
    Ok(g::Social {
        N: n as i64,
        trust: g::TrustStore { rows: Dict(vec![]), n: 0 },
        groups: Dict(vec![]),
        next_gid: 0,
        safe_places: Dict(vec![]),
        bonds: Dict(vec![]),
        base_known: Dict(known.into_iter().map(|(k, s)| (k, Set(s.into_iter().collect()))).collect()),
        default: req_f(cfg, "social.default_trust")?,
        _enclave_types: Set(enclave),
        radio_pairs: Set(vec![]),
        joined: None,
        _drops: None,
        _silent: None,
        raid_loads: None,
        stocked: None,
    })
}

/// `Mood(sim)`: who each person could fall for, from `[seed, 31]`.
pub fn mood(n: usize, seed: u64) -> Result<g::Mood> {
    let mut g = Generator::new(&[seed, 31]);
    let mut d = vec![0usize; n];
    g.choice_p_fill(&[0.93, 0.035, 0.035], &mut d)?;
    Ok(g::Mood {
        strain: nd(n, 0.0),
        shock: nd(n, 0.0),
        partner: nd(n, -1),
        broke: nd(n, -1_000_000),
        shut_until: nd(n, -1),
        drawn_to: nd_of(d.into_iter().map(|x| x as i8).collect()),
        fights: 0,
        rejoined: None,
    })
}

/// `Hordes(sim)`.
pub fn hordes(world: &World, cfg: &Py, snd: &[(String, i64)]) -> Result<g::Hordes> {
    let cell = get_f(cfg, "zombies.horde_cell_m", 250.0)?;
    let mut names: Vec<(i64, String)> = vec![];
    for (k, v) in snd {
        match names.iter_mut().find(|(a, _)| a == v) {
            Some(slot) => slot.1 = k.clone(),
            None => names.push((*v, k.clone())),
        }
    }
    Ok(g::Hordes {
        min_size: get_i(cfg, "zombies.horde_min_size", 40)?,
        cell,
        min_cell: get_i(cfg, "zombies.horde_cell_min", 3)?,
        move_log_m: get_f(cfg, "zombies.horde_move_log_m", 2000.0)?,
        next_id: 1,
        h: Dict(vec![]),
        sieges: Set(vec![]),
        nx: (world.width / cell).ceil() as i64,
        ny: (world.height / cell).ceil() as i64,
        snd_name: Dict(names),
    })
}

/// `Stealth(sim)`: base stealth from stats and a draw of `[seed, 4242]`, in numpy's dtypes.
pub fn stealth(h: &g::Humans, cfg: &Py, seed: u64) -> Result<g::Stealth> {
    let n = h.n as usize;
    let mut g = Generator::new(&[seed, 4242]);
    let mut z = vec![0.0; n];
    g.normal_fill(0.0, 1.0, &mut z)?;
    let base: Vec<f32> = (0..n)
        .map(|i| {
            let s32 = ((1.0f32 + 0.35f32 * h.fitness.data[i]) + 0.2f32 * h.nerve.data[i]) + 0.15f32 * h.firearm.data[i];
            let job = match h.job.data[i] {
                J_DEPUTY => 1.5,
                J_FARMER => 0.8,
                _ => 0.0,
            };
            let age = f64::from(h.age.data[i]);
            let s = f64::from(s32) + job - (age - 55.0).max(0.0) * 0.08 - if age < 10.0 { 1.5 } else { 0.0 } + z[i];
            s.clamp(0.0, 10.0) as f32
        })
        .collect();
    Ok(g::Stealth {
        on: get_b(cfg, "stealth.enabled", false),
        scouting: nd(n, false),
        trips: nd(n, 0),
        slipped_t: Dict(vec![]),
        base: nd_of(base),
    })
}

/// `Utilities(sim)`: the outside world's state, the feeders, the plant and its operators. The
/// plant is the one B3b.2 staffed; its name and POI go into the world as `_find_plant` writes
/// them. The operators are the schedule's (never hired a second time).
pub fn utilities(
    world: &mut World,
    cfg: &Py,
    sched: &Schedule,
    h: &g::Humans,
    seed: u64,
    dt_min: f64,
    tpd: i64,
) -> Result<g::Utilities> {
    let mut rng = Generator::new(&[seed, 55]);
    let tph = (pyops::round_half_even(60.0 / dt_min) as i64).max(1);
    let mode = match cfg.path("outside.mode") {
        Some(Py::Str(s)) => s.clone(),
        Some(p) => crate::init::py::to_json(p),
        None => bail!("config has no outside.mode"),
    };
    let phase_at = vec![
        0.0,
        req_f(cfg, "outside.strained_at")?,
        req_f(cfg, "outside.blackouts_at")?,
        req_f(cfg, "outside.grid_fails_at")?,
    ];
    let presence = match cfg.path("outside.presence") {
        Some(Py::Str(s)) if s == "auto" => {
            let Some(Py::List(rows)) = cfg.path("outside.presence_odds") else {
                bail!("config: outside.presence_odds is not a list")
            };
            let mut vals = vec![];
            let mut w = vec![];
            for r in rows {
                match r {
                    Py::List(p) if p.len() >= 2 => {
                        vals.push(p[0].as_f64().ok_or_else(|| Error::new("presence_odds: not a number"))?);
                        w.push(p[1].as_f64().ok_or_else(|| Error::new("presence_odds: not a number"))?);
                    }
                    _ => bail!("config: outside.presence_odds rows must be [presence, weight]"),
                }
            }
            let s = pairwise_sum(&w);
            let p: Vec<f64> = w.iter().map(|x| x / s).collect();
            vals[rng.choice_p(&p)?]
        }
        Some(p) => p.as_f64().ok_or_else(|| Error::new("config: outside.presence is not a number"))?,
        None => bail!("config has no outside.presence"),
    };
    // feeders: squares of the map, every building on one
    let cell = req_f(cfg, "power.feeder_km")? * 1000.0;
    let nxc = pyops::floordiv_f64(world.width, cell) as i64 + 1;
    let c32 = cell as f32;
    let key: Vec<i64> = world
        .b
        .x
        .data
        .iter()
        .zip(&world.b.y.data)
        .map(|(&x, &y)| pyops::floordiv_f32(y, c32) as i64 * nxc + pyops::floordiv_f32(x, c32) as i64)
        .collect();
    let mut keys = key.clone();
    keys.sort_unstable();
    keys.dedup();
    let b_feeder: Vec<i64> = key.iter().map(|k| keys.binary_search(k).unwrap() as i64).collect();
    let nf = keys.len();
    let mut f_nb = vec![0i64; nf];
    for &f in &b_feeder {
        f_nb[f as usize] += 1;
    }
    let storm_days = rng.exponential(req_f(cfg, "power.storm_every_days")?)?;
    let next_storm = ((storm_days * tpd as f64) as i64).max(1);
    // the plant (`_find_plant`): the schedule found the same building
    let plant = sched.water_plant;
    if plant < 0 {
        bail!("the schedule has no water plant (the map has no buildings to run one from)");
    }
    if crate::pop::sched::sites::poi(world, "water_plant").is_none() {
        let seat = world
            .towns
            .iter()
            .find(|t| t.seat || t.name == world.seat)
            .or(world.towns.first())
            .ok_or_else(|| Error::new("the map has no towns"))?
            .name
            .clone();
        set_dict(&mut world.pois.0, "water_plant".to_string(), i64::from(plant));
        set_dict(&mut world.b_names.0, i64::from(plant), format!("the {seat} water treatment plant"));
    }
    let mut f_critical = vec![false; nf];
    for role in ["water_plant", "hospital"] {
        if let Some(b) = crate::pop::sched::sites::poi(world, role) {
            f_critical[b_feeder[b as usize] as usize] = true;
        }
    }
    let ops = super::operators(sched);
    for &p in &ops {
        if h.work.data[p as usize] != plant {
            bail!("water operator #{p} does not work at the plant");
        }
    }
    let nops = ops.len();
    Ok(g::Utilities {
        rng: rng.state().into(),
        tph,
        mode,
        phase_at,
        presence,
        stress: 0.0,
        phase: 0,
        grid_up: true,
        grid_down_tick: None,
        _over_since: None,
        _blackouts_logged: false,
        _announced: false,
        cell,
        nxc,
        f_x: nd_of(keys.iter().map(|k| ((k % nxc) as f64 + 0.5) * cell).collect()),
        f_y: nd_of(keys.iter().map(|k| ((k / nxc) as f64 + 0.5) * cell).collect()),
        keys: nd_of(keys),
        b_feeder: nd_of(b_feeder),
        nf: nf as i64,
        f_nb: nd_of(f_nb),
        f_on: nd(nf, true),
        f_shed: nd(nf, false),
        f_ready: nd(nf, 0),
        f_cause: vec![String::new(); nf],
        f_zombies: nd(nf, 0),
        b_power: nd(world.n_b as usize, true),
        outages: vec![],
        _open: Dict(vec![]),
        next_storm,
        repairs: 0,
        faults: 0,
        plant: i64::from(plant),
        f_critical: nd_of(f_critical),
        operators: nd_of(ops),
        op_quit: nd(nops, false),
        plant_fuel: req_f(cfg, "water.plant_gen_hours")?,
        plant_on_gen: false,
        plant_running: true,
        plant_why: String::new(),
        outside_staff: false,
        last_delivery: 0,
        deliveries: 0,
        storage: req_f(cfg, "water.storage_hours")?,
        water_on: true,
        water_fail_tick: None,
        water_back: 0,
        water_off: vec![],
        daily: vec![],
    })
}

fn set_dict<K: PartialEq, V>(d: &mut Vec<(K, V)>, k: K, v: V) {
    match d.iter_mut().find(|(a, _)| *a == k) {
        Some(slot) => slot.1 = v,
        None => d.push((k, v)),
    }
}

const FOOD_SHOPS: [i8; 5] = [bt::GROCERY, bt::STORE, bt::GAS, bt::RESTAURANT, bt::DEPOT];

/// `Supplies(sim)`: the shops' shelves as the map stocks them.
pub fn supplies(world: &World, seed: u64) -> g::Supplies {
    let b = &world.b;
    let nb = world.n_b as usize;
    let shops: Vec<i64> =
        (0..nb).filter(|&k| FOOD_SHOPS.contains(&b.r#type.data[k]) && b.food.data[k] > 0.0).map(|k| k as i64).collect();
    let pharm: Vec<i64> =
        (0..nb).filter(|&k| b.r#type.data[k] == bt::PHARMACY && b.chronic.data[k] > 0.0).map(|k| k as i64).collect();
    g::Supplies {
        rng: Generator::new(&[seed, 77]).state().into(),
        shelf_food: nd_of(shops.iter().map(|&k| f64::from(b.food.data[k as usize])).collect()),
        shelf_water: nd_of(shops.iter().map(|&k| f64::from(b.water.data[k as usize])).collect()),
        shelf_chronic: nd_of(pharm.iter().map(|&k| f64::from(b.chronic.data[k as usize])).collect()),
        empty: nd(shops.len(), false),
        shops: nd_of(shops),
        pharm: nd_of(pharm),
        level: 1.0,
        bought: 0.0,
        days: vec![],
    }
}

/// `Restore(sim)`.
pub fn restore(cfg: &Py, seed: u64) -> Result<g::Restore> {
    Ok(g::Restore {
        on: get_b(cfg, "restore.on", false),
        min_hands: get_i(cfg, "restore.min_hands", 2)?,
        min_skill: get_f(cfg, "restore.min_skill", 4.0)?,
        min_food_days: get_f(cfg, "restore.min_food_days", 2.0)?,
        hours: get_i(cfg, "restore.hours", 4)?,
        cooldown: (get_f(cfg, "restore.cooldown_days", 1.0)? * 288.0) as i64,
        p_base: get_f(cfg, "restore.p_base", 0.55)?,
        p_per_skill: get_f(cfg, "restore.p_per_skill", 0.07)?,
        hp_frac: get_f(cfg, "restore.hp_frac", 0.7)?,
        jobs: Dict(vec![]),
        tried: Dict(vec![]),
        rng: Generator::new(&[seed, 41]).state().into(),
        done: 0,
        failed: 0,
    })
}
