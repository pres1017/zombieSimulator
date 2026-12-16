"""A saved and loaded run goes on exactly as if it had never stopped.

The fast tests here run in the normal suite. The county-scale check is opt-in:

    ZOMBIESIM_SLOW=1 python -m pytest tests/test_checkpoint_determinism.py -k navarro -s
    ZOMBIESIM_SLOW=1 ZOMBIESIM_SLOW_TICKS=288 ...     # a whole day after the save, for sign-off
"""
from __future__ import annotations

import json
import os
import pickle
import subprocess
import sys
from pathlib import Path

import numpy as np
import pytest

from zombiesim import checkpoint, replay
from zombiesim.config import load_config
from zombiesim.sim import Sim

SMALL = ["county.population=6000", "run.snapshot_every_ticks=0", "run.progress_every_ticks=0", "strain.enabled=false"]
T0 = 280            # 19:20 on day 1: the radio hour (20:00, tick 288) falls inside the replayed stretch
N = 24              # ticks replayed after the save


def _radio_contacts(sim, n_pairs: int = 16, seed: int = 0):
    """Two-way radio contacts who trust each other and know different places worth passing on.
    Pairs are added and some taken out again, so the live set's table is laid out differently
    from the one pickle rebuilds (the way a real run's set can be)."""
    H, wb, so = sim.H, sim.world.b, sim.social
    rng = np.random.default_rng(seed)
    ppl = np.flatnonzero(H.alive & ~H.dependent & (H.b >= 0))
    ppl = rng.permutation(ppl)[: 6 * n_pairs]
    rich = np.argsort(-wb["food"])[:40]
    pairs = []
    for k in range(0, len(ppl) - 1, 2):
        a, b = sorted((int(ppl[k]), int(ppl[k + 1])))
        if H.b[a] != H.b[b]:
            pairs.append((a, b))
    assert len(pairs) >= 3 * n_pairs
    keep = pairs[:n_pairs]
    for a, b in keep:
        for p in (a, b):
            H.radio[p] = 2
            H.aware[p] = True
            H.known[p] = {int(x) for x in rng.choice(rich, int(rng.integers(3, 7)), replace=False)}
            H.knows_sound_rule[p] = bool(rng.random() < 0.5)
        so.trust[so._key(a, b)] = 6.0
        so.trust[so._key(b, a)] = 6.0
    for pr in pairs:
        so.radio_pairs.add(pr)
    for pr in pairs[n_pairs:]:
        so.radio_pairs.discard(pr)
    assert so.radio_pairs == set(keep)
    return keep


def _to_t0(out):
    s = Sim(load_config(None, SMALL), out_dir=out, verbose=False)
    for _ in range(T0 - 8):
        s.step()
    _radio_contacts(s)
    for _ in range(8):
        s.step()
    return s


@pytest.fixture(scope="module")
def base(tmp_path_factory):
    """A small county at T0 with radio contacts: the run carried on without ever being saved
    (the control), and a checkpoint of the same run at T0."""
    root = tmp_path_factory.mktemp("replay")
    a = _to_t0(root / "control")
    at_t0 = replay.flat_state(a)
    n_t0 = a.log.n                   # lines logged by T0 (a tick's first lines can come before a save at it)
    for _ in range(N):
        a.step()
    a.log.close()
    s = _to_t0(root / "saved")
    ck = checkpoint.save(s, root / "t0.pkl.gz")
    yield {"root": root, "ck": ck, "n_t0": n_t0, "at_t0": at_t0, "end": replay.flat_state(a), "saved": s,
           "rng": replay.rng_states(a), "events": replay.read_events(root / "control")[n_t0:],
           "census": replay.census(a)}
    s.log.close()                    # if the test that carries it on was not selected


def _go_on(sim, out, n=N):
    for _ in range(n):
        sim.step()
    sim.log.close()
    return replay.read_events(out)


def _same_as_control(base, sim, lines):
    d = replay.first_difference(base["events"], lines)
    assert d is None, f"first difference: {json.dumps(d, indent=1)}"
    assert replay.diff_state(base["end"], replay.flat_state(sim)) == []
    assert replay.rng_states(sim) == base["rng"]
    assert replay.census(sim) == base["census"]


# ------------------------------------------------------------ the radio hour
class _Backwards(set):
    """The same pairs, walked in the opposite order: what a rebuilt set can do."""
    def __iter__(self):
        return iter(sorted(set.__iter__(self), reverse=True))


def test_radio_hour_does_not_depend_on_the_order_pairs_are_stored_in(tmp_path):
    out = []
    for k, kind in enumerate((set, _Backwards)):
        s = Sim(load_config(None, SMALL), out_dir=tmp_path / f"r{k}", verbose=False)
        pairs = _radio_contacts(s)
        s.social.radio_pairs = kind(pairs)
        s.social.radio_hour()
        s.log.close()
        out.append((replay.read_events(tmp_path / f"r{k}"), replay.rng_states(s), replay.flat_state(s)))
    (ea, ra, sa), (eb, rb, sb) = out
    assert len([x for x in ea if '"via":"radio"' in x]) >= 10        # the contacts did talk
    d = replay.first_difference(ea, eb)
    assert d is None, f"first difference: {json.dumps(d, indent=1)}"
    assert ra == rb
    assert replay.diff_state(sa, sb) == []


# ------------------------------------------------------------ save, load, go on
def test_saving_does_not_change_the_run(base):
    """Saving and carrying on in memory, twice: the save leaves no mark on the live run."""
    s = base["saved"]
    assert replay.diff_state(base["at_t0"], replay.flat_state(s)) == []
    for _ in range(N // 2):
        s.step()
    checkpoint.save(s, base["root"] / "inmem.pkl.gz")
    for _ in range(N - N // 2):
        s.step()
    s.log.close()
    _same_as_control(base, s, replay.read_events(base["root"] / "saved")[base["n_t0"]:])


def test_a_checkpoint_loads_as_it_was_saved(base):
    _, s = checkpoint.load(base["ck"])
    assert replay.diff_state(base["at_t0"], replay.flat_state(s)) == []


def test_one_load_goes_on_like_the_unbroken_run(base):
    meta, s = checkpoint.load(base["ck"])
    checkpoint.attach(s, base["root"] / "once", meta)
    _same_as_control(base, s, _go_on(s, base["root"] / "once"))


def test_two_save_load_cycles_go_on_like_the_unbroken_run(base):
    root = base["root"]
    meta, s = checkpoint.load(base["ck"])
    checkpoint.attach(s, root / "twice_a", meta)
    for _ in range(N // 2):
        s.step()
    checkpoint.save(s, root / "twice.pkl.gz")
    s.log.close()
    first = replay.read_events(root / "twice_a")
    meta2, s2 = checkpoint.load(root / "twice.pkl.gz")
    checkpoint.attach(s2, root / "twice_mid", meta2)
    meta3, s3 = checkpoint.load(checkpoint.save(s2, root / "twice2.pkl.gz"))  # straight back out and in
    s2.log.close()
    checkpoint.attach(s3, root / "twice_b", meta3)
    rest = _go_on(s3, root / "twice_b", N - N // 2)
    _same_as_control(base, s3, first + rest)


def test_sets_laid_out_differently_go_on_like_the_unbroken_run(base):
    """Every set in the run rebuilt with its members in other places: the run must not notice."""
    meta, s = checkpoint.load(base["ck"])
    assert replay.scramble_sets(s, seed=1) > 10
    checkpoint.attach(s, base["root"] / "scrambled", meta)
    _same_as_control(base, s, _go_on(s, base["root"] / "scrambled"))


_CHILD = """
import sys, json
from zombiesim import checkpoint, replay
meta, s = checkpoint.load(sys.argv[1])
checkpoint.attach(s, sys.argv[2], meta)
for _ in range(int(sys.argv[3])):
    s.step()
s.log.close()
print(json.dumps({"events": replay.events_sha256(replay.read_events(sys.argv[2])), "state": replay.flat_state(s),
                  "rng": replay.rng_states(s)}))
"""


@pytest.mark.parametrize("hashseed", ["0", "4242"])
def test_a_fresh_interpreter_goes_on_like_the_unbroken_run(base, hashseed, tmp_path):
    env = dict(os.environ, PYTHONHASHSEED=hashseed)
    out = subprocess.run([sys.executable, "-c", _CHILD, str(base["ck"]), str(tmp_path / "child"), str(N)],
                         capture_output=True, text=True, env=env, check=True)
    got = json.loads(out.stdout.strip().splitlines()[-1])
    assert got["events"] == replay.events_sha256(base["events"])
    assert replay.diff_state(base["end"], got["state"]) == []
    assert got["rng"] == base["rng"]


def test_a_change_at_the_branch_still_changes_the_story(base, tmp_path):
    """Replays match because nothing changed, not because nothing can."""
    meta, s = checkpoint.load(base["ck"])
    H = s.H
    p = next(int(i) for i in np.flatnonzero(H.alive & ~H.dependent & (H.b >= 0)))
    checkpoint.attach(s, tmp_path / "killed", meta)
    checkpoint.intervene(s, f"kill:{p}")
    lines = _go_on(s, tmp_path / "killed")
    assert replay.first_difference(base["events"], lines) is not None


def test_replay_helpers_name_the_first_difference():
    a = ['{"t":5,"k":"learn","a":9980,"bld":3}', '{"t":5,"k":"x"}']
    b = ['{"t":5,"k":"learn","a":11288,"bld":3}', '{"t":5,"k":"x"}']
    d = replay.first_difference(a, b)
    assert d["index"] == 0 and d["tick"] == 5 and d["fields"] == {"a": (9980, 11288)}
    assert replay.first_difference(a, a) is None
    assert replay.first_difference(a, a[:1])["index"] == 1


def test_state_digest_ignores_set_order_and_caches(base):
    _, s = checkpoint.load(base["ck"])
    before = replay.state_digest(s)
    s.social.radio_pairs = _Backwards(s.social.radio_pairs)
    s.router._cache.clear()
    assert replay.state_digest(s) == before
    s.H.x[0] += 1
    assert replay.state_digest(s) != before


# ------------------------------------------------------------ the whole county (opt-in)
SLOW = os.environ.get("ZOMBIESIM_SLOW") == "1"


@pytest.mark.skipif(not SLOW, reason="county-scale replay: set ZOMBIESIM_SLOW=1")
def test_navarro_seed1_resumes_at_tick_1440_like_the_unbroken_run(tmp_path):
    root = Path(__file__).resolve().parents[1]
    t_save = int(os.environ.get("ZOMBIESIM_SLOW_AT", 1440))
    n = int(os.environ.get("ZOMBIESIM_SLOW_TICKS", 12))
    cfg = load_config(root / "configs" / "navarro.yaml",
                      ["run.seed=1", "run.snapshot_every_ticks=0", "run.live_every_ticks=0", "run.progress_every_ticks=0"])
    a = Sim(cfg, out_dir=tmp_path / "control", verbose=False)
    for _ in range(t_save):
        a.step()
    n_save = a.log.n                 # at midnight the day's summary is logged before the save
    ck = checkpoint.save(a, tmp_path / "ck.pkl.gz")
    for _ in range(n):
        a.step()
    a.log.close()
    want = replay.read_events(tmp_path / "control")[n_save:]
    meta, b = checkpoint.load(ck)
    checkpoint.attach(b, tmp_path / "resumed", meta)
    got = _go_on(b, tmp_path / "resumed", n)
    d = replay.first_difference(want, got)
    assert d is None, f"first difference: {json.dumps(d, indent=1)}"
    assert replay.census(b) == replay.census(a)
    assert replay.rng_states(b) == replay.rng_states(a)
    assert replay.diff_state(replay.flat_state(a), replay.flat_state(b)) == []
