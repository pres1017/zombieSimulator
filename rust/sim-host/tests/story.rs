//! What is told of people (`story`): nothing but what the record has, nothing of what is to come,
//! nothing they don't know of themselves, and everything once.

use std::collections::{BTreeSet, HashMap};

use serde_json::{json, Value};
use sim_core::history::record::state;
use sim_core::history::view::Place;
use sim_core::history::{History, View, What};
use sim_core::save::Store;
use sim_host::story::{self, Beat, Of, Rest};
use sim_host::{Host, Phase};

mod common;
use common::{begin_with, digest, wait, Dir, TICKS};

const HALF: i64 = 230;
const END: i64 = 420;

fn to(h: &mut Host, t: i64) {
    h.until(t);
    wait(h, |h| h.status().tick >= t && h.status().phase == Phase::Paused);
}

/// A run in which much happens in a day and a half, and its past up to the middle and to the end.
fn past() -> (Dir, History, History) {
    let d = Dir::new("story");
    let mut h = begin_with(&d, "run", "configs/small.yaml", &["run.seed=6"]);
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
    let (_d, half, end) = past();
    let v = end.at(END);
    let f = v.facts();
    let who = some(&v, 150);
    // (all that names anyone, by its number)
    let all: Vec<(What, i64)> = (0..f.people() as i64).map(|p| (What::Person, p)).collect();
    let county = v.since(0, |k| k == "alert").unwrap();
    let log: HashMap<u64, Value> =
        v.about_any(&all, 0).unwrap().into_iter().chain(county).map(|e| (e.n, e.says)).collect();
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

    a_bite_nobody_knows_of(&v);
    lines_are_whole(&v, &who);
    ways_of_an_infection(&v, &log);
    crowds(&v);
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
    let fr = v.frame().unwrap().unwrap();
    let secret = |s: u8| s & state::INFECTED != 0 && s & (state::KNOWS_BITTEN | state::DEAD | state::GONE) == 0;
    let of: Vec<i64> = (0..fr.people.len() as i64).filter(|&p| secret(fr.people[p as usize].s)).collect();
    assert!(!of.is_empty(), "nobody has a bite they don't know of");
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

fn lines_are_whole(v: &View, who: &[i64]) {
    for &p in who {
        for of in [Of::Family(p), Of::Company(p)] {
            let l = story::lines(*v, &of, false).unwrap();
            let ids: BTreeSet<i64> = l["lanes"].as_array().unwrap().iter().map(|x| x["id"].as_i64().unwrap()).collect();
            let mut last = 0;
            let mut shown: Vec<Vec<i64>> = vec![];
            for r in l["rows"].as_array().unwrap() {
                let t = r["tick"].as_i64().unwrap();
                assert!(t >= last && t <= v.tick());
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
                shown = sides;
            }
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
            json!({"do": "discover"}),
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
