"""tools/bench.py works end to end on a small county (a smoke test, not a measurement)."""
from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SMALL = ["-s", "county.population=6000", "-s", "strain.enabled=false"]


def _bench(*args):
    return subprocess.run([sys.executable, str(ROOT / "tools" / "bench.py"), *args], capture_output=True, text=True, check=True).stdout


def test_bench_runs_saves_reloads_wakes_and_compares(tmp_path):
    live, reload_, wake = tmp_path / "live", tmp_path / "reload", tmp_path / "wake"
    _bench("run", *SMALL, "--ticks", "30", "--save-at", "24", "--cache-trees", "150", "-o", str(live))
    _bench("run", *SMALL, "--ticks", "30", "--save-at", "24", "--reload", "--cache-trees", "150", "-o", str(reload_))
    _bench("wake", str(live / "ck_24.pkl.gz"), "--ticks", "6", "-o", str(wake))
    m = json.loads((live / "manifest.json").read_text())
    r = json.loads((reload_ / "manifest.json").read_text())
    w = json.loads((wake / "manifest.json").read_text())
    assert m["status"] == r["status"] == w["status"] == "ok"
    assert m["host"]["git_sha"] and m["serialization_cycles"] == r["serialization_cycles"] == 1
    assert {"init", "save_24", "finalize"} <= m["phases"].keys() and "load_24" in r["phases"]
    assert m["events"]["after_24"] == r["events"]["after_24"]          # a reload changes nothing
    assert m["state_digest_end"] == r["state_digest_end"]
    assert w["events"] == m["events"]["after_24"] | {"since_tick": None}
    rows = (live / "rows.csv").read_text().splitlines()
    assert rows[0].startswith("section,tick") and len(rows) >= 3
    out = _bench("compare", str(live), str(reload_), "--events", "--since", "24")
    assert "same events" in out


def test_resume_segments_terminal_save_and_headless_wake(tmp_path):
    from zombiesim import checkpoint

    live, restored = tmp_path / "continuous", tmp_path / "restored"
    for out, flags in ((live, []), (restored, ["--reload"])):
        _bench("run", *SMALL, "--ticks", "120", "--save-at", "24", "--save-at", "100",
               "--save-at", "120", "--cache-trees", "150", *flags, "-o", str(out))
        m = json.loads((out / "manifest.json").read_text())
        assert m["serialization_cycles"] == 3
        assert m["steps"]["n"] == 120
    assert "same events" in _bench("compare", str(live), str(restored), "--events")
    meta, sim = checkpoint.load(restored / "ck_120.pkl.gz")
    assert sim.router.max_cache == 150
    sim.cfg.run.live_every_ticks = 12
    checkpoint.attach(sim, None, meta)
    for _ in range(12):
        sim.step()
    assert sim.tick == 132
    assert sim.live_every == 0
