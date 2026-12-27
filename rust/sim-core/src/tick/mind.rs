//! What the undead make of what they hear and see (Phase 3G): which noise one turns to and how soon,
//! whom it goes for, how long it keeps after somebody it has lost, and what it does where a noise was.
//!
//! One rule for whom: the nearest of the living it notices, bitten or not, until they die or rise. It
//! keeps to that one until another is clearly nearer. Whoever gets away is followed to where they were
//! last seen and a little further that way; there it looks about, and only then stands idle.
//!
//! One rule for noises: a sudden one (a shot, a scream, a door giving way) is weighed by how loud and how
//! near it is against what the undead is about; a steady one has to outdo that. What it has already
//! been to does not hold it. Each takes a moment of its own to set off, longer from farther away, and those
//! near a shot turn in the very tick it is fired in ([`startle`]).
//!
//! State: `sim.z_off`, `z_seen` and `z_hunt`, for each of the undead (made the first tick there are any).

use super::emit;
use super::encounter::ZIndex;
use super::field;
use super::undead::{self, ZCfg, Z_DRIFT, Z_IDLE, Z_INSIDE, Z_PRESS, Z_PURSUE, Z_SEEK};
use super::Run;
use crate::error::Result;
use crate::rng::Generator;
use crate::state::codec::Nd;
use crate::tick::hash::HashSet;

/// Noises that make one look up, whatever hums in the background.
const SUDDEN: [&str; 7] = ["gunshot", "scream", "shout", "breach", "howl", "tin_cans", "air_horn"];
/// A noise of the same kind from no farther off than this, m, within so many ticks, is still the same one.
const SAME_M: f32 = 40.0;
const SAME_FOR: i32 = 72;
/// The same for a steady noise (engines standing on a street are heard as one from the middle of each 100 m).
const SAME_STEADY_M: f32 = 150.0;
/// At this distance, m, a noise or a place pulls half as much as beside it.
const HALF_M: f32 = 100.0;
/// In so many ticks what it heard loses half of its pull against something new.
const FADES: f32 = 6.0;
/// What one that has nothing to do still gives for the last thing it heard, against something new.
const SPENT: f32 = 0.3;
/// No nearer than this, m, to somebody who keeps on making noise does it stand and wait.
const STANDS_OFF: f32 = 12.0;
/// One this near to whom it is after, m, has found them.
const AT_THEM: f32 = 5.0;
/// How far those can stand who turn within the tick of a noise, m. (Farther off the next tick brings it.)
const AT_ONCE: f64 = 300.0;
/// s into the tick at which its shots are taken to fall.
const FALLS_AT: f64 = 100.0;
/// Another is clearly nearer at this share of the distance.
pub(super) const NEARER: f64 = 2.0 / 3.0;
/// How much further one goes the way somebody was seen to go, m.
const FURTHER: f32 = 40.0;
/// Undead who come out of a house after those who fled it, m at most.
const OUT_AFTER: f32 = 60.0;

/// A noise as it reaches one of the undead.
#[derive(Clone, Copy)]
pub(super) struct Noise {
    pub loud: f32,
    pub x: f32,
    pub y: f32,
    pub b: i32,
    pub kind: i16,
}

/// Makes the state if it is not there yet. (Those already after somebody, in an older save, stay so.)
pub(super) fn ensure(r: &mut Run) {
    let s = &mut r.snap.sim;
    if s.z_seen.is_some() {
        return;
    }
    let n = s.Z.cap as usize;
    let nd = |data: Vec<i32>| Some(Nd { shape: [n], data });
    let last = s.tick as i32 - 1;
    s.z_seen = nd(s.Z.state.data.iter().map(|&st| if st == Z_PURSUE { last } else { -1 }).collect());
    s.z_off = nd(vec![0; n]);
    s.z_hunt = nd(vec![0; n]);
}

/// The second, counted from the start of the run, at which this tick begins.
pub(super) fn now_s(r: &Run) -> f64 {
    r.snap.sim.tick as f64 * r.snap.sim.dt_s
}

pub(super) fn off(r: &Run, z: usize) -> f64 {
    r.snap.sim.z_off.as_ref().map_or(0.0, |v| f64::from(v.data[z]))
}

/// Whether it looks about where it lost somebody or where a noise was (up to its last step there).
pub(super) fn looks_about(r: &Run, z: usize) -> bool {
    r.snap.sim.z_hunt.as_ref().is_some_and(|v| v.data[z] != 0)
}

/// The numbers of the sudden noises.
pub(super) fn sudden(r: &Run) -> Vec<i16> {
    let known = &r.snap.sim.SND.0;
    SUDDEN.iter().filter_map(|n| known.iter().find(|(k, _)| k == n)).map(|(_, v)| *v as i16).collect()
}

/// How much something so loud and so far off counts.
fn pull(loud: f32, far: f32) -> f32 {
    loud / (1.0 + far / HALF_M)
}

/// Whether it goes to a noise, given what it is about.
pub(super) fn heeds(r: &Run, g: &mut Generator, sudden: &[i16], z: usize, n: &Noise) -> bool {
    let s = &r.snap.sim;
    let (zz, tick) = (&s.Z, s.tick as i32);
    let (x, y, st, was) = (zz.x.data[z], zz.y.data[z], zz.state.data[z], zz.interest.data[z]);
    let far = (n.x - x).hypot(n.y - y);
    let sharp = sudden.contains(&n.kind);
    // (one that looks about has nothing before it either)
    let idle = st == Z_IDLE || st == Z_DRIFT || looks_about(r, z);
    if st == Z_PURSUE {
        // (somebody before it holds it, but for a shot much nearer than they are)
        let them = (zz.tx.data[z] - x).hypot(zz.ty.data[z] - y);
        return sharp && far < 0.5 * them && {
            let (new, old) = (pull(n.loud, far), pull(1.0, them));
            g.random() < f64::from(new / (new + old))
        };
    }
    let ago = tick.wrapping_sub(zz.lure_t.data[z]);
    let same = zz.lure_k.data[z] == n.kind
        && (0..SAME_FOR).contains(&ago)
        && (zz.lure_x.data[z] - n.x).hypot(zz.lure_y.data[z] - n.y) < if sharp { SAME_M } else { SAME_STEADY_M };
    if same {
        // (a car left running holds nobody who has been to it: there is nothing to be had there)
        return if idle { sharp && far > STANDS_OFF } else { n.loud > was * 1.05 };
    }
    let to = if idle {
        (zz.lure_x.data[z] - x).hypot(zz.lure_y.data[z] - y)
    } else {
        (zz.tx.data[z] - x).hypot(zz.ty.data[z] - y)
    };
    let fades = if st == Z_PRESS { 1.0 } else { 0.5f32.powf(ago.clamp(0, 1000) as f32 / FADES) };
    let (new, old) = (pull(n.loud, far), pull(was, to) * fades * if idle { SPENT } else { 1.0 });
    if sharp && !idle {
        g.random() < f64::from(new / (new + old))
    } else {
        new > 1.05 * old
    }
}

/// Sends it to a noise it heard at second `at`: roughly there, and not at once.
pub(super) fn go_to(r: &mut Run, g: &mut Generator, sudden: &[i16], z: usize, n: &Noise, at: f64) -> Result<()> {
    let s = &r.snap.sim;
    let far = f64::from((n.x - s.Z.x.data[z]).hypot(n.y - s.Z.y.data[z]));
    let mean = if sudden.contains(&n.kind) { 6.0 + 0.12 * far } else { 45.0 };
    let wait = far / 340.0 + (-(1.0 - g.random()).ln() * mean).min(240.0);
    let (ex, ey) = (g.normal(0.0, (3.0 + 0.15 * far).min(22.0))?, g.normal(0.0, (3.0 + 0.15 * far).min(22.0))?);
    let tick = s.tick as i32;
    // (one already on its way to the same place just goes on)
    let goes = s.Z.state.data[z] == Z_SEEK && off(r, z) <= at;
    let s = &mut r.snap.sim;
    s.Z.fed_t.data[z] = tick;
    s.Z.tx.data[z] = n.x + ex as f32;
    s.Z.ty.data[z] = n.y + ey as f32;
    s.Z.tb.data[z] = n.b;
    s.Z.th.data[z] = -1;
    s.Z.interest.data[z] = n.loud;
    s.Z.state.data[z] = Z_SEEK;
    s.Z.lure_k.data[z] = n.kind;
    s.Z.lure_x.data[z] = n.x;
    s.Z.lure_y.data[z] = n.y;
    s.Z.lure_t.data[z] = tick;
    s.Z.lure_b.data[z] = n.b;
    if let (false, Some(v)) = (goes, &mut s.z_off) {
        v.data[z] = (at + wait).ceil() as i32;
    }
    if let Some(v) = &mut s.z_hunt {
        v.data[z] = 0;
    }
    Ok(())
}

/// It has somebody before it: `p`.
pub(super) fn after(r: &mut Run, z: usize, p: usize) {
    let s = &mut r.snap.sim;
    let tick = s.tick as i32;
    s.Z.th.data[z] = p as i32;
    s.Z.fed_t.data[z] = tick;
    s.Z.tx.data[z] = s.H.x.data[p];
    s.Z.ty.data[z] = s.H.y.data[p];
    if let (Some(seen), Some(hunt), Some(off)) = (&mut s.z_seen, &mut s.z_hunt, &mut s.z_off) {
        (seen.data[z], hunt.data[z], off.data[z]) = (tick, 0, 0);
    }
}

/// Whether one after `cur` turns to somebody else it sees `d` m away.
pub(super) fn turns_to(r: &Run, z: usize, d: f64, reach: f64) -> bool {
    let s = &r.snap.sim;
    let cur = s.Z.th.data[z];
    if s.Z.state.data[z] != Z_PURSUE || cur < 0 {
        return true;
    }
    let p = cur as usize;
    let there = s.H.alive.data[p] && s.H.b.data[p] < 0 && in_view(r, z, p);
    let far = f64::from((s.H.x.data[p] - s.Z.x.data[z]).hypot(s.H.y.data[p] - s.Z.y.data[z]));
    !there || far >= reach || d < NEARER * far
}

/// Whether no wall stands between one of the undead and `p` (the house either of them is at does not count).
fn in_view(r: &Run, z: usize, p: usize) -> bool {
    let (zz, h) = (&r.snap.sim.Z, &r.snap.sim.H);
    !hidden(r, zz.x.data[z], zz.y.data[z], h.x.data[p], h.y.data[p])
}

/// Those after somebody, before they hear or see anything else this tick: still have them before them
/// (within `reach` m outdoors, and no house between), or saw them go in somewhere, or have lost them.
/// Where somebody is whom it can't see any more, it does not know.
pub(super) fn keep_after(r: &mut Run, pu: &[usize], reach: f32) {
    let tick = r.snap.sim.tick as i32;
    for &z in pu {
        let h = r.snap.sim.Z.th.data[z];
        let seen = h >= 0 && in_view(r, z, h as usize);
        let s = &mut r.snap.sim;
        let p = h.max(0) as usize;
        let lives = h >= 0 && s.H.alive.data[p];
        let (zx, zy, hx, hy) = (s.Z.x.data[z], s.Z.y.data[z], s.H.x.data[p], s.H.y.data[p]);
        let near = lives && seen && (hx - zx).hypot(hy - zy) < reach;
        if near && s.H.b.data[p] < 0 && (s.H.mode.data[p] == 1 || s.H.mode.data[p] == 2) {
            after(r, z, p);
            continue;
        }
        s.Z.state.data[z] = Z_SEEK;
        s.Z.th.data[z] = -1;
        if near && s.H.b.data[p] >= 0 {
            // it saw which door
            let b = s.H.b.data[p];
            s.Z.tb.data[z] = b;
            s.Z.tx.data[z] = s.world.b.x.data[b as usize];
            s.Z.ty.data[z] = s.world.b.y.data[b as usize];
            s.Z.interest.data[z] = 0.6;
            continue;
        }
        // lost: to where it saw them last, and some way on
        s.Z.tb.data[z] = -1;
        s.Z.interest.data[z] = 0.3;
        s.Z.lure_k.data[z] = -1;
        let (dx, dy) = (s.Z.tx.data[z] - zx, s.Z.ty.data[z] - zy);
        let d = dx.hypot(dy);
        // (if it stands there already, the way it came)
        let (ux, uy) = if d > 1.0 { (dx / d, dy / d) } else { (s.Z.hx.data[z], s.Z.hy.data[z]) };
        s.Z.tx.data[z] += ux * FURTHER;
        s.Z.ty.data[z] += uy * FURTHER;
        if let Some(v) = &mut s.z_hunt {
            v.data[z] = tick + 3 + (z % 4) as i32;
        }
    }
}

/// It has come to where it was going in the open and nobody is there. Whether it looks about, and then
/// where: a few steps off, after a while. Otherwise it stands idle.
pub(super) fn arrives(r: &mut Run, g: &mut Generator, z: usize) -> Result<bool> {
    let (tick, end) = (r.snap.sim.tick as i32, now_s(r) + r.snap.sim.dt_s);
    let s = &mut r.snap.sim;
    let Some(hunt) = &mut s.z_hunt else { return Ok(false) };
    if hunt.data[z] == 0 && s.Z.lure_k.data[z] >= 0 {
        hunt.data[z] = tick + 2 + (z % 3) as i32;
    }
    if hunt.data[z] <= tick {
        hunt.data[z] = 0;
        s.Z.interest.data[z] *= 0.5;
        return Ok(false);
    }
    let (a, d) = (g.uniform(0.0, std::f64::consts::TAU)?, g.uniform(8.0, 30.0)?);
    let wait = -(1.0 - g.random()).ln() * 60.0;
    s.Z.tx.data[z] = s.Z.x.data[z] + (a.cos() * d) as f32;
    s.Z.ty.data[z] = s.Z.y.data[z] + (a.sin() * d) as f32;
    if let Some(v) = &mut s.z_off {
        v.data[z] = (end + wait.min(180.0)) as i32;
    }
    Ok(true)
}

/// One of the undead left in a house that has just emptied: whoever fled it, if it can still go after them.
pub(super) fn fled(r: &Run, z: usize) -> Option<usize> {
    let s = &r.snap.sim;
    let seen = s.z_seen.as_ref()?.data[z];
    let p = usize::try_from(s.Z.th.data[z]).ok()?;
    let near = (s.H.x.data[p] - s.Z.x.data[z]).hypot(s.H.y.data[p] - s.Z.y.data[z]) < OUT_AFTER;
    let out = s.H.alive.data[p] && s.H.b.data[p] < 0 && s.H.mode.data[p] == 1;
    (seen >= 0 && s.tick as i32 - seen <= 2 && out && near && in_view(r, z, p)).then_some(p)
}

/// What one of the undead made of a noise of the tick, for whoever draws it: the one noise it goes after, of all
/// that it heard. Not state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Heard {
    pub z: u32,
    /// The share of the tick gone by when it sets off.
    pub after: f32,
    /// Where that noise was made, and what it is (a number of `SND`).
    pub x: f32,
    pub y: f32,
    pub kind: i16,
    pub gun: bool,
    /// Who made it, or -1.
    pub by: i32,
}

/// The noises of the tick's fights, for the undead near them: those that turn do so now, and have what is
/// left of the tick to get there. Only looks around where something was heard.
pub(super) fn startle(r: &mut Run, g: &mut Generator, c: &ZCfg) -> Result<()> {
    r.startled.clear();
    r.turned.clear();
    if r.snap.sim.z_off.is_none() {
        return Ok(());
    }
    let (tick, sharp) = (r.snap.sim.tick, sudden(r));
    // (one from each place is enough)
    let mut all: Vec<(Noise, f64, i64)> = vec![];
    let now: Vec<_> = r.snap.sim.noises.iter().rev().take_while(|n| n.0 == tick).copied().collect();
    for &(_, x, y, kind, by, b) in now.iter().rev().filter(|n| sharp.contains(&(n.3 as i16))) {
        let near = |n: &Noise| i64::from(n.kind) == kind && (f64::from(n.x) - x).hypot(f64::from(n.y) - y) < 10.0;
        if all.iter().any(|(n, ..)| near(n)) {
            continue;
        }
        let name = r.snap.sim.SND.0.iter().find(|(_, v)| *v == kind).map(|(n, _)| n.clone()).unwrap_or_default();
        let (reach, loud) = r.cfg.pair(&format!("sound.{name}"))?;
        all.push((Noise { loud: loud as f32, x: x as f32, y: y as f32, b: b as i32, kind: kind as i16 }, reach, by));
    }
    if all.is_empty() {
        return Ok(());
    }
    let falloff = r.snap.sim.sound.falloff;
    let mut best: std::collections::BTreeMap<usize, (f32, Noise, i64)> = std::collections::BTreeMap::new();
    let index = ZIndex::new(r);
    for (n, reach, by) in &all {
        for z in index.within(r, f64::from(n.x), f64::from(n.y), reach.min(AT_ONCE)) {
            let zz = &r.snap.sim.Z;
            let far = (n.x - zz.x.data[z]).hypot(n.y - zz.y.data[z]);
            let loud = n.loud * (1.0 - f64::from(far) / reach).max(0.0).powf(falloff) as f32;
            let most = if zz.kind.data[z] == undead::LURKER { 4.0 } else { 1.0 } * c.hear as f32;
            let p = pull(loud, far);
            if loud > most && best.get(&z).is_none_or(|b| p > b.0) {
                best.insert(z, (p, Noise { loud, ..*n }, *by));
            }
        }
    }
    let (start, dt) = (now_s(r), r.snap.sim.dt_s);
    let mut set_off = vec![];
    let shot = emit::snd(r, "gunshot");
    for (z, (_, n, by)) in best {
        let still = !r.moved.contains(&z);
        if !heeds(r, g, &sharp, z, &n) {
            continue;
        }
        go_to(r, g, &sharp, z, &n, start + FALLS_AT)?;
        // (one that was on its way already turns as it hears it)
        let after = ((off(r, z).max(start + FALLS_AT) - start) / dt).min(1.0) as f32;
        let gun = i64::from(n.kind) == shot;
        let heard = Heard { z: z as u32, after, x: n.x, y: n.y, kind: n.kind, gun, by: by as i32 };
        if still && off(r, z) < start + dt {
            set_off.push(z);
            r.startled.push(heard);
        } else {
            r.turned.push(heard);
        }
    }
    undead::walk_on(r, c, g, &set_off, start + FALLS_AT)
}

/// Whether the walls between two places outdoors hide one from the other.
pub(super) fn hidden(r: &Run, x0: f32, y0: f32, x1: f32, y1: f32) -> bool {
    super::walls::between(r, [f64::from(x0), f64::from(y0)], [f64::from(x1), f64::from(y1)])
}

/// How far one after somebody still has them before it, m. (More than it sees: it has been close behind them
/// all along, and a tick is five minutes.)
pub(super) fn keeps_track(r: &Run, c: &ZCfg) -> f64 {
    if emit::is_night(r) {
        5.0 * c.sight_night
    } else {
        3.0 * c.sight_day
    }
}

/// The noise in a cell of the sound or light field.
pub(super) fn in_field(f: &crate::state::generated::Field, x: f32, y: f32) -> Noise {
    let c = field::cell_of_f32(f, x, y);
    Noise { loud: f.level.data[c], x: f.sx.data[c], y: f.sy.data[c], b: f.sb.data[c], kind: f.kind.data[c] }
}

/// Who has been found where they are: on the same floor as one of the undead that got at somebody there just now,
/// or outdoors with one right at them.
#[derive(Default)]
pub(super) struct Found {
    floors: HashSet<(i32, i8)>,
    outdoors: HashSet<usize>,
}

impl Found {
    pub(super) fn new(r: &Run) -> Self {
        let (zz, h, tick) = (&r.snap.sim.Z, &r.snap.sim.H, r.snap.sim.tick as i32);
        let mut to = Found::default();
        for z in (0..zz.n as usize).filter(|&z| zz.alive.data[z] && zz.fed_t.data[z] >= tick - 1) {
            let Some(p) = usize::try_from(zz.th.data[z]).ok().filter(|&p| h.alive.data[p]) else { continue };
            let (b, floor) = (zz.b.data[z], zz.floor.data[z]);
            if b >= 0 && zz.state.data[z] == Z_INSIDE && h.b.data[p] == b && h.floor.data[p] == floor {
                to.floors.insert((b, floor));
            } else if b < 0 && h.b.data[p] < 0 && zz.state.data[z] == Z_PURSUE {
                let far = (h.x.data[p] - zz.x.data[z]).hypot(h.y.data[p] - zz.y.data[z]);
                if far <= AT_THEM {
                    to.outdoors.insert(p);
                }
            }
        }
        to
    }

    pub(super) fn has(&self, h: &crate::state::generated::Humans, i: usize) -> bool {
        match h.b.data[i] {
            b if b >= 0 => self.floors.contains(&(b, h.floor.data[i])),
            _ => self.outdoors.contains(&i),
        }
    }
}
