//! C4e.2: cars on the roads (`Traffic.depart` for trips that set out this tick, then
//! `Traffic.step`), after the walk stage. Python's `zombiesim/traffic.py` and `sim.py` are the
//! design reference, not the specification (docs/rust-migration-priorities.md).
//!
//! A car trip that routines or decisions leave pending (the leader on foot in the street,
//! moving, `rode = v`, the party they tow with the same `rode`, the car still parked where they
//! set out) boards here: the party takes its seats and the car pulls out with a drive route to
//! the building, the exit, or the building nearest the place they were going. With no drive
//! route the party walks instead.
//!
//! Each directed edge holds a queue of cars front to back. A car moves up to the one ahead of
//! it, slower the denser the queue, and leaves its edge only if the next one has room, is not
//! blocked by a wreck, and the edge's flow for the tick (or a roadblock's throughput) is not
//! used up; deputies at a roadblock look for a bite. At the end of its route a car parks and
//! its riders arrive (`arrive_at_building`, as the walk stage has it, the party in with the
//! driver), or it crosses the county line (the cordon and the screening hold it in the queue).
//! Engines burn fuel driving and idling; a car that runs dry is siphoned from a car left nearby
//! if someone knows how. Off-road pickups cross the fields to a road and rejoin it. Crashes
//! happen in dense, panicked, fast traffic: the wreck blocks the edge (and the router), a car
//! alarm sounds, a pole may come down.
//!
//! A crash kills (`Sim.kill`) or hurts (`Wounds.hurt`) those inside where it happens (C5.1;
//! before that, deferred work `traffic.crash_death`/`traffic.crash_injury`). The viewer's route
//! bends (`snap.bend`) are not kept.

use crate::tick::hash::{HashMap, HashSet};
use std::collections::{BTreeMap, VecDeque};

use super::decide::{ftf, World};
use super::walk;
use super::Ev;
use super::Run;
use crate::error::Result;
use crate::rng::Generator;

const M_WALK: i8 = 1;
const M_VEHICLE: i8 = 2;
const M_INSIDE: i8 = 0;
const V_PARKED: i8 = 0;
const V_MOVING: i8 = 1;
const V_STUCK: i8 = 2;
const V_OFFROAD: i8 = 3;
const V_ABANDONED: i8 = 4;
const V_CRASHED: i8 = 5;
const V_EXITED: i8 = 6;

/// a decoy's crawl, m/s (so the dead keep up)
const DECOY_MPS: f64 = 1.4;
const BURN_KM: [f32; 3] = [0.08, 0.12, 0.35];
const BURN_IDLE_H: [f32; 3] = [0.8, 1.1, 2.5];
const CAR_LEN: f64 = 7.5;
const FLOW_PER_LANE_TICK: i32 = 140;
/// turns a tick: half a minute each, about as long as the front of a queue takes to clear a block
const ROUNDS: usize = 10;
const MAX_NODES: usize = 4000;
/// an ordinary driver fills up below this share of a tank
const LOW_TANK: f64 = 0.25;
/// ticks (two hours) an ordinary party sits in a car going nowhere before they walk
const GIVE_UP: i32 = 24;
/// Ticks a driver waits behind an empty car before pushing it out of the way.
const HELD_UP: i32 = 3;
const B_GAS: i8 = 17;
/// cars a tick each road of a gridlocked ring lets through (one every ten seconds)
const TURNS: usize = 30;
/// edges a car may cross in one tick (a guard; time runs out long before)
const MAX_HOPS: usize = 64;

fn kind_ix(k: i8) -> usize {
    (k.max(0) as usize).min(2)
}

/// What the traffic stage did, for the stage report.
#[derive(Default)]
pub(crate) struct Tally {
    boarded: u64,
    riders: u64,
    no_drive_route: u64,
    no_car: u64,
    no_seat: u64,
    entered: u64,
    held_at_entry: u64,
    moved_on: u64,
    parked: u64,
    commuted_in: u64,
    on_the_road: u64,
    exited: u64,
    held_at_line: u64,
    turned_back: u64,
    crashes: u64,
    crash_deaths: u64,
    crash_injuries: u64,
    out_of_fuel: u64,
    siphoned: u64,
    filled_up: u64,
    pulled_over: u64,
    gridlocks: u64,
    turned_around: u64,
    pushed_aside: u64,
    offroad_rejoined: u64,
    /// what arrivals and exits set off, as the walk stage counts it
    on_arrival: walk::Tally,
}

impl Tally {
    pub(crate) fn changes(&self) -> Vec<String> {
        let mut out = vec![];
        let mut put = |k: &str, v: u64| {
            if v > 0 {
                out.push(format!("traffic.{k}: {v}"));
            }
        };
        put("boarded", self.boarded);
        put("riders", self.riders);
        put("no_drive_route", self.no_drive_route);
        put("no_car", self.no_car);
        put("no_seat", self.no_seat);
        put("entered", self.entered);
        put("held_at_entry", self.held_at_entry);
        put("moved_on", self.moved_on);
        put("parked", self.parked);
        put("commuted_in", self.commuted_in);
        put("on_the_road", self.on_the_road);
        put("exited", self.exited);
        put("held_at_line", self.held_at_line);
        put("turned_back", self.turned_back);
        put("crashes", self.crashes);
        put("crash_deaths", self.crash_deaths);
        put("crash_injuries", self.crash_injuries);
        put("out_of_fuel", self.out_of_fuel);
        put("siphoned", self.siphoned);
        put("filled_up", self.filled_up);
        put("pulled_over", self.pulled_over);
        put("gridlocks", self.gridlocks);
        put("turned_around", self.turned_around);
        put("pushed_aside", self.pushed_aside);
        put("offroad_rejoined", self.offroad_rejoined);
        for c in self.on_arrival.changes() {
            out.push(c.replacen("walk.", "traffic.arrival.", 1));
        }
        out
    }
}

/// Indexes into the traffic dicts (insertion order kept: keys are only ever added, except a
/// car's riders, which leave the dict when they get out at the end).
struct Ix {
    q: HashMap<i64, usize>,
    route: HashMap<i64, usize>,
    parked: HashMap<i64, usize>,
    occ: HashMap<i64, usize>,
    /// the context arrivals need (built on the first arrival of the stage)
    w: Option<World>,
    /// cars that tried the county line this tick and were held (one attempt a tick)
    held: HashSet<usize>,
    /// which of the tick's turns it is
    round: usize,
}

impl Ix {
    fn new(r: &Run) -> Ix {
        let s = &r.snap.sim;
        let pos = |keys: &mut dyn Iterator<Item = i64>| keys.enumerate().map(|(k, e)| (e, k)).collect();
        Ix {
            q: pos(&mut s.traffic.q.0.iter().map(|x| x.0)),
            route: pos(&mut s.V.route.0.iter().map(|x| x.0)),
            parked: pos(&mut s.V.parked_at.0.iter().map(|x| x.0)),
            occ: pos(&mut s.V.occ.0.iter().map(|x| x.0)),
            w: None,
            held: HashSet::default(),
            round: 0,
        }
    }

    fn reindex_occ(&mut self, r: &Run) {
        self.occ = r.snap.sim.V.occ.0.iter().enumerate().map(|(k, x)| (x.0, k)).collect();
    }

    fn world(&mut self, r: &Run) -> Result<&mut World> {
        if self.w.is_none() {
            self.w = Some(World::new(r)?);
        }
        Ok(self.w.as_mut().unwrap())
    }

    /// `traffic.q.setdefault(e, deque())`
    fn q<'a>(&mut self, r: &'a mut Run, e: i64) -> &'a mut VecDeque<i64> {
        let q = &mut r.snap.sim.traffic.q.0;
        let k = *self.q.entry(e).or_insert_with(|| {
            q.push((e, VecDeque::new()));
            q.len() - 1
        });
        &mut q[k].1
    }

    fn q_len(&self, r: &Run, e: i64) -> usize {
        self.q.get(&e).map_or(0, |&k| r.snap.sim.traffic.q.0[k].1.len())
    }

    fn route<'a>(&mut self, r: &'a mut Run, v: usize) -> &'a mut VecDeque<i64> {
        let d = &mut r.snap.sim.V.route.0;
        let k = *self.route.entry(v as i64).or_insert_with(|| {
            d.push((v as i64, VecDeque::new()));
            d.len() - 1
        });
        &mut d[k].1
    }

    fn route_is_empty(&self, r: &Run, v: usize) -> bool {
        self.route.get(&(v as i64)).is_none_or(|&k| r.snap.sim.V.route.0[k].1.is_empty())
    }

    fn occ(&self, r: &Run, v: usize) -> Vec<usize> {
        self.occ
            .get(&(v as i64))
            .map(|&k| r.snap.sim.V.occ.0[k].1.iter().map(|&p| p as usize).collect())
            .unwrap_or_default()
    }

    fn driver(&self, r: &Run, v: usize) -> Option<usize> {
        self.occ.get(&(v as i64)).and_then(|&k| r.snap.sim.V.occ.0[k].1.first().map(|&p| p as usize))
    }

    /// The riders stand where their car is.
    fn place_riders(&self, r: &mut Run, v: usize) {
        let Some(&k) = self.occ.get(&(v as i64)) else { return };
        let s = &mut r.snap.sim;
        let (x, y) = (s.V.x.data[v], s.V.y.data[v]);
        for &p in &s.V.occ.0[k].1 {
            s.H.x.data[p as usize] = x;
            s.H.y.data[p as usize] = y;
        }
    }

    fn set_occ(&mut self, r: &mut Run, v: usize, people: Vec<i64>) {
        let d = &mut r.snap.sim.V.occ.0;
        match self.occ.get(&(v as i64)) {
            Some(&k) => d[k].1 = people,
            None => {
                d.push((v as i64, people));
                self.occ.insert(v as i64, d.len() - 1);
            }
        }
    }

    /// `V.occ.pop(v, [])`
    fn pop_occ(&mut self, r: &mut Run, v: usize) -> Vec<usize> {
        let Some(k) = self.occ.remove(&(v as i64)) else { return vec![] };
        let (_, people) = r.snap.sim.V.occ.0.remove(k);
        for x in self.occ.values_mut() {
            if *x > k {
                *x -= 1;
            }
        }
        people.into_iter().map(|p| p as usize).collect()
    }

    fn park(&mut self, r: &mut Run, b: i32, v: usize) {
        let d = &mut r.snap.sim.V.parked_at.0;
        let k = *self.parked.entry(i64::from(b)).or_insert_with(|| {
            d.push((i64::from(b), vec![]));
            d.len() - 1
        });
        d[k].1.push(v as i64);
        if let Some(w) = self.w.as_mut() {
            w.parked.entry(b).or_default().push(v);
        }
    }

    fn unpark(&mut self, r: &mut Run, b: i32, v: usize) {
        if let Some(&k) = self.parked.get(&i64::from(b)) {
            r.snap.sim.V.parked_at.0[k].1.retain(|&x| x != v as i64);
        }
        if let Some(w) = self.w.as_mut() {
            if let Some(l) = w.parked.get_mut(&b) {
                l.retain(|&x| x != v);
            }
        }
    }
}

fn set_active(r: &mut Run, v: usize, on: bool) {
    let a = &mut r.snap.sim.traffic.active.0;
    match a.binary_search(&(v as i64)) {
        Ok(k) if !on => {
            a.remove(k);
        }
        Err(k) if on => a.insert(k, v as i64),
        _ => {}
    }
}

/// The stage: boarding, then `Traffic.step`.
pub(crate) fn traffic_stage(r: &mut Run, g: &mut Generator) -> Result<Tally> {
    let mut t = Tally::default();
    let mut ix = Ix::new(r);
    // (a set is stored in its canonical order; kept sorted here)
    r.snap.sim.traffic.active.0.sort_unstable();
    board(r, g, &mut ix, &mut t)?;
    step(r, g, &mut ix, &mut t)?;
    if let Some(w) = ix.w.take() {
        w.save_shun(r);
        super::perceive::recount_occupancy(r);
    }
    Ok(t)
}

// ------------------------------------------------------------------ boarding

/// Pending car trips, by car: the travelers on foot in the street waiting to drive off.
fn pending(r: &Run) -> BTreeMap<usize, Vec<usize>> {
    let h = &r.snap.sim.H;
    let mut out: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for p in 0..h.n as usize {
        if h.alive.data[p] && h.mode.data[p] == M_WALK && h.b.data[p] < 0 && h.moving.data[p] && h.rode.data[p] >= 0 {
            out.entry(h.rode.data[p] as usize).or_default().push(p);
        }
    }
    out
}

/// The riders in seat order: the leader (the driver), then those they tow, nearest first and in
/// id order within each step (as the county line collects a party).
fn seat_order(r: &Run, members: &[usize]) -> Vec<Vec<usize>> {
    let tow = &r.snap.sim.actions.tow.data;
    let is_member = |p: i32| p >= 0 && members.contains(&(p as usize));
    let mut parties = vec![];
    let mut seen: HashSet<usize> = HashSet::default();
    for &l in members.iter().filter(|&&p| !is_member(tow[p])) {
        let mut party = vec![l];
        seen.insert(l);
        let mut level = vec![l];
        while !level.is_empty() {
            let next: Vec<usize> = members
                .iter()
                .copied()
                .filter(|&f| !seen.contains(&f) && tow[f] >= 0 && level.contains(&(tow[f] as usize)))
                .collect();
            seen.extend(&next);
            party.extend(&next);
            level = next;
        }
        parties.push(party);
    }
    // a tow loop with no leader (should not happen): each on their own
    for &p in members {
        if !seen.contains(&p) {
            parties.push(vec![p]);
        }
    }
    parties
}

fn board(r: &mut Run, g: &mut Generator, ix: &mut Ix, t: &mut Tally) -> Result<()> {
    let usable = |r: &Run, v: usize| {
        let vv = &r.snap.sim.V;
        v < vv.n as usize && vv.state.data[v] == V_PARKED && vv.b.data[v] >= 0
    };
    let trips: Vec<(usize, Vec<usize>)> =
        pending(r).into_iter().flat_map(|(v, m)| seat_order(r, &m).into_iter().map(move |p| (v, p))).collect();
    // the routes, by destination: one road search answers every car going there
    let mut legs: Vec<(i64, i64)> = trips
        .iter()
        .filter(|(v, _)| usable(r, *v))
        .map(|(v, party)| {
            let (db, de) = destination(r, party[0]);
            (node_of(r, db, de), i64::from(r.snap.sim.world.b.node.data[r.snap.sim.V.b.data[*v] as usize]))
        })
        .collect();
    legs.sort_unstable();
    legs.dedup();
    let mut routes: HashMap<(i64, i64), Option<VecDeque<i64>>> = HashMap::default();
    for to in legs.chunk_by(|a, b| a.0 == b.0) {
        let dn = to[0].0;
        let srcs: Vec<u32> = to.iter().map(|x| x.1 as u32).collect();
        let ways = walk::nav(r)?.router.drives_to(&srcs, dn as u32, MAX_NODES);
        for (src, nodes) in srcs.into_iter().zip(ways) {
            routes.insert((i64::from(src), dn), nodes.map(|n| edges_of(r, &n)));
        }
    }
    for (v, party) in trips {
        if !usable(r, v) {
            t.no_car += 1;
            on_foot(r, &party)?;
            continue;
        }
        if !depart(r, g, ix, v, &party, &routes, t)? {
            t.no_drive_route += 1;
            on_foot(r, &party)?;
        }
    }
    Ok(())
}

/// No car or no road for it: the party goes on foot, at the pace of the slowest (the walk stage
/// routes them next tick).
fn on_foot(r: &mut Run, party: &[usize]) -> Result<()> {
    let mut sp = f64::INFINITY;
    for &p in party {
        sp = sp.min(super::decide::walk_speed(r, p)?);
    }
    for &p in party {
        let h = &mut r.snap.sim.H;
        h.rode.data[p] = -1;
        h.speed.data[p] = sp as f32;
    }
    Ok(())
}

/// Where a pending trip goes: (dest_b, dest_exit), as `Actions.travel` hands it to `depart`.
fn destination(r: &Run, leader: usize) -> (i32, i32) {
    let h = &r.snap.sim.H;
    let tb = h.target_b.data[leader];
    if tb >= 0 {
        return (tb, -1);
    }
    let (x, y) = (h.dest_x.data[leader], h.dest_y.data[leader]);
    // (a drive to work out on the road ends there, even where the road crosses the county line:
    // only someone leaving is headed for the line)
    if !r.snap.sim.actions.commute.data[leader] {
        if let Some(k) = walk::exit_at(r, x, y) {
            return (-1, k as i32);
        }
    }
    let b = r.b_tree.as_ref().expect("b_tree").query([ftf(x), ftf(y)], 1, f64::INFINITY)[0].1 as i32;
    (b, -1)
}

fn dest_node(r: &Run, v: usize) -> i64 {
    node_of(r, r.snap.sim.V.dest_b.data[v], r.snap.sim.V.dest_exit.data[v])
}

/// The road node of a building, or of an exit (`dest_exit >= 0`).
fn node_of(r: &Run, dest_b: i32, dest_exit: i32) -> i64 {
    let w = &r.snap.sim.world;
    if dest_exit >= 0 {
        w.exits[dest_exit as usize].node
    } else {
        i64::from(w.b.node.data[dest_b as usize])
    }
}

fn drive_path(r: &mut Run, src: i64, dest: i64) -> Result<Option<VecDeque<i64>>> {
    let nv = walk::nav(r)?;
    let Some(nodes) = nv.router.path(src as u32, dest as u32, true, MAX_NODES) else { return Ok(None) };
    Ok(Some(edges_of(r, &nodes)))
}

fn edges_of(r: &Run, nodes: &[u32]) -> VecDeque<i64> {
    nodes.windows(2).map(|w| r.edge_of[&(w[0] as i32, w[1] as i32)]).collect()
}

/// `Traffic.depart`: into the car and away. False when no road leads there.
#[allow(clippy::too_many_arguments)]
fn depart(
    r: &mut Run,
    g: &mut Generator,
    ix: &mut Ix,
    v: usize,
    party: &[usize],
    routes: &HashMap<(i64, i64), Option<VecDeque<i64>>>,
    t: &mut Tally,
) -> Result<bool> {
    let leader = party[0];
    let (dest_b, dest_exit) = destination(r, leader);
    let start_b = r.snap.sim.V.b.data[v];
    let src = i64::from(r.snap.sim.world.b.node.data[start_b as usize]);
    {
        let vv = &mut r.snap.sim.V;
        vv.dest_b.data[v] = dest_b;
        vv.dest_exit.data[v] = dest_exit;
    }
    let dn = dest_node(r, v);
    let route = match routes.get(&(src, dn)) {
        Some(rt) => rt.clone(),
        None => drive_path(r, src, dn)?,
    };
    let Some(route) = route else { return Ok(false) };
    ix.unpark(r, start_b, v);
    let empty = route.is_empty();
    *ix.route(r, v) = route;
    {
        let vv = &mut r.snap.sim.V;
        vv.state.data[v] = V_MOVING;
        vv.engine.data[v] = true;
        vv.edge.data[v] = -1;
        vv.b.data[v] = -1;
        vv.stuck.data[v] = 0;
    }
    let seats = super::routine::seats(r.snap.sim.V.kind.data[v]);
    let (occ, rest) = party.split_at(party.len().min(seats));
    ix.set_occ(r, v, occ.iter().map(|&p| p as i64).collect());
    for &p in occ {
        let h = &mut r.snap.sim.H;
        h.mode.data[p] = M_VEHICLE;
        h.veh.data[p] = v as i32;
        h.b.data[p] = -1;
        h.floor.data[p] = 0;
        h.moving.data[p] = true;
    }
    // no seat (routines and decisions fill a car only to its seats): they walk on their own
    if !rest.is_empty() {
        t.no_seat += rest.len() as u64;
        for &p in rest {
            r.snap.sim.actions.tow.data[p] = -1;
            r.snap.sim.H.decide_now.data[p] = true;
        }
        on_foot(r, rest)?;
    }
    set_active(r, v, true);
    t.boarded += 1;
    t.riders += occ.len() as u64;
    if empty {
        end_of_route(r, g, ix, v, -1, t)?;
    }
    Ok(true)
}

/// `Traffic.reroute`, for a car whose riders chose a new destination (`dest_b`, or the exit
/// `dest_exit`): a new way from where it is (the end of its edge, or the start of its route
/// while it waits to pull out). The destination and the route change together, or not at all:
/// with no way there the car keeps both (false). An off-road car takes the new destination and
/// finds the way when it rejoins the road.
pub(crate) fn reroute(r: &mut Run, v: usize, dest_b: i32, dest_exit: i32) -> Result<bool> {
    let s = &r.snap.sim;
    if s.V.state.data[v] == V_OFFROAD {
        let vv = &mut r.snap.sim.V;
        vv.dest_b.data[v] = dest_b;
        vv.dest_exit.data[v] = dest_exit;
        return Ok(true);
    }
    let e = s.V.edge.data[v];
    let here = if e >= 0 {
        i64::from(s.world.e_v.data[e as usize])
    } else {
        match s.V.route.0.iter().find(|x| x.0 == v as i64).and_then(|x| x.1.front().copied()) {
            Some(e0) => i64::from(s.world.e_u.data[e0 as usize]),
            None => return Ok(false),
        }
    };
    let dn = node_of(r, dest_b, dest_exit);
    let Some(route) = drive_path(r, here, dn)? else { return Ok(false) };
    let vv = &mut r.snap.sim.V;
    vv.dest_b.data[v] = dest_b;
    vv.dest_exit.data[v] = dest_exit;
    let d = &mut vv.route.0;
    match d.iter_mut().find(|x| x.0 == v as i64) {
        Some(x) => x.1 = route,
        None => d.push((v as i64, route)),
    }
    Ok(true)
}

// ------------------------------------------------------------------ Traffic.step

/// The tick's five minutes in [`ROUNDS`] turns: in each, cars pull onto the road where there is
/// room, and every road moves up and passes on the cars the next has room for. (In one turn a tick
/// a road passed only as many cars as the next had room for at that moment: a 100 m block, 13 cars,
/// where a lane passes over a hundred.)
fn step(r: &mut Run, g: &mut Generator, ix: &mut Ix, t: &mut Tally) -> Result<()> {
    let dt = r.snap.sim.dt_s;
    r.snap.sim.traffic.flow_used.data.fill(0);
    if r.snap.sim.traffic.active.0.is_empty() {
        return Ok(());
    }
    let act: Vec<usize> = r.snap.sim.traffic.active.0.iter().map(|&v| v as usize).collect();
    for &v in &act {
        if r.snap.sim.V.state.data[v] == V_OFFROAD {
            offroad_step(r, ix, v, dt, t)?;
        }
    }
    // how far each car gets this tick, m
    let mut gone = vec![0.0; r.snap.sim.V.state.data.len()];
    for round in 0..ROUNDS {
        ix.round = round;
        for &v in &act {
            if r.snap.sim.V.state.data[v] == V_MOVING && r.snap.sim.V.edge.data[v] < 0 {
                enter_network(r, g, ix, v, t)?;
            }
        }
        advance(r, g, ix, dt / ROUNDS as f64, &act, &mut gone, t)?;
    }
    let crash_base = r.cfg.f_or("traffic.crash_base", 0.00004)?;
    let panic = 1.0 + 3.0 * r.snap.sim.panic_level;
    for &v in &act {
        if r.snap.sim.V.state.data[v] != V_MOVING {
            continue;
        }
        let vv = &mut r.snap.sim.V;
        let (e, far) = (i64::from(vv.edge.data[v]), gone[v]);
        vv.speed.data[v] = (far / dt) as f32;
        t.held_at_entry += u64::from(e < 0 && !ix.held.contains(&v));
        if ix.held.contains(&v) {
            // held at the line: its tick of waiting is counted there
        } else if far < 30.0 {
            vv.stuck.data[v] += 1;
        } else {
            vv.stuck.data[v] = 0;
        }
        // where it got to this tick: incidents happen there, in dense, panicked, fast traffic
        sync_pos(r, v);
        if e >= 0 && far > 50.0 {
            let dens = ix.q_len(r, e) as f64 / f64::from(r.snap.sim.traffic.cap.data[e as usize]);
            let driver = ix.driver(r, v);
            let skill = driver.map_or(1.0, |d| 1.5 - ftf(r.snap.sim.H.driving.data[d]) / 10.0);
            if g.random() < crash_base * panic * (dens * 3.0).min(1.5) * skill {
                crash(r, g, ix, v, t)?;
            }
        }
    }
    gridlock(r, ix, dt, t);
    // idling, fuel, positions (in id order: who runs dry first is logged first)
    let act: Vec<usize> = r.snap.sim.traffic.active.0.iter().map(|&v| v as usize).collect();
    for &v in &act {
        let st = r.snap.sim.V.state.data[v];
        // (where the car is first: siphoning looks around it)
        sync_pos(r, v);
        if (st == V_MOVING || st == V_STUCK) && r.snap.sim.V.engine.data[v] {
            let vv = &mut r.snap.sim.V;
            if vv.speed.data[v] < 1.0 {
                vv.fuel.data[v] -= BURN_IDLE_H[kind_ix(vv.kind.data[v])] * (dt / 3600.0) as f32;
            }
            if vv.fuel.data[v] <= 0.0 {
                run_dry(r, ix, v, t)?;
            }
        }
        ix.place_riders(r, v);
        if going_nowhere(r, ix, v) {
            pull_over(r, g, ix, v, t)?;
        }
    }
    clear_lanes(r, ix, &act, t);
    Ok(())
}

/// Ordinary drivers held up behind cars nobody is in, left where they stood in the lane, get out
/// and push them onto the shoulder. (Nobody else ever would: one empty car shut its road for good,
/// long after the last of the dead, with the drivers behind it at the wheel for weeks.) A wreck
/// takes more than that, and nobody gets out with the dead about.
fn clear_lanes(r: &mut Run, ix: &mut Ix, act: &[usize], t: &mut Tally) {
    let s = &r.snap.sim;
    let mut held: Vec<(i64, usize)> = act
        .iter()
        .filter(|&&v| s.V.state.data[v] == V_MOVING && s.V.stuck.data[v] >= HELD_UP && s.V.edge.data[v] >= 0)
        .filter(|&&v| {
            let occ = ix.occ(r, v);
            !occ.is_empty() && occ.iter().all(|&p| super::recovery::ordinary(s, p) && s.threat.data[p] <= 0.0)
        })
        .map(|&v| (i64::from(s.V.edge.data[v]), v))
        .collect();
    held.sort_unstable();
    held.dedup_by_key(|x| x.0);
    for (e, _) in held {
        let cars: Vec<i64> = ix.q(r, e).iter().copied().collect();
        let s = &r.snap.sim;
        // (up to the last of those held up: the road ahead of them)
        let last = cars.iter().rposition(|&v| s.V.state.data[v as usize] == V_MOVING).unwrap_or(0);
        let left: Vec<i64> = cars[..last]
            .iter()
            .copied()
            .filter(|&v| s.V.state.data[v as usize] == V_ABANDONED && ix.occ(r, v as usize).is_empty())
            .collect();
        for v in left {
            unqueue(r, ix, v as usize, e);
            r.snap.sim.V.edge.data[v as usize] = -1;
            t.pushed_aside += 1;
        }
    }
}

/// One turn of `dt` seconds: every road with a car still trying to move, front to back.
fn advance(
    r: &mut Run,
    g: &mut Generator,
    ix: &mut Ix,
    dt: f64,
    act: &[usize],
    gone: &mut [f64],
    t: &mut Tally,
) -> Result<()> {
    let mut live: Vec<i64> = {
        let v = &r.snap.sim.V;
        let on = act.iter().filter(|&&c| v.state.data[c] == V_MOVING && v.edge.data[c] >= 0);
        on.map(|&c| i64::from(v.edge.data[c])).collect()
    };
    live.sort_unstable();
    live.dedup();
    // (where roads merge neither goes first every time)
    if ix.round % 2 == 1 {
        live.reverse();
    }
    let mut moved: HashSet<usize> = HashSet::default();
    for e in live {
        let cars: Vec<usize> = ix.q(r, e).iter().map(|&v| v as usize).collect();
        if cars.is_empty() {
            continue;
        }
        let eu = e as usize;
        let (len, spd, cap) = {
            let w = &r.snap.sim.world;
            (ftf(w.e_len.data[eu]), ftf(w.e_speed.data[eu]), f64::from(r.snap.sim.traffic.cap.data[eu]))
        };
        let dens = cars.len() as f64 / cap;
        let spd = spd * (1.0 - dens * dens).max(0.06);
        let mut limit_ahead: Option<f64> = None;
        for v in cars {
            // (one that has moved on already, or stands; out of gas, it stops where it is and the
            // cars behind wait: Python drives on)
            if moved.contains(&v) || r.snap.sim.V.state.data[v] != V_MOVING || dry(r, v) {
                limit_ahead = Some(ftf(r.snap.sim.V.off.data[v]) - CAR_LEN);
                continue;
            }
            let end = limit_ahead.unwrap_or(len);
            let old = ftf(r.snap.sim.V.off.data[v]);
            // a decoy crawls so the dead keep up
            let vs = if r.snap.sim.V.horn.data[v] { spd.min(DECOY_MPS) } else { spd };
            let adv = (vs * dt).min((end - old).max(0.0));
            r.snap.sim.V.off.data[v] = (old + adv) as f32;
            let time_left = dt - adv / vs.max(0.1);
            let mut progressed = adv;
            if ftf(r.snap.sim.V.off.data[v]) >= len - 0.5 && limit_ahead.is_none() {
                progressed += try_transfer(r, g, ix, v, e, time_left, &mut moved, t)?;
            }
            let vv = &mut r.snap.sim.V;
            if vv.state.data[v] == V_MOVING && i64::from(vv.edge.data[v]) == e {
                limit_ahead = Some(ftf(vv.off.data[v]) - CAR_LEN);
            }
            gone[v] += progressed;
            // the distance driven burns fuel once (never below empty), whatever the car did at
            // the end of it
            let k = kind_ix(vv.kind.data[v]);
            vv.fuel.data[v] = (vv.fuel.data[v] - (progressed / 1000.0) as f32 * BURN_KM[k]).max(0.0);
            if vv.state.data[v] != V_MOVING {
                // parked, across the line or pulled over: stopped
                vv.speed.data[v] = 0.0;
            }
        }
    }
    Ok(())
}

/// Full roads in a ring, each front car waiting for room on the next: nobody can ever move, and
/// the jam behind them grows for days. Drivers inch round it instead: the front car of every
/// road in the ring moves on at the same moment, a few cars a tick, until one of them wants out
/// of the ring (the ordinary step takes it from there). Capacities and flow are untouched.
fn gridlock(r: &mut Run, ix: &mut Ix, dt: f64, t: &mut Tally) {
    let next = |r: &Run, ix: &Ix, e: i64| -> Option<i64> {
        let s = &r.snap.sim;
        let q = &s.traffic.q.0[*ix.q.get(&e)?].1;
        if q.is_empty() || (q.len() as i64) < i64::from(s.traffic.cap.data[e as usize]) {
            return None;
        }
        let v = q[0] as usize;
        if s.V.state.data[v] != V_MOVING || dry(r, v) || s.traffic.roadblock.data[e as usize] {
            return None;
        }
        let n = *s.V.route.0[*ix.route.get(&(v as i64))?].1.front()?;
        (!s.traffic.blocked.data[n as usize]).then_some(n)
    };
    let mut full: Vec<i64> = r.snap.sim.traffic.q.0.iter().map(|x| x.0).collect();
    full.sort_unstable();
    let ahead: BTreeMap<i64, i64> = full.into_iter().filter_map(|e| next(r, ix, e).map(|n| (e, n))).collect();
    let mut done: HashSet<i64> = HashSet::default();
    for &start in ahead.keys() {
        let mut way = vec![];
        let mut e = start;
        while done.insert(e) {
            way.push(e);
            match ahead.get(&e) {
                Some(&n) => e = n,
                None => break,
            }
        }
        // (a ring closes on this walk; anything else ends at a road already looked at)
        let Some(k) = way.iter().position(|&x| x == e).filter(|&k| ahead.get(way.last().unwrap()) == Some(&way[k]))
        else {
            continue;
        };
        let ring = &way[k..];
        // (a turn is a car through each junction of the ring: it counts in the road's flow)
        let flows = |r: &Run, e: i64| {
            let s = &r.snap.sim;
            let lanes = i32::from(s.world.e_lanes.data[e as usize]);
            s.traffic.flow_used.data[e as usize] < FLOW_PER_LANE_TICK * lanes
        };
        let mut turns = 0;
        while turns < TURNS
            && ring.iter().all(|&e| flows(r, e))
            && ring.iter().all(|&e| next(r, ix, e) == ahead.get(&e).copied())
        {
            let fronts: Vec<(usize, i64)> =
                ring.iter().map(|&e| (ix.q(r, e).pop_front().expect("a full road") as usize, ahead[&e])).collect();
            for &e in ring {
                r.snap.sim.traffic.flow_used.data[e as usize] += 1;
                let cars: Vec<usize> = ix.q(r, e).iter().map(|&v| v as usize).collect();
                let mut room = ftf(r.snap.sim.world.e_len.data[e as usize]);
                for v in cars {
                    let off = &mut r.snap.sim.V.off.data[v];
                    *off = off.max((ftf(*off) + CAR_LEN).min(room) as f32);
                    room = ftf(*off) - CAR_LEN;
                }
            }
            for (v, n) in fronts {
                ix.route(r, v).pop_front();
                let len = ftf(r.snap.sim.world.e_len.data[n as usize]);
                let back = ix.q(r, n).back().map(|&b| b as usize);
                let off = back.map_or(len, |b| ftf(r.snap.sim.V.off.data[b]) - CAR_LEN).max(0.0);
                ix.q(r, n).push_back(v as i64);
                let vv = &mut r.snap.sim.V;
                vv.edge.data[v] = n as i32;
                vv.off.data[v] = off as f32;
            }
            turns += 1;
        }
        if turns == 0 {
            continue;
        }
        t.gridlocks += 1;
        let crept = CAR_LEN * turns as f64;
        for &e in ring {
            let cars: Vec<usize> = ix.q(r, e).iter().map(|&v| v as usize).collect();
            let vv = &mut r.snap.sim.V;
            for v in cars.into_iter().filter(|&v| vv.state.data[v] == V_MOVING && !vv.horn.data[v]) {
                vv.speed.data[v] = vv.speed.data[v].max((crept / dt) as f32);
                if crept >= 30.0 {
                    vv.stuck.data[v] = 0;
                }
            }
        }
    }
}

/// An ordinary driver who finds the way ahead closed by a wreck goes round it, if there is a
/// way round (those who know of the dead think about it: `A_WAIT_CAR` and the rest). Looked for
/// when they reach it and once an hour after that.
fn go_round(r: &mut Run, ix: &Ix, v: usize, t: &mut Tally) -> Result<bool> {
    let vv = &r.snap.sim.V;
    if ix.round > 0
        || vv.stuck.data[v] % 12 != 0
        || ix.occ(r, v).iter().any(|&p| !super::recovery::ordinary(&r.snap.sim, p))
    {
        return Ok(false);
    }
    let (b, x) = (vv.dest_b.data[v], vv.dest_exit.data[v]);
    let round = reroute(r, v, b, x)?;
    t.turned_around += u64::from(round);
    Ok(round)
}

/// An ordinary party's car with an empty tank, or two hours at the back of a wreck. Someone who
/// knows of the dead decides about the car themselves (`A_ABANDON_CAR`); nobody else ever would,
/// and one dead engine then shut its road for good, with the drivers behind it at the wheel for
/// days. (A jam alone clears by itself, and nobody walks away from it.)
fn going_nowhere(r: &Run, ix: &Ix, v: usize) -> bool {
    let s = &r.snap.sim;
    if s.V.state.data[v] != V_MOVING {
        return false;
    }
    // (on the road ahead, or on the one they are on: nobody gets past it there either)
    let on = Some(i64::from(s.V.edge.data[v])).filter(|&e| e >= 0);
    let behind_a_wreck = || {
        s.V.stuck.data[v] >= GIVE_UP
            && s.V.dest_exit.data[v] < 0
            && ix
                .route
                .get(&(v as i64))
                .and_then(|&k| s.V.route.0[k].1.front())
                .into_iter()
                .chain(&on)
                .any(|&e| s.traffic.blocked.data[e as usize])
    };
    if !dry(r, v) && !behind_a_wreck() {
        return false;
    }
    let occ = ix.occ(r, v);
    !occ.is_empty() && occ.iter().all(|&p| super::recovery::ordinary(s, p))
}

/// They push the car onto the shoulder, out of the lane, and go on to where they were going on
/// foot, the party behind the driver.
fn pull_over(r: &mut Run, g: &mut Generator, ix: &mut Ix, v: usize, t: &mut Tally) -> Result<()> {
    let party = ix.occ(r, v);
    let e = i64::from(r.snap.sim.V.edge.data[v]);
    if e >= 0 {
        unqueue(r, ix, v, e);
        r.snap.sim.V.edge.data[v] = -1;
    }
    for &p in &party {
        super::decide::leave_vehicle(r, g, p, v)?;
    }
    ix.reindex_occ(r);
    r.snap.sim.V.engine.data[v] = false;
    on_foot(r, &party)?;
    // (the walk stage lets go of followers while their leader is in a car: take them up again)
    let lead = party[0];
    let s = &mut r.snap.sim;
    s.actions.tow.data[lead] = -1;
    for &p in &party {
        s.H.moving.data[p] = true;
        s.H.path.0.retain(|(k, _)| *k != p as i64);
        if p != lead {
            s.actions.tow.data[p] = lead as i32;
        }
    }
    t.pulled_over += 1;
    Ok(())
}

/// Some station has power for its pumps.
pub(super) fn pumps(s: &crate::state::Sim) -> bool {
    s.world.b.r#type.data.iter().zip(&s.util.b_power.data).any(|(&k, &on)| k == B_GAS && on)
}

/// A car left near building `b` is parked there by someone it belongs to.
pub(super) fn park_left(r: &mut Run, v: usize, b: i32) {
    let s = &mut r.snap.sim;
    let vv = &mut s.V;
    // (out of the lane it stood in, for those behind it)
    let e = i64::from(vv.edge.data[v]);
    if let Some(q) = s.traffic.q.0.iter_mut().find(|x| x.0 == e) {
        q.1.retain(|&x| x != v as i64);
    }
    vv.state.data[v] = V_PARKED;
    vv.edge.data[v] = -1;
    vv.b.data[v] = b;
    vv.x.data[v] = s.world.b.x.data[b as usize];
    vv.y.data[v] = s.world.b.y.data[b as usize];
    let at = &mut vv.parked_at.0;
    at.iter_mut().for_each(|x| x.1.retain(|&o| o != v as i64));
    match at.iter_mut().find(|x| x.0 == i64::from(b)) {
        Some(l) => l.1.push(v as i64),
        None => at.push((i64::from(b), vec![v as i64])),
    }
}

/// An ordinary driver who parks low on fuel stopped for some on the way, while a station still
/// has power for its pumps.
fn fill_up(r: &mut Run, driver: Option<usize>, v: usize, t: &mut Tally) {
    let s = &mut r.snap.sim;
    let tank = crate::start::systems::TANK[kind_ix(s.V.kind.data[v])];
    let ordinary = driver.is_some_and(|p| super::recovery::ordinary(s, p));
    if !ordinary || ftf(s.V.fuel.data[v]) >= LOW_TANK * tank {
        return;
    }
    if pumps(s) {
        s.V.fuel.data[v] = tank as f32;
        t.filled_up += 1;
    }
}

/// The car on its edge stands where its offset puts it (an off-road car keeps its own place).
fn sync_pos(r: &mut Run, v: usize) {
    let (e, st) = (r.snap.sim.V.edge.data[v], r.snap.sim.V.state.data[v]);
    if e >= 0 && st != V_OFFROAD {
        let (x, y) = pos_on_edge(r, e as usize, ftf(r.snap.sim.V.off.data[v]));
        r.snap.sim.V.x.data[v] = x;
        r.snap.sim.V.y.data[v] = y;
    }
}

/// The tank is empty: the engine dies (logged), and someone who knows how may siphon from a
/// car left nearby.
fn run_dry(r: &mut Run, ix: &mut Ix, v: usize, t: &mut Tally) -> Result<()> {
    let vv = &mut r.snap.sim.V;
    vv.fuel.data[v] = 0.0;
    vv.engine.data[v] = false;
    let a = ix.driver(r, v).map(|p| p as i64);
    let mut ev = Ev::new("out_of_fuel").i("v", v as i64);
    if let Some(a) = a {
        ev = ev.i("a", a);
    }
    r.log(ev);
    t.out_of_fuel += 1;
    if siphon(r, ix, v)? {
        t.siphoned += 1;
    }
    Ok(())
}

/// Out of gas with the engine dead (until someone siphons some).
fn dry(r: &Run, v: usize) -> bool {
    let vv = &r.snap.sim.V;
    !vv.engine.data[v] && vv.fuel.data[v] <= 0.0
}

fn pos_on_edge(r: &Run, e: usize, off: f64) -> (f32, f32) {
    let w = &r.snap.sim.world;
    let (u, v) = (w.e_u.data[e] as usize, w.e_v.data[e] as usize);
    let t = (off / ftf(w.e_len.data[e])).clamp(0.0, 1.0) as f32;
    (
        w.node_x.data[u] + (w.node_x.data[v] - w.node_x.data[u]) * t,
        w.node_y.data[u] + (w.node_y.data[v] - w.node_y.data[u]) * t,
    )
}

/// `Traffic._enter_network`: onto the first edge of the route, behind the last car on it.
fn enter_network(r: &mut Run, g: &mut Generator, ix: &mut Ix, v: usize, t: &mut Tally) -> Result<()> {
    if dry(r, v) {
        return Ok(());
    }
    if ix.route_is_empty(r, v) {
        return end_of_route(r, g, ix, v, -1, t);
    }
    let e = ix.route(r, v)[0];
    if r.snap.sim.traffic.blocked.data[e as usize] && go_round(r, ix, v, t)? && ix.route_is_empty(r, v) {
        return end_of_route(r, g, ix, v, -1, t);
    }
    let e = ix.route(r, v)[0];
    let n = ix.q(r, e).len();
    let eu = e as usize;
    if r.snap.sim.traffic.blocked.data[eu] || n as i64 >= i64::from(r.snap.sim.traffic.cap.data[eu]) {
        return Ok(());
    }
    ix.route(r, v).pop_front();
    let qe = ix.q(r, e);
    let back_car = qe.back().copied();
    qe.push_back(v as i64);
    let back = match back_car {
        Some(b) => ftf(r.snap.sim.V.off.data[b as usize]) - CAR_LEN,
        None => ftf(r.snap.sim.world.e_len.data[eu]),
    };
    let vv = &mut r.snap.sim.V;
    vv.edge.data[v] = e as i32;
    vv.off.data[v] = back.clamp(0.0, 2.0) as f32;
    t.entered += 1;
    Ok(())
}

/// The end of the route, at the end of edge `e` (or, `e < 0`, where the car pulls out: home
/// was the end of the road): park and get out, or cross the county line.
fn end_of_route(r: &mut Run, g: &mut Generator, ix: &mut Ix, v: usize, e: i64, t: &mut Tally) -> Result<()> {
    let node = if e >= 0 { i64::from(r.snap.sim.world.e_v.data[e as usize]) } else { dest_node(r, v) };
    let exit_k = r.snap.sim.world.exits.iter().position(|x| x.node == node);
    // only a car headed for the line crosses it: one going to a building parks there even when
    // the building's road node is a crossing (Python sent that car out of the county), and one
    // whose route to the line is empty from the start crosses (Python parked it next door)
    let to_line = r.snap.sim.V.dest_exit.data[v] >= 0;
    if !to_line {
        return arrive(r, g, ix, v, e, t);
    }
    // one try at the line a tick: a car held there (pulling out from a house on the line, or
    // at the front of the queue) waits for the next tick, one tick of waiting counted once
    if !ix.held.insert(v) {
        return Ok(());
    }
    let name = exit_k.map_or("county line".to_string(), |k| r.snap.sim.world.exits[k].name.clone());
    let occ = ix.occ(r, v);
    if r.snap.sim.traffic.cordon || walk::blocked(r, &name, &occ)? {
        r.snap.sim.V.stuck.data[v] += 1;
        r.snap.sim.V.speed.data[v] = 0.0;
        t.held_at_line += 1;
        return Ok(());
    }
    ix.held.remove(&v);
    exit(r, ix, v, e, node as usize, &name, t)
}

/// `Traffic._try_transfer`: the front car at the end of edge `e` moves on, parks, or leaves the
/// county. Returns the extra distance covered. A car alone on the road keeps going while the
/// tick lasts: through a run of short links between junctions, as far as its time takes it
/// (Python moves a car one edge a tick, so a chain of one-metre links held a commuter for an
/// hour on an empty road).
#[allow(clippy::too_many_arguments)]
fn try_transfer(
    r: &mut Run,
    g: &mut Generator,
    ix: &mut Ix,
    v: usize,
    e: i64,
    time_left: f64,
    moved: &mut HashSet<usize>,
    t: &mut Tally,
) -> Result<f64> {
    let (mut e, mut time_left, mut total) = (e, time_left, 0.0);
    for _ in 0..MAX_HOPS {
        let Some((adv, nxt, alone)) = hop(r, g, ix, v, e, time_left, moved, t)? else { break };
        total += adv;
        let len = ftf(r.snap.sim.world.e_len.data[nxt as usize]);
        // (through the junction at the speed the hop's distance was worked out at)
        time_left -= adv / hop_speed(r, v, nxt as usize).max(0.05);
        if !alone || adv < len - 0.5 || time_left <= 0.0 {
            break;
        }
        e = nxt;
    }
    Ok(total)
}

/// How fast car `v` goes through the junction onto edge `e`: half the road's speed, and a decoy
/// on the horn no faster than it crawls on the road (so the dead keep up across junctions too).
fn hop_speed(r: &Run, v: usize, e: usize) -> f64 {
    let spd = ftf(r.snap.sim.world.e_speed.data[e]) * 0.5;
    if r.snap.sim.V.horn.data[v] {
        spd.min(DECOY_MPS)
    } else {
        spd
    }
}

/// One step of [`try_transfer`]: Some((distance onto the next edge, that edge, alone on it))
/// when the car moved on to the next edge.
#[allow(clippy::too_many_arguments)]
fn hop(
    r: &mut Run,
    g: &mut Generator,
    ix: &mut Ix,
    v: usize,
    e: i64,
    time_left: f64,
    moved: &mut HashSet<usize>,
    t: &mut Tally,
) -> Result<Option<(f64, i64, bool)>> {
    let eu = e as usize;
    if ix.route_is_empty(r, v) {
        end_of_route(r, g, ix, v, e, t)?;
        return Ok(None);
    }
    let mut nxt = ix.route(r, v)[0];
    if r.snap.sim.traffic.blocked.data[nxt as usize] && go_round(r, ix, v, t)? {
        if ix.route_is_empty(r, v) {
            end_of_route(r, g, ix, v, e, t)?;
            return Ok(None);
        }
        nxt = ix.route(r, v)[0];
    }
    let nu = nxt as usize;
    let s = &r.snap.sim;
    let lanes = i32::from(s.world.e_lanes.data[eu]);
    let used = s.traffic.flow_used.data[eu];
    // (its flow for the tick, a turn's share at a time)
    let flow = FLOW_PER_LANE_TICK * lanes * (ix.round as i32 + 1) / ROUNDS as i32;
    if s.traffic.blocked.data[nu] || used >= flow {
        return Ok(None);
    }
    let roadblock = s.traffic.roadblock.data[eu];
    if roadblock && f64::from(used) >= r.cfg.f_or("traffic.roadblock_throughput", 2.0)? {
        return Ok(None);
    }
    let qn_len = ix.q(r, nxt).len();
    if qn_len as i64 >= i64::from(r.snap.sim.traffic.cap.data[nu]) {
        return Ok(None);
    }
    if roadblock && !inspect_vehicle(r, g, ix, v, e, t)? {
        return Ok(None);
    }
    r.snap.sim.traffic.flow_used.data[eu] += 1;
    ix.q(r, e).pop_front();
    ix.route(r, v).pop_front();
    let back_car = ix.q(r, nxt).back().copied();
    let back = match back_car {
        Some(b) => ftf(r.snap.sim.V.off.data[b as usize]) - CAR_LEN,
        None => ftf(r.snap.sim.world.e_len.data[nu]),
    };
    let adv = back.min(hop_speed(r, v, nu) * time_left.max(0.0)).max(0.0);
    ix.q(r, nxt).push_back(v as i64);
    let vv = &mut r.snap.sim.V;
    vv.edge.data[v] = nxt as i32;
    vv.off.data[v] = adv as f32;
    moved.insert(v);
    t.moved_on += 1;
    Ok(Some((adv, nxt, back_car.is_none())))
}

/// Take car `v` out of edge `e`'s queue (the front, or wherever it is).
fn unqueue(r: &mut Run, ix: &mut Ix, v: usize, e: i64) {
    if ix.q_len(r, e) == 0 {
        return;
    }
    let q = ix.q(r, e);
    if let Some(k) = q.iter().position(|&x| x == v as i64) {
        q.remove(k);
    }
}

/// `Traffic._arrive`: park at the destination (or the building nearest the car) and everyone
/// gets out and arrives, the driver first with the party they lead.
fn arrive(r: &mut Run, g: &mut Generator, ix: &mut Ix, v: usize, e: i64, t: &mut Tally) -> Result<()> {
    if e >= 0 {
        unqueue(r, ix, v, e);
    }
    let mut b = r.snap.sim.V.dest_b.data[v];
    if b < 0 {
        let (x, y) = (ftf(r.snap.sim.V.x.data[v]), ftf(r.snap.sim.V.y.data[v]));
        b = r.b_tree.as_ref().expect("b_tree").query([x, y], 1, f64::INFINITY)[0].1 as i32;
    }
    let (bx, by) = (r.snap.sim.world.b.x.data[b as usize], r.snap.sim.world.b.y.data[b as usize]);
    let dx = g.uniform(-10.0, 10.0)?;
    let dy = g.uniform(-10.0, 10.0)?;
    {
        let vv = &mut r.snap.sim.V;
        vv.state.data[v] = V_PARKED;
        vv.engine.data[v] = false;
        vv.edge.data[v] = -1;
        vv.b.data[v] = b;
        vv.speed.data[v] = 0.0;
        vv.x.data[v] = (ftf(bx) + dx) as f32;
        vv.y.data[v] = (ftf(by) + dy) as f32;
    }
    ix.world(r)?;
    ix.park(r, b, v);
    let occ = ix.pop_occ(r, v);
    fill_up(r, occ.first().copied(), v, t);
    set_active(r, v, false);
    t.parked += 1;
    let riders: Vec<usize> =
        occ.into_iter().filter(|&p| r.snap.sim.H.alive.data[p] && r.snap.sim.H.veh.data[p] == v as i32).collect();
    for &p in &riders {
        let h = &mut r.snap.sim.H;
        h.veh.data[p] = -1;
        h.rode.data[p] = v as i32;
        h.mode.data[p] = M_WALK;
        h.moving.data[p] = false;
        h.x.data[p] = r.snap.sim.V.x.data[v];
        h.y.data[p] = r.snap.sim.V.y.data[v];
    }
    let w = ix.w.as_mut().unwrap();
    for p in riders {
        // brought in already by the one they came with; or in, and off again with them (a raid,
        // an errand's next stop); or killed there
        let h = &r.snap.sim.H;
        if !h.alive.data[p] || h.mode.data[p] == M_INSIDE || h.moving.data[p] {
            continue;
        }
        // an ordinary drive to work, school or home goes in, as a commute on foot does (Python
        // runs a commuter by car through `arrive_at_building`: a family car at the school gate
        // formed a family group there and made everyone in it aware)
        if r.snap.sim.actions.commute.data[p] {
            let s = &mut r.snap.sim;
            s.actions.commute.data[p] = false;
            s.actions.tow.data[p] = -1;
            s.H.moving.data[p] = false;
            if s.H.target_b.data[p] < 0 {
                // work out on the road: the car parks by the nearest building, they go to work
                let (x, y) = (s.H.dest_x.data[p], s.H.dest_y.data[p]);
                s.H.x.data[p] = x;
                s.H.y.data[p] = y;
                t.on_the_road += 1;
                continue;
            }
            walk::move_in(r, w, g, p, b, 0)?;
            t.commuted_in += 1;
            super::apart::gather(r, w, p)?;
            super::apart::missed(r, w, p)?;
            continue;
        }
        walk::arrive(r, w, g, p, b, &mut t.on_arrival)?;
    }
    Ok(())
}

/// `Traffic._exit`: across the county line, everyone in the car leaving together.
fn exit(r: &mut Run, ix: &mut Ix, v: usize, e: i64, node: usize, name: &str, t: &mut Tally) -> Result<()> {
    if e >= 0 {
        ix.q(r, e).pop_front();
    }
    {
        let vv = &mut r.snap.sim.V;
        vv.state.data[v] = V_EXITED;
        vv.engine.data[v] = false;
        vv.edge.data[v] = -1;
        vv.speed.data[v] = 0.0;
    }
    set_active(r, v, false);
    let occ = ix.pop_occ(r, v);
    r.snap.sim.traffic.exited += occ.len() as i64;
    t.exited += 1;
    let (nx, ny) = (r.snap.sim.world.node_x.data[node], r.snap.sim.world.node_y.data[node]);
    let party: Vec<usize> = occ.iter().copied().filter(|&p| r.snap.sim.H.alive.data[p]).collect();
    ix.world(r)?;
    let w = ix.w.as_mut().unwrap();
    for &p in &party {
        r.snap.sim.H.x.data[p] = nx;
        r.snap.sim.H.y.data[p] = ny;
        walk::escape(r, w, p, name, &party, &mut t.on_arrival)?;
    }
    if let Some(&d) = party.first() {
        walk::close_errand(r, d, "left")?;
    }
    Ok(())
}

/// `Sim.inspect_vehicle`: deputies at a roadblock look the riders over; a bite found, the car
/// is pulled over and everyone gets out. True when the car may go on.
fn inspect_vehicle(r: &mut Run, g: &mut Generator, ix: &mut Ix, v: usize, e: i64, t: &mut Tally) -> Result<bool> {
    let occ = ix.occ(r, v);
    for &p in &occ {
        if !r.snap.sim.H.infected.data[p] {
            continue;
        }
        let chance = if r.snap.sim.actions.concealed.data[p] { 0.25 } else { 0.45 };
        if g.random() >= chance {
            continue;
        }
        r.log(
            Ev::new("turned_back")
                .i("a", p as i64)
                .i("v", v as i64)
                .s("note", "a deputy finds the bite at the roadblock"),
        );
        // pulled over where it stands: at the end of its edge
        sync_pos(r, v);
        unqueue(r, ix, v, e);
        {
            let vv = &mut r.snap.sim.V;
            vv.state.data[v] = V_ABANDONED;
            vv.engine.data[v] = false;
            vv.speed.data[v] = 0.0;
            // pulled over to the side: off the road, out of the queue
            vv.edge.data[v] = -1;
        }
        set_active(r, v, false);
        ix.pop_occ(r, v);
        let (x, y) = (r.snap.sim.V.x.data[v], r.snap.sim.V.y.data[v]);
        for &o in &occ {
            let h = &mut r.snap.sim.H;
            h.veh.data[o] = -1;
            h.mode.data[o] = M_WALK;
            // on foot now: not a pending car trip
            h.rode.data[o] = -1;
            h.x.data[o] = x;
            h.y.data[o] = y;
            h.decide_now.data[o] = true;
            h.moving.data[o] = false;
        }
        t.turned_back += 1;
        return Ok(false);
    }
    Ok(true)
}

/// `Traffic._crash`: the wreck blocks the edge; a car alarm; maybe a pole down.
fn crash(r: &mut Run, g: &mut Generator, ix: &mut Ix, v: usize, t: &mut Tally) -> Result<()> {
    let e = r.snap.sim.V.edge.data[v] as usize;
    {
        let s = &mut r.snap.sim;
        s.V.state.data[v] = V_CRASHED;
        s.V.engine.data[v] = false;
        s.V.speed.data[v] = 0.0;
        s.traffic.blocked.data[e] = true;
        // the wreck blocks this edge; routes that avoid it can still be found
        if !s.router.blocked.data[e] {
            s.router.blocked.data[e] = true;
            s.router.version += 1;
        }
    }
    let (x, y) = (ftf(r.snap.sim.V.x.data[v]), ftf(r.snap.sim.V.y.data[v]));
    let rd = |f: f64| crate::init::py::py_round(f, 0) as i64;
    let road = i64::from(r.snap.sim.world.e_class.data[e]);
    r.log(Ev::new("crash").i("v", v as i64).i("x", rd(x)).i("y", rd(y)).i("road", road));
    super::undead::counter_add(r, "crashes", 1);
    t.crashes += 1;
    super::utilities::on_crash(r, x, y)?;
    // the riders are where the wreck is before anything happens to them (the active-car pass
    // that places riders comes later)
    ix.place_riders(r, v);
    let mut deaths = 0u64;
    for p in ix.occ(r, v) {
        let roll = g.random();
        if roll < 0.04 {
            if super::outcome::kill(r, g, &mut ix.w, p, super::outcome::D_CRASH, -1)? {
                deaths += 1;
            }
        } else if roll < 0.35 {
            let amount = g.uniform(1.0, 5.0)?;
            if super::outcome::hurt(r, g, p, amount, None, 0.0)? >= 0 {
                t.crash_injuries += 1;
            }
        }
        r.snap.sim.H.decide_now.data[p] = true;
    }
    if deaths > 0 {
        // a death may have emptied the car out of `V.occ`
        ix.reindex_occ(r);
        t.crash_deaths += deaths;
    }
    let kind = super::emit::snd(r, "car_alarm");
    super::field::emit(&mut r.snap.sim.sound, x, y, 500.0, 0.8, kind, -1);
    Ok(())
}

/// `Traffic._siphon`: out of gas, someone who knows how takes it from a car left nearby.
fn siphon(r: &mut Run, ix: &Ix, v: usize) -> Result<bool> {
    let occ = ix.occ(r, v);
    if occ.is_empty() {
        return Ok(false);
    }
    let h = &r.snap.sim.H;
    let skill = |p: usize| h.mechanic.data[p] + h.survival.data[p];
    // the first of the best (Python's max)
    let mut who = occ[0];
    for &p in &occ[1..] {
        if skill(p) > skill(who) {
            who = p;
        }
    }
    if skill(who) < 6.0 {
        return Ok(false);
    }
    let vv = &r.snap.sim.V;
    let (x0, y0) = (vv.x.data[v], vv.y.data[v]);
    let mut best: Option<(usize, f32)> = None;
    for k in 0..vv.n as usize {
        if k == v {
            continue;
        }
        let st = vv.state.data[k];
        let d = (vv.x.data[k] - x0).hypot(vv.y.data[k] - y0);
        if d < 400.0 && vv.fuel.data[k] >= 5.0 && (st == V_ABANDONED || st == V_PARKED) && best.is_none_or(|b| d < b.1)
        {
            best = Some((k, d));
        }
    }
    let Some((src, d)) = best else { return Ok(false) };
    let got = vv.fuel.data[src].min(30.0);
    let vv = &mut r.snap.sim.V;
    vv.fuel.data[src] -= got;
    vv.fuel.data[v] += got;
    vv.engine.data[v] = true;
    let rd = |f: f64| crate::init::py::py_round(f, 0) as i64;
    r.log(
        Ev::new("siphon")
            .i("a", who as i64)
            .i("v", v as i64)
            .i("frm", src as i64)
            .i("liters", rd(f64::from(got)))
            .i("m", rd(f64::from(d))),
    );
    Ok(true)
}

/// `Traffic._offroad_step`: across the fields toward a quieter road, then onto it with a new
/// route (or, with none, to the nearest building).
fn offroad_step(r: &mut Run, ix: &mut Ix, v: usize, dt: f64, t: &mut Tally) -> Result<()> {
    let (x, y, ox, oy) = {
        let vv = &r.snap.sim.V;
        (ftf(vv.x.data[v]), ftf(vv.y.data[v]), ftf(vv.ox.data[v]), ftf(vv.oy.data[v]))
    };
    if dry(r, v) {
        r.snap.sim.V.speed.data[v] = 0.0;
        return Ok(());
    }
    let (dx, dy) = (ox - x, oy - y);
    let d = dx.hypot(dy);
    // across the fields as far as the tank takes it (twice the burn of a road)
    let burn = f64::from(BURN_KM[kind_ix(r.snap.sim.V.kind.data[v])]) * 2.0;
    let range = f64::from(r.snap.sim.V.fuel.data[v].max(0.0)) * 1000.0 / burn;
    let stepd = d.min(6.0 * dt).min(range);
    {
        let vv = &mut r.snap.sim.V;
        if d > 1.0 {
            vv.x.data[v] = (x + dx / d * stepd) as f32;
            vv.y.data[v] = (y + dy / d * stepd) as f32;
        }
        vv.fuel.data[v] =
            if stepd >= range { 0.0 } else { (f64::from(vv.fuel.data[v]) - stepd / 1000.0 * burn) as f32 };
        vv.speed.data[v] = (stepd / dt) as f32;
    }
    // ran dry crossing the fields: it stops here (a siphon may start it again)
    if r.snap.sim.V.fuel.data[v] <= 0.0 {
        run_dry(r, ix, v, t)?;
        if dry(r, v) {
            ix.place_riders(r, v);
            return Ok(());
        }
    }
    if d - stepd < 5.0 {
        let (cx, cy) = (ftf(r.snap.sim.V.x.data[v]), ftf(r.snap.sim.V.y.data[v]));
        let node = walk::nav(r)?.nodes.query([cx, cy], 1, f64::INFINITY)[0].1 as i64;
        let dn = dest_node(r, v);
        let route = drive_path(r, node, dn)?;
        {
            let vv = &mut r.snap.sim.V;
            vv.state.data[v] = V_MOVING;
            vv.edge.data[v] = -1;
        }
        match route {
            Some(rt) => *ix.route(r, v) = rt,
            None => {
                let b = r.b_tree.as_ref().expect("b_tree").query([cx, cy], 1, f64::INFINITY)[0].1 as i32;
                let vv = &mut r.snap.sim.V;
                vv.dest_exit.data[v] = -1;
                vv.dest_b.data[v] = b;
                ix.route(r, v).clear();
            }
        }
        t.offroad_rejoined += 1;
    }
    ix.place_riders(r, v);
    Ok(())
}
