"""Phase 3 B3c: the native start (`zsim start`) against the Python reference on the small county.

Behavioral equivalence, not seed identity: Rust draws its own residents (B3b), so every field that
depends on who lives where differs. This test pins that list. Everything else (world geometry and
non-stock columns, subsystems, fields, timers, zombie slots, held generators but one, the strain
event) must be identical, and the no-outbreak start event must be Python's line exactly. A field
that starts to differ, or stops differing, fails here and has to be explained.

Needs the zsim binary (cargo build --release in rust/); skips without it unless ZSIM_REQUIRED=1.
"""
from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path

import numpy as np
import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools" / "phase3"))
import compare_state  # noqa: E402
import export_stage as xs  # noqa: E402
import export_state as ex  # noqa: E402
import parity  # noqa: E402
import zsfx  # noqa: E402

ZSIM = ROOT / "rust" / "target" / "release" / "zsim"

# depend on the residents (B3b's own population), or deliberately differ (util.rng: Python draws
# the water operators there; natively B3b.2 hired them)
DIFFER = {
    # how often a wound infects is the Rust engine's own rule (check_rules: nothing else differs in them)
    "sim.cfg", "sim.strain",
    # C4a: the native start records the population's typed relationships; Python's has none
    "sim.ties",
    "sim.H.age", "sim.H.ammo", "sim.H.asleep", "sim.H.attachment", "sim.H.b", "sim.H.bitten_tick",
    "sim.H.chronic", "sim.H.chronic_days", "sim.H.compassion", "sim.H.dependent", "sim.H.driving",
    "sim.H.farming", "sim.H.firearm", "sim.H.first", "sim.H.fitness", "sim.H.floor", "sim.H.gear",
    "sim.H.gun", "sim.H.hh", "sim.H.hh_members", "sim.H.home", "sim.H.independence", "sim.H.infected",
    "sim.H.job", "sim.H.known", "sim.H.last", "sim.H.leadership", "sim.H.male", "sim.H.mechanic",
    "sim.H.medical", "sim.H.melee", "sim.H.melee_w", "sim.H.mobile", "sim.H.nerve", "sim.H.notable",
    "sim.H.patient", "sim.H.radio", "sim.H.shift", "sim.H.sociability", "sim.H.stats0",
    "sim.H.strength", "sim.H.survival", "sim.H.trust_rate", "sim.H.turn_tick", "sim.H.violence",
    "sim.H.weight", "sim.H.work", "sim.H.x", "sim.H.y",
    "sim.V.b", "sim.V.dest_b", "sim.V.dest_exit", "sim.V.edge", "sim.V.engine", "sim.V.fuel",
    "sim.V.hh", "sim.V.horn", "sim.V.kind", "sim.V.n", "sim.V.off", "sim.V.owner", "sim.V.ox",
    "sim.V.oy", "sim.V.parked_at", "sim.V.speed", "sim.V.state", "sim.V.stuck", "sim.V.x", "sim.V.y",
    "sim.b_occ", "sim.hosp", "sim.patient_zero", "sim.specials._brute_norm", "sim.stealth.base",
    "sim.util.operators", "sim.util.rng", "sim.world.b",
}
# the undead who come over the county line are nobody's bodies: the Rust engine keeps room for them, so
# all that is kept by the undead is longer, and what is drawn for each of them is drawn anew
DIFFER |= {"sim.Z." + k for k in (
    "_frail", "_legs_u", "_restless", "alive", "b", "bites_this_tick", "body", "cap", "cond", "crawl", "dmg",
    "drift_ticks", "fed_t", "floor", "frail", "gear", "horde", "hp", "hx", "hy", "interest", "kills", "kind",
    "lure_b", "lure_k", "lure_t", "lure_x", "lure_y", "person", "restless", "state", "stride", "tb", "th",
    "turned_tick", "tx", "ty", "x", "y")} | {"sim.interiors._zkey", "sim.interiors.z", "sim.scratch_used"}
pytestmark = parity.only

# the only building columns the households' supplies change
STOCKS = {"food", "guns", "ammo", "dogs", "radio", "meds", "chronic"}


def zsim(*args):
    if not ZSIM.exists():
        if os.environ.get("ZSIM_REQUIRED") == "1":
            pytest.fail(f"{ZSIM} missing: cargo build --release in rust/")
        pytest.skip("zsim not built (cargo build --release in rust/)")
    r = subprocess.run([str(ZSIM), *map(str, args)], capture_output=True, text=True)
    assert r.returncode == 0, r.stderr
    return json.loads(r.stdout)


def pair(tmp_path, scenario):
    sim, cap = ex.build(None, scenario)
    py = tmp_path / f"{scenario}.py.zsfx"
    ex.export(sim, cap, py)
    rs = tmp_path / f"{scenario}.rs.zsfx"
    config, sets = ex.SCENARIOS[scenario]
    args = [x for kv in sets for x in ("--set", kv)]
    out = zsim("start", "--config", config, "--root", ROOT, *args, "-o", rs)
    assert all(v == 0 for v in out["violations"].values()), out["violations"]
    assert out["roundtrip"] is True
    return py, rs, out


RULES = ("config_before", "config_after", "strain")


def check_rules(py, rs):
    a, b = zsfx.read(py)[0], zsfx.read(rs)[0]
    for k in RULES:
        assert xs.shared(a[k]) == xs.shared(b[k]), k
    own = json.loads(b["config_after"])["infection"]
    assert (own["bite_infect_prob"], own["scratch_carries"], own["first_cases"]) == (1.0, 0.25, 1.0)


def check_world_columns(py, rs):
    _, a = zsfx.read(py)
    _, b = zsfx.read(rs)
    cols = {k.split("{")[1].split("}")[0] for k in a if k.startswith("sim.world.b{")}
    assert STOCKS < cols
    for c in sorted(cols - STOCKS):
        for part in ("#s", "#v"):
            k = f"sim.world.b{{{c}}}{part}"
            if k in a:
                assert np.array_equal(np.asarray(a[k]), np.asarray(b[k])), k


def zsfx_fields(p):
    import zsfx
    return zsfx.read(p)[0]["fields"]


@pytest.mark.parametrize("scenario", ["small", "small-nostrain", "small-off", "small-restore"])
def test_start_differs_only_where_the_residents_do(tmp_path, scenario):
    py, rs, out = pair(tmp_path, scenario)
    d = compare_state.compare(py, rs)
    assert not d["warnings"], d["warnings"]
    differ = {f["path"] for f in d["field_diffs"]}
    assert differ <= DIFFER, sorted(differ - DIFFER)
    # the population-dependent core always differs
    assert {"sim.H.home", "sim.V.n", "sim.b_occ", "sim.patient_zero"} <= differ
    check_world_columns(py, rs)
    check_rules(py, rs)
    # the start event names another patient zero; any strain event is Python's exactly
    assert [h["where"] for h in d["header_diffs"] if h["key"] not in ("fields", *RULES)] == ["events[0]"]
    assert set(zsfx_fields(rs)) - set(zsfx_fields(py)) == {"sim.ties"}
    assert out["summary"]["turn_tick"] >= 1


def test_small_start_differs_in_exactly_these_fields(tmp_path):
    py, rs, _ = pair(tmp_path, "small")
    differ = {f["path"] for f in compare_state.compare(py, rs)["field_diffs"]}
    assert differ == DIFFER, (sorted(differ - DIFFER), sorted(DIFFER - differ))


def test_no_outbreak_start_event_is_pythons(tmp_path):
    py, rs, _ = pair(tmp_path, "small-nooutbreak")
    d = compare_state.compare(py, rs)
    assert [h for h in d["header_diffs"] if h["key"] not in ("fields", *RULES)] == []
    differ = {f["path"] for f in d["field_diffs"]}
    # nobody infected on either side. Python still names a patient zero who never comes in;
    # natively there is none (-1), as B3b.3's no-outbreak contract says
    assert "sim.H.infected" not in differ and "sim.H.turn_tick" not in differ
    assert differ <= DIFFER
