//! `zsim run` and `zsim saves`: a run played in its own folder (sim-core `save`), stopped and
//! carried on at will. What a phone app does with the same calls, from a command line.

use std::io::Write;
use std::path::Path;
use std::time::Instant;

use serde_json::{json, Value};
use sim_core::observe::{Lens, Observer};
use sim_core::save::{self, Checkpoint, Restored, SaveError, Store};
use sim_core::tick::Run;

use crate::export::Beside;
use crate::measure;

fn say(e: SaveError) -> String {
    e.to_string()
}

fn show(c: &Checkpoint) -> Value {
    json!({"seq": c.seq, "parent": c.parent, "name": c.name, "tick": c.tick, "day": c.day,
           "time": format!("{:02}:{:02}", c.minute as i64 / 60, c.minute as i64 % 60),
           "living": c.living, "infected": c.infected, "dead": c.dead, "escaped": c.escaped,
           "undead": c.undead, "bytes": c.size, "events": c.events(), "history_parts": c.history.len(),
           "saved_at": c.saved_at, "engines": c.engines})
}

/// What a call took, and the most memory it held on top of what was held before it.
fn cost<T>(f: impl FnOnce() -> T) -> (T, f64, f64) {
    let live = measure::live_mib();
    let m = measure::now();
    let v = f();
    let s = measure::since(m);
    (v, s.wall_s * 1e3, s.heap_peak_mib - live)
}

/// The saves of a run: (tick, log lines written, ms, MiB held on top of the run and that log).
fn costs(v: &[(i64, usize, f64, f64)]) -> Value {
    let most = |f: fn(&(i64, usize, f64, f64)) -> f64| v.iter().map(f).fold(0.0, f64::max);
    let each: Vec<Value> =
        v.iter().map(|s| json!({"tick": s.0, "log_lines": s.1, "ms": s.2, "extra_mib": s.3})).collect();
    json!({"n": v.len(), "mean_ms": v.iter().map(|s| s.2).sum::<f64>() / v.len().max(1) as f64,
           "max_ms": most(|s| s.2), "max_extra_mib": most(|s| s.3), "each": each})
}

/// What a day of a run cost.
#[derive(Default)]
struct Day {
    ms: Vec<f64>,
    saves: Vec<(f64, f64)>,
}

impl Day {
    fn tick(&mut self, ms: f64) {
        self.ms.push(ms);
    }

    fn save(&mut self, ms: f64, mib: f64) {
        self.saves.push((ms, mib));
    }

    fn write(mut self, to: &Path, dir: &Path, run: &Run) -> Result<(), String> {
        let bytes = |d: &str| -> u64 {
            let all = std::fs::read_dir(dir.join(d)).into_iter().flatten().flatten();
            all.filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum()
        };
        let newest = std::fs::read_dir(dir.join("ck")).into_iter().flatten().flatten().map(|f| f.path()).max();
        let none = Lens { people: false, undead: false, houses: false, events: None, ..Lens::default() };
        let c = Observer::new(run, none).look(run).census;
        self.ms.sort_by(f64::total_cmp);
        let (n, most) = (self.ms.len(), |f: fn(&(f64, f64)) -> f64| self.saves.iter().map(f).fold(0.0, f64::max));
        let line = json!({
            "tick": c.tick, "ticks": n, "ms_per_tick": self.ms.iter().sum::<f64>() / n.max(1) as f64,
            "ms_p95": self.ms.get(n * 95 / 100), "ms_max": self.ms.last(),
            "heap_mib": measure::live_mib(), "rss_mib": measure::rss_mib(), "peak_rss_mib": measure::peak_rss_mib(),
            "save_ms_max": most(|s| s.0), "save_extra_mib_max": most(|s| s.1),
            "save_bytes": newest.and_then(|p| p.metadata().ok()).map(|m| m.len()),
            "history_bytes": bytes("hist"), "saves_bytes": bytes("ck"), "log_lines": run.sim().log.n,
            "everyone": c.to_json(),
        });
        let f = std::fs::OpenOptions::new().create(true).append(true).open(to);
        f.and_then(|mut f| writeln!(f, "{line}")).map_err(|e| format!("{}: {e}", to.display()))
    }
}

/// `zsim run DIR [--new --config C [--severity NAME] [--set k=v].. [--root R]] [--from SEQ] [--ticks N] [--every N]
/// [--keep N] [--keep-days N] [--save NAME] [--log FILE] [--digest]
/// [--no-record] [--export OUT [--frames N]] [--watch LENS] [--daily FILE]`: make a run (`--new`) or
/// open the one in DIR as it was last saved (or at save SEQ), play N ticks with a checkpoint
/// every `--every` ticks (0: none on the way), save at the end, and print what happened as JSON.
/// `--log` writes the whole log since the start there; `--digest` adds what the state is, for
/// comparing two runs; `--no-record` leaves out what `zsim history` needs beyond the log.
/// `--export`, of a run watched from its start, writes the folder the Python viewer opens, which
/// can follow it while it is played (`export.rs`). `--watch` prints an update a line, seen through
/// a lens in JSON (sim-core `observe`); neither changes anything. `--daily` adds a line to a file
/// each midnight: what the day cost in time, memory and disk, and how everyone fared.
pub fn cmd_run(args: &[String]) -> Result<u8, String> {
    let mut a = args.iter();
    let (mut dir, mut new, mut digest, mut record) = (None, false, false, true);
    let (mut config, mut sets, mut root) = (None, vec![], ".".to_string());
    let mut severity = None;
    let (mut from, mut ticks, mut name, mut log) = (None, 0i64, None, None);
    let (mut export, mut frames, mut watch) = (None, 1, vec![]);
    let mut daily = None;
    let mut policy = save::Policy::default();
    while let Some(x) = a.next() {
        let mut val = || a.next().cloned().ok_or(format!("run: {x} needs a value"));
        let int = |v: String| v.parse::<i64>().ok().filter(|n| *n >= 0).ok_or(format!("run: {x}: not a number: {v}"));
        match x.as_str() {
            "--new" => new = true,
            "--digest" => digest = true,
            "--no-record" => record = false,
            "--config" => config = Some(val()?),
            "--set" => sets.push(val()?),
            "--severity" => severity = Some(val()?),
            "--root" => root = val()?,
            "--from" => from = Some(int(val()?)? as u64),
            "--ticks" => ticks = int(val()?)?,
            "--every" => policy.every = int(val()?)?,
            "--keep" => policy.keep = int(val()?)? as usize,
            "--keep-days" => policy.keep_days = int(val()?)? as usize,
            "--save" => name = Some(val()?),
            "--log" => log = Some(val()?),
            "--export" => export = Some(val()?),
            "--frames" => frames = int(val()?)?,
            "--daily" => daily = Some(val()?),
            "--watch" => {
                let q = serde_json::from_str(&val()?).map_err(|e| format!("--watch: {e}"))?;
                watch.push(Lens::from_json(&q).map_err(|e| format!("--watch: {e}"))?);
            }
            s if s.starts_with('-') || dir.is_some() => return Err(format!("run: unknown argument {s:?}")),
            s => dir = Some(s.to_string()),
        }
    }
    let dir = dir.ok_or("run: which folder?")?;
    let dir = Path::new(&dir);
    let t = Instant::now();
    let mut opened = json!({});
    if let Some(s) = &severity {
        let county = config.as_deref().and_then(|c| Path::new(c).file_stem()?.to_str()).unwrap_or_default();
        sets = sim_core::init::severity::with(s, county, sets)?;
    }
    let (mut store, mut run) = if new {
        let (snap, native) = sim_core::start::from_config(Path::new(&root), config.as_deref().map(Path::new), &sets)
            .map_err(|e| e.to_string())?;
        opened["start_s"] = json!(t.elapsed().as_secs_f64());
        Store::create(dir, snap, native).map_err(say)?
    } else {
        let mut store = Store::open(dir).map_err(say)?;
        let Restored { run, from, skipped, lost_history, other_engine } = match from {
            Some(seq) => store.restore(seq),
            None => store.restore_latest(),
        }
        .map_err(say)?;
        let why = |e: &SaveError| e.to_string();
        opened["from"] = from.as_ref().map_or(json!("the start"), show);
        opened["skipped"] = skipped.iter().map(|x| why(&x.1)).collect();
        opened["lost_history"] = lost_history.iter().map(|x| why(&x.1)).collect();
        opened["other_engine"] = json!(other_engine);
        (store, run)
    };
    opened["ms"] = json!(t.elapsed().as_secs_f64() * 1e3);
    opened["peak_rss_mib"] = json!(measure::peak_rss_mib());
    store.policy = policy;
    if !record {
        run.recorder = None;
    }
    let (mut saves, mut failed) = (vec![], vec![]);
    let (mut step_s, mut done) = (0.0, 0);
    let mut eyes: Vec<Observer> = watch.into_iter().map(|l| Observer::new(&run, l)).collect();
    let mut beside = export.map(|to| Beside::new(Path::new(&to), &run, (frames, 0), ticks)).transpose()?;
    let mut watch_s = 0.0;
    let mut day = Day::default();
    while done < ticks && !run.over().map_err(|e| e.to_string())? {
        let t = Instant::now();
        run.run_ticks(1, "day").map_err(|e| e.to_string())?;
        let s = t.elapsed().as_secs_f64();
        step_s += s;
        done += 1;
        day.tick(s * 1e3);
        let t = Instant::now();
        for (k, o) in eyes.iter_mut().enumerate() {
            if let Some(u) = o.after_tick(&run) {
                println!("{}", json!({"lens": k, "update": u.to_json()}));
            }
        }
        beside.as_mut().map_or(Ok(()), |b| b.after_tick(&run))?;
        watch_s += t.elapsed().as_secs_f64();
        let lines = run.snap.meta.events.len();
        let (saved, ms, mib) = cost(|| store.after_tick(&mut run).map(|c| c.is_some()));
        match saved {
            Ok(true) => {
                saves.push((run.sim().tick, lines, ms, mib));
                day.save(ms, mib);
            }
            Ok(false) => {}
            Err(e) => failed.push(e.to_string()), // it plays on, and tries again when next due
        }
        if let Some(f) = daily.as_ref().filter(|_| done == ticks || run.hour() == 0.0) {
            std::mem::take(&mut day).write(Path::new(f), dir, &run)?;
        }
    }
    if name.is_some() || store.head().is_none_or(|h| h.tick != run.sim().tick) {
        let lines = run.snap.meta.events.len();
        let (saved, ms, mib) = cost(|| store.checkpoint(&mut run, name.as_deref()).map(drop));
        saved.map_err(say)?;
        saves.push((run.sim().tick, lines, ms, mib));
    }
    beside.map_or(Ok(()), |b| b.finish(&run))?;
    let head = store.head().expect("just saved");
    if let Some(f) = log {
        let mut w = std::io::BufWriter::new(std::fs::File::create(&f).map_err(|e| format!("{f}: {e}"))?);
        for l in store.log(head, i64::MIN, i64::MAX).map_err(say)? {
            writeln!(w, "{l}").map_err(|e| format!("{f}: {e}"))?;
        }
        w.flush().map_err(|e| format!("{f}: {e}"))?;
    }
    let mut out = json!({
        "opened": opened, "ticks": done, "tick": run.sim().tick,
        "ms_per_tick": step_s * 1e3 / done.max(1) as f64, "watch_ms_per_tick": watch_s * 1e3 / done.max(1) as f64,
        "saves": costs(&saves), "failed_saves": failed,
        "head": show(head), "peak_rss_mib": measure::peak_rss_mib(),
    });
    if digest {
        out["digest"] = json!(save::digest(run.snapshot()).map_err(|e| e.to_string())?);
    }
    println!("{out}");
    Ok(0)
}

/// `zsim saves DIR [--check] [--delete SEQ]`: the run's saves, oldest first. `--check` reads each
/// one through: its state, as a restore would, and every line of its history, which a restore
/// does not. Exit 1 if a save cannot be played or a part of its history cannot be read.
pub fn cmd_saves(args: &[String]) -> Result<u8, String> {
    let (mut dir, mut check, mut delete) = (None, false, None);
    let mut a = args.iter();
    while let Some(x) = a.next() {
        match x.as_str() {
            "--check" => check = true,
            "--delete" => {
                let v = a.next().ok_or("saves: --delete needs a number")?;
                delete = Some(v.parse::<u64>().map_err(|e| format!("--delete {v}: {e}"))?);
            }
            s if s.starts_with('-') || dir.is_some() => return Err(format!("saves: unknown argument {s:?}")),
            s => dir = Some(s.to_string()),
        }
    }
    let dir = dir.ok_or("saves: which folder?")?;
    if let Some(seq) = delete {
        Store::open(Path::new(&dir)).and_then(|mut s| s.delete(seq)).map_err(say)?;
    }
    let mut store = Store::open_read_only(Path::new(&dir)).map_err(say)?;
    let mut bad = 0;
    let mut out = vec![];
    // saves share most of their history: each file is read once. The file, not what is in it: two
    // branches can each have their own copy of the same lines
    let mut read = std::collections::BTreeMap::<(String, String), Option<String>>::new();
    for (f, c) in store.list().map_err(say)? {
        let c = c.and_then(|c| if check { store.restore(c.seq).map(|_| c) } else { Ok(c) });
        out.push(match c {
            Ok(c) => {
                let mut v = show(&c);
                if check {
                    let mut lost = vec![];
                    for p in &c.history {
                        let look = || store.check_history([p]).pop().map(|x| x.1.to_string());
                        lost.extend(read.entry((p.file.clone(), p.id.clone())).or_insert_with(look).clone());
                    }
                    bad += usize::from(!lost.is_empty());
                    v["lost_history"] = json!(lost);
                }
                v
            }
            Err(e) => {
                bad += 1;
                json!({"file": f.display().to_string(), "error": e.to_string()})
            }
        });
    }
    println!("{}", json!({"saves": out}));
    Ok(u8::from(bad > 0))
}

/// `zsim save-bench DIR [--repeat N]`: what saving and restoring the run's latest state costs, in
/// time and in memory held on top of the run itself, here and as a `.zsfx` snapshot. Leaves the
/// run's saves as they were.
pub fn cmd_save_bench(args: &[String]) -> Result<u8, String> {
    let dir = args.first().ok_or("save-bench: which folder?")?;
    let n: usize = match args.get(1).map(String::as_str) {
        None => 5,
        Some("--repeat") => args.get(2).and_then(|v| v.parse().ok()).ok_or("save-bench: --repeat N")?,
        Some(x) => return Err(format!("save-bench: unknown argument {x:?}")),
    };
    let mut store = Store::open(Path::new(dir)).map_err(say)?;
    store.policy.keep = usize::MAX;
    let base = measure::live_mib();
    let mut mean = std::collections::BTreeMap::<&str, (f64, f64)>::new();
    let mut note = |what, (ms, mib): (f64, f64)| {
        let e = mean.entry(what).or_insert((0.0, 0.0));
        (e.0, e.1) = (e.0 + ms / n as f64, e.1.max(mib));
    };
    let (mut bytes, mut old_bytes, mut run_mib) = (0, 0, 0.0);
    for _ in 0..n {
        let (r, t, m) = cost(|| store.restore_latest());
        let mut run = r.map_err(say)?.run;
        run_mib = measure::live_mib() - base;
        note("restore", (t, m - run_mib));
        let (c, t, m) = cost(|| store.checkpoint(&mut run, Some("bench")).cloned());
        let c = c.map_err(say)?;
        note("save", (t, m));
        store.delete(c.seq).map_err(say)?;
        bytes = c.size;
        let (b, t, m) = cost(|| run.snapshot().encode("bench"));
        let b = b.map_err(|e| e.to_string())?;
        old_bytes = b.len();
        note("zsfx_encode", (t, m));
        drop(run);
        let live = measure::live_mib();
        let read = || sim_core::fixture::Fixture::parse(b).and_then(|f| sim_core::state::Snapshot::from_fixture(&f));
        let (s, t, m) = cost(read);
        s.map_err(|e| e.to_string())?;
        note("zsfx_decode", (t, m + live - base));
    }
    let costs: serde_json::Map<String, Value> =
        mean.into_iter().map(|(k, v)| (k.into(), json!({"mean_ms": v.0, "extra_mib": v.1}))).collect();
    println!("{}", json!({"run_mib": run_mib, "bytes": bytes, "zsfx_bytes": old_bytes, "costs": costs}));
    Ok(0)
}
