"""Phase 3 C1 reference: the Python engine's clock and world updates on a controlled input.

    python tools/phase3/c1_python.py START.zsfx --ticks 48 -o after.zsfx [--patch '{"sim.power_fail_tick": 24}']

Restores a Sim from a tick-zero snapshot (any writer: the Rust `zsim start` output is the usual
input), applies the patches (dotted state paths, set after the restore), then runs only the part
of `Sim.step` before field emission for each tick:

    self.drowned_this_tick = []; self._vis = None; self._world_events()

and advances the clock as `Sim.step` does at its end (`self.tick += 1`), skipping every other
stage and `_record_day`. Writes the resulting snapshot with the snapshot's events followed by the
events logged here, so `compare_state.py` can hold it against the Rust harness
(`zsim step --stages world`). Run from the repository root with OPENBLAS_NUM_THREADS=1.
"""
from __future__ import annotations

import argparse
import json
import math
import sys
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "phase3"))
import export_state as ex  # noqa: E402
import tickzero as tz  # noqa: E402


def set_path(sim, dotted: str, value) -> None:
    """Set a state value by dotted path (attributes, or keys of a dict such as world.b). An array
    is set in place so its aliases follow (z_near is z_cnt3 at tick zero): a scalar fills it, a
    list sets its first len(list) entries; "path@[i, j]" sets entries i and j."""
    if "@" in dotted:
        # "sim.H.mode@[3, 17]": set those entries of an array (one value, or one per entry)
        path, at = dotted.split("@", 1)
        parts = path.split(".")
        obj = sim
        for p in parts[1:]:
            obj = obj[p] if isinstance(obj, dict) else getattr(obj, p)
        obj[json.loads(at)] = value
        return
    parts = dotted.split(".")
    assert parts[0] == "sim", dotted
    obj = sim
    for p in parts[1:-1]:
        obj = obj[p] if isinstance(obj, dict) else getattr(obj, p)
    last = parts[-1]
    old = obj[last] if isinstance(obj, dict) else getattr(obj, last)
    if hasattr(old, "dtype") and getattr(old, "shape", ()) == ():
        value = type(old)(value)
    elif hasattr(old, "dtype"):
        if isinstance(value, list):
            old[:len(value)] = value
        else:
            old[...] = value
        return
    if isinstance(obj, dict):
        obj[last] = value
    elif value is None and old is not None and isinstance(old, tuple):
        delattr(obj, last)          # a conditional field taken away (sim.ties: a start without ties)
    else:
        setattr(obj, last, value)


STAGES = ["world", "fields", "undead"]


def fields(sim) -> None:
    """Sim.step from _emit up to zombies.step (C2)."""
    from zombiesim import zombies
    sim._emit()
    sim.sound.build()
    if sim.is_night:
        sim.light.build()
    else:
        sim.light.clear_emitters()
        sim.light.build()
    zombies.build_moans(sim)


# ---------------------------------------------------------------- intentional differences (C2)
# The reference harness runs the pinned engine with two deliberate changes, both also in Rust, so
# the comparisons stay exact (field for field, no tolerance):
#
# 1. The fields' falloff `clip(1 - d/r, 0, 1) ** falloff` on float32: numpy's SIMD float32 power is
#    not correctly rounded, and how far it lands depends on the CPU (1 ulp on one machine, 2 on
#    CI's). Here, as in Rust, the power is taken in float64 and rounded once to float32; the two
#    agree on the platforms tested (libm pow is not guaranteed correctly rounded everywhere).
# 2. The dog's warning reaches every resident inside directly (Preston's C2 review, P1). In the
#    engine `_make_aware` returns for anyone already aware, and `_family_group` marks the whole
#    household aware when the first of them learns, so of two housemates who hear the same dog only
#    the first by id got the awareness time, fear, the witness mark, knowledge and the event. Here a
#    resident told by the family this tick still takes their own direct warning, once; the group is
#    formed once, leader and followers unchanged. Someone only told by the family is aware from
#    that tick (aware_tick) without the direct effects.

#
# C3 adds two more:
#
# 3. zombies.py gets libm transcendental functions (`_LibmNumpy`, below).
# 4. Entry through a breach takes only the dead still pressing on a valid target (Preston's C3
#    review, P1). In the pinned engine the candidates are picked by the target each presser had
#    before the stale drop, so one that just gave up (now idle, tb = -1) could "enter" building -1
#    and appear at the last building. A dropped zombie stays idle outside, where it stood; the
#    per-building cap applies to the rest. `--pinned-entry` runs the engine's own line instead (the
#    historical control).
# 5. A pursuer follows its quarry into a building only where it could have seen it go in: within
#    the distance at which it would still track it outdoors (3 x sight_m_day). In the pinned
#    `_update_pursuers` any living target indoors sends the pursuer to that building's exact
#    coordinates from any distance (Preston's C3 re-review, P2). A distant pursuer now walks to
#    where it last saw its quarry, as when it loses one outdoors. `--pinned-pursuit` runs the
#    engine's own line (the historical control).

PURSUIT_OLD = "    ins = pu[inside]\n"
PURSUIT_NEW = "    inside = inside & (d < lose)\n    ins = pu[inside]\n"
ENTRY_OLD = "cand = press[emask[tb]]"
ENTRY_NEW = "cand = press[emask[tb] & (Z.state[press] == Z_PRESS) & (Z.tb[press] >= 0)]"
POW_OLD = "fall = np.clip(1.0 - dd / r, 0.0, 1.0) ** self.falloff"
POW_NEW = "fall = (np.clip(1.0 - dd / r, 0.0, 1.0).astype(np.float64) ** self.falloff).astype(np.float32)"
_TOLD: dict[int, int] = {}        # resident -> tick the family told them (not yet warned directly)
_PATCHED = False


def patch_engine() -> None:
    global _PATCHED
    if _PATCHED:
        return
    import inspect
    import textwrap
    from zombiesim import sim as sim_mod
    from zombiesim import sound
    src = textwrap.dedent(inspect.getsource(sound.Field.build))
    if src.count(POW_OLD) != 1:
        raise SystemExit("c1_python: Field.build no longer has the falloff line this harness replaces")
    ns: dict = {}
    exec(compile(src.replace(POW_OLD, POW_NEW), sound.__file__, "exec"), vars(sound), ns)
    sound.Field.build = ns["build"]
    sim_mod.Sim._make_aware = _make_aware
    sim_mod.Sim._family_group = _family_group
    from zombiesim import zombies
    zombies.np = _LibmNumpy()
    src = textwrap.dedent(inspect.getsource(zombies.buildings_step))
    if src.count(ENTRY_OLD) != 1:
        raise SystemExit("c1_python: buildings_step no longer has the entry line this harness corrects")
    ns = {}
    exec(compile(src.replace(ENTRY_OLD, ENTRY_NEW), zombies.__file__, "exec"), vars(zombies), ns)
    _ENTRY["pinned"] = zombies.buildings_step
    _ENTRY["corrected"] = ns["buildings_step"]
    src = textwrap.dedent(inspect.getsource(zombies._update_pursuers))
    if src.count(PURSUIT_OLD) != 1:
        raise SystemExit("c1_python: _update_pursuers no longer has the line this harness corrects")
    ns = {}
    exec(compile(src.replace(PURSUIT_OLD, PURSUIT_NEW), zombies.__file__, "exec"), vars(zombies), ns)
    _PURSUIT["pinned"] = zombies._update_pursuers
    _PURSUIT["corrected"] = ns["_update_pursuers"]
    _PATCHED = True


_ENTRY: dict = {}
_PURSUIT: dict = {}


def use_entry(pinned: bool, pinned_pursuit: bool = False) -> None:
    """Run the corrected entry and pursuit (default) or the pinned engine's own (historical controls)."""
    from zombiesim import zombies
    zombies.buildings_step = _ENTRY["pinned" if pinned else "corrected"]
    zombies._update_pursuers = _PURSUIT["pinned" if pinned_pursuit else "corrected"]


class _LibmNumpy:
    """numpy for zombies.py, with its transcendental functions taken from the C library (C3).

    numpy's SIMD float64 exp, float32 arctan2 and float32 power are not correctly rounded and
    differ by CPU (on an AVX-512 machine np.exp differs from libm's exp in ~5% of float64 inputs,
    float32 arctan2 by up to 3 ulp). The harness takes float64 exp from libm, and float32 arctan2
    and power in float64 rounded once to float32, as the Rust engine does, so that the comparisons
    can stay exact. Everything else is numpy's own."""

    def __getattr__(self, k):
        return getattr(np, k)

    @staticmethod
    def exp(x):
        x = np.asarray(x)
        if x.dtype != np.float64:
            return np.exp(x)
        return np.frompyfunc(math.exp, 1, 1)(x).astype(np.float64) if x.ndim else np.float64(math.exp(float(x)))

    @staticmethod
    def arctan2(y, x):
        y, x = np.asarray(y), np.asarray(x)
        if y.dtype != np.float32 or x.dtype != np.float32:
            return np.arctan2(y, x)
        return np.frompyfunc(math.atan2, 2, 1)(y.astype(np.float64), x.astype(np.float64)).astype(np.float64).astype(np.float32)

    @staticmethod
    def power(b, e):
        b = np.asarray(b)
        if b.dtype != np.float32 or not isinstance(e, float):
            return np.power(b, e)
        return np.frompyfunc(math.pow, 2, 1)(b.astype(np.float64), e).astype(np.float64).astype(np.float32)


def _make_aware(self, i: int, how: str) -> None:
    from zombiesim.constants import A_ROUTINE, A_STAY
    H = self.H
    told_now = _TOLD.pop(i, None) == self.tick
    if H.aware[i] and not told_now:
        return
    H.aware[i] = True
    H.aware_tick[i] = self.tick
    H.decide_now[i] = True
    if how in ("saw", "dog"):
        self.saw[i] = True
    H.fear[i] = max(H.fear[i], 3.0)
    if self.alert_tick >= 0:
        H.heard_evac[i] = True
    if self.cordon_tick >= 0 and self.tick >= self.cordon_tick:
        self.cordon_heard[i] = True
    if H.action[i] == A_ROUTINE:
        H.action[i] = A_STAY
    if self.know.on:
        self.know.on_aware(i, how)
    self._family_group(i)
    if self.cfg.run.log_decisions != "none" and (how != "alert" or self.rng.random() < 0.02):
        self.log.ev("aware", a=i, how=how, bld=int(H.b[i]) if H.b[i] >= 0 else None)


def _family_group(self, i: int) -> None:
    from zombiesim.constants import M_INSIDE
    H = self.H
    if H.group[i] >= 0 or H.b[i] < 0:
        return
    here = [m for m in H.hh_members[H.hh[i]] if H.alive[m] and H.b[m] == H.b[i] and H.mode[m] == M_INSIDE
            and H.group[m] < 0]
    if len(here) >= 2:
        adults = [m for m in here if not H.dependent[m]]
        if not adults:
            return
        leader = max(adults, key=lambda m: float(H.leadership[m]) + 0.3 * float(H.nerve[m]) + (H.age[m] >= 18) * 3)
        for m in here:
            if not H.aware[m]:
                H.aware[m] = True
                H.aware_tick[m] = self.tick
                _TOLD[int(m)] = int(self.tick)
        self.social.new_group("family", leader, here, base_b=int(H.b[i]))


def undead(sim) -> None:
    """Sim.step from zombies.step up to _recount_occupancy (C3)."""
    from zombiesim import zombies
    zombies.step(sim)
    if sim.tick % 12 == 9:
        zombies.sweep_walls(sim)
    sim.specials.step()
    sim._recount_zombies()
    zombies.buildings_step(sim)
    sim.hordes.step()


def run(path: str, ticks: int, patch: dict, through: str = "world", pinned_entry: bool = False,
        pinned_pursuit: bool = False) -> tuple:
    if ticks < 0:
        raise SystemExit("--ticks must be 0 or more")
    k = STAGES.index(through)
    head, sim = ex.restore(path)
    patch_engine()          # after the restore, which imports the engine
    use_entry(pinned_entry, pinned_pursuit)
    for key, v in patch.items():
        # JSON keys are strings: a dict keyed by ids (specials.rec) gets its int keys back
        if isinstance(v, dict) and v and all(str(x).lstrip("-").isdigit() for x in v):
            v = {int(x): y for x, y in v.items()}
        set_path(sim, key, v)
    with ex.capture_events() as got:
        for _ in range(ticks):
            sim.drowned_this_tick = []
            sim._vis = None
            sim._world_events()
            if k >= 1:
                fields(sim)
            if k >= 2:
                undead(sim)
            sim.tick += 1
    return head, sim, list(got)


def main(argv=None) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("start")
    ap.add_argument("--ticks", type=int, required=True)
    ap.add_argument("--patch", default="{}", help="JSON object: dotted state path -> value, set after the restore (@FILE: read it from FILE)")
    ap.add_argument("-o", "--out", required=True)
    ap.add_argument("--through", default="world", choices=STAGES, help="the last stage run each tick")
    ap.add_argument("--pinned-entry", action="store_true",
                    help="historical control: the pinned engine's breach entry, without the C3 correction")
    ap.add_argument("--pinned-pursuit", action="store_true",
                    help="historical control: the pinned engine's pursuit indoors, without the C3 correction")
    a = ap.parse_args(argv)
    pj = Path(a.patch[1:]).read_text() if a.patch.startswith("@") else a.patch
    head, sim, got = run(a.start, a.ticks, json.loads(pj), a.through, a.pinned_entry, a.pinned_pursuit)
    prov = tz.use_engine(None)
    pv = head.get("provenance", {})
    cap = {"scenario": pv.get("scenario", "c1"), "config_path": pv.get("config_path"),
           "overrides": pv.get("overrides", []), "config_before": head["config_before"],
           "config_after": head["config_after"], "events": list(head["events"]) + got,
           "construct_s": 0.0, **prov}
    # the harness's partial ticks since tick zero, carried over from the input as zsim step does
    prior = pv.get("partial_ticks") or {}
    total = int(prior.get("count", 0)) + a.ticks
    if total:
        cap["provenance_extra"] = {"partial_ticks": {
            "count": total, "stages": STAGES[:STAGES.index(a.through) + 1] if a.ticks else list(prior.get("stages", [])),
            "note": "harness ticks: only these stages of Sim.step ran; _record_day did not"}}
    # a native start keeps its identity through a patch: the weekly plans it follows are linked by
    # these (zsim step checks them before running routines)
    keep = {k: pv[k] for k in ("start_version", "start_key", "plans_digest", "tickzero_sha256", "native_plans",
                               "deferred_work")
            if k in pv}
    if keep:
        cap["provenance_extra"] = {**cap.get("provenance_extra", {}), **keep}
    ex.export(sim, cap, a.out)
    print(json.dumps({"tick": int(sim.tick), "events": got}))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
