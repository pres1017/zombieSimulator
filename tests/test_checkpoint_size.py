"""Checkpoints leave out what a load can rebuild, and a loaded run goes on exactly as before.

Each index left out must give the same answers rebuilt (the building and road-node trees, the
edge lookup, the out-edge table, the road graphs with closures, the nearest-road index), and a
run saved and loaded must match the unbroken one in events, state and random generators, also
after a road is closed and a building is broken into (the world's mutations)."""
from __future__ import annotations

import pickle

import numpy as np

from zombiesim import checkpoint, replay
from zombiesim.config import load_config
from zombiesim.sim import Sim
from zombiesim.world import World

SMALL = ["county.population=6000", "run.snapshot_every_ticks=0", "run.progress_every_ticks=0", "strain.enabled=false",
         "run.live_every_ticks=0"]


def _sim(out=None):
    return Sim(load_config(None, SMALL), out_dir=out, verbose=False)


def test_the_world_leaves_its_indexes_out_and_rebuilds_the_same_ones():
    sim = _sim()
    w = sim.world
    w.nearest_road_point(1000.0, 1000.0)                    # the lazy index exists in the live world
    st = pickle.dumps(w, protocol=pickle.HIGHEST_PROTOCOL)
    assert b"RoadIndex" not in st and b"cKDTree" not in st
    w2 = pickle.loads(st)
    q = np.random.default_rng(0).uniform(0, [w.width, w.height], (500, 2))
    for p in q:
        assert list(w2.b_tree.query_ball_point(p, 900)) == list(w.b_tree.query_ball_point(p, 900))
        assert w2.nearest_road_point(*p) == w.nearest_road_point(*p)
    assert np.array_equal(w2.node_tree.query(q, k=8)[1], w.node_tree.query(q, k=8)[1])
    assert list(w2.edge_of.items()) == list(w.edge_of.items())
    assert np.array_equal(w2.out_edges_sorted, w.out_edges_sorted) and np.array_equal(w2.out_ptr, w.out_ptr)
    # an old pickle that holds them loads as it is
    old = dict(w.__dict__)
    w3 = World.__new__(World)
    w3.__setstate__(old)
    assert w3.b_tree is w.b_tree


def test_road_graphs_are_rebuilt_with_closures():
    sim = _sim()
    r = sim.router
    e = int(np.flatnonzero(sim.world.e_class >= 0)[5])
    r.set_blocked(e, True)
    r2 = pickle.loads(pickle.dumps(r, protocol=pickle.HIGHEST_PROTOCOL))
    for g in ("g_drive_rev", "g_walk_rev"):
        a, b = getattr(r, g), getattr(r2, g)
        assert (a != b).nnz == 0 and np.array_equal(a.indices, b.indices) and np.array_equal(a.data, b.data)
    assert r2.blocked[e] and r2.version == r.version


def test_a_reloaded_run_with_a_closed_road_and_a_broken_building_matches_the_unbroken_one(tmp_path):
    def setup(sim):
        w = sim.world
        sim.router.set_blocked(int(w.edge_of[(int(w.e_u[10]), int(w.e_v[10]))]), True)
        b0 = int(w.residences[0])
        sim.b_breached[b0] = True                       # an altered building: broken into, stripped
        w.b["food"][b0] = 0
        sim.gunshot(float(w.b["x"][b0]), float(w.b["y"][b0]), b0)
        for _ in range(30):
            sim.step()
    a = _sim(tmp_path / "a")
    setup(a)
    b = _sim(tmp_path / "b")
    setup(b)
    ck = checkpoint.save(b, tmp_path / "b.pkl.gz")
    n_save = b.log.n
    b.log.close()
    meta, b = checkpoint.load(ck)
    assert replay.state_digest(b) == replay.state_digest(a)            # right after the load
    checkpoint.attach(b, tmp_path / "b_after", meta)
    for _ in range(120):
        a.step()
        b.step()
    assert replay.rng_states(a) == replay.rng_states(b)
    assert replay.diff_state(replay.flat_state(a), replay.flat_state(b)) == []
    a.log.close()
    b.log.close()
    ea = replay.read_events(tmp_path / "a")[n_save:]
    eb = replay.read_events(tmp_path / "b_after")
    assert len(eb) > 100 and replay.first_difference(ea, eb) is None


def test_the_nearest_road_index_is_built_as_the_loop_built_it():
    from zombiesim.world import RoadIndex
    w = _sim().world

    def loop(step=40.0):                                # the old construction, verbatim
        xs, ys, es = [], [], []
        for e in range(len(w.e_u)):
            u, v = int(w.e_u[e]), int(w.e_v[e])
            k = max(2, int(float(w.e_len[e]) / step) + 1)
            t = np.linspace(0.0, 1.0, k)
            xs.append(w.node_x[u] + (w.node_x[v] - w.node_x[u]) * t)
            ys.append(w.node_y[u] + (w.node_y[v] - w.node_y[u]) * t)
            es.append(np.full(k, e, np.int32))
        return np.column_stack([np.concatenate(xs), np.concatenate(ys)]), np.concatenate(es)
    pts, es = loop()
    r = RoadIndex(w.node_x, w.node_y, w.e_u, w.e_v, w.e_len)
    assert np.array_equal(r.tree.data, pts) and r.tree.data.dtype == pts.dtype
    assert np.array_equal(r.es, es) and r.es.dtype == es.dtype
