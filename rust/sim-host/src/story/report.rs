//! What came of it all: the closing report of a run, for the county, its towns, its households and
//! the people the player followed, and how it spread from where it began.
//!
//! Everything in it is counted from the record or told by a line of it. How it began is in it even
//! when the player had asked not to be told (`Facts::riddle`), but only once they close the book.

use std::collections::{BTreeMap, HashMap};

use serde_json::{json, Value};
use sim_core::history::record::{state as bit, Frame};
use sim_core::history::view::{Area, Event, Place};
use sim_core::history::{Facts, View, What};

use super::since::number;
use super::{
    deed, family_name, first_case, giver, list, looks, plain, put_down_by, risen, source_in, state, whole, Result,
};
use crate::runs::clock;
use crate::tell::sentence;

/// A town the report is to speak of.
pub struct Town {
    pub name: String,
    pub area: Area,
}

/// Where somebody had it from.
#[derive(Clone, Copy, PartialEq)]
enum From {
    /// It began with them.
    First,
    Person(i64),
    /// One of the undead who was nobody here.
    Stranger,
    /// The record does not say.
    Unknown,
}

/// Who had it, from whom, and how many it went on to from them.
struct Spread {
    from: BTreeMap<i64, (From, i64)>,
    /// All who had it from them, or from those who did.
    after: HashMap<i64, usize>,
    /// How many hands it had gone through: 0 for the first.
    depth: HashMap<i64, usize>,
}

/// The lines that say that somebody died: here, or of a bite on the road out of the county.
pub(super) const DEATHS: [&str; 2] = ["death", "turned_outside"];

/// The man in the ambulance: he has no wound in the record, only the line it begins with.
pub(super) fn brought_in(began: &Option<Event>) -> Option<i64> {
    began.as_ref().and_then(|e| deed(e, "a"))
}

fn spread(v: &View, began: &Option<Event>) -> Result<Spread> {
    let mut of: BTreeMap<i64, Vec<Event>> = BTreeMap::new();
    let kinds = ["bitten", "scratched", "bitten_outside", "death", "turned", "rose", "turned_outside"];
    for e in v.since(0, |k| kinds.contains(&k))? {
        if let Some(q) = deed(&e, "a") {
            of.entry(q).or_default().push(e);
        }
    }
    let mut from: BTreeMap<i64, (From, i64)> = BTreeMap::new();
    let patient = brought_in(began);
    from.extend(patient.zip(began.as_ref()).map(|(q, e)| (q, (From::First, e.t))));
    for (q, all) in of.iter().filter(|x| Some(*x.0) != patient) {
        let up = all.iter().any(|e| matches!(e.kind.as_str(), "turned" | "rose" | "turned_outside"));
        let how = match source_in(all, v, *q, false)? {
            Some(e) if first_case(&e) => (From::First, e.t),
            Some(e) => match giver(&e) {
                Some(z) => (From::Person(z), e.t),
                None => (From::Stranger, e.t),
            },
            None if up => (From::Unknown, all[0].t),
            None => continue,
        };
        from.insert(*q, how);
    }
    // (whoever bit somebody had it before them, so that by the time everyone comes after whom they had it from)
    let mut order: Vec<i64> = from.keys().copied().collect();
    order.sort_by_key(|q| (from[q].1, *q));
    let (mut depth, mut after): (HashMap<i64, usize>, HashMap<i64, usize>) = Default::default();
    for q in &order {
        let mut at = *q;
        let mut d = 0;
        while let Some((From::Person(z), _)) = from.get(&at) {
            d += 1;
            if d > from.len() {
                break;
            }
            *after.entry(*z).or_default() += 1;
            at = *z;
        }
        depth.insert(*q, d);
    }
    Ok(Spread { from, after, depth })
}

impl Spread {
    /// From somebody back to where it began, whoever it reached last first.
    fn back(&self, q: i64) -> Vec<i64> {
        let mut out = vec![q];
        while let Some((From::Person(z), _)) = self.from.get(out.last().expect("one at least")) {
            if out.contains(z) {
                break;
            }
            out.push(*z);
        }
        out
    }
}

fn dead(r: &Frame, p: i64) -> bool {
    r.people[p as usize].s & bit::DEAD != 0
}

fn gone(r: &Frame, p: i64) -> bool {
    r.people[p as usize].s & bit::GONE != 0
}

/// A person in a list of the report.
fn one(f: &Facts, p: i64) -> Value {
    json!({"id": p, "name": f.person(p), "age": f.age[p as usize], "looks": looks(f, p)})
}

/// The line that says how it began.
pub(super) fn beginning(v: &View) -> Result<Option<Event>> {
    let all = v.since(0, |k| k == "outbreak" || k == "start")?;
    // (the older way: the first line of the run names the man in the ambulance)
    Ok(all.iter().find(|e| e.kind == "outbreak").or(all.iter().find(|e| deed(e, "a").is_some())).cloned())
}

fn began(v: &View, began: &Event, s: &Spread, fr: &Frame) -> Result<Value> {
    let f = v.facts();
    let origin = began.says["origin"].as_str().unwrap_or("emergency_room").to_string();
    let firsts: Vec<i64> = s.from.iter().filter(|x| x.1 .0 == From::First).map(|x| *x.0).collect();
    let mut at: Vec<(i64, i64)> = vec![]; // (who, the building they were bitten in)
    for &p in &firsts {
        let bitten = v.about(What::Person, p, 0)?.into_iter().find(first_case);
        at.extend(bitten.and_then(|e| deed(&e, "bld")).map(|b| (p, b)));
    }
    let homes = || {
        format!(
            "{} in {} carried a bite, and told nobody.",
            many(at.len(), "person", "people"),
            many(at.len(), "home", "homes")
        )
    };
    let text = match origin.as_str() {
        // (nobody was at work anywhere: then they were at home)
        "one_shift" if at.iter().any(|&(p, b)| i64::from(f.home[p as usize]) == b) => homes(),
        "one_shift" => {
            let shop = at.first().map_or("one place of work".into(), |x| f.building(x.1));
            // (who came home before it showed, as far as the record goes)
            let mut back = 0;
            for &(p, _) in &at {
                let home = Place::Building(f.home[p as usize].into());
                back += usize::from(v.path(p, began.t)?.iter().any(|s| s.place == home));
            }
            let then = match back {
                0 => ".".to_string(),
                n if n == at.len() => ", and went home with it.".into(),
                n => format!(". {} went home with it.", number(n)),
            };
            format!("{} on one shift at {shop} carried a bite{then}", many(at.len(), "person", "people"))
        }
        "closed_doors" => homes(),
        "county_line" => {
            let all = v.since(0, |k| k == "walked_in")?;
            let n: i64 = all.iter().filter_map(|e| deed(e, "n")).sum();
            let by = all.first().and_then(|e| e.says["exit"].as_str()).unwrap_or("the road");
            format!("{n} undead walked in from the next county by {by}, in {} groups.", all.len())
        }
        "patient_zero" => match firsts.first() {
            Some(p) => format!("It began with one person: {}, {}.", f.person(*p), f.age[*p as usize]),
            None => "It began with one person.".into(),
        },
        _ => {
            let who = brought_in(&Some(began.clone())).map_or("A man".into(), |p| f.person(p));
            let others = match at.len() {
                0 => String::new(),
                1 => " One more was at home with theirs.".into(),
                n => format!(" {n} more were at home with theirs."),
            };
            format!("{who} was brought to the emergency room with a bite.{others}")
        }
    };
    let mut all: Vec<(usize, i64)> = firsts.iter().map(|p| (s.after.get(p).copied().unwrap_or(0), *p)).collect();
    all.sort_by_key(|x| (std::cmp::Reverse(x.0), x.1));
    let people: Vec<Value> = all
        .iter()
        .map(|&(n, p)| {
            let mut x = one(f, p);
            x["reached"] = json!(n);
            x["dead"] = json!(dead(fr, p));
            x
        })
        .collect();
    let strangers = s.from.values().filter(|x| x.0 == From::Stranger).count();
    Ok(json!({"origin": origin, "text": text, "tick": began.t, "clock": clock(f, began.t), "people": people,
              "by_strangers": strangers, "riddle": f.riddle}))
}

fn many(n: usize, one: &str, more: &str) -> String {
    format!("{} {}", number(n), if n == 1 { one } else { more })
}

/// The households: how many came through whole, lost somebody, are no more; the children left without
/// a grown-up of theirs, and what became of them; those who grieve.
struct Homes {
    whole: Vec<usize>,
    broken: Vec<(usize, usize)>,
    none: usize,
    /// (child, with whom or -1)
    orphans: Vec<(i64, i64)>,
    bereaved: usize,
}

fn homes(v: &View, fr: &Frame) -> Result<Homes> {
    let f = v.facts();
    let mut keeper: HashMap<i64, i64> = HashMap::new();
    for e in v.since(0, |k| k == "for_good")? {
        for k in list(&e, "people") {
            keeper.insert(k, deed(&e, "a").unwrap_or(-1));
        }
    }
    let mut h = Homes { whole: vec![], broken: vec![], none: 0, orphans: vec![], bereaved: 0 };
    for (k, m) in f.members.iter().enumerate().filter(|x| x.1.len() > 1) {
        let lost = m.iter().filter(|&&p| dead(fr, p)).count();
        match lost {
            0 => h.whole.push(k),
            _ if lost == m.len() => h.none += 1,
            _ => {
                h.broken.push((k, lost));
                h.bereaved += m.len() - lost;
                let grown = |p: &&i64| f.age[**p as usize] >= 18;
                if m.iter().any(|p| f.age[*p as usize] >= 18) && m.iter().filter(grown).all(|&p| dead(fr, p)) {
                    let kids = m.iter().filter(|&&p| f.age[p as usize] < 16 && !dead(fr, p));
                    h.orphans.extend(kids.map(|&p| (p, keeper.get(&p).copied().unwrap_or(-1))));
                }
            }
        }
    }
    Ok(h)
}

/// How many of the undead there were at most, the first tick it was so, and how many there are now.
fn most(v: &View) -> Result<(i64, i64, i64)> {
    let mut up: Vec<bool> = vec![];
    let mut by: BTreeMap<i64, i64> = BTreeMap::new(); // by how many more they are after each tick
    v.undead_steps(|r| {
        up.resize(up.len().max(r.who as usize + 1), false);
        let is = r.s & (bit::DEAD | bit::GONE) == 0;
        let was = std::mem::replace(&mut up[r.who as usize], is);
        *by.entry(r.t.into()).or_default() += i64::from(is) - i64::from(was);
    })?;
    let (mut now, mut top) = (0, (0, 0));
    for (t, more) in by {
        now += more;
        if now > top.0 {
            top = (now, t);
        }
    }
    Ok((top.0, top.1, now))
}

/// What turned it, in the order it happened: each a line of the record, or a count of its lines. Each
/// stands at the tick by which it has happened, so that the county played back tells nothing before
/// it is seen. `on`: it still goes on.
fn turns(v: &View, towns: &[Town], hide: bool, on: bool) -> Result<Vec<Value>> {
    let f = v.facts();
    let mut out: Vec<(i64, &str, String, Option<i64>)> = vec![];
    let mut seen: Vec<String> = vec![];
    let once = ["alert", "cordon", "refuge_named", "refuge_fell", "guard_in", "all_clear", "power_out", "place_opens"];
    let all = v.since(0, |k| {
        once.contains(&k) || DEATHS.contains(&k) || matches!(k, "turned" | "rose" | "outbreak" | "school_reopens")
    })?;
    let mut deaths: Vec<&Event> = vec![];
    for e in &all {
        let first = !seen.contains(&e.kind);
        match e.kind.as_str() {
            "outbreak" if hide => continue,
            "death" => {
                let by_them = e.says["cause"].as_str().is_some_and(|c| c.contains("undead"));
                if by_them && !seen.iter().any(|k| k == "death") {
                    seen.push("death".into());
                    let who = f.person(deed(e, "a").unwrap_or(-1));
                    out.push((
                        e.t,
                        "first_death",
                        format!("{who} is the first to be killed by the undead."),
                        deed(e, "a"),
                    ));
                }
                deaths.push(e);
                continue;
            }
            "turned_outside" => {
                deaths.push(e);
                if !seen.iter().any(|k| k == "up") {
                    seen.push("up".into());
                    let who = f.person(deed(e, "a").unwrap_or(-1));
                    let text = format!("{who} is the first to turn, beyond the county line.");
                    out.push((e.t, "first_up", text, deed(e, "a")));
                }
                continue;
            }
            "turned" | "rose" if first && put_down_by(e).is_none() => {
                let who = f.person(deed(e, "a").unwrap_or(-1));
                if !seen.iter().any(|k| k == "up") {
                    seen.push("up".into());
                    out.push((e.t, "first_up", format!("{who} is the first to get back up."), deed(e, "a")));
                }
            }
            "turned" | "rose" => {}
            _ if !first => continue,
            _ => {
                if let Some(text) = sentence(f, e, true) {
                    out.push((e.t, "news", text, None));
                }
            }
        }
        seen.push(e.kind.clone());
    }
    // the worst six hours, and where most of it was
    let wide = f.per_day / 4;
    let (mut a, mut best) = (0, (0, 0, 0));
    for b in 0..deaths.len() {
        while deaths[b].t - deaths[a].t >= wide {
            a += 1;
        }
        if b + 1 - a > best.0 {
            best = (b + 1 - a, a, b);
        }
    }
    if best.0 >= 10 {
        let of = &deaths[best.1..=best.2];
        let mut at: Vec<(usize, &Town)> = towns
            .iter()
            .map(|t| {
                let near = |e: &&&Event| {
                    let xy = e.says["x"].as_f64().zip(e.says["y"].as_f64()).or_else(|| {
                        let b = deed(e, "bld").filter(|&b| b >= 0)? as usize;
                        Some((f64::from(*f.b_x.get(b)?), f64::from(*f.b_y.get(b)?)))
                    });
                    xy.is_some_and(|(x, y)| (x - t.area.x).hypot(y - t.area.y) <= t.area.r)
                };
                (of.iter().filter(near).count(), t)
            })
            .collect();
        at.sort_by_key(|x| std::cmp::Reverse(x.0));
        let place = at.first().filter(|x| 2 * x.0 >= of.len());
        let place = place.map_or(String::new(), |x| format!(", {} of them in {}", number(x.0), x.1.name));
        let yet = if on { " so far" } else { "" };
        let text = format!("The worst six hours{yet} are over. {} people died{place}.", number(of.len()));
        out.push((of[of.len() - 1].t, "worst", text, None));
    }
    // when there were most of the undead
    let (top, t, now) = most(v)?;
    // (a few less than a moment ago are no turn)
    if 10 * now < 9 * top && top >= 5 {
        let yet = if on { " so far" } else { "" };
        out.push((t, "peak", format!("The undead are at their most{yet}: {}.", number(top as usize)), None));
    }
    // whoever put the last of them down: where it is over, and all that fell in that tick are one's doing
    let fell = v.undead_fell()?;
    if let Some(end) = fell.iter().map(|x| x.1).max().filter(|_| now == 0 && !on) {
        let last = fell.iter().filter(|x| x.1 == end).count() as i64;
        let by: Vec<Event> =
            v.since(end, |k| k == "kill" || k == "put_down_turning")?.into_iter().filter(|e| e.t == end).collect();
        let who: Vec<i64> = by.iter().filter_map(|e| deed(e, "a")).collect();
        let kills: i64 = by.iter().map(|e| deed(e, "n").unwrap_or(1)).sum();
        if let Some(&a) = who.first().filter(|a| kills == last && who.iter().all(|b| b == *a)) {
            let at =
                deed(&by[0], "bld").filter(|&b| b >= 0).map_or(String::new(), |b| format!(", at {}", f.building(b)));
            out.push((end, "last_down", format!("{} puts the last of the undead down{at}.", f.person(a)), Some(a)));
        }
    }
    out.sort_by_key(|x| x.0);
    let say = |(t, kind, text, who): (i64, &str, String, Option<i64>)| {
        let c = clock(f, t);
        let (day, hour) = c.split_once(", ").unwrap_or(("", &c));
        json!({"tick": t, "day": day, "hour": hour, "kind": kind, "text": text, "who": who})
    };
    Ok(out.into_iter().map(say).collect())
}

/// How it came out, in a word, and as a headline.
pub(super) fn outcome(v: &View, fr: &Frame) -> Result<(&'static str, i64)> {
    let all = v.since(0, |k| k == "outcome" || k == "all_clear")?;
    let is = |what: &str| all.iter().find(|e| e.says["outcome"] == what).map(|e| e.t);
    if let Some(t) = is("wiped_out") {
        return Ok(("wiped_out", t));
    }
    if let Some(e) = all.iter().find(|e| e.kind == "all_clear") {
        return Ok(("recovered", e.t));
    }
    if let Some(t) = is("zombies_gone") {
        return Ok(("zombies_gone", t));
    }
    // (that nobody is left is written down at the end of the day)
    let any = fr.people.iter().any(|r| r.s & (bit::DEAD | bit::GONE) == 0);
    Ok((if any { "open" } else { "wiped_out" }, v.tick()))
}

fn days_of(f: &Facts, t: i64) -> i64 {
    (t as f64 / f.per_day as f64).round() as i64
}

fn long(f: &Facts, t: i64) -> String {
    match days_of(f, t) {
        0 => "within hours".into(),
        1 => "after a day".into(),
        n => format!("after {n} days"),
    }
}

/// Whether it may be told where and how it began: to whoever asked not to be told, only at the end.
pub(super) fn may_tell(f: &Facts, how: &str, closed: bool) -> bool {
    closed || !f.riddle || how != "open"
}

/// The answer to `{"do":"report"}`: `followed` are the people the player marked; `county` its name;
/// `closed`: the player is done, so that how it began need not be kept from them.
pub fn report(v: View, county: &str, towns: &[Town], followed: &[i64], closed: bool) -> Result<Value> {
    let f = v.facts();
    let Some(fr) = v.frame()? else { return Ok(json!({"error": "nothing was noted yet"})) };
    let line = beginning(&v)?;
    let s = spread(&v, &line)?;
    let (how, until) = outcome(&v, &fr)?;
    let tell = may_tell(f, how, closed);
    let from = line.as_ref().map_or(0, |e| e.t);

    let n = |b: u8| fr.people.iter().filter(|r| r.s & b != 0).count();
    let (lost, left) =
        (n(bit::DEAD), fr.people.iter().filter(|r| r.s & bit::GONE != 0 && r.s & bit::DEAD == 0).count());
    let living = fr.people.len() - lost - left;
    let of = fr.people.len();
    let undead = fr.undead.iter().filter(|r| r.s & (bit::DEAD | bit::GONE) == 0).count();

    // (from the moment before it began)
    let day = |t: i64| json!(clock(f, t).split(',').next().unwrap_or(""));
    let mut days = vec![json!({"tick": from, "day": day(from), "living": of, "dead": 0, "undead": 0, "gone": 0})];
    for e in v.since(0, |k| k == "day")? {
        let of = |k: &str| e.says[k].as_i64().unwrap_or(0);
        if e.t <= from {
            continue;
        }
        days.push(json!({"tick": e.t, "day": day(e.t), "living": of("living") + of("infected"), "dead": of("dead"),
                         "undead": of("zombies"), "gone": of("escaped")}));
    }
    days.push(
        json!({"tick": v.tick(), "day": day(v.tick()), "living": living, "dead": lost, "undead": undead, "gone": left}),
    );

    let h = homes(&v, &fr)?;
    let taken = h.orphans.iter().filter(|x| x.1 >= 0).count();

    // town by town: those who lived there
    let mut places = vec![];
    for t in towns {
        let near = |b: i32| {
            (f64::from(f.b_x[b as usize]) - t.area.x).hypot(f64::from(f.b_y[b as usize]) - t.area.y) <= t.area.r
        };
        let of: Vec<usize> = (0..f.people()).filter(|&p| f.home[p] >= 0 && near(f.home[p])).collect();
        if of.is_empty() {
            continue;
        }
        let died = of.iter().filter(|&&p| dead(&fr, p as i64)).count();
        let away = of.iter().filter(|&&p| gone(&fr, p as i64) && !dead(&fr, p as i64)).count();
        let now = v.standings(t.area)?;
        let there = now.last();
        // (the last word on it: it may have opened, shut again and opened once more)
        let doors = v.since(0, |k| k == "place_opens" || k == "place_set_back")?;
        let doors = doors.iter().rfind(|e| e.says["place"] == t.name.as_str());
        let since = |e: &Event| clock(f, e.t).split(',').next().unwrap_or("").to_string();
        let word = match there.map_or((0, 0), |s| (s.present, s.undead)) {
            (0, 0) => "Empty".to_string(),
            (0, _) => "Left to the undead".to_string(),
            (n, z) if z > 10 * n => "Overrun, but for a few".to_string(),
            (_, z) => match doors {
                Some(e) if e.kind == "place_opens" => format!("Open again since {}", since(e)),
                Some(e) => format!("Shut again since {}", since(e)),
                None if z == 0 => "Quiet".to_string(),
                None => "Still fought over".to_string(),
            },
        };
        places.push(json!({"name": t.name, "people": of.len(), "dead": died, "gone": away,
                           "living": of.len() - died - away, "undead": there.map_or(0, |s| s.undead), "word": word}));
    }

    // those the player followed
    let mut people = vec![];
    for &q in followed {
        let Some(st) = v.standing(q)? else { continue };
        let t = whole(v, q, false)?;
        let mut x = one(f, q);
        let up = risen(&v, q)?;
        x["how"] = json!(match () {
            _ if up.is_some() => "turned",
            _ if !st.alive => "dead",
            _ if st.gone => "gone",
            _ => "alive",
        });
        x["state"] = json!(plain(&state(&t)?));
        let m = &f.members[f.hh[q as usize] as usize];
        x["family"] = json!({"n": m.len(), "dead": m.iter().filter(|&&p| dead(&fr, p)).count(), "name": family_name(f, f.hh[q as usize])});
        // (how it reached them, back to where it began)
        if tell && !st.alive && s.from.contains_key(&q) {
            let back = s.back(q);
            x["chain"] = back.iter().map(|&p| json!({"id": p, "name": f.person(p)})).collect();
            // (or only as far back as the record goes)
            x["first"] = json!(back.last().is_some_and(|p| s.from[p].0 == From::First));
            x["reached"] = json!(s.after.get(&q).copied().unwrap_or(0));
        }
        people.push(x);
    }

    let mut all: Vec<Value> = vec![];
    let mut head = |kind: &str, head: String, text: String, who: Vec<i64>| {
        let with = |p: i64| {
            let mut x = one(f, p);
            x["dead"] = json!(dead(&fr, p));
            x
        };
        let who: Vec<Value> = who.into_iter().map(with).collect();
        all.push(json!({"kind": kind, "head": head, "text": text, "people": who}));
    };
    let mut counts = format!("{} of {} {} dead", number(lost), number(of), if lost == 1 { "is" } else { "are" });
    if left > 0 {
        counts += &format!(", {} got out", number(left));
    }
    counts.push('.');
    let after = long(f, (until - from).max(0));
    match how {
        "wiped_out" => {
            head(how, format!("Nobody is left in {county}"), format!("It was over {after}. {counts}"), vec![])
        }
        "recovered" => head(
            how,
            format!("{county} came through"),
            format!("The state called it contained {after}. {counts}"),
            vec![],
        ),
        "zombies_gone" => {
            head(how, format!("It died out {after}"), format!("The last of the undead was put down. {counts}"), vec![])
        }
        _ => head(how, format!("{} still live in {county}", number(living)), counts, vec![]),
    }
    if tell {
        let top =
            s.after.iter().filter(|x| s.from.get(x.0).is_some_and(|y| y.0 == From::First)).max_by_key(|x| (*x.1, -x.0));
        let reached: usize = s.from.len();
        if let Some((p, n)) = top.filter(|x| *x.1 >= 5) {
            let hands = s.depth.iter().filter(|x| s.back(*x.0).last() == Some(p)).map(|x| *x.1).max().unwrap_or(0);
            let text = format!(
                "Of the {} who caught it, {} trace back to them, the farthest {hands} steps away.",
                number(reached),
                number(*n)
            );
            head("spread", format!("From {} to {} others", f.person(*p), number(*n)), text, vec![*p]);
        }
    }
    let firsts: Vec<i64> = s.from.iter().filter(|x| x.1 .0 == From::First).map(|x| *x.0).collect();
    if let ([p], true) = (&firsts[..], tell && s.from.len() == 1 && how != "open") {
        head("spread", format!("It ended with {}", f.person(*p)), "Nobody else ever had it.".into(), vec![*p]);
    }
    // a large household that came through whole where most did not; or the one that lost most
    let share = lost as f64 / of.max(1) as f64;
    let largest = h.whole.iter().map(|&k| (f.members[k].len(), std::cmp::Reverse(k))).max();
    if let Some((n, std::cmp::Reverse(k))) = largest.filter(|x| x.0 >= 4 && share > 0.2) {
        let more = h.whole.len();
        let text = format!(
            "All {n} of them are alive. {} household{} of two or more lost nobody.",
            number(more),
            if more == 1 { "" } else { "s" }
        );
        head("whole", format!("{} are all alive", family_name(f, k as i32)), text, f.members[k].clone());
    }
    if let Some(&(k, n)) = h.broken.iter().max_by_key(|x| (x.1, std::cmp::Reverse(x.0))).filter(|x| x.1 >= 2) {
        let left: Vec<i64> = f.members[k].iter().copied().filter(|&p| !dead(&fr, p)).collect();
        let head_ = format!("{} lost {n} of {}", family_name(f, k as i32), f.members[k].len());
        let text = match &left[..] {
            [p] => format!("{} is the only one left.", f.person(*p)),
            _ => format!("{} are left.", left.len()),
        };
        head("lost", head_, text, left);
    }
    if h.orphans.len() >= 2 {
        let n = h.orphans.len();
        let text = match (taken, n - taken) {
            (0, _) => "Nobody has taken them in for good.".to_string(),
            (t, 0) => format!("All {t} have a new home."),
            (t, r) => format!("{t} have a new home. {r} still have nobody."),
        };
        head(
            "orphans",
            format!("{n} children have no grown-up of their own left"),
            text,
            h.orphans.iter().take(8).map(|x| x.0).collect(),
        );
    }

    let mut generations: Vec<usize> = vec![];
    for d in s.depth.values() {
        if generations.len() <= *d {
            generations.resize(d + 1, 0);
        }
        generations[*d] += 1;
    }
    let longest =
        s.depth.iter().max_by_key(|x| (*x.1, std::cmp::Reverse(*x.0))).map(|x| s.back(*x.0)).unwrap_or_default();
    // (told as the way of an infection is, whoever knows of it: that is what a report is for)
    let longest: Vec<Value> = match longest.first().filter(|_| tell) {
        Some(&p) => {
            let way = super::trace(v, p, true)?;
            way["back"].as_array().into_iter().flatten().rev().cloned().collect()
        }
        None => vec![],
    };
    let mut out = json!({
        "kind": "report", "tick": v.tick(), "clock": clock(f, v.tick()), "outcome": how, "until": until, "lasted": after,
        "headlines": all, "county": {"name": county, "people": of, "living": living, "dead": lost, "gone": left, "undead": undead},
        "days": days, "towns": places, "people": people,
        "homes": {"whole": h.whole.len(), "broken": h.broken.len(), "none": h.none, "bereaved": h.bereaved,
                  "orphans": h.orphans.iter().map(|&(k, by)| {
                      let mut x = one(f, k);
                      x["with"] = if by >= 0 { one(f, by) } else { Value::Null };
                      x
                  }).collect::<Vec<_>>()},
        "turns": turns(&v, towns, !tell, how == "open")?,
        "told": tell,
    });
    if tell {
        out["spread"] = json!({"had_it": s.from.len(), "generations": generations, "longest": longest});
        if let Some(e) = &line {
            out["began"] = began(&v, e, &s, &fr)?;
        }
    }
    Ok(out)
}
