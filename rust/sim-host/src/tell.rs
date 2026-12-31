//! A line of the log as a sentence. What it says is what the log says (`zombiesim/viewer/server.py`
//! is where most of the wording comes from); a line that is only of use to whoever tunes the
//! engine has no sentence.

use serde_json::Value;
use sim_core::history::kinds::role;
use sim_core::history::{Facts, What};
use sim_core::observe::Event;

/// Kinds whose `note` is the sentence.
const NOTED: [&str; 15] = [
    "alert",
    "blackouts",
    "cordon",
    "cordon_lifted",
    "fuel_delivery",
    "generator_dry",
    "guard_out",
    "outside",
    "outside_staff",
    "plant_off",
    "plant_on",
    "power_out",
    "reports",
    "roadblocks",
    "storm",
];

/// The name of `p` in what is said of `e`: with their age where it names another of the same name (a father
/// and his son).
pub(crate) fn person_in(f: &Facts, e: &Event, p: i64) -> String {
    let full = f.person(p);
    let persons =
        e.says.as_object().into_iter().flatten().filter(|(k, _)| role(&e.kind, k) == Some(Some(What::Person)));
    let mut all = persons.flat_map(|(_, v)| v.as_array().map_or(std::slice::from_ref(v), Vec::as_slice));
    if all.any(|v| v.as_i64().is_some_and(|q| q >= 0 && q != p && f.person(q) == full)) {
        return format!("{full} ({})", f.age[p as usize]);
    }
    full
}

struct Say<'a> {
    f: &'a Facts,
    e: &'a Event,
}

impl Say<'_> {
    fn n(&self, k: &str) -> Option<i64> {
        self.e.says[k].as_i64().or_else(|| self.e.says[k].as_f64().map(|x| x.round() as i64))
    }
    fn s(&self, k: &str) -> &str {
        self.e.says[k].as_str().unwrap_or_default()
    }
    fn yes(&self, k: &str) -> bool {
        self.e.says[k] == true
    }
    fn person(&self, p: i64) -> String {
        person_in(self.f, self.e, p)
    }
    /// Whoever `k` names.
    fn p(&self, k: &str) -> String {
        self.n(k).filter(|&p| p >= 0).map_or("someone".into(), |p| self.person(p))
    }
    fn all(&self, k: &str) -> Vec<i64> {
        self.e.says[k].as_array().into_iter().flatten().filter_map(Value::as_i64).collect()
    }
    fn names(&self, who: &[i64]) -> String {
        names(&|p| self.person(p), who, 3)
    }
    fn b(&self, k: &str) -> String {
        self.n(k).filter(|&b| b >= 0).map_or(self.near(), |b| self.f.building(b))
    }
    /// Where it was, by what is near.
    fn near(&self) -> String {
        match (self.e.says["x"].as_f64(), self.e.says["y"].as_f64()) {
            (Some(x), Some(y)) => self.f.place(x, y),
            _ => "a place nobody noted".into(),
        }
    }
    /// " in the kitchen at a house in Drane", as far as it is known.
    fn at(&self) -> String {
        let room = self.s("room");
        let room = if room.is_empty() { String::new() } else { format!(" in the {room}") };
        if self.n("bld").is_some_and(|b| b >= 0) {
            return format!("{room} at {}", self.b("bld"));
        }
        if self.e.says["x"].is_number() {
            let near = self.near();
            return if near.contains(" km ") { format!(", {near}") } else { format!(" in {near}") };
        }
        room
    }
    /// "himself" or "herself", of whoever it tells of.
    fn own(&self) -> &'static str {
        match self.n("a").and_then(|p| self.f.male.get(p as usize)) {
            Some(true) => "himself",
            Some(false) => "herself",
            None => "themselves",
        }
    }
    /// By one of the undead: by whom, if it is known who that was.
    fn biter(&self) -> String {
        let known = self.n("zp").filter(|&p| p >= 0);
        known.map_or(NOBODY_HERE.into(), |p| format!("what had been {}", self.person(p)))
    }
}

/// One of the undead who was nobody in the county: they walked in.
pub const NOBODY_HERE: &str = "one of the undead, a stranger here";

/// "Ada Boone, Tom Boone and 3 others".
fn names(person: &dyn Fn(i64) -> String, who: &[i64], most: usize) -> String {
    let of = |p: &[i64]| p.iter().map(|&p| person(p)).collect::<Vec<_>>();
    match who {
        [] => "nobody".into(),
        [one] => person(*one),
        _ if who.len() <= most + 1 => {
            let (last, rest) = who.split_last().expect("two or more");
            format!("{} and {}", of(rest).join(", "), person(*last))
        }
        _ => format!("{} and {} others", of(&who[..most]).join(", "), who.len() - most),
    }
}

fn upper(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |a| a.to_uppercase().chain(c).collect())
}

fn many(n: i64, one: &str, more: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {more}")
    }
}

/// Who has the wound that a line like [`sentence`]'s "hides the bite" speaks of; none, where it speaks of none.
pub fn has_the_wound(e: &Event) -> Option<i64> {
    match e.kind.as_str() {
        "recognised_bite" => e.says["b"].as_i64(),
        "conceal" | "confess" | "realises_bite" | "isolate" | "exiled" | "turned_back" => e.says["a"].as_i64(),
        _ => None,
    }
}

/// The same line where the wound was no bite, but a scratch.
pub fn of_a(wound: &str, line: &str) -> String {
    line.replace("the bite", &format!("the {wound}"))
}

/// `all`: also what gives away more than anyone in the story knows.
pub fn sentence(f: &Facts, e: &Event, all: bool) -> Option<String> {
    let s = Say { f, e };
    let (a, b) = (s.p("a"), s.p("b"));
    let bld = || s.b("bld");
    let name = || if s.s("name").is_empty() { bld() } else { s.s("name").to_string() };
    let people = s.all("people");
    let one = people.len() < 2;
    let crowd = || if people.is_empty() { a.clone() } else { s.names(&people) };
    let (are, go) = (|| if one { "is" } else { "are" }, || if one { "goes" } else { "go" });
    let text = match e.kind.as_str() {
        "strain" if all => format!("The strain: {}", s.s("text")),
        k if NOTED.contains(&k) && !s.s("note").is_empty() => format!("{}.", s.s("note").trim_end_matches('.')),

        // the county
        // (how it began is for the player to find out)
        "outbreak" | "walked_in" if f.riddle && !all => return None,
        "start" if s.n("a").is_none() => {
            return (s.s("note") == "an ordinary day").then(|| "An ordinary day begins.".into());
        }
        "outbreak" => match s.s("origin") {
            "closed_doors" => {
                let n = s.n("n").unwrap_or(0);
                format!("Behind closed doors, {n} people carry a bite and think nothing of it.")
            }
            "one_shift" => {
                format!("Somewhere, {} people at work together carry a bite and say nothing.", s.n("n").unwrap_or(0))
            }
            "county_line" => "Something is wrong in the next county, and it is coming here on foot.".into(),
            "patient_zero" => "One person in the county carries it, and does not know.".into(),
            _ if s.n("a").is_none() => return None,
            _ => format!("An ambulance brings {a} into {} with a fever and a bite on the forearm.", bld()),
        },
        "walked_in" => format!("{} undead walk in over the county line by {}.", s.n("n").unwrap_or(0), s.s("exit")),
        "start" => format!("An ambulance brings {a} into {} with a fever and a bite on the forearm.", bld()),
        "all_clear" => "The state calls the outbreak contained. The relief trucks come in.".into(),
        "sweep" => {
            let n = s.n("streets").unwrap_or(0) + s.n("houses").unwrap_or(0);
            if n == 0 {
                return None;
            }
            match (s.n("volunteers").unwrap_or(0), s.s("place")) {
                (_, "") => format!("Guard patrols put down {n} of the undead."),
                (0, at) => format!("Guard patrols put down {n} of the undead in and around {at}."),
                (v, at) => format!(
                    "Guard patrols and {} put down {n} of the undead in and around {at}.",
                    many(v, "volunteer", "volunteers")
                ),
            }
        }
        "guard_in" => format!("The Guard crosses the county line at {} to take the county back.", s.s("place")),
        "town_retaken" => format!("The streets of {} are clear. The Guard goes on to {}.", s.s("place"), s.s("to")),
        "water_out" => "The taps run dry.".into(),
        "water_back" => "The water is back on.".into(),
        "radio_station_silent" => "The radio station goes silent.".into(),
        "roadblock_overrun" => format!("A roadblock is overrun after {} hours.", s.n("held_hours").unwrap_or(0)),
        "refuge_named" => format!("The broadcasts name {} as a refuge.", name()),
        "refuge_fell" => match s.n("n_inside").unwrap_or(0) {
            0 => format!("{} falls. Nobody was left inside.", name()),
            n => format!("{} falls with {} still inside.", name(), many(n, "person", "people")),
        },
        "refuge_closed" => format!("{} closes as a refuge.", name()),
        "refuge_toll" => format!(
            "Of the {} who came to {}, {} died and {} survived.",
            s.n("came")?,
            name(),
            s.n("dead")?,
            s.n("alive")?
        ),
        "horde_siege" => format!("{} of the undead lay siege to {}.", s.n("n")?, name()),
        "place_opens" => format!("After quiet days, people in {} begin to go out again.", s.s("place")),
        "place_resumes" => format!("Most people in {} live ordinary days again.", s.s("place")),
        "place_set_back" => format!("{} shuts its doors again: the danger is back.", s.s("place")),
        "school_reopens" => format!("School begins again at {}.", bld()),
        "enclave" => format!("{a} ends up in charge of {} people at {}.", s.n("size")?, bld()),
        "raid" => {
            let dead = s.all("killed").len();
            let toll = if dead > 0 { format!(" {dead} killed.") } else { String::new() };
            format!("Raiders hit {}.{toll}", bld())
        }
        "raid_repelled" => format!("The people at {} fight off a raid.", bld()),
        "raid_planned" => format!("{a} plans a raid on {}.", bld()),
        "raid_turn_back" => format!("The raid on {} turns back.", bld()),
        "bunker" => format!("{a} climbs down into {} and closes the hatch.", bld()),
        "harvest_start" => format!("{a} starts the combine at {}. It can be heard for miles.", bld()),
        "screened" => format!("Screeners find signs of infection on {a} at {}. The party cannot leave.", s.s("exit")),
        "returned" => format!("{a} comes back on foot by {}.", s.s("exit")),
        "turned_outside" => format!("{a} turns, beyond the county line ({}).", s.s("exit")),
        "bitten_outside" => format!("{a} is bitten on the journey beyond {}.", s.s("exit")),

        // the undead
        // (one of the first: what bit them, and where, nobody saw)
        "bitten" if s.n("z").is_none_or(|z| z < 0) => format!("{a} carries a bite, and thinks nothing of it."),
        "bitten" => format!("{a} is bitten by {}{}.", s.biter(), s.at()),
        // (that it carries nothing nobody knows yet)
        "bite_clean" if !all => format!("{a} is bitten by {}{}.", s.biter(), s.at()),
        "bite_clean" => format!("{a} is bitten by {}{}. It carries nothing.", s.biter(), s.at()),
        "scratched" => format!("{a} is scratched on the {} by {}.", s.s("part"), s.biter()),
        "turned" if s.n("put_down_by").is_some_and(|w| w >= 0) => format!("{a} dies{}.", s.at()),
        "turned" => format!("{a} dies{} and gets back up.", s.at()),
        // (killed before: their death has a line of its own)
        "rose" => format!("{a} gets back up{}.", s.at()),
        // (told by "turned")
        "death" if s.s("cause") == "turned" => return None,
        "death" => format!("{a} dies{}: {}.", s.at(), s.s("cause")),
        "drowned" => format!("{} drown{}.", many(s.n("n")?, "person", "people"), s.at()),
        "breach" => {
            let n = s.n("n_inside").unwrap_or(0);
            if n == 0 {
                return None;
            }
            format!("The undead break into {} with {} inside.", name(), many(n, "person", "people"))
        }
        "held_off" => format!("{} hold off {} of the undead{}.", s.names(&s.all("people")), s.n("n")?, s.at()),
        "special_down" => format!("{} put down a {}{}.", s.names(&s.all("people")), s.s("kind"), s.at()),
        "put_down_turning" => {
            let male = s.n("b").and_then(|p| f.male.get(p as usize)).copied();
            let turns = male.map_or("they turn", |m| if m { "he turns" } else { "she turns" });
            format!("{a} puts {b} down as {turns}{}.", s.at())
        }
        "went_to_turned" => format!("{a} sees {b} among the undead, and goes to them."),
        // (a toddler takes nothing away from it)
        "understands" if s.n("a").is_some_and(|p| f.age[p as usize] < 4) => return None,
        "understands" => match (s.n("level"), s.s("via")) {
            (Some(3), _) => format!("{a} learns where to hit them: the head, nothing else stops them."),
            (_, "saw_turn") => format!("{a} watches someone die and get up again, and understands."),
            _ => format!("{a} knows now to keep well clear of them."),
        },
        "learn_rule" => format!("{a} works out that the undead follow sound."),

        // a bite and what comes of it
        "conceal" => format!("{a} hides the bite."),
        "confess" => format!("{a} tells {b} about the bite."),
        "fever" => format!("A fever comes over {a}{}.", s.at()),
        "shrugs_off" => format!("{a} tells {} it's only a bite.", s.own()),
        "realises_bite" => format!("{a} understands what the bite means."),
        "recognised_bite" => format!("{a} sees the fever in {b}, and knows the bite for what it is."),
        "isolate" => format!("{a} knows what the bite means, and shuts {} away{}.", s.own(), s.at()),
        "locked_away" if s.n("a") == s.n("b") => format!("{a} locks {} away{}.", s.own(), s.at()),
        "locked_away" => format!("{b} locks {a} away{}.", s.at()),
        "exiled" => format!("{b} sends {a} away because of the bite."),
        "sat_with" => format!("{a} sits with {b}, who is burning up."),
        "turned_back" => format!("A deputy finds the bite on {a} at the roadblock."),
        "amputation" => format!("{a} takes off {b}'s {}: the wound had gone too far.", s.s("part")),
        "treated" => format!("{a} treats {b}'s wounds at {}.", bld()),
        "necrosis" => format!("{a}'s {} is dying from the wound.", s.s("part")),
        "gate" if s.yes("ok") => format!("{a} is let in at {}.", bld()),
        "wound_infected" => format!("{a}'s wound in the {} goes bad.", s.s("part")),
        "discharged" => format!("{a} is well enough to leave {}.", bld()),

        // coming and going
        "aware" => match (s.s("how"), s.n("from").filter(|&p| p >= 0)) {
            ("saw", _) => format!("{a} sees it happen, and knows that something is very wrong."),
            ("heard", _) => format!("{a} hears it, and knows that something is very wrong."),
            ("alert", _) => format!("{a} gets the emergency alert."),
            (_, Some(p)) => format!("{a} hears from {} that something is very wrong.", s.person(p)),
            _ => format!("{a} learns that something is very wrong."),
        },
        "escaped" => format!("{a} crosses the county line by {}.", s.s("exit")),
        "walk_out" | "walked_out" => format!("{a} sets out to leave the county on foot."),
        "turned_back_cordon" => format!("{a} reaches the county line ({}) and is turned back.", s.s("exit")),
        "offroad" => format!("{a} turns off the jammed road and drives across the fields."),
        "abandon_car" => format!("{a} leaves the car and goes on foot."),
        "out_of_fuel" => format!("{a}'s car runs out of fuel."),
        "crash" => format!("Two cars collide{}.", s.at()),
        "boat" => format!("{a} takes a boat across the lake."),
        "drive" => {
            let with = s.n("n").unwrap_or(1) - 1;
            let with = if with > 0 { format!(" with {}", many(with, "other", "others")) } else { String::new() };
            let to = s.n("to").map_or("for the county line".into(), |b| format!("to {}", f.building(b)));
            format!("{a} drives {to}{with}.")
        }
        "reached_refuge" => format!("{a} reaches {}, where the broadcast said to go.", bld()),
        "stranded" => format!("{a} is stranded{}.", s.at()),
        // (a parent, and it was fear)
        "left_behind" if !s.all("afraid").is_empty() => format!("{a} leaves {b} behind, too afraid to wait."),
        "left_behind" => format!("{a} leaves {b} behind: too slow."),
        "kin_stayed" | "kin_went_on" => {
            let own = s.names(&std::iter::once(s.n("a")?).chain(s.all("people")).collect::<Vec<_>>());
            let kids = s.names(&std::iter::once(s.n("b")?).chain(s.all("also")).collect::<Vec<_>>());
            match (e.kind.as_str(), s.all("people").is_empty()) {
                ("kin_stayed", true) => format!("{own} stays behind with {kids}."),
                ("kin_stayed", false) => format!("{own} stay behind with {kids}."),
                // (that it was fear is said where it was so for all of them)
                (_, one) => {
                    let scared = s.all("afraid").len() > s.all("people").len();
                    let does = if one { "goes" } else { "go" };
                    format!("{own} {does} on without {kids}{}.", if scared { ", too afraid to stay" } else { "" })
                }
            }
        }
        "pulled_off" => {
            let off = if s.n("n").unwrap_or(1) > 1 { "the undead" } else { "one of the undead" };
            match s.s("how") {
                "blow" => format!("{a} strikes {off} off {b}."),
                _ => format!("{a} pulls {off} off {b}."),
            }
        }
        "went_down" => format!("{a} is knocked out{}, and lives.", s.at()),
        "waited_for" => format!("{a} waits for {b}, who can't keep up."),
        "help" => format!("{a} gathers {} and leads them out of {}.", s.names(&s.all("people")), bld()),
        "led_out" => format!("{a} leads {b} out."),
        "band_safe" => format!("{a} gets {} people to safety at {}.", s.n("n")?, bld()),
        "broke_away" => format!("{a} breaks out through the undead{}.", s.at()),
        "decoy" => format!("{a} drives at the horde with the horn down, to lead it away."),
        "no_way" => format!("{a} finds no way through."),
        "radio_help" => format!("{a} calls for help on the radio from {}.", bld()),
        "fetch_child" => format!("{a} sets out to fetch {}.", s.p("child")),
        "found_child" => format!("{a} finds {b}."),
        "word_of" | "no_sign" | "stays_waiting" => {
            let young: Vec<i64> = std::iter::once(s.n("b")?).chain(s.all("also")).collect();
            let kids = s.names(&young);
            let (is, has) = if young.len() == 1 { ("is", "has") } else { ("are", "have") };
            match (e.kind.as_str(), s.s("how")) {
                ("no_sign", _) => format!("{a} finds no sign of {kids} at {}.", bld()),
                ("stays_waiting", _) => {
                    let waits = if young.len() == 1 { "waits" } else { "wait" };
                    format!("{a} goes on, and {kids} {waits} at {} for their own people.", bld())
                }
                (_, "phone") => format!("{a} hears over the phone that {kids} {is} at {}.", s.b("to")),
                _ if e.says["out"] == true => format!("{a} hears that {kids} {has} been taken out of the county."),
                _ => format!("{a} hears at {} that {kids} {has} gone on to {}.", bld(), s.b("to")),
            }
        }
        "waits_for_carer" | "child_waiting" => return None,
        "comes_along" => format!("{a} goes along with {}.", s.p("by")),

        // at the door
        "took_in" if s.n("a").is_none() => format!("{b} is taken in at {}.", bld()),
        "took_in" => format!("{a} takes {b} in at {}.", bld()),
        "for_good" => {
            let kids = s.names(&people);
            let whose = match s.s("how") {
                "family" => "They are family, and there is nobody else.",
                "stayed_with" => "They have been living together, and there is nobody else.",
                _ => "There is nobody else.",
            };
            format!("{a} takes {kids} in for good, at {}. {whose}", bld())
        }
        "refused" => format!("{a} turns {b} away from {}.", bld()),
        "turned_from_door" => format!("The undead keep {a} from the door of {}.", bld()),
        "warned_off" => format!("{a} warns {b} off from {}.", bld()),
        "shot_stranger" => format!("{a} shoots at {b} from {}: {}.", bld(), shot(s.s("outcome"))),
        "mistaken" => format!("{a} takes {b} for one of the undead and fires: {}.", shot(s.s("outcome"))),
        "sniped" => return None,

        // a group and its people
        "group_formed" => {
            let n = s.all("members").len() as i64;
            if n < 3 || s.s("kind") == "family" {
                return None;
            }
            format!("{a} leads a group of {n}.")
        }
        "new_leader" => match (s.n("old"), s.s("why")) {
            (Some(o), "died") => format!("{a} takes charge: {} is dead.", s.person(o)),
            (Some(o), "away") => format!("{a} takes the lead while {} is away.", s.person(o)),
            (Some(o), "left") => format!("{a} takes the lead from {}.", s.person(o)),
            (Some(o), "grown") => format!("{a} takes charge in place of {}.", s.person(o)),
            _ => format!("{a} takes charge."),
        },
        "group_leave" if s.s("why") == "went for their child" => {
            format!("{a} leaves the group to look for a child of the family.")
        }
        "group_leave" => format!("{a} leaves the group."),
        "rations" => format!("{a} puts everyone at {} on rations.", bld()),
        "stole_food" => format!("{a} takes food from the stores at {}.", bld()),
        "cast_out" => {
            let who = s.all("people");
            let who = if who.is_empty() { a.clone() } else { s.names(&who) };
            format!("{b} throws {who} out of {}.", bld())
        }
        "split" => format!("{a} breaks with {b} and leaves with others."),
        "parted" => match (s.n("left"), s.all("people")) {
            (Some(_), own) if own.is_empty() => format!("{a} leaves the group at {}.", bld()),
            (Some(_), own) => format!("{a} leaves the group at {} with {}.", bld(), s.names(&own)),
            _ => {
                let groups = 1 + s.all("also").len();
                format!("The {} people with {a} break up into {groups} survivor groups{}.", s.n("n")?, s.at())
            }
        },
        "challenge" => format!("{a} challenges {b} for the lead."),
        "succession" => format!("{a} takes over from {}.", s.p("old")),
        "vote" => format!("The group at {} votes.", bld()),
        "rules" => format!("{a} sets rules: no talking after dark, lamps out."),
        "breakdown" => match s.s("how") {
            "scream" => format!("{a} can't take any more, and starts screaming."),
            "walk_off" => format!("{a} can't take any more, and walks out alone."),
            "binge" => format!("{a} breaks into the stores in the night."),
            _ => format!("{a} breaks down."),
        },
        "brawl" => format!("{a} and {b} come to blows{}.", s.at()),
        "talked_down" => format!("{a} talks {b} down."),
        "shelves_empty" => format!("The shelves are bare{}.", s.at()),

        // the heart
        "grief" => {
            let dear = if s.yes("partner") { ", their partner" } else { "" };
            match s.n("heard").filter(|&p| p >= 0) {
                Some(by) => format!("{a} hears from {} that {b}{dear} is dead.", s.person(by)),
                None => format!("{a} loses {b}{dear}."),
            }
        }
        "guilt" => match s.n("heard") {
            Some(by) if by >= 0 => {
                format!("{a} hears from {} that {b} is dead, and can't forgive {}.", s.person(by), s.own())
            }
            Some(_) => format!("{a} finds out that {b} is dead, and can't forgive {}.", s.own()),
            None => format!("{a} can't forgive {} over {b}.", s.own()),
        },
        "bond" => format!("{a} and {b} have become close."),
        "bond_broken" => format!("{a} no longer trusts {b}."),
        "together" => format!("{a} and {b} are together now."),
        "with_partner" => format!("{a} goes to be with {b}."),
        "breakup" => format!("{a} and {b} have parted."),

        // ordinary days
        "home_again" => format!("{} {} home again.", crowd(), are()),
        "back_to_work" => format!("{} {} back to work at {}.", crowd(), go(), bld()),
        "back_to_school" => format!("{} {} back to school.", crowd(), go()),
        "set_back" => format!("{} {} indoors again: the danger is back.", crowd(), if one { "stays" } else { "stay" }),
        "scavenged" if s.s("source") == "well" => format!("{a} fills jugs at the well by {}.", bld()),
        "scavenged" => {
            let got: Vec<&str> =
                ["food", "water", "meds", "ammo"].into_iter().filter(|k| s.n(k).is_some_and(|n| n > 0)).collect();
            if got.is_empty() {
                return None;
            }
            format!("{a} takes {} from {}.", got.join(" and ").replace("meds", "medicine"), bld())
        }
        "decide" => format!("{a} decides to {}.", choice(s.s("pick"))?),
        k if all => format!("[{k}] {}", e.says),
        _ => return None,
    };
    Some(upper(&text))
}

fn shot(outcome: &str) -> &'static str {
    match outcome {
        "dead" => "dead",
        "down" => "badly hurt",
        "maimed" => "a limb shattered",
        "hit" => "wounded",
        _ => "missed",
    }
}

/// A choice (`decide::action_name`) as what someone decides to do.
fn choice(pick: &str) -> Option<&'static str> {
    Some(match pick {
        "stay" => "stay where they are",
        "fortify" => "bar the doors",
        "reunite" => "find their family",
        "evacuate" => "leave the county",
        "flee" => "run",
        "fight" => "fight",
        "hide" => "hide",
        "scavenge" | "forage" => "look for supplies",
        "seek_medical" => "get medical help",
        "seek_safe" => "look for somewhere safe",
        "go_rural" => "head for the country",
        "help" => "help the others out",
        "join" => "join others",
        "offroad" => "leave the road",
        "abandon_car" => "leave the car",
        "conceal" => "hide the wound",
        "confess" => "tell of the wound",
        "isolate" => "shut themselves away",
        "leave_group" => "go their own way",
        "raid" => "raid others",
        "treat" => "treat the wounded",
        "rescue" => "go to someone's rescue",
        "lure" => "draw the undead away",
        _ => return None,
    })
}

/// What someone is doing now (`decide::action_name`).
pub fn doing(action: &str) -> &'static str {
    match action {
        "routine" => "Going about an ordinary day",
        "stay" => "Staying put",
        "fortify" => "Barring the doors",
        "reunite" => "Looking for family",
        "evacuate" => "Trying to leave the county",
        "flee" => "Running",
        "fight" => "Fighting",
        "hide" => "Hiding",
        "freeze" => "Frozen with fear",
        "scavenge" | "forage" => "Looking for supplies",
        "seek_medical" => "Looking for medical help",
        "seek_safe" => "Looking for somewhere safe",
        "go_rural" => "Heading for the country",
        "help" => "Helping others out",
        "join" => "Going to join others",
        "lure" => "Drawing the undead away",
        "offroad" => "Driving across the fields",
        "abandon_car" => "Leaving the car",
        "wait_car" => "Waiting in the car",
        "isolate" => "Shut away from the others",
        "conceal" => "Hiding a wound",
        "confess" => "Telling of a wound",
        "follow" => "Following others",
        "leave_group" => "Going their own way",
        "raid" => "Out on a raid",
        "bunker" => "Down in a bunker",
        "treat" => "Treating the wounded",
        "harvest" => "Bringing in the harvest",
        "guard" => "Standing guard",
        "rescue" => "Going to someone's rescue",
        "errand" => "On an errand",
        "approach" => "Coming to a door",
        _ => "",
    }
}
