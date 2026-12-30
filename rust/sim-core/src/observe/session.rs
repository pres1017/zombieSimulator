//! Playback and questions in JSON: one object asked, one answered. What an app written in
//! something else talks to, over whatever carries text (`zsim play` does it over a pipe).
//!
//! ```text
//! {"do":"info"}                             the run, its days, its towns
//! {"do":"lens","every":12,"area":[x,y,r]}   what to look at; answers with all there is to see
//! {"do":"seek","tick":600}                  jump there: all there is to see
//! {"do":"step","ticks":12}                  on (or back): what is different, what happened
//! {"do":"speed","ticks_per_s":2}            and then, as time goes by:
//! {"do":"play","seconds":0.5}               an update when it is time for one, else null
//! {"do":"next","weight":"county"}           the next thing to happen; "back":true: the last before
//! {"do":"limit","tick":900}                 show nothing after it
//! {"do":"population","every":288}           how everyone fared up to now
//! {"do":"who","name":"Ada Boone"}           their numbers
//! {"do":"person","id":7,"from":0}           also household, building, group, undead, area
//! ```
//!
//! Every answer is as of the moment being shown and says nothing of what comes after it (but
//! `next`, which looks ahead, up to the limit). `docs/engine-phase3-d.md` has the fields.

use std::sync::Arc;

use serde_json::{json, Value};

use super::play::{population, Find};
use super::{Census, Lens, Player, Scope, Update, Weight};
use crate::history::view::{Area, Belief, Ending, Event, Place, Stay};
use crate::history::{History, View, What};
use crate::save::error::{Result, SaveError};

pub struct Session {
    pub player: Player,
}

/// What was asked cannot be answered, and why.
enum No {
    Asked(String),
    Read(SaveError),
}

impl From<SaveError> for No {
    fn from(e: SaveError) -> No {
        No::Read(e)
    }
}

impl From<String> for No {
    fn from(e: String) -> No {
        No::Asked(e)
    }
}

type Said = std::result::Result<Value, No>;

fn int(q: &Value, key: &str) -> std::result::Result<i64, String> {
    q[key].as_i64().ok_or(format!("{key:?} has to be a whole number"))
}

fn or(q: &Value, key: &str, none: i64) -> std::result::Result<i64, String> {
    if q[key].is_null() {
        Ok(none)
    } else {
        int(q, key)
    }
}

fn area(v: &Value) -> std::result::Result<Area, String> {
    match v.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).as_deref() {
        Some(&[x, y, r]) => Ok(Area { x, y, r }),
        _ => Err("an area is [x, y, radius], in meters".into()),
    }
}

fn weight(v: &Value) -> std::result::Result<Weight, String> {
    v.as_str().and_then(Weight::named).ok_or("a weight is \"county\", \"life\" or \"detail\"".into())
}

impl Lens {
    /// A lens as JSON has it; what is left out is as in [`Lens::default`].
    /// `"people":[7,8]` and `"around":[7,500]` are scopes, as `"area"` is; `"show"` lists what to
    /// tell of: people, undead, houses, sounds, corners.
    pub fn from_json(q: &Value) -> std::result::Result<Lens, String> {
        let mut l = Lens::default();
        l.every = or(q, "every", l.every)?.max(1);
        for (k, v) in q.as_object().into_iter().flatten() {
            match (k.as_str(), v) {
                ("do" | "every", _) => {}
                ("grain", v) => l.grain = v.as_f64().ok_or("\"grain\" is in meters")? as f32,
                ("area", v) => l.scope = Scope::Area(area(v)?),
                ("people", Value::Array(a))
                    if a.iter().all(|x| x.as_i64().is_some_and(|i| i32::try_from(i).is_ok())) =>
                {
                    l.scope = Scope::People(a.iter().filter_map(Value::as_i64).map(|p| p as i32).collect());
                }
                ("around", Value::Array(a)) if a.len() == 2 => {
                    let p = a[0].as_i64().and_then(|p| i32::try_from(p).ok());
                    let (Some(p), Some(r)) = (p, a[1].as_f64()) else { return Err("\"around\" is [person, m]".into()) };
                    l.scope = Scope::Around(p, r);
                }
                ("events", Value::Null | Value::Bool(false)) => l.events = None,
                ("events", v) => l.events = Some(weight(v)?),
                ("show", Value::Array(a)) => {
                    let has = |x: &str| a.iter().any(|v| v == x);
                    (l.people, l.undead, l.houses, l.corners) =
                        (has("people"), has("undead"), has("houses"), has("corners"));
                    l.sounds = has("sounds").then_some(200.0);
                }
                _ => return Err(format!("not a part of a lens: {k:?}: {v}")),
            }
        }
        Ok(l)
    }
}

impl Census {
    pub fn to_json(&self) -> Value {
        json!({"tick": self.tick, "healthy": self.healthy, "infected": self.infected, "dead": self.dead,
               "gone": self.gone, "undead": self.undead, "risen": self.risen, "aware": self.aware, "on_foot": self.on_foot,
               "driving": self.driving})
    }
}

impl Event {
    pub fn to_json(&self) -> Value {
        json!({"n": self.n, "t": self.t, "kind": self.kind, "says": self.says})
    }
}

impl Update {
    /// A figure is `[who, at, x, y, how, doing, floor, room]`, a house `[building, how, living,
    /// undead, pressing, hp]`, a sound `[t, x, y, range, kind]`, a corner `[t, who, x, y]`.
    pub fn to_json(&self) -> Value {
        let m = |x: f32| (f64::from(x) * 10.0).round() / 10.0;
        let figures = |v: &[super::Figure]| -> Vec<Value> {
            v.iter().map(|f| json!([f.who, f.at, m(f.x), m(f.y), f.s, f.act, f.floor, f.room])).collect()
        };
        let mut out = json!({
            "tick": self.tick, "whole": self.whole, "census": self.census.to_json(),
            "people": figures(&self.people), "people_left": self.people_left,
            "undead": figures(&self.undead), "undead_left": self.undead_left,
            "houses": self.houses.iter().map(|h| json!([h.b, h.s, h.living, h.undead, h.pressing, h.hp])).collect::<Vec<_>>(),
            "houses_left": self.houses_left,
            "events": self.events.iter().map(Event::to_json).collect::<Vec<_>>(),
        });
        if self.blank {
            out["blank"] = json!(true);
        }
        if self.missed > 0 {
            out["missed"] = json!(self.missed);
        }
        if !self.sounds.is_empty() {
            out["sounds"] = self.sounds.iter().map(|s| json!([s.t, m(s.x), m(s.y), s.range, s.kind])).collect();
        }
        if !self.corners.is_empty() {
            out["corners"] = self.corners.iter().map(|c| json!([c.t, c.who, m(c.x), m(c.y)])).collect();
        }
        out
    }
}

impl Session {
    pub fn new(h: Arc<History>) -> Result<Session> {
        Ok(Session { player: Player::new(h, Lens::default())? })
    }

    /// Answer one question; `{"error":"..."}` if it cannot be.
    pub fn answer(&mut self, q: &str) -> String {
        let q = serde_json::from_str::<Value>(q).map_err(|e| No::Asked(format!("not JSON: {e}")));
        match q.and_then(|q| self.ask(&q)) {
            Ok(v) => v.to_string(),
            Err(No::Asked(e)) => json!({ "error": e }).to_string(),
            Err(No::Read(e)) => json!({ "error": e.to_string() }).to_string(),
        }
    }

    fn ask(&mut self, q: &Value) -> Said {
        let p = &mut self.player;
        let now = p.tick();
        Ok(match q["do"].as_str().unwrap_or_default() {
            "info" => self.info(),
            "lens" => {
                let (lens, n) = (Lens::from_json(q)?, p.history().facts.people());
                match &lens.scope {
                    Scope::People(of) => of.iter().try_for_each(|&p| some(p.into(), n, "person").map(drop))?,
                    Scope::Around(p, _) => drop(some((*p).into(), n, "person")?),
                    _ => {}
                }
                p.turn(lens)?.to_json()
            }
            "seek" => p.seek(int(q, "tick")?)?.to_json(),
            "step" => p.step(int(q, "ticks")?)?.to_json(),
            "speed" => {
                p.speed = q["ticks_per_s"].as_f64().ok_or("\"ticks_per_s\" has to be a number".to_string())?;
                json!({"ticks_per_s": p.speed})
            }
            "play" => {
                let s = q["seconds"].as_f64().filter(|s| *s >= 0.0).ok_or("\"seconds\" of watching".to_string())?;
                p.play(s)?.map_or(Value::Null, |u| u.to_json())
            }
            "limit" => {
                p.stop_at(int(q, "tick")?)?;
                json!({"tick": p.tick(), "limit": p.limit()})
            }
            "next" => {
                let mut f = Find { weight: Some(Weight::Life), ..Find::default() };
                for (k, what) in ABOUT {
                    if !q[k].is_null() {
                        f.about = Some((what, int(q, k)?));
                    }
                }
                if let Some(k) = q["kinds"].as_array() {
                    f.kinds = k.iter().filter_map(Value::as_str).map(str::to_string).collect();
                    f.weight = None;
                }
                if !q["weight"].is_null() {
                    f.weight = Some(weight(&q["weight"])?);
                }
                p.find(&f, q["back"] == true)?.map_or(Value::Null, |e| e.to_json())
            }
            "population" => {
                let every = or(q, "every", p.history().facts.per_day)?;
                let of = population(p.history(), or(q, "from", 0)?, now, every)?;
                of.iter().map(Census::to_json).collect()
            }
            "who" => {
                let name = q["name"].as_str().ok_or("whose \"name\"?".to_string())?;
                json!(p.view().facts().named(name))
            }
            x @ ("person" | "household" | "building" | "group" | "undead" | "area") => {
                let from = or(q, "from", 0)?;
                let v = p.view();
                match x {
                    "person" => person(&v, some(int(q, "id")?, v.facts().people(), "person")?, from)?,
                    "household" => {
                        let hh = some(int(q, "id")?, v.facts().members.len(), "household")?;
                        household(&v, hh, from)?
                    }
                    "building" => building(&v, some(int(q, "id")?, v.facts().b_x.len(), "building")?, from)?,
                    "group" => group(&v, some(int(q, "id")?, usize::MAX, "group")?, from)?,
                    "undead" => undead(&v, some(int(q, "id")?, usize::MAX, "undead")?, from)?,
                    _ => part(&v, area(&q["area"])?, from)?,
                }
            }
            x => return Err(No::Asked(format!("nothing to do called {x:?}"))),
        })
    }

    fn info(&self) -> Value {
        let h = self.player.history();
        let f = &h.facts;
        let lost: Vec<Value> = h.lost().iter().map(|(p, e)| json!([p.t0, p.t1, e.to_string()])).collect();
        json!({
            "tick": self.player.tick(), "limit": self.player.limit(), "ticks_per_day": f.per_day,
            "tick_minutes": f.tick_min, "start_minute": f.start_min, "people": f.people(), "buildings": f.b_x.len(),
            "width": f.width, "recorded": h.recorded(), "lost": lost,
            "towns": f.towns().map(|(n, x, y, r)| json!({"name": n, "area": [x, y, r]})).collect::<Vec<_>>(),
        })
    }
}

const ABOUT: [(&str, What); 4] =
    [("person", What::Person), ("building", What::Building), ("group", What::Group), ("undead", What::Undead)];

fn some(id: i64, n: usize, what: &str) -> std::result::Result<i64, String> {
    if id >= 0 && (id as usize) < n {
        Ok(id)
    } else {
        Err(format!("there is no {what} {id}"))
    }
}

fn events(v: Vec<Event>) -> Value {
    v.iter().map(Event::to_json).collect()
}

fn place(v: &View, p: Place) -> Value {
    let f = v.facts();
    match p {
        Place::Building(b) => {
            json!({"building": b, "name": f.building(b), "x": f.b_x[b as usize], "y": f.b_y[b as usize]})
        }
        Place::Outside(x, y) => json!({"x": x, "y": y, "name": f.place(x, y)}),
        Place::Vehicle(c, x, y) => json!({"vehicle": c, "x": x, "y": y, "name": f.place(x, y)}),
    }
}

fn stays(v: &View, all: &[Stay]) -> Value {
    let one = |s: &Stay| json!({"from": s.from, "to": s.to, "place": place(v, s.place), "doing": s.doing, "routine": s.routine});
    all.iter().map(one).collect()
}

/// How someone is (which they themselves may not know: "knows_bitten").
fn standing(v: &View, p: i64) -> Said {
    let f = v.facts();
    let k = p as usize;
    let mut out = json!({"id": p, "name": f.person(p), "age": f.age[k], "male": f.male[k], "household": f.hh[k],
                         "home": f.home[k], "work": f.work[k]});
    if let Some(s) = v.standing(p)? {
        out["now"] = json!({"alive": s.alive, "gone": s.gone, "infected": s.infected, "knows_bitten": s.knows_bitten,
                            "aware": s.aware, "recovered": s.recovered, "group": s.group, "place": place(v, s.place)});
    }
    if let Some((z, t)) = v.undead_of(p)? {
        out["undead"] = json!({"id": z, "since": t});
    }
    Ok(out)
}

fn person(v: &View, p: i64, from: i64) -> Said {
    let f = v.facts();
    let mut out = standing(v, p)?;
    let ties = v.beliefs(p)?.into_iter().map(|(q, tie, b)| {
        let b = match b {
            Belief::With => json!({"is": "with them"}),
            Belief::Dead { since, by } => json!({"is": "dead", "since": since, "by": by}),
            Belief::LastSeen { t, place: at } => json!({"is": "last seen", "t": t, "place": place(v, at)}),
            Belief::NotSeen => json!({"is": "not seen"}),
        };
        json!({"id": q, "name": f.person(q), "tie": tie, "believed": b})
    });
    out["ties"] = ties.collect();
    let mut path = stays(v, &v.path(p, from)?);
    for s in path.as_array_mut().into_iter().flatten().filter(|s| s["routine"] == false && !s["doing"].is_null()) {
        if let Some(w) = v.why(p, s["from"].as_i64().unwrap_or(0))? {
            s["with"] = json!(w.with);
            s["said"] = events(w.said);
        }
    }
    out["path"] = path;
    out["events"] = events(v.about(What::Person, p, from)?);
    out["knew"] = v.known_to(p, from)?.iter().map(|e| json!(e.n)).collect();
    Ok(out)
}

fn household(v: &View, hh: i64, from: i64) -> Said {
    let who = &v.facts().members[hh as usize];
    let apart = v.apart(hh, from)?.into_iter().map(|a| {
        let ending = match a.ending {
            Ending::Reunited => "reunited",
            Ending::Loss => "loss",
            Ending::StillApart => "still apart",
        };
        json!({"from": a.from, "to": a.to, "ending": ending, "sides": a.sides, "moved": a.moved, "routine": a.routine})
    });
    let mut news = vec![];
    for &dead in who {
        let of = v.news_of(dead)?;
        news.extend(of.iter().map(|l| json!({"t": l.t, "who": l.who, "dead": l.dead, "by": l.by})));
    }
    Ok(json!({
        "id": hh, "members": who.iter().map(|&p| standing(v, p)).collect::<std::result::Result<Vec<_>, _>>()?,
        "apart": apart.collect::<Vec<_>>(), "news": news,
        "events": events(v.about_any(&who.iter().map(|&p| (What::Person, p)).collect::<Vec<_>>(), from)?),
    }))
}

fn building(v: &View, b: i64, from: i64) -> Said {
    let visits = v.visits(b, from)?;
    let one = |x: &crate::history::view::Visit| json!({"who": x.who, "from": x.from, "to": x.to, "died": x.died});
    Ok(json!({"id": b, "place": place(v, Place::Building(b)), "visits": visits.iter().map(one).collect::<Vec<_>>(),
              "events": events(v.about(What::Building, b, from)?)}))
}

fn group(v: &View, g: i64, from: i64) -> Said {
    let of = v.members(g)?;
    Ok(
        json!({"id": g, "members": of.iter().map(|m| json!({"who": m.who, "from": m.from, "to": m.to})).collect::<Vec<_>>(),
              "events": events(v.about(What::Group, g, from)?)}),
    )
}

fn undead(v: &View, z: i64, from: i64) -> Said {
    let path = v.path_of_undead(z, from)?;
    let was = v.frame()?.and_then(|f| f.was.get(usize::try_from(z).ok()?).copied()).filter(|&p| p >= 0);
    Ok(json!({"id": z, "was": was, "path": stays(v, &path), "events": events(v.about(What::Undead, z, from)?)}))
}

fn part(v: &View, a: Area, from: i64) -> Said {
    let days = v.standings(a)?.into_iter().map(|s| {
        json!({"tick": s.t, "residents": s.residents, "at_home": s.at_home, "elsewhere": s.elsewhere, "gone": s.gone,
               "dead": s.dead, "present": s.present, "undead": s.undead, "homes": s.homes, "lived_in": s.lived_in,
               "buildings": s.buildings, "powered": s.powered, "breached": s.breached})
    });
    let mut said = v.happened_in(a, from)?;
    said.retain(|e| super::weight(&e.kind) >= Weight::Life);
    Ok(json!({"name": v.facts().place(a.x, a.y), "days": days.collect::<Vec<_>>(), "events": events(said)}))
}
