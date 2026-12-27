//! How near those are to each other who strike, and to where the engine had them those who shoot, as it is drawn:
//!
//!   cargo run --release -p sim-host --example reach -- DIR FROM TO [SECONDS A TICK]
//!
//! DIR is a kept run (a copy: it is played on). Tells of every stroke farther than an arm's length, and of every
//! shot from somewhere else.

use std::sync::Arc;
use std::time::Duration;

use sim_core::tick::blows::{Clash, How};
use sim_host::proto::clash::{Cue, Doing, Who};
use sim_host::proto::gait::dist;
use sim_host::proto::land::Land;
use sim_host::proto::live::{Eye, Live};
use sim_host::{Host, Phase, Setup, Snap};

const FPS: f32 = 30.0;

fn at(h: &Host, t: i64) -> Arc<Snap> {
    h.until(t);
    loop {
        assert!(h.status().phase != Phase::Failed, "{:?}", h.status());
        match h.snap().filter(|s| s.tick >= t) {
            Some(s) => return s,
            None => std::thread::sleep(Duration::from_millis(1)),
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (from, to): (i64, i64) = (a[1].parse().unwrap(), a[2].parse().unwrap());
    let lasts: f32 = a.get(3).map_or(40.0, |s| s.parse().unwrap());
    let h = Host::start(Setup::Open { dir: a[0].clone().into(), save: None });
    while h.status().phase == Phase::Starting {
        std::thread::sleep(Duration::from_millis(5));
    }
    let map = h.map().unwrap();
    let land = Arc::new(Land::new(&map));
    let mut was = at(&h, from);
    // strokes and those out of reach, by whether it is a large fight; shots, and those from elsewhere
    let (mut all, mut far, mut worst, mut shots, mut away) = ([0; 2], [0; 2], [0.0f32; 2], 0, 0);
    let mut fights = [0; 2];
    // (TRACE=349:p907,z113: where these are, twice a second)
    let trace: Option<(i64, Vec<Who>)> = std::env::var("TRACE").ok().map(|x| {
        let (t, ids) = x.split_once(':').unwrap();
        (t.parse().unwrap(), ids.split(',').map(|i| (i.starts_with('z'), i[1..].parse().unwrap())).collect())
    });
    for t in from + 1..=to {
        let now = at(&h, t);
        for (k, c) in now.clashes.iter().enumerate() {
            if trace.as_ref().is_some_and(|x| {
                x.0 == t && x.1.iter().any(|w| if w.0 { &c.undead } else { &c.people }.iter().any(|p| p.id == w.1))
            }) {
                println!(
                    "fight {k} {:?} b {} floor {}: people {:?} undead {:?}",
                    c.how, c.b, c.floor, c.people, c.undead
                );
                c.blows.iter().for_each(|b| {
                    println!(
                        "    round {} {} {:?} {:?} at {} of {}: {:?}",
                        b.round, b.by, b.deed, b.arm, b.at, b.of, b.came
                    )
                });
            }
            let big = usize::from(c.people.len().min(c.undead.len()) > 8);
            // (every large one, and some of the others)
            if c.people.is_empty() || c.blows.is_empty() || big == 0 && (k as i64 + t) % 4 != 0 {
                continue;
            }
            fights[big] += 1;
            let mut live = Live::new(map.clone(), land.clone());
            let p = c.people[0];
            let e = Eye {
                x0: p.x - 40.0,
                y0: p.y - 40.0,
                x1: p.x + 40.0,
                y1: p.y + 40.0,
                ppm: 16.0,
                yaw: -0.6,
                time: 0.0,
                lasts,
                night: 0.0,
                hour: 12.0,
            };
            live.inside.open(&map, &land, (c.b >= 0).then_some((c.b as u32, c.floor)));
            live.take(was.clone());
            for f in 0..FPS as usize {
                live.frame(Eye { time: f as f32 / FPS, ..e });
            }
            live.take(now.clone());
            let mine =
                |c: &Clash, w: Who| if w.0 { &c.undead } else { &c.people }.iter().find(|p| p.id == w.1).copied();
            for f in 0..(lasts * FPS) as usize {
                live.frame(Eye { time: 1.0 + f as f32 / FPS, ..e });
                if let Some((tt, ids)) = trace.as_ref().filter(|x| x.0 == t && f % 15 == 0) {
                    let one = |w: &Who| {
                        format!(
                            "{}{} {:?} {:?}",
                            if w.0 { "z" } else { "p" },
                            w.1,
                            live.fights().seen(*w).map(|p| ((p.0 * 10.0) as i32, (p.1 * 10.0) as i32)),
                            live.fights().doing(*w).map(|d| d.0)
                        )
                    };
                    println!(
                        "   {tt}.{k} {:.3} {}",
                        (live.beat().time - live.beat().came) / lasts,
                        ids.iter().map(one).collect::<Vec<_>>().join(" | ")
                    );
                }
                for (m, _) in live.fights().moments(live.beat(), 1.0 / FPS) {
                    let (Some(by), Some(p)) = (mine(c, m.by), live.fights().seen(m.by)) else { continue };
                    let doing = live.fights().doing(m.by).map(|d| d.0);
                    match m.cue {
                        Cue::Flash(_) => {
                            shots += 1;
                            let off = dist(p, (by.x, by.y));
                            if off > 12.0 && c.b < 0 {
                                away += 1;
                                println!(
                                    "tick {t} {:?} b {}: {} shoots {off:.0} m from where they were, at one {:.0} m off",
                                    c.how,
                                    c.b,
                                    m.by.1,
                                    live.fights().seen(m.of).map_or(-1.0, |q| dist(p, q))
                                );
                            }
                        }
                        Cue::Blow(..) if matches!(doing, Some(Doing::Swing | Doing::Stab)) => {
                            let Some(q) = live.fights().seen(m.of) else { continue };
                            all[big] += 1;
                            let d = dist(p, q);
                            if d > 1.9 {
                                far[big] += 1;
                                worst[big] = worst[big].max(d);
                                let of = mine(c, m.of);
                                let own: Vec<String> = now
                                    .clashes
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, c)| mine(c, m.by).is_some() || mine(c, m.of).is_some())
                                    .map(|(j, c)| {
                                        format!(
                                            "{}{}{}@{:?}",
                                            if j == k { "*" } else { "" },
                                            mine(c, m.by).map_or("", |_| "p"),
                                            mine(c, m.of).map_or("", |_| "z"),
                                            mine(c, m.by).or(mine(c, m.of)).map(|p| (p.x as i32, p.y as i32))
                                        )
                                    })
                                    .collect();
                                println!("tick {t} b {} {:?} {} on {}: {} strikes at {} {d:.1} m off; drawn {p:.0?} {q:.0?}, engine ({:.0},{:.0}) {:?}, share {:.2}, fights {}", c.b, c.how, c.people.len(), c.undead.len(), m.by.1, m.of.1, by.x, by.y, of.map(|o| (o.x as i32, o.y as i32)), (live.beat().time - live.beat().came) / lasts, own.join(" "));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        was = now;
    }
    let _ = How::Close;
    println!("small fights {}, large {}; strokes {all:?}, out of reach {far:?}, at most {worst:?} m; shots {shots}, from elsewhere {away}", fights[0], fights[1]);
}
