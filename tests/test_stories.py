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


def _county(tmp_path, utilities=True, **kw):
    evs = fx.hospital_events() + fx.market_events() + fx.water_events()
    extra = {"utilities": {"plant": fx.PLANT, "operators": fx.OPERATORS}} if utilities else {}
    if not kw.get("done", True):
        extra = {}                                       # a live run carries no summary; operators come from the log
    return Run(fx.build(tmp_path / "run", evs, ticks=500, extra=extra, **kw), follow=False)


def _acts(rec):
    return [a for s in rec["scenes"] for a in s["acts"]]


def test_place_story_counts_people_not_events_and_names_who_drew_them(tmp_path):
    r = _county(tmp_path)
    rec = r.story_json(f"place:{fx.MARKET}")
    o = rec["outcomes"]
    assert o["inside"] == 18 and o["pressure"] == 25
    assert o["bitten_first_hour"] == 6                   # 32 (twice) and 33-37; 38 was bitten later
    assert o["died_first_day"] == 2                      # 34 died after the first day
    text = " ".join(a["text"] for a in _acts(rec))
    assert "20 people" in text and "18 stay" in text     # the enclave at its height, then who stayed
    assert "ties 20 of them to Sam Shout's gunshots, not all 25" in text
    assert "Sam Shout is killed in the first minutes" in text
    assert "some of them among the bitten" in text       # never adds bites and deaths together
    assert [s["title"] for s in rec["scenes"]][:2] == ["Holding on", "The undead gather"]
    for a in _acts(rec):
        assert a["x"] is not None and a["shot"]          # every act says where to look and how
    ts = [a["t"] for a in _acts(rec)]
    assert ts == sorted(ts)


def test_partial_run_place_story_stops_at_the_record(tmp_path):
    r = _county(tmp_path, done=False, upto=45)
    rec = r.story_json(f"place:{fx.MARKET}")
    assert rec["outcomes"] == {} and all(a["t"] <= 45 for a in _acts(rec))
    assert all(s["title"] != "The breach" for s in rec["scenes"])


def test_group_story_counts_everyone_who_was_ever_part_of_it(tmp_path):
    r = _county(tmp_path)
    rec = r.story_json("group:7")
    assert len(rec["entities"]["people"]) == 20
    assert rec["title"] == "Pat Crowd30's enclave at BigMart"
    groups = r.stories_json("groups")["stories"]
    ids = [g["id"] for g in groups]
    assert len(ids) == len(set(ids)) and "group:7" in ids
    assert any(i.startswith("group:rescue:") for i in ids) is False     # three people is not a rescue of note


def test_water_story_follows_the_plant_and_its_operators(tmp_path):
    r = _county(tmp_path)
    rec = r.story_json("county:water")
    assert rec["outcomes"] == {"outages": 2, "stoppages": 3}
    text = " ".join(a["text"] for a in _acts(rec))
    assert "stops and starts 2 times" in text
    assert "taps come back 3 hours later" in text
    assert "own wells" in text                           # pressure loss is the town mains', not every home's
    assert text.index("Pat Crowd40") < text.index("nobody is left to run it")
    assert "2 operators" in text
    ts = [a["t"] for a in _acts(rec)]
    assert ts == sorted(ts)                              # told in the order it happened
    assert [s["title"] for s in r.stories_json("county")["stories"]] == ["The town's water"]


def test_no_utility_data_means_no_water_story(tmp_path):
    r = Run(fx.build(tmp_path / "run", fx.hospital_events()), follow=False)
    assert r.story_json("county:water") is None
    assert r.stories_json("county")["stories"] == []


def test_index_built_in_pieces_matches_one_pass(tmp_path):
    from zombiesim.stories import StoryIndex
    r = _county(tmp_path)
    rows = r._get_events(range(1, r.last_id() + 1))
    one, two = StoryIndex(), StoryIndex()
    for eid, e in rows:
        one.add(eid, e)
    half = len(rows) // 2
    for eid, e in rows[:half]:
        two.add(eid, e)
    two.top("places"), two.top("groups")                # read between pieces, as a live viewer does
    for eid, e in rows[half:]:
        two.add(eid, e)
    for scope in ("people", "places", "groups", "county"):
        assert [str(x) for x in one.top(scope)] == [str(x) for x in two.top(scope)]


def test_headlines_say_isolation_and_enclaves_in_plain_words(tmp_path):
    r = _county(tmp_path)
    hs = {h["k"]: h for h in r.events(0, 500)["headlines"]}
    assert hs["isolate"]["text"].startswith("Nora Nurse knows what the bite means")
    assert "skill" in hs["enclave"]["text"]                       # analytical keeps the sim's numbers
    assert "skill" not in hs["enclave"]["cap"] and hs["enclave"]["cap"].startswith("Pat Crowd30 is in charge of 20 people")


def test_place_story_tells_every_break_in_and_repair_in_time_order(tmp_path):
    m = fx.MARKET
    events = [
        {"t": 10, "k": "breach", "bld": m, "pressure": 3, "occupants": [fx.A, fx.B, fx.C, fx.D], "n_inside": 4, "name": "BigMart"},
        {"t": 30, "k": "restore_start", "a": fx.A, "bld": m, "people": [fx.A, fx.B]},
        {"t": 33, "k": "restore_failed", "a": fx.A, "bld": m, "why": "the undead came"},
        {"t": 40, "k": "restore_start", "a": fx.A, "bld": m, "people": [fx.A, fx.B]},
        {"t": 88, "k": "restored", "a": fx.A, "bld": m, "people": [fx.A, fx.B], "hours": 4.0},
        {"t": 100, "k": "breach", "bld": m, "pressure": 9, "occupants": fx.CROWD[:6], "n_inside": 6, "name": "BigMart"},
        {"t": 500, "k": "restored", "a": fx.C, "bld": m, "people": [fx.C], "hours": 4.0},
        {"t": 700, "k": "breach", "bld": m, "pressure": 2, "occupants": [fx.D, fx.CHILD], "n_inside": 2, "name": "BigMart"},
    ]
    r = Run(fx.build(tmp_path / "run", events, ticks=800), follow=False)
    rec = r.story_json(f"place:{m}")
    assert rec["outcomes"]["inside"] == 6                                  # the biggest break-in is the one told in full
    scenes = {s["title"]: [a["text"] for a in s["acts"]] for s in rec["scenes"]}
    assert any("break in once already" in t and "4 people" in t for t in scenes["Holding on"])
    assert any("Amy Able and 1 other rehang" in t and "after 1 try that failed: the undead came" in t for t in scenes["Holding on"])
    assert any("Cal Carter rehangs and boards the door" in t for t in scenes["Mended"])
    assert any("break in again" in t and "2 people" in t for t in scenes["Mended"])
    assert not any("Nobody is recorded" in t for t in scenes["Mended"])   # people were there when it was broken into again
    ts = [a["t"] for a in _acts(rec)]
    assert ts == sorted(ts)
