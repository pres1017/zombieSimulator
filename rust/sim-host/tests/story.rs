//! What is told of people (`story`): nothing but what the record has, nothing of what is to come,
//! nothing they don't know of themselves, and everything once.

use std::collections::{BTreeSet, HashMap};

use serde_json::{json, Value};
use sim_core::history::record::state;
use sim_core::history::view::{Event, Place};
use sim_core::history::{History, View, What};
use sim_core::save::Store;
use sim_core::tick::decide::{A_FREEZE, A_STAY};
use sim_host::story::{self, Beat, Kept, Of, Rest};
use sim_host::{Host, Phase, Setup};

mod common;
use common::{begin_with, digest, wait, Dir, TICKS};

const HALF: i64 = 230;
const END: i64 = 420;

fn to(h: &mut Host, t: i64) {
    h.until(t);
    wait(h, |h| h.status().tick >= t && h.status().phase == Phase::Paused);
}

/// A run in which much happens in a day and a half, and its past up to the middle and to the end. (A scratch can carry
/// it there, so that some have it and do not know.)
fn past(name: &str) -> (Dir, History, History) {
    let d = Dir::new(name);
    let mut h = begin_with(&d, "run", "configs/small.yaml", &["run.seed=5", "infection.scratch_carries=0.25"]);
    for t in [HALF, END] {
        to(&mut h, t);
        let n = h.save(Some(format!("at {t}")));
        wait(&h, |h| h.saves().iter().any(|s| s.0 == n && s.1.is_ok()));
    }
    drop(h);
    let store = Store::open_read_only(&d.0.join("run")).unwrap();
    let all: Vec<_> = store.list().unwrap().into_iter().filter_map(|c| c.1.ok()).collect();
    let at = |t: i64| store.history(all.iter().find(|c| c.tick == t).expect("a save then")).unwrap();
    let (half, end) = (at(HALF), at(END));
    (d, half, end)
}

/// What a line says, and of which kind it is.
fn with_kind(e: Event) -> Value {
    let mut says = e.says;
    (says["k"], says["t"]) = (json!(e.kind), json!(e.t));
    says
}

/// Those to whom something happened, and some to whom nothing did.
fn some(v: &View, n: usize) -> Vec<i64> {
    let f = v.facts();
    let fr = v.frame().unwrap().unwrap();
    let hit = |p: i64| {
        f.members[f.hh[p as usize] as usize]
            .iter()
            .any(|&m| fr.people[m as usize].s & (state::DEAD | state::INFECTED) != 0)
    };
    let all: Vec<i64> = (0..f.people() as i64).collect();
    let (a, b): (Vec<i64>, Vec<i64>) = all.into_iter().partition(|&p| hit(p));
    let every = |of: &[i64], n: usize| of.iter().copied().step_by((of.len() / n).max(1)).take(n).collect::<Vec<_>>();
    assert!(a.len() > 20, "{} people have something to tell", a.len());
    [every(&a, n), every(&b, n / 3)].concat()
}

fn words(b: &Beat) -> String {
    let said = format!("{} {} {}", b.head, b.why.join(" "), b.know);
    for wrong in ["They leaves", "They goes", "They runs", "They sets"] {
        assert!(!said.contains(wrong), "{said}");
    }
    said
}

#[test]
fn stories_say_only_what_the_record_has() {
    let (_d, half, end) = past("story");
    let v = end.at(END);
    let f = v.facts();
    let who = some(&v, 150);
    // (all that names anyone, by its number)
    let all: Vec<(What, i64)> = (0..f.people() as i64).map(|p| (What::Person, p)).collect();
    let county = v.since(0, |k| k == "alert").unwrap();
    let log: HashMap<u64, Value> =
        v.about_any(&all, 0).unwrap().into_iter().chain(county).map(|e| (e.n, with_kind(e))).collect();
    let mut told = 0;
    let mut wrong: Vec<String> = vec![];
    let mut kinds: HashMap<&str, usize> = HashMap::new();
    for &p in &who {
        let all = story::beats(v, p, false).unwrap();
        assert!(all.iter().is_sorted_by_key(|b| b.t), "{p}");
        let close: BTreeSet<i64> = f.close_to(p).into_iter().map(|k| k.0).chain([p]).collect();
        let mut deaths: BTreeSet<i64> = BTreeSet::new();
        for b in &all {
            told += 1;
            *kinds.entry(b.kind).or_default() += 1;
            let text = words(b);
            // (nobody hears of it from one who has it from them)
            for r in b.rests.iter().filter(|_| b.kind == "aware") {
                if let Rest::Line(n) = *r {
                    assert!(log[&n]["from"] != p, "{p}: {b:?} {}", log[&n]);
                }
            }
            // it rests on something, and that is there
            if b.rests.is_empty() && !matches!(b.kind, "before" | "day") {
                wrong.push(format!("{p}: nothing holds {b:?}"));
            }
            for r in &b.rests {
                let is = match *r {
                    Rest::Line(n) => log.contains_key(&n),
                    Rest::Move(..) => story::moved(&v, r),
                    Rest::Fell(z, t) => v.undead_end(z).unwrap() == Some(t),
                    Rest::In(q, a, z) => {
                        let of = v.path(q, 0).unwrap();
                        let (here, ends) = (of.iter().rfind(|s| s.from <= a).unwrap(), z <= v.tick() && z - a >= 288);
                        ends && matches!(here.place, Place::Building(_)) && here.to.is_none_or(|t| t >= z)
                    }
                    Rest::News(who, t, d) => {
                        v.news_of(d).unwrap().iter().any(|l| (i64::from(l.who), i64::from(l.t)) == (who, t))
                    }
                };
                if b.t > END || !is {
                    wrong.push(format!("{p}: {r:?} is not there, of {b:?}"));
                }
                if let Rest::News(_, _, d) = r {
                    assert!(!matches!(b.kind, "loss" | "news") || deaths.insert(*d), "{p} is told of {d} twice");
                }
            }
            // it is about people: whoever is named is close to them or in what it rests on
            let mut there = close.clone();
            for r in &b.rests {
                match *r {
                    Rest::Line(n) => {
                        there.extend(people_in(&log[&n]));
                    }
                    Rest::Fell(..) | Rest::In(..) => {}
                    Rest::Move(q, _) => {
                        there.insert(q);
                    }
                    Rest::News(a, _, d) => {
                        there.extend([a, d]);
                        there.extend(v.news_of(d).unwrap().iter().map(|l| i64::from(l.by)));
                        there.extend(f.close_to(d).into_iter().map(|k| k.0));
                    }
                }
            }
            for q in story::named(&text) {
                if !there.contains(&q) {
                    wrong.push(format!("{p}: {} is in {text:?} and not in {:?}", f.person(q), b.rests));
                }
            }
            let bad = |x: &str| x.contains("  ") || x.contains(" .") || x.trim() != x;
            assert!(!bad(&b.head) && !bad(&b.know) && !b.why.iter().any(|w| bad(w)), "{b:?}");
        }
        // the same thing over and over is told once
        for w in all.windows(2) {
            let same = w[0].kind == w[1].kind && w[0].head == w[1].head && w[1].t - w[0].until < 36;
            if same {
                wrong.push(format!("{p}: {:?} then {:?}", w[0], w[1]));
            }
        }
    }
    assert!(wrong.is_empty(), "{} of {told} are wrong:\n{}", wrong.len(), wrong[..wrong.len().min(12)].join("\n"));
    assert!(told > 500 && kinds.len() > 10, "{told} {kinds:?}");
    // a story up to the middle is the one there was then: nothing in it is from later
    let (then, now) = (half.at(HALF), v.then(HALF));
    for &p in &who {
        assert_eq!(story::story(then, p, false).unwrap(), story::story(now, p, false).unwrap(), "{p}");
        let of = Of::Family(p);
        assert_eq!(story::lines(then, &of, false).unwrap(), story::lines(now, &of, false).unwrap(), "{p}");
    }
    assert_eq!(story::discover(then, None).unwrap(), story::discover(now, None).unwrap());

    they_came_where_it_says(&v, &who);
    what_unfolds_is_of_now(then, now);
    deaths_keep_their_cause(&v);
    fevers_tell_who_sat_there(&v);
    wounds_keep_their_time(&v);
    the_risen_part_nobody(&v);
    cards_of_then_are_those_of_a_save_then(&_d);
    a_bite_nobody_knows_of(&v);
    lines_are_whole(&v, &who);
    a_line_is_told_once(&v, &who, &log);
    a_rescue_is_in_the_story_of_both(&v, &log);
    fright_is_no_waiting(&v, &log);
    ways_of_an_infection(&v, &log);
    crowds(&v);
    everybody_around(&v, &who);
    what_is_new(&v, &who);
    who_gets_up(&v);
}

/// Every number in the places of a line where people are.
fn people_in(says: &Value) -> Vec<i64> {
    fn all(v: &Value, out: &mut Vec<i64>) {
        match v {
            Value::Array(a) => a.iter().for_each(|x| all(x, out)),
            Value::Object(o) => o.values().for_each(|x| all(x, out)),
            _ => out.extend(v.as_i64()),
        }
    }
    let mut out = vec![];
    all(says, &mut out);
    out
}

fn a_bite_nobody_knows_of(v: &View) {
    let secret = |s: u8| s & state::INFECTED != 0 && s & (state::KNOWS_BITTEN | state::DEAD | state::GONE) == 0;
    // (as of the last hour in which somebody has one)
    let then = (0..HALF).step_by(3).find_map(|back| {
        let v = v.then(v.tick() - back);
        let fr = v.frame().unwrap().unwrap();
        let of: Vec<i64> = (0..fr.people.len() as i64).filter(|&p| secret(fr.people[p as usize].s)).collect();
        (!of.is_empty()).then_some((v, of))
    });
    let (v, of) = then.expect("nobody has a bite they don't know of");
    let v = &v;
    for p in of {
        let s = story::story(*v, p, false).unwrap();
        assert!(!s["state"].as_str().unwrap().contains("itten") && s["ill"] == false, "{s}");
        assert_eq!(s["people"][0]["how"], "well", "{s}");
        for b in s["beats"].as_array().unwrap() {
            // (a scratch they know of, but not whether it took)
            let scratch = b["head"].as_str().unwrap().contains(" scratched ") && b["trace"].is_null();
            assert!(!matches!(b["kind"].as_str().unwrap(), "bitten" | "bite") || scratch, "{b}");
        }
        for m in v.facts().close_to(p) {
            let s = story::story(*v, m.0, false).unwrap().to_string();
            assert!(!s.contains(&format!("\"trace\":{p},")), "{s}");
        }
        assert!(story::trace(*v, p, false).unwrap()["back"].as_array().unwrap().is_empty());
        let l = story::lines(*v, &Of::These(vec![p]), false).unwrap();
        assert!(
            l["rows"]
                .as_array()
                .unwrap()
                .iter()
                .all(|r| r["kind"] != "bitten" || r["head"].as_str().unwrap().contains(" scratched ")),
            "{l}"
        );
        // (and whoever asks for everything is told)
        assert!(story::story(*v, p, true).unwrap()["state"].as_str().unwrap().contains("does not know"));
    }
}

/// Whoever is killed by the undead died of that, also when they had been bitten before and get up
/// later: in their own story and in that of those who are close to them.
fn deaths_keep_their_cause(v: &View) {
    let (mut killed, mut turned, mut ready) = (0, 0, 0);
    for p in 0..v.facts().people() as i64 {
        if v.standing(p).unwrap().is_none_or(|s| s.alive) {
            continue;
        }
        let own = v.about(What::Person, p, 0).unwrap();
        let Some(died) = own.iter().find(|e| e.kind == "death" && e.says["a"] == p) else { continue };
        let up = own.iter().find(|e| matches!(e.kind.as_str(), "turned" | "rose") && e.says["a"] == p);
        let bitten = own.iter().any(|e| e.kind == "bitten" && e.says["a"] == p && e.t <= died.t);
        let cause = died.says["cause"].as_str().unwrap();
        let near = v.facts().close_to(p).into_iter().map(|k| k.0);
        for q in near.chain([p]) {
            let of = |v: View| {
                let all = story::beats(v, q, false).unwrap();
                all.into_iter().find(|b| matches!(b.kind, "death" | "loss") && b.rests.contains(&Rest::Line(died.n)))
            };
            let Some(b) = of(*v) else { continue };
            let first = story::plain(&b.why[0]);
            // (somebody was ready for it: nobody saw them get up)
            if up.is_some_and(|u| u.says["put_down_by"].as_i64().is_some_and(|w| w >= 0)) {
                ready += 1;
                let of = b.why.iter().map(|w| story::plain(w)).collect::<Vec<_>>().join(" ");
                assert!(of.contains("does not get back up: ") && !of.contains("gets back up"), "{of}");
                assert!(!sim_host::tell::sentence(v.facts(), up.unwrap(), false).unwrap().contains("back up"));
            }
            if cause == "turned" {
                turned += usize::from(bitten);
                assert_eq!(first.starts_with("Of the "), bitten || first.contains("scratch"), "{b:?}");
                continue;
            }
            assert_eq!(first.to_lowercase(), cause, "{b:?}");
            // (it was told so before they got up)
            if let Some(up) = up.filter(|u| bitten && u.t > died.t + 1) {
                killed += 1;
                let before = of(v.then(up.t - 1)).expect("it is told at once");
                assert_eq!(before.why[0], b.why[0]);
                assert!(!before.why.iter().any(|w| w.contains("back up")), "{before:?}");
                // (and the details say the same: one death, and then that they get up)
                let says = |e| sim_host::tell::sentence(v.facts(), e, false).unwrap();
                assert!(says(died).contains(" dies") && says(died).contains(cause), "{}", says(died));
                assert!(says(up).contains(" gets back up") && !says(up).contains(" dies"), "{}", says(up));
            }
        }
    }
    println!("{killed} were bitten, killed and got up, {turned} died of a bite, {ready} were put down as they turned");
    assert!(killed > 3 && turned > 3 && ready > 0, "{killed}, {turned}, {ready}");
}

/// Each wound on the page of lines has its own hour, kind and giver, whether or not that one is on the page;
/// and the wound that took is the last of its tick, seen from either side.
fn wounds_keep_their_time(v: &View) -> (usize, usize) {
    let (mut later, mut both) = (0, 0);
    for p in 0..v.facts().people() as i64 {
        let own = v.about(What::Person, p, 0).unwrap();
        let hurt: HashMap<u64, _> = own
            .iter()
            .filter(|e| e.says["a"] == p && matches!(e.kind.as_str(), "bitten" | "scratched"))
            .map(|e| (e.n, e))
            .collect();
        if hurt.is_empty() {
            continue;
        }
        let page = story::lines(*v, &Of::These(vec![p]), true).unwrap();
        let rows = page["rows"].as_array().unwrap().iter().filter(|r| r["kind"] == "bitten");
        let mut told = 0;
        for r in rows {
            let lines: Vec<_> = r["lines"].as_array().unwrap().iter().map(|n| hurt[&n.as_u64().unwrap()]).collect();
            told += lines.len();
            assert_eq!(r["tick"], lines[0].t, "{r}");
            assert!(lines.iter().all(|e| e.says["z"] == lines[0].says["z"]), "{r}: {lines:?}");
            let bite = lines.iter().find(|e| e.kind == "bitten");
            assert_eq!(r["head"].as_str().unwrap().contains(" scratched "), bite.is_none(), "{r}");
            assert!(bite.is_none_or(|b| b.t == lines[0].t), "{r}: {lines:?}");
        }
        assert_eq!(told, hurt.len(), "{page}");
        let mut all: Vec<_> = hurt.values().collect();
        all.sort_by_key(|e| e.n);
        later += usize::from(
            all.windows(2).any(|w| w[0].kind != w[1].kind && w[0].t < w[1].t && w[0].says["z"] == w[1].says["z"]),
        );

        let Some(up) = own.iter().find(|e| e.kind == "turned" && e.says["a"] == p) else { continue };
        let at: Vec<_> = all.iter().filter(|e| up.says["bitten_at"] == e.t).collect();
        let Some(took) = at.last() else { continue };
        both += usize::from(at[0].kind != took.kind);
        let back = &story::trace(*v, p, true).unwrap()["back"][0];
        assert_eq!(back["rests"], took.n, "{at:?}");
        // (what the first cases came down with has no giver)
        let text = back["text"].as_str().unwrap();
        assert_eq!(
            text.starts_with("Bitten"),
            took.kind == "bitten" && took.says["z"].as_i64().is_some_and(|z| z >= 0),
            "{back}"
        );
        if let Some(q) = took.says["zp"].as_i64() {
            let to = story::trace(*v, q, true).unwrap();
            let on = to["on"].as_array().unwrap().iter().find(|x| x["id"] == p).expect("and from the other side");
            assert_eq!(
                (&on["rests"], &on["text"].as_str().unwrap()[..3]),
                (&back["rests"], &back["text"].as_str().unwrap()[..3])
            );
        }
    }
    (later, both)
}

/// Whether those who are left are together is said of them alone: what a relative became parts nobody.
fn the_risen_part_nobody(v: &View) {
    let f = v.facts();
    let mut with = 0;
    for t in (100..=v.tick()).step_by(40) {
        let v = v.then(t);
        let fr = v.frame().unwrap().unwrap();
        for of in &f.members {
            let is = |m: &i64, bit: u8| fr.people[*m as usize].s & bit != 0;
            let living: Vec<i64> = of.iter().copied().filter(|m| !is(m, state::DEAD)).collect();
            if living.len() < 2 || living.len() == of.len() || living.iter().any(|m| is(m, state::GONE)) {
                continue;
            }
            // (of a family that knows of nothing yet, it is not said)
            if !living.iter().any(|m| is(m, state::AWARE)) {
                continue;
            }
            let page = story::lines(v, &Of::Family(of[0]), false).unwrap();
            let says = page["state"].as_str().unwrap();
            let one = v.sides(&living).unwrap().last().unwrap().1.len() == 1;
            assert_eq!((says.ends_with(", together"), says.contains("not all")), (one, !one), "{says} at {t}: {of:?}");
            let up = of.iter().any(|&m| v.undead_of(m).unwrap().is_some_and(|z| v.undead_end(z.0).unwrap().is_none()));
            with += usize::from(one && up);
        }
    }
    assert!(with > 0, "nobody is left together beside a relative who got up");
}

/// What a card has for a picture that is still on its way is what the card of a save made then has.
fn cards_of_then_are_those_of_a_save_then(d: &Dir) {
    let dir = d.0.join("run");
    let store = Store::open_read_only(&dir).unwrap();
    let saves: Vec<_> = store.list().unwrap().into_iter().filter_map(|c| c.1.ok()).collect();
    let ck = saves.iter().find(|c| c.tick == HALF).unwrap();
    let past = store.history(ck).unwrap();
    let v = past.at(HALF);
    let who = some(&v, 40);
    let undead = v.frame().unwrap().unwrap().undead.len();
    let homes: BTreeSet<i64> = who.iter().map(|&p| v.facts().home[p as usize].into()).collect();
    let all = who.iter().map(|&p| ("person", p)).chain((0..undead as i64).map(|z| ("undead", z)));
    let all: Vec<(&str, i64)> = all.chain(homes.into_iter().map(|b| ("building", b))).collect();
    // (a run is open once at a time)
    let cards = |t: i64| -> Vec<Value> {
        let seq = saves.iter().find(|c| c.tick == t).unwrap().seq;
        let mut h = Host::start(Setup::Open { dir: dir.clone(), save: Some(seq) });
        wait(&h, |h| h.status().phase != Phase::Starting);
        let said = all.iter().map(|x| ask(&mut h, json!({"do": x.0, "id": x.1, "tick": HALF}))).collect();
        h.stop(false);
        wait(&h, Host::ended);
        said
    };
    let mut other = 0;
    for ((&(what, id), was), now) in all.iter().zip(cards(HALF)).zip(cards(END)) {
        let seen = &now["seen"];
        for part in ["events", "more", "been", "people"] {
            assert_eq!(seen[part], was[part], "{part} of {what} {id}");
        }
        // (what the record does not have is as it was, or not told)
        for l in seen["lines"].as_array().unwrap() {
            if !["Where", "Last seen", "Doing", "Body", "With", "Undead at the doors"].contains(&l[0].as_str().unwrap())
            {
                assert!(was["lines"].as_array().unwrap().contains(l), "{l} of {what} {id}: {}", was["lines"]);
            }
        }
        let fate = |c: &Value| c["lines"][0].clone();
        assert_eq!(fate(seen), fate(&was), "{what} {id}");
        other += usize::from(fate(seen) != fate(&now));
    }
    assert!(other > 5, "{other} have come to another fate since");
}

/// Whoever sat with someone through a fever has it in their story, once, and so has the other.
fn fevers_tell_who_sat_there(v: &View) {
    let all: Vec<(What, i64)> = (0..v.facts().people() as i64).map(|p| (What::Person, p)).collect();
    let sat: Vec<_> = v.about_any(&all, 0).unwrap().into_iter().filter(|e| e.kind == "sat_with").collect();
    assert!(!sat.is_empty(), "nobody sat with anyone");
    for e in sat {
        let (a, b) = (e.says["a"].as_i64().unwrap(), e.says["b"].as_i64().unwrap());
        for (p, other) in [(a, b), (b, a)] {
            let told: Vec<_> = story::beats(*v, p, false)
                .unwrap()
                .into_iter()
                .filter(|x| x.rests.contains(&Rest::Line(e.n)))
                .collect();
            assert_eq!(told.len(), 1, "{e:?} for {p}: {told:?}");
            assert!(words(&told[0]).contains(&format!("<{other}|")), "{:?}", told[0]);
        }
    }
}

fn ask(h: &mut Host, q: Value) -> Value {
    let n = h.question(q.to_string());
    let mut said = None;
    let got = std::cell::RefCell::new(&mut said);
    wait(h, |h| {
        if let Some(a) = h.answers().into_iter().find(|a| a.0 == n) {
            **got.borrow_mut() = Some(serde_json::from_str(&a.1).unwrap());
        }
        got.borrow().is_some()
    });
    said.unwrap()
}

/// Whoever dies in the tick that is on its way to be shown is found alive by name until it has been.
#[test]
fn a_name_is_found_as_the_picture_has_them() {
    let d = Dir::new("find");
    let mut h = begin_with(&d, "run", "configs/small.yaml", &["run.seed=6"]);
    to(&mut h, HALF);
    h.save(None);
    wait(&h, |h| h.saves().iter().any(|s| s.1.is_ok()));
    let store = Store::open_read_only(&d.0.join("run")).unwrap();
    let ck = store.list().unwrap().into_iter().filter_map(|c| c.1.ok()).find(|c| c.tick == HALF).unwrap();
    let past = store.history(&ck).unwrap();
    let v = past.at(HALF);
    let last = (0..v.facts().people() as i64).filter_map(|p| {
        let own = v.about(What::Person, p, 0).unwrap();
        own.iter().find(|e| e.kind == "death" && e.says["a"] == p).map(|e| (e.t, p))
    });
    let (t, p) = last.max().expect("somebody died");
    for (tick, alive) in [(t, true), (t + 1, false)] {
        assert_eq!(v.then(tick).standing(p).unwrap().unwrap().alive, alive, "died in tick {t}");
        let all = ask(&mut h, json!({"do": "find", "name": v.facts().person(p), "tick": tick}));
        let one = all.as_array().unwrap().iter().find(|x| x["id"] == p).expect("they are found");
        assert_eq!(one["alive"], alive, "at {tick}, died in tick {t}");
    }
    // nor does a lot drawn for somebody know who has died or left in the tick that is on its way
    for (what, bit) in [("dies", state::DEAD), ("leaves", state::GONE)] {
        let then = |t: i64| v.then(t).frame().unwrap().unwrap();
        let drawn = |t: i64, n: usize| story::anyone(v.then(t), n).unwrap()["id"].as_i64();
        let one = (1..HALF).rev().find_map(|t| {
            let (a, b) = (then(t), then(t + 1));
            let hit = |p: &usize| a.people[*p].s & (state::DEAD | state::GONE) == 0 && b.people[*p].s & bit != 0;
            let p = (0..a.people.len()).find(hit)? as i64;
            (0..v.facts().members.len()).find(|&n| drawn(t, n) == Some(p)).map(|n| (t, n, p))
        });
        let (t, n, p) = one.unwrap_or_else(|| panic!("nobody {what} who can be drawn"));
        let mut draw = |tick: i64| ask(&mut h, json!({"do": "anyone", "n": n, "tick": tick}))["id"].as_i64();
        assert_eq!(draw(t), Some(p), "{p} {what} in tick {t}, and it is not seen yet");
        assert_ne!(draw(t + 1), Some(p), "{p} {what} in tick {t}, and it has been seen");
    }
}

/// A bite in their sleep is on no card before they know of it, neither on their own nor on that of
/// whoever gave it nor on that of the house, and on all of them after. (Made by hand: whoever is
/// attacked wakes, so that a run hardly ever has one.)
#[test]
fn a_bite_in_their_sleep_is_on_no_card() {
    let d = Dir::new("secret");
    let mut h = begin_with(&d, "run", "configs/small.yaml", &["run.seed=6"]);
    to(&mut h, HALF);
    h.stop(true);
    wait(&h, Host::ended);
    let dir = d.0.join("run");

    let mut store = Store::open(&dir).unwrap();
    let mut r = store.restore_latest().unwrap().run;
    let s = &mut r.snap.sim;
    let (hu, t) = (&mut s.H, s.tick);
    let p = (0..hu.n as usize)
        .find(|&p| {
            let level = s.know.level.data[p] < 2 || s.know.fight_only.data[p];
            hu.alive.data[p] && hu.b.data[p] >= 0 && hu.b.data[p] == hu.home.data[p] && !hu.infected.data[p] && level
        })
        .expect("somebody at home who does not know what a bite does");
    let z = (0..s.Z.n as usize).find(|&z| s.Z.alive.data[z] && s.Z.person.data[z] >= 0).expect("one of the undead");
    let b = hu.b.data[p];
    (hu.infected.data[p], hu.knows_bitten.data[p], hu.asleep.data[p]) = (true, false, true);
    (hu.bitten_tick.data[p], hu.turn_tick.data[p]) = (t as i32, t as i32 + 500);
    s.know.shrugged.0.push((p as i64, t));
    s.log.n += 1;
    let zp = s.Z.person.data[z];
    r.snap.meta.events.push(format!(r#"{{"t":{t},"k":"bitten","a":{p},"z":{z},"bld":{b},"zp":{zp}}}"#));
    r.run_ticks(1, "day").unwrap();
    assert!(!r.sim().H.knows_bitten.data[p]);
    store.checkpoint(&mut r, None).unwrap();
    drop((store, r));

    let cards = [("undead", z as i64), ("person", p as i64), ("building", b.into())];
    let look = |knows: bool| {
        let mut h = Host::start(Setup::Open { dir: dir.clone(), save: None });
        wait(&h, |h| h.status().phase != Phase::Starting);
        for (what, id) in cards {
            let c = ask(&mut h, json!({"do": what, "id": id}));
            let told = c["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["tick"] == t && e["text"].as_str().unwrap().contains(" bitten by "));
            assert_eq!(told, knows, "the {what}: {c}");
        }
        let s = ask(&mut h, json!({"do": "story", "undead": z}));
        let told = s["beats"].as_array().unwrap().iter().any(|b| b["kind"] == "undead" && b["tick"] == t);
        assert_eq!(told, knows, "the story of who gave it: {s}");
        h.stop(false);
        wait(&h, Host::ended);
    };
    look(false);

    let mut store = Store::open(&dir).unwrap();
    let mut r = store.restore_latest().unwrap().run;
    r.snap.sim.know.level.data[p] = 2;
    r.snap.sim.know.fight_only.data[p] = false;
    while !r.sim().H.knows_bitten.data[p] {
        r.run_ticks(1, "day").unwrap();
        assert!(r.sim().H.alive.data[p] && r.sim().tick < t + 5, "they see it for what it is");
    }
    let now = r.sim().tick;
    store.checkpoint(&mut r, None).unwrap();
    drop((store, r));
    look(true);

    // opened while the step in which they find it is still on its way to be seen, and once it has been
    let mut h = Host::start(Setup::Open { dir: dir.clone(), save: None });
    wait(&h, |h| h.status().phase != Phase::Starting);
    let has = |c: &Value| {
        c["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["tick"] == t && e["text"].as_str().unwrap().contains(" bitten by "))
    };
    for (what, id) in cards {
        let c = ask(&mut h, json!({"do": what, "id": id, "tick": now - 1}));
        assert!(has(&c) && !has(&c["seen"]), "the {what}: {c}");
        assert_eq!((&c["tick"], &c["seen"]["tick"]), (&json!(now), &json!(now - 1)), "as of when each is so");
        if what == "person" {
            assert_eq!(c["seen"]["lines"][0], json!(["Fate", "Alive"]));
            assert_eq!(c["lines"][0], json!(["Fate", "Alive, bitten, and knows it"]));
            assert_eq!(c["befell"], true);
            let told = c["seen"]["lines"].to_string();
            assert!(!told.contains("Doing") && !told.contains("Body"), "{told}");
        }
        assert!(ask(&mut h, json!({"do": what, "id": id, "tick": now}))["seen"].is_null());
    }
    h.stop(false);
    wait(&h, Host::ended);
}

fn lines_are_whole(v: &View, who: &[i64]) {
    for &p in who {
        for of in [Of::Family(p), Of::Company(p)] {
            let l = story::lines(*v, &of, false).unwrap();
            let ids: BTreeSet<i64> = l["lanes"].as_array().unwrap().iter().map(|x| x["id"].as_i64().unwrap()).collect();
            let mut last = 0;
            // (as the page had them up to the tick before)
            let (mut shown, mut now): (Vec<Vec<i64>>, Vec<Vec<i64>>) = (vec![], vec![]);
            let mut drawn: Vec<i64> = vec![];
            for r in l["rows"].as_array().unwrap() {
                let t = r["tick"].as_i64().unwrap();
                assert!(t >= last && t <= v.tick());
                if t > last {
                    shown = std::mem::take(&mut now);
                }
                last = t;
                // (nobody is found again whom the page never showed apart)
                if r["head"].as_str().unwrap().contains(" again") {
                    let a = r["who"][0].as_i64().unwrap();
                    let b = r["by"].as_i64().unwrap();
                    assert!(!shown.iter().any(|s| s.contains(&a) && s.contains(&b)), "{shown:?} {r}");
                }
                // each has one place at most, and the living are never in the same as those up again
                let sides: Vec<Vec<i64>> = serde_json::from_value(r["sides"].clone()).unwrap();
                let up: Vec<i64> = serde_json::from_value(r["up"].clone()).unwrap();
                let all: Vec<i64> = sides.iter().flatten().copied().collect();
                assert_eq!(all.iter().collect::<BTreeSet<_>>().len(), all.len());
                assert!(all.iter().all(|q| ids.contains(q)));
                // (for a while after one gets up they are still where they died, among the others)
                let rose = |q: &i64| v.undead_of(*q).unwrap().is_some_and(|u| t - u.1 <= 13);
                if !up.iter().any(rose) {
                    let one = |s: &Vec<i64>| s.iter().all(|q| up.contains(q)) || !s.iter().any(|q| up.contains(q));
                    assert!(sides.iter().all(one), "{r}");
                }
                let of: Vec<i64> = serde_json::from_value(r["who"].clone()).unwrap();
                assert!(of.iter().all(|q| ids.contains(q)), "{r}");
                // (a line goes on until what ended it, also past what else befell them in that moment)
                if r["kind"] == "death" && !drawn.is_empty() {
                    assert!(of.iter().all(|q| drawn.contains(q) || all.contains(q)), "{drawn:?} {r}");
                }
                drawn = all;
                now = sides;
            }
        }
    }
}

/// A page of people who are no family has each one's own story: what two of them were in stands there once,
/// nobody meets whom they have just found or been taken in by, and two of one first name have their full ones.
fn a_line_is_told_once(v: &View, who: &[i64], log: &HashMap<u64, Value>) {
    let f = v.facts();
    let first = |p: i64| f.person(p).split_once(' ').map(|x| x.0.to_string());
    let (mut shared, mut alike) = (0, 0);
    let mut pages: Vec<(Vec<i64>, bool)> = vec![];
    for &p in who {
        let with: Vec<i64> = story::company(*v, p).unwrap().into_iter().map(|x| x.0).take(3).collect();
        pages.extend((!with.is_empty()).then(|| (std::iter::once(p).chain(with).collect(), false)));
        let same = |q: &i64| *q != p && first(*q) == first(p) && f.hh[*q as usize] != f.hh[p as usize];
        pages.extend((0..f.people() as i64).find(same).map(|q| (vec![p, q], true)));
    }
    for (all, namesakes) in pages {
        let l = story::lines(*v, &Of::These(all.clone()), false).unwrap();
        let rows = l["rows"].as_array().unwrap();
        let lines = |r: &Value| -> BTreeSet<u64> { serde_json::from_value(r["lines"].clone()).unwrap() };
        for (k, a) in rows.iter().enumerate() {
            shared += usize::from(a["who"].as_array().unwrap().len() > 1 && !lines(a).is_empty());
            for b in rows[k + 1..].iter().filter(|b| b["tick"] == a["tick"] && b["kind"] == a["kind"]) {
                assert!(lines(a).is_disjoint(&lines(b)), "told twice: {a} and {b}");
            }
            if a["kind"] == "met" {
                let pair = [a["who"][0].as_i64().unwrap(), a["by"].as_i64().unwrap()];
                let told =
                    rows.iter().filter(|b| (b["tick"].as_i64().unwrap() - a["tick"].as_i64().unwrap()).abs() <= 2);
                for n in told.flat_map(&lines).filter(|n| log[n]["k"] == "found_child" || log[n]["k"] == "took_in") {
                    let of = |x: &str| log[&n][x].as_i64().is_some_and(|x| pair.contains(&x));
                    assert!(!(of("a") && of("b")), "found, and then met: {a} {}", log[&n]);
                }
            }
            let head = a["head"].as_str().unwrap();
            for q in story::named(head).into_iter().filter(|q| namesakes && all.contains(q)) {
                alike += 1;
                assert!(head.contains(&f.person(q)), "which {}? {a}", f.person(q));
            }
        }
    }
    assert!(shared > 20 && alike > 20, "{shared} {alike}");
}

/// Someone who has not the nerve to run from what is right there is told of as frightened; someone who could have run
/// and waits is not, nor is anybody because of what is on another floor, and that is said to be there.
fn fright_is_no_waiting(v: &View, log: &HashMap<u64, Value>) {
    let mut lines: Vec<(&u64, &Value)> = log.iter().filter(|x| x.1["k"] == "decide" && x.1["w"].is_array()).collect();
    lines.sort_unstable_by_key(|x| x.0);
    let of = |e: &Value, k: usize| e["w"][k].as_i64().unwrap();
    let flees = |e: &Value| e["cut"].as_array().is_some_and(|c| c.contains(&"flee".into()));
    let stays = |e: &Value| e["pick"] == "stay";
    let told = |n: u64, e: &Value| -> Option<Beat> {
        let all = story::beats(*v, e["a"].as_i64().unwrap(), false).unwrap();
        all.into_iter().find(|b| b.kind == "freeze" && b.rests.contains(&Rest::Line(n)))
    };
    let fear = |e: &Value| e["fear"].as_f64().unwrap();
    let frightened: Vec<_> =
        lines.iter().filter(|(_, e)| stays(e) && flees(e) && of(e, 0) > 0 && fear(e) > 6.0).collect();
    let waiting: Vec<_> = lines.iter().filter(|(_, e)| stays(e) && !flees(e) && of(e, 0) > 0).collect();
    let above: Vec<_> = lines.iter().filter(|(_, e)| stays(e) && of(e, 0) == 0 && of(e, 4) > 0).collect();
    assert!(
        frightened.len() > 20 && waiting.len() > 5 && !above.is_empty(),
        "{} {} {}",
        frightened.len(),
        waiting.len(),
        above.len()
    );
    for (n, e) in frightened.iter().take(25) {
        let b = told(**n, e).unwrap_or_else(|| panic!("nothing of {e}"));
        assert!(
            ["too frightened to move", "too frightened to run", "freezes with fear"]
                .iter()
                .any(|x| b.head.ends_with(x))
                && b.why[0].ends_with("right there"),
            "{b:?}"
        );
    }
    for (n, e) in waiting.iter().take(25).chain(above.iter().take(25)) {
        assert_eq!(told(**n, e), None, "{e}");
    }
    let mut said = 0;
    for (n, e) in lines.iter().filter(|(_, e)| of(e, 0) == 0 && of(e, 4) > 0 && !stays(e)).take(200) {
        let all = story::beats(*v, e["a"].as_i64().unwrap(), false).unwrap();
        for b in all.iter().filter(|b| b.times == 1 && b.rests == [Rest::Line(**n)]) {
            assert!(!b.why.iter().any(|w| w.contains("right there")), "{b:?} {e}");
            said += usize::from(b.why.iter().any(|w| w.ends_with("on another floor")));
        }
    }
    assert!(said > 2, "said of {said}");
}

/// How somebody stands and what their card says they do is what their story says, tick by tick. Held by fear is only
/// who froze, or would have run and had not the nerve, with one of the undead by them: not whoever waits there because
/// they chose to, nor whoever has one of the undead only on another floor. And whoever is said to be frozen does not
/// walk down the street in that very moment: they are too frightened to run. (What was decided is read off what they
/// had to choose from, and where they are off the picture, and neither off the engine's own word for it.)
#[test]
fn fright_looks_as_it_is_told() {
    const FROZEN: &str = "Frozen with fear";
    const WALKS: &str = "Too frightened to run";
    let d = Dir::new("fright");
    let mut h = begin_with(&d, "run", "configs/small.yaml", &["run.seed=5"]);
    let (from, till) = (300, 760);
    // where each is, in what posture, and what the card says of those who stay or freeze
    struct Seen {
        x: f32,
        y: f32,
        act: i8,
        card: Option<String>,
    }
    let mut seen: HashMap<(i64, i64), Seen> = HashMap::new();
    to(&mut h, from);
    for t in from + 1..=till {
        h.until(t);
        let s = loop {
            if let Some(s) = h.snap().filter(|s| s.tick == t) {
                break s;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        };
        let f = &s.people;
        for k in (0..f.act.len()).filter(|&k| f.s[k] & (state::DEAD | state::GONE) == 0) {
            let act = f.act[k];
            // (of all who stay indoors a few are asked)
            // (whoever has fallen asleep over it is shown, and said, to be asleep)
            let ask_of =
                !s.asleep[k] && (act == A_FREEZE || act == A_STAY && (f.at[k] < 0 || (k as i64 + t) % 97 == 0));
            let card = ask_of.then(|| {
                let said = ask(&mut h, json!({"do": "person", "id": k}));
                let does = said["lines"].as_array().unwrap().iter().find(|l| l[0] == "Doing");
                does.map_or(String::new(), |l| l[1].as_str().unwrap().into())
            });
            if let Some(card) = &card {
                assert_eq!(card == FROZEN, act == A_FREEZE, "{k} at {t}: {card}");
            }
            seen.insert((k as i64, t), Seen { x: f.x[k], y: f.y[k], act, card });
        }
    }
    let n = h.save(None);
    wait(&h, |h| h.saves().iter().any(|s| s.0 == n && s.1.is_ok()));
    h.stop(false);
    wait(&h, Host::ended);
    let store = Store::open_read_only(&d.0.join("run")).unwrap();
    let all: Vec<_> = store.list().unwrap().into_iter().filter_map(|c| c.1.ok()).collect();
    let past = store.history(all.iter().max_by_key(|c| c.tick).unwrap()).unwrap();
    let v = past.at(till);
    let who: Vec<(What, i64)> = (0..v.facts().people() as i64).map(|p| (What::Person, p)).collect();
    let mut beats: HashMap<i64, Vec<Beat>> = HashMap::new();
    let (mut held, mut walks, mut waits, mut above) = (0, 0, 0, 0);
    let led_out = v.since(from, |k| k == "led_out").unwrap();
    let led_out: BTreeSet<(i64, i64)> = led_out.iter().map(|e| (e.says["b"].as_i64().unwrap(), e.t)).collect();
    for e in v.about_any(&who, from + 1).unwrap() {
        let (p, pick) = (e.says["a"].as_i64().unwrap_or(-1), e.says["pick"].as_str().unwrap_or_default());
        if e.kind != "decide" || !["stay", "freeze"].contains(&pick) {
            continue;
        }
        // (somebody who sleeps, or whom something else befell in that tick, shows that)
        let (Some(was), Some(is)) = (seen.get(&(p, e.t)), seen.get(&(p, e.t + 1))) else { continue };
        if ![A_STAY, A_FREEZE].contains(&is.act) || is.card.as_deref() == Some("Asleep") {
            continue;
        }
        let of = |k: usize| e.says["w"][k].as_f64().unwrap();
        let flees = e.says["cut"].as_array().is_some_and(|c| c.iter().any(|x| x == "flee"));
        let fear = e.says["fear"].as_f64().unwrap();
        if fear == 6.0 {
            continue; // (rounded: it may be a little more)
        }
        let afraid = pick == "freeze" || of(0) > 0.0 && flees && fear > 6.0;
        let all = beats.entry(p).or_insert_with(|| story::beats(v, p, false).unwrap());
        let told = all.iter().find(|b| b.kind == "freeze" && b.rests.contains(&Rest::Line(e.n)));
        assert_eq!(told.is_some(), afraid, "{p} at {}: {}", e.t, e.says);
        let Some(b) = told else {
            assert!(is.act == A_STAY && is.card.as_deref() != Some(WALKS), "{p} at {}: {}", e.t, e.says);
            waits += usize::from(of(0) > 0.0);
            above += usize::from(of(0) == 0.0 && of(4) > 0.0);
            continue;
        };
        let gone = (is.x - was.x).hypot(is.y - was.y);
        if b.head.ends_with("too frightened to run") {
            walks += 1;
            // (one who came into a house in that tick may not have been asked)
            let says = is.card.as_deref().unwrap_or(WALKS);
            assert_eq!((is.act, says), (A_STAY, WALKS), "{p} at {}: {b:?} {}", e.t, e.says);
        } else {
            held += 1;
            assert!(b.head.ends_with("freezes with fear") || b.head.ends_with("too frightened to move"), "{b:?}");
            // (somebody led on by others in the same tick is not held by it any more)
            let led = is.card.as_deref() == Some(WALKS) || led_out.contains(&(p, e.t));
            assert!(led || is.act == A_FREEZE && gone < 15.0, "{p} at {}: {gone} m, {b:?} {}", e.t, e.says);
        }
    }
    eprintln!("{held} held, {walks} too frightened to run, {waits} wait, {above} with one on another floor");
    assert!(held > 20 && walks > 20 && waits > 5 && above > 0, "{held} {walks} {waits} {above}");
}

/// Of bites, rescues and deaths in one tick the log says which came first, and the page of the family and what a
/// camera hears say it in that order, and leave out none. (An eldest got his mother and his sister loose and died of
/// it: one of the two was told before she was bitten, and the other not at all.)
fn one_moment_has_one_order(v: &View, log: &HashMap<u64, Value>) {
    let f = v.facts();
    let mut moments: HashMap<(i64, i32), Vec<u64>> = HashMap::new();
    for (n, e) in log {
        let (Some(a), b) = (e["a"].as_i64(), e["b"].as_i64()) else { continue };
        let of = f.hh[a as usize];
        if e["k"] == "pulled_off" && b.is_some_and(|b| f.hh[b as usize] == of)
            || e["k"] == "bitten"
            || e["k"] == "death"
        {
            moments.entry((e["t"].as_i64().unwrap(), of)).or_default().push(*n);
        }
    }
    let kind = |n: &u64| log[n]["k"].as_str().unwrap();
    // (with a rescue, and something else that befell them)
    let mut mixed: Vec<((i64, i32), Vec<u64>)> =
        moments.into_iter().filter(|x| x.1.len() > 1 && x.1.iter().any(|n| kind(n) == "pulled_off")).collect();
    mixed.sort();
    let (mut all, mut whole) = (0, 0);
    for ((t, of), lines) in &mut mixed {
        lines.sort_unstable();
        // (and what the log says first came first: nobody is got loose who is dead, nor by the dead)
        for (k, n) in lines.iter().enumerate().filter(|(_, n)| kind(n) == "death") {
            let of = |m: &u64, key: &str| log[m][key] == log[n]["a"];
            let after = |m: &&u64| kind(m) == "pulled_off" && (of(m, "a") || of(m, "b"));
            assert_eq!(lines[k..].iter().find(after), None, "at {t}: {}", log[n]);
        }
        let home = &f.members[*of as usize];
        // (those the lines are about, as far as a bite is known of)
        // (a row begins with its own line; what it came of is named after it)
        let at = |rests: &[u64]| rests.iter().copied().find(|n| lines.contains(n));
        let page = story::lines(*v, &Of::Family(home[0]), false).unwrap();
        let page = page["rows"].as_array().unwrap().iter().filter(|r| r["tick"] == *t);
        let page: Vec<u64> =
            page.filter_map(|r| at(&serde_json::from_value::<Vec<u64>>(r["lines"].clone()).unwrap())).collect();
        let heard = story::watch(*v, home[0], *t, None, false).unwrap();
        let heard = heard["beats"].as_array().unwrap().iter().filter(|b| b["tick"] == *t);
        let line = |b: &Value| b["key"].as_str().unwrap().rsplit_once(" of ").and_then(|x| x.1.parse::<u64>().ok());
        let heard: Vec<u64> = heard.filter_map(line).filter(|n| lines.contains(n)).collect();
        for (what, told) in [("page", &page), ("camera", &heard)] {
            assert!(told.is_sorted(), "{what} at {t}: {told:?} of {lines:?}");
            for n in lines.iter().filter(|n| kind(n) == "pulled_off" && home.len() <= 6) {
                let text = |n: &u64| (log[n]["a"].clone(), log[n]["b"].clone(), log[n]["how"].clone());
                let twin = |m: &&u64| kind(m) == "pulled_off" && text(m) == text(n);
                // (the same one gets the same one loose again: that is one line, of when it was first so)
                let before =
                    |m: &Value| m["k"] == "pulled_off" && m["t"].as_i64().is_some_and(|x| x < *t && *t - x < 72);
                let again = log.values().any(|m| before(m) && m["a"] == log[n]["a"] && m["b"] == log[n]["b"]);
                assert!(again || told.iter().any(|m| m == n || twin(&m)), "{what} at {t}: nothing of {}", log[n]);
            }
        }
        all += 1;
        whole += usize::from(lines.len() >= 4);
    }
    assert!(all >= 8 && whole >= 1, "{all} such moments, {whole} of four things or more");
}

/// Moments word for word: somebody gets the undead off others of their home, and dies of it before the tick is over.
/// What the record has, the page of the family, what is read under the picture and their own story tell the same, in
/// the same order, and none of it is left out.
#[test]
fn who_saves_somebody_and_dies_of_it_word_for_word() {
    let d = Dir::new("saves-and-dies");
    let sets = vec!["run.seed=9".into(), "run.origin=closed_doors".into()];
    let sets = sim_host::severity::with("severe", "small", sets).unwrap();
    let sets: Vec<&str> = sets.iter().map(String::as_str).collect();
    let run = |name: &str, ends: &[i64], each: &mut dyn FnMut(&mut Host, i64)| {
        let mut h = begin_with(&d, name, "configs/small.yaml", &sets);
        for &t in ends {
            to(&mut h, t);
            each(&mut h, t);
        }
        let n = h.save(None);
        wait(&h, |h| h.saves().iter().any(|s| s.0 == n && s.1.is_ok()));
        h.stop(false);
        wait(&h, Host::ended);
    };
    // the moments: (tick, who, what happened to those of the home)
    run("run", &[END], &mut |_, _| {});
    let store = Store::open_read_only(&d.0.join("run")).unwrap();
    let ck = store.list().unwrap().into_iter().filter_map(|c| c.1.ok()).max_by_key(|c| c.tick).unwrap();
    let past = store.history(&ck).unwrap();
    let v = past.now();
    let f = v.facts();
    let first = |p: i64| f.person(p).split(' ').next().unwrap().to_string();
    let deeds = v.since(0, |k| ["pulled_off", "bitten", "death"].contains(&k)).unwrap();
    one_moment_has_one_order(&v, &deeds.iter().cloned().map(|e| (e.n, with_kind(e))).collect());
    let (later, both) = wounds_keep_their_time(&v);
    assert!(later > 0 && both > 0, "{later} scratched and bitten later, {both} in one tick");
    let who = |e: &Event, k: &str| e.says[k].as_i64().unwrap_or(-1);
    let home = |p: i64| f.hh[p as usize];
    let mut all: Vec<(i64, i64, Vec<String>)> = vec![];
    for (i, e) in
        deeds.iter().enumerate().filter(|(_, e)| e.kind == "pulled_off" && home(who(e, "a")) == home(who(e, "b")))
    {
        let a = who(e, "a");
        let dies = deeds[i..].iter().take_while(|x| x.t == e.t).any(|x| x.kind == "death" && who(x, "a") == a);
        // (nobody says "what had been" of a brute, and of one name there may be two in a home)
        let mut names: Vec<String> = f.members[home(a) as usize].iter().map(|&m| first(m)).collect();
        names.sort_unstable();
        let one = names.windows(2).all(|w| w[0] != w[1]);
        if !dies || !one || all.iter().any(|x| (x.0, x.1) == (e.t, a)) {
            continue;
        }
        let of = deeds.iter().filter(|x| x.t == e.t && home(who(x, "a")) == home(a));
        let mut told: Vec<String> = vec![]; // (by hand, with a bat or with a shot, so "|" is for some word)
        for x in of {
            let (p, q) = (who(x, "a"), who(x, "b"));
            let said = match x.kind.as_str() {
                "pulled_off" if home(q) == home(a) => {
                    format!("{} | one of the undead off {}", first(p), first(q))
                }
                "death" => format!("{} dies", first(p)),
                "bitten" => format!("{} is bitten", first(p)),
                _ => continue,
            };
            if !told.contains(&said) {
                told.push(said);
            }
        }
        all.push((e.t, a, told));
    }
    all.sort();
    all.dedup_by_key(|x| x.0);
    all.truncate(6);
    println!("{all:#?}");
    assert!(all.len() >= 2 && all.iter().any(|x| x.2.len() > 2), "{all:?}");

    // what is told live of each, before anything is read back from a file ("<612|Bruce>" is a name to press)
    let plain = |v: &Value| -> String {
        let mut parts = v.as_str().unwrap().split('<');
        let first = parts.next().unwrap().to_string();
        first + &parts.map(|x| x.split_once('|').unwrap().1.replacen('>', "", 1)).collect::<String>()
    };
    let heads = |said: &Value, list: &str, t: i64| -> Vec<String> {
        said[list].as_array().unwrap().iter().filter(|b| b["tick"] == t).map(|b| plain(&b["head"])).collect()
    };
    let is = |head: &str, told: &str| {
        told.split_once('|').map_or(head.starts_with(told), |(a, b)| head.starts_with(a) && head.contains(b))
    };
    let ends: Vec<i64> = all.iter().map(|x| x.0 + 1).collect();
    run("live", &ends, &mut |h, end| {
        let (t, p, told) = all.iter().find(|x| x.0 + 1 == end).unwrap();
        // each of them once, and in that order
        let check = |what: &str, heads: Vec<String>, told: &[String]| {
            let at: Vec<Vec<usize>> =
                told.iter().map(|x| (0..heads.len()).filter(|&i| is(&heads[i], x)).collect()).collect();
            assert!(
                at.iter().all(|x| x.len() == 1) && at.is_sorted(),
                "{what} at {t}: {told:?}, and it says {heads:?}"
            );
        };
        let page = ask(h, json!({"do": "lines", "of": "family", "id": p}));
        check("the page", heads(&page, "rows", *t), told);
        let watched = ask(h, json!({"do": "watch", "id": p, "from": t}));
        check("under the picture", heads(&watched, "beats", *t), told);
        // (their own story says "he", and leaves out what they had no part in)
        let own = heads(&ask(h, json!({"do": "story", "id": p})), "beats", *t);
        let name = format!("{} ", first(*p));
        let mine: Vec<String> = told.iter().filter_map(|x| x.strip_prefix(&name)).map(|x| format!(" {x}")).collect();
        let own: Vec<String> = own.iter().filter_map(|x| x.find(' ').map(|i| x[i..].to_string())).collect();
        check("their story", own, &mine);
    });
}

/// Whoever got one of the undead off somebody: each time is in the story of both, once, by name if they are of one
/// home, and on the page of that home with who did it.
fn a_rescue_is_in_the_story_of_both(v: &View, log: &HashMap<u64, Value>) {
    let f = v.facts();
    let mut all: Vec<(u64, i64, i64)> = log
        .iter()
        .filter(|e| e.1["k"] == "pulled_off")
        .map(|(n, e)| (*n, e["a"].as_i64().unwrap(), e["b"].as_i64().unwrap()))
        .collect();
    all.sort_unstable();
    let home = |a: i64, b: i64| f.hh[a as usize] == f.hh[b as usize];
    let (near, far): (Vec<_>, Vec<_>) = all.into_iter().partition(|x| home(x.1, x.2));
    assert!(near.len() > 10 && far.len() > 10, "{} at home, {} strangers", near.len(), far.len());
    // (a father and his son of one name are told apart)
    for (n, a, b) in near.iter().chain(&far).filter(|x| f.person(x.1) == f.person(x.2)) {
        let e = v.since(0, |k| k == "pulled_off").unwrap().into_iter().find(|e| e.n == *n).unwrap();
        let said = sim_host::tell::sentence(f, &e, false).unwrap();
        let of = |p: i64| said.find(&format!("{} ({})", f.person(p), f.age[p as usize]));
        assert!(of(*a).is_some() && of(*a) < of(*b), "{said}");
        let own = &story::beats(*v, *b, false).unwrap();
        let own = own.iter().find(|x| x.rests.contains(&Rest::Line(*n))).unwrap();
        assert!(
            words(own).contains(&format!("({})>", f.age[*a as usize])) && !words(own).contains(&format!("<{b}|")),
            "{own:?}"
        );
    }
    for &(n, a, b) in near.iter().take(30).chain(far.iter().take(30)) {
        for (p, other) in [(a, b), (b, a)] {
            let mut told = story::beats(*v, p, false).unwrap();
            told.retain(|x| x.rests.contains(&Rest::Line(n)));
            assert!(told.len() == 1 && told[0].kind == "rescue", "{n} for {p}: {told:?}");
            assert!(!home(a, b) || words(&told[0]).contains(&format!("<{other}|")), "{:?}", told[0]);
        }
        if home(a, b) {
            let l = story::lines(*v, &Of::Family(a), false).unwrap();
            let rows = l["rows"].as_array().unwrap().iter().filter(|r| r["kind"] == "rescue");
            let of: Vec<&Value> = rows.filter(|r| r["lines"].as_array().unwrap().contains(&n.into())).collect();
            assert!(of.len() == 1 && of[0]["by"] == a && of[0]["who"][0] == b, "{of:?}");
        }
    }
}

fn ways_of_an_infection(v: &View, log: &HashMap<u64, Value>) {
    let fr = v.frame().unwrap().unwrap();
    let mut far = 0;
    for z in fr.was.iter().map(|&p| i64::from(p)).filter(|&p| p >= 0).take(60) {
        let t = story::trace(*v, z, false).unwrap();
        let back = t["back"].as_array().unwrap();
        far = far.max(back.len());
        // each got it from the next, before they had it from them
        for w in back.windows(2) {
            assert_eq!(log[&w[0]["rests"].as_u64().unwrap()]["zp"], w[1]["id"], "{w:?}");
        }
        if let Some(b) = back.last() {
            assert!(
                b["text"] == "One of the first cases"
                    || b["rests"].is_u64()
                    || b["text"].as_str().unwrap().contains("not in the record"),
                "{b}"
            );
        }
    }
    assert!(far > 2, "the longest way is {far}");

    // whoever got up carries it. Killed without a wound before, they have it of what killed them, and
    // from whom; and all whom they gave it to are told, which starts with whoever they gave it to that way
    let (mut outright, mut on) = (0, 0);
    let mut gave: HashMap<i64, BTreeSet<i64>> = HashMap::new();
    let risen: Vec<i64> = fr.was.iter().map(|&p| i64::from(p)).filter(|&p| p >= 0).collect();
    let mut took: HashMap<i64, Value> = HashMap::new();
    for &p in &risen {
        let own = v.about(What::Person, p, 0).unwrap();
        let mine = |k: &[&str]| own.iter().rfind(|e| k.contains(&e.kind.as_str()) && e.says["a"] == p);
        let e = match mine(&["bitten"]) {
            None if mine(&["scratched"]).is_none() => mine(&["death"]).filter(|e| e.says["how"] == "bitten"),
            e => e,
        };
        let Some(e) = e else { continue };
        // (or put out by the bite, and fed on where they lay)
        let fed_on = mine(&["death"]).is_some_and(|d| {
            d.t == e.t && d.says["how"] == "bitten" && e.kind == "bitten" && d.says["z"] == e.says["z"]
        });
        took.insert(p, serde_json::json!({"n": e.n, "killed": e.kind == "death" || fed_on, "zp": e.says["zp"]}));
        // (a scratch before the bite that killed them may have been the one, so that is left out)
        e.says["zp"].as_i64().iter().for_each(|&z| assert!(gave.entry(z).or_default().insert(p)));
    }
    for &p in &risen {
        let t = story::trace(*v, p, false).unwrap();
        let first = &t["back"][0];
        assert_eq!(first["id"], p, "{t}");
        assert!(first["text"] == "One of the first cases" || first["rests"].is_u64(), "it is in the record: {t}");
        let to: BTreeSet<i64> = t["on"].as_array().unwrap().iter().map(|x| x["id"].as_i64().unwrap()).collect();
        assert!(gave.get(&p).is_none_or(|g| g.is_subset(&to)), "gave it to {:?}: {t}", gave.get(&p));
        // and what they became tells of each of them, by a bite or by killing them
        let z = v.undead_of(p).unwrap().unwrap().0;
        let own = v.about(What::Undead, z, 0).unwrap();
        let killed: BTreeSet<u64> = own.iter().filter(|e| e.kind == "death" && e.says["z"] == z).map(|e| e.n).collect();
        let told = story::beats(*v, p, false).unwrap();
        for b in told.iter().filter(|b| b.kind == "undead") {
            let kills = b.rests.iter().any(|r| matches!(r, Rest::Line(n) if killed.contains(n)));
            assert_eq!(story::plain(&b.head).contains(" kills "), kills, "{b:?}");
        }
        let told =
            |n: &&u64| told.iter().filter(|b| b.kind == "undead" && b.rests.contains(&Rest::Line(**n))).count() == 1;
        assert_eq!(killed.iter().filter(told).count(), killed.len(), "what {p} became killed {killed:?}");
        if let Some(w) = took.get(&p).filter(|w| w["killed"] == true) {
            assert_eq!((&first["rests"], &t["back"][1]["id"]), (&w["n"], &w["zp"]), "{t}");
            assert!(first["text"].as_str().unwrap().starts_with("Bitten and killed"), "{t}");
            outright += 1;
            on += usize::from(!to.is_empty());
        }
    }
    assert!(outright > 3 && on > 0, "{outright} got it of what killed them, {on} of them gave it to others");
}

/// Everybody somebody has to do with is there once, under what they are to them, and as they are.
fn everybody_around(v: &View, who: &[i64]) {
    let f = v.facts();
    let fr = v.frame().unwrap().unwrap();
    let goes = |q: i64| {
        let k = q as usize;
        (f.job[k] > 1 && f.work[k] >= 0 && f.work[k] != f.home[k]).then(|| f.work[k])
    };
    let mut kinds: HashMap<String, usize> = HashMap::new();
    for &p in who {
        let c = story::circle(*v, p, false).unwrap();
        let near: BTreeSet<i64> = f.close_to(p).into_iter().map(|k| k.0).collect();
        let mut met = BTreeSet::from([p]);
        for g in c["groups"].as_array().unwrap() {
            let kind = g["kind"].as_str().unwrap();
            for r in g["rows"].as_array().unwrap() {
                let q = r["id"].as_i64().unwrap();
                *kinds.entry(kind.into()).or_default() += 1;
                assert!(met.insert(q), "{p} has {q} twice");
                assert_eq!(near.contains(&q), matches!(kind, "family" | "home"), "{p}: {r}");
                assert!(kind != "work" || goes(q).is_some() && goes(q) == goes(p), "{p}: {r}");
                assert!(!r["is"].as_str().unwrap().is_empty() || kind == "met", "{p}: {r}");
                let s = fr.people[q as usize].s;
                let dead = matches!(r["how"].as_str().unwrap(), "dead" | "turned");
                assert_eq!(dead, s & state::DEAD != 0, "{p}: {r}");
                let heard = v.news_of(q).unwrap().iter().any(|l| i64::from(l.who) == p);
                assert!(r["unknown"].is_null() || dead && !heard, "{p}: {r}");
                // (nor is it told here what somebody does not know of themselves)
                let secret = s & state::INFECTED != 0 && s & (state::KNOWS_BITTEN | state::DEAD | state::GONE) == 0;
                assert!(!secret || !r["status"].as_str().unwrap().contains("itten"), "{p}: {r}");
            }
        }
        assert!(near.is_subset(&met), "{p}: {near:?} in {met:?}");
    }
    assert!(["family", "work", "met"].iter().all(|k| kinds.get(*k).is_some_and(|n| *n > 5)), "{kinds:?}");
    // each of a crowd stands under one heading, with the rest whom that holds for
    let mut held: HashMap<String, usize> = HashMap::new();
    for z in fr.undead.iter().filter(|r| r.s & state::DEAD == 0).map(|r| i64::from(r.who)).take(60) {
        let c = story::horde(*v, z).unwrap();
        let each = c["each"].as_array().unwrap();
        let mut under = vec![0; each.len()];
        for b in c["bonds"].as_array().unwrap() {
            let of: Vec<usize> =
                b["who"].as_array().unwrap().iter().map(|w| w["at"].as_u64().unwrap() as usize).collect();
            of.iter().for_each(|&k| under[k] += 1);
            let was: Vec<i64> = of.iter().filter_map(|&k| each[k]["id"].as_i64()).collect();
            let kind = b["kind"].as_str().unwrap();
            *held.entry(kind.into()).or_default() += 1;
            assert!(kind == "none" || of.len() > 1, "{b}");
            assert!(kind != "work" || was.iter().all(|&q| goes(q).is_some() && goes(q) == goes(was[0])), "{b}");
            let tied = |q: &i64| f.close_to(*q).iter().any(|k| was.contains(&k.0));
            assert!(kind != "family" || was.iter().all(tied), "{b}");
        }
        assert!(under.iter().all(|n| *n == 1), "{c}");
    }
    assert!(held.len() > 1, "{held:?}");
}

/// What has happened since is what has happened from then on and up to now, whether it is asked for at once or
/// bit by bit, and nothing else.
fn what_is_new(v: &View, who: &[i64]) {
    let f = v.facts();
    let kept: Vec<Kept> = who.iter().step_by(6).map(|&p| Kept::Person(p)).collect();
    let homes: BTreeSet<i64> = who.iter().step_by(6).map(|&p| i64::from(f.home[p as usize])).collect();
    let all: Vec<Kept> = kept.iter().copied().chain(homes.into_iter().map(Kept::Building)).collect();
    let keys = |x: &Value| -> BTreeSet<String> {
        x["beats"].as_array().unwrap().iter().map(|b| b["key"].as_str().unwrap().to_string()).collect()
    };
    let from = HALF;
    let whole = story::since(*v, &all, from, true, false).unwrap();
    let within = |x: &Value, a: i64, z: i64| (a..=z).contains(&x["tick"].as_i64().unwrap());
    assert!(whole["beats"].as_array().unwrap().iter().all(|b| within(b, from, END)), "{whole}");
    assert!(whole["county"]["news"].as_array().unwrap().iter().all(|b| within(b, from, END)), "{whole}");
    for p in whole["places"].as_array().unwrap() {
        assert!(p["events"].as_array().unwrap().iter().all(|b| within(b, from, END)), "{p}");
    }
    assert_eq!(keys(&whole).len(), whole["beats"].as_array().unwrap().len(), "told twice");
    // (everybody is somewhere, then and now)
    for (at, t) in [("was", from), ("is", END)] {
        let n = |k: &str| whole["county"][at][k].as_u64().unwrap() as usize;
        assert_eq!(n("living") + n("dead") + n("gone"), f.people(), "{}", whole["county"]);
        let fr = v.then(t).frame().unwrap().unwrap();
        assert_eq!(n("dead"), fr.people.iter().filter(|r| r.s & state::DEAD != 0).count());
    }
    // bit by bit as it goes on: all of that, and what a later bit put in other words
    let mut bits = BTreeSet::new();
    for t in (from..END).step_by(19) {
        bits.append(&mut keys(&story::since(v.then((t + 19).min(END)), &kept, t, false, false).unwrap()));
    }
    let whole = keys(&whole);
    let missed: Vec<&String> = whole.difference(&bits).collect();
    assert!(whole.len() > 20 && missed.len() * 10 <= whole.len(), "{} of {}: {missed:?}", missed.len(), whole.len());
    // of nothing there is nothing
    let none = story::since(*v, &kept, END, false, false).unwrap();
    assert!(none["beats"].as_array().unwrap().iter().all(|b| within(b, END, END)), "{none}");
}

/// That somebody is up again is said from the moment on that it is seen, however long after their death, and it
/// stays as it was when they are put down.
fn who_gets_up(v: &View) {
    let (mut told, mut late) = (0, 0);
    for p in 0..v.facts().people() as i64 {
        let Some((z, t)) = v.undead_of(p).unwrap() else { continue };
        if t < 60 || told > 40 && late > 3 || v.undead_end(z).unwrap().is_some_and(|e| e <= t) {
            continue;
        }
        let up = |v: View| story::since(v, &[Kept::Person(p)], 0, false, false).unwrap()["people"][0]["up"].as_i64();
        assert_eq!([t - 1, t, t + 1, v.tick()].map(|x| up(v.then(x))), [None, None, Some(t), Some(t)], "{p}");
        told += 1;
        late += usize::from(v.then(t - 3).standing(p).unwrap().is_some_and(|s| !s.alive));
    }
    assert!(told > 20 && late > 3, "{told} get up, {late} of them a while after they died");
}

fn crowds(v: &View) {
    let fr = v.frame().unwrap().unwrap();
    let up: Vec<i64> = fr.undead.iter().filter(|r| r.s & state::DEAD == 0).map(|r| i64::from(r.who)).collect();
    let mut most = 0;
    for &z in up.iter().take(40) {
        let c = story::horde(*v, z).unwrap();
        let each = c["each"].as_array().unwrap();
        assert_eq!(c["n"].as_u64().unwrap() as usize, each.len());
        most = most.max(each.len());
        for x in each {
            let (up, since) = (x["up"].as_i64().unwrap(), x["since"].as_i64().unwrap());
            assert!(0 <= up && up <= since && since <= v.tick(), "{x}");
        }
        let grew = c["grew"].as_array().unwrap();
        assert_eq!(grew.last().unwrap()[2], c["n"]);
        // (whichever of them one asks)
        let other = each.last().unwrap()["z"].as_i64().unwrap();
        assert_eq!(story::horde(*v, other).unwrap()["n"], c["n"]);
    }
    assert!(most > 1, "none of the undead are together");
    // a scratch that gave it is told as one, on either side
    let mut ways = [0, 0];
    for t in (120..=v.tick()).step_by(20) {
        let v = v.then(t);
        let up = v.frame().unwrap().unwrap().undead;
        let mut met = BTreeSet::new();
        for z in up.iter().filter(|r| r.s & state::DEAD == 0).map(|r| i64::from(r.who)) {
            if !met.insert(z) {
                continue; // (of a crowd that was asked for)
            }
            let c = story::horde(v, z).unwrap();
            let each = c["each"].as_array().unwrap();
            met.extend(each.iter().map(|x| x["z"].as_i64().unwrap()));
            let mut gave = [0, 0];
            for x in each.iter().filter(|x| !x["by"].is_null()) {
                let p = x["id"].as_i64().unwrap();
                let text = story::trace(v, p, false).unwrap()["back"][0]["text"].as_str().unwrap().to_string();
                let scratched = x["by_scratch"].as_bool().unwrap();
                assert!(text.starts_with(if scratched { "Scratched" } else { "Bitten" }), "{x}: {text}");
                gave[usize::from(scratched)] += 1;
            }
            for (k, of) in ["bit", "scratched"].into_iter().enumerate() {
                assert_eq!(each.iter().map(|x| x[of].as_u64().unwrap()).sum::<u64>(), gave[k], "{c}");
                ways[k] += gave[k];
            }
        }
    }
    assert!(ways[0] > 0 && ways[1] > 0, "by a bite and by a scratch: {ways:?}");
}

/// On an ordinary day nobody loses anybody: they go to work and to school, and come home.
#[test]
fn an_ordinary_day_parts_nobody() {
    let d = Dir::new("ordinary");
    let set = ["run.seed=6", "run.outbreak=false", "run.start_hour=6"];
    let mut h = begin_with(&d, "run", "configs/small.yaml", &set);
    to(&mut h, 200);
    let n = h.save(None);
    wait(&h, |h| h.saves().iter().any(|s| s.0 == n && s.1.is_ok()));
    drop(h);
    let store = Store::open_read_only(&d.0.join("run")).unwrap();
    let of =
        store.history(&store.list().unwrap().into_iter().find_map(|c| c.1.ok().filter(|c| c.tick == 200)).unwrap());
    let of = of.unwrap();
    let v = of.at(200);
    let mut told = 0;
    for p in (0..v.facts().people() as i64).step_by(7) {
        for b in story::beats(v, p, false).unwrap() {
            told += 1;
            assert!(!matches!(b.kind, "parted" | "loss" | "bitten" | "death" | "fight"), "{p}: {b:?}");
        }
    }
    assert!(told > 500, "{told}");
    // whoever takes children to school or fetches them does so in one line, whoever many they are
    let (mut takes, mut fetched) = (BTreeSet::new(), BTreeSet::new());
    for e in v.since(0, |k| k == "escort" || k == "fetch_child").unwrap() {
        let id = |k: &str| e.says[k].as_i64();
        if e.kind == "escort" && id("to").is_some() {
            takes.insert((id("by").unwrap(), e.t, id("a").unwrap()));
        } else if e.kind == "fetch_child" {
            fetched.insert((id("a").unwrap(), e.t));
        }
    }
    let mut with = 0;
    for &(p, t, k) in takes.iter().step_by(11) {
        let of = story::beats(v, p, false).unwrap();
        let says = |b: &&Beat| b.head.contains(" takes ") || b.head.contains(" brings ");
        let there = |b: &&Beat| (t..t + 13).contains(&b.t) && b.head.contains(&format!("<{k}|"));
        with += usize::from(of.iter().filter(says).any(|b| there(&b)));
    }
    assert!(with > 5, "{with} of {}", takes.len());
    assert!(fetched.len() > 20, "{}", fetched.len());
    for &(p, t) in fetched.iter().step_by(5) {
        let of = story::beats(v, p, false).unwrap();
        let sets = of.iter().filter(|b| b.t == t && b.head.contains("sets out to fetch")).count();
        assert_eq!(sets, 1, "{p} at {t}: {of:?}");
    }
}

/// An outbreak that becomes known on a school day: whoever had parted as on any other morning, and was apart from
/// the other for hours after they knew, is told of as together again.
#[test]
fn found_again_after_a_school_day() {
    let d = Dir::new("schoolday");
    let set = ["run.seed=2", "run.start_day_of_week=0", "run.start_hour=6", "infection.first_cases=8"];
    let mut h = begin_with(&d, "run", "configs/small.yaml", &set);
    to(&mut h, 420);
    let n = h.save(None);
    wait(&h, |h| h.saves().iter().any(|s| s.0 == n && s.1.is_ok()));
    drop(h);
    let store = Store::open_read_only(&d.0.join("run")).unwrap();
    let of =
        store.history(&store.list().unwrap().into_iter().find_map(|c| c.1.ok().filter(|c| c.tick == 420)).unwrap());
    let of = of.unwrap();
    let v = of.at(420);
    let f = v.facts();
    let (mut again, mut quick) = (0, 0);
    for k in (0..f.people() as i64).filter(|&k| (6..16).contains(&f.age[k as usize])) {
        let Some(knew) = v.aware_since(k).unwrap() else { continue };
        for (m, _) in f.close_to(k).into_iter().filter(|x| x.1 == "parent") {
            let with = v.together(k, m, 0).unwrap();
            // (apart since before the child knew, for three hours, one of them after)
            let Some(w) =
                with.windows(2).find(|w| w[0].1.is_some_and(|t| t <= knew && w[1].0 - t >= 36) && w[1].0 >= knew + 12)
            else {
                quick += 1;
                continue;
            };
            let of = story::beats(v, k, false).unwrap();
            again += usize::from(of.iter().any(|b| b.kind == "reunited" && (b.t - w[1].0).abs() <= 1));
        }
    }
    eprintln!("{again} found again, {quick} others");
    assert!(again > 20, "{again} {quick}");
}

#[test]
fn asking_changes_nothing() {
    let d = Dir::new("asking");
    let mut quiet = begin_with(&d, "quiet", "configs/small.yaml", &["run.seed=6"]);
    let end = digest(&mut quiet);
    drop(quiet);
    let mut h = begin_with(&d, "asked", "configs/small.yaml", &["run.seed=6"]);
    for t in (20..TICKS).step_by(35) {
        to(&mut h, t);
        let mut waits = vec![];
        for q in [
            json!({"do": "story", "id": 2320.0, "tick": t - 1}),
            json!({"do": "lines", "of": "family", "id": 2320}),
            json!({"do": "lines", "of": [7, 8, 9]}),
            json!({"do": "trace", "id": 7}),
            json!({"do": "circle", "id": 2320}),
            json!({"do": "watch", "id": 2320, "from": t - 20}),
            json!({"do": "since", "from": t - 20, "people": [2320, 7], "buildings": [3], "towns": [0], "county": true}),
            json!({"do": "discover"}),
            json!({"do": "unfolding"}),
            json!({"do": "anyone", "n": 12345}),
            json!({"do": "town", "id": 0}),
        ] {
            waits.push(h.question(q.to_string()));
        }
        while !waits.is_empty() {
            for (n, a) in h.answers() {
                assert!(!a.contains("\"error\""), "{a}");
                waits.retain(|w| *w != n);
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    assert_eq!(digest(&mut h), end);
}

/// Who set out together may part on the way: a page that says where they came to means everybody it names. (East
/// Navarro, seed 19: two who had turned back for a small child were said to have come to the house that only the third
/// one reached.)
fn they_came_where_it_says(v: &View, who: &[i64]) {
    let mut said = 0;
    for &p in who {
        for of in [Of::Family(p), Of::Company(p)] {
            let page = story::lines(*v, &of, false).unwrap()["rows"].as_array().unwrap().clone();
            assert!(page.is_sorted_by_key(|r| r["tick"].as_i64()), "{p}: {page:?}");
            let (n, wrong) = story::arrivals_checked(v, &page).unwrap();
            assert!(wrong.is_empty(), "{p}: {}", wrong.join("\n"));
            said += n;
        }
        // (a story of one's own says it of those it names, and of oneself)
        let own: Vec<_> = story::beats(*v, p, false).unwrap();
        for b in own.iter().filter(|b| b.kind == "reach") {
            let came = story::came_to(v, p, b.t).unwrap();
            assert!(came.is_some_and(|c| c.0 == b.t), "{p} came to {came:?}, and not as in {b:?}");
        }
    }
    assert!(said > 20, "{said} arrivals");
}

/// What is unfolding is what the record up to then has: nobody is chosen for what becomes of them later. Of each kind
/// there are a few, and whoever has come through something is not behind all who are in danger.
fn what_unfolds_is_of_now(then: View, now: View) {
    let all = story::unfolding(then).unwrap();
    assert_eq!(all, story::unfolding(now).unwrap(), "what came later has changed it");
    let all = all["all"].as_array().unwrap().clone();
    assert!(all.len() >= 3, "{all:?}");
    let mut kinds: HashMap<&str, usize> = HashMap::new();
    for x in &all {
        let p = x["id"].as_i64().unwrap();
        let s = then.standing(p).unwrap().unwrap();
        assert!(s.alive && (!s.gone || x["kind"] == "out"), "{x}");
        assert!(x["kind"] != "ill" || s.knows_bitten, "nobody knows of it yet: {x}");
        assert!(x["since"].as_i64().unwrap() <= then.tick(), "{x}");
        let n = kinds.entry(x["kind"].as_str().unwrap()).or_default();
        *n += 1;
        assert!(*n <= 2, "{all:?}");
    }
    let tones: Vec<&str> = all.iter().map(|x| x["tone"].as_str().unwrap()).collect();
    let several: BTreeSet<&str> = tones.iter().copied().collect();
    assert_eq!(tones[..several.len()].iter().copied().collect::<BTreeSet<_>>(), several, "{tones:?}");
}

/// A camera that keeps to a family hears of all that happens to them, of each thing once, by name and not
/// before it has happened; and what somebody does not know of themselves it does not hear either.
#[test]
fn a_camera_hears_of_everything_once() {
    let (_d, _half, end) = past("watch");
    let v = end.at(END);
    let f = v.facts();
    let lead: Vec<i64> = some(&v, 30).into_iter().filter(|&p| f.members[f.hh[p as usize] as usize].len() > 2).collect();
    let (from, mut heard, mut kept) = (150, 0, 0);
    for &p in lead.iter().take(12) {
        let mut seen: HashMap<String, Value> = HashMap::new();
        for t in (from..=END).step_by(6) {
            let said = story::watch(v.then(t), p, (t - 36).max(from), None, false).unwrap();
            assert_eq!(said["people"][0]["id"], p);
            let mut now = BTreeSet::new();
            for b in said["beats"].as_array().unwrap() {
                let at = b["tick"].as_i64().unwrap();
                assert!(at < t && at >= (t - 36).max(from), "{b} at {t}");
                let key = b["key"].as_str().unwrap().to_string();
                assert!(now.insert(key.clone()), "told twice at {t}: {b}");
                let head = story::plain(b["head"].as_str().unwrap());
                assert!(!["He ", "She ", "They "].iter().any(|w| head.starts_with(w)), "of whom? {head}");
                seen.entry(key).or_insert_with(|| b.clone());
            }
        }
        // whatever big is in the stories of the family by the end was heard, by one of them or another
        for &m in &f.members[f.hh[p as usize] as usize] {
            for b in story::beats(v, m, false).unwrap().iter().filter(|b| b.t >= from && b.big && b.kind != "before") {
                kept += 1;
                let told = seen.values().any(|x| {
                    // (that a run for it has parted them is known only when they have not met again)
                    let sort = |k: &str| match k {
                        "death" | "loss" => 1,
                        "run" | "move" | "go" | "leave" | "parted" | "evacuate" | "supplies" => 2,
                        _ => 0,
                    };
                    let kind = x["kind"].as_str().unwrap();
                    // (one line of the log may be a turn for one of them and a parting for another)
                    let line = |r: &Rest| matches!(r, Rest::Line(n) if x["key"].as_str().unwrap().ends_with(&format!(" of {n}")));
                    x["tick"] == b.t && (b.rests.iter().any(line) || kind == b.kind || sort(kind) == sort(b.kind) && sort(kind) > 0)
                });
                let then: Vec<_> = seen.values().filter(|x| x["tick"] == b.t).collect();
                assert!(told, "never heard of, with {p}: {m} {} {} {}, but {then:?}", b.t, b.kind, b.head);
            }
        }
        heard += seen.len();
    }
    assert!(heard > 60 && kept > 20, "{heard} heard, {kept} big");
}
