//! What happened where: the lines of the run's log that leave something behind on the ground, in a
//! street or in a house, each as a small plain record.
//!
//! The log is the only source. So a run that is opened again has the same marks as one that was played
//! through, a place keeps its marks whoever looked and whoever has left since, and none of them comes
//! of time alone. What each looks like is made up by whoever draws it (`proto::scars`).

use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use sim_core::history::View;
use sim_core::observe::Event;
use sim_core::save::error::SaveError;
use sim_core::tick::Run;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum What {
    /// Somebody was bitten or scratched.
    Bitten,
    /// Somebody died by violence, or in a wreck.
    Died,
    /// Somebody died of a bite, there where they lay.
    Turned,
    /// Somebody dead got up.
    Rose,
    /// The undead were put down here: `n` of them.
    Fought,
    /// Shots fell: `n`.
    Shots,
    /// A building was broken into; `n`: how many pressed on it.
    Breached,
    /// A crowd of `n` stood about a building.
    Besieged,
    /// The car `who` was left on the road by `n` people.
    LeftCar,
    /// The car `who` was wrecked.
    Crashed,
    /// A shop was emptied.
    Emptied,
    Roadblock,
    /// The undead came through a roadblock.
    Overrun,
    /// A shelter was opened, and was lost.
    Shelter,
    ShelterFell,
    /// Heavy rain all over the county.
    Storm,
    /// People came back to live or work here.
    CameBack,
    /// The streets of a town were cleared, by the Guard or by crews.
    Cleared,
    /// The Guard stood here.
    Guard,
    /// Somebody died with no fight: of hunger, thirst, an illness or a wound gone bad, or of a bite (then
    /// `Turned` comes next).
    Perished,
    /// `n` of those who live here left it in a hurry, `who` leading them.
    Fled,
    /// Somebody has left the county for good.
    Left,
    /// The outbreak is over in all the county.
    AllClear,
    /// `n` 1: on fire, 2: burnt down. The engine knows no fire: this is in staged scenes alone.
    Burnt,
}

/// One thing that left something behind.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    pub t: i32,
    pub what: What,
    /// m; of a building if the log says no more.
    pub x: f32,
    pub y: f32,
    /// The building it was in, or -1.
    pub b: i32,
    /// The room, by [`room`] of its name; 0: not said.
    pub room: u32,
    /// Whom or which car it is about, or -1.
    pub who: i32,
    pub n: u16,
    /// The floor of the building, or -1: not said.
    pub floor: i8,
}

/// A room's name as a number.
pub fn room(name: &str) -> u32 {
    name.bytes().fold(0x811c_9dc5, |h: u32, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193)).max(1)
}

const KINDS: [&str; 30] = [
    "abandon_car",
    "all_clear",
    "back_to_school",
    "back_to_work",
    "bitten",
    "breach",
    "brute_breach",
    "combat",
    "crash",
    "death",
    "escaped",
    "guard_in",
    "home_again",
    "horde_siege",
    "leaves_home",
    "place_opens",
    "place_resumes",
    "put_down_turning",
    "raid",
    "refuge_fell",
    "refuge_named",
    "restored",
    "roadblock_overrun",
    "roadblocks",
    "rose",
    "scratched",
    "shelves_empty",
    "storm",
    "town_retaken",
    "turned",
];

/// Whether lines of this kind leave a mark.
pub fn leaves(kind: &str) -> bool {
    KINDS.binary_search(&kind).is_ok()
}

fn kind_of(line: &str) -> Option<&str> {
    let at = line.find("\"k\":\"")? + 5;
    line[at..].split('"').next()
}

/// What a line leaves behind. `place`: where a building is.
///
/// Of a fight the `combat` line alone is read. It is there for each one, with its place, its floor and
/// which of the undead went down. `fight` tells of some of them again. `kill` tells who did it and in
/// which building they stood: whom they shot from a window lies outside, nobody knows where.
pub fn read(e: &Event, place: &dyn Fn(usize) -> Option<(f32, f32)>, out: &mut Vec<Mark>) {
    let num = |k: &str| e.says[k].as_f64();
    let b = num("bld").map_or(-1, |b| b as i32);
    let at = num("x").zip(num("y")).map(|p| (p.0 as f32, p.1 as f32));
    let Some((x, y)) = at
        .or_else(|| place(usize::try_from(b).ok()?))
        .or(["storm", "all_clear"].contains(&e.kind.as_str()).then_some((0.0, 0.0)))
    else {
        // (roadblocks have a list of places, and of a kill in the open the log does not say where)
        for p in e.says["posts"].as_array().into_iter().flatten() {
            if let (Some(x), Some(y)) = (p[0].as_f64(), p[1].as_f64()) {
                let (x, y) = (x as f32, y as f32);
                out.push(Mark { t: e.t as i32, what: What::Roadblock, x, y, b: -1, room: 0, who: -1, n: 1, floor: -1 });
            }
        }
        return;
    };
    let count = |k: &str| num(k).map_or(0, |n| n.clamp(0.0, 60_000.0) as u16);
    let id = |k: &str| num(k).map_or(-1, |n| n as i32);
    let mut put = |what: What, who: i32, n: u16| {
        let room = e.says["room"].as_str().map_or(0, room);
        let floor = num("fl").filter(|_| b >= 0).map_or(-1, |f| f.clamp(0.0, 100.0) as i8);
        out.push(Mark { t: e.t as i32, what, x, y, b, room, who, n, floor });
    };
    match e.kind.as_str() {
        // (those who were bitten before it began were so somewhere else)
        "bitten" if num("z").is_none_or(|z| z < 0.0) => {}
        "bitten" | "scratched" => put(What::Bitten, id("a"), 1),
        "death" => match e.says["cause"].as_str() {
            Some("killed by the undead" | "killed by the living" | "car crash") => put(What::Died, id("a"), 1),
            _ => put(What::Perished, id("a"), 1),
        },
        "escaped" => put(What::Left, id("a"), 1),
        "all_clear" => put(What::AllClear, -1, 1),
        "turned" => put(What::Turned, id("a"), 1),
        "rose" => put(What::Rose, id("a"), 1),
        "put_down_turning" => put(What::Fought, id("b"), 1),
        "combat" => {
            let of = |k: &str| e.says[k].as_array().map_or(&[][..], |v| &v[..]);
            // (those shot from afar went down somewhere else)
            let down = of("z").iter().filter(|z| z[2] == "down").count();
            if down > 0 && e.says["ph"] == "close" {
                put(What::Fought, -1, down as u16);
            }
            let shots: f64 = of("p").iter().filter_map(|p| p[2].as_f64()).sum();
            if shots > 0.0 {
                put(What::Shots, -1, shots.min(60_000.0) as u16);
            }
        }
        // (where the door or window is that gave, if the log has it: before engine 9 it had not)
        "breach" => {
            put(What::Breached, -1, count("pressure"));
            if let (Some((x, y)), Some(m)) = (num("at_x").zip(num("at_y")), out.last_mut()) {
                (m.x, m.y) = (x as f32, y as f32);
            }
        }
        "brute_breach" => put(What::Breached, -1, count("n")),
        "horde_siege" => put(What::Besieged, -1, count("n")),
        "leaves_home" => put(What::Fled, id("a"), count("n")),
        "abandon_car" => put(What::LeftCar, id("v"), count("n")),
        "crash" => put(What::Crashed, id("v"), 1),
        "shelves_empty" | "raid" => put(What::Emptied, -1, 1),
        "roadblock_overrun" => put(What::Overrun, -1, 1),
        "refuge_named" => put(What::Shelter, -1, 1),
        "refuge_fell" => put(What::ShelterFell, -1, count("n_inside")),
        "storm" => put(What::Storm, -1, 1),
        "home_again" | "restored" | "back_to_work" | "back_to_school" => put(What::CameBack, -1, 1),
        "place_opens" | "place_resumes" => put(What::Cleared, -1, 1),
        "town_retaken" => put(What::Cleared, -1, 1),
        "guard_in" => put(What::Guard, -1, 1),
        _ => {}
    }
}

/// All there were up to some moment, in the order they happened. A copy costs nothing: what is there
/// never changes, and each copy knows how much of it was there in its own time.
#[derive(Debug, Clone, Default)]
pub struct Marks {
    all: Arc<RwLock<Vec<Mark>>>,
    n: usize,
}

impl Marks {
    pub fn len(&self) -> usize {
        self.n
    }

    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// Whether the other is the same row at another moment.
    pub fn same(&self, o: &Marks) -> bool {
        Arc::ptr_eq(&self.all, &o.all)
    }

    /// Those from the `from`th on.
    pub fn since(&self, from: usize) -> Vec<Mark> {
        let all = self.all.read().unwrap_or_else(PoisonError::into_inner);
        all.get(from..self.n).map(<[Mark]>::to_vec).unwrap_or_default()
    }

    /// Only the newest copy may be added to.
    pub fn add(&mut self, new: &[Mark]) {
        let mut all = self.all.write().unwrap_or_else(PoisonError::into_inner);
        debug_assert_eq!(all.len(), self.n, "added to in the middle");
        all.extend_from_slice(new);
        self.n = all.len();
    }
}

/// Notes them while a run is played.
#[derive(Default)]
pub struct Noter {
    pub marks: Marks,
    /// Lines of the log seen.
    lines: i64,
}

fn places(run: &Run) -> impl Fn(usize) -> Option<(f32, f32)> + '_ {
    let w = &run.sim().world.b;
    |b| Some((*w.x.data.get(b)?, *w.y.data.get(b)?))
}

impl Noter {
    /// Everything up to now, from the past that was kept.
    pub fn recall(&mut self, past: View, run: &Run) -> Result<(), SaveError> {
        let mut new = vec![];
        past.since(0, leaves)?.iter().for_each(|e| read(e, &places(run), &mut new));
        self.marks = Marks::default();
        self.marks.add(&new);
        self.lines = run.sim().log.n;
        Ok(())
    }

    /// After every tick, before the run is saved.
    pub fn note(&mut self, run: &Run) {
        let held = &run.snap.meta.events;
        let n = run.sim().log.n;
        let new = (n - std::mem::replace(&mut self.lines, n)).clamp(0, held.len() as i64) as usize;
        let mut out = vec![];
        for l in &held[held.len() - new..] {
            if let Some(e) = kind_of(l).filter(|k| leaves(k)).and_then(|_| Event::read(0, l)) {
                read(&e, &places(run), &mut out);
            }
        }
        if !out.is_empty() {
            self.marks.add(&out);
        }
    }
}

/// How many of each there are: for tests and tools.
pub fn tally(m: &Marks) -> HashMap<What, usize> {
    let mut out = HashMap::new();
    m.since(0).iter().for_each(|m| *out.entry(m.what).or_default() += 1);
    out
}

#[cfg(test)]
mod tests {
    use super::{read, What};
    use sim_core::observe::Event;

    #[test]
    fn a_fight_leaves_what_was_done_in_it_and_no_more() {
        let all = |line: &str| {
            let mut out = vec![];
            read(&Event::read(0, line).unwrap(), &|_| Some((1.0, 2.0)), &mut out);
            out.iter().map(|m| (m.what, m.n, m.b, m.floor)).collect::<Vec<_>>()
        };
        let left = |ph: &str, fired: &str, z: &str| {
            all(&format!(
                "{{\"t\":7,\"k\":\"combat\",\"ph\":\"{ph}\",\"people\":[3,4],\
                 \"p\":[[3,\"rifle\",{fired},null,null,null,null],[4,\"axe\",null,1,1,null,null]],\
                 \"z\":[[8,null,{z},[4],null,null],[9,null,\"crippled\",null,null,null]],\
                 \"bld\":5,\"fl\":1,\"x\":1,\"y\":2}}"
            ))
        };
        assert_eq!(left("close", "12", "null"), [(What::Shots, 12, 5, 1)]);
        assert_eq!(left("close", "null", "null"), []);
        assert_eq!(left("close", "null", "\"down\""), [(What::Fought, 1, 5, 1)]);
        // (whoever went down far off lies where the log does not say)
        assert_eq!(left("shoot", "2", "\"down\""), [(What::Shots, 2, 5, 1)]);
        // the same told again, and who did it from where, put nothing anywhere
        assert_eq!(all("{\"t\":7,\"k\":\"fight\",\"n\":9,\"down\":3,\"shots\":4,\"bld\":5,\"x\":1,\"y\":2}"), []);
        assert_eq!(all("{\"t\":7,\"k\":\"kill\",\"a\":3,\"n\":2,\"bld\":5}"), []);
    }

    #[test]
    fn every_death_is_one_and_who_got_away_is_not() {
        let left = |more: &str| {
            let line = format!("{{\"t\":7,\"a\":4,\"x\":1.0,\"y\":2.0,{more}}}");
            let mut out = vec![];
            read(&Event::read(0, &line).unwrap(), &|_| None, &mut out);
            out.iter().map(|m| (m.what, m.who)).collect::<Vec<_>>()
        };
        let of = |cause: &str| left(&format!("\"k\":\"death\",\"cause\":\"{cause}\""));
        for cause in ["killed by the undead", "killed by the living", "car crash"] {
            assert_eq!(of(cause), [(What::Died, 4)], "{cause}");
        }
        for cause in ["turned", "starved", "dehydration", "infected wound", "untreated illness"] {
            assert_eq!(of(cause), [(What::Perished, 4)], "{cause}");
        }
        assert_eq!(left("\"k\":\"turned\""), [(What::Turned, 4)]);
        assert_eq!(left("\"k\":\"escaped\""), [(What::Left, 4)]);
    }

    #[test]
    fn kinds_are_in_order() {
        assert!(super::KINDS.is_sorted());
    }
}
