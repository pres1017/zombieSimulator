//! `Utilities.tick` (zombiesim/utilities.py): the rest of Texas, the power grid and the town's
//! water, once a tick, hourly work on the hour. Draws come from the utilities' own generator
//! (`util.rng`, `[seed, 55]`) in Python's order.

use super::{Ev, Run};
use crate::error::{Error, Result};
use crate::init::py::py_round;
use crate::rng::Generator;
use crate::start::pyops::{floordiv_f32, round_half_even};
use crate::state::generated::{UtilitiesDailyItem, UtilitiesOutagesItemItemUnion as O};

const M_ESCAPED: i8 = 3;
const PHASES: [&str; 4] = ["contained", "strained", "emergency", "collapse"];

pub(super) fn tick(r: &mut Run) -> Result<()> {
    let mut g = r.util_rng();
    let res = tick_with(r, &mut g);
    r.snap.sim.util.rng = g.state().into();
    res
}

fn tick_with(r: &mut Run, g: &mut Generator) -> Result<()> {
    let t = r.snap.sim.tick;
    if t % r.snap.sim.util.tph == 0 {
        hourly(r, g)?;
    }
    // the plant's generator burns while the plant runs without the grid
    let dt = r.snap.sim.dt_min;
    let u = &mut r.snap.sim.util;
    if u.plant_running && u.plant_on_gen {
        u.plant_fuel = (u.plant_fuel - dt / 60.0).max(0.0);
    }
    Ok(())
}

fn hourly(r: &mut Run, g: &mut Generator) -> Result<()> {
    let t = r.snap.sim.tick;
    if r.snap.sim.util.mode == "collapse" {
        // outside.mode: collapse -- the old fixed days
        if r.snap.sim.util.grid_up && t >= r.snap.sim.power_fail_tick {
            r.snap.sim.util.stress = 1.0;
            grid_down(r, "the power goes off across the county")?;
        }
    } else {
        outside(r)?;
        zombies_per_feeder(r);
        faults(r, g)?;
        repairs(r, g)?;
        rolling(r, g)?;
    }
    let u = &mut r.snap.sim.util;
    let up = u.grid_up;
    for (b, &f) in u.b_feeder.data.iter().enumerate() {
        let f = f as usize;
        u.b_power.data[b] = up && u.f_on.data[f] && !u.f_shed.data[f];
    }
    plant(r, g)?;
    if t % r.snap.sim.ticks_per_day == 0 {
        let day = r.day();
        let left = operators_left(r).iter().filter(|&&x| x).count() as i64;
        let u = &mut r.snap.sim.util;
        let on = u.b_power.data.iter().filter(|&&x| x).count() as f64;
        u.daily.push(UtilitiesDailyItem {
            day,
            stress: py_round(u.stress, 3),
            grid: u.grid_up,
            powered: py_round(on / u.b_power.data.len() as f64, 3),
            water: u.water_on,
            plant: u.plant_running,
            fuel: py_round(u.plant_fuel, 1),
            operators: left,
        });
    }
    Ok(())
}

/// Texas follows the county: its losses, scaled by how far the virus has spread.
fn outside(r: &mut Run) -> Result<()> {
    let sim = &r.snap.sim;
    let h = &sim.H;
    let mut gone = 0i64;
    for i in 0..h.n as usize {
        let here = h.mode.data[i] != M_ESCAPED;
        if here && (!h.alive.data[i] || h.infected.data[i]) {
            gone += 1;
        }
    }
    let loss = gone as f64 / (h.n.max(1)) as f64;
    let severity = (loss / r.cfg.f("outside.loss_for_collapse")?).min(1.0);
    let u = &sim.util;
    let target = (u.presence * severity + sim.evacuation.pressure).min(1.0);
    let days =
        if target > u.stress { r.cfg.f("outside.follow_days_up")? } else { r.cfg.f("outside.follow_days_down")? };
    let stress = u.stress + (target - u.stress) * (1.0 / (24.0 * days.max(0.05))).min(1.0);
    r.snap.sim.util.stress = stress;
    if r.snap.sim.alert_tick >= 0 && !r.snap.sim.util._announced {
        r.snap.sim.util._announced = true;
        let p = r.snap.sim.util.presence;
        let note = if p <= 0.05 && r.snap.sim.evacuation.incidents == 0 {
            "the radio says it is only here: the rest of Texas is fine and watching Navarro"
        } else if p < 0.5 {
            "the radio says there are cases in a few other counties, all of them being dealt with"
        } else {
            "the radio says it is in Dallas, Waco and Houston too; the governor calls out the Guard"
        };
        r.log(Ev::new("outside").f("presence", py_round(p, 2)).f("stress", py_round(stress, 3)).s("note", note));
    }
    let u = &r.snap.sim.util;
    let ph = u.phase_at.iter().enumerate().filter(|(_, &a)| stress >= a).map(|(k, _)| k as i64).max().unwrap_or(0);
    if ph != u.phase {
        let up = ph > u.phase;
        let note = match (ph, up) {
            (1, true) => "the news from outside gets worse: hospitals in other counties are filling up",
            (2, true) => "outside the county, the state is in a full emergency: the National Guard is everywhere and stretched thin",
            (3, true) => "the radio goes quiet about the rest of Texas; the cities are going the way of the county",
            (0, false) => "the news from outside is calmer: the state says it has things in hand",
            (1, false) => "the state says the worst is past, outside the county",
            (2, false) => "the state is pulling itself together, outside the county",
            _ => "",
        };
        r.log(Ev::new("outside").s("phase", PHASES[ph as usize]).f("stress", py_round(stress, 3)).s("note", note));
        r.snap.sim.util.phase = ph;
    }
    // the grid: it holds unless the state as a whole is going under
    if r.snap.sim.util.grid_up {
        let t = r.snap.sim.tick;
        if stress >= r.cfg.f("outside.grid_fails_at")? {
            let since = *r.snap.sim.util._over_since.get_or_insert(t);
            let hold = r.cfg.f("outside.grid_fail_hold_days")? * r.snap.sim.ticks_per_day as f64;
            if (t - since) as f64 >= hold {
                grid_down(r, "the grid goes down: the power is off across the county, and across most of Texas")?;
            }
        } else {
            r.snap.sim.util._over_since = None;
        }
    }
    Ok(())
}

fn grid_down(r: &mut Run, note: &str) -> Result<()> {
    let t = r.snap.sim.tick;
    let u = &mut r.snap.sim.util;
    u.grid_up = false;
    u.grid_down_tick = Some(t);
    let open: Vec<i64> = u._open.0.iter().map(|x| x.0).collect();
    for f in open {
        close(r, f)?;
    }
    r.snap.sim.util.outages.push(vec![Some(O::V0(-1)), Some(O::V0(t)), None, Some(O::V1("grid".into()))]);
    r.log(Ev::new("power_out").s("note", note));
    Ok(())
}

fn zombies_per_feeder(r: &mut Run) {
    let sim = &mut r.snap.sim;
    let z = &sim.Z;
    let u = &mut sim.util;
    u.f_zombies.data.iter_mut().for_each(|x| *x = 0);
    let cell = u.cell as f32;
    for i in 0..z.alive.data.len() {
        if !z.alive.data[i] {
            continue;
        }
        let key = floordiv_f32(z.y.data[i], cell) as i64 * u.nxc + floordiv_f32(z.x.data[i], cell) as i64;
        let f = u.keys.data.partition_point(|&k| k < key).min(u.nf as usize - 1);
        if u.keys.data[f] == key {
            u.f_zombies.data[f] += 1;
        }
    }
}

/// `Utilities.on_crash`: a car crash may take out a pole (the modelled grid only; its own rng).
pub(crate) fn on_crash(r: &mut Run, x: f64, y: f64) -> Result<()> {
    if r.snap.sim.util.mode != "model" {
        return Ok(());
    }
    let p = r.cfg.f("power.crash_fault")?;
    let mut g = Generator::from_state(r.snap.sim.util.rng.into());
    let res = (|| {
        if g.random() >= p {
            return Ok(());
        }
        let u = &r.snap.sim.util;
        let key = (y / u.cell).floor() as i64 * u.nxc + (x / u.cell).floor() as i64;
        let f = u.keys.data.partition_point(|&k| k < key);
        if f < u.nf as usize && u.keys.data[f] == key && u.f_on.data[f] {
            fault(r, &mut g, &[f], "a car hit a power pole")?;
        }
        Ok(())
    })();
    r.snap.sim.util.rng = g.state().into();
    res
}

fn fault(r: &mut Run, g: &mut Generator, fs: &[usize], cause: &str) -> Result<()> {
    let (lo, hi) = r.cfg.pair("power.repair_hours")?;
    let t = r.snap.sim.tick;
    for &f in fs {
        let u = &mut r.snap.sim.util;
        if !u.f_on.data[f] {
            continue;
        }
        u.f_on.data[f] = false;
        u.f_cause[f] = cause.to_string();
        u.f_ready.data[f] = t + (g.uniform(lo, hi)? * u.tph as f64).trunc() as i64;
        // a dict: a feeder already open (a rolling blackout) keeps its place with the new cause
        match u._open.0.iter_mut().find(|x| x.0 == f as i64) {
            Some(x) => x.1 = (t, cause.to_string()),
            None => u._open.0.push((f as i64, (t, cause.to_string()))),
        }
        u.faults += 1;
        if r.snap.sim.alert_tick >= 0 && u.f_nb.data[f] >= 20 {
            let (x, y, n) = (u.f_x.data[f], u.f_y.data[f], u.f_nb.data[f]);
            r.log(
                Ev::new("power_fault")
                    .i("feeder", f as i64)
                    .i("x", round_half_even(x) as i64)
                    .i("y", round_half_even(y) as i64)
                    .i("n", n)
                    .s("cause", cause),
            );
        }
    }
    Ok(())
}

/// `_close`: `_open.pop(f)` (a KeyError in Python when it is not open: an error here too)
fn close(r: &mut Run, f: i64) -> Result<()> {
    let t = r.snap.sim.tick;
    let u = &mut r.snap.sim.util;
    let k = u._open.0.iter().position(|x| x.0 == f).ok_or_else(|| Error::new(format!("feeder {f}: no open outage")))?;
    let (_, (t0, cause)) = u._open.0.remove(k);
    u.outages.push(vec![Some(O::V0(f)), Some(O::V0(t0)), Some(O::V0(t)), Some(O::V1(cause))]);
    Ok(())
}

fn draws(g: &mut Generator, n: usize) -> Vec<f64> {
    let mut v = vec![0.0; n];
    g.random_fill(&mut v);
    v
}

fn faults(r: &mut Run, g: &mut Generator) -> Result<()> {
    if !r.snap.sim.util.grid_up {
        return Ok(());
    }
    let on: Vec<usize> = (0..r.snap.sim.util.nf as usize).filter(|&f| r.snap.sim.util.f_on.data[f]).collect();
    let p = r.cfg.f("power.fault_per_day")? / 24.0;
    let d = draws(g, on.len());
    let hit: Vec<usize> = on.iter().zip(&d).filter(|(_, &x)| x < p).map(|(&f, _)| f).collect();
    fault(r, g, &hit, "a line came down")?;
    let t = r.snap.sim.tick;
    if t >= r.snap.sim.util.next_storm {
        let days = g.exponential(r.cfg.f("power.storm_every_days")?)?;
        r.snap.sim.util.next_storm = t + ((days * r.snap.sim.ticks_per_day as f64).trunc() as i64).max(1);
        let (lo, hi) = r.cfg.pair("power.storm_fault")?;
        let share = g.uniform(lo, hi)?;
        let d = draws(g, on.len());
        let hit: Vec<usize> = on.iter().zip(&d).filter(|(_, &x)| x < share).map(|(&f, _)| f).collect();
        fault(r, g, &hit, "a thunderstorm")?;
        let n = hit.len();
        r.log(
            Ev::new("storm")
                .i("n", n as i64)
                .f("share", py_round(share, 2))
                .s("note", &format!("a line of thunderstorms crosses the county; the power goes out in {n} places")),
        );
    }
    Ok(())
}

/// `Utilities.crews_coming`: the share of the usual line crews that can still be sent in.
fn crews_coming(r: &Run) -> Result<f64> {
    let u = &r.snap.sim.util;
    if !u.grid_up {
        return Ok(0.0);
    }
    Ok((1.0 - u.stress / r.cfg.f("outside.crews_until")?).max(0.0))
}

fn repairs(r: &mut Run, g: &mut Generator) -> Result<()> {
    let down: Vec<usize> = (0..r.snap.sim.util.nf as usize).filter(|&f| !r.snap.sim.util.f_on.data[f]).collect();
    if down.is_empty() {
        return Ok(());
    }
    let cap = crews_coming(r)?;
    if cap <= 0.0 {
        return Ok(());
    }
    let safe = r.cfg.i("power.crew_safe_zombies")?;
    let d = draws(g, down.len());
    let t = r.snap.sim.tick;
    let ok: Vec<usize> = {
        let u = &r.snap.sim.util;
        down.iter()
            .zip(&d)
            .filter(|(&f, &x)| {
                let safe_n = if u.f_critical.data[f] { 3 } else { 1 } * safe;
                t >= u.f_ready.data[f] && i64::from(u.f_zombies.data[f]) <= safe_n && x < cap
            })
            .map(|(&f, _)| f)
            .collect()
    };
    for f in ok {
        r.snap.sim.util.f_on.data[f] = true;
        close(r, f as i64)?;
        let u = &mut r.snap.sim.util;
        u.repairs += 1;
        if r.snap.sim.alert_tick >= 0 && u.f_nb.data[f] >= 20 {
            let (x, y, n) = (u.f_x.data[f], u.f_y.data[f], u.f_nb.data[f]);
            r.log(
                Ev::new("power_restored")
                    .i("feeder", f as i64)
                    .i("x", round_half_even(x) as i64)
                    .i("y", round_half_even(y) as i64)
                    .i("n", n)
                    .s("note", "a line crew under escort gets the power back on"),
            );
        }
    }
    Ok(())
}

/// Rolling blackouts in the evening peak while the state grid is strained.
fn rolling(r: &mut Run, g: &mut Generator) -> Result<()> {
    let (lo, hi) = (r.cfg.f("outside.blackouts_at")?, r.cfg.f("outside.grid_fails_at")?);
    let h = r.hour();
    let t = r.snap.sim.tick;
    let was = r.snap.sim.util.f_shed.data.clone();
    let u = &mut r.snap.sim.util;
    u.f_shed.data.iter_mut().for_each(|x| *x = false);
    if u.grid_up && lo <= u.stress && (16.5..22.5).contains(&h) {
        let share = 0.15 + 0.45 * ((u.stress - lo) / (hi - lo).max(0.01)).min(1.0);
        let d = draws(g, u.nf as usize);
        for (f, x) in d.iter().enumerate() {
            if *x < share {
                u.f_shed.data[f] = true;
            }
        }
        if !u._blackouts_logged {
            u._blackouts_logged = true;
            r.log(Ev::new("blackouts").s("note", "rolling blackouts: the state grid can't carry the evening load"));
        }
    }
    let u = &mut r.snap.sim.util;
    for f in 0..u.nf as usize {
        if u.f_shed.data[f] && !was[f] && u.f_on.data[f] && !u._open.0.iter().any(|x| x.0 == f as i64) {
            u._open.0.push((f as i64, (t, "rolling blackout".into())));
        }
    }
    for f in 0..r.snap.sim.util.nf as usize {
        let u = &r.snap.sim.util;
        if was[f] && !u.f_shed.data[f] && u._open.0.iter().any(|x| x.0 == f as i64 && x.1 .1 == "rolling blackout") {
            close(r, f as i64)?;
        }
    }
    Ok(())
}

fn operators_left(r: &Run) -> Vec<bool> {
    let sim = &r.snap.sim;
    let u = &sim.util;
    u.operators
        .data
        .iter()
        .zip(&u.op_quit.data)
        .map(|(&i, &q)| {
            let i = i as usize;
            sim.H.alive.data[i] && sim.H.mode.data[i] != M_ESCAPED && !q
        })
        .collect()
}

/// The water plant: operators, power or diesel, the towers.
fn plant(r: &mut Run, g: &mut Generator) -> Result<()> {
    let b = r.snap.sim.util.plant;
    if b < 0 {
        return Ok(());
    }
    let bu = b as usize;
    let t = r.snap.sim.tick;
    let (px, py) = (f64::from(r.snap.sim.world.b.x.data[bu]), f64::from(r.snap.sim.world.b.y.data[bu]));
    let z_near = if t != 0 {
        let s = &r.snap.sim.sound;
        let cx = ((px / s.cell as f64).trunc() as i64).clamp(0, s.nx - 1);
        let cy = ((py / s.cell as f64).trunc() as i64).clamp(0, s.ny - 1);
        f64::from(r.snap.sim.z_cnt3.data[(cy * s.nx + cx) as usize])
    } else {
        0.0
    };
    let overrun = z_near >= r.cfg.f("water.plant_overrun_zombies")?;
    // operators: alive, still around, not cornered where they are, and still willing
    let ops: Vec<i64> = r.snap.sim.util.operators.data.clone();
    if t % r.snap.sim.ticks_per_day == 0 && r.snap.sim.alert_tick >= 0 && !ops.is_empty() {
        let (lo, hi) = r.cfg.pair("water.operator_quit_per_day")?;
        let q = lo + (hi - lo) * r.snap.sim.util.stress;
        let left = operators_left(r);
        let d = draws(g, ops.len());
        let quit: Vec<bool> = left.iter().zip(&d).map(|(&l, &x)| l && x < q).collect();
        for (k, &qk) in quit.iter().enumerate() {
            if qk {
                r.snap.sim.util.op_quit.data[k] = true;
            }
        }
        for (k, &qk) in quit.iter().enumerate() {
            if qk {
                r.log(Ev::new("quit_post").i("a", ops[k]).i("bld", b).s("note", "stops going in to the water plant"));
            }
        }
    }
    let left = operators_left(r);
    let staffed = {
        let sim = &r.snap.sim;
        let h = &sim.H;
        ops.iter().zip(&left).any(|(&i, &l)| {
            let i = i as usize;
            // float32 - a Python float stays float32 (NEP 50), np.hypot in float32
            let d = (h.x.data[i] - px as f32).hypot(h.y.data[i] - py as f32);
            let hb = h.b.data[i];
            let k = hb.max(0) as usize;
            let cornered = hb >= 0 && (sim.z_in_b.data[k] > 0 || sim.b_pressure.data[k] > 0);
            l && d < 20000.0 && !cornered
        })
    };
    // with its own people gone, a working state sends operators in under escort
    let model = r.snap.sim.util.mode == "model";
    let outside = !staffed && crews_coming(r)? > 0.5 && model;
    if outside != r.snap.sim.util.outside_staff && r.snap.sim.alert_tick >= 0 {
        if outside {
            r.log(
                Ev::new("outside_staff")
                    .i("bld", b)
                    .s("note", "the state sends operators in under escort to keep the water plant going"),
            );
        }
        r.snap.sim.util.outside_staff = outside;
    }
    let staffed = (staffed || outside) && !overrun;
    let grid = r.snap.sim.util.b_power.data[bu];
    // fuel trucks for the generator while the state still sends them
    let gen_hours = r.cfg.f("water.plant_gen_hours")?;
    let every = r.cfg.f("water.delivery_every_hours")?;
    let crews = crews_coming(r)?;
    {
        let u = &mut r.snap.sim.util;
        if model
            && crews > 0.3
            && !overrun
            && (t - u.last_delivery) as f64 >= every * u.tph as f64
            && u.plant_fuel < gen_hours * 0.75
        {
            u.plant_fuel = gen_hours;
            u.last_delivery = t;
            u.deliveries += 1;
            if u.deliveries == 1 {
                r.log(
                    Ev::new("fuel_delivery")
                        .i("bld", b)
                        .s("note", "an escorted tanker tops up the water plant's generator"),
                );
            }
        }
    }
    let u = &mut r.snap.sim.util;
    let powered = grid || u.plant_fuel > 0.0;
    u.plant_on_gen = staffed && !grid && u.plant_fuel > 0.0;
    let mut running = staffed && powered;
    if u.mode == "collapse" && t >= r.snap.sim.water_fail_tick {
        running = false;
        u.storage = 0.0;
    }
    let why = if running {
        ""
    } else if overrun {
        "the undead are all around it"
    } else if !staffed {
        "nobody is left to run it"
    } else {
        "no power and no diesel"
    };
    if running != u.plant_running {
        if running {
            r.log(Ev::new("plant_on").i("bld", b).s("note", "the water plant is running again"));
        } else {
            r.log(Ev::new("plant_off").i("bld", b).s("why", why).s("note", &format!("the water plant stops: {why}")));
        }
        r.snap.sim.util.plant_running = running;
    }
    let storage_hours = r.cfg.f("water.storage_hours")?;
    let u = &mut r.snap.sim.util;
    u.plant_why = why.to_string();
    // the water towers carry the town for a while after the plant stops
    u.storage = if running { storage_hours.min(u.storage + 3.0) } else { (u.storage - 1.0).max(0.0) };
    let on = u.storage > 0.0;
    if on != u.water_on {
        u.water_on = on;
        if !on {
            if u.water_fail_tick.is_none() {
                u.water_fail_tick = Some(t);
            }
            u.water_off.push(vec![Some(t), None]);
            r.log(Ev::new("water_out").s("note", &format!("water pressure in town fails ({why})")));
        } else {
            u.water_back += 1;
            if let Some(last) = u.water_off.last_mut() {
                last[1] = Some(t);
            }
            r.log(Ev::new("water_back").s("note", "water comes back on in town"));
        }
    }
    Ok(())
}
