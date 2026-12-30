//! What a person and their family have been through, told from the record of the run.
//!
//! ```text
//! {"do":"story","id":7}    how things stand, their family, what they have been through
//! {"do":"lines","of":[7,8,9]}  the days of several people side by side: who was with whom, what parted
//!                          them and what befell them. Or "of":"family" | "company" with an "id"
//! {"do":"trace","id":7}    whom the infection came from, one after another, and whom it went on to
//! {"do":"circle","id":7}   everybody they have to do with, by what they are to them
//! {"do":"horde","id":12}   the undead that are together with this one: who they were, when they came
//! {"do":"since","from":300,"people":[7],"buildings":[2],"towns":[0],"county":true}
//!                          what has happened since then to those one keeps an eye on, and to the county
//! {"do":"discover"}        a few people worth following; with "town" those who live in one
//! {"do":"unfolding"}       what is going on right now and is not over: who, what, since when
//! {"do":"anyone","n":5}    a household by lot: someone of it who is alive and in the county
//! ```
//!
//! All but the last two take a "tick": what there was to tell then.
//!
//! A story is a list of beats, the oldest first. Each says what happened (`head`), what the record has
//! of the reason (`why`), and who does not know of it yet (`know`). It is made from a [`View`] alone, so
//! it tells nothing of what comes later. Every beat carries what it rests on (`rests`): lines of the
//! run's log, moves, and news as they were noted. Where the record has no reason, none is given.
//!
//! In the text, `<7|Ada>` is a person and `<b12|a house in Drane>` a building, for whoever shows it to
//! make links of; [`plain`] leaves the words.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::{json, Value};
use sim_core::history::facts::JOBS;
use sim_core::history::kinds::{numbers, role, weight, Weight};
use sim_core::history::view::{Area, Ending, Event, Place, Standing, Stay, Why};
use sim_core::history::{Facts, View, What, FOUND_OUT, WAS_THERE};
use sim_core::save::SaveError;

use crate::proto::folk::{Folk, PALETTE};
use crate::runs::clock;
use crate::tell::{has_the_wound, of_a, person_in, sentence};

mod circle;
pub use circle::circle;
mod playback;
mod report;
mod since;
mod unfolding;
pub use playback::{playback, shade};
pub use report::{report, Town};
pub use since::{since, Kept};
pub use unfolding::unfolding;

type Result<T> = std::result::Result<T, SaveError>;

/// The newest beats of a story; those before are counted.
const MOST: usize = 120;
/// So many ticks apart (three hours) and it is no errand any more.
const LONG: i64 = 36;
const HOUR: i64 = 12;
/// Apart for less than this (a quarter of an hour) nobody would speak of.
const SHORT: i64 = 3;
/// The same thing again within this many ticks is told once.
const AGAIN: i64 = 36;

/// What a beat rests on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rest {
    /// This line of the log.
    Line(u64),
    /// This one went from where they were, or came to where they are, in this tick.
    Move(i64, i64),
    /// (who, when, of whose death): they learned of it.
    News(i64, i64, i64),
    /// This one of the undead was no more after this tick.
    Fell(i64, i64),
    /// This one was in one building from the one tick to the other.
    In(i64, i64, i64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Beat {
    pub t: i64,
    /// The last time of several.
    pub until: i64,
    pub times: usize,
    pub kind: &'static str,
    pub head: String,
    pub why: Vec<String>,
    /// Where they came to, of `why`, when it was not where they had meant to go.
    pub came: String,
    /// Where those who set out came to, as far as it is to be told: with the setting out, or in a line of its own.
    comes: Vec<Arrival>,
    /// Who has not heard of it.
    pub know: String,
    pub big: bool,
    /// Where the infection came from can be asked of this one.
    pub trace: Option<i64>,
    pub at: Option<Place>,
    pub rests: Vec<Rest>,
}

/// When, to which building, who, and what says so of each.
type Came = (i64, i64, Vec<i64>, Vec<Rest>);

/// Some of those who set out together came to a place, in one tick.
#[derive(Debug, Clone, PartialEq)]
struct Arrival {
    t: i64,
    who: Vec<i64>,
    /// When the last of them came, if all who had set out came to this place within a few minutes.
    all: Option<i64>,
    /// As part of the line on the setting out, of all of them and with no time to it ("They come to a farm instead"),
    /// and as a line of its own.
    said: String,
    head: String,
    rests: Vec<Rest>,
}

impl Beat {
    fn new(t: i64, kind: &'static str, head: String) -> Beat {
        let (why, know) = (vec![], String::new());
        Beat {
            t,
            until: t,
            times: 1,
            kind,
            head,
            why,
            came: String::new(),
            comes: vec![],
            know,
            big: false,
            trace: None,
            at: None,
            rests: vec![],
        }
    }

    fn because(mut self, why: impl IntoIterator<Item = String>) -> Beat {
        self.why.extend(why.into_iter().filter(|w| !w.is_empty()));
        self
    }

    fn on(mut self, r: impl IntoIterator<Item = Rest>) -> Beat {
        self.rests.extend(r);
        self
    }

    fn big(self, big: bool) -> Beat {
        Beat { big, ..self }
    }
}

/// The words without the links.
pub fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((a, b)) = rest.split_once('<') {
        out += a;
        let (link, after) = b.split_once('>').unwrap_or((b, ""));
        out += link.split_once('|').map_or(link, |l| l.1);
        rest = after;
    }
    out + rest
}

fn upper(s: String) -> String {
    // (a name in a link has its capital already)
    let mut c = s.chars();
    c.next().map_or(String::new(), |a| a.to_uppercase().chain(c).collect())
}

fn listed(of: &[String]) -> String {
    match of {
        [] => String::new(),
        [a] => a.clone(),
        _ => format!("{} and {}", of[..of.len() - 1].join(", "), of[of.len() - 1]),
    }
}

fn count(n: i64, one: &str, more: &str) -> String {
    match n {
        1 => format!("one {one}"),
        2..=9 => {
            format!("{} {more}", ["two", "three", "four", "five", "six", "seven", "eight", "nine"][n as usize - 2])
        }
        _ => format!("{n} {more}"),
    }
}

/// So many ticks in words.
fn lasting(f: &Facts, ticks: i64) -> String {
    let m = (ticks as f64 * f.tick_min).round() as i64;
    match m {
        ..60 => format!("{m} minutes"),
        60..120 => "an hour".into(),
        120..2880 => count(m / 60, "hour", "hours"),
        _ => count(m / 1440, "day", "days"),
    }
}

/// Tells of `p` ("she"), or with -1 of all by their names.
struct Teller<'a> {
    f: &'a Facts,
    v: View<'a>,
    p: i64,
    /// Those one is on first-name terms with: their household and their family elsewhere.
    kin: Vec<(i64, &'static str)>,
    dev: bool,
    /// The one it tells of goes by their name too: they are one of several.
    named: bool,
    /// Those who are no family of theirs and went through it with them ([`company`]).
    mates: Vec<i64>,
    /// Those whose days are told side by side, if so.
    lanes: Vec<i64>,
    /// It is told as it happens: where they came to is news of its own, and not a word on their setting out.
    live: bool,
}

fn deed(e: &Event, key: &str) -> Option<i64> {
    e.says[key].as_i64()
}

/// Is this how one of the first had it: a bite from before the outbreak, that nobody saw?
fn first_case(e: &Event) -> bool {
    e.kind == "bitten" && deed(e, "z").is_none_or(|z| z < 0)
}

fn pick(e: &Event) -> &str {
    e.says["pick"].as_str().unwrap_or_default()
}

fn list(e: &Event, key: &str) -> Vec<i64> {
    e.says[key].as_array().into_iter().flatten().filter_map(Value::as_i64).collect()
}

/// A choice that means going somewhere: what one does (`she goes`, `they go`).
fn going(pick: &str) -> Option<(&'static str, &'static str)> {
    Some(match pick {
        "flee" => ("runs", "run"),
        "scavenge" | "forage" => ("goes out for supplies", "go out for supplies"),
        "evacuate" => ("sets out to leave the county", "set out to leave the county"),
        "reunite" => ("goes to find family", "go to find family"),
        "seek_medical" => ("goes for medical help", "go for medical help"),
        "seek_safe" => ("goes to look for somewhere safer", "go to look for somewhere safer"),
        "go_rural" => ("heads out into the country", "head out into the country"),
        "rescue" => ("goes to someone's rescue", "go to someone's rescue"),
        "raid" => ("goes out on a raid", "go out on a raid"),
        "join" => ("goes to join others", "go to join others"),
        "lure" => ("goes to draw the undead away", "go to draw the undead away"),
        "leave_group" => ("goes a way of their own", "go their own way"),
        _ => return None,
    })
}

/// The same as something one had rather done, or had not the nerve for.
fn to_do(pick: &str) -> Option<&'static str> {
    Some(match pick {
        "stay" => "staying",
        "flee" => "running",
        "scavenge" | "forage" => "going out for supplies",
        "evacuate" => "leaving the county",
        "reunite" => "going to find family",
        "seek_medical" => "going for medical help",
        "seek_safe" => "looking for somewhere safer",
        "go_rural" => "heading for the country",
        "hide" => "hiding",
        "fight" => "fighting",
        "fortify" => "barring the doors",
        "help" => "helping the others",
        _ => return None,
    })
}

/// What the engine calls a bunker.
const BUNKER: i8 = 22;

/// Lines that are told in some other way, or that say nothing to anyone but whoever tunes the engine.
const TOLD: [&str; 33] = [
    "pulled_off",
    "bitten",
    "bite_clean",
    "scratched",
    "death",
    "turned",
    "rose",
    "grief",
    "decide",
    "combat",
    "fight",
    "errand",
    "errand_end",
    "group_formed",
    "group_join",
    "group_leave",
    "group_end",
    "new_leader",
    "trust",
    "learn",
    "near_miss",
    "owe",
    "scavenged",
    "drive",
    "aware",
    "kill",
    "no_room",
    "armed",
    "with_partner",
    "breach",
    "abandon_car",
    "realises_bite",
    "learn_rule",
];
/// Ticks between two moments of what is told as one fight, and so many strangers got loose in it are something
/// that somebody is known for.
const SAME_FIGHT: i64 = 6;
const MANY_FREED: usize = 4;
/// Lines that count as details and are still worth a beat.
const TELLING: [&str; 5] = ["sat_with", "treated", "refused", "gate", "band_safe"];

impl<'a> Teller<'a> {
    fn new(v: View<'a>, p: i64, dev: bool) -> Teller<'a> {
        let f = v.facts();
        Teller { f, v, p, kin: f.close_to(p), dev, named: false, mates: vec![], lanes: vec![], live: false }
    }

    /// To speak of people with no run at hand but who they are.
    fn silent(v: View<'a>, p: i64) -> Teller<'a> {
        Teller { named: true, ..Teller::new(v, p, false) }
    }

    fn male(&self, q: i64) -> bool {
        self.f.male[q as usize]
    }

    fn she(&self, q: i64) -> &'static str {
        if self.male(q) {
            "he"
        } else {
            "she"
        }
    }

    fn her(&self, q: i64) -> &'static str {
        if self.male(q) {
            "him"
        } else {
            "her"
        }
    }

    fn hers(&self, q: i64) -> &'static str {
        if self.male(q) {
            "his"
        } else {
            "her"
        }
    }

    /// By name: the first name of those who are close.
    fn name(&self, q: i64) -> String {
        let full = self.f.person(q);
        let first = full.split(' ').next().unwrap_or_default().to_string();
        // (those side by side on a page are named alike by everybody on it)
        let near = q == self.p || self.lanes.contains(&q) || self.kin.iter().any(|k| k.0 == q);
        let same = |k: i64| self.f.person(k).split(' ').next() == Some(first.as_str());
        let twice = (q != self.p && self.p >= 0 && same(self.p))
            || self.kin.iter().any(|k| k.0 != q && same(k.0))
            || self.lanes.iter().any(|&k| k != q && same(k));
        // (a father and a son of one name: by how old they are)
        let like = |k: i64| k != q && k >= 0 && self.f.person(k) == full;
        if like(self.p) || self.kin.iter().any(|k| like(k.0)) || self.lanes.iter().any(|&k| like(k)) {
            return format!("<{q}|{full} ({})>", self.f.age[q as usize]);
        }
        format!("<{q}|{}>", if near && !twice { first } else { full })
    }

    /// "she" for whom the story is of, else the name.
    fn who(&self, q: i64) -> String {
        if q == self.p && !self.named {
            self.she(q).into()
        } else {
            self.name(q)
        }
    }

    fn whom(&self, q: i64) -> String {
        if q == self.p && !self.named {
            self.her(q).into()
        } else {
            self.name(q)
        }
    }

    fn whose(&self, q: i64) -> String {
        if q == self.p && !self.named {
            self.hers(q).into()
        } else {
            format!("{}'s", self.name(q))
        }
    }

    fn names(&self, of: &[i64]) -> String {
        listed(&of.iter().map(|&q| self.who(q)).collect::<Vec<_>>())
    }

    /// Those of the family by name, and how many others.
    fn company(&self, of: &[i64]) -> String {
        let near = |q: &i64| self.kin.iter().any(|k| k.0 == *q) || *q == self.p;
        let (kin, rest): (Vec<i64>, Vec<i64>) = of.iter().partition(|q| near(q));
        let mut said: Vec<String> = kin.iter().map(|&q| self.whom(q)).collect();
        match rest.len() {
            0 => {}
            1 | 2 => said.extend(rest.iter().map(|&q| self.name(q))),
            n if kin.is_empty() => said.push(count(n as i64, "other", "others")),
            n => said.push(format!("{n} others")),
        }
        listed(&said)
    }

    /// "her daughter", or nothing for who only lives with them.
    fn tie(&self, of: i64, q: i64) -> Option<String> {
        let kin = if of == self.p { self.kin.clone() } else { self.f.close_to(of) };
        let tie = kin.iter().find(|k| k.0 == q)?.1;
        let word = match (tie, self.male(q)) {
            ("child", true) => "son",
            ("child", false) => "daughter",
            ("parent", true) => "father",
            ("parent", false) => "mother",
            ("sibling", true) => "brother",
            ("sibling", false) => "sister",
            ("grandparent", true) => "grandfather",
            ("grandparent", false) => "grandmother",
            ("grandchild", true) => "grandson",
            ("grandchild", false) => "granddaughter",
            ("household", _) => return None,
            (x, _) => x,
        };
        Some(format!("{} {word}", self.hers(of)))
    }

    fn building(&self, b: i64) -> String {
        format!("<b{b}|{}>", self.f.building(b))
    }

    fn place(&self, p: Place) -> String {
        match p {
            Place::Building(b) => format!("at {}", self.building(b)),
            Place::Outside(x, y) => outdoors(self.f, x, y),
            Place::Vehicle(_, x, y) => format!("in a car{}", outdoors(self.f, x, y).trim_start_matches("outdoors")),
        }
    }

    /// Where a line says it was.
    fn at(&self, e: &Event) -> Option<Place> {
        if let Some(b) = deed(e, "bld").filter(|&b| b >= 0) {
            return Some(Place::Building(b));
        }
        Some(Place::Outside(e.says["x"].as_f64()?, e.says["y"].as_f64()?))
    }

    /// Whether whoever chose this was in a bunker.
    fn below(&self, e: &Event) -> bool {
        let at = deed(e, "a").and_then(|a| self.v.then(e.t).standing(a).ok().flatten()).map(|s| s.place);
        matches!(at, Some(Place::Building(b)) if self.f.b_type.get(b as usize) == Some(&BUNKER))
    }

    fn where_(&self, e: &Event) -> String {
        self.at(e).map_or(String::new(), |p| self.place(p))
    }

    /// By whom, of the undead: "what had been Grace Barnes".
    fn biter(&self, of: i64, e: &Event) -> String {
        match giver(e) {
            None => crate::tell::NOBODY_HERE.into(),
            Some(q) => {
                let tie = self.tie(of, q).map_or(String::new(), |t| format!(", {t}"));
                format!("what had been {}{tie}", self.name(q))
            }
        }
    }

    /// A line in the words of [`sentence`], with links and in this story's manner.
    fn line(&self, e: &Event) -> Option<String> {
        let mut text = sentence_of(self.v, e, false)?;
        let mut put: BTreeSet<(std::cmp::Reverse<usize>, String, String)> = BTreeSet::new();
        for (k, v) in e.says.as_object()? {
            let ids: Vec<i64> = match role(&e.kind, k) {
                Some(Some(What::Person | What::Building)) => numbers(&v.to_string()).filter(|&i| i >= 0).collect(),
                _ => continue,
            };
            for id in ids {
                let (full, link) = if role(&e.kind, k) == Some(Some(What::Building)) {
                    (self.f.building(id), self.building(id))
                } else {
                    let full = person_in(self.f, e, id);
                    let as_told = if id == self.p || full == self.f.person(id) {
                        self.name(id)
                    } else {
                        format!("<{id}|{full}>")
                    };
                    (full, as_told)
                };
                put.insert((std::cmp::Reverse(full.len()), full, link));
            }
        }
        // (marked first and written after: a name may be part of a link)
        for (k, (_, full, _)) in put.iter().enumerate() {
            text = text.replace(full.as_str(), &format!("\u{1}{k}\u{2}"));
        }
        for (k, (_, _, link)) in put.iter().enumerate() {
            text = text.replace(&format!("\u{1}{k}\u{2}"), link);
        }
        let me = format!("{} ", self.name(self.p));
        if self.p >= 0 && !self.named {
            if let Some(rest) = text.strip_prefix(&me) {
                text = format!("{} {rest}", self.she(self.p));
            }
            let own = format!("{}'s ", self.name(self.p));
            text = text.replace(&own, &format!("{} ", self.hers(self.p)));
            // ("takes her in", but "she and Tom")
            let here = self.name(self.p);
            if let Some(at) = text.find(&here).filter(|&at| at > 0 && !text[at + here.len()..].starts_with(" and ")) {
                if !text[..at].ends_with(" and ") && !text[..at].ends_with(", ") {
                    text.replace_range(at..at + here.len(), self.her(self.p));
                }
            }
        }
        Some(upper(text.trim_end_matches('.').to_string()))
    }

    // ------------------------------------------------------------ reasons

    /// What was on the mind of whoever chose this, as far as it bears on the choice.
    fn reasons(&self, e: &Event) -> Vec<String> {
        let w: Vec<f64> = e.says["w"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
        let [close, near, far, pressure, inside, food, water, hunger, thirst, injury, family, ..] = w[..] else {
            return vec![];
        };
        let bitten = w.get(15).is_some_and(|x| *x > 0.0);
        let n = |x: f64| count(x as i64, "of the undead", "of the undead");
        let mut out = vec![];
        let undead = || {
            let is = |x: f64| if x as i64 == 1 { "is" } else { "are" };
            Some(match () {
                _ if close > 0.0 => format!("{} {} right there", n(close), is(close)),
                // (none of them on the same floor, or they were right there; in a bunker nobody can tell)
                _ if inside > 0.0 && self.below(e) => format!("{} {} in the building", n(inside), is(inside)),
                _ if inside > 0.0 => format!("{} {} on another floor", n(inside), is(inside)),
                _ if pressure > 0.0 => format!("{} {} at the walls", n(pressure), is(pressure)),
                _ if near > 0.0 => format!("{} {} within a few hundred meters", n(near), is(near)),
                _ if far > 0.0 => format!("{} {} within a kilometer", n(far), is(far)),
                _ => return None,
            })
        };
        let stores = || {
            let of = |x: f64, what: &str| match x {
                x if x >= 99.0 => None,
                x if x < 0.5 => Some(format!("no {what}")),
                x if x < 3.0 => Some(format!("{what} for {}", count(x.round().max(1.0) as i64, "day", "days"))),
                _ => None,
            };
            let all: Vec<String> = [of(food, "food"), of(water, "water")].into_iter().flatten().collect();
            (!all.is_empty()).then(|| format!("There is {}", listed(&all)))
        };
        let need = match (hunger >= 1.0, thirst >= 0.5) {
            (true, true) => Some("hungry and thirsty"),
            (true, false) => Some("hungry"),
            (false, true) => Some("thirsty"),
            _ => None,
        };
        let a = deed(e, "a").unwrap_or(-1);
        let she = |s: &str| format!("{} {s}", self.who(a));
        match pick(e) {
            "flee" | "hide" | "freeze" | "fight" | "lure" | "fortify" => out.extend(undead()),
            "stay" if scared(e) => out.extend(undead()),
            "scavenge" | "forage" | "raid" => {
                out.extend(need.map(|x| she(&format!("is {x}"))));
                out.extend(stores());
            }
            "seek_safe" | "evacuate" | "go_rural" => {
                out.extend(undead());
                out.extend(stores().filter(|_| food < 1.0 || water < 1.0));
            }
            // (the engine means any child of the household, a younger sister too)
            "reunite" if family >= 2.0 => {
                let own = self.f.close_to(a).iter().any(|k| k.1 == "child" && self.f.age[k.0 as usize] < 18);
                let whose = if own { self.theirs(a) } else { "the family".into() };
                out.push(format!("A child of {whose} is somewhere else"));
            }
            "reunite" if family >= 1.0 => out.push(format!("{} family is somewhere else", self.whose(a))),
            "seek_medical" => {
                out.extend((injury >= 2.0).then(|| she("is hurt")));
                let wound = bitten.then(|| carried(&self.v, a, e.t).ok().flatten()).flatten();
                let scratch = wound.is_some_and(|w| by_nails(&w));
                out.extend(
                    bitten.then(|| she(if scratch { "knows what the scratch means" } else { "knows of the bite" })),
                );
            }
            _ => {}
        }
        // what looked better, and what they had not the nerve for
        if e.says["odd"] == true {
            let best = e.says["opts"][0][0].as_str().filter(|b| *b != pick(e)).and_then(to_do);
            out.extend(best.map(|b| format!("Although {b} looked the better choice")));
        }
        if matches!(pick(e), "freeze" | "hide" | "stay") {
            let cut = e.says["cut"].as_array().into_iter().flatten().filter_map(Value::as_str);
            let cut: Vec<String> = cut.filter_map(to_do).map(str::to_string).take(2).collect();
            if !cut.is_empty() {
                out.push(format!("{} has not the nerve for {}", self.who(a), cut.join(" or ")));
            }
        }
        out.into_iter().map(upper).collect()
    }

    fn theirs(&self, a: i64) -> String {
        match (a == self.p, self.male(a)) {
            (true, true) => "his".into(),
            (true, false) => "hers".into(),
            _ => format!("{}'s", self.name(a)),
        }
    }

    // ------------------------------------------------------------ going and parting

    /// Someone of the family leaves where they were at `t`: with whom, for what.
    fn leaves(&self, q: i64, stay: &Stay, before: Place, next: Option<Place>, home: &[i64]) -> Result<Option<Beat>> {
        let t = stay.from;
        if stay.routine || stay.doing == Some("routine") {
            return Ok(None);
        }
        let Some(Why { doing, routine, mut with, said }) = self.v.why(q, t)? else { return Ok(None) };
        if routine || doing == Some("routine") {
            return Ok(None);
        }
        // (when a crowd breaks up, those who leave in the same minutes in other groups don't leave with them)
        let of = |e: &&Event| e.t == t && list(e, "members").contains(&q) && e.says["what"] == "parted";
        let own = said
            .iter()
            .find(|e| e.kind == "parted" && e.t == t && (deed(e, "a") == Some(q) || list(e, "people").contains(&q)));
        if let Some(e) = said.iter().find(of).or(own) {
            let those: Vec<i64> = deed(e, "a").into_iter().chain(list(e, "members")).chain(list(e, "people")).collect();
            with.retain(|m| home.contains(m) || those.contains(m));
        }
        let kin: Vec<i64> = with.iter().copied().filter(|m| home.contains(m)).collect();
        let party: Vec<i64> = std::iter::once(q).chain(kin.iter().copied()).collect();
        let goes = |e: &&Event| e.kind == "decide" && going(pick(e)).is_some();
        let own = said.iter().rfind(|e| goes(e) && deed(e, "a") == Some(q));
        // (someone else's choice is a reason only for who went along)
        let led =
            said.iter().rfind(|e| goes(e) && pick(e) != "flee" && deed(e, "a").is_some_and(|a| with.contains(&a)));
        let errand =
            said.iter().rfind(|e| e.kind == "errand" && (deed(e, "a") == Some(q) || list(e, "people").contains(&q)));
        let child = said.iter().rfind(|e| e.kind == "fetch_child" && deed(e, "a") == Some(q));
        let one = party.len() == 1;
        // (`home` may be some of them only: those whom one of them has lost)
        let all_go = || {
            let of = &self.f.members[self.f.hh[q as usize] as usize];
            of.iter().all(|m| party.contains(m) || !self.there(*m, t).unwrap_or(false))
        };
        let subject = if party.len() > 2 && party.len() == home.len() && all_go() {
            "the whole family".to_string()
        } else {
            self.names(&party)
        };
        let does = |s: &'static str, p: &'static str| if one || subject == "the whole family" { s } else { p };
        let mut rests: Vec<Rest> = party.iter().map(|&m| Rest::Move(m, t)).collect();
        let mut why = vec![];
        // where whoever decided it meant to go
        let mut aim: Option<(i64, i64)> = None;
        let (kind, what) = if let Some(e) = child {
            rests.push(Rest::Line(e.n));
            ("fetch", format!("{} to fetch {}", does("goes", "go"), self.name(deed(e, "child").unwrap_or(-1).max(0))))
        } else if let Some(e) = errand {
            rests.push(Rest::Line(e.n));
            let what = match e.says["what"].as_str().unwrap_or_default() {
                "scout" => format!("{} out to scout", does("goes", "go")),
                "word" => format!("{} out with word", does("goes", "go")),
                "" => format!("{} out on an errand", does("goes", "go")),
                x => format!("{} out for {}", does("goes", "go"), x.replace("meds", "medicine").replace('_', " ")),
            };
            if let Some(by) = deed(e, "sent_by").filter(|b| *b >= 0 && !party.contains(b)) {
                why.push(format!("{} sends {}", self.name(by), if one { self.her(q) } else { "them" }));
            }
            if let Some(d) = e.says["days_left"].as_f64().filter(|d| *d < 4.0) {
                why.push(format!("There is enough left for {}", count(d.round().max(1.0) as i64, "day", "days")));
            }
            ("supplies", what)
        } else if let Some(e) = own.or(led) {
            rests.push(Rest::Line(e.n));
            let a = deed(e, "a").unwrap_or(q);
            // (whoever runs runs: nobody decides that for the others)
            if pick(e) != "flee" && (a != q || party.len() > 2) {
                why.push(format!("{} decides it", self.who(a)));
            }
            why.extend(self.reasons(e));
            aim = deed(e, "tgt").filter(|b| *b >= 0).map(|b| (a, b));
            let goal = aim.map(|x| Place::Building(x.1)).or(next);
            let (s, p) = going(pick(e)).expect("one that goes");
            let kind = match pick(e) {
                "flee" => "run",
                "scavenge" | "forage" => "supplies",
                "evacuate" => "evacuate",
                "seek_safe" | "go_rural" => "move",
                _ => "go",
            };
            if kind == "move" && goal.is_some_and(|g| g != before) {
                why.insert(
                    0,
                    if pick(e) == "seek_safe" {
                        "Looking for somewhere safer"
                    } else {
                        "Out into the country, away from people"
                    }
                    .into(),
                );
                (kind, does("leaves", "leave").to_string())
            } else {
                (kind, does(s, p).to_string())
            }
        } else {
            // no choice noted in that tick: what they were doing as they went is still known
            match doing.and_then(going) {
                Some((s, p)) => (if doing == Some("flee") { "run" } else { "go" }, does(s, p).to_string()),
                None if doing == Some("errand") => ("supplies", format!("{} out on an errand", does("goes", "go"))),
                None => ("leave", does("leaves", "leave").to_string()),
            }
        };
        let from = match before {
            Place::Building(b) => {
                format!(
                    " {}{}",
                    if kind == "leave" || what.starts_with("leave") { "" } else { "from " },
                    self.building(b)
                )
            }
            _ => String::new(),
        };
        let set: BTreeSet<i64> = party.iter().chain(&with).copied().collect();
        let set: Vec<i64> = set.into_iter().collect();
        let ends = self.ends(&set, t)?;
        // (as one: those who parted on the way came to places of their own, each at a time of their own)
        let last = ends.last().map(|x| x.0).filter(|&last| {
            let here = ends.iter().filter(|x| x.1 == ends[0].1).map(|x| x.2.len()).sum::<usize>();
            here == set.len() && last - ends[0].0 <= SHORT
        });
        let as_one = ends.is_empty() || last.is_some();
        // (where they meant to go is known of who decided to: where they came to is another matter)
        // ("from a house in Drane to another")
        let place_after = |b: i64| {
            let (name, here) = (
                self.f.building(b),
                matches!(before, Place::Building(a) if a != b && self.f.building(a) == self.f.building(b)),
            );
            let other = name.strip_prefix("a ").or_else(|| name.strip_prefix("an ")).filter(|_| here);
            other.map_or(self.building(b), |o| format!("<b{b}|another {o}>"))
        };
        let to = match if kind == "move" { aim.map(|x| Place::Building(x.1)).or(next.filter(|_| as_one)) } else { next }
        {
            Some(Place::Building(b)) if Place::Building(b) != before && kind != "run" => {
                format!(" for {}", place_after(b))
            }
            _ => String::new(),
        };
        // (one place is enough for one line: where they went, or else where they left)
        let place = match kind {
            "leave" => from,
            "move" if !to.is_empty() => format!("{from}{to}"),
            "run" => from,
            _ => String::new(),
        };
        // where they came to: when all of them did, if it is not what the line has said already
        let mut comes = vec![];
        let all_near: Vec<i64> = set.iter().copied().filter(|m| self.near(*m)).collect();
        for (at, b, who, rests) in ends.iter().filter(|_| kind != "run") {
            let c = Place::Building(*b);
            let meant = kind == "move" && aim.map_or(c == next.unwrap_or(c), |x| x.1 == *b);
            if as_one && (meant || kind != "move" && c == before) {
                continue;
            }
            let of: Vec<i64> = std::iter::once(q).chain(who.iter().copied().filter(|&m| m != q)).collect();
            let mut near: Vec<i64> = of.iter().copied().filter(|m| who.contains(m) && self.near(*m)).collect();
            if near.is_empty() {
                near = who.iter().copied().take(1).collect();
            }
            let far: Vec<i64> = who.iter().copied().filter(|m| !near.contains(m)).collect();
            let along = if far.is_empty() { String::new() } else { format!(" with {}", self.company(&far)) };
            let to = |of: &[i64]| match () {
                _ if c == before => format!("back to {}", self.building(*b)),
                _ if of.iter().all(|&m| i64::from(self.f.home[m as usize]) == *b) => "home".into(),
                _ => format!("to {}", place_after(*b)),
            };
            let come = |n: usize| if n == 1 { "comes" } else { "come" };
            let they = if set.len() == 1 { self.she(q) } else { "they" };
            let said = match () {
                _ if c == before => format!("{they} {} back", if set.len() == 1 { "turns" } else { "turn" }),
                _ if kind == "move" => format!("{they} {} to {} instead", come(set.len()), place_after(*b)),
                _ => format!("{they} {} {}", come(set.len()), to(if all_near.is_empty() { &near } else { &all_near })),
            };
            let head = upper(format!("{} {} {}{along}", self.names(&near), come(near.len()), to(&near)));
            comes.push(Arrival { t: *at, who: who.clone(), all: last, said: upper(said), head, rests: rests.clone() });
        }
        // (one of theirs who is not in `home` did not live through that tick)
        let kin = |m: i64| home.contains(&m) || self.f.hh[m as usize] == self.f.hh[q as usize];
        let others: Vec<i64> = with.iter().copied().filter(|&m| !kin(m)).collect();
        let along =
            if others.is_empty() || kind == "run" { String::new() } else { format!(" with {}", self.company(&others)) };
        if !along.is_empty() {
            rests.extend(others.iter().map(|&m| Rest::Move(m, t)));
        }
        let mut b = Beat::new(t, kind, upper(format!("{subject} {what}{place}{along}")));
        b.at = Some(before);
        b.comes = comes;
        Ok(Some(b.because(why.into_iter().map(upper)).on(rests)))
    }

    /// Where those who set out in tick `t` came to first, by when: who came there in the same tick.
    /// Who has come to no building yet, or never did, is not among them.
    fn ends(&self, who: &[i64], t: i64) -> Result<Vec<Came>> {
        let mut each = vec![];
        for &m in who {
            each.extend(came_to(&self.v, m, t)?.map(|(at, b)| (at, b, m)));
        }
        each.sort_unstable();
        let mut out: Vec<Came> = vec![];
        for (at, b, m) in each {
            let one = Rest::Move(m, at);
            match out.iter_mut().find(|x| x.1 == b && x.0 == at) {
                Some(x) => {
                    x.2.push(m);
                    x.3.push(one);
                }
                None => out.push((at, b, vec![m], vec![one])),
            }
        }
        Ok(out)
    }

    /// Whether they are one of those told of by name.
    fn near(&self, q: i64) -> bool {
        q == self.p || self.lanes.contains(&q) || self.kin.iter().any(|k| k.0 == q)
    }

    /// Where those who set out came to: a word on the setting out, when all of them did and nothing has come in
    /// between, else a line of its own at its own time. Only of those whom this is about.
    fn arrive(&self, all: &mut Vec<Beat>) {
        let mut own: Vec<Beat> = vec![];
        // (one that is told at its own time may lie between another and its setting out)
        while let Some(k) = all.iter().position(|a| {
            let on_the_way = |last: i64| all.iter().chain(&own).any(|b| b.t > a.t && b.t < last);
            a.comes.iter().any(|c| self.live || c.all.is_none_or(on_the_way))
        }) {
            let big = all[k].big;
            for c in std::mem::take(&mut all[k].comes) {
                let of = |m: &i64| if self.lanes.is_empty() { *m == self.p } else { self.lanes.contains(m) };
                // (what they did there, or whom they met, says that they came)
                let told = |b: &Beat| b.t == c.t && matches!(b.kind, "door" | "refuge" | "reunited" | "met" | "reach");
                if !c.who.iter().any(of) || all.iter().chain(&own).any(told) {
                    continue;
                }
                let mut b = Beat::new(c.t, "reach", c.head).on(c.rests);
                b.at = self.v.then(c.t + 1).standing(c.who[0]).ok().flatten().map(|s| s.place);
                own.push(b.big(big));
            }
        }
        // (they stay with it: on a page with others something may have come in between all the same, `reach`)
        for a in all.iter_mut() {
            if let Some(c) = a.comes.first() {
                a.came = c.said.clone();
                a.why.push(c.said.clone());
            }
        }
        all.extend(own);
    }

    /// The times `a` and `b` were apart, after they were together: (from, to, how long so far).
    fn gaps(&self, a: i64, b: i64) -> Result<Vec<(i64, Option<i64>, i64)>> {
        let of = self.v.together(a, b, 0)?;
        let mut out = vec![];
        for (k, w) in of.iter().enumerate() {
            let Some(from) = w.1 else { continue };
            let to = of.get(k + 1).map(|n| n.0);
            out.push((from, to, to.unwrap_or(self.v.tick()) - from));
        }
        Ok(out)
    }

    /// Alive and in the county at `t`, by what had happened when it was over.
    fn there(&self, q: i64, t: i64) -> Result<bool> {
        Ok(self.v.then(t + 1).standing(q)?.is_some_and(|s| s.alive && !s.gone))
    }

    fn moves(&self, all: &mut Vec<Beat>) -> Result<()> {
        let p = self.p;
        let home = self.f.members[self.f.hh[p as usize] as usize].clone();
        let others: Vec<i64> = home.iter().copied().filter(|&m| m != p).collect();
        let path = self.v.path(p, 0)?;
        // whom they lost from sight, and when
        let mut lost: BTreeMap<i64, Vec<(i64, i64, bool)>> = BTreeMap::new(); // tick: (who, how long, still)
        let mut back: BTreeMap<i64, Vec<(i64, i64)>> = BTreeMap::new();
        for &m in &others {
            for (from, to, n) in self.gaps(p, m)? {
                if n < SHORT || !self.there(m, from)? || !self.there(p, from)? {
                    continue;
                }
                lost.entry(from).or_default().push((m, n, to.is_none()));
                if let Some(to) = to {
                    back.entry(to).or_default().push((m, from));
                }
            }
        }
        // their own ways
        let mut went = HashSet::new();
        for (k, s) in path.iter().enumerate().skip(1) {
            let before = path[k - 1].place;
            if s.routine || !matches!(before, Place::Building(_)) {
                continue;
            }
            let next = path[k..].iter().map(|s| s.place).find(|p| matches!(p, Place::Building(_)));
            let there: Vec<i64> = home.iter().copied().filter(|&m| self.there(m, s.from).unwrap_or(false)).collect();
            let Some(mut b) = self.leaves(p, s, before, next, &there)? else { continue };
            went.insert(s.from);
            if let Some(l) = lost.get(&s.from) {
                let who: Vec<i64> = l.iter().map(|x| x.0).collect();
                let far = l.iter().any(|x| x.1 >= LONG);
                b.why.push(upper(format!(
                    "{} {} not with {}",
                    self.names(&who),
                    if who.len() > 1 { "are" } else { "is" },
                    self.whom(p)
                )));
                b.rests.extend(who.iter().map(|&m| Rest::Move(m, s.from)).filter(|r| self.moved(r)));
                b.big = far;
                if far {
                    b.kind = "parted";
                }
            } else if matches!(b.kind, "move" | "evacuate" | "run") {
                b.big = b.kind != "run";
            }
            all.push(b);
        }
        // those who went without them
        for (&t, l) in lost.iter().filter(|x| !went.contains(x.0)) {
            let who: Vec<i64> = l.iter().map(|x| x.0).collect();
            let far = l.iter().any(|x| x.1 >= LONG);
            let mut left: Option<Beat> = None;
            let mut routine = true;
            // (nobody left a place: on the way, one of them fell behind)
            let mut apart = !path.iter().any(|s| s.from == t);
            for &(m, ..) in l {
                let of = self.v.path(m, t - 1)?;
                let Some(k) = of.iter().position(|s| s.from == t).filter(|k| *k > 0) else { continue };
                apart = false;
                routine &= of[k].routine;
                let next = of[k..].iter().map(|s| s.place).find(|p| matches!(p, Place::Building(_)));
                if left.is_none() && !of[k].routine {
                    left = self.leaves(m, &of[k], of[k - 1].place, next, &who)?;
                }
            }
            let me = path.iter().rfind(|s| s.from < t);
            let mine = path.iter().find(|s| s.from == t).is_some_and(|s| s.routine);
            // (and as long as they are apart it is told after an hour)
            let lasts = l.iter().any(|x| x.1 >= LONG || x.2 && x.1 >= HOUR);
            if apart && lasts && !path.iter().rfind(|s| s.from < t).is_some_and(|s| s.routine) {
                // (left behind: that has a line of its own)
                let of: Vec<i64> = std::iter::once(p).chain(who.iter().copied()).collect();
                let mut behind = None;
                for &m in &of {
                    let near = self.v.about(What::Person, m, t - 1)?;
                    behind = behind.or(near.into_iter().find(|e| e.kind == "left_behind" && e.t <= t));
                }
                if behind.as_ref().is_some_and(|e| [deed(e, "a"), deed(e, "b")].contains(&Some(p))) {
                    continue;
                }
                let told = behind.and_then(|e| Some((self.line(&e)?, e.n)));
                let head =
                    told.as_ref().map_or(format!("{} get separated on the way", self.names(&of)), |x| x.0.clone());
                let mut b = Beat::new(t, "parted", upper(head));
                b.at = self.v.then(t + 1).standing(p)?.map(|s| s.place);
                b.why.extend(b.at.map(|at| upper(self.place(at))));
                b.rests = of.iter().map(|&m| Rest::Move(m, t)).filter(|r| self.moved(r)).collect();
                b.rests.extend(told.map(|x| Rest::Line(x.1)));
                all.push(b.big(true));
                continue;
            }
            // (nor is it a parting when somebody goes about their day before anything is wrong)
            let usual = routine || !self.v.then(t + 1).standing(p)?.is_some_and(|s| s.aware);
            if (usual && left.is_none()) || mine {
                continue;
            }
            let meant = self.v.about(What::Person, p, t - 1)?;
            let meant = meant.iter().rfind(|e| e.kind == "decide" && deed(e, "a") == Some(p) && e.t <= t);
            let mut b = if far {
                let go = if who.len() > 1 { "go" } else { "goes" };
                let mut b =
                    Beat::new(t, "parted", upper(format!("{} {go} on without {}", self.names(&who), self.whom(p))));
                if let Some(l) = left {
                    let other = plain(&l.head);
                    if other.contains(" for ") || other.contains(" to ") || other.contains(" run") {
                        b.why.push(self.they(&l.head, &who));
                    }
                    b.why.extend(l.why);
                    // (one of several who went on: where that one came to is not where they came to)
                    b.comes = l.comes;
                    let all: BTreeSet<i64> = b.comes.iter().flat_map(|c| c.who.iter().copied()).collect();
                    b.comes.retain(|c| {
                        who.iter().all(|m| c.who.contains(m)) || c.all.is_some() && who.iter().all(|m| all.contains(m))
                    });
                    b.rests.extend(l.rests);
                }
                b
            } else {
                let Some(l) = left else { continue };
                l
            };
            if far {
                if let Some(e) = meant.filter(|e| pick(e) == "follow") {
                    b.why.push(upper(format!("{} means to follow", self.who(p))));
                    b.rests.push(Rest::Line(e.n));
                }
            }
            b.big = far;
            b.at = me.map(|s| s.place);
            b.rests.extend(who.iter().map(|&m| Rest::Move(m, t)).filter(|r| self.moved(r)));
            if self.moved(&Rest::Move(p, t)) {
                b.rests.push(Rest::Move(p, t));
            }
            b.rests.sort_unstable();
            b.rests.dedup();
            all.push(b);
        }
        for (&t, l) in &back {
            let long: Vec<i64> = l.iter().filter(|x| t - x.1 >= LONG).map(|x| x.0).collect();
            // (after an ordinary day at work or at school nobody is found again, unless the outbreak came in between and
            // they had known of it for a while without the other)
            let mut found = vec![];
            for m in long {
                let from = l.iter().find(|x| x.0 == m).expect("one of them").1;
                // (two who set out for work together part a few minutes on)
                let usual = |q: i64| -> Result<bool> {
                    let stays = self.v.path(q, from - 1)?;
                    Ok(stays
                        .iter()
                        .take_while(|s| s.from <= from)
                        .last()
                        .is_some_and(|s| s.routine || s.doing == Some("routine")))
                };
                let ordinary = usual(m)? || usual(p)?;
                let missed =
                    |q: i64| -> Result<bool> { Ok(self.v.aware_since(q)?.is_some_and(|a| a >= from && t - a >= HOUR)) };
                if (!ordinary || missed(p)? || missed(m)?) && self.there(m, t)? && self.there(p, t)? {
                    found.push((m, from));
                }
            }
            if found.is_empty() {
                continue;
            }
            let who: Vec<i64> = found.iter().map(|x| x.0).collect();
            let from = found.iter().map(|x| x.1).max().expect("some");
            let mut b = Beat::new(t, "reunited", upper(format!("{} is with {} again", self.who(p), self.names(&who))));
            b.why.push(format!("After {} apart", lasting(self.f, t - from)));
            b.at = self.v.then(t + 1).standing(p)?.map(|s| s.place);
            let sought = self.sought(&[p], &who, t)?;
            b.rests = std::iter::once(p).chain(who).map(|m| Rest::Move(m, t)).filter(|r| self.moved(r)).collect();
            if let Some((why, n)) = sought {
                b.why.push(why);
                b.rests.push(Rest::Line(n));
            }
            all.push(b.big(true));
        }
        // family from elsewhere, met for the first time since it began
        for &(m, _) in self.kin.iter().filter(|k| !home.contains(&k.0)) {
            let met = self.v.together(p, m, 0)?;
            let Some(&(t, _)) = met.first().filter(|x| x.0 > 0) else { continue };
            let aware = self.v.then(t).standing(p)?.is_some_and(|s| s.aware);
            if !aware || !self.there(m, t)? || !self.there(p, t)? {
                continue;
            }
            let tie = self.tie(p, m).map_or(String::new(), |t| format!("{t} "));
            let mut b = Beat::new(t, "met", upper(format!("{} is with {tie}{}", self.who(p), self.name(m))));
            b.at = self.v.then(t + 1).standing(p)?.map(|s| s.place);
            b.rests = [p, m].map(|m| Rest::Move(m, t)).into_iter().filter(|r| self.moved(r)).collect();
            all.push(b.big(true));
        }
        Ok(())
    }

    /// How it came that some are with others at `t`, when that was no chance: one of them had set out for it.
    /// How they knew where to look the record does not say, and neither does this.
    fn sought(&self, some: &[i64], others: &[i64], t: i64) -> Result<Option<(String, u64)>> {
        for (m, of) in some.iter().map(|m| (*m, others)).chain(others.iter().map(|m| (*m, some))) {
            let said = self.v.then(t + 1).about(What::Person, m, (t - 288).max(0))?;
            let own = |e: &&Event| {
                deed(e, "a") == Some(m) && (e.kind == "fetch_child" || e.kind == "decide" && going(pick(e)).is_some())
            };
            let Some(e) = said.iter().rfind(own).filter(|e| e.kind == "fetch_child" || pick(e) == "reunite") else {
                continue;
            };
            // (of one who comes the line has just said who)
            let who = if some == [m] { self.she(m).to_string() } else { self.who(m) };
            let what = match deed(e, "child").filter(|_| e.kind == "fetch_child") {
                Some(c) if of.contains(&c) => format!("{who} had gone to fetch {}", self.name(c)),
                None if of.iter().any(|&q| self.home(m).contains(&q)) => format!("{who} had gone to find family"),
                _ => continue,
            };
            return Ok(Some((upper(what), e.n)));
        }
        Ok(None)
    }

    /// Those who lived with them.
    fn home(&self, m: i64) -> &[i64] {
        usize::try_from(self.f.hh[m as usize]).map_or(&[], |h| self.f.members[h].as_slice())
    }

    /// Did they part in tick `t` by no routine, when one of them knew what was outside?
    fn lost(&self, who: &[i64], t: i64) -> Result<bool> {
        let mut knew = false;
        for &m in who {
            if self.v.path(m, (t - 1).max(0))?.iter().any(|s| s.from == t && s.routine) {
                return Ok(false);
            }
            knew |= self.v.aware_since(m)?.is_some_and(|a| a <= t);
        }
        Ok(knew)
    }

    /// Where they are to whom nothing happens, since when and what for: what they decided last, and who of theirs is
    /// somewhere else. Null: they are on their way.
    fn stays_for(&self) -> Result<Value> {
        let (p, now) = (self.p, self.v.tick());
        let path = self.v.path(p, (now - 3 * self.f.per_day).max(0))?;
        let Some((stay, b)) =
            path.last().and_then(|s| if let Place::Building(b) = s.place { Some((s, b)) } else { None })
        else {
            return Ok(Value::Null);
        };
        let long = now - stay.from;
        let at_home = i64::from(self.f.home[p as usize]) == b;
        let place = if at_home { "at home".into() } else { self.place(stay.place) };
        let mut head = format!("{} is {place}", self.name(p));
        if long >= HOUR {
            head = format!("{} has been {place} for {}", self.name(p), lasting(self.f, long));
        }
        let own = self.v.about(What::Person, p, stay.from)?;
        let last = own.iter().rfind(|e| e.kind == "decide" && deed(e, "a") == Some(p));
        let mut why = vec![];
        if let Some(e) = last {
            let what = match pick(e) {
                "hide" => "In hiding",
                "fortify" => "Behind barred doors",
                "freeze" => "Too frightened to move",
                "stay" if scared(e) => "Too frightened to move",
                "stay" => "Waiting it out",
                "help" => "Helping the others there",
                _ => "",
            };
            if !what.is_empty() {
                why.push(what.to_string());
            }
        }
        let mut away = vec![];
        for &q in self.home(p).iter().filter(|&&q| q != p) {
            let here = self.v.standing(q)?.is_some_and(|s| s.alive && !s.gone && s.place != stay.place);
            if here {
                away.push(q);
            }
        }
        if !away.is_empty() && self.v.standing(p)?.is_some_and(|s| s.aware) {
            why.push(format!("{} {} somewhere else", self.company(&away), if away.len() == 1 { "is" } else { "are" }));
        }
        Ok(json!({"id": p, "since": stay.from, "head": plain(&upper(head)), "why": plain(&why.join(". "))}))
    }

    /// Who has lost whom: "Nicholas and James each get separated from Janet and Thomas".
    fn apart_now(&self, parts: &[Vec<i64>]) -> String {
        let mut parts: Vec<&Vec<i64>> = parts.iter().collect();
        parts.sort_by_key(|p| p.len());
        let (most, few) = parts.split_last().expect("two or more");
        let few: Vec<i64> =
            few.iter().filter(|p| p.len() == 1 || parts.len() == 2).flat_map(|p| p.iter().copied()).collect();
        match () {
            // (some of them in twos and threes)
            _ if few.len() < parts.len() - 1 => {
                format!("{} get separated", listed(&parts.iter().map(|p| self.names(p)).collect::<Vec<_>>()))
            }
            _ if most.len() == 1 => format!("{} get separated", self.names(&[&few[..], &most[..]].concat())),
            _ if parts.len() > 2 => format!("{} each get separated from {}", self.names(&few), self.names(most)),
            _ if few.len() == 1 => format!("{} gets separated from {}", self.names(&few), self.names(most)),
            _ => format!("{} get separated from {}", self.names(&few), self.names(most)),
        }
    }

    /// "John and Anna go to work, William to school": who of them went where in tick `t`.
    fn off(&self, who: &[i64], t: i64) -> Result<String> {
        let mut all: Vec<(&str, Vec<i64>)> = vec![];
        for &m in who {
            let path = self.v.path(m, (t - 1).max(0))?;
            let is = self.v.then(t + 1).standing(m)?.map(|s| s.place);
            if path.first().map(|s| s.place) == is {
                continue; // (they stayed where they were)
            }
            let i = m as usize;
            let to =
                match path.iter().skip(1).find_map(|s| if let Place::Building(b) = s.place { Some(b) } else { None }) {
                    Some(b) if b == i64::from(self.f.home[i]) => "home",
                    Some(b) if b == i64::from(self.f.work[i]) && self.f.job[i] == 2 => "to school",
                    Some(b) if b == i64::from(self.f.work[i]) => "to work",
                    _ => "out",
                };
            match all.iter_mut().find(|x| x.0 == to) {
                Some(x) => x.1.push(m),
                None => all.push((to, vec![m])),
            }
        }
        let each = all.iter().enumerate().map(|(k, (to, of))| match (k, of.len()) {
            (0, 1) => format!("{} goes {to}", self.names(of)),
            (0, _) => format!("{} go {to}", self.names(of)),
            _ => format!("{} {to}", self.names(of)),
        });
        Ok(each.collect::<Vec<_>>().join(", "))
    }

    /// The rounds of ordinary days: a day at work or at school is one beat.
    fn rounds(&self, own: &[Event], all: &mut Vec<Beat>) -> Result<()> {
        let p = self.p;
        let (home, work) = (i64::from(self.f.home[p as usize]), i64::from(self.f.work[p as usize]));
        let path = self.v.path(p, 0)?;
        for (k, s) in path.iter().enumerate().skip(1) {
            let Place::Building(b) = s.place else { continue };
            let last = path[..k].iter().rev().find_map(|x| match x.place {
                Place::Building(b) => Some(b),
                _ => None,
            });
            let usual = s.routine || s.doing == Some("routine");
            if !usual || last == Some(b) {
                continue;
            }
            // (whom they bring there: told on the way out, by whom each goes with)
            let brings = |e: &&Event| {
                e.kind == "escort"
                    && deed(e, "by") == Some(p)
                    && deed(e, "to") == Some(b)
                    && (0..=HOUR).contains(&(s.from - e.t))
            };
            let mut brought: Vec<&Event> = own.iter().filter(brings).collect();
            brought.retain(|e| path[..k].last().is_none_or(|x| e.t >= x.from - 1));
            let whom: Vec<i64> = brought.iter().filter_map(|e| deed(e, "a")).collect();
            // (whoever has set out to fetch a child goes where the child is: that is one errand)
            let fetch = |x: &&mut Beat| {
                x.kind == "turn"
                    && x.rests.iter().any(|r| {
                        matches!(r, Rest::Line(n) if own.iter().any(|e| {
                            e.n == *n && e.kind == "fetch_child" && deed(e, "a") == Some(p) && deed(e, "bld") == Some(b)
                        }))
                    })
            };
            if b != home && b != work {
                if let Some(x) = all.iter_mut().rev().filter(|x| (0..=HOUR).contains(&(s.from - x.t))).find(fetch) {
                    x.why.push(format!("At {}", self.building(b)));
                    x.rests.push(Rest::Move(p, s.from));
                    continue;
                }
            }
            let to = s.to.unwrap_or(self.v.tick());
            let head = match b {
                b if !whom.is_empty() && b != home && b != work => {
                    format!("{} takes {} to {}", self.who(p), self.names(&whom), self.building(b))
                }
                b if b == work && self.f.job[p as usize] == 2 => {
                    format!("{} is at school at {}", self.who(p), self.building(b))
                }
                b if b == work => format!("{} is at work at {}", self.who(p), self.building(b)),
                b if b == home && !whom.is_empty() => format!("{} brings {} home", self.who(p), self.names(&whom)),
                b if b == home => format!("{} comes home", self.who(p)),
                b => format!("{} goes to {}", self.who(p), self.building(b)),
            };
            let mut b = Beat::new(s.from, "day", upper(head)).on([Rest::Move(p, s.from)]);
            b.at = Some(s.place);
            b.rests.extend(brought.iter().map(|e| Rest::Line(e.n)));
            if s.to.is_some() && b.head.contains(" is at ") {
                b.why.push(format!("Until {}", hour(self.f, to, s.from)));
            }
            all.push(b);
        }
        Ok(())
    }

    /// How word of it reached them, where the log has no line of theirs: whoever of a house learns of it
    /// tells the others there, and the county's own warning reaches thousands at once.
    fn warned(&self, own: &[Event], since: i64) -> Result<Option<Beat>> {
        let small = self.f.age[self.p as usize] < 5;
        if since <= 0 || small || own.iter().any(|e| e.kind == "aware" && deed(e, "a") == Some(self.p)) {
            return Ok(None);
        }
        let place = |q: i64| self.v.then(since + 1).standing(q).map(|s| s.map(|s| s.place));
        let here = place(self.p)?;
        for &m in self.f.members[self.f.hh[self.p as usize] as usize].iter().filter(|m| **m != self.p) {
            let of = self.v.then(since + 1).about(What::Person, m, since)?;
            // (not from one who has it from them)
            let tells = |e: &&Event| e.kind == "aware" && deed(e, "a") == Some(m) && deed(e, "from") != Some(self.p);
            let Some(e) = of.iter().find(tells) else { continue };
            if place(m)? == here {
                let head = format!("{} tells {} that something is very wrong", self.name(m), self.whom(self.p));
                let mut b = Beat::new(since, "aware", upper(head)).on([Rest::Line(e.n)]);
                b.why.extend(self.line(e).map(|l| self.they(&l, &[m])));
                b.at = here;
                return Ok(Some(b));
            }
        }
        let Some(e) = self.v.then(since + 1).since(0, |k| k == "alert")?.pop() else { return Ok(None) };
        let mut b = Beat::new(since, "aware", format!("The emergency alert reaches {}", self.whom(self.p)));
        if let Some((_, by)) = e.says["note"].as_str().and_then(|n| n.split_once("evacuate the county by ")) {
            b.why.push(format!("Everyone is to leave the county by {by}"));
        }
        b.at = here;
        Ok(Some(b.on([Rest::Line(e.n)])))
    }

    /// The days on which nothing befell somebody who knew what was outside: they stayed in. `all` is
    /// what there is to tell already, in order.
    fn stays_in(&self, since: i64, all: &mut Vec<Beat>) -> Result<()> {
        let p = self.p;
        let now = self.v.tick();
        let end = self.v.standing(p)?.filter(|s| !s.alive).and(self.end_of(p)?).map_or(now, |e| e.0.t);
        let mut more: Vec<Beat> = vec![];
        for s in self.v.path(p, 0)? {
            let Place::Building(b) = s.place else { continue };
            let (from, to) = (s.from.max(since), s.to.unwrap_or(end).min(end));
            if to <= from {
                continue; // (before anything was wrong)
            }
            let mut at: Vec<i64> = all.iter().map(|b| b.t.max(b.until)).filter(|t| (from..to).contains(t)).collect();
            at.insert(0, from);
            at.push(to);
            at.sort_unstable();
            let mut again = false;
            for w in at.windows(2).filter(|w| w[1] - w[0] >= 288) {
                let still = if again { "still stays" } else { "stays" };
                again = true;
                let head = format!("{} {still} in at {}", self.who(p), self.building(b));
                let mut b = Beat::new(w[0], "stays", upper(head)).on([Rest::In(p, w[0], w[1])]);
                b.why.push(upper(format!(
                    "for {}{}",
                    lasting(self.f, w[1] - w[0]),
                    if w[1] == now { ", until now" } else { "" }
                )));
                b.at = Some(s.place);
                more.push(b);
            }
        }
        all.extend(more);
        Ok(())
    }

    /// Who they were before anything happened, by what is known of anyone in the county.
    fn before(&self) -> Beat {
        let (f, p) = (self.f, self.p);
        let k = p as usize;
        let home = &f.members[f.hh[k] as usize];
        // ("his sons Larry and Kevin")
        let ties = |of: &[i64]| -> Vec<String> {
            let mut by: Vec<(Option<String>, Vec<String>)> = vec![];
            for &m in of {
                let t = self.tie(p, m);
                match by.iter_mut().find(|x| x.0 == t) {
                    Some(x) => x.1.push(self.name(m)),
                    None => by.push((t, vec![self.name(m)])),
                }
            }
            by.iter()
                .map(|(t, n)| match t {
                    Some(t) if t.ends_with("child") && n.len() > 1 => format!("{t}ren {}", listed(n)),
                    Some(t) => format!("{t}{} {}", if n.len() > 1 { "s" } else { "" }, listed(n)),
                    None => listed(n),
                })
                .collect()
        };
        let others = ties(&home.iter().copied().filter(|m| *m != p).collect::<Vec<_>>());
        let head = if others.is_empty() {
            format!("{} lives alone at {}", self.who(p), self.building(f.home[k].into()))
        } else {
            format!("{} lives at {} with {}", self.who(p), self.building(f.home[k].into()), listed(&others))
        };
        let mut why = vec![];
        let she = upper(self.she(p).into());
        let job = JOBS.get(f.job[k] as usize).copied().unwrap_or_default();
        let work = f.work[k];
        match f.job[k] {
            _ if f.age[k] < 5 => {}
            2 if work >= 0 => why.push(format!("{she} goes to {}", self.building(work.into()))),
            0 => why.push(format!("{she} has no work")),
            1 => why.push(format!("{she} is retired")),
            _ if work >= 0 => {
                let a = if job.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
                why.push(format!("{she} is {a} {job} at {}", self.building(work.into())));
            }
            _ => {}
        }
        let far: Vec<i64> = self.kin.iter().map(|x| x.0).filter(|m| !home.contains(m)).take(5).collect();
        let one = if far.len() == 1 { "lives" } else { "live" };
        let far = ties(&far);
        if !far.is_empty() {
            why.push(upper(format!("{} {one} elsewhere in the county", listed(&far))));
        }
        let mut b = Beat::new(0, "before", upper(head)).because(why);
        b.at = Some(Place::Building(f.home[k].into()));
        b
    }

    /// A line about others where they have been named already.
    fn they(&self, head: &str, who: &[i64]) -> String {
        let names = upper(self.names(who));
        let word = if who.len() > 1 {
            "They"
        } else if self.male(who[0]) {
            "He"
        } else {
            "She"
        };
        head.strip_prefix(&names).or_else(|| head.strip_prefix("The whole family").filter(|_| who.len() > 1)).map_or(
            head.into(),
            |rest| {
                let rest = if who.len() > 1 { of_many(rest) } else { rest.into() };
                format!("{word}{rest}")
            },
        )
    }

    /// Is it noted that they moved then?
    pub fn moved(&self, r: &Rest) -> bool {
        moved(&self.v, r)
    }

    // ------------------------------------------------------------ bites and deaths

    /// The bite or scratch that `q` turned from, if they did: the line that tells of it.
    fn source(&self, q: i64) -> Result<Option<Event>> {
        source(&self.v, q, true)
    }

    fn wounds(&self, own: &[Event], knew: &HashSet<u64>, dead: bool, all: &mut Vec<Beat>) {
        let p = self.p;
        for e in own.iter().filter(|e| matches!(e.kind.as_str(), "bitten" | "bite_clean" | "scratched")) {
            if deed(e, "a") != Some(p) || !(self.dev || dead || knew.contains(&e.n) || e.kind == "scratched") {
                continue;
            }
            let part = e.says["part"].as_str().map_or(String::new(), |x| format!(" on the {x}"));
            let mut b = if first_case(e) {
                Beat::new(e.t, "bitten", upper(format!("{} carries a bite, and nobody saw from what", self.who(p))))
            } else {
                let how = if e.kind == "scratched" { "scratched" } else { "bitten" };
                Beat::new(e.t, "bitten", upper(format!("{} is {how}{part} by {}", self.who(p), self.biter(p, e))))
            };
            b.at = self.at(e).filter(|_| !first_case(e));
            b.why.extend(b.at.map(|at| upper(self.place(at))));
            if !knew.contains(&e.n) && e.kind != "scratched" {
                b.why.push(format!("{} does not notice", upper(self.she(p).into())));
            }
            // (whether a scratch took, nobody can tell yet)
            b.trace = deed(e, "zp").filter(|&z| z >= 0 && e.kind != "scratched").map(|_| p);
            // (twice in the same place in one tick is told once)
            match all.iter_mut().find(|o| o.kind == "bitten" && o.t == b.t && o.head == b.head) {
                Some(o) => o.rests.push(Rest::Line(e.n)),
                None => all.push(b.on([Rest::Line(e.n)]).big(true)),
            }
        }
    }

    /// What is known of a death: how, and where from.
    fn end_of(&self, q: i64) -> Result<Option<(Event, Option<Event>)>> {
        let all = self.v.about(What::Person, q, 0)?;
        let is = |e: &&Event, k: &[&str]| k.contains(&e.kind.as_str()) && deed(e, "a") == Some(q);
        let up = all.iter().find(|e| is(e, &["turned", "rose"])).cloned();
        let died = all
            .iter()
            .find(|e| is(e, &["death"]))
            .or_else(|| all.iter().find(|e| e.kind == "drowned" && list(e, "people").contains(&q)))
            .or_else(|| all.iter().find(|e| is(e, &["turned_outside"])));
        Ok(died.cloned().or(up.clone()).map(|d| (d, up)))
    }

    /// What a death is called, and where: "dies in the kitchen at home".
    fn dies(&self, e: &Event) -> String {
        if e.kind == "turned_outside" {
            return "turns, beyond the county line".into();
        }
        format!("dies{}", self.at(e).map_or(String::new(), |a| format!(" {}", self.place(a))))
    }

    fn death_of(&self, q: i64, died: &Event, up: Option<&Event>) -> Result<(Vec<String>, Vec<Rest>)> {
        let mut why = vec![];
        let mut rests = vec![Rest::Line(died.n)];
        let cause = died.says["cause"].as_str().unwrap_or_default();
        let she = self.she(q);
        // (somebody bitten before they were killed died of the killing: the bite is why they get up)
        let killed = killed(died);
        if killed {
            why.push(upper(cause.into()));
        }
        let mut of = String::new();
        if let Some(e) = self.source(q)? {
            let how = if by_nails(&e) { "scratch" } else { "bite" };
            let when = if e.n == died.n {
                format!(" {she} died of,")
            } else if first_case(&e) {
                String::new()
            } else {
                format!(" at {}", hour(self.f, e.t, died.t))
            };
            let by = if when.is_empty() { String::new() } else { format!(" from {}", self.biter(q, &e)) };
            if killed {
                of = format!(", of the {how}{when}{by}");
            } else {
                why.push(format!("Of the {how}{when}{by}"));
            }
            if e.n != died.n {
                rests.push(Rest::Line(e.n));
            }
        }
        if let Some(u) = up {
            why.push(if let Some(w) = put_down_by(u) {
                format!("{} does not get back up: {} sees to that", upper(she.into()), self.name(w))
            } else if u.t - died.t < 3 {
                format!("{} gets back up{of}", upper(she.into()))
            } else {
                format!("{} gets back up at {}{of}", upper(she.into()), hour(self.f, u.t, died.t))
            });
            rests.push(Rest::Line(u.n));
        }
        Ok((why, rests))
    }

    /// Of those `q` was close to in this household and alive, who has not heard of the death.
    fn unheard(&self, q: i64) -> Result<Vec<i64>> {
        let news = self.v.news_of(q)?;
        let mut out = vec![];
        for (m, _) in self.f.close_to(q) {
            if news.iter().any(|l| i64::from(l.who) == m) {
                continue;
            }
            // (nor does a small child take it in, or whoever is out of the county get asked)
            if self.f.age[m as usize] >= 4 && self.there(m, self.v.tick())? {
                out.push(m);
            }
        }
        Ok(out)
    }

    fn know(&self, who: &[i64], of: &str) -> String {
        match who {
            [] => String::new(),
            // (somebody the page does not show: who that is)
            [m] if !self.lanes.is_empty() && !self.lanes.contains(m) => {
                let tie = self.tie(self.p, *m).map_or(String::new(), |t| format!(", {t},"));
                format!("{}{tie} does not know {of}", self.name(*m))
            }
            _ if who.len() > 4 => {
                format!("{} of the family do not know {of}", upper(count(who.len() as i64, "", "").trim().into()))
            }
            _ => upper(format!("{} {} not know {of}", self.names(who), if who.len() > 1 { "do" } else { "does" })),
        }
    }

    fn deaths(&self, own: &[Event], all: &mut Vec<Beat>) -> Result<()> {
        let p = self.p;
        let died = self.end_of(p)?.map(|e| e.0.t);
        for &q in self.kin.iter().map(|k| &k.0).chain(&self.mates) {
            if self.v.standing(q)?.is_none_or(|s| s.alive) {
                continue;
            }
            let Some((e, up)) = self.end_of(q)? else { continue };
            if died.is_some_and(|d| d < e.t) {
                continue; // (they were spared that)
            }
            let (facts, mut rests) = self.death_of(q, &e, up.as_ref())?;
            let tie = self.tie(p, q).map_or(String::new(), |t| format!(", {t},"));
            let news = self.v.news_of(q)?;
            let heard = news.iter().find(|l| i64::from(l.who) == p);
            // (of who is no family it is told when they were there, or were told)
            if heard.is_none() && self.mates.contains(&q) {
                let with = |w: &(i64, Option<i64>)| w.0 <= e.t && w.1.is_none_or(|to| to >= e.t);
                if !self.v.together(p, q, (e.t - 1).max(0))?.iter().any(with) {
                    continue;
                }
                let head = format!("{} {}", self.name(q), self.dies(&e));
                let mut b = Beat::new(e.t, "loss", upper(head)).because(facts).on(rests);
                b.why.push(format!("{} is there", upper(self.who(p))));
                b.at = self.at(&e);
                b.trace = self.source(q)?.and_then(|e| giver(&e)).map(|_| q);
                all.push(b.big(true));
                continue;
            }
            let at = self.at(&e);
            let place = at.map_or(String::new(), |a| format!(" {}", self.place(a)));
            let mut b = match heard {
                Some(l) if l.by >= 0 || i64::from(l.t) > e.t + 2 => {
                    let t = i64::from(l.t);
                    rests.push(Rest::News(p, t, q));
                    let line =
                        own.iter().find(|x| x.kind == "grief" && deed(x, "a") == Some(p) && deed(x, "b") == Some(q));
                    rests.extend(line.map(|x| Rest::Line(x.n)));
                    let phone = line.is_some_and(|x| x.says["phone"] == true);
                    let head = match i64::from(l.by) {
                        by if by >= 0 && phone && self.named => {
                            format!("{} phones {}: {} is dead", self.name(by), self.name(p), self.name(q))
                        }
                        by if by >= 0 && phone => format!("{} phones. {} is dead", self.name(by), self.name(q)),
                        by if by >= 0 => format!("{} tells {}: {} is dead", self.name(by), self.whom(p), self.name(q)),
                        _ => format!("{} finds out that {} is dead", self.who(p), self.name(q)),
                    };
                    let mut why =
                        vec![format!("{} died at {}{place}", upper(self.she(q).into()), hour(self.f, e.t, t))];
                    why.extend(facts);
                    let late = format!("{} hears of it {} later", upper(self.who(p)), lasting(self.f, t - e.t));
                    let mut b = Beat::new(t, "news", upper(head)).because(why);
                    b.know = late;
                    b
                }
                _ => {
                    let head = upper(format!("{}{tie} {}", self.name(q), self.dies(&e)));
                    let mut b = Beat::new(e.t, "loss", head).because(facts);
                    if let Some(l) = heard {
                        rests.push(Rest::News(p, l.t.into(), q));
                        b.why.push(format!("{} is there", upper(self.who(p))));
                    } else if died.is_none() && self.there(p, self.v.tick())? {
                        // (of whoever has left the county too, nothing says what they know)
                        b.know = upper(format!("{} does not know", self.who(p)));
                    }
                    b
                }
            };
            b.at = at;
            b.trace = self.source(q)?.and_then(|e| giver(&e)).map(|_| q);
            all.push(b.on(rests).big(true));
        }
        // their own
        let Some((e, up)) = self.end_of(p)? else { return Ok(()) };
        let (why, rests) = self.death_of(p, &e, up.as_ref())?;
        let at = self.at(&e);
        let mut b = Beat::new(e.t, "death", upper(format!("{} {}", self.who(p), self.dies(&e))))
            .because(why)
            .on(rests)
            .big(true);
        b.at = at;
        b.trace = self.source(p)?.and_then(|e| giver(&e)).map(|_| p);
        b.know = self.know(&self.unheard(p)?, "");
        b.know = b.know.trim_end().to_string();
        all.push(b);
        // and what was left of them
        let Some((z, _)) = self.v.undead_of(p)? else { return Ok(()) };
        let mut hurt: BTreeMap<u64, i64> = BTreeMap::new();
        for e in self.v.about(What::Undead, z, 0)? {
            let how = match e.kind.as_str() {
                "bitten" | "bite_clean" => "bites",
                "scratched" => "scratches",
                "death" => "kills",
                _ => continue,
            };
            let Some(q) = deed(&e, "a").filter(|_| deed(&e, "z") == Some(z)) else { continue };
            if !self.dev && e.kind == "bitten" && !self.noticed(q, &e)? {
                continue;
            }
            let tie = self.tie(p, q).map_or(String::new(), |t| format!("{t} "));
            let mut b =
                Beat::new(e.t, "undead", upper(format!("What had been {} {how} {tie}{}", self.name(p), self.name(q))));
            // (several wounds at once are one, and it is a bite if one of them is)
            let same = |r: &Rest| matches!(r, Rest::Line(n) if hurt.get(n) == Some(&q));
            if how != "kills" {
                let one = |l: &&mut Beat| l.kind == "undead" && l.t == e.t && l.rests.iter().any(same);
                if let Some(l) = all.last_mut().filter(one) {
                    let first = how == "bites" && l.head != b.head;
                    l.rests.insert(if first { 0 } else { l.rests.len() }, Rest::Line(e.n));
                    if first {
                        l.head = b.head;
                    }
                    hurt.insert(e.n, q);
                    continue;
                }
            }
            // (and whoever is killed with them is killed)
            if how == "kills" {
                while let Some(l) = all.pop_if(|l| l.kind == "undead" && l.t == e.t && l.rests.iter().any(same)) {
                    b.rests.extend(l.rests);
                }
            }
            hurt.insert(e.n, q);
            b.at = self.at(&e);
            b.why.extend(b.at.map(|a| upper(self.place(a))));
            b.rests.push(Rest::Line(e.n));
            all.push(b.big(!tie.is_empty()));
        }
        all.extend(self.fell(p, z)?);
        Ok(())
    }

    /// The end of what `p` became.
    fn fell(&self, p: i64, z: i64) -> Result<Option<Beat>> {
        let Some(t) = self.v.undead_end(z)? else { return Ok(None) };
        let who = format!("What had been {}", self.name(p));
        for e in self.v.about(What::Undead, z, t - 1)?.iter().filter(|e| e.t <= t && e.kind == "combat") {
            // (each of the undead in a fight: which, .., how it went for it, by whom)
            let of = e.says["z"].as_array().and_then(|a| a.iter().find(|x| x[0] == z && x[2] == "down"));
            if let Some(x) = of {
                let by: Vec<i64> = x[3].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
                let by = if by.is_empty() || by.len() > 4 { String::new() } else { format!("By {}", self.names(&by)) };
                let mut b = Beat::new(e.t, "fell", format!("{who} is put down")).because([by]).on([Rest::Line(e.n)]);
                b.at = self.at(e);
                return Ok(Some(b.big(true)));
            }
        }
        let (died, up) = self.end_of(p)?.unzip();
        if up.flatten().or(died).is_some_and(|e| t - e.t <= 1) {
            return Ok(None); // (put down as it rose: that is told with the death)
        }
        Ok(Some(Beat::new(t, "fell", format!("{who} moves no more")).on([Rest::Fell(z, t)]).big(true)))
    }

    /// Whether `q` knows that they were bitten then, or is dead and past keeping it.
    fn noticed(&self, q: i64, e: &Event) -> Result<bool> {
        noticed(self.v, q, e)
    }

    // ------------------------------------------------------------ the rest

    /// The undead upon them: a fight that goes on from tick to tick is one.
    fn fights(&self, own: &[Event], all: &mut Vec<Beat>) {
        let p = self.p;
        let of: Vec<&Event> = own
            .iter()
            .filter(|e| e.kind == "combat" && e.says["ph"] == "close" && list(e, "people").contains(&p))
            .collect();
        for run in of.chunk_by(|a, b| b.t - a.t <= 2) {
            let (first, last) = (run[0], run[run.len() - 1]);
            // (whoever is bitten in it has a beat of that)
            let hurt = own.iter().any(|e| {
                matches!(e.kind.as_str(), "bitten" | "scratched")
                    && deed(e, "a") == Some(p)
                    && (first.t..=last.t).contains(&e.t)
            });
            if hurt && last.t - first.t < 3 {
                continue;
            }
            let most = run.iter().filter_map(|e| e.says["z"].as_array()).map(Vec::len).max().unwrap_or(0) as i64;
            if most == 0 {
                continue;
            }
            let reach = if most == 1 { "reaches" } else { "reach" };
            let at = self.at(first);
            let place = at.map_or(String::new(), |a| format!(" {}", self.place(a)));
            let whom: BTreeSet<i64> = run.iter().flat_map(|e| list(e, "people")).filter(|q| *q != p).collect();
            let kin: Vec<i64> = whom.iter().copied().filter(|q| self.kin.iter().any(|k| k.0 == *q)).collect();
            let with: Vec<String> =
                std::iter::once(self.whom(p)).chain(kin.iter().map(|&q| self.names(&[q]))).collect();
            let with = listed(&with);
            let head = upper(format!("{} {reach} {with}{place}", count(most, "of the undead", "of the undead")));
            let mut b = Beat::new(first.t, "fight", head);
            b.until = last.t;
            b.at = at;
            if last.t - first.t >= 3 {
                b.why.push(format!("It goes on for {}", lasting(self.f, last.t - first.t + 1)));
            }
            all.push(b.on(run.iter().map(|e| Rest::Line(e.n))));
        }
    }

    /// Choices that kept them where they were.
    fn stands(&self, own: &[Event], all: &mut Vec<Beat>) {
        for e in own.iter().filter(|e| e.kind == "decide" && deed(e, "a") == Some(self.p)) {
            let she = self.who(self.p);
            let (kind, head) = match pick(e) {
                // (in the street they go on as they were, and are seen to)
                "freeze" | "stay" if e.says["froze"] == false => ("freeze", format!("{she} is too frightened to run")),
                "freeze" => ("freeze", format!("{she} freezes with fear")),
                "hide" => ("hide", format!("{she} hides")),
                "fortify" => ("bar", format!("{she} bars the doors")),
                // (they would have run or fought, and could not bring themselves to)
                "stay" if scared(e) => ("freeze", format!("{she} is too frightened to move")),
                _ => continue,
            };
            all.push(Beat::new(e.t, kind, upper(head)).because(self.reasons(e)).on([Rest::Line(e.n)]));
        }
    }

    /// A crowd that breaks up into survivor groups: with whom they go on. Whoever set out has it from the line on the
    /// parting, and so have those who go with them; everybody else from the one on the group they are in from then on.
    fn parted(&self, own: &[Event], e: &Event) -> Option<Beat> {
        let p = self.p;
        let first = deed(e, "a")?;
        let mut with: Vec<i64> = vec![first];
        if e.kind == "parted" {
            with.extend(list(e, "people"));
        } else {
            with = list(e, "members");
            // (that of whoever set out is told already)
            let told = |x: &Event| x.kind == "parted" && x.t == e.t && deed(x, "a") == Some(first);
            if own.iter().any(told) {
                return None;
            }
        }
        if !with.contains(&p) {
            return None;
        }
        with.retain(|&q| q != p);
        let she = self.who(p);
        let (head, why) = match (deed(e, "left"), with.is_empty()) {
            (Some(n), alone) => {
                let with = if alone { String::new() } else { format!(" with {}", self.company(&with)) };
                let stay = if n == 1 { "stays" } else { "stay" };
                (format!("{she} leaves the group{with}"), format!("{} {stay} behind", count(n, "other", "others")))
            }
            (None, true) => (format!("the group breaks up, and {she} goes on alone"), String::new()),
            (None, false) => {
                (format!("the group breaks up, and {she} goes on with {}", self.company(&with)), String::new())
            }
        };
        let of_all = own.iter().find(|x| x.kind == "parted" && x.t == e.t).unwrap_or(e);
        let n = deed(of_all, "n").filter(|_| of_all.says["left"].is_null());
        let many = n.map(|n| format!("They had been {n}, too many to stay together"));
        let mut b = Beat::new(e.t, "breaks", upper(head)).because([upper(why), many.unwrap_or_default()]);
        b.at = self.at(e);
        Some(b.on([Rest::Line(e.n)]).big(true))
    }

    fn turns(&self, own: &[Event], knew: &HashSet<u64>, all: &mut Vec<Beat>) -> Result<()> {
        let p = self.p;
        let mut first = HashSet::new();
        let home = i64::from(self.f.home[p as usize]);
        let hosted = |t: i64| {
            let let_in = |e: &Event| e.kind == "took_in" && deed(e, "a") == Some(p) && (0..=HOUR).contains(&(t - e.t));
            own.iter().any(let_in)
                || self.v.then(t).standing(p).ok().flatten().is_some_and(|s| s.place == Place::Building(home))
        };
        // (of several children fetched at once: which line of theirs says so for all)
        let fetched = |e: &Event| -> Vec<&Event> {
            own.iter().filter(|x| x.kind == "fetch_child" && x.t == e.t && deed(x, "a") == deed(e, "a")).collect()
        };
        for e in own {
            let kind = e.kind.as_str();
            // what they came to know, once
            if kind == "aware" && deed(e, "a") == Some(p) && first.insert("aware") {
                let Some(text) = self.line(e) else { continue };
                all.push(Beat::new(e.t, "aware", text).on([Rest::Line(e.n)]).big(true));
                continue;
            }
            if kind == "understands" && !first.insert("understands") {
                continue;
            }
            if kind == "parted" || kind == "group_formed" && e.says["what"] == "parted" {
                all.extend(self.parted(own, e));
                continue;
            }
            if kind == "group_formed" || kind == "group_join" {
                let (Some(a), true) =
                    (deed(e, if kind == "group_join" { "leader" } else { "a" }), e.says["kind"] != "family")
                else {
                    continue;
                };
                let joined = kind == "group_join" && deed(e, "a") == Some(p) && a != p;
                let brought = kind == "group_formed" && list(e, "members").contains(&p) && list(e, "members").len() > 2;
                if !(joined || brought) || a < 0 || self.f.hh[a as usize] == self.f.hh[p as usize] && a != p {
                    continue;
                }
                let head = if a == p {
                    let n = list(e, "members").len() as i64 - 1;
                    format!("{} leads {}", self.who(p), count(n, "other", "others"))
                } else if hosted(e.t) {
                    // (who is at home, or has just let them in, goes nowhere)
                    format!("{} and {} keep together", self.who(p), self.name(a))
                } else {
                    format!("{} goes with {}", self.who(p), self.name(a))
                };
                all.push(Beat::new(e.t, "group", upper(head)).on([Rest::Line(e.n)]));
                continue;
            }
            if TOLD.contains(&kind) || !(weight(kind) >= Weight::Life || TELLING.contains(&kind)) {
                continue;
            }
            if !(self.dev || knew.contains(&e.n)) {
                continue;
            }
            // who sat with whom through a fever: hers who sat, and to the other a word on the fever itself
            if kind == "sat_with" {
                let (Some(a), Some(b)) = (deed(e, "a"), deed(e, "b")) else { continue };
                if a == p {
                    let tie = self.tie(p, b).map_or(String::new(), |t| format!(", {t}"));
                    let text = format!("{} sits with {}{tie}", self.who(p), self.name(b));
                    let mut beat = Beat::new(e.t, "bite", upper(text)).on([Rest::Line(e.n)]).big(true);
                    beat.why.push(format!("{} is burning up with fever", self.name(b)));
                    beat.at = self.at(e);
                    all.push(beat);
                } else if let Some(fever) = all.iter_mut().rev().find(|x| x.t == e.t && x.kind == "bite") {
                    fever.why.push(format!("{} sits with {}", self.name(a), self.her(p)));
                    fever.rests.push(Rest::Line(e.n));
                }
                continue;
            }
            // (one errand, however many are fetched)
            if kind == "fetch_child" && deed(e, "a") == Some(p) {
                let of = fetched(e);
                if of[0].n != e.n {
                    continue;
                }
                let kids: Vec<i64> = of.iter().filter_map(|x| deed(x, "child")).collect();
                let head = format!("{} sets out to fetch {}", self.who(p), self.names(&kids));
                let mut b = Beat::new(e.t, "turn", upper(head)).on(of.iter().map(|x| Rest::Line(x.n)));
                b.at = self.at(e);
                // (from school on an ordinary day it is no event of a life)
                all.push(b.big(self.v.then(e.t + 1).standing(p)?.is_some_and(|s| s.aware)));
                continue;
            }
            let Some(text) = self.line(e) else { continue };
            let known = match kind {
                "escaped" => "gone",
                "conceal" | "confess" | "isolate" | "fever" | "locked_away" => "bite",
                "took_in" | "refused" | "turned_from_door" | "for_good" => "door",
                "reached_refuge" => "refuge",
                "understands" => "learns",
                _ => "turn",
            };
            let mut b = Beat::new(e.t, known, text).on([Rest::Line(e.n)]).big(weight(kind) == Weight::Life);
            b.at = self.at(e);
            all.push(b);
        }
        Ok(())
    }

    /// Who got one of the undead off whom. Those of the family are told of one by one; in a crowd that stands
    /// together it is one fight, however many strangers they got loose, or got them loose.
    fn rescues(&self, own: &[Event], knew: &HashSet<u64>, all: &mut Vec<Beat>) {
        let p = self.p;
        let kin = |q: i64| self.home(p).contains(&q) || self.tie(p, q).is_some();
        // (by whether it was they who did it: since when, until when, who else, by which lines)
        type Fight<'a> = (i64, i64, Vec<i64>, Vec<&'a Event>);
        let mut fights: [Vec<Fight>; 2] = [vec![], vec![]];
        for e in own.iter().filter(|e| e.kind == "pulled_off" && (self.dev || knew.contains(&e.n))) {
            let (Some(a), Some(b)) = (deed(e, "a"), deed(e, "b")) else { continue };
            let (did, other) = (a == p, if a == p { b } else { a });
            if kin(other) {
                let Some(text) = self.line(e) else { continue };
                let mut beat = Beat::new(e.t, "rescue", text).on([Rest::Line(e.n)]).big(true);
                beat.at = self.at(e);
                all.push(beat);
                continue;
            }
            let of = &mut fights[usize::from(did)];
            match of.last_mut().filter(|f| e.t - f.1 <= SAME_FIGHT) {
                Some(f) => {
                    f.1 = e.t;
                    if !f.2.contains(&other) {
                        f.2.push(other);
                    }
                    f.3.push(e);
                }
                None => of.push((e.t, e.t, vec![other], vec![e])),
            }
        }
        for (did, of) in fights.into_iter().enumerate() {
            for (from, to, who, lines) in of {
                let text = match (lines.as_slice(), who.len(), did == 1) {
                    ([e], ..) => self.line(e).unwrap_or_default(),
                    (_, 1 | 2, true) => format!("{} gets the undead off {}", self.who(p), self.names(&who)),
                    (_, n, true) => {
                        format!("{} gets the undead off {}", self.who(p), count(n as i64, "other", "others"))
                    }
                    (_, 1, false) => format!("{} gets the undead off {}", self.names(&who), self.whom(p)),
                    (_, 2, false) => format!("{} get the undead off {}", self.names(&who), self.whom(p)),
                    (_, n, false) => {
                        format!("{} get the undead off {}", count(n as i64, "other", "others"), self.whom(p))
                    }
                };
                let big = did == 0 || who.len() >= MANY_FREED;
                let on = lines.iter().map(|e| Rest::Line(e.n));
                let mut beat = Beat::new(from, "rescue", upper(text)).on(on).big(big);
                (beat.until, beat.at) = (to, self.at(lines[0]));
                all.push(beat);
            }
        }
    }

    fn beats(&self) -> Result<Vec<Beat>> {
        let p = self.p;
        let own = self.v.about(What::Person, p, 0)?;
        let knew: HashSet<u64> = self.v.known_to(p, 0)?.iter().map(|e| e.n).collect();
        let dead = self.v.standing(p)?.is_some_and(|s| !s.alive);
        let mut all = vec![];
        self.wounds(&own, &knew, dead, &mut all);
        self.deaths(&own, &mut all)?;
        self.moves(&mut all)?;
        self.fights(&own, &mut all);
        self.stands(&own, &mut all);
        self.rescues(&own, &knew, &mut all);
        self.turns(&own, &knew, &mut all)?;
        self.rounds(&own, &mut all)?;
        all.push(self.before());
        let since = self.v.aware_since(p)?;
        if let Some(t) = since {
            all.extend(self.warned(&own, t)?);
        }
        self.arrive(&mut all);
        in_order(&mut all, |b| (b.t, b.kind, noted(&b.rests)));
        let mut all = gathered(self.f, all);
        if let Some(t) = since {
            self.stays_in(t, &mut all)?;
            in_order(&mut all, |b| (b.t, b.kind, noted(&b.rests)));
        }
        Ok(all)
    }
}

/// Of two things of one kind in one tick the one the log has first came first. (Its own line is the first of
/// those it rests on: a death has the bite of the day before too. What rests on none comes after what does.)
fn noted(rests: &[Rest]) -> u64 {
    rests.iter().find_map(|r| if let Rest::Line(n) = r { Some(*n) } else { None }).unwrap_or(u64::MAX)
}

/// As it went, by when, what and what it rests on. A bite or a rescue that the log has after a death of the same
/// tick comes after it, and is not put before it for being what mostly comes first.
fn in_order<T>(all: &mut [T], of: impl Fn(&T) -> (i64, &'static str, u64)) {
    let mut died: HashMap<i64, u64> = HashMap::new();
    for (t, _, n) in all.iter().map(&of).filter(|x| matches!(x.1, "death" | "loss")) {
        let first = died.entry(t).or_insert(n);
        *first = n.min(*first);
    }
    all.sort_by_key(|x| {
        let (t, kind, n) = of(x);
        let late = matches!(kind, "bitten" | "rescue") && died.get(&t).is_some_and(|&d| n > d);
        (t, rank(if late { "death" } else { kind }), n)
    });
}

/// In one tick: what came first. (Bites and rescues are as mixed as the fight was: `noted` tells them apart.)
fn rank(kind: &str) -> u8 {
    match kind {
        "before" => 0,
        "aware" => 0,
        "fight" => 1,
        "bitten" | "rescue" | "breaks" => 2,
        "freeze" | "hide" | "run" => 3,
        "death" | "loss" | "news" => 5,
        "undead" | "fell" => 6,
        "stays" => 7,
        _ => 4,
    }
}

/// The same thing again and again is told once, with how often.
fn gathered(f: &Facts, all: Vec<Beat>) -> Vec<Beat> {
    let mut out: Vec<Beat> = vec![];
    for b in all {
        let often = matches!(
            b.kind,
            "run"
                | "supplies"
                | "freeze"
                | "hide"
                | "bar"
                | "fight"
                | "go"
                | "leave"
                | "move"
                | "door"
                | "turn"
                | "learns"
                | "evacuate"
                | "group"
                | "undead"
                | "bitten"
                | "rescue"
        );
        let who = |b: &Beat| b.head.split(' ').next().unwrap_or_default().to_string();
        // ("supplies" by whom, but one door is not another, and a turn is the same only in the same words)
        let same = |o: &Beat| {
            o.kind == b.kind
                && b.t - o.until <= AGAIN
                && match b.kind {
                    "turn" | "learns" | "door" | "group" | "undead" | "rescue" | "freeze" => o.head == b.head,
                    // (by the same one again in the same fight; a wound of its own has an hour of its own)
                    "bitten" => o.head == b.head && b.t - o.until <= 3,
                    "go" | "leave" | "move" | "evacuate" => o.head == b.head,
                    "fight" => true,
                    _ => who(o) == who(&b),
                }
        };
        // (where they came to again and again, with nothing in between)
        let there = |o: &Beat| b.kind == "reach" && o.kind == "reach" && o.head == b.head && b.t - o.until <= AGAIN;
        let last = out.len().saturating_sub(1);
        match out.iter_mut().enumerate().rev().take(12).find(|(k, o)| often && same(o) || *k == last && there(o)) {
            Some((_, o)) => {
                o.until = b.until.max(o.until);
                // (each stop on the way of one errand is no new one: only what was set out on counts)
                let same_way = b.kind == "supplies" && !b.rests.iter().any(|r| matches!(r, Rest::Line(_)));
                o.times += usize::from(!same_way);
                o.rests.extend(b.rests);
                // (what they lacked or feared the first time is not what they did every time)
                o.big |= b.big;
                o.trace = o.trace.or(b.trace);
            }
            None => out.push(b),
        }
    }
    for b in out.iter_mut().filter(|b| b.times > 1) {
        let how = match b.times {
            2 => "Twice".into(),
            n => format!("{} times", upper(count(n as i64, "", "").trim().into())),
        };
        b.why.push(format!("{how} until {}", hour(f, b.until, b.t)));
        b.rests.sort_unstable();
        b.rests.dedup();
    }
    out
}

/// "14:05", with the day if it is another than that of `beside`.
fn hour(f: &Facts, t: i64, beside: i64) -> String {
    let (a, b) = (clock(f, t), clock(f, beside));
    let (day, at) = a.split_once(", ").unwrap_or(("", &a));
    match b.split_once(", ") {
        Some((d, _)) if d == day => at.into(),
        _ => format!("{at} on {}", day.to_lowercase()),
    }
}

fn outdoors(f: &Facts, x: f64, y: f64) -> String {
    let near = f.place(x, y);
    if near.contains(" km ") {
        format!("outdoors, {near}")
    } else {
        format!("outdoors in {near}")
    }
}

/// What is said of "the whole family", said of several.
fn of_many(head: &str) -> String {
    [(" goes ", " go "), (" sets ", " set "), (" runs", " run"), (" leaves ", " leave ")]
        .iter()
        .fold(head.into(), |h: String, (one, all)| h.replacen(one, all, 1))
}

/// Whether `q` knows by now that they were bitten in `e`, or is dead and past keeping it.
pub fn noticed(v: View, q: i64, e: &Event) -> Result<bool> {
    Ok(v.standing(q)?.is_some_and(|s| !s.alive) || v.known_to(q, e.t)?.iter().any(|x| x.n == e.n))
}

/// Is it noted that they moved then?
pub fn moved(v: &View, r: &Rest) -> bool {
    let Rest::Move(q, t) = *r else { return false };
    v.path(q, t - 1).is_ok_and(|p| p.iter().any(|s| s.from == t))
        || matches!((v.then(t).standing(q), v.then(t + 1).standing(q)), (Ok(Some(a)), Ok(Some(b))) if a.place != b.place)
}

/// The first building `q` came to who set out in tick `t` (or came to in that tick), and when; none, if to none yet.
pub fn came_to(v: &View, q: i64, t: i64) -> Result<Option<(i64, i64)>> {
    let path = v.path(q, t - 1)?;
    let mut after = path.iter().skip_while(|s| s.from < t);
    Ok(after.find_map(|s| if let Place::Building(b) = s.place { Some((s.from, b)) } else { None }))
}

/// Where a row of a page says that somebody came, for the checks.
#[derive(Clone, Copy)]
enum Said {
    To(i64),
    Home,
    /// Only that they turned back.
    Back,
}

/// Who a row of a page says came where: everybody whom its first line names, or all it is about.
fn arrivals_said(row: &Value) -> Vec<(Vec<i64>, Said)> {
    let text = |k: &str| row[k].as_str().unwrap_or_default().to_string();
    let (head, all) = (text("head"), format!("{}. {}", text("head"), text("note")));
    let mut who = named(&head);
    if who.is_empty() || head.contains("whole family") {
        who = row["who"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
    }
    let mut out = vec![];
    for (k, _) in all.match_indices("come") {
        let rest = all[k..].trim_start_matches("comes ").trim_start_matches("come ").trim_start_matches("back ");
        if let Some(b) = rest.strip_prefix("to <b").and_then(|r| r.split_once('|')).and_then(|x| x.0.parse().ok()) {
            out.push((who.clone(), Said::To(b)));
        } else if rest.starts_with("home") && matches!(row["kind"].as_str(), Some("reach" | "parted" | "move")) {
            out.push((who.clone(), Said::Home));
        }
    }
    if ["They turn back", "He turns back", "She turns back"].iter().any(|x| all.contains(x)) {
        out.push((who, Said::Back));
    }
    out
}

/// For the checks: how many arrivals the rows of one page tell of, and those that are not as the paths have them. A row
/// about an arrival has the very tick of it, for everybody it names; where it is told with the setting out, all of them
/// came there, and nothing else on the page lies between the two.
pub fn arrivals_checked(v: &View, rows: &[Value]) -> Result<(usize, Vec<String>)> {
    let (mut said, mut wrong) = (0, vec![]);
    for r in rows {
        let t = r["tick"].as_i64().unwrap_or_default();
        for (who, to) in arrivals_said(r) {
            said += 1;
            let mut last = t;
            for &q in &who {
                let came = came_to(v, q, t)?;
                let there = came.is_some_and(|c| match to {
                    Said::To(b) => b == c.1,
                    Said::Home => who.iter().any(|&m| i64::from(v.facts().home[m as usize]) == c.1),
                    Said::Back => true,
                });
                last = last.max(came.map_or(t, |c| c.0));
                if !there || r["kind"] == "reach" && came.is_none_or(|c| c.0 != t) {
                    wrong.push(format!("{q} came to {came:?}, and not as in {r}"));
                }
            }
            let between = |x: &&Value| x["tick"].as_i64().is_some_and(|x| x > t && x < last);
            if let Some(x) = rows.iter().find(between).filter(|_| r["kind"] != "reach") {
                wrong.push(format!("{x} lies before they came at {last}, told in {r}"));
            }
        }
    }
    Ok((said, wrong))
}

/// Whom somebody had it from, by the line of the wound: what one of the dead had been, or whoever turned
/// beside them on the road out of the county.
fn giver(wound: &Event) -> Option<i64> {
    let key = if wound.kind == "bitten_outside" { "b" } else { "zp" };
    deed(wound, key).filter(|&q| q >= 0)
}

/// Whether it was nails and not teeth.
fn by_nails(wound: &Event) -> bool {
    wound.kind == "scratched" || wound.kind == "death" && wound.says["how"] == "scratched"
}

/// The wound that gave it to `q`: the line of a bite, a scratch, or of the death if that was the one they
/// were killed with. Of whoever turned the record says when it was; of whoever was killed and got up,
/// whether they carried it by then; of the living only that a bite does (`turned`: only of those who are
/// up). No wound is noted after the one that took, so that it is the last, whatever the others were.
fn source(v: &View, q: i64, turned: bool) -> Result<Option<Event>> {
    source_in(&v.about(What::Person, q, 0)?, v, q, turned)
}

/// The same from the lines about them, of which only their wounds, their death and their rising are read.
fn source_in(all: &[Event], v: &View, q: i64, turned: bool) -> Result<Option<Event>> {
    let mine = |e: &&Event| deed(e, "a") == Some(q);
    let hurt = |e: &&Event| mine(e) && matches!(e.kind.as_str(), "bitten" | "scratched");
    // (on the road out: of whoever turned there the record does not say when it was)
    if let Some(e) = all.iter().find(|e| mine(e) && e.kind == "bitten_outside") {
        return Ok(Some(e.clone()));
    }
    if all.iter().any(|e| mine(&e) && e.kind == "turned_outside") {
        let bite = all.iter().rfind(|e| hurt(e) && e.kind == "bitten");
        return Ok(bite.or(all.iter().rfind(hurt)).cloned());
    }
    if let Some(e) = all.iter().find(|e| mine(e) && matches!(e.kind.as_str(), "turned" | "rose")) {
        return Ok(match deed(e, "bitten_at") {
            Some(t) => all.iter().rfind(|x| hurt(x) && x.t == t),
            None => match all.iter().find(|x| mine(x) && x.kind == "death") {
                Some(d) if !v.then(d.t + 1).standing(q)?.is_some_and(|s| s.infected) => {
                    // (nobody else gets up: what killed them carried it)
                    Some(d).filter(|d| matches!(d.says["how"].as_str(), Some("bitten" | "scratched")))
                }
                // (killed before they could turn)
                _ => all.iter().rfind(|x| hurt(x) && x.t <= e.t),
            },
        }
        .cloned());
    }
    Ok(all.iter().rfind(|e| !turned && hurt(e) && e.kind == "bitten").cloned())
}

/// The wound that somebody alive who is infected carries, as of tick `t`: none is noted after the one that took.
fn carried(v: &View, q: i64, t: i64) -> Result<Option<Event>> {
    let of = v.about(What::Person, q, 0)?;
    let hurt = |e: &&Event| matches!(e.kind.as_str(), "bitten" | "scratched") && deed(e, "a") == Some(q);
    Ok(of.into_iter().rfind(|e| hurt(&e) && e.t <= t))
}

/// What they are called who are infected: "bitten", or "scratched".
pub(crate) fn wounded(v: &View, q: i64) -> Result<&'static str> {
    Ok(if carried(v, q, v.tick())?.is_some_and(|e| by_nails(&e)) { "scratched" } else { "bitten" })
}

/// What is said of those who know what they carry.
pub(crate) fn knows_of(how: &str) -> &'static str {
    if how == "scratched" {
        ", and knows what it means"
    } else {
        ", and knows it"
    }
}

/// A line of the log in words ([`sentence`]), with the wound it speaks of called what it was.
pub(crate) fn sentence_of(v: View, e: &Event, all: bool) -> Option<String> {
    let text = sentence(v.facts(), e, all)?;
    let scratch = |q: i64| carried(&v, q, e.t).ok().flatten().is_some_and(|w| by_nails(&w));
    Some(if has_the_wound(e).is_some_and(scratch) { of_a("scratch", &text) } else { text })
}

/// Everything someone has been through up to the view's moment, the oldest first.
pub fn beats(v: View, p: i64, dev: bool) -> Result<Vec<Beat>> {
    whole(v, p, dev)?.beats()
}

/// A teller who knows of their company too.
fn whole(v: View, p: i64, dev: bool) -> Result<Teller> {
    let mut t = Teller::new(v, p, dev);
    t.mates = company(v, p)?.into_iter().map(|x| x.0).take(LANES).collect();
    Ok(t)
}

fn spot(f: &Facts, p: Place) -> Value {
    match p {
        Place::Building(b) => json!({"building": b, "x": f.b_x[b as usize], "y": f.b_y[b as usize]}),
        Place::Outside(x, y) | Place::Vehicle(_, x, y) => json!({"x": x, "y": y}),
    }
}

impl Beat {
    fn to_json(&self, f: &Facts) -> Value {
        let c = clock(f, self.t);
        let (day, hour) = c.split_once(", ").unwrap_or(("", &c));
        let mut out = json!({"tick": self.t, "day": day, "hour": hour, "kind": self.kind, "head": self.head,
                             "why": self.why, "know": self.know, "big": self.big});
        if let Some(p) = self.trace {
            out["trace"] = json!(p);
        }
        if let Some(p) = self.at {
            out["at"] = spot(f, p);
        }
        out
    }
}

// ---------------------------------------------------------------- how things stand

/// How each of a household fares, seen from one of them.
fn fares(t: &Teller, q: i64, s: &Standing, knows: bool) -> Result<(&'static str, String)> {
    let now = t.v.tick();
    let mine = q == t.p;
    if !s.alive {
        let when = t.end_of(q)?.map_or(String::new(), |e| format!(" {}", brief(t.f, e.0.t, now)));
        return Ok(("dead", format!("died{when}")));
    }
    if s.gone {
        return Ok(("gone", "left".into()));
    }
    if s.infected && (knows || t.dev) {
        return Ok(("bitten", wounded(&t.v, q)?.into()));
    }
    if mine || t.v.standing(t.p)?.is_some_and(|m| !m.alive || m.gone) {
        return Ok(("well", String::new()));
    }
    if let Some(at) = usual(t, q)? {
        return Ok(("well", at.into()));
    }
    let with = t.v.together(t.p, q, (now - 288).max(0))?.last().is_some_and(|x| x.1.is_none());
    if !with && t.v.standing(t.p)?.is_some_and(|m| !m.aware) {
        return Ok(("well", String::new())); // (on an ordinary day nobody is apart)
    }
    Ok(if with { ("well", String::new()) } else { ("apart", "apart".into()) })
}

/// "at work", or "at school", for who is there on an ordinary day.
fn usual(t: &Teller, q: i64) -> Result<Option<&'static str>> {
    let k = q as usize;
    let Some(s) = t.v.standing(q)?.filter(|s| s.alive && !s.gone) else { return Ok(None) };
    let at_work = matches!(s.place, Place::Building(b) if b == i64::from(t.f.work[k]) && t.f.work[k] != t.f.home[k]);
    let last = t.v.path(q, (t.v.tick() - 288).max(0))?.last().is_some_and(|s| s.routine || s.doing == Some("routine"));
    Ok((at_work && last).then_some(if t.f.job[k] == 2 { "at school" } else { "at work" }))
}

fn v_alive(v: &View, q: i64) -> bool {
    v.standing(q).ok().flatten().is_some_and(|s| s.alive && !s.gone)
}

/// "16:55" of today, "day 2" of another.
fn brief(f: &Facts, t: i64, now: i64) -> String {
    let c = clock(f, t);
    let (day, at) = c.split_once(", ").unwrap_or(("", &c));
    if clock(f, now).starts_with(&format!("{day},")) {
        at.into()
    } else {
        day.to_lowercase()
    }
}

/// In one line, what matters most of someone now.
fn state(t: &Teller) -> Result<String> {
    let (f, p, now) = (t.f, t.p, t.v.tick());
    let Some(s) = t.v.standing(p)? else { return Ok(String::new()) };
    let she = upper(t.she(p).into());
    if !s.alive {
        let when = t.end_of(p)?.map_or(String::new(), |e| format!(" {}", hour(f, e.0.t, now)));
        let up = match t.v.undead_of(p)? {
            Some((z, _)) => match t.v.undead_end(z)? {
                Some(e) if t.fell(p, z)?.is_some() => {
                    // (put down on the day they died: until what hour)
                    let died = t.end_of(p)?.map_or(now, |x| x.0.t);
                    let at = Some(brief(f, e, died)).filter(|x| !x.starts_with("day"));
                    format!(", and was up again until {}", at.unwrap_or_else(|| brief(f, e, now)))
                }
                Some(_) => String::new(),
                None => ", and got back up".into(),
            },
            None => String::new(),
        };
        let what = if t.end_of(p)?.is_some_and(|e| e.0.kind == "turned_outside") {
            "Turned beyond the county line"
        } else {
            "Died"
        };
        return Ok(format!("{what}{}{when}{up}", if when.is_empty() { "" } else { " at" }));
    }
    let home = &f.members[f.hh[p as usize] as usize];
    let mut alive = vec![];
    let mut with = vec![];
    for &m in home.iter().filter(|m| **m != p) {
        let Some(o) = t.v.standing(m)? else { continue };
        if !o.alive {
            continue;
        }
        alive.push(m);
        let last = t.v.together(p, m, 0)?.last().copied();
        if last.is_some_and(|x| x.1.is_none()) {
            with.push(m);
        }
    }
    let lost = alive.len() + 1 < home.len();
    if s.gone {
        let who = if alive.is_empty() {
            String::new()
        } else if with.len() == home.len() - 1 {
            " with the whole family".into()
        } else if with.is_empty() {
            String::new()
        } else {
            format!(" with {}", t.names(&with))
        };
        return Ok(format!("Out of the county{who}"));
    }
    if s.infected && (s.knows_bitten || t.dev) {
        let how = wounded(&t.v, p)?;
        return Ok(upper(format!("{how}{}", if s.knows_bitten { knows_of(how) } else { ", and does not know it" })));
    }
    if let Some(at) = usual(t, p)? {
        return Ok(upper(at.into()));
    }
    Ok(match () {
        _ if home.len() == 1 => match () {
            _ if s.aware => {
                let with: Vec<i64> = t
                    .mates
                    .iter()
                    .copied()
                    .filter(|&m| {
                        v_alive(&t.v, m) && t.v.together(p, m, 0).is_ok_and(|w| w.last().is_some_and(|x| x.1.is_none()))
                    })
                    .collect();
                match with.len() {
                    0 => format!("On {} own", t.hers(p)),
                    1..=2 => format!("With {}", t.names(&with)),
                    n => format!("With {} and {}", t.name(with[0]), count(n as i64 - 1, "other", "others")),
                }
            }
            _ => "Lives alone".into(),
        },
        _ if alive.is_empty() => {
            let mine = |e: &Event| e.kind == "for_good" && list(e, "people").contains(&p);
            let new = t.v.about(What::Person, p, 0)?.iter().rfind(|e| mine(e)).and_then(|e| deed(e, "a"));
            match new.filter(|&q| v_alive(&t.v, q)) {
                Some(q) => format!("The last of the family. Lives with {} now", t.name(q)),
                None => "The last of the family".into(),
            }
        }
        _ if with.len() < alive.len() && !lost && !s.aware => "An ordinary day".into(),
        _ if with.is_empty() => {
            let since = alive.iter().filter_map(|&m| t.v.together(p, m, 0).ok()?.last()?.1).max();
            match since {
                Some(x) if now - x < SHORT => format!("Just parted from {} family", t.hers(p)),
                Some(x) => format!("Apart from {} family since {}", t.hers(p), hour(f, x, now)),
                None => format!("{she} has not seen {} family since it began", t.hers(p)),
            }
        }
        _ if with.len() == alive.len() && !lost => "With the whole family".into(),
        _ if with.len() == alive.len() => format!("With what is left of the family: {}", t.names(&with)),
        _ => {
            let rest: Vec<i64> = alive.iter().copied().filter(|m| !with.contains(m)).collect();
            format!("With {}, without {}", t.names(&with), t.names(&rest))
        }
    })
}

/// How their face is drawn, so that it is that of their figure: the body (0 a man, 1 a woman, 2 a
/// child), the colors of skin, hair and what they wear, their age, a number of their own, and
/// whether they are male.
pub fn looks(f: &Facts, q: i64) -> Value {
    let k = q as usize;
    let l = Folk::from(q as u32, f.age[k], f.male[k], f.job[k], f.hh[k] as u32);
    let c = |n: u8| format!("{:06x}", PALETTE[n as usize]);
    json!([l.body, c(l.skin), c(l.hair), c(l.top), f.age[k], q, f.male[k]])
}

/// Of somebody who got up again and is still about: as which of the undead, since when, and as what kind
/// of them, if not as one of the many.
struct Risen {
    z: i64,
    up: i64,
    variant: Option<&'static str>,
}

fn risen(v: &View, q: i64) -> Result<Option<Risen>> {
    let Some((z, up)) = v.undead_of(q)? else { return Ok(None) };
    if v.undead_end(z)?.is_some() {
        return Ok(None);
    }
    let own = v.about(What::Undead, z, up)?;
    Ok(Some(Risen { z, up, variant: own.iter().find(|e| e.kind == "special").and_then(variant) }))
}

/// Who was ready when somebody turned, so that they were down again before they were up.
pub(crate) fn put_down_by(turned: &Event) -> Option<i64> {
    deed(turned, "put_down_by").filter(|w| *w >= 0)
}

/// "howler", of the line that says what somebody got up as.
fn variant(e: &Event) -> Option<&'static str> {
    ["brute", "howler", "lurker", "runner"].into_iter().find(|k| e.says["kind"] == *k)
}

/// What that means, for whoever has not met one.
fn known_for(variant: &str) -> &'static str {
    match variant {
        "brute" => "a brute: huge, breaks down barricades, and takes guns to put down",
        "howler" => "a howler: its scream draws the undead from a kilometer around",
        "lurker" => "a lurker: silent, and seen too late",
        _ => "a runner: fast, until its legs give out",
    }
}

/// Whom one can go on with when the one followed is dead or has left: those
/// closest to them who are alive and here.
fn go_on(t: &Teller) -> Result<Vec<Value>> {
    let p = t.p;
    let here = t.v.standing(p)?.is_some_and(|s| s.alive && !s.gone);
    let mut out = vec![];
    if here {
        return Ok(out);
    }
    let near = t.kin.iter().map(|k| k.0).chain(t.mates.iter().copied()).filter(|&q| v_alive(&t.v, q));
    // (someone who can go somewhere before a small child)
    let mut near: Vec<i64> = near.collect();
    near.sort_by_key(|&q| t.f.age[q as usize] < 12);
    for q in near.into_iter().take(2) {
        let tie = t.tie(p, q).unwrap_or_else(|| "who was with them".into());
        let first = t.f.person(q).split(' ').next().unwrap_or_default().to_string();
        out.push(json!({"kind": 0, "id": q, "text": format!("{first}, {tie}")}));
    }
    Ok(out)
}

/// The people of a story: the household, or for who lives alone the family elsewhere, and then those
/// they fell in with. Each with who they are to them.
fn people(t: &Teller) -> Result<Vec<Value>> {
    let home = &t.f.members[t.f.hh[t.p as usize] as usize];
    let near = home.iter().copied().filter(|&m| m != t.p);
    let far = t.kin.iter().map(|k| k.0).filter(|m| !home.contains(m));
    let own = t.v.about(What::Person, t.p, 0)?;
    let mut out = vec![];
    let some: Vec<i64> = std::iter::once(t.p).chain(near).chain(far).take(10).collect();
    // (who has few of their own is seen with those they fell in with)
    let few = 6usize.saturating_sub(some.len()).max(2);
    for q in some.iter().copied().chain(t.mates.iter().copied().take(few)) {
        let Some(s) = t.v.standing(q)? else { continue };
        let (how, note) = fares(t, q, &s, s.knows_bitten)?;
        let unknown = how == "dead" && q != t.p && !t.v.news_of(q)?.iter().any(|l| i64::from(l.who) == t.p);
        let up = risen(&t.v, q)?;
        let (how, note) = match &up {
            Some(r) => ("turned", r.variant.unwrap_or("undead").to_string()),
            None => (how, note),
        };
        out.push(
            json!({"id": q, "looks": looks(t.f, q), "name": t.f.person(q), "first": t.f.person(q).split(' ').next(),
                        "tie": t.is_to(q, &own)?, "age": t.f.age[q as usize], "how": how, "note": note,
                        "variant": up.and_then(|r| r.variant), "home": home.contains(&q), "mate": t.mates.contains(&q),
                        "unknown": unknown, "at": spot(t.f, s.place), "where": t.place(s.place)}),
        );
    }
    Ok(out)
}

/// What became of the body of the one it tells of, if it got up and is still about.
fn body(t: &Teller) -> Result<Value> {
    let Some(r) = risen(&t.v, t.p)? else { return Ok(Value::Null) };
    let place = t.v.then(r.up + 1).path_of_undead(r.z, r.up)?.first().map(|s| plain(&t.place(s.place)));
    Ok(json!({"z": r.z, "variant": r.variant, "known_for": r.variant.map(known_for),
              "head": format!("{} is one of the undead now", upper(t.she(t.p).into())),
              "text": format!("{} body got back up{} at {}", upper(t.hers(t.p).into()),
                  place.map_or(String::new(), |p| format!(" {p},")), hour(t.f, r.up, t.v.tick()))}))
}

/// The answer to `{"do":"story"}`.
pub fn story(v: View, p: i64, dev: bool) -> Result<Value> {
    let t = whole(v, p, dev)?;
    let f = t.f;
    let mut all = t.beats()?;
    let state = plain(&state(&t)?);
    let more = all.len().saturating_sub(MOST);
    let all = all.split_off(more);
    let k = p as usize;
    let undead = v.undead_of(p)?.map(|u| u.0);
    let up = undead.is_some_and(|z| v.undead_end(z).is_ok_and(|e| e.is_none()));
    let job = if f.age[k] < 5 { "a small child".into() } else { life(v, p)? };
    Ok(json!({
        "kind": "person", "id": p, "title": f.person(p), "sub": format!("{}, {job}", f.age[k]), "state": state,
        "people": people(&t)?, "beats": all.iter().map(|b| b.to_json(f)).collect::<Vec<_>>(), "more": more,
        "whose": t.hers(p), "tick": v.tick(), "family": family_name(f, f.hh[k]), "size": f.members[f.hh[k] as usize].len(),
        "home": f.home[k], "went": go_on(&t)?, "ill": infected(&t)?, "company": t.mates.len(),
        "undead": undead, "up": up, "body": body(&t)?, "male": f.male[k], "looks": looks(f, p),
    }))
}

/// The most people a camera keeps to.
const CAST: usize = 8;

/// The answer to `{"do":"watch"}`: whom a camera that keeps to `p` has to do with (themselves, the
/// family, those they fell in with), how each of them is, and what has happened to them from tick `from`
/// on, each thing once: by name, for it is read under the picture and not in anybody's story.
///
/// Of who knows that they carry it it says since when and from what (`ill`), and of `still`, who is looked at and to whom nothing
/// happens, where they have been for how long and what for.
pub fn watch(v: View, p: i64, from: i64, still: Option<i64>, dev: bool) -> Result<Value> {
    let t = whole(v, p, dev)?;
    let mut people = people(&t)?;
    people.truncate(CAST);
    let who: Vec<i64> = people.iter().filter_map(|x| x["id"].as_i64()).collect();
    for x in people.iter_mut().filter(|x| x["how"] == "bitten") {
        let q = x["id"].as_i64().unwrap_or(-1);
        if let Some(wound) = carried(&v, q, v.tick())? {
            let knows = v.standing(q)?.is_some_and(|s| s.knows_bitten);
            let (text, fever) = unfolding::ill(v, q, &wound, knows)?;
            x["ill"] = json!({"since": wound.t, "fever": fever, "text": upper(text)});
        }
    }
    let beats = since::as_json(t.f, &since::befallen(v, &who, from, dev)?);
    let mut out = json!({"kind": "watch", "id": p, "tick": v.tick(), "from": from, "people": people, "beats": beats,
              "state": plain(&state(&t)?), "family": family_name(t.f, t.f.hh[p as usize])});
    if let Some(q) = still.filter(|q| who.contains(q)) {
        out["still"] = Teller { named: true, ..whole(v, q, dev)? }.stays_for()?;
    }
    Ok(out)
}

/// Whether they stayed for want of the nerve to run, with the undead right there. The engine says so of a decision,
/// and whoever is looked at while it holds them stands and is described that way too (`sim_core::observe::fright`).
/// Whoever could have run and did not waits because they chose to.
fn scared(e: &Event) -> bool {
    pick(e) == "stay" && e.says["froze"].is_boolean()
}

/// Whether they were killed, and did not die of what they had been given before.
fn killed(died: &Event) -> bool {
    !matches!(died.says["cause"].as_str().unwrap_or_default(), "" | "turned")
}

/// Whether there is an infection of theirs to ask about, that they or others know of.
fn infected(t: &Teller) -> Result<bool> {
    let s = t.v.standing(t.p)?;
    let known = s.is_some_and(|s| s.infected && (s.knows_bitten || t.dev || !s.alive));
    Ok(known || t.v.undead_of(t.p)?.is_some())
}

/// What someone does for a living (set when the run begins, and no later: read off their place of work).
fn life(v: View, p: i64) -> Result<String> {
    let f = v.facts();
    let k = p as usize;
    Ok(JOBS.get(f.job[k] as usize).copied().unwrap_or("").into())
}

/// "The Dawsons", by the name most of them have.
fn family_name(f: &Facts, hh: i32) -> String {
    let of = &f.members[hh as usize];
    let last = |p: i64| f.person(p).split_once(' ').map_or(String::new(), |x| x.1.to_string());
    let mut n: BTreeMap<String, usize> = BTreeMap::new();
    of.iter().for_each(|&p| *n.entry(last(p)).or_default() += 1);
    let most = of.iter().map(|&p| last(p)).max_by_key(|l| n[l]).unwrap_or_default();
    match of.len() {
        1 => f.person(of[0]),
        _ if most.ends_with(['s', 'x', 'z']) || most.ends_with("ch") || most.ends_with("sh") => format!("The {most}es"),
        _ => format!("The {most}s"),
    }
}

// ---------------------------------------------------------------- lives side by side

/// The most lines one can tell apart on a phone.
const LANES: usize = 8;

/// One row of the page: what happened to one of them, or between them.
#[derive(Clone)]
struct Row {
    t: i64,
    who: Vec<i64>,
    kind: &'static str,
    head: String,
    note: String,
    /// Another of them it came from: who phoned, who bit.
    by: Option<i64>,
    /// Of a wound: whether it was a scratch, and which of the undead gave it, on this page or not.
    wound: Option<(bool, i64)>,
    rests: Vec<Rest>,
    /// Where those it tells of came to who set out in it (`reach`).
    comes: Vec<Arrival>,
}

/// Which people to put side by side.
pub enum Of {
    Family(i64),
    Company(i64),
    These(Vec<i64>),
}

/// Those someone has been through it with who are no family of theirs: the most time together since
/// they knew that something was wrong, the closest first. (who, ticks together, how they met)
pub fn company(v: View, p: i64) -> Result<Vec<(i64, i64)>> {
    let f = v.facts();
    let near: HashSet<i64> = f.close_to(p).into_iter().map(|k| k.0).chain([p]).collect();
    let own = v.about(What::Person, p, 0)?;
    // who had to do with them, by name or as one of a group
    let mut with: BTreeMap<i64, i64> = BTreeMap::new();
    let mut groups: BTreeSet<i64> = v.standing(p)?.and_then(|s| s.group).into_iter().collect();
    for e in &own {
        groups.extend(
            deed(e, "g")
                .filter(|g| *g >= 0 && matches!(e.kind.as_str(), "group_formed" | "group_join" | "group_leave")),
        );
        let deep = match e.kind.as_str() {
            "bond" | "together" => 600,
            "for_good" | "took_in" | "treated" | "led_out" | "waited_for" | "amputation" | "confess" | "guilt"
            | "found_child" => 60,
            _ => continue,
        };
        for q in [deed(e, "a"), deed(e, "b")].into_iter().flatten().filter(|q| *q >= 0 && !near.contains(q)) {
            *with.entry(q).or_default() += deep;
        }
    }
    let mut met: BTreeSet<i64> = with.keys().copied().collect();
    for g in groups {
        let all = v.members(g)?;
        let mine: Vec<(i64, i64)> =
            all.iter().filter(|m| m.who == p).map(|m| (m.from, m.to.unwrap_or(v.tick()))).collect();
        for m in all.iter().filter(|m| !near.contains(&m.who)) {
            let to = m.to.unwrap_or(v.tick());
            let both: i64 = mine.iter().map(|x| (x.1.min(to) - x.0.max(m.from)).max(0)).sum();
            if both > 0 {
                met.insert(m.who);
            }
        }
    }
    let mut out = vec![];
    for q in met.into_iter().take(60) {
        let side: i64 = v.together(p, q, 0)?.iter().map(|w| w.1.unwrap_or(v.tick()) - w.0).sum();
        let score = side + with.get(&q).copied().unwrap_or(0);
        if score >= SHORT {
            out.push((q, side, score));
        }
    }
    out.sort_by_key(|x| (-x.2, x.0));
    Ok(out.into_iter().map(|x| (x.0, x.1)).collect())
}

/// Who was with whom, without what lasted no longer than a walk around the house.
fn settled(v: &View, who: &[i64], least: i64) -> Result<Vec<(i64, Vec<Vec<i64>>)>> {
    let all = v.sides(who)?;
    let mut sides: Vec<(i64, Vec<Vec<i64>>)> = vec![];
    for (k, (at, s)) in all.iter().enumerate() {
        let to = all.get(k + 1).map_or(v.tick(), |n| n.0);
        // (who died or rose changes at once; who was where only when it lasted)
        let same = sides.last().is_some_and(|l| {
            let mut a: Vec<i64> = l.1.concat();
            let mut b = s.concat();
            a.sort_unstable();
            b.sort_unstable();
            a == b
        });
        if (!same || to - at >= least || k + 1 == all.len()) && sides.last().is_none_or(|l| l.1 != *s) {
            sides.push((*at, s.clone()));
        }
    }
    Ok(sides)
}

/// The answer to `{"do":"lines"}`: rows in the order of time, each with who was with whom after it.
pub fn lines(v: View, of: &Of, dev: bool) -> Result<Value> {
    let f = v.facts();
    let (what, who, at) = match of {
        Of::Family(p) => ("family", f.members[f.hh[*p as usize] as usize].clone(), *p),
        Of::Company(p) => {
            ("company", std::iter::once(*p).chain(company(v, *p)?.into_iter().map(|x| x.0)).take(LANES).collect(), *p)
        }
        Of::These(all) => ("these", all.clone(), all[0]),
    };
    let more = who.len().saturating_sub(LANES);
    let who: Vec<i64> = who.into_iter().take(LANES).collect();
    let family = what == "family";
    let teller = |p: i64| Teller {
        f,
        v,
        p,
        // (all of them by their first names, and their own ties besides)
        kin: {
            let mut k: Vec<(i64, &'static str)> = if p >= 0 { f.close_to(p) } else { vec![] };
            let others = who.iter().filter(|m| **m != p && !k.iter().any(|x| x.0 == **m)).map(|&m| (m, "household"));
            let others: Vec<_> = others.collect();
            k.extend(others);
            k
        },
        dev,
        named: true,
        mates: vec![],
        lanes: who.clone(),
        live: false,
    };
    let t = teller(-1);
    let sides = settled(&v, &who, if family { 6 } else { 12 })?;
    let mut rows: Vec<Row> = vec![];
    for &m in &who {
        let mine = teller(m);
        let own = v.about(What::Person, m, 0)?;
        let knew: HashSet<u64> = v.known_to(m, 0)?.iter().map(|e| e.n).collect();
        let dead = v.standing(m)?.is_some_and(|s| !s.alive);
        let mut all = vec![];
        mine.wounds(&own, &knew, dead, &mut all);
        mine.deaths(&own, &mut all)?;
        for e in own.iter().filter(|e| e.kind == "escaped" && deed(e, "a") == Some(m)) {
            let text = mine.line(e).unwrap_or_default();
            all.push(Beat::new(e.t, "gone", text).on([Rest::Line(e.n)]));
        }
        // (who of them got one of the undead off another)
        let helped = |e: &&Event| e.kind == "pulled_off" && deed(e, "b") == Some(m);
        for e in own.iter().filter(helped).filter(|e| deed(e, "a").is_some_and(|a| who.contains(&a))) {
            all.push(Beat::new(e.t, "rescue", mine.line(e).unwrap_or_default()).on([Rest::Line(e.n)]));
        }
        for b in all {
            let wound = own.iter().find(|e| b.kind == "bitten" && b.rests.contains(&Rest::Line(e.n)));
            let by = match b.kind {
                "bitten" => wound.and_then(giver),
                "rescue" => own.iter().find(|e| b.rests.contains(&Rest::Line(e.n))).and_then(|e| deed(e, "a")),
                "news" => b.rests.iter().find_map(|r| match *r {
                    Rest::News(w, at, d) => {
                        let news = v.news_of(d).ok()?;
                        news.iter().find(|l| i64::from(l.who) == w && i64::from(l.t) == at).map(|l| i64::from(l.by))
                    }
                    _ => None,
                }),
                "death" | "gone" | "fell" => None,
                _ => continue,
            };
            let by = by.filter(|b| who.contains(b));
            let of_them = b.rests.iter().any(|r| matches!(r, Rest::News(_, _, d) if who.contains(d)));
            if b.kind == "news" && !(by.is_some() && of_them) {
                continue; // (news from elsewhere is in their own story)
            }
            let wound = wound.map(|e| (e.kind == "scratched", deed(e, "z").unwrap_or(-1)));
            // (several scratches by the same one in one fight are one, and so are a scratch and a bite in
            // one tick; a bite that comes later has a time of its own)
            let same = rows.iter_mut().find(|r| {
                r.kind == b.kind
                    && match b.kind {
                        "gone" => r.t == b.t,
                        "bitten" => {
                            let of = |w: Option<(bool, i64)>| w.map(|w| w.1);
                            r.who == [m]
                                && of(r.wound) == of(wound)
                                && (r.t == b.t || r.wound == wound && b.t - r.t <= 3)
                        }
                        _ => false,
                    }
            });
            if let Some(r) = same {
                if b.kind == "gone" {
                    r.who.push(m);
                } else if wound.is_some_and(|w| !w.0) && r.wound.is_some_and(|w| w.0) {
                    // (told as the bite it is, and when it was one: somebody may have got them loose before that)
                    (r.head, r.wound) = (b.head, wound);
                    r.rests.splice(0..0, b.rests);
                    continue;
                }
                r.rests.extend(b.rests);
                continue;
            }
            let note = match b.kind {
                "death" => b.know,
                "fell" => b.why.join(". "),
                _ => String::new(),
            };
            rows.push(Row {
                t: b.t,
                who: vec![m],
                kind: b.kind,
                head: b.head,
                note,
                by,
                wound,
                rests: b.rests,
                comes: vec![],
            });
        }
        // someone put beside people who are no family of theirs: the turning points of their own story,
        // or there would be nothing to compare them by
        if what == "these" && !who.iter().any(|&q| q != m && f.hh[q as usize] == f.hh[m as usize]) {
            let own = Teller { kin: f.close_to(m), ..teller(m) };
            let told =
                |b: &Beat| matches!(b.kind, "bitten" | "death" | "gone" | "fell" | "undead" | "aware" | "rescue");
            for b in own.beats()?.into_iter().filter(|b| b.big && !told(b)) {
                let head = match b.head.strip_prefix("The whole family ") {
                    Some(rest) => {
                        let (does, rest) = rest.split_once(' ').unwrap_or((rest, ""));
                        let does = does.strip_suffix(if does == "goes" { "es" } else { "s" }).unwrap_or(does);
                        format!("{} and {} family {does} {rest}", own.name(m), own.hers(m))
                    }
                    None => b.head,
                };
                // ("without him", "his sister": of whom, among several)
                let name = own.name(m);
                let head = match head.strip_suffix(&format!(" without {}", own.her(m))) {
                    Some(rest) => format!("{rest} without {name}"),
                    None => head.replacen(&format!(", {} ", own.hers(m)), &format!(", {name}'s "), 1),
                };
                let she = format!("{} ", upper(own.she(m).into()));
                let know = b.know.strip_prefix(&she).map(|rest| format!("{name} {rest}"));
                let note = if b.kind == "loss" { know.unwrap_or(b.know) } else { String::new() };
                rows.push(Row {
                    t: b.t,
                    who: vec![m],
                    kind: b.kind,
                    head,
                    note,
                    by: None,
                    wound: None,
                    rests: b.rests,
                    comes: b.comes,
                });
            }
        }
    }
    for r in rows.iter_mut().filter(|r| r.kind == "gone" && r.who.len() > 1) {
        let how = r.head.split_once(" crosses ").map_or("the county line".to_string(), |x| x.1.to_string());
        r.head =
            format!("{} cross {how}", if r.who.len() == who.len() { "All of them".into() } else { t.names(&r.who) });
    }
    ways(&t, &sides, family, &mut rows)?;
    if what == "these" {
        once(&v, &mut rows)?;
    } else if family {
        left(&t, &who, &mut rows)?;
    }
    reach(&who, &mut rows);
    rows.sort_by_key(|r| r.who.clone());
    in_order(&mut rows, |r| (r.t, r.kind, noted(&r.rests)));
    let up_at = |x: i64| -> Vec<i64> {
        who.iter().copied().filter(|&m| v.undead_of(m).ok().flatten().is_some_and(|u| u.1 <= x)).collect()
    };
    let after = |x: i64| sides.iter().rfind(|s| s.0 <= x).map_or(vec![], |s| s.1.clone());
    // (whoever is no more at the end of that moment is still there in what comes before it: they save somebody, and die)
    let with = |x: i64, still: &[i64]| {
        let (mut all, was) = (after(x), after(x - 1));
        for &m in still {
            if all.iter().any(|g| g.contains(&m)) {
                continue;
            }
            let Some(own) = was.iter().find(|g| g.contains(&m)) else { continue };
            match all.iter_mut().max_by_key(|g| g.iter().filter(|q| own.contains(q)).count()) {
                Some(g) if g.iter().any(|q| own.contains(q)) => {
                    g.push(m);
                    g.sort_by_key(|q| who.iter().position(|w| w == q));
                }
                _ => all.push(vec![m]),
            }
        }
        all
    };
    let mut out: Vec<Value> = vec![];
    let mut put =
        |t_: i64, kind: &str, head: &str, note: &str, who: &[i64], by: Option<i64>, rests: &[Rest], still: &[i64]| {
            let c = clock(f, t_);
            let (day, hour) = c.split_once(", ").unwrap_or(("", &c));
            let lines: Vec<u64> =
                rests.iter().filter_map(|r| if let Rest::Line(n) = r { Some(*n) } else { None }).collect();
            out.push(
                json!({"tick": t_, "day": day, "hour": hour, "kind": kind, "head": head, "note": note, "who": who,
                        "by": by, "sides": with(t_, still), "up": up_at(t_), "lines": lines}),
            );
        };
    if let Some(first) = sides.first() {
        let n = first.1.len();
        let head = match () {
            _ if who.len() < 2 => String::new(),
            _ if n == 1 && who.len() == 2 => "The two of them together".to_string(),
            _ if n == 1 => format!("All {} together", count(who.len() as i64, "", "").trim()),
            _ if n == who.len() => "Each in a place of their own".into(),
            _ => "Not all in one place".into(),
        };
        put(first.0, "start", &head, "", &who, None, &[], &[]);
    }
    for (k, r) in rows.iter().enumerate() {
        let next = rows[k + 1..].iter().take_while(|n| n.t == r.t);
        let still: Vec<i64> = next.filter(|n| n.kind == "death").flat_map(|n| n.who.clone()).collect();
        put(r.t, r.kind, &r.head, &r.note, &r.who, r.by, &r.rests, &still);
    }
    let mut living = vec![];
    let mut gone = 0;
    for &m in &who {
        let s = v.standing(m)?;
        if s.as_ref().is_some_and(|s| s.alive) {
            living.push(m);
            gone += usize::from(s.is_some_and(|s| s.gone));
        }
    }
    // (what somebody became is with nobody, and parts nobody)
    let living_sides: Vec<_> =
        sides.last().map_or(vec![], |s| s.1.iter().filter(|g| g.iter().any(|m| living.contains(m))).cloned().collect());
    let title = match what {
        "family" => family_name(f, f.hh[at as usize]),
        "company" => format!("{} and company", f.person(at)),
        _ => plain(&t.names(&who)),
    };
    let one = Teller { kin: f.close_to(at), ..teller(at) };
    let own = v.about(What::Person, at, 0)?;
    let mut lanes = vec![];
    for &m in &who {
        let Some(s) = v.standing(m)? else { continue };
        let (how, note) = fares(&one, m, &s, s.knows_bitten)?;
        let up = risen(&v, m)?;
        let (how, note) = match &up {
            Some(r) => ("turned", r.variant.unwrap_or("undead").to_string()),
            None => (how, note),
        };
        let first = plain(&t.name(m));
        lanes.push(json!({"id": m, "looks": looks(f, m), "name": f.person(m), "first": first, "age": f.age[m as usize],
                          "tie": one.is_to(m, &own)?, "how": how, "note": note, "variant": up.and_then(|r| r.variant)}));
    }
    Ok(json!({"kind": "lines", "what": what, "id": at, "title": title,
              "sub": if family { f.building(f.home[at as usize].into()) } else { String::new() },
              "state": still(who.len(), living.len(), gone, if family && calm(&v, &who, v.tick())? { &[] } else { &living_sides }), "lanes": lanes, "more": more, "rows": out,
              "tick": v.tick(), "clock": clock(f, v.tick())}))
}

/// How many of them are alive, and whether together.
/// (`sides`: who of the living is with whom; none, where that is not to be told.)
fn still(all: usize, alive: usize, gone: usize, sides: &[Vec<i64>]) -> String {
    let n = |n: usize| count(n as i64, "", "").trim().to_string();
    let who = match alive {
        0 if all == 1 => return "Dead".into(),
        0 => return "None of them is alive".into(),
        _ if all == 1 => "Alive".to_string(),
        a if a == all => {
            if all == 2 {
                "Both alive".into()
            } else {
                format!("All {} alive", n(all))
            }
        }
        a => format!("{} of {} alive", upper(n(a)), n(all)),
    };
    let how = match () {
        _ if gone == alive && all > 1 => ", out of the county",
        _ if gone > 0 => ", some of them out of the county",
        _ if alive > 1 && sides.len() > 1 => ", not all together",
        _ if alive > 1 && !sides.is_empty() => ", together",
        _ => "",
    };
    format!("{who}{how}")
}

/// Does none of them know yet, at `t`, that anything is wrong?
fn calm(v: &View, who: &[i64], t: i64) -> Result<bool> {
    for &m in who {
        if v.aware_since(m)?.is_some_and(|a| a <= t) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Where those who set out came to, on a page of several: as [`Teller::arrive`] has it for one.
fn reach(who: &[i64], rows: &mut Vec<Row>) {
    // (on a page of strangers several of them tell of one arrival)
    let mut own: Vec<Row> = vec![];
    let told = |r: &Row, at: i64, of: &[i64]| {
        r.t == at
            && matches!(r.kind, "met" | "door" | "refuge" | "reach")
            && r.who.iter().chain(&r.by).any(|m| of.contains(m))
    };
    for r in std::mem::take(rows) {
        if r.kind != "reach" || !own.iter().any(|o| told(o, r.t, &r.who)) {
            own.push(r);
        }
    }
    let mut out: Vec<Row> = vec![];
    while let Some(k) = own.iter().position(|a| {
        let on_the_way = |last: i64| own.iter().chain(&out).any(|r| r.t > a.t && r.t < last);
        a.comes.iter().any(|c| c.all.is_none_or(on_the_way))
    }) {
        for c in std::mem::take(&mut own[k].comes) {
            let of: Vec<i64> = c.who.iter().copied().filter(|m| who.contains(m)).collect();
            if of.is_empty() || own.iter().chain(&out).any(|r| told(r, c.t, &of)) {
                continue;
            }
            let rests = c.rests;
            let (note, comes) = (String::new(), vec![]);
            out.push(Row { t: c.t, who: of, kind: "reach", head: c.head, note, by: None, wound: None, rests, comes });
        }
    }
    for r in &mut own {
        if let Some(c) = std::mem::take(&mut r.comes).into_iter().next() {
            let note = [std::mem::take(&mut r.note), c.said];
            r.note = note.into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(". ");
        }
    }
    own.extend(out);
    *rows = own;
}

/// Who of a family left one of them behind and who stayed, also where all are still about the same place after
/// it: that somebody went on and somebody did not is what the hour was about.
fn left(t: &Teller, who: &[i64], rows: &mut Vec<Row>) -> Result<()> {
    let mut all: BTreeMap<u64, Event> = BTreeMap::new();
    for &m in who {
        let own = t.v.about(What::Person, m, 0)?;
        let kinds = ["left_behind", "kin_stayed", "kin_went_on"];
        all.extend(own.into_iter().filter(|e| kinds.contains(&&*e.kind)).map(|e| (e.n, e)));
    }
    let here = |e: &Event, k: &str| deed(e, k).filter(|x| who.contains(x));
    for e in all.values().filter(|e| e.kind == "left_behind") {
        let (Some(a), Some(says)) = (deed(e, "a"), t.line(e)) else { continue };
        let left = |e: &Event| -> Vec<i64> {
            let also = e.says["also"].as_array().into_iter().flatten().filter_map(Value::as_i64);
            deed(e, "b").into_iter().chain(also).collect()
        };
        // (what those of the children's own chose, who walked with them: some stay, and some go on)
        let own = |k: &&Event| {
            let (of, whom) = (left(k), left(e));
            k.kind != "left_behind"
                && k.t == e.t
                && deed(k, "leader") == Some(a)
                && of.into_iter().any(|x| whom.contains(&x))
        };
        let chose: Vec<&Event> = all.values().filter(own).collect();
        let note = chose.iter().filter_map(|k| t.line(k)).collect::<Vec<_>>().join(". ");
        let lines: Vec<Rest> = std::iter::once(e.n).chain(chose.iter().map(|k| k.n)).map(Rest::Line).collect();
        if let Some(r) = rows.iter_mut().find(|r| r.rests.contains(&Rest::Line(e.n))) {
            r.note = if note.is_empty() { std::mem::take(&mut r.note) } else { note };
            r.rests.extend(lines.into_iter().skip(1));
        } else if here(e, "a").is_some() && here(e, "b").is_some() || !chose.is_empty() {
            let first = here(e, "a").or(chose.iter().find_map(|k| here(k, "a"))).unwrap_or(who[0]);
            let kind = "parted";
            // (one of another family was named first: what is told here is theirs)
            let (says, note) = match here(e, "a").or(here(e, "b")) {
                None => (note, format!("{} leaves them behind", upper(t.name(a)))),
                Some(_) => (says, note),
            };
            rows.push(Row {
                t: e.t,
                who: vec![first],
                kind,
                head: says,
                note,
                by: None,
                wound: None,
                rests: lines,
                comes: vec![],
            });
        }
    }
    Ok(())
}

/// On a page of people who are no family, each tells their own story: what several of them were in is told
/// once, by whoever did it, and nobody "meets" or "leaves" whom a line beside it says they found or lost.
fn once(v: &View, rows: &mut Vec<Row>) -> Result<()> {
    let line = |r: &Row| r.rests.iter().find_map(|x| if let Rest::Line(n) = x { Some(*n) } else { None });
    // (who did it, and between whom it was)
    let mut deeds: HashMap<u64, (Option<i64>, Option<i64>, String, i64)> = HashMap::new();
    let all: BTreeSet<i64> = rows.iter().flat_map(|r| r.who.iter().copied()).collect();
    for &m in &all {
        for e in v.about(What::Person, m, 0)? {
            deeds.insert(e.n, (deed(&e, "a"), deed(&e, "b"), e.kind.clone(), e.t));
        }
    }
    let mut kept: Vec<Row> = vec![];
    for r in std::mem::take(rows) {
        let same = line(&r).and_then(|n| {
            let tells = |k: &Row| k.t == r.t && k.rests.contains(&Rest::Line(n));
            kept.iter()
                .position(|k| tells(k) && (k.kind == r.kind || [k.kind, r.kind].contains(&"death")))
                .map(|k| (k, n))
        });
        let Some((k, n)) = same else {
            kept.push(r);
            continue;
        };
        let did = deeds.get(&n).and_then(|d| d.0);
        let better = r.kind == "death" || kept[k].kind != "death" && did.is_some_and(|a| r.who.contains(&a));
        let (mut one, other) = if better { (r, None) } else { (kept[k].clone(), Some(r)) };
        let other = other.unwrap_or_else(|| kept[k].clone());
        one.who.extend(other.who.iter().filter(|m| !one.who.contains(m)).copied().collect::<Vec<_>>());
        one.rests.extend(other.rests);
        kept[k] = one;
    }
    // (an hour, here and there, is how long it takes until they count as together or apart)
    let between = |r: &Row, kinds: &[&str]| {
        // (whom they parted from the row does not say: one of the others here)
        let pair: Vec<i64> = r.who.iter().copied().chain(r.by).collect();
        let here = |x: &Option<i64>| x.is_some_and(|x| all.contains(&x));
        kept.iter().filter_map(line).filter_map(|n| deeds.get(&n)).any(|(a, b, kind, t)| {
            let of = |x: &Option<i64>| x.is_some_and(|x| pair.contains(&x));
            kinds.contains(&kind.as_str())
                && (t - r.t).abs() <= 12
                && if r.kind == "met" { of(a) && of(b) } else { (of(a) || of(b)) && here(a) && here(b) }
        })
    };
    let told: Vec<bool> = kept
        .iter()
        .map(|r| match r.kind {
            "met" => between(r, &["found_child", "took_in", "group_join"]),
            "parted" if line(r).is_none() => between(r, &["left_behind", "parted", "cast_out"]),
            _ => false,
        })
        .collect();
    let mut told = told.into_iter();
    kept.retain(|_| !told.next().unwrap_or(false));
    *rows = kept;
    Ok(())
}

/// What parted them and brought them together, read off who was with whom.
fn ways(t: &Teller, sides: &[(i64, Vec<Vec<i64>>)], family: bool, rows: &mut Vec<Row>) -> Result<()> {
    let v = &t.v;
    let up = |m: i64, at: i64| -> Result<bool> { Ok(v.undead_of(m)?.is_some_and(|u| u.1 <= at)) };
    let mut met: HashSet<(i64, i64)> = HashSet::new();
    let pair = |a: i64, b: i64| (a.min(b), a.max(b));
    // those who parted for work or school, which nothing says
    let mut usually: HashSet<(i64, i64)> = HashSet::new();
    if let Some(s) = sides.first() {
        for g in &s.1 {
            g.iter().for_each(|&a| {
                g.iter().for_each(|&b| {
                    met.insert(pair(a, b));
                })
            });
        }
    }
    for w in sides.windows(2) {
        let (old, (at, new)) = (&w[0].1, &w[1]);
        let at = *at;
        let was = |m: i64| old.iter().position(|g| g.contains(&m));
        // parted: of one side then, of several now
        for g in old {
            let parts: Vec<Vec<i64>> = new
                .iter()
                .map(|n| n.iter().copied().filter(|m| g.contains(m)).collect::<Vec<i64>>())
                .filter(|p| !p.is_empty())
                .collect();
            if parts.len() < 2 || up(parts[0][0], at)? {
                continue;
            }
            // (who rose is with other company; that is told with the death)
            let mut parts: Vec<Vec<i64>> = parts
                .into_iter()
                .map(|p| p.into_iter().filter(|&m| !up(m, at).unwrap_or(false)).collect::<Vec<_>>())
                .filter(|p| !p.is_empty())
                .collect();
            if parts.len() < 2 {
                continue;
            }
            // those who went, and those who stayed: the record of who moved tells
            let went = |p: &Vec<i64>| p.iter().any(|&m| t.moved(&Rest::Move(m, at)));
            parts.sort_by_key(|p| (!went(p), p.len()));
            let (first, rest) = parts.split_first().expect("two or more");
            let mut told: Option<Beat> = None;
            for &m in first {
                let path = v.path(m, (at - 1).max(0))?;
                let Some(k) = path.iter().position(|s| s.from == at).filter(|k| *k > 0) else { continue };
                let next = path[k..].iter().map(|s| s.place).find(|p| matches!(p, Place::Building(_)));
                if path[k].routine {
                    break;
                }
                told = t.leaves(m, &path[k], path[k - 1].place, next, first)?;
                break;
            }
            let left = t.names(&rest.concat());
            let does = if first.len() == 1 { "leaves" } else { "leave" };
            let mut comes = vec![];
            let (head, note, mut rests) = match told {
                Some(b) => {
                    let head = b.head.replacen("The whole family", &t.names(first), 1);
                    let head =
                        if first.len() > 1 && b.head.starts_with("The whole family") { of_many(&head) } else { head };
                    let one = if rest.concat().len() == 1 { "is" } else { "are" };
                    let them = if first.len() == 1 { t.her(first[0]) } else { "them" };
                    comes = b.comes;
                    (head, format!("{left} {one} not with {them}"), b.rests)
                }
                None if family && t.lost(&parts.concat(), at)? => {
                    let all = parts.concat();
                    let mut behind = None;
                    for &m in &all {
                        let own = v.about(What::Person, m, at)?;
                        behind = own.into_iter().find(|e| {
                            e.kind == "left_behind" && e.t <= at && deed(e, "a").is_some_and(|a| all.contains(&a))
                        });
                        if behind.is_some() {
                            break;
                        }
                    }
                    let place = v.then(at + 1).standing(first[0])?.map(|s| upper(t.place(s.place)));
                    let few = parts.iter().min_by_key(|p| p.len()).expect("two or more");
                    // (who went on without a child, and so was apart from the others, has that line: `left`)
                    let went = |e: &Event| e.kind == "kin_went_on" && e.t == at && deed(e, "a") == Some(few[0]);
                    if parts.len() == 2 && v.about(What::Person, few[0], at)?.iter().any(went) {
                        continue;
                    }
                    let (head, rests) = match behind.and_then(|e| Some((t.line(&e)?, e.n))) {
                        Some((says, n)) => (says, vec![Rest::Line(n)]),
                        None => (t.apart_now(&parts), vec![]),
                    };
                    (head, place.unwrap_or_default(), rests)
                }
                None if family => {
                    // (an ordinary day: shown until they know that there are no more of them)
                    let left = rest.concat();
                    usually.extend(first.iter().flat_map(|&a| left.iter().map(move |&b| pair(a, b))));
                    if !calm(v, &parts.concat(), at)? {
                        continue;
                    }
                    let head = t.off(&parts.concat(), at)?;
                    if head.is_empty() {
                        continue;
                    }
                    (head, String::new(), vec![])
                }
                None => (format!("{} {does} {left}", t.names(first)), String::new(), vec![]),
            };
            rests.extend(first.iter().map(|&m| Rest::Move(m, at)).filter(|r| t.moved(r)));
            rows.push(Row {
                t: at,
                who: first.clone(),
                kind: "parted",
                head,
                note,
                by: None,
                wound: None,
                rests,
                comes,
            });
        }
        // together: of several sides then, of one now
        for g in new {
            let mut from: Vec<Vec<i64>> = vec![];
            for &m in g.iter().filter(|m| was(**m).is_some()) {
                match from.iter_mut().find(|x| was(x[0]) == was(m)) {
                    Some(x) => x.push(m),
                    None => from.push(vec![m]),
                }
            }
            if from.len() < 2 {
                continue;
            }
            let dead = up(from[0][0], at)?;
            from.sort_by_key(|x| {
                (std::cmp::Reverse(x.iter().filter(|&&m| t.moved(&Rest::Move(m, at))).count()), x.len())
            });
            let (first, rest) = from.split_first().expect("two or more");
            let rest = rest.concat();
            let known = first.iter().any(|&a| rest.iter().any(|&b| met.contains(&pair(a, b))));
            let place = v.then(at + 1).standing(first[0])?.filter(|s| s.alive).map(|s| s.place);
            let is = if first.len() == 1 { "is" } else { "are" };
            let easy = family && calm(v, g, at)?;
            let home = first.iter().all(|&m| {
                place == Some(Place::Building(t.f.home[m as usize].into()))
                    && (easy || rest.iter().all(|&b| usually.contains(&pair(m, b))))
            });
            usually.retain(|x| !first.iter().any(|&a| rest.iter().any(|&b| *x == pair(a, b))));
            let head = match (dead, known) {
                (false, _) if home && (known || easy) => {
                    format!("{} {} home", t.names(first), if first.len() == 1 { "comes" } else { "come" })
                }
                (true, _) => format!("What had been {} {is} among the undead with {}", t.names(first), t.names(&rest)),
                (_, true) => format!("{} {is} with {} again", t.names(first), t.names(&rest)),
                _ if first.len() == 1 => format!("{} meets {}", t.names(first), t.names(&rest)),
                _ => format!("{} meet {}", t.names(first), t.names(&rest)),
            };
            // (home from an ordinary day)
            let usual = first
                .iter()
                .all(|&m| v.path(m, (at - 1).max(0)).is_ok_and(|p| p.iter().any(|s| s.from == at && s.routine)));
            g.iter().for_each(|&a| {
                g.iter().for_each(|&b| {
                    met.insert(pair(a, b));
                })
            });
            if usual && family && !easy {
                continue;
            }
            let mut rests: Vec<Rest> =
                first.iter().chain(&rest).map(|&m| Rest::Move(m, at)).filter(|r| t.moved(r)).collect();
            let mut note = place.map_or(String::new(), |p| upper(t.place(p)));
            if let Some((why, n)) = if dead || home && easy { None } else { t.sought(first, &rest, at)? } {
                note = [note, why].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(". ");
                rests.push(Rest::Line(n));
            }
            let kind = if dead { "joined" } else { "met" };
            rows.push(Row {
                t: at,
                who: first.clone(),
                kind,
                head: upper(head),
                note,
                by: rest.first().copied(),
                wound: None,
                rests,
                comes: vec![],
            });
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- how a crowd of the undead came to be

/// One of a crowd.
struct InCrowd {
    z: i64,
    was: Option<i64>,
    /// Up since, and with the crowd since.
    up: i64,
    since: i64,
    /// Another of them who gave it to them, and whether by a scratch.
    by: Option<(i64, bool)>,
}

/// The answer to `{"do":"horde"}`: everyone in the crowd `z` is in, by when they came to it.
pub fn horde(v: View, z: i64) -> Result<Value> {
    let f = v.facts();
    let t = Teller { f, v, p: -1, kin: vec![], dev: false, named: true, mates: vec![], lanes: vec![], live: false };
    let all = v.pack_of(z)?;
    let Some(frame) = v.frame()? else { return Ok(json!({"error": "nothing was noted then"})) };
    let was = |z: i64| frame.was.get(z as usize).map(|&p| i64::from(p)).filter(|&p| p >= 0);
    // (up since, with it since, which, who)
    let mut of: Vec<(i64, i64, i64, Option<i64>)> = vec![];
    for &q in all.iter().take(400) {
        let up = was(q).and_then(|p| v.undead_of(p).ok().flatten()).map_or(0, |u| u.1);
        let since = if q == z {
            up
        } else {
            v.undead_together(z, q)?.last().filter(|w| w.1.is_none()).map_or(v.tick(), |w| w.0)
        };
        of.push((up, since, q, was(q)));
    }
    // (this one has been with a crowd since the first of the others came)
    if let Some(first) = of.iter().filter(|x| x.2 != z).map(|x| x.1).min() {
        of.iter_mut().filter(|x| x.2 == z).for_each(|x| x.1 = first.max(x.0));
    }
    let who: HashSet<i64> = of.iter().filter_map(|x| x.3).collect();
    // (whom each of them gave it to: by a bite, by a scratch)
    let mut gave: BTreeMap<i64, [usize; 2]> = BTreeMap::new();
    let mut each = vec![];
    for &(up, since, q, p) in &of {
        let by = match p {
            Some(p) => {
                source(&v, p, true)?.and_then(|e| Some((giver(&e)?, by_nails(&e)))).filter(|b| who.contains(&b.0))
            }
            None => None,
        };
        by.iter().for_each(|b| gave.entry(b.0).or_default()[usize::from(b.1)] += 1);
        each.push(InCrowd { z: q, was: p, up, since, by });
    }
    each.sort_by_key(|x| (x.up, x.z));
    // what each got up as, and what they had in common before
    let kinds: BTreeMap<i64, &'static str> =
        v.since(0, |k| k == "special")?.iter().filter_map(|e| Some((deed(e, "z")?, variant(e)?))).collect();
    let rose = |x: &InCrowd| v.then(x.up + 1).path_of_undead(x.z, x.up).ok().and_then(|s| s.first().map(|s| s.place));
    let rose: Vec<Option<Place>> = each.iter().map(rose).collect();
    let of: Vec<(Option<i64>, Option<i64>)> = each
        .iter()
        .zip(&rose)
        .map(|(x, r)| (x.was, r.and_then(|r| if let Place::Building(b) = r { Some(b) } else { None })))
        .collect();
    let bonds: Vec<Value> = circle::bonds(v, &of)
        .into_iter()
        .map(|(head, kind, who)| {
            let who: Vec<Value> = who.into_iter().map(|(k, was)| json!({"at": k, "is": was})).collect();
            json!({"head": head, "kind": kind, "who": who})
        })
        .collect();
    let one = |(x, place): (&InCrowd, &Option<Place>)| {
        let InCrowd { z: q, was: p, up, since, by } = *x;
        let [bit, scratched] = p.and_then(|p| gave.get(&p).copied()).unwrap_or_default();
        let place = place.map(|p| plain(&t.place(p)));
        json!({"z": q, "id": p, "looks": p.map(|p| looks(f, p)), "name": p.map_or("One of the undead".into(), |p| f.person(p)),
               "age": p.map(|p| f.age[p as usize]), "up": up, "up_clock": clock(f, up), "since": since,
               "since_clock": clock(f, since), "by": by.map(|b| b.0), "by_scratch": by.is_some_and(|b| b.1),
               "bit": bit, "scratched": scratched, "tie": p.zip(by).and_then(|(p, b)| t.tie(b.0, p)), "rose": place, "variant": kinds.get(&q),
               "known_for": kinds.get(&q).map(|k| known_for(k))})
    };
    let first = each.first().map(|x| x.up);
    // how it grew: how many were with it, whenever that changed
    let mut when: Vec<i64> = each.iter().map(|x| x.since).collect();
    when.sort_unstable();
    let grew: Vec<Value> = when
        .chunk_by(|a, b| a == b)
        .scan(0, |n, g| {
            *n += g.len();
            Some(json!([g[0], clock(f, g[0]), *n]))
        })
        .collect();
    let place = v.path_of_undead(z, 0)?.last().map(|s| plain(&t.place(s.place)));
    Ok(json!({"kind": "horde", "id": z, "n": all.len(), "where": place, "since": first.map(|x| clock(f, x)),
              "each": each.iter().zip(&rose).map(one).collect::<Vec<_>>(), "bonds": bonds, "grew": grew, "tick": v.tick(), "clock": clock(f, v.tick())}))
}

// ---------------------------------------------------------------- the infection

/// How many people the way forward is followed to.
const REACH: usize = 400;

/// The answer to `{"do":"trace"}`.
pub fn trace(v: View, p: i64, dev: bool) -> Result<Value> {
    let f = v.facts();
    let t = Teller { f, v, p: -1, kin: vec![], dev, named: true, mates: vec![], lanes: vec![], live: false };
    let hidden = |q: i64, e: &Event| -> Result<bool> {
        Ok(!dev && matches!(e.kind.as_str(), "bitten" | "bitten_outside") && !t.noticed(q, e)?)
    };
    let one = |q: i64, e: Option<&Event>, from: Option<i64>| -> Result<Value> {
        let s = v.standing(q)?;
        // (or turned beyond the county line)
        let left = s.as_ref().is_some_and(|s| s.gone && s.infected);
        let up = v.undead_of(q)?.is_some() || left;
        let how = match (s.as_ref().is_some_and(|s| s.alive), up) {
            (true, _) => "alive",
            (_, true) => "turned",
            _ => "dead",
        };
        let mut c = e.map_or(String::new(), |e| clock(f, e.t));
        let tie = from.and_then(|b| Some(format!("{}, {}", f.person(b), t.tie(q, b)?))).unwrap_or_default();
        let text = match e {
            Some(e) if first_case(e) => "One of the first cases".to_string(),
            Some(e) if e.kind == "bitten_outside" => {
                let by = from.filter(|_| tie.is_empty()).map_or(tie, |b| f.person(b));
                format!("Bitten by {by}, who turned beside them on the road out of the county")
            }
            Some(e) => {
                let by = if tie.is_empty() { String::new() } else { format!(" by what had been {tie}") };
                let how = if by_nails(e) { "Scratched" } else { "Bitten" };
                // (put out by the bite, and fed on where they lay: the bite and the death are two lines of one fight)
                let fed_on = !by_nails(e)
                    && t.end_of(q)?.is_some_and(|(d, _)| {
                        d.kind == "death" && d.t == e.t && d.says["how"] == "bitten" && deed(&d, "z") == deed(e, "z")
                    });
                let killed = if e.kind == "death" || fed_on { " and killed" } else { "" };
                format!("{how}{killed}{by}, {}", plain(&t.where_(e)))
            }
            None if report::brought_in(&report::beginning(&v)?) == Some(q) => "One of the first cases".into(),
            None if v.then(0).standing(q)?.is_some_and(|s| s.infected) => "One of the first cases".into(),
            None => match t.end_of(q)? {
                // (they got up, so that they had it, and the record of an older run does not say with what)
                Some((died, _)) if killed(&died) => {
                    c = clock(f, died.t);
                    let cause = upper(died.says["cause"].as_str().unwrap_or_default().into());
                    format!("{cause}, {}. How it reached them is not in the record", plain(&t.where_(&died)))
                }
                Some((died, _)) if died.kind == "turned_outside" => {
                    c = clock(f, died.t);
                    "Turned beyond the county line. How it reached them is not in the record".into()
                }
                _ => "How it reached them is not in the record".into(),
            },
        };
        Ok(
            json!({"id": q, "looks": looks(f, q), "name": f.person(q), "age": f.age[q as usize], "clock": c, "text": text, "how": how,
                  "rests": e.map(|e| e.n)}),
        )
    };
    // back: whoever gave it to them, and to those
    let mut back = vec![];
    let mut seen = HashSet::new();
    let mut at = Some(p);
    while let Some(q) = at.filter(|&q| seen.insert(q)) {
        let e = source(&v, q, false)?;
        if let Some(e) = &e {
            if hidden(q, e)? {
                break;
            }
        } else if q == p && !infected(&Teller::new(v, p, dev))? {
            break; // (nobody can say that they have it)
        }
        at = e.as_ref().and_then(giver);
        back.push(one(q, e.as_ref(), at)?);
    }
    // and forward: whom what they became gave it to
    let mut on = vec![];
    let (mut n, mut turned, mut depth) = (0usize, 0usize, 0usize);
    let mut line = vec![(p, 1usize)];
    let mut met: HashSet<i64> = [p].into();
    let mut k = 0;
    while k < line.len() && n < REACH {
        let (q, d) = line[k];
        k += 1;
        let mut by = match v.undead_of(q)? {
            Some((z, _)) => v.about(What::Undead, z, 0)?.into_iter().filter(|e| deed(e, "z") == Some(z)).collect(),
            None => vec![],
        };
        by.extend(
            v.about(What::Person, q, 0)?.into_iter().filter(|e| e.kind == "bitten_outside" && giver(e) == Some(q)),
        );
        for e in by {
            let Some(w) = deed(&e, "a") else { continue };
            let kinds = ["bitten", "scratched", "death", "bitten_outside"];
            if !kinds.contains(&e.kind.as_str()) || met.contains(&w) {
                continue;
            }
            // (only where the record says that it was this one)
            if source(&v, w, false)?.is_none_or(|s| s.n != e.n) || hidden(w, &e)? {
                continue;
            }
            met.insert(w);
            n += 1;
            depth = depth.max(d);
            let left = v.standing(w)?.is_some_and(|s| !s.alive && s.gone && s.infected);
            turned += usize::from(left || v.undead_of(w)?.is_some());
            if d == 1 {
                on.push(one(w, Some(&e), Some(q))?);
            }
            line.push((w, d + 1));
        }
    }
    Ok(json!({"kind": "trace", "id": p, "title": f.person(p), "back": back, "on": on, "reached": n, "turned": turned,
              "depth": depth, "whole": k >= line.len(), "tick": v.tick()}))
}

/// The people a text names.
pub fn named(text: &str) -> Vec<i64> {
    text.split('<').skip(1).filter_map(|x| x.split_once('|')?.0.parse().ok()).collect()
}

/// How someone came to know of a death, in a word (for a card).
pub fn by_whom(f: &Facts, by: i64) -> String {
    match by {
        x if x == i64::from(WAS_THERE) => "they were there".into(),
        x if x == i64::from(FOUND_OUT) => "they found out".into(),
        by => format!("{} told them", f.person(by)),
    }
}

// ---------------------------------------------------------------- whom one might follow

/// How many families are asked whether they were apart.
const ASKED: usize = 500;

/// The answer to `{"do":"discover"}`: a few people whose story one might want to know, by how things
/// stand with them now. Another day has others.
pub fn discover(v: View, area: Option<Area>) -> Result<Value> {
    use sim_core::history::record::state as s;
    let f = v.facts();
    let Some(fr) = v.frame()? else { return Ok(json!([])) };
    let day = v.tick().div_euclid(f.per_day);
    let row = |p: i64| &fr.people[p as usize];
    let is = |p: i64, bit: u8| row(p).s & bit != 0;
    let grown = |m: &[i64]| m.iter().copied().find(|&p| f.age[p as usize] >= 18).unwrap_or(m[0]);
    // (kind, how much there is to it, whom to follow, what is said of them)
    let mut all: Vec<(&'static str, i64, i64, String)> = vec![];
    let lives_there = |p: i64| area.is_none_or(|a| lives_in(f, p, a));
    let mut together: Vec<i64> = vec![];
    for of in f.members.iter().filter(|m| m.first().is_some_and(|&p| lives_there(p))) {
        let alive: Vec<i64> = of.iter().copied().filter(|&p| !is(p, s::DEAD)).collect();
        let dead = of.len() - alive.len();
        let here: Vec<i64> = alive.iter().copied().filter(|&p| !is(p, s::GONE)).collect();
        let n = |n: usize| count(n as i64, "", "").trim().to_string();
        let aware = here.iter().any(|&p| is(p, s::AWARE));
        let mut places: Vec<(i32, i16, i16)> =
            here.iter().map(|&p| (row(p).at, row(p).x / 10, row(p).y / 10)).collect();
        places.sort_unstable();
        places.dedup();
        let kids = here.iter().filter(|&&p| f.age[p as usize] < 16).count() as i64;
        if here.len() > 1 && places.len() == 1 && aware {
            together.push(f.hh[here[0] as usize].into());
        }
        let Some(&one) = here.first() else {
            if dead == 0 && of.len() > 2 {
                all.push(("away", of.len() as i64, grown(of), format!("All {} got out of the county", n(of.len()))));
            }
            continue;
        };
        match () {
            _ if alive.len() == 1 && of.len() > 2 => {
                all.push(("last", dead as i64 * 2 + kids * 3, one, format!("The last of {}", n(of.len()))));
            }
            _ if dead > 0 && places.len() > 1 => {
                let text = format!("{} of {} alive, in {} places", upper(n(alive.len())), n(of.len()), n(places.len()));
                all.push(("apart", dead as i64 + places.len() as i64 * 2 + kids, grown(&here), text));
            }
            _ if dead == 0 && here.len() == of.len() && of.len() > 3 && places.len() == 1 && aware => {
                all.push((
                    "whole",
                    of.len() as i64 + kids,
                    grown(&here),
                    format!("All {} alive and together", n(of.len())),
                ));
            }
            _ if !aware && of.len() > 2 && kids > 0 => {
                all.push((
                    "ordinary",
                    kids + i64::from(f.job[grown(&here) as usize] > 2),
                    grown(&here),
                    format!("A family of {}, on an ordinary day", n(of.len())),
                ));
            }
            _ => {}
        }
    }
    // strangers who stay together
    let mut groups: BTreeMap<i32, Vec<i64>> = BTreeMap::new();
    for (p, &g) in fr.group.iter().enumerate().filter(|x| *x.1 >= 0 && !is(x.0 as i64, s::DEAD | s::GONE)) {
        groups.entry(g).or_default().push(p as i64);
    }
    for of in groups.values() {
        let homes: BTreeSet<i32> = of.iter().map(|&p| f.hh[p as usize]).collect();
        if lives_there(grown(of)) && homes.len() > 2 && of.len() < 13 && homes.len() * 2 > of.len() {
            let text = format!(
                "{} people from {} homes who stay together",
                upper(count(of.len() as i64, "", "").trim().into()),
                count(homes.len() as i64, "", "").trim()
            );
            all.push(("strangers", homes.len() as i64, grown(of), text));
        }
    }
    // those who found each other again: of the families that are in one place, a few are asked, others
    // every day (each means reading their last days)
    together.sort_by_key(|h| (h * 7919 + day * 104_729).rem_euclid(9973));
    let lately = (v.tick() - 3 * f.per_day).max(0);
    let mut found = 0;
    for &hh in together.iter().take(ASKED) {
        let again = v.apart(hh, lately)?.into_iter().rev().find(|a| a.ending == Ending::Reunited && !a.routine);
        let Some((from, to)) = again.and_then(|a| a.from.zip(a.to)).filter(|x| x.1 - x.0 >= f.per_day / 4) else {
            continue;
        };
        let here: Vec<i64> = f.members[hh as usize].iter().copied().filter(|&p| !is(p, s::DEAD | s::GONE)).collect();
        all.push(("found", to - from, grown(&here), format!("Together again after {} apart", lasting(f, to - from))));
        found += 1;
        if found == 6 {
            break;
        }
    }
    let mut out = vec![];
    for kind in ["apart", "last", "found", "strangers", "whole", "away", "ordinary"] {
        let mut of: Vec<_> = all.iter().filter(|x| x.0 == kind).collect();
        // (the fullest first, and not the same ones every day)
        of.sort_by_key(|x| (-x.1, (x.2 * 7919 + day * 104_729).rem_euclid(9973), x.2));
        let most = if kind == "ordinary" { 4 } else { 2 };
        for (kind, _, p, text) in of.into_iter().take(most) {
            let k = *p as usize;
            // (someone who waits for news that everyone else has)
            let gap = f.close_to(*p).into_iter().find(|(q, _)| {
                is(*q, s::DEAD) && v.news_of(*q).is_ok_and(|n| !n.iter().any(|l| i64::from(l.who) == *p))
            });
            let t = Teller { named: true, ..Teller::new(v, *p, false) };
            let extra = match gap
                .filter(|_| matches!(*kind, "apart" | "strangers" | "whole"))
                .and_then(|(q, _)| t.tie(*p, q))
            {
                Some(tie) => format!("{} does not know that {tie} is dead", plain(&t.name(*p))),
                None => String::new(),
            };
            out.push(json!({"id": p, "looks": looks(f, *p), "name": f.person(*p), "age": f.age[k], "kind": kind, "text": text, "more": extra,
                            "home": f.building(f.home[k].into())}));
        }
    }
    Ok(json!({"kind": "discover", "tick": v.tick(), "all": out}))
}

fn lives_in(f: &Facts, p: i64, a: Area) -> bool {
    let b = f.home[p as usize] as usize;
    let (x, y) = (f64::from(f.b_x[b]) - a.x, f64::from(f.b_y[b]) - a.y);
    x * x + y * y <= a.r * a.r
}

/// How the households of a town have fared: all of them alive, some, none; and how many of those with
/// more than one still alive are not in one place. People who live alone are not counted.
pub fn households(v: View, a: Area) -> Result<[usize; 4]> {
    use sim_core::history::record::state as s;
    let f = v.facts();
    let mut n = [0; 4];
    let Some(fr) = v.frame()? else { return Ok(n) };
    for of in f.members.iter().filter(|m| m.len() > 1 && lives_in(f, m[0], a)) {
        let alive: Vec<_> = of.iter().map(|&p| &fr.people[p as usize]).filter(|r| r.s & s::DEAD == 0).collect();
        n[if alive.len() == of.len() { 0 } else { 1 + usize::from(alive.is_empty()) }] += 1;
        let at = |r: &sim_core::history::record::Row| (r.s & s::GONE != 0, r.at, r.x / 10, r.y / 10);
        n[3] += usize::from(alive.iter().any(|r| at(r) != at(alive[0])));
    }
    Ok(n)
}

/// The answer to `{"do":"anyone"}`: the `n`th household that has somebody alive and in the county, and
/// of it the first who is grown up.
pub fn anyone(v: View, n: usize) -> Result<Value> {
    use sim_core::history::record::state as s;
    let f = v.facts();
    let Some(fr) = v.frame()? else { return Ok(json!({"error": "nothing was noted yet"})) };
    let here = |p: &i64| fr.people[*p as usize].s & (s::DEAD | s::GONE) == 0;
    let one = |m: &Vec<i64>| m.iter().copied().filter(here).min_by_key(|&p| (f.age[p as usize] < 18, p));
    let all: Vec<i64> = f.members.iter().filter_map(one).collect();
    Ok(match all.get(n % all.len().max(1)) {
        Some(p) => json!({"kind": "anyone", "id": p}),
        None => json!({"error": "nobody is left in the county"}),
    })
}
