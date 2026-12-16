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


# ------------------------------------------------------------ long runs that survive a stop
SOAK = ["soak", *SMALL, "--ticks", "60", "--every", "24", "--cache-trees", "150"]


def _run(*args, env_extra=None):
    import os
    env = dict(os.environ, **(env_extra or {}))
    return subprocess.run([sys.executable, str(ROOT / "tools" / "bench.py"), *args], capture_output=True, text=True, env=env)


def _man(p):
    return json.loads((p / "manifest.json").read_text())


def _tick_rows(p):
    return [ln.split(",")[1] for ln in (p / "ticks.csv").read_text().splitlines()[1:]]


def test_a_stopped_soak_resumes_and_matches_the_unbroken_one(tmp_path):
    whole, broken, writing, torn, lost = (tmp_path / x for x in ("whole", "broken", "writing", "torn", "lost"))
    assert _run(*SOAK, "-o", str(whole), "--mirror", str(tmp_path / "m_whole")).returncode == 0
    # killed between restart points
    r = _run(*SOAK, "-o", str(broken), env_extra={"ZOMBIESIM_BENCH_CRASH": "tick:40"})
    assert r.returncode == 17 and _man(broken)["status"] == "running"
    assert _run("soak", "--resume", str(broken)).returncode == 0
    # killed while writing a restart point: half a file under a temporary name, never used
    assert _run(*SOAK, "-o", str(writing), env_extra={"ZOMBIESIM_BENCH_CRASH": "write:48"}).returncode == 17
    assert list((writing / "restart").glob(".gen_*.tmp")) and not (writing / "restart" / "gen_0000048.json").exists()
    assert _run("soak", "--resume", str(writing)).returncode == 0
    assert not list((writing / "restart").glob(".gen_*.tmp"))
    # the newest restart point truncated after the fact: the one before is used
    assert _run(*SOAK, "-o", str(torn), env_extra={"ZOMBIESIM_BENCH_CRASH": "tick:55"}).returncode == 17
    newest = torn / "restart" / "gen_0000048.ckpt.gz"
    newest.write_bytes(newest.read_bytes()[: newest.stat().st_size // 3])
    assert _run("soak", "--resume", str(torn)).returncode == 0
    rec = _man(torn)["recoveries"][0]
    assert rec["from_tick"] == 24 and rec["skipped_damaged"] == [48] and rec["segments_dropped"] == ["000001", "000002"]
    # the machine itself gone: restored from the mirror
    import shutil
    assert _run(*SOAK, "-o", str(lost), "--mirror", str(tmp_path / "m_lost"), env_extra={"ZOMBIESIM_BENCH_CRASH": "tick:30"}).returncode == 17
    shutil.rmtree(lost)
    assert _run("soak", "--resume", str(lost), "--mirror", str(tmp_path / "m_lost")).returncode == 0
    assert _man(lost)["recoveries"][0]["restored_from_mirror"]

    m = _man(whole)
    assert m["status"] == "ok" and m["segments_closed"] == 3 and m["steps"]["n"] == 60
    assert {"p99_ms", "worst_12_ticks", "slowest", "gc_s", "trees"} <= m["steps"].keys() and len(m["steps"]["slowest"]) == 10
    assert m["host"]["packages"]["numpy"] and "cores_usable" in m["host"]
    for p in (broken, writing, torn, lost):
        assert _man(p)["state_digest_end"] == m["state_digest_end"]
        assert _tick_rows(p) == _tick_rows(whole)                    # nothing timed twice, nothing missing
        assert len(list((p / "restart").glob("gen_*.json"))) == 2    # two generations kept
    r = _run("verify", str(whole), str(broken), str(writing), str(torn), str(lost))
    assert r.returncode == 0, r.stdout
    assert r.stdout.count("same events") == 4
    # the mirror holds the whole finished trial
    assert _run("verify", str(whole), str(tmp_path / "m_whole")).returncode == 0


def test_verify_fails_on_a_damaged_or_missing_segment_a_difference_or_a_failed_trial(tmp_path):
    import shutil
    a, b = tmp_path / "a", tmp_path / "b"
    assert _run(*SOAK, "-o", str(a)).returncode == 0
    assert _run("soak", *SMALL, "--seed", "2", "--ticks", "30", "--every", "24", "-o", str(b)).returncode == 0
    bad = tmp_path / "bad"
    shutil.copytree(a, bad)
    seg = bad / "seg" / "000001" / "events.jsonl.gz"
    data = bytearray(seg.read_bytes())
    data[len(data) // 2] ^= 0xFF
    seg.write_bytes(bytes(data))
    r = _run("verify", str(a), str(bad))
    assert r.returncode == 1 and "damaged" in r.stdout
    miss = tmp_path / "miss"
    shutil.copytree(a, miss)
    shutil.rmtree(miss / "seg" / "000001")
    assert _run("verify", str(miss)).returncode == 1
    r = _run("verify", str(a), str(b), "--json", str(tmp_path / "v.json"))
    assert r.returncode == 1
    first = json.loads((tmp_path / "v.json").read_text())["results"][0]["first_difference"]
    assert first["index"] == 0 and first["tick"] == 0 and first["entities"]["a"] and first["rng_at_segment_start"]["differ"]
    failed = tmp_path / "failed"
    shutil.copytree(a, failed)
    m = _man(failed)
    m["status"] = "error"
    (failed / "manifest.json").write_text(json.dumps(m))
    assert _run("verify", str(a), str(failed)).returncode == 1
    assert _run("compare", str(a), str(failed)).returncode == 1


def test_generations_keep_two_and_never_retire_before_a_newer_one_is_good(tmp_path):
    import gzip as gz
    import pytest
    from zombiesim.durable import Generations, copy_atomic

    g = Generations(tmp_path / "r", keep=2)

    def writer(text):
        def w(p):
            with gz.open(p, "wb") as f:
                f.write(text.encode())
        return w
    for t in (10, 20, 30):
        g.commit(t, writer(f"state {t}"), {"n": t})
    assert [r["tick"] for r in g.records()] == [30, 20]
    # the newest damaged: it is skipped, and the next commit does not retire the last good one first
    p = g.ck(30)
    p.write_bytes(p.read_bytes()[:5])
    rec, skipped = g.newest_valid()
    assert rec["tick"] == 20 and [r["tick"] for r in skipped] == [30]
    g.commit(40, writer("state 40"), {"n": 40})
    assert [r["tick"] for r in g.records()] == [40, 20]
    g.keep_also.add(20)
    g.commit(50, writer("state 50"), {"n": 50})
    assert [r["tick"] for r in g.records()] == [50, 40, 20]
    # a copy is checked against its source's checksum before it replaces anything
    src = tmp_path / "src.bin"
    src.write_bytes(b"abc")
    with pytest.raises(IOError):
        copy_atomic(src, tmp_path / "dst.bin", sha256="0" * 64)
    assert not (tmp_path / "dst.bin").exists()
    copy_atomic(src, tmp_path / "dst.bin")
    assert (tmp_path / "dst.bin").read_bytes() == b"abc"


def test_soak_rejects_unsafe_destinations_and_compares_segments(tmp_path):
    work, mirror = tmp_path / "work", tmp_path / "mirror"
    other = tmp_path / "other"
    other.mkdir()
    sentinel = other / "unrelated.txt"
    sentinel.write_text("keep")
    assert _run(*SOAK, "-o", work, "--mirror", mirror,
                env_extra={"ZOMBIESIM_BENCH_CRASH": "tick:30"}).returncode == 17
    before = _man(mirror)
    assert _run("soak", "--resume", other, "--mirror", mirror).returncode != 0
    assert sentinel.read_text() == "keep"
    assert _run(*SOAK, "-o", tmp_path / "new", "--mirror", mirror).returncode != 0
    assert _man(mirror) == before
    assert _run(*SOAK, "-o", tmp_path / "x", "--mirror", tmp_path / "x/m").returncode != 0
    assert _run("soak", "--resume", work).returncode == 0
    assert _run("compare", work, mirror, "--events").returncode == 0


def test_regular_verify_checks_manifest_even_when_gzip_is_valid(tmp_path):
    import gzip
    out = tmp_path / "run"
    _bench("run", *SMALL, "--ticks", "12", "-o", str(out))
    assert _run("verify", out).returncode == 0
    p = out / "run/events.jsonl.gz"
    original = gzip.decompress(p.read_bytes())
    p.write_bytes(gzip.compress(original.replace(b'"t":0', b'"t":1', 1)))
    assert _run("verify", out).returncode == 1
    p.write_bytes(gzip.compress(b""))
    assert _run("verify", out).returncode == 1
