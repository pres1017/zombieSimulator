"""A tiny synthetic run for the story server tests: a hospital, a store, a supermarket, a water plant and a
few homes, with the events written by hand after the patterns of the recorded county run (seed 11).
The ids are this fixture's own; nothing in the viewer may depend on them."""
from __future__ import annotations

import gzip
import json
from pathlib import Path

import numpy as np

HOSPITAL, STORE, MARKET, PLANT, HOME_A, HOME_B, FARM = 0, 1, 2, 3, 4, 5, 6
NURSE, A, B, C, D = 10, 11, 12, 13, 14          # D is not in the rescue
SHOUTER = 15
CHILD = 16                                     # Cal's daughter: his household
PEOPLE = {NURSE: "Nora Nurse", A: "Amy Able", B: "Ben Baker", C: "Cal Carter", D: "Dee Dunn", SHOUTER: "Sam Shout", CHILD: "Cora Carter"}
CROWD = list(range(30, 50))                    # the people sheltering at BigMart; 30 leads them
OPERATORS = [40, 41]                           # two of them also run the water plant
PEOPLE.update({p: f"Pat Crowd{p}" for p in CROWD})


def _world(d: Path, nb: int = 8):
    np.savez(d / "world.npz", b_x=np.arange(nb, dtype=np.float32) * 100, b_y=np.zeros(nb, np.float32),
             b_type=np.array([8, 5, 4, 5, 0, 0, 1, 0][:nb], np.int16), b_floors=np.array([3, 1, 1, 1, 1, 1, 1, 1][:nb], np.int16),
             b_cap=np.full(nb, 40, np.int32), b_hp=np.full(nb, 100, np.float32), b_food=np.zeros(nb, np.float32),
             water=np.zeros((4, 4), np.uint8))
    (d / "world.json").write_text(json.dumps({
        "name": "Test County", "seat": "Testville", "width": 1000, "height": 1000, "water_cell": 50.0, "exits": [],
        "towns": [{"name": "Testville", "x": 300, "y": 0, "pop": 100, "seat": True, "r": 2000}], "pois": {},
        "b_names": {str(HOSPITAL): "Test Regional Hospital", str(MARKET): "BigMart", str(PLANT): "the Testville water plant"}}))


def build(d: Path, events: list, ticks: int = 300, done: bool = True, upto: int | None = None, lives: dict | None = None,
          extra: dict | None = None):
    """Write the run. done: a finished run (summary.json, lives); else a live one whose progress stops at upto."""
    d.mkdir(parents=True, exist_ok=True)
    _world(d)
    with gzip.open(d / "people.jsonl.gz", "wt", encoding="utf-8") as f:
        for pid, name in PEOPLE.items():
            f.write(json.dumps({"id": pid, "name": name, "age": 12 if pid == CHILD else 40, "male": pid % 2 == 1, "job": "x",
                                "hh": 99 if pid in (C, CHILD) else pid, "home": HOME_B if pid in (D, CHILD) else HOME_A,
                                "work": -1, "stats": {}, "traits": {}}) + "\n")
    evs = sorted(events, key=lambda e: e["t"])
    if not done and upto is not None:
        evs = [e for e in evs if e["t"] <= upto]
    raw = b"".join((json.dumps(e) + "\n").encode() for e in evs)
    blob = gzip.compress(raw)
    (d / "events.jsonl.gz").write_bytes(blob)
    (d / "events.idx").write_text(json.dumps({"o": 0, "n": len(blob), "t0": 0, "t1": upto if upto is not None else ticks,
                                              "e": len(evs)}) + "\n")
    base = {"county": "Test County", "seed": 1, "tick_minutes": 5.0, "start_hour": 20.0, "snapshot_every": 1,
            "ticks_per_day": 288, "population": len(PEOPLE), "curve": [], "counters": {}, "ticks": ticks, **(extra or {})}
    if done:
        (d / "summary.json").write_text(json.dumps(base))
        with gzip.open(d / "lives.jsonl.gz", "wt", encoding="utf-8") as f:
            for pid, life in (lives or {}).items():
                f.write(json.dumps({"id": pid, **life}) + "\n")
    else:
        (d / "progress.json").write_text(json.dumps({**base, "tick": upto, "running": True}))
    return d


def hospital_events():
    """The evacuation: the nurse sees a turn, leads three out, is bitten, gets them to the store, shuts
    herself away and turns there. A (bitten on the way, hid it) turns in the store and bites B; C lives
    until a late death; D is a neighbour who owes her nothing."""
    ppl = [A, B, C]
    return [
        {"t": 3, "k": "turned", "a": 0, "z": 0, "bld": HOSPITAL, "x": 0, "y": 0, "bitten_at": 0, "room": "waiting room"},
        {"t": 3, "k": "aware", "a": NURSE, "how": "saw", "bld": HOSPITAL},
        {"t": 3, "k": "understands", "a": NURSE, "level": 2, "via": "saw_turn"},
        {"t": 4, "k": "group_formed", "g": 5, "kind": "band", "a": NURSE, "members": [NURSE, *ppl], "bld": HOSPITAL},
        {"t": 4, "k": "help", "a": NURSE, "bld": HOSPITAL, "people": ppl, "g": 5},
        {"t": 4, "k": "bitten", "a": NURSE, "z": 0, "timer_min": 28, "x": 5, "y": 0, "zp": 0},
        {"t": 4, "k": "bitten", "a": A, "z": 0, "timer_min": 15, "x": 6, "y": 0, "zp": 0},
        {"t": 5, "k": "led_out", "a": NURSE, "n": 3, "people": ppl, "bld": STORE},
        *[{"t": 5, "k": "owe", "a": p, "b": NURSE, "why": "led me out"} for p in ppl],
        {"t": 6, "k": "isolate", "a": NURSE, "bld": STORE, "told": [A, B, C, NURSE], "room": "restroom"},
        {"t": 7, "k": "death", "a": A, "cause": "turned", "bld": STORE, "x": 100, "y": 0},
        {"t": 7, "k": "turned", "a": A, "z": 1, "bld": STORE, "x": 100, "y": 0, "bitten_at": 4, "room": "sales floor"},
        {"t": 8, "k": "bitten", "a": B, "z": 1, "bld": STORE, "timer_min": 33, "x": 100, "y": 0, "zp": A, "room": "sales floor"},
        # a fight in the store lists everyone in it, the nurse too: being there is not biting anyone
        {"t": 8, "k": "combat", "ph": "close", "people": [B, C, NURSE], "p": [[B, None, None, None, None, "bitten", None]],
         "z": [[1, None, None, None, B, None]], "night": True, "x": 100, "y": 0},
        {"t": 10, "k": "death", "a": NURSE, "cause": "turned", "bld": STORE, "x": 100, "y": 0},
        {"t": 10, "k": "turned", "a": NURSE, "z": 4, "bld": STORE, "contained": True, "x": 100, "y": 0, "bitten_at": 4, "room": "restroom"},
        {"t": 15, "k": "death", "a": B, "cause": "turned", "bld": STORE, "x": 100, "y": 0},
        {"t": 15, "k": "turned", "a": B, "z": 7, "bld": STORE, "x": 100, "y": 0, "bitten_at": 8, "room": "restroom", "put_down_by": C},
        {"t": 250, "k": "death", "a": C, "cause": "killed by the undead", "bld": FARM, "x": 600, "y": 0},
    ]


def market_events():
    """BigMart: an enclave of 20, a split leaves 18, the undead gather, Sam's gunshots draw most of them,
    they break in, Sam dies in the first minutes, people are bitten (one of them twice) and die over the day."""
    t_b = 50
    return [
        {"t": 20, "k": "group_formed", "g": 7, "kind": "enclave", "a": 30, "members": [30], "bld": MARKET},
        *[{"t": 20, "k": "group_join", "g": 7, "a": p, "leader": 30} for p in CROWD[1:]],
        {"t": 20, "k": "enclave", "g": 7, "a": 30, "bld": MARKET, "size": 20, "gate": 6},
        {"t": 30, "k": "split", "g": 7, "a": 31, "b": 30, "n": 2, "left": 18, "bld": MARKET},
        {"t": 40, "k": "horde_siege", "bld": MARKET, "n": 30, "inside": 18, "name": "BigMart",
         "drawn": {"sound": "gunshot", "n": 12, "by": SHOUTER}},
        {"t": t_b, "k": "breach", "bld": MARKET, "pressure": 25, "occupants": CROWD[2:], "n_inside": 18, "name": "BigMart",
         "drawn": {"sound": "gunshot", "n": 20, "by": SHOUTER}},
        {"t": t_b, "k": "death", "a": SHOUTER, "cause": "killed by the undead", "x": 200, "y": 0},
        {"t": t_b, "k": "bitten", "a": 32, "z": 3, "bld": MARKET, "x": 200, "y": 0},
        {"t": t_b + 2, "k": "bitten", "a": 32, "z": 3, "bld": MARKET, "x": 200, "y": 0},     # the same person twice
        *[{"t": t_b + 5, "k": "bitten", "a": p, "z": 3, "bld": MARKET, "x": 200, "y": 0} for p in range(33, 38)],
        {"t": t_b + 20, "k": "bitten", "a": 38, "z": 3, "bld": MARKET, "x": 200, "y": 0},   # after the first hour
        {"t": t_b + 10, "k": "death", "a": 32, "cause": "killed by the undead", "bld": MARKET, "x": 200, "y": 0},
        {"t": t_b + 11, "k": "death", "a": 33, "cause": "killed by the undead", "bld": MARKET, "x": 200, "y": 0},
        {"t": t_b + 350, "k": "death", "a": 34, "cause": "killed by the undead", "bld": MARKET, "x": 200, "y": 0},
    ]


def water_events():
    """The plant stops and starts, pressure fails and comes back 3 hours later, both operators die, the plant
    stops for want of staff, and pressure fails again."""
    nb = "the undead are all around it"
    return [
        {"t": 100, "k": "plant_off", "bld": PLANT, "why": nb},
        {"t": 110, "k": "plant_on", "bld": PLANT},
        {"t": 120, "k": "plant_off", "bld": PLANT, "why": nb},
        {"t": 130, "k": "water_out", "note": f"water pressure in town fails ({nb})"},
        {"t": 166, "k": "water_back", "note": "water comes back on in town"},
        {"t": 150, "k": "death", "a": 40, "cause": "killed by the undead", "bld": PLANT, "x": 300, "y": 0},
        {"t": 190, "k": "death", "a": 41, "cause": "turned", "bld": PLANT, "x": 300, "y": 0},
        {"t": 200, "k": "plant_off", "bld": PLANT, "why": "nobody is left to run it"},
        {"t": 260, "k": "water_out", "note": "water pressure in town fails (nobody is left to run it)"},
    ]
