//! What there is to tell of someone or somewhere, now and of the past, ready to be shown.
//!
//! ```text
//! {"do":"person","id":7}     who they are, how they are, whom they have, what happened
//! {"do":"building","id":7}   {"do":"undead","id":7}   {"do":"town","id":0}
//! {"do":"find","name":"Boone"}   people of that name
//! {"do":"suggest"}           some families worth following
//! {"do":"unfolding"}         who is in the midst of something right now, and what (see `story::unfolding`)
//! {"do":"digest"}            what the state is, for comparing two runs
//! ```
//!
//! Every card is `{"kind","id","title","sub","lines":[[what, how]],"people":[...],"events":[...]}`.
//! `tick` is the one it tells of. What is shown may still be on the way there: asked with the `tick` the
//! picture is at, a card has `seen` too, the parts of it that were so then. `befell` says that something
//! happened to somebody since, so that nothing they do now is to be told before it is seen.
//! It tells what happened up to now and nothing of what is to come. What someone does not know of
//! themselves (a bite in their sleep) it leaves out, unless everything is asked for (`dev`).

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::{json, Value};
use sim_core::history::facts::{building_kind, DEATHS, JOBS};
use sim_core::history::record::{house, state, Frame, Row};
use sim_core::history::view::{Area, Belief, Event, Place, Standing};
use sim_core::history::{Facts, History, View, What, FOUND_OUT, WAS_THERE};
use sim_core::observe::fright;
use sim_core::save::{SaveError, Store};
use sim_core::tick::decide::{action_name, A_BUNKER, A_FREEZE, A_HIDE, A_ISOLATE};
use sim_core::tick::{rooms, Run};

use crate::map::Map;
use crate::runs::clock;
use crate::story;
use crate::tell::doing;

const PARTS: [&str; 6] = ["head", "body", "left arm", "right arm", "left leg", "right leg"];
/// The newest of what happened to someone; older than that is counted, not told.
const MOST: usize = 80;
/// And of where they were.
const STAYS: usize = 20;
/// People outdoors are together within this, m.
const BESIDE: f32 = 100.0;

pub struct Asker {
    pub map: Arc<Map>,
    /// Tell everything.
    pub dev: bool,
    facts: Arc<Facts>,
    /// The past up to now, once somebody has asked, until the next tick.
    past: Option<History>,
}

type Said = Result<Value, String>;

fn bad(e: SaveError) -> String {
    e.to_string()
}

impl Asker {
    pub fn new(store: &Store, run: &Run, map: Arc<Map>) -> Result<Asker, SaveError> {
        let h = store.history_of(run)?;
        Ok(Asker { map, dev: false, facts: h.facts.clone(), past: Some(h) })
    }

    /// The past up to now, if it is open.
    pub fn past(&self) -> Option<View<'_>> {
        self.past.as_ref().map(History::now)
    }

    pub fn facts(&self) -> &Facts {
        &self.facts
    }

    /// The run went on, or was saved: what was opened of its past is no longer all of it.
    pub fn stale(&mut self) {
        self.past = None;
    }

    pub fn answer(&mut self, store: &Store, run: &mut Run, q: &str) -> Value {
        let q = serde_json::from_str::<Value>(q).map_err(|e| format!("not JSON: {e}"));
        let said = q.and_then(|q| if q["do"] == "digest" { digest(run) } else { self.ask(store, run, &q) });
        match said {
            Ok(v) => v,
            Err(e) => json!({ "error": e }),
        }
    }

    fn ask(&mut self, store: &Store, run: &Run, q: &Value) -> Said {
        let f = self.facts.clone();
        let id = |n: usize| {
            // (Godot's numbers come as 7.0)
            let k = q["id"].as_f64().filter(|k| *k >= 0.0).map(|k| k as usize).filter(|k| *k < n);
            k.ok_or(format!("there is no {} {}", q["do"].as_str().unwrap_or("such thing"), q["id"]))
        };
        if q["do"] == "suggest" {
            return Ok(suggest(&f, run));
        }
        if self.past.is_none() {
            self.past = Some(store.history_of(run).map_err(bad)?);
        }
        let mut v = self.past.as_ref().expect("just opened").now();
        // (what is seen may still be on the way to the newest tick: a story is told as of then)
        let told = [
            "story",
            "watch",
            "lines",
            "circle",
            "trace",
            "horde",
            "discover",
            "unfolding",
            "anyone",
            "find",
            "since",
            "report",
            "playback",
        ]
        .contains(&q["do"].as_str().unwrap_or_default());
        if let Some(t) = q["tick"].as_f64().filter(|_| told) {
            v = v.then(t as i64);
        }
        if q["do"] == "find" {
            return find(&f, v, run, q["name"].as_str().unwrap_or_default()).map_err(bad);
        }
        let area = |k: usize| {
            let t = &self.map.towns[k];
            Area { x: t.x.into(), y: t.y.into(), r: f64::from(t.r).max(400.0) }
        };
        // a card tells of now; `seen` is what of it holds at the tick the picture is still at, for as long
        let card = |of: &dyn Fn(&Cards) -> Said| {
            let c = Cards { f: &f, v, now: v, run, map: &self.map, dev: self.dev };
            let mut said = of(&c)?;
            if let Some(t) = q["tick"].as_f64().map(|t| t as i64).filter(|t| *t < v.tick()) {
                let was = of(&Cards { v: v.then(t), ..c })?;
                let parts = ["lines", "rooms", "people", "events", "more", "been", "befell"];
                if !was["befell"].is_null() {
                    said["befell"] = was["befell"].clone();
                }
                said["seen"] =
                    parts.iter().filter(|k| !was[**k].is_null()).map(|k| (k.to_string(), was[*k].clone())).collect();
                said["seen"]["tick"] = json!(t);
            }
            Ok(said)
        };
        let mut said = match q["do"].as_str().unwrap_or_default() {
            "person" => id(f.people()).and_then(|k| card(&|c| c.person(k))),
            "building" => id(f.b_x.len()).and_then(|k| card(&|c| c.building(k))),
            "undead" => id(run.sim().Z.n as usize).and_then(|k| card(&|c| c.undead(k))),
            "town" => id(self.map.towns.len()).and_then(|k| card(&|c| c.town(k))),
            "discover" => {
                let town = q["town"].as_f64().map(|k| k as usize).filter(|k| *k < self.map.towns.len());
                story::discover(v, town.map(area)).map_err(bad)
            }
            "unfolding" => story::unfolding(v).map_err(bad),
            "anyone" => story::anyone(v, q["n"].as_f64().unwrap_or(0.0) as usize).map_err(bad),
            "story" => {
                let p = match q["undead"].as_f64() {
                    Some(z) => {
                        let was = run.sim().Z.person.data.get(z as usize).copied().unwrap_or(-1);
                        usize::try_from(was).map_err(|_| "nobody knows who that was".to_string())?
                    }
                    None => id(f.people())?,
                };
                story::story(v, p as i64, self.dev).map_err(bad)
            }
            "watch" => {
                let from = q["from"].as_f64().map_or(v.tick(), |t| t as i64);
                story::watch(v, id(f.people())? as i64, from, q["still"].as_f64().map(|p| p as i64), self.dev)
                    .map_err(bad)
            }
            "since" => {
                let these = |k: &str, n: usize| -> Vec<usize> {
                    let all = q[k].as_array().into_iter().flatten().filter_map(Value::as_f64);
                    all.filter(|x| *x >= 0.0 && (*x as usize) < n).map(|x| x as usize).collect()
                };
                let mut kept: Vec<story::Kept> = vec![];
                kept.extend(these("people", f.people()).into_iter().map(|p| story::Kept::Person(p as i64)));
                kept.extend(these("buildings", f.b_x.len()).into_iter().map(|b| story::Kept::Building(b as i64)));
                let towns = these("towns", self.map.towns.len());
                kept.extend(towns.into_iter().map(|k| story::Kept::Town(k, area(k))));
                let from = q["from"].as_f64().map_or(v.tick(), |t| t as i64);
                let mut said =
                    story::since(v, &kept, from, q["county"].as_bool() == Some(true), self.dev).map_err(bad)?;
                for x in said["places"].as_array_mut().into_iter().flatten().filter(|x| x["kind"] == 4) {
                    x["name"] = json!(self.map.towns[x["id"].as_u64().unwrap_or(0) as usize].name);
                }
                Ok(said)
            }
            "report" => {
                let followed: Vec<i64> =
                    q["people"].as_array().into_iter().flatten().filter_map(Value::as_f64).map(|p| p as i64).collect();
                let followed: Vec<i64> =
                    followed.into_iter().filter(|&p| p >= 0 && (p as usize) < f.people()).collect();
                let town = |k: usize| story::Town { name: self.map.towns[k].name.clone(), area: area(k) };
                let towns: Vec<_> = (0..self.map.towns.len()).map(town).collect();
                let name = q["name"].as_str().unwrap_or(&self.map.name);
                story::report(v, name, &towns, &followed, q["closed"].as_bool() == Some(true)).map_err(bad)
            }
            "playback" => story::playback(v, q["closed"].as_bool() == Some(true)).map_err(bad),
            "circle" => story::circle(v, id(f.people())? as i64, self.dev).map_err(bad),
            "horde" => story::horde(v, id(run.sim().Z.n as usize)? as i64).map_err(bad),
            "lines" => {
                let of = match (&q["of"], q["of"].as_str()) {
                    (_, Some("family")) => story::Of::Family(id(f.people())? as i64),
                    (_, Some("company")) => story::Of::Company(id(f.people())? as i64),
                    (Value::Array(a), _) => {
                        let all: Vec<i64> = a.iter().filter_map(Value::as_f64).map(|p| p as i64).collect();
                        if all.is_empty() || all.iter().any(|&p| p < 0 || p as usize >= f.people()) {
                            return Err("\"of\" is a list of people".into());
                        }
                        story::Of::These(all)
                    }
                    _ => return Err("\"of\" is \"family\", \"company\" or a list of people".into()),
                };
                story::lines(v, &of, self.dev).map_err(bad)
            }
            "trace" => story::trace(v, id(f.people())? as i64, self.dev).map_err(bad),
            x => Err(format!("nothing to ask called {x:?}")),
        }?;
        if !told {
            said["tick"] = json!(run.sim().tick);
        }
        Ok(said)
    }
}

fn digest(run: &mut Run) -> Said {
    let d = sim_core::save::digest(run.snapshot()).map_err(|e| e.to_string())?;
    Ok(json!({"tick": run.sim().tick, "digest": d, "log": run.sim().log.n}))
}

/// People whose name has this in it, those whose name begins with it first, as they were then.
fn find(f: &Facts, v: View, run: &Run, name: &str) -> Result<Value, SaveError> {
    let name = name.trim().to_lowercase();
    if name.is_empty() {
        return Ok(json!([]));
    }
    let all = (0..f.people() as i64).map(|p| (f.person(p).to_lowercase(), p));
    let mut hits: Vec<(usize, String, i64)> = all.filter_map(|(n, p)| Some((n.find(&name)?.min(1), n, p))).collect();
    hits.sort();
    let one = |h: &(usize, String, i64)| {
        let mut out = short(f, run, h.2);
        out["alive"] = json!(v.standing(h.2)?.is_none_or(|s| s.alive));
        Ok(out)
    };
    hits.iter().take(30).map(one).collect()
}

/// Someone in a list.
fn short(f: &Facts, run: &Run, p: i64) -> Value {
    let (h, k) = (&run.sim().H, p as usize);
    json!({"id": p, "looks": story::looks(f, p), "name": f.person(p), "age": h.age.data[k], "job": JOBS.get(h.job.data[k] as usize),
           "home": f.building(h.home.data[k].into()), "alive": h.alive.data[k]})
}

/// Families with children and more than one grown-up, from all over the county.
fn suggest(f: &Facts, run: &Run) -> Value {
    let grown = |p: &i64| f.age[*p as usize] >= 18;
    let good = |m: &&Vec<i64>| {
        let n = m.iter().filter(|p| grown(p)).count();
        let same = m.iter().filter(|&&p| f.person(p).split(' ').next_back() == f.person(m[0]).split(' ').next_back());
        (4..=6).contains(&m.len()) && (2..=3).contains(&n) && same.count() * 2 > m.len()
    };
    let all: Vec<&Vec<i64>> = f.members.iter().filter(good).collect();
    let step = (all.len() / 8).max(1);
    all.iter()
        .step_by(step)
        .take(8)
        .map(|m| {
            let who = m.iter().copied().find(grown).unwrap_or(m[0]);
            let mut v = short(f, run, who);
            v["family"] = json!(m.iter().map(|&p| f.person(p)).collect::<Vec<_>>());
            v
        })
        .collect()
}

/// A room's name with its floor, where that is not said by it.
fn upstairs(name: &str, floor: usize, floors: usize) -> String {
    let told = name.contains("upstairs") || name.chars().any(|c| c.is_ascii_digit()) || name == "attic";
    match floor {
        0 => name.into(),
        _ if told => name.into(),
        1 if floors == 2 => format!("{name} upstairs"),
        f => format!("{name} on floor {}", f + 1),
    }
}

/// Cards as of `v`: now, or a moment before it. What only the run itself has and its record does not (what
/// somebody does, how their body is, which room they are in) is of now, and is left out of an earlier
/// card where it would tell what has happened since.
struct Cards<'a> {
    f: &'a Facts,
    v: View<'a>,
    now: View<'a>,
    run: &'a Run,
    map: &'a Map,
    dev: bool,
}

impl Cards<'_> {
    fn place(&self, p: Place) -> String {
        match p {
            Place::Building(b) => self.f.building(b),
            Place::Outside(x, y) => near(&self.f.place(x, y), "outdoors"),
            Place::Vehicle(_, x, y) => near(&self.f.place(x, y), "in a car"),
        }
    }

    /// A building's rooms, as the engine has them.
    fn layout(&self, b: usize) -> rooms::Layout {
        let (cap, lived) = self.map.fits[b];
        rooms::layout(self.map.houses[b].kind.into(), self.map.floors[b].into(), cap.into(), lived.into())
    }

    /// The room somebody is in, before the building it is of: "kitchen, ".
    fn room(&self, b: i32, floor: i8, room: i16) -> String {
        let named = || {
            let l = self.layout(usize::try_from(b).ok()?);
            let f = usize::try_from(floor).unwrap_or(0).min(l.len() - 1);
            Some(format!("{}, ", upstairs(&l[f].get(usize::try_from(room).ok()?)?.name, f, l.len())))
        };
        named().unwrap_or_default()
    }

    /// Who is in which room of a building: the rooms where somebody is, or all if there are few.
    fn rooms(&self, b: usize) -> Vec<Value> {
        let s = self.run.sim();
        let (h, z, x) = (&s.H, &s.Z, &s.interiors);
        let l = self.layout(b);
        let of = |f: i8| usize::try_from(f).unwrap_or(0).min(l.len() - 1);
        let people: Vec<usize> = (0..h.n as usize).filter(|&p| h.alive.data[p] && h.b.data[p] == b as i32).collect();
        let undead: Vec<usize> = (0..z.n as usize).filter(|&k| z.alive.data[k] && z.b.data[k] == b as i32).collect();
        let all: usize = l.iter().map(Vec::len).sum();
        let mut out = vec![];
        for (f, on) in l.iter().enumerate() {
            for (k, r) in on.iter().enumerate() {
                let here = |fl: i8, room: Option<&i16>| of(fl) == f && room == Some(&(k as i16));
                let who: Vec<usize> =
                    people.iter().copied().filter(|&p| here(h.floor.data[p], x.h.data.get(p))).collect();
                let dead = undead.iter().filter(|&&q| here(z.floor.data[q], x.z.data.get(q))).count();
                if who.is_empty() && dead == 0 && all > 8 {
                    continue;
                }
                let hides = |p: &usize| [A_HIDE, A_BUNKER, A_ISOLATE].contains(&h.action.data[*p]);
                out.push(json!({
                    "name": upstairs(&r.name, f, l.len()), "floor": f, "undead": dead, "crowd": who.len(),
                    "shut": r.flags & rooms::LOCK != 0 && who.iter().any(hides),
                    "people": who.iter().take(6).map(|&p| json!({"id": p, "name": self.f.person(p as i64)})).collect::<Vec<_>>(),
                }));
            }
        }
        out
    }

    /// What happened, in words, the newest last; a line said twice running once.
    fn told(&self, all: Vec<Event>, skip: &dyn Fn(&Event) -> bool) -> (Vec<Value>, usize) {
        let mut out: Vec<Value> = vec![];
        // (nor is a bite told of on the card of who gave it, or of the place, before the bitten know)
        let hidden = |e: &Event| {
            let a = e.says["a"].as_i64().filter(|_| !self.dev && e.kind == "bitten");
            a.is_some_and(|a| !story::noticed(self.v, a, e).unwrap_or(false))
        };
        for e in all.iter().filter(|e| !skip(e) && !hidden(e)) {
            let Some(text) = story::sentence_of(self.v, e, self.dev) else { continue };
            if out.iter().rev().take(3).any(|l| l["text"] == text.as_str()) {
                continue;
            }
            let big = sim_core::observe::weight(&e.kind) >= sim_core::observe::Weight::Life;
            out.push(json!({"tick": e.t, "clock": clock(self.f, e.t), "text": text, "big": big}));
        }
        let more = out.len().saturating_sub(MOST);
        (out.split_off(more), more)
    }

    /// Has something happened to them from `from` on: a wound, a death, that they know of it?
    fn befell(&self, p: i64, from: i64) -> Result<bool, String> {
        let how = |v: View| v.standing(p).map_err(bad);
        let up = |v: View| v.undead_of(p).map_err(bad);
        let then = self.now.then(from);
        let told = |e: &Event| {
            e.says["a"] == p
                && (matches!(e.kind.as_str(), "bitten" | "bite_clean" | "scratched")
                    || sim_core::observe::weight(&e.kind) >= sim_core::observe::Weight::Life)
        };
        let of = |s: &Standing| (s.alive, s.gone, s.infected, s.knows_bitten, s.aware);
        Ok(how(then)?.as_ref().map(of) != how(self.now)?.as_ref().map(of)
            || up(then)? != up(self.now)?
            || self.now.about(What::Person, p, from).map_err(bad)?.iter().any(told))
    }

    fn person(&self, k: usize) -> Said {
        let (f, s, p) = (self.f, self.run.sim(), k as i64);
        let h = &s.H;
        let st = self.v.standing(p).map_err(bad)?;
        let (alive, gone) = (st.as_ref().map_or(h.alive.data[k], |s| s.alive), st.as_ref().is_some_and(|s| s.gone));
        let knows = st.as_ref().map_or(h.knows_bitten.data[k], |s| s.knows_bitten);
        let bitten = st.as_ref().map_or(h.infected.data[k], |s| s.infected) && (self.dev || knows);
        let undead = self.v.undead_of(p).map_err(bad)?;
        // (what is of now holds then too, if nothing happened to them since; and the last tick may still be
        // on its way to be seen)
        let last = s.tick - 1;
        let befell = self.befell(p, self.v.tick().min(last))?;
        let live = self.v.tick() == self.now.tick() || !befell;
        let mut lines: Vec<[String; 2]> = vec![];
        let mut say = |a: &str, b: String| lines.push([a.into(), b]);
        let death = usize::try_from(h.death.data[k]).ok().and_then(|d| DEATHS.get(d));
        let fate = match (alive, gone, undead) {
            (_, _, Some((_, t))) => format!("Dead, and got back up on {}", clock(f, t)),
            (false, ..) => {
                let of = death.map_or(String::new(), |d| format!(": {d}"));
                format!("Dead since {}{of}", clock(f, h.death_tick.data[k].into()))
            }
            (true, true, _) => "Left the county".into(),
            (true, false, _) if bitten => {
                let how = story::wounded(&self.v, p).unwrap_or("bitten");
                format!("Alive, {how}{}", if knows { story::knows_of(how) } else { ", and does not know" })
            }
            _ => "Alive".into(),
        };
        say("Fate", fate);
        if let Some(s) = &st {
            let room = match s.place {
                Place::Building(b) if live && alive && !gone && b == i64::from(h.b.data[k]) => self.room(
                    h.b.data[k],
                    h.floor.data[k],
                    self.run.sim().interiors.h.data.get(k).copied().unwrap_or(-1),
                ),
                _ => String::new(),
            };
            say(if alive && !gone { "Where" } else { "Last seen" }, room + &self.place(s.place));
        }
        if alive && !gone {
            let now = if h.asleep.data[k] {
                "Asleep"
            } else {
                match fright(s, k) {
                    Some(true) => doing(action_name(A_FREEZE)),
                    Some(false) => "Too frightened to run",
                    None => doing(action_name(h.action.data[k])),
                }
            };
            if live && !now.is_empty() {
                say("Doing", now.into());
            }
            if live {
                say("Body", self.body(k));
            }
            let st = st.as_ref();
            say(
                "Outbreak",
                match st.map(|s| (s.aware, s.recovered)) {
                    Some((_, true)) => "Knows, and lives ordinary days again",
                    Some((true, _)) => "Knows that something is very wrong",
                    _ => "Has not heard of it",
                }
                .into(),
            );
            if let Some(who) = st.and_then(|s| s.group).filter(|_| live).and_then(|g| self.group(g, k)) {
                say("With", who);
            }
        }
        say("Home", f.building(h.home.data[k].into()));
        if h.work.data[k] >= 0 {
            say(if h.job.data[k] == 2 { "School" } else { "Work" }, f.building(h.work.data[k].into()));
        }
        let mut people = vec![];
        for (q, tie, b) in self.v.beliefs(p).map_err(bad)? {
            // what they believe; of the dead, what everyone at home can see
            let note = match b {
                Belief::With => "with them".to_string(),
                Belief::NotSeen => "not seen since it began".into(),
                Belief::LastSeen { t, place } => format!("last seen {}, {}", clock(f, t), self.place(place)),
                Belief::Dead { since, by } if by == i64::from(WAS_THERE) => {
                    format!("dead: they were there, {}", clock(f, since))
                }
                Belief::Dead { since, by } if by == i64::from(FOUND_OUT) => {
                    format!("dead: they found out {}", clock(f, since))
                }
                Belief::Dead { since, by } => format!("dead: {} told them, {}", f.person(by), clock(f, since)),
            };
            let note = if alive || matches!(b, Belief::Dead { .. }) { note } else { String::new() };
            people.push(json!({"kind": "person", "id": q, "name": f.person(q), "tie": tie, "note": note,
                               "age": h.age.data[q as usize]}));
        }
        let knew: HashSet<u64> = self.v.known_to(p, 0).map_err(bad)?.iter().map(|e| e.n).collect();
        let hidden = |e: &Event| {
            !self.dev && matches!(e.kind.as_str(), "bitten" | "bite_clean") && e.says["a"] == p && !knew.contains(&e.n)
                || e.kind == "aware" && e.says["a"] != p
                || e.kind == "decide" && matches!(e.says["pick"].as_str(), Some("stay" | "hide" | "flee"))
        };
        let (events, more) = self.told(self.v.about(What::Person, p, 0).map_err(bad)?, &hidden);
        let job = match h.age.data[k] {
            0..=4 => "a small child",
            _ => JOBS.get(h.job.data[k] as usize).copied().unwrap_or(""),
        };
        // the places they stayed at, but for the rounds of an ordinary day
        let been = self.v.path(p, 0).map_err(bad)?;
        let stays = been.iter().filter(|s| !s.routine && matches!(s.place, Place::Building(_)));
        let mut been: Vec<Value> =
            stays.map(|s| json!({"tick": s.from, "clock": clock(f, s.from), "text": self.place(s.place)})).collect();
        let been = been.split_off(been.len().saturating_sub(STAYS));
        let mut out = json!({
            "kind": "person", "id": p, "title": f.person(p), "sub": format!("{}, {job}", h.age.data[k]),
            "lines": lines, "people": people, "events": events, "more": more,
            "been": been, "alive": alive, "gone": gone, "befell": befell,
        });
        if let Some((z, _)) = undead {
            out["undead"] = json!(z);
        }
        if self.dev {
            out["raw"] = json!({"infected": h.infected.data[k], "turn_tick": h.turn_tick.data[k], "fear": h.fear.data[k],
                                "hunger": h.hunger.data[k], "thirst": h.thirst.data[k], "injury": h.injury.data[k],
                                "action": action_name(h.action.data[k]), "group": h.group.data[k]});
        }
        Ok(out)
    }

    fn body(&self, k: usize) -> String {
        let h = &self.run.sim().H;
        let mut out: Vec<String> = vec![];
        for (j, part) in PARTS.iter().enumerate() {
            let how = match h.pstage.data[k * PARTS.len() + j] {
                1 => "wounded",
                2 => "infected wound",
                3 => "rotting wound",
                4.. => "lost",
                _ => continue,
            };
            out.push(format!("{part}: {how}"));
        }
        if out.is_empty() && h.injury.data[k] > 0.5 {
            out.push("hurt".into());
        }
        let (hungry, dry) = (h.hunger.data[k], h.thirst.data[k]);
        out.extend((hungry > 1.0).then(|| if hungry > 5.0 { "starving" } else { "hungry" }.into()));
        out.extend((dry > 0.5).then(|| if dry > 1.5 { "badly dehydrated" } else { "thirsty" }.into()));
        out.extend((h.fear.data[k] > 6.0).then(|| "terrified".into()));
        if out.is_empty() {
            "well".into()
        } else {
            out.join(", ")
        }
    }

    /// Whom of their group someone is with now, and who of it is somewhere else; None if they are alone.
    fn group(&self, g: i64, k: usize) -> Option<String> {
        let h = &self.run.sim().H;
        let g = &self.run.sim().social.groups.0.iter().find(|x| x.0 == g)?.1;
        let others: Vec<usize> = g.members.iter().map(|&m| m as usize).filter(|&m| m != k && h.alive.data[m]).collect();
        // (one of them has died since)
        let alive = |v: View, m: i64| v.standing(m).ok().flatten().is_some_and(|s| s.alive);
        if g.members.iter().any(|&m| alive(self.v, m) != alive(self.now, m)) {
            return None;
        }
        let near = |m: &usize| match (h.b.data[k], h.b.data[*m]) {
            (-1, -1) => (h.x.data[k] - h.x.data[*m]).hypot(h.y.data[k] - h.y.data[*m]) <= BESIDE,
            (a, b) => a == b,
        };
        let here = others.iter().filter(|m| near(m)).count();
        // (a family takes in others, and is then no longer only one)
        let own = others.iter().all(|&m| h.hh.data[m] == h.hh.data[k]);
        let what = if g.kind == "family" && own { "family" } else { "group" };
        let leads = match g.leader as usize {
            l if l == k => String::new(),
            l if near(&l) => format!(", led by {}", self.f.person(g.leader)),
            _ => format!(". {}, who leads them, is somewhere else", self.f.person(g.leader)),
        };
        match here {
            _ if others.is_empty() => None,
            0 => Some(format!("nobody of their {what}")),
            _ if here == others.len() => Some(format!("their {what}, {} in all{leads}", here + 1)),
            _ => Some(format!("{here} of the {} others of their {what}{leads}", others.len())),
        }
    }

    fn building(&self, b: usize) -> Said {
        let (f, s) = (self.f, self.run.sim());
        let h = &s.H;
        let live = self.v.tick() == self.now.tick();
        let now = Frame::of(s);
        let then = if live { None } else { self.v.frame().map_err(bad)? };
        let fr = then.as_ref().unwrap_or(&now);
        let here = |r: &&Row| r.at == b as i32 && r.s & state::DEAD == 0;
        let of = |fr: &Frame| -> (Vec<i64>, usize) {
            (fr.people.iter().filter(here).map(|r| r.who.into()).collect(), fr.undead.iter().filter(here).count())
        };
        let (inside, dead) = of(fr);
        let live = |p: &usize| h.home.data[*p] == b as i32;
        let homes: Vec<i64> = (0..h.n as usize).filter(live).map(|p| p as i64).collect();
        let how = fr.houses[b];
        let mut lines = vec![[
            "Inside".to_string(),
            if inside.is_empty() { "nobody living".into() } else { format!("{} living", inside.len()) },
        ]];
        let mut say = |a: &str, b: String| lines.push([a.into(), b]);
        if dead > 0 {
            say("Undead inside", dead.to_string());
        }
        if s.b_pressure.data[b] > 0 {
            say("Undead at the doors", s.b_pressure.data[b].to_string());
        }
        let power = match how {
            h if h & house::POWER != 0 => "on",
            h if h & house::GENERATOR != 0 => "a generator",
            _ => "none",
        };
        say("Power", power.into());
        if how & house::BREACHED != 0 {
            say("Doors", "broken in".into());
        }
        let mut people = vec![];
        for &p in inside.iter().take(40) {
            let tie = if h.home.data[p as usize] == b as i32 { "lives here" } else { "" };
            people.push(json!({"kind": "person", "id": p, "name": f.person(p), "tie": tie, "note": "inside", "age": h.age.data[p as usize]}));
        }
        for &p in homes.iter().filter(|p| !inside.contains(p)).take(40) {
            let note = match fr.people[p as usize].s {
                s if s & state::DEAD != 0 => "dead",
                s if s & state::GONE != 0 => "left the county",
                _ => "away",
            };
            people.push(json!({"kind": "person", "id": p, "name": f.person(p), "tie": "lives here", "note": note, "age": h.age.data[p as usize]}));
        }
        let skip = |e: &Event| matches!(e.kind.as_str(), "scavenged" | "drive" | "decide" | "aware" | "group_formed");
        let (events, more) = self.told(self.v.about(What::Building, b as i64, 0).map_err(bad)?, &skip);
        let kind = building_kind(i64::from(self.map.houses[b].kind));
        let title = f.building(b as i64);
        let sub = if title.contains(kind) { String::new() } else { kind.to_string() };
        // (who is in which room is known of now alone: of no use where others are inside)
        let rooms = if of(&now) == (inside.clone(), dead) { self.rooms(b) } else { vec![] };
        Ok(json!({"kind": "building", "id": b, "title": title, "sub": sub, "lines": lines, "people": people,
                  "crowd": inside.len(), "rooms": rooms, "events": events, "more": more}))
    }

    fn undead(&self, k: usize) -> Said {
        let (f, z) = (self.f, &self.run.sim().Z);
        let was = i64::from(z.person.data[k]);
        let live = self.v.tick() == self.now.tick();
        let up = if live { z.alive.data[k] } else { self.v.undead_end(k as i64).map_err(bad)?.is_none() };
        let mut lines = vec![["Fate".to_string(), if up { "Undead" } else { "Put down" }.to_string()]];
        let mut say = |a: &str, b: String| lines.push([a.into(), b]);
        say("Up since", clock(f, z.turned_tick.data[k].into()));
        let then = if live { None } else { self.v.path_of_undead(k as i64, self.v.tick()).map_err(bad)?.pop() };
        let at = match (then, z.b.data[k]) {
            (Some(s), b) if s.place != Place::Building(b.into()) => self.place(s.place),
            (_, b) if b >= 0 => {
                let room = self.run.sim().interiors.z.data.get(k).copied().unwrap_or(-1);
                self.room(b, z.floor.data[k], room) + &f.building(b.into())
            }
            _ => near(&f.place(z.x.data[k].into(), z.y.data[k].into()), "outdoors"),
        };
        say("Where", at);
        if z.crawl.data[k] {
            say("Body", "drags itself along".into());
        }
        let own = self.v.about(What::Undead, k as i64, 0).map_err(bad)?;
        // (the run's own count is of whom it got hold of)
        let kills = own.iter().filter(|e| e.kind == "death" && e.says["z"] == k).count();
        if kills > 0 {
            say("Has killed", kills.to_string());
        }
        let mut people = vec![];
        if was >= 0 {
            people.push(json!({"kind": "person", "id": was, "name": f.person(was), "tie": "used to be", "note": "",
                               "age": f.age[was as usize]}));
        }
        let (events, more) = self.told(own, &|_| false);
        let title = if was >= 0 { format!("{}, undead", f.person(was)) } else { "One of the undead".into() };
        Ok(json!({"kind": "undead", "id": k, "title": title, "sub": "", "lines": lines, "people": people,
                  "events": events, "more": more, "alive": up}))
    }

    /// How a town fares, day by day.
    fn town(&self, k: usize) -> Said {
        let t = &self.map.towns[k];
        let a = Area { x: t.x.into(), y: t.y.into(), r: f64::from(t.r).max(400.0) };
        let days = self.v.standings(a).map_err(bad)?;
        let mut lines = vec![];
        if let Some(d) = days.last() {
            let of = |n, all| format!("{n} of {all}");
            lines = vec![
                ["At home".to_string(), of(d.at_home, d.residents)],
                ["Elsewhere".into(), d.elsewhere.to_string()],
                ["Left the county".into(), d.gone.to_string()],
                ["Dead".into(), d.dead.to_string()],
                ["Undead here".into(), d.undead.to_string()],
                ["Homes lived in".into(), of(d.lived_in, d.homes)],
                ["Buildings with power".into(), of(d.powered, d.buildings)],
                ["Broken into".into(), d.breached.to_string()],
            ];
        }
        let [whole, some, none, apart] = story::households(self.v, a).map_err(bad)?;
        if whole + some + none > 0 {
            let of = whole + some + none;
            lines.push(["Families all alive".into(), format!("{whole} of {of}")]);
            lines.push(["Families with dead".into(), some.to_string()]);
            lines.push(["Families wiped out".into(), none.to_string()]);
            lines.push(["Families not in one place".into(), apart.to_string()]);
        }
        let each = days.iter().map(|d| json!([clock(self.f, d.t), d.at_home, d.elsewhere, d.gone, d.dead, d.undead]));
        let mut all = self.v.happened_in(a, 0).map_err(bad)?;
        all.retain(|e| sim_core::observe::weight(&e.kind) == sim_core::observe::Weight::County);
        let (events, more) = self.told(all, &|_| false);
        Ok(json!({"kind": "town", "id": k, "title": t.name, "sub": "", "lines": lines, "people": [],
                  "days": each.collect::<Vec<_>>(), "events": events, "more": more}))
    }
}

fn near(place: &str, how: &str) -> String {
    if place.contains(" km ") {
        format!("{how}, {place}")
    } else {
        format!("{how} in {place}")
    }
}
