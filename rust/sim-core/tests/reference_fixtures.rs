//! The Rust router against the Python router's recorded answers (tests/phase3/routing/).
//!
//! Every edge-case fixture is replayed at every cache size, with both tree stores: the answers
//! must be the recorded ones exactly, and at the recorded cache size so must the number of
//! searches each call ran. Then a negative control: changed answers must be caught.

use std::path::{Path, PathBuf};

use sim_core::fixture::Fixture;
use sim_core::replay::{self, Mode, Options, Trace};
use sim_core::roads::Roads;
use sim_core::router::{Answer, TreeStore};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixtures() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(repo().join("tests/phase3/routing"))
        .expect("tests/phase3/routing")
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "zsfx"))
        .collect();
    v.sort();
    assert!(v.len() >= 20, "expected the edge-case fixtures, found {}", v.len());
    v
}

fn load(p: &Path) -> Trace {
    Trace::load(&Fixture::open(p).unwrap()).unwrap()
}

fn opts(cache: usize, store: TreeStore, mode: Mode) -> Options {
    Options { cache, store, from_tick: None, mode, check: true }
}

#[test]
fn graphs_are_scipys() {
    for p in fixtures() {
        let t = load(&p);
        let r = t.router(0, TreeStore::Compact).unwrap();
        assert!(r.graphs().0 == &t.drive_csr, "{}: driving graph differs", p.display());
        assert!(r.graphs().1 == &t.walk_csr, "{}: walking graph differs", p.display());
    }
}

#[test]
fn answers_and_search_counts_match_python() {
    for p in fixtures() {
        let t = load(&p);
        for cache in [0, 1, 150, 2500] {
            for store in [TreeStore::Compact, TreeStore::Dense] {
                let mut r = t.router(cache, store).unwrap();
                let out = replay::replay(&t, &mut r, &opts(cache, store, Mode::OneByOne));
                assert!(
                    out.first_mismatch.is_none(),
                    "{} cache {cache} {store:?}: {:?}",
                    p.display(),
                    out.first_mismatch
                );
                if cache == t.cache_capacity {
                    assert!(out.search_counts_checked);
                    assert_eq!(out.first_search_count_mismatch, None, "{} cache {cache} {store:?}", p.display());
                }
            }
        }
    }
}

#[test]
fn batched_answers_match_python() {
    for p in fixtures() {
        let t = load(&p);
        let mut r = t.router(0, TreeStore::Compact).unwrap();
        let out = replay::replay(&t, &mut r, &opts(0, TreeStore::Compact, Mode::Batched));
        assert!(out.first_mismatch.is_none(), "{}: {:?}", p.display(), out.first_mismatch);
    }
}

/// The comparison must catch a changed route, a changed distance and a changed search count.
#[test]
fn negative_control_changed_answers_are_caught() {
    let t0 = load(&repo().join("tests/phase3/routing/grid_ties_c150.zsfx"));
    let paths: Vec<usize> = (0..t0.op.len()).filter(|&k| t0.op[k] == replay::OP_PATH && t0.path_len[k] > 2).collect();
    let dists: Vec<usize> =
        (0..t0.op.len()).filter(|&k| t0.op[k] == replay::OP_DISTANCE && t0.dist[k].is_finite()).collect();
    assert!(!paths.is_empty() && !dists.is_empty());

    // one node of one recorded route moved to a neighbour's id
    let mut t = load(&repo().join("tests/phase3/routing/grid_ties_c150.zsfx"));
    let k = paths[paths.len() / 2];
    let i = t.path_off[k] as usize + 1;
    t.path_nodes[i] += 1;
    let mut r = t.router(150, TreeStore::Compact).unwrap();
    let m = replay::replay(&t, &mut r, &opts(150, TreeStore::Compact, Mode::OneByOne)).first_mismatch;
    let m = m.expect("a changed route must be reported");
    assert_eq!(m.op, k);
    assert!(matches!(m.got, Some(Answer::Path(Some(_)))));

    // a distance one unit in the last place off
    let mut t = load(&repo().join("tests/phase3/routing/grid_ties_c150.zsfx"));
    let k = dists[0];
    t.dist[k] = f32::from_bits(t.dist[k].to_bits() + 1);
    let mut r = t.router(150, TreeStore::Compact).unwrap();
    let m = replay::replay(&t, &mut r, &opts(150, TreeStore::Compact, Mode::OneByOne)).first_mismatch;
    assert_eq!(m.expect("a changed distance must be reported").op, k);

    // a call recorded as running one more search than it does
    let mut t = load(&repo().join("tests/phase3/routing/grid_ties_c150.zsfx"));
    let k = paths[0];
    t.searches[k] += 1;
    let mut r = t.router(150, TreeStore::Compact).unwrap();
    let out = replay::replay(&t, &mut r, &opts(150, TreeStore::Compact, Mode::OneByOne));
    assert_eq!(out.first_search_count_mismatch.map(|m| m.0), Some(k));
}

/// The county maps read in Rust: the router's inputs, sizes as Python reports them.
#[test]
fn county_maps_load() {
    let r = Roads::load_map(repo().join("maps/navarro")).unwrap();
    assert_eq!((r.n_nodes(), r.n_edges()), (26_943, 58_306));
    let rep = r.report();
    assert_eq!((rep.duplicate_edges, rep.self_loops, rep.zero_length_edges), (0, 0, 0));
    let e = Roads::load_map(repo().join("maps/navarro_east")).unwrap();
    assert!(e.n_nodes() > 0 && e.n_edges() > 0);
}

/// Straight-line distances, which decide how far walking searches reach, are Python's to the bit.
#[test]
fn hypot_matches_python() {
    let fx = Fixture::open(repo().join("tests/phase3/hypot_navarro_4096.zsfx")).unwrap();
    let (dx, dy, want) = (fx.f32s("dx").unwrap(), fx.f32s("dy").unwrap(), fx.f64s("hypot").unwrap());
    for i in 0..dx.len() {
        let got = sim_core::router::hypot(dx[i] as f64, dy[i] as f64);
        assert_eq!(got.to_bits(), want[i].to_bits(), "pair {i}: {} {}", dx[i], dy[i]);
    }
}

/// A fixture naming an unknown call, or a node or path outside the graph, is refused.
#[test]
fn malformed_traces_are_refused() {
    let path = repo().join("tests/phase3/routing/closures_c150.zsfx");
    let t = load(&path);
    assert!(t.validate().is_ok());
    let k = (0..t.op.len()).find(|&k| t.op[k] == replay::OP_PATH && t.path_len[k] > 0).unwrap();
    let mut bad = load(&path);
    bad.op[k] = 5;
    assert!(bad.validate().is_err(), "unknown op");
    let mut bad = load(&path);
    bad.a[k] = bad.roads.n_nodes() as i32;
    assert!(bad.validate().is_err(), "node out of range");
    let mut bad = load(&path);
    bad.b[k] = -1;
    assert!(bad.validate().is_err(), "negative node");
    let mut bad = load(&path);
    bad.path_off[k] = bad.path_nodes.len() as i64;
    assert!(bad.validate().is_err(), "path past the end");
}
