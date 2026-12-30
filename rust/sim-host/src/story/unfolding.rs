//! What is going on right now, and has not come to an end: who is hurt and knows it, who holds a door, who is out
//! looking for whom, which child is on its own, who has just been found. For a camera that looks for a story, and for
//! whoever wants to choose one.
//!
//! It reads the record up to the view's tick and nothing after it, so that nobody is picked for what will become of
//! them. What nobody knows yet (a bite that was not noticed) is not said here either. Those who may come through, and
//! those who have, are told of as much as those in danger: each kind has only so many places.

use super::*;
use sim_core::history::record::state as s;
use sim_core::history::record::Row as Spot;

/// So many ticks back what somebody has set out for is still looked at.
const LATELY: i64 = 48;
/// What was good news an hour ago is news.
const JUST: i64 = HOUR;
/// Of one kind so many are told of.
const EACH: usize = 2;
/// The most there are at a time.
const ALL: usize = 12;

/// Something that is going on: what, how much there is to it, with whom, about whom else, since when.
struct Going {
    kind: &'static str,
    much: i64,
    who: i64,
    of: Vec<i64>,
    since: i64,
    line: Option<Event>,
}

/// How it stands with somebody in such a story: they are in danger, they may come through it, they have.
fn tone(kind: &str) -> &'static str {
    match kind {
        "inside" | "door" | "ill" => "danger",
        "found" | "clean" | "out" | "saved" => "good",
        _ => "open",
    }
}

fn worth(kind: &str) -> i64 {
    match kind {
        "door" | "inside" => 80,
        "ill" | "left" => 70,
        "found" | "saved" => 66,
        "search" | "alone" => 62,
        "clean" => 60,
        "leaving" | "supplies" => 50,
        "out" => 45,
        _ => 0,
    }
}

/// The answer to `{"do":"unfolding"}`: what is going on at this moment, of each kind a few ([`mixed`]).
pub fn unfolding(v: View) -> Result<Value> {
    let f = v.facts();
    let now = v.tick();
    let Some(fr) = v.frame()? else { return Ok(json!({"kind": "unfolding", "tick": now, "all": []})) };
    let is = |p: i64, bit: u8| fr.people[p as usize].s & bit != 0;
    let live = |p: i64| p >= 0 && !is(p, s::DEAD | s::GONE);
    let at = |p: i64| fr.people[p as usize].at;
    let with = |a: i64, b: i64| beside(&fr.people[a as usize], &fr.people[b as usize]);
    let home = |p: i64| f.members[f.hh[p as usize] as usize].as_slice();
    let kid = |p: i64| f.age[p as usize] < 13;
    let kids = |of: &[i64]| of.iter().filter(|&&p| kid(p)).count() as i64;
    let theirs = |p: i64| -> Vec<i64> { home(p).iter().copied().filter(|&q| q != p && live(q)).collect() };
    let near = |p: i64| -> Vec<i64> { theirs(p).into_iter().filter(|&q| with(p, q)).collect() };
    let far = |p: i64| -> Vec<i64> { theirs(p).into_iter().filter(|&q| !with(p, q)).collect() };
    // (one goes to look for one's own, not for whoever else lives there)
    let missing = |p: i64| -> Vec<i64> {
        let own: Vec<i64> = f.close_to(p).into_iter().filter(|x| x.1 != "household").map(|x| x.0).collect();
        far(p).into_iter().filter(|q| own.contains(q)).collect()
    };
    let mut all: Vec<Going> = vec![];
    let mut add = |kind: &'static str, more: i64, who: i64, of: Vec<i64>, since: i64, line: Option<Event>| {
        all.push(Going { kind, much: worth(kind) + more.min(9), who, of, since, line });
    };

    // the undead are in one building with them
    let mut inside: BTreeMap<i32, i64> = BTreeMap::new();
    for z in fr.undead.iter().filter(|z| z.at >= 0 && z.s & (s::DEAD | s::GONE) == 0) {
        *inside.entry(z.at).or_default() += 1;
    }
    // where there is somebody who could look after a child
    let grown: HashSet<(i32, i16, i16)> = (0..f.people() as i64)
        .filter(|&p| f.age[p as usize] >= 16 && live(p))
        .map(|p| cell(&fr.people[p as usize]))
        .collect();
    let looked_after = |p: i64| {
        let (at, x, y) = cell(&fr.people[p as usize]);
        let by = if at >= 0 { 0 } else { NEAR };
        (-by..=by).any(|dx| (-by..=by).any(|dy| grown.contains(&(at, x + dx, y + dy))))
    };
    let mut there: BTreeMap<i32, Vec<i64>> = BTreeMap::new();
    for p in (0..f.people() as i64).filter(|&p| live(p)) {
        if inside.contains_key(&at(p)) {
            there.entry(at(p)).or_default().push(p);
        }
        // a child on its own that knows, while somebody of theirs is alive elsewhere
        let anxious = kid(p) && is(p, s::AWARE) && !is(p, s::ROUND | s::RECOVERED) && f.work[p as usize] != at(p);
        if anxious && !far(p).is_empty() && !looked_after(p) {
            add("alone", 13 - i64::from(f.age[p as usize]), p, far(p), now, None);
        }
        if is(p, s::KNOWS_BITTEN) {
            let of = near(p);
            add("ill", of.len() as i64 + 2 * kids(&of), p, of, now, None);
        }
    }
    for of in there.into_values() {
        let first = of.iter().copied().max_by_key(|&p| (near(p).len(), f.age[p as usize] >= 18, -p)).expect("some");
        let rest = of.iter().copied().filter(|&p| p != first).collect::<Vec<_>>();
        // (a few with one of them in the house is a story; a full shelter is the county's)
        add("inside", 6 - (rest.len() as i64) / 4 + kids(&rest).min(3), first, rest, now, None);
    }

    // what somebody has begun, as far as it is not over
    let kinds = [
        "decide",
        "fetch_child",
        "found_child",
        "left_behind",
        "kin_stayed",
        "waited_for",
        "held_door",
        "held_door_end",
        "scratch_clean",
        "discharged",
        "errand",
        "errand_end",
        "escaped",
        "pulled_off",
    ];
    let lines = v.since((now - LATELY).max(0), |k| kinds.contains(&k))?;
    let mut last: HashMap<i64, &Event> = HashMap::new();
    let mut doors: BTreeMap<i64, &Event> = BTreeMap::new();
    let mut errands: BTreeMap<(i64, i64), &Event> = BTreeMap::new();
    for e in &lines {
        let Some(a) = deed(e, "a") else { continue };
        let id = deed(e, "id").unwrap_or(-1);
        match e.kind.as_str() {
            // (to run or to hide on the way is no other plan)
            "decide" if !matches!(pick(e), "flee" | "hide" | "freeze" | "stay" | "fight" | "fortify" | "follow") => {
                last.insert(a, e);
            }
            "held_door" => drop(doors.insert(a, e)),
            "held_door_end" => drop(doors.remove(&a)),
            "errand" => drop(errands.insert((a, id), e)),
            "errand_end" => drop(errands.remove(&(a, id))),
            _ => {}
        }
    }
    for (&a, e) in doors.iter().filter(|x| live(*x.0) && deed(x.1, "bld") == Some(at(*x.0).into())) {
        let of: Vec<i64> = list(e, "people").into_iter().filter(|&q| live(q)).collect();
        add("door", of.len() as i64 + kids(&of), a, of, e.t, Some((*e).clone()));
    }
    for (&(a, _), e) in errands.iter().filter(|x| live(x.0 .0) && at(x.0 .0) < 0) {
        // (what one is out for to barter, or to look around, is no need of theirs)
        let need = matches!(e.says["what"].as_str(), Some("food" | "water" | "meds"));
        let there = deed(e, "patient").is_none_or(live);
        if need && there && e.says["days_left"].as_f64().is_some_and(|d| d < 2.0) {
            // (those it is for as the record has them, medicine for one of them, as far as they are where it began)
            let (from, whom) = (deed(e, "bld"), deed(e, "patient").map_or_else(|| list(e, "people"), |q| vec![q]));
            let waits = |q: &i64| *q != a && live(*q) && at(*q) >= 0 && from == Some(at(*q).into());
            let of: Vec<i64> = whom.into_iter().filter(waits).collect();
            add("supplies", of.len() as i64 + kids(&of), a, of, e.t, Some((*e).clone()));
        }
    }
    for e in &lines {
        let (Some(a), b) = (deed(e, "a").filter(|&a| live(a)), deed(e, "b").filter(|&b| live(b))) else { continue };
        let just = now - e.t <= JUST;
        match (e.kind.as_str(), b) {
            ("fetch_child", _) => {
                let Some(c) = deed(e, "child").filter(|&c| live(c) && !with(a, c) && is(a, s::AWARE)) else { continue };
                add("search", 9, a, vec![c], e.t, Some(e.clone()));
            }
            ("found_child", Some(b)) if just && with(a, b) => add("found", 9, a, vec![b], e.t, Some(e.clone())),
            ("left_behind" | "kin_stayed" | "waited_for", Some(b)) if just && at(b) < 0 => {
                let own = kid(b) || f.hh[a as usize] == f.hh[b as usize];
                let who = if e.kind == "left_behind" { b } else { a };
                let of = if e.kind == "left_behind" { vec![a] } else { vec![b] };
                add("left", if own { 9 } else { 1 }, who, of, e.t, Some(e.clone()));
            }
            ("scratch_clean" | "discharged", _) => {
                add("clean", near(a).len() as i64, a, near(a), e.t, Some(e.clone()));
            }
            ("escaped", _) if just => {
                let of: Vec<i64> = home(a).iter().copied().filter(|&q| q != a && !live(q) && !is(q, s::DEAD)).collect();
                add("out", of.len() as i64, a, of, e.t, Some(e.clone()));
            }
            ("pulled_off", Some(b)) if now - e.t <= SHORT => {
                let own = f.hh[a as usize] == f.hh[b as usize];
                add("saved", if own { 9 } else { 2 }, a, vec![b], e.t, Some(e.clone()));
            }
            _ => {}
        }
    }
    let mut plans: Vec<(&i64, &&Event)> = last.iter().filter(|x| live(*x.0)).collect();
    plans.sort_by_key(|x| (-x.1.t, *x.0));
    let mut asked = 0;
    for (&a, e) in plans {
        match pick(e) {
            "reunite" if at(a) < 0 && !missing(a).is_empty() => {
                let of = missing(a);
                add("search", 1 + 3 * kids(&of), a, of, e.t, Some((*e).clone()));
            }
            // (they had set out for somebody, and have them)
            "reunite" if !near(a).is_empty() && asked < 24 => {
                asked += 1;
                for m in near(a) {
                    let of = v.together(a, m, (now - 10 * LATELY).max(0))?;
                    let [.., before, this] = of.as_slice() else { continue };
                    let gap = before.1.map_or(0, |to| this.0 - to);
                    if this.1.is_none() && now - this.0 <= JUST && gap >= HOUR {
                        add("found", 2 + 3 * kids(&[a, m]), a, vec![m], this.0, None);
                        break;
                    }
                }
            }
            "evacuate" if at(a) < 0 && now - e.t <= LATELY => {
                let of = near(a);
                add("leaving", of.len() as i64 + kids(&of), a, of, e.t, Some((*e).clone()));
            }
            _ => {}
        }
    }

    // the most pressing first, the newest of what weighs the same; of a household once, of each kind a few
    all.sort_by_key(|x| (-x.much, -x.since, x.who));
    let mut houses: HashSet<i32> = HashSet::new();
    let mut each: BTreeMap<&str, usize> = BTreeMap::new();
    let mut out: Vec<Value> = vec![];
    for x in &all {
        let n = each.entry(x.kind).or_default();
        if *n >= EACH || out.len() >= ALL || houses.contains(&f.hh[x.who as usize]) {
            continue;
        }
        let Some((since, text, more)) = told(v, x, inside.get(&at(x.who)).copied().unwrap_or(0))? else { continue };
        *n += 1;
        houses.insert(f.hh[x.who as usize]);
        // (the name stands above it: here only what they are called, unless that is somebody else's name too)
        let full = f.person(x.who);
        let called = full.split(' ').next().unwrap_or(&full).to_string();
        let short = text.replace(&format!("{full} ({})", f.age[x.who as usize]), &called).replace(&full, &called);
        let text = if short.matches(&called).count() == 1 { short } else { text };
        let c = clock(f, since);
        let place = v.standing(x.who)?.map(|s| spot(f, s.place));
        out.push(json!({"id": x.who, "with": x.of.iter().take(CAST).collect::<Vec<_>>(), "kind": x.kind,
                        "tone": tone(x.kind), "looks": looks(f, x.who), "name": f.person(x.who),
                        "age": f.age[x.who as usize], "text": plain(&text), "more": plain(&more), "since": since,
                        "clock": c, "much": x.much, "at": place}));
    }
    Ok(json!({"kind": "unfolding", "tick": now, "all": mixed(out)}))
}

/// By turns those in danger, those of whom one does not know yet, and those who have come through, each in their order:
/// the first few are never only the worst.
fn mixed(all: Vec<Value>) -> Vec<Value> {
    let tones: Vec<Value> = all.iter().fold(vec![], |mut out, x| {
        if !out.contains(&x["tone"]) {
            out.push(x["tone"].clone());
        }
        out
    });
    let mut by: Vec<_> =
        tones.iter().map(|t| all.iter().filter(|x| x["tone"] == *t).cloned().collect::<Vec<_>>().into_iter()).collect();
    let mut out = vec![];
    while out.len() < all.len() {
        out.extend(by.iter_mut().filter_map(Iterator::next));
    }
    out
}

/// Outdoors so many cells are still together.
const NEAR: i16 = 3;

fn beside(a: &Spot, b: &Spot) -> bool {
    a.at == b.at && (a.at >= 0 || (a.x - b.x).abs() <= NEAR && (a.y - b.y).abs() <= NEAR)
}

fn cell(a: &Spot) -> (i32, i16, i16) {
    if a.at >= 0 {
        (a.at, 0, 0)
    } else {
        (a.at, a.x, a.y)
    }
}

/// "bitten 2 hours ago, and knows it. The fever has come", of who carries `wound`, and whether it has. (That they know is
/// said of somebody old enough to.)
pub(super) fn ill(v: View, p: i64, wound: &Event, knows: bool) -> Result<(String, bool)> {
    let f = v.facts();
    let how = if by_nails(wound) { "scratched" } else { "bitten" };
    let fever = v.about(What::Person, p, wound.t)?.iter().any(|e| e.kind == "fever" && deed(e, "a") == Some(p));
    let text = format!(
        "{how} {} ago{}{}",
        lasting(f, (v.tick() - wound.t).max(1)),
        if knows && f.age[p as usize] >= 6 { knows_of(how) } else { "" },
        if fever { ". The fever has come" } else { "" }
    );
    Ok((text, fever))
}

/// In words: since when, what, and what else one would want to know. None: there is no more to it than a sign.
fn told(v: View, x: &Going, undead: i64) -> Result<Option<(i64, String, String)>> {
    let f = v.facts();
    let t = Teller {
        lanes: std::iter::once(x.who).chain(x.of.iter().copied()).take(LANES).collect(),
        ..Teller::silent(v, x.who)
    };
    let a = t.name(x.who);
    let some = |of: &[i64]| if of.len() > 4 { t.company(of) } else { t.names(of) };
    let is = if x.of.len() == 1 { "is" } else { "are" };
    let aged = |q: i64| match f.age[q as usize] {
        0 => format!("{}, a baby", t.name(q)),
        n => format!("{}, {n}", t.name(q)),
    };
    let mut since = x.since;
    let (text, more) = match x.kind {
        "ill" => {
            let Some(wound) = carried(&v, x.who, v.tick())? else { return Ok(None) };
            // (one that has turned out to be clean is over)
            let clean =
                |e: &Event| matches!(e.kind.as_str(), "scratch_clean" | "bite_clean") && deed(e, "a") == Some(x.who);
            if v.about(What::Person, x.who, wound.t)?.iter().any(clean) {
                return Ok(None);
            }
            since = wound.t;
            let text = format!("{a} was {}", ill(v, x.who, &wound, true)?.0);
            let more = if x.of.is_empty() {
                format!("None of {} own is there", t.hers(x.who))
            } else {
                format!("{} {is} there", some(&x.of))
            };
            (text, more)
        }
        "inside" => {
            let place = v.standing(x.who)?.map(|s| t.place(s.place)).unwrap_or_default();
            let n = upper(count(undead, "of the undead", "of the undead"));
            let all: Vec<i64> = std::iter::once(x.who).chain(x.of.iter().copied()).collect();
            let who = match x.of.len() {
                0..=3 => t.names(&all),
                n => format!("{a} and {}", count(n as i64, "other", "others")),
            };
            (format!("{n} {} in there with {who}", if undead == 1 { "is" } else { "are" }), upper(place))
        }
        "alone" => {
            let place = v.standing(x.who)?.map(|s| t.place(s.place)).unwrap_or_default();
            (format!("{a} is alone {place}"), format!("{} {is} somewhere else", some(&x.of)))
        }
        "door" => (
            format!("{a} holds the door shut against the undead"),
            if x.of.is_empty() { String::new() } else { format!("Behind {}: {}", t.her(x.who), some(&x.of)) },
        ),
        "left" => {
            let e = x.line.as_ref().expect("one that rests on a line");
            let b = x.of[0];
            match e.kind.as_str() {
                "left_behind" => {
                    (format!("{a} was left behind on the way: too slow"), format!("{} went on", t.name(b)))
                }
                "kin_stayed" => (format!("{a} stayed behind with {}, who can't keep up", aged(b)), String::new()),
                _ => (format!("{a} waits for {}, who can't keep up", aged(b)), String::new()),
            }
        }
        "search" => {
            (format!("{a} is out to find {}", if x.of.len() == 1 { aged(x.of[0]) } else { some(&x.of) }), String::new())
        }
        "found" => (format!("{a} has found {}", aged(x.of[0])), String::new()),
        "saved" => {
            let e = x.line.as_ref().expect("one that rests on a line");
            (t.line(e).unwrap_or_default(), "Both are alive".into())
        }
        "clean" => {
            let e = x.line.as_ref().expect("one that rests on a line");
            (
                sentence_of(v, e, false).unwrap_or_default().trim_end_matches('.').to_string(),
                if x.of.is_empty() { String::new() } else { format!("{} {is} there", some(&x.of)) },
            )
        }
        "supplies" => {
            let e = x.line.as_ref().expect("one that rests on a line");
            let wait = if x.of.len() == 1 { "waits" } else { "wait" };
            let what = match e.says["what"].as_str().unwrap_or_default() {
                "meds" => "medicine",
                what => what,
            };
            match deed(e, "patient") {
                Some(q) => (format!("{a} is out for medicine for {}, who has hardly any left", aged(q)), String::new()),
                None => (
                    format!("{a} is out for {what}: there is hardly any left"),
                    if x.of.is_empty() {
                        String::new()
                    } else {
                        format!("{} {wait} for {}", some(&x.of), t.her(x.who))
                    },
                ),
            }
        }
        "leaving" => (
            format!("{a} is on the way out of the county"),
            if x.of.is_empty() { String::new() } else { format!("With {}", some(&x.of)) },
        ),
        "out" => (
            format!("{a} got out of the county"),
            if x.of.is_empty() { String::new() } else { format!("{} {is} out too", some(&x.of)) },
        ),
        _ => return Ok(None),
    };
    Ok(Some((since, text, more)).filter(|x| !x.1.is_empty()))
}
