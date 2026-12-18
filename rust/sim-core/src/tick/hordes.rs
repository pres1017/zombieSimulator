//! `zombiesim/hordes.py`: crowds of the dead tracked as things with a name and a history.
//!
//! Every 36 ticks the outdoor dead are counted on a coarse grid; touching cells (8-connected)
//! with `horde_cell_min` or more each form a crowd, and a crowd of `horde_min_size` or more is a
//! horde. Hordes keep their id from one count to the next by who is in them.

use super::undead::Z_PRESS;
use super::{emit, Ev, Run};
use crate::error::Result;
use crate::init::py::py_round;
use crate::start::json_str;
use crate::state::generated::{HordesHVal, HordesHValWhy};

const EVERY: i64 = 36;
const MILESTONES: [i64; 7] = [100, 250, 500, 1000, 2500, 5000, 10000];

/// numpy's pairwise summation of a contiguous float32 array (float32 accumulators).
fn pairwise_f32(a: &[f32]) -> f32 {
    let n = a.len();
    if n < 8 {
        let mut s = -0.0f32;
        for &x in a {
            s += x;
        }
        s
    } else if n <= 128 {
        let mut r = [a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7]];
        let mut i = 8;
        while i < n - (n % 8) {
            for k in 0..8 {
                r[k] += a[i + k];
            }
            i += 8;
        }
        let mut s = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
        while i < n {
            s += a[i];
            i += 1;
        }
        s
    } else {
        let mut n2 = n / 2;
        n2 -= n2 % 8;
        pairwise_f32(&a[..n2]) + pairwise_f32(&a[n2..])
    }
}

/// `float(Z.x[members].mean())`: a float32 mean.
fn mean_f32(v: &[f32]) -> f64 {
    f64::from(pairwise_f32(v) / v.len() as f32)
}

/// Python's `round(x)` to an int (half to even).
fn round_int(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// The first of the most common values among sorted unique values: `v[argmax(c)]`, with its count.
fn mode_of(vals: impl Iterator<Item = i64>) -> Option<(i64, i64)> {
    let mut v: Vec<i64> = vals.collect();
    v.sort_unstable();
    let mut best: Option<(i64, i64)> = None;
    let mut k = 0;
    while k < v.len() {
        let mut j = k;
        while j < v.len() && v[j] == v[k] {
            j += 1;
        }
        let c = (j - k) as i64;
        if best.is_none_or(|b| c > b.1) {
            best = Some((v[k], c));
        }
        k = j;
    }
    best
}

/// `Hordes.at_building(b)`: the horde most of the dead targeting b belong to, or -1.
pub(super) fn at_building(r: &Run, b: i64) -> i64 {
    let z = &r.snap.sim.Z;
    let it = (0..z.n as usize)
        .filter(|&i| z.alive.data[i] && i64::from(z.tb.data[i]) == b && z.horde.data[i] >= 0)
        .map(|i| i64::from(z.horde.data[i]));
    mode_of(it).map_or(-1, |m| m.0)
}

/// `Sim.noise_source(k, x, y, t)`: the remembered noise of kind k nearest (x, y) around tick t.
fn noise_source(r: &Run, k: i64, x: f64, y: f64, t: i64) -> Option<(i64, i64)> {
    let mut best = None;
    let mut bd = 250.0;
    for &(tt, nx, ny, kk, who, b) in r.snap.sim.noises.iter().rev() {
        if tt < t - 6 {
            break;
        }
        if kk != k || tt > t + 1 {
            continue;
        }
        let d = (nx - x).hypot(ny - y);
        if d < bd {
            best = Some((who, b));
            bd = d;
        }
    }
    best
}

/// `Hordes.drawn_by(members, since)`: what set most of these dead walking since `since`.
pub(super) fn drawn_by(r: &Run, members: &[usize], since: i64) -> Option<HordesHValWhy> {
    let z = &r.snap.sim.Z;
    let m: Vec<usize> =
        members.iter().copied().filter(|&i| i64::from(z.lure_t.data[i]) >= since && z.lure_k.data[i] >= 0).collect();
    if m.len() < 5.max(members.len() / 10) {
        return None;
    }
    let key = |i: usize| i64::from(z.lure_k.data[i]) * 1_000_003 + (i64::from(z.lure_b.data[i]) + 1);
    let (top, cnt) = mode_of(m.iter().map(|&i| key(i)))?;
    let (k, b) = (top.div_euclid(1_000_003), top.rem_euclid(1_000_003) - 1);
    let mut zi = usize::MAX;
    for &i in &m {
        if key(i) == top && (zi == usize::MAX || z.lure_t.data[i] > z.lure_t.data[zi]) {
            zi = i;
        }
    }
    let sound =
        r.snap.sim.hordes.snd_name.0.iter().find(|(kk, _)| *kk == k).map_or("noise".to_string(), |(_, s)| s.clone());
    let (lx, ly) = (f64::from(z.lure_x.data[zi]), f64::from(z.lure_y.data[zi]));
    let src = noise_source(r, k, lx, ly, i64::from(z.lure_t.data[zi]));
    Some(HordesHValWhy {
        sound,
        n: cnt,
        bld: (b >= 0).then_some(b),
        by: src.and_then(|s| (s.0 >= 0).then_some(s.0)),
        x: round_int(lx),
        y: round_int(ly),
    })
}

/// A `drawn` dict as the event log writes it.
pub(super) fn why_json(w: &HordesHValWhy) -> String {
    let mut s = format!("{{\"sound\":{},\"n\":{}", json_str(&w.sound), w.n);
    if let Some(b) = w.bld {
        s += &format!(",\"bld\":{b}");
    }
    if let Some(b) = w.by {
        s += &format!(",\"by\":{b}");
    }
    s += &format!(",\"x\":{},\"y\":{}}}", w.x, w.y);
    s
}

/// 8-connected labels of a boolean grid, numbered by first cell in raster order (scipy's
/// `ndimage.label` with a 3x3 structure).
fn label(mask: &[bool], nx: usize, ny: usize) -> (Vec<usize>, usize) {
    let mut lab = vec![0usize; mask.len()];
    let mut nl = 0;
    let mut stack = vec![];
    for start in 0..mask.len() {
        if !mask[start] || lab[start] != 0 {
            continue;
        }
        nl += 1;
        lab[start] = nl;
        stack.push(start);
        while let Some(c) = stack.pop() {
            let (cx, cy) = ((c % nx) as i64, (c / nx) as i64);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let (x, y) = (cx + dx, cy + dy);
                    if x < 0 || y < 0 || x >= nx as i64 || y >= ny as i64 {
                        continue;
                    }
                    let k = y as usize * nx + x as usize;
                    if mask[k] && lab[k] == 0 {
                        lab[k] = nl;
                        stack.push(k);
                    }
                }
            }
        }
    }
    (lab, nl)
}

fn place(r: &Run, x: f64, y: f64) -> String {
    emit::describe_place(r, x, y)
}

fn get(r: &Run, h: i64) -> Option<&HordesHVal> {
    r.snap.sim.hordes.h.0.iter().find(|(k, _)| *k == h).map(|(_, v)| v)
}

fn get_mut(r: &mut Run, h: i64) -> &mut HordesHVal {
    &mut r.snap.sim.hordes.h.0.iter_mut().find(|(k, _)| *k == h).unwrap().1
}

/// `Hordes.step`
pub(super) fn step(r: &mut Run) -> Result<()> {
    let tick = r.snap.sim.tick;
    if tick % EVERY != 0 {
        return Ok(());
    }
    let n = r.snap.sim.Z.n as usize;
    if n == 0 {
        return Ok(());
    }
    let (min_size, min_cell) = (r.snap.sim.hordes.min_size, r.snap.sim.hordes.min_cell);
    let out: Vec<usize> = {
        let z = &r.snap.sim.Z;
        (0..n).filter(|&i| z.alive.data[i] && z.b.data[i] < 0).collect()
    };
    let old: Vec<i64> = out.iter().map(|&i| i64::from(r.snap.sim.Z.horde.data[i])).collect();
    let keep = 10.max(min_size.div_euclid(2));
    // (members, their horde at the last count)
    let mut comps: Vec<(Vec<usize>, Vec<i64>)> = vec![];
    if out.len() as i64 >= keep {
        let hd = &r.snap.sim.hordes;
        let (nx, ny) = (hd.nx as usize, hd.ny as usize);
        let cell = hd.cell as f32;
        let z = &r.snap.sim.Z;
        let cells: Vec<usize> = out
            .iter()
            .map(|&i| {
                let cx = ((z.x.data[i] / cell) as i64).clamp(0, nx as i64 - 1) as usize;
                let cy = ((z.y.data[i] / cell) as i64).clamp(0, ny as i64 - 1) as usize;
                cy * nx + cx
            })
            .collect();
        let mut cnt = vec![0i64; nx * ny];
        for &c in &cells {
            cnt[c] += 1;
        }
        let mask: Vec<bool> = cnt.iter().map(|&c| c >= min_cell).collect();
        let (lab, nl) = label(&mask, nx, ny);
        let zl: Vec<usize> = cells.iter().map(|&c| lab[c]).collect();
        let mut sizes = vec![0i64; nl + 1];
        for &l in &zl {
            sizes[l] += 1;
        }
        sizes[0] = 0;
        let mut by_label: Vec<Vec<usize>> = vec![vec![]; nl + 1];
        for (k, &l) in zl.iter().enumerate() {
            by_label[l].push(k);
        }
        for l in 1..=nl {
            if sizes[l] >= keep {
                let sel = &by_label[l];
                comps.push((sel.iter().map(|&k| out[k]).collect(), sel.iter().map(|&k| old[k]).collect()));
            }
        }
    }
    comps.sort_by_key(|c| std::cmp::Reverse(c.0.len())); // stable
    let mut claimed: Vec<(i64, usize)> = vec![];
    let mut found: Vec<(i64, Vec<usize>, Vec<i64>)> = vec![];
    for (members, prev) in comps {
        let mut hid = None;
        let mut parent: Option<i64> = None;
        let pv: Vec<i64> = prev.iter().copied().filter(|&p| p >= 0).collect();
        if !pv.is_empty() {
            let mut vals: Vec<(i64, i64)> = vec![];
            let mut s = pv.clone();
            s.sort_unstable();
            for v in s {
                match vals.last_mut() {
                    Some(l) if l.0 == v => l.1 += 1,
                    _ => vals.push((v, 1)),
                }
            }
            // numpy's argsort(-cts) does not promise an order among equal counts: here ties go to
            // the lower horde id (see docs/engine-phase3-c3.md)
            let mut order: Vec<usize> = (0..vals.len()).collect();
            order.sort_by_key(|&k| std::cmp::Reverse(vals[k].1));
            for k in order {
                let (h, ct) = vals[k];
                let Some(info) = get(r, h) else { continue };
                if claimed.iter().any(|c| c.0 == h) {
                    parent = parent.or(Some(h));
                    continue;
                }
                if ct as f64 >= 0.25 * (members.len() as i64).min(info.n) as f64 {
                    hid = Some(h);
                    break;
                }
            }
        }
        let hid = match hid {
            Some(h) => h,
            None => {
                if (members.len() as i64) < min_size {
                    continue;
                }
                new_horde(r, &members, parent)
            }
        };
        claimed.push((hid, members.len()));
        for &m in &members {
            r.snap.sim.Z.horde.data[m] = hid as i32;
        }
        found.push((hid, members, prev));
    }
    // hordes absorbed into another, or thinned out (missing from two counts running)
    let unclaimed: Vec<i64> =
        r.snap.sim.hordes.h.0.iter().map(|(k, _)| *k).filter(|k| !claimed.iter().any(|c| c.0 == *k)).collect();
    let tpd = r.snap.sim.ticks_per_day;
    for h in unclaimed {
        let info = get_mut(r, h);
        info.miss += 1;
        if info.miss < 2 {
            continue;
        }
        let at = r.snap.sim.hordes.h.0.iter().position(|(k, _)| *k == h).unwrap();
        let (_, info) = r.snap.sim.hordes.h.0.remove(at);
        if !info.ok {
            continue;
        }
        let mut into = -1;
        for (hid, _, prev) in &found {
            if prev.iter().filter(|&&p| p == h).count() as f64 >= 0.4 * info.n as f64 {
                into = *hid;
                break;
            }
        }
        let day = py_round(tick as f64 / tpd as f64, 1);
        let pl = place(r, info.x, info.y);
        if into >= 0 && get(r, into).is_some_and(|i| i.ok) {
            r.log(Ev::new("horde_merged").i("h", h).i("into", into).i("n", info.n).s("place", &pl));
        } else {
            let days = py_round(day - info.born as f64 / tpd as f64, 1);
            r.log(
                Ev::new("horde_dispersed")
                    .i("h", h)
                    .i("peak", info.peak)
                    .i("n", info.n)
                    .f("days", days)
                    .s("place", &pl),
            );
        }
    }
    for (hid, members, _) in found {
        update(r, hid, &members);
    }
    Ok(())
}

fn xy_mean(r: &Run, members: &[usize]) -> (f64, f64) {
    let z = &r.snap.sim.Z;
    let xs: Vec<f32> = members.iter().map(|&i| z.x.data[i]).collect();
    let ys: Vec<f32> = members.iter().map(|&i| z.y.data[i]).collect();
    (mean_f32(&xs), mean_f32(&ys))
}

/// `Hordes._new`
fn new_horde(r: &mut Run, members: &[usize], parent: Option<i64>) -> i64 {
    let tick = r.snap.sim.tick;
    let hid = r.snap.sim.hordes.next_id;
    r.snap.sim.hordes.next_id += 1;
    let (x, y) = xy_mean(r, members);
    let why = drawn_by(r, members, tick - 2 * EVERY);
    let n = members.len() as i64;
    let v = HordesHVal {
        n,
        peak: n,
        x,
        y,
        lx: x,
        ly: y,
        born: tick,
        moved: tick,
        mile: 0,
        ok: false,
        seen: 0,
        parent,
        why,
        miss: 0,
        logged_peak: None,
    };
    let h = &mut r.snap.sim.hordes.h.0;
    match h.iter_mut().find(|(k, _)| *k == hid) {
        Some(e) => e.1 = v,
        None => h.push((hid, v)),
    }
    hid
}

/// `Hordes._announce`: a horde that held together for two counts gets its first log line.
fn announce(r: &mut Run, hid: i64) {
    let info = get_mut(r, hid);
    info.ok = true;
    let info = info.clone();
    let mut ev = Ev::new(match info.parent {
        Some(p) if get(r, p).is_some_and(|i| i.ok) => "horde_split",
        _ => "horde_formed",
    });
    if ev_is_split(&info, r) {
        ev = ev.i("frm", info.parent.unwrap());
    }
    ev = ev
        .i("h", hid)
        .i("n", info.n)
        .i("x", round_int(info.x))
        .i("y", round_int(info.y))
        .s("place", &place(r, info.x, info.y));
    if let Some(w) = &info.why {
        ev = ev.raw("drawn", why_json(w));
    }
    r.log(ev);
}

fn ev_is_split(info: &HordesHVal, r: &Run) -> bool {
    info.parent.is_some_and(|p| get(r, p).is_some_and(|i| i.ok))
}

/// `Hordes._update`
fn update(r: &mut Run, hid: i64, members: &[usize]) {
    let tick = r.snap.sim.tick;
    let n = members.len() as i64;
    let (x, y) = xy_mean(r, members);
    let min_size = r.snap.sim.hordes.min_size;
    {
        let info = get_mut(r, hid);
        info.n = n;
        info.x = x;
        info.y = y;
        info.peak = info.peak.max(n);
        info.miss = 0;
        info.seen += 1;
    }
    if !get(r, hid).unwrap().ok {
        if get(r, hid).unwrap().seen >= 2 && n >= min_size {
            announce(r, hid);
        } else {
            return;
        }
    }
    loop {
        let info = get(r, hid).unwrap();
        let mile = info.mile as usize;
        if mile >= MILESTONES.len() || n < MILESTONES[mile] {
            break;
        }
        if MILESTONES[mile] > info.logged_peak.unwrap_or(0) && n >= 2 * min_size {
            let pl = place(r, x, y);
            r.log(Ev::new("horde_grew").i("h", hid).i("n", n).i("size", MILESTONES[mile]).s("place", &pl));
            get_mut(r, hid).logged_peak = Some(MILESTONES[mile]);
        }
        get_mut(r, hid).mile += 1;
    }
    let info = get(r, hid).unwrap().clone();
    let d = (x - info.lx).hypot(y - info.ly);
    if d >= r.snap.sim.hordes.move_log_m {
        let hours = round_int((tick - info.moved) as f64 * r.snap.sim.dt_min / 60.0);
        let mut ev = Ev::new("horde_moved")
            .i("h", hid)
            .i("n", n)
            .f("km", py_round(d / 1000.0, 1))
            .s("frm", &place(r, info.lx, info.ly))
            .s("to", &place(r, x, y))
            .i("x", round_int(x))
            .i("y", round_int(y))
            .i("hours", hours);
        if let Some(w) = drawn_by(r, members, info.moved) {
            ev = ev.raw("drawn", why_json(&w));
        }
        r.log(ev);
        let info = get_mut(r, hid);
        info.lx = x;
        info.ly = y;
        info.moved = tick;
    }
    // at the walls of a building with people in it
    let pr: Vec<usize> = members.iter().copied().filter(|&i| r.snap.sim.Z.state.data[i] == Z_PRESS).collect();
    if pr.len() >= 20 {
        let Some((b, c)) = mode_of(pr.iter().map(|&i| i64::from(r.snap.sim.Z.tb.data[i]))) else { return };
        let s = &r.snap.sim;
        if b >= 0 && c >= 20 && s.b_occ.data[b as usize] > 0 && !s.hordes.sieges.0.contains(&(hid, b)) {
            let sg = &mut r.snap.sim.hordes.sieges.0;
            let at = sg.partition_point(|e| *e < (hid, b));
            sg.insert(at, (hid, b));
            let inside = i64::from(r.snap.sim.b_occ.data[b as usize]);
            let mut ev = Ev::new("horde_siege")
                .i("h", hid)
                .i("bld", b)
                .i("n", c)
                .i("inside", inside)
                .s("name", &emit::building_label(r, b));
            let at_b: Vec<usize> = pr.iter().copied().filter(|&i| i64::from(r.snap.sim.Z.tb.data[i]) == b).collect();
            if let Some(w) = drawn_by(r, &at_b, tick - 2 * r.snap.sim.ticks_per_day) {
                ev = ev.raw("drawn", why_json(&w));
            }
            r.log(ev);
        }
    }
}
