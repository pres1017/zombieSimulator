//! People who live alone and whom they went through it with, the fullest first; and the crowds of the
//! undead at the end: `company DIR`.

use std::collections::HashSet;

use sim_core::save::Store;
use sim_host::story::{self, Of};

fn main() {
    let dir = std::env::args().nth(1).unwrap();
    let store = Store::open_read_only(std::path::Path::new(&dir)).unwrap();
    let ck = store.list().unwrap().into_iter().rev().find_map(|c| c.1.ok()).expect("a save");
    let h = store.history(&ck).unwrap();
    let (v, f) = (h.now(), h.facts.clone());
    let alone: Vec<i64> = f.members.iter().filter(|m| m.len() == 1).map(|m| m[0]).collect();
    let mut all = vec![];
    let (mut some, t) = (0, std::time::Instant::now());
    for &p in alone.iter().step_by(2) {
        let c = story::company(v, p).unwrap();
        some += usize::from(!c.is_empty());
        if c.len() < 2 {
            continue;
        }
        let l = story::lines(v, &Of::Company(p), false).unwrap();
        let rows = l["rows"].as_array().unwrap();
        let of = |k: &str| rows.iter().filter(|r| r["kind"] == k && !r["by"].is_null()).count();
        let score = of("bitten") * 5
            + of("news") * 3
            + rows.iter().filter(|r| r["kind"] == "parted").count().min(5)
            + of("met").min(5);
        all.push((score, p, c.len(), rows.len()));
    }
    println!(
        "{} live alone; {some} of {} looked at have company; {:?}",
        alone.len(),
        alone.len().div_ceil(2),
        t.elapsed()
    );
    all.sort_by_key(|x| std::cmp::Reverse(x.0));
    for x in all.iter().take(10) {
        println!("  score {} {} {} company {} rows {}", x.0, x.1, f.person(x.1), x.2, x.3);
    }
    let fr = v.frame().unwrap().unwrap();
    let mut seen: HashSet<i64> = HashSet::new();
    let mut packs = vec![];
    for z in 0..fr.undead.len() as i64 {
        if fr.undead[z as usize].s & sim_core::history::record::state::DEAD != 0 || seen.contains(&z) {
            continue;
        }
        let of = v.pack_of(z).unwrap();
        seen.extend(of.iter().copied());
        packs.push((of.len(), z));
    }
    packs.sort_by_key(|x| std::cmp::Reverse(x.0));
    println!("crowds: {:?}", &packs[..packs.len().min(24)]);
}
