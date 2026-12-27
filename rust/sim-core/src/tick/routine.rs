//! Phase 3 C4c: ordinary routines, sleep and wake, and the start of a trip.
//!
//! Python's `_routine` (sim.py) runs hourly: unaware people inside whose generic workday
//! (`population.scheduled_building`) puts them elsewhere set off at car speed along a driving
//! route, or appear at once within 150 m; unaware people at home sleep from 23:00 to 06:00. The
//! native engine follows each resident's own week instead: the weekly plans, care links and
//! dated exceptions of the native start (B3b.2/B3b.3/B3c), read from the start's companion file
//! ([`Plans`]), which a run links by content hash and never regenerates.
//!
//! After the outbreak, whoever lives ordinary days again (`recovery`) follows their week the same
//! way, as far as the places it takes them to are open; what is said of the unaware below goes for
//! them too.
//!
//! Every tick (plans have 15-minute blocks; an hourly check would make people late by up to an
//! hour and depend on the tick length), after the refuge stage and before decisions:
//!
//! 1. **Discharge**: a hospital stay that has ended lets its patient go (not one carrying the
//!    infection: patient zero is kept under observation). The stay does not recur next week.
//! 2. **Sleep and wake**: unaware residents at home fall asleep when their own night begins
//!    (age, night shifts: `cast::start::sleeps_at_home`) and wake when it ends, wherever they
//!    are. Only the crossing acts, so someone woken by a noise is not put back to bed, and a
//!    resumed run decides exactly as an uninterrupted one (nothing is remembered outside the save).
//! 3. **Trips**: an unaware, mobile resident who is settled (inside a building, or idle on the
//!    road) and whose plan now puts them somewhere else sets off. Aware residents are left to
//!    decisions; patients to the hospital. A child who needs supervision leaves only with an
//!    adult who is responsible for them and with them (the carer handing over, the next
//!    household or backup carer, or another adult of the household); with none there, the
//!    household or backup carer now in charge is sent to fetch them. A destination with no road
//!    from here (an island, a road network that does not join) is not reached: the person stays
//!    and the plan's change is logged. A trip under 150 m on the same side of the water arrives
//!    at once (as Python's). Otherwise the trip is **pending**: the traveler leaves the building
//!    (counted at neither end), `target_b`, `dest_x/y` and `speed` say where and how, the route
//!    is left for the movement stage to plan (`H.path` empty), `actions.commute` marks a routine
//!    trip, `actions.tow` names the adult a child travels with, and `H.rode` the household
//!    vehicle (parked here, not taken by another traveler) that the trip uses. Without one, a
//!    trip of more than [`WALK_MAX_M`] is not made, for anyone in the party: a child walking on
//!    to their own place counts with their own distance (a nearer sibling's trip never takes a
//!    far one along on foot; that child stays, supervised). The vehicle stays parked until the movement
//!    stage pulls it out.
//!
//! Runs without plans: a native start needs its companion (the run refuses to go on); a legacy
//! (Python-made) snapshot has none, and the stage records each tick it could not run as
//! `deferred_work.routine_plans_unknown` instead of inventing a schedule.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use super::{recovery, Ev, Run};
use crate::error::Result;
use crate::geo::kdtree::KdTree;
use crate::pop::cast::start::{link_at, sleeps_at_home};
use crate::pop::sched::{needs_supervision, CareKind, Doing, Place, Plan, SchedProfile, Schedule};
use crate::pop::Population;
use crate::rng::Generator;
use crate::start::week::Source;
use crate::start::Native;

const M_INSIDE: i8 = 0;
const M_WALK: i8 = 1;
const V_PARKED: i8 = 0;
const V_ABANDONED: i8 = 4;
/// A hop shorter than this arrives at once (Python's `_commute`).
pub const HOP_M: f64 = 150.0;
/// The longest routine trip made on foot when no vehicle is at hand.
pub const WALK_MAX_M: f64 = 5000.0;
/// Car speed of a routine trip (Python's `_commute`), m/s.
pub const CAR_MPS: f32 = 13.0;
/// The youngest adult who can take charge of a child on a trip.
pub const ESCORT_MIN_AGE: u16 = crate::pop::ADULT_AGE;

/// The start's weekly plans, as a run reads them from the companion file. Read once per process
/// and never changed: whatever happens to a resident later is in the save.
pub struct Plans {
    pub pop: Population,
    /// the start week's schedule (the cast's): exceptions while they hold
    pub week: Schedule,
    /// stays, the ordinary week, exception ends
    pub native: Native,
    /// SHA-256 of the companion file's bytes
    pub sha256: String,
    /// SHA-256 of the tick-zero file the companion was written with
    pub tickzero_sha256: String,
    /// the companion's file name, as found (a hint for resolving it again; not checked)
    pub file: String,
    /// who holds a driving licence (the cast's; the rest of the cast is not kept)
    pub licensed: Vec<bool>,
    /// a save's folder has already checked, by its checksum, that this is the very file the run was
    /// made with: no need to work out again what it says
    pub(crate) vouched: bool,
    /// the children each adult is ever a backup carer for, in either schedule (whether the
    /// link holds at a tick is the plan's to say)
    backup_of: crate::tick::hash::HashMap<u32, Vec<u32>>,
    /// (start minute, child) of every household or backup care link, in either schedule: a
    /// child's carer can only change when one of these begins (or their exception ends)
    handoffs: Vec<(u32, u32)>,
    /// the buildings that are some household's home (sorted)
    homes: Vec<i32>,
    /// the places people's weeks take them to, by building
    sites: Vec<Site>,
    /// the household of everyone who lives in another by now, before they did (`foster`)
    pub(super) first_hh: crate::tick::hash::HashMap<u32, i32>,
}

/// A building people go to by their weekly plans.
pub(crate) struct Site {
    pub building: i32,
    /// someone's home, where a child is looked after
    pub home: bool,
    pub school: bool,
    /// who works there
    pub staff: Vec<u32>,
}

/// Every building anyone's week, this one or an ordinary one, takes them to.
fn sites_of(week: &Schedule, ordinary: &Schedule, homes: &[i32]) -> Vec<Site> {
    let mut at: std::collections::BTreeMap<i32, Site> = Default::default();
    for (p, plan) in week.plans.iter().enumerate().chain(ordinary.plans.iter().enumerate()) {
        for x in &plan.blocks {
            let Place::Building(b) = x.place else { continue };
            let home = homes.binary_search(&b).is_ok();
            let s = at.entry(b).or_insert(Site { building: b, home, school: false, staff: vec![] });
            match x.doing {
                Doing::Work => s.staff.push(p as u32),
                Doing::School | Doing::ExtendedCare | Doing::Childcare | Doing::College => s.school = true,
                _ => {}
            }
        }
    }
    let mut out: Vec<Site> = at.into_values().collect();
    for s in &mut out {
        s.staff.sort_unstable();
        s.staff.dedup();
    }
    out
}

impl Plans {
    pub(crate) fn sites(&self) -> &[Site] {
        &self.sites
    }

    /// Is `b` someone's home? There, only a child's own household or a carer their plan names
    /// looks after them; at a school, a centre or a hospital, the staff present do.
    pub fn is_home(&self, b: i32) -> bool {
        self.homes.binary_search(&b).is_ok()
    }

    /// May adult `o` look after child `k` at home at `tick`: of their household, or a carer
    /// the child's plan names that day or the day before (any kind: a backup who had them this
    /// afternoon still has them until someone collects them, past midnight too).
    pub fn responsible_for(&self, o: usize, k: usize, tick: i64) -> bool {
        if self.pop.people[o].household == self.pop.people[k].household {
            return true;
        }
        let day = self.native.week_minute_at(tick) / crate::pop::sched::DAY;
        let yesterday = (day + 6) % 7;
        let s = self.care_of(k, tick);
        let lo = s.care.partition_point(|l| l.child < k as u32);
        s.care[lo..]
            .iter()
            .take_while(|l| l.child == k as u32)
            .any(|l| l.carer == o as u32 && [day, yesterday].contains(&(u32::from(l.start) / crate::pop::sched::DAY)))
    }

    /// The children `o` is ever a backup carer for ([`Self::responsible_for`] says when).
    pub(crate) fn charges(&self, o: usize) -> &[u32] {
        self.backup_of.get(&(o as u32)).map_or(&[], Vec::as_slice)
    }

    /// Read a companion (`zsim start --native`).
    pub fn read(bytes: Vec<u8>, file: &str) -> Result<Plans> {
        let sha256 = crate::sha256::hex(&bytes);
        let fx = crate::fixture::Fixture::parse(bytes)?;
        Plans::from_source(&fx.header, &fx, sha256, file)
    }

    /// The plans from their header and wherever their columns are; `sha256` is of the companion
    /// file they came from.
    pub fn from_source(
        header: &serde_json::Value,
        src: &dyn crate::state::codec::Source,
        sha256: String,
        file: &str,
    ) -> Result<Plans> {
        let (pop, week, cast, native, tickzero_sha256) = crate::start::file::decode_from(header, src)?;
        let licensed = cast.residents.iter().map(|r| r.licensed).collect();
        drop(cast);
        let mut backup_of: crate::tick::hash::HashMap<u32, Vec<u32>> = Default::default();
        for l in week.care.iter().chain(native.ordinary.care.iter()) {
            if l.kind == CareKind::Backup {
                backup_of.entry(l.carer).or_default().push(l.child);
            }
        }
        for v in backup_of.values_mut() {
            v.sort_unstable();
            v.dedup();
        }
        let mut handoffs: Vec<(u32, u32)> = week
            .care
            .iter()
            .chain(native.ordinary.care.iter())
            .filter(|l| matches!(l.kind, CareKind::Household | CareKind::Backup))
            .map(|l| (u32::from(l.start), l.child))
            .collect();
        handoffs.sort_unstable();
        handoffs.dedup();
        let mut homes: Vec<i32> = pop.households.iter().map(|h| h.home).collect();
        homes.sort_unstable();
        homes.dedup();
        let sites = sites_of(&week, &native.ordinary, &homes);
        Ok(Plans {
            pop,
            week,
            native,
            sha256,
            tickzero_sha256,
            file: file.to_string(),
            vouched: false,
            licensed,
            backup_of,
            handoffs,
            homes,
            sites,
            first_hh: Default::default(),
        })
    }

    /// The weekly plan in force for a person at a tick.
    pub fn plan_of(&self, p: usize, tick: i64) -> &Plan {
        if self.native.exception_until(p as u32).is_some_and(|u| tick < u) {
            &self.week.plans[p]
        } else {
            &self.native.ordinary.plans[p]
        }
    }

    /// The schedule (care links) in force for a child at a tick.
    pub fn care_of(&self, p: usize, tick: i64) -> &Schedule {
        if self.native.exception_until(p as u32).is_some_and(|u| tick < u) {
            &self.week
        } else {
            &self.native.ordinary
        }
    }

    /// Where the plans put a person at a tick, and which part of them says so.
    pub fn want(&self, p: usize, tick: i64) -> (Loc, Source) {
        let now = self.native.now(&self.week, p as u32, tick);
        let loc = match now.place {
            Place::Home => Loc::In(self.pop.people[p].home),
            Place::Building(b) => Loc::In(b),
            Place::Mobile => Loc::Road,
        };
        (loc, now.source)
    }

    /// The carer the care links name for a child at a tick, with the link's kind.
    pub fn carer_at(&self, p: usize, tick: i64) -> Option<(usize, CareKind)> {
        let m = self.native.week_minute_at(tick);
        link_at(self.care_of(p, tick), p as u32, m).map(|l| (l.carer as usize, l.kind))
    }
}

/// Where someone is, or where a plan puts them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loc {
    /// inside a building
    In(i32),
    /// out on the road with no building (mobile work)
    Road,
}

impl Loc {
    fn json(self) -> Value {
        match self {
            Loc::In(b) => json!(b),
            Loc::Road => json!("road"),
        }
    }
}

/// Which roads join (components of the whole road graph, closed roads included: an unaware
/// traveler sets off and meets a closure on the way), the nearest node to each building, and a
/// tree over the nodes. An index rebuilt on first use; not state.
pub(crate) struct RoadIx {
    comp: Vec<u32>,
    tree: KdTree,
    b_node: Vec<i32>,
}

impl RoadIx {
    fn new(r: &Run) -> RoadIx {
        let w = &r.snap.sim.world;
        let n = w.node_x.data.len();
        let mut parent: Vec<u32> = (0..n as u32).collect();
        fn find(p: &mut [u32], mut x: u32) -> u32 {
            while p[x as usize] != x {
                p[x as usize] = p[p[x as usize] as usize];
                x = p[x as usize];
            }
            x
        }
        for (&u, &v) in w.e_u.data.iter().zip(&w.e_v.data) {
            let (a, b) = (find(&mut parent, u as u32), find(&mut parent, v as u32));
            if a != b {
                parent[a.max(b) as usize] = a.min(b);
            }
        }
        let comp = (0..n as u32).map(|x| find(&mut parent, x)).collect();
        let tree = KdTree::new(
            w.node_x.data.iter().zip(&w.node_y.data).map(|(&x, &y)| [f64::from(x), f64::from(y)]).collect(),
        );
        RoadIx { comp, tree, b_node: vec![-2; w.n_b as usize] }
    }

    fn node_at(&self, x: f64, y: f64) -> i32 {
        match self.tree.query([x, y], 1, f64::INFINITY).first() {
            Some(&(d, k)) if d.is_finite() => k as i32,
            _ => -1,
        }
    }
}

/// What the stage did in one tick, for its report.
#[derive(Debug, Default)]
pub(crate) struct Tally {
    discharged: u64,
    fell_asleep: u64,
    woke: u64,
    driving: u64,
    riding: u64,
    walking: u64,
    escorted: u64,
    fetching: u64,
    arrived: u64,
    waiting: u64,
    unreachable: u64,
    no_ride: u64,
    cannot_travel: u64,
    handover_wait: u64,
    along: u64,
    for_car: u64,
}

impl Tally {
    pub(crate) fn changes(&self) -> Vec<String> {
        let all = [
            ("discharged", self.discharged),
            ("fell_asleep", self.fell_asleep),
            ("woke", self.woke),
            ("departed_driving", self.driving),
            ("departed_riding_along", self.riding),
            ("departed_walking", self.walking),
            ("children_escorted", self.escorted),
            ("sent_to_fetch_child", self.fetching),
            ("arrived_short_hop", self.arrived),
            ("children_waiting", self.waiting),
            ("unreachable", self.unreachable),
            ("no_ride", self.no_ride),
            ("cannot_travel", self.cannot_travel),
            ("waiting_for_carer", self.handover_wait),
            ("children_along_for_the_ride", self.along),
            ("gone_for_a_car", self.for_car),
        ];
        all.iter().filter(|(_, n)| *n > 0).map(|(k, n)| format!("routine.{k}: {n}")).collect()
    }
}

/// What the outbreak left somewhere that someone now goes for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum For {
    /// on foot, to drive it back
    Car,
    Child,
}

struct Ctx<'a> {
    pl: &'a Plans,
    sp: SchedProfile,
    tick: i64,
    m1: u32,
    walk_base: f64,
    walk_fit: f64,
    /// vehicles a pending traveler has (H.rode of everyone on a routine trip)
    taken: BTreeSet<i32>,
    /// vehicles parked per building, for households
    parked: crate::tick::hash::HashMap<i32, Vec<usize>>,
    /// people whose failed trip was already logged this tick
    logged: BTreeSet<usize>,
    /// children whose plan moves them this tick (they leave with an adult, or wait)
    leaving: BTreeSet<usize>,
    /// riders per vehicle on routine trips (the driver included)
    seats_used: crate::tick::hash::HashMap<i32, usize>,
    /// who was inside each building when the stage began, and who arrived in it since: whoever
    /// is still there (`loc_of`) is present. Supervision is checked over everyone present, of
    /// any household
    in_start: Vec<u32>,
    in_people: Vec<u32>,
    arrived: crate::tick::hash::HashMap<i32, Vec<usize>>,
    /// per building, how many adults and children who need supervision are present now (kept
    /// as people leave and arrive): most leaving adults leave another adult behind, and need
    /// no scan of the building
    adults_in: Vec<i32>,
    kids_in: Vec<i32>,
    /// those who live ordinary days again after the outbreak, and what is open to them
    back: Option<recovery::Back>,
    /// per household, its cars that stand somewhere (parked or left by the road)
    left: crate::tick::hash::HashMap<i32, Vec<usize>>,
    /// a trip for something the outbreak left behind: farther than anyone walks to work
    going_for: Option<For>,
}

impl Ctx<'_> {
    /// Where `p`'s week puts them at a tick, as things are: after the outbreak, home while the
    /// place is shut.
    fn want(&self, p: usize, tick: i64) -> Loc {
        let at = self.pl.want(p, tick).0;
        self.back.as_ref().map_or(at, |b| b.place(p, self.pl.pop.people[p].home, at))
    }

    fn is_adult(&self, p: usize) -> bool {
        self.pl.pop.people[p].age >= ESCORT_MIN_AGE && !supervised(self, p)
    }

    /// `p` leaves building `b` (`delta` -1) or arrives in it (+1).
    fn count(&mut self, p: usize, b: i32, delta: i32) {
        if b < 0 {
            return;
        }
        if self.is_adult(p) {
            self.adults_in[b as usize] += delta;
        } else if supervised(self, p) {
            self.kids_in[b as usize] += delta;
        }
    }

    /// Who was inside `b` when the stage began, or arrived since (some may have left: check
    /// `loc_of`).
    fn inside(&self, b: i32) -> impl Iterator<Item = usize> + '_ {
        let (lo, hi) = (self.in_start[b as usize] as usize, self.in_start[b as usize + 1] as usize);
        self.in_people[lo..hi].iter().map(|&p| p as usize).chain(self.arrived.get(&b).into_iter().flatten().copied())
    }

    /// May `a` take child `k` somewhere? Only their household, or the household or backup
    /// carer the plan names now or a tick ago: staff at a school or centre supervise children
    /// there, and never take them anywhere.
    fn may_take(&self, a: usize, k: usize) -> bool {
        let pl = self.pl;
        pl.pop.people[a].household == pl.pop.people[k].household
            || [self.tick - 1, self.tick].iter().any(|&t| {
                pl.carer_at(k, t)
                    .is_some_and(|(o, kind)| o == a && matches!(kind, CareKind::Household | CareKind::Backup))
            })
    }

    /// The children `a` may be a backup carer for (checked against the plan's tick by
    /// [`Ctx::may_take`]); household carers are of the household.
    fn charges_of(&self, a: usize) -> &[u32] {
        self.pl.charges(a)
    }
}

/// Other people's children in the care of `a`'s household (their plan names one of them) who are
/// here among `people` with `a`, with nobody else there who would look after them.
pub(crate) fn in_care_of(r: &Run, people: &[usize], a: usize) -> Vec<usize> {
    let Some(pl) = r.plans.as_deref() else { return vec![] };
    let s = &r.snap.sim;
    let (h, tick) = (&s.H, s.tick);
    let home_of = |o: usize| h.hh_members[h.hh.data[o] as usize].iter().map(|&q| q as usize);
    let mut kids: Vec<usize> = home_of(a).flat_map(|q| pl.charges(q)).map(|&k| k as usize).collect();
    if kids.is_empty() {
        return kids;
    }
    kids.sort_unstable();
    kids.dedup();
    // (someone whose household was asked to have them minds them as well as the one who was asked)
    let minds = |o: usize, k: usize| {
        o != k
            && h.alive.data[o]
            && !h.dependent.data[o]
            && h.mobile.data[o]
            && h.age.data[o] as u16 >= crate::pop::ADULT_AGE
            && !s.actions.isolated.data[o]
            && home_of(o).any(|q| pl.responsible_for(q, k, tick))
    };
    kids.retain(|&k| {
        h.alive.data[k]
            && people.contains(&k)
            && (h.dependent.data[k] || h.age.data[k] < 13)
            && !s.actions.isolated.data[k]
            && minds(a, k)
            && !people.iter().any(|&o| o != a && minds(o, k))
    });
    // a child who follows someone here goes where they go: with `a` only if they both do
    let leads = |k: usize| {
        let gid = i64::from(h.group.data[k]);
        let gr = s.social.groups.0.iter().find(|x| x.0 == gid)?;
        Some(gr.1.leader as usize).filter(|&l| l != a && l != k && people.contains(&l))
    };
    kids.iter().copied().filter(|&k| leads(k).is_none_or(|l| kids.contains(&l))).collect()
}

/// Whether any child in the care of `a`'s household is inside `b`: if not, [`in_care_of`] finds none there, and nobody
/// has to ask who else is.
pub(crate) fn has_charges_in(r: &Run, a: usize, b: i32) -> bool {
    let Some(pl) = r.plans.as_deref() else { return false };
    let h = &r.snap.sim.H;
    let here = |k: usize| h.alive.data[k] && h.b.data[k] == b && h.mode.data[k] == M_INSIDE;
    h.hh_members[h.hh.data[a] as usize].iter().flat_map(|&q| pl.charges(q as usize)).any(|&k| here(k as usize))
}

/// Where a resident is now, if settled: inside a building, or idle on the road. None while
/// traveling, in a vehicle, or gone.
fn loc_of(r: &Run, p: usize) -> Option<Loc> {
    let h = &r.snap.sim.H;
    let (m, b) = (h.mode.data[p], h.b.data[p]);
    if m == M_INSIDE && b >= 0 {
        Some(Loc::In(b))
    } else if m == M_WALK && b < 0 && !h.moving.data[p] && h.target_b.data[p] < 0 && h.veh.data[p] < 0 {
        Some(Loc::Road)
    } else {
        None
    }
}

/// Routine applies to this resident (not their own decisions, the hospital, or the dead).
fn routine_person(r: &Run, p: usize) -> bool {
    let h = &r.snap.sim.H;
    h.alive.data[p] && recovery::ordinary(&r.snap.sim, p) && !h.patient.data[p]
}

/// Who takes which child where, day in day out, is told while the outbreak is news to them. Once
/// they have come back from it, their return is told (`back_to_school`), not each morning after.
fn worth_telling(r: &Run, p: usize) -> bool {
    !r.snap.sim.H.aware.data[p]
}

fn supervised(c: &Ctx, p: usize) -> bool {
    needs_supervision(&c.sp, c.pl.pop.people[p].age, c.m1)
}

/// The stage. `plans` is None only for a legacy snapshot (the caller refuses a native one).
pub(crate) fn routine_stage(r: &mut Run, pl: Option<&Plans>, g: &mut Generator) -> Result<Tally> {
    let mut t = Tally::default();
    let Some(pl) = pl else {
        r.defer_note("routine_plans_unknown", 1, "a legacy start has no weekly plans");
        return Ok(t);
    };
    let tick = r.snap.sim.tick;
    let mut sp = SchedProfile::default();
    if let Some(v) = r.cfg.get("schedule.supervise_always_below").and_then(Value::as_u64) {
        sp.supervise_always_below = v as u16;
    }
    if let Some(v) = r.cfg.get("schedule.supervise_nights_below").and_then(Value::as_u64) {
        sp.supervise_nights_below = v as u16;
    }
    let mut c = Ctx {
        pl,
        sp,
        tick,
        m1: pl.native.week_minute_at(tick),
        walk_base: r.cfg.f("humans.walk_base_mps")?,
        walk_fit: r.cfg.f("humans.walk_per_fitness")?,
        taken: BTreeSet::new(),
        parked: Default::default(),
        logged: BTreeSet::new(),
        leaving: BTreeSet::new(),
        seats_used: Default::default(),
        in_start: vec![],
        in_people: vec![],
        arrived: Default::default(),
        adults_in: vec![0; r.snap.sim.world.n_b as usize],
        kids_in: vec![0; r.snap.sim.world.n_b as usize],
        back: recovery::Back::of(&r.snap.sim),
        left: Default::default(),
        going_for: None,
    };
    let n = r.snap.sim.H.n as usize;
    {
        let h = &r.snap.sim.H;
        for p in 0..n {
            // (also somebody who is fleeing in it, not only those on their daily round)
            if h.alive.data[p] && h.rode.data[p] >= 0 && h.moving.data[p] {
                c.taken.insert(h.rode.data[p]);
                *c.seats_used.entry(h.rode.data[p]).or_insert(0) += 1;
            }
        }
        // who is inside each building (by person, in id order)
        let nb = r.snap.sim.world.n_b as usize;
        let mut start = vec![0u32; nb + 1];
        for p in 0..n {
            if h.alive.data[p] && h.b.data[p] >= 0 {
                start[h.b.data[p] as usize + 1] += 1;
                c.count(p, h.b.data[p], 1);
            }
        }
        for b in 0..nb {
            start[b + 1] += start[b];
        }
        let mut fill = start.clone();
        let mut people = vec![0u32; start[nb] as usize];
        for p in 0..n {
            if h.alive.data[p] && h.b.data[p] >= 0 {
                let b = h.b.data[p] as usize;
                people[fill[b] as usize] = p as u32;
                fill[b] += 1;
            }
        }
        c.in_start = start;
        c.in_people = people;
        let v = &r.snap.sim.V;
        for k in 0..v.n as usize {
            if v.state.data[k] == V_PARKED && v.b.data[k] >= 0 && v.hh.data[k] >= 0 {
                c.parked.entry(v.b.data[k]).or_default().push(k);
            }
            if v.hh.data[k] >= 0 && matches!(v.state.data[k], V_PARKED | V_ABANDONED) {
                c.left.entry(v.hh.data[k]).or_default().push(k);
            }
        }
    }
    discharge(r, &c, &mut t);
    sleep_and_wake(r, &c, &mut t);
    if r.road_ix.is_none() {
        r.road_ix = Some(RoadIx::new(r));
    }
    // children first: an adult who takes a child goes where the child goes
    let mut kids = vec![];
    let mut adults = vec![];
    for p in 0..n {
        if !routine_person(r, p) || r.snap.sim.actions.tow.data[p] >= 0 {
            continue;
        }
        let Some(here) = loc_of(r, p) else { continue };
        let want = c.want(p, tick);
        if want == here {
            continue;
        }
        if supervised(&c, p) {
            kids.push((p, here, want));
        } else {
            adults.push((p, here, want));
        }
    }
    c.leaving = kids.iter().map(|k| k.0).collect();
    // per household, the farthest trip first: the adult who takes it drops the nearer ones on the way
    {
        let w = &r.snap.sim.world;
        let h = &r.snap.sim.H;
        let far = |&(p, _, want): &(usize, Loc, Loc)| -> i64 {
            match want {
                Loc::In(b) => {
                    let (dx, dy) = (
                        f64::from(w.b.x.data[b as usize] - h.x.data[p]),
                        f64::from(w.b.y.data[b as usize] - h.y.data[p]),
                    );
                    -(dx.hypot(dy) as i64)
                }
                Loc::Road => 0,
            }
        };
        kids.sort_by_key(|k| (pl.pop.people[k.0].household, far(k), k.0));
    }
    // carers collecting a child at a handoff the plan gives, before anyone else moves
    pickups(r, &mut c, g, &mut t)?;
    for (p, here, want) in kids {
        child_trip(r, &mut c, g, p, here, want, &mut t)?;
    }
    // drivers before passengers: someone without a car can ride with a household member who left
    adults.sort_by_key(|&(p, _, _)| (!pl.licensed[p], p));
    for (p, here, want) in adults {
        // an adult who already left this tick (with a child) is no longer settled
        if loc_of(r, p) != Some(here) {
            continue;
        }
        let changed = c.want(p, tick - 1) != want;
        if !r.snap.sim.H.mobile.data[p] {
            t.cannot_travel += 1;
            if changed {
                let ev = Ev::new("routine_cannot_travel").i("a", p as i64).raw("to", want.json().to_string());
                r.log(ev);
            }
            continue;
        }
        if let Loc::In(b) = here {
            if let Some(child) = left_alone(r, &c, p, b, &[]) {
                // they wait for the next carer (or to take the child when the child's plan moves)
                t.handover_wait += 1;
                if changed && worth_telling(r, p) {
                    let ev =
                        Ev::new("waits_for_carer").i("a", p as i64).i("child", child as i64).i("bld", i64::from(b));
                    r.log(ev);
                }
                continue;
            }
        }
        set_off(r, &mut c, g, p, here, want, &[], changed, &mut t)?;
    }
    fetch_cars(r, &mut c, g, &mut t)?;
    bring_home(r, &mut c, g, &mut t)?;
    super::perceive::recount_occupancy(r);
    Ok(t)
}

/// The outbreak left children where it found them: at school, at a sitter's, with whoever took
/// them in. And on any afternoon a pickup can fall through: whoever was to go was on the road, or
/// had a baby asleep at home. Someone of the household whose own days are ordinary again goes for them, by day, on
/// the hour; the way back is a routine trip with a child like any other. They go where the child
/// would be (a school, a centre, a clinic), or to a stranger's house if they could have been told
/// over the phone. Someone alone with little ones takes them along.
fn bring_home(r: &mut Run, c: &mut Ctx, g: &mut Generator, t: &mut Tally) -> Result<()> {
    let m = c.m1 % crate::pop::sched::DAY;
    if !(8..20).contains(&(m / 60)) || f64::from(m % 60) >= r.snap.sim.dt_min {
        return Ok(());
    }
    let phones = super::perceive::phones_ok(r);
    let mut sites: Vec<(u32, i32, usize)> = vec![];
    for k in 0..r.snap.sim.H.n as usize {
        let h = &r.snap.sim.H;
        let theirs = h.age.data[k] < CHILD || h.dependent.data[k];
        if !theirs || !routine_person(r, k) || r.snap.sim.actions.tow.data[k] >= 0 {
            continue;
        }
        let (Some(Loc::In(b)), Loc::In(want)) = (loc_of(r, k), c.want(k, c.tick)) else { continue };
        if b != want && c.pl.is_home(want) && (phones || !c.pl.is_home(b)) {
            sites.push((c.pl.pop.people[k].household, b, k));
        }
    }
    sites.sort_unstable();
    sites.dedup_by_key(|x| x.0);
    for (hh, b, k) in sites {
        let members = &c.pl.pop.households[hh as usize].members;
        let h = &r.snap.sim.H;
        // (somebody is there, or on the way)
        let grown = |q: usize| h.alive.data[q] && c.pl.pop.people[q].age >= ESCORT_MIN_AGE && !supervised(c, q);
        let there = |q: usize| h.b.data[q] == b || (h.b.data[q] < 0 && h.target_b.data[q] == b);
        if members.iter().any(|&q| q as usize != k && grown(q as usize) && there(q as usize)) {
            continue;
        }
        let mut goers: Vec<(usize, Loc)> = members
            .iter()
            .map(|&q| q as usize)
            .filter(|&q| grown(q) && routine_person(r, q) && h.mobile.data[q] && r.snap.sim.actions.tow.data[q] < 0)
            .filter(|&q| c.pl.pop.people[q].age >= 16 && !h.dependent.data[q])
            .filter_map(|q| loc_of(r, q).filter(|&at| at == c.want(q, c.tick)).map(|at| (q, at)))
            .collect();
        goers.sort_by_key(|&(q, _)| (!c.pl.licensed[q], q));
        for (a, at) in goers {
            let Loc::In(ab) = at else { continue };
            let mut along = vec![];
            if left_alone(r, c, a, ab, &along).is_some() {
                let little = c.inside(ab).filter(|&q| supervised(c, q) && loc_of(r, q) == Some(at));
                along = little.filter(|&q| members.contains(&(q as u32))).map(|q| (q, Loc::In(b))).collect();
                if left_alone(r, c, a, ab, &along).is_some() {
                    continue;
                }
            }
            c.going_for = Some(For::Child);
            let off = set_off(r, c, g, a, at, Loc::In(b), &along, false, t);
            c.going_for = None;
            if off? == Trip::Off {
                t.fetching += 1;
                // (from school or a sitter, where today had them: that is any afternoon)
                let hour = (60.0 / r.snap.sim.dt_min) as i64;
                if !(1..=10).any(|h| c.tick >= h * hour && c.want(k, c.tick - h * hour) == Loc::In(b)) {
                    r.log(Ev::new("fetch_child").i("a", a as i64).i("child", k as i64).i("bld", i64::from(b)));
                }
                break;
            }
        }
    }
    Ok(())
}

/// The hours of the day at which someone may think of the car they left somewhere.
const FETCH_HOURS: [u32; 3] = [9, 13, 17];
/// Under this age somebody comes for them.
const CHILD: i16 = 16;
/// How far a grown person walks to be home again, or for a child who isn't.
const HOMEWARD_M: f64 = 20_000.0;
/// How far they walk for it, and for a child, and home on an ordinary day.
pub const FETCH_M: f64 = 8000.0;
/// Farther than this nobody sets out on foot with others by night, once they know what may be out there.
const BY_DAY_M: f64 = 1000.0;
/// This far from home nobody takes the car, once the outbreak is behind them.
const STROLL_M: f64 = 400.0;
/// A car this near the building they are at is one they can get to.
const LEFT_M: f64 = 300.0;
/// A car this near someone at work out on the road is the one they came in.
const PARKED_M: f64 = 2000.0;
/// Litres in the can someone brings to a dry car.
const CAN_L: f32 = 10.0;

/// The flight left cars all over the county. Someone whose days are ordinary again, with nowhere
/// to be for some hours, walks to where the household's car stands; their way home is a routine
/// trip like any other, in the car if it goes ([`left_car`]).
fn fetch_cars(r: &mut Run, c: &mut Ctx, g: &mut Generator, t: &mut Tally) -> Result<()> {
    let m = c.m1 % crate::pop::sched::DAY;
    if c.back.is_none() || !FETCH_HOURS.contains(&(m / 60)) || f64::from(m % 60) >= r.snap.sim.dt_min {
        return Ok(());
    }
    let hours = |h: f64| (h * 60.0 / r.snap.sim.dt_min) as i64;
    let (now, later) = (c.tick, c.tick + hours(4.0));
    // whose car is out where nobody of theirs is: the nearest of them
    let mut plans: Vec<(usize, Loc, usize, i32)> = vec![];
    {
        let s = &r.snap.sim;
        let (h, v) = (&s.H, &s.V);
        let mut hhs: Vec<i32> = c.left.keys().copied().collect();
        hhs.sort_unstable();
        for hh in hhs {
            let members = &c.pl.pop.households[hh as usize].members;
            let out = c.left[&hh].iter().copied().filter(|&k| {
                let b = v.b.data[k];
                !c.taken.contains(&(k as i32))
                    && !s.V.occ.0.iter().any(|(o, _)| *o == k as i64)
                    && !(v.state.data[k] == V_PARKED && members.iter().any(|&q| h.b.data[q as usize] == b))
                    && !members.iter().any(|&q| loc_of(r, q as usize) == Some(Loc::Road) && close_by(s, q as usize, k))
            });
            let out: Vec<usize> = out.collect();
            if out.is_empty() {
                continue;
            }
            let goer = members.iter().map(|&q| q as usize).find_map(|p| {
                let here = loc_of(r, p)?;
                // (from the house they live at: at work, a car that stands at home isn't missing)
                let home = Loc::In(c.pl.pop.people[p].home);
                let house = c.back.as_ref().map_or(home, |b| b.place(p, c.pl.pop.people[p].home, home));
                let free = c.pl.licensed[p]
                    && here == house
                    && routine_person(r, p)
                    && h.aware.data[p]
                    && h.mobile.data[p]
                    && !h.asleep.data[p]
                    && [now, later].iter().all(|&at| c.want(p, at) == here);
                let Loc::In(b) = here else { return None };
                (free && left_alone(r, c, p, b, &[]).is_none()).then_some((p, here))
            });
            let Some((p, here)) = goer else { continue };
            let far = |k: usize| (v.x.data[k] - h.x.data[p]).hypot(v.y.data[k] - h.y.data[p]);
            let k = out.into_iter().min_by(|&a, &b| far(a).total_cmp(&far(b)).then(a.cmp(&b))).unwrap();
            if f64::from(far(k)) <= FETCH_M {
                plans.push((p, here, k, v.b.data[k]));
            }
        }
    }
    for (p, here, k, b) in plans {
        // not everyone gets round to it at once
        if g.random() >= 0.3 {
            continue;
        }
        let b = if b >= 0 { b } else { building_by(r, k) };
        let s = &r.snap.sim;
        let far = f64::from((s.V.x.data[k] - s.H.x.data[p]).hypot(s.V.y.data[k] - s.H.y.data[p]));
        // (or its building is next door: that hop is made on foot both ways, car or no car)
        let next_door = b >= 0 && reach(r, c, p, here, Loc::In(b)).is_ok_and(|x| x.0 < HOP_M);
        if let (Loc::In(home), true) = (here, far < HOP_M || next_door) {
            // around the corner: nothing to tell
            if r.snap.sim.V.fuel.data[k] >= MIN_FUEL || super::traffic::pumps(&r.snap.sim) {
                bring_round(r, k, home);
            }
            continue;
        }
        if b < 0 || r.snap.sim.b_breached.data[b as usize] || here == Loc::In(b) {
            continue;
        }
        c.going_for = Some(For::Car);
        let off = set_off(r, c, g, p, here, Loc::In(b), &[], false, t);
        c.going_for = None;
        if off? == Trip::Off {
            t.for_car += 1;
            r.log(Ev::new("fetches_car").i("a", p as i64).i("v", k as i64).i("bld", i64::from(b)));
        }
    }
    Ok(())
}

/// Car `k` stands where it was parked for `p`'s work out on the road: by the nearest building,
/// which out in the country is some way off.
fn close_by(s: &crate::state::Sim, p: usize, k: usize) -> bool {
    f64::from((s.V.x.data[k] - s.H.x.data[p]).hypot(s.V.y.data[k] - s.H.y.data[p])) <= PARKED_M
}

/// The building by which a car was left at the side of the road, or -1.
fn building_by(r: &Run, k: usize) -> i32 {
    let (wb, v) = (&r.snap.sim.world.b, &r.snap.sim.V);
    let far = |b: usize| f64::from(wb.x.data[b] - v.x.data[k]).hypot(f64::from(wb.y.data[b] - v.y.data[k]));
    let near = (0..wb.x.data.len()).map(|b| (far(b), b)).min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    near.filter(|x| x.0 <= LEFT_M).map_or(-1, |x| x.1 as i32)
}

/// A car of `a`'s household that was left at or by building `b` in the outbreak: they get to it,
/// with a can of fuel if it is dry and there is a pump that works, and it is parked at `b`.
fn left_car(r: &mut Run, c: &Ctx, a: usize, b: i32, need: usize) -> Option<usize> {
    let hh = c.pl.pop.people[a].household as i32;
    if !r.snap.sim.H.aware.data[a] {
        return None;
    }
    let s = &r.snap.sim;
    let (x, y) = (s.world.b.x.data[b as usize], s.world.b.y.data[b as usize]);
    let pumps = super::traffic::pumps(s);
    let k = c.left.get(&hh)?.iter().copied().find(|&k| {
        let v = &s.V;
        let at = match v.state.data[k] {
            V_PARKED => v.b.data[k] == b,
            _ => f64::from(v.x.data[k] - x).hypot(f64::from(v.y.data[k] - y)) <= LEFT_M,
        };
        at && !c.taken.contains(&(k as i32))
            && !v.occ.0.iter().any(|(o, _)| *o == k as i64)
            && (v.fuel.data[k] >= MIN_FUEL || pumps)
            && seats(v.kind.data[k]) >= need
    })?;
    bring_round(r, k, b);
    Some(k)
}

/// A car left at or near `b` is got going and stands there (someone checked there is fuel).
fn bring_round(r: &mut Run, k: usize, b: i32) {
    if r.snap.sim.V.fuel.data[k] < MIN_FUEL {
        r.snap.sim.V.fuel.data[k] = CAN_L;
    }
    if r.snap.sim.V.b.data[k] != b {
        super::traffic::park_left(r, k, b);
    }
}

/// Would `a` leaving `b` now, with `party` (who leave with them), leave a child who needs
/// supervision there, of any household (theirs, one in their care, one waiting to be fetched),
/// with no adult? Any other adult present who stays is enough; one who leaves later in the
/// stage asks the same question then.
fn left_alone(r: &Run, c: &Ctx, a: usize, b: i32, party: &[(usize, Loc)]) -> Option<usize> {
    // everyone in the party leaves, those along for the ride and back included
    let goes = |o: usize| o == a || party.iter().any(|&(k, _)| k == o);
    let leaving_adults = std::iter::once(a).chain(party.iter().map(|x| x.0).filter(|&k| k != a));
    let (mut ad, mut ki) = (0, 0);
    for k in leaving_adults {
        if c.is_adult(k) {
            ad += 1;
        } else if supervised(c, k) {
            ki += 1;
        }
    }
    if c.kids_in[b as usize] <= ki {
        return None;
    }
    if c.pl.is_home(b) {
        // at a home, a child who stays and is looked after now keeps one of their own adults who
        // stays (a neighbour's child nobody here looks after is not this adult's to wait for)
        let here = |o: usize| r.snap.sim.H.alive.data[o] && loc_of(r, o) == Some(Loc::In(b)) && !goes(o);
        return c.inside(b).find(|&k| {
            here(k) && supervised(c, k) && !looked_after(r, c, k, b, &goes) && looked_after(r, c, k, b, &|_| false)
        });
    }
    if c.adults_in[b as usize] > ad {
        return None;
    }
    // no adult stays and a child does: which one (counts kept as people leave and arrive)
    let here = |o: usize| r.snap.sim.H.alive.data[o] && loc_of(r, o) == Some(Loc::In(b)) && !goes(o);
    debug_assert!(!c.inside(b).any(|o| here(o) && adult_at(r, c, o, b)), "adult count out of step");
    c.inside(b).find(|&o| here(o) && supervised(c, o))
}

/// At home, is child `k` with an adult who may look after them (their household, or a carer
/// their plan names) and who is not among those leaving?
fn looked_after(r: &Run, c: &Ctx, k: usize, b: i32, goes: &dyn Fn(usize) -> bool) -> bool {
    c.inside(b).any(|o| !goes(o) && o != k && adult_at(r, c, o, b) && c.pl.responsible_for(o, k, c.tick))
}

fn discharge(r: &mut Run, c: &Ctx, t: &mut Tally) {
    for s in &c.pl.native.stays {
        if s.discharged > c.tick {
            continue;
        }
        let p = s.person as usize;
        let h = &mut r.snap.sim.H;
        if !(h.alive.data[p] && h.patient.data[p] && h.mode.data[p] == M_INSIDE && h.b.data[p] == s.building) {
            continue;
        }
        if h.infected.data[p] {
            continue;
        }
        h.patient.data[p] = false;
        h.mobile.data[p] = true;
        h.asleep.data[p] = false;
        t.discharged += 1;
        r.log(Ev::new("discharged").i("a", p as i64).i("bld", i64::from(s.building)));
    }
}

/// The minutes of the day at which `sleeps_at_home` can change its answer: children's night
/// (07:00, 20:00), adults' (06:00, after 22:30), a night-shift worker's day sleep (08:00, 15:00).
const SLEEP_EDGES: [u32; 6] = [360, 420, 480, 900, 1200, 1351];

fn sleep_and_wake(r: &mut Run, c: &Ctx, t: &mut Tally) {
    let (m0, m1) = (c.pl.native.week_minute_at(c.tick - 1), c.m1);
    // nobody's night begins or ends unless a sleep edge passed, or a plan in force changed (an
    // exception ending now): skip the scan otherwise (the answer is the same)
    let day = crate::pop::sched::DAY;
    let passed = |e: u32| {
        let (a, b) = (m0 % day, m1 % day);
        if a <= b {
            a < e && e <= b
        } else {
            e > a || e <= b
        }
    };
    let edge = SLEEP_EDGES.iter().any(|&e| passed(e)) || m1 / day != m0 / day;
    if !edge && !c.pl.native.until.iter().any(|&(_, u)| u == c.tick) {
        return;
    }
    let n = r.snap.sim.H.n as usize;
    for p in 0..n {
        if !routine_person(r, p) {
            continue;
        }
        let age = c.pl.pop.people[p].age;
        let s0 = sleeps_at_home(age, c.pl.plan_of(p, c.tick - 1), m0);
        let s1 = sleeps_at_home(age, c.pl.plan_of(p, c.tick), m1);
        let h = &mut r.snap.sim.H;
        if !s0 && s1 && !h.asleep.data[p] && h.mode.data[p] == M_INSIDE && h.b.data[p] == h.home.data[p] {
            h.asleep.data[p] = true;
            t.fell_asleep += 1;
        } else if s0 && !s1 && h.asleep.data[p] {
            h.asleep.data[p] = false;
            t.woke += 1;
        }
    }
}

/// A supervised child whose plan has moved on: with whom, and with whom else, do they leave?
fn child_trip(
    r: &mut Run,
    c: &mut Ctx,
    g: &mut Generator,
    p: usize,
    here: Loc,
    want: Loc,
    t: &mut Tally,
) -> Result<()> {
    let Loc::In(b) = here else { return Ok(()) };
    // already taken along by an adult earlier in this stage
    if loc_of(r, p) != Some(here) || r.snap.sim.actions.tow.data[p] >= 0 {
        return Ok(());
    }
    let changed = c.want(p, c.tick - 1) != want;
    let pl = c.pl;
    if let Err(why) = reach(r, c, p, here, want) {
        log_unreachable(r, c, p, here, want, why, changed, t);
        return Ok(());
    }
    let carer_role = |x: Option<(usize, CareKind)>| {
        x.filter(|(_, k)| matches!(k, CareKind::Household | CareKind::Backup)).map(|(a, _)| a)
    };
    let before = carer_role(pl.carer_at(p, c.tick - 1));
    let now = carer_role(pl.carer_at(p, c.tick));
    let hh = pl.pop.people[p].household as usize;
    let mut cands: Vec<usize> = before.into_iter().chain(now).collect();
    cands.extend(pl.pop.households[hh].members.iter().map(|&m| m as usize));
    let escort = cands.into_iter().find(|&a| {
        a != p
            && pl.pop.people[a].age >= ESCORT_MIN_AGE
            && !supervised(c, a)
            && routine_person(r, a)
            && r.snap.sim.H.mobile.data[a]
            && r.snap.sim.actions.tow.data[a] < 0
            && loc_of(r, a) == Some(here)
    });
    let Some(a) = escort else {
        // nobody here may take them: they wait (a carer the plan sends comes on their own
        // account, in `pickups`)
        t.waiting += 1;
        if changed && worth_telling(r, p) {
            r.log(
                Ev::new("child_waiting")
                    .i("a", p as i64)
                    .i("bld", i64::from(b))
                    .raw("for", want.json().to_string())
                    .i("carer", now.map_or(-1, |a| a as i64)),
            );
        }
        return Ok(());
    };
    // the whole party is settled before anyone moves: the children who go with the adult (to
    // their own places), those who come along and back, and whether anyone would be left alone
    let mut walk_only = false;
    let party = loop {
        let Some(party) = party_of(r, c, a, p, b, want, walk_only) else {
            t.waiting += 1;
            if changed && worth_telling(r, p) {
                let why = if walk_only {
                    "a sibling's place is too far to walk and they cannot stay alone"
                } else {
                    "another child would be left alone"
                };
                let ev = Ev::new("child_waiting").i("a", p as i64).i("bld", i64::from(b));
                r.log(ev.raw("for", want.json().to_string()).i("with", a as i64).s("why", why));
            }
            return Ok(());
        };
        // any other child here (another household's, waiting for their own carer) keeps them
        if let Some(k) = left_alone(r, c, a, b, &party) {
            t.waiting += 1;
            if changed && worth_telling(r, p) {
                let ev = Ev::new("child_waiting").i("a", p as i64).i("bld", i64::from(b));
                r.log(ev.raw("for", want.json().to_string()).i("with", a as i64).i("stays_for", k as i64));
            }
            return Ok(());
        }
        match set_off(r, c, g, a, here, want, &party, changed, t)? {
            Trip::Off => break party,
            // on foot, without the siblings whose own places are too far (they stay, supervised)
            Trip::MemberTooFar if !walk_only => walk_only = true,
            // even so, the child's own walk (from where they stand) is too far: a visible no-ride
            Trip::MemberTooFar => {
                t.waiting += 1;
                t.no_ride += 1;
                if changed && c.logged.insert(a) && recovery::first_no_ride(&mut r.snap.sim, a) {
                    let ev = Ev::new("routine_no_ride").i("a", a as i64).raw("to", want.json().to_string());
                    r.log(ev.i("with", p as i64).s("why", "too_far_to_walk"));
                }
                return Ok(());
            }
            // the adult cannot make this trip with them: everyone stays together
            Trip::Stays => {
                t.waiting += 1;
                return Ok(());
            }
        }
    };
    for &(k, target) in &party {
        if target == here {
            t.along += 1;
            if worth_telling(r, k) {
                r.log(Ev::new("comes_along").i("a", k as i64).i("by", a as i64).i("back_to", i64::from(b)));
            }
        } else {
            t.escorted += 1;
            if worth_telling(r, k) {
                r.log(Ev::new("escort").i("a", k as i64).i("by", a as i64).raw("to", target.json().to_string()));
            }
        }
    }
    Ok(())
}

/// The children who leave `b` with `a` when `a` takes `p` to `want`: (child, where they go).
/// Each child of `a`'s household who needs supervision and is at `b` either goes to their own
/// new place (routine applies to them, their plan moves them now and they can get there), or
/// stays: with another adult who is there, or else along for the ride and back when `a` will
/// return. None when a child would be left without an adult (a child routines do not move,
/// aware or a patient, or `a` not coming back). With `walk_only`, a child whose own new place is
/// farther than [`WALK_MAX_M`] from `b` does not go on there: they stay as above.
#[allow(clippy::too_many_arguments)]
fn party_of(r: &mut Run, c: &Ctx, a: usize, p: usize, b: i32, want: Loc, walk_only: bool) -> Option<Vec<(usize, Loc)>> {
    let pl = c.pl;
    let here = Loc::In(b);
    // another adult stays with whoever stays: any adult (staff) at a school or centre; at a
    // home, one of the child's own adults or a carer their plan names
    let at_home = pl.is_home(b);
    let anyone = c.adults_in[b as usize] > i32::from(c.is_adult(a));
    let covered = |r: &Run, k: usize| if at_home { looked_after(r, c, k, b, &|o| o == a) } else { anyone };
    let a_returns = c.want(a, c.tick) == here;
    // the children here `a` may take places: their household's, the primary child's (whose
    // household or backup carer `a` is), and those in their care; never a child they only
    // supervise here (a teacher's class, a centre's children)
    let (ha, hp) = (pl.pop.people[a].household as usize, pl.pop.people[p].household as usize);
    let mut cand: Vec<usize> = pl.pop.households[ha].members.iter().map(|&m| m as usize).collect();
    if hp != ha {
        cand.extend(pl.pop.households[hp].members.iter().map(|&m| m as usize));
    }
    cand.extend(c.charges_of(a).iter().map(|&k| k as usize));
    cand.sort_unstable();
    cand.dedup();
    let mut kids: Vec<usize> = cand
        .into_iter()
        .filter(|&k| {
            k != a
                && r.snap.sim.H.alive.data[k]
                && loc_of(r, k) == Some(here)
                && supervised(c, k)
                && r.snap.sim.actions.tow.data[k] < 0
                && (pl.pop.people[k].household as usize == hp || c.may_take(a, k))
        })
        .collect();
    if !kids.contains(&p) {
        kids.insert(0, p);
    }
    let mut party = vec![(p, want)];
    for k in kids.into_iter().filter(|&k| k != p) {
        let eligible = routine_person(r, k);
        if eligible && c.leaving.contains(&k) {
            let w = c.want(k, c.tick);
            if let Ok((dk, _, _)) = reach(r, c, k, here, w) {
                if !(walk_only && dk > WALK_MAX_M) {
                    party.push((k, w));
                    continue;
                }
            }
        }
        // stays here
        if covered(r, k) {
            continue;
        }
        if eligible && a_returns {
            party.push((k, here));
        } else {
            return None;
        }
    }
    Some(party)
}

/// `o` is an adult (not a child in care themselves) inside `b`.
fn adult_at(r: &Run, c: &Ctx, o: usize, b: i32) -> bool {
    r.snap.sim.H.alive.data[o]
        && c.pl.pop.people[o].age >= ESCORT_MIN_AGE
        && !supervised(c, o)
        && loc_of(r, o) == Some(Loc::In(b))
}

/// Pickups, decided by the carer from what they know: their plan makes them a child's
/// household or backup carer from this tick, as the child's plan moves the child on from a
/// pickup site (where it put the child until now: a school, a centre, a backup's home). The
/// carer sets off for that site if they can (settled, mobile, not already there, leaving no
/// child alone where they are). The one thing the carer can see is a child in the building
/// where they both are: that child is not collected from anywhere. After an outbreak they also
/// know whether the child has gone back to their days at all. Otherwise, where the child
/// really is, whether they know of the outbreak, whether anyone is with them: none of it is
/// the carer's to know, and none of it is read. Finding a child who is not at the site is for
/// movement.
fn pickups(r: &mut Run, c: &mut Ctx, g: &mut Generator, t: &mut Tally) -> Result<()> {
    let pl = c.pl;
    let tick = c.tick;
    // (carer, site, child), in carer then child order
    let mut due: Vec<(usize, i32, usize)> = vec![];
    // the children whose carer may change now: a household or backup link begins in
    // (minute at t-1, minute at t], or their start-week exception ends
    let (m0, m1) = (pl.native.week_minute_at(tick - 1), c.m1);
    let starting = |lo: u32, hi: u32| {
        let a = pl.handoffs.partition_point(|x| x.0 <= lo);
        let b = pl.handoffs.partition_point(|x| x.0 <= hi);
        pl.handoffs[a..b].iter().map(|x| x.1 as usize)
    };
    let mut cand: Vec<usize> = if m1 >= m0 {
        starting(m0, m1).collect()
    } else {
        starting(m0, u32::MAX).chain(pl.handoffs.iter().take_while(|x| x.0 <= m1).map(|x| x.1 as usize)).collect()
    };
    cand.extend(pl.native.until.iter().filter(|x| x.1 == tick).map(|x| x.0 as usize));
    cand.sort_unstable();
    cand.dedup();
    for k in cand {
        if !supervised(c, k) {
            continue;
        }
        let Some((a, CareKind::Household | CareKind::Backup)) = pl.carer_at(k, tick) else { continue };
        if pl.carer_at(k, tick - 1).is_some_and(|(o, _)| o == a) {
            continue;
        }
        let (Loc::In(site), w) = (c.want(k, tick - 1), c.want(k, tick)) else { continue };
        if w == Loc::In(site) {
            continue;
        }
        // after an outbreak nobody waits at the gate for a child who died, is missing or hasn't
        // gone back yet: whoever has lived through it knows who went off this morning
        if r.snap.sim.H.aware.data[a] && !(r.snap.sim.H.alive.data[k] && routine_person(r, k)) {
            continue;
        }
        // a child the carer can see, in the building where they both are, is not collected
        // from anywhere: what they do next is for the child's side (escorts present)
        if matches!(loc_of(r, a), Some(Loc::In(_))) && loc_of(r, k) == loc_of(r, a) {
            continue;
        }
        due.push((a, site, k));
    }
    due.sort_unstable();
    let mut i = 0;
    while i < due.len() {
        let (a, site, _) = due[i];
        let mut j = i;
        while j < due.len() && due[j].0 == a {
            j += 1;
        }
        // one trip: to the site of their first child (by id) there; the others wait for them
        let kids: Vec<usize> = due[i..j].iter().filter(|x| x.1 == site).map(|x| x.2).collect();
        i = j;
        let h = &r.snap.sim.H;
        if !(routine_person(r, a)
            && h.mobile.data[a]
            && r.snap.sim.actions.tow.data[a] < 0
            && pl.pop.people[a].age >= ESCORT_MIN_AGE)
        {
            continue;
        }
        let Some(ah) = loc_of(r, a) else { continue };
        if ah == Loc::In(site) {
            continue;
        }
        if let Loc::In(ab) = ah {
            if let Some(child) = left_alone(r, c, a, ab, &[]) {
                t.handover_wait += 1;
                if worth_telling(r, a) {
                    r.log(Ev::new("waits_for_carer").i("a", a as i64).i("child", child as i64).i("bld", i64::from(ab)));
                }
                continue;
            }
        }
        if set_off(r, c, g, a, ah, Loc::In(site), &[], true, t)? == Trip::Off {
            for k in kids {
                t.fetching += 1;
                if worth_telling(r, a) {
                    r.log(Ev::new("fetch_child").i("a", a as i64).i("child", k as i64).i("bld", i64::from(site)));
                }
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn log_unreachable(r: &mut Run, c: &mut Ctx, p: usize, here: Loc, want: Loc, why: &str, changed: bool, t: &mut Tally) {
    t.unreachable += 1;
    if changed && c.logged.insert(p) {
        let ev = Ev::new("routine_unreachable")
            .i("a", p as i64)
            .raw("from", here.json().to_string())
            .raw("to", want.json().to_string())
            .s("why", why);
        r.log(ev);
    }
}

/// `k` travels with `a` (towed, in `a`'s vehicle or on foot beside them) from `b` to `target`.
fn ride_along(r: &mut Run, k: usize, a: usize, b: i32, target: i32, x1: f32, y1: f32) {
    let s = &mut r.snap.sim;
    let h = &mut s.H;
    h.b.data[k] = -1;
    h.mode.data[k] = M_WALK;
    h.floor.data[k] = 0;
    h.moving.data[k] = true;
    h.asleep.data[k] = false;
    h.target_b.data[k] = target;
    h.dest_x.data[k] = x1;
    h.dest_y.data[k] = y1;
    h.speed.data[k] = h.speed.data[a];
    h.rode.data[k] = h.rode.data[a];
    s.actions.commute.data[k] = true;
    s.actions.tow.data[k] = a as i32;
    s.H.path.0.retain(|(q, _)| *q != k as i64);
    r.departed_from.insert(k, b);
}

fn want_target(w: Loc) -> i32 {
    match w {
        Loc::In(b) => b,
        Loc::Road => -1,
    }
}

/// `Sim.move_inside(p, b, 0)`: in, on the ground floor, a few metres from the centre.
fn move_inside(r: &mut Run, g: &mut Generator, p: usize, b: i32) -> Result<()> {
    let w = &r.snap.sim.world;
    let (bx, by) = (f64::from(w.b.x.data[b as usize]), f64::from(w.b.y.data[b as usize]));
    let (dx, dy) = (g.uniform(-6.0, 6.0)?, g.uniform(-6.0, 6.0)?);
    let h = &mut r.snap.sim.H;
    h.b.data[p] = b;
    h.mode.data[p] = M_INSIDE;
    h.floor.data[p] = 0;
    h.moving.data[p] = false;
    h.boat.data[p] = false;
    h.target_b.data[p] = -1;
    h.asleep.data[p] = false;
    h.x.data[p] = (bx + dx) as f32;
    h.y.data[p] = (by + dy) as f32;
    r.snap.sim.H.path.0.retain(|(k, _)| *k != p as i64);
    Ok(())
}

/// Can `p` get from `here` to `want` by road, and where exactly is that? (distance, x, y), or
/// why not ("water": an island at one end only; "no_road": the road networks do not join).
fn reach(r: &mut Run, c: &Ctx, p: usize, here: Loc, want: Loc) -> std::result::Result<(f64, f64, f64), &'static str> {
    let (x0, y0) = (f64::from(r.snap.sim.H.x.data[p]), f64::from(r.snap.sim.H.y.data[p]));
    let w = &r.snap.sim.world;
    let island = |l: Loc| matches!(l, Loc::In(b) if w.b.island.data[b as usize]);
    let ix = r.road_ix.as_mut().expect("road index built");
    let node_of_b = |ix: &mut RoadIx, b: i32| -> i32 {
        if ix.b_node[b as usize] == -2 {
            ix.b_node[b as usize] = ix.node_at(f64::from(w.b.x.data[b as usize]), f64::from(w.b.y.data[b as usize]));
        }
        ix.b_node[b as usize]
    };
    let n0 = match here {
        Loc::In(b) => node_of_b(ix, b),
        Loc::Road => ix.node_at(x0, y0),
    };
    let home = c.pl.pop.people[p].home;
    let (n1, x1, y1) = match want {
        Loc::In(b) => (node_of_b(ix, b), f64::from(w.b.x.data[b as usize]), f64::from(w.b.y.data[b as usize])),
        Loc::Road => {
            let k = node_of_b(ix, home);
            if k < 0 {
                (-1, x0, y0)
            } else {
                (k, f64::from(w.node_x.data[k as usize]), f64::from(w.node_y.data[k as usize]))
            }
        }
    };
    if island(here) != island(want) {
        return Err("water");
    }
    if !(n0 >= 0 && n1 >= 0 && ix.comp[n0 as usize] == ix.comp[n1 as usize]) {
        return Err("no_road");
    }
    Ok(((x1 - x0).hypot(y1 - y0), x1, y1))
}

/// Seats in a vehicle of this kind, the driver's included (Python's `traffic.SEATS`).
pub fn seats(kind: i8) -> usize {
    match kind {
        0 => 5,
        1 => 3,
        _ => 2,
    }
}

/// Fuel (litres) a vehicle needs before anyone sets off in it (as Python's traffic takes a car).
pub const MIN_FUEL: f32 = 2.0;

/// Set off from `here` for `want`, with `party`: children who travel with `a`, each to their
/// own place (reachable: checked by the caller; `here` for those who come along and back).
/// Everyone goes, or nobody: a car needs a seat for each of them and fuel; on foot, everyone
/// must be able to walk and every member's own walk be short enough.
#[allow(clippy::too_many_arguments)]
fn set_off(
    r: &mut Run,
    c: &mut Ctx,
    g: &mut Generator,
    a: usize,
    here: Loc,
    want: Loc,
    party: &[(usize, Loc)],
    changed: bool,
    t: &mut Tally,
) -> Result<Trip> {
    let (d, x1, y1) = match reach(r, c, a, here, want) {
        Ok(x) => x,
        Err(why) => {
            log_unreachable(r, c, a, here, want, why, changed, t);
            return Ok(Trip::Stays);
        }
    };
    let others: Vec<(usize, Loc)> = party.iter().copied().filter(|&(k, _)| k != a).collect();
    let walkers = std::iter::once(a).chain(others.iter().map(|x| x.0)).all(|k| r.snap.sim.H.mobile.data[k]);
    // a short hop on the same side of the water, on foot: everyone going there arrives at once
    // (anyone who cannot walk goes by car, with the seat and fuel checks below, or not at all)
    // each walker's own distance, from where they stand
    let hop = d < HOP_M
        && walkers
        && others.iter().all(|&(_, w)| w == want)
        && others.iter().all(|&(k, _)| reach(r, c, k, here, want).is_ok_and(|x| x.0 < HOP_M));
    if hop {
        match want {
            Loc::In(b) => {
                move_inside(r, g, a, b)?;
                for &(k, _) in &others {
                    move_inside(r, g, k, b)?;
                }
                c.arrived.entry(b).or_default().extend(std::iter::once(a).chain(others.iter().map(|x| x.0)));
                for k in std::iter::once(a).chain(others.iter().map(|x| x.0)) {
                    if let Loc::In(b0) = here {
                        c.count(k, b0, -1);
                    }
                    c.count(k, b, 1);
                }
            }
            Loc::Road => {
                if let Loc::In(b0) = here {
                    c.count(a, b0, -1);
                }
                let h = &mut r.snap.sim.H;
                h.b.data[a] = -1;
                h.mode.data[a] = M_WALK;
                h.floor.data[a] = 0;
                h.asleep.data[a] = false;
                // settled here: the last trip's target would read as one still under way, and
                // nobody would ever fetch them in off the road
                h.moving.data[a] = false;
                h.target_b.data[a] = -1;
                h.x.data[a] = x1 as f32;
                h.y.data[a] = y1 as f32;
            }
        }
        t.arrived += 1 + others.len() as u64;
        return Ok(Trip::Off);
    }
    // on foot, every member walks from where they stand to their own place (or with the adult,
    // and back): the longest of those walks decides
    let mut far = d;
    for &(k, w) in &others {
        let to = if w == here { want } else { w };
        // reachable: checked by the caller
        far = far.max(reach(r, c, k, here, to).map_or(f64::INFINITY, |x| x.0));
    }
    // home from wherever the outbreak left them is worth a longer walk than work is
    let homeward = want == Loc::In(c.pl.pop.people[a].home);
    let farthest = match (c.going_for, homeward) {
        (_, true) if r.snap.sim.H.aware.data[a] => HOMEWARD_M,
        // (there and back in a day)
        (Some(For::Child), _) if c.back.is_some() && c.m1 % crate::pop::sched::DAY < 14 * 60 => HOMEWARD_M,
        // (without a car on an ordinary day: a long walk home, but nobody spends the night at work)
        (Some(_), _) | (_, true) => FETCH_M,
        _ => WALK_MAX_M,
    };
    let need = 1 + others.len();
    let hh = c.pl.pop.people[a].household as i32;
    let v = &r.snap.sim.V;
    // a household vehicle parked here, with no driver yet, fuel, and a seat for everyone
    let car = match here {
        Loc::In(b) if c.pl.licensed[a] => c.parked.get(&b).and_then(|vs| {
            vs.iter().copied().find(|&k| {
                v.hh.data[k] == hh
                    && !c.taken.contains(&(k as i32))
                    && v.fuel.data[k] >= MIN_FUEL
                    && seats(v.kind.data[k]) >= need
            })
        }),
        _ => None,
    };
    // (a few hundred metres from home are walked: driven, the car is left there when the way back
    // is on foot, with more children than it seats)
    let near_home = here == Loc::In(c.pl.pop.people[a].home) && want != Loc::Road && walkers && far <= STROLL_M;
    let car = match here {
        _ if c.going_for == Some(For::Car) || near_home && r.snap.sim.H.aware.data[a] => None,
        Loc::In(b) if car.is_none() && c.pl.licensed[a] => left_car(r, c, a, b, need),
        // done with work out on the road: home in the car they came in, parked close by
        Loc::Road if c.pl.licensed[a] => {
            let (s, tank) = (&r.snap.sim, |k: usize| r.snap.sim.V.fuel.data[k] >= MIN_FUEL);
            c.left.get(&hh).into_iter().flatten().copied().find(|&k| {
                let near = close_by(s, a, k) && s.V.state.data[k] == V_PARKED;
                near && tank(k) && !c.taken.contains(&(k as i32)) && seats(s.V.kind.data[k]) >= need
            })
        }
        _ => car,
    };
    let v = &r.snap.sim.V;
    // else, alone, a seat with a household member driving off from here now
    let lift = match (car, here) {
        (None, Loc::In(b)) if others.is_empty() && want != Loc::Road && c.going_for.is_none() => {
            let h = &r.snap.sim.H;
            c.pl.pop.households[hh as usize].members.iter().map(|&m| m as usize).find(|&m| {
                let rv = h.rode.data[m];
                m != a
                    && r.departed_from.get(&m) == Some(&b)
                    && h.moving.data[m]
                    && r.snap.sim.actions.commute.data[m]
                    && r.snap.sim.actions.tow.data[m] < 0
                    && rv >= 0
                    && c.seats_used.get(&rv).copied().unwrap_or(0) < seats(v.kind.data[rv as usize])
            })
        }
        _ => None,
    };
    if car.is_none() && lift.is_none() && !(walkers && far <= farthest) {
        if walkers && d <= farthest {
            // the escort's own trip is walkable; a child going on to a farther place is not
            return Ok(Trip::MemberTooFar);
        }
        t.no_ride += 1;
        // (once, for someone who can't get about since the outbreak)
        if changed && c.logged.insert(a) && recovery::first_no_ride(&mut r.snap.sim, a) {
            let why = if walkers { "too_far_to_walk" } else { "cannot_walk" };
            r.log(
                Ev::new("routine_no_ride").i("a", a as i64).raw("to", want.json().to_string()).f("m", d).s("why", why),
            );
        }
        return Ok(Trip::Stays);
    }
    // whoever would walk far with children after an outbreak waits for the morning
    let hour = c.m1 % crate::pop::sched::DAY / 60;
    if car.is_none() && lift.is_none() && !others.is_empty() && far > BY_DAY_M && !(5..19).contains(&hour) {
        if let (Loc::In(_), true) = (here, r.snap.sim.H.aware.data[a]) {
            return Ok(Trip::Stays);
        }
    }
    let (speed, vehicle) = match (car, lift) {
        (Some(k), _) => {
            c.taken.insert(k as i32);
            t.driving += 1;
            (CAR_MPS, k as i32)
        }
        (None, Some(m)) => {
            t.riding += 1;
            (CAR_MPS, r.snap.sim.H.rode.data[m])
        }
        (None, None) => {
            t.walking += 1;
            // the party walks at the pace of its slowest member
            let pace = |k: usize| c.walk_base + c.walk_fit * f64::from(r.snap.sim.H.fitness.data[k]);
            let slow = std::iter::once(a).chain(others.iter().map(|x| x.0)).map(pace).fold(f64::INFINITY, f64::min);
            (slow as f32, -1)
        }
    };
    if vehicle >= 0 {
        *c.seats_used.entry(vehicle).or_insert(0) += need;
    }
    let s = &mut r.snap.sim;
    let h = &mut s.H;
    h.b.data[a] = -1;
    h.mode.data[a] = M_WALK;
    h.floor.data[a] = 0;
    h.moving.data[a] = true;
    h.asleep.data[a] = false;
    h.target_b.data[a] = want_target(want);
    h.dest_x.data[a] = x1 as f32;
    h.dest_y.data[a] = y1 as f32;
    h.speed.data[a] = speed;
    h.rode.data[a] = vehicle;
    s.actions.commute.data[a] = true;
    if let Some(m) = lift {
        s.actions.tow.data[a] = m as i32;
    }
    s.H.path.0.retain(|(k, _)| *k != a as i64);
    let b0 = match here {
        Loc::In(b) => b,
        Loc::Road => -1,
    };
    if b0 >= 0 {
        r.departed_from.insert(a, b0);
        for k in std::iter::once(a).chain(others.iter().map(|x| x.0)) {
            c.count(k, b0, -1);
        }
    }
    for &(k, w) in &others {
        let (xk, yk) = match w {
            Loc::In(wb) => {
                let wd = &r.snap.sim.world;
                (wd.b.x.data[wb as usize], wd.b.y.data[wb as usize])
            }
            Loc::Road => (x1 as f32, y1 as f32),
        };
        ride_along(r, k, a, b0, want_target(w), xk, yk);
    }
    Ok(Trip::Off)
}

/// What became of a trip [`set_off`] was asked to start.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Trip {
    /// Everyone in the party left (or arrived, on a short hop).
    Off,
    /// Nobody left (unreachable, or no ride: logged).
    Stays,
    /// On foot, the escort's own trip could be walked but a child's onward place is farther than
    /// [`WALK_MAX_M`]: nobody left and nothing was logged, so the caller can try without that child.
    MemberTooFar,
}

/// One household through the routine stage: per member, where they are and where their plan
/// puts them (and why), asleep or not, any trip (target, vehicle, the adult a child travels
/// with), and for a child the carer the care links name now. Reads the state only.
pub(crate) fn household_trace(r: &Run, pl: &Plans, hh: usize) -> Value {
    let s = &r.snap.sim;
    let h = &s.H;
    let tick = s.tick;
    let mut c = SchedProfile::default();
    if let Some(v) = r.cfg.get("schedule.supervise_always_below").and_then(Value::as_u64) {
        c.supervise_always_below = v as u16;
    }
    if let Some(v) = r.cfg.get("schedule.supervise_nights_below").and_then(Value::as_u64) {
        c.supervise_nights_below = v as u16;
    }
    let m = pl.native.week_minute_at(tick);
    let members: Vec<Value> = pl.pop.households[hh]
        .members
        .iter()
        .map(|&q| {
            let p = q as usize;
            let (want, src) = pl.want(p, tick);
            let sup = needs_supervision(&c, pl.pop.people[p].age, m);
            let carer = pl.carer_at(p, tick);
            json!({
                "p": p, "age": pl.pop.people[p].age, "alive": h.alive.data[p], "aware": h.aware.data[p],
                "patient": h.patient.data[p], "asleep": h.asleep.data[p], "b": h.b.data[p], "mode": h.mode.data[p],
                "plan": want.json(), "plan_source": format!("{src:?}"),
                "trip": if h.moving.data[p] && s.actions.commute.data[p] {
                    json!({"target_b": h.target_b.data[p], "vehicle": h.rode.data[p], "with": s.actions.tow.data[p],
                           "speed": f64::from(h.speed.data[p])})
                } else { Value::Null },
                "needs_supervision": sup,
                "carer_on_plan": carer.map(|(a, k)| json!({"carer": a, "kind": k.name()})),
                "responsible_now": if !sup { Value::Null } else if s.actions.tow.data[p] >= 0 {
                    json!({"adult": s.actions.tow.data[p], "as": "escort"})
                } else {
                    let with = |a: usize| h.alive.data[a] && h.mode.data[a] == M_INSIDE && h.b.data[p] >= 0 && h.b.data[a] == h.b.data[p];
                    let other = pl.pop.households[hh].members.iter().map(|&m| m as usize).find(|&m| {
                        m != p && pl.pop.people[m].age >= ESCORT_MIN_AGE && with(m)
                    });
                    match (carer, other) {
                        (Some((a, _)), _) if with(a) => json!({"adult": a, "as": "carer present"}),
                        (_, Some(o)) => json!({"adult": o, "as": "household adult present (plan's carer is not)"}),
                        _ => json!({"adult": Value::Null, "as": "no adult of the household or plan present"}),
                    }
                },
            })
        })
        .collect();
    json!({"tick": tick, "week_minute": m, "household": hh, "members": members})
}
