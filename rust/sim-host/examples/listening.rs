//! Which shot each of the undead goes after, and where it is seen to look (Phase 3 clean-up):
//!
//!   cargo run --release -p sim-host --example listening -- DIR TICKS SECONDS
//!
//! DIR is a run that was kept (it goes on: give it a copy). In each of its next TICKS ticks, played at SECONDS a
//! tick, every one of the undead out of doors that a shot turned while others were fired elsewhere: who fired the
//! one that the engine has it go after, and where; the others; and how far off that its eyes are, from when it turns.

use std::sync::Arc;
use std::time::Duration;

use sim_core::tick::blows::Deed;
use sim_host::proto::gait::{dist, turn};
use sim_host::proto::land::Land;
use sim_host::proto::live::{Eye, Live};
use sim_host::{Host, Phase, Setup, Snap};

const FPS: f32 = 20.0;
const VIEW: f32 = 31.0;
/// Shots nearer to each other than this are not told apart, m.
const APART: f32 = 60.0;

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

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (ticks, lasts) = (a[1].parse::<i64>().unwrap(), a[2].parse::<f32>().unwrap());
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
    let (mut all, mut right) = (0, 0);
    for t in last.tick + 1..=last.tick + ticks {
        let now = until(&mut h, t);
        let mut shots: Vec<(u32, P)> = vec![];
        for c in now.clashes.iter() {
            let fires = |p: u32| c.blows.iter().any(|b| b.deed == Deed::Shot && b.by == p);
            shots.extend(c.people.iter().filter(|p| fires(p.id)).map(|p| (p.id, (p.x, p.y))));
        }
        for o in now.startled.iter().chain(&now.turned).filter(|o| o.gun) {
            let out = |s: &Snap| s.undead.at.get(o.z as usize) == Some(&-1);
            let others: Vec<_> = shots.iter().filter(|s| dist(s.1, (o.x, o.y)) > APART).collect();
            if !out(&last) || !out(&now) || others.is_empty() {
                continue;
            }
            let place = |s: &Snap| (s.undead.x[o.z as usize], s.undead.y[o.z as usize]);
            let (mut live, mut e) = (Live::new(map.clone(), land.clone()), place(&last));
            live.take(last.clone());
            let mut looks: Vec<(f32, f32)> = vec![];
            for n in 0..((lasts + 1.0) * FPS) as usize {
                if n == FPS as usize {
                    live.take(now.clone());
                }
                let (x0, y0, x1, y1) = (e.0 - VIEW, e.1 - VIEW, e.0 + VIEW, e.1 + VIEW);
                let time = n as f32 / FPS;
                live.frame(Eye { x0, y0, x1, y1, ppm: 16.0, yaw: -0.6, time, lasts, night: 0.5, hour: 20.0 });
                let Some((at, heading, busy)) = live.stands(o.z).filter(|_| n > FPS as usize) else { continue };
                e = at;
                let ago = live.turns_at(o.z).map_or(-1.0, |t| time - t);
                if ago >= 0.0 && !busy {
                    looks.push((ago, turn(heading, (o.y - at.1).atan2(o.x - at.0)).abs()));
                }
            }
            if looks.len() < 16 {
                continue; // (in a fight, or on its way)
            }
            let best = looks.iter().map(|l| l.1).fold(9.0, f32::min);
            all += 1;
            right += usize::from(best < 0.3);
            let from = place(&last);
            let far = |p: P| dist(p, from);
            println!(
                "tick {t}, undead {} at {:.0},{:.0}: goes after the shot of {} at {:.0},{:.0}, {:.0} m; looks to {best:.2} rad of it",
                o.z, from.0, from.1, o.by, o.x, o.y, far((o.x, o.y))
            );
            for s in others.iter().filter(|s| far(s.1) < 300.0) {
                let to = |p: P| (p.1 - from.1).atan2(p.0 - from.0);
                let aside = turn(to((o.x, o.y)), to(s.1)).abs();
                println!(
                    "    another by {} at {:.0},{:.0}, {:.0} m, {aside:.1} rad aside",
                    s.0,
                    s.1 .0,
                    s.1 .1,
                    far(s.1)
                );
            }
        }
        last = now;
    }
    println!("{right} of {all} look to the shot that they go after");
}
