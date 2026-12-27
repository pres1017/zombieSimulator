//! `zombiesim/body.py` (`Arms`, `Weapon`) and `zombiesim/combat.py` (`Target`, `strike`,
//! `put_down`): the dice of a shot or a blow against one of the dead. Every hit is settled the
//! same way: to hit (skill, light, nerve, range), where (the head pulls a practised hand), through
//! (d100 + penetration against the armor on that part), damage off that part. The dead go down
//! when the head is destroyed (or the torso, with `arms.torso_downs`); a destroyed leg or spine
//! leaves one crawling.
//!
//! Window fire (the ongoing stage), encounters and the watch (outcomes) use the same dice.

use crate::tick::hash::HashMap;

use serde_json::Value;

use super::cfg::CfgView;
use super::{Ev, Run};
use crate::error::Result;
use crate::rng::Generator;

pub(crate) const HEAD: usize = 0;
pub(crate) const TORSO: usize = 1;
pub(crate) const LARM: usize = 2;
pub(crate) const RARM: usize = 3;
pub(crate) const LLEG: usize = 4;
pub(crate) const RLEG: usize = 5;
const W_NECROTIC: i8 = 3;
const BRUTE: i8 = 1;

/// Gear bits and the parts each covers (`body.GEAR_PARTS`, in its order).
const GEAR_PARTS: [(i8, &[usize]); 4] = [(1, &[HEAD]), (2, &[HEAD]), (4, &[TORSO]), (8, &[TORSO, LARM, RARM])];

/// `body.Weapon`
#[derive(Debug, Clone)]
pub(crate) struct Weapon {
    pub name: String,
    pub gun: bool,
    pub dmg: f64,
    pub pen: f64,
    pub hit: f64,
    pub shots: i64,
    pub per_skill: f64,
    pub mag: i64,
    /// rounds lost thumbing in a fresh magazine
    pub reload: i64,
    pub cq: f64,
    pub knock: bool,
    pub spread: i64,
    pub blunt: bool,
    /// to-hit by band: close, medium, long, extreme
    pub rng: [f64; 4],
    pub max_m: f64,
    pub pen_falloff: f64,
}

impl Weapon {
    fn from(name: &str, v: Option<&Value>) -> Result<Weapon> {
        let empty = serde_json::Map::new();
        let d = v.and_then(Value::as_object).unwrap_or(&empty);
        let num = |k: &str, dflt: f64| -> Result<f64> {
            match d.get(k) {
                None | Some(Value::Null) => Ok(dflt),
                Some(x) => CfgView::num_of(x, k),
            }
        };
        let flag = |k: &str| d.get(k).and_then(Value::as_bool).unwrap_or(false);
        let gun = d.get("kind").and_then(Value::as_str).unwrap_or("melee") == "gun";
        let r = d.get("range").and_then(Value::as_object);
        let mut rng = [0.0; 4];
        for (k, band) in ["close", "medium", "long", "extreme"].iter().enumerate() {
            rng[k] = match r.and_then(|r| r.get(*band)) {
                Some(x) => CfgView::num_of(x, "range")?,
                None if k == 0 => 0.0,
                None => -100.0,
            };
        }
        // (Python's `int(d.get(k, 0) or 0)`: a missing or zero value is 0)
        Ok(Weapon {
            name: name.to_string(),
            gun,
            dmg: num("dmg", 2.0)?,
            pen: num("pen", 0.0)?,
            hit: num("hit", 0.0)?,
            shots: num("shots", 1.0)? as i64,
            per_skill: num("per_skill", 0.0)?,
            mag: num("mag", 0.0)? as i64,
            reload: num("reload", 1.0)? as i64,
            cq: num("cq", 0.0)?,
            knock: flag("knock"),
            spread: num("spread", 1.0)? as i64,
            blunt: flag("blunt"),
            rng,
            max_m: num("max_m", if gun { 60.0 } else { 2.0 })?,
            pen_falloff: num("pen_falloff", 0.0)?,
        })
    }
}

/// `body.Arms`: the weapon table and the dice, read from `arms`.
pub(crate) struct Arms {
    w: HashMap<String, Weapon>,
    bands: Vec<f64>,
    loc: [f64; 6],
    z_hp: [f64; 6],
    brute_hp: [f64; 6],
    h_hp: [f64; 6],
    z_armor: f64,
    brute_armor: f64,
    brute_armor_fresh: f64,
    gear: [f64; 4],
    hit_gun: (f64, f64),
    hit_melee: (f64, f64),
    aim_gun: (f64, f64),
    aim_melee: (f64, f64),
    aim_range: Vec<f64>,
    aim_night: f64,
    aim_pow: f64,
    aim_melee_pow: f64,
    pub nerves: bool,
    calm_fear: f64,
    hit_cut: f64,
    aim_cut: f64,
    nerve_w: f64,
    hard_threats: f64,
    hard_kills: f64,
    shield_max: f64,
    pub torso_downs: bool,
}

fn nums(c: &CfgView, path: &str, dflt: &[f64]) -> Result<Vec<f64>> {
    match c.get(path) {
        None | Some(Value::Null) => Ok(dflt.to_vec()),
        Some(Value::Array(a)) => a.iter().map(|x| CfgView::num_of(x, path)).collect(),
        Some(_) => crate::bail!("{path} is not a list"),
    }
}

fn pair(v: &[f64], path: &str) -> Result<(f64, f64)> {
    match v {
        [a, b, ..] => Ok((*a, *b)),
        _ => crate::bail!("{path} needs two numbers"),
    }
}

impl Arms {
    pub fn new(c: &CfgView) -> Result<Arms> {
        let mut w = HashMap::default();
        if let Some(Value::Object(ws)) = c.get("arms.weapons") {
            for (name, d) in ws {
                w.insert(name.clone(), Weapon::from(name, Some(d))?);
            }
        }
        if !w.contains_key("fists") {
            let d = serde_json::json!({"dmg": 2, "pen": 0, "blunt": true});
            w.insert("fists".into(), Weapon::from("fists", Some(&d))?);
        }
        let loc = nums(c, "arms.loc", &[0.08, 0.42, 0.125, 0.125, 0.125, 0.125])?;
        let z_hp = nums(c, "arms.zombie_hp", &[6.0, 30.0, 10.0, 10.0, 12.0, 12.0])?;
        let bh = nums(c, "arms.brute_hp", &[2.5, 2.2, 2.0])?;
        let h_hp = nums(c, "arms.human_hp", &[8.0, 25.0, 10.0, 10.0, 12.0, 12.0])?;
        if loc.len() != 6 || z_hp.len() != 6 || h_hp.len() != 6 || bh.len() < 3 {
            crate::bail!("arms.loc, arms.zombie_hp and arms.human_hp need six numbers, arms.brute_hp three");
        }
        let total: f64 = loc.iter().sum();
        let six = |v: &[f64]| [v[0], v[1], v[2], v[3], v[4], v[5]];
        let mut l = six(&loc);
        l.iter_mut().for_each(|x| *x /= total);
        let g = |k: &str, d: f64| c.f_opt(&format!("arms.gear.{k}"), d);
        let nv = |k: &str, d: f64| c.f_opt(&format!("arms.nerves.{k}"), d);
        Ok(Arms {
            w,
            bands: nums(c, "arms.bands", &[30.0, 100.0, 300.0])?,
            loc: l,
            z_hp: six(&z_hp),
            brute_hp: [bh[0], bh[1], bh[2], bh[2], bh[2], bh[2]],
            h_hp: six(&h_hp),
            z_armor: c.f_opt("arms.zombie_armor", 20.0)?,
            brute_armor: c.f_opt("arms.brute_armor", 105.0)?,
            brute_armor_fresh: c.f_opt("arms.brute_armor_fresh", 10.0)?,
            gear: [g("hardhat", 25.0)?, g("helmet", 40.0)?, g("vest", 45.0)?, g("jacket", 10.0)?],
            hit_gun: pair(&nums(c, "arms.hit_gun", &[30.0, 6.0])?, "arms.hit_gun")?,
            hit_melee: pair(&nums(c, "arms.hit_melee", &[35.0, 6.0])?, "arms.hit_melee")?,
            aim_gun: pair(&nums(c, "arms.aim_gun", &[0.05, 0.04])?, "arms.aim_gun")?,
            aim_melee: pair(&nums(c, "arms.aim_melee", &[0.10, 0.04])?, "arms.aim_melee")?,
            aim_range: nums(c, "arms.aim_range", &[1.0, 1.0, 1.0, 1.0])?,
            aim_night: c.f_opt("arms.aim_night", 1.0)?,
            aim_pow: c.f_opt("arms.aim_pow", 1.0)?,
            aim_melee_pow: c.f_opt("arms.aim_melee_pow", 1.0)?,
            nerves: c.b_opt("arms.nerves.enabled", false)?,
            calm_fear: nv("calm_fear", 3.0)?,
            hit_cut: nv("hit_cut", 0.6)?,
            aim_cut: nv("aim_cut", 0.8)?,
            nerve_w: nv("nerve_w", 0.5)?,
            hard_threats: nv("hardened_threats", 20.0)?,
            hard_kills: nv("hardened_kills", 30.0)?,
            shield_max: nv("shield_max", 0.85)?,
            torso_downs: c.b_opt("arms.torso_downs", true)?,
        })
    }

    /// `Arms.gun`: the gun in their hands (`H.gun`: 1 handgun, 2 rifle, 3 shotgun, 4 carbine).
    pub fn gun(&self, g: i8) -> Option<&Weapon> {
        let name = match g {
            1 => "handgun",
            2 => "rifle",
            3 => "shotgun",
            4 => "carbine",
            _ => return None,
        };
        self.w.get(name)
    }

    /// `Arms.melee`: what's in their hands up close (`H.melee_w`: 0 fists, 1 knife, 2 bat, 3 pipe,
    /// 4 axe, 5 machete), fists for anything unknown.
    pub fn melee(&self, m: i8) -> &Weapon {
        let name = match m {
            1 => "knife",
            2 => "bat",
            3 => "pipe",
            4 => "axe",
            5 => "machete",
            _ => "fists",
        };
        self.w.get(name).unwrap_or_else(|| &self.w["fists"])
    }

    pub fn band(&self, d: f64) -> usize {
        self.bands.iter().position(|&e| d <= e).unwrap_or(self.bands.len())
    }

    /// `Arms.to_hit`: the chance (0-1) a shot or a blow lands, before the light and their nerve.
    pub fn to_hit(&self, w: &Weapon, skill: f64, d: f64, close_quarters: bool) -> f64 {
        let (base, per) = if w.gun { self.hit_gun } else { self.hit_melee };
        let mut p = base + per * skill + w.hit;
        if w.gun {
            p += w.rng[self.band(d).min(3)];
            if close_quarters {
                p -= w.cq;
            }
        }
        p.clamp(0.0, 95.0) / 100.0
    }

    /// `Arms.aim`: how far toward the head a landed hit is pulled.
    pub fn aim(&self, w: &Weapon, skill: f64, knows: f64, d: f64, dark: bool) -> f64 {
        let (base, per) = if w.gun { self.aim_gun } else { self.aim_melee };
        let curve = |pow: f64| (base + per * 10.0 * (skill.max(0.0) / 10.0).powf(pow)) * knows;
        let mut a = if w.gun && self.aim_pow != 1.0 {
            curve(self.aim_pow).max(0.0)
        } else if !w.gun && self.aim_melee_pow != 1.0 {
            curve(self.aim_melee_pow).max(0.0)
        } else {
            ((base + per * skill) * knows).max(0.0)
        };
        if w.gun {
            a *= self.aim_range[self.band(d).min(self.aim_range.len() - 1)];
        }
        a * if dark { self.aim_night } else { 1.0 }
    }

    /// `Arms.steady`: what fear does to person `i`'s shooting, as (to-hit, head aim) multipliers.
    pub fn steady(&self, r: &Run, i: usize) -> (f64, f64) {
        let h = &r.snap.sim.H;
        let fear = f64::from(h.fear.data[i]);
        if fear <= self.calm_fear {
            return (1.0, 1.0);
        }
        let panic = ((fear - self.calm_fear) / (10.0 - self.calm_fear).max(0.1)).min(1.0);
        let hard = (f64::from(h.threats_survived.data[i]) / self.hard_threats.max(1.0))
            .max(f64::from(h.kills.data[i]) / self.hard_kills.max(1.0))
            .min(1.0);
        let steel = self.shield_max.min(self.nerve_w * f64::from(h.nerve.data[i]) / 10.0 + (1.0 - self.nerve_w) * hard);
        let shake = panic * (1.0 - steel);
        (1.0 - self.hit_cut * shake, 1.0 - self.aim_cut * shake)
    }

    /// `Arms.locate`: which part a landed hit finds, the usual spread shifted toward the head.
    pub fn locate(&self, g: &mut Generator, aim: f64) -> usize {
        let k = crate::init::py::py_round(aim.clamp(0.0, 0.8), 2);
        let head = (self.loc[0] + k).min(0.9);
        let rest: f64 = self.loc[1..].iter().sum();
        let mut c = [0.0; 6];
        c[0] = head;
        for j in 1..6 {
            c[j] = c[j - 1] + self.loc[j] * (1.0 - head) / rest;
        }
        c[5] = 1.0;
        let u = g.random();
        c.iter().position(|&x| u < x).unwrap_or(5)
    }

    /// `Arms.through`: d100 + penetration must beat the armor.
    pub fn through(g: &mut Generator, pen: f64, armor: f64) -> Result<bool> {
        Ok(g.integers(1, 101)? as f64 + pen > armor)
    }

    pub fn damage(g: &mut Generator, w: &Weapon) -> Result<f64> {
        Ok(w.dmg * g.uniform(0.75, 1.25)?)
    }

    pub fn pen_at(&self, w: &Weapon, d: f64) -> f64 {
        if w.pen_falloff <= 0.0 {
            return w.pen;
        }
        w.pen * (1.0 - w.pen_falloff * self.band(d) as f64).max(0.2)
    }

    fn z_armor_of(&self, r: &Run, z: usize, part: usize, brute: bool, tough: f64) -> f64 {
        let zz = &r.snap.sim.Z;
        let cond = f64::from(zz.cond.data[z]);
        let mut a = if brute {
            self.brute_armor + self.brute_armor_fresh * cond
        } else {
            self.z_armor * (0.25 + 0.75 * cond) * (0.7 + 0.3 * f64::from(zz.body.data[z]).min(1.3)) * tough
        };
        let gb = zz.gear.data[z];
        if gb != 0 {
            for (k, (flag, parts)) in GEAR_PARTS.iter().enumerate() {
                if gb & flag != 0 && parts.contains(&part) {
                    a += self.gear[k];
                }
            }
        }
        a
    }

    fn z_part_max(&self, r: &Run, z: usize, part: usize, brute: bool, tough: f64) -> f64 {
        let zz = &r.snap.sim.Z;
        let size = 0.6 + 0.4 * f64::from(zz.body.data[z]);
        let rot = 0.5 + 0.5 * f64::from(zz.cond.data[z]);
        let mut hp = self.z_hp[part] * size * rot * tough.max(0.1).powf(0.75);
        if brute {
            hp *= self.brute_hp[part];
        }
        hp
    }

    /// `Arms.h_armor_of`: what person `p` has on over `part`.
    pub fn h_armor_of(&self, r: &Run, p: usize, part: usize) -> f64 {
        let gb = r.snap.sim.H.gear.data[p];
        let mut a = 0.0;
        if gb != 0 {
            for (k, (flag, parts)) in GEAR_PARTS.iter().enumerate() {
                if gb & flag != 0 && parts.contains(&part) {
                    a += self.gear[k];
                }
            }
        }
        a
    }

    /// `Arms.h_part_max`: how much `part` of person `p` can take.
    pub fn h_part_max(&self, r: &Run, p: usize, part: usize) -> f64 {
        let h = &r.snap.sim.H;
        let mut size = 0.75 + 0.05 * f64::from(h.strength.data[p]);
        if h.age.data[p] < 14 {
            size *= 0.6;
        }
        self.h_hp[part] * size
    }
}

/// `body.Wounds.limbs_out`: (arms, legs) that are useless: shattered, gone black, or gone.
pub(crate) fn limbs_out(r: &Run, p: usize) -> (u32, u32) {
    let h = &r.snap.sim.H;
    let bad = |k: usize| h.part.data[p * 6 + k] >= 1.0 || h.pstage.data[p * 6 + k] >= W_NECROTIC;
    (u32::from(bad(LARM)) + u32::from(bad(RARM)), u32::from(bad(LLEG)) + u32::from(bad(RLEG)))
}

/// `combat.Target`: one of the dead's armor and what each part can take, worked out once.
pub(crate) struct Target {
    pub z: usize,
    pub brute: bool,
    armor: [f64; 6],
    cap: [f64; 6],
    out: [bool; 6],
}

impl Target {
    pub fn new(r: &Run, a: &Arms, z: usize, tough: f64) -> Target {
        let brute = r.snap.sim.Z.kind.data[z] == BRUTE;
        let mut t = Target { z, brute, armor: [0.0; 6], cap: [0.0; 6], out: [false; 6] };
        for k in 0..6 {
            t.armor[k] = a.z_armor_of(r, z, k, brute, tough);
            t.cap[k] = a.z_part_max(r, z, k, brute, tough);
            t.out[k] = f64::from(r.snap.sim.Z.dmg.data[z * 6 + k]) >= t.cap[k];
        }
        t
    }

    /// `Target.arms_gone`: how many of its arms are destroyed.
    pub fn arms_gone(&self) -> u32 {
        u32::from(self.out[LARM]) + u32::from(self.out[RARM])
    }
}

/// What a landed hit did: (down for good, staggered, crippled, got through).
pub(crate) struct Struck {
    pub down: bool,
    pub stag: bool,
    pub crip: bool,
    pub through: bool,
}

impl Struck {
    /// The same for whoever draws it.
    pub fn came(&self) -> super::blows::Came {
        use super::blows::Came;
        match () {
            _ if self.down => Came::Down,
            _ if self.crip => Came::Crippled,
            _ if self.stag => Came::Staggered,
            _ if self.through => Came::Hit,
            _ => Came::Stopped,
        }
    }
}

/// `combat.strike`: a hit has landed on `t`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn strike(
    r: &mut Run,
    g: &mut Generator,
    a: &Arms,
    t: &mut Target,
    w: &Weapon,
    aim: f64,
    pen: f64,
    dmg_mult: f64,
) -> Result<Struck> {
    let mut s = Struck { down: false, stag: false, crip: false, through: false };
    let z = t.z;
    for j in 0..w.spread.max(1) {
        let part = a.locate(g, if j == 0 { aim } else { 0.0 });
        if !Arms::through(g, pen, t.armor[part])? {
            // it doesn't get through: a round or a blunt blow still rocks an ordinary one back
            if (w.gun || w.blunt) && (!t.brute || w.knock) {
                s.stag = true;
            }
            continue;
        }
        s.through = true;
        let dmg = Arms::damage(g, w)? * dmg_mult * if j == 0 { 1.0 } else { 0.5 };
        let cell = &mut r.snap.sim.Z.dmg.data[z * 6 + part];
        *cell = (f64::from(*cell) + dmg) as f32;
        if !t.brute || w.knock {
            s.stag = true;
        }
        if !t.out[part] && f64::from(*cell) >= t.cap[part] {
            t.out[part] = true;
            if part == HEAD || (part == TORSO && a.torso_downs) {
                s.down = true;
            } else if part == TORSO || part == LLEG || part == RLEG {
                s.crip = true; // the spine or a leg gone: it drags itself on, still biting
            }
        }
    }
    Ok(s)
}

/// `combat.put_down`: the dead in `zs` are down for good: count them, and close a special's
/// story (`Specials.down`). `by`: who got rounds into each; `shooters`: how many fired.
pub(crate) fn put_down(r: &mut Run, zs: &[usize], by: &HashMap<usize, Vec<usize>>, shooters: usize, in_b: i32) {
    if zs.is_empty() {
        return;
    }
    for &z in zs {
        r.snap.sim.Z.alive.data[z] = false;
    }
    super::undead::counter_add(r, "zombies_destroyed", zs.len() as i64);
    for &z in zs {
        let rec = &mut r.snap.sim.specials.rec.0;
        let Some(k) = rec.iter().position(|(k, _)| *k == z as i64) else { continue };
        let (_, rc) = rec.remove(k);
        // (who, in the order they first hit it)
        let mut who: Vec<usize> = vec![];
        for &p in by.get(&z).map_or(&[][..], |v| &v[..]) {
            if !who.contains(&p) {
                who.push(p);
            }
        }
        let name = match rc.kind {
            1 => "brute",
            2 => "howler",
            3 => "lurker",
            4 => "runner",
            _ => "ordinary",
        };
        let tpd = r.snap.sim.ticks_per_day as f64;
        let days = crate::init::py::py_round((r.snap.sim.tick - rc.born) as f64 / tpd, 1);
        let mut ev = Ev::new("special_down").i("z", z as i64).s("kind", name);
        if let Some(&a) = who.first() {
            let list: Vec<String> = who.iter().take(8).map(|p| p.to_string()).collect();
            ev = ev.i("a", a as i64).raw("people", format!("[{}]", list.join(",")));
        }
        ev = ev.i("was", rc.person).i("kills", rc.kills).i("bitten", rc.bitten);
        if !rc.breaches.is_empty() {
            ev = ev.i("breaches", rc.breaches.len() as i64);
        }
        ev = ev.f("days", days);
        if shooters > 0 {
            ev = ev.i("shots", shooters as i64);
        }
        if in_b >= 0 {
            ev = ev.i("bld", i64::from(in_b));
        }
        r.log(ev);
    }
}
