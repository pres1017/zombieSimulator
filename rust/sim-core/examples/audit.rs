//! A long run looked over for what does not hold together (Phase 3 D audit). Reads a run's folder:
//!
//!   cargo run --release --example audit -- RUN
//!
//! Who never heard of a relative's death, families under one roof in several groups, people who go
//! back and forth between the same places, the dead who act, and how the days went.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use serde_json::{json, Value};
use sim_core::history::cursor::Cursor;
use sim_core::history::record::state;
use sim_core::observe::Event;
use sim_core::save::Store;

const M_ESCAPED: i8 = 3;

fn main() {
    let dir = std::env::args().nth(1).expect("which run?");
    let mut store = Store::open_read_only(Path::new(&dir)).unwrap();
    let end = store.restore_latest().unwrap();
    let ck = end.from.unwrap();
    let s = end.run.sim();
    let h = Arc::new(store.history(&ck).unwrap());
    let f = &h.facts;
    let per_day = f.per_day;
    let log = store.log(&ck, i64::MIN, i64::MAX).unwrap();
    let mut out = BTreeMap::<&str, Value>::new();

    // ---- how those who are left live
    {
        let up: Vec<usize> =
            (0..s.H.n as usize).filter(|&p| s.H.alive.data[p] && s.H.mode.data[p] != M_ESCAPED).collect();
        let count = |f: &dyn Fn(usize) -> bool| up.iter().filter(|&&p| f(p)).count();
        let mut doing = BTreeMap::<i8, usize>::new();
        up.iter().for_each(|&p| *doing.entry(s.H.action.data[p]).or_default() += 1);
        let mut size = HashMap::<i32, usize>::new();
        up.iter().for_each(|&p| *size.entry(s.H.group.data[p]).or_default() += 1);
        let alone = count(&|p| s.H.group.data[p] < 0 || size[&s.H.group.data[p]] == 1);
        out.insert(
            "at_the_end",
            json!({"day": (s.tick + 240) / per_day, "living": up.len(), "at_home": count(&|p| s.H.b.data[p] == s.H.home.data[p]),
                "outdoors": count(&|p| s.H.b.data[p] < 0), "in_no_group_or_alone": alone, "groups": size.len(),
                "hungry": count(&|p| s.H.hunger.data[p] > 1.0), "thirsty": count(&|p| s.H.thirst.data[p] > 0.5),
                "hurt": count(&|p| s.H.injury.data[p] > 1.0), "doing": doing, "recovery_since": s.recovery.on_tick}),
        );
    }

    // ---- the log, once through
    let mut kinds = BTreeMap::<String, usize>::new();
    let mut died = HashMap::<i64, (i64, String)>::new();
    let mut after_death = vec![];
    let mut decided = vec![0u32; f.people()];
    let mut trips = HashMap::<i64, Vec<(i64, String, i64)>>::new();
    let mut causes = BTreeMap::<String, usize>::new();
    let mut by_day = BTreeMap::<i64, usize>::new();
    // what may still be said of the dead
    let of_the_dead = ["turned", "death", "rose", "put_down_turning", "errand_end", "group_end"];
    for (n, l) in log.iter().enumerate() {
        let Some(e) = Event::read(n as u64, l) else { continue };
        *kinds.entry(e.kind.clone()).or_default() += 1;
        let a = e.says["a"].as_i64().unwrap_or(-1);
        if let Some((t, _)) = died.get(&a) {
            if *t < e.t && !of_the_dead.contains(&e.kind.as_str()) {
                after_death.push(l.clone());
            }
        }
        match e.kind.as_str() {
            "death" => {
                let c = e.says["cause"].as_str().unwrap_or("?").to_string();
                *causes.entry(c.clone()).or_default() += 1;
                *by_day.entry(e.t / per_day).or_default() += 1;
                died.insert(a, (e.t, c));
            }
            "decide" => {
                decided[a as usize] += 1;
                if let Some(b) = e.says["tgt"].as_i64().filter(|b| *b >= 0) {
                    let pick = e.says["pick"].as_str().unwrap_or("").to_string();
                    trips.entry(a).or_default().push((e.t, pick, b));
                }
            }
            _ => {}
        }
    }
    out.insert("lines", json!(log.len()));
    out.insert("kinds", json!(kinds));
    out.insert("causes", json!(causes));
    out.insert("deaths_by_day", json!(by_day));
    out.insert(
        "the_dead_who_act",
        json!({"n": after_death.len(), "first": after_death.iter().take(5).collect::<Vec<_>>()}),
    );

    // ---- the same place chosen for the same reason again and again within a day
    let mut again = BTreeMap::<String, (usize, usize, usize)>::new();
    let mut worst: Vec<(usize, i64, String, i64, i64)> = vec![];
    for (&p, v) in &trips {
        let mut by = HashMap::<(&str, i64), Vec<i64>>::new();
        for (t, pick, b) in v {
            by.entry((pick, *b)).or_default().push(*t);
        }
        for ((pick, b), ts) in by {
            let most =
                (0..ts.len()).map(|k| ts[k..].iter().take_while(|&&t| t < ts[k] + per_day).count()).max().unwrap();
            let e = again.entry(pick.to_string()).or_default();
            e.0 += 1;
            e.1 += usize::from(most >= 4);
            e.2 += usize::from(most >= 8);
            if most >= 6 {
                worst.push((most, p, pick.to_string(), b, ts[0]));
            }
        }
    }
    worst.sort_unstable_by(|a, b| b.cmp(a));
    out.insert(
        "same_choice_in_a_day",
        json!(again.iter().map(|(k, v)| (k, json!({"pairs": v.0, "4+": v.1, "8+": v.2}))).collect::<BTreeMap<_, _>>()),
    );
    out.insert("worst_loops", json!(worst.iter().take(12).collect::<Vec<_>>()));
    decided.sort_unstable();
    out.insert(
        "decisions_per_person",
        json!({"median": decided[decided.len() / 2], "p99": decided[decided.len() * 99 / 100], "max": decided.last()}),
    );

    // ---- who knows of whose death
    let knows: HashMap<i64, &Vec<i64>> = s.news.knows.0.iter().map(|x| (x.0, &x.1 .0)).collect();
    let (mut pairs, mut know, mut waiting, mut never, mut under_one_roof) = (0, 0, 0, 0, 0);
    let pending: HashSet<(i64, i64)> =
        s.news.pending.0.iter().flat_map(|(q, d)| d.0.iter().map(move |x| (*q, x.0))).collect();
    let mut some = vec![];
    for &p in died.keys() {
        for (q, tie) in f.close_to(p) {
            let qu = q as usize;
            if !s.H.alive.data[qu] || s.H.mode.data[qu] == M_ESCAPED {
                continue;
            }
            pairs += 1;
            if knows.get(&p).is_some_and(|k| k.binary_search(&q).is_ok()) {
                know += 1;
            } else {
                if pending.contains(&(q, p)) {
                    waiting += 1;
                } else {
                    never += 1;
                }
                let b = s.H.b.data[qu];
                let near = |k: &i64| s.H.alive.data[*k as usize] && s.H.b.data[*k as usize] == b;
                if b >= 0 && knows.get(&p).is_some_and(|k| k.iter().any(near)) {
                    under_one_roof += 1;
                    some.push(json!([f.person(q), tie, f.person(p), died[&p].0]));
                }
            }
        }
    }
    out.insert(
        "living_kin_of_the_dead",
        json!({"pairs": pairs, "know": know, "may_still_hear": waiting, "will_never_hear": never,
               "do_not_know_though_someone_beside_them_does": under_one_roof, "some": some.iter().take(5).collect::<Vec<_>>()}),
    );

    // ---- families under one roof, by group, through the days
    let mut split = vec![];
    let (mut parted, mut alone_by_day) = (vec![], vec![]);
    let mut c = Cursor::new(h.clone(), 0).unwrap();
    let mut long = HashMap::<(i64, i64), i64>::new();
    let mut longest = 0;
    for t in (0..=h.end()).step_by(per_day as usize / 2) {
        c.go(t).unwrap();
        let Some(fr) = c.frame() else { continue };
        let (mut same, mut apart) = (0, 0);
        let mut now = HashSet::new();
        for p in 0..f.people() {
            let r = &fr.people[p];
            if r.at < 0 || r.s & (state::DEAD | state::GONE) != 0 {
                continue;
            }
            for (q, _) in f.close_to(p as i64).into_iter().filter(|x| x.0 > p as i64 && x.1 != "household") {
                let o = &fr.people[q as usize];
                if o.at == r.at && o.s & (state::DEAD | state::GONE) == 0 {
                    let (g1, g2) = (fr.group[p], fr.group[q as usize]);
                    if g1 >= 0 && g2 >= 0 {
                        same += usize::from(g1 == g2);
                        apart += usize::from(g1 != g2);
                        if g1 != g2 {
                            now.insert((p as i64, q));
                        }
                    }
                }
            }
        }
        // children with nobody grown beside them, and whether anyone of theirs is still about
        let grown_in: HashSet<i64> = (0..f.people())
            .filter(|&p| s.H.age.data[p] >= 16 && fr.people[p].s & (state::DEAD | state::GONE) == 0)
            .map(|p| i64::from(fr.people[p].at))
            .collect();
        let (mut kids, mut lone, mut have) = (0, 0, 0);
        for p in (0..f.people()).filter(|&p| s.H.age.data[p] < 13) {
            let r = &fr.people[p];
            if r.at < 0 || r.s & (state::DEAD | state::GONE) != 0 {
                continue;
            }
            kids += 1;
            if grown_in.contains(&i64::from(r.at)) {
                continue;
            }
            lone += 1;
            let of = |q: i64| (q, &fr.people[q as usize]);
            let kin =
                f.close_to(p as i64).into_iter().filter(|x| x.1 != "household" && s.H.age.data[x.0 as usize] >= 16);
            if let Some((q, _)) = kin.map(|x| of(x.0)).find(|x| x.1.s & (state::DEAD | state::GONE) == 0) {
                have += 1;
                if parted.len() < 400 && !parted.iter().any(|x: &(i64, i64, i64)| x.1 == p as i64) {
                    parted.push((t, p as i64, q));
                }
            }
        }
        if t % per_day == 0 && (t / per_day < 15 || (t / per_day) % 10 == 0) {
            alone_by_day.push(json!([t / per_day, kids, lone, have]));
        }
        long.retain(|k, _| now.contains(k));
        now.into_iter().for_each(|k| *long.entry(k).or_default() += 1);
        longest = longest.max(long.values().copied().max().unwrap_or(0));
        if t % per_day == 0 && (t / per_day) % 10 == 0 || t == per_day {
            split.push(json!({"day": t / per_day, "same_group": same, "different_groups": apart}));
        }
    }
    out.insert(
        "children_with_nobody_grown",
        json!({"day_children_alone_of_them_with_grown_kin_alive_elsewhere": alone_by_day, "parted": parted.len(),
               "tick_child_kin": parted.iter().take(12).collect::<Vec<_>>()}),
    );
    out.insert("kin_under_one_roof", json!({"by_day": split, "longest_apart_days": longest as f64 / 2.0}));

    // ---- the first days hour by hour: out on foot day and night, and set on going but never gone
    let hour = per_day / 24;
    let (mut c, mut at) = (Cursor::new(h.clone(), 0).unwrap(), vec![]);
    for t in (0..=h.end().min(10 * per_day)).step_by(hour as usize) {
        c.go(t).unwrap();
        let Some(fr) = c.frame() else { continue };
        at.push(
            fr.people
                .iter()
                .map(|r| if r.s & (state::DEAD | state::GONE) != 0 { i32::MIN } else { r.at })
                .collect::<Vec<_>>(),
        );
    }
    let mut out_for = vec![];
    for p in 0..f.people() {
        let (mut run, mut most, mut till) = (0, 0, 0);
        for (k, row) in at.iter().enumerate() {
            run = if row[p] == -1 { run + 1 } else { 0 };
            if run > most {
                (most, till) = (run, k);
            }
        }
        if most >= 12 {
            out_for.push((most, p, till));
        }
    }
    out_for.sort_unstable_by(|a, b| b.cmp(a));
    let over = |n: i32| out_for.iter().filter(|x| x.0 >= n).count();
    out.insert("out_on_foot_without_a_break", json!({"12h+": over(12), "24h+": over(24), "48h+": over(48), "hours_person_till_hour": out_for.iter().take(8).collect::<Vec<_>>()}));
    const GO: [&str; 9] =
        ["reunite", "evacuate", "scavenge", "seek_medical", "seek_safe", "go_rural", "join", "rescue", "guard"];
    let mut stayed = HashMap::<(i64, i64), usize>::new();
    let mut of = BTreeMap::<&str, (usize, usize)>::new();
    for (&p, v) in &trips {
        for (t, pick, _) in v {
            let Some(go) = GO.iter().find(|x| *x == pick) else { continue };
            let k = (t / hour) as usize;
            if k + 3 >= at.len() || at[k][p as usize] < 0 {
                continue;
            }
            let e = of.entry(go).or_default();
            e.0 += 1;
            if (k..k + 4).all(|x| at[x][p as usize] == at[k][p as usize]) {
                e.1 += 1;
                *stayed.entry((p, t / per_day)).or_default() += 1;
            }
        }
    }
    let mut worst: Vec<_> = stayed.iter().filter(|x| *x.1 >= 4).map(|(k, n)| (*n, k.0, k.1)).collect();
    worst.sort_unstable_by(|a, b| b.cmp(a));
    out.insert("set_on_going_but_not_gone_in_3h", json!({"by_choice_all_and_not_gone": of, "4+_in_a_day": worst.len(), "times_person_day": worst.iter().take(8).collect::<Vec<_>>()}));
    println!("{}", json!(out));
}
