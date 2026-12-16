"""Story mining: find the lives worth watching in a run, and tell them.

The interesting-life score follows the plan:
  * days survived, weighted toward surviving with low stats
  * big stat changes (nerve 3 -> 5) and big trust drops (7 -> 1)
  * meeting other high-scoring people (stories cross over)
  * picking an option that scored low, or having one cut by fear
  * dying within reach of safety
  * plus the moments that make a story: leading people out, raids, gates,
    decoys, confessing a bite, being taken in or turned away.
"""
from __future__ import annotations

import gzip
import json
import math
import re
from collections import defaultdict
from pathlib import Path

import numpy as np

from .constants import B_NAMES

LIST_KEYS = ("people", "members", "party", "defenders", "occupants", "deputies", "told", "lost", "objectors", "also")

RAID_KINDS = {"raid", "raid_planned", "raid_end", "raid_turn_back"}
RAID_FAMILY_CAP = 14

# Moments where being merely named (a party list, the people led out) also counts, at 40%.
SHARED = {"help", "led_out", "raid", "raid_end", "raid_turn_back", "breach", "locked_away", "exiled", "gate", "took_in", "refused", "confess", "treated", "enclave",
          "left_behind", "waited_for", "found_child", "bond", "held_door", "errand_end", "fight", "clear", "clear_end",
          "special_down", "split", "cast_out", "challenge", "succession", "courting", "vote",
          "brawl", "talked_down", "together", "breakup", "raid_repelled", "held_off", "with_partner"}

SPECIAL_DOWN_SHARE = {"brute": 1.0, "howler": 0.7, "runner": 0.35, "lurker": 0.35}
MOMENT_WEIGHTS = {
    "help": 8, "led_out": 6, "raid": 6, "raid_planned": 4, "decoy": 20, "isolate": 6, "locked_away": 6,
    "confess": 5, "exiled": 6, "conceal": 3, "lure": 2, "harvest_start": 3, "took_in": 2, "refused": 1,
    "turned_outside": 15, "bitten_outside": 10, "returned": 9, "route_incident": 7, "screened": 5,
    "gate": 1, "turned_back": 4, "turned_back_cordon": 2, "escaped": 5, "offroad": 5, "bunker": 4,
    "enclave": 6, "rules": 3, "gate_policy": 3, "walked_out": 5, "radio_help": 5, "treated": 1.5,
    "lifts": 2, "new_leader": 2, "group_leave": 1.5, "roadblock_overrun": 3, "abandon_car": 1,
    "learn_rule": 2, "wound_infected": 2, "breach": 3, "boat": 2, "start": 6,
    "raid_end": 4, "raid_turn_back": 3,
    "errand": 1.5, "errand_end": 2, "left_behind": 6, "waited_for": 3, "guilt": 4, "grief": 3, "bond": 3,
    "found_child": 5, "held_door": 18, "owe": 0.5, "held_door_end": 6, "trade": 4, "siphon": 3, "car_shelter": 3,
    "walk_out": 5, "radio_silent": 5, "broadcast_lost": 2, "dog_warning": 1,
    "fight": 3, "clear_planned": 4, "clear": 5, "clear_end": 4, "special": 4, "special_down": 14,
    "brute_breach": 5, "howl": 3, "bite_clean": 8,
    "rations": 3, "stole_food": 4, "food_missing": 4, "cast_out": 6, "split": 6,
    "rule": 4, "courting": 4, "challenge": 8, "vote": 2, "succession": 5,
    "breakdown": 5, "brawl": 4, "talked_down": 4, "together": 4, "breakup": 3, "with_partner": 3,
    "turned_from_door": 1.5, "scratched": 3, "scratch_clean": 5, "necrosis": 3, "amputation": 8, "sniped": 2,
    "warned_off": 4, "shot_stranger": 8, "mistaken": 12, "raid_repelled": 10, "held_off": 3,
    "went_to_turned": 12, "understands": 1,
    "shrugs_off": 6, "fever": 5, "sat_with": 8, "realises_bite": 6, "recognised_bite": 8,
    "reached_refuge": 3, "refuge_fell": 14, "slipped_past": 2, "broke_away": 2,
}
CAPS = {"lure": 12, "treated": 10, "gate": 8, "took_in": 8, "refused": 4, "breach": 6, "learn": 0,
        "radio_help": 5, "raid_planned": 8, "new_leader": 6, "isolate": 6, "conceal": 3, "decoy": 25,
        "abandon_car": 2, "learn_rule": 2, "turned_back_cordon": 4, "offroad": 10, "enclave": 10,
        "gate_policy": 6, "rules": 3, "raid": 12, "walked_out": 5, "help": 16, "led_out": 12,
        "errand": 4, "errand_end": 8, "waited_for": 6, "owe": 2, "bond": 6, "grief": 6, "fight": 8, "clear_end": 6,
        "rations": 6, "stole_food": 8, "food_missing": 8, "vote": 6, "rule": 4, "courting": 4,
        "breakdown": 4, "brawl": 6, "talked_down": 4, "together": 2, "breakup": 2, "with_partner": 3,
        "turned_from_door": 6, "scratched": 8, "sniped": 8, "necrosis": 4, "warned_off": 4, "held_off": 6,
        "understands": 2, "reached_refuge": 2, "slipped_past": 4, "broke_away": 4}


class Gazetteer:
    """Turns building ids and coordinates into words."""

    def __init__(self, run_dir: Path):
        meta = json.loads((run_dir / "world.json").read_text(encoding="utf-8"))
        z = np.load(run_dir / "world.npz")
        self.towns = meta["towns"]
        self.names = {int(k): v.replace(" (inferred)", "") for k, v in meta["b_names"].items()}
        self.btype = z["b_type"]
        self.bx = z["b_x"]
        self.by = z["b_y"]
        self.tick_minutes = 5.0
        self.start_min = 20 * 60.0
        # homes are named after the family that lives there: "the Hughes farm"
        self.family = {}
        pf = run_dir / "people.jsonl.gz"
        if pf.exists():
            with gzip.open(pf, "rt", encoding="utf-8") as f:
                for line in f:
                    r = json.loads(line)
                    self.family.setdefault(r["home"], r["name"].split()[-1])

    def place(self, x: float, y: float) -> str:
        best, bd = None, 1e18
        for t in self.towns:
            d = math.hypot(t["x"] - x, t["y"] - y) - t["r"]
            if d < bd:
                best, bd = t, d
        if bd < 300:
            return best["name"]
        ang = math.degrees(math.atan2(y - best["y"], x - best["x"]))
        dirs = ["east", "northeast", "north", "northwest", "west", "southwest", "south", "southeast"]
        return f"{math.hypot(x - best['x'], y - best['y']) / 1000:.0f} km {dirs[int(((ang + 22.5) % 360) // 45)]} of {best['name']}"

    def building(self, b) -> str:
        if b is None or b < 0:
            return "outdoors"
        b = int(b)
        if b in self.names:
            return self.names[b]
        t = B_NAMES.get(int(self.btype[b]), "building")
        where = self.place(float(self.bx[b]), float(self.by[b]))
        if b in self.family and t in ("house", "farm", "cabin"):
            return f"the {self.family[b]} {t} in {where}" if "km" not in where else f"the {self.family[b]} {t}, {where}"
        art = "an" if t[0] in "aeiou" else "a"
        return f"{art} {t} in {where}" if "km" not in where else f"{art} {t} {where}"

    def clock(self, t: int) -> str:
        m = self.start_min + t * self.tick_minutes
        return f"day {int(m // 1440):>2} {int(m % 1440 // 60):02d}:{int(m % 60):02d}"


def _events(run_dir: Path):
    with gzip.open(run_dir / "events.jsonl.gz", "rt", encoding="utf-8") as f:
        for line in f:
            yield json.loads(line)


RAID_WHY = {
    "lost_leader": "the one leading it is dead",
    "losses": "too many of them are dead",
    "too_long": "a day and a half on the road and still not there",
    "cut_off": "the undead keep cutting them off",
}


def _nth(n: int) -> str:
    return {2: "second", 3: "third", 4: "fourth", 5: "fifth", 6: "sixth"}.get(n, f"{n}th")


def _and(xs) -> str:
    """'a', 'a and b', 'a, b and c' (empty parts dropped)."""
    xs = [x for x in xs if x]
    return " and ".join([", ".join(xs[:-1]), xs[-1]]) if len(xs) > 1 else (xs[0] if xs else "")


def raid_end_text(e, nm, bld) -> str:
    """How a raid ended, as one line. Shared with the viewer."""
    o = e.get("outcome")
    lost = len(e.get("lost") or [])
    back = len(e.get("party") or [])
    died = f" {lost} of them didn't make it." if lost else ""
    if o == "called_off":
        obj = e.get("objectors") or []
        names = ", ".join(nm(p) for p in obj[:3]) + (" and others" if len(obj) > 3 else "")
        return f"{nm(e['a'])} is talked out of the raid on {bld} by {names}."
    if o == "home":
        food = e.get("food") or 0
        gone = " Nobody is there to come back to." if e.get("home_gone") else ""
        hens = e.get("hens") or 0
        got = _and([f"{food} days of food" if food >= 1 else "", f"{hens} hens" if hens else ""])
        return (f"The raid on {bld} gets home after {e.get('hours')} hour{'' if e.get('hours') == 1 else 's'}"
                + (f" with {got}." if got else ", with almost nothing.") + died + gone)
    if o == "home_empty":
        return f"The raid on {bld} comes home empty-handed ({RAID_WHY.get(e.get('why'), 'turned back')})." + died
    if o == "wiped_out":
        return f"Nobody comes back from the raid on {bld}: all {lost} are dead."
    if o == "scattered":
        return f"The raid on {bld} never makes it home; the {back} left scatter." + died
    if o == "fell_apart":
        return f"The raid on {bld} falls apart on the road; everyone goes their own way." + died
    return f"The raid on {bld} ends ({o})."


def _who(e) -> list:
    out = []
    for k in ("a", "b", "was"):
        v = e.get(k)
        if isinstance(v, int) and v >= 0:
            out.append(v)
    for k in LIST_KEYS:
        v = e.get(k)
        if isinstance(v, list):
            out.extend(int(x) for x in v if isinstance(x, int))
    return out


def _load_lives(run_dir: Path) -> dict:
    lives = {}
    with gzip.open(run_dir / "lives.jsonl.gz", "rt", encoding="utf-8") as f:
        for line in f:
            r = json.loads(line)
            lives[r["id"]] = r
    return lives


def repeat_weight(n: int) -> float:
    """What the (n+1)-th moment of the same kind is worth: a story is not made by repeating it.
    The total for any number of repeats stays under 1.65x a single one."""
    return 1.0 / (1 + n) ** 2


def mine_run(run_dir: Path, top: int = 10) -> dict:
    run_dir = Path(run_dir)
    summary = json.loads((run_dir / "summary.json").read_text(encoding="utf-8"))
    lives = _load_lives(run_dir)
    gz = Gazetteer(run_dir)
    tpd = 1440 / gz.tick_minutes
    moments = defaultdict(lambda: defaultdict(float))
    seen = defaultdict(lambda: defaultdict(int))   # how often each person has had each kind of moment

    def credit(p, k, w):
        n = seen[p][k]
        seen[p][k] = n + 1
        moments[p][k] += w * repeat_weight(n)
    partners = defaultdict(lambda: defaultdict(int))
    cut = defaultdict(int)
    bites_known = {}
    safety_deaths = {}
    big_food = None
    for e in _events(run_dir):
        k = e["k"]
        if k == "decide":
            if e.get("cut"):
                cut[e["a"]] += 1
            continue
        who = _who(e)
        if not who:
            continue
        w = MOMENT_WEIGHTS.get(k, 0)
        if k == "special_down":
            w *= SPECIAL_DOWN_SHARE.get(e.get("kind"), 1.0)     # a brute is a bigger story than a runner
        if w:
            actor = e.get("a")
            if isinstance(actor, int):
                credit(actor, k, w)
            if k in SHARED:
                for p in who[:30]:
                    if p != actor:
                        credit(p, k, w * 0.4)
        if k in ("trust", "treated", "took_in", "gate", "group_join", "raid", "led_out", "confess", "locked_away"):
            a, b = e.get("a"), e.get("b")
            if isinstance(a, int) and isinstance(b, int):
                partners[a][b] += 1
                partners[b][a] += 1
            if k in ("raid", "led_out") and isinstance(a, int):
                for p in _who(e):
                    if p != a:
                        partners[a][p] += 1
                        partners[p][a] += 1
        if k == "death" and e.get("cause") not in ("turned",):
            safety_deaths[e["a"]] = (e.get("x"), e.get("y"))
    # died within reach of safety: a building with lots of food nearby
    food = None
    try:
        z = np.load(run_dir / "world.npz")
        food = z["b_food"]
        rich = np.flatnonzero(food > 150)
        rx, ry = z["b_x"][rich], z["b_y"][rich]
    except Exception:
        rich = None

    base = {}
    for i, r in lives.items():
        s0, s1 = r["stats0"], r["stats1"]
        low = (10 - (s0["nerve"] + s0["fitness"]) / 2) / 10
        days = min(r["days"], 100)
        score = days * 0.35 * (1 + low)
        if r["alive"] and days > 20:
            score += 6 * (1 + low)
            if low >= 0.5:
                score += 8          # nobody would have bet on them
        dn = s1["nerve"] - s0["nerve"]
        score += abs(dn) * 4 + sum(abs(s1[k] - s0[k]) for k in s0 if k != "nerve") * 1.2
        score += r["max_trust_drop"] * 1.6
        score += min(15, r["against_odds"]) * 0.8 + min(10, cut[i]) * 0.5
        score += math.log1p(r["kills"]) * 2.0 + r["saves"] * 2.5 + math.log1p(r["near_miss"]) * 1.2
        mm = moments.get(i, {})
        capped = {k: min(v, CAPS.get(k, 40)) for k, v in mm.items()}
        # one story thread, however many events it has: raids count once, as a family
        raid_part = sum(v for k, v in capped.items() if k in RAID_KINDS)
        score += sum(v for k, v in capped.items() if k not in RAID_KINDS) + min(raid_part, RAID_FAMILY_CAP)
        if i in safety_deaths and rich is not None:
            x, y = safety_deaths[i]
            if x is not None and len(rich) and float(np.min(np.hypot(rx - x, ry - y))) < 120:
                score += 8
                mm = dict(mm)
                mm["died_near_safety"] = 8
        if r["escaped"]:
            score += 3
        base[i] = (score, mm)
    # stories cross over
    final = {}
    for i, (s, mm) in base.items():
        ps = partners.get(i, {})
        cross = sorted((base[p][0] for p in ps if p in base), reverse=True)[:4]
        final[i] = s + 0.12 * sum(cross)
    # pick greedily, and once someone is in, the people tied up in their story count for less:
    # the list should be several stories, not one enclave seen from eight sides
    pool = dict(final)
    ranked = []
    while pool and len(ranked) < top:
        i = max(pool, key=pool.get)
        ranked.append(i)
        del pool[i]
        for p in partners.get(i, {}):
            if p in pool:
                pool[p] *= 0.7
    out = []
    for i in ranked:
        r = lives[i]
        s0, s1 = r["stats0"], r["stats1"]
        changes = {k: (s0[k], s1[k]) for k in s0 if abs(s1[k] - s0[k]) >= 0.8}
        mm = base[i][1]
        out.append({
            "id": i, "name": r["name"], "age": r["age"], "job": r["job"], "score": round(final[i], 1),
            "fate": (r.get("outside_fate") or ("alive" if r["alive"] else "escaped the county" if r["escaped"] else r["death"])),
            "days": r["days"], "kills": r["kills"], "saves": r["saves"], "changes": changes,
            "nerve0": s0["nerve"], "moments": sorted(((k, round(v, 1)) for k, v in mm.items()), key=lambda kv: -kv[1])[:6],
            "met": [lives[p]["name"] for p, _ in sorted(partners.get(i, {}).items(), key=lambda kv: -base.get(kv[0], (0,))[0])[:4] if p in lives],
        })
    return {"run": str(run_dir), "summary": summary, "top": out}


def census_text(s):
    if "escaped_healthy" not in s:
        return f"{s['living']:,} uninfected here, {s['zombies']:,} undead, {s['escaped']:,} escaped."
    return (f"{s['living']:,} uninfected and {s['infected']:,} infected remain in the county. "
            f"{s['dead']:,} died locally, with {s['zombies']:,} active undead. "
            f"Of {s['escaped']:,} outside, {s['escaped_healthy']:,} are healthy, "
            f"{s['escaped_infected']:,} are infected and {s['turned_outside']:,} turned.")


def print_report(m: dict) -> None:
    s = m["summary"]
    print(f"\n=== {s['county']}  seed {s['seed']} ===")
    curve = s.get("curve", [])
    marks = [c for c in curve if c["day"] in (1, 3, 7, 14, 25, 50, 75, 100)]
    if marks:
        print("Living (not infected) in the county:  " + "   ".join(f"day {c['day']}: {c['living']:,}" for c in marks))
    print(census_text(s) + "  "
          + (f"The grid went down on day {s['power_fail_day']}" if s.get('power_fail_day') is not None else "The grid held")
          + (f"; town water failed on day {s['water_fail_day']}." if s.get('water_fail_day') is not None else "; town water held.")
          + (f"  Rest of Texas: presence {s['utilities']['presence']}, stress at the end {s['utilities']['stress_end']}."
             if s.get('utilities') else ""))
    c = s["counters"]
    print(f"Bites {c['bites']:,}, turned {c['turned']:,}, destroyed {c['zombies_destroyed']:,}, crippled {c.get('crippled', 0):,}, "
          f"crashes {c['crashes']}, breaches {c['breaches']}, raids {c['raids']}, turned away at gates {c['turned_away']}")
    print("\nLives worth watching:")
    for k, r in enumerate(m["top"], 1):
        ch = ", ".join(f"{st} {a:.0f}->{b:.0f}" for st, (a, b) in r["changes"].items())
        mo = ", ".join(k2 for k2, _ in r["moments"][:5])
        print(f"{k:>2}. {r['name']} ({r['age']}, {r['job']}) [#{r['id']}]  score {r['score']}")
        print(f"     {r['fate']} after {r['days']:.1f} days; kills {r['kills']}, saved {r['saves']}"
              + (f"; {ch}" if ch else "") + (f"\n     moments: {mo}" if mo else "")
              + (f"\n     crossed paths with: {', '.join(r['met'])}" if r["met"] else ""))
    print(f"\nRead one in full:  python -m zombiesim mine {m['run']} --person <id>")


# ------------------------------------------------------------------ narrative
def in_room(e: dict) -> str:
    """' in the back bedroom' for an event that says which room (interiors on, rooms.py), else ''."""
    r = e.get("room")
    if not r:
        return ""
    last = r.split()[-1]
    bare = last[:1].isdigit() or (len(last) == 1 and last.isupper())     # apartment 1B, ward A, classroom 3
    if bare:
        return f" in {r}"
    return f" on the {r}" if last == "floor" else f" in the {r}"      # on the sales floor


ONE = [(re.compile(r"(?<![\d.,])1 (people|persons)\b"), "1 person"), (re.compile(r"(?<![\d.,])1 others\b"), "1 other"),
       (re.compile(r"(?<![\d.,])1 (days|hours|hens|doses|liters|rounds|shots)\b"), lambda m: "1 " + m.group(1)[:-1])]


def singular(s):
    """'1 people' -> '1 person', '1 others' -> '1 other', '1 days' -> '1 day' (counts filled in by f-strings)."""
    if not s or "1 " not in s:
        return s
    for rx, rep in ONE:
        s = rx.sub(rep, s)
    return s


def _sentence(e: dict, me: int, gz: Gazetteer, names: dict) -> str | None:
    return singular(_sentence_raw(e, me, gz, names))


EVAC_EVENTS = {"escaped", "screened", "returned", "route_incident", "turned_outside", "bitten_outside"}


def evacuation_sentence(e, nm):
    who, road, k = nm(e["a"]), e["exit"], e["k"]
    if k == "escaped":
        return f"{who} crosses the county line via {road}" + (", already infected." if e.get("infected") else ".")
    if k == "screened":
        return f"Screeners find signs of infection on {who} at {road}. The party cannot leave."
    if k == "bitten_outside":
        return f"Beyond {road}, {nm(e['b'])} bites {who} on the journey."
    if k == "turned_outside":
        where = "on the journey" if e["travelling"] else "at an evacuation center"
        return f"{who} turns {where} beyond the county line ({road})."
    if k == "returned":
        return f"{who} returns on foot via {road} after an outbreak outside the county."
    return e["note"]


def _sentence_raw(e: dict, me: int, gz: Gazetteer, names: dict) -> str | None:
    k = e["k"]
    nm = lambda p: names.get(p, f"#{p}")  # noqa: E731
    other = e.get("b")
    bld = gz.building(e.get("bld")) if "bld" in e else None
    if k == "start":
        return f"An ambulance brings {nm(e['a'])} into {bld} with a fever and a bite on their forearm."
    if k == "aware":
        return f"Realizes something is very wrong ({e.get('how')})."
    if k == "decide":
        opts = ", ".join(f"{o}={s}" for o, s in e.get("opts", []))
        cutp = f"; fear took {', '.join(e['cut'])} off the list" if e.get("cut") else ""
        odd = " (an unlikely choice)" if e.get("odd") else ""
        tgt = f" -> {gz.building(e['tgt'])}" if e.get("tgt") is not None else ""
        return f"Decides: {e['pick']}{tgt}{odd}.  [nerve {e.get('ne')}, fear {e.get('fear')}; {opts}{cutp}]"
    if k == "bitten":
        return f"BITTEN{in_room(e)}{(' at ' + bld) if bld else ''}. (Hidden timer: {e.get('timer_min')} minutes.)" if e["a"] == me else None
    if k == "turned":
        if e["a"] != me:
            return None
        return (f"It was more than a scratch: dies{in_room(e)} and gets back up." if e.get("scratch")
                else f"Dies{in_room(e)} and gets back up.")
    if k == "death":
        return f"DIES: {e['cause']}, {gz.place(e['x'], e['y'])}{(' (' + bld + ')') if bld else ''}." if e["a"] == me else None
    if k == "escaped" and e["a"] != me:
        return None
    if k in EVAC_EVENTS:
        return evacuation_sentence(e, nm)
    if k == "drive":
        others = e.get("n", 1) - 1
        company = "alone" if others <= 0 else "with 1 other" if others == 1 else f"with {others} others"
        return f"Drives{(' to ' + gz.building(e['to'])) if e.get('to') is not None else ' for the county line'} {company}."
    if k == "offroad":
        return "Turns off the jammed road and drives across the fields."
    if k == "abandon_car":
        return "Leaves the car and goes on foot."
    if k == "help":
        return f"Gathers {len(e.get('people', []))} people and leads them out of {bld}." if e["a"] == me else f"{nm(e['a'])} leads them out of {bld}."
    if k == "led_out":
        return f"Gets {e['n']} people to safety at {bld}." if e["a"] == me else None
    if k == "lifts":
        return f"Panics and runs for the lifts in {bld}."
    if k == "kill":
        return None
    if k == "scavenged":
        got = ", ".join(f"{v} {kk}" for kk, v in e.items() if kk in ("food", "water", "meds", "ammo", "chronic"))
        if e.get("source") in ("creek", "well"):
            return f"Fills jugs at the {'pond' if e['source'] == 'creek' else 'well'} by {bld}."
        return f"Takes {got} from {bld}."
    if k == "took_in":
        if e.get("child"):
            host = f"{nm(e['a'])}'s people" if e.get("a") is not None else "the grown-ups there"
            return f"Alone at {bld}, {nm(e['b'])} is taken in by {host}."
        return f"{nm(e['a'])} takes in {nm(other)} at {bld}."
    if k == "refused":
        return f"{nm(e['a'])} turns {nm(other)} away from {bld}."
    if k == "gate":
        return f"At the gate of {bld}: {nm(e['leader'])} {'lets ' + nm(e['a']) + ' in' if e['ok'] else 'turns ' + nm(e['a']) + ' away'}."
    if k == "enclave":
        return f"{nm(e['a'])} ends up in charge of {e['size']} people at {bld}" + (f"; gate rule: skill {e['gate']}+." if e.get("gate") else ".")
    if k == "rules":
        return f"{nm(e['a'])} sets the rules: no talking after dark, lamps out" + (", no engines." if e.get("no_engines") else ".")
    if k == "gate_policy":
        return f"{nm(e['a'])} tightens the gate: skill {e['skill']} or more."
    if k == "raid_planned":
        return f"{nm(e['a'])} plans a raid on {bld} (food left: {e.get('food_days')} days a head)."
    if k == "raid_turn_back":
        return f"The raid on {bld} turns back: {RAID_WHY.get(e.get('why'), e.get('why'))}."
    if k == "raid_end":
        return raid_end_text(e, nm, bld)
    if k == "raid":
        took = [f"{e['food']} days of food" if e.get("food") else "", f"{e['hens']} hens" if e.get("hens") else "",
                "the medicine" if e.get("meds") else ""]
        took = [t for t in took if t]
        what = f"they take {_and(took)}" if took else "there's nothing worth taking"
        return f"The raid on {bld}: {what}." + (f" {len(e['killed'])} killed." if e.get("killed") else " Nobody is shot.")
    if k == "walked_out":
        return f"{nm(e['a'])} walks out over the raid."
    if k == "trust":
        if abs(e.get("d", 0)) < 1.0:
            return None
        if e["a"] == me:
            return f"Trust in {nm(other)}: {e['v']} ({'+' if e['d'] > 0 else ''}{e['d']}, {e['why']})."
        if e["why"] in ("led us out", "let me in", "treated me", "took me in", "shut the door on me", "turned away", "took them in", "treated them", "raided", "radio"):
            return None        # the event itself already says it
        return f"{nm(e['a'])}'s trust in them: {e['v']} ({e['why']})."
    if k == "learn":
        how = e.get("via")
        return f"Hears about {gz.building(e['bld'])} ({how}{(' from ' + nm(other)) if other is not None else ''})." if e["a"] == me else None
    if k == "learn_rule":
        return "Works out that the undead follow sound." if e["a"] == me else None
    if k == "understands":
        if e["a"] != me:
            return None
        if e.get("level") == 3:
            return "Learns where to hit them: the head, nothing else stops them."
        if e.get("via") == "saw_turn":
            return "Watches someone die and get up again, and understands what a bite means."
        return "Gets away from one of them, and knows now to keep well clear."
    if k == "went_to_turned":
        if e["a"] == me:
            knew = " knowing what they are," if e.get("knew") else ""
            return f"Sees {nm(other)} among the undead and,{knew} goes to them{(' in ' + bld) if bld else ''}."
        return f"{nm(e['a'])} sees {nm(other)} among the undead, and goes to them." if other != me else None
    if k == "shrugs_off":
        return "Tells themselves it's only a bite, and gets on with it." if e["a"] == me else None
    if k == "fever":
        if e["a"] != me:
            return None
        if e.get("home"):
            return f"The fever comes on. Lies down{in_room(e)} at home; it'll pass."
        return f"The fever comes on. Lies down{in_room(e)}{(' at ' + bld) if bld else ''}."
    if k == "sat_with":
        if e["a"] == me:
            return f"Sits with {nm(other)}{in_room(e)}. The fever is burning them up."
        return f"{nm(e['a'])} sits with them{in_room(e)}." if other == me else None
    if k == "realises_bite":
        return "Understands, now, what the bite means, and what is coming." if e["a"] == me else None
    if k == "recognised_bite":
        if e["a"] == me:
            return f"Sees the fever in {nm(other)}, and knows the bite for what it is."
        return f"{nm(e['a'])} sees the fever and knows what it means." if other == me else None
    if k == "reached_refuge":
        return f"Reaches {bld}, where the broadcast said to go." if e["a"] == me else None
    if k == "refuge_fell":
        name = e.get("name") or bld
        return f"{name[0].upper() + name[1:]} falls with {e.get('n_inside', 0)} people still inside."
    if k == "refuge_toll":
        return f"Of the {e['came']} people tracked at {e['name']}, {e['dead']} died and {e['alive']} survived."
    if k == "isolate":
        if e["a"] != me:
            return None
        return f"Knows what the bite means, and shuts themselves{in_room(e)} away from the others." if e.get("room") \
            else "Knows what the bite means, and asks to be shut away from the others."
    if k == "conceal":
        return "Hides the bite." if e["a"] == me else None
    if k == "confess":
        return f"Tells {nm(other)} about the bite." if e["a"] == me else f"{nm(e['a'])} confesses a bite."
    if k == "locked_away":
        if other == e["a"]:                   # nobody else to do it: they shut themselves in
            return f"{'Locks themselves' if e['a'] == me else nm(e['a']) + ' locks themselves'}{in_room(e) or ' in'}."
        return f"{nm(other)} locks {nm(e['a'])}{in_room(e) or ' in'}."
    if k == "exiled":
        return f"{nm(other)} sends {nm(e['a'])} away."
    if k == "all_clear":
        return f"The state calls the outbreak contained ({e.get('free')} of the undead still loose, {e.get('living'):,} living): the Guard and the relief trucks come in."
    if k == "sweep":
        bits = [f"{e['streets']} of the undead in the open" if e.get("streets") else "",
                f"{e['houses']} shut up in houses" if e.get("houses") else ""]
        return f"Guard patrols put down {' and '.join(b for b in bits if b) or 'none of the undead'}; {e.get('left')} left in the county."
    if k == "stand_down":
        return (f"With the Guard in, {nm(e['a'])}'s people at {bld} take down the barricades and go home ({e.get('n')} of them)."
                if e.get("a") is not None else f"With the Guard in, the people at {bld} take down the barricades and go home.")
    if k == "off_watch":
        return f"{nm(e['a'])} takes {nm(e['b'])} off the watch after they killed {nm(e.get('victim'))}."
    if k == "treated":
        return f"{nm(e['a'])} treats {nm(other)}'s wounds at {bld}."
    if k == "wound_infected":
        part = e.get("part")
        return f"The wound in the {part.replace('_', ' ')} goes bad." if part else "The wound goes bad."
    if k == "lure":
        return "Pulls the cord on a string of cans to draw the undead away."
    if k == "harvest_start":
        return f"Starts the combine at {bld}."
    if k == "harvest_end":
        return "Finishes the harvest."
    if k == "breach":
        return f"The undead break into {e.get('name', bld)} ({e.get('pressure')} pressing)."
    if k == "bunker":
        return "Climbs down into the bunker and closes the hatch."
    if k == "radio_help":
        n = e.get("again") or 1
        if n == 1:
            return "Calls for help on the radio."
        return "Calls for help on the radio again; nobody came the last time." if n == 2 else \
            f"Calls for help on the radio again, the {_nth(n)} time; nobody has come."
    if k == "decoy":
        return f"Drives at the horde with the horn held down and leads it toward {e.get('exit')}."
    if k == "group_formed" and e["a"] == me:
        n = len(e.get("members", []))
        if e["kind"] == "enclave":
            return None       # the enclave event says it better
        what = e.get("what") or e["kind"]
        if what == "split":
            return None                     # the split line itself says who went with them
        if what == "cast out together":
            return f"Is thrown out with {n - 1} other{'s' if n > 2 else ''}, and leads them."
        return f"Leads {'an' if what[0] in 'aeiou' else 'a'} {what} of {n}."
    if k == "new_leader":
        old = nm(e["old"]) if e.get("old") is not None else "the leader"
        why = {"died on the raid": f": {old} died on the raid", "never came back": f": {old} never came back from the raid",
               "stayed away": f": {old} hasn't been home in days", "died": f": {old} is dead",
               "left": f": {old} has gone their own way"}.get(e.get("why"), "")
        if e.get("young") is not None:
            return f"{nm(e['a'])}, {e['young']}, is the oldest left, and the others look to them{why}."
        return f"{nm(e['a'])} takes charge{why}."
    if k == "group_leave" and e["a"] == me:
        return f"Leaves the group ({e.get('why') or 'goes their own way'})."
    if k == "turned_back":
        return "A deputy finds the bite at the roadblock."
    if k == "turned_back_cordon":
        return f"Reaches the county line ({e.get('exit')}) and is turned back by the soldiers."
    if k == "boat":
        return "Takes the boat across the lake."
    if k == "near_miss":
        return None
    if k == "radio_pair":
        return f"Gets a radio link with {nm(other if e['a'] == me else e['a'])}."
    s = new_sentence(e, nm, gz)
    if s and e.get("a") == me and s.startswith(nm(me) + " "):
        s = s[len(nm(me)) + 1:]
        s = s[0].upper() + s[1:]
    return s


ERRAND_WHAT = {"water": "water", "food": "food", "meds": "medicine", "trade": "the food from the trade", "scout": "a look around"}
TRADE_OFFER = {"ammo": "ammunition", "meds": "medicine", "water": "clean water", "work": "their skills"}
ERRAND_END = {"back": "comes back with {what}", "empty": "comes back with nothing", "gave_up": "gives up on the {what}",
              "died": "dies before getting back with the {what}", "left": "leaves the county instead of coming back",
              "bitten": "is bitten on the way for {what} and never finishes it"}


def _sentence_v3(e, k, bld, nm, gz) -> str | None:
    """Fights, clearing parties, special infected, strains and endings."""
    place = gz.place(e["x"], e["y"]) if "x" in e and "y" in e else ""
    at = f" at {bld}" if bld else (f", {place}" if "km" in place else f" in {place}") if place else ""
    if k == "shelves_empty":
        return f"The shelves{at or ' of a shop'} are stripped bare."
    if k == "fight":
        ppl = e.get("people") or []
        sp = e.get("specials") or {}
        among = f", {'a brute' if sp.get('brute') == 1 else str(sp['brute']) + ' brutes'} among them" if sp.get("brute") else ""
        s = f"{_names(nm, ppl)} {'stand' if len(ppl) > 1 else 'stands'} against {e['n']} of the undead{among}{at}: "
        s += f"{e['down']} put down" if e.get("down") else "none of them go down"
        if e.get("broke"):
            s += f"; {_names(nm, e['broke'])} break{'s' if len(e['broke']) == 1 else ''} and run{'s' if len(e['broke']) == 1 else ''}"
        if e.get("dead"):
            s += f"; {_names(nm, e['dead'])} {'is' if len(e['dead']) == 1 else 'are'} killed"
        if e.get("bitten"):
            s += f"; {_names(nm, e['bitten'])} {'is' if len(e['bitten']) == 1 else 'are'} bitten"
        return s + "."
    if k == "clear_planned":
        return (f"{nm(e['a'])} takes {len(e.get('party') or []) - 1} others out to clear the undead near {bld} "
                f"(they count {e.get('seen')}; there are {e.get('n')}).")
    if k == "clear":
        left = f"; {e['left']} still on their feet" if e.get("left") else "; nothing moving"
        food = f", and {e['food']} days of food to carry home" if e.get("food") else ""
        return f"At {bld} the clearing party has put down {e.get('kills', 0)}{left}{food}."
    if k == "clear_end":
        lost = e.get("lost") or []
        tail = f": {e.get('kills', 0)} of the undead down" + (f", {_names(nm, lost)} lost" if lost else ", nobody lost")
        return f"{nm(e['a'])}'s clearing party {CLEAR_END.get(e.get('outcome'), 'ends')}{tail}."
    if k == "special":
        where = f"{at.strip(' ,')[0].upper()}{at.strip(' ,')[1:]}, " if at else ""
        return f"{where}{nm(e['a'])} gets up as {SPECIAL_WORD.get(e.get('kind'), 'something else')}."
    if k == "special_down":
        who = _names(nm, e.get("people") or ([e["a"]] if e.get("a") is not None else []))
        tally = f"; it had killed {e['kills']}" if e.get("kills") else ""
        tally += f" and broken {e['breaches']} doors" if e.get("breaches") else ""
        n = len(e.get("people") or [1])
        return f"{who} {'puts' if n == 1 else 'put'} down the {e.get('kind')} that had been {nm(e['was'])}{at}{tally}."
    if k == "brute_breach":
        return f"The brute that had been {nm(e['was'])} breaks through the door of {bld} ({e.get('n')} of the undead behind it)."
    if k == "howl":
        if e.get("n") != 1:
            return None
        return f"What had been {nm(e['was'])} starts to howl{at}, and the undead come from all around."
    if k == "bite_clean":
        return f"{nm(e['a'])} is bitten{at}. This one doesn't carry it, but nobody knows that yet."
    if k == "strain":
        return e.get("text")
    if k == "outcome":
        return ("The last of the living in the county are gone." if e.get("outcome") == "wiped_out"
                else "The last of the undead in the county is gone.")
    if k == "rotted":
        return None
    return None


def horde_drawn(d: dict | None, nm, gz) -> str:
    """'drawn by gunshots Dale Ruiz fired at the gun shop' from a horde's `drawn` record."""
    if not d:
        return ""
    snd = {"gunshot": "gunshots", "scream": "screams", "dog_bark": "a barking dog", "generator": "a generator",
           "engine_idle": "idling engines", "car_alarm": "a car alarm", "air_horn": "an air horn", "hammering": "hammering",
           "tin_cans": "a string of cans", "combine": "a combine", "house_light": "a lit window", "floodlight": "floodlights",
           "breach": "a door giving way", "siren": "a siren", "talking": "voices", "howl": "a howler's scream"}.get(d.get("sound"), d.get("sound", "noise"))
    who = f" {nm(d['by'])} made" if d.get("by") is not None else ""
    where = f" at {gz.building(d['bld'])}" if d.get("bld") is not None else ""
    return f"drawn by {snd}{who}{where}"


SPECIAL_WORD = {"brute": "a brute: bigger, and stronger than anything that size should be", "howler": "a howler",
                "lurker": "something that waits without a sound", "runner": "a runner"}
CLEAR_END = {"home": "is home", "home_empty": "is home", "wiped_out": "never comes back", "scattered": "scatters on the way back",
             "fell_apart": "falls apart on the road"}


def _names(nm, ppl, most=3) -> str:
    names = [nm(p) for p in ppl]
    if len(names) <= most + 1:
        return " and ".join([", ".join(names[:-1]), names[-1]]) if len(names) > 1 else names[0] if names else "someone"
    return ", ".join(names[:most]) + f" and {len(names) - most} others"


RATIONS = {0.75: "three-quarter rations", 0.5: "half rations"}


def hunger_sentence(e: dict, k: str, bld, nm) -> str | None:
    """Lines for hunger in a group (scarcity.py)."""
    other = e.get("b")
    if k == "rations":
        lvl = e.get("level")
        if lvl == 1.0:
            return f"At {bld}, {nm(e['a'])} ends the rationing ({e.get('food_days')} days of food a head)."
        last = f" {nm(e['a'])} eats last, on half of that." if e.get("eats_last") else ""
        return (f"At {bld}, {nm(e['a'])} puts all {e.get('n')} of them on {RATIONS.get(lvl, f'{lvl:.0%} rations')}: "
                f"{e.get('food_days')} days of food a head.{last}")
    if k == "stole_food":
        if other is not None:
            return f"At {bld}, {nm(e['a'])} takes {e.get('food')} days of food from the stores for {nm(other)}."
        return f"At {bld}, {nm(e['a'])} takes {e.get('food')} days of food from the stores and keeps it."
    if k == "food_missing":
        tail = "" if e.get("right") else f" It was {nm(e['thief'])}." if e.get("thief") is not None else ""
        return f"Food is missing from the stores at {bld}. {nm(e['a'])} blames {nm(other)}.{tail}"
    if k == "cast_out":
        ppl = e.get("people") or [e["a"]]
        if e.get("why") == "mouths":
            return f"There isn't food for everyone: {nm(other)} turns {_names(nm, ppl)} out of {bld}."
        if e.get("why") == "challenge":
            return f"For daring to challenge them, {nm(other)} throws {_names(nm, ppl)} out of {bld}."
        return f"Over the food, {nm(other)} throws {_names(nm, ppl)} out of {bld}."
    if k == "split":
        n = e.get("n", 0)
        food = e.get("food") or 0
        took = f", taking {food:.0f} days of food" if food >= 1 else ""
        fight = " after a fight over the stores" if e.get("fought") else ""
        return f"At {bld}, {nm(e['a'])} breaks with {nm(other)} and leaves with {n - 1} others{took}{fight}."
    return None


STYLE = {"council": "decide things together now, by vote, with {a} first among equals",
         "fear": "do as {a} says now, out of fear: a hard gate, hard rations, and nobody argues",
         "strong": "follow {a} again, and {a} decides"}
COURT = {"shares food": "starts sharing their own food with the people who've lost faith in {b}",
         "looks out for people": "starts looking out for the people {b} doesn't",
         "promises things will be different": "starts telling people things would be different if they were in charge"}
CHALLENGE = {"coup": "{a} challenges {b} for the lead, and wins",
             "killed_leader": "{a} challenges {b} for the lead and kills them",
             "killed_rival": "{a} challenges {b} for the lead, and {b} kills them",
             "split": "{a} challenges {b} for the lead, loses, and walks out with their people",
             "exiled": "{a} challenges {b} for the lead, loses, and is thrown out",
             "backdown": "{a} challenges {b} for the lead, then backs down"}
VOTE = {"raid": "raiding {to}", "clearing": "going out to clear the undead near {to}",
        "cast_out": "throwing {b} out over the food", "turn_out": "turning {b}'s family out, for the food"}


BREAKDOWN = {"scream": "can't take any more and starts screaming, loud enough for the undead outside to hear",
             "walk_off": "can't take any more and walks out alone",
             "shut_down": "stops talking, stops eating, and sits staring at the wall",
             "binge": "breaks into the stores and eats {food} days of food in one night",
             "lash_out": "snaps and goes for {b}"}
BRAWL_WHY = {"an insult": "over something said", "lashed out": "out of nowhere"}


def mood_sentence(e: dict, k: str, bld, nm, gz=None) -> str | None:
    """Strain, talk, fights, couples and breakdowns (mood.py)."""
    at = f" at {bld}" if bld else ""
    other = e.get("b")
    if k == "breakdown":
        txt = BREAKDOWN.get(e.get("how"), "breaks down").format(food=e.get("food"), b=nm(other) if other is not None else "someone")
        return f"{nm(e['a'])} {txt}{at}."
    if k == "brawl":
        if e.get("gun"):
            return f"A fight{at} between {nm(e['a'])} and {nm(other)} ends with a gun: {nm(e['a'])} shoots {nm(other)}."
        seen = f", in front of {e['seen']} others" if (e.get("seen") or 0) > 1 else ""
        return f"{nm(e['a'])} and {nm(other)} come to blows{at} {BRAWL_WHY.get(e.get('why'), '')}{seen}; the shouting carries outside."
    if k == "talked_down":
        return f"{nm(other)} is close to breaking{at}; {nm(e['a'])} sits with them and talks them down."
    if k == "together":
        return f"{nm(e['a'])} and {nm(other)} are together now{at}."
    if k == "with_partner":
        frm = f" leaves {gz.building(e['left'])} and" if gz is not None and e.get("left") is not None \
            and e.get("left") != e.get("bld") else ""
        return f"{nm(e['a'])}{frm} goes to be with {nm(other)}{at}."
    if k == "breakup":
        return f"{nm(e['a'])} and {nm(other)} are finished; there's no trust left between them."
    if k == "grief" and e.get("heard") is not None:
        return heard_sentence(e, bld, nm)
    if k == "grief" and e.get("partner"):
        return f"{nm(e['a'])} loses {nm(other)}, their partner."
    return None


SHOT_OUTCOME = {"dead": "kills them", "down": "brings them down, badly hurt", "maimed": "shatters a limb",
                "hit": "wounds them", "missed": "misses"}


def heard_sentence(e: dict, bld, nm) -> str:
    """Grief that waited for the news (news.py): who told them, or where they found out, and how long ago."""
    who = nm(e["b"]) + (", their partner," if e.get("partner") else "")
    what = "is one of the undead now" if e.get("news") == "turned" else "is dead"
    late = int(e.get("late") or 0)
    days = late / 288.0
    ago = ("" if days < 0.25 else " It happened hours ago." if days < 1 else " It happened yesterday." if days < 2
           else f" It happened {int(days)} days ago.")
    if e["heard"] < 0:
        at = f"At {bld}, " if bld else ""
        they = "they're one of the undead now" if e.get("news") == "turned" else "they're dead"
        return f"{at}{nm(e['a'])} finds out what happened to {who.rstrip(',')}: {they}.{ago}"
    return f"{nm(e['a'])} hears from {nm(e['heard'])} that {who} {what}.{ago}"


def combat_sentence(e: dict, k: str, bld, nm) -> str | None:
    """Wounds, scratches, shooting at range, raids fought off (body.py, watch.py, gunfight.py)."""
    at = f" at {bld}" if bld else ""
    other = e.get("b")
    if k == "turned_from_door":
        return f"{nm(e['a'])} comes up on {bld or 'the house'}, sees {e.get('n')} of the undead around it, and turns back."
    if k == "scratched":
        part = {"head": "face", "torso": "chest"}.get(e.get("part"), e.get("part", "arm"))
        if e.get("wise"):
            return (f"One of the undead claws {nm(e['a'])} across the {part}{at}. Only a scratch, "
                    f"but they know what a scratch can do.")
        return (f"One of the undead claws {nm(e['a'])} across the {part}{at}: a scratch, not a bite. "
                f"They tell themselves that's different.")
    if k == "scratch_clean":
        return f"{e.get('days')} days on, {nm(e['a'])}'s scratch still hasn't turned them. It was only a scratch."
    if k == "necrosis":
        return f"{nm(e['a'])}'s {e.get('part', 'wound')} has gone black."
    if k == "amputation":
        how = "" if e.get("meds") else ", with nothing for the pain"
        return f"{nm(e['a'])} takes off {nm(other)}'s {e.get('part', 'leg')}{at}{how}; the gangrene would have killed them."
    if k == "sniped":
        what = f"the {e['kind']}" if e.get("kind") else "one of the undead"
        frm = f" from {bld}" if bld else ""
        return f"{nm(e['a'])} drops {what} at {e.get('d')} m{frm} with the {e.get('gun', 'rifle')}."
    if k == "warned_off":
        return f"A shot from {bld or 'the gate'} kicks up the dirt in front of {nm(other)}: keep walking. {nm(other)} does."
    if k == "shot_stranger":
        return (f"{nm(e['a'])}, on watch at {bld or 'the gate'}, fires on {nm(other)} walking up from {e.get('d')} m "
                f"and {SHOT_OUTCOME.get(e.get('outcome'), 'misses')}.")
    if k == "mistaken":
        when = " in the dark" if e.get("night") else ""
        return (f"{nm(e['a'])} takes {nm(other)} for one of the undead at {e.get('d')} m{when} and fires; "
                f"{'kills them' if e.get('outcome') == 'dead' else SHOT_OUTCOME.get(e.get('outcome'), 'misses')}.")
    if k == "raid_repelled":
        lost = len(e.get("lost") or [])
        kld = len(e.get("killed") or [])
        cost = f"; {kld} of theirs dead" if kld else ""
        down = f", {lost} of the raiders dead" if lost else ""
        return f"The people{at} fight off {nm(e['a'])}'s raid{down}{cost}."
    if k == "held_off":
        ppl = e.get("people") or []
        who = nm(ppl[0]) if len(ppl) == 1 else f"{nm(ppl[0])} and the others" if ppl else "They"
        return f"{who} shoot {e.get('down')} of the undead coming at them across the open before they can close."
    return None


def rule_sentence(e: dict, k: str, bld, nm, gz) -> str | None:
    """Lines for how a group is run (rule.py)."""
    at = f"At {bld}, " if bld else ""
    a = nm(e["a"]) if e.get("a") is not None else "someone"
    b = nm(e["b"]) if e.get("b") is not None else "the leader"
    if k == "rule":
        if e.get("why") == "hunger":
            return f"{at}the starving council hands power to {a}, who promises to fix it."
        return f"{at}they {STYLE.get(e.get('style'), 'follow {a}').format(a=a)}."
    if k == "courting":
        return f"{at}{a} {COURT.get(e.get('how'), 'starts winning people over').format(b=b)}."
    if k == "challenge":
        return f"{at}{CHALLENGE.get(e.get('outcome'), '{a} challenges {b} for the lead').format(a=a, b=b)}."
    if k == "vote":
        to = gz.building(e.get("to")) if e.get("to") is not None else "the place"
        what = VOTE.get(e.get("what"), e.get("what", "it")).format(to=to, b=b)
        res = "it carries" if e.get("passed") else "it fails"
        if e.get("yes") == e.get("no"):
            res = "the ones the others listen to " + ("carry it" if e.get("passed") else "sink it")
        return f"{at}they vote on {what}: {e.get('yes')} for, {e.get('no')} against; {res}."
    if k == "succession":
        old = nm(e["old"]) if e.get("old") is not None else "the leader"
        gone = f"After {old}'s death" if e.get("why") == "died" else f"With {old} gone"
        return f"{gone}, {a} and {b} both claim the lead; {a} wins, {e.get('backed')} to {e.get('against')}."
    return None


def temperament(r: dict) -> str:
    """A few words for who someone is: the traits that stand out most from the usual."""
    import math as _m
    t = r.get("traits") or {}
    s = r.get("stats") or {}
    cand = []

    def add(v, mean, sd, hi, lo):
        if v is None:
            return
        z = (float(v) - mean) / sd
        if z >= 1.3 and hi:
            cand.append((z, hi))
        elif z <= -1.3 and lo:
            cand.append((-z, lo))
    add(t.get("compassion"), 5.5, 2.0, "kind", "hard-hearted")
    add(t.get("independence"), 4.8, 2.0, "goes their own way", "needs people around")
    add(t.get("violence"), 3.0, 1.8, "quick to violence", None)
    add(t.get("sociability"), 5.0, 2.0, "talkative", "keeps to themself")
    if t.get("trust_rate"):
        add(_m.log(float(t["trust_rate"])), 0.0, 0.35, "quick to trust and quick to turn", "slow to change their mind about people")
    add(s.get("nerve"), 5.0, 1.8, "fearless", "easily frightened")
    add(s.get("leadership"), 4.0, 1.7, "a natural leader", None)
    return ", ".join(w for _, w in sorted(cand, reverse=True)[:3])


SCOUT_WHY = {"family": "to look for {about}", "refuge": "to see whether {to} still holds",
             "supplies": "to find food before it runs short", "look": "to see how many of the undead are out there"}


def scout_sentence(e: dict, k: str, bld, nm, gz) -> str:
    """A scouting trip (scout.py): setting out, and what came of it."""
    to = gz.building(e.get("to")) if e.get("to") is not None else "somewhere"
    to_ = to + "," if "," in to else to             # "whether the Foster farm, 1 km east of Eureka, still holds"
    about = nm(e["about"]) if e.get("about") is not None else "someone"
    why = SCOUT_WHY.get(e.get("why"), "to look around").format(to=to_, about=about)
    if k == "errand":
        lead = f"{nm(e['sent_by'])} sends {nm(e['a'])}" if e.get("sent_by") is not None else f"{nm(e['a'])} slips"
        frm = (f" out of {bld}," if "," in bld else f" out of {bld}") if bld else " out"
        where = f", at {to}" if e.get("why") in ("family", "supplies") else f", as far as {to}" if e.get("why") == "look" else ""
        return f"{lead}{frm} {why}{where}."
    a, o, f = nm(e["a"]), e.get("outcome"), e.get("found")
    if o in ("died", "bitten"):
        return f"{a} never comes back from scouting{' (bitten)' if o == 'bitten' else ''}."
    if o == "gave_up":
        return f"{a} is overdue from scouting; nobody knows where they are."
    if o == "left":
        return f"{a} goes out scouting and leaves the county instead of coming back."
    if e.get("why") == "family":
        txt = {"alive": f"{a} comes back with {about}", "turned": f"{a} comes back alone: {about} is one of the undead now",
               "dead": f"{a} comes back alone: {about} is dead", "gone": f"{a} comes back alone: {about} wasn't there"}.get(f)
    elif e.get("why") == "refuge":
        txt = (f"{a} comes back: nobody at {to_} is alive" if f == "fallen"
               else f"{a} comes back: {to} still holds, {e.get('n', 0)} people inside")
    elif e.get("why") == "supplies":
        txt = f"{a} comes back with {e.get('got')} days of food" if e.get("got") else f"{a} comes back with nothing"
    else:
        n = e.get("n", 0)
        txt = f"{a} comes back: {'none' if n == 0 else n} of the undead around {to}"
    txt = txt or f"{a} comes back"
    if o == "chased":
        c = e.get("chasers", 1)
        txt += f", with {'one' if c == 1 else c} of the undead on their heels"
    return txt + "."


def new_sentence(e: dict, nm, gz) -> str | None:
    """Third-person lines for the events added with hordes, errands and bonds (miner and director)."""
    k = e["k"]
    bld = gz.building(e.get("bld")) if "bld" in e and e.get("bld") is not None else None
    other = e.get("b")
    s = _sentence_v3(e, k, bld, nm, gz)
    if s is not None:
        return s
    s = hunger_sentence(e, k, bld, nm)
    if s is not None:
        return s
    s = rule_sentence(e, k, bld, nm, gz)
    if s is not None:
        return s
    s = mood_sentence(e, k, bld, nm, gz)
    if s is not None:
        return s
    s = combat_sentence(e, k, bld, nm)
    if s is not None:
        return s
    if k == "errand" and e.get("what") == "trade":
        lead = f"{nm(e['sent_by'])} sends {nm(e['a'])}" if e.get("sent_by") is not None else f"{nm(e['a'])} goes"
        off = TRADE_OFFER.get((e.get("offer") or ["work"])[0], "what they have")
        return f"{lead} to {gz.building(e.get('to'))} to trade {off} for food ({e.get('days_left')} days of food left)."
    if k == "trade":
        o = e.get("outcome")
        at = gz.building(e.get("bld"))
        if o == "traded":
            return f"At {at}, {nm(other)} trades: {e.get('food')} days of food for {TRADE_OFFER.get(e.get('offer'), 'what was offered')}."
        if o == "turned_down":
            return f"At {at}, {nm(other)} won't trade with {nm(e['a'])}."
        if o == "robbed":
            return f"At {at}, {nm(other)}'s people take what {nm(e['a'])} brought and send them away with nothing."
        return f"Nobody at {at} to trade with."
    if k in ("errand", "errand_end") and e.get("what") == "scout":
        return scout_sentence(e, k, bld, nm, gz)
    if k == "slipped_past":
        n = e.get("n", 1)
        who = "one of the undead" if n == 1 else f"{n} of the undead"
        when = " in the dark" if e.get("night") else ""
        return f"{nm(e['a'])} slips past {who}{when} without being seen" + (" (scouting)." if e.get("scout") else ".")
    if k == "broke_away":
        n = e.get("n", 1)
        who = "one of the undead" if n == 1 else f"{n} of the undead"
        ppl = [nm(e["a"])] + [nm(q) for q in (e.get("people") or [])]
        names = ppl[0] if len(ppl) == 1 else ", ".join(ppl[:-1]) + " and " + ppl[-1]
        verb = "back" if len(ppl) > 1 else "backs"
        when = " in the dark" if e.get("night") else ""
        walk = "walk" if len(ppl) > 1 else "walks"
        tail = "before it can close" if n == 1 else "before they can close; they follow, too slow to catch up"
        return f"{names} {verb} away from {who}{when} and {walk} off {tail}."
    if k == "errand":
        what = ERRAND_WHAT.get(e["what"], e["what"])
        ppl = e.get("people") or []
        if e.get("sent_by") is not None and ppl == [e["sent_by"]]:
            ppl = []                     # "sends her out for food for him": just "sends her out for food"
        for_ = (f" for {nm(e['patient'])}" if e.get("patient") is not None
                else f" for {' and '.join(nm(p) for p in ppl)}" if 0 < len(ppl) <= 2
                else f" for the {e['n']} at {bld}" if (e.get("n") or 0) > 2 and ppl else "")
        lead = f"{nm(e['sent_by'])} sends {nm(e['a'])}" if e.get("sent_by") is not None else f"{nm(e['a'])} goes"
        return f"{lead} out for {what}{for_} ({e.get('days_left')} days left), to {gz.building(e.get('to'))}."
    if k == "errand_end":
        what = ERRAND_WHAT.get(e["what"], e["what"])
        txt = ERRAND_END.get(e["outcome"], e["outcome"]).format(what=what)
        return f"{nm(e['a'])} {txt}" + (f" ({e['days']} days)." if e.get("days") else ".")
    if k == "owe":
        return f"{nm(e['a'])} owes {nm(other)} ({e.get('why')})."
    if k == "guilt":
        return f"{nm(other)} dies, and {nm(e['a'])} carries it: they {e.get('why')}."
    if k == "grief":
        if e.get("news") == "turned":
            return f"{nm(e['a'])} learns that {nm(other)} is one of the undead now."
        if e.get("news") == "dead":
            return f"{nm(e['a'])} learns that {nm(other)} is dead."
        return f"{nm(e['a'])} loses {nm(other)}."
    if k == "bond":
        return f"{nm(e['a'])} and {nm(other)} have become close ({e.get('why')})."
    if k == "bond_broken":
        return f"{nm(e['a'])} and {nm(other)} fall out ({e.get('why')})."
    if k == "left_behind":
        return f"With the undead closing in, {nm(e['a'])} leaves {_names(nm, [other] + (e.get('also') or []))} behind."
    if k == "waited_for":
        return f"With the undead closing in, {nm(e['a'])} slows down for {_names(nm, [other] + (e.get('also') or []))}."
    if k == "stranded":
        return f"{nm(e['a'])} is outside alone, with nobody leading them."
    if k == "found_child":
        return f"{nm(e['a'])} finds {nm(other)} alone and takes them along."
    if k == "held_door":
        n = len(e.get("people") or [])
        return f"{nm(e['a'])} holds the door at {bld} so {n} others can get out."
    if k == "held_door_end":
        o = e.get("outcome")
        got = e.get("n_out", 0)
        end = {"died": "dies at the door", "bitten": "is bitten holding the door", "lived": "lets go of the door and lives"}.get(o, o)
        return f"{nm(e['a'])} {end}; {got} got out."
    if k == "siphon":
        return f"{nm(e['a'])} siphons {e.get('liters')} liters from a car left {e.get('m')} m back up the road."
    if k == "car_shelter":
        return f"No door will open for {nm(e['a'])}: they spend the night locked in a car left on the road, {e.get('place')}."
    if k == "walk_out":
        how = "drive" if e.get("car") else "walk"
        return f"{nm(e['a'])} sets out to {how} out of the county ({e.get('exit')})" + (f" with {e['n']} others." if e.get("n") else ".")
    if k == "radio_silent":
        return f"{nm(e['a'])} calls {nm(other)} at eight o'clock, and nobody answers."
    if k == "radio_dead":
        return f"{nm(e['a'])}'s radio batteries die."
    if k == "broadcast_lost":
        return f"No power and no generator: the broadcast from {bld} goes off the air."
    if k == "dog_warning":
        return f"The dog at {bld} {'growls at the door' if e.get('quiet') else 'starts barking'}: the undead are close."
    if k == "news" and e.get("what") == "line_open":
        return f"Word gets around ({e.get('n')} people hear it): the soldiers on the county line are gone."
    if k.startswith("horde_"):
        h = f"horde {e.get('h')}"
        why = horde_drawn(e.get("drawn"), nm, gz)
        why = f", {why}" if why else ""
        if k == "horde_formed":
            return f"A horde of {e['n']} gathers at {e['place']}{why}."
        if k == "horde_split":
            return f"{e['n']} of the undead break off from horde {e['frm']} at {e['place']}{why}."
        if k == "horde_merged":
            return f"Horde {e['h']} ({e['n']}) joins horde {e['into']} near {e['place']}."
        if k == "horde_grew":
            return f"Horde {e['h']} is {e['n']} strong now, near {e['place']}."
        if k == "horde_moved":
            h_ = e.get("hours") or 0
            dur = f"over {h_ / 24:.0f} days" if h_ >= 48 else f"in {h_} hours"
            if e["frm"] == e["to"]:
                return f"Horde {e['h']} ({e['n']}) shifts {e['km']} km through {e['to']} {dur}{why}."
            return f"Horde {e['h']} ({e['n']}) moves {e['km']} km from {e['frm']} to {e['to']} {dur}{why}."
        if k == "horde_siege":
            return f"{e['n']} of {h} press on {e.get('name') or bld}, with {e['inside']} people inside{why}."
        if k == "horde_dispersed":
            return f"Horde {e['h']} thins out near {e['place']} after {e.get('days')} days (it was {e.get('peak')} strong)."
    return None


def collapse_doors(items: list, pid: int, names: dict, gz) -> list:
    """Fold runs of 'X takes in / turns away Y' by the same host into one line.

    items: dicts with t, k, text and the raw event e (for a, b, bld). Returns a new list."""
    out, run = [], []

    def flush():
        if not run:
            return
        if len(run) < 3:
            out.extend(run)
        else:
            e0 = run[0]["e"]
            took = [names.get(r["e"].get("b"), "?") for r in run if r["k"] == "took_in"]
            away = [names.get(r["e"].get("b"), "?") for r in run if r["k"] == "refused"]
            host = names.get(e0.get("a"), "?")
            parts = []
            if took:
                parts.append(f"takes in {len(took)} ({', '.join(dict.fromkeys(took))})")
            if away:
                parts.append(f"turns {len(set(away))} away ({', '.join(list(dict.fromkeys(away))[:8])}{'...' if len(set(away)) > 8 else ''})")
            text = f"People keep coming to {gz.building(e0.get('bld'))}: {host} {' and '.join(parts)}, until {gz.clock(run[-1]['t']).strip()}."
            out.append({**run[0], "k": "doors", "text": text})
        run.clear()

    for it in items:
        e = it["e"]
        door = it["k"] in ("took_in", "refused") and e.get("a") == pid
        if door and run and it["t"] - run[-1]["t"] > 72:
            flush()
        if door:
            run.append(it)
        else:
            flush()
            out.append(it)
    flush()
    return out


def _repeat_key(e: dict):
    """What makes a line a repeat of an earlier one (fold_repeats), and how to fold it:
    'count' (say how many more), 'people' (and how many people in all), 'drop' (say nothing)."""
    k = e["k"]
    what = e.get("what")
    if k == "errand" and what in ("water", "food"):
        return ("errand", e.get("bld"), what), "count"
    if k == "errand_end" and what in ("water", "food") and e.get("outcome") in ("back", None):
        return ("errand_end", e.get("a"), what), "count"
    if k == "errand_end" and e.get("outcome") == "overdue":
        return ("overdue", e.get("a")), "drop"
    if k == "treated":
        return ("treated", e.get("a"), e.get("bld")), "people"
    if k == "owe" and e.get("why") == "treated my wound":
        return ("owe_treated", e.get("b")), "drop"
    if k == "trust":
        return ("trust", e.get("a"), e.get("b"), e.get("why")), "count"
    if k == "left_behind":
        return ("left_behind", e.get("a"), e.get("b")), "drop"
    if k == "car_shelter":
        return ("car_shelter", e.get("v")), "drop"
    return None, None


REPEAT_GAP = {"count": 3 * 288, "people": 5 * 288, "drop": 5 * 288}


def fold_repeats(items: list, clock=None) -> list:
    """The same chore, the same treatment, the same grudge, over and over: the first line, with how
    many more like it and until when; the rest dropped. Items are {t, k, text, e} in time order."""
    out, first = [], {}
    for it in items:
        key, how = _repeat_key(it["e"])
        if key is None:
            out.append(it)
            continue
        j = first.get(key)
        if j is not None and it["t"] - out[j]["_last"] <= REPEAT_GAP[how]:
            o = out[j]
            o["_last"] = it["t"]
            o["_more"] += 1
            o["_who"].add(it["e"].get("b"))
            continue
        first[key] = len(out)
        out.append({**it, "_last": it["t"], "_more": 0, "_how": how, "_who": {it["e"].get("b")}})
    for o in out:
        n = o.pop("_more", 0)
        last, how, who = o.pop("_last", None), o.pop("_how", None), o.pop("_who", None)
        if not n or how == "drop":
            continue
        until = "through " + (" ".join(clock(last).split()[:2]) if clock else f"day {int(last // 288)}")
        if how == "people" and len(who) > 1:
            o["text"] = o["text"].rstrip(".") + f", the first of {n + 1} treatments for {len(who)} people {until}."
            continue
        txt = o["text"].rstrip(".")
        if txt.endswith(")"):                     # "(0.1 days)": one set of brackets, not two
            o["text"] = txt[:-1] + f"; and {n} more like it, {until})."
        else:
            o["text"] = txt + f" (and {n} more like it, {until})."
    return out


def collapse_dither(items: list, gz) -> list:
    """Fold a quick back-and-forth between the same few choices (run, go back, run again) into one line."""
    out, run = [], []

    def flush():
        if len(run) < 4:
            out.extend(run)
        else:
            picks = list(dict.fromkeys(r["e"]["pick"] for r in run))
            out.append({**run[0], "k": "dither",
                        "text": f"Goes back and forth ({' / '.join(p.replace('_', ' ') for p in picks)}), "
                                f"{len(run)} times, until {gz.clock(run[-1]['t']).strip()}."})
        run.clear()

    for it in items:
        if it["k"] == "decide":
            picks = {r["e"]["pick"] for r in run} | {it["e"]["pick"]}
            if run and (it["t"] - run[-1]["t"] > 12 or len(picks) > 3):
                flush()
            run.append(it)
        else:
            flush()
            out.append(it)
    flush()
    return out


def print_life(run_dir: Path, pid: int) -> None:
    run_dir = Path(run_dir)
    gz = Gazetteer(run_dir)
    names = {}
    me = None
    with gzip.open(run_dir / "people.jsonl.gz", "rt", encoding="utf-8") as f:
        for line in f:
            r = json.loads(line)
            names[r["id"]] = r["name"]
            if r["id"] == pid:
                me = r
    lives = _load_lives(run_dir)
    if me is None:
        print("no such person")
        return
    print(f"\n{me['name']}, {me['age']}, {me['job']}  [#{pid}]")
    print("  start: " + ", ".join(f"{k} {v:.0f}" for k, v in me["stats"].items()))
    print("  traits: " + ", ".join(f"{k} {v:.1f}" for k, v in me["traits"].items()))
    if temperament(me):
        print(f"  temperament: {temperament(me)}")
    print(f"  home: {gz.building(me['home'])}" + (f"; works at {gz.building(me['work'])}" if me["work"] >= 0 else ""))
    last_pick = None
    kills_day = defaultdict(int)
    items = []
    for e in _events(run_dir):
        if pid not in _who(e):
            continue
        if e["k"] == "kill" and e.get("a") == pid:
            kills_day[int(e["t"] // 288)] += e.get("n", 1)
            continue
        if e["k"] == "decide":
            if e["pick"] == last_pick and not e.get("cut") and not e.get("odd"):
                continue
            last_pick = e["pick"]
        s = _sentence(e, pid, gz, names)
        if s:
            items.append({"t": e["t"], "k": e["k"], "text": s, "e": e})
    for it in fold_repeats(collapse_dither(collapse_doors(items, pid, names, gz), gz), gz.clock):
        print(f"  {gz.clock(it['t'])}  {it['text']}")
    if kills_day:
        print("  kills by day: " + ", ".join(f"day {d}: {n}" for d, n in sorted(kills_day.items())))
    r = lives.get(pid)
    if r:
        ch = ", ".join(f"{k} {r['stats0'][k]:.0f}->{r['stats1'][k]:.0f}" for k in r["stats0"] if abs(r["stats1"][k] - r["stats0"][k]) >= 0.8)
        fate = r.get("outside_fate") or ("alive" if r["alive"] else "escaped" if r["escaped"] else r["death"])
        print(f"  END: {fate} after {r['days']} days; {r['kills']} kills, {r['saves']} saved, walked {r['dist_km']} km" + (f"; {ch}" if ch else ""))
