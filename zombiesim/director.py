"""The director: a cast, what tied them together, and their story in chapters.

The miner scores lives one at a time and tells each as a list of moments. The
director reads the whole log as a web of causes and picks a handful of people
whose stories are knotted together, then tells that knot in chapters:

    python -m zombiesim direct RUN_DIR [--person ID] [--cast 8] [--stories 1] [--out DIR]

1. Read. One pass over the log keeps the story events (not decisions, trust
   or kills) and indexes them by person, horde, errand and raid.
2. Cast. The protagonist is the miner's top life (or --person). The cast
   grows one person at a time: whoever is most tied to the people already in
   it, by family, shared moments, debts, bonds, guilt, being left behind, the
   noise that drew the horde that killed one of them, the corpse that bit them.
3. Links. Each event the cast lived through gets its causes: a bite from the
   horde a neighbor's gunshots drew, a death of thirst while waiting on an
   errand that never came back, a death a day after being turned away.
4. Chapters. Turning points (a death, a bite, a breach, being left behind, a
   raid, getting out) close a chapter; each chapter opens with the decision
   that led into it and the reasons behind it.

Output: story_<id>.md (to read) and story_<id>.json (cast, chapters, beats and
links, for a viewer or a writer).
"""
from __future__ import annotations

import gzip
import json
import re
from collections import defaultdict
from pathlib import Path

from .miner import (EVAC_EVENTS, census_text, evacuation_sentence, fold_repeats, singular, in_room, MOMENT_WEIGHTS, temperament, Gazetteer, _events, _load_lives, _sentence, _who, horde_drawn, mine_run,
                    new_sentence)

# read once, then only for the cast
PASS2 = {"decide", "trust", "aware", "learn", "scavenged", "drive"}
NEVER = {"kill", "near_miss", "group_join", "radio_pair", "learn_rule", "combat"}

TURNING = {"turned": 10, "turned_outside": 12, "returned": 9, "bitten_outside": 8, "route_incident": 8,
           "screened": 5, "death": 10, "bitten": 8, "breach": 7, "left_behind": 7, "held_door": 9, "escaped": 7,
           "enclave": 5, "raid": 6, "raid_end": 4, "horde_siege": 6, "exiled": 6, "locked_away": 6,
           "found_child": 5, "led_out": 5, "help": 5, "grief": 4, "bond": 3, "guilt": 4, "errand_end": 4,
           "turned_back_cordon": 3, "confess": 4, "refused": 2, "gate": 2, "held_door_end": 8, "walk_out": 5,
           "trade": 3, "radio_silent": 4, "car_shelter": 2, "fight": 4, "clear_end": 5, "special_down": 8,
           "brute_breach": 6, "bite_clean": 5, "split": 6, "cast_out": 6, "food_missing": 4, "stole_food": 3,
           "rations": 3, "challenge": 7, "succession": 5, "rule": 4, "courting": 3, "vote": 2,
           "breakdown": 4, "brawl": 4, "talked_down": 3, "together": 4, "breakup": 3,
           "scratched": 4, "scratch_clean": 3, "amputation": 6, "shot_stranger": 6, "mistaken": 8, "raid_repelled": 6,
           "warned_off": 2, "sniped": 1, "went_to_turned": 9,
           "shrugs_off": 4, "fever": 3, "sat_with": 6, "realises_bite": 5, "recognised_bite": 6,
           "reached_refuge": 3, "refuge_fell": 9}
TIE = {"bond": 8, "left_behind": 9, "waited_for": 6, "guilt": 8, "found_child": 8, "held_door": 9, "owe": 3,
       "took_in": 4, "refused": 4, "gate": 2, "treated": 3, "led_out": 4, "help": 4, "locked_away": 6,
       "confess": 5, "exiled": 6, "raid": 1.5, "raid_end": 1, "errand": 2, "errand_end": 3, "grief": 8,
       "held_door_end": 8, "trade": 3, "radio_silent": 6, "fight": 5, "clear_end": 4, "special_down": 7,
       "split": 5, "cast_out": 6, "food_missing": 5, "stole_food": 3, "challenge": 7, "succession": 5,
       "courting": 3, "vote": 2, "brawl": 6, "talked_down": 6, "together": 9, "breakup": 7,
       "amputation": 8, "shot_stranger": 6, "mistaken": 9, "raid_repelled": 4, "warned_off": 3, "went_to_turned": 9,
       "sat_with": 8, "recognised_bite": 7}
MINOR = {"scavenged", "took_in", "refused", "gate", "owe", "new_leader", "group_leave", "abandon_car", "treated",
         "trust", "learn", "drive", "aware", "group_formed", "radio_help", "waited_for", "stranded"}
DAY = 288
# the miner tells these from the person's own point of view, without a subject
ELIDED = {"aware", "drive", "offroad", "abandon_car", "led_out", "lifts", "scavenged", "learn", "learn_rule", "isolate",
          "conceal", "wound_infected", "lure", "harvest_start", "harvest_end", "bunker", "radio_help", "decoy",
          "group_formed", "group_leave", "turned_back", "turned_back_cordon", "boat", "help", "confess"}
# kept only when everyone named in them is in the cast
CAST_ONLY = {"owe", "waited_for", "trust", "new_leader"}
# when the cast are only bystanders in these (named in a list, not the one acting), leave them out
BYSTANDER_SKIP = {"gate", "owe", "waited_for", "left_behind", "errand_end", "scavenged", "took_in", "refused",
                  "trade", "new_leader", "group_leave", "treated"}
PAIR_GAP = 7 * 288                      # "slows down for" the same person: once a week at most
FILLER = {"abandon_car"}                # true, but it moves nothing on
# routine that repeats every day or two: once per person per this many ticks
ROUTINE_GAP = {"treated": 4 * 288, "errand": 6 * 288, "raid_planned": 4 * 288}
# runs of routine this long in a row are told as one line
ROUTINE = {"errand", "errand_end", "trade", "gate", "treated", "took_in", "refused", "scavenged", "owe", "bond"}
ROUTINE_RUN = 4
ORDINAL = {3: "third", 4: "fourth", 5: "fifth", 6: "sixth", 7: "seventh", 8: "eighth", 9: "ninth"}


def _scout_news(e: dict) -> bool:
    """A scouting trip that came back with something worth telling: a relative found (or what became of
    them), a refuge found fallen, or the undead on their heels (scout.py)."""
    return e.get("what") == "scout" and (e.get("outcome") == "chased" or e.get("found") in ("alive", "turned", "dead", "fallen"))


def _name_table(run_dir: Path):
    names, people = {}, {}
    with gzip.open(run_dir / "people.jsonl.gz", "rt", encoding="utf-8") as f:
        for line in f:
            r = json.loads(line)
            names[r["id"]] = r["name"]
            people[r["id"]] = r
    return names, people


WHY_FIELDS = ("close", "near", "far", "pressure", "dead_inside", "food_days", "water_days", "hunger", "thirst",
              "injury", "family", "group", "people_here", "night", "knows_sound", "bitten", "car")


def why_words(w) -> list:
    """The inputs to a decision, in words (the same reading as the viewer's whyLines)."""
    if not w or len(w) < 17:
        return []
    d = dict(zip(WHY_FIELDS, w))
    out = []
    if d["close"]:
        out.append(f"{d['close']} of the undead right there")
    if d["dead_inside"] and not d["close"]:
        out.append(f"{d['dead_inside']} of the undead inside the building")
    if d["pressure"]:
        out.append(f"{d['pressure']} of the undead pushing on the walls")
    if d["near"]:
        out.append(f"{d['near']} within a few hundred meters")
    elif d["far"]:
        out.append(f"{d['far']} within a kilometer")
    if not (d["close"] or d["near"] or d["far"] or d["pressure"] or d["dead_inside"]):
        out.append("none of the undead nearby")
    fd, wd = d["food_days"], d["water_days"]
    if wd >= 99:
        out.append("water on tap or from a well" + ("" if fd >= 0.5 else ", but no food"))
    elif fd < 0.5 and wd < 0.5:
        out.append("no food or water")
    else:
        out.append(f"{'no food' if fd < 0.5 else f'food for {fd} days'}, {'no water' if wd < 0.5 else f'water for {wd} days'}")
    if d["thirst"] >= 0.5:
        out.append("thirsty")
    if d["hunger"] >= 1:
        out.append("hungry")
    if d["injury"] >= 2:
        out.append("hurt")
    if d["family"] == 2:
        out.append("a child of theirs somewhere else")
    elif d["family"] == 1:
        out.append("family somewhere else")
    out.append(["on their own", "following someone", "leading a group", "in an enclave", "running an enclave"][int(d["group"])]
               if 0 <= int(d["group"]) <= 4 else "")
    if d["night"]:
        out.append("at night")
    if d["bitten"]:
        out.append("knowing they're bitten")
    return [x for x in out if x]


class Director:
    def __init__(self, run_dir, cast_size: int = 8):
        self.run = Path(run_dir)
        self.cast_size = cast_size
        self.gz = Gazetteer(self.run)
        self.names, self.people = _name_table(self.run)
        self.lives = _load_lives(self.run)
        self.summary = json.loads((self.run / "summary.json").read_text(encoding="utf-8"))
        self._read()

    # ------------------------------------------------------------ 1. read
    def _read(self) -> None:
        self.ev = []
        self.by_p = defaultdict(list)
        self.horde = defaultdict(list)
        self.noise_by = defaultdict(list)       # person -> events whose horde or breach their noise drew
        self.errand = {}                        # errand id -> [open idx, end idx]
        self.raid = defaultdict(list)           # group id -> raid event idx
        self.turned = {}
        self.death = {}
        for e in _events(self.run):
            k = e["k"]
            if k in PASS2 or k in NEVER:
                continue
            i = len(self.ev)
            self.ev.append(e)
            for p in set(_who(e)):
                self.by_p[p].append(i)
            if k.startswith("horde_") or (k in ("breach", "bitten", "death") and e.get("h") is not None):
                self.horde[e.get("h")].append(i)
            d = e.get("drawn")
            if isinstance(d, dict) and d.get("by") is not None:
                self.noise_by[d["by"]].append(i)
            if k in ("errand", "errand_end"):
                self.errand.setdefault(e["id"], [None, None])[0 if k == "errand" else 1] = i
            if k.startswith("raid") and e.get("g") is not None:
                self.raid[e["g"]].append(i)
            if k == "turned":
                self.turned[e["a"]] = i
            if k == "death":
                self.death[e["a"]] = i

    def nm(self, p) -> str:
        return self.names.get(p, f"#{p}")

    # ------------------------------------------------------------ 2. cast
    def ties(self, c: int) -> dict:
        """Everyone tied to c: person -> (strength, the strongest reason)."""
        out = defaultdict(lambda: [0.0, 0.0, ""])

        def add(q, w, why):
            if q is None or q == c or q < 0:
                return
            t = out[q]
            t[0] += w
            if w > t[1]:
                t[1], t[2] = w, why
        hh = self.people.get(c, {}).get("hh")
        for q in self._household(hh):
            add(q, 6.0, f"family of {self.nm(c)}")
        for i in self.by_p.get(c, ()):
            e = self.ev[i]
            k = e["k"]
            w = TIE.get(k, 0.3 if k in MINOR else 1.0)
            for q in set(_who(e)):
                add(q, w, self._tie_text(e, c, q))
            # the corpse that bit them
            if k == "bitten" and e.get("a") == c and e.get("zp") is not None:
                add(e["zp"], 6.0, f"what {self.nm(e['zp'])} became bit {self.nm(c)}")
            # whoever drew the horde that got them
            if k in ("bitten", "death", "breach") and (c in _who(e)):
                d = e.get("drawn") or self._horde_why(e.get("h"), e["t"])
                if isinstance(d, dict) and d.get("by") is not None:
                    add(d["by"], 6.0, f"their noise drew the undead to {self.nm(c)}")
        return {q: (t[0], t[2]) for q, t in out.items()}

    def _household(self, hh):
        if hh is None:
            return []
        if not hasattr(self, "_hh"):
            self._hh = defaultdict(list)
            for p, r in self.people.items():
                self._hh[r.get("hh")].append(p)
        return self._hh.get(hh, [])

    def _tie_text(self, e, c, q) -> str:
        k = e["k"]
        a, b = e.get("a"), e.get("b")
        n = self.nm
        if k == "left_behind":
            return f"{n(a)} left {n(b)} behind"
        if k == "waited_for":
            return f"{n(a)} waited for {n(b)}"
        if k == "took_in":
            return f"{n(a)} took {n(b)} in"
        if k == "refused":
            return f"{n(a)} turned {n(b)} away"
        if k == "bond":
            return f"close to {n(c)}"
        if k == "guilt":
            return f"{n(a)} carries {n(b)}'s death"
        if k == "owe":
            return f"{n(a)} owes {n(b)}"
        if k == "found_child":
            return f"{n(a)} found {n(b)}"
        if k == "held_door":
            return f"held the door for {n(c)}" if q == a else f"{n(a)} held the door for them"
        if k in ("errand", "errand_end"):
            return f"waited on {n(a)}'s errand"
        if k in ("locked_away", "exiled", "confess"):
            return f"{k.replace('_', ' ')}: {n(a)}"
        return f"was there with {n(c)}"

    def cast(self, lead: int, exclude=()) -> list:
        cast = [lead]
        why = {lead: "the lead"}
        score = defaultdict(float)
        reason = {}

        def absorb(c):
            for q, (w, r) in self.ties(c).items():
                if q in exclude or q in cast:
                    continue
                score[q] += w
                if q not in reason or w > reason[q][0]:
                    reason[q] = (w, r)
        absorb(lead)
        while len(cast) < self.cast_size and score:
            fam = defaultdict(int)
            for c in cast:
                fam[self.people.get(c, {}).get("hh")] += 1

            def val(q):
                s = score[q]
                if fam[self.people.get(q, {}).get("hh")] >= 3:
                    s *= 0.4                     # a story of several families, not one
                if len(self.by_p.get(q, ())) < 3:
                    s *= 0.5
                return s
            q = max(score, key=val)
            if val(q) < 2.0:
                break
            cast.append(q)
            why[q] = reason.get(q, (0, ""))[1]
            del score[q]
            absorb(q)
        self.why_cast = why
        return cast

    # ------------------------------------------------------------ 3. links
    def _horde_why(self, h, t, with_idx: bool = False):
        """The most recent thing that drew horde h before tick t (and the event that says so)."""
        best, bi = None, None
        for i in self.horde.get(h, ()) if h is not None else ():
            e = self.ev[i]
            if e["t"] > t:
                break
            if isinstance(e.get("drawn"), dict):
                best, bi = e["drawn"], i
        return (best, bi) if with_idx else best

    def links(self, beats: list, cast: set) -> dict:
        """beat idx -> [(cause idx or None, why text)]"""
        out = defaultdict(list)
        n = self.nm
        last_refused = {}
        last_left = {}
        errand_fail = {}
        last_exit, last_turn = {}, {}
        for i in beats:
            e = self.ev[i]
            k = e["k"]
            a = e.get("a")
            if k == "escaped":
                last_exit[a] = i
            elif k == "turned_outside":
                last_turn[a] = i
                if a in last_exit:
                    out[i].append((last_exit[a], f"{n(a)} crossed the line earlier"))
            elif k == "route_incident" and a in last_turn:
                out[i].append((last_turn[a], f"after {n(a)} turned"))
            if k in ("refused",):
                last_refused[e.get("b")] = i
            if k == "gate" and not e.get("ok"):
                last_refused[a] = i
            if k == "left_behind":
                for q in [e.get("b")] + list(e.get("also") or []):
                    last_left[q] = i
            if k == "errand_end" and e.get("outcome") in ("died", "gave_up", "left"):
                op = self.errand.get(e["id"], [None])[0]
                if op is not None:
                    for q in self.ev[op].get("people") or []:
                        errand_fail[q] = (i, e)
            if k == "errand_end":
                op = self.errand.get(e["id"], [None])[0]
                if op is not None:
                    out[i].append((op, f"the errand {n(a)} set out on"))
            if k in ("bitten", "death", "breach"):
                d, j = e.get("drawn"), None
                if not d:
                    d, j = self._horde_why(e.get("h"), e["t"], with_idx=True)
                if d:
                    out[i].append((j, (f"horde {e['h']}, " if e.get("h") is not None else "the undead ") + horde_drawn(d, n, self.gz)))
            if k == "bitten" and e.get("zp") is not None:
                out[i].append((self.turned.get(e["zp"]), f"bitten by what had been {n(e['zp'])}"))
            if k == "turned" and a is not None:
                pass
            if k == "death" and a is not None:
                if a in last_left and e["t"] - self.ev[last_left[a]]["t"] < DAY:
                    j = last_left[a]
                    out[i].append((j, f"{n(self.ev[j]['a'])} had left them behind"))
                if a in last_refused and e["t"] - self.ev[last_refused[a]]["t"] < DAY:
                    j = last_refused[a]
                    who = self.ev[j].get("a") if self.ev[j]["k"] == "refused" else self.ev[j].get("leader")
                    out[i].append((j, f"{n(who)} had turned them away"))
                if e.get("cause") in ("dehydration", "starved") and a in errand_fail:
                    j, ee = errand_fail[a]
                    if e["t"] > ee["t"]:
                        out[i].append((j, f"waiting on {n(ee['a'])}, who never came back with the {ee['what']}"))
            if k == "raid_end" and e.get("g") is not None:
                first = self.raid.get(e["g"], [])
                if first and first[0] != i:
                    out[i].append((first[0], "the raid planned earlier"))
            if k == "guilt":
                d = self.death.get(e.get("b"))
                if d is not None:
                    out[i].append((d, f"{n(e.get('b'))}'s death"))
        return out

    # ------------------------------------------------------------ 4. chapters
    def beats(self, cast: list) -> list:
        cs = set(cast)
        idx = set()
        per_day = defaultdict(int)
        pair_last = {}
        errand_for = {}
        self.among = {}
        for c in cast:
            for i in self.by_p.get(c, ()):
                e = self.ev[i]
                k = e["k"]
                if k in FILLER:
                    continue
                if k in CAST_ONLY and not all(p in cs for p in _who(e)):
                    continue
                if k in ROUTINE_GAP:
                    key = (k, e.get("b") if k == "treated" else e.get("a") if k == "raid_planned" else c)
                    if e["t"] - pair_last.get(key, -10 ** 9) < ROUTINE_GAP[k]:
                        continue
                    pair_last[key] = e["t"]
                if e.get("a") not in cs and e.get("b") not in cs and e.get("sent_by") not in cs:
                    # the cast are only in a list: things done for them or near them
                    if k in BYSTANDER_SKIP:
                        continue
                    if k == "errand":
                        # runs made for them: one now and then is enough to say how they eat
                        if e["t"] - errand_for.get("any", -10 ** 9) < 6 * DAY:
                            continue
                        errand_for["any"] = e["t"]
                        self.among[i] = c
                if k in ("waited_for", "left_behind"):
                    key = (k, e.get("a"), tuple(_who(e)))
                    if e["t"] - pair_last.get(key, -10 ** 9) < PAIR_GAP:
                        continue
                    pair_last[key] = e["t"]
                if k == "death" and e.get("cause") == "turned":
                    continue                     # "dies and gets back up" says it
                if k == "group_formed" and e.get("kind") == "family":
                    continue
                if k == "bond" and not (e.get("a") in cs and e.get("b") in cs):
                    # a door held together can bond hundreds of pairs at once: a couple a day with outsiders
                    key = (c, k, e["t"] // DAY)
                    per_day[key] += 1
                    if per_day[key] > 2:
                        continue
                if k in MINOR:
                    key = (c, k, e["t"] // DAY)
                    per_day[key] += 1
                    if per_day[key] > 2:
                        continue
                idx.add(i)
        # the hordes that came for them: where they formed and how they moved
        hs = {self.ev[i].get("h") for i in idx if self.ev[i].get("h") is not None}
        for h in hs:
            for i in self.horde.get(h, ()):
                if self.ev[i]["k"] in ("horde_formed", "horde_split", "horde_moved", "horde_merged", "horde_grew"):
                    idx.add(i)
        self._cs = cs
        return sorted(idx, key=lambda i: (self.ev[i]["t"], i))

    def turning(self, i: int) -> float:
        e = self.ev[i]
        k = e["k"]
        w = TURNING.get(k, 0)
        if not w:
            return 0
        if k == "errand_end" and e.get("outcome") == "back" and not _scout_news(e):
            return 0
        if k == "gate" and e.get("ok"):
            return 0
        a = e.get("a")
        if k in ("death", "bitten", "escaped") and a not in self._cs:
            return 0
        return w

    def chapters(self, beats: list, max_ch: int = 9) -> list:
        tp = [i for i in beats if self.turning(i) >= 4]
        # at most one turning point per half day, keeping the strongest
        keep = []
        # Reward the lead and spread the chapters over the whole story. Multiple
        # breaches and chores should not drown out a change of leadership or a loss.
        while tp and len(keep) < max_ch - 1:
            def priority(i):
                e = self.ev[i]
                repeats = sum(self.ev[j]["k"] == e["k"] for j in keep)
                gap = min((abs(e["t"] - self.ev[j]["t"]) for j in keep), default=10 * DAY)
                personal = self.lead in (e.get("a"), e.get("b"))
                return self.turning(i) + 3 * personal + min(3, gap / (3 * DAY)) - repeats * 3
            pick = max(tp, key=priority)
            keep.append(pick)
            tp = [i for i in tp if abs(self.ev[i]["t"] - self.ev[pick]["t"]) >= DAY // 2
                  and not (self.ev[pick]["k"] == self.ev[i]["k"] == "breach")]
        keep.sort(key=lambda i: self.ev[i]["t"])
        out, cur = [], []
        for i in beats:
            cur.append(i)
            if keep and i == keep[0]:
                out.append({"turn": i, "beats": cur})
                cur = []
                keep.pop(0)
        if cur:
            out.append({"turn": None, "beats": cur})
        return out

    def title(self, i) -> str:
        if i is None:
            return "What was left"
        e = self.ev[i]
        k = e["k"]
        n = self.nm
        bld = self.gz.building(e.get("bld")) if e.get("bld") is not None else ""
        a, b = e.get("a"), e.get("b")
        if k == "raid_end":
            o = e.get("outcome")
            return {"called_off": "The raid is called off", "home": "Home from the raid", "home_empty": "Home with nothing",
                    "wiped_out": "The raid party is wiped out"}.get(o, "The raid falls apart")
        if k == "errand_end" and e.get("what") == "scout":
            o, f = e.get("outcome"), e.get("found")
            if o in ("died", "bitten", "gave_up"):
                return f"{n(a)} doesn't come back"
            if o == "chased":
                return f"{n(a)} is chased home"
            return {"alive": f"{n(a)} brings {n(e.get('about'))} home", "turned": f"What became of {n(e.get('about'))}",
                    "dead": f"What became of {n(e.get('about'))}", "fallen": "The refuge is gone"}.get(f, f"{n(a)} comes back")
        if k == "errand_end":
            o = e.get("outcome")
            what = e.get("what", "")
            return {"died": f"{n(a)} doesn't come back", "bitten": f"{n(a)} is bitten on the way",
                    "gave_up": f"{n(a)} gives up on the {what}", "left": f"{n(a)} keeps going"}.get(o, f"{n(a)} comes back")
        return {
            "turned": f"{n(a)} turns", "turned_outside": f"{n(a)} turns beyond the county line",
            "bitten_outside": f"{n(a)} is bitten on the road", "returned": f"{n(a)} comes back",
            "route_incident": f"The road closes beyond {e.get('exit')}", "screened": f"{n(a)} is stopped",
            "death": f"{n(a)} dies", "bitten": f"{n(a)} is bitten", "breach": f"The undead break into {e.get('name') or bld}",
            "left_behind": f"{n(a)} leaves {n(b)} behind", "held_door": f"{n(a)} holds the door", "escaped": f"{n(a)} gets out",
            "enclave": f"A community at {bld}", "raid": f"The raid on {bld}", "raid_end": "The raid ends",
            "horde_siege": f"Horde {e.get('h')} at the walls", "exiled": f"{n(a)} is sent away", "locked_away": f"{n(a)} is locked in",
            "found_child": f"{n(a)} finds {n(b)}", "led_out": f"{n(a)} leads them out", "help": f"{n(a)} goes back for them",
            "grief": f"{n(a)} loses {n(b)}", "bond": f"{n(a)} and {n(b)}", "guilt": f"{n(a)}'s guilt",
            "errand_end": f"{n(a)} doesn't come back", "confess": f"{n(a)} confesses", "turned_back_cordon": "The county line is closed",
            "held_door_end": f"{n(a)} at the door", "walk_out": f"{n(a)} sets out for the county line", "trade": "The trade",
            "radio_silent": "Static", "car_shelter": f"A night in a car",
            "split": f"{n(a)} breaks away", "cast_out": f"{n(a)} is thrown out", "food_missing": "The missing food",
            "stole_food": f"{n(a)} takes from the stores", "rations": "Rations",
            "challenge": f"{n(a)} makes a play for the lead", "succession": "Who leads now",
            "rule": {"council": "The council", "fear": f"{n(a)}'s rule"}.get(e.get("style"), f"{n(a)} takes charge"),
            "courting": f"{n(a)} wins people over", "vote": "The vote",
            "breakdown": f"{n(a)} breaks", "brawl": f"{n(a)} and {n(b)} fight", "talked_down": f"{n(a)} talks {n(b)} down",
            "together": f"{n(a)} and {n(b)}", "breakup": f"{n(a)} and {n(b)} part",
            "scratched": f"Only a scratch", "scratch_clean": f"{n(a)} waits it out", "amputation": f"{n(a)} saves {n(b)}'s life",
            "shot_stranger": "The gate", "warned_off": "A warning shot", "mistaken": f"{n(a)} fires",
            "raid_repelled": "They hold", "sniped": f"{n(a)} on the roof",
            "fight": "A fight with the undead", "clear_end": "The clearing party comes home",
            "special_down": f"{n(a)} brings down a {e.get('kind') or 'special'}" if a is not None else f"A {e.get('kind') or 'special'} goes down",
            "brute_breach": "A brute breaks in", "bite_clean": f"{n(a)} is bitten and doesn't turn",
            "went_to_turned": f"{n(a)} goes to {n(b)}",
            "shrugs_off": "Only a bite", "fever": f"{n(a)}'s fever", "sat_with": f"{n(a)} sits with {n(b)}",
            "realises_bite": f"{n(a)} understands", "recognised_bite": f"{n(a)} sees the fever",
            "reached_refuge": f"{n(a)} reaches {bld}", "refuge_fell": f"The fall of {e.get('name') or bld}",
        }.get(k, k.replace("_", " ").capitalize())

    # ------------------------------------------------------------ 5. why (decisions, second pass)
    def _decisions(self, cast: set) -> dict:
        out = defaultdict(list)
        for e in _events(self.run):
            if e["k"] == "decide" and e.get("a") in cast:
                out[e["a"]].append(e)
        return out

    def why_before(self, decs: dict, p: int, t: int):
        """The last real decision p made before tick t (a change of course), in words."""
        last = None
        prev = None
        for d in decs.get(p, ()):
            if d["t"] > t:
                break
            if d["pick"] != prev:
                last = d
            prev = d["pick"]
        if last is None or t - last["t"] > 2 * DAY:
            return None
        words = why_words(last.get("w"))
        cut = f"; fear ruled out {', '.join(last['cut'])}" if last.get("cut") else ""
        return f"{self.nm(p)} chose to {last['pick'].replace('_', ' ')} ({self.gz.clock(last['t']).strip()}): " + \
            ", ".join(words) + cut + "."

    # ------------------------------------------------------------ telling
    def sentence(self, e) -> str | None:
        s = singular(self._sentence(e))
        # logs from older builds: "a house in 5 km south of Drane"
        return re.sub(r" in (\d+ km )", r" \1", s) if s else s

    def _sentence(self, e) -> str | None:
        s = new_sentence(e, self.nm, self.gz)
        if s:
            return s
        k = e["k"]
        a = e.get("a")
        n = self.nm
        bld = self.gz.building(e.get("bld")) if e.get("bld") is not None else None
        if k == "death":
            where = f" at {bld}" if bld else f", {e.get('place')}" if e.get("place") else ""
            return f"{n(a)} dies ({e.get('cause')}){where}."
        if k == "bitten":
            return f"{n(a)} is bitten{in_room(e)}{(' at ' + bld) if bld else ''}."
        if k == "turned":
            if e.get("scratch"):
                return f"It was more than a scratch: {n(a)} dies{in_room(e)} and gets back up."
            return f"{n(a)} dies{in_room(e)} and gets back up."
        if k in EVAC_EVENTS:
            return evacuation_sentence(e, n)
        if k == "stranded":
            return f"{n(a)} is alone outside."
        if a is not None and k in ELIDED:
            s = _sentence(e, a, self.gz, self.names)
            if s and s.startswith("The ") and not s.startswith(n(a)):
                s = f"{n(a)}'s {s[4:]}"          # "The wound goes bad." -> "Ana's wound goes bad."
            elif s and not s.startswith(n(a)):
                s = f"{n(a)} {s[0].lower()}{s[1:]}"
            return s
        return _sentence(e, -1, self.gz, self.names)

    def tell(self, lead: int, exclude=()) -> dict:
        self.lead = lead
        cast = self.cast(lead, exclude)
        cs = set(cast)
        beats = self.beats(cast)
        links = self.links(beats, cs)
        chs = self.chapters(beats)
        decs = self._decisions(cs)
        gz = self.gz
        story = {"lead": lead, "cast": [], "chapters": [], "beats": {}, "links": []}
        used = {}
        for c in cast:
            r = self.lives.get(c, {})
            p = self.people.get(c, {})
            fate = r.get("outside_fate") or ("alive at the end" if r.get("alive") else "got out" if r.get("escaped") else r.get("death", "?"))
            story["cast"].append({"id": c, "name": self.nm(c), "age": p.get("age"), "job": p.get("job"),
                                  "fate": fate, "days": r.get("days"), "tie": self.why_cast.get(c, ""),
                                  "temper": temperament(p) if (p.get("age") or 0) >= 14 else ""})
        for ch in chs:
            lines = []
            for i in ch["beats"]:
                e = self.ev[i]
                s = self.sentence(e)
                if not s:
                    continue
                if i in self.among and self.nm(self.among[i]) not in s:
                    s = s.rstrip(".") + f", for a group that includes {self.nm(self.among[i])}."
                because = [w for _, w in links.get(i, ()) if not w.startswith("the errand ")]
                story["beats"][i] = {"t": e["t"], "k": e["k"], "text": s, "people": [p for p in _who(e) if p in cs],
                                     "because": because}
                for j, w in links.get(i, ()):
                    story["links"].append({"from": j, "to": i, "why": w})
                lines.append(i)
            lines = self._fold_refusals(lines, story["beats"])
            lines = self._fold_debts(lines, story["beats"])
            lines = self._fold_fights(lines, story["beats"])
            lines = self._fold_routine(lines, story["beats"])
            lines = self._fold_repeats(lines, story["beats"])
            turn = ch["turn"]
            why = None
            if turn is not None:
                te = self.ev[turn]
                who = te.get("a") if te.get("a") in cs else next((p for p in _who(te) if p in cs), None)
                if who is not None:
                    why = self.why_before(decs, who, te["t"])
            title = self.title(turn)
            used[title] = used.get(title, 0) + 1
            if used[title] > 1:
                title += ", again" if used[title] == 2 else f", a {ORDINAL.get(used[title], str(used[title]) + 'th')} time"
            story["chapters"].append({"title": title, "turn": turn, "why": why, "beats": lines,
                                      "start": self.ev[ch["beats"][0]]["t"], "end": self.ev[ch["beats"][-1]]["t"]})
        story["epilogue"] = self.epilogue(cast)
        return story

    def _fold_refusals(self, lines: list, beats: dict) -> list:
        """One host turning several people away from the same door within 12 hours: one line."""
        out, open_ = [], {}
        for i in lines:
            e = self.ev[i]
            if e["k"] == "refused" and e.get("b") is not None:
                key = (e["a"], e.get("bld"))
                j = open_.get(key)
                if j is not None and e["t"] - self.ev[j]["t"] <= DAY // 2:
                    beats[j].setdefault("turned", [self.ev[j]["b"]]).append(e["b"])
                    beats[j]["people"] = list(dict.fromkeys(beats[j]["people"] + beats[i]["people"]))
                    beats.pop(i, None)
                    continue
                open_[key] = i
            out.append(i)
        for j in out:
            who = list(dict.fromkeys(beats[j].get("turned", ())))
            if len(who) > 1:
                e = self.ev[j]
                names = [self.nm(q) for q in who]
                lst = ", ".join(names[:-1]) + " and " + names[-1] if len(names) <= 4 else \
                    ", ".join(names[:3]) + f" and {len(names) - 3} others"
                beats[j]["text"] = f"{self.nm(e['a'])} turns {lst} away from {self.gz.building(e.get('bld'))}."
        return out

    def _fold_routine(self, lines: list, beats: dict) -> list:
        """Days of food runs, trades and comings and goings with nothing else happening: one line for the stretch."""
        out, run = [], []

        def flush():
            if len(run) >= ROUTINE_RUN:
                t0, t1 = self.ev[run[0]]["t"], self.ev[run[-1]]["t"]
                if t1 - t0 >= DAY or len(run) >= 2 * ROUTINE_RUN:
                    j = run[0]
                    beats[j]["text"] = self._routine_text(run, t0, t1)
                    for i in run[1:]:
                        beats[j]["people"] = list(dict.fromkeys(beats[j]["people"] + beats[i]["people"]))
                        beats.pop(i, None)
                    out.append(j)
                    run.clear()
                    return
            out.extend(run)
            run.clear()
        for i in lines:
            e = self.ev[i]
            routine = e["k"] in ROUTINE and not (e["k"] == "errand_end" and e.get("outcome") not in ("back", None)) \
                and not beats[i]["because"] and not (e["k"] == "errand_end" and _scout_news(e))
            if routine:
                run.append(i)
            else:
                flush()
                out.append(i)
        flush()
        return out

    def _fold_repeats(self, lines: list, beats: dict) -> list:
        """The same chore or treatment over and over, with other things between: the first, and how many more."""
        def free(i):          # no link worth keeping: none, or only back to their own errand
            return all(w.startswith("the errand") for w in beats[i]["because"])
        items = [{"t": self.ev[i]["t"], "k": self.ev[i]["k"], "text": beats[i]["text"], "e": self.ev[i], "i": i}
                 for i in lines if free(i)]
        keep = {it["i"]: it["text"] for it in fold_repeats(items, self.gz.clock)}
        out = []
        for i in lines:
            if not free(i):
                out.append(i)
            elif i in keep:
                if keep[i] != beats[i]["text"]:
                    beats[i]["because"] = []          # one line for many errands: no single one to point back to
                beats[i]["text"] = keep[i]
                out.append(i)
            else:
                beats.pop(i, None)
        return out

    def _routine_text(self, run: list, t0: int, t1: int) -> str:
        n = defaultdict(int)
        close = []
        for i in run:
            e = self.ev[i]
            k = e["k"]
            if k == "bond":
                close.append(f"{self.nm(e.get('a'))} and {self.nm(e.get('b'))}")
            elif k == "errand":
                n["a trip to trade" if e.get("what") == "trade" else "a scouting trip" if e.get("what") == "scout"
                  else f"a run for {e.get('what') or 'supplies'}"] += 1
            elif k == "trade" and e.get("outcome") == "traded":
                n["a trade"] += 1
            elif k == "treated":
                n["wounds dressed"] += 1
            elif k in ("gate", "took_in"):
                n["someone new let in"] += 1 if (k == "took_in" or e.get("ok")) else 0
                n["someone turned away"] += 0 if (k == "took_in" or e.get("ok")) else 1
            elif k == "refused":
                n["someone turned away"] += 1
            elif k == "scavenged":
                n["a look through a building for supplies"] += 1
        bits = []
        for what, c in n.items():
            if not c:
                continue
            if what == "wounds dressed":
                bits.append(f"wounds dressed {c} time{'s' if c > 1 else ''}")
            elif c == 1:
                bits.append(what)
            else:
                plural = {"a trip to trade": "trips to trade", "a trade": "trades", "someone new let in": "new people let in",
                          "someone turned away": "people turned away",
                          "a look through a building for supplies": "looks through buildings for supplies"}.get(what)
                bits.append(f"{c} {plural or what.replace('a run ', 'runs ', 1)}")
        d0, d1 = (int((self.gz.start_min + t * self.gz.tick_minutes) // 1440) for t in (t0, t1))
        span = f"day {d0} to day {d1}" if d0 != d1 else f"day {d0}"

        def and_(xs):
            return ", ".join(xs[:-1]) + " and " + xs[-1] if len(xs) > 1 else xs[0]
        pairs = "; ".join(close[:4]) + (f" and {len(close) - 4} more pairs" if len(close) > 4 else "")
        if not bits and not close:
            return f"From {span}, the days go by."
        if not bits:
            return f"From {span}, the days go by; {pairs} grow close."
        return f"From {span}, the routine: {and_(bits)}" + (f"; {pairs} grow close." if close else ".")

    def _fold_fights(self, lines: list, beats: dict) -> list:
        """A fight that runs over several ticks at one place is one line: everyone in it, every loss."""
        out, open_ = [], {}
        merged = {}
        for i in lines:
            e = self.ev[i]
            if e["k"] != "fight":
                out.append(i)
                continue
            key = e.get("bld") if e.get("bld") is not None else (round(e.get("x", 0) / 300), round(e.get("y", 0) / 300))
            j = open_.get(key)
            if j is not None and e["t"] - merged[j]["t_last"] <= 12:
                m = merged[j]
                m["people"] = list(dict.fromkeys(m["people"] + (e.get("people") or [])))
                m["n"] = max(m["n"], e["n"])
                m["down"] += e.get("down", 0)
                for f in ("dead", "bitten", "broke"):
                    m[f] = list(dict.fromkeys((m.get(f) or []) + (e.get(f) or []))) or None
                m["t_last"] = e["t"]
                beats[j]["people"] = list(dict.fromkeys(beats[j]["people"] + beats[i]["people"]))
                beats.pop(i, None)
                continue
            open_[key] = i
            merged[i] = dict(e, t_last=e["t"], down=e.get("down", 0))
            out.append(i)
        for j, m in merged.items():
            if m["t_last"] != m["t"] and j in beats:
                s = new_sentence(m, self.nm, self.gz)
                if s:
                    beats[j]["text"] = re.sub(r" in (\d+ km )", r" \1", s)
        return out

    def _same_hh(self, p, q) -> bool:
        h = self.people.get(p, {}).get("hh")
        return h is not None and h == self.people.get(q, {}).get("hh")

    def _fold_debts(self, lines: list, beats: dict) -> list:
        """Several people owing the same person for the same thing at the same moment: one line."""
        out, first = [], {}
        for i in lines:
            e = self.ev[i]
            if e["k"] == "owe" and e.get("b") is not None and self._same_hh(e["a"], e["b"]):
                beats.pop(i, None)
                continue
            if e["k"] == "owe" and e.get("b") is not None:
                key = (e["t"], e["b"], e.get("why"))
                j = first.get(key)
                if j is not None:
                    beats[j].setdefault("debtors", [self.ev[j]["a"]]).append(e["a"])
                    beats[j]["people"] = list(dict.fromkeys(beats[j]["people"] + beats[i]["people"]))
                    beats.pop(i, None)
                    continue
                first[key] = i
            out.append(i)
        for j in out:
            who = list(dict.fromkeys(beats[j].get("debtors", ())))
            if len(who) > 1:
                e = self.ev[j]
                names = [self.nm(q) for q in who]
                lst = ", ".join(names[:-1]) + " and " + names[-1] if len(names) <= 4 else \
                    ", ".join(names[:3]) + f" and {len(names) - 3} others"
                beats[j]["text"] = f"{lst} owe {self.nm(e['b'])}" + (f" ({e['why']})." if e.get("why") else ".")
        return out

    def epilogue(self, cast: list) -> list:
        """Where each of them is when the run ends."""
        end_day = int(self.summary.get("ticks", 0) / DAY)
        alive = [self.nm(c) for c in cast if self.lives.get(c, {}).get("alive")]
        out = []
        if len(alive) == 1:
            out.append(f"{alive[0]} is the only one still alive in the county on day {end_day}.")
        elif alive:
            lst = ", ".join(alive[:-1]) + " and " + alive[-1]
            out.append(f"Still alive in the county on day {end_day} are {lst}.")
        for c in cast:
            r = self.lives.get(c, {})
            if r.get("alive"):
                continue
            elif r.get("outside_fate"):
                out.append(f"{self.nm(c)} {r['outside_fate']} ({self.gz.clock(r['end_tick']).strip()}).")
            elif r.get("escaped"):
                out.append(f"{self.nm(c)} got out of the county on day {r.get('days', 0):.0f}.")
            else:
                out.append(f"{self.nm(c)}: {r.get('death', 'dead')}, day {r.get('days', 0):.0f}.")
        return out

    def markdown(self, story: dict) -> str:
        gz = self.gz
        s = self.summary
        lead = story["cast"][0]
        out = [f"# {lead['name']} and the others", "",
               f"{s.get('county')}, seed {s.get('seed')}. " + census_text(s)
               + (f" The all-clear came on day {int(s['recovery']['all_clear_day']) + 1}."
                  if (s.get("recovery") or {}).get("all_clear_day") is not None else ""), "", "## Cast", ""]
        for c in story["cast"]:
            tie = f" — {c['tie']}" if c["tie"] and c["tie"] != "the lead" else ""
            who = f"{c['age']}, {c['job']}" if (c.get("age") or 0) >= 16 else f"{c['age']}" if (c.get("age") or 0) >= 1 else "a baby"
            temper = f"; {c['temper']}" if c.get("temper") else ""
            out.append(f"- **{c['name']}** ({who}{temper}): {c['fate']}, day {c['days']:.0f}{tie}"
                       if isinstance(c.get("days"), (int, float)) else f"- **{c['name']}**{temper}{tie}")
        for k, ch in enumerate(story["chapters"], 1):
            if not ch["beats"]:
                continue
            out += ["", f"## {k}. {ch['title']}", f"*{gz.clock(ch['start']).strip()} to {gz.clock(ch['end']).strip()}*", ""]
            if ch["why"]:
                out += [f"> {ch['why']}", ""]
            prev = None
            background = []
            for i in ch["beats"]:
                b = story["beats"][i]
                if b["text"] == prev:
                    continue
                prev = b["text"]
                line = f"- `{gz.clock(b['t']).strip()}` {b['text']}"
                if b["because"]:
                    line += f" *({'; '.join(dict.fromkeys(b['because']))})*"
                # Keep the chronology visible for consequential events. Routine activity
                # remains available by chapter, and in chronological order in the JSON.
                event = self.ev[i]
                quiet = (b["k"] in ROUTINE | {"slipped_past", "dog_warning", "turned_from_door"}
                         and not b["because"] and not _scout_news(event)
                         and event.get("outcome") in (None, "back") and i != ch["turn"]
                         and b["k"] not in {"bond", "refused"})
                (background if quiet else out).append(line)
            if background:
                out.extend(["", f"<details><summary>Daily life · {len(background)} entries</summary>", "",
                            *background, "", "</details>"])
        if story.get("epilogue"):
            out += ["", "## After", ""] + [f"- {x}" for x in story["epilogue"]]
        return "\n".join(out) + "\n"


def direct(run_dir, person: int | None = None, cast_size: int = 8, stories: int = 1, out_dir=None) -> list:
    run_dir = Path(run_dir)
    d = Director(run_dir, cast_size)
    leads = [person] if person is not None else [r["id"] for r in mine_run(run_dir, top=max(10, stories * 4))["top"]]
    out_dir = Path(out_dir) if out_dir else run_dir
    out_dir.mkdir(parents=True, exist_ok=True)
    done, used = [], set()
    for lead in leads:
        if len(done) >= stories:
            break
        if lead in used:
            continue
        st = d.tell(lead, exclude=used)
        used |= {c["id"] for c in st["cast"]}
        md = d.markdown(st)
        (out_dir / f"story_{lead}.md").write_text(md, encoding="utf-8")
        (out_dir / f"story_{lead}.json").write_text(json.dumps(st, default=int), encoding="utf-8")
        done.append(out_dir / f"story_{lead}.md")
    return done
