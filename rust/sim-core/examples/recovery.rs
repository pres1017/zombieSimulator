//! How a county gets back to ordinary life, day by day (Phase 3 D.1). Reads a run's folder, one with
//! a save a day (`zsim run DIR --every 288 --keep-days 1000`):
//!
//!   cargo run --release -p sim-core --example recovery -- RUN [LAST_DAY]
//!
//! A line of JSON for each day: who is at work and at school of those whose week has them there,
//! who is hungry or thirsty, at home or not, and what people went out for.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use serde_json::json;
use sim_core::history::cursor::Cursor;
use sim_core::history::record::state;
use sim_core::observe::Event;
use sim_core::pop::sched::{Doing, Place};
use sim_core::save::Store;
use sim_core::tick::recovery;

const M_ESCAPED: i8 = 3;

/// A place of work or a school other than their own home.
fn away_at(p: Place, home: i32) -> Option<i32> {
    matches!(p, Place::Building(b) if b != home).then_some(match p {
        Place::Building(b) => b,
        _ => -1,
    })
}
/// What people set out for because of the outbreak.
const EMERGENCY: [&str; 10] =
    ["scavenge", "seek_safe", "go_rural", "join", "raid", "evacuate", "guard", "rescue", "seek_medical", "reunite"];

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = args.next().expect("which run?");
    let last: i64 = args.next().map_or(i64::MAX, |x| x.parse().expect("a day"));
    let mut store = Store::open_read_only(Path::new(&dir)).unwrap();
    let mut saves: Vec<_> = store.list().unwrap().into_iter().filter_map(|x| x.1.ok()).collect();
    // only those the newest goes back to (a run may have been carried on from an earlier one)
    saves.sort_by_key(|c| std::cmp::Reverse(c.seq));
    let mut from = saves.first().map(|c| c.seq);
    saves.retain(|c| {
        from == Some(c.seq) && {
            from = c.parent;
            true
        }
    });
    saves.sort_by_key(|c| c.tick);
    saves.dedup_by_key(|c| c.day);
    let end = store.restore_latest().unwrap();
    let h = Arc::new(store.history(&end.from.unwrap()).unwrap());
    let per_day = h.facts.per_day;
    let pl = end.run.plans().expect("weekly plans");
    let s = end.run.sim();
    let tick_at = |day: i64, hour: f64| ((day as f64 * 1440.0 + hour * 60.0 - s.start_min) / s.dt_min) as i64;
    let mut cur = Cursor::new(h.clone(), 0).unwrap();
    for c in saves.iter().filter(|c| c.day <= last) {
        let snap = store.restore(c.seq).unwrap();
        let s = snap.run.sim();
        let here: Vec<usize> =
            (0..s.H.n as usize).filter(|&p| s.H.alive.data[p] && s.H.mode.data[p] != M_ESCAPED).collect();
        let count = |f: &dyn Fn(usize) -> bool| here.iter().filter(|&&p| f(p)).count();
        let mut line = json!({
            "day": c.day, "living": here.len(), "infected": c.infected, "dead": c.dead, "undead": c.undead,
            "hungry": count(&|p| s.H.hunger.data[p] > 1.0), "starving": count(&|p| s.H.hunger.data[p] > 3.0),
            "thirsty": count(&|p| s.H.thirst.data[p] > 0.5),
            "at_home": count(&|p| s.H.b.data[p] == s.H.home.data[p]),
            "all_clear": s.recovery.on_tick >= 0,
            "ordinary": count(&|p| recovery::ordinary(s, p)),
            "easing": count(&|p| s.H.aware.data[p] && recovery::life(s, p) == recovery::EASING),
        });
        // the middle of that day's working and school hours
        let mut at = BTreeMap::<&str, [usize; 2]>::new();
        let (mut round, mut seen) = (0, 0);
        for hour in [10.0, 14.0] {
            let t = tick_at(c.day, hour);
            if t >= h.end() || t < 0 {
                continue;
            }
            cur.go(t).unwrap();
            let Some(fr) = cur.frame() else { continue };
            let m = pl.native.week_minute_at(t);
            for (p, row) in fr.people.iter().enumerate() {
                if row.s & (state::DEAD | state::GONE) != 0 {
                    continue;
                }
                seen += 1;
                round += usize::from(row.s & state::ROUND != 0);
                let Some(b) = pl.plan_of(p, t).block_at(m) else { continue };
                let what = match b.doing {
                    Doing::Work => "work",
                    Doing::School | Doing::ExtendedCare | Doing::Childcare | Doing::College => "school",
                    _ => continue,
                };
                if let Some(b) = away_at(b.place, pl.pop.people[p].home) {
                    let e = at.entry(what).or_default();
                    e[0] += 1;
                    e[1] += usize::from(row.at == b);
                }
            }
        }
        for (k, [due, there]) in &at {
            line[k] = json!({"due": due / 2, "there": there / 2});
        }
        line["on_the_way_of_an_ordinary_day"] = json!(round as f64 / f64::from((seen > 0) as u8 * 2).max(1.0));
        // what they set out for from one midnight to the next
        let (a, b) = (tick_at(c.day, 0.0).max(0), tick_at(c.day + 1, 0.0).min(h.end()));
        let mut out = BTreeMap::<String, usize>::new();
        if b > a {
            for e in h.at(b).log(a).unwrap() as Vec<Event> {
                let k = match e.kind.as_str() {
                    "decide" => match e.says["pick"].as_str() {
                        Some(p) if EMERGENCY.contains(&p) => p.to_string(),
                        _ => continue,
                    },
                    "errand" => format!("errand_{}", e.says["what"].as_str().unwrap_or("?")),
                    "death" | "bitten" | "group_formed" | "breakdown" | "home_again" | "fetches_car"
                    | "back_to_work" | "back_to_school" | "school_reopens" | "routine_no_ride" | "set_back"
                    | "place_opens" | "place_resumes" | "place_set_back" => e.kind,
                    _ => continue,
                };
                *out.entry(k).or_default() += 1;
            }
        }
        line["events"] = json!(out);
        line["per_day"] = json!(per_day);
        println!("{line}");
    }
}
