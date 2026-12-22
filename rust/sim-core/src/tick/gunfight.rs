//! The living against the living (`zombiesim/gunfight.py`): a raid met at the door, a sentry and a
//! stranger, two people settling who leads.
//!
//! The same dice as a fight with the dead (`arms`), aimed at people: to hit (their skill, the
//! range, the light, shooting at a window), where it lands, whether what they wear stops it, and
//! the weapon's damage on that part. A skirmish closes from where it starts: apart, only guns
//! speak; up close everyone fights with what is in their hands. A side breaks when it has lost
//! half its people or its leader; anyone without much nerve who takes a hit runs.

use super::arms::{self, Weapon};
use super::decide;
use super::emit;
use super::encounter::{self, Ctx};
use super::outcome;
use super::Run;
use crate::error::Result;
use crate::rng::Generator;

pub(crate) const D_HUMAN: i8 = 8;
const HEAD: usize = 0;
const TORSO: usize = 1;

/// `gunfight._Fighter`: what's in their hands.
struct Fighter {
    i: usize,
    w: Weapon,
    skill: f64,
    shots: i64,
    mag: i64,
    reloading: i64,
    fired: bool,
    out: bool,
}

impl Fighter {
    fn new(r: &Run, c: &Ctx, i: usize) -> Fighter {
        let h = &r.snap.sim.H;
        let (w, skill) = match (h.ammo.data[i] > 0).then(|| c.a.gun(h.gun.data[i])).flatten() {
            Some(w) => (w.clone(), f64::from(h.firearm.data[i])),
            None => (c.a.melee(h.melee_w.data[i]).clone(), f64::from(h.melee.data[i])),
        };
        let shots = match (w.gun, w.per_skill > 0.0) {
            (true, true) => w.shots + (skill / w.per_skill).floor() as i64,
            (true, false) => w.shots,
            _ => 1,
        };
        let mag = if w.gun { magazine(&w).min(i64::from(h.ammo.data[i])) } else { 0 };
        Fighter { i, w, skill, shots, mag, reloading: 0, fired: false, out: false }
    }

    /// The gun is empty: what else is in their hands.
    fn pick(&mut self, r: &Run, c: &Ctx) {
        let f = Fighter::new(r, c, self.i);
        (self.w, self.skill, self.shots, self.mag) = (f.w, f.skill, f.shots, f.mag);
    }
}

fn magazine(w: &Weapon) -> i64 {
    if w.mag > 0 {
        w.mag
    } else {
        999
    }
}

/// `gunfight.exchange`: `a` gets `n` attacks at `v` (a fight already decided, played out on the
/// body). Returns `v`'s worst state: "", "hit", "maimed", "down" or "dead". Not `lethal`: it
/// marks them, it doesn't decide the fight.
#[allow(clippy::too_many_arguments)]
pub(crate) fn exchange(
    r: &mut Run,
    g: &mut Generator,
    c: &mut Ctx,
    a: usize,
    v: usize,
    n: usize,
    d: f64,
    lethal: bool,
) -> Result<&'static str> {
    let mut f = Fighter::new(r, c, a);
    let mut worst = "";
    for _ in 0..n {
        if !r.snap.sim.H.alive.data[v] {
            break;
        }
        if f.w.gun {
            if r.snap.sim.H.ammo.data[a] <= 0 {
                f.pick(r, c);
            } else {
                r.snap.sim.H.ammo.data[a] -= 1;
                encounter::fired(r, "people", 1);
            }
        }
        let st = attack(r, g, c, &f, v, d, 1.0, false, lethal)?;
        if st == "dead" {
            return Ok("dead");
        }
        if !st.is_empty() && worst.is_empty() {
            worst = st;
        }
    }
    Ok(worst)
}

/// `gunfight._attack`: one shot or blow from `f` at `v`; `cover`, what is left of the odds of
/// hitting someone behind a wall.
#[allow(clippy::too_many_arguments)]
fn attack(
    r: &mut Run,
    g: &mut Generator,
    c: &mut Ctx,
    f: &Fighter,
    v: usize,
    d: f64,
    cover: f64,
    indoors: bool,
    lethal: bool,
) -> Result<&'static str> {
    let w = &f.w;
    if !w.gun && d > 3.0 {
        return Ok("");
    }
    let mut p = c.a.to_hit(w, f.skill, d, indoors) * cover;
    if emit::is_night(r) && d > 20.0 {
        p *= 0.5;
    }
    let mut steady_aim = 1.0;
    if w.gun && c.a.nerves {
        let (hm, am) = c.a.steady(r, f.i);
        p *= hm;
        steady_aim = am;
    } else if r.snap.sim.H.fear.data[f.i] > 6.0 {
        p *= 0.8;
    }
    if g.random() >= p {
        return Ok("");
    }
    // people shoot center mass; only the very good aim higher
    let aim = if w.gun { ((f.skill - 7.0) * 0.04).max(0.0) * steady_aim } else { 0.05 };
    let part = c.a.locate(g, aim);
    if !arms::Arms::through(g, c.a.pen_at(w, d), c.a.h_armor_of(r, v, part))? {
        return Ok("hit"); // the vest stopped it: a cracked rib and a bruise
    }
    let mut dmg = arms::Arms::damage(g, w)?;
    if !lethal && (part == HEAD || part == TORSO) {
        let left = 0.9 - f64::from(r.snap.sim.H.part.data[v * 6 + part]);
        dmg = dmg.min((left * c.a.h_part_max(r, v, part)).max(0.0));
    }
    let st = outcome::strike_person(r, &c.a, v, part, dmg);
    if st == "dead" {
        outcome::kill(r, g, &mut c.w, v, D_HUMAN, -1)?;
    }
    Ok(if st.is_empty() { "hit" } else { st })
}

/// How a skirmish went.
#[derive(Debug, Default)]
pub(crate) struct Fight {
    pub dead: Vec<usize>,
    pub down: Vec<usize>,
    pub shots: i64,
    /// anyone fired (the shots carry)
    pub fired: bool,
    /// the side that broke: 0 those who came, 1 those inside
    pub broke: Option<usize>,
}

/// `gunfight.skirmish`: `sides.0` against `sides.1`, starting `d0` m apart (the first closing on
/// the second, who may be behind walls: `cover` is what those leave of the first side's odds).
/// `leader`: the first side's.
#[allow(clippy::too_many_arguments)]
pub(crate) fn skirmish(
    r: &mut Run,
    g: &mut Generator,
    c: &mut Ctx,
    sides: (&[usize], &[usize]),
    d0: f64,
    indoors: bool,
    cover: f64,
    leader: usize,
) -> Result<Fight> {
    let alive = |r: &Run, p: usize| r.snap.sim.H.alive.data[p];
    let mut f: Vec<(usize, Fighter)> = vec![];
    for (side, who) in [sides.0, sides.1].into_iter().enumerate() {
        for &i in who {
            if alive(r, i) {
                f.push((side, Fighter::new(r, c, i)));
            }
        }
    }
    let mut res = Fight::default();
    let close = r.cfg.f_opt("arms.close_m_per_round", 40.0)?;
    let mut d = d0;
    let standing =
        |r: &Run, f: &[(usize, Fighter)], side: usize| f.iter().any(|(s, x)| *s == side && !x.out && alive(r, x.i));
    for _ in 0..8 {
        let mut order: Vec<usize> = (0..f.len()).filter(|&k| !f[k].1.out && alive(r, f[k].1.i)).collect();
        g.shuffle(&mut order);
        for k in order {
            if f[k].1.out || !alive(r, f[k].1.i) {
                continue;
            }
            if f[k].1.w.gun && f[k].1.reloading > 0 {
                f[k].1.reloading -= 1;
                continue;
            }
            let (side, i) = (f[k].0, f[k].1.i);
            for _ in 0..f[k].1.shots {
                let foes: Vec<usize> =
                    (0..f.len()).filter(|&j| f[j].0 != side && !f[j].1.out && alive(r, f[j].1.i)).collect();
                if foes.is_empty() {
                    break;
                }
                if f[k].1.w.gun {
                    let ammo = i64::from(r.snap.sim.H.ammo.data[i]);
                    if ammo <= 0 {
                        f[k].1.pick(r, c);
                        break;
                    }
                    if f[k].1.mag <= 0 {
                        f[k].1.mag = magazine(&f[k].1.w).min(ammo);
                        f[k].1.reloading = (f[k].1.w.reload - 1).max(0);
                        break;
                    }
                    if d > f[k].1.w.max_m {
                        break; // nobody wastes a round on someone out of range
                    }
                    r.snap.sim.H.ammo.data[i] -= 1;
                    encounter::fired(r, "people", 1);
                    f[k].1.mag -= 1;
                    f[k].1.fired = true;
                    res.shots += 1;
                }
                let j = foes[g.integers(0, foes.len() as i64)? as usize];
                let v = f[j].1.i;
                let st = attack(r, g, c, &f[k].1, v, d, if side == 0 { cover } else { 1.0 }, indoors, true)?;
                match st {
                    "" => continue,
                    "dead" => {
                        f[j].1.out = true;
                        res.dead.push(v);
                    }
                    "down" => {
                        f[j].1.out = true;
                        res.down.push(v);
                    }
                    // the unsteady run when they are hit, and so does anyone maimed
                    _ => f[j].1.out = st == "maimed" || decide::nerve_eff(r, v) < 4.5,
                }
            }
        }
        for side in 0..2 {
            let of: Vec<&Fighter> = f.iter().filter(|x| x.0 == side).map(|x| &x.1).collect();
            let lost = of.iter().filter(|x| x.out || !alive(r, x.i)).count();
            let lead_down = side == 0 && of.iter().any(|x| x.i == leader && (x.out || !alive(r, x.i)));
            if !of.is_empty() && (lost * 2 >= of.len() || lead_down) && g.random() < 0.7 {
                res.broke = Some(side);
                break;
            }
        }
        if res.broke.is_some() || !standing(r, &f, 0) || !standing(r, &f, 1) {
            break;
        }
        d = (d - close).max(2.0);
        if d < 15.0 {
            d = 2.0; // through the door, hand to hand
        }
    }
    if res.broke.is_none() {
        res.broke = (0..2).find(|&side| !standing(r, &f, side));
    }
    res.fired = f.iter().any(|x| x.1.fired);
    Ok(res)
}
