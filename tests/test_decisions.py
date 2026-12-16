"""Faster decision helpers give exactly the old answers (Phase 2, package 5).

The reference is the code as it was (tools/decision_parity.py keeps it verbatim). The cases sit on
every edge the old code had: a call exactly 24 ticks old and one 25, exactly 20 km away and a
step beyond, compassion exactly 7.5, trust exactly 3.5, the caller's own group, the caller, calls
made and groups changed within the tick, and a list out of tick order."""
from __future__ import annotations

import sys
from pathlib import Path

import numpy as np

from zombiesim.config import load_config
from zombiesim.constants import M_INSIDE
from zombiesim.sim import Sim

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
from decision_parity import help_call_for_reference  # noqa: E402

SMALL = ["county.population=6000", "run.snapshot_every_ticks=0", "run.progress_every_ticks=0", "strain.enabled=false"]


def _setup():
    sim = Sim(load_config(None, SMALL), out_dir=None, verbose=False)
    H, wb = sim.H, sim.world.b
    # deciders: inside a building with a parked car and a radio
    cars = [b for b, vs in sim.traffic.V.parked_at.items() if vs][:40]
    deciders = []
    for b in cars:
        ppl = np.flatnonzero(H.alive & (H.b == b))
        if len(ppl):
            p = int(ppl[0])
            H.mode[p] = M_INSIDE
            H.radio[p] = 2
            if sim.traffic.parked_vehicle(b, p) is not None:
                deciders.append(p)
    return sim, deciders


def _both(sim, people):
    return [sim.help_call_for(i) for i in people], [help_call_for_reference(sim, i) for i in people]


def test_help_call_for_matches_the_old_code_on_every_edge():
    sim, ds = _setup()
    assert len(ds) >= 10
    H, wb = sim.H, sim.world.b
    rng = np.random.default_rng(0)
    sim.tick = 1000
    d0 = ds[0]
    # a building exactly 20 km from d0 along x, and one a little further (the map may not reach: a fake one)
    b_far = int(rng.integers(sim.world.n_b))
    calls = []
    for k, age in enumerate((40, 30, 25, 24, 24, 20, 12, 3, 0)):
        caller = int(rng.choice(np.flatnonzero(H.alive)))
        calls.append({"tick": sim.tick - age, "caller": caller, "b": int(rng.integers(sim.world.n_b))})
    sim.help_calls = calls
    answered = 0
    for trial in range(60):
        for i in ds:                                 # compassion and trust right on the line, or either side
            H.compassion[i] = rng.choice([7.4, 7.5, 7.6, 2.0, 9.0])
            for c in calls:
                if rng.random() < 0.5:
                    sim.social.set(i, c["caller"], float(rng.choice([3.4, 3.5, 3.6, 8.0, 1.0])), "test", quiet=True)
        if trial % 7 == 0:                           # the caller's own group, and the caller
            g = sim.social.new_group("band", calls[-1]["caller"], [ds[1]])
            sim.help_calls.append({"tick": sim.tick, "caller": ds[2], "b": calls[0]["b"]})
        if trial % 9 == 0 and len(sim.social.groups):
            gid = next(iter(sim.social.groups))
            sim.social.join(gid, ds[3])               # a group change within the tick
        new, ref = _both(sim, ds)
        assert new == ref
        answered += sum(x is not None for x in new)
        if trial % 5 == 4:
            sim.tick += 1                             # calls age past 24
    assert answered > 50
    # inclusive 20 km: move the decider so a call's building is exactly 20,000 m away, then a step beyond
    c = sim.help_calls[-1]
    for dist in (20000.0, np.nextafter(np.float32(20000.0), np.float32(3e4)), 19999.0):
        H.compassion[d0] = 9.0
        H.group[d0] = -1
        sim.help_calls = [{"tick": sim.tick, "caller": c["caller"], "b": b_far}]
        H.x[d0] = np.float32(wb["x"][b_far] - dist)
        H.y[d0] = np.float32(wb["y"][b_far])
        new, ref = _both(sim, [d0])
        assert new == ref
        assert (new[0] is not None) == (dist <= 20000.0) or abs(float(wb["x"][b_far] - H.x[d0]) - dist) > 0.01
    # a list out of tick order: the old full walk
    sim.help_calls = list(reversed(calls))
    new, ref = _both(sim, ds)
    assert new == ref and sim._calls_sorted is False
