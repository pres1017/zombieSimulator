"""Story records for the replay: captions, what became of the people a story touched, group, place and
county stories. Uses the small synthetic run in story_fixture.py."""
from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import story_fixture as fx  # noqa: E402

from zombiesim.viewer.server import Run  # noqa: E402


def _run(tmp_path, **kw):
    return Run(fx.build(tmp_path / "run", fx.hospital_events(), **kw), follow=False)


def test_captions_name_the_subject_and_hide_timers(tmp_path):
    r = _run(tmp_path)
    tl = {e["k"]: e for e in r.person(fx.NURSE)["timeline"]}
    assert tl["bitten"]["cap"].startswith("Nora Nurse is bitten by what had been")
    assert "timer" not in tl["bitten"]["cap"].lower()
    assert tl["isolate"]["cap"] == "Nora Nurse knows what the bite means, and shuts herself in the restroom, away from the others."
    assert tl["help"]["people"] == [fx.A, fx.B, fx.C]
    assert tl["isolate"]["people"] == [fx.A, fx.B, fx.C]                 # told: not herself


def test_what_happened_next_follows_the_rescued(tmp_path):
    r = _run(tmp_path, lives={fx.C: {"alive": False}})
    n = r.next_json(fx.NURSE)
    g = n["groups"][0]
    assert sorted(g["people"]) == [fx.A, fx.B, fx.C]                      # exactly the three, not the nurse
    assert g["counts"] == {"dead": 3}
    assert g["last_death"] == 250
    assert [(link["a"], link["b"]) for link in n["links"]] == [(fx.A, fx.B)]   # A bit B; the nurse bit nobody
    fates = {p["id"]: p["fate"] for p in n["people"]}
    assert fates[fx.C]["status"] == "dead" and fates[fx.C]["t"] == 250
    assert fates[fx.B].get("put_down_by") == fx.C
    assert n["ending"]["status"] == "dead" and n["ending"]["turned"]
    assert fx.D not in fates


def test_a_partial_run_cannot_reveal_a_later_death_or_claim_survival(tmp_path):
    r = _run(tmp_path, done=False, upto=100)
    n = r.next_json(fx.NURSE)
    fates = {p["id"]: p["fate"] for p in n["people"]}
    assert fates[fx.C]["status"] == "unknown"            # died at 250: not in the record yet, and not "alive"
    assert "nothing confirms" in next(p for p in n["people"] if p["id"] == fx.C)["fate_text"]
    assert n["groups"][0]["counts"] == {"dead": 2, "unknown": 1}
