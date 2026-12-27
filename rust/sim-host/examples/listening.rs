//! Which shot each of the undead goes after, and where it is seen to look (Phase 3 clean-up):
//!
//!   cargo run --release -p sim-host --example listening -- DIR TICKS SECONDS
//!
//! DIR is a run that was kept (it goes on: give it a copy). In each of its next TICKS ticks, played at SECONDS a
//! tick, every one of the undead out of doors that a shot turned: who fired the
//! one that the engine has it go after, and where; the others; and how far off that its eyes are, from when it turns.
//! And when, in s of the tick on the screen: the gun flashes, as whoever looks at the shooter sees it; the turn
//! begins; it looks there; it sets out.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use sim_core::tick::blows::Deed;
use sim_core::tick::Heard;
use sim_host::proto::clash::Cue;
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

fn view(at: P, time: f32, lasts: f32) -> Eye {
    let (x0, y0, x1, y1) = (at.0 - VIEW, at.1 - VIEW, at.0 + VIEW, at.1 + VIEW);
    Eye { x0, y0, x1, y1, ppm: 16.0, yaw: -0.6, time, lasts, night: 0.5, hour: 20.0 }
}

/// When the gun of whoever made a noise first flashes, as it is seen from close by.
fn flash(mut live: Live, last: &Arc<Snap>, now: &Arc<Snap>, h: &Heard, lasts: f32) -> Option<f32> {
    live.take(last.clone());
    for n in 0..((lasts + 1.0) * FPS) as usize {
        if n == FPS as usize {
            live.take(now.clone());
        }
        live.frame(view((h.x, h.y), n as f32 / FPS, lasts));
        let mut all = live.fights().moments(live.beat(), 2.0 / FPS);
        let own = all.find(|(m, _)| matches!(m.cue, Cue::Flash(_)) && i64::from(m.by.1) == i64::from(h.by));
        if let Some((_, ago)) = own {
            return Some(n as f32 / FPS - ago - 1.0);
        }
    }
    None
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
    let (mut all, mut right, mut seen, mut early) = (0, 0, 0, 0);
    for t in last.tick + 1..=last.tick + ticks {
        let now = until(&mut h, t);
        let mut fired: HashMap<i32, Option<f32>> = HashMap::new();
        let mut shots: Vec<(u32, P)> = vec![];
        for c in now.clashes.iter() {
            let fires = |p: u32| c.blows.iter().any(|b| b.deed == Deed::Shot && b.by == p);
            shots.extend(c.people.iter().filter(|p| fires(p.id)).map(|p| (p.id, (p.x, p.y))));
        }
        for o in now.startled.iter().chain(&now.turned).filter(|o| o.gun) {
            let out = |s: &Snap| s.undead.at.get(o.z as usize) == Some(&-1);
            let others: Vec<_> = shots.iter().filter(|s| dist(s.1, (o.x, o.y)) > APART).collect();
            if !out(&last) || !out(&now) {
                continue;
            }
            let place = |s: &Snap| (s.undead.x[o.z as usize], s.undead.y[o.z as usize]);
            let (mut live, mut e) = (Live::new(map.clone(), land.clone()), place(&last));
            live.take(last.clone());
            let mut looks: Vec<(f32, f32)> = vec![];
            let (mut turns, mut there, mut leaves, mut stood) = (None, None, None, None);
            for n in 0..((lasts + 1.0) * FPS) as usize {
                if n == FPS as usize {
                    live.take(now.clone());
                }
                let time = n as f32 / FPS;
                live.frame(view(e, time, lasts));
                let Some((at, heading, busy)) = live.stands(o.z).filter(|_| n > FPS as usize) else { continue };
                e = at;
                let ago = live.turns_at(o.z).map_or(-1.0, |t| time - t);
                if ago >= 0.0 && !busy {
                    let off = turn(heading, (o.y - at.1).atan2(o.x - at.0)).abs();
                    looks.push((ago, off));
                    turns = turns.or(Some(time - 1.0));
                    there = there.or((off < 0.3).then_some(time - 1.0));
                }
                if turns.is_some() && dist(at, *stood.get_or_insert(at)) > 0.5 {
                    leaves = leaves.or(Some(time - 1.0));
                }
            }
            if looks.is_empty() {
                continue; // (in a fight, or on its way)
            }
            let best = looks.iter().map(|l| l.1).fold(9.0, f32::min);
            // (half a turn takes it 0.7 s)
            all += usize::from(looks.len() > 16);
            right += usize::from(looks.len() > 16 && best < 0.3);
            let from = place(&last);
            let far = |p: P| dist(p, from);
            println!(
                "tick {t}, undead {} at {:.0},{:.0}: goes after the shot of {} at {:.0},{:.0}, {:.0} m; looks to {best:.2} rad of it",
                o.z, from.0, from.1, o.by, o.x, o.y, far((o.x, o.y))
            );
            let fires = *fired
                .entry(o.by)
                .or_insert_with(|| flash(Live::new(map.clone(), land.clone()), &last, &now, o, lasts));
            let s = |t: Option<f32>| t.map_or("-".into(), |t| format!("{t:.2}"));
            let before = fires.is_some_and(|f| turns.is_some_and(|t| t < f));
            (seen, early) = (seen + usize::from(fires.is_some()), early + usize::from(before));
            println!(
                "    flash {}, turns {}, looks there {}, sets out {}{}",
                s(fires),
                s(turns),
                s(there),
                s(leaves),
                if before { "  TOO EARLY" } else { "" }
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
    println!("{right} of {all} look to the shot that they go after; {early} of {seen} turn before it is fired");
}
