//! How those in the fights of one building come to each other, step by step (Phase 5C):
//!
//!   cargo run --release -p sim-host --example approach -- SEVERITY SEED TICK BUILDING [--turns=N] [--lasts=S] [--all]
//!
//! East Navarro as the app begins it, and that tick of it played as the app does, with the building open, at S seconds
//! to the tick (30: ten simulated seconds a second) and the camera turned by N quarters. One line a tenth of a second
//! for everybody in its fights, tab separated: second of the tick, z or p and the number, where they are in m, what they
//! do. Then for each of the undead one line: how far it went up to its first contact, how far that was in a straight
//! line, the most it strayed from that line, the most it was going away from whom it came for, its fastest half second,
//! and how long it stood still on the way. With --all one line for each fight of that tick in any building, so that a
//! change can be looked at in many.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use sim_host::proto::clash::{Doing, Who};
use sim_host::proto::gait::{dist, P};
use sim_host::proto::land::Land;
use sim_host::proto::live::{Eye, Live};
use sim_host::{Host, Kind, Phase, Setup, Snap};

const FPS: usize = 30;

fn snap(h: &Host, t: i64) -> Arc<Snap> {
    h.until(t);
    loop {
        assert!(h.status().phase != Phase::Failed, "{:?}", h.status());
        match h.snap().filter(|s| s.tick == t) {
            Some(s) => break s,
            None => std::thread::sleep(Duration::from_millis(1)),
        }
    }
}

/// What is seen of somebody: when, s of the tick, where, and what they do.
type Path = Vec<(f32, P, Option<Doing>)>;

fn play(
    h: &Host,
    land: &Arc<Land>,
    two: [&Arc<Snap>; 2],
    (b, floor): (u32, i8),
    yaw: f32,
    lasts: f32,
) -> BTreeMap<Who, Path> {
    let map = h.map().unwrap();
    let mut live = Live::new(map.clone(), land.clone());
    live.inside.open(&map, land, Some((b, floor)));
    let at = land.lots[b as usize];
    let (x0, y0, x1, y1) = (at.x - 10.0, at.y - 17.0, at.x + 10.0, at.y + 17.0);
    let eye = Eye { x0, y0, x1, y1, ppm: 56.0, yaw, time: 0.0, lasts, night: 0.5, hour: 20.0 };
    live.take(two[0].clone());
    (1..=FPS).for_each(|n| live.frame(Eye { time: n as f32 / FPS as f32, ..eye }));
    live.take(two[1].clone());
    let mut all: BTreeMap<Who, Path> = BTreeMap::new();
    let own = two[1].clashes.iter().filter(|c| c.b == b as i32);
    for w in own.flat_map(|c| c.people.iter().map(|p| (false, p.id)).chain(c.undead.iter().map(|z| (true, z.id)))) {
        all.entry(w).or_default();
    }
    for n in 1..=(lasts * FPS as f32) as usize {
        let t = n as f32 / FPS as f32;
        live.frame(Eye { time: 1.0 + t, ..eye });
        for (kind, id, at) in live.seen().filter(|s| s.0 != Kind::Car) {
            let who = (kind == Kind::Undead, id);
            if let Some(path) = all.get_mut(&who) {
                path.push((t, at, live.fights().doing(who).map(|d| d.0)));
            }
        }
    }
    all
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let of = |what: &str, or: f32| a.iter().find_map(|x| x.strip_prefix(what)).map_or(or, |x| x.parse().unwrap());
    let (turns, lasts) = (of("--turns=", 0.0), of("--lasts=", 30.0));
    let (how, seed, tick) = (a[0].as_str(), a[1].as_str(), a[2].parse::<i64>().unwrap());
    let all = a.iter().any(|x| x == "--all");
    let yaw = (-34.0 + 90.0 * turns).to_radians();
    let root = std::env::temp_dir().join(format!("zsim-approach-{}", std::process::id()));
    sim_host::runs::lay_out(&root).unwrap();
    let sets = vec![format!("run.seed={seed}"), "run.routing_cache_trees=150".into()];
    let h = Host::start(Setup::New {
        dir: root.join("run"),
        root: root.clone(),
        config: Some("configs/navarro_east.yaml".into()),
        sets: sim_host::severity::with(how, "navarro_east", sets).unwrap(),
    });
    let (was, now) = (snap(&h, tick - 1), snap(&h, tick));
    let land = Arc::new(Land::of(&h.map().unwrap(), true));
    let mut floors: BTreeMap<u32, i8> = BTreeMap::new();
    for c in now.clashes.iter().filter(|c| c.b >= 0 && !c.blows.is_empty()) {
        if all || a[3].parse() == Ok(c.b) {
            floors.entry(c.b as u32).or_insert(c.floor);
        }
    }
    for (b, floor) in floors {
        let paths = play(&h, &land, [&was, &now], (b, floor), yaw, lasts);
        if !all {
            for (w, path) in &paths {
                for (t, p, does) in path.iter().step_by(3) {
                    println!("{t:.2}\t{}{}\t{:.2}\t{:.2}\t{does:?}", if w.0 { 'z' } else { 'p' }, w.1, p.0, p.1);
                }
            }
        }
        for (w, path) in paths.iter().filter(|(w, _)| w.0) {
            summary(b, *w, path, &paths);
        }
    }
    drop(h);
    let _ = std::fs::remove_dir_all(&root);
}

/// The way of one of the undead up to its first contact.
fn summary(b: u32, who: Who, path: &Path, all: &BTreeMap<Who, Path>) {
    let touches = |d: &Option<Doing>| matches!(d, Some(Doing::Grab | Doing::Feed | Doing::Lunge));
    let Some(end) = path.iter().position(|s| touches(&s.2)).filter(|e| *e > 1) else { return };
    let (from, to) = (path[0].1, path[end].1);
    let walked: f32 = path[..=end].windows(2).map(|w| dist(w[0].1, w[1].1)).sum();
    let straight = dist(from, to);
    let (ux, uy) = ((to.0 - from.0) / straight.max(1e-3), (to.1 - from.1) / straight.max(1e-3));
    let aside = path[..=end].iter().map(|s| ((s.1 .0 - from.0) * uy - (s.1 .1 - from.1) * ux).abs());
    // whom it came for: whoever is nearest then
    let t = path[end].0;
    let at = |p: &Path, t: f32| p.iter().find(|s| s.0 >= t).map(|s| s.1);
    let near = all
        .iter()
        .filter(|(w, _)| !w.0)
        .filter_map(|(w, p)| Some((w.1, dist(at(p, t)?, to))))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let Some((prey, last)) = near else { return };
    let own = &all[&(false, prey)];
    let (mut least, mut away) = (f32::MAX, 0.0f32);
    for s in &path[..=end] {
        let Some(q) = at(own, s.0) else { continue };
        let far = dist(q, s.1);
        least = least.min(far);
        away = away.max(far - least);
    }
    let half = FPS / 2;
    let fast = path[..=end].windows(half + 1).map(|w| 2.0 * dist(w[0].1, w[half].1)).fold(0.0, f32::max);
    let sets_out = path.iter().position(|s| dist(s.1, from) > 0.05).unwrap_or(0);
    let still = path[sets_out..=end].windows(2).filter(|w| dist(w[0].1, w[1].1) < 0.005).count() as f32 / FPS as f32;
    println!(
        "b{b} z{} for p{prey}: from {:.1} s to {t:.1} s, went {walked:.1} m, straight {straight:.1} m, aside {:.1} m, away {away:.1} m, fastest {fast:.1} m/s, still {still:.1} s, {last:.1} m off then",
        who.1, path[sets_out].0, aside.fold(0.0, f32::max)
    );
}
