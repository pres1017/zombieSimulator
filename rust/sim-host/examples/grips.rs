//! What becomes of whoever the undead have hold of (Phase 5C):
//!
//!   cargo run --release -p sim-host --example grips -- SEVERITY TICKS SEED ...
//!
//! East Navarro as the app begins it. For each seed one line: how many are dead and how many undead there are at the
//! end; how often somebody was caught; how each grip ended; how many were still held when their fight was over; how
//! many rounds the fights had after the fourth; how many people others got free who were alive when it was over; how
//! many fights came to the very last round there can be, and, which is not the same, who died in it.
//! --set=KEY=VALUE, as often as wanted, tries something out (`encounter.held_hurt=0.5`).
//! With --blows also every blow, as a trace to compare. It only reads what the engine has written down.
//!
//!   ... --example grips -- --run=DIR TICKS [--blows]
//!
//! The same for so many ticks of a run that is kept in DIR, as this engine carries it on (in a copy: DIR is as it was).
//! --keep=DIR with a new one: its last tick is kept there.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use sim_core::tick::blows::{Came, Clash, Deed, How};
use sim_host::{Host, Phase, Setup};

/// The last round there can be (`encounter.held_rounds`).
const LAST: u8 = 15;

#[derive(Default)]
struct Sum {
    fights: usize,
    caught: usize,
    by: BTreeMap<&'static str, usize>,
    held: usize,
    many: usize,
    more: BTreeMap<u8, usize>,
    /// People whose last grip somebody else broke and who lived through the fight.
    rescued: usize,
    /// Killed after the fourth round.
    late: usize,
    /// Fights with something in the very last round, whether anybody died in it or not.
    reached: usize,
    capped: Vec<String>,
}

/// Whoever is still held at the end of a fight, by how many.
fn follow(c: &Clash, t: i64, s: &mut Sum) {
    let mut holds: BTreeMap<u32, u32> = BTreeMap::new();
    let mut ends = |holds: &mut BTreeMap<u32, u32>, z: u32, how| {
        if holds.remove(&z).is_some() {
            *s.by.entry(how).or_default() += 1;
        }
    };
    // who was got free by somebody else, and not caught again or killed since
    let mut saved: HashSet<u32> = HashSet::new();
    for b in &c.blows {
        if b.came == Came::Killed {
            s.late += usize::from(b.round >= 4);
            saved.remove(&b.at);
        }
        if b.round == LAST && b.came == Came::Killed {
            s.capped.push(format!("{} (tick {t}, by {})", b.at, b.by));
        }
        let had = holds.get(&b.at).copied().filter(|_| !b.deed.of_the_undead());
        match (b.deed, b.came) {
            (Deed::Lunge, Came::Held) => {
                saved.remove(&b.at);
                holds.insert(b.by, b.at);
                s.caught += 1;
            }
            (Deed::Struggle, Came::Staggered) => ends(&mut holds, b.at, "struggle"),
            (Deed::Pull, Came::Staggered) => ends(&mut holds, b.at, "pull"),
            (Deed::Swing | Deed::Shot, Came::Staggered | Came::Crippled | Came::Down) => {
                ends(&mut holds, b.at, if b.deed == Deed::Shot { "shot" } else { "blow" });
            }
            (Deed::Bite | Deed::Feed, Came::Killed) => {
                let all: Vec<u32> = holds.iter().filter(|h| *h.1 == b.at).map(|h| *h.0).collect();
                all.into_iter().for_each(|z| ends(&mut holds, z, "death"));
            }
            _ => {}
        }
        if let Some(p) = had.filter(|p| *p != b.by && !holds.values().any(|h| h == p)) {
            saved.insert(p);
        }
    }
    s.rescued += saved.len();
    let left: HashSet<u32> = holds.values().copied().collect();
    s.held += left.len();
    s.many += left.iter().filter(|p| holds.values().filter(|h| h == p).count() > 1).count();
    let last = c.blows.iter().map(|b| b.round).max().unwrap_or(0);
    s.reached += usize::from(last == LAST);
    if last >= 4 {
        *s.more.entry(last - 3).or_default() += 1;
    }
    s.fights += 1;
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().map(|e| e.unwrap()) {
        let to = to.join(e.file_name());
        if e.path().is_dir() {
            copy(&e.path(), &to);
        } else {
            std::fs::copy(e.path(), to).unwrap();
        }
    }
}

fn main() {
    let mut a: Vec<String> = std::env::args().skip(1).collect();
    let blows = a.iter().any(|x| x == "--blows");
    let of = |a: &[String], what: &str| a.iter().find_map(|x| x.strip_prefix(what)).map(PathBuf::from);
    let (kept, keep) = (of(&a, "--run="), of(&a, "--keep="));
    let tried: Vec<String> = a.iter().filter_map(|x| x.strip_prefix("--set=")).map(String::from).collect();
    a.retain(|x| !x.starts_with("--"));
    assert!(kept.is_none() || tried.is_empty(), "a run that is kept goes on as it was begun");
    if kept.is_some() {
        a = vec![String::new(), a[0].clone(), "of the run that was kept".into()];
    }
    let (how, ticks) = (a[0].as_str(), a[1].parse::<i64>().unwrap());
    for seed in &a[2..] {
        let root = std::env::temp_dir().join(format!("zsim-grips-{}-{seed}", std::process::id()));
        sim_host::runs::lay_out(&root).unwrap();
        let mut sets = vec![format!("run.seed={seed}"), "run.routing_cache_trees=150".into()];
        sets.extend(tried.iter().cloned());
        let dir = root.join("run");
        let mut h = Host::start(match &kept {
            Some(k) => {
                copy(k, &dir);
                Setup::Open { dir: dir.clone(), save: None }
            }
            None => Setup::New {
                dir: dir.clone(),
                root: root.clone(),
                config: Some("configs/navarro_east.yaml".into()),
                sets: sim_host::severity::with(how, "navarro_east", sets).unwrap(),
            },
        });
        // (each snapshot is given out once)
        let from = loop {
            assert!(h.status().phase != Phase::Failed, "{:?}", h.status());
            match h.snap() {
                Some(s) => break s.tick,
                None => std::thread::sleep(std::time::Duration::from_millis(5)),
            }
        };
        let ticks = if kept.is_some() { from + ticks } else { ticks };
        let mut s = Sum::default();
        let dead = |s: &sim_host::Snap| {
            let f = sim_core::history::record::state::DEAD;
            s.people.s.iter().filter(|x| **x & f != 0).count()
        };
        let (mut killed, mut end) = (0, (0, 0));
        for t in from + 1..=ticks {
            h.until(t);
            let snap = loop {
                assert!(h.status().phase != Phase::Failed, "{:?}", h.status());
                match h.snap().filter(|s| s.tick == t) {
                    Some(s) => break s,
                    None => std::thread::sleep(std::time::Duration::from_millis(1)),
                }
            };
            for (k, c) in snap.clashes.iter().enumerate() {
                killed += c.blows.iter().filter(|b| b.came == Came::Killed).count();
                if blows {
                    for b in &c.blows {
                        let who = if b.of == u32::MAX { String::new() } else { format!(" off {}", b.of) };
                        println!(
                            "{t} {k} b{} r{} {} {:?} {:?} at {}{who}: {:?}",
                            c.b, b.round, b.by, b.deed, b.arm, b.at, b.came
                        );
                    }
                }
                if c.how == How::Close {
                    follow(c, t, &mut s);
                }
            }
            if t == ticks {
                end = (
                    dead(&snap),
                    snap.undead.s.iter().filter(|x| **x & sim_core::history::record::state::DEAD == 0).count(),
                );
            }
        }
        println!(
            "seed {seed}\tdead {}\tundead {}\tkilled in fights {killed}\tclose fights {}\tcaught {}\tended {:?}\tstill held {} ({} by several)\tfights with more rounds {:?}\tkilled after the fourth {}\trescued {}\tfights that came to the last round {}\tkilled in it {}: {:?}",
            end.0, end.1, s.fights, s.caught, s.by, s.held, s.many, s.more, s.late, s.rescued, s.reached, s.capped.len(), s.capped
        );
        if let Some(k) = &keep {
            h.save(None);
            while h.saves().iter().all(|s| s.1.is_err()) {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            h.stop(false);
            while !h.ended() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            copy(&dir, k);
        }
        drop(h);
        let _ = std::fs::remove_dir_all(&root);
    }
}
