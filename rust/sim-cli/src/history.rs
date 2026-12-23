//! `zsim history` and `zsim history-bench`: the past of a run in its folder (sim-core `history`),
//! told in plain words, as it could be told at any moment of it.

use std::io::Write;
use std::path::Path;
use std::time::Instant;

use serde_json::{json, Value};
use sim_core::history::view::{Area, Belief, Ending, Event, Place};
use sim_core::history::{kinds, Facts, History, View, What, FOUND_OUT, WAS_THERE};
use sim_core::save::{SaveError, Store};

use crate::measure;

fn say(e: SaveError) -> String {
    e.to_string()
}

/// A line to the terminal; whoever reads it may stop at any time (`| head`).
macro_rules! put {
    ($($x:tt)*) => { drop(writeln!(std::io::stdout(), $($x)*)) };
}

type Done = Result<(), String>;

/// The history up to a save (the latest, unless one is named), and how long opening it took.
pub fn open(dir: &str, seq: Option<u64>) -> Result<(History, f64), String> {
    let store = Store::open_read_only(Path::new(dir)).map_err(say)?;
    let t = Instant::now();
    let saves = store.list().map_err(say)?.into_iter().filter_map(|c| c.1.ok());
    let c = saves.filter(|c| seq.is_none_or(|s| c.seq == s)).max_by_key(|c| c.seq);
    let h = store.history(&c.ok_or(format!("{dir}: no such save that can be read"))?).map_err(say)?;
    Ok((h, t.elapsed().as_secs_f64() * 1e3))
}

const USAGE: &str = "history DIR [--save SEQ] [--at TICK] [--from TICK] [person WHO | household OF-WHOM | knew WHO | \
    building B | group G | undead Z | area TOWN-or-X,Y [RADIUS-M]]";

/// `zsim history DIR [--save SEQ] [--at TICK] [--from TICK] [QUESTION]`: what is known of a run's
/// past at a save (the latest), as it could be told at tick `--at` and from tick `--from` on:
/// `person WHO` (a number or "First Last") where they were, why they left, whom they had and what
/// they believed had become of them; `knew WHO` what happened that they knew of; `household WHO`
/// the times it was apart, and what became of everyone; `building`, `group`, `undead`, `area`
/// (a town, or a circle) what happened there and to whom. Nothing said of a moment depends on
/// what came after it. Exit 1 if part of the history cannot be read.
pub fn cmd_history(args: &[String]) -> Result<u8, String> {
    let (mut seq, mut at, mut from, mut rest) = (None, None, 0i64, vec![]);
    let mut a = args.iter();
    while let Some(x) = a.next() {
        let mut int = || a.next().and_then(|v| v.parse::<i64>().ok()).ok_or(format!("history: {x} needs a number"));
        match x.as_str() {
            "--save" => seq = Some(int()? as u64),
            "--at" => at = Some(int()?),
            "--from" => from = int()?,
            s if s.starts_with("--") => return Err(format!("history: unknown argument {s:?}\nusage: {USAGE}")),
            s => rest.push(s),
        }
    }
    let Some((dir, ask)) = rest.split_first() else { return Err(format!("usage: {USAGE}")) };
    let (h, _) = open(dir, seq)?;
    let v = at.map_or(h.now(), |t| h.at(t));
    let f = v.facts();
    let who = |x: &str| -> Result<i64, String> {
        if let Some(p) = x.parse::<i64>().ok().filter(|&p| (p as usize) < f.people()) {
            return Ok(p);
        }
        match f.named(x)[..] {
            [p] => Ok(p),
            [] => Err(format!("nobody is called {x:?}")),
            ref many => Err(format!("{x:?} is any of {many:?}: say which")),
        }
    };
    let num = |x: &str| x.parse::<i64>().map_err(|_| format!("history: not a number: {x:?}"));
    put!("As of {} (tick {}).", f.clock(v.tick()), v.tick());
    match ask {
        [] => {
            for (a, z) in h.recorded() {
                put!("Recorded from {} to {} (ticks {a} to {z}).", f.clock(a), f.clock(z));
            }
            Ok(())
        }
        ["person", x] => person(&v, who(x)?, from),
        ["knew", x] => v.known_to(who(x)?, from).map(|e| tell(f, &e)).map_err(say),
        ["household", x] => household(&v, f.hh[who(x)? as usize].into(), from),
        ["building", x] => building(&v, num(x)?, from),
        ["group", x] => group(&v, num(x)?, from),
        ["undead", x] => undead(&v, num(x)?, from),
        ["area", x, r @ ..] if r.len() < 2 => {
            let town = f.towns().find(|t| t.0 == *x).map(|t| (t.1, t.2, t.3));
            let point = || x.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?, 500.0)));
            let (x, y, wide) = town.or_else(point).ok_or(format!("no town is called {x:?}, and it is not X,Y"))?;
            let r = r.first().map_or(Ok(wide), |r| r.parse().map_err(|_| format!("not a radius: {r:?}")))?;
            area(&v, Area { x, y, r }, from)
        }
        _ => Err(format!("usage: {USAGE}")),
    }?;
    for (p, e) in h.lost() {
        put!("Lost: ticks {} to {}: {e}", p.t0, p.t1);
    }
    Ok(u8::from(!h.lost().is_empty()))
}

/// A line of the log with names for numbers.
fn line(f: &Facts, e: &Event) -> String {
    let mut out = format!("{}  {}", f.clock(e.t), e.kind);
    // (what a die was rolled for, and where to the meter)
    let fine = |k: &str| matches!(k, "opts" | "w" | "p" | "ph" | "x" | "y" | "fl" | "ne");
    for (k, x) in e.says.as_object().into_iter().flatten().filter(|x| !fine(x.0)) {
        let name = |id: i64| match kinds::role(&e.kind, k) {
            Some(Some(What::Person)) if id >= 0 => Some(f.person(id)),
            Some(Some(What::Building)) if id >= 0 => Some(f.building(id)),
            _ => None,
        };
        let one =
            |x: &Value| x.as_i64().and_then(name).unwrap_or_else(|| x.as_str().map_or(x.to_string(), str::to_string));
        let said = match x.as_array() {
            Some(l) => l.iter().map(one).collect::<Vec<_>>().join(", "),
            None => one(x),
        };
        out += &format!("; {k}: {said}");
    }
    out
}

/// Line after line; of a fight that goes on, the first.
fn tell(f: &Facts, es: &[Event]) {
    let mut fight = i64::MIN;
    for e in es {
        let on = e.kind == "combat" && e.t - fight <= 2;
        if e.kind == "combat" {
            fight = e.t;
        }
        if !on {
            put!("  {}", line(f, e));
        }
    }
}

fn place(f: &Facts, p: Place) -> String {
    match p {
        Place::Building(b) => format!("{} (building {b})", f.building(b)),
        Place::Outside(x, y) => format!("outdoors, {}", f.place(x, y)),
        Place::Vehicle(v, x, y) => format!("in vehicle {v}, {}", f.place(x, y)),
    }
}

fn until(f: &Facts, t: Option<i64>) -> String {
    t.map_or("now".into(), |t| f.clock(t))
}

fn how(v: &View, p: i64) -> Result<String, String> {
    let f = v.facts();
    let Some(s) = v.standing(p).map_err(say)? else { return Ok("not known".into()) };
    let mut out = match () {
        _ if !s.alive => "dead".to_string(),
        _ if s.gone => "out of the county".to_string(),
        _ => format!("alive, {}", place(f, s.place)),
    };
    if s.alive && s.infected {
        out += if s.knows_bitten { ", bitten and knows it" } else { ", bitten and does not know" };
    }
    if let Some(g) = s.group {
        out += &format!(", in group {g}");
    }
    if let Some((z, t)) = v.undead_of(p).map_err(say)? {
        out += &format!("; got up again as undead {z} on {}", f.clock(t));
    }
    Ok(out)
}

fn belief(f: &Facts, b: Belief) -> String {
    match b {
        Belief::With => "is with them".into(),
        Belief::NotSeen => "has not been seen since it began".into(),
        Belief::LastSeen { t, place: p } => format!("last seen {}, {}", f.clock(t), place(f, p)),
        Belief::Dead { since, by } => {
            let from = match by {
                b if b == i64::from(WAS_THERE) => "was there".into(),
                b if b == i64::from(FOUND_OUT) => "found out where it happened".into(),
                b => format!("told by {}", f.person(b)),
            };
            format!("is known to be dead since {} ({from})", f.clock(since))
        }
    }
}

/// Where they went, and why.
fn went(v: &View, p: i64, from: i64) -> Done {
    let f = v.facts();
    for s in v.path(p, from).map_err(say)? {
        let on = if s.routine { ", as on any day" } else { "" };
        put!("  {} to {}: {}{on}", f.clock(s.from), until(f, s.to), place(f, s.place));
        let Some(why) = v.why(p, s.from).map_err(say)?.filter(|w| !w.routine) else { continue };
        if let Some(d) = why.doing {
            let with: Vec<String> = why.with.iter().take(6).map(|&q| f.person(q)).collect();
            let more = if why.with.len() > 6 { format!(" and {} more", why.with.len() - 6) } else { String::new() };
            put!(
                "      doing: {d}{}{more}",
                if with.is_empty() { String::new() } else { format!(", with {}", with.join(", ")) }
            );
        }
        why.said.iter().take(4).for_each(|e| put!("      {}", line(f, e)));
    }
    Ok(())
}

fn person(v: &View, p: i64, from: i64) -> Done {
    let f = v.facts();
    put!("{} (person {p}), {}, household {}: {}", f.person(p), f.age[p as usize], f.hh[p as usize], how(v, p)?);
    put!("Home: {}", place(f, Place::Building(f.home[p as usize].into())));
    put!("Whom they have, as far as they know:");
    for (q, tie, b) in v.beliefs(p).map_err(say)? {
        put!("  {} ({q}), {tie}: {}", f.person(q), belief(f, b));
    }
    put!("Where they were:");
    went(v, p, from)?;
    put!("What happened to them:");
    tell(f, &v.about(What::Person, p, from).map_err(say)?);
    Ok(())
}

fn household(v: &View, hh: i64, from: i64) -> Done {
    let f = v.facts();
    put!("Household {hh}:");
    let who = &f.members[hh as usize];
    for &p in who {
        put!("  {} ({p}), {}: {}", f.person(p), f.age[p as usize], how(v, p)?);
    }
    put!("Times apart:");
    for a in v.apart(hh, from).map_err(say)? {
        let ending = match a.ending {
            Ending::Reunited => "all together again",
            Ending::Loss => "those left are together",
            Ending::StillApart => "still apart",
        };
        let on = if a.routine { "an ordinary day" } else { "not an ordinary day" };
        let from = a.from.map_or("before it began".into(), |t| f.clock(t));
        put!("  {from} to {}: {ending} ({on})", until(f, a.to));
        let side = |s: &Vec<i64>| s.iter().map(|&p| f.person(p)).collect::<Vec<_>>().join(", ");
        put!("      {}", a.sides.iter().map(side).collect::<Vec<_>>().join(" | "));
    }
    put!("Who knows of whose death:");
    for &dead in who {
        for l in v.news_of(dead).map_err(say)?.iter().filter(|l| who.contains(&l.who.into())) {
            let b = Belief::Dead { since: l.t.into(), by: l.by.into() };
            put!("  {}: {} {}", f.person(l.who.into()), f.person(dead), belief(f, b));
        }
    }
    for &p in who {
        put!("{}:", f.person(p));
        went(v, p, from)?;
    }
    Ok(())
}

fn building(v: &View, b: i64, from: i64) -> Done {
    let f = v.facts();
    put!("{}", place(f, Place::Building(b)));
    for x in v.visits(b, from).map_err(say)? {
        let end = if x.died { ", and died there" } else { "" };
        put!("  {} to {}: {}{end}", f.clock(x.from), until(f, x.to), f.person(x.who));
    }
    let mut all = v.about(What::Building, b, from).map_err(say)?;
    all.retain(|e| e.kind != "scavenged");
    put!("What happened there:");
    tell(f, &all);
    Ok(())
}

fn group(v: &View, g: i64, from: i64) -> Done {
    let f = v.facts();
    put!("Group {g}:");
    for m in v.members(g).map_err(say)? {
        put!("  {} to {}: {} ({})", f.clock(m.from), until(f, m.to), f.person(m.who), m.who);
    }
    tell(f, &v.about(What::Group, g, from).map_err(say)?);
    Ok(())
}

fn undead(v: &View, z: i64, from: i64) -> Done {
    let f = v.facts();
    let was = v.frame().map_err(say)?.and_then(|x| x.was.get(z as usize).copied());
    put!("Undead {z}: {}", was.filter(|&p| p >= 0).map_or("nobody known".into(), |p| f.person(p.into())));
    for s in v.path_of_undead(z, from).map_err(say)? {
        put!("  {} to {}: {}", f.clock(s.from), until(f, s.to), place(f, s.place));
    }
    tell(f, &v.about(What::Undead, z, from).map_err(say)?);
    Ok(())
}

fn area(v: &View, a: Area, from: i64) -> Done {
    let f = v.facts();
    put!("{:.0} m around {}:", a.r, f.place(a.x, a.y));
    for s in v.standings(a).map_err(say)? {
        put!(
            "  {}: of {} residents {} at home, {} elsewhere, {} out of the county, {} dead; {} living and {} undead \
             there; {} of {} homes lived in; power in {} of {} buildings, {} broken into",
            f.clock(s.t),
            s.residents,
            s.at_home,
            s.elsewhere,
            s.gone,
            s.dead,
            s.present,
            s.undead,
            s.lived_in,
            s.homes,
            s.powered,
            s.buildings,
            s.breached
        );
    }
    let mut n = std::collections::BTreeMap::<(i64, &str), usize>::new();
    let all = v.happened_in(a, from).map_err(say)?;
    let day = |t: i64| t.div_euclid(f.per_day);
    all.iter().for_each(|e| *n.entry((day(e.t), &e.kind)).or_default() += 1);
    put!("What happened there, by day of the run:");
    for d in n.keys().map(|k| k.0).collect::<std::collections::BTreeSet<_>>() {
        let mut of: Vec<_> = n.iter().filter(|x| x.0 .0 == d).map(|x| (*x.1, x.0 .1)).collect();
        of.sort_by(|a, b| b.cmp(a));
        put!("  {d}: {}", of.iter().map(|x| format!("{} {}", x.0, x.1)).collect::<Vec<_>>().join(", "));
    }
    Ok(())
}

/// `zsim history-bench DIR [--repeat N]`: what asking about the run's past costs: ms for a first
/// and a later question of each kind (mean and worst over N of them, 200), at the end and in the
/// middle, and the memory it holds.
pub fn cmd_history_bench(args: &[String]) -> Result<u8, String> {
    let (dir, n) = match args {
        [dir] => (dir, 200),
        [dir, r, n] if r == "--repeat" => (dir, n.parse::<i64>().map_err(|e| format!("--repeat {n}: {e}"))?.max(1)),
        _ => return Err("usage: history-bench DIR [--repeat N]".into()),
    };
    let live = measure::live_mib();
    let (h, open_ms) = open(dir, None)?;
    let mut out = json!({"open_ms": open_ms, "ticks": h.end(), "held_mib_opened": measure::live_mib() - live});
    let f = &h.facts;
    let people = f.people() as i64;
    // (the same for every run of the bench, and spread over the county)
    let who = |k: i64| k * 7919 % people;
    let town = f.towns().next().map_or((0.0, 0.0), |t| (t.1, t.2));
    let circle = Area { x: town.0, y: town.1, r: 500.0 };
    type Ask<'a> = (&'a str, i64, Box<dyn Fn(&View, i64) -> Result<usize, SaveError> + 'a>);
    let few = n.min(10);
    let asks: Vec<Ask> = vec![
        ("person_standing", n, Box::new(|v, k| Ok(v.standing(who(k))?.is_some().into()))),
        ("person_path", n, Box::new(|v, k| Ok(v.path(who(k), 0)?.len()))),
        ("person_log", n, Box::new(|v, k| Ok(v.about(What::Person, who(k), 0)?.len()))),
        ("person_knew", n, Box::new(|v, k| Ok(v.known_to(who(k), 0)?.len()))),
        ("person_beliefs", n, Box::new(|v, k| Ok(v.beliefs(who(k))?.len()))),
        (
            "person_why_left",
            few,
            Box::new(|v, k| {
                let p = who(k);
                v.path(p, 0)?.last().map_or(Ok(0), |s| Ok(v.why(p, s.from)?.map_or(0, |w| w.said.len())))
            }),
        ),
        ("household_apart", n, Box::new(|v, k| Ok(v.apart(f.hh[who(k) as usize].into(), 0)?.len()))),
        ("group_members", few, Box::new(|v, k| Ok(v.members(k * 37)?.len()))),
        ("building_visits", few, Box::new(|v, k| Ok(v.visits(f.home[who(k) as usize].into(), 0)?.len()))),
        ("building_log", n, Box::new(|v, k| Ok(v.about(What::Building, f.home[who(k) as usize].into(), 0)?.len()))),
        ("area_day_log", few, Box::new(|v, _| Ok(v.happened_in(circle, v.tick() - f.per_day)?.len()))),
        ("area_standings", few, Box::new(|v, _| Ok(v.standings(circle)?.len()))),
        ("everyones_places", few, Box::new(|v, _| Ok(v.frame()?.map_or(0, |f| f.people.len())))),
    ];
    for (when, t) in [("at_end", h.end()), ("at_middle", h.end() / 2)] {
        let v = h.at(t);
        for (name, n, ask) in &asks {
            let (mut first, mut sum, mut most, mut got) = (0.0, 0.0, 0.0f64, 0);
            let m = measure::now();
            let held = measure::live_mib();
            for k in 0..*n {
                let t = Instant::now();
                got += ask(&v, k).map_err(say)?;
                let ms = t.elapsed().as_secs_f64() * 1e3;
                if k == 0 {
                    first = ms;
                } else {
                    (sum, most) = (sum + ms, most.max(ms));
                }
            }
            let peak = measure::since(m).heap_peak_mib - held;
            out[when][name] = json!({"first_ms": first, "mean_ms": sum / (n - 1).max(1) as f64, "max_ms": most,
                                     "mean_found": got as f64 / *n as f64, "extra_mib": peak});
        }
    }
    out["held_mib"] = json!(measure::live_mib() - live);
    out["peak_rss_mib"] = json!(measure::peak_rss_mib());
    println!("{out}");
    Ok(0)
}
