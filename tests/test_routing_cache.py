"""The route cache: any size gives the same answers; only time and memory change."""
from __future__ import annotations

import gzip
import pickle

import numpy as np
import pytest
from scipy.sparse.csgraph import dijkstra

from zombiesim import checkpoint
from zombiesim.config import load_config
from zombiesim.sim import Sim
from zombiesim.world import Router, routing_cache_size

SMALL = ["county.population=6000", "run.snapshot_every_ticks=0", "run.progress_every_ticks=0", "strain.enabled=false"]


@pytest.fixture(scope="module")
def sim():
    return Sim(load_config(None, SMALL), verbose=False)


def _trips(world, n=120, seed=3):
    """Trips that come back to the same few destinations, so a small cache both hits and evicts."""
    rng = np.random.default_rng(seed)
    dests = rng.integers(0, world.n_nodes, 12)
    return [(int(rng.integers(0, world.n_nodes)), int(dests[rng.integers(0, len(dests))]), bool(rng.random() < 0.5))
            for _ in range(n)]


def _truth(r: Router, src, dest, drive):
    """Uncached, whole-map Dijkstra on the router's current graph."""
    g = r.g_drive_rev if drive else r.g_walk_rev
    d = dijkstra(g, directed=True, indices=dest)
    return float(np.float32(d[src]))


def _answers(r: Router, trips):
    return [(r.path(s, d, drive), r.distance(s, d, drive)) for s, d, drive in trips]


@pytest.mark.parametrize("size", [0, 1, 150, 2500])
def test_every_cache_size_gives_the_same_paths_and_distances(sim, size):
    trips = _trips(sim.world)
    ref = _answers(Router(sim.world, 0), trips)
    r = Router(sim.world, size)
    got = _answers(r, trips)
    assert got == ref
    assert len(r._cache) <= size
    for (s, d, drive), (_, dist) in zip(trips[:20], got[:20]):
        assert dist == pytest.approx(_truth(r, s, d, drive), rel=1e-6) or not np.isfinite(dist)
    # a road closes on a path in use: every size sees it at once
    s, d, drive = next(t for t, (p, _) in zip(trips, ref) if p is not None and len(p) > 3 and t[2])
    p = ref[trips.index((s, d, drive))][0]
    e = sim.world.edge_of[(p[1], p[2])]
    r0 = Router(sim.world, 0)
    r0.set_blocked(e, True)
    r.set_blocked(e, True)
    assert _answers(r, trips) == _answers(r0, trips)
    assert r.path(s, d, drive)[:3] != p[:3] or r.distance(s, d, drive) >= Router.BLOCKED_COST
    r.set_blocked(e, False)
    assert _answers(r, trips) == ref


def test_unreachable_stays_unreachable_at_any_size(sim):
    w = sim.world
    r = Router(w, 1)
    dest = 0
    for e in np.flatnonzero(w.e_v == dest):              # every road into node 0 closed
        r.set_blocked(int(e), True)
    for size in (0, 1, 150):
        r.set_capacity(size)
        for src in (5, 7, 5):
            assert r.path(src, dest, drive=True) is None
            assert r.distance(src, dest, drive=True) >= Router.BLOCKED_COST


def test_a_smaller_cache_trims_at_once_least_recent_first(sim):
    r = Router(sim.world, 10)
    for d in range(10):
        r.distance(100, d, drive=True)
    r.distance(100, 0, drive=True)                       # 0 is now the most recent
    r.set_capacity(3)
    assert list(r._cache) == [(8, True), (9, True), (0, True)]
    r.set_capacity(0)
    assert not r._cache
    r.distance(100, 4, drive=True)
    assert not r._cache                                  # 0 keeps nothing


@pytest.mark.parametrize("bad", [-1, True, False, 1.5, "150", None, float("nan")])
def test_the_setting_must_be_a_whole_number_of_trees(bad):
    with pytest.raises(ValueError):
        routing_cache_size(bad)


def test_the_setting_reaches_the_router():
    assert routing_cache_size(150.0) == 150
    s = Sim(load_config(None, SMALL + ["run.routing_cache_trees=150"]), verbose=False)
    assert s.router.max_cache == 150
    with pytest.raises(ValueError):
        Sim(load_config(None, SMALL + ["run.routing_cache_trees=-3"]), verbose=False)
    cfg = load_config(None, SMALL)
    del cfg.run["routing_cache_trees"]                   # a config from before the setting
    assert Sim(cfg, verbose=False).router.max_cache == 2500


def test_a_resume_can_change_the_cache_size(tmp_path):
    a = Sim(load_config(None, SMALL + ["run.days=1"]), out_dir=tmp_path / "a", verbose=False)
    a.n_ticks = 60
    a.run(checkpoint_days=1)
    assert a.router.max_cache == 2500
    ck = tmp_path / "a" / "checkpoints" / "day_001.pkl.gz"
    _, plain = checkpoint.load(ck)
    assert plain.router.max_cache == 2500
    b = checkpoint.resume(ck, tmp_path / "b", overrides=["run.routing_cache_trees=1"], verbose=False)
    assert b.router.max_cache == 1 and len(b.router._cache) <= 1
    b.log.close()
    # a checkpoint from before the setting: the config lacks it, the router keeps what it had
    with gzip.open(ck, "rb") as f:
        meta, s = pickle.load(f)
    del s.cfg.run["routing_cache_trees"]
    old = tmp_path / "old.pkl.gz"
    with gzip.open(old, "wb") as f:
        pickle.dump((meta, s), f)
    _, s2 = checkpoint.load(old)
    assert s2.router.max_cache == 2500


# ------------------------------------------------------------ checkpoints leave the trees out
def _busy_router(sim, size=150):
    r = Router(sim.world, size)
    _answers(r, _trips(sim.world))
    r.set_blocked(int(np.flatnonzero(sim.world.e_class >= 0)[7]), True)
    _answers(r, _trips(sim.world, seed=4))
    return r


def test_a_saved_router_leaves_its_trees_behind_and_keeps_the_rest(sim):
    r = _busy_router(sim)
    n, keys = len(r._cache), list(r._cache)
    assert n > 0
    r2 = pickle.loads(pickle.dumps(r, protocol=pickle.HIGHEST_PROTOCOL))
    assert list(r._cache) == keys                        # the live one is untouched
    assert len(r2._cache) == 0 and r2.max_cache == r.max_cache and r2.version == r.version
    assert (r2.blocked == r.blocked).all()
    assert r2.w.n_nodes == r.w.n_nodes
    trips = _trips(sim.world, seed=5)
    assert _answers(r2, trips) == _answers(r, trips)
    trees = len(pickle.dumps(r._cache))
    assert len(pickle.dumps(dict(r.__dict__))) - len(pickle.dumps(r)) >= 0.9 * trees   # the old way held the trees


def test_a_save_from_before_still_loads(sim):
    r = _busy_router(sim)
    legacy = dict(r.__dict__)                            # what a save from before this held: the trees, no setting
    legacy.pop("max_cache")
    r3 = Router.__new__(Router)
    r3.__setstate__(legacy)                              # trees and no setting: the trees go, 2,500 kept
    assert len(r3._cache) == 0 and r3.max_cache == 2500
    trips = _trips(sim.world, seed=6)
    assert _answers(r3, trips) == _answers(r, trips)


def test_a_failed_save_leaves_the_live_router_whole(sim, tmp_path):
    s = Sim(load_config(None, SMALL), out_dir=tmp_path / "run", verbose=False)
    for _ in range(30):
        s.step()
    keys = list(s.router._cache)
    assert keys
    s.cannot_pickle = lambda: None                       # a lambda: pickle fails partway through
    with pytest.raises(Exception):
        checkpoint.save(s, tmp_path / "ck.pkl.gz")
    del s.cannot_pickle
    assert list(s.router._cache) == keys and s.log is not None and s.snap is not None
    s.step()
    ck = checkpoint.save(s, tmp_path / "ck2.pkl.gz")
    assert list(s.router._cache)
    _, t = checkpoint.load(ck)
    assert len(t.router._cache) == 0
    s.log.close()
