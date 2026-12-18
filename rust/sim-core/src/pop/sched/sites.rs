//! The places people work, study and leave their children, read from the built world.
//!
//! - **Campuses.** School buildings are grouped into schools: an unnamed school building within
//!   `CAMPUS_M` of a named one belongs to it (map points and polygons often describe one school),
//!   unnamed buildings near each other form one general campus, and two named schools stay
//!   separate. Capacity is the sum of the campus's buildings, except that a building under a
//!   tenth of the largest one is treated as a marker of the same school and adds nothing. Ages
//!   come from the name (elementary, intermediate, middle or junior high, high); a campus with no
//!   grade information is a general school. A college is an employer, not a K-12 campus.
//! - **Childcare centers.** The maps tag no daycares, so staffed care uses churches with room
//!   (church-run preschools are common in Texas). A map tag for childcare would replace this.
//! - **Water plant.** The building B3c's utilities pick (`utilities.py::_find_plant`: tagged, or
//!   the factory, office or store nearest the deep water closest to the county seat). Its
//!   operators are hired here, inside the public-services budget, so B3c must not hire again.

use super::Fast;
use std::collections::BTreeMap;

use super::{btype, Campus, Center, SchedProfile};
use crate::state::generated::World;

pub const CAMPUS_M: f64 = 300.0;

/// Capacity of the stand-in building osm_build.py adds for a school drawn only as a point.
pub const POINT_SCHOOL_CAP: i32 = 66;

/// Places on a typical Texas campus serving these ages, used (as capacity) when the map has no
/// outline for the school. TEA averages are roughly 500 (elementary), 650 (middle) and 1,000+
/// (high school); a general school is assumed small.
fn typical_enrollment(ages: (u16, u16), general: bool) -> i64 {
    if general {
        300
    } else if ages.1 <= 12 {
        550
    } else if ages.0 >= 14 {
        1100
    } else {
        720
    }
}

/// An essential post: a real POI that must be staffed on every shift.
#[derive(Debug, Clone)]
pub struct Essential {
    pub poi: &'static str,
    pub building: i32,
}

pub struct Catalog {
    pub campuses: Vec<Campus>,
    pub centers: Vec<Center>,
    pub colleges: Vec<i32>,
    pub water_plant: i32,
    /// POI name -> building (the last entry wins, as in Python's dict)
    pub pois: BTreeMap<String, i32>,
    pub names: BTreeMap<i32, String>,
}

pub fn poi(world: &World, key: &str) -> Option<i32> {
    world.pois.0.iter().rev().find(|(k, _)| k == key).map(|(_, b)| *b as i32).filter(|&b| b >= 0)
}

fn ages_from_name(name: &str) -> Option<(u16, u16)> {
    let n = name.to_lowercase();
    if n.contains("college") || n.contains("university") {
        return None;
    }
    if n.contains("elementary") || n.contains("primary") {
        Some((5, 11))
    } else if n.contains("intermediate") {
        Some((8, 12))
    } else if n.contains("middle") || n.contains("junior high") {
        Some((11, 14))
    } else if n.contains("high") {
        Some((14, 18))
    } else {
        Some((5, 18))
    }
}

fn is_general(name: &str) -> bool {
    let n = name.to_lowercase();
    !["elementary", "primary", "intermediate", "middle", "junior high", "high"].iter().any(|k| n.contains(k))
}

fn find(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

impl Catalog {
    pub fn new(world: &World, prof: &SchedProfile) -> Catalog {
        let b = &world.b;
        let names: BTreeMap<i32, String> = world.b_names.0.iter().map(|(k, v)| (*k as i32, v.clone())).collect();
        let pois: BTreeMap<String, i32> =
            world.pois.0.iter().filter(|(_, b)| *b >= 0).map(|(k, b)| (k.clone(), *b as i32)).collect();
        let n = world.n_b as usize;
        let xy = |i: i32| (f64::from(b.x.data[i as usize]), f64::from(b.y.data[i as usize]));
        let dist = |a: i32, c: i32| {
            let (ax, ay) = xy(a);
            let (cx, cy) = xy(c);
            (ax - cx).len_to(ay - cy)
        };
        let schools: Vec<i32> = (0..n as i32).filter(|&i| b.r#type.data[i as usize] == btype::SCHOOL).collect();
        let mut colleges = vec![];
        let mut k12 = vec![];
        for &s in &schools {
            match names.get(&s) {
                Some(nm) if ages_from_name(nm).is_none() => colleges.push(s),
                _ => k12.push(s),
            }
        }
        // union-find over K-12 school buildings
        let mut parent: Vec<usize> = (0..k12.len()).collect();
        let named: Vec<usize> = (0..k12.len()).filter(|&i| names.contains_key(&k12[i])).collect();
        for i in 0..k12.len() {
            if names.contains_key(&k12[i]) {
                continue;
            }
            // nearest named school within reach, else other unnamed ones nearby
            let near = named
                .iter()
                .map(|&j| (dist(k12[i], k12[j]), j))
                .filter(|(d, _)| *d <= CAMPUS_M)
                .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1)));
            if let Some((_, j)) = near {
                let (ri, rj) = (find(&mut parent, i), find(&mut parent, j));
                parent[ri] = rj;
            }
        }
        for i in 0..k12.len() {
            for j in i + 1..k12.len() {
                let unnamed = !names.contains_key(&k12[i]) && !names.contains_key(&k12[j]);
                let same_name = names.contains_key(&k12[i]) && names.get(&k12[i]) == names.get(&k12[j]);
                if (unnamed || same_name) && dist(k12[i], k12[j]) <= CAMPUS_M {
                    // an unnamed building already attached to a named school stays there
                    let (ri, rj) = (find(&mut parent, i), find(&mut parent, j));
                    let ni = names.contains_key(&k12[ri]);
                    let nj = names.contains_key(&k12[rj]);
                    if ri != rj && !(ni && nj && !same_name) {
                        if ni {
                            parent[rj] = ri;
                        } else {
                            parent[ri] = rj;
                        }
                    }
                }
            }
        }
        let mut groups: BTreeMap<usize, Vec<i32>> = BTreeMap::new();
        for (i, &bld) in k12.iter().enumerate() {
            let r = find(&mut parent, i);
            groups.entry(r).or_default().push(bld);
        }
        let mut campuses = vec![];
        for (_, mut bs) in groups {
            bs.sort();
            let caps: Vec<i32> = bs.iter().map(|&x| b.cap.data[x as usize].max(0)).collect();
            let maxcap = *caps.iter().max().unwrap();
            let cap: i64 = caps.iter().filter(|&&c| c * 10 >= maxcap).map(|&c| i64::from(c)).sum();
            let main = *bs.iter().zip(&caps).max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))).unwrap().0;
            let name = bs.iter().find_map(|x| names.get(x).cloned()).unwrap_or_else(|| format!("school {main}"));
            let general = bs.iter().all(|x| names.get(x).is_none_or(|n| is_general(n)));
            let ages = if general {
                (5, 18)
            } else {
                bs.iter()
                    .filter_map(|x| names.get(x).and_then(|n| ages_from_name(n)))
                    .fold((18, 5), |a, r| (a.0.min(r.0), a.1.max(r.1)))
            };
            // a school the map drew only as a point gets a 400 m2 stand-in building (capacity
            // 400 / 6 = 66, one floor: osm_build.py); its real size is unknown, so enrollment
            // uses a typical Texas campus of its grades (shelter capacity stays the building's)
            let estimated =
                bs.iter().all(|&x| b.cap.data[x as usize] == POINT_SCHOOL_CAP && b.floors.data[x as usize] == 1);
            let cap = if estimated { typical_enrollment(ages, general) } else { cap };
            let proxy = (prof.seat_share * cap as f64).floor() as u32;
            let staff_space = staff_space(prof, proxy);
            let seats = proxy.saturating_sub(staff_space);
            let excluded = (seats < prof.min_class)
                .then(|| format!("{seats} seats after staff space: cannot seat one class of {}", prof.min_class));
            campuses.push(Campus {
                main,
                buildings: bs,
                name,
                ages,
                general,
                seats: if excluded.is_some() { 0 } else { seats },
                staff_space,
                enrolled: 0,
                excluded,
                estimated,
            });
        }
        campuses.sort_by_key(|c| c.main);
        let water_plant = find_plant(world, &pois);
        let centers = (0..n as i32)
            .filter(|&i| {
                b.r#type.data[i as usize] == btype::CHURCH
                    && b.cap.data[i as usize] >= prof.center_min_cap
                    && i != water_plant
            })
            .map(|i| Center {
                building: i,
                seats: ((prof.center_seat_share * f64::from(b.cap.data[i as usize])).floor() as u32)
                    .min(prof.center_max_seats),
                enrolled: 0,
            })
            .filter(|c| c.seats > 0)
            .collect();
        Catalog { campuses, centers, colleges, water_plant, pois, names }
    }
}

/// Staff room reserved on a campus of `proxy` places: teachers, support and before/after-school
/// staff at the profile's ratios, plus two for rounding (so a campus that seats one class can
/// always staff it).
pub fn staff_space(prof: &SchedProfile, proxy: u32) -> u32 {
    let frac = 1.0 / prof.teacher_ratio
        + 1.0 / prof.support_ratio
        + (prof.before_care_share + prof.after_care_share) / f64::from(prof.extended_ratio);
    (f64::from(proxy) * frac).ceil() as u32 + 2
}

/// `utilities.py::_find_plant`, deterministic (no draws). Distances in f64.
fn find_plant(world: &World, pois: &BTreeMap<String, i32>) -> i32 {
    if let Some(&b) = pois.get("water_plant") {
        return b;
    }
    let Some(seat) = world.towns.iter().find(|t| t.seat || t.name == world.seat).or(world.towns.first()) else {
        return -1;
    };
    let wc = crate::geo::map::water_cell(world);
    let deep = &world.deep;
    let (ny, nx) = (deep.shape[0], deep.shape[1]);
    let mut best: Option<(f64, f64, f64)> = None;
    for iy in 0..ny {
        for ix in 0..nx {
            if deep.data[iy * nx + ix] {
                let (lx, ly) = ((ix as f64 + 0.5) * wc, (iy as f64 + 0.5) * wc);
                let d2 = (lx - seat.x).powi(2) + (ly - seat.y).powi(2);
                if best.is_none_or(|b| d2 < b.0) {
                    best = Some((d2, lx, ly));
                }
            }
        }
    }
    let (mut lx, mut ly) = (seat.x, seat.y);
    if let Some((_, x, y)) = best {
        if (x - seat.x).len_to(y - seat.y) <= 20000.0 {
            (lx, ly) = (x, y);
        }
    }
    let taken: std::collections::BTreeSet<i32> = world.pois.0.iter().map(|(_, b)| *b as i32).collect();
    let b = &world.b;
    let n = world.n_b as i32;
    let pick = |ok: &dyn Fn(i8) -> bool| {
        (0..n)
            .filter(|&i| ok(b.r#type.data[i as usize]) && !taken.contains(&i))
            .map(|i| ((f64::from(b.x.data[i as usize]) - lx).len_to(f64::from(b.y.data[i as usize]) - ly), i))
            .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1)))
            .map(|x| x.1)
    };
    pick(&|t| matches!(t, btype::FACTORY | btype::OFFICE | btype::STORE))
        .or_else(|| pick(&|t| !matches!(t, btype::BUNKER | btype::DOCK | btype::SHED)))
        .unwrap_or(-1)
}
