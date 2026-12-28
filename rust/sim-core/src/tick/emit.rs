//! `Sim._emit` (zombiesim/sim.py) and what it calls: the noises and lights of a tick, collected
//! into the sound and light fields before they are built. In order: engines and air horns
//! (`Traffic.emit_engines`), the tin-can lures list cleared, talking that leaks out of buildings,
//! house lights at night, dogs barking at the dead nearby (and warning the people inside), the
//! water plant's generator (`Utilities.emit`), then the buildings' own generators and their
//! floodlights.

use super::field::{self, Louds};
pub(crate) use super::Ev;
use super::{perceive, Run};
use crate::error::Result;
use crate::rng::Generator;
use crate::state::codec::{Dict, Nd};
use crate::state::generated::Group;
use crate::tick::hash::{HashMap, HashSet};
use std::collections::BTreeMap;

/// `d[k] = v` on a Python dict: an existing key keeps its place, a new one goes last. With an
/// index of the keys' positions (kept in step here) the lookup is O(1).
fn dict_set(d: &mut Dict<i64, i64>, ix: &mut HashMap<i64, usize>, k: i64, v: i64) {
    match ix.get(&k) {
        Some(&at) => d.0[at].1 = v,
        None => {
            ix.insert(k, d.0.len());
            d.0.push((k, v));
        }
    }
}

pub(crate) fn index_of(d: &Dict<i64, i64>) -> HashMap<i64, usize> {
    d.0.iter().enumerate().map(|(at, (k, _))| (*k, at)).collect()
}

const M_INSIDE: i8 = 0;
const A_ROUTINE: i8 = 0;
const A_STAY: i8 = 1;
const A_HIDE: i8 = 7;
const A_FREEZE: i8 = 8;
const A_FOLLOW: i8 = 23;
const A_BUNKER: i8 = 26;
const B_BUNKER: i8 = 22;
const V_MOVING: i8 = 1;
const V_STUCK: i8 = 2;
const V_OFFROAD: i8 = 3;
const V_ABANDONED: i8 = 4;

const B_NAMES: [&str; 25] = [
    "house",
    "apartment block",
    "farm",
    "cabin",
    "grocery store",
    "store",
    "pharmacy",
    "gun shop",
    "hospital",
    "clinic",
    "school",
    "church",
    "office",
    "factory",
    "food depot",
    "sheriff's office",
    "fire station",
    "gas station",
    "restaurant",
    "radio station",
    "motel",
    "nursing home",
    "bunker",
    "shed",
    "boat dock",
];

/// numpy's pairwise summation (`np.add.reduce` on a contiguous float64 array), so a mean comes
/// out to the same bits as `np.mean`.
pub(crate) fn pairwise_sum(a: &[f64]) -> f64 {
    let n = a.len();
    if n < 8 {
        let mut s = -0.0;
        for &x in a {
            s += x;
        }
        s
    } else if n <= 128 {
        let mut r = [a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7]];
        let mut i = 8;
        while i < n - (n % 8) {
            for k in 0..8 {
                r[k] += a[i + k];
            }
            i += 8;
        }
        let mut s = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
        while i < n {
            s += a[i];
            i += 1;
        }
        s
    } else {
        let mut n2 = n / 2;
        n2 -= n2 % 8;
        pairwise_sum(&a[..n2]) + pairwise_sum(&a[n2..])
    }
}

pub(crate) fn snd(r: &Run, kind: &str) -> i64 {
    r.snap.sim.SND.0.iter().find(|(k, _)| k == kind).map(|(_, v)| *v).unwrap_or(0)
}

/// numpy's `a[i] = v` for an index that may be -1 (the last element)
fn py_idx(i: i64, n: usize) -> usize {
    if i < 0 {
        (n as i64 + i) as usize
    } else {
        i as usize
    }
}

/// `World.building_label`: a named building's name, else "a house in Drane" or "a farm 4 km
/// south of Drane".
pub(crate) fn building_label(r: &Run, b: i64) -> String {
    let w = &r.snap.sim.world;
    if b < 0 {
        return "outdoors".into();
    }
    if let Some((_, n)) = w.b_names.0.iter().find(|(k, _)| *k == b) {
        return n.clone();
    }
    let t = w.b.r#type.data[b as usize] as usize;
    let name = B_NAMES[t];
    let art = if "aeiou".contains(&name[..1]) { "an" } else { "a" };
    let (x, y) = (w.b.x.data[b as usize], w.b.y.data[b as usize]);
    // World.nearest_town / describe_place: float32 coordinates against Python floats stay float32
    let mut best = 0usize;
    let mut bd = 1e18f64;
    for (k, tw) in w.towns.iter().enumerate() {
        let d = f64::from(tw.x as f32 - x).hypot(f64::from(tw.y as f32 - y)) - tw.r;
        if d < bd {
            best = k;
            bd = d;
        }
    }
    let town = &w.towns[best];
    let where_ = if bd.max(0.0) < 300.0 {
        town.name.clone()
    } else {
        let (dx, dy) = (f64::from(x - town.x as f32), f64::from(y - town.y as f32));
        let ang = dy.atan2(dx).to_degrees();
        let dirs = ["east", "northeast", "north", "northwest", "west", "southwest", "south", "southeast"];
        let dname = dirs[(((ang + 22.5).rem_euclid(360.0)) / 45.0).floor() as usize];
        let dist = dx.hypot(dy) / 1000.0;
        format!("{dist:.0} km {dname} of {}", town.name)
    };
    if t == 2 || where_.contains("km") {
        format!("{art} {name} {where_}")
    } else {
        format!("{art} {name} in {where_}")
    }
}

/// `World.describe_place(float(x), float(y))`: "Drane", or "14 km west of Drane" (float64).
pub(crate) fn describe_place(r: &Run, x: f64, y: f64) -> String {
    let w = &r.snap.sim.world;
    let mut best = 0usize;
    let mut bd = 1e18f64;
    for (k, tw) in w.towns.iter().enumerate() {
        let d = (tw.x - x).hypot(tw.y - y) - tw.r;
        if d < bd {
            best = k;
            bd = d;
        }
    }
    let town = &w.towns[best];
    if bd.max(0.0) < 300.0 {
        return town.name.clone();
    }
    let ang = (y - town.y).atan2(x - town.x).to_degrees();
    let dirs = ["east", "northeast", "north", "northwest", "west", "southwest", "south", "southeast"];
    let dname = dirs[(((ang + 22.5).rem_euclid(360.0)) / 45.0).floor() as usize];
    let dist = (x - town.x).hypot(y - town.y) / 1000.0;
    format!("{dist:.0} km {dname} of {}", town.name)
}

/// `Sim.is_night`
pub(crate) fn is_night(r: &Run) -> bool {
    let h = r.hour();
    h >= 19.0 || h < 6.5
}

pub(super) fn emit(r: &mut Run, g: &mut Generator) -> Result<()> {
    emit_engines(r)?;
    r.snap.sim.pending_lures.clear(); // the lures loop is a no-op in Python
    let night = is_night(r);
    let tick = r.snap.sim.tick;
    let nb = r.snap.sim.world.b.x.data.len();
    let n = r.snap.sim.H.n as usize;
    let inside: Vec<bool> = {
        let h = &r.snap.sim.H;
        (0..n).map(|i| h.alive.data[i] && h.mode.data[i] == M_INSIDE && h.b.data[i] >= 0).collect()
    };
    let mut cnt = vec![0i64; nb];
    let mut any_awake = false;
    for i in 0..n {
        if inside[i] && !r.snap.sim.H.asleep.data[i] {
            cnt[r.snap.sim.H.b.data[i] as usize] += 1;
            any_awake = true;
        }
    }
    if any_awake {
        let quiet = quiet_buildings(r, night)?;
        let ty = &r.snap.sim.world.b.r#type.data;
        let talk: Vec<usize> = (0..nb).filter(|&b| cnt[b] >= 2 && !quiet[b] && ty[b] != B_BUNKER).collect();
        if !talk.is_empty() {
            let (rr, loud) = r.cfg.pair("sound.talking")?;
            let sq: Vec<f64> = talk.iter().map(|&b| (cnt[b] as f64).sqrt()).collect();
            let range = rr + 4.0 * (pairwise_sum(&sq) / sq.len() as f64);
            let louds = sq.iter().map(|s| 0.7f64.min(loud * (1.0 + 0.12 * s)) as f32).collect();
            let wb = &r.snap.sim.world.b;
            let (xs, ys) = (talk.iter().map(|&b| wb.x.data[b]).collect(), talk.iter().map(|&b| wb.y.data[b]).collect());
            let kind = snd(r, "talking");
            let src = talk.iter().map(|&b| b as i32).collect();
            field::emit_many(&mut r.snap.sim.sound, xs, ys, range, Louds::Each(louds), kind, Some(src));
            for &b in &talk {
                r.snap.sim.b_noise_tick.data[b] = tick as i32;
            }
        }
        // lights at night
        if night {
            let draws = {
                let mut v = vec![0.0; nb];
                g.random_fill(&mut v);
                v
            };
            let sim = &r.snap.sim;
            let ty = &sim.world.b.r#type.data;
            let lb: Vec<usize> = (0..nb)
                .filter(|&b| {
                    cnt[b] >= 1
                        && !quiet[b]
                        && ty[b] != B_BUNKER
                        && (sim.util.b_power.data[b] || sim.b_gen_on.data[b] || draws[b] < 0.5)
                })
                .collect();
            if !lb.is_empty() {
                let (rr, loud) = r.cfg.pair("sound.house_light")?;
                let wb = &r.snap.sim.world.b;
                let (xs, ys) = (lb.iter().map(|&b| wb.x.data[b]).collect(), lb.iter().map(|&b| wb.y.data[b]).collect());
                let kind = snd(r, "house_light");
                let src = lb.iter().map(|&b| b as i32).collect();
                field::emit_many(&mut r.snap.sim.light, xs, ys, rr, Louds::One(loud as f32), kind, Some(src));
            }
        }
    }
    dogs(r, g, &inside)?;
    // the water plant's generator (Utilities.emit)
    {
        let u = &r.snap.sim.util;
        if u.plant_running && u.plant_on_gen {
            let b = u.plant as usize;
            let (rr, loud) = r.cfg.pair("sound.generator")?;
            let wb = &r.snap.sim.world.b;
            let (x, y) = (wb.x.data[b], wb.y.data[b]);
            let kind = snd(r, "generator");
            field::emit_many(
                &mut r.snap.sim.sound,
                vec![x],
                vec![y],
                rr,
                Louds::One(loud as f32),
                kind,
                Some(vec![b as i32]),
            );
        }
    }
    generators(r, night)
}

/// `Traffic.emit_engines`: running engines, one emitter per sound cell sized by how many, and air horns.
fn emit_engines(r: &mut Run) -> Result<()> {
    let sim = &mut r.snap.sim;
    let v = &mut sim.V;
    let nv = v.engine.data.len();
    let abandoned_running = (0..nv).any(|i| v.engine.data[i] && v.state.data[i] == V_ABANDONED);
    if sim.traffic.active.0.is_empty() && !abandoned_running {
        return Ok(());
    }
    // cars left running burn down their tanks and fall silent
    let burn = 1.0 * sim.dt_s / 3600.0;
    for i in 0..nv {
        if v.engine.data[i] && v.state.data[i] == V_ABANDONED {
            v.fuel.data[i] -= burn as f32;
            if v.fuel.data[i] <= 0.0 {
                v.engine.data[i] = false;
            }
        }
    }
    let on: Vec<usize> = (0..nv)
        .filter(|&i| v.engine.data[i] && matches!(v.state.data[i], V_MOVING | V_STUCK | V_OFFROAD | V_ABANDONED))
        .collect();
    if on.is_empty() {
        return Ok(());
    }
    let mut cells: Vec<usize> = on.iter().map(|&i| field::cell_of_f32(&sim.sound, v.x.data[i], v.y.data[i])).collect();
    cells.sort_unstable();
    let mut uc: Vec<(usize, i64)> = vec![];
    for c in cells {
        match uc.last_mut() {
            Some(l) if l.0 == c => l.1 += 1,
            _ => uc.push((c, 1)),
        }
    }
    let (nx, cell) = (sim.sound.nx as usize, sim.sound.cell as f64);
    let (rr, loud) = r.cfg.pair("sound.engine_idle")?;
    let xs = uc.iter().map(|&(c, _)| (((c % nx) as f64 + 0.5) * cell) as f32).collect();
    let ys = uc.iter().map(|&(c, _)| (((c / nx) as f64 + 0.5) * cell) as f32).collect();
    let louds = uc.iter().map(|&(_, k)| 1.0f64.min(loud * (1.0 + 0.15 * (k as f64).ln())) as f32).collect();
    let kind = snd(r, "engine_idle");
    field::emit_many(&mut r.snap.sim.sound, xs, ys, rr, Louds::Each(louds), kind, None);
    let v = &r.snap.sim.V;
    let horn: Vec<usize> = (0..v.n as usize).filter(|&i| v.horn.data[i]).collect();
    if !horn.is_empty() {
        let (rr, loud) = r.cfg.pair("sound.air_horn")?;
        let (xs, ys) = (horn.iter().map(|&i| v.x.data[i]).collect(), horn.iter().map(|&i| v.y.data[i]).collect());
        let kind = snd(r, "air_horn");
        field::emit_many(&mut r.snap.sim.sound, xs, ys, rr, Louds::One(loud as f32), kind, None);
    }
    Ok(())
}

/// `Sim._quiet_buildings`: hiding occupants, quiet groups' bases at night, and (when configured)
/// a house hushed with the dead at the door.
fn quiet_buildings(r: &Run, night: bool) -> Result<Vec<bool>> {
    let sim = &r.snap.sim;
    let h = &sim.H;
    let nb = sim.world.b.x.data.len();
    let mut q = vec![false; nb];
    for i in 0..h.n as usize {
        if h.alive.data[i] && h.mode.data[i] == M_INSIDE && matches!(h.action.data[i], A_HIDE | A_BUNKER | A_FREEZE) {
            q[py_idx(i64::from(h.b.data[i]), nb)] = true;
        }
    }
    if night {
        for (_, g) in &sim.social.groups.0 {
            if g.quiet && g.base_b >= 0 {
                q[g.base_b as usize] = true;
            }
        }
    }
    if r.cfg.b_or("humans.hush_under_siege", false)? {
        for i in 0..h.n as usize {
            if h.alive.data[i]
                && h.mode.data[i] == M_INSIDE
                && h.b.data[i] >= 0
                && !h.asleep.data[i]
                && h.knows_sound_rule.data[i]
            {
                let b = h.b.data[i] as usize;
                if sim.b_pressure.data[b] > 0 {
                    q[b] = true;
                }
            }
        }
    }
    Ok(q)
}

/// `Sim._people_index` + `people_in`: the living inside building b, by the per-tick index
/// (built and stored when missing, as Python does) plus the arrivals since it was built.
pub(crate) fn people_in(r: &mut Run, b: i64) -> Vec<i64> {
    let sim = &mut r.snap.sim;
    let nb = sim.world.b.x.data.len();
    if b < 0 || b as usize >= nb {
        return vec![];
    }
    if sim._pidx.is_none() {
        let h = &sim.H;
        let mut ids: Vec<i64> = (0..h.n as usize)
            .filter(|&i| h.alive.data[i] && h.mode.data[i] == M_INSIDE && h.b.data[i] >= 0)
            .map(|i| i as i64)
            .collect();
        ids.sort_by_key(|&i| h.b.data[i as usize]); // stable
        let mut offsets = vec![0i64; nb + 1];
        for &i in &ids {
            offsets[h.b.data[i as usize] as usize + 1] += 1;
        }
        for k in 0..nb {
            offsets[k + 1] += offsets[k];
        }
        let (li, lo) = (ids.len(), offsets.len());
        sim._pidx = Some((
            crate::state::codec::Nd { shape: [li], data: ids },
            crate::state::codec::Nd { shape: [lo], data: offsets },
        ));
        sim._recent.0.clear();
    }
    let (ids, offsets) = sim._pidx.as_ref().unwrap();
    let (lo, hi) = (offsets.data[b as usize] as usize, offsets.data[b as usize + 1] as usize);
    let mut cand: Vec<i64> = ids.data[lo..hi].to_vec();
    if let Some((_, rec)) = sim._recent.0.iter().find(|(k, _)| *k == b) {
        for &p in rec {
            if !cand.contains(&p) {
                cand.push(p);
            }
        }
    }
    let h = &sim.H;
    cand.into_iter()
        .filter(|&p| {
            let p = p as usize;
            h.alive.data[p] && i64::from(h.b.data[p]) == b && h.mode.data[p] == M_INSIDE
        })
        .collect()
}

/// `Sim._group_quiet_at`: someone here keeps a generator off.
fn group_quiet_at(r: &mut Run, b: i64) -> bool {
    for p in people_in(r, b) {
        let sim = &r.snap.sim;
        let p = p as usize;
        let gid = i64::from(sim.H.group.data[p]);
        if let Some((_, g)) = sim.social.groups.0.iter().find(|(k, _)| *k == gid) {
            if g.quiet && g.kind != "enclave" {
                return true;
            }
        }
        if sim.H.knows_sound_rule.data[p] && matches!(sim.H.action.data[p], A_HIDE | A_STAY) {
            return true;
        }
    }
    false
}

/// The buildings' generators run where the power is out, and light their floodlights at night.
fn generators(r: &mut Run, night: bool) -> Result<()> {
    let nb = r.snap.sim.world.b.x.data.len();
    let gens: Vec<usize> = {
        let sim = &r.snap.sim;
        let wb = &sim.world.b;
        (0..nb)
            .filter(|&b| wb.generator.data[b] > 0 && wb.gen_fuel.data[b] > 0.0 && !sim.util.b_power.data[b])
            .collect()
    };
    r.snap.sim.b_gen_on.data.iter_mut().for_each(|x| *x = false);
    if gens.is_empty() {
        return Ok(());
    }
    let mod_day = r.minute().rem_euclid(1440.0);
    let mut on = vec![];
    for b in gens {
        let run = if r.snap.sim.world.b.generator.data[b] == 2 {
            mod_day.rem_euclid(240.0) < 30.0
        } else {
            r.snap.sim.b_occ.data[b] > 0 && !group_quiet_at(r, b as i64)
        };
        if run {
            on.push(b);
        }
    }
    if on.is_empty() {
        return Ok(());
    }
    let dt = r.snap.sim.dt_min;
    let tick = r.snap.sim.tick;
    {
        let sim = &mut r.snap.sim;
        for &b in &on {
            sim.b_gen_on.data[b] = true;
            sim.world.b.gen_fuel.data[b] -= (dt / 60.0) as f32;
        }
    }
    let (rr, loud) = r.cfg.pair("sound.generator")?;
    let wb = &r.snap.sim.world.b;
    let src: Vec<i32> =
        on.iter().map(|&b| if wb.r#type.data[b] == B_BUNKER { wb.parent.data[b] } else { b as i32 }).collect();
    let (xs, ys) = (on.iter().map(|&b| wb.x.data[b]).collect(), on.iter().map(|&b| wb.y.data[b]).collect());
    let dry: Vec<usize> = on.iter().copied().filter(|&b| wb.gen_fuel.data[b] <= 0.0).collect();
    let fl: Vec<usize> = on.iter().copied().filter(|&b| wb.floodlight.data[b]).collect();
    let kind = snd(r, "generator");
    field::emit_many(&mut r.snap.sim.sound, xs, ys, rr, Louds::One(loud as f32), kind, Some(src.clone()));
    for &s in &src {
        r.snap.sim.b_noise_tick.data[py_idx(i64::from(s), nb)] = tick as i32;
    }
    for b in dry {
        let label = building_label(r, b as i64);
        r.log(
            Ev::new("generator_dry")
                .i("bld", b as i64)
                .s("note", &format!("the generator at {label} runs out of fuel")),
        );
    }
    if night && !fl.is_empty() {
        let (rr, loud) = r.cfg.pair("sound.floodlight")?;
        let wb = &r.snap.sim.world.b;
        let (xs, ys) = (fl.iter().map(|&b| wb.x.data[b]).collect(), fl.iter().map(|&b| wb.y.data[b]).collect());
        let kind = snd(r, "floodlight");
        let src = fl.iter().map(|&b| b as i32).collect();
        field::emit_many(&mut r.snap.sim.light, xs, ys, rr, Louds::One(loud as f32), kind, Some(src));
    }
    Ok(())
}

/// Dogs bark when the dead are close, unless someone keeps them quiet, and wake the people
/// inside when they first start.
fn dogs(r: &mut Run, g: &mut Generator, inside: &[bool]) -> Result<()> {
    let nb = r.snap.sim.world.b.x.data.len();
    let tick = r.snap.sim.tick;
    let d2: Vec<usize> = {
        let sim = &r.snap.sim;
        let wb = &sim.world.b;
        (0..nb)
            .filter(|&b| wb.dogs.data[b] > 0)
            .filter(|&b| super::z_near(sim).data[field::cell_of_f32(&sim.sound, wb.x.data[b], wb.y.data[b])] > 0.0)
            .collect()
    };
    if d2.is_empty() {
        return Ok(());
    }
    let n = r.snap.sim.H.n as usize;
    let mut qb = vec![false; nb];
    {
        let h = &r.snap.sim.H;
        for i in 0..n {
            if inside[i] && !h.asleep.data[i] && h.knows_sound_rule.data[i] && h.survival.data[i] >= 4.0 {
                qb[py_idx(i64::from(h.b.data[i]), nb)] = true;
            }
        }
    }
    let mut draws = vec![0.0; d2.len()];
    g.random_fill(&mut draws);
    let keep: Vec<usize> = d2.iter().zip(&draws).filter(|(&b, &x)| x < 0.5 && !qb[b]).map(|(&b, _)| b).collect();
    if !keep.is_empty() {
        let (rr, loud) = r.cfg.pair("sound.dog_bark")?;
        let wb = &r.snap.sim.world.b;
        let (xs, ys) = (keep.iter().map(|&b| wb.x.data[b]).collect(), keep.iter().map(|&b| wb.y.data[b]).collect());
        let kind = snd(r, "dog_bark");
        let src = keep.iter().map(|&b| b as i32).collect();
        field::emit_many(&mut r.snap.sim.sound, xs, ys, rr, Louds::One(loud as f32), kind, Some(src));
        for &b in &keep {
            r.snap.sim.b_noise_tick.data[b] = tick as i32;
        }
    }
    // the dog warns the people inside, when it first starts
    let fresh: Vec<usize> =
        d2.iter().copied().filter(|&b| tick - i64::from(r.snap.sim.b_dog_tick.data[b]) > 72).collect();
    for &b in &d2 {
        r.snap.sim.b_dog_tick.data[b] = tick as i32;
    }
    if fresh.is_empty() {
        return Ok(());
    }
    let mut fm = vec![false; nb];
    for &b in &fresh {
        fm[b] = true;
    }
    let warned: Vec<usize> = {
        let h = &r.snap.sim.H;
        (0..n).filter(|&i| inside[i] && fm[h.b.data[i].max(0) as usize]).collect()
    };
    let unaware: Vec<usize> = warned.iter().copied().filter(|&p| !r.snap.sim.H.aware.data[p]).collect();
    for &p in &warned {
        r.snap.sim.H.asleep.data[p] = false;
        r.snap.sim.H.decide_now.data[p] = true;
    }
    // every one of them hears the dog: each gets the direct warning once, even when an earlier
    // housemate's warning already banded the family together (Python skips them; see make_aware)
    r.joined_ix = Some(r.snap.sim.social.joined.as_ref().map(index_of).unwrap_or_default());
    for p in unaware {
        make_aware(r, p, "dog")?;
    }
    r.joined_ix = None;
    if warned.is_empty() {
        return Ok(());
    }
    // Python: `logged = self.__dict__.setdefault("b_dog_logged", {})` (the state gains it here)
    r.snap.sim.b_dog_logged.get_or_insert_with(|| Dict(vec![]));
    // the warned, by building, in one pass (warned is in id order, so each list is too)
    let mut by_b: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    for &p in &warned {
        by_b.entry(i64::from(r.snap.sim.H.b.data[p])).or_default().push(p);
    }
    let barked: HashSet<usize> = keep.iter().copied().collect();
    let tpd = r.snap.sim.ticks_per_day;
    let logged = r.snap.sim.b_dog_logged.as_mut().unwrap();
    let mut at = index_of(logged);
    let mut evs = vec![];
    for (b, people) in by_b {
        // the dog wakes them every time; the log says so once a week
        let last = at.get(&b).map_or(-1_000_000_000, |&k| logged.0[k].1);
        if tick - last < 7 * tpd {
            continue;
        }
        dict_set(logged, &mut at, b, tick);
        let mut ev = Ev::new("dog_warning").i("bld", b).i("n", people.len() as i64);
        if !barked.contains(&(b as usize)) {
            ev = ev.raw("quiet", "true".into());
        }
        let list = people.iter().take(8).map(|p| p.to_string()).collect::<Vec<_>>().join(",");
        evs.push(ev.raw("people", format!("[{list}]")));
    }
    for ev in evs {
        r.log(ev);
    }
    Ok(())
}

/// `Sim._make_aware`: someone learns, directly, that something is wrong (here: from the dog).
///
/// Intentional difference from Python (Preston's C2 review): Python returns at once for anyone
/// already aware, and `_family_group` marks the whole household aware when the first of them
/// learns. So when two housemates hear the same dog, only the first (by id) got the awareness
/// time, fear, the witness mark, knowledge and the event. Here a resident the family told this tick
/// ([`Run::told`]) still takes their own direct warning, once; the group is formed once and keeps
/// its leader and followers. Someone only told by the family keeps the awareness time of the
/// telling and no direct effects: the `group_formed` event is the record of how they learned.
/// The Python reference harness (tools/phase3/c1_python.py) applies the same rule.
pub(crate) fn make_aware(r: &mut Run, i: usize, how: &str) -> Result<()> {
    make_aware_src(r, i, Src::local(perceive::how_code(how)), None)
}

/// How someone learned, and what the message carried (C4a). Only an official channel (the
/// broadcast on a TV or radio, the phone alert) or someone who has heard the official word passes
/// on the evacuation order and the cordon: a dog, a noise or the sight of the dead tells you
/// something is wrong, not what the authorities said (C3 re-review; before C4a a global timer
/// gave everyone who became aware the evacuation order).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Src {
    pub how: i8,
    pub from: i64,
    pub evac: bool,
    pub cordon: bool,
}

impl Src {
    pub fn local(how: i8) -> Src {
        Src { how, from: -1, evac: false, cordon: false }
    }
}

/// The official word reaching `i` from `src`: each order they did not have yet (and that is in
/// force) is learned, with a receipt of how and from whom (`sim.evac_how`/`evac_from`,
/// `sim.cordon_how`/`cordon_from`). An order they already have keeps its first receipt. Returns
/// what was new.
///
/// The cordon from the official channel only while it is in force (`traffic.cordon`, after this
/// tick's world update). From a person (told, phone, family) it is what that person heard, and
/// can be stale: someone who heard of the cordon before it was lifted may still pass it on, and
/// the receipt says it came from them, not from the authorities.
pub(crate) fn learn_orders(r: &mut Run, i: usize, src: Src) -> (bool, bool) {
    let s = &mut r.snap.sim;
    let n = s.H.n as usize;
    let evac = src.evac && s.alert_tick >= 0 && !s.H.heard_evac.data[i];
    let in_force = if src.from < 0 { s.traffic.cordon } else { s.cordon_tick >= 0 && s.tick >= s.cordon_tick };
    let cordon = src.cordon && in_force && !s.cordon_heard.data[i];
    if evac {
        s.H.heard_evac.data[i] = true;
        s.evac_how.get_or_insert_with(|| Nd { shape: [n], data: vec![0; n] }).data[i] = src.how;
        s.evac_from.get_or_insert_with(|| Nd { shape: [n], data: vec![-1; n] }).data[i] = src.from as i32;
    }
    if cordon {
        s.cordon_heard.data[i] = true;
        s.cordon_how.get_or_insert_with(|| Nd { shape: [n], data: vec![0; n] }).data[i] = src.how;
        s.cordon_from.get_or_insert_with(|| Nd { shape: [n], data: vec![-1; n] }).data[i] = src.from as i32;
    }
    (evac, cordon)
}

/// [`make_aware`] with its source. `g`: the generator for the belief draw of a confirmed alert
/// (`Know.on_aware`); without one (the fields stage's dog) nobody learns by alert.
pub(crate) fn make_aware_src(r: &mut Run, i: usize, src: Src, g: Option<&mut crate::rng::Generator>) -> Result<()> {
    let tick = r.snap.sim.tick;
    let told_now = r.told.remove(&i) == Some(tick);
    {
        let sim = &mut r.snap.sim;
        if sim.H.aware.data[i] && !told_now {
            return Ok(());
        }
        let n = sim.H.n as usize;
        let how_v = sim.aware_how.get_or_insert_with(|| Nd { shape: [n], data: vec![0; n] });
        // a direct warning in the tick the family told them replaces the hearsay
        how_v.data[i] = src.how;
        let from_v = sim.aware_from.get_or_insert_with(|| Nd { shape: [n], data: vec![-1; n] });
        from_v.data[i] = src.from as i32;
        let h = &mut sim.H;
        h.aware.data[i] = true;
        h.aware_tick.data[i] = tick as i32;
        h.decide_now.data[i] = true;
        // `saw`: a first-hand witness (what the authorities' first reports count): seen, heard
        // or warned by the dog, as the engine has it; being told is not witnessing
        if perceive::firsthand(src.how) {
            sim.saw.data[i] = true;
        }
        h.fear.data[i] = h.fear.data[i].max(3.0);
        if h.action.data[i] == A_ROUTINE {
            h.action.data[i] = A_STAY;
        }
    }
    learn_orders(r, i, src);
    if r.cfg.b("know.enabled")? {
        // Know.on_aware: a confirmed alert (believed) says the sick are dangerous and a bite turns
        // you (2); anything else, only that something is wrong (1)
        let s = &r.snap.sim;
        let confirmed =
            s.alert_tick >= 0 && (s.tick - s.alert_tick) as f64 >= r.cfg.f("know.confirm_hours")? * 60.0 / s.dt_min;
        let mut lv = 1;
        if src.how == perceive::HOW_ALERT && confirmed {
            if let Some(g) = g {
                let bel = 0.35 + 0.6 * (1.0 - f64::from(s.H.independence.data[i]) / 10.0);
                if g.random() < bel {
                    lv = 2;
                }
            }
        }
        let k = &mut r.snap.sim.know;
        if k.level.data[i] < lv {
            if lv >= 2 {
                k.fight_only.data[i] = false;
            }
            k.level.data[i] = lv;
        }
    }
    let how = perceive::how_name(src.how);
    family_group(r, i, src);
    if r.cfg.s("run.log_decisions")? != "none" && how != "alert" {
        let b = r.snap.sim.H.b.data[i];
        let mut ev = Ev::new("aware").i("a", i as i64).s("how", how);
        if src.from >= 0 {
            ev = ev.i("from", src.from);
        }
        if b >= 0 {
            ev = ev.i("bld", i64::from(b));
        }
        r.log(ev);
    }
    Ok(())
}

/// `Sim._family_group`: family together in a building band together when one of them learns.
///
/// C4a: "family" is the typed ties (`sim.ties`: partners, parents and children, guardians and
/// wards, grandparents, siblings), not the address: unrelated housemates are not family. On a
/// start without ties (older or Python-made) kinship is unknown and the household stands in, as
/// in the engine. Only those who could hear it from them are told: awake, on the same floor; and in
/// their own home, everyone, woken if need be (nobody drives out of the county with one child and
/// rings the wife they left asleep upstairs from the road). Elsewhere a relative across the
/// building is not told by being family; already-aware kin there join the group. Those told learn
/// that something is wrong, and the official word only if the one telling them has it.
pub(crate) fn family_group(r: &mut Run, i: usize, src: Src) {
    let tick = r.snap.sim.tick;
    let kin = perceive::family_of(r, i);
    // relatives here who already gathered (they learned a few minutes earlier): the same family
    let gathered = {
        let h = &r.snap.sim.H;
        let groups = &r.snap.sim.social.groups.0;
        kin.iter().find_map(|&m| {
            let gid = i64::from(h.group.data[m]);
            if gid < 0 || !h.alive.data[m] || h.b.data[m] != h.b.data[i] || h.mode.data[m] != M_INSIDE {
                return None;
            }
            // (groups are kept in the order they formed)
            let k = groups.binary_search_by_key(&gid, |x| x.0).ok()?;
            (groups[k].1.kind == "family").then_some(k)
        })
    };
    let (here, leader, bi) = {
        let h = &r.snap.sim.H;
        if h.group.data[i] >= 0 || h.b.data[i] < 0 {
            return;
        }
        let bi = h.b.data[i];
        let fi = h.floor.data[i];
        let mut here: Vec<i64> = std::iter::once(i)
            .chain(kin.iter().copied())
            .filter(|&m| {
                h.alive.data[m]
                    && h.b.data[m] == bi
                    && h.mode.data[m] == M_INSIDE
                    && h.group.data[m] < 0
                    && (m == i
                        || h.aware.data[m]
                        || (!h.asleep.data[m] && h.floor.data[m] == fi)
                        || (h.home.data[i] == bi && h.home.data[m] == bi))
            })
            .map(|m| m as i64)
            .collect();
        here.sort_unstable();
        if here.len() < 2 && gathered.is_none() {
            return;
        }
        let adults: Vec<i64> = here.iter().copied().filter(|&m| !h.dependent.data[m as usize]).collect();
        if adults.is_empty() && gathered.is_none() {
            return;
        }
        let score = |m: i64| {
            let m = m as usize;
            // (their parents, however well the eldest would do it)
            (super::decide::comes_first(h, m), f64::from(h.leadership.data[m]) + 0.3 * f64::from(h.nerve.data[m]))
        };
        // max() keeps the first of equal keys
        let mut leader = adults.first().copied().unwrap_or(-1);
        for &m in adults.iter().skip(1) {
            if score(m) > score(leader) {
                leader = m;
            }
        }
        (here, leader, i64::from(bi))
    };
    let (evac, cordon) = {
        let s = &r.snap.sim;
        (s.H.heard_evac.data[i], s.cordon_heard.data[i])
    };
    let _ = src;
    for &m in &here {
        let m = m as usize;
        if !r.snap.sim.H.aware.data[m] {
            // told by the one who learned: aware from now, without the direct effects
            let s = &mut r.snap.sim;
            let n = s.H.n as usize;
            s.H.asleep.data[m] = false;
            s.H.aware.data[m] = true;
            s.H.aware_tick.data[m] = tick as i32;
            s.aware_how.get_or_insert_with(|| Nd { shape: [n], data: vec![0; n] }).data[m] = perceive::HOW_FAMILY;
            s.aware_from.get_or_insert_with(|| Nd { shape: [n], data: vec![-1; n] }).data[m] = i as i32;
            learn_orders(r, m, Src { how: perceive::HOW_FAMILY, from: i as i64, evac, cordon });
            r.told.insert(m, tick);
        }
    }
    // Social.new_group("family", leader, here, base_b) and join(..., log=False) for each; or into
    // the group their family has here already
    let (gid, leader, mut g) = match gathered {
        Some(k) => {
            let (gid, g) = &mut r.snap.sim.social.groups.0[k];
            (*gid, g.leader, std::mem::take(&mut g.members))
        }
        None => {
            let gid = r.snap.sim.social.next_gid;
            r.snap.sim.social.next_gid += 1;
            (gid, leader, vec![])
        }
    };
    let first = if gathered.is_none() { Some(leader) } else { None };
    let order: Vec<i64> = first.into_iter().chain(here.iter().copied().filter(|&m| m != leader)).collect();
    for &m in &order {
        g.push(m);
        r.snap.sim.H.group.data[m as usize] = gid as i32;
        let joined = r.snap.sim.social.joined.get_or_insert_with(|| Dict(vec![]));
        // inside a batch the index is kept in step; a lone call indexes the dict afresh
        let mut fresh;
        let ix = match r.joined_ix.as_mut() {
            Some(ix) => ix,
            None => {
                fresh = index_of(joined);
                &mut fresh
            }
        };
        dict_set(joined, ix, m, tick);
        if m != leader {
            r.snap.sim.H.action.data[m as usize] = A_FOLLOW;
        }
    }
    if let Some(k) = gathered {
        r.snap.sim.social.groups.0[k].1.members = g;
        for &m in &order {
            r.log(Ev::new("group_join").i("g", gid).i("a", m).i("leader", leader));
        }
        // (a parent who finds them takes over from the eldest)
        let h = &mut r.snap.sim.H;
        let first = |m: i64| super::decide::comes_first(h, m as usize);
        let grown = order.iter().copied().find(|&m| m != leader && first(m) == 2);
        if let Some(m) = grown.filter(|_| leader >= 0 && first(leader) < 2) {
            r.snap.sim.social.groups.0[k].1.leader = m;
            h.action.data[m as usize] = super::decide::A_STAY;
            h.action.data[leader as usize] = A_FOLLOW;
            r.log(Ev::new("new_leader").i("g", gid).i("a", m).i("old", leader).s("why", "grown"));
        }
        return;
    }
    let mut new = new_group(gid, "family", leader, bi, tick);
    let members = g.iter().map(|m| m.to_string()).collect::<Vec<_>>().join(",");
    new.members = g;
    r.snap.sim.social.groups.0.push((gid, new));
    r.log(
        Ev::new("group_formed")
            .i("g", gid)
            .s("kind", "family")
            .i("a", leader)
            .raw("members", format!("[{members}]"))
            .i("bld", bi),
    );
}

/// `social.Group(gid, kind, leader, [], base_b, created)` with the dataclass defaults.
pub(crate) fn new_group(gid: i64, kind: &str, leader: i64, base_b: i64, tick: i64) -> Group {
    const NEVER: i64 = -1_000_000_000;
    Group {
        gid,
        kind: kind.into(),
        leader,
        members: vec![],
        base_b,
        created: tick,
        gate_skill: 0.0,
        broadcast: false,
        quiet: false,
        no_engines: false,
        parent: -1,
        target_b: -1,
        raids: 0,
        name: String::new(),
        next_raid_tick: 0,
        raid_state: String::new(),
        party0: vec![],
        leader0: -1,
        raided: false,
        haul: 0.0,
        hens: 0,
        why_back: String::new(),
        turn_tick: -1,
        detours: 0,
        turned_away: Dict(vec![]),
        mission: "raid".into(),
        next_clear_tick: 0,
        kills0: 0,
        target_n: 0,
        clear_score: 0.0,
        ration: 1.0,
        eats_last: false,
        split_tick: NEVER,
        turn_out_tick: NEVER,
        style: String::new(),
        style_tick: NEVER,
        away_leader: -1,
        rival: -1,
        court_tick: 0,
        court_how: String::new(),
        challenge_tick: NEVER,
        shaken_until: -1,
        pending_split: None,
        seen_leader: -1,
        courted: None,
        court_logged: false,
        leader_out_since: -1,
        gate_tick: None,
        next_trade_tick: None,
    }
}
