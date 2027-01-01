//! How those in the fights of one building come to each other, step by step (Phase 5C):
//!
//!   cargo run --release -p sim-host --example approach -- SEVERITY SEED TICK BUILDING [--turns=N] [--lasts=S] [--fine] [--all]
//!
//! With pN instead of BUILDING it is the fight in the open that person N takes part in.
//!
//! East Navarro as the app begins it, and that tick of it played as the app does, with the building open, at S seconds
//! to the tick (30: ten simulated seconds a second) and the camera turned by N quarters. One line a tenth of a second
//! for everybody in its fights, tab separated: second of the tick, z or p and the number, where they are in m, what they
//! do; and of each blow when it is seen, by whom, at whom and what came of it. Then for each of the undead one line: how far it went up to its first contact, how far that was in a straight
//! line, the most it strayed from that line, the most it was going away from whom it came for, its fastest half second,
//! and how long it stood still on the way. What working out a frame takes
//! goes to the other output. With --fine there is a line for every frame, 30 a second. With --all one line for each fight of that tick in any building, so that a
//! change can be looked at in many.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use sim_core::tick::blows::{Clash, Deed};
use sim_host::proto::clash::{Cue, Doing, Who};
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

/// A building and the floor, or the open: who takes part there, and where.
#[derive(Clone, Copy)]
enum Place {
    House(u32, i8),
    Open(u32, P),
}

impl Place {
    fn has(&self, c: &Clash) -> bool {
        match self {
            Place::House(b, _) => c.b == *b as i32,
            Place::Open(p, _) => c.b < 0 && c.people.iter().any(|q| q.id == *p),
        }
    }
}

impl std::fmt::Display for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Place::House(b, _) => write!(f, "b{b}"),
            Place::Open(p, _) => write!(f, "in the open, p{p}"),
        }
    }
}

fn play(
    h: &Host,
    land: &Arc<Land>,
    two: [&Arc<Snap>; 2],
    place: Place,
    yaw: f32,
    told: bool,
    lasts: f32,
) -> BTreeMap<Who, Path> {
    let map = h.map().unwrap();
    let mut live = Live::new(map.clone(), land.clone());
    let (x, y) = match place {
        Place::House(b, floor) => {
            live.inside.open(&map, land, Some((b, floor)));
            (land.lots[b as usize].x, land.lots[b as usize].y)
        }
        Place::Open(_, at) => at,
    };
    let (x0, y0, x1, y1) = (x - 10.0, y - 17.0, x + 10.0, y + 17.0);
    let eye = Eye { x0, y0, x1, y1, ppm: 56.0, yaw, time: 0.0, lasts, night: 0.5, hour: 20.0 };
    live.take(two[0].clone());
    (1..=FPS).for_each(|n| live.frame(Eye { time: n as f32 / FPS as f32, ..eye }));
    live.take(two[1].clone());
    let mut all: BTreeMap<Who, Path> = BTreeMap::new();
    let mut took = vec![];
    let own = two[1].clashes.iter().filter(|c| place.has(c));
    for w in own.flat_map(|c| c.people.iter().map(|p| (false, p.id)).chain(c.undead.iter().map(|z| (true, z.id)))) {
        all.entry(w).or_default();
    }
    for n in 1..=(lasts * FPS as f32) as usize {
        let t = n as f32 / FPS as f32;
        let began = Instant::now();
        live.frame(Eye { time: 1.0 + t, ..eye });
        took.push(began.elapsed().as_secs_f32() * 1e3);
        for (m, _) in live.fights().moments(live.beat(), 1.0 / FPS as f32) {
            if let (true, Cue::Blow(deed, came)) = (told, m.cue) {
                let name = |w: Who| format!("{}{}", if w.0 { 'z' } else { 'p' }, w.1);
                println!("blow\t{t:.2}\t{}\t{}\t{deed:?} {came:?}", name(m.by), name(m.of));
            }
        }
        for (kind, id, at) in live.seen().filter(|s| s.0 != Kind::Car) {
            let who = (kind == Kind::Undead, id);
            if let Some(path) = all.get_mut(&who) {
                path.push((t, at, live.fights().doing(who).map(|d| d.0)));
            }
        }
    }
    took.sort_by(f32::total_cmp);
    let of = |k: f32| took[((took.len() - 1) as f32 * k) as usize];
    let mean = took.iter().sum::<f32>() / took.len() as f32;
    eprintln!("{place}: a frame takes {mean:.2} ms, 99% of them {:.2}, all {:.2}", of(0.99), of(1.0));
    all
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let of = |what: &str, or: f32| a.iter().find_map(|x| x.strip_prefix(what)).map_or(or, |x| x.parse().unwrap());
    let (turns, lasts) = (of("--turns=", 0.0), of("--lasts=", 30.0));
    let (how, seed, tick) = (a[0].as_str(), a[1].as_str(), a[2].parse::<i64>().unwrap());
    let all = a.iter().any(|x| x == "--all");
    let step = if a.iter().any(|x| x == "--fine") { 1 } else { 3 };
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
    let mut places: BTreeMap<u32, Place> = BTreeMap::new();
    let outside = a.get(3).and_then(|x| x.strip_prefix('p')).and_then(|x| x.parse::<u32>().ok());
    for c in now.clashes.iter().filter(|c| !c.blows.is_empty()) {
        if let (Some(p), true) = (outside.and_then(|p| c.people.iter().find(|q| q.id == p)), c.b < 0) {
            places.insert(p.id, Place::Open(p.id, (p.x, p.y)));
        } else if c.b >= 0 && outside.is_none() && (all || a[3].parse() == Ok(c.b)) {
            places.entry(c.b as u32).or_insert(Place::House(c.b as u32, c.floor));
        }
    }
    for place in places.into_values() {
        let paths = play(&h, &land, [&was, &now], place, yaw, !all, lasts);
        if !all {
            for (w, path) in &paths {
                for (t, p, does) in path.iter().step_by(step) {
                    println!("{t:.2}\t{}{}\t{:.2}\t{:.2}\t{does:?}", if w.0 { 'z' } else { 'p' }, w.1, p.0, p.1);
                }
            }
        }
        for (w, path) in paths.iter().filter(|(w, _)| w.0) {
            summary(place, *w, path, &paths, &now.clashes);
        }
    }
    drop(h);
    let _ = std::fs::remove_dir_all(&root);
}

/// The way of one of the undead up to its first contact.
fn summary(place: Place, who: Who, path: &Path, all: &BTreeMap<Who, Path>, clashes: &[Clash]) {
    let touches = |d: &Option<Doing>| matches!(d, Some(Doing::Grab | Doing::Feed | Doing::Lunge));
    // whom it comes for, as the engine has it: the first it lunges at, or else who strikes at it first
    let blows = || clashes.iter().filter(|c| place.has(c)).flat_map(|c| &c.blows);
    let lunges = blows().find(|b| b.deed == Deed::Lunge && b.by == who.1).map(|b| b.at);
    let Some(prey) = lunges.or_else(|| blows().find(|b| !b.deed.of_the_undead() && b.at == who.1).map(|b| b.by)) else {
        return;
    };
    let Some(own) = all.get(&(false, prey)) else { return };
    let near = |t: f32, p: P| own.iter().find(|s| s.0 >= t).is_some_and(|q| dist(q.1, p) < 1.6);
    let end = path.iter().position(|s| touches(&s.2) && near(s.0, s.1)).filter(|e| *e > 1);
    let Some(end) = end else { return };
    let (from, to) = (path[0].1, path[end].1);
    let walked: f32 = path[..=end].windows(2).map(|w| dist(w[0].1, w[1].1)).sum();
    let straight = dist(from, to);
    let (ux, uy) = ((to.0 - from.0) / straight.max(1e-3), (to.1 - from.1) / straight.max(1e-3));
    let aside = path[..=end].iter().map(|s| ((s.1 .0 - from.0) * uy - (s.1 .1 - from.1) * ux).abs());
    let at = |p: &Path, t: f32| p.iter().find(|s| s.0 >= t).map(|s| s.1);
    let Some(last) = at(own, path[end].0).map(|q| dist(q, to)) else { return };
    let t = path[end].0;
    let (mut least, mut away) = (f32::MAX, 0.0f32);
    for s in &path[..=end] {
        let Some(q) = at(own, s.0) else { continue };
        let far = dist(q, s.1);
        least = least.min(far);
        away = away.max(far - least);
    }
    let half = FPS / 2;
    let whole = |w: &&[(f32, P, Option<Doing>)]| w[half].0 - w[0].0 < 0.55;
    // (half a second in which it was in view all the time)
    let fast = path[..=end].windows(half + 1).filter(whole).map(|w| 2.0 * dist(w[0].1, w[half].1)).fold(0.0, f32::max);
    let sets_out = path.iter().position(|s| dist(s.1, from) > 0.05).unwrap_or(0);
    let still = path[sets_out..=end].windows(2).filter(|w| dist(w[0].1, w[1].1) < 0.005).count() as f32 / FPS as f32;
    println!(
        "{place} z{} for p{prey}: from {:.1} s to {t:.1} s, went {walked:.1} m, straight {straight:.1} m, aside {:.1} m, away {away:.1} m, fastest {fast:.1} m/s, still {still:.1} s, {last:.1} m off then",
        who.1, path[sets_out].0, aside.fold(0.0, f32::max)
    );
}
