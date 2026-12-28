//! The closing report (`story::report`): it agrees with the record, knows nothing of what is to come, and
//! keeps back how it began when that was asked for.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use sim_core::history::record::state;
use sim_core::history::view::{Area, Place};
use sim_core::history::{History, View};
use sim_core::save::Store;
use sim_host::runs::clock;
use sim_host::story::{self, Town};
use sim_host::{Host, Phase};

mod common;
use common::{begin_with, wait, Dir};

fn to(h: &mut Host, t: i64) {
    h.until(t);
    wait(h, |h| h.status().tick >= t && h.status().phase == Phase::Paused);
}

fn keep(h: &mut Host) {
    let n = h.save(Some("kept".into()));
    wait(h, |h| h.saves().iter().any(|s| s.0 == n && s.1.is_ok()));
}

fn past(d: &Dir, run: &str, t: i64) -> History {
    let store = Store::open_read_only(&d.0.join(run)).unwrap();
    let ck = store.list().unwrap().into_iter().filter_map(|c| c.1.ok()).find(|c| c.tick == t).expect("a save then");
    store.history(&ck).unwrap()
}

fn towns(v: &View) -> Vec<Town> {
    let f = v.facts();
    let mid = |a: &[f32]| f64::from(a.iter().sum::<f32>()) / a.len() as f64;
    let (x, y) = (mid(&f.b_x), mid(&f.b_y));
    vec![
        Town { name: "All of it".into(), area: Area { x, y, r: 1.0e6 } },
        Town { name: "The middle".into(), area: Area { x, y, r: 3000.0 } },
    ]
}

fn told(v: &View, followed: &[i64], closed: bool) -> Value {
    story::report(*v, "Little Tallis", &towns(v), followed, closed).unwrap()
}

fn n(v: &Value) -> usize {
    v.as_u64().unwrap_or_else(|| panic!("a number, not {v}")) as usize
}

fn thousands(n: usize) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{},{:03}", n / 1000, n % 1000)
    }
}

/// Everything that is counted in it, counted another way.
fn agrees(v: &View, r: &Value) {
    let (f, fr) = (v.facts(), v.frame().unwrap().unwrap());
    let is = |p: usize, b: u8| fr.people[p].s & b != 0;
    let all = 0..f.people();
    let dead = all.clone().filter(|&p| is(p, state::DEAD)).count();
    let gone = all.clone().filter(|&p| is(p, state::GONE) && !is(p, state::DEAD)).count();
    let c = &r["county"];
    assert_eq!((n(&c["dead"]), n(&c["gone"]), n(&c["living"])), (dead, gone, f.people() - dead - gone));
    assert!(r["headlines"][0]["text"].as_str().unwrap().contains(&thousands(dead)), "{}", r["headlines"][0]);
    // a town that is all of it has everyone in it
    let t = &r["towns"][0];
    assert_eq!((n(&t["people"]), n(&t["dead"]), n(&t["gone"])), (f.people(), dead, gone));
    let t = &r["towns"][1];
    assert_eq!(n(&t["people"]), n(&t["dead"]) + n(&t["gone"]) + n(&t["living"]));
    // the households
    let (mut whole, mut broken, mut none, mut bereaved) = (0, 0, 0, 0);
    for m in f.members.iter().filter(|m| m.len() > 1) {
        match m.iter().filter(|&&p| is(p as usize, state::DEAD)).count() {
            0 => whole += 1,
            k if k == m.len() => none += 1,
            k => (broken, bereaved) = (broken + 1, bereaved + m.len() - k),
        }
    }
    let h = &r["homes"];
    assert_eq!(
        (n(&h["whole"]), n(&h["broken"]), n(&h["none"]), n(&h["bereaved"])),
        (whole, broken, none, bereaved),
        "{h}"
    );
    for k in h["orphans"].as_array().unwrap() {
        let p = n(&k["id"]);
        let m = &f.members[f.hh[p] as usize];
        assert!(f.age[p] < 16 && !is(p, state::DEAD));
        assert!(m.iter().filter(|&&q| f.age[q as usize] >= 18).all(|&q| is(q as usize, state::DEAD)));
    }
    // what happened is told in its order, and nothing after now
    let turns = r["turns"].as_array().unwrap();
    assert!(turns.windows(2).all(|w| w[0]["tick"].as_i64() <= w[1]["tick"].as_i64()));
    assert!(turns.iter().all(|t| t["tick"].as_i64().unwrap() < v.tick()), "{turns:?} at {}", v.tick());
    // and none of it before it has happened
    let up = |t: i64| {
        let fr = v.then(t).frame().unwrap().unwrap();
        fr.undead.iter().filter(|r| r.s & (state::DEAD | state::GONE) == 0).count()
    };
    let lost = |t: i64| {
        let fr = v.then(t).frame().unwrap().unwrap();
        fr.people.iter().filter(|r| r.s & state::DEAD != 0).count()
    };
    for t in turns {
        let (at, text) = (t["tick"].as_i64().unwrap(), t["text"].as_str().unwrap());
        let said = |after: &str| -> usize {
            let n = text.split(after).nth(1).unwrap().split([' ', '.']).next().unwrap();
            n.replace(',', "").parse().unwrap()
        };
        match t["kind"].as_str().unwrap() {
            "worst" => {
                let six = lost(at + 1) - lost((at + 1 - f.per_day / 4).max(0));
                assert_eq!(said("over. "), six, "{text}");
            }
            "peak" => {
                assert_eq!(up(at + 1), said(": "), "{text}");
                for then in (1..=v.tick()).step_by(5) {
                    assert!(up(then) <= said(": "), "more of them at {then}: {text}");
                }
            }
            "last_down" => {
                let fell = v.undead_fell().unwrap().iter().map(|x| x.1).max();
                assert!(fell == Some(at) && up(at + 1) == 0, "{text}");
                // (or as somebody turned)
                let kills = v.since(at, |k| k == "kill" || k == "put_down_turning").unwrap();
                assert!(kills.iter().any(|e| e.t == at && e.says["a"] == t["who"]), "{text}");
            }
            _ => {}
        }
    }
    if r["told"] == false {
        return;
    }
    // whoever is up, or was, had it; and all of them come from somebody or are the first
    let s = &r["spread"];
    let steps: usize = s["generations"].as_array().unwrap().iter().map(n).sum();
    assert_eq!(steps, n(&s["had_it"]));
    let rose = all.filter(|&p| v.undead_of(p as i64).unwrap().is_some()).count();
    assert!(n(&s["had_it"]) >= rose, "{rose} got up, {} had it", s["had_it"]);
    let way = s["longest"].as_array().unwrap();
    assert_eq!(way.len(), s["generations"].as_array().unwrap().len(), "the longest way is as long as it went");
    // each of them was up, or had only just died, when the next one had it from them
    for w in way.windows(2) {
        let q = w[0]["id"].as_i64().unwrap();
        let outside = v.since(0, |k| k == "turned_outside").unwrap();
        let outside = outside.iter().find(|e| e.says["a"] == q).map(|e| e.t);
        let up = v.undead_of(q).unwrap().map(|u| u.1).or(outside).expect("whoever gave it was up");
        assert!(up <= v.tick(), "{w:?}");
    }
    let of: BTreeSet<_> = way.iter().map(|x| n(&x["id"])).collect();
    assert_eq!(of.len(), way.len(), "nobody twice");
}

fn bytes(text: &str) -> Vec<u8> {
    let of = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let bits = |c: &[u8]| c.iter().fold(0u32, |n, &c| n << 6 | if c == b'=' { 0 } else { u32::from(of(c)) });
    let pad = text.bytes().rev().take_while(|&c| c == b'=').count();
    let mut out: Vec<u8> = text.as_bytes().chunks(4).flat_map(|c| bits(c).to_be_bytes()[1..].to_vec()).collect();
    out.truncate(out.len() - pad);
    out
}

/// The county played back: at every so many steps it has the undead where the record has them, and
/// a square is as dark as the undead were there long.
fn plays_back(v: &View, squares_at_least: usize) {
    let r = story::playback(*v, true).unwrap();
    let (across, cell) = (n(&r["across"]), r["cell"].as_f64().unwrap());
    let (from, step) = (r["from"].as_i64().unwrap(), r["step"].as_i64().unwrap());
    let f = v.facts();
    let square = |b: i32, x: i16, y: i16| {
        let m = |c: i16| (f64::from(c) + 0.5) * 10.0;
        let (x, y) = if b >= 0 { (f.b_x[b as usize].into(), f.b_y[b as usize].into()) } else { (m(x), m(y)) };
        (y / cell) as usize * across + (x / cell) as usize
    };
    let data = bytes(r["data"].as_str().unwrap());
    let steps = r["undead"].as_array().unwrap().len();
    let (mut at, mut squares) = (0, vec![(0u8, 0u8); across * across]);
    let mut seen = 0;
    // (how long, counted at the steps that are looked at alone)
    let mut looked = std::collections::HashMap::<usize, u32>::new();
    for k in 0..steps {
        let many = u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize;
        for c in data[at + 4..at + 4 + 4 * many].chunks(4) {
            let i = usize::from(u16::from_le_bytes([c[0], c[1]]));
            assert!(c[2] >= squares[i].0, "a square gets lighter");
            squares[i] = (c[2], c[3]);
        }
        at += 4 + 4 * many;
        let then = (from + (k as i64 + 1) * step).min(r["to"].as_i64().unwrap());
        if k % 7 != 0 && k + 1 != steps {
            continue;
        }
        let fr = v.then(then).frame().unwrap().unwrap();
        let up: Vec<_> = fr.undead.iter().filter(|r| r.s & (state::DEAD | state::GONE) == 0).collect();
        assert_eq!(n(&r["undead"][k]), up.len(), "step {k}");
        assert_eq!(n(&r["dead"][k]), fr.people.iter().filter(|r| r.s & state::DEAD != 0).count(), "step {k}");
        let there: BTreeSet<_> = up.iter().map(|r| square(r.at, r.x, r.y)).collect();
        let shown: BTreeSet<_> = (0..squares.len()).filter(|&i| squares[i].1 > 0).collect();
        assert_eq!(shown, there, "step {k}");
        there.iter().for_each(|&i| *looked.entry(i).or_default() += 1);
        seen = seen.max(there.len());
    }
    assert_eq!(at, data.len());
    assert!(seen >= squares_at_least, "no undead: nothing tested");
    for (i, times) in looked {
        // (it was there at the end of each of those steps, so for that many ticks at least)
        assert!(squares[i].0 >= story::shade(times, f.tick_min), "{i}: {} for {times}", squares[i].0);
    }
}

/// While it goes on; told of then from later as it was told then; and once a county has got through it.
#[test]
fn it_agrees_with_the_record() {
    let d = Dir::new("report");
    // (the state is quick to call it contained)
    let soon =
        ["recovery.min_days=1", "recovery.calm_days=1", "recovery.free_dead_min=9999", "recovery.bitten_max=9999"];
    let sets = [&["run.seed=6", "run.origin=closed_doors", "infection.first_cases=5"], &soon[..]].concat();
    let mut h = begin_with(&d, "run", "configs/small.yaml", &sets);
    to(&mut h, 200);
    keep(&mut h);
    assert!(h.status().outcome.is_none());
    let mut end = 200;
    while h.status().outcome.is_none() {
        end += 144;
        assert!(end < 1200, "never called contained");
        to(&mut h, end);
    }
    assert_eq!(h.status().outcome, Some("recovered"));
    keep(&mut h);
    drop(h);

    let (half, all) = (past(&d, "run", 200), past(&d, "run", end));
    let who = [3, 500, 7000];
    let (then, now) = (told(&half.at(200), &who, false), told(&all.at(end), &who, false));
    assert_eq!(told(&all.at(end).then(200), &who, false), then, "what is to come is in it");
    agrees(&half.at(200), &then);
    agrees(&all.at(end), &now);
    plays_back(&half.at(200), 3);
    plays_back(&all.at(end), 3);
    assert_eq!((&then["outcome"], &now["outcome"]), (&json!("open"), &json!("recovered")));
    let ids: Vec<_> = now["people"].as_array().unwrap().iter().map(|p| p["id"].as_i64().unwrap()).collect();
    assert_eq!(ids, who);
    assert_eq!(now["began"]["origin"], "closed_doors");
    let first: Vec<_> = now["began"]["people"].as_array().unwrap().iter().collect();
    assert_eq!(first.len(), 5, "all who had it when it began: {first:?}");
    assert_eq!(n(&now["spread"]["generations"][0]), 5);
}

/// It dies out by itself, and somebody puts the last of them down: said only once it is over, of the
/// tick it happened in.
#[test]
fn somebody_puts_the_last_down() {
    let d = Dir::new("last");
    let mut h = begin_with(&d, "run", "configs/small.yaml", &["run.seed=6", "run.origin=patient_zero"]);
    let mut end = 0;
    while h.status().outcome.is_none() {
        end += 144;
        assert!(end < 1000, "it goes on");
        to(&mut h, end);
    }
    assert_eq!(h.status().outcome, Some("zombies_gone"));
    keep(&mut h);
    drop(h);
    let all = past(&d, "run", end);
    let r = told(&all.at(end), &[], false);
    agrees(&all.at(end), &r);
    let is = |r: &Value| r["turns"].as_array().unwrap().iter().find(|t| t["kind"] == "last_down").cloned();
    let t = is(&r).expect("who put the last of them down")["tick"].as_i64().unwrap();
    assert!(is(&told(&all.at(t + 1), &[], false)).is_none(), "nobody can say yet that it was the last");
}

/// The man in the ambulance is one of those it began with from the moment he is brought in, whether the run
/// starts with that or it comes later.
#[test]
fn the_first_patient_counts() {
    let d = Dir::new("patient");
    for (run, after, t) in [("at-once", "0", 1), ("later", "60", 14)] {
        let after = format!("run.outbreak_after_min={after}");
        let mut h = begin_with(&d, run, "configs/small.yaml", &["run.seed=6", "infection.first_cases=3", &after]);
        to(&mut h, t);
        keep(&mut h);
        drop(h);
        let all = past(&d, run, t);
        let r = told(&all.at(t), &[], true);
        agrees(&all.at(t), &r);
        let b = &r["began"];
        assert_eq!((&b["origin"], b["people"].as_array().unwrap().len()), (&json!("emergency_room"), 3), "{b}");
        assert_eq!((&r["spread"]["had_it"], &r["spread"]["generations"]), (&json!(3), &json!([3])));
        assert!(b["text"].as_str().unwrap().ends_with("with a bite. 2 more were at home with theirs."), "{b}");
        let patient = b["people"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| b["text"].as_str().unwrap().starts_with(p["name"].as_str().unwrap()));
        let trace = story::trace(all.at(t), patient.expect("the patient")["id"].as_i64().unwrap(), true).unwrap();
        assert_eq!(trace["back"][0]["text"], "One of the first cases");
    }
}

/// Of a shift it says that they went home only of those who did.
#[test]
fn a_shift_goes_home_when_it_does() {
    let d = Dir::new("shift");
    let mut h =
        begin_with(&d, "run", "configs/small.yaml", &["run.seed=1", "run.origin=one_shift", "infection.first_cases=6"]);
    to(&mut h, 160);
    keep(&mut h);
    drop(h);
    let all = past(&d, "run", 160);
    let mut went = vec![];
    for t in [1, 20, 60, 160] {
        let v = all.at(t);
        let b = &told(&v, &[], true)["began"];
        let home = |p: i64| Place::Building(v.facts().home[p as usize].into());
        let who = b["people"].as_array().unwrap().iter().map(|p| p["id"].as_i64().unwrap());
        let n = who.filter(|&p| (1..=t).any(|k| v.then(k).standing(p).unwrap().unwrap().place == home(p))).count();
        let text = b["text"].as_str().unwrap();
        let tail = match n {
            0 => " carried a bite.".to_string(),
            6 => " carried a bite, and went home with it.".into(),
            n => format!(" carried a bite. {n} went home with it."),
        };
        assert!(text.starts_with("6 people on one shift at ") && text.ends_with(&tail), "{text} at {t}: {n}");
        went.push(n);
    }
    assert!(went[0] == 0 && went[3] > 0, "{went:?}");
}

/// Where one asked not to be told: neither the news nor the report nor anybody's card says it, until it
/// is over or the book is closed.
#[test]
fn a_riddle_stays_one() {
    let d = Dir::new("riddle");
    let mut h =
        begin_with(&d, "run", "configs/small.yaml", &["run.seed=3", "run.origin=surprise", "infection.first_cases=6"]);
    to(&mut h, 2);
    let news: Vec<String> = h.news().into_iter().map(|n| n.text).collect();
    assert!(!news.iter().any(|t| t.contains("bite") || t.contains("carr") || t.contains("walk in")), "{news:?}");
    keep(&mut h);
    drop(h);
    let all = past(&d, "run", 2);
    let v = all.at(2);
    let r = told(&v, &[], false);
    assert_eq!(r["told"], false);
    assert!(r["began"].is_null() && r["spread"].is_null() && r["turns"].as_array().unwrap().is_empty(), "{r}");
    assert!(story::playback(v, false).unwrap()["data"].is_null(), "the map shows where it began");
    assert!(story::playback(v, true).unwrap()["data"].is_string());
    let r = told(&v, &[], true);
    let origin = r["began"]["origin"].as_str().unwrap();
    assert!(sim_core::tick::origin::ORIGINS.contains(&origin), "{origin}");
    // (those it began with have it, and nobody can say so)
    let firsts = r["began"]["people"].as_array().unwrap();
    for p in firsts {
        let t = story::trace(v, p["id"].as_i64().unwrap(), false).unwrap();
        assert!(origin == "emergency_room" || t["back"].as_array().unwrap().is_empty(), "{t}");
    }
    assert!(!firsts.is_empty() || origin == "county_line");
}

/// Twelve people leave together, one of them with a bite, who turns on the road and bites all the others.
/// They count: among those who died in those hours, on the map as it is played back, and as a chain from the
/// one who carried it out. Saved in the middle and gone on with, it is the same.
#[test]
fn a_bite_carried_out_is_counted() {
    let d = Dir::new("road");
    let sets = [
        "run.seed=6",
        "run.origin=patient_zero",
        "evacuation.companion_chance=1",
        "evacuation.incident_chance=0",
        "infection.timer_median_min=60",
        "infection.timer_max_min=120",
    ];
    let mut h = begin_with(&d, "run", "configs/small.yaml", &sets);
    to(&mut h, 2);
    keep(&mut h);
    h.stop(false);
    wait(&h, Host::ended);
    let mut store = Store::open(&d.0.join("run")).unwrap();
    let mut r = store.restore_latest().unwrap().run;
    const ESCAPED: i8 = 3;
    let first = r.sim().patient_zero;
    let party: Vec<i64> = {
        let h = &r.sim().H;
        let fit = |p: &usize| h.age.data[*p] >= 25 && h.b.data[*p] == h.home.data[*p] && *p as i64 != first;
        (0..h.n as usize).filter(fit).step_by(97).take(12).map(|p| p as i64).collect()
    };
    let s = &mut r.snap.sim;
    let (tick, name) = (s.tick, s.world.exits[0].name.clone());
    for &p in &party {
        let pu = p as usize;
        s.b_occ.data[s.H.b.data[pu] as usize] -= 1;
        (s.H.mode.data[pu], s.H.b.data[pu], s.H.escaped_tick.data[pu]) = (ESCAPED, -1, tick as i32);
        s.evacuation.departures.0.push((p, (tick, name.clone(), party.clone())));
    }
    let sick = party[0];
    s.H.infected.data[sick as usize] = true;
    (s.H.bitten_tick.data[sick as usize], s.H.turn_tick.data[sick as usize]) = (tick as i32, tick as i32 + 6);
    s.evacuation.queue.push((tick + 6, "turn".into(), sick, tick));
    s.evacuation.queue.sort();
    r.run_ticks(10, "day").unwrap();
    store.checkpoint(&mut r, None).unwrap();
    let mut again = store.restore_latest().unwrap().run;
    for r in [&mut r, &mut again] {
        r.run_ticks(90, "day").unwrap();
    }
    assert!(r.snapshot().encode("t").unwrap() == again.snapshot().encode("t").unwrap(), "another run once saved");
    store.checkpoint(&mut again, None).unwrap();
    let end = again.sim().tick;
    drop(store);

    let all = past(&d, "run", end);
    let v = all.at(end);
    let turned = v.since(0, |k| k == "turned_outside").unwrap();
    assert_eq!(turned.len(), 12, "all of them turn");
    let r = told(&v, &party[..2], true);
    agrees(&v, &r);
    plays_back(&v, 0);
    let worst = r["turns"].as_array().unwrap().iter().find(|t| t["kind"] == "worst").expect("twelve in six hours");
    // (how many, `agrees` has held against the frames)
    assert!(worst["tick"].as_i64().unwrap() >= turned.iter().map(|e| e.t).max().unwrap(), "{worst}");
    // (nothing says where the one who carried it out had it from; the others had it from there)
    let chain: Vec<_> = r["people"][1]["chain"].as_array().unwrap().iter().map(|p| p["id"].as_i64().unwrap()).collect();
    assert_eq!(chain, [party[1], sick]);
    assert_eq!(r["people"][0]["reached"], 11);
    // when it was, and no more of a beginning than the record has
    let (sick_, other) = (&r["people"][0], &r["people"][1]);
    assert_eq!((&sick_["first"], &other["first"]), (&json!(false), &json!(false)));
    for (p, x) in [(sick, sick_), (party[1], other)] {
        let t = turned.iter().find(|e| e.says["a"] == p).unwrap().t;
        let at = clock(v.facts(), t);
        let (day, hour) = at.split_once(", ").unwrap();
        let says = x["state"].as_str().unwrap();
        assert!(says.starts_with("Turned beyond the county line at ") && says.contains(hour), "{says}, at {at}");
        assert!(says.contains(&day.to_lowercase()) || clock(v.facts(), end).starts_with(day), "{says}, at {at}");
        let own = story::beats(v, p, false).unwrap();
        let end = own.iter().find(|b| b.kind == "death").expect("the end of their story");
        assert_eq!(end.t, t);
        assert!(end.head.contains("turns, beyond the county line"), "{}", end.head);
    }
    let t = story::trace(v, sick, true).unwrap();
    assert_eq!((&t["reached"], &t["turned"], t["on"].as_array().unwrap().len()), (&json!(11), &json!(11), 11), "{t}");
    let b = &t["back"][0];
    assert!(b["text"].as_str().unwrap().contains("not in the record") && b["clock"] != "", "{b}");
    let t = story::trace(v, party[1], false).unwrap();
    assert!(t["back"][0]["text"].as_str().unwrap().contains("on the road out of the county"), "{t}");
}

/// A town that opens, shuts again and opens once more: the report says how it is now, and since when.
#[test]
fn a_town_is_as_it_was_last() {
    let d = Dir::new("doors");
    let sets = ["run.seed=6", "run.outbreak=false", "recovery.place_days=1", "recovery.place_days_alone=1"];
    let mut h = begin_with(&d, "run", "configs/small.yaml", &sets);
    to(&mut h, 2);
    keep(&mut h);
    h.stop(false);
    wait(&h, Host::ended);
    let mut store = Store::open(&d.0.join("run")).unwrap();
    let mut r = store.restore_latest().unwrap().run;
    // (nothing has happened here, but the alert has been given)
    r.snap.sim.alert_tick = r.sim().tick;
    // the town most people live in, and two of them
    let t = r.sim().world.towns.iter().max_by_key(|t| t.pop).unwrap().clone();
    let area = Area { x: t.x, y: t.y, r: 1500.0 };
    let two: Vec<usize> = {
        let s = r.sim();
        let h = &s.H;
        let near = |b: i32| {
            b >= 0
                && (f64::from(s.world.b.x.data[b as usize]) - t.x).hypot(f64::from(s.world.b.y.data[b as usize]) - t.y)
                    < 300.0
        };
        let fit = |p: &usize| h.alive.data[*p] && !h.infected.data[*p] && near(h.b.data[*p]) && near(h.home.data[*p]);
        (0..h.n as usize).filter(fit).take(2).collect()
    };
    let mut on = |r: &mut sim_core::tick::Run, kind: &str| {
        for _ in 0..4 * 288 {
            let of = r.run_ticks(1, "day").unwrap().into_iter().flat_map(|x| x.events);
            let of: Vec<Value> = of.map(|e| serde_json::from_str(e.as_ref()).unwrap()).collect();
            if of.iter().any(|e| e["k"] == kind && e["place"] == t.name.as_str()) {
                r.run_ticks(1, "day").unwrap();
                let tick = r.sim().tick;
                store.checkpoint(r, None).unwrap();
                return tick;
            }
        }
        panic!("no {kind}");
    };
    let mut at = vec![(on(&mut r, "place_opens"), "Open again since ")];
    let hurt = |r: &mut sim_core::tick::Run, is: bool| {
        let s = &mut r.snap.sim;
        for &p in &two {
            s.H.infected.data[p] = is;
            (s.H.bitten_tick.data[p], s.H.turn_tick.data[p]) = if is { (s.tick as i32, 1_000_000) } else { (-1, -1) };
        }
    };
    hurt(&mut r, true);
    at.push((on(&mut r, "place_set_back"), "Shut again since "));
    hurt(&mut r, false);
    at.push((on(&mut r, "place_opens"), "Open again since "));
    drop(store);
    let all = past(&d, "run", at.last().unwrap().0);
    let mut said = vec![];
    for &(tick, says) in &at {
        let v = all.at(tick);
        let r = story::report(v, "Little Tallis", &[Town { name: t.name.clone(), area }], &[], false).unwrap();
        let word = r["towns"][0]["word"].as_str().unwrap().to_string();
        let day = clock(v.facts(), tick - 2);
        assert_eq!(word, format!("{says}{}", day.split(',').next().unwrap()), "at {tick}");
        said.push(word);
    }
    assert!(said[0] != said[2], "{said:?}");
}

/// A county that everybody has left or died in.
#[test]
fn nobody_is_left() {
    let d = Dir::new("empty");
    let mut h = begin_with(&d, "run", "configs/small.yaml", &["run.seed=6"]);
    to(&mut h, 100);
    keep(&mut h);
    h.stop(false);
    wait(&h, Host::ended);
    let mut store = Store::open(&d.0.join("run")).unwrap();
    let mut r = store.restore_latest().unwrap().run;
    const ESCAPED: i8 = 3;
    // (for an hour, since who was in a car then still arrives)
    for _ in 0..12 {
        let hu = &mut r.snap.sim.H;
        for p in 0..hu.n as usize {
            if hu.alive.data[p] {
                (hu.mode.data[p], hu.b.data[p]) = (ESCAPED, -1);
            }
        }
        r.run_ticks(1, "day").unwrap();
    }
    while r.sim().tick < 300 {
        r.run_ticks(1, "day").unwrap();
    }
    assert_eq!(r.outcome(), Some("wiped_out"));
    store.checkpoint(&mut r, None).unwrap();
    drop(store);
    let all = past(&d, "run", 300);
    let r = told(&all.at(300), &[], false);
    agrees(&all.at(300), &r);
    assert_eq!((&r["outcome"], &r["county"]["living"]), (&json!("wiped_out"), &json!(0)));
    assert_eq!(r["headlines"][0]["head"], "Nobody is left in Little Tallis");
}
