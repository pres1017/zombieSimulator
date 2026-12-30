"""Phase 3, Milestone B3a: the Rust engine's start of a run against the Python reference.

The configuration and strain stages are compared for every bundled config, many seeds and a
set of overrides chosen for YAML 1.1's surprises (`zsim init --config-only` against
export_stage.config_stages). The world stages are compared as stage files
(tools/phase3/export_stage.py compare). Negative controls show each comparison catches a
deliberate difference. Needs the zsim binary (cargo build --release in rust/); without it the
tests skip, unless ZSIM_REQUIRED=1 (CI) makes a missing binary a failure.
"""
from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools" / "phase3"))
import export_stage as xs  # noqa: E402
import parity  # noqa: E402

ZSIM = ROOT / "rust" / "target" / "release" / "zsim"
CONFIGS = [None, "configs/small.yaml", "configs/navarro.yaml", "configs/navarro_east.yaml"]

# Overrides whose YAML reading differs from what a reader would guess, plus the strain's knobs.
OVERRIDES = [
    ["run.seed=7"],
    ["run.seed=010"],                       # octal: 8
    ["run.seed=0x1F"],
    ["run.seed=1_000"],
    ["run.seed=7.0"],                       # a float seed: int() truncates
    ["run.seed='12'"],                      # a str seed
    ["strain.enabled=false"],
    ["strain.enabled=no"],                  # YAML 1.1: False
    ["strain.enabled=off", "run.seed=3"],
    ["strain.enabled=0"],                   # falsy int
    ["strain.virulence=1.5"],
    ["strain.virulence=-2"],
    ["strain.virulence=null"],              # present but None: drawn
    ["strain.virulence_sd=0"],
    ["strain.virulence_sd=2.5", "run.seed=11"],
    ["strain.trait_noise=0"],
    ["strain.fix.speed=0.4", "strain.fix.legs=-1"],
    ["strain.units.toughness=0.8", "strain.units.rising=3"],
    ["strain.fix={}", "strain.units="],      # falsy: ignored
    ["strain="],                            # strain: None -> {} -> enabled
    ["infection.timer_median_min=10000"],   # widens timer_max_min
    ["infection.bite_infect_prob=1.5"],     # clipped on the logit
    ["infection.bite_infect_prob=0"],
    ["zombies.shamble_mps=2"],              # an int base
    ["zombies.shamble_mps=true"],           # float(True)
    ["restore.on=true"],                    # a str key 'on' beside the True key
    ["x.y.z=[1, 2.5, {a: b, 'c d': ~}]"],
    ["county.name=O'Brien"],
    ["county.name='It''s'"],
    ["county.name=\"Tab\\tand \\u00e9\""],
    ["a=1e9", "b=1.0e+9", "c=.5", "d=-.5", "e=.inf", "f=-.Inf", "g=.NaN", "h=~", "i=", "j=08", "k=-0",
     "l=190:20:30", "m=1:30.5", "n=0b101", "o=+12", "p=Yes", "q=ON", "r=nULL", "s=1_0.5_0"],
    ["  run.seed  =5"],                     # key stripped, value read as YAML
    ["run2.x=1", "county={name: X, source: map, map: maps/x}"],   # new section; a section replaced
]


def zsim(*args):
    if not ZSIM.exists():
        if os.environ.get("ZSIM_REQUIRED") == "1":
            pytest.fail(f"{ZSIM} missing: cargo build --release in rust/")
        pytest.skip("zsim not built (cargo build --release in rust/)")
    return subprocess.run([str(ZSIM), *map(str, args)], capture_output=True, text=True, cwd=ROOT)


def rust_config(config, overrides):
    args = ["init", "--config-only"] + (["--config", config] if config else [])
    for o in overrides:
        args += ["--set", o]
    r = zsim(*args)
    assert r.returncode == 0, r.stderr
    return json.loads(r.stdout)


def python_config(config, overrides):
    cwd = os.getcwd()
    os.chdir(ROOT)
    try:
        return xs.config_stages(config, overrides)
    finally:
        os.chdir(cwd)


def first_diff(a: dict, b: dict) -> str | None:
    for k in ("seed", "config_before", "config_after", "strain"):
        x, y = xs.shared(a.get(k)), xs.shared(b.get(k))
        if x != y:
            return f"{k}: {xs._short(x)} vs {xs._short(y)}" + xs._json_diff(x, y)
    return None


@parity.only
@pytest.mark.parametrize("config", CONFIGS, ids=lambda c: c or "defaults")
def test_config_and_strain_match_python_for_every_config(config):
    assert first_diff(rust_config(config, []), python_config(config, [])) is None


@parity.only
@pytest.mark.parametrize("overrides", OVERRIDES, ids=lambda o: " ".join(o))
def test_config_and_strain_match_python_under_overrides(overrides):
    assert first_diff(rust_config("configs/small.yaml", overrides), python_config("configs/small.yaml", overrides)) is None


@parity.only
@pytest.mark.parametrize("seed", list(range(0, 40)) + [2**31 - 1, 2**40 + 3, 2**63 - 1])
def test_strain_matches_python_across_seeds(seed):
    o = [f"run.seed={seed}"]
    assert first_diff(rust_config("configs/navarro.yaml", o), python_config("configs/navarro.yaml", o)) is None


@pytest.mark.parametrize("overrides", [["run.seed.x=1"], ["run.seed=-1"], ["x=[1"], ["x=&a 1"], ["x=!!str 1"],
                                       ["x=2001-12-14"], ["run=3"]], ids=lambda o: o[0])
def test_what_python_refuses_or_this_reader_does_not_read_is_refused(overrides):
    """Python raises (a key through an int, a negative seed, a section replaced by an int, a
    broken flow), reads a value no config can hold (a date), or the YAML uses what this
    reader leaves out (anchors, tags; docs/engine-phase3-b3a.md): Rust must refuse, not guess."""
    r = zsim("init", "--config-only", "--config", "configs/small.yaml", "--set", overrides[0])
    assert r.returncode != 0 and r.stderr


@pytest.mark.parametrize("config_only", [True, False])
@pytest.mark.parametrize("settings,field", [
    (["strain.enabled=false", "run.seed=-1"], "run.seed"),
    (["strain=true"], "strain"),
    (["strain.fix=2"], "strain.fix"),
    (["strain.units=2"], "strain.units"),
    (["strain.virulence=.inf"], "strain.virulence"),
    (["strain.trait_noise=.NaN"], "strain.trait_noise"),
    (["strain.fix.speed=3000"], "zombies.shamble_mps"),
    (["strain.units.speed=.inf"], "speed"),
    (["infection.timer_median_min=1.0e+308", "strain.fix.incubation=0"], "infection.timer_max_min"),
])
def test_invalid_init_rejected_before_output(tmp_path, settings, field, config_only):
    target = tmp_path / "invalid.zsfx"
    mode = ["--config-only"] if config_only else ["--out", target]
    flags = [arg for item in settings for arg in ("--set", item)]
    result = zsim("init", "--config", "configs/small.yaml", *flags, *mode)
    assert result.returncode != 0 and field in result.stderr, result.stderr
    assert "panicked" not in result.stderr and not target.exists()


@parity.only
def test_config_comparison_catches_a_changed_value():
    """Negative control: one changed scalar deep in the tree, and one changed strain draw."""
    a = rust_config("configs/small.yaml", [])
    b = dict(a, config_before=a["config_before"].replace('"tick_minutes":5', '"tick_minutes":5.0'))
    assert "run.tick_minutes: 5 vs 5.0" in first_diff(a, b)
    c = rust_config("configs/small.yaml", ["run.seed=2"])
    assert first_diff(dict(a, seed=2), c).startswith("config_before")
    d = dict(a, strain=a["strain"].replace('"virulence":', '"virulence":1', 1))
    assert first_diff(a, d).startswith("strain")


# ============================================================================ world stages

def _stage(tmp_path, name, config, overrides=(), engine="rust", derived=True):
    out = tmp_path / f"{name}.{engine}.zsfx"
    sets = [x for o in overrides for x in ("--set", o)]
    nd = [] if derived else ["--no-derived"]
    if engine == "rust":
        r = zsim("init", "--config", config, *sets, *nd, "-o", out)
    else:
        r = subprocess.run([sys.executable, str(ROOT / "tools/phase3/export_stage.py"), "export", "--config", config,
                            *sets, *nd, "-o", str(out)], capture_output=True, text=True, cwd=ROOT,
                           env=dict(os.environ, OPENBLAS_NUM_THREADS="1"))
    assert r.returncode == 0, r.stderr
    return out


@parity.only
@pytest.mark.parametrize("overrides", [[], ["county.world_seed=3"], ["run.seed=7", "strain.enabled=false"]],
                         ids=lambda o: " ".join(o) or "default")
def test_small_county_stages_match_python(tmp_path, overrides):
    a = _stage(tmp_path, "s", "configs/small.yaml", overrides, "python")
    b = _stage(tmp_path, "s", "configs/small.yaml", overrides, "rust")
    assert xs.compare(a, b) == []


@parity.only
@pytest.mark.parametrize("overrides", [[], ["county.lake_refuge=false"]], ids=lambda o: " ".join(o) or "default")
def test_east_navarro_stages_match_python(tmp_path, overrides):
    a = _stage(tmp_path, "e", "configs/navarro_east.yaml", overrides, "python")
    b = _stage(tmp_path, "e", "configs/navarro_east.yaml", overrides, "rust")
    assert xs.compare(a, b) == []


@parity.only
def test_stage_comparison_catches_deliberate_discrepancies(tmp_path):
    """Negative controls: one bit of a building's position, one cell of the water distance, the
    refuge's id in the header, a reordered ball query, and a different world seed are each named."""
    import numpy as np
    import zsfx
    base = _stage(tmp_path, "c", "configs/navarro_east.yaml")
    head, arrays = zsfx.read(base)

    def variant(tag, mutate):
        h, a = json.loads(json.dumps(head)), {k: np.array(v, copy=True) for k, v in arrays.items()}
        mutate(h, a)
        p = tmp_path / f"{tag}.zsfx"
        zsfx.write(p, h, a, bool_as_u1=False)
        d = xs.compare(base, p)
        assert d, tag
        return d[0]

    def bump_x(h, a):
        a["sim.world.b{x}#v"].view(np.uint32)[123] ^= 1
    assert variant("x", bump_x).startswith("sim.world.b{x}#v[123]")

    def water(h, a):
        k = int(np.flatnonzero(a["derived.water_dist"])[0])
        a["derived.water_dist"][k] = np.nextafter(a["derived.water_dist"][k], 0)
    assert variant("w", water).startswith("derived.water_dist[")

    def refuge(h, a):
        h["lake_refuge"] += 1
    assert variant("r", refuge).startswith("header lake_refuge")

    def ball(h, a):
        o, i = a["derived.index.b_ball300_o"], a["derived.index.b_ball300_i"]
        k = int(np.flatnonzero(np.diff(o) >= 2)[0])
        i[o[k]], i[o[k] + 1] = i[o[k] + 1], i[o[k]]
    assert variant("b", ball).startswith("derived.index.b_ball300_i[")

    other = _stage(tmp_path, "c2", "configs/small.yaml", ["county.world_seed=2"], derived=False)
    one = _stage(tmp_path, "c1", "configs/small.yaml", derived=False)
    assert xs.compare(one, other)[0].startswith("header config_before")
