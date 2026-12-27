//! Looks through a kept run for stories worth telling: `finder DIR [MOST]`.
//! What the undead of someone close did to them, families torn apart, news that came late or never.

use std::collections::HashMap;

use sim_core::history::What;
use sim_core::save::Store;
use sim_host::runs::clock;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let most: usize = a.get(1).and_then(|n| n.parse().ok()).unwrap_or(12);
    let store = Store::open_read_only(std::path::Path::new(&a[0])).unwrap();
    let ck = store.list().unwrap().into_iter().rev().find_map(|c| c.1.ok()).expect("a save");
    let h = store.history(&ck).unwrap();
    let (v, f) = (h.now(), h.facts.clone());
    let n = |e: &sim_core::history::view::Event, k: &str| e.says[k].as_i64().unwrap_or(-1);
    // friends, by what the log says of them
    let mut bond: HashMap<(i64, i64), String> = HashMap::new();
    let mut by_house: HashMap<i32, (i64, Vec<String>)> = HashMap::new();
    let mut other: Vec<String> = vec![];
    let log = v.log(0).unwrap();
    for e in &log {
        let (x, y) = (n(e, "a"), n(e, "b"));
        match e.kind.as_str() {
            "bond" | "together" => {
                bond.insert((x.min(y), x.max(y)), e.kind.clone());
            }
            "bitten" | "scratched" if n(e, "zp") >= 0 => {
                let z = n(e, "zp");
                let kin = f.close_to(x).into_iter().find(|k| k.0 == z).map(|k| k.1);
                let house = f.hh[x as usize] == f.hh[z as usize];
                let line =
                    |tie: &str| format!("{} {} {} by {} ({tie})", clock(&f, e.t), f.person(x), e.kind, f.person(z));
                if let Some(tie) = kin {
                    let s = by_house.entry(f.hh[x as usize]).or_default();
                    s.0 += if house { 6 } else { 4 };
                    s.1.push(line(tie));
                } else if let Some(b) = bond.get(&(x.min(z), x.max(z))) {
                    other.push(line(b));
                }
            }
            "grief" if n(e, "heard") >= 0 => {
                let s = by_house.entry(f.hh[x as usize]).or_default();
                s.0 += if e.says["phone"] == true { 2 } else { 1 };
                s.1.push(format!(
                    "{} {} hears from {} that {} is dead, {} ticks late",
                    clock(&f, e.t),
                    f.person(x),
                    f.person(n(e, "heard")),
                    f.person(y),
                    n(e, "late")
                ));
            }
            "mistaken" | "shot_stranger" if e.says["outcome"] == "dead" => {
                other.push(format!("{} {} {} {}", clock(&f, e.t), f.person(x), e.kind, f.person(y)));
            }
            "went_to_turned" | "confess" | "decoy" | "put_down_turning" | "exiled" | "locked_away" | "found_child"
            | "amputation" => {
                other.push(format!(
                    "{} {} [{}] {}",
                    clock(&f, e.t),
                    f.person(x),
                    e.kind,
                    if y >= 0 { f.person(y) } else { String::new() }
                ));
            }
            _ => {}
        }
    }
    let mut all: Vec<(i64, i32, Vec<String>)> = by_house.into_iter().map(|(h, (s, l))| (s, h, l)).collect();
    all.sort_by_key(|x| (-x.0, x.1));
    for (s, hh, lines) in all.iter().take(most) {
        let of = &f.members[*hh as usize];
        let how: Vec<String> = of
            .iter()
            .map(|&p| {
                let s = v.standing(p).unwrap();
                let w = s.map_or("?", |s| {
                    if !s.alive {
                        "dead"
                    } else if s.gone {
                        "left"
                    } else {
                        "alive"
                    }
                });
                format!("{} {} {} {w}", p, f.person(p), f.age[p as usize])
            })
            .collect();
        let long = v
            .apart(i64::from(*hh), 0)
            .unwrap()
            .iter()
            .filter(|a| !a.routine && a.to.unwrap_or(v.tick()) - a.from.unwrap_or(0) >= 36)
            .count();
        println!("== {s} household {hh}, long partings {long}: {}", how.join("; "));
        lines.iter().take(12).for_each(|l| println!("     {l}"));
    }
    println!("-- others");
    other.iter().take(most * 4).for_each(|l| println!("   {l}"));
    // which bands lasted and had people of several households
    let mut groups: Vec<(usize, i64)> = vec![];
    for e in log.iter().filter(|e| e.kind == "group_formed" && e.says["kind"] != "family") {
        let g = n(e, "g");
        let m = v.about(What::Group, g, 0).unwrap().len();
        groups.push((m, g));
    }
    groups.sort_by_key(|x| std::cmp::Reverse(x.0));
    println!("-- bands (lines, group): {:?}", &groups[..groups.len().min(8)]);
}
