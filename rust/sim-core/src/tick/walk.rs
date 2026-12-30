//! C4e.1: the living on foot (`Actions.tick_walkers`, `Sim._look_ahead`), after decisions.
//! Python's `zombiesim/actions.py` and `sim.py` are the design reference, not the specification
//! (docs/rust-migration-priorities.md).
//!
//! A trip that routines or decisions leave pending (`b = -1`, on foot, moving, target and
//! destination set, no route) gets its route on its first step here (`_walk`'s `_land_route`:
//! the streets in and between towns, straight across for short hops or when running, never
//! through water; the marina and a boat for the island). Walkers cover their pace in metres a
//! tick (slower at night), up to ten waypoints; followers keep beside their leader; at the end
//! of the route they arrive (`arrive_at_building`: no room, a host at the door, the party in
//! with them, a family group, a bitten member locked away), go in to work or school (a
//! commute), or reach the county line (`reach_county_line`: the cordon, screening, escape).
//! Walkers coming up to a door see what is around it and may turn back (`_look_ahead`).
//!
//! Not yet (C4e.1 second part): what an arrival sets off beyond going in (scavenging, errands,
//! treatment, raids, an enclave's gate), and a leader leaving slow followers behind
//! (`_slowest`). Car trips (`rode` set) wait for the traffic stage (C4e.2).

use crate::tick::hash::HashMap;

use super::decide::{self, ftf, World};

pub(crate) mod arrival;
use super::Ev;
use super::Run;
use crate::error::Result;
use crate::geo::kdtree::KdTree;
use crate::geo::roadindex::RoadIndex;
use crate::pop::Rel;
use crate::rng::Generator;
use crate::router::{Router, TreeStore, BLOCKED_COST};
pub(super) use arrival::close_errand;

const M_INSIDE: i8 = 0;
const M_WALK: i8 = 1;
const M_ESCAPED: i8 = 3;
/// Python's `Router.path` default: a way longer than this many nodes is no way.
const MAX_NODES: usize = 4000;
/// "for good" in `sim._shun`: a door shut on someone (Python's `sim._refused`), kept with the
/// doors they keep away from for now, which `refused_for` unites with it anyway
pub(crate) const FOR_GOOD: i64 = i64::MAX;

/// The road network for walkers: the router (with the closures as the state has them), the
/// nearest-road index and the nodes' tree. Built on first use, not state; the router's cached
/// trees never change an answer (milestone A).
pub(crate) struct Nav {
    pub(super) router: Router,
    road: RoadIndex,
    pub(super) nodes: KdTree,
    blocked_version: i64,
}

pub(super) fn nav(r: &mut Run) -> Result<&mut Nav> {
    if r.nav.is_none() {
        let w = &r.snap.sim.world;
        let roads = crate::roads::Roads {
            node_x: w.node_x.data.clone(),
            node_y: w.node_y.data.clone(),
            e_u: w.e_u.data.iter().map(|&u| u as u32).collect(),
            e_v: w.e_v.data.iter().map(|&v| v as u32).collect(),
            e_len: w.e_len.data.clone(),
            e_speed: w.e_speed.data.clone(),
        };
        let router = Router::new(roads, r.snap.sim.router.max_cache.max(0) as usize, TreeStore::Compact)?;
        let road = RoadIndex::new(&w.node_x.data, &w.node_y.data, &w.e_u.data, &w.e_v.data, &w.e_len.data, 40.0)?;
        let nodes = KdTree::new(
            w.node_x.data.iter().zip(&w.node_y.data).map(|(&x, &y)| [f64::from(x), f64::from(y)]).collect(),
        );
        r.nav = Some(Box::new(Nav { router, road, nodes, blocked_version: -1 }));
    }
    let version = r.snap.sim.router.version;
    let nv = r.nav.as_mut().unwrap();
    if nv.blocked_version != version {
        let blocked = &r.snap.sim.router.blocked.data;
        nv.router.set_blocked_many(blocked.iter().enumerate().map(|(e, &b)| (e, b)));
        nv.blocked_version = version;
    }
    Ok(r.nav.as_mut().unwrap())
}

/// The place on the road that is nearest to somewhere.
pub(super) fn road_near(r: &mut Run, x: f64, y: f64) -> Result<(f64, f64)> {
    nav(r)?;
    let (nv, w) = (r.nav.as_ref().unwrap(), &r.snap.sim.world);
    let p = nv.road.nearest(&w.node_x.data, &w.node_y.data, &w.e_u.data, &w.e_v.data, x, y)?;
    Ok((p.1, p.2))
}

/// What the walk stage did, for the stage report.
#[derive(Default)]
pub(crate) struct Tally {
    routed: u64,
    walked: u64,
    arrived: u64,
    commuted_in: u64,
    no_room: u64,
    took_in: u64,
    refused: u64,
    reached_line: u64,
    escaped: u64,
    turned_back_cordon: u64,
    screened_back: u64,
    boats: u64,
    no_boat: u64,
    no_way: u64,
    lifts: u64,
    followers_in: u64,
    followers_released: u64,
    turned_from_door: u64,
    awaiting_car: u64,
    stranded: u64,
    left_behind: u64,
    kin_stayed: u64,
    waited_for: u64,
    horde_stops: u64,
    gate_ok: u64,
    gate_shut: u64,
    scavenged: u64,
    errand_on: u64,
    errand_back: u64,
    errand_done: u64,
}

impl Tally {
    pub(crate) fn changes(&self) -> Vec<String> {
        let mut out = vec![];
        let mut put = |k: &str, v: u64| {
            if v > 0 {
                out.push(format!("walk.{k}: {v}"));
            }
        };
        put("routed", self.routed);
        put("walked", self.walked);
        put("arrived", self.arrived);
        put("commuted_in", self.commuted_in);
        put("no_room", self.no_room);
        put("took_in", self.took_in);
        put("refused", self.refused);
        put("reached_line", self.reached_line);
        put("escaped", self.escaped);
        put("turned_back_cordon", self.turned_back_cordon);
        put("screened_back", self.screened_back);
        put("boats", self.boats);
        put("no_boat", self.no_boat);
        put("no_way", self.no_way);
        put("lifts", self.lifts);
        put("followers_in", self.followers_in);
        put("followers_released", self.followers_released);
        put("turned_from_door", self.turned_from_door);
        put("awaiting_car", self.awaiting_car);
        put("stranded", self.stranded);
        put("left_behind", self.left_behind);
        put("kin_stayed", self.kin_stayed);
        put("waited_for", self.waited_for);
        put("horde_stops", self.horde_stops);
        put("gate_ok", self.gate_ok);
        put("gate_shut", self.gate_shut);
        put("scavenged", self.scavenged);
        put("errand_on", self.errand_on);
        put("errand_back", self.errand_back);
        put("errand_done", self.errand_done);
        out
    }
}

/// The stage: walkers, then followers, then the look ahead (`tick_walkers`, `_look_ahead`).
pub(crate) fn walk_stage(r: &mut Run, g: &mut Generator) -> Result<Tally> {
    let mut t = Tally::default();
    let mut w = World::new(r)?;
    walkers(r, &mut w, g, &mut t)?;
    followers(r, &mut w, g, &mut t)?;
    look_ahead(r, &mut w, &mut t)?;
    w.save_shun(r);
    super::perceive::recount_occupancy(r);
    Ok(t)
}

/// Those on foot who walk on their own (not towed), in id order.
fn walkers(r: &mut Run, w: &mut World, g: &mut Generator, t: &mut Tally) -> Result<()> {
    let dt = r.snap.sim.dt_s;
    let night = super::emit::is_night(r);
    if r.snap.sim.tick % 3 == 0 {
        slowest(r, w, g, t)?;
    }
    let ids: Vec<usize> = {
        let s = &r.snap.sim;
        let h = &s.H;
        (0..h.n as usize)
            .filter(|&p| h.alive.data[p] && h.mode.data[p] == M_WALK && h.moving.data[p] && s.actions.tow.data[p] < 0)
            .collect()
    };
    let mut walk = vec![];
    for p in ids {
        if r.snap.sim.H.rode.data[p] >= 0 && r.snap.sim.H.b.data[p] < 0 {
            // a car trip: it pulls out with the traffic (C4e.2)
            t.awaiting_car += 1;
            continue;
        }
        if !r.snap.sim.H.path.0.iter().any(|(k, _)| *k == p as i64) && !plan(r, w, p, t)? {
            let (tb, ordinary) = (r.snap.sim.H.target_b.data[p], ordinary_trip(r, p));
            if ordinary && tb >= 0 && !r.snap.sim.H.moving.data[p] {
                r.snap.sim.actions.commute.data[p] = false;
                move_in(r, w, g, p, tb, 0)?;
                t.lifts += 1;
            }
            continue;
        }
        walk.push(p);
    }
    t.walked += walk.len() as u64;
    // a horde in the way (`Stealth.stop_at_hordes`, stealth on): each leg of the way walked this
    // tick is looked along every ~50 m before it is walked, so nobody passes through one, nor
    // reaches a door, loots or leaves the county beyond it. Those running for their lives, and
    // anyone who set out from inside such a crowd, are not held.
    let thick =
        if r.cfg.b_opt("stealth.enabled", false)? { Some(r.cfg.f_opt("stealth.horde_cell_n", 15.0)?) } else { None };
    let held: Vec<bool> = walk
        .iter()
        .map(|&p| {
            let s = &r.snap.sim;
            thick.is_some_and(|th| {
                s.H.action.data[p] != decide::A_FLEE && horde_count(r, ftf(s.H.x.data[p]), ftf(s.H.y.data[p])) < th
            })
        })
        .collect();
    let mut held: crate::tick::hash::HashSet<usize> = walk.iter().zip(&held).filter(|x| *x.1).map(|x| *x.0).collect();
    let mut remaining: Vec<f64> = walk
        .iter()
        .map(|&p| {
            let sp = r.snap.sim.H.speed.data[p];
            let sp = if sp > 0.0 { ftf(sp) } else { 1.0 };
            sp * if night { 0.8 } else { 1.0 } * dt
        })
        .collect();
    for _ in 0..10 {
        if walk.is_empty() {
            break;
        }
        let mut reached = vec![];
        for (k, &p) in walk.iter().enumerate() {
            let (x, y, tx, ty) = {
                let h = &r.snap.sim.H;
                (ftf(h.x.data[p]), ftf(h.y.data[p]), ftf(h.dest_x.data[p]), ftf(h.dest_y.data[p]))
            };
            let (dx, dy) = (tx - x, ty - y);
            let d = dx.hypot(dy) + 1e-6;
            let mut st = d.min(remaining[k]);
            let mut stopped = false;
            if let (Some(th), true) = (thick, held.contains(&p)) {
                let n = (st / 50.0).ceil().max(1.0);
                for j in 1..=(n as i64) {
                    let a = st * j as f64 / n;
                    if horde_count(r, x + dx / d * a, y + dy / d * a) >= th {
                        st = a;
                        stopped = true;
                        break;
                    }
                }
            }
            let h = &mut r.snap.sim.H;
            h.x.data[p] = (x + dx / d * st) as f32;
            h.y.data[p] = (y + dy / d * st) as f32;
            h.dist.data[p] += st as f32;
            remaining[k] -= st;
            if stopped {
                // they meet the horde here: no further this tick, not in at the door
                remaining[k] = 0.0;
                held.remove(&p);
                t.horde_stops += 1;
                super::undead::counter_add(r, "horde_stops", 1);
            } else if d - st < 1.0 {
                reached.push(k);
            }
        }
        if reached.is_empty() {
            break;
        }
        let (mut nw, mut nr) = (vec![], vec![]);
        for k in reached {
            let p = walk[k];
            if next_waypoint(r, w, g, p, t)? {
                nw.push(p);
                nr.push(remaining[k]);
            }
        }
        walk = nw;
        remaining = nr;
    }
    Ok(())
}

/// On an ordinary trip (work, school, home) of an ordinary day: nothing to rethink on the way.
fn ordinary_trip(r: &Run, p: usize) -> bool {
    r.snap.sim.actions.commute.data[p] && super::recovery::ordinary(&r.snap.sim, p)
}

/// The dead counted in the 100 m cell holding (x, y) at the last recount (`sim.z_cnt1`).
fn horde_count(r: &Run, x: f64, y: f64) -> f64 {
    let s = &r.snap.sim;
    f64::from(s.z_cnt1.data[super::field::cell_of(&s.sound, x, y)])
}

/// `Actions._walk`'s route for a pending trip, from where they stand: (waypoints, boat leg).
/// False if they cannot go (nothing to walk to).
fn plan(r: &mut Run, w: &mut World, p: usize, t: &mut Tally) -> Result<bool> {
    let (x0, y0, tx, ty, tb, act, ksr) = {
        let h = &r.snap.sim.H;
        (
            ftf(h.x.data[p]),
            ftf(h.y.data[p]),
            ftf(h.dest_x.data[p]),
            ftf(h.dest_y.data[p]),
            h.target_b.data[p],
            h.action.data[p],
            h.knows_sound_rule.data[p],
        )
    };
    nav(r)?;
    let mut nv = r.nav.take().expect("nav built");
    let res = route(r, &mut nv, x0, y0, tx, ty, tb, act, ksr);
    r.nav = Some(nv);
    let Some((pts, boat_idx)) = res? else {
        if tb >= 0 && ordinary_trip(r, p) {
            // an ordinary trip home: someone gives them a lift round the water (they never think
            // again, not knowing of anything, and stood there for good)
            r.snap.sim.H.moving.data[p] = false;
            return Ok(false);
        }
        // no way there on foot (water between, no road around it): they stop and think again,
        // and keep away from that place for a day
        let tick = r.snap.sim.tick;
        let tpd = r.snap.sim.ticks_per_day;
        let s = &mut r.snap.sim;
        s.H.moving.data[p] = false;
        s.H.decide_now.data[p] = true;
        if tb >= 0 {
            w.shut(r, p as i64, i64::from(tb), tick + tpd);
        }
        r.log(Ev::new("no_way").i("a", p as i64).i("bld", i64::from(tb)));
        t.no_way += 1;
        return Ok(false);
    };
    // leaving the island: the first leg is by boat, from here (none at the dock, no trip)
    if boat_idx == 0 && !take_boat(r, w, p, t) {
        // (nothing to do but wait for one: they think again in six hours, not every five minutes)
        let s = &mut r.snap.sim;
        s.H.moving.data[p] = false;
        s.H.decide_now.data[p] = false;
        s.H.next_decide.data[p] = (s.tick + s.ticks_per_day / 4) as i32;
        return Ok(false);
    }
    let s = &mut r.snap.sim;
    s.H.dest_x.data[p] = pts[0].0 as f32;
    s.H.dest_y.data[p] = pts[0].1 as f32;
    s.H.path.0.retain(|(k, _)| *k != p as i64);
    s.H.path.0.push((p as i64, pts.into_iter().collect()));
    s.H.path.0.sort_by_key(|x| x.0);
    s.actions.boat_leg.0.retain(|(k, _)| *k != p as i64);
    if boat_idx > 0 {
        s.actions.boat_leg.0.push((p as i64, boat_idx));
        s.actions.boat_leg.0.sort_by_key(|x| x.0);
    }
    // the final waypoint is the destination itself: an exit node when bound for the county line
    t.routed += 1;
    Ok(true)
}

/// The waypoints of `_walk` (and where the boat leg is, or -1).
#[allow(clippy::too_many_arguments)]
fn route(
    r: &Run,
    nv: &mut Nav,
    x0: f64,
    y0: f64,
    tx: f64,
    ty: f64,
    tb: i32,
    act: i8,
    ksr: bool,
) -> Result<Option<Route>> {
    let s = &r.snap.sim;
    let wb = &s.world.b;
    let marina = s.world.pois.0.iter().find(|(k, _)| k == "marina").map_or(-1, |x| x.1);
    // (someone who ran into the shallows walks out again: Python took them for an islander, who
    // can only leave by a boat from the dock, and they stood in the water for good)
    let src_island = on_island(r, x0, y0);
    let dst_island = tb >= 0 && wb.island.data[tb as usize];
    let mut pts: Vec<(f64, f64)> = vec![];
    let mut boat_idx = -1i64;
    let (mut sx, mut sy) = (x0, y0);
    if src_island && !dst_island && marina >= 0 {
        let m = marina as usize;
        pts.push((ftf(wb.x.data[m]), ftf(wb.y.data[m])));
        boat_idx = 0;
        (sx, sy) = pts[0];
    }
    if dst_island && marina >= 0 {
        let m = marina as usize;
        let (mx, my) = (ftf(r.snap.sim.world.b.x.data[m]), ftf(r.snap.sim.world.b.y.data[m]));
        let Some(way) = land_route(r, nv, sx, sy, mx, my, false)? else { return Ok(None) };
        pts.extend(way);
        boat_idx = pts.len() as i64;
        pts.push((tx, ty));
    } else {
        let cross = act == decide::A_FLEE || (act == decide::A_GO_RURAL && ksr);
        let Some(way) = land_route(r, nv, sx, sy, tx, ty, cross)? else { return Ok(None) };
        pts.extend(way);
    }
    if pts.is_empty() {
        pts.push((tx, ty));
    }
    Ok(Some((pts, boat_idx)))
}

/// `Actions._on_island`
fn on_island(r: &Run, x: f64, y: f64) -> bool {
    let lk = &r.snap.sim.world.lake;
    (x - lk.island_x.unwrap_or(-1e9)).hypot(y - lk.island_y.unwrap_or(-1e9)) < 260.0
}

/// `Actions._land_route` on foot: waypoints from (x0, y0) to (x1, y1), or None when water lies
/// between and no road leads around it (Python walks straight across; nobody wades a lake).
fn land_route(
    r: &Run,
    nv: &mut Nav,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    cross: bool,
) -> Result<Option<Vec<(f64, f64)>>> {
    let d = (x1 - x0).hypot(y1 - y0);
    if !decide::line_crosses_water(r, x0, y0, x1, y1) {
        let in_town = decide::town_at(r, x0, y0) >= 0 || decide::town_at(r, x1, y1) >= 0;
        if d < 250.0 || cross {
            return Ok(Some(vec![(x1, y1)]));
        }
        let Some((pts, road)) = walk_roads(r, nv, x0, y0, x1, y1)? else { return Ok(Some(vec![(x1, y1)])) };
        if !in_town {
            let detour = r.cfg.f_or("humans.country_road_detour", 0.0)?;
            if detour <= 0.0 || d < r.cfg.f_or("humans.country_short_m", 400.0)? || road >= detour * d {
                return Ok(Some(vec![(x1, y1)]));
            }
        }
        return Ok(Some(pts));
    }
    // water in the way: the road network around it
    let a = nv.nodes.query([x0, y0], 1, f64::INFINITY)[0].1 as u32;
    let b = nv.nodes.query([x1, y1], 1, f64::INFINITY)[0].1 as u32;
    let Some(nodes) = nv.router.path(a, b, false, MAX_NODES) else { return Ok(None) };
    let w = &r.snap.sim.world;
    let mut pts: Vec<(f64, f64)> =
        nodes.iter().map(|&n| (ftf(w.node_x.data[n as usize]), ftf(w.node_y.data[n as usize]))).collect();
    pts.push((x1, y1));
    Ok(Some(pts))
}

/// Waypoints, and the index of the waypoint reached by boat (or -1).
type Route = (Vec<(f64, f64)>, i64);

/// Waypoints, and the length of the way in metres.
type Walk = (Vec<(f64, f64)>, f64);

/// `Actions._walk_roads`: onto the nearest road, along the roads, off by the destination.
fn walk_roads(r: &Run, nv: &mut Nav, x0: f64, y0: f64, x1: f64, y1: f64) -> Result<Option<Walk>> {
    let (e0, p0x, p0y, t0, e1, p1x, p1y, t1) = {
        let w = &r.snap.sim.world;
        let (e0, p0x, p0y, t0) = nv.road.nearest(&w.node_x.data, &w.node_y.data, &w.e_u.data, &w.e_v.data, x0, y0)?;
        let (e1, p1x, p1y, t1) = nv.road.nearest(&w.node_x.data, &w.node_y.data, &w.e_u.data, &w.e_v.data, x1, y1)?;
        (e0 as usize, p0x, p0y, t0, e1 as usize, p1x, p1y, t1)
    };
    let w = &r.snap.sim.world;
    let on = (p0x - x0).hypot(p0y - y0);
    let off = (x1 - p1x).hypot(y1 - p1y);
    let (u0, v0, u1, v1) = (w.e_u.data[e0] as u32, w.e_v.data[e0] as u32, w.e_u.data[e1] as u32, w.e_v.data[e1] as u32);
    if (u0 == u1 && v0 == v1) || (u0 == v1 && v0 == u1) {
        let len = on + (p1x - p0x).hypot(p1y - p0y) + off;
        return Ok(Some((vec![(p0x, p0y), (p1x, p1y), (x1, y1)], len)));
    }
    let (l0, l1) = (ftf(w.e_len.data[e0]), ftf(w.e_len.data[e1]));
    let mut best: Option<(f64, u32, u32)> = None;
    for (n, a0) in [(u0, t0 * l0), (v0, (1.0 - t0) * l0)] {
        for (m, a1) in [(u1, t1 * l1), (v1, (1.0 - t1) * l1)] {
            let dist = a0 + f64::from(nv.router.distance(n, m, false)) + a1;
            if best.is_none_or(|b| dist < b.0) {
                best = Some((dist, n, m));
            }
        }
    }
    let Some((dist, n, m)) = best else { return Ok(None) };
    if !dist.is_finite() || dist >= f64::from(BLOCKED_COST) {
        return Ok(None);
    }
    let Some(nodes) = nv.router.path(n, m, false, MAX_NODES) else { return Ok(None) };
    let w = &r.snap.sim.world;
    let mut pts = vec![(p0x, p0y)];
    pts.extend(nodes.iter().map(|&k| (ftf(w.node_x.data[k as usize]), ftf(w.node_y.data[k as usize]))));
    pts.push((p1x, p1y));
    pts.push((x1, y1));
    Ok(Some((pts, on + dist + off)))
}

/// `Actions._slowest`: with the dead close, a leader walking at a slow follower's pace waits
/// for them or leaves them (one choice a day per leader and follower). A child of their own they leave only if their
/// nerve gives out.
fn slowest(r: &mut Run, w: &mut World, g: &mut Generator, t: &mut Tally) -> Result<()> {
    let tick = r.snap.sim.tick;
    let tpd = r.snap.sim.ticks_per_day;
    let pairs: Vec<(usize, usize)> = {
        let s = &r.snap.sim;
        (0..s.H.n as usize)
            .filter(|&f| s.H.alive.data[f] && s.actions.tow.data[f] >= 0)
            .map(|f| (f, s.actions.tow.data[f] as usize))
            .filter(|&(_, l)| s.threat.data[l] >= 1.0 && s.H.mode.data[l] == M_WALK)
            // a party waiting for its car is the traffic's, not left on the road on foot
            .filter(|&(f, l)| s.H.rode.data[l] < 0 && s.H.rode.data[f] < 0)
            .collect()
    };
    if pairs.is_empty() {
        return Ok(());
    }
    // one choice per leader: everyone too slow to keep up, left or waited for together (leaders
    // in the order Python's dict meets them: their first follower's id)
    let mut slow_by: Vec<(usize, Vec<(usize, f64)>)> = vec![];
    for (fi, li) in pairs {
        let last = r
            .snap
            .sim
            .actions
            ._chose
            .as_ref()
            .and_then(|d| d.0.iter().find(|(k, _)| *k == (li as i64, fi as i64)).map(|x| x.1));
        if last.is_some_and(|l| tick - l < tpd) {
            continue;
        }
        let (own, fs) = (decide::walk_speed(r, li)?, decide::walk_speed(r, fi)?);
        if fs >= 0.8 * own {
            continue;
        }
        let ch = r.snap.sim.actions._chose.get_or_insert_with(|| crate::state::codec::Dict(vec![]));
        match ch.0.iter_mut().find(|(k, _)| *k == (li as i64, fi as i64)) {
            Some(e) => e.1 = tick,
            None => ch.0.push(((li as i64, fi as i64), tick)),
        }
        match slow_by.iter_mut().find(|(l, _)| *l == li) {
            Some((_, v)) => v.push((fi, fs / own)),
            None => slow_by.push((li, vec![(fi, fs / own)])),
        }
    }
    let mut left = vec![];
    for (li, mut slow) in slow_by {
        slow.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        let who: Vec<i64> = slow.iter().map(|x| x.0 as i64).collect();
        let sc = super::undead::sacrifice(r, li as i64, &who);
        let also = |v: &[i64]| {
            if v.is_empty() {
                None
            } else {
                Some(format!("[{}]", v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")))
            }
        };
        let slow0 = crate::init::py::py_round(slow[0].1, 2);
        // (a child of the leader's own is left only out of fear, and even then no more often than anybody else: the
        // rule for every parent, see `kin_stay`, with what one who leads has always been ready to wait for)
        let own = who.iter().any(|&c| small(r, c as usize) && answers_for(r, li, c));
        let cold = ((5.5 - sc) / 8.0).clamp(0.0, 0.6);
        if g.random() < if own { cold.min(panics(r, li, sc)) } else { cold } {
            for &fi in &who {
                let f = fi as usize;
                let s = &mut r.snap.sim;
                s.actions.tow.data[f] = -1;
                s.H.moving.data[f] = false;
                s.H.decide_now.data[f] = true;
                left_out(r, f, li, "left them behind");
                super::undead::trust_adjust(r, fi, li as i64, -3.0, "left me behind")?;
            }
            let mut ev = Ev::new("left_behind").i("a", li as i64).i("b", who[0]);
            if let Some(a) = also(&who[1..]) {
                ev = ev.raw("also", a);
            }
            if own {
                ev = ev.raw("afraid", format!("[{li}]"));
            }
            r.log(ev.f("slow", slow0));
            t.left_behind += 1;
            left.push(li);
            kin_stay(r, w, g, li, &who, t)?;
        } else {
            let waited: Vec<i64> = slow.iter().filter(|x| x.1 < 0.65).map(|x| x.0 as i64).collect();
            if !waited.is_empty() {
                let mut ev = Ev::new("waited_for").i("a", li as i64).i("b", waited[0]);
                if let Some(a) = also(&waited[1..]) {
                    ev = ev.raw("also", a);
                }
                r.log(ev.f("slow", slow0));
                t.waited_for += 1;
            }
        }
    }
    for li in left {
        let mut sp = decide::walk_speed(r, li)?;
        for q in 0..r.snap.sim.H.n as usize {
            if r.snap.sim.actions.tow.data[q] == li as i32 {
                sp = sp.min(decide::walk_speed(r, q)?);
            }
        }
        r.snap.sim.H.speed.data[li] = sp as f32;
    }
    Ok(())
}

/// How far off their own may be for a child who is left behind, m.
const OWN_M: f64 = 80.0;

/// Someone with this much nerve left in them, or more, is no slave to their fear.
const STEADY: f64 = 3.0;
/// The undead this near leave no time to think; from `FAR_M` on there is some.
const UPON_M: f64 = 40.0;
const FAR_M: f64 = 240.0;
/// Even with no nerve left and the undead upon them, some stay.
const PANIC: f64 = 0.9;

/// How likely fear is to get the better of `q`, who would otherwise stay with a child of theirs: by how little
/// nerve is left in them, how near the undead in the open are, and how much they would give for the child (`sc`).
fn panics(r: &Run, q: usize, sc: f64) -> f64 {
    let lost = 1.0 - decide::nerve_eff(r, q) / STEADY;
    if lost <= 0.0 {
        return 0.0;
    }
    let (h, z) = (&r.snap.sim.H, &r.snap.sim.Z);
    let (x, y) = (ftf(h.x.data[q]), ftf(h.y.data[q]));
    let out = (0..z.n as usize).filter(|&k| z.alive.data[k] && z.b.data[k] < 0);
    let near = out.map(|k| (ftf(z.x.data[k]) - x).hypot(ftf(z.y.data[k]) - y)).fold(f64::INFINITY, f64::min);
    let close = ((FAR_M - near) / (FAR_M - UPON_M)).clamp(0.0, 1.0);
    PANIC * lost * close * (1.5 - sc / 10.0).clamp(0.5, 1.0)
}

/// Whether somebody has to look after them.
fn small(r: &Run, q: usize) -> bool {
    r.snap.sim.H.dependent.data[q] || r.snap.sim.H.age.data[q] < 14
}

/// Whether `c` is `q`'s to answer for: a parent or guardian of theirs. (Without typed ties, whoever has grown up in
/// the home they share may be.)
fn answers_for(r: &Run, q: usize, c: i64) -> bool {
    let Some((a, b, rel)) = &r.snap.sim.ties else { return r.snap.sim.H.age.data[q] >= 18 };
    let of = [Rel::Parent.code(), Rel::Guardian.code()];
    (0..a.data.len()).any(|k| a.data[k] == q as i32 && b.data[k] == c as i32 && of.contains(&rel.data[k]))
}

/// The leader `li` goes on without `who`: that was for the leader to choose, and those of the children's own
/// who walk with the party choose for themselves. A parent stays, unless their nerve gives out; anybody else also
/// by what they would give for the children. Whoever stays has the children to look after from now on; whoever does not has left them too, and both
/// are on record, also where one of them stays and another does not.
fn kin_stay(r: &mut Run, w: &mut World, g: &mut Generator, li: usize, who: &[i64], t: &mut Tally) -> Result<()> {
    let mut homes: Vec<(i32, Vec<i64>)> = vec![];
    for &c in who.iter().filter(|&&c| small(r, c as usize)) {
        let hh = r.snap.sim.H.hh.data[c as usize];
        match homes.iter_mut().find(|x| x.0 == hh) {
            Some(x) => x.1.push(c),
            None => homes.push((hh, vec![c])),
        }
    }
    for (hh, kids) in homes {
        let near = |r: &Run, q: usize| {
            let (h, c) = (&r.snap.sim.H, kids[0] as usize);
            let d = (ftf(h.x.data[q]) - ftf(h.x.data[c])).hypot(ftf(h.y.data[q]) - ftf(h.y.data[c]));
            h.alive.data[q] && h.mode.data[q] == M_WALK && h.rode.data[q] < 0 && d < OWN_M
        };
        let with: Vec<usize> = r.snap.sim.H.hh_members[hh as usize]
            .iter()
            .map(|&q| q as usize)
            .filter(|&q| q != li && !kids.contains(&(q as i64)) && near(r, q))
            .filter(|&q| r.snap.sim.actions.tow.data[q] == li as i32 || who.contains(&(q as i64)))
            .collect();
        let (mut stay, mut go, mut afraid) = (vec![], vec![], vec![]);
        for &q in with.iter().filter(|&&q| !small(r, q) && r.snap.sim.H.mobile.data[q]) {
            // (one who was too slow as well has nothing to choose: they are left together)
            let sc = super::undead::sacrifice(r, q as i64, &kids);
            if !who.contains(&(q as i64)) {
                let theirs = kids.iter().any(|&c| answers_for(r, q, c));
                let cold = if theirs { 0.0 } else { ((5.5 - sc) / 8.0).clamp(0.0, 0.6) };
                let fear = panics(r, q, sc);
                if g.random() < cold.max(fear) {
                    go.push(q);
                    if fear > cold {
                        afraid.push(q);
                    }
                    continue;
                }
            }
            stay.push((q, f64::from(r.snap.sim.H.leadership.data[q])));
        }
        for &q in &go {
            super::undead::trust_adjust(r, kids[0], q as i64, -3.0, "left me behind")?;
        }
        // (their own child is more theirs to answer for than a stranger's who led the way)
        if let Some(&q) = go.first().filter(|_| r.snap.sim.H.hh.data[li] != hh) {
            for &c in &kids {
                left_out(r, c as usize, q, "left them behind");
            }
        }
        let ids =
            |v: &mut dyn Iterator<Item = i64>| format!("[{}]", v.map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        let went = (!go.is_empty()).then(|| {
            let ev = Ev::new("kin_went_on").i("a", go[0] as i64).i("b", kids[0]).i("leader", li as i64);
            let ev = ev.raw("also", ids(&mut kids[1..].iter().copied()));
            let ev = ev.raw("people", ids(&mut go[1..].iter().map(|&q| q as i64)));
            ev.raw("afraid", ids(&mut afraid.iter().map(|&q| q as i64)))
        });
        if stay.is_empty() {
            if let Some(ev) = went {
                r.log(ev);
            }
            continue;
        }
        let all: Vec<usize> = stay.iter().map(|x| x.0).collect();
        decide::first_in_line(&r.snap.sim.H, &mut stay);
        let l = decide::first_max(&stay);
        // (brothers and sisters stay with whoever of their own stays)
        let more = with.iter().copied().filter(|&q| small(r, q));
        let rest: Vec<usize> =
            all.iter().copied().filter(|&q| q != l).chain(kids.iter().map(|&c| c as usize)).chain(more).collect();
        for &q in std::iter::once(&l).chain(&rest) {
            r.snap.sim.actions.tow.data[q] = -1;
            r.snap.sim.H.moving.data[q] = false;
            decide::leave_group(r, w, q, true, "stays")?;
        }
        decide::form_group(r, w, "family", l, &rest, -1)?;
        for &q in &rest {
            decide::lead(r, w, l, q);
        }
        r.snap.sim.H.decide_now.data[l] = true;
        let all: Vec<usize> = all.into_iter().filter(|&q| !who.contains(&(q as i64))).collect();
        if let Some(&l) = all.iter().find(|&&q| q == l).or(all.first()) {
            let mut ev = Ev::new("kin_stayed").i("a", l as i64).i("b", kids[0]).i("leader", li as i64);
            ev = ev.raw("also", ids(&mut kids[1..].iter().copied()));
            ev = ev.raw("people", ids(&mut all.iter().filter(|&&q| q != l).map(|&q| q as i64)));
            r.log(ev);
            t.kin_stayed += 1;
        }
        // (whoever went on, after those who stay)
        if let Some(ev) = went {
            r.log(ev);
        }
    }
    Ok(())
}

/// `Intents.owe`: `debtor` owes `creditor` (family doesn't keep score).
pub(super) fn owe(r: &mut Run, debtor: usize, creditor: usize, why: &str) {
    let tick = r.snap.sim.tick;
    let h = &r.snap.sim.H;
    if debtor == creditor || h.hh.data[debtor] == h.hh.data[creditor] {
        return;
    }
    let debt = &mut r.snap.sim.intents.debt.0;
    let d = match debt.iter().position(|(k, _)| *k == debtor as i64) {
        Some(k) => &mut debt[k].1 .0,
        None => {
            debt.push((debtor as i64, crate::state::codec::Dict(vec![])));
            &mut debt.last_mut().unwrap().1 .0
        }
    };
    let new = !d.iter().any(|(k, _)| *k == creditor as i64);
    match d.iter_mut().find(|(k, _)| *k == creditor as i64) {
        Some(e) => e.1 = (tick, why.to_string()),
        None => d.push((creditor as i64, (tick, why.to_string()))),
    }
    if new {
        r.log(Ev::new("owe").i("a", debtor as i64).i("b", creditor as i64).s("why", why));
    }
}

/// `Intents.left_out`: p was turned away or left behind by `by`; if p dies soon, `by` carries it.
pub(super) fn left_out(r: &mut Run, p: usize, by: usize, why: &str) {
    if by == p {
        return;
    }
    let tick = r.snap.sim.tick;
    let so = &mut r.snap.sim.intents.shut_out.0;
    match so.iter_mut().find(|(k, _)| *k == p as i64) {
        Some(e) => e.1 = (tick, by as i64, why.to_string()),
        None => so.push((p as i64, (tick, by as i64, why.to_string()))),
    }
}

/// `Actions._next_waypoint`: reached a waypoint; true if there is another to walk to.
fn next_waypoint(r: &mut Run, w: &mut World, g: &mut Generator, p: usize, t: &mut Tally) -> Result<bool> {
    let pk = p as i64;
    {
        let s = &mut r.snap.sim;
        if let Some((_, q)) = s.H.path.0.iter_mut().find(|(k, _)| *k == pk) {
            q.pop_front();
            if let Some((_, bl)) = s.actions.boat_leg.0.iter_mut().find(|(k, _)| *k == pk) {
                *bl -= 1;
            }
            // (a boat leg already behind them is done with)
            s.actions.boat_leg.0.retain(|(k, v)| *k != pk || *v >= 0);
        }
    }
    let next = r.snap.sim.H.path.0.iter().find(|(k, _)| *k == pk).and_then(|(_, q)| q.front().copied());
    if let Some((nx, ny)) = next {
        let boat_now = r.snap.sim.actions.boat_leg.0.iter().any(|(k, v)| *k == pk && *v == 0);
        if boat_now && !take_boat(r, w, p, t) {
            let s = &mut r.snap.sim;
            s.H.moving.data[p] = false;
            s.H.path.0.retain(|(k, _)| *k != pk);
            s.H.decide_now.data[p] = true;
            return Ok(false);
        }
        let h = &mut r.snap.sim.H;
        h.dest_x.data[p] = nx as f32;
        h.dest_y.data[p] = ny as f32;
        return Ok(true);
    }
    let (tb, commute, dx, dy) = {
        let s = &mut r.snap.sim;
        s.H.path.0.retain(|(k, _)| *k != pk);
        s.H.moving.data[p] = false;
        (s.H.target_b.data[p], s.actions.commute.data[p], s.H.dest_x.data[p], s.H.dest_y.data[p])
    };
    if commute {
        r.snap.sim.actions.commute.data[p] = false;
        if tb >= 0 {
            move_in(r, w, g, p, tb, 0)?;
            t.commuted_in += 1;
            super::apart::gather(r, w, p)?;
            super::apart::missed(r, w, p)?;
        }
        return Ok(false);
    }
    let ex = if tb < 0 { exit_at(r, dx, dy) } else { None };
    if let Some(ex) = ex {
        reach_county_line(r, w, g, p, ex, t)?;
    } else if tb >= 0 {
        arrive(r, w, g, p, tb, t)?;
    } else {
        r.snap.sim.H.decide_now.data[p] = true;
    }
    Ok(false)
}

/// The exit whose node is exactly this destination (a trip to the county line ends there; Python
/// keeps the exit in `actions.exit_target`, the route's last point is the same thing).
pub(super) fn exit_at(r: &Run, x: f32, y: f32) -> Option<usize> {
    let w = &r.snap.sim.world;
    w.exits.iter().position(|e| {
        let n = e.node as usize;
        w.node_x.data[n] == x && w.node_y.data[n] == y
    })
}

/// `Sim.take_boat`: a boat from where they are to the other side, if one is there.
fn take_boat(r: &mut Run, w: &mut World, p: usize, t: &mut Tally) -> bool {
    let s = &r.snap.sim;
    let poi = |k: &str| s.world.pois.0.iter().find(|(n, _)| n == k).map_or(-1, |x| x.1);
    let (marina, isl) = (poi("marina"), poi("island_cabin"));
    let lk = &s.world.lake;
    let (x, y) = (ftf(s.H.x.data[p]), ftf(s.H.y.data[p]));
    let at_island = (x - lk.island_x.unwrap_or(-1e9)).hypot(y - lk.island_y.unwrap_or(-1e9)) < 300.0;
    let (src, dst) = if at_island { (isl, marina) } else { (marina, isl) };
    // (once the county has its all-clear, somebody comes over for those who are stranded)
    let fetched = at_island && s.recovery.on_tick >= 0;
    if src < 0 || (s.world.b.boats.data[src as usize] <= 0 && !fetched) {
        r.log(Ev::new("no_boat").i("a", p as i64).i("bld", src));
        // don't come back for a boat that isn't there
        if dst >= 0 {
            w.shut(r, p as i64, dst, FOR_GOOD);
        }
        t.no_boat += 1;
        return false;
    }
    let s = &mut r.snap.sim;
    // (whoever comes over leaves with the boat they came in: none is made, and none is gone from a dock)
    let boats = &mut s.world.b.boats.data;
    if boats[src as usize] > 0 && dst >= 0 {
        boats[src as usize] -= 1;
        boats[dst as usize] += 1;
    }
    s.H.boat.data[p] = true;
    for f in 0..s.H.n as usize {
        if s.actions.tow.data[f] == p as i32 {
            s.H.boat.data[f] = true;
        }
    }
    r.log(Ev::new("boat").i("a", p as i64).i("frm", src).i("to", dst));
    t.boats += 1;
    true
}

/// `Sim.move_inside`, keeping the stage's index of who is inside where.
pub(super) fn move_in(r: &mut Run, w: &mut World, g: &mut Generator, p: usize, b: i32, floor: i8) -> Result<()> {
    let old = r.snap.sim.H.b.data[p];
    if old >= 0 {
        if let Some(v) = w.in_b.get_mut(&old) {
            v.retain(|&q| q != p);
        }
    }
    if old >= 0 && r.snap.sim.H.mode.data[p] == M_INSIDE {
        r.snap.sim.b_occ.data[old as usize] -= 1;
    }
    decide::move_inside(r, g, p, b, floor)?;
    r.snap.sim.b_occ.data[b as usize] += 1;
    let v = w.in_b.entry(b).or_default();
    if !v.contains(&p) {
        v.push(p);
    }
    Ok(())
}

fn people_in(r: &Run, w: &World, b: i32) -> Vec<usize> {
    let h = &r.snap.sim.H;
    w.in_b
        .get(&b)
        .map(|v| {
            v.iter().copied().filter(|&q| h.alive.data[q] && h.b.data[q] == b && h.mode.data[q] == M_INSIDE).collect()
        })
        .unwrap_or_default()
}

/// `Sim._left_outside`: turned away at the door, they stand outside it and think again.
pub(super) fn left_outside(r: &mut Run, g: &mut Generator, p: usize, b: i32) -> Result<()> {
    let (bx, by) = (ftf(r.snap.sim.world.b.x.data[b as usize]), ftf(r.snap.sim.world.b.y.data[b as usize]));
    let (dx, dy) = (g.uniform(-25.0, 25.0)?, g.uniform(-25.0, 25.0)?);
    let h = &mut r.snap.sim.H;
    h.mode.data[p] = M_WALK;
    h.b.data[p] = -1;
    h.moving.data[p] = false;
    h.x.data[p] = (bx + dx) as f32;
    h.y.data[p] = (by + dy) as f32;
    h.decide_now.data[p] = true;
    h.target_b.data[p] = -1;
    // (on foot now: `rode` set on someone in the street marks a car trip yet to pull out, and nobody
    // falls in behind a leader who sets off while they are getting into a car)
    h.rode.data[p] = -1;
    Ok(())
}

/// `Sim._host`: whoever lives at a home they come to, and decides whether to open the door.
fn host(r: &Run, w: &World, b: i32, p: usize) -> Option<usize> {
    let s = &r.snap.sim;
    let h = &s.H;
    if !decide::RESIDENTIAL.contains(&s.world.b.r#type.data[b as usize]) || b == h.home.data[p] {
        return None;
    }
    let here = people_in(r, w, b);
    let res: Vec<usize> =
        here.iter().copied().filter(|&q| h.home.data[q] == b && !h.dependent.data[q] && h.aware.data[q]).collect();
    if res.is_empty() || here.iter().any(|&q| h.hh.data[q] == h.hh.data[p]) {
        return None;
    }
    if h.group.data[p] >= 0 && res.iter().any(|&q| h.group.data[q] == h.group.data[p]) {
        return None;
    }
    let score = |q: usize| ftf(h.leadership.data[q]) + f64::from(h.age.data[q]) / 30.0;
    // max: the first of the best
    let mut best = res[0];
    for &q in &res[1..] {
        if score(q) > score(best) {
            best = q;
        }
    }
    Some(best)
}

/// How far off the rest of a family may still be when the first of them knocks (they ran for it).
const COMING_M: f64 = 150.0;

/// The family (or whoever has become it) that comes with `p` to the door of `b`: led there by them,
/// out of the same car, or close behind on the way to the same door. They are asked once and taken
/// in together, or not at all. One of them out nearby on business of their own (an errand, or on
/// the way to another place) is not at the door, and has no part in the answer.
pub(super) fn brought(r: &Run, w: &World, p: usize, b: i32) -> Vec<usize> {
    let s = &r.snap.sim;
    let h = &s.H;
    let gid = i64::from(h.group.data[p]);
    let Some(gr) = w.gix.get(&gid).map(|&k| &s.social.groups.0[k].1).filter(|gr| gr.kind == "family") else {
        return vec![];
    };
    let with_them = |q: usize| {
        // (nobody is led in a circle, so the way up from them ends)
        let mut l = s.actions.tow.data[q];
        while l >= 0 && l != p as i32 {
            l = s.actions.tow.data[l as usize];
        }
        if l == p as i32 {
            return true;
        }
        if h.mode.data[q] != M_WALK {
            return false;
        }
        let d = (ftf(h.x.data[q]) - ftf(h.x.data[p])).hypot(ftf(h.y.data[q]) - ftf(h.y.data[p]));
        let same_car = h.rode.data[p] >= 0 && h.rode.data[q] == h.rode.data[p] && d == 0.0 && !h.moving.data[q];
        let errand = s.intents.of.0.iter().any(|x| x.0 == q as i64);
        same_car || (d <= COMING_M && h.target_b.data[q] == b && !errand)
    };
    let mut out: Vec<usize> =
        gr.members.iter().map(|&q| q as usize).filter(|&q| q != p && h.alive.data[q] && with_them(q)).collect();
    out.sort_unstable();
    out
}

/// `Sim._admit`: does the host let them in? A day's refusal stands.
fn admit(r: &mut Run, w: &mut World, g: &mut Generator, host: usize, p: usize, b: i32, t: &mut Tally) -> Result<bool> {
    let tick = r.snap.sim.tick;
    let last =
        r.snap.sim._host_refused.0.iter().find(|(k, _)| *k == (host as i64, p as i64)).map_or(-1_000_000_000, |x| x.1);
    if tick - last < r.snap.sim.ticks_per_day {
        return Ok(false);
    }
    let tr = decide::trust(r, w, host, p)?;
    let family = brought(r, w, p, b);
    let (p_ok, knows_bite) = {
        let s = &r.snap.sim;
        let h = &s.H;
        let comp = ftf(h.compassion.data[host]);
        let skill = ftf(h.medical.data[p])
            .max(ftf(h.farming.data[p]))
            .max(ftf(h.mechanic.data[p]))
            .max(ftf(h.fitness.data[p]) * 0.8);
        let food_ok = ftf(s.world.b.food.data[b as usize]) / f64::from((s.b_occ.data[b as usize] + 1).max(1)) > 10.0;
        let mut p_ok =
            0.15 + comp / 12.0 + (tr - 3.0) / 10.0 + (skill - 5.0) / 20.0 + if food_ok { 0.15 } else { -0.2 };
        if h.age.data[p] < 13 || family.iter().any(|&q| h.age.data[q] < 13) {
            p_ok += 0.5; // a child at the door
        }
        (p_ok, h.infected.data[p] && h.knows_bitten.data[p])
    };
    let mut p_ok = p_ok;
    if knows_bite && g.random() < 0.3 {
        p_ok -= 0.5;
    }
    let ok = g.random() < p_ok;
    let s = &mut r.snap.sim;
    if !ok {
        for &q in std::iter::once(&p).chain(&family) {
            let key = (host as i64, q as i64);
            match s._host_refused.0.iter_mut().find(|(k, _)| *k == key) {
                Some(x) => x.1 = tick,
                None => s._host_refused.0.push((key, tick)),
            }
        }
    }
    r.log(Ev::new(if ok { "took_in" } else { "refused" }).i("a", host as i64).i("b", p as i64).i("bld", i64::from(b)));
    if ok {
        super::undead::trust_adjust(r, p as i64, host as i64, 2.0, "took me in")?;
        owe(r, p, host, "took me in");
        super::undead::trust_adjust(r, host as i64, p as i64, 0.5, "took them in")?;
        t.took_in += 1;
        // the guest joins the household's group (a new one if they have none), and so do the people
        // they brought (in Python only whoever knocked: a father taken in with his daughters was in
        // the hosts' group, and the girls, 13 and 9, were left to themselves)
        let hg = r.snap.sim.H.group.data[host];
        let gid = if hg >= 0 {
            i64::from(hg)
        } else {
            let home: Vec<usize> = people_in(r, w, b).into_iter().filter(|&q| r.snap.sim.H.home.data[q] == b).collect();
            decide::form_group(r, w, "family", host, &home, i64::from(b))?
        };
        // (whoever led them last: the children don't get a leader of their own for a moment)
        for q in family.into_iter().chain([p]) {
            decide::join_group(r, w, gid, q)?;
        }
    } else {
        w.shut(r, p as i64, i64::from(b), FOR_GOOD);
        super::undead::trust_adjust(r, p as i64, host as i64, -1.5, "shut the door on me")?;
        left_out(r, p, host, "shut the door on them");
        t.refused += 1;
    }
    w.trust_ix = r.snap.sim.social.trust.rows.0.iter().enumerate().map(|(k, (q, _))| (*q, k)).collect();
    Ok(ok)
}

/// `Sim.arrive_at_building`: in at the door (or turned away), the party with them.
pub(super) fn arrive(r: &mut Run, w: &mut World, g: &mut Generator, p: usize, b: i32, t: &mut Tally) -> Result<()> {
    if !r.snap.sim.H.alive.data[p] || b < 0 {
        return Ok(());
    }
    r.snap.sim.H.boat.data[p] = false;
    // a scout come to look, or to ask after someone, gets no further than the door
    if super::scout::from_the_door(r, p, i64::from(b)) {
        return super::scout::arrived(r, w, g, p);
    }
    let bu = b as usize;
    // (a runner with something to trade is met at the gate, and goes no further than the yard)
    let raiding = arrival::raiding(r, w, p, b) || arrival::trading(r, p, b);
    // an enclave's gate: the leader's rule
    let enclave = !raiding && r.snap.sim.social.safe_places.0.iter().any(|(k, _)| *k == i64::from(b));
    if enclave {
        match arrival::at_gate(r, w, g, p, b)? {
            Some(true) => t.gate_ok += 1,
            Some(false) => {
                t.gate_shut += 1;
                return left_outside(r, g, p, b);
            }
            None => {}
        }
    }
    // no room: a farmhouse can't hold a hundred people (unless family is inside)
    let full = !raiding && r.snap.sim.b_occ.data[bu] >= 2 * r.snap.sim.world.b.cap.data[bu];
    if full {
        // (family there, or their own people: whoever went out for them comes back in)
        let h = &r.snap.sim.H;
        let theirs =
            |q: usize| h.hh.data[q] == h.hh.data[p] || (h.group.data[p] >= 0 && h.group.data[q] == h.group.data[p]);
        let fam = people_in(r, w, b).into_iter().any(theirs);
        // (nor is their own home ever too full of strangers for them)
        if !fam && b != h.home.data[p] {
            r.log(Ev::new("no_room").i("a", p as i64).i("bld", i64::from(b)));
            w.shut(r, p as i64, i64::from(b), FOR_GOOD);
            t.no_room += 1;
            return left_outside(r, g, p, b);
        }
    }
    if let Some(hq) = host(r, w, b, p).filter(|_| !raiding && !enclave) {
        if !admit(r, w, g, hq, p, b, t)? {
            return left_outside(r, g, p, b);
        }
    }
    let floors = r.snap.sim.world.b.floors.data[bu];
    let floor = if floors <= 1 { 0 } else { g.integers(0, i64::from(floors))? as i8 };
    move_in(r, w, g, p, b, floor)?;
    r.snap.sim.actions.tow.data[p] = -1;
    // whoever they led here comes inside with them: a family isn't split at the door
    let party: Vec<usize> =
        (0..r.snap.sim.H.n as usize).filter(|&f| r.snap.sim.actions.tow.data[f] == p as i32).collect();
    let mut came = vec![];
    for f in party {
        let s = &mut r.snap.sim;
        s.actions.tow.data[f] = -1;
        s.H.moving.data[f] = false;
        s.H.decide_now.data[f] = true;
        if s.H.alive.data[f] && s.H.mode.data[f] == M_WALK {
            move_in(r, w, g, f, b, floor)?;
            t.followers_in += 1;
            came.push(f);
        }
    }
    {
        let s = &mut r.snap.sim;
        let ty = i64::from(s.world.b.r#type.data[bu]);
        match s.H.visited.0.iter_mut().find(|(k, _)| *k == p as i64) {
            Some((_, v)) => {
                if !v.0.contains(&ty) {
                    v.0.push(ty);
                    v.0.sort_unstable();
                }
            }
            None => {
                s.H.visited.0.push((p as i64, crate::state::codec::Set(vec![ty])));
                s.H.visited.0.sort_by_key(|x| x.0);
            }
        }
    }
    if b != r.snap.sim.H.home.data[p] {
        decide::learn(r, w, p, i64::from(b), "visited");
    }
    // the errand's stop, or what they came for
    if !arrival::effects(r, w, g, p, b, t)? {
        t.arrived += 1;
        return Ok(());
    }
    // a band someone led out ends when they reach safety
    let gid = r.snap.sim.H.group.data[p];
    if gid >= 0 {
        if let Some(&k) = w.gix.get(&i64::from(gid)) {
            let grp = &r.snap.sim.social.groups.0[k].1;
            if grp.kind == "band" && grp.leader == p as i64 {
                let h = &r.snap.sim.H;
                // only those who got here with them: someone left behind on the way wasn't saved
                let saved: Vec<i64> = grp
                    .members
                    .iter()
                    .copied()
                    .filter(|&m| came.contains(&(m as usize)) && h.alive.data[m as usize])
                    .collect();
                r.snap.sim.H.saves.data[p] += saved.len() as i32;
                let people: Vec<String> = saved.iter().map(|m| m.to_string()).collect();
                r.log(
                    Ev::new("band_safe")
                        .i("a", p as i64)
                        .i("n", saved.len() as i64)
                        .raw("people", format!("[{}]", people.join(",")))
                        .i("bld", i64::from(b)),
                );
                decide::dissolve(r, w, i64::from(gid));
            }
        }
    }
    // their children go with them from here on, whoever has had them meanwhile
    super::apart::gather(r, w, p)?;
    // join the family group already here, or make one
    if r.snap.sim.H.group.data[p] < 0 {
        let h = &r.snap.sim.H;
        let theirs = h.hh_members[h.hh.data[p] as usize]
            .iter()
            .map(|&m| m as usize)
            .find(|&m| m != p && h.alive.data[m] && h.b.data[m] == b && h.group.data[m] >= 0);
        if let Some(m) = theirs {
            let gm = i64::from(r.snap.sim.H.group.data[m]);
            decide::join_group(r, w, gm, p)?;
        }
    }
    if r.snap.sim.H.group.data[p] < 0 {
        super::emit::family_group(r, p, super::emit::Src::local(super::perceive::HOW_TOLD));
        w.gix = r.snap.sim.social.groups.0.iter().enumerate().map(|(k, (gg, _))| (*gg, k)).collect();
    }
    super::apart::look_around(r, p, b);
    // (Python clears the target here even when an errand just sent them on: the runner then
    // only gets home through the errand watcher. Here a runner sent on keeps the new trip.)
    if r.snap.sim.H.mode.data[p] == M_INSIDE {
        let h = &mut r.snap.sim.H;
        h.target_b.data[p] = -1;
        h.decide_now.data[p] = true;
        // looking for one of theirs who isn't here either: they wait a while, longer the longer they
        // have looked, before they try the other place again
        if h.action.data[p] == decide::A_REUNITE && decide::family_apart(r, p).0 {
            let s = &mut r.snap.sim;
            let looked = s.tick - i64::from(s.H.action_tick.data[p]);
            s.H.decide_now.data[p] = false;
            // (never long once the all-clear is out: they'll want to go home)
            let (hour, calm) = (s.ticks_per_day / 24, s.recovery.on_tick >= 0);
            s.H.next_decide.data[p] = (s.tick + looked.clamp(hour, if calm { hour } else { 12 * hour })) as i32;
        }
    }
    if r.snap.sim.actions.lock_on_arrival.data[p] && r.snap.sim.H.infected.data[p] {
        let gid = r.snap.sim.H.group.data[p];
        let by = w
            .gix
            .get(&i64::from(gid))
            .map(|&k| r.snap.sim.social.groups.0[k].1.leader as usize)
            .filter(|&l| l != p && r.snap.sim.H.b.data[l] == b)
            .unwrap_or(p);
        decide::lock_away(r, p, by)?;
    }
    t.arrived += 1;
    Ok(())
}

/// `Sim.reach_county_line`: the cordon, screening at the line, then out of the county.
fn reach_county_line(r: &mut Run, w: &mut World, g: &mut Generator, i: usize, ex: usize, t: &mut Tally) -> Result<()> {
    t.reached_line += 1;
    let name = r.snap.sim.world.exits[ex].name.clone();
    let party = tow_chain(r, i);
    // one roll for the whole party: soldiers don't let the parents through and keep the children
    if r.snap.sim.traffic.cordon && g.random() > ftf(r.snap.sim.H.survival.data[i]) / 25.0 {
        r.snap.sim.cordon_heard.data[i] = true;
        let mut ev = Ev::new("turned_back_cordon").i("a", i as i64).s("exit", &name);
        if !party.is_empty() {
            let people: Vec<String> = party.iter().map(|m| m.to_string()).collect();
            ev = ev.raw("people", format!("[{}]", people.join(",")));
        }
        r.log(ev);
        r.snap.sim.H.decide_now.data[i] = true;
        t.turned_back_cordon += 1;
        return Ok(());
    }
    let group: Vec<usize> = std::iter::once(i).chain(party.iter().copied()).collect();
    if blocked(r, &name, &group)? {
        r.snap.sim.H.decide_now.data[i] = true;
        r.snap.sim.cordon_heard.data[i] = true;
        t.screened_back += 1;
        return Ok(());
    }
    for &f in &group {
        escape(r, w, f, &name, &group, t)?;
    }
    arrival::close_errand(r, i, "left")?;
    Ok(())
}

/// Everyone alive in `i`'s tow chain (those they lead, those who follow them, ...), once each,
/// nearest first and in id order within each step: the party that reaches the line with them.
/// Collected before anyone leaves, so a child behind a parent behind the leader goes too.
fn tow_chain(r: &Run, i: usize) -> Vec<usize> {
    let s = &r.snap.sim;
    let n = s.H.n as usize;
    let mut seen = vec![false; n];
    seen[i] = true;
    let mut out = vec![];
    let mut level = vec![i];
    while !level.is_empty() {
        let next: Vec<usize> = (0..n)
            .filter(|&f| {
                let l = s.actions.tow.data[f];
                !seen[f] && l >= 0 && level.contains(&(l as usize)) && s.H.alive.data[f]
            })
            .collect();
        for &f in &next {
            seen[f] = true;
        }
        out.extend(&next);
        level = next;
    }
    out
}

/// `Evacuation.blocked`: a closed crossing, or an infected member caught by the screening.
pub(super) fn blocked(r: &mut Run, name: &str, party: &[usize]) -> Result<bool> {
    let tick = r.snap.sim.tick;
    let ev = &r.snap.sim.evacuation;
    if ev.closed.0.iter().find(|(k, _)| k == name).is_some_and(|x| x.1 > tick) {
        return Ok(true);
    }
    if tick >= ev.screen_until {
        return Ok(false);
    }
    let chance = r.cfg.f_or("evacuation.screen_chance", 0.65)?;
    for &p in party {
        if !r.snap.sim.H.infected.data[p] {
            continue;
        }
        let ev = &mut r.snap.sim.evacuation;
        let su = ev.screen_until;
        let held = ev.held.0.iter().find(|(k, _)| *k == p as i64).map_or(0, |x| x.1);
        if held.abs() != su {
            let mut g = Generator::from_state(ev.rng.into());
            let caught = g.random() < chance;
            r.snap.sim.evacuation.rng = g.state().into();
            let v = if caught { su } else { -su };
            let ev = &mut r.snap.sim.evacuation;
            match ev.held.0.iter_mut().find(|(k, _)| *k == p as i64) {
                Some(x) => x.1 = v,
                None => ev.held.0.push((p as i64, v)),
            }
            if caught {
                r.log(Ev::new("screened").i("a", p as i64).s("exit", name).i("until", su));
            }
        }
        if r.snap.sim.evacuation.held.0.iter().find(|(k, _)| *k == p as i64).is_some_and(|x| x.1 > 0) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `Sim.escape` (with `Evacuation.leave`): out of the county.
pub(super) fn escape(r: &mut Run, w: &mut World, p: usize, name: &str, party: &[usize], t: &mut Tally) -> Result<()> {
    if !r.snap.sim.H.alive.data[p] || r.snap.sim.H.mode.data[p] == M_ESCAPED {
        return Ok(());
    }
    let tick = r.snap.sim.tick;
    {
        let s = &mut r.snap.sim;
        let pv: Vec<i64> = party.iter().map(|&q| q as i64).collect();
        match s.evacuation.departures.0.iter_mut().find(|(k, _)| *k == p as i64) {
            Some(x) => x.1 = (tick, name.to_string(), pv),
            None => s.evacuation.departures.0.push((p as i64, (tick, name.to_string(), pv))),
        }
        if s.H.infected.data[p] {
            let at = tick.max(i64::from(s.H.turn_tick.data[p]));
            heappush(&mut s.evacuation.queue, (at, "turn".to_string(), p as i64, tick));
        }
        s.H.path.0.retain(|(k, _)| *k != p as i64);
        s.actions.commute.data[p] = false;
        s.actions.isolated.data[p] = false;
        if s.H.mode.data[p] == M_INSIDE && s.H.b.data[p] >= 0 {
            s.b_occ.data[s.H.b.data[p] as usize] -= 1;
        }
        s.H.mode.data[p] = M_ESCAPED;
        s.H.escaped_tick.data[p] = tick as i32;
        s.H.b.data[p] = -1;
        s.H.veh.data[p] = -1;
        s.H.moving.data[p] = false;
        s.actions.tow.data[p] = -1;
    }
    if r.snap.sim.H.group.data[p] >= 0 {
        r.leaving = party.to_vec();
        let left = decide::leave_group(r, w, p, true, "");
        r.leaving.clear();
        left?;
    }
    super::undead::counter_add(r, "escaped", 1);
    let h = &r.snap.sim.H;
    let mut ev = Ev::new("escaped").i("a", p as i64).s("exit", name);
    if h.infected.data[p] {
        ev = ev.raw("infected", "true".into());
    }
    let (x, y) =
        (crate::init::py::py_round(ftf(h.x.data[p]), 0) as i64, crate::init::py::py_round(ftf(h.y.data[p]), 0) as i64);
    r.log(ev.i("x", x).i("y", y));
    t.escaped += 1;
    Ok(())
}

/// `heapq.heappush` on Python tuples (int, str, int, int), compared field by field.
pub(super) fn heappush(q: &mut Vec<(i64, String, i64, i64)>, item: (i64, String, i64, i64)) {
    q.push(item);
    let mut pos = q.len() - 1;
    while pos > 0 {
        let parent = (pos - 1) >> 1;
        if q[pos] < q[parent] {
            q.swap(pos, parent);
            pos = parent;
        } else {
            break;
        }
    }
}

/// Followers walk with their leader (`tick_walkers`' second half): beside a leader on foot, in
/// with a leader who went inside, released when the leader is gone.
fn followers(r: &mut Run, w: &mut World, g: &mut Generator, t: &mut Tally) -> Result<()> {
    let dt = r.snap.sim.dt_s;
    let pairs: Vec<(usize, usize)> = {
        let s = &r.snap.sim;
        (0..s.H.n as usize)
            .filter(|&f| s.H.alive.data[f] && s.actions.tow.data[f] >= 0)
            .map(|f| (f, s.actions.tow.data[f] as usize))
            .collect()
    };
    let mut ok = vec![];
    for (f, l) in pairs {
        let h = &r.snap.sim.H;
        if h.alive.data[l] && (h.mode.data[l] == M_WALK || h.mode.data[l] == M_INSIDE) {
            ok.push((f, l));
        } else {
            let s = &mut r.snap.sim;
            s.actions.tow.data[f] = -1;
            s.H.moving.data[f] = false;
            s.H.decide_now.data[f] = true;
            t.followers_released += 1;
        }
    }
    // (a party waiting for its car stays where it is with the leader: the traffic's, C4e.2)
    let walking: Vec<(usize, usize)> = ok
        .iter()
        .copied()
        .filter(|&(f, l)| {
            let h = &r.snap.sim.H;
            h.mode.data[l] == M_WALK && h.rode.data[f] < 0
        })
        .collect();
    let mut jx = vec![0.0; walking.len()];
    let mut jy = vec![0.0; walking.len()];
    if !walking.is_empty() {
        g.uniform_fill(-4.0, 4.0, &mut jx)?;
        g.uniform_fill(-4.0, 4.0, &mut jy)?;
    }
    // someone following a follower (a family behind a parent who follows a band's leader) is
    // placed after the one they follow: a chain is placed from its head down
    let depth = |f: usize| {
        let tow = &r.snap.sim.actions.tow.data;
        let (mut d, mut q) = (0, f);
        while tow[q] >= 0 && d < 16 {
            q = tow[q] as usize;
            d += 1;
        }
        d
    };
    let mut order: Vec<usize> = (0..walking.len()).collect();
    order.sort_by_key(|&k| depth(walking[k].0));
    for k in order {
        let (f, l) = walking[k];
        let h = &mut r.snap.sim.H;
        h.x.data[f] = (f64::from(h.x.data[l]) + jx[k]) as f32;
        h.y.data[f] = (f64::from(h.y.data[l]) + jy[k]) as f32;
        // (they only cover ground when the leader walks: not while the leader waits for a car)
        if h.moving.data[l] && h.rode.data[l] < 0 {
            h.dist.data[f] += (ftf(h.speed.data[l]) * dt * 0.5) as f32;
        }
    }
    let inside: Vec<(usize, usize)> =
        ok.iter().copied().filter(|&(_, l)| r.snap.sim.H.mode.data[l] != M_WALK).collect();
    for (f, l) in inside {
        let s = &mut r.snap.sim;
        s.actions.tow.data[f] = -1;
        s.H.moving.data[f] = false;
        if s.H.mode.data[f] == M_WALK {
            let lb = s.H.b.data[l];
            // a child walked to school or work with a commuting parent goes in as a commute
            // does: an ordinary morning is not an arrival (no family group, nobody made aware)
            if s.actions.commute.data[f] {
                s.actions.commute.data[f] = false;
                move_in(r, w, g, f, lb, 0)?;
                t.commuted_in += 1;
                continue;
            }
            arrive(r, w, g, f, lb, t)?;
        }
    }
    Ok(())
}

/// `Sim._look_ahead`: walking to a door, they see the dead milling around it and turn back.
fn look_ahead(r: &mut Run, w: &mut World, t: &mut Tally) -> Result<()> {
    let night = super::emit::is_night(r);
    let far = if night {
        r.cfg.f_or("humans.look_ahead_m_night", 120.0)?
    } else {
        r.cfg.f_or("humans.look_ahead_m_day", 300.0)?
    };
    let dash = r.cfg.f_or("humans.dash_m", 30.0)?;
    let swarm_m = r.cfg.f_or("humans.swarm_m", 60.0)?;
    let swarm_n = r.cfg.f_or("humans.swarm_n", 3.0)? as i64;
    let shun_ticks = (r.cfg.f_or("humans.shun_hours", 12.0)? as i64) * 12;
    let tick = r.snap.sim.tick;
    let cand: Vec<(usize, i32, f64)> = {
        let s = &r.snap.sim;
        let h = &s.H;
        let wb = &s.world.b;
        (0..h.n as usize)
            .filter(|&p| {
                h.alive.data[p]
                    && h.mode.data[p] == M_WALK
                    && h.moving.data[p]
                    && h.target_b.data[p] >= 0
                    && h.aware.data[p]
                    && !s.actions.commute.data[p]
                    && s.actions.tow.data[p] < 0
                    && ![decide::A_RESCUE, decide::A_FIGHT, decide::A_RAID].contains(&h.action.data[p])
            })
            .filter_map(|p| {
                let b = h.target_b.data[p];
                let bu = b as usize;
                let (bx, by) = (ftf(wb.x.data[bu]), ftf(wb.y.data[bu]));
                let d = (bx - ftf(h.x.data[p])).hypot(by - ftf(h.y.data[p]));
                let c = super::field::cell_of(&s.sound, bx, by);
                let look = d <= far
                    && d > dash
                    && (s.b_pressure.data[bu] > 0
                        || s.z_in_b.data[bu] > 0
                        || s.b_breached.data[bu]
                        || s.z_cnt3.data[c] > 0.0);
                look.then_some((p, b, d))
            })
            .collect()
    };
    if cand.is_empty() {
        return Ok(());
    }
    // the dead by 100 m cell, for counting those around a door
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::default();
    {
        let z = &r.snap.sim.Z;
        for k in 0..z.n as usize {
            if z.alive.data[k] {
                let key =
                    ((f64::from(z.x.data[k]) / 100.0).floor() as i64, (f64::from(z.y.data[k]) / 100.0).floor() as i64);
                grid.entry(key).or_default().push(k);
            }
        }
    }
    for (p, b, d) in cand {
        let gid = r.snap.sim.H.group.data[p];
        if gid >= 0 && w.gix.get(&i64::from(gid)).is_some_and(|&k| r.snap.sim.social.groups.0[k].1.kind == "raid") {
            continue;
        }
        let s = &r.snap.sim;
        let bu = b as usize;
        let n_around = if s.b_pressure.data[bu] > 0 || s.z_in_b.data[bu] > 0 {
            i64::from(s.b_pressure.data[bu].max(s.z_in_b.data[bu]))
        } else {
            // a door broken in days ago, with nobody there now, is no reason to turn back
            let (bx, by) = (ftf(s.world.b.x.data[bu]), ftf(s.world.b.y.data[bu]));
            let (cx, cy) = ((bx / 100.0).floor() as i64, (by / 100.0).floor() as i64);
            let mut n = 0;
            for gx in cx - 1..=cx + 1 {
                for gy in cy - 1..=cy + 1 {
                    for &k in grid.get(&(gx, gy)).map(Vec::as_slice).unwrap_or(&[]) {
                        if (f64::from(s.Z.x.data[k]) - bx).hypot(f64::from(s.Z.y.data[k]) - by) <= swarm_m {
                            n += 1;
                        }
                    }
                }
            }
            if n < swarm_n {
                continue;
            }
            n
        };
        w.shut(r, p as i64, i64::from(b), tick + shun_ticks);
        let s = &mut r.snap.sim;
        if s.actions.flee_to.data[p] == b {
            s.actions.flee_to.data[p] = -1;
        }
        s.H.moving.data[p] = false;
        s.H.path.0.retain(|(k, _)| *k != p as i64);
        s.H.target_b.data[p] = -1;
        s.H.decide_now.data[p] = true;
        super::undead::counter_add(r, "turned_from_door", 1);
        t.turned_from_door += 1;
        let last = r.snap.sim._door_logged.0.iter().find(|(k, _)| *k == p as i64).map_or(-1_000_000_000, |x| x.1);
        if tick - last >= r.snap.sim.ticks_per_day {
            // once a day each: the story needs the first, not every one
            let dl = &mut r.snap.sim._door_logged.0;
            match dl.iter_mut().find(|(k, _)| *k == p as i64) {
                Some(x) => x.1 = tick,
                None => {
                    dl.push((p as i64, tick));
                    dl.sort_by_key(|x| x.0);
                }
            }
            let d = crate::init::py::py_round(d, 0) as i64;
            r.log(Ev::new("turned_from_door").i("a", p as i64).i("bld", i64::from(b)).i("n", n_around).i("d", d));
        }
    }
    Ok(())
}
