//! `zsim`: command-line tools over sim-core.
//!
//! ```text
//! zsim replay FIXTURE [--cache N] [--store dense|compact] [--from-tick T] [--batch]
//!                     [--repeat R] [--json OUT.json] [--answers OUT.zsfx]
//! zsim check-map MAP_DIR FIXTURE     the map read in Rust gives the fixture's roads and graphs
//! zsim check-hypot VECTORS.zsfx      straight-line distances agree with Python's math.hypot
//! zsim snapshot STATE.zsfx [--out OUT.zsfx] [--damage-home PERSON:BUILDING] [--json OUT.json]
//! zsim rng-check GOLDEN.zsfx [--snapshots DIR] [--json OUT.json]
//!                                               NumPy's recorded draws, replayed in Rust
//! zsim rng-bench [--n N]                         nanoseconds per draw for the common methods
//! zsim run DIR [--new --config C ..] --ticks N   play a run in its folder, saving as it goes (run.rs)
//! zsim saves DIR                                 list a run's saves, check or delete them
//! zsim save-bench DIR                            what saving and restoring it costs
//! zsim history DIR person|household|...          its past, as it could be told at any moment
//! zsim history-bench DIR                         what asking about it costs
//! zsim play DIR                                  it played back: JSON asked and answered, line by line (play.rs)
//! zsim play-bench DIR                            what that costs
//! zsim export DIR OUT                            it as the Python viewer and story tools read one (export.rs)
//! ```
//!
//! `rng-check` replays every case of an rng-golden file (tools/phase3/rng_golden.py) and on
//! the first output or state that differs prints the case, stream, op, arguments, draw index,
//! expected and observed bits and the state before the op. Exit 1 on a divergence.
//!
//! `snapshot` reads a tick-zero state (schema `tickzero`) into the typed Rust structs, checks it
//! against the inventory's rules, and with `--out` writes it back from those structs.
//! `--damage-home` changes one person's home first (the negative control: the comparator must
//! name that person and field).
//!
//! `replay` answers a routing fixture's calls with the Rust router, compares every answer with
//! Python's, and prints one JSON object (also written with `--json`). Exit status 1 when an
//! answer differs, 2 on bad input.

mod export;
mod history;
mod measure;
mod play;
mod run;

use std::collections::BTreeMap;
use std::process::ExitCode;
use std::time::Instant;

use serde_json::{json, Map, Value};
use sim_core::fixture::{self, Array, Fixture};
use sim_core::replay::{self, Mode, Options, Trace};
use sim_core::roads::Roads;
use sim_core::router::{hypot, Answer, Request, Router, TreeStore};

#[global_allocator]
static ALLOC: measure::Counting = measure::Counting;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let res = match args.first().map(String::as_str) {
        Some("replay") => cmd_replay(&args[1..]),
        Some("check-map") => cmd_check_map(&args[1..]),
        Some("check-hypot") => cmd_check_hypot(&args[1..]),
        Some("snapshot") => cmd_snapshot(&args[1..]),
        Some("rng-check") => cmd_rng_check(&args[1..]),
        Some("rng-bench") => cmd_rng_bench(&args[1..]),
        Some("init") => cmd_init(&args[1..]),
        Some("population") => cmd_population(&args[1..]),
        Some("start") => cmd_start(&args[1..]),
        Some("step") => cmd_step(&args[1..]),
        Some("run") => run::cmd_run(&args[1..]),
        Some("saves") => run::cmd_saves(&args[1..]),
        Some("save-bench") => run::cmd_save_bench(&args[1..]),
        Some("history") => history::cmd_history(&args[1..]),
        Some("export") => export::cmd_export(&args[1..]),
        Some("play") => play::cmd_play(&args[1..]),
        Some("play-bench") => play::cmd_play_bench(&args[1..]),
        Some("history-bench") => history::cmd_history_bench(&args[1..]),
        _ => Err(format!(
            "usage: zsim replay|check-map|check-hypot|snapshot|rng-check|rng-bench|init|population|start|step|run|saves|save-bench|history|history-bench|play|play-bench|export ...  (see {} docs)",
            env!("CARGO_PKG_NAME")
        )),
    };
    match res {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("zsim: {e}");
            ExitCode::from(2)
        }
    }
}

/// `--name value` options and positional arguments.
struct Args {
    pos: Vec<String>,
    opts: BTreeMap<String, String>,
    flags: Vec<String>,
}

fn parse(args: &[String], flags: &[&str]) -> Args {
    let mut a = Args { pos: vec![], opts: BTreeMap::new(), flags: vec![] };
    let mut it = args.iter();
    while let Some(x) = it.next() {
        if let Some(name) = x.strip_prefix("--") {
            if flags.contains(&name) {
                a.flags.push(name.to_string());
            } else {
                a.opts.insert(name.to_string(), it.next().cloned().unwrap_or_default());
            }
        } else {
            a.pos.push(x.clone());
        }
    }
    a
}

impl Args {
    fn num<T: std::str::FromStr>(&self, k: &str) -> Result<Option<T>, String> {
        self.opts.get(k).map(|v| v.parse().map_err(|_| format!("--{k} {v:?}: not a number"))).transpose()
    }
}

fn answer_json(a: &Answer) -> Value {
    match a {
        Answer::Path(p) => json!(p),
        Answer::Distance(d) if d.is_finite() => json!(d),
        Answer::Distance(d) => json!(d.to_string()),
    }
}

fn cmd_replay(args: &[String]) -> Result<u8, String> {
    let a = parse(args, &["batch", "no-check"]);
    let path = a.pos.first().ok_or("replay: which fixture?")?;
    let repeat: usize = a.num("repeat")?.unwrap_or(1).max(1);
    let store = match a.opts.get("store").map(String::as_str) {
        None | Some("compact") => TreeStore::Compact,
        Some("dense") => TreeStore::Dense,
        Some(s) => return Err(format!("--store {s:?}: dense or compact")),
    };
    let mode = if a.flags.iter().any(|f| f == "batch") { Mode::Batched } else { Mode::OneByOne };

    let m0 = measure::now();
    let fx = Fixture::open(path).map_err(|e| e.to_string())?;
    let trace = Trace::load(&fx).map_err(|e| e.to_string())?;
    let parse = measure::since(m0);
    let opt = Options {
        cache: a.num("cache")?.unwrap_or(trace.cache_capacity),
        store,
        from_tick: a.num("from-tick")?,
        mode,
        check: !a.flags.iter().any(|f| f == "no-check"),
    };
    if let Some(t) = opt.from_tick {
        trace.tick_start(t).ok_or(format!("tick {t} is not in the trace"))?;
    }

    let mut runs = vec![];
    let mut last = None;
    let mut checked = None; // the first run's outcome: the one whose answers were compared
    for i in 0..repeat {
        let m0 = measure::now();
        let mut router = trace.router(opt.cache, opt.store).map_err(|e| e.to_string())?;
        let build = measure::since(m0);
        let graphs_match = i > 0 || (router.graphs().0 == &trace.drive_csr && router.graphs().1 == &trace.walk_csr);
        let m1 = measure::now();
        let out = replay::replay(&trace, &mut router, &Options { check: opt.check && i == 0, ..opt.clone() });
        let run = measure::since(m1);
        let (relaxed, popped) = router.search_counters();
        runs.push(json!({
            "build": build.json(), "run": run.json(), "graphs_match": graphs_match,
            "searches": router.stats.searches, "limited": router.stats.limited, "retries": router.stats.retries,
            "hits": router.stats.hits, "misses": router.stats.misses, "short": router.stats.short,
            "evicted": router.stats.evicted, "edges_relaxed": relaxed, "heap_pops": popped,
            "cached_trees_end": router.cached_trees(), "cache_bytes_end": router.cache_bytes(),
        }));
        if i == 0 {
            checked = Some((out.first_mismatch.clone(), out.first_search_count_mismatch, out.search_counts_checked));
        }
        last = Some(out);
    }
    let out = last.unwrap();
    let (mismatch, search_mismatch, search_counts_checked) = checked.unwrap();
    let wall: Vec<f64> = runs.iter().map(|r| r["run"]["wall_s"].as_f64().unwrap()).collect();
    let mut sorted = wall.clone();
    sorted.sort_by(f64::total_cmp);
    let mismatch = mismatch_json(path, &opt, &mismatch);
    let report = json!({
        "engine": "rust", "fixture": path, "cache": opt.cache, "store": format!("{:?}", opt.store),
        "mode": format!("{:?}", opt.mode), "from_tick": opt.from_tick, "calls": out.calls,
        "parse": parse.json(), "runs": runs, "wall_s": wall, "wall_s_median": sorted[sorted.len() / 2],
        "answers_checked": opt.check, "answers_match": opt.check.then_some(mismatch.is_null()),
        "first_mismatch": mismatch,
        "search_counts_checked": search_counts_checked,
        "search_counts_match": search_counts_checked.then_some(search_mismatch.is_none()),
        "first_search_count_mismatch": search_mismatch.map(|(op, want, got)| json!({"op": op, "python": want, "rust": got})),
        "per_tick_ms": out.per_tick_ms.iter().map(|(t, ms)| json!([t, (ms * 100.0).round() / 100.0])).collect::<Vec<_>>(),
        "peak_rss_mib": measure::peak_rss_mib(),
        "build_profile": if cfg!(debug_assertions) { "debug" } else { "release" },
        "sim_core_version": env!("CARGO_PKG_VERSION"),
    });
    if let Some(p) = a.opts.get("answers") {
        write_answers(p, &trace, &out.answers, &fx).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&report).unwrap();
    if let Some(p) = a.opts.get("json") {
        std::fs::write(p, &text).map_err(|e| format!("{p}: {e}"))?;
    }
    let mut brief = report.clone();
    brief["per_tick_ms"] = json!(format!("{} ticks (see --json)", out.per_tick_ms.len()));
    println!("{}", serde_json::to_string_pretty(&brief).unwrap());
    let graphs_ok = runs.first().is_some_and(|r| r["graphs_match"] == json!(true));
    Ok(if report["answers_match"] == json!(false) || report["search_counts_match"] == json!(false) || !graphs_ok {
        1
    } else {
        0
    })
}

fn mismatch_json(path: &str, opt: &Options, m: &Option<replay::Mismatch>) -> Value {
    let Some(m) = m else { return Value::Null };
    let (kind, src, dest, drive) = match m.request {
        Request::Path { src, dest, drive, .. } => ("path", src, dest, drive),
        Request::Distance { src, dest, drive } => ("distance", src, dest, drive),
    };
    json!({
        "op": m.op, "tick": m.tick, "kind": kind, "src": src, "dest": dest, "drive": drive,
        "want": answer_json(&m.want), "got": m.got.as_ref().map(answer_json),
        "replay": format!("zsim replay {path} --cache {}{}", opt.cache, m.tick.map(|t| format!(" --from-tick {t}")).unwrap_or_default()),
    })
}

/// The Rust answers in the fixture's own columns, for `export_routing.py compare`.
fn write_answers(p: &str, trace: &Trace, answers: &[Option<Answer>], fx: &Fixture) -> sim_core::error::Result<()> {
    let n = trace.op.len();
    let (mut dist, mut off, mut len, mut nodes) = (vec![0f32; n], vec![0i64; n], vec![-1i32; n], Vec::<i32>::new());
    for k in 0..n {
        off[k] = nodes.len() as i64;
        match &answers[k] {
            Some(Answer::Path(Some(p))) => {
                len[k] = p.len() as i32;
                nodes.extend(p.iter().map(|&v| v as i32));
            }
            Some(Answer::Distance(d)) => dist[k] = *d,
            _ => {}
        }
    }
    let answered: Vec<u8> = answers.iter().map(|a| a.is_some() as u8).collect();
    let mut head = Map::new();
    head.insert("schema".into(), json!("routing-answers"));
    head.insert("schema_version".into(), json!(1));
    head.insert("engine".into(), json!("rust"));
    head.insert("of_fixture_created".into(), fx.header.get("created").cloned().unwrap_or(Value::Null));
    let mut arrays = BTreeMap::new();
    arrays.insert("op", Array::U8(&trace.op));
    arrays.insert("answered", Array::U8(&answered));
    arrays.insert("dist", Array::F32(&dist));
    arrays.insert("path_off", Array::I64(&off));
    arrays.insert("path_len", Array::I32(&len));
    arrays.insert("path_nodes", Array::I32(&nodes));
    fixture::write(p, &head, &arrays)
}

fn cmd_check_map(args: &[String]) -> Result<u8, String> {
    let a = parse(args, &[]);
    let [map_dir, path] = &a.pos[..] else {
        return Err("check-map MAP_DIR FIXTURE".into());
    };
    let m0 = measure::now();
    let roads = Roads::load_map(map_dir).map_err(|e| e.to_string())?;
    let load = measure::since(m0);
    let report_roads = roads.report();
    let fx = Fixture::open(path).map_err(|e| e.to_string())?;
    let trace = Trace::load(&fx).map_err(|e| e.to_string())?;
    let same_roads = roads == trace.roads;
    let m1 = measure::now();
    let mut r = Router::new(roads, 0, TreeStore::Compact).map_err(|e| e.to_string())?;
    r.set_blocked_many(trace.blocked0.iter().enumerate().filter(|(_, &b)| b != 0).map(|(e, _)| (e, true)));
    let build = measure::since(m1);
    let (drive, walk) = r.graphs();
    let ok = same_roads && drive == &trace.drive_csr && walk == &trace.walk_csr;
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "map": map_dir, "fixture": path, "nodes": r.roads().n_nodes(), "edges": r.roads().n_edges(),
            "duplicate_edges": report_roads.duplicate_edges, "self_loops": report_roads.self_loops,
            "zero_length_edges": report_roads.zero_length_edges,
            "roads_match": same_roads, "drive_graph_match": drive == &trace.drive_csr, "walk_graph_match": walk == &trace.walk_csr,
            "load": load.json(), "build_graphs": build.json(),
        }))
        .unwrap()
    );
    Ok(if ok { 0 } else { 1 })
}

fn cmd_check_hypot(args: &[String]) -> Result<u8, String> {
    let path = args.first().ok_or("check-hypot VECTORS.zsfx")?;
    let fx = Fixture::open(path).map_err(|e| e.to_string())?;
    let (dx, dy, want) = (
        fx.f32s("dx").map_err(|e| e.to_string())?,
        fx.f32s("dy").map_err(|e| e.to_string())?,
        fx.f64s("hypot").map_err(|e| e.to_string())?,
    );
    let t = Instant::now();
    let mut bad = vec![];
    for i in 0..dx.len() {
        let got = hypot(dx[i] as f64, dy[i] as f64);
        if got.to_bits() != want[i].to_bits() {
            bad.push(json!({"i": i, "dx": dx[i], "dy": dy[i], "python": want[i], "rust": got}));
        }
    }
    let platform = (0..dx.len()).filter(|&i| (dx[i] as f64).hypot(dy[i] as f64).to_bits() != want[i].to_bits()).count();
    println!(
        "{}",
        json!({"pairs": dx.len(), "differ": bad.len(), "first": bad.iter().take(5).collect::<Vec<_>>(),
               "platform_hypot_differs": platform, "seconds": t.elapsed().as_secs_f64()})
    );
    Ok(if bad.is_empty() { 0 } else { 1 })
}

fn cmd_snapshot(args: &[String]) -> Result<u8, String> {
    use sim_core::state::Snapshot;
    let a = parse(args, &[]);
    let [path] = a.pos.as_slice() else {
        return Err("usage: zsim snapshot STATE.zsfx [--out OUT.zsfx] [--damage-home P:B]".into());
    };
    let m0 = measure::now();
    let mut snap = Snapshot::read(path).map_err(|e| e.to_string())?;
    let read = measure::since(m0);
    let mut damaged = Value::Null;
    if let Some(d) = a.opts.get("damage-home") {
        let (p, b) = d.split_once(':').ok_or("--damage-home PERSON:BUILDING")?;
        let p: usize = p.parse().map_err(|_| "--damage-home: person is not a number")?;
        let b: i32 = b.parse().map_err(|_| "--damage-home: building is not a number")?;
        let home = &mut snap.sim.H.home.data;
        let Some(h) = home.get_mut(p) else { return Err(format!("--damage-home: no person {p}")) };
        damaged = json!({"field": "sim.H.home", "person": p, "was": *h, "now": b});
        *h = b;
    }
    let mut out = json!({
        "snapshot": path,
        "seed": snap.meta.seed,
        "people": snap.sim.H.n,
        "buildings": snap.sim.world.n_b,
        "zombie_slots": snap.sim.Z.cap,
        "vehicles": snap.sim.V.n,
        "road_nodes": snap.sim.world.n_nodes,
        "start_events": snap.meta.events.len(),
        "read": read.json(),
        "damaged": damaged,
    });
    if let Some(o) = a.opts.get("out") {
        let m0 = measure::now();
        let writer = format!("zsim snapshot (sim-core {})", env!("CARGO_PKG_VERSION"));
        snap.write(o, &writer).map_err(|e| e.to_string())?;
        out["write"] = measure::since(m0).json();
        out["out"] = json!(o);
    }
    out["peak_rss_mib"] = json!(measure::peak_rss_mib());
    let text = serde_json::to_string_pretty(&out).unwrap();
    println!("{text}");
    if let Some(j) = a.opts.get("json") {
        std::fs::write(j, text + "\n").map_err(|e| format!("{j}: {e}"))?;
    }
    Ok(0)
}

fn cmd_rng_check(args: &[String]) -> Result<u8, String> {
    use sim_core::rng::golden::{check_from, Golden};
    use sim_core::state::Snapshot;
    let a = parse(args, &[]);
    let [path] = a.pos.as_slice() else {
        return Err("usage: zsim rng-check GOLDEN.zsfx [--snapshots DIR] [--json OUT.json]".into());
    };
    let g = Golden::open(path).map_err(|e| e.to_string())?;
    let dir = a.opts.get("snapshots").cloned();
    let mut read_from = Vec::new();
    // a case that starts from a snapshot reads DIR/<scenario>.zsfx with the Rust state reader
    let mut sources = |scenario: &str| -> sim_core::error::Result<BTreeMap<String, sim_core::rng::Pcg64>> {
        let Some(d) = &dir else {
            return Err(sim_core::Error::new(format!(
                "case starts from the {scenario:?} snapshot: pass --snapshots DIR"
            )));
        };
        let file = std::path::Path::new(d).join(format!("{scenario}.zsfx"));
        let snap = Snapshot::read(&file)?;
        read_from.push(json!({"scenario": scenario, "file": file.display().to_string(), "tick": snap.meta.tick}));
        Ok(snap.generators().into_iter().map(|(p, s)| (p.to_string(), s)).collect())
    };
    let t = Instant::now();
    let res = check_from(&g, &mut sources, &mut |_, _| None).map_err(|e| e.to_string())?;
    let secs = t.elapsed().as_secs_f64();
    let (out, code) = match res {
        Ok(t) => (
            json!({"verdict": "MATCH", "cases": t.cases, "ops": t.ops, "outputs": t.outputs,
                   "numpy": g.header.get("numpy"), "snapshots": read_from, "seconds": secs}),
            0,
        ),
        Err(d) => {
            eprintln!("{d}");
            (json!({"verdict": "DIVERGED", "first_divergence": d.to_json(), "seconds": secs}), 1)
        }
    };
    let text = serde_json::to_string_pretty(&out).unwrap();
    println!("{text}");
    if let Some(j) = a.opts.get("json") {
        std::fs::write(j, text + "\n").map_err(|e| format!("{j}: {e}"))?;
    }
    Ok(code)
}

fn cmd_rng_bench(args: &[String]) -> Result<u8, String> {
    use sim_core::rng::Generator;
    use std::hint::black_box;
    let a = parse(args, &[]);
    let n: usize = a.num("n")?.unwrap_or(2_000_000);
    let mut g = Generator::new(&[1, 7]);
    let p = [0.08, 0.22, 0.3, 0.3, 0.05, 0.05];
    let mut deck: Vec<i64> = (0..1000).collect();
    let mut rows = Map::new();
    let mut time = |name: &str, reps: usize, f: &mut dyn FnMut()| {
        for _ in 0..reps.min(10_000) {
            f();
        }
        let t = Instant::now();
        for _ in 0..reps {
            f();
        }
        let ns = t.elapsed().as_nanos() as f64 / reps as f64;
        rows.insert(name.to_string(), json!((ns * 100.0).round() / 100.0));
    };
    time("random", n, &mut || {
        black_box(g.random());
    });
    time("uniform(2,9)", n, &mut || {
        black_box(g.uniform(2.0, 9.0).unwrap());
    });
    time("normal(0,1)", n, &mut || {
        black_box(g.normal(0.0, 1.0).unwrap());
    });
    time("lognormal(0,0.35)", n, &mut || {
        black_box(g.lognormal(0.0, 0.35).unwrap());
    });
    time("exponential(3)", n, &mut || {
        black_box(g.exponential(3.0).unwrap());
    });
    time("integers(0,100)", n, &mut || {
        black_box(g.integers(0, 100).unwrap());
    });
    time("choice(6,p)", n, &mut || {
        black_box(g.choice_p(&p).unwrap());
    });
    time("shuffle(1000) per call", n / 1000, &mut || {
        g.shuffle(&mut deck);
        black_box(&deck);
    });
    println!("{}", serde_json::to_string_pretty(&json!({"ns_per_call": rows, "calls": n})).unwrap());
    Ok(0)
}

/// `zsim init [--config FILE] [--set key=value]... [--root DIR] [--no-derived] (--out STAGE.zsfx | --config-only)`:
/// build the start of a run (B3a stages) and write it as a stage file for
/// tools/phase3/export_stage.py compare. --config-only prints the configuration and strain
/// stages as JSON instead and builds no world.
fn cmd_init(args: &[String]) -> Result<u8, String> {
    use sim_core::init::{config, py, stage, strain};
    let (mut cfg, mut sets, mut root, mut out, mut only, mut derived) =
        (None, vec![], ".".to_string(), None, false, true);
    let mut it = args.iter();
    while let Some(x) = it.next() {
        let mut val = |what: &str| it.next().cloned().ok_or(format!("init: {what} needs a value"));
        match x.as_str() {
            "--config" => cfg = Some(val("--config")?),
            "--set" => sets.push(val("--set")?),
            "--root" => root = val("--root")?,
            "--out" | "-o" => out = Some(val("--out")?),
            "--config-only" => only = true,
            "--no-derived" => derived = false,
            s => return Err(format!("init: unknown argument {s:?}")),
        }
    }
    let root = std::path::PathBuf::from(root);
    if only {
        let path = cfg.map(|p| root.join(p));
        let c = config::Config::load(config::BUNDLED_DEFAULTS, path.as_deref(), &sets).map_err(|e| e.to_string())?;
        let seed = stage::int_of(c.resolved.path("run.seed"), "run.seed").map_err(|e| e.to_string())?;
        let mut after = c.resolved.clone();
        let st = strain::draw(&mut after, seed).map_err(|e| e.to_string())?;
        let v = json!({
            "seed": seed,
            "config_before": py::to_json(&c.resolved),
            "config_after": py::to_json(&after),
            "strain": st.map(|s| py::to_json_ascii(&s)),
        });
        println!("{v}");
        return Ok(0);
    }
    let out = out.ok_or("init: --out FILE or --config-only")?;
    let m0 = measure::now();
    let mut s = stage::run(&root, cfg.as_deref().map(std::path::Path::new), &sets).map_err(|e| e.to_string())?;
    let bytes = s.encode(derived).map_err(|e| e.to_string())?;
    let span = measure::since(m0);
    std::fs::write(&out, &bytes).map_err(|e| format!("{out}: {e}"))?;
    let times: Map<String, Value> = s.times.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
    println!(
        "{}",
        json!({"out": out, "bytes": bytes.len(), "world": s.world_source, "times_s": times,
               "total": span.json(), "peak_rss_mib": measure::peak_rss_mib()})
    );
    Ok(0)
}

/// `zsim population --config C [--set k=v].. [--root R] [-o FILE] [--describe K] [--households H,H..]
/// [--no-summary] [--no-schedule] [--no-cast]`: build the world (B3a), the residents (B3b.1), their
/// weekly work, school and care plans (B3b.2) and the starting cast (B3b.3), check them, and print hashes, the aggregate summary,
/// timings and peak RSS as JSON. `--describe K` adds K sample households (chosen by a fixed
/// review seed, one per kind first); `--households` names households to describe.
fn cmd_population(args: &[String]) -> Result<u8, String> {
    use sim_core::init::stage;
    use sim_core::pop::{self, check, file};
    let (mut cfg, mut sets, mut root, mut out, mut describe, mut summary) =
        (None, vec![], ".".to_string(), None, 0usize, true);
    let (mut schedule, mut named): (bool, Vec<u32>) = (true, vec![]);
    let mut with_cast = true;
    let mut it = args.iter();
    while let Some(x) = it.next() {
        let mut val = |what: &str| it.next().cloned().ok_or(format!("population: {what} needs a value"));
        match x.as_str() {
            "--config" => cfg = Some(val("--config")?),
            "--set" => sets.push(val("--set")?),
            "--root" => root = val("--root")?,
            "--out" | "-o" => out = Some(val("--out")?),
            "--describe" => describe = val("--describe")?.parse().map_err(|e| format!("--describe: {e}"))?,
            "--no-summary" => summary = false,
            "--no-schedule" => schedule = false,
            "--no-cast" => with_cast = false,
            "--households" => {
                named = val("--households")?
                    .split(',')
                    .map(|x| x.trim().parse::<u32>().map_err(|e| format!("--households: {e}")))
                    .collect::<Result<_, _>>()?
            }
            s => return Err(format!("population: unknown argument {s:?}")),
        }
    }
    let root = std::path::PathBuf::from(root);
    let m0 = measure::now();
    let t = Instant::now();
    let st = stage::run(&root, cfg.as_deref().map(std::path::Path::new), &sets).map_err(|e| e.to_string())?;
    let world_s = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let profile = pop::Profile::from_config(&st.config_after).map_err(|e| e.to_string())?;
    let tables = pop::NameTables::bundled().map_err(|e| e.to_string())?;
    let n = stage::int_of(st.config_after.path("county.population"), "county.population").map_err(|e| e.to_string())?;
    let mut p = pop::generate(&st.world, &profile, &tables, st.seed, n).map_err(|e| e.to_string())?;
    let gen_s = t.elapsed().as_secs_f64();
    p.provenance.overrides =
        st.config.overrides.iter().map(|(k, v)| format!("{k}={}", sim_core::init::py::to_json(v))).collect();
    p.provenance.map_sha256 = st.map_sha256.clone();
    let t = Instant::now();
    let sp = pop::sched::SchedProfile::from_config(&st.config_after).map_err(|e| e.to_string())?;
    let mut sched = if schedule {
        Some(pop::sched::generate(&st.world, &p, &sp, st.seed).map_err(|e| e.to_string())?)
    } else {
        None
    };
    let sched_s = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let cp = pop::cast::CastProfile::from_config(&st.config_after).map_err(|e| e.to_string())?;
    let scen = pop::cast::Scenario::from_config(&st.config_after).map_err(|e| e.to_string())?;
    let cast = match (&mut sched, with_cast) {
        (Some(sc), true) => {
            Some(pop::cast::generate(&st.world, &p, sc, &sp, &cp, &scen, st.seed).map_err(|e| e.to_string())?)
        }
        _ => None,
    };
    let cast_s = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let bad = check::violations(&p, Some(&st.world));
    let check_s = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let sbad = sched.as_ref().map(|s| pop::sched::check::violations(&st.world, &p, &sp, s)).unwrap_or_default();
    let sched_check_s = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let cbad = match (&sched, &cast) {
        (Some(sc), Some(c)) => pop::cast::check::violations(&st.world, &p, sc, &sp, &cp, c),
        _ => vec![],
    };
    let cast_check_s = t.elapsed().as_secs_f64();
    let span = measure::since(m0);
    let run = json!({"world_s": world_s, "population_s": gen_s, "schedule_s": sched_s, "check_s": check_s,
                     "schedule_check_s": sched_check_s,
                     "cast_s": cast_s, "cast_check_s": cast_check_s, "total": span.json(),
                     "peak_rss_mib": measure::peak_rss_mib()});
    let mut v = Map::new();
    let head = file::logical_header(&p);
    v.insert("structure_sha256".into(), head["structure_sha256"].clone());
    v.insert("names_sha256".into(), head["names_sha256"].clone());
    v.insert("provenance".into(), head["provenance"].clone());
    v.insert("violations".into(), json!(bad.len()));
    if !bad.is_empty() {
        v.insert("first_violations".into(), json!(bad.iter().take(10).collect::<Vec<_>>()));
    }
    if let Some(sc) = &sched {
        v.insert("schedule_sha256".into(), json!(pop::sched::file::hash(sc)));
        v.insert("schedule_violations".into(), json!(sbad.len()));
        if !sbad.is_empty() {
            v.insert("first_schedule_violations".into(), json!(sbad.iter().take(10).collect::<Vec<_>>()));
        }
    }
    if let Some(c) = &cast {
        v.insert("cast_sha256".into(), json!(pop::cast::file::hash(c)));
        v.insert("cast_violations".into(), json!(cbad.len()));
        if !cbad.is_empty() {
            v.insert("first_cast_violations".into(), json!(cbad.iter().take(10).collect::<Vec<_>>()));
        }
    }
    if summary {
        v.insert("summary".into(), file::summary(&p));
        if let (Some(sc), Some(c)) = (&sched, &cast) {
            v.insert("cast".into(), pop::cast::report::summary(&st.world, &p, sc, c));
        }
        if let Some(sc) = &sched {
            v.insert("schedule".into(), pop::sched::report::summary(&st.world, &p, &sp, sc));
        }
    }
    if describe > 0 {
        let mut g = sim_core::rng::Generator::new(&[st.seed.max(0) as u64, 22, 9_000_001]);
        let mut picked: Vec<u32> = vec![];
        for kind in pop::Kind::ALL {
            let of: Vec<u32> = p.households.iter().filter(|h| h.kind == kind).map(|h| h.id).collect();
            if !of.is_empty() && picked.len() < describe {
                picked.push(of[g.interval(of.len() as u64 - 1) as usize]);
            }
        }
        while picked.len() < describe.min(p.households.len()) {
            let h = g.interval(p.households.len() as u64 - 1) as u32;
            if !picked.contains(&h) {
                picked.push(h);
            }
        }
        v.insert("households".into(), json!(picked.iter().map(|&h| file::describe(&p, h)).collect::<Vec<_>>()));
    }
    if !named.is_empty() {
        let mut d = vec![];
        for &h in &named {
            if h as usize >= p.households.len() {
                return Err(format!("--households: no household {h}"));
            }
            d.push(file::describe(&p, h));
            if let Some(sc) = &sched {
                d.push(pop::sched::report::describe(&st.world, &p, sc, h));
                if let Some(c) = &cast {
                    d.push(pop::cast::report::describe(&st.world, &p, sc, c, h));
                }
            }
        }
        v.insert("named_households".into(), json!(d));
    }
    if let Some(o) = &out {
        std::fs::write(o, file::encode_full(&p, sched.as_ref(), cast.as_ref(), Some(run.clone())))
            .map_err(|e| format!("{o}: {e}"))?;
        v.insert("out".into(), json!(o));
    }
    v.insert("run".into(), run);
    println!("{}", Value::Object(v));
    Ok(if bad.is_empty() && sbad.is_empty() && cbad.is_empty() { 0 } else { 1 })
}

/// Do two output paths name the same file (also through `..`, links or another spelling)?
fn same_destination(a: &str, b: &str) -> bool {
    use std::path::{Path, PathBuf};
    let full = |p: &str| -> Option<PathBuf> {
        let p = Path::new(p);
        if let Ok(c) = p.canonicalize() {
            return Some(c);
        }
        let parent = p.parent().filter(|x| !x.as_os_str().is_empty()).unwrap_or(Path::new("."));
        Some(parent.canonicalize().ok()?.join(p.file_name()?))
    };
    if a == b {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(x), Ok(y)) = (std::fs::metadata(a), std::fs::metadata(b)) {
            if (x.dev(), x.ino()) == (y.dev(), y.ino()) {
                return true;
            }
        }
    }
    matches!((full(a), full(b)), (Some(x), Some(y)) if x == y)
}

/// `zsim start --config C [--set k=v].. [--root R] [-o TICKZERO.zsfx] [--native FILE]
/// [--households H,H..] [--exceptions N]`: build the whole start natively (B3a world, B3b
/// population, plans and cast, B3c subsystems, outbreak and occupancy recount), check every
/// stage, and print hashes, invariant counts, timings by stage and peak RSS as JSON. `-o` writes
/// the B1 tick-zero file; `--native` the companion with the roster, the ordinary and start-week
/// plans, the cast and the one-off stays (the two must be different files; each is checked as
/// read back from disk). `--exceptions N` traces the first N households touched by a stay
/// through and past their start-week exceptions. Exit 1 on any violation or failed round trip.
fn cmd_start(args: &[String]) -> Result<u8, String> {
    use sim_core::init::stage;
    use sim_core::pop::{self, check};
    use sim_core::start;
    let (mut cfg, mut sets, mut root, mut out, mut native_out) = (None, vec![], ".".to_string(), None, None);
    let mut named: Vec<u32> = vec![];
    let mut exceptions = 0usize;
    let mut it = args.iter();
    while let Some(x) = it.next() {
        let mut val = |what: &str| it.next().cloned().ok_or(format!("start: {what} needs a value"));
        match x.as_str() {
            "--exceptions" => exceptions = val("--exceptions")?.parse().map_err(|e| format!("--exceptions: {e}"))?,
            "--config" => cfg = Some(val("--config")?),
            "--set" => sets.push(val("--set")?),
            "--root" => root = val("--root")?,
            "--out" | "-o" => out = Some(val("--out")?),
            "--native" => native_out = Some(val("--native")?),
            "--households" => {
                named = val("--households")?
                    .split(',')
                    .map(|x| x.trim().parse::<u32>().map_err(|e| format!("--households: {e}")))
                    .collect::<Result<_, _>>()?
            }
            s => return Err(format!("start: unknown argument {s:?}")),
        }
    }
    // an output that is a symlink to nothing could become the other output once that is written
    for o in out.iter().chain(&native_out) {
        let p = std::path::Path::new(o);
        if p.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) && p.metadata().is_err() {
            return Err(format!("start: {o} is a symlink to nothing; name the file itself (nothing written)"));
        }
    }
    if let (Some(a), Some(b)) = (&out, &native_out) {
        if same_destination(a, b) {
            return Err(format!("start: -o and --native name the same file ({a}, {b}); nothing written"));
        }
    }
    let root = std::path::PathBuf::from(root);
    let m0 = measure::now();
    let mut times: Vec<(String, f64)> = vec![];
    let t = Instant::now();
    let st = stage::run(&root, cfg.as_deref().map(std::path::Path::new), &sets).map_err(|e| e.to_string())?;
    times.push(("load_world_s".into(), t.elapsed().as_secs_f64()));
    let t = Instant::now();
    let profile = pop::Profile::from_config(&st.config_after).map_err(|e| e.to_string())?;
    let tables = pop::NameTables::bundled().map_err(|e| e.to_string())?;
    let n = stage::int_of(st.config_after.path("county.population"), "county.population").map_err(|e| e.to_string())?;
    let mut p = pop::generate(&st.world, &profile, &tables, st.seed, n).map_err(|e| e.to_string())?;
    p.provenance.overrides =
        st.config.overrides.iter().map(|(k, v)| format!("{k}={}", sim_core::init::py::to_json(v))).collect();
    p.provenance.map_sha256 = st.map_sha256.clone();
    times.push(("population_s".into(), t.elapsed().as_secs_f64()));
    let t = Instant::now();
    let sp = pop::sched::SchedProfile::from_config(&st.config_after).map_err(|e| e.to_string())?;
    let mut sched = pop::sched::generate(&st.world, &p, &sp, st.seed).map_err(|e| e.to_string())?;
    times.push(("schedule_s".into(), t.elapsed().as_secs_f64()));
    let t = Instant::now();
    let cp = pop::cast::CastProfile::from_config(&st.config_after).map_err(|e| e.to_string())?;
    let scen = pop::cast::Scenario::from_config(&st.config_after).map_err(|e| e.to_string())?;
    let ordinary = sched.clone();
    let cast = pop::cast::generate(&st.world, &p, &mut sched, &sp, &cp, &scen, st.seed).map_err(|e| e.to_string())?;
    times.push(("cast_s".into(), t.elapsed().as_secs_f64()));
    let t = Instant::now();
    let kept = cast.clone();
    let s = start::build(&st, &p, &ordinary, &sched, cast).map_err(|e| e.to_string())?;
    drop(ordinary);
    times.push(("start_s".into(), t.elapsed().as_secs_f64()));
    let start_stages: Vec<Value> = s.times.iter().map(|(k, v)| json!({"stage": k, "s": v})).collect();
    let init_rss = measure::peak_rss_mib();
    let t = Instant::now();
    let bad = check::violations(&p, Some(&st.world));
    let sbad = pop::sched::check::violations(&st.world, &p, &sp, &sched);
    let cbad = pop::cast::check::violations(&st.world, &p, &sched, &sp, &cp, &kept);
    let zbad = start::check::violations(&s, &st, &p, &sched, &kept);
    times.push(("checks_s".into(), t.elapsed().as_secs_f64()));
    let t = Instant::now();
    let bytes = s.snapshot.encode("zsim start").map_err(|e| e.to_string())?;
    let tz_sha = sim_core::sha256::hex(&bytes);
    times.push(("encode_s".into(), t.elapsed().as_secs_f64()));
    // each file is checked as read back from where it was written (from memory without -o)
    let written = |path: &Option<String>, bytes: Vec<u8>| -> Result<Vec<u8>, String> {
        match path {
            Some(o) => {
                std::fs::write(o, &bytes).map_err(|e| format!("{o}: {e}"))?;
                drop(bytes);
                std::fs::read(o).map_err(|e| format!("{o}: {e}"))
            }
            None => Ok(bytes),
        }
    };
    let tickzero_bytes = bytes.len();
    let bytes = written(&out, bytes)?;
    let t = Instant::now();
    let tz_ok = sim_core::sha256::hex(&bytes) == tz_sha;
    let back = sim_core::fixture::Fixture::parse(bytes)
        .and_then(|fx| sim_core::state::Snapshot::from_fixture(&fx))
        .map_err(|e| format!("the tick-zero file does not read back: {e}"))?;
    let tz_ok = tz_ok && back.sim == s.snapshot.sim && back.meta.events == s.snapshot.meta.events;
    drop(back);
    times.push(("decode_s".into(), t.elapsed().as_secs_f64()));
    let native_bytes = start::file::encode(&p, &sched, &kept, &s.native, &tz_sha);
    let native_sha = sim_core::sha256::hex(&native_bytes);
    let native_len = native_bytes.len();
    let native_bytes = written(&native_out, native_bytes)?;
    let native_ok = sim_core::sha256::hex(&native_bytes) == native_sha
        && match start::file::decode(native_bytes) {
            Ok((bp, bs, bc, bn)) => {
                pop::file::structure_hash(&bp) == pop::file::structure_hash(&p)
                    && bs == sched
                    && bc == kept
                    && bn == s.native
            }
            Err(_) => false,
        };
    // the snapshot is still what was written once the companion is written too
    let tz_kept = match &out {
        Some(o) => std::fs::read(o).is_ok_and(|b| sim_core::sha256::hex(&b) == tz_sha),
        None => true,
    };
    let roundtrip = tz_ok && native_ok && tz_kept;
    let span = measure::since(m0);
    let mut v = Map::new();
    v.insert("tickzero_sha256".into(), json!(tz_sha));
    v.insert("native_sha256".into(), json!(native_sha));
    v.insert("structure_sha256".into(), pop::file::logical_header(&p)["structure_sha256"].clone());
    v.insert("schedule_sha256".into(), json!(pop::sched::file::hash(&sched)));
    v.insert("cast_sha256".into(), json!(pop::cast::file::hash(&kept)));
    v.insert("roundtrip".into(), json!(roundtrip));
    v.insert(
        "violations".into(),
        json!({"roster": bad.len(), "schedule": sbad.len(), "cast": cbad.len(), "start": zbad.len()}),
    );
    let first: Vec<&String> = bad.iter().chain(&sbad).chain(&cbad).chain(&zbad).take(10).collect();
    if !first.is_empty() {
        v.insert("first_violations".into(), json!(first));
    }
    v.insert("summary".into(), start::report::summary(&s, &kept));
    if !named.is_empty() {
        let mut d = vec![];
        for &h in &named {
            if h as usize >= p.households.len() {
                return Err(format!("--households: no household {h}"));
            }
            d.push(start::report::trace(&s, &p, h));
        }
        v.insert("households".into(), json!(d));
    }
    if exceptions > 0 {
        let hs = start::report::exception_households(&s, &p, &sched);
        let d: Vec<String> =
            hs.iter().take(exceptions).map(|&h| start::report::week_trace(&s, &p, &sched, h)).collect();
        v.insert("exception_households".into(), json!(d));
    }
    if let Some(o) = &out {
        v.insert("out".into(), json!(o));
    }
    if let Some(o) = &native_out {
        v.insert("native".into(), json!(o));
    }
    let times: Map<String, Value> = times.into_iter().map(|(k, x)| (k, json!(x))).collect();
    v.insert(
        "run".into(),
        json!({"times_s": times, "start_stages": start_stages, "total": span.json(),
               "peak_rss_mib": measure::peak_rss_mib(), "init_peak_rss_mib": init_rss,
               "tickzero_bytes": tickzero_bytes, "native_bytes": native_len}),
    );
    println!("{}", Value::Object(v));
    Ok(if bad.is_empty() && sbad.is_empty() && cbad.is_empty() && zbad.is_empty() && roundtrip { 0 } else { 1 })
}

/// Where a run's weekly plans companion may be: the input's folder, and the file names to try
/// there in order (the one an earlier save recorded, `STEM.native.zsfx`, `native.zsfx`).
/// Does `path` hold a start companion (whatever it is called)? Read only when it exists.
fn is_companion_file(path: &str) -> bool {
    match std::fs::read(path) {
        Ok(bytes) => sim_core::fixture::Fixture::parse(bytes).is_ok_and(|fx| fx.header.get("start").is_some()),
        Err(_) => false,
    }
}

fn companion_candidates(from: &str, run: &sim_core::tick::Run) -> (std::path::PathBuf, Vec<String>) {
    let p = std::path::Path::new(from);
    let dir = p.parent().filter(|x| !x.as_os_str().is_empty()).unwrap_or(std::path::Path::new(".")).to_path_buf();
    let stem = p.file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
    let mut names = vec![];
    if let Some((_, f)) = run.plans_link() {
        if !f.is_empty() {
            names.push(f);
        }
    }
    names.push(format!("{stem}.native.zsfx"));
    names.push("native.zsfx".into());
    (dir, names)
}

/// Find the weekly plans companion of a run next to its input: the file an earlier save of the
/// run followed, else `STEM.native.zsfx` or `native.zsfx`. Each candidate must belong to the run
/// (checked by `attach_plans`); none found is an error, never a generic schedule.
fn find_companion(from: &str, run: &sim_core::tick::Run) -> Result<String, String> {
    let (dir, names) = companion_candidates(from, run);
    for n in &names {
        let c = dir.join(n);
        if c.is_file() {
            return Ok(c.to_string_lossy().to_string());
        }
    }
    let want = match run.plans_link() {
        Some((sha, _)) => format!("the companion with SHA-256 {sha}"),
        None => format!("the companion written with tick-zero {}", run.lineage().unwrap_or("(unrecorded)")),
    };
    Err(format!(
        "step: routines need this run's weekly plans: pass --native FILE ({want}; looked for {names:?} in {})",
        dir.display()
    ))
}

/// `zsim step FROM.zsfx --ticks N [-o OUT.zsfx] [--through world|fields|undead|perceive|refuge|routine|decide|walk|traffic|ongoing|encounters|turning|evacuation|needs|social|interiors|day]
/// [--native PLANS.zsfx] [--trace-household H] [--quiet]`: the
/// stage harness. Runs the ported stages of `Sim.step` in order up to `--through` (default
/// `world`, C1: the scratch reset and `_world_events`; `fields`, C2: also `_emit` and the sound,
/// light and moan fields; `undead`, C3: also the dead, the wall sweep, specials, the recount,
/// building pressure and hordes) on a tick-zero snapshot, advancing the clock where `Sim.step` does; the
/// output records the ticks as partial. Prints the per-tick stage reports with per-stage
/// times, hashes and timings.
fn cmd_step(args: &[String]) -> Result<u8, String> {
    use sim_core::tick;
    let args: Vec<String> = args.iter().map(|x| if x == "-o" { "--out".to_string() } else { x.clone() }).collect();
    let a = parse(&args, &["quiet"]);
    let from = a.pos.first().ok_or("step: which snapshot?")?;
    let ticks: i64 = a.num("ticks")?.ok_or("step: --ticks N")?;
    if ticks < 0 {
        return Err("step: --ticks must be 0 or more".into());
    }
    let through = a.opts.get("through").map(String::as_str).unwrap_or("world");
    let k = tick::STAGES
        .iter()
        .position(|s| *s == through)
        .ok_or(format!("step: --through {through:?}: ported stages are {:?}", tick::STAGES))?;
    let quiet = a.flags.iter().any(|f| f == "quiet");
    let t = Instant::now();
    let in_bytes = std::fs::read(from).map_err(|e| format!("{from}: {e}"))?;
    let in_sha = sim_core::sha256::hex(&in_bytes);
    let snap = sim_core::fixture::Fixture::parse(in_bytes)
        .and_then(|fx| sim_core::state::Snapshot::from_fixture(&fx))
        .map_err(|e| format!("{from}: {e}"))?;
    let read_s = t.elapsed().as_secs_f64();
    let t0 = snap.sim.tick;
    let mut run = tick::Run::new(snap).map_err(|e| e.to_string())?;
    run.note_source(&in_sha);
    // the plans are immutable campaign data: never write a save over them, under any name or
    // link (legacy or native input alike), and never over any file that is a start companion
    if let Some(o) = a.opts.get("out") {
        let (dir, names) = companion_candidates(from, &run);
        let given = a.opts.get("native").cloned();
        for c in names.iter().map(|n| dir.join(n).to_string_lossy().to_string()).chain(given) {
            if (std::path::Path::new(&c).exists() || a.opts.get("native") == Some(&c)) && same_destination(o, &c) {
                return Err(format!("step: -o {o} is the weekly plans file {c}; nothing written"));
            }
        }
        if is_companion_file(o) {
            return Err(format!("step: -o {o} is a weekly plans file (a start companion); nothing written"));
        }
    }
    // routines follow the start's weekly plans: the companion given, or found next to the input
    let mut plans_info = Value::Null;
    if k >= 5 && run.is_native_start() {
        let t = Instant::now();
        let (path, how) = match a.opts.get("native") {
            Some(f) => (f.clone(), "given"),
            None => (find_companion(from, &run)?, "found"),
        };
        // the plans are immutable campaign data: never write the save over them (any alias)
        if let Some(o) = a.opts.get("out") {
            if same_destination(o, &path) {
                return Err(format!("step: -o {o} is the weekly plans file {path}; nothing written"));
            }
        }
        let bytes = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
        let name = std::path::Path::new(&path).file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
        let plans = tick::routine::Plans::read(bytes, &name).map_err(|e| format!("{path}: {e}"))?;
        let sha = plans.sha256.clone();
        run.attach_plans(plans).map_err(|e| format!("{path}: {e}"))?;
        plans_info = json!({"file": path, "sha256": sha, "resolved": how, "read_s": t.elapsed().as_secs_f64()});
    } else if a.opts.contains_key("native") && k < 5 {
        return Err("step: --native is read by the routine stage (--through routine)".into());
    }
    let t = Instant::now();
    let mut reports = vec![];
    let mut reach = None;
    let mut stage_s = vec![0.0f64; k + 1];
    // --trace-person P: what reaches P's cell after each fields stage (ticks where anything does)
    let trace_p: Option<usize> = a.num("trace-person")?;
    if trace_p.is_some() && k < 1 {
        return Err("step: --trace-person needs --through fields".into());
    }
    let mut traces = vec![];
    // --trace-zombie Z: one of the undead after each undead stage (what lured it, where it went)
    let trace_z: Option<usize> = a.num("trace-zombie")?;
    if trace_z.is_some() && k < 2 {
        return Err("step: --trace-zombie needs --through undead".into());
    }
    let mut ztraces = vec![];
    // --trace-resident P: what P knows, and how, after each perception stage
    let trace_r: Option<usize> = a.num("trace-resident")?;
    if trace_r.is_some() && k < 3 {
        return Err("step: --trace-resident needs --through perceive".into());
    }
    if let Some(p) = trace_r {
        if p >= run.sim().H.n as usize {
            return Err(format!("step: --trace-resident {p}: no such person"));
        }
    }
    let mut rtraces = vec![];
    // --trace-household H: one household through each routine stage
    let trace_h: Option<usize> = a.num("trace-household")?;
    if trace_h.is_some() && k < 5 {
        return Err("step: --trace-household needs --through routine".into());
    }
    if let Some(hh) = trace_h {
        run.household_trace(hh).map_err(|e| format!("step: --trace-household {hh}: {e}"))?;
    }
    let mut htraces = vec![];
    for _ in 0..ticks {
        let ts = Instant::now();
        let r = run.world_stage().map_err(|e| e.to_string())?;
        stage_s[0] += ts.elapsed().as_secs_f64();
        if reach.is_none() && run.sim().alert_tick == run.sim().tick {
            reach = Some(run.alert_reach());
        }
        let mut rs = vec![r];
        if k >= 1 {
            let ts = Instant::now();
            rs.push(run.fields_stage().map_err(|e| e.to_string())?);
            stage_s[1] += ts.elapsed().as_secs_f64();
            if let Some(p) = trace_p {
                if p >= run.sim().H.n as usize {
                    return Err(format!("step: --trace-person {p}: no such person"));
                }
                let t = run.sound_trace(p);
                if t["reaching"].as_u64().unwrap_or(0) > 0 {
                    traces.push(t);
                }
            }
        }
        if k >= 2 {
            let ts = Instant::now();
            rs.push(run.undead_stage().map_err(|e| e.to_string())?);
            stage_s[2] += ts.elapsed().as_secs_f64();
            if let Some(z) = trace_z {
                ztraces.push(run.zombie_trace(z).map_err(|e| e.to_string())?);
            }
        }
        if k >= 3 {
            let ts = Instant::now();
            rs.push(run.perceive_stage().map_err(|e| e.to_string())?);
            stage_s[3] += ts.elapsed().as_secs_f64();
        }
        if k >= 4 {
            let ts = Instant::now();
            rs.push(run.refuge_stage().map_err(|e| e.to_string())?);
            stage_s[4] += ts.elapsed().as_secs_f64();
        }
        if k >= 5 {
            let ts = Instant::now();
            rs.push(run.routine_stage().map_err(|e| e.to_string())?);
            stage_s[5] += ts.elapsed().as_secs_f64();
            if let Some(hh) = trace_h {
                htraces.push(run.household_trace(hh).map_err(|e| e.to_string())?);
            }
        }
        if k >= 6 {
            let ts = Instant::now();
            rs.push(run.decide_stage().map_err(|e| e.to_string())?);
            stage_s[6] += ts.elapsed().as_secs_f64();
        }
        if k >= 7 {
            let ts = Instant::now();
            rs.push(run.walk_stage().map_err(|e| e.to_string())?);
            stage_s[7] += ts.elapsed().as_secs_f64();
        }
        if k >= 8 {
            let ts = Instant::now();
            rs.push(run.traffic_stage().map_err(|e| e.to_string())?);
            stage_s[8] += ts.elapsed().as_secs_f64();
        }
        if k >= 9 {
            let ts = Instant::now();
            rs.push(run.ongoing_stage().map_err(|e| e.to_string())?);
            stage_s[9] += ts.elapsed().as_secs_f64();
        }
        if k >= 10 {
            let ts = Instant::now();
            rs.push(run.encounters_stage().map_err(|e| e.to_string())?);
            stage_s[10] += ts.elapsed().as_secs_f64();
        }
        if k >= 11 {
            let ts = Instant::now();
            rs.push(run.turning_stage().map_err(|e| e.to_string())?);
            stage_s[11] += ts.elapsed().as_secs_f64();
        }
        if k >= 12 {
            let ts = Instant::now();
            rs.push(run.evacuation_stage().map_err(|e| e.to_string())?);
            stage_s[12] += ts.elapsed().as_secs_f64();
        }
        if k >= 13 {
            let ts = Instant::now();
            rs.push(run.needs_stage().map_err(|e| e.to_string())?);
            stage_s[13] += ts.elapsed().as_secs_f64();
        }
        if k >= 14 {
            let ts = Instant::now();
            rs.push(run.social_stage().map_err(|e| e.to_string())?);
            stage_s[14] += ts.elapsed().as_secs_f64();
        }
        if k >= 15 {
            let ts = Instant::now();
            rs.push(run.interiors_stage().map_err(|e| e.to_string())?);
            stage_s[15] += ts.elapsed().as_secs_f64();
        }
        if k >= 3 {
            if let Some(p) = trace_r {
                rtraces.push(run.person_trace(p));
            }
        }
        if k >= 16 {
            let ts = Instant::now();
            rs.push(run.day_stage().map_err(|e| e.to_string())?);
            stage_s[16] += ts.elapsed().as_secs_f64();
        } else {
            run.close_partial_tick();
        }
        reports.extend(rs.into_iter().filter(|r| !r.events.is_empty() || !r.changes.is_empty()));
        if k >= 16 && run.over().map_err(|e| e.to_string())? {
            break;
        }
    }
    let step_s = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let bytes = run.snapshot().encode("zsim step").map_err(|e| e.to_string())?;
    let encode_s = t.elapsed().as_secs_f64();
    let sha = sim_core::sha256::hex(&bytes);
    if let Some(o) = a.opts.get("out") {
        std::fs::write(o, &bytes).map_err(|e| format!("{o}: {e}"))?;
    }
    let mut v = Map::new();
    v.insert("from_tick".into(), json!(t0));
    v.insert("tick".into(), json!(run.sim().tick));
    // this invocation's partial ticks, and all of them since tick zero (resumed runs included)
    v.insert("partial_ticks".into(), json!(run.partial.len()));
    v.insert("partial_ticks_total".into(), json!(run.partial_total()));
    // work left for a later milestone (deferred actions), since tick zero
    v.insert("deferred_work".into(), json!(run.deferred));
    if let Some((t, secs, c)) = run.refuge_naming {
        v.insert(
            "refuge_naming".into(),
            json!({"tick": t, "ms": secs * 1000.0, "candidates": c.candidates, "people_checked": c.people_checked}),
        );
    }
    v.insert("stages".into(), json!(&tick::STAGES[..=k]));
    let st: Map<String, Value> =
        tick::STAGES[..=k].iter().zip(&stage_s).map(|(n, s)| (n.to_string(), json!(s))).collect();
    v.insert("stage_s".into(), Value::Object(st));
    v.insert("sha256".into(), json!(sha));
    v.insert("rng_util".into(), json!(format!("{:?}", sim_core::rng::Pcg64::from(run.sim().util.rng))));
    let evs: Vec<&String> = reports.iter().flat_map(|r| &r.events).collect();
    v.insert("events".into(), json!(evs));
    if let Some(x) = reach {
        v.insert("alert_reach".into(), x);
    }
    if trace_p.is_some() {
        v.insert("sound_trace".into(), json!(traces));
    }
    if trace_z.is_some() {
        v.insert("zombie_trace".into(), json!(ztraces));
    }
    if trace_r.is_some() {
        v.insert("resident_trace".into(), json!(rtraces));
    }
    if trace_h.is_some() {
        v.insert("household_trace".into(), json!(htraces));
    }
    if !plans_info.is_null() {
        v.insert("native_plans".into(), plans_info);
    }
    if !quiet {
        let rs: Vec<Value> = reports
            .iter()
            .map(|r| json!({"tick": r.tick, "stage": r.stage, "events": r.events, "changes": r.changes}))
            .collect();
        v.insert("reports".into(), json!(rs));
    }
    v.insert(
        "run".into(),
        json!({"read_s": read_s, "step_s": step_s, "encode_s": encode_s,
               "per_tick_ms": if ticks > 0 { step_s * 1000.0 / ticks as f64 } else { 0.0 },
               "peak_rss_mib": measure::peak_rss_mib()}),
    );
    println!("{}", Value::Object(v));
    Ok(0)
}
