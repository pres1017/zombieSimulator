//! Rooms inside buildings, and who is in which (zombiesim/rooms.py): the last thing in a tick.
//!
//! A building's floors are the ground everything else in the simulation stands on; this gives each
//! floor its rooms (a house has a living room, a kitchen, bedrooms and a bathroom) and puts the
//! living and the dead in them by what they are doing. Nothing here changes what happens: no dice
//! are thrown (choices are hashed from who and where) and nothing else reads the rooms, except the
//! events that say where in the building it was.
//!
//! A layout follows from the building's type, floors, capacity and how many live there, so it is
//! kept once per kind of building rather than in the save.

use crate::tick::hash::HashMap;
use std::sync::Arc;

use super::decide::A_ISOLATE;
use super::encounter::M_INSIDE;
use super::undead::Z_CONTAINED;
use super::Run;
use crate::error::Result;
use crate::init::py::py_round;
use crate::state::codec::Nd;
use crate::state::generated::Sim;

/// What a room is for.
/// the way in and through: the dead come in here
pub const HUB: u8 = 1;
/// a door that locks
pub const LOCK: u8 = 2;
/// somewhere to lie down
pub const BED: u8 = 4;
/// where a crowd goes
pub const BIG: u8 = 8;
/// where the people who work here are
pub const WORK: u8 = 16;
/// the family's day room
pub const HOME: u8 = 32;
/// the kitchen
pub const MEAL: u8 = 64;

const A_ROUTINE: i8 = 0;
const A_FLEE: i8 = 5;
const A_FIGHT: i8 = 6;
const A_HIDE: i8 = 7;
const A_FREEZE: i8 = 8;
const A_HELP: i8 = 13;
const A_BUNKER: i8 = 26;
const A_APPROACH: i8 = 32;

/// `_key` packs where someone is (building * 64 + floor) above what they are doing
const DOING: i64 = 64 * 2 * 8 * 4;
/// put there by a fight rather than by what they were doing: placed afresh at the end of the tick
const IN_A_FIGHT: i64 = DOING - 1;
/// the dead move to another room this often, ticks
const ROOM_EVERY: i64 = 3;

/// One room of a floor: its name, what it is for, and its share of the floor's area.
pub struct Room {
    pub name: String,
    pub flags: u8,
    /// x along the street front, y from the front to the back, on a unit square
    pub rect: [f64; 4],
}

impl Room {
    fn area(&self) -> f64 {
        (self.rect[2] - self.rect[0]) * (self.rect[3] - self.rect[1])
    }
}

/// A building's rooms, floor by floor, ground first.
pub type Layout = Vec<Vec<Room>>;

type Spec = (String, f64, u8);

fn rm(name: &str, weight: f64, flags: u8) -> Spec {
    (name.to_string(), weight, flags)
}

fn home(floors: usize, residents: i64, cabin: bool, farm: bool) -> Vec<Vec<Spec>> {
    let beds = if cabin || residents <= 2 { 1 } else { (1 + (residents - 1) / 2).min(4) as usize };
    let names: &[&str] = if beds == 1 {
        &["bedroom"]
    } else {
        &["main bedroom", "back bedroom", "small bedroom", "spare bedroom"][..beds]
    };
    let bedrooms =
        names.iter().enumerate().map(|(k, n)| rm(n, if k == 0 { 2.2 } else { 1.8 }, BED | LOCK)).collect::<Vec<_>>();
    let mut day = vec![rm("living room", 3.2, HUB | HOME | BIG), rm("kitchen", 2.2, MEAL | HOME)];
    if farm {
        day.push(rm("mudroom", 0.9, 0));
    }
    if floors <= 1 || cabin {
        day.extend(bedrooms);
        day.push(rm("bathroom", 1.0, LOCK));
        return vec![day];
    }
    day.push(rm("half bath", 0.7, LOCK));
    let mut up = vec![rm("landing", 1.0, HUB)];
    up.extend(bedrooms);
    up.push(rm("bathroom", 1.0, LOCK));
    let mut out = vec![day, up];
    out.extend((2..floors).map(|_| vec![rm("attic", 1.0, LOCK)]));
    out
}

/// `n` over the floors and over `each`, to the nearest whole number, within bounds.
fn per_floor(n: i64, floors: usize, each: f64, lo: usize, hi: usize) -> usize {
    ((n as f64 / floors as f64 / each).round_ties_even() as usize).clamp(lo, hi)
}

/// The ground floor, and the same rooms on every floor above it.
fn with_upper(ground: Vec<Spec>, upper: &[Spec], floors: usize) -> Vec<Vec<Spec>> {
    let mut out = vec![ground];
    out.extend((1..floors).map(|_| upper.to_vec()));
    out
}

/// The rooms on each floor, before they are laid out (`rooms._spec`; building types as numbered in
/// zombiesim/constants.py).
fn spec(btype: i64, floors: usize, cap: i64, residents: i64) -> Vec<Vec<Spec>> {
    match btype {
        0 | 2 | 3 => home(floors, residents, btype == 3, btype == 2),
        1 => {
            let per = per_floor(cap.max(4), floors, 3.0, 2, 8);
            (0..floors)
                .map(|f| {
                    let mut v = vec![rm("hallway", 1.5, HUB | BIG)];
                    v.extend(
                        "ABCDEFGH"
                            .chars()
                            .take(per)
                            .map(|c| rm(&format!("apartment {}{c}", f + 1), 2.0, BED | LOCK | HOME | MEAL)),
                    );
                    v.push(rm("stairwell", 0.6, LOCK));
                    v
                })
                .collect()
        }
        20 => {
            let per = per_floor(cap.max(6), floors, 2.0, 3, 12);
            (0..floors)
                .map(|f| {
                    let mut v = vec![rm("walkway", 1.2, HUB)];
                    if f == 0 {
                        v.push(rm("front office", 1.5, WORK | BIG));
                    }
                    v.extend((0..per).map(|k| rm(&format!("room {}", (f + 1) * 100 + k + 1), 1.2, BED | LOCK)));
                    v
                })
                .collect()
        }
        21 => (0..floors)
            .map(|f| {
                let mut v = vec![rm("corridor", 1.5, HUB)];
                v.extend((0..6).map(|k| rm(&format!("resident room {}", k + 1), 1.2, BED | LOCK)));
                if f == 0 {
                    v.push(rm("dining room", 2.5, BIG | MEAL));
                    v.push(rm("nurses' station", 1.0, WORK));
                } else {
                    v.push(rm("day room", 2.0, BIG));
                }
                v
            })
            .collect(),
        8 => {
            let mut out = vec![vec![
                rm("corridor", 1.5, HUB),
                rm("emergency room", 3.0, WORK | BIG | BED),
                rm("waiting room", 2.0, BIG),
                rm("ward A", 2.5, BED | WORK),
                rm("pharmacy", 1.0, LOCK | WORK),
                rm("supply room", 0.8, LOCK),
            ]];
            out.extend((1..floors).map(|f| {
                vec![
                    rm("corridor", 1.5, HUB),
                    rm(&format!("ward {}", ["B", "C", "D", "E", "F", "G", "H"][(f - 1) % 7]), 2.5, BED | WORK | BIG),
                    rm(if f == 1 { "operating room" } else { "patient rooms" }, 2.0, BED | WORK),
                    rm("nurses' station", 1.0, WORK),
                    rm("linen room", 0.7, LOCK),
                ]
            }));
            out
        }
        9 => with_upper(
            vec![
                rm("waiting room", 2.5, HUB | BIG),
                rm("exam room 1", 1.0, BED | WORK | LOCK),
                rm("exam room 2", 1.0, BED | WORK | LOCK),
                rm("office", 1.0, WORK | LOCK),
                rm("restroom", 0.6, LOCK),
            ],
            &[rm("hallway", 1.0, HUB), rm("offices", 2.0, WORK), rm("storage", 1.0, LOCK)],
            floors,
        ),
        10 => {
            let mut out = vec![vec![
                rm("hallway", 1.6, HUB),
                rm("gym", 4.0, BIG),
                rm("cafeteria", 3.0, BIG | MEAL),
                rm("front office", 1.2, WORK | LOCK),
                rm("classroom 1", 1.5, WORK),
                rm("classroom 2", 1.5, WORK),
                rm("nurse's office", 0.8, BED | LOCK),
                rm("janitor's closet", 0.5, LOCK),
            ]];
            out.extend((1..floors).map(|f| {
                let mut v = vec![rm("hallway", 1.6, HUB)];
                v.extend((0..6).map(|k| rm(&format!("classroom {}", f * 10 + k + 1), 1.5, WORK)));
                v.push(rm("restroom", 0.6, LOCK));
                v
            }));
            out
        }
        11 => with_upper(
            vec![
                rm("nave", 5.0, HUB | BIG),
                rm("fellowship hall", 3.0, BIG | MEAL),
                rm("pastor's office", 1.0, WORK | LOCK),
                rm("vestry", 0.8, LOCK),
            ],
            &[rm("choir loft", 1.0, HUB), rm("classrooms", 2.0, 0)],
            floors,
        ),
        4..=7 | 17 => {
            let first = match btype {
                5 => "sales floor",
                7 => "showroom",
                17 => "store",
                _ => "shop floor",
            };
            let mut v = vec![rm(first, 5.0, HUB | BIG | WORK)];
            match btype {
                6 => v.push(rm("dispensary", 1.2, LOCK | WORK)),
                7 => v.push(rm("gun vault", 0.8, LOCK)),
                _ => {}
            }
            v.push(rm("stockroom", 2.0, LOCK | WORK));
            if btype == 4 {
                v.push(rm("walk-in cooler", 0.8, LOCK));
            }
            v.push(rm("office", 1.0, LOCK | WORK));
            v.push(rm("restroom", 0.6, LOCK));
            let up =
                [rm("landing", 1.0, HUB), rm("storage", 2.0, LOCK), rm("apartment upstairs", 2.0, BED | HOME | MEAL)];
            with_upper(v, &up, floors)
        }
        18 => with_upper(
            vec![
                rm("dining room", 4.0, HUB | BIG),
                rm("kitchen", 2.5, WORK | MEAL),
                rm("walk-in cooler", 0.8, LOCK),
                rm("office", 0.8, LOCK | WORK),
                rm("restroom", 0.6, LOCK),
            ],
            &[rm("storage", 1.0, HUB | LOCK)],
            floors,
        ),
        12 => (0..floors)
            .map(|f| {
                let hall = if f == 0 { rm("lobby", 1.5, HUB | BIG) } else { rm("hallway", 1.5, HUB) };
                vec![
                    hall,
                    rm("offices", 3.0, WORK),
                    rm("conference room", 1.5, BIG),
                    rm("break room", 1.0, MEAL),
                    rm("supply closet", 0.5, LOCK),
                ]
            })
            .collect(),
        13 | 14 => {
            let factory = btype == 13;
            with_upper(
                vec![
                    rm(if factory { "factory floor" } else { "warehouse" }, 6.0, HUB | BIG | WORK),
                    rm("loading dock", 2.0, WORK),
                    rm("office", 1.0, WORK | LOCK),
                    rm("break room", 1.0, MEAL),
                    rm(if factory { "tool crib" } else { "cold store" }, 0.7, LOCK),
                ],
                &[rm("mezzanine", 1.0, HUB), rm("offices", 1.0, WORK | LOCK)],
                floors,
            )
        }
        15 => with_upper(
            vec![
                rm("front desk", 2.0, HUB | BIG),
                rm("offices", 2.0, WORK),
                rm("holding cells", 1.5, LOCK | BED),
                rm("armory", 0.8, LOCK),
                rm("break room", 1.0, MEAL),
            ],
            &[rm("hallway", 1.0, HUB), rm("offices", 2.0, WORK)],
            floors,
        ),
        16 => with_upper(
            vec![
                rm("apparatus bay", 5.0, HUB | BIG | WORK),
                rm("bunk room", 2.0, BED | LOCK),
                rm("kitchen", 1.5, MEAL),
                rm("office", 0.8, WORK | LOCK),
            ],
            &[rm("bunk room", 2.0, HUB | BED)],
            floors,
        ),
        19 => with_upper(
            vec![
                rm("lobby", 1.5, HUB | BIG),
                rm("studio", 1.5, WORK | LOCK),
                rm("transmitter room", 1.2, LOCK | WORK),
                rm("office", 1.0, WORK),
            ],
            &[rm("hallway", 1.0, HUB), rm("offices", 2.0, WORK)],
            floors,
        ),
        22 => vec![vec![rm("bunker", 1.0, HUB | BED | LOCK | BIG)]],
        23 => vec![vec![rm("shed", 1.0, HUB | LOCK)]],
        24 => vec![vec![rm("boathouse", 1.0, HUB | BIG)]],
        _ => (0..floors)
            .map(|_| vec![rm("main room", 3.0, HUB | BIG | WORK), rm("back room", 1.0, LOCK | BED)])
            .collect(),
    }
}

/// Lay a floor's rooms out on the unit square (`rooms._pack`): a hallway across the middle with
/// rooms on both sides, or the room people come in by at the front with the others around it.
fn pack(rooms: Vec<Spec>) -> Vec<Room> {
    let weight = |ks: &[usize]| ks.iter().map(|&k| rooms[k].1).sum::<f64>();
    let n = rooms.len();
    let mut rect = vec![[0.0; 4]; n];
    let mut row = |ks: &[usize], y0: f64, y1: f64| {
        let s = weight(ks);
        let mut x = 0.0;
        for &k in ks {
            let w = rooms[k].1 / s;
            rect[k] = [x, y0, x + w, y1];
            x += w;
        }
    };
    let passage = ["hallway", "corridor", "landing", "walkway"].contains(&rooms[0].0.as_str());
    if passage && n > 1 {
        let (mut front, mut back) = (vec![], vec![]);
        for k in 1..n {
            if weight(&front) <= weight(&back) {
                front.push(k);
            } else {
                back.push(k);
            }
        }
        let hall = if n > 3 { 0.18 } else { 0.24 };
        let (wf, wb) = (weight(&front), weight(&back));
        let hf = if back.is_empty() { 1.0 - hall } else { (1.0 - hall) * wf / (wf + wb) };
        row(&front, 0.0, hf);
        row(&[0], hf, hf + hall);
        row(&back, hf + hall, 1.0);
    } else if n <= 3 {
        row(&(0..n).collect::<Vec<_>>(), 0.0, 1.0);
    } else {
        let all: Vec<usize> = (0..n).collect();
        let total = weight(&all);
        let mut k = 1;
        while k < n - 1 && weight(&all[..=k]) <= total / 2.0 + 1e-9 {
            k += 1;
        }
        let y = weight(&all[..k]) / total;
        row(&all[..k], 0.0, y);
        row(&all[k..], y, 1.0);
    }
    rooms.into_iter().zip(rect).map(|(s, x)| Room { name: s.0, flags: s.2, rect: x.map(|v| py_round(v, 4)) }).collect()
}

/// Every floor's rooms, the same for the same inputs (`rooms.layout`).
pub fn layout(btype: i64, floors: i64, cap: i64, residents: i64) -> Layout {
    spec(btype, floors.max(1) as usize, cap, residents).into_iter().map(pack).collect()
}

/// How many live in each building, as the layouts reckon with it: counted once in a run.
pub fn residents(s: &Sim) -> Vec<i64> {
    if let Some(n) = &s.interiors._res {
        return n.data.clone();
    }
    let mut n = vec![0i64; s.world.b.r#type.data.len()];
    s.H.home.data.iter().filter(|&&b| b >= 0).for_each(|&b| n[b as usize] += 1);
    n
}

/// A fixed hash: the same people in the same place get the same room, without the sim's dice.
fn hash(xs: [i64; 2]) -> usize {
    xs.iter().fold(2_166_136_261_u32, |v, &x| (v ^ x as u32).wrapping_mul(16_777_619)) as usize
}

pub(crate) fn on(r: &Run) -> Result<bool> {
    r.cfg.b_or("interiors.enabled", false)
}

/// The layout of building `b`.
fn rooms_of(r: &mut Run, b: usize) -> Arc<Layout> {
    let s = &mut r.snap.sim;
    let n_b = s.world.b.r#type.data.len();
    if s.interiors._res.is_none() {
        s.interiors._res = Some(Nd { data: residents(s), shape: [n_b] });
    }
    let res = s.interiors._res.as_ref().map_or(0, |n| n.data[b]);
    let wb = &s.world.b;
    let kind = (i64::from(wb.r#type.data[b]), i64::from(wb.floors.data[b]), i64::from(wb.cap.data[b]), res);
    r.layouts.entry(kind).or_insert_with(|| Arc::new(layout(kind.0, kind.1, kind.2, kind.3))).clone()
}

fn floor_of(l: &Layout, fl: i64) -> &[Room] {
    &l[(fl.max(0) as usize).min(l.len() - 1)]
}

/// The `salt`-th room that has `flag`.
fn pick(rs: &[Room], flag: u8, salt: usize) -> Option<usize> {
    let ks: Vec<usize> = (0..rs.len()).filter(|&k| rs[k].flags & flag != 0).collect();
    (!ks.is_empty()).then(|| ks[salt % ks.len()])
}

/// Where a family stays that shelters in a school: one of the rooms that don't lock, the larger the more of them,
/// and not the corridor. The same one by day and by night (engine 19; before, all of an upper floor stood in its
/// corridor beside empty classrooms, and all of the ground floor slept in the nurse's office).
fn camp(rs: &[Room], family: usize) -> Option<usize> {
    let ks = || (0..rs.len()).filter(|&k| rs[k].flags & (LOCK | HUB) == 0);
    let mut at = (family % 4096) as f64 / 4096.0 * ks().map(|k| rs[k].area()).sum::<f64>();
    ks().find(|&k| {
        at -= rs[k].area();
        at < 0.0
    })
}

/// The smallest room that locks.
fn smallest_lock(rs: &[Room]) -> Option<usize> {
    (0..rs.len()).filter(|&k| rs[k].flags & LOCK != 0).min_by(|&a, &b| rs[a].area().total_cmp(&rs[b].area()))
}

/// Where `p` lies down in `b`: at home their own bed (the couple in the first bedroom, the children
/// shared out), in an apartment block the family's own flat, elsewhere one room for the family.
fn bedroom(r: &Run, p: usize, b: usize, rs: &[Room]) -> Option<usize> {
    let h = &r.snap.sim.H;
    let beds: Vec<usize> = (0..rs.len()).filter(|&k| rs[k].flags & BED != 0).collect();
    if beds.is_empty() {
        return None;
    }
    let hh = i64::from(h.hh.data[p]);
    let family = hash([hh, b as i64]);
    let flats: Vec<usize> = beds.iter().copied().filter(|&k| rs[k].flags & HOME != 0).collect();
    if !flats.is_empty() {
        return Some(flats[family % flats.len()]);
    }
    if i64::from(h.home.data[p]) != b as i64 {
        return Some(beds[family % beds.len()]);
    }
    let mut people: Vec<usize> = h.hh_members[hh as usize].iter().map(|&m| m as usize).collect();
    people.sort_unstable();
    let couple: Vec<usize> = people.iter().copied().filter(|&m| h.age.data[m] >= 18).take(2).collect();
    if couple.contains(&p) || beds.len() == 1 {
        return Some(beds[0]);
    }
    let k = people.iter().filter(|m| !couple.contains(m)).position(|&m| m == p).unwrap_or(0);
    Some(beds[1 + (k / 2) % (beds.len() - 1)])
}

fn here_key(b: i32, fl: i8) -> i64 {
    i64::from(b) * 64 + i64::from(fl)
}

/// The room `p` is known to be in now: none if they have only just come in, or changed floors.
fn room_ix(r: &Run, p: usize) -> Option<usize> {
    let s = &r.snap.sim;
    let (h, x) = (&s.H, &s.interiors);
    let here = h.mode.data[p] == M_INSIDE
        && h.b.data[p] >= 0
        && x.h.data[p] >= 0
        && x._key.data[p].div_euclid(DOING) == here_key(h.b.data[p], h.floor.data[p]);
    here.then(|| x.h.data[p] as usize)
}

fn name(r: &mut Run, b: i32, fl: i8, k: usize) -> Option<String> {
    let l = rooms_of(r, b as usize);
    floor_of(&l, i64::from(fl)).get(k).map(|x| x.name.clone())
}

fn floor_now(r: &Run, p: usize) -> Option<(i32, i8)> {
    let h = &r.snap.sim.H;
    (h.mode.data[p] == M_INSIDE && h.b.data[p] >= 0).then(|| (h.b.data[p], h.floor.data[p]))
}

/// The name of the room `p` is in, for an event.
pub(crate) fn room_of(r: &mut Run, p: usize) -> Result<Option<String>> {
    if !on(r)? {
        return Ok(None);
    }
    let (Some(k), Some((b, fl))) = (room_ix(r, p), floor_now(r, p)) else { return Ok(None) };
    Ok(name(r, b, fl, k))
}

/// The room `p` is shut in on the floor they are on: the smallest that locks.
pub(crate) fn lock_room(r: &mut Run, p: usize) -> Result<Option<String>> {
    let Some((b, fl)) = floor_now(r, p).filter(|_| on(r).unwrap_or(false)) else { return Ok(None) };
    let l = rooms_of(r, b as usize);
    let k = smallest_lock(floor_of(&l, i64::from(fl)));
    Ok(k.and_then(|k| name(r, b, fl, k)))
}

/// The room where `p` lies down with a fever.
pub(crate) fn sick_room(r: &mut Run, p: usize) -> Result<Option<String>> {
    let Some((b, fl)) = floor_now(r, p).filter(|_| on(r).unwrap_or(false)) else { return Ok(None) };
    let l = rooms_of(r, b as usize);
    let k = bedroom(r, p, b as usize, floor_of(&l, i64::from(fl)));
    Ok(k.and_then(|k| name(r, b, fl, k)))
}

/// A fight indoors: whoever is in it is in the room with the dead.
pub(crate) fn gather(r: &mut Run, people: &[usize], zs: &[usize]) -> Result<()> {
    if zs.is_empty() || !on(r)? {
        return Ok(());
    }
    let z = zs[0];
    let (b, fl) = (r.snap.sim.Z.b.data[z], r.snap.sim.Z.floor.data[z]);
    if b < 0 {
        return Ok(());
    }
    let here = here_key(b, fl);
    let mut k = r.snap.sim.interiors.z.data[z];
    if k < 0 || r.snap.sim.interiors._zkey.data[z] != here {
        // just in from the street or the stairs
        let l = rooms_of(r, b as usize);
        k = pick(floor_of(&l, i64::from(fl)), HUB, 0).unwrap_or(0) as i16;
    }
    let s = &mut r.snap.sim;
    for &p in people {
        let act = s.H.action.data[p];
        if s.H.mode.data[p] == M_INSIDE
            && s.H.b.data[p] >= 0
            && here_key(s.H.b.data[p], s.H.floor.data[p]) == here
            && !s.actions.isolated.data[p]
            && ![A_HIDE, A_BUNKER, A_ISOLATE].contains(&act)
        {
            s.interiors.h.data[p] = k;
            s.interiors._key.data[p] = here * DOING + IN_A_FIGHT;
        }
    }
    Ok(())
}

/// Which room `p` is in, from what they are doing (`Interiors._place`). `dead`: the room the dead on
/// their floor are in.
fn place(r: &Run, p: usize, rs: &[Room], dead: Option<usize>, hour: i64, refuge: bool, ill: i64) -> usize {
    let s = &r.snap.sim;
    let h = &s.H;
    if rs.len() <= 1 {
        return 0;
    }
    let b = h.b.data[p];
    let act = h.action.data[p];
    let own = hash([p as i64, i64::from(b)]);
    if ill == ISOLATED || act == A_ISOLATE {
        return smallest_lock(rs).unwrap_or(0);
    }
    let camp = || {
        let school = refuge && s.world.b.r#type.data[b as usize] == SCHOOL;
        school.then(|| camp(rs, hash([i64::from(h.hh.data[p]), i64::from(b)]))).flatten()
    };
    let bed = || bedroom(r, p, b as usize, rs).or_else(camp);
    if ill == FEVER {
        return bed().unwrap_or(0);
    }
    if ill == CARER {
        let q = s.know.carer.0.iter().find(|x| x.0 == p as i64).map_or(p, |x| x.1 as usize);
        if h.b.data[q] == b && h.floor.data[q] == h.floor.data[p] {
            if let Some(k) = room_ix(r, q) {
                return k;
            }
        }
    }
    if let Some(k) = dead {
        if [A_FIGHT, A_APPROACH, A_FREEZE, A_HELP, A_FLEE].contains(&act) {
            return k;
        }
    }
    if act == A_HIDE || act == A_BUNKER {
        return smallest_lock(rs).unwrap_or(0);
    }
    if h.asleep.data[p] {
        return camp().or_else(bed).unwrap_or(0);
    }
    if refuge {
        return camp().or_else(|| pick(rs, BIG, 0)).unwrap_or(0);
    }
    if h.home.data[p] == b {
        let family = hash([i64::from(h.hh.data[p]), i64::from(b)]);
        let table = [7, 12, 18, 19].contains(&hour).then(|| pick(rs, MEAL, family)).flatten();
        let small = h.age.data[p] < 13 || h.dependent.data[p];
        let early = (small && hour >= 20).then(bed).flatten();
        return table.or(early).or_else(|| pick(rs, HOME, family)).unwrap_or(0);
    }
    if act == A_ROUTINE && h.work.data[p] == b {
        return pick(rs, WORK, own).unwrap_or(0);
    }
    let table = [7, 12, 18].contains(&hour).then(|| pick(rs, MEAL, 0)).flatten();
    let open = || {
        // anywhere that doesn't lock
        let ks: Vec<usize> = (0..rs.len()).filter(|&k| rs[k].flags & LOCK == 0).collect();
        (!ks.is_empty()).then(|| ks[own % ks.len()])
    };
    table.or_else(|| pick(rs, BIG, own)).or_else(open).unwrap_or(0)
}

const SCHOOL: i8 = 10;

const FEVER: i64 = 1;
const CARER: i64 = 2;
const ISOLATED: i64 = 3;

/// Everyone in their room at the end of the tick (`Interiors.tick`). Returns how many of the living
/// and of the dead changed rooms.
pub(crate) fn step(r: &mut Run) -> Result<(u64, u64)> {
    if !on(r)? {
        return Ok((0, 0));
    }
    let (tick, hour) = (r.snap.sim.tick, r.hour() as i64);
    let (mut moved, mut moved_z) = (0, 0);
    // the dead first: in at the front, up where they died
    let n = r.snap.sim.Z.n as usize;
    let mut dead_on: HashMap<i64, (usize, bool)> = HashMap::default();
    let mut inside: Vec<(usize, i64)> = vec![];
    for z in 0..n {
        let s = &mut r.snap.sim;
        let b = s.Z.b.data[z];
        if !s.Z.alive.data[z] || b < 0 {
            s.interiors.z.data[z] = -1;
            s.interiors._zkey.data[z] = -1;
            continue;
        }
        let here = here_key(b, s.Z.floor.data[z]);
        inside.push((z, here));
        let was = s.interiors._zkey.data[z];
        if was != here {
            let p = s.Z.person.data[z];
            let rose = was < 0 && tick - i64::from(s.Z.turned_tick.data[z]) <= 1 && p >= 0;
            let lay = if rose { s.interiors.h.data[p as usize] } else { -1 };
            let fl = i64::from(s.Z.floor.data[z]);
            let k = if lay >= 0 {
                lay
            } else {
                let l = rooms_of(r, b as usize);
                pick(floor_of(&l, fl), HUB, 0).unwrap_or(0) as i16
            };
            let x = &mut r.snap.sim.interiors;
            x.z.data[z] = k;
            x._zkey.data[z] = here;
            moved_z += 1;
        }
        // (the first one up and about says where the dead are; one shut in only if there is no other)
        let shut = r.snap.sim.Z.state.data[z] == Z_CONTAINED;
        let k = r.snap.sim.interiors.z.data[z] as usize;
        let e = dead_on.entry(here).or_insert((k, shut));
        if e.1 && !shut {
            *e = (k, shut);
        }
    }
    // the living, whoever sits with the sick after those they sit with
    let n = r.snap.sim.H.alive.data.len();
    let mut ill = vec![0i64; n];
    {
        let s = &r.snap.sim;
        s.know.fever.0.iter().for_each(|&p| ill[p as usize] = FEVER);
        s.know.carer.0.iter().for_each(|x| ill[x.0 as usize] = CARER);
    }
    let meal = match hour {
        7 | 12 | 18 | 19 => 1,
        20.. => 2,
        _ => 0,
    };
    let mut shared: Vec<(i64, usize)> = vec![];
    let mut place_now: Vec<(usize, i64)> = vec![];
    for p in 0..n {
        let s = &mut r.snap.sim;
        let b = s.H.b.data[p];
        if !s.H.alive.data[p] || s.H.mode.data[p] != M_INSIDE || b < 0 {
            s.interiors.h.data[p] = -1;
            s.interiors._key.data[p] = -1;
            continue;
        }
        if s.actions.isolated.data[p] {
            ill[p] = ISOLATED;
        }
        let here = here_key(b, s.H.floor.data[p]);
        let with_dead = !dead_on.is_empty() && dead_on.contains_key(&here);
        if with_dead {
            shared.push((here, p));
        }
        let doing = ((i64::from(s.H.action.data[p]) * 2 + i64::from(s.H.asleep.data[p])) * 8
            + ill[p] * 2
            + i64::from(with_dead))
            * 4
            + meal;
        let key = here * DOING + doing;
        if s.interiors._key.data[p] != key {
            place_now.push((p, key));
        }
    }
    place_now.sort_by_key(|x| ill[x.0] == CARER);
    let refuges: Vec<i64> = r.snap.sim.refuge.places.0.iter().map(|x| x.0).collect();
    for (p, key) in place_now {
        let (b, fl) = (r.snap.sim.H.b.data[p], r.snap.sim.H.floor.data[p]);
        let l = rooms_of(r, b as usize);
        let dead = dead_on.get(&here_key(b, fl)).map(|x| x.0);
        let k = place(r, p, floor_of(&l, i64::from(fl)), dead, hour, refuges.contains(&i64::from(b)), ill[p]) as i16;
        let x = &mut r.snap.sim.interiors;
        moved += u64::from(x.h.data[p] != k);
        x.h.data[p] = k;
        x._key.data[p] = key;
    }
    // the dead go for the room where most of the people on their floor are (not through a locked
    // door, in or out), a room every few ticks rather than every tick
    if tick % ROOM_EVERY == 0 && !shared.is_empty() {
        let mut crowd: HashMap<i64, HashMap<i16, i64>> = HashMap::default();
        for (here, p) in shared {
            let k = r.snap.sim.interiors.h.data[p];
            let behind_lock = r.snap.sim.actions.isolated.data[p] && {
                let l = rooms_of(r, (here / 64) as usize);
                floor_of(&l, here % 64)[k as usize].flags & LOCK != 0
            };
            if !behind_lock {
                *crowd.entry(here).or_default().entry(k).or_insert(0) += 1;
            }
        }
        for (z, here) in inside {
            if r.snap.sim.Z.state.data[z] == Z_CONTAINED {
                continue;
            }
            let Some(rooms) = crowd.get(&here) else { continue };
            let Some((&k, _)) = rooms.iter().max_by_key(|(&k, &c)| (c, std::cmp::Reverse(k))) else { continue };
            moved_z += u64::from(r.snap.sim.interiors.z.data[z] != k);
            r.snap.sim.interiors.z.data[z] = k;
        }
    }
    Ok((moved, moved_z))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_building_has_rooms_that_fill_its_floors() {
        for btype in 0..26 {
            for floors in 1..5 {
                for (cap, residents) in [(1, 0), (6, 3), (40, 7), (400, 90)] {
                    let l = layout(btype, floors, cap, residents);
                    assert!(!l.is_empty());
                    for (f, rs) in l.iter().enumerate() {
                        let area: f64 = rs.iter().map(Room::area).sum();
                        assert!((area - 1.0).abs() < 2e-3, "type {btype} floor {f}: {area}");
                        assert!(rs.iter().all(|x| x.area() > 0.0));
                        // (an attic is one locked room; the dead that get up there stay in it)
                        assert!(rs.len() == 1 || rs.iter().any(|x| x.flags & HUB != 0), "type {btype} floor {f}");
                    }
                }
            }
        }
    }

    #[test]
    fn families_in_a_school_share_its_rooms() {
        for (floor, want) in [(0, 4), (1, 6)] {
            let l = layout(10, 2, 400, 0);
            let rs = &l[floor];
            let mut n = vec![0; rs.len()];
            for hh in 0..600 {
                n[camp(rs, hash([hh, 56])).unwrap()] += 1;
            }
            assert_eq!(n[0], 0, "nobody camps in the corridor");
            let used: Vec<f64> = (0..rs.len()).filter(|&k| n[k] > 0).map(|k| f64::from(n[k]) / rs[k].area()).collect();
            assert_eq!(used.len(), want, "{n:?}");
            // (about as crowded one as the other)
            let most = used.iter().copied().fold(0.0, f64::max);
            assert!(used.iter().all(|&u| u > most * 0.5), "{used:?}");
        }
    }

    #[test]
    fn a_family_house_has_a_bedroom_for_the_children() {
        let l = layout(0, 2, 6, 5);
        let up: Vec<&str> = l[1].iter().map(|x| x.name.as_str()).collect();
        assert_eq!(up, ["landing", "main bedroom", "back bedroom", "small bedroom", "bathroom"]);
        assert_eq!(l[0][smallest_lock(&l[0]).unwrap()].name, "half bath");
        assert_eq!(layout(0, 1, 3, 2)[0].len(), 4);
    }
}
