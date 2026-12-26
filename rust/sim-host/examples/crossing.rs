//! One person on the way to a fight, followed all the way while a camera looks away and back (Phase 3 clean-up):
//!
//!   cargo run --release -p sim-host --example crossing -- DIR TICKS SECONDS [PERSON]
//!
//! DIR is a run that was kept (it goes on: give it a copy). In each of its next TICKS ticks, played at SECONDS a
//! tick: whoever comes to a fight in the open from the farthest (or PERSON), seen by two cameras. One goes along
//! with them the whole time. The other looks at a place on their way, looks elsewhere, and comes back to it.
//! For each half second: where the first has them (m still to go), where the other has them (- when they are not in
//! its view), and how fast they go on each. The last line of a tick: the most that the second saw them fall back
//! after it had lost sight of them, and the fastest each saw them go.

use std::sync::Arc;
use std::time::Duration;

use sim_host::proto::gait::dist;
use sim_host::proto::land::Land;
use sim_host::proto::live::{Eye, Live};
use sim_host::{Host, Kind, Phase, Setup, Snap};

const FPS: f32 = 20.0;
/// Half as much as a close look shows of the ground, m.
const VIEW: f32 = 31.0;

type P = (f32, f32);

fn until(h: &mut Host, t: i64) -> Arc<Snap> {
    h.until(t);
    loop {
        assert!(h.status().phase != Phase::Failed, "{:?}", h.status());
        if let Some(s) = h.snap().filter(|s| s.tick == t) {
            return s;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn look(at: P, time: f32, lasts: f32) -> Eye {
    let (x0, y0, x1, y1) = (at.0 - VIEW, at.1 - VIEW, at.0 + VIEW, at.1 + VIEW);
    Eye { x0, y0, x1, y1, ppm: 16.0, yaw: -0.6, time, lasts, night: 0.5, hour: 20.0 }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (ticks, lasts) = (a[1].parse::<i64>().unwrap(), a[2].parse::<f32>().unwrap());
    let named = a.get(3).map(|p| p.parse::<u32>().unwrap());
    let mut h = Host::start(Setup::Open { dir: a[0].clone().into(), save: None });
    let map = loop {
        if let Some(m) = h.map() {
            break m;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let land = Arc::new(Land::of(&map, true));
    let mut last = loop {
        if let Some(s) = h.snap() {
            break s;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    for t in last.tick + 1..=last.tick + ticks {
        let now = until(&mut h, t);
        let at = |s: &Snap, p: u32| (s.people.x[p as usize], s.people.y[p as usize]);
        let out = |s: &Snap, p: u32| s.people.at.get(p as usize) == Some(&-1);
        let long = |p: &u32| dist(at(&last, *p), at(&now, *p));
        let who = now.clashes.iter().filter(|c| c.b < 0).flat_map(|c| c.people.iter().map(|p| p.id));
        let who = who.filter(|&p| out(&last, p) && out(&now, p) && named.is_none_or(|n| n == p));
        let Some(p) = who.max_by(|a, b| long(a).total_cmp(&long(b))).filter(|p| long(p) > 120.0) else {
            last = now;
            continue;
        };
        let (from, to) = (at(&last, p), at(&now, p));
        println!("tick {t}, person {p}: {:.0} m to go", long(&p));
        let way = |share: f32| (from.0 + (to.0 - from.0) * share, from.1 + (to.1 - from.1) * share);
        let mut lives = [(); 2].map(|_| Live::new(map.clone(), land.clone()));
        lives.iter_mut().for_each(|l| l.take(last.clone()));
        let mut path: [Vec<Option<P>>; 2] = [vec![], vec![]];
        let mut along = from;
        for n in 0..((lasts + 1.0) * FPS) as usize {
            if n == FPS as usize {
                lives.iter_mut().for_each(|l| l.take(now.clone()));
            }
            let time = n as f32 / FPS;
            // (3 s there and 3 s elsewhere)
            let away = (time - 1.0).rem_euclid(6.0) > 3.0;
            // (the place on their way that is nearest to where they are, so that they cross its edge)
            let edge = way((dist(from, along) / dist(from, to)).clamp(0.0, 1.0));
            let eyes = [along, if away { (from.0 + 900.0, from.1 + 900.0) } else { (edge.0 + 22.0, edge.1) }];
            for (k, l) in lives.iter_mut().enumerate() {
                l.frame(look(eyes[k], time, lasts));
                path[k].push(l.seen().find(|s| s.0 == Kind::Person && s.1 == p).map(|s| s.2));
            }
            along = path[0][n].unwrap_or(along);
        }
        let pace = |k: usize, n: usize| {
            let (a, b) = (path[k].get(n.checked_sub(4)?).copied().flatten()?, path[k][n]?);
            Some(dist(a, b) * FPS / 4.0)
        };
        let say = |v: Option<f32>| v.map_or("-".into(), |v| format!("{v:.1}"));
        for n in (FPS as usize..path[0].len()).step_by(FPS as usize / 2) {
            let left = |k: usize| path[k][n].map(|q| dist(q, to));
            let time = n as f32 / FPS - 1.0;
            let of = [left(0), left(1), pace(0, n), pace(1, n)].map(say);
            println!(
                "  {time:5.1} s   always {:>6} m   now and then {:>6} m   {:>5} and {:>5} m/s",
                of[0], of[1], of[2], of[3]
            );
        }
        let (mut back, mut seen) = (0.0f32, None);
        for (n, q) in path[1].iter().enumerate().filter(|n| n.0 > FPS as usize) {
            let Some(left) = q.map(|q| dist(q, to)) else { continue };
            if let Some((_, was)) = seen.filter(|s: &(usize, f32)| n - s.0 > 1) {
                back = back.max(left - was);
            }
            seen = Some((n, left));
        }
        let most = [0, 1].map(|k| (0..path[k].len()).filter_map(|n| pace(k, n)).fold(0.0, f32::max));
        println!("  falls back {back:.1} m, at most {:.1} and {:.1} m/s", most[0], most[1]);
        last = now;
    }
}
