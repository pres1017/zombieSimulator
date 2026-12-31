//! What a room of the engine's is divided into where it is as large as a hall.
//!
//! The engine gives a floor of a hospital five or six rooms, whatever its size: in a large one an
//! "emergency room" is 1,500 square meters. As one room that is an empty hall with a bed along the
//! wall. So it is drawn as what such a department is: cubicles, wards, offices along aisles. They are
//! the picture's alone: for the engine, and on the cards, all of it stays that one room.

use super::gait::P;
use super::mesh::dice;
use super::plan::{Rect, Room};
use sim_core::tick::rooms::HUB;

/// Rooms from this size on are divided, m2: in a home, where a large one may be a large one, and elsewhere.
const LARGE: [f32; 2] = [110.0, 60.0];
/// m across an aisle.
const AISLE: f32 = 2.6;

pub struct Bay {
    pub r: Rect,
    /// What it is furnished as ([`super::furnish`]).
    pub what: &'static str,
}

/// A low wall within a room, and where the way through it is, if there is one.
pub struct Screen {
    pub p: P,
    pub q: P,
    pub gap: Option<P>,
}

pub const GAP: f32 = 1.4;

/// m along the aisle and away from it, whether it has a wall to the aisle, and what is in it.
type Kind = (f32, f32, bool, &'static [&'static str]);

fn kind_of(kind: i8, r: &Room) -> Option<Kind> {
    const OFFICES: &[&str] = &["office", "open office", "conference room", "office", "open office", "file room"];
    const DESK_SIDE: &[&str] = &["office", "storage", "restroom", "office", "conference room", "break room"];
    const STAFF: &[&str] = &["break room", "locker room", "restroom", "office", "break room", "storage"];
    const CARE: &[&str] =
        &["exam bay", "office", "nurses' station", "linen room", "patient room", "restroom", "office", "break room"];
    let single: Kind = (4.4, 5.2, true, &["patient room"]);
    let name = r.name.as_str();
    let hub = r.is(HUB);
    Some(match name {
        "emergency room" => (3.8, 4.4, false, &["cubicle"]),
        // (the corridors of a school, a hospital and a home for the old stay corridors)
        "operating room" => (7.5, 7.0, true, &["theater", "theater", "scrub room"]),
        "patient rooms" => single,
        n if n.starts_with("resident room") => single,
        n if n.starts_with("ward") && kind == 8 => (7.4, 5.6, false, &["ward bay"]),
        n if n.starts_with("exam") => (4.2, 4.6, true, &["exam bay"]),
        n if n.starts_with("classroom") => (9.0, 7.5, true, &["classroom bay"]),
        "holding cells" => (3.4, 3.6, true, &["cell"]),
        "studio" => (6.0, 5.2, true, &["studio", "file room", "studio", "office"]),
        "nurses' station" | "nurse's office" => (5.0, 4.8, true, CARE),
        _ if hub && kind == 9 && name != "waiting room" => (5.6, 5.0, true, CARE),
        _ if hub && matches!(kind, 12 | 15) && name != "lobby" => (6.0, 5.0, true, DESK_SIDE),
        "conference room" => (8.0, 6.4, true, &["conference room", "conference room", "office"]),
        "break room" | "restroom" | "vestry" => (6.4, 5.4, true, STAFF),
        n if n.contains("office") => (6.4, 5.6, true, OFFICES),
        n if n.starts_with("room ") => (4.6, 6.4, true, &["motel room"]),
        // (a house whose outline is that of a mansion: the rooms that such a one has)
        "living room" => {
            (7.6, 6.4, true, &["living room", "family room", "dining nook", "study", "living room", "den"])
        }
        "bathroom" | "half bath" => (4.0, 3.6, true, &["bathroom", "linen room", "bathroom", "dressing room"]),
        "kitchen" if matches!(kind, 0..=3) => (6.4, 5.8, true, &["kitchen", "dining nook", "pantry", "study"]),
        n if n.ends_with("bedroom") => (5.8, 5.4, true, &["main bedroom", "study", "bathroom", "spare bedroom"]),
        n if n.starts_with("apartment ") => {
            (5.2, 5.0, true, &["living room", "main bedroom", "kitchen", "spare bedroom", "bathroom"])
        }
        _ => return None,
    })
}

/// The bays of a room, and the walls between them. `keep`: what has to stay open (doorways, stairs).
/// `sparse`: so many times larger than usual ([`super::plan::sparse`]).
pub fn divide(kind: i8, room: &Room, keep: &[Rect], salt: u32, sparse: f32) -> Option<(Vec<Bay>, Vec<Screen>)> {
    // (of a room for two, half as much is large)
    let beds = if room.name.starts_with("resident") { 0.5 } else { 1.0 };
    if room.r.area() < LARGE[usize::from(!matches!(kind, 0..=3 | 20))] * beds {
        return None;
    }
    let (long, deep, walled, uses) = kind_of(kind, room)?;
    let (long, deep) = (long * sparse, deep * sparse);
    let r = room.r;
    // (u along the aisles, v across them)
    let turned = r.w() < r.d();
    let (l, across) = if turned { (r.d(), r.w()) } else { (r.w(), r.d()) };
    let at = |u: f32, v: f32| if turned { (r.a0 + v, r.b0 + u) } else { (r.a0 + u, r.b0 + v) };
    let rect = |u0: f32, v0: f32, u1: f32, v1: f32| {
        let (p, q) = (at(u0, v0), at(u1, v1));
        Rect { a0: p.0, b0: p.1, a1: q.0, b1: q.1 }
    };
    // aisles with bays on both sides, or on one if there is no room for more
    let both = 2.0 * deep + AISLE;
    let aisles = (across / both).round().max(1.0);
    let of = across / aisles;
    let sides: &[bool] = if of < both * 0.72 { &[true] } else { &[false, true] };
    let deep = (of - AISLE) / sides.len() as f32;
    let n = (l / long).round().max(1.0) as usize;
    if n < 2 {
        return None;
    }
    let clear = |s: &Rect| !keep.iter().any(|k| k.grown(0.12).meets(s));
    if deep < 2.4 {
        // too narrow for an aisle: one bay behind the other, and one goes through them
        let bay = l / n as f32;
        let bays = (0..n).map(|k| Bay {
            r: rect(k as f32 * bay, 0.0, (k + 1) as f32 * bay, across),
            what: uses[(k + (dice(salt, 401) * 1.6) as usize) % uses.len()],
        });
        let screens = (1..n).map(|k| (k as f32 * bay, k)).filter(|(u, _)| clear(&rect(*u, 0.0, *u, across).grown(0.1)));
        let screens = screens.map(|(u, k)| {
            let v = across / 2.0 + (dice(salt ^ k as u32, 403) - 0.5) * (across - GAP - 0.8).max(0.0);
            Screen { p: at(u, 0.0), q: at(u, across), gap: Some(at(u, v)) }
        });
        return Some((bays.collect(), screens.collect()));
    }
    // one bay in the middle is a passage from aisle to aisle
    let pass = if aisles > 1.0 { AISLE } else { 0.0 };
    let half = n / 2;
    let bay = (l - pass) / n as f32;
    let start = |k: usize| k as f32 * bay + if k >= half { pass } else { 0.0 };
    let (mut bays, mut screens) = (vec![], vec![]);
    for a in 0..aisles as usize {
        for &far in sides {
            let v0 = a as f32 * of + if far { of - deep } else { 0.0 };
            let v1 = v0 + deep;
            let front = if far { v0 } else { v1 };
            for k in 0..n {
                let (u0, u1) = (start(k), start(k) + bay);
                let own = salt ^ ((a * 512 + k * 2 + usize::from(far)) as u32).wrapping_mul(7919);
                // (each second one something else, so that it is not one row after another)
                let what = uses[(k + 3 * a + usize::from(far) * 2 + (dice(own, 401) * 1.6) as usize) % uses.len()];
                bays.push(Bay { r: rect(u0, v0, u1, v1), what });
                let mut wall = |u0: f32, v0: f32, u1: f32, v1: f32, gap: Option<P>| {
                    if (u1 - u0).max(v1 - v0) > 0.4 && clear(&rect(u0, v0, u1, v1).grown(0.1)) {
                        screens.push(Screen { p: at(u0, v0), q: at(u1, v1), gap });
                    }
                };
                // to the next, not where the room ends
                if u0 > 0.1 {
                    wall(u0, v0, u0, v1, None);
                }
                if k + 1 == half && pass > 0.0 {
                    wall(u1, v0, u1, v1, None);
                }
                // back to back with those of the next aisle
                if !far && v0 > 0.1 {
                    wall(u0, v0, u1, v0, None);
                }
                if walled {
                    let mid = (u0 + u1) / 2.0 + (dice(own, 402) - 0.5) * (bay - GAP - 0.8).max(0.0);
                    wall(u0, front, u1, front, Some(at(mid, front)));
                }
            }
        }
    }
    Some((bays, screens))
}
