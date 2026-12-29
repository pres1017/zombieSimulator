//! Tells the story of someone in a kept run, or says who has a name (`story DIR NAME`): `story DIR ID [TICK] [story|family|company|these|circle|trace|horde|bonds|watch [FROM]|since [FROM]|unfolding|record [FROM]] [ID..]`.

use sim_core::save::Store;
use sim_host::story;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let store = Store::open_read_only(std::path::Path::new(&a[0])).unwrap();
    let ck = store.list().unwrap().into_iter().rev().find_map(|c| c.1.ok()).expect("a save");
    let h = store.history(&ck).unwrap();
    let Ok(id) = a[1].parse::<i64>() else {
        let f = h.at(h.end()).facts();
        for p in (0..f.people() as i64).filter(|&p| f.person(p).contains(&a[1])) {
            let of: Vec<_> = f.members[f.hh[p as usize] as usize].iter().map(|&q| (q, f.person(q))).collect();
            println!("{p} {} {} {of:?}", f.person(p), f.age[p as usize]);
        }
        return;
    };
    let v = h.at(a.get(2).and_then(|t| t.parse().ok()).unwrap_or(h.end()));
    match a.get(3).map(String::as_str) {
        Some(what @ ("family" | "company" | "these")) => {
            let of = match what {
                "family" => story::Of::Family(id),
                "company" => story::Of::Company(id),
                _ => story::Of::These(a[1..2].iter().chain(&a[4..]).map(|p| p.parse().unwrap()).collect()),
            };
            let v = story::lines(v, &of, false).unwrap();
            if a.iter().any(|x| x == "json") {
                println!("{v}");
                return;
            }
            println!("{} | {} | {} | {}", v["title"], v["sub"], v["state"], v["clock"]);
            for r in v["rows"].as_array().unwrap() {
                let text = |k: &str| story::plain(r[k].as_str().unwrap());
                println!(
                    "{} {}  [{}] {}. {}  {} by {}",
                    text("day"),
                    text("hour"),
                    text("kind"),
                    text("head"),
                    text("note"),
                    r["sides"],
                    r["by"]
                );
            }
        }
        Some("discover") => {
            for x in story::discover(v, None).unwrap()["all"].as_array().unwrap() {
                println!("{} {} {} [{}] {}. {}", x["id"], x["name"], x["age"], x["kind"], x["text"], x["more"]);
            }
        }
        Some("unfolding") => {
            let began = std::time::Instant::now();
            let all = story::unfolding(v).unwrap();
            println!("== {} {:.1} ms", v.facts().clock(v.tick()), began.elapsed().as_secs_f64() * 1e3);
            for x in all["all"].as_array().unwrap() {
                println!(
                    "{} {} [{} {}] {}. {} ({})",
                    x["much"], x["id"], x["kind"], x["tone"], x["text"], x["more"], x["clock"]
                );
            }
        }
        // (as a camera would hear it that keeps to them, tick by tick, up to TICK)
        Some("watch") => {
            let from: i64 = a.get(4).and_then(|t| t.parse().ok()).unwrap_or(0);
            let mut seen = std::collections::BTreeSet::new();
            let (mut most, mut all) = (0.0f64, 0.0);
            for t in from + 1..=v.tick() {
                let began = std::time::Instant::now();
                let said = story::watch(v.then(t), id, (t - 36).max(from), None, false).unwrap();
                let took = began.elapsed().as_secs_f64() * 1e3;
                (most, all) = (most.max(took), all + took);
                for b in said["beats"].as_array().unwrap() {
                    let text = |k: &str| story::plain(b[k].as_str().unwrap());
                    if seen.insert(text("key")) {
                        let why: Vec<_> =
                            b["why"].as_array().unwrap().iter().map(|w| story::plain(w.as_str().unwrap())).collect();
                        let big = if b["big"] == true { "**" } else { "" };
                        println!(
                            "at {t}: {} {} {} [{}] {big}{}{big} | {} | {}",
                            b["who"],
                            text("day"),
                            text("hour"),
                            text("kind"),
                            text("head"),
                            why.join(". "),
                            text("know")
                        );
                    }
                }
            }
            println!("{:.1} ms at the longest, {:.1} ms in the mean", most, all / (v.tick() - from).max(1) as f64);
        }
        // (what happened to them and to the county from FROM on)
        Some("since") => {
            let from: i64 = a.get(4).and_then(|t| t.parse().ok()).unwrap_or(0);
            let of = [story::Kept::Person(id), story::Kept::Building(v.facts().home[id as usize].into())];
            let began = std::time::Instant::now();
            let s = story::since(v, &of, from, true, false).unwrap();
            println!("{:.1} ms", began.elapsed().as_secs_f64() * 1e3);
            let began = std::time::Instant::now();
            story::since(v, &of[..1], v.tick() - 1, false, false).unwrap();
            println!("{:.1} ms for the last tick of one", began.elapsed().as_secs_f64() * 1e3);
            println!("{s:#}");
        }
        Some("circle") => {
            let c = story::circle(v, id, false).unwrap();
            println!("{} | {} | {} | {}", c["title"], c["sub"], c["state"], c["clock"]);
            for g in c["groups"].as_array().unwrap() {
                println!("== {} | {} | {} more", g["head"], g["note"], g["more"]);
                for r in g["rows"].as_array().unwrap() {
                    let of = [&r["name"], &r["age"], &r["is"], &r["how"], &r["variant"], &r["status"], &r["unknown"]];
                    println!("   {}", of.map(|x| x.as_str().map_or(x.to_string(), Into::into)).join(" | "));
                }
            }
        }
        Some("bonds") => {
            let h = story::horde(v, id).unwrap();
            println!("{} undead, {}", h["n"], h["where"]);
            for b in h["bonds"].as_array().unwrap() {
                println!("== {} [{}]", b["head"], b["kind"]);
                for w in b["who"].as_array().unwrap() {
                    let x = &h["each"][w["at"].as_u64().unwrap() as usize];
                    println!("   {} | {} | {} | {}", x["name"], x["age"], w["is"], x["variant"]);
                }
            }
        }
        Some("horde") => println!("{}", story::horde(v, id).unwrap()),
        // (on the pages of so many families: does everybody named come to where the page says they do?)
        Some("claims") => {
            let many: usize = a.get(4).and_then(|n| n.parse().ok()).unwrap_or(300);
            let f = v.facts();
            let (mut said, mut wrong) = (0, 0);
            for p in (0..f.people() as i64).step_by((f.people() / many).max(1)) {
                let mut rows = vec![];
                for of in [story::Of::Family(p), story::Of::Company(p)] {
                    rows.extend(story::lines(v, &of, false).unwrap()["rows"].as_array().unwrap().clone());
                }
                for b in story::beats(v, p, false).unwrap() {
                    let went = b.head.split(" without ").next().unwrap_or_default();
                    let of_them =
                        went.split(' ').any(|w| ["She", "He", "she", "he", "him", "her", "him,", "her,"].contains(&w));
                    let head =
                        if of_them || b.head.contains("whole family") { format!("{went} <{p}|>") } else { went.into() };
                    rows.push(serde_json::json!({"tick": b.t, "head": head, "note": b.why.join(". "), "who": [p]}));
                }
                for r in &rows {
                    for (who, b) in story::arrivals_said(r) {
                        said += 1;
                        let t = r["tick"].as_i64().unwrap();
                        let came = |q: i64| story::came_to(&v, q, t).unwrap().map(|x| x.1);
                        let not: Vec<_> =
                            who.into_iter().filter(|&q| came(q).is_none_or(|x| b.is_some_and(|b| b != x))).collect();
                        if !not.is_empty() {
                            wrong += 1;
                            println!("{p} [{t}] {} | {} | not {not:?}", r["head"], r["note"]);
                        }
                    }
                }
            }
            println!("{wrong} of {said} arrivals are told of somebody who did not come there");
        }
        // what the record has of them from tick FROM on, as it stands there
        Some("record") => {
            let from = a.get(4).and_then(|t| t.parse().ok()).unwrap_or(0);
            for e in v.about(sim_core::history::What::Person, id, from).unwrap() {
                println!("{} {} {}", e.t, e.kind, e.says);
            }
        }
        Some("trace") => println!("{:#}", story::trace(v, id, false).unwrap()),
        _ => {
            let v = story::story(v, id, false).unwrap();
            if a.iter().any(|x| x == "json") {
                println!("{v}");
                return;
            }
            println!("{} | {} | {}", v["title"], v["sub"], v["state"]);
            for p in v["people"].as_array().unwrap() {
                println!("   {} {} {} {} unknown={}", p["name"], p["tie"], p["how"], p["note"], p["unknown"]);
            }
            for b in v["beats"].as_array().unwrap() {
                let text = |k: &str| story::plain(b[k].as_str().unwrap());
                let why: Vec<String> =
                    b["why"].as_array().unwrap().iter().map(|w| story::plain(w.as_str().unwrap())).collect();
                let big = if b["big"] == true { "**" } else { "" };
                println!(
                    "{} {}  [{}] {big}{}{big}. {}. ({})",
                    text("day"),
                    text("hour"),
                    text("kind"),
                    text("head"),
                    why.join(". "),
                    text("know")
                );
            }
        }
    }
}
