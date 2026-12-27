//! `Sim._world_events` and `Sim._setup_roadblocks` (zombiesim/sim.py).

use super::{origin, utilities, Ev, Run};
use crate::error::Result;
use crate::start::pyops::round_half_even;
use crate::state::generated::{SimPostsItem, SimPostsItemEdgesItemUnion};

const M_ESCAPED: i8 = 3;
const D_TURNED: i8 = 1;
const D_KILLED: i8 = 2;
const A_STAY: i8 = 1;
const A_GUARD: i8 = 29;

/// `int(hours * 60 / dt_min)`
fn ticks_of_hours(hours: f64, dt: f64) -> i64 {
    (hours * 60.0 / dt).trunc() as i64
}

pub(super) fn world_events(r: &mut Run) -> Result<()> {
    let t = r.snap.sim.tick;
    origin::step(r)?;
    utilities::tick(r)?; // the grid, the water plant, the rest of Texas
    if t == r.snap.sim.radio_off_tick {
        // (nobody leaves the station while the county knows of nothing)
        if r.snap.sim.alert_tick < 0 {
            r.snap.sim.radio_off_tick += r.snap.sim.ticks_per_day;
        } else {
            r.log(Ev::new("radio_station_silent"));
        }
    }
    // the official alert once enough people are infected or dead
    if r.snap.sim.alert_tick < 0 {
        let sim = &r.snap.sim;
        let h = &sim.H;
        let bad = (0..h.n as usize)
            .filter(|&i| {
                h.mode.data[i] != M_ESCAPED
                    && (h.infected.data[i]
                        || (!h.alive.data[i] && (h.death.data[i] == D_TURNED || h.death.data[i] == D_KILLED)))
            })
            .count() as i64;
        let witnesses = sim.saw.data.iter().filter(|&&x| x).count() as i64;
        let dt = sim.dt_min;
        if sim._alert_due < 0
            && (bad as f64 >= r.cfg.f("time.broadcast_after_infected")?
                || witnesses as f64 >= r.cfg.f("time.broadcast_after_witnesses")?)
        {
            // it takes the authorities a while to believe the calls
            r.snap.sim._alert_due = t + ticks_of_hours(r.cfg.f("time.alert_delay_hours")?, dt);
            r.log(
                Ev::new("reports")
                    .i("infected", bad)
                    .i("witnesses", witnesses)
                    .s("note", "911 lines light up; deputies sent to the hospital"),
            );
        }
        if r.snap.sim._alert_due >= 0 && t >= r.snap.sim._alert_due {
            r.snap.sim.alert_tick = t;
            r.snap.sim.panic_level = 1.0;
            let w = &r.snap.sim.world;
            let exit = w.exits[w.evac_exit as usize].name.clone();
            r.log(
                Ev::new("alert")
                    .s("note", &format!("emergency alert: evacuate the county by {exit}"))
                    .i("infected", bad),
            );
            setup_roadblocks(r);
            if r.cfg.b("traffic.cordon")? {
                let tpd = r.snap.sim.ticks_per_day;
                let c = t + ticks_of_hours(r.cfg.f("traffic.cordon_delay_hours")?, dt);
                r.snap.sim.cordon_tick = c;
                r.snap.sim.cordon_end_tick = c + (r.cfg.f("traffic.cordon_days")? * tpd as f64).trunc() as i64;
            }
        }
    }
    if t == r.snap.sim.cordon_tick {
        r.snap.sim.traffic.cordon = true;
        r.log(Ev::new("cordon").s("note", "the state seals the county line"));
    }
    if t == r.snap.sim.cordon_end_tick {
        r.snap.sim.traffic.cordon = false;
        r.log(Ev::new("cordon_lifted").s("note", "the soldiers on the county line are gone"));
    }
    r.snap.sim.panic_level *= 0.999;
    overrun(r);
    Ok(())
}

/// A roadblock with the dead in the street behind the queue is overrun.
fn overrun(r: &mut Run) {
    let sim = &r.snap.sim;
    if sim.posts.is_empty() || sim.posts_overrun {
        return;
    }
    let snd = &sim.sound;
    let cell = |x: f64, y: f64| {
        let cx = ((x / snd.cell as f64).trunc() as i64).clamp(0, snd.nx - 1);
        let cy = ((y / snd.cell as f64).trunc() as i64).clamp(0, snd.ny - 1);
        (cy * snd.nx + cx) as usize
    };
    // `self.z_near`: the very array z_cnt3 until the undead stage's first full recount, then the
    // 7x7 count of its own (C1 read z_cnt3, right only while they were one array)
    let near = super::z_near(sim);
    let Some(k) = sim.posts.iter().position(|p| near.data[cell(p.x, p.y)] > 12.0) else { return };
    let (px, py) = (sim.posts[k].x, sim.posts[k].y);
    let t = sim.tick;
    let h = &sim.H;
    let staff: Vec<usize> = (0..h.n as usize).filter(|&i| h.alive.data[i] && h.action.data[i] == A_GUARD).collect();
    let held = (t - sim.alert_tick) as f64 * sim.dt_min / 60.0;
    let deputies = format!("[{}]", staff.iter().take(10).map(|s| s.to_string()).collect::<Vec<_>>().join(","));
    // the people in the cars run for the bridge all at once
    let mut drivers: Vec<i64> = vec![];
    for &v in &sim.traffic.active.0 {
        let (vx, vy) = (sim.V.x.data[v as usize], sim.V.y.data[v as usize]);
        // float32 - python float stays float32 (NEP 50)
        if ((vx - px as f32).hypot(vy - py as f32)) < 1500.0 {
            if let Some((_, occ)) = sim.V.occ.0.iter().find(|(k, _)| *k == v) {
                drivers.extend(occ);
            }
        }
    }
    r.snap.sim.posts_overrun = true;
    r.log(
        Ev::new("roadblock_overrun")
            .i("x", round_half_even(px) as i64)
            .i("y", round_half_even(py) as i64)
            .f("held_hours", crate::init::py::py_round(held, 1))
            .raw("deputies", deputies)
            .s("note", "the undead come down the street behind the queue"),
    );
    let sim = &mut r.snap.sim;
    sim.traffic.roadblock.data.iter_mut().for_each(|x| *x = false);
    for s in staff {
        sim.H.decide_now.data[s] = true;
        sim.H.action.data[s] = A_STAY;
    }
    for q in drivers {
        let q = q as usize;
        sim.H.decide_now.data[q] = true;
        sim.H.fear.data[q] = (sim.H.fear.data[q] + 3.0).min(10.0);
    }
}

/// `Sim._setup_roadblocks`: the sheriff's posts on the bridges near the county seat.
fn setup_roadblocks(r: &mut Run) {
    let w = &r.snap.sim.world;
    let seat = &w.towns[0];
    let mut cands: Vec<(i64, f64, f64)> = vec![];
    for e in 0..w.e_u.data.len() {
        let (u, v) = (w.e_u.data[e], w.e_v.data[e]);
        if !(w.e_bridge.data[e] && u < v) {
            continue;
        }
        // (float32 + float32) / 2 stays float32, and so does float32 - a Python float (NEP 50);
        // math.hypot then works in doubles
        let x = (w.node_x.data[u as usize] + w.node_x.data[v as usize]) / 2.0;
        let y = (w.node_y.data[u as usize] + w.node_y.data[v as usize]) / 2.0;
        let (dx, dy) = (x - seat.x as f32, y - seat.y as f32);
        if f64::from(dx).hypot(f64::from(dy)) < seat.r + 1500.0 {
            cands.push((e as i64, f64::from(x), f64::from(y)));
        }
    }
    let mut posts = vec![];
    for &(e, x, y) in cands.iter().take(4) {
        let (u, v) = (w.e_u.data[e as usize], w.e_v.data[e as usize]);
        let back = r.edge_of[&(v, u)];
        // np.flatnonzero gives an np.int64, edge_of a Python int: the union keeps them apart
        posts.push(SimPostsItem {
            edges: vec![SimPostsItemEdgesItemUnion::V0(e), SimPostsItemEdgesItemUnion::V1(back)],
            x,
            y,
            staff: 0,
        });
    }
    if posts.is_empty() {
        return;
    }
    let list = format!(
        "[{}]",
        posts
            .iter()
            .map(|p| format!("[{},{}]", round_half_even(p.x) as i64, round_half_even(p.y) as i64))
            .collect::<Vec<_>>()
            .join(",")
    );
    let n = posts.len() as i64;
    r.snap.sim.posts.extend(posts);
    r.log(Ev::new("roadblocks").i("n", n).raw("posts", list).s("note", "the sheriff puts roadblocks on the bridges"));
}
