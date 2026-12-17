//! Replay a routing fixture recorded from the Python engine and compare the answers.
//!
//! A routing fixture (`schema: "routing"`, see docs/phase3-fixture-format.md) holds the
//! roads, the reversed graphs as SciPy built them, and every router call of a recorded
//! stretch in call order: paths, distances, road closures, cache size changes, and a marker
//! before each tick's calls. [`Trace::load`] reads it; [`replay`] answers the calls with a
//! fresh [`Router`] and reports the first answer that differs, with what it takes to replay it.

use std::time::Instant;

use crate::bail;
use crate::csr::Csr;
use crate::error::Result;
use crate::fixture::Fixture;
use crate::roads::Roads;
use crate::router::{Answer, Request, Router, TreeStore};

pub const OP_PATH: u8 = 0;
pub const OP_DISTANCE: u8 = 1;
pub const OP_BLOCK: u8 = 2;
pub const OP_CAPACITY: u8 = 3;
pub const OP_TICK: u8 = 4;

/// The recorded calls and answers, column by column as stored.
pub struct Trace {
    pub roads: Roads,
    pub blocked0: Vec<u8>,
    pub drive_csr: Csr,
    pub walk_csr: Csr,
    pub cache_capacity: usize,
    pub op: Vec<u8>,
    pub a: Vec<i32>,
    pub b: Vec<i32>,
    pub drive: Vec<u8>,
    pub max_nodes: Vec<i32>,
    pub dist: Vec<f32>,
    pub path_off: Vec<i64>,
    pub path_len: Vec<i32>,
    pub path_nodes: Vec<i32>,
    pub searches: Vec<i32>,
}

impl Trace {
    pub fn load(fx: &Fixture) -> Result<Trace> {
        if fx.head_str("schema") != Some("routing") {
            bail!("not a routing fixture (schema {:?})", fx.head_str("schema"));
        }
        if fx.head_i64("schema_version") != Some(1) {
            bail!("routing schema version {:?}, this reader knows 1", fx.head_i64("schema_version"));
        }
        let roads = Roads::new(
            fx.f32s("node_x")?,
            fx.f32s("node_y")?,
            &fx.i32s("e_u")?,
            &fx.i32s("e_v")?,
            fx.f32s("e_len")?,
            fx.f32s("e_speed")?,
        )?;
        let csr = |p: &str| -> Result<Csr> {
            let u = |v: Vec<i32>| v.into_iter().map(|x| x as u32).collect::<Vec<u32>>();
            Ok(Csr {
                indptr: u(fx.i32s(&format!("{p}_indptr"))?),
                indices: u(fx.i32s(&format!("{p}_indices"))?),
                data: fx.f64s(&format!("{p}_data"))?,
            })
        };
        let t = Trace {
            blocked0: fx.u8s("blocked0")?,
            drive_csr: csr("drive")?,
            walk_csr: csr("walk")?,
            cache_capacity: fx.head_i64("cache_capacity").unwrap_or(0).max(0) as usize,
            op: fx.u8s("op")?,
            a: fx.i32s("a")?,
            b: fx.i32s("b")?,
            drive: fx.u8s("drive")?,
            max_nodes: fx.i32s("max_nodes")?,
            dist: fx.f32s("dist")?,
            path_off: fx.i64s("path_off")?,
            path_len: fx.i32s("path_len")?,
            path_nodes: fx.i32s("path_nodes")?,
            searches: fx.i32s("searches")?,
            roads,
        };
        let n = t.op.len();
        if [
            t.a.len(),
            t.b.len(),
            t.drive.len(),
            t.max_nodes.len(),
            t.dist.len(),
            t.path_off.len(),
            t.path_len.len(),
            t.searches.len(),
        ]
        .iter()
        .any(|&l| l != n)
        {
            bail!("call columns differ in length");
        }
        if t.blocked0.len() != t.roads.n_edges() {
            bail!("blocked0 has {} entries for {} edges", t.blocked0.len(), t.roads.n_edges());
        }
        t.validate()?;
        Ok(t)
    }

    /// Every call names a known op, and nodes, edges and recorded paths inside the graph.
    pub fn validate(&self) -> Result<()> {
        let (n_nodes, n_edges) = (self.roads.n_nodes() as i64, self.roads.n_edges() as i64);
        for k in 0..self.op.len() {
            let (a, b) = (self.a[k] as i64, self.b[k] as i64);
            let ok = match self.op[k] {
                OP_PATH => {
                    let (off, len) = (self.path_off[k], self.path_len[k] as i64);
                    (0..n_nodes).contains(&a)
                        && (0..n_nodes).contains(&b)
                        && (len == -1
                            || (len >= 0
                                && off >= 0
                                && off.checked_add(len).is_some_and(|e| e <= self.path_nodes.len() as i64)))
                }
                OP_DISTANCE => (0..n_nodes).contains(&a) && (0..n_nodes).contains(&b),
                OP_BLOCK => (0..n_edges).contains(&a),
                OP_CAPACITY => a >= 0,
                OP_TICK => true,
                o => bail!("call {k}: unknown op {o}"),
            };
            if !ok {
                bail!(
                    "call {k}: op {} with a={} b={} is out of range for this graph",
                    self.op[k],
                    self.a[k],
                    self.b[k]
                );
            }
        }
        if self.path_nodes.iter().any(|&v| v < 0 || v as i64 >= n_nodes) {
            bail!("path_nodes holds a node outside the graph");
        }
        Ok(())
    }

    /// The op index of the marker for `tick`.
    pub fn tick_start(&self, tick: i32) -> Option<usize> {
        (0..self.op.len()).find(|&k| self.op[k] == OP_TICK && self.a[k] == tick)
    }

    /// The recorded path of call `k` (`None` when the router answered None).
    pub fn want_path(&self, k: usize) -> Option<Vec<u32>> {
        if self.path_len[k] < 0 {
            return None;
        }
        let off = self.path_off[k] as usize;
        Some(self.path_nodes[off..off + self.path_len[k] as usize].iter().map(|&v| v as u32).collect())
    }

    pub fn request(&self, k: usize) -> Option<Request> {
        let (src, dest, drive) = (self.a[k] as u32, self.b[k] as u32, self.drive[k] != 0);
        match self.op[k] {
            OP_PATH => Some(Request::Path { src, dest, drive, max_nodes: self.max_nodes[k].max(0) as usize }),
            OP_DISTANCE => Some(Request::Distance { src, dest, drive }),
            _ => None,
        }
    }

    /// A router over the trace's roads with the closures it starts with.
    pub fn router(&self, max_cache: usize, store: TreeStore) -> Result<Router> {
        let mut r = Router::new(self.roads.clone(), max_cache, store)?;
        r.set_blocked_many(self.blocked0.iter().enumerate().filter(|(_, &b)| b != 0).map(|(e, _)| (e, true)));
        Ok(r)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Call by call, as the engine asks.
    OneByOne,
    /// Each tick's calls (between closures) answered together, by destination.
    Batched,
}

#[derive(Debug, Clone)]
pub struct Options {
    pub cache: usize,
    pub store: TreeStore,
    pub from_tick: Option<i32>,
    pub mode: Mode,
    pub check: bool,
}

/// The first call whose answer differs from the recorded one.
#[derive(Debug, Clone)]
pub struct Mismatch {
    pub op: usize,
    pub tick: Option<i32>,
    pub request: Request,
    pub want: Answer,
    /// `None`: the call was never answered.
    pub got: Option<Answer>,
}

#[derive(Debug, Clone, Default)]
pub struct Outcome {
    pub calls: u64,
    pub first_mismatch: Option<Mismatch>,
    /// The first call that ran a different number of searches than Python did (only
    /// checked from the start of the trace, at the recorded cache size, call by call).
    pub first_search_count_mismatch: Option<(usize, i32, u64)>,
    pub search_counts_checked: bool,
    pub seconds: f64,
    pub per_tick_ms: Vec<(i32, f64)>,
    /// The answers, call by call (empty for closures, capacity changes and tick markers).
    pub answers: Vec<Option<Answer>>,
}

fn same(want: &Answer, got: &Answer) -> bool {
    match (want, got) {
        (Answer::Distance(w), Answer::Distance(g)) => w.to_bits() == g.to_bits() || (w.is_nan() && g.is_nan()),
        _ => want == got,
    }
}

/// Answer the trace's calls with `router`, in order, from `start`.
pub fn replay(trace: &Trace, router: &mut Router, opt: &Options) -> Outcome {
    let start = match opt.from_tick {
        Some(t) => trace.tick_start(t).expect("tick in the trace"),
        None => 0,
    };
    // a cold start part way: the roads as they were then
    router.set_blocked_many(
        (0..start).filter(|&k| trace.op[k] == OP_BLOCK).map(|k| (trace.a[k] as usize, trace.b[k] != 0)),
    );
    let check_searches = opt.check && start == 0 && opt.cache == trace.cache_capacity && opt.mode == Mode::OneByOne;
    let mut out =
        Outcome { search_counts_checked: check_searches, answers: vec![None; trace.op.len()], ..Default::default() };
    let mut tick: Option<i32> = None;
    let t_all = Instant::now();
    let mut t_tick = Instant::now();
    let mut k = start;
    let mut batch: Vec<Request> = Vec::new();
    while k < trace.op.len() {
        match trace.op[k] {
            OP_TICK => {
                if let Some(t) = tick {
                    out.per_tick_ms.push((t, t_tick.elapsed().as_secs_f64() * 1e3));
                }
                tick = Some(trace.a[k]);
                t_tick = Instant::now();
                k += 1;
            }
            OP_BLOCK => {
                router.set_blocked(trace.a[k] as usize, trace.b[k] != 0);
                k += 1;
            }
            OP_CAPACITY => {
                router.set_capacity(trace.a[k].max(0) as usize);
                k += 1;
            }
            _ if opt.mode == Mode::Batched => {
                let mut end = k;
                batch.clear();
                while end < trace.op.len() && matches!(trace.op[end], OP_PATH | OP_DISTANCE) {
                    batch.push(trace.request(end).expect("Trace::load checked the ops"));
                    end += 1;
                }
                for (i, a) in router.answer_batch(&batch).into_iter().enumerate() {
                    out.answers[k + i] = Some(a);
                }
                out.calls += (end - k) as u64;
                k = end;
            }
            _ => {
                let req = trace.request(k).expect("Trace::load checked the ops");
                let s0 = router.stats.searches;
                let got = match req {
                    Request::Path { src, dest, drive, max_nodes } => {
                        Answer::Path(router.path(src, dest, drive, max_nodes))
                    }
                    Request::Distance { src, dest, drive } => Answer::Distance(router.distance(src, dest, drive)),
                };
                let ran = router.stats.searches - s0;
                if check_searches && out.first_search_count_mismatch.is_none() && ran != trace.searches[k] as u64 {
                    out.first_search_count_mismatch = Some((k, trace.searches[k], ran));
                }
                out.answers[k] = Some(got);
                out.calls += 1;
                k += 1;
            }
        }
    }
    out.seconds = t_all.elapsed().as_secs_f64();
    if let Some(t) = tick {
        out.per_tick_ms.push((t, t_tick.elapsed().as_secs_f64() * 1e3));
    }
    if opt.check {
        out.first_mismatch = first_mismatch(trace, &out.answers, start);
    }
    out
}

/// Compare answers with the recorded ones (after the run, so checking costs no run time).
pub fn first_mismatch(trace: &Trace, answers: &[Option<Answer>], start: usize) -> Option<Mismatch> {
    let mut tick = None;
    for (k, got) in answers.iter().enumerate().take(trace.op.len()) {
        if trace.op[k] == OP_TICK {
            tick = Some(trace.a[k]);
        }
        if k < start {
            continue;
        }
        let Some(req) = trace.request(k) else {
            continue;
        };
        let want = match req {
            Request::Path { .. } => Answer::Path(trace.want_path(k)),
            Request::Distance { .. } => Answer::Distance(trace.dist[k]),
        };
        // a call left unanswered is a mismatch, never a match for a recorded None
        let Some(got) = got.clone() else {
            return Some(Mismatch { op: k, tick, request: req, want, got: None });
        };
        if !same(&want, &got) {
            return Some(Mismatch { op: k, tick, request: req, want, got: Some(got) });
        }
    }
    None
}
