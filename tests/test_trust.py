"""Trust stored compactly (zombiesim/trust.py) gives the same answers as the dict it replaced.

The control here is the old code, kept verbatim below: a dict keyed i * N + j, read through the
old Social.get. Both sims see the same scripted life of a 200-member enclave (admissions, refusals,
families, a leadership tie, departures, deaths, interventions); the candidate is saved and loaded
along the way. Every directed trust value, gate answer, leader and event must match.
"""
from __future__ import annotations

import pickle

import numpy as np
import pytest

from zombiesim import checkpoint, replay
from zombiesim.config import load_config
from zombiesim.constants import D_KILLED, M_INSIDE
from zombiesim.sim import Sim
from zombiesim.trust import TrustStore, trust_arrays

SMALL = ["county.population=6000", "run.snapshot_every_ticks=0", "run.progress_every_ticks=0", "strain.enabled=false",
         "run.live_every_ticks=0"]


# ------------------------------------------------------------ the store on its own
def test_the_store_answers_like_a_dict_under_random_writes():
    N = 57_200
    rng = np.random.default_rng(3)
    ref, t = {}, TrustStore()
    for _ in range(20_000):
        i, j = int(rng.integers(0, 400)), int(rng.integers(0, N))
        if rng.random() < 0.3:
            i, j = np.int64(i), np.int32(j)                     # numpy ints, as the engine passes them
        v = float(np.clip(rng.normal(3, 2), 0, 10))
        ref[int(i) * N + int(j)] = v
        t.put(i, j, v)
    for _ in range(20_000):
        i, j = int(rng.integers(0, 400)), int(rng.integers(0, N))
        assert t.get(i, j) == ref.get(i * N + j)
    for k, v in ref.items():
        assert t.get(k // N, k % N) == v                          # bit for bit
    assert len(t) == len(ref)
    # a pickle, the old form converted, and the logical state the same in all three
    t2 = pickle.loads(pickle.dumps(t, protocol=pickle.HIGHEST_PROTOCOL))
    t3 = TrustStore.from_dict(ref, N)
    for x in (t, t2, t3):
        a, b = trust_arrays(x, N), trust_arrays(ref, N)
        assert all(np.array_equal(p, q) for p, q in zip(a, b))
    assert replay._Hasher().digest(t, "t") == replay._Hasher().digest(t2, "t") == replay._Hasher().digest(t3, "t")
    # the comparison notices a changed value, a missing pair and an extra one
    k = next(iter(ref))
    bad = dict(ref)
    bad[k] = np.nextafter(bad[k], 11.0)
    assert not np.array_equal(trust_arrays(TrustStore.from_dict(bad, N), N)[2], trust_arrays(ref, N)[2])
    t4 = TrustStore.from_dict(ref, N)
    t4.put(399, N - 1, 3.0)
    assert replay._Hasher().digest(t4, "t") != replay._Hasher().digest(t, "t")
    with pytest.raises(ValueError):
        TrustStore.from_dict({-1: 3.0}, N)


def test_the_store_is_smaller_than_the_dict():
    import sys
    N = 57_200
    rng = np.random.default_rng(0)
    d, t = {}, TrustStore()
    for i in range(2000):
        v = 3.0 + 0.3 * float(rng.random())
        for j in rng.choice(N, 100, replace=False).tolist():
            d[i * N + j] = v + 0.0
            t.put(i, j, v)
    dict_bytes = sys.getsizeof(d) + sum(sys.getsizeof(k) + sys.getsizeof(v) for k, v in d.items())
    assert t.nbytes() < 0.4 * dict_bytes


# ------------------------------------------------------------ a big enclave, old code against new
def _old_get(self, i, j):
    v = self._old.get(i * self.N + j)
    return self.base_trust(i, j) if v is None else v


class _OldStore:
    """The old storage behind Social.adjust's put: a dict keyed i * N + j."""

    def __init__(self, so):
        self.so = so

    def put(self, i, j, v):
        self.so._old[i * self.so.N + j] = v


def _as_control(sim):
    so = sim.social
    so._old = {}
    so.trust = _OldStore(so)
    so.get = _old_get.__get__(so)          # every caller of social.get reads the dict


def _sim(tmp_path, name):
    return Sim(load_config(None, SMALL + ["run.seed=5"]), out_dir=tmp_path / name, verbose=False)


def _reload(sim, tmp_path, k):
    ck = checkpoint.save(sim, tmp_path / f"ck_{k}.pkl.gz")
    sim.log.close()
    meta, sim2 = checkpoint.load(ck)
    checkpoint.attach(sim2, tmp_path / f"cand_after_{k}", meta)
    return sim2


def _script(sim, rng_seed, reload=None):
    """The same life for the enclave in any sim built the same way. Returns what happened."""
    H, so = sim.H, sim.social
    rng = np.random.default_rng(rng_seed)
    adults = np.flatnonzero(H.alive & (H.age >= 18) & ~H.dependent)
    # whole households first, so families meet at the gate
    hh = H.hh[adults]
    fams = [adults[hh == h] for h in np.unique(hh)[:60]]
    pool = [int(p) for f in fams for p in f] + [int(p) for p in rng.permutation(adults) if int(p) not in set(np.concatenate(fams).tolist())]
    b = int(sim.world.residences[0])
    leader = pool[0]
    g = so.new_group("enclave", leader, [], base_b=b, name="test")
    g.gate_skill = 6.0
    # a tie for the lead: two members alike in every way the score counts
    t1, t2 = pool[1], pool[2]
    for attr in ("leadership", "nerve"):
        getattr(H, attr)[t1] = getattr(H, attr)[t2] = 9.5
    H.age[t1] = H.age[t2] = 40
    out = {"gate": [], "leader": [], "sizes": []}
    nxt = 1
    for rnd in range(48):
        for _ in range(8):                              # admissions (and refusals)
            if nxt >= len(pool):
                break
            i = pool[nxt]
            nxt += 1
            if not H.alive[i]:
                continue
            H.mode[i], H.b[i] = M_INSIDE, b
            out["gate"].append((i, bool(so.gate(i, g))))
            if rng.random() < 0.15:                     # asks again, the same day
                out["gate"].append((i, bool(so.gate(i, g))))
        if len(g.members) > 3 and rng.random() < 0.6:   # departures
            m = int(g.members[int(rng.integers(1, len(g.members)))])
            so.leave(m, why="test")
        if len(g.members) > 3 and rng.random() < 0.25:  # deaths, the leader's too
            m = int(g.members[0] if rng.random() < 0.3 else g.members[int(rng.integers(len(g.members)))])
            sim.kill(m, D_KILLED)
            if g.gid in so.groups:
                so.pick_leader(g)
        if rnd % 6 == 3 and len(g.members) > 3:         # interventions
            m = int(g.members[int(rng.integers(len(g.members)))])
            checkpoint.intervene(sim, f"cure:{m}")
        for _ in range(30):                             # talk inside: small changes, some of none at all
            if len(g.members) < 2:
                break
            a, c = (int(x) for x in rng.choice(g.members, 2, replace=False))
            so.adjust(a, c, float(rng.choice([0.0, 0.2, -0.4, 1.0])), "talked", quiet=bool(rng.random() < 0.5))
        if g.gid not in so.groups:
            break
        so.pick_leader(g)
        out["leader"].append(int(g.leader))
        out["sizes"].append(len(g.members))
        if rnd % 8 == 7:
            sim.step()                                  # the world goes on around them
        if reload and rnd in reload:
            sim = reload[rnd](sim)
            H, so = sim.H, sim.social
            g = so.groups[g.gid]
    return sim, out


def test_a_200_member_enclave_gives_the_same_trust_gates_leaders_and_events(tmp_path):
    ctl = _sim(tmp_path, "control")
    _as_control(ctl)
    cand = _sim(tmp_path, "cand")
    ctl, out_c = _script(ctl, 11)
    cand, out_n = _script(cand, 11, reload={12: lambda s: _reload(s, tmp_path, 12), 30: lambda s: _reload(s, tmp_path, 30)})
    assert max(out_n["sizes"]) >= 200
    assert any(ok for _, ok in out_n["gate"]) and not all(ok for _, ok in out_n["gate"])
    assert out_c == out_n
    a = trust_arrays(ctl.social._old, ctl.social.N)
    b = trust_arrays(cand.social.trust, cand.social.N)
    assert len(a[0]) > 20_000
    assert all(np.array_equal(x, y) for x, y in zip(a, b))
    ctl.log.close()
    cand.log.close()
    ev_c = replay.read_events(tmp_path / "control")
    ev_n = []
    for d in ("cand", "cand_after_12", "cand_after_30"):
        ev_n += replay.read_events(tmp_path / d)
    assert replay.first_difference(ev_c, ev_n) is None


def test_an_old_checkpoint_loads_with_its_trust_converted(tmp_path):
    sim = _sim(tmp_path, "old")
    so = sim.social
    for i in range(50):
        so.adjust(i, i + 1, 0.3, "x", quiet=True)
    ref = {k: v for k, v in ((i * so.N + j, v) for i, j, v in so.trust.items())}
    so.trust = ref                                       # the old form, as a checkpoint from before held it
    ck = checkpoint.save(sim, tmp_path / "old.pkl.gz")
    _, sim2 = checkpoint.load(ck)
    assert isinstance(sim2.social.trust, TrustStore) and len(sim2.social.trust) == 50
    assert all(np.array_equal(x, y) for x, y in zip(trust_arrays(sim2.social.trust, so.N), trust_arrays(ref, so.N)))
    assert sim2.social.get(3, 4) == ref[3 * so.N + 4]
    # the replay digest names the same logical state in either form
    sim.social.trust = ref
    assert replay.flat_state(sim)["social.trust"] == replay.flat_state(sim2)["social.trust"]
    sim.log.close()
