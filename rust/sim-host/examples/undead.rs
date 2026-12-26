//! What the undead around a place hear, see and go after, tick by tick, as the engine has it (Phase 3F.5):
//!
//!   cargo run --release -p sim-host --example undead -- SEVERITY SEED FROM TO X Y RADIUS [NUMBER ...]
//!
//! One line for each of the undead out of doors within RADIUS m of the place, or for those that are named: what
//! it was after when the tick began; how loud it is where it stands, what is heard there and how far off that is;
//! who of the living out of doors is nearest; and what it is after once it has heard and looked. Watching changes
//! nothing: the run is East Navarro as the app begins it.
//!
//! Then the shots of the tick's fights, which fall after all that, and what those undead who stand within
//! RADIUS m of one, or are named, make of them before the tick is over: what each was after until then, what it
//! is after now, when it sets off and how far it gets.
//!
//!   ... --example undead -- --run=DIR FROM TO X Y RADIUS [NUMBER ...]
//!
//! The same for a run that is kept in DIR (which stays as it is), as this engine carries it on: the save from
//! before film 41 is the benchmark of Phase 3G.

use sim_core::save::store::Store;
use sim_core::state::Snapshot;
use sim_core::tick::{field, Run};

const DOES: [&str; 7] = ["idle", "goes to a place", "after somebody", "drifts", "at a wall", "in a house", "held"];

/// (`mode` of somebody on foot)
const WALKS: i8 = 1;

/// What one of them is after: how, and whom or where.
fn after(s: &Snapshot, z: usize) -> String {
    let zz = &s.sim.Z;
    let does = DOES[zz.state.data[z] as usize];
    match zz.state.data[z] {
        2 => format!("{does} (person {})", zz.th.data[z]),
        1 => format!("{does} ({:.0},{:.0})", zz.tx.data[z], zz.ty.data[z]),
        4 | 5 => format!("{does} (building {})", zz.tb.data[z].max(zz.b.data[z])),
        _ => does.into(),
    }
}

/// Those of the living who can be seen from the street, by how far they are from a place.
fn living(s: &Snapshot, x: f32, y: f32) -> Vec<(f32, usize)> {
    let h = &s.sim.H;
    let open = |i: &usize| h.alive.data[*i] && h.b.data[*i] < 0 && h.mode.data[*i] == WALKS;
    let mut all: Vec<(f32, usize)> =
        (0..h.n as usize).filter(open).map(|i| ((h.x.data[i] - x).hypot(h.y.data[i] - y), i)).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all
}

/// The stages after that of the undead, as [`Run::run_ticks`] has them, up to the fights.
fn up_to_the_fights(r: &mut Run) -> sim_core::error::Result<()> {
    r.perceive_stage()?;
    r.refuge_stage()?;
    r.routine_stage()?;
    r.decide_stage()?;
    r.walk_stage()?;
    r.traffic_stage()?;
    r.ongoing_stage()?;
    Ok(())
}

/// The fights, and what the undead about make of the shots in them.
fn fights(r: &mut Run, radius: f32, named: &[usize]) {
    let was = r.snapshot().clone();
    r.encounters_stage().unwrap();
    let s = r.snapshot().clone();
    let (gun, tick) = (s.sim.SND.0.iter().find(|k| k.0 == "gunshot").unwrap().1, s.sim.tick);
    let mut shots: Vec<(f32, f32)> =
        s.sim.noises.iter().filter(|n| n.0 == tick && n.3 == gun).map(|n| (n.1 as f32, n.2 as f32)).collect();
    shots.dedup();
    for (x, y) in &shots {
        // (whoever of those near has fewer rounds than before)
        let (h, left) = (&was.sim.H, &s.sim.H.ammo.data);
        let by = (0..h.n as usize)
            .filter(|&p| left[p] < h.ammo.data[p])
            .map(|p| ((h.x.data[p] - x).hypot(h.y.data[p] - y), p))
            .filter(|p| p.0 < 40.0)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or("somebody".into(), |p| format!("person {}", p.1));
        println!("  SHOT at {x:.0},{y:.0} by {by}");
    }
    let (zz, now) = (&was.sim.Z, &s.sim.Z);
    for z in 0..zz.n as usize {
        let (zx, zy) = (zz.x.data[z], zz.y.data[z]);
        let far = shots.iter().map(|(x, y)| (zx - x).hypot(zy - y)).fold(f32::INFINITY, f32::min);
        let near = zz.b.data[z] < 0 && far <= radius && named.is_empty();
        if !zz.alive.data[z] || shots.is_empty() || !(near || named.contains(&z)) {
            continue;
        }
        let turned = now.lure_k.data[z] == gun as i16 && now.lure_t.data[z] == tick as i32 && now.state.data[z] == 1;
        let said = match r.startled().iter().find(|o| o.0 as usize == z) {
            _ if !now.alive.data[z] => "is put down".into(),
            Some(o) => format!("turns to it and sets off {:.0} s into the tick", o.1 * 300.0),
            None if turned => "turns to it, and sets off later".into(),
            None => "does not turn to it".into(),
        };
        println!(
            "    undead {z} at {zx:.0},{zy:.0}\t{far:.0} m from the shot\tuntil then {}\t{said}\tthen {}, moves {:.0} m",
            after(&was, z),
            after(&s, z),
            (now.x.data[z] - zx).hypot(now.y.data[z] - zy)
        );
    }
}

/// And what comes after the fights.
fn rest_of_tick(r: &mut Run) -> sim_core::error::Result<()> {
    r.turning_stage()?;
    r.evacuation_stage()?;
    r.needs_stage()?;
    r.social_stage()?;
    r.interiors_stage()?;
    r.day_stage()?;
    Ok(())
}

fn main() {
    let mut a: Vec<String> = std::env::args().skip(1).collect();
    let kept = a[0].strip_prefix("--run=").map(std::path::PathBuf::from);
    if kept.is_some() {
        a.insert(1, "0".into());
    }
    let n: Vec<f64> = a[1..].iter().map(|t| t.parse().unwrap()).collect();
    let (from, to, x, y, radius) = (n[1] as i64, n[2] as i64, n[3] as f32, n[4] as f32, n[5] as f32);
    let named: Vec<usize> = n[6..].iter().map(|z| *z as usize).collect();
    let root = std::env::temp_dir().join(format!("zsim-undead-{}", std::process::id()));
    sim_host::runs::lay_out(&root).unwrap();
    let mut r = if let Some(dir) = &kept {
        Store::open_read_only(dir).unwrap().restore_latest().unwrap().run
    } else {
        let sets = vec![format!("run.seed={}", a[1]), "run.routing_cache_trees=150".into()];
        let sets = sim_host::severity::with(&a[0], "navarro_east", sets).unwrap();
        let (snap, native) =
            sim_core::start::from_config(&root, Some("configs/navarro_east.yaml".as_ref()), &sets).unwrap();
        Store::create(&root.join("run"), snap, native).unwrap().1
    };
    while r.snapshot().sim.tick < from {
        r.run_ticks(1, "day").unwrap();
    }
    while r.snapshot().sim.tick <= to {
        let was = r.snapshot().clone();
        r.world_stage().unwrap();
        r.fields_stage().unwrap();
        let heard = r.snapshot().sim.sound.clone();
        r.undead_stage().unwrap();
        let s = r.snapshot().clone();
        let t = s.sim.tick;
        let m = t * 5 + 20 * 60;
        println!("tick {t}\tday {} {:02}:{:02}", m / 1440, m / 60 % 24, m % 60);
        let zz = &was.sim.Z;
        for z in 0..zz.n as usize {
            let (zx, zy) = (zz.x.data[z], zz.y.data[z]);
            let near = zz.b.data[z] < 0 && (zx - x).hypot(zy - y) <= radius && named.is_empty();
            if !zz.alive.data[z] || !(near || named.contains(&z)) {
                continue;
            }
            let c = field::cell_of_f32(&heard, zx, zy);
            let (loud, sx, sy, kind) = (heard.level.data[c], heard.sx.data[c], heard.sy.data[c], heard.kind.data[c]);
            let what = s.sim.SND.0.iter().find(|(_, k)| *k == i64::from(kind)).map_or("?", |(n, _)| n.as_str());
            let hears = if loud > 0.0 {
                format!("hears {what} {loud:.2} from {sx:.0},{sy:.0}, {:.0} m off", (sx - zx).hypot(sy - zy))
            } else {
                "hears nothing".into()
            };
            let seen: Vec<String> = living(&was, zx, zy)
                .iter()
                .take(3)
                .map(|(d, i)| format!("{i}{} at {d:.0} m", if was.sim.H.infected.data[*i] { " (bitten)" } else { "" }))
                .collect();
            println!(
                "  undead {z} at {zx:.0},{zy:.0}\t{}\t{hears} (pull {:.2} before)\tnearest: {}\tthen {}, moves {:.0} m",
                after(&was, z),
                zz.interest.data[z],
                seen.join(", "),
                after(&s, z),
                (s.sim.Z.x.data[z] - zx).hypot(s.sim.Z.y.data[z] - zy)
            );
        }
        up_to_the_fights(&mut r).unwrap();
        fights(&mut r, radius, &named);
        rest_of_tick(&mut r).unwrap();
    }
    let _ = std::fs::remove_dir_all(&root);
}
