"""Stories for the viewer and the director: captions that name who acted, and the shared story records.

The miner (miner.py) ranks lives, the director (director.py) casts and chapters them, and the viewer
(viewer/static/app.js) picks short scenes to play. All three read the same event log; this module holds
what they share:

- caption(): one event as a plain sentence with its subject named ("Megan Diaz is bitten by what had been
  Matthew Henderson"), never an internal number such as a hidden timer or a gate skill.
- cohort links: who a rescue, a family or a debt tied to a protagonist, and what became of each of them,
  told apart as alive, dead, outside or unknown as of the last indexed tick.
- story records (record()): a small, stable shape for a story about a person, a group, a place or the
  county, so the server can list them and the page can play them the same way.

Nothing here guesses responsibility from being near: a bite names the corpse that bit (the log's zp
field), a breach names the sound that drew the undead only when the log ties them (its drawn field).
"""
from __future__ import annotations

from collections import Counter

from .miner import in_room

# one person, one tick, a group of events that say the same thing: the first is kept
SAME_MOMENT = {("death", "turned"), ("group_formed", "help"), ("aware", "understands")}

# what a pronoun the miner writes ("themselves") becomes once we know who
_REFLEXIVE = {True: "himself", False: "herself", None: "themselves"}


def _cap(s: str) -> str:
    return s[:1].upper() + s[1:] if s else s


def reflexive(male) -> str:
    return _REFLEXIVE.get(male if male in (True, False) else None)


def caption(e: dict, nm, building, place=None, male=None, former=None) -> str | None:
    """A sentence for the replay with its subject named ("" when another event of the same moment says it). nm(pid) -> name, building(bid) -> words,
    place(x, y) -> words, male: the subject's sex if known (for herself/himself), former(z) -> the person
    a zombie id used to be (for a bite that does not carry zp). None for events with no caption of their own."""
    k = e["k"]
    a = e.get("a")
    who = nm(a) if isinstance(a, int) else "Someone"
    bld = building(e["bld"]) if isinstance(e.get("bld"), int) else None
    room = in_room(e)
    self_ = reflexive(male)
    if k == "aware":
        if e.get("how") == "saw":
            return f"{who} sees something terrible happen{(' at ' + bld) if bld else ''}."
        return None
    if k == "understands":
        if e.get("via") == "saw_turn":
            return f"{who} watches someone die and get up again, and understands what a bite means."
        if e.get("level") == 3:
            return f"{who} learns where to hit them: the head, nothing else stops them."
        return f"{who} gets away from one of them, and knows now to keep well clear."
    if k == "group_formed":
        n = len(e.get("members") or [])
        what = e.get("what") or e.get("kind") or "group"
        if e.get("kind") == "enclave" or what == "split":
            return None
        return f"{who} leads {'an' if what[:1] in 'aeiou' else 'a'} {what} of {n}."
    if k == "help":
        n = len(e.get("people") or [])
        return f"{who} gathers {n} {'person' if n == 1 else 'people'} and leads them out of {bld or 'there'}."
    if k == "led_out":
        n = e.get("n", len(e.get("people") or []))
        return f"{who} gets {'all ' if n > 2 else ''}{n} of them to {bld or 'safety'}."
    if k in ("bitten", "scratched"):
        by = e.get("zp")
        if by is None and former is not None and isinstance(e.get("z"), int):
            by = former(e["z"])
        what = "bitten" if k == "bitten" else f"scratched{(' on the ' + e['part']) if e.get('part') else ''}"
        src = f" by what had been {nm(by)}" if isinstance(by, int) and by >= 0 else ""
        where = room or (f" at {bld}" if bld else "")
        return f"{who} is {what}{src}{where}."
    if k == "isolate":
        if e.get("room"):
            return f"{who} knows what the bite means, and shuts {self_}{room}, away from the others."
        return f"{who} knows what the bite means, and asks to be shut away from the others."
    if k == "turned":
        tail = ", shut away from the others" if e.get("contained") else ""
        if e.get("put_down_by") is not None:
            tail = f"; {nm(e['put_down_by'])} puts {'him' if male is True else 'her' if male is False else 'them'} down"
        return f"{who} dies{room} and gets back up{tail}."
    if k == "death":
        cause = e.get("cause")
        if cause == "turned":
            return ""                         # the turned event tells it
        where = f" at {bld}" if bld else (f", {place(e['x'], e['y'])}" if place and "x" in e else "")
        return f"{who} dies{where} ({cause})." if cause else f"{who} dies{where}."
    if k == "owe":
        return f"{who} owes {nm(e.get('b'))} ({e.get('why')})."
    if k == "enclave":
        return f"{who} is in charge of {e.get('size')} people at {bld}."
    if k == "gate_policy":
        return f"{who} tightens who gets through the gate at their shelter."
    if k == "restore_start":
        n = len(e.get("people") or [])
        return f"{who} and {n - 1} other{'s' if n != 2 else ''} set to work rehanging and boarding the broken door{' of ' + bld if bld else ''}."
    if k == "restored":
        return f"{who}'s crew gets {bld or 'the place'} whole again: the door hung, the walls boarded."
    if k == "restore_failed":
        why = e.get("why") or ""
        return f"The work on {bld or 'the door'} stops: {why}." if why != "the work did not hold" else \
            f"The work on {bld or 'the door'} does not hold; it is still open to them."
    return None


def story_text(e: dict, plain: str | None, nm, building, place=None, male=None, former=None) -> str | None:
    """The caption if there is one, else the miner's sentence with the subject's name put in front of a
    sentence that left it out ("Gathers 14 people" -> "Megan Diaz gathers 14 people")."""
    c = caption(e, nm, building, place, male, former)
    if c is not None:
        return c or None                      # "": nothing to say that another event doesn't
    if not plain:
        return None
    a = e.get("a")
    if isinstance(a, int) and plain[:1].isupper() and not plain.startswith(nm(a)):
        first = plain.split(" ", 1)[0]
        # a sentence the miner wrote from the subject's side starts with a verb ("Takes", "Leads")
        if first.endswith("s") and first[:-1].isalpha() and first not in ("The", "This", "His", "Hers", "Its"):
            plain = f"{nm(a)} {plain[0].lower()}{plain[1:]}"
            plain = plain.replace(" themselves", " " + reflexive(male)).replace(" themself", " " + reflexive(male))
    return plain


# ------------------------------------------------------------------ what became of someone
FATE_KINDS = ("death", "turned", "escaped", "returned", "turned_outside", "route_incident", "bitten_outside")


def fate(evs: list, a: int, life: dict | None = None, done: bool = False, upto: int | None = None,
         seen_alive: bool | None = None) -> dict:
    """What had become of person a by tick upto, from their own fate events (FATE_KINDS, in log order).

    status: 'dead' (with cause; 'turned' if they got back up), 'outside' (out of the county, fate there
    if the log says), 'alive' (the run's end says so, or they are in its newest frame) or 'unknown'
    (no death recorded, but nothing confirms they lived: a missing record is never survival)."""
    out = {"status": "unknown", "t": None, "upto": upto}
    away = None
    for e in evs:
        if e.get("a") != a or (upto is not None and e["t"] > upto):
            continue
        k = e["k"]
        if k == "death":
            out = {"status": "dead", "t": e["t"], "cause": e.get("cause"), "bld": e.get("bld")}
        elif k == "turned" and out.get("status") == "dead":
            out["turned"] = True
            out["z"] = e.get("z")
            if e.get("put_down_by") is not None:
                out["put_down_by"] = e["put_down_by"]
        elif k == "escaped":
            away = {"status": "outside", "t": e["t"], "exit": e.get("exit"), "infected": bool(e.get("infected"))}
        elif k == "returned":
            away = None
        elif k in ("turned_outside", "route_incident", "bitten_outside") and away is not None:
            away = {**away, "fate": k, "ft": e["t"]}
    if out["status"] == "dead":
        return out
    if away is not None:
        return away
    if done and life is not None:
        if life.get("alive"):
            return {"status": "alive", "t": upto, "confirmed": "end of run"}
        if life.get("outside_fate"):
            return {"status": "outside", "t": upto, "fate": life["outside_fate"]}
    if seen_alive:
        return {"status": "alive", "t": upto, "confirmed": "newest frame"}
    return out


def fate_text(name: str, f: dict, clock, nm=None) -> str:
    """One line for a fate: 'Sean Gutierrez died on day 15 (bitten).'"""
    s, t = f.get("status"), f.get("t")
    t = t if t is not None else f.get("upto")
    when = clock(t) if t is not None else "the end of the record"
    if s == "dead":
        if f.get("turned"):
            tail = f"; {nm(f['put_down_by'])} put them down" if nm and f.get("put_down_by") is not None else ""
            return f"{name} died and got back up, {when}{tail}."
        return f"{name} died, {when}" + (f" ({f['cause']})." if f.get("cause") else ".")
    if s == "outside":
        fate_ = {"turned_outside": "turned out there", "route_incident": "ran into trouble on the road",
                 "bitten_outside": "was bitten out there"}.get(f.get("fate"), f.get("fate") or "fate out there unknown")
        return f"{name} got out of the county, {when}; {fate_}."
    if s == "alive":
        return f"{name} was alive at {when} ({f.get('confirmed')})."
    return f"No death is recorded for {name} up to {when}, but nothing confirms they lived."


# ------------------------------------------------------------------ the story index
# Short lists of stories about people, groups, places and the county, built in one pass over the log and
# extended as a live run grows (StoryIndex.add). Details are told on demand from the events they point to.
PLACE_KINDS = {"enclave", "breach", "refuge_named", "refuge_fell", "refuge_toll", "refuge_closed", "horde_siege", "split",
               "took_in", "refused", "warned_off", "shot_stranger", "group_formed", "stand_down", "clear", "raid", "reached_refuge",
               "help", "led_out", "radio_help", "rules", "gate_policy", "restore_start", "restored", "restore_failed"}
SITE_HARM = {"bitten", "death", "turned"}
MOMENT_KINDS = {"led_out", "isolate", "locked_away", "exiled"}
GROUP_KINDS = {"group_formed", "new_leader", "succession", "split", "group_end", "group_leave", "enclave", "raid",
               "raid_end", "challenge", "cast_out"}
COUNTY_TOPICS = {
    "water": {"plant_off", "plant_on", "water_out", "water_back", "outside_staff", "quit_post", "fuel_delivery"},
    "power": {"power_out", "blackouts", "storm", "generator_dry"},
    "evacuation": {"alert", "roadblocks", "roadblock_overrun", "cordon", "cordon_lifted"},
    "news": {"reports", "radio_station_silent"},
}
TOPIC_TITLE = {"water": "The town's water", "power": "The power", "evacuation": "Getting out of the county",
               "news": "The news goes quiet"}
# a person's own moments, weighted like the miner's, capped so one kind of thing cannot carry a life
PERSON_W = {"help": 8, "led_out": 4, "held_door": 18, "decoy": 20, "isolate": 6, "locked_away": 6, "confess": 5, "exiled": 6,
            "turned_outside": 15, "returned": 9, "escaped": 5, "enclave": 6, "raid": 6, "found_child": 5, "special_down": 14,
            "mistaken": 12, "raid_repelled": 10, "went_to_turned": 12, "sat_with": 8, "refuge_fell": 6, "radio_help": 5,
            "bunker": 4, "lure": 2, "harvest_start": 3, "challenge": 8, "succession": 5, "split": 6, "breakdown": 5,
            "together": 4, "guilt": 4, "grief": 3, "walk_out": 5, "restored": 8}


class StoryIndex:
    """Candidates for the Stories tab, by scope. add() each event in log order (with its id)."""

    def __init__(self):
        self.last = 0
        self.places: dict[int, dict] = {}
        self.site: dict[int, list] = {}           # building -> [(eid, t, kind, person)] bites, deaths, turns there
        self.groups: dict = {}
        self.county: dict[str, list] = {k: [] for k in COUNTY_TOPICS}
        self.person: dict[int, dict] = {}
        self.died: dict[int, tuple] = {}          # person -> (eid, t, building or None) of their death
        self.harm: dict[int, list] = {}           # person -> [(eid, t, kind, building or None)] bites, deaths, turning
        self.moments: dict[int, list] = {}        # person -> [(eid, t, kind)] leading people out, shutting themselves away
        self.t_last = 0

    def add(self, eid: int, e: dict) -> None:
        k, t = e["k"], e["t"]
        self.last = max(self.last, eid)
        self.t_last = max(self.t_last, t)
        b = e.get("bld")
        a = e.get("a")
        if isinstance(b, int) and b >= 0:
            if k in PLACE_KINDS:
                pl = self.places.setdefault(b, {"b": b, "ev": [], "score": 0.0, "t0": t})
                pl["ev"].append((eid, t, k))
                pl["score"] += {"breach": 2 + 0.2 * min(200, e.get("n_inside", 0)), "refuge_fell": 30 + 0.2 * e.get("n_inside", 0),
                                "enclave": 0.1 * e.get("size", 0) + 4, "horde_siege": 3 + 0.02 * e.get("n", 0),
                                "split": 6, "refuge_named": 5}.get(k, 0.3)
            if k in SITE_HARM and isinstance(a, int):
                self.site.setdefault(b, []).append((eid, t, k, a))
        if k == "death" and isinstance(a, int):
            self.died[a] = (eid, t, b if isinstance(b, int) else None)
        if k in SITE_HARM and isinstance(a, int):
            self.harm.setdefault(a, []).append((eid, t, k, b if isinstance(b, int) and b >= 0 else None))
        if k in MOMENT_KINDS and isinstance(a, int):
            self.moments.setdefault(a, []).append((eid, t, k))
        if k == "group_join" and e.get("g") in self.groups:
            self.groups[e["g"]]["members"].add(a)
        if k in GROUP_KINDS and e.get("g") is not None:
            g = self.groups.setdefault(e["g"], {"g": e["g"], "ev": [], "t0": t, "size": 0, "kind": None, "a": a, "bld": b,
                                                "members": set()})
            g["ev"].append((eid, t, k))
            if k == "group_formed":
                g["size"] = max(g["size"], len(e.get("members") or []))
                g["kind"] = g["kind"] or e.get("kind")
                g["members"].update(e.get("members") or [])
            if k == "enclave":
                g["size"] = max(g["size"], e.get("size", 0))
        if k == "help" and len(e.get("people") or []) >= 5:
            self.groups[f"rescue:{eid}"] = {"g": f"rescue:{eid}", "ev": [(eid, t, k)], "t0": t, "size": len(e["people"]) + 1,
                                            "kind": "rescue", "a": a, "bld": b, "people": list(e["people"]),
                                            "members": set(e["people"]) | {a}}
        for topic, kinds in COUNTY_TOPICS.items():
            if k in kinds:
                self.county[topic].append((eid, t, k))
        if isinstance(a, int) and k in PERSON_W:
            p = self.person.setdefault(a, {"id": a, "score": 0.0, "kinds": {}, "best": None})
            n = p["kinds"].get(k, 0)
            base = PERSON_W[k] * (1 + min(14, len(e.get("people") or [])) / 5 if k == "help" else 1)
            w = base / (1 + n) ** 2 + (3 if n == 0 and p["kinds"] else 0)   # a life with several kinds of moment
            p["kinds"][k] = n + 1
            p["score"] += w
            if p["best"] is None or base > p["best"][2]:
                p["best"] = (eid, t, base, k, b)

    # ---------------------------------------------------------------- short lists
    def group_score(self, g: dict) -> float:
        kinds = [k for _, _, k in g["ev"]]
        return (g["size"] ** 0.5) * 2 + 4 * kinds.count("split") + 3 * (kinds.count("new_leader") + kinds.count("succession")) \
            + 2 * kinds.count("raid") + 10 * (g["kind"] == "rescue") + 0.002 * (g["ev"][-1][1] - g["t0"])

    def top(self, scope: str, n: int = 30) -> list:
        if scope == "places":
            return sorted(self.places.values(), key=lambda p: -p["score"])[:n]
        if scope == "groups":
            gs = [g for g in self.groups.values() if g["size"] >= 4 or g["kind"] == "rescue"]
            gs.sort(key=lambda g: -self.group_score(g))
            # alternate kinds, so the list is not all enclaves: rescues, enclaves, bands on the move
            by = {}
            for g in gs:
                by.setdefault("rescue" if g["kind"] == "rescue" else "enclave" if g["kind"] == "enclave" else "other", []).append(g)
            out = []
            while len(out) < n and any(by.values()):
                for k in ("enclave", "rescue", "other"):
                    if by.get(k) and len(out) < n:
                        out.append(by[k].pop(0))
            return out
        if scope == "county":
            return [{"topic": k, "ev": v} for k, v in self.county.items() if v]
        if scope == "people":
            out, seen = [], set()
            for p in sorted(self.person.values(), key=lambda p: -p["score"]):
                eid, t, _, k, b = p["best"]
                incident = (k, b, t // 12) if k in ("help", "led_out", "refuge_fell", "enclave", "split", "raid") else ("p", p["id"])
                if incident in seen:              # one listing per incident, not one per participant
                    continue
                seen.add(incident)
                out.append(p)
                if len(out) >= n:
                    break
            return out
        return []


# ------------------------------------------------------------------ telling a story record
class Teller:
    """Builds story records from the index, given how to read events and name things:
    get(eids) -> [(eid, event)] in log order; nm(pid); building(b); clock(t); bxy(b) -> (x, y);
    fates(pids) -> {pid: fate}; upto: the newest tick in the record; live: the run is still going."""

    def __init__(self, idx: StoryIndex, get, nm, building, clock, bxy, fates, upto: int, live: bool, utilities=None, male=None):
        self.idx, self.get, self.nm, self.building, self.clock, self.bxy = idx, get, nm, building, clock, bxy
        self.fates, self.upto, self.live, self.util = fates, upto, live, utilities or {}
        self.male = male or (lambda p: None)

    # an action in a scene: when, what, who did it (and whom to follow), where, and how to frame it
    def act(self, t, k, text, b=None, subject=None, follow=None, x=None, y=None, shot=None, eid=None):
        if (x is None or y is None) and isinstance(b, int) and b >= 0:
            x, y = self.bxy(b)
        return {"t": t, "k": k, "text": text, "subject": subject, "follow": follow, "bld": b, "x": x, "y": y,
                "shot": shot, "id": eid}

    @staticmethod
    def scene(title, acts):
        acts = sorted([a for a in acts if a], key=lambda a: (a["t"], a["id"] or 0))
        if not acts:
            return None
        return {"t": acts[0]["t"], "through": acts[-1]["t"], "title": title, "k": acts[0]["k"],
                "text": "  ".join(a["text"] for a in acts), "acts": acts}

    def record(self, rid: str, scope: str, title: str, scenes: list, summary: str, entities: dict, focus: dict,
               outcomes: dict | None = None, sources: list | None = None) -> dict:
        scenes = [s for s in scenes if s]
        t0 = scenes[0]["t"] if scenes else 0
        t1 = scenes[-1]["through"] if scenes else 0
        return {"id": rid, "scope": scope, "title": title, "t0": t0, "t1": t1, "summary": summary, "entities": entities,
                "focus": focus, "outcomes": outcomes or {}, "sources": sources or [], "live": self.live, "upto": self.upto,
                "scenes": scenes}

    # ---------------------------------------------------------------- a place
    def place(self, b: int) -> dict | None:
        pl = self.idx.places.get(b)
        if pl is None:
            return None
        evs = self.get([eid for eid, _, _ in pl["ev"]])
        nm, cl = self.nm, self.clock
        name = next((e.get("name") for _, e in evs if e.get("name")), None) or self.building(b)
        breaches = [(eid, e) for eid, e in evs if e["k"] in ("breach", "refuge_fell") and e.get("n_inside", 0) > 0]
        main = max(breaches, key=lambda r: r[1].get("n_inside", 0)) if breaches else None
        tb = main[1]["t"] if main else None
        before = [(eid, e) for eid, e in evs if tb is None or e["t"] < tb]
        after = [(eid, e) for eid, e in evs if tb is not None and e["t"] > tb]
        scenes = []
        # people gather
        formed = [(eid, e) for eid, e in before if e["k"] in ("group_formed", "help", "led_out", "refuge_named", "reached_refuge")]
        if formed:
            groups = [e for _, e in formed if e["k"] == "group_formed" and e.get("kind") != "enclave"]
            arrivals = [e for _, e in formed if e["k"] in ("led_out", "reached_refuge")]
            acts = []
            if groups:
                n = len({m for e in groups for m in e.get("members") or []})
                text = (f"{len(groups)} groups, {n} people in all, take shelter at {name} by {cl(groups[-1]['t'])}." if len(groups) > 1
                        else f"A group of {n} {'person' if n == 1 else 'people'} takes shelter at {name}.")
                acts.append(self.act(groups[0]["t"], "gather", text,
                                     b, shot="exterior", eid=formed[0][0]))
            for e in [e for _, e in formed if e["k"] == "refuge_named"][:1]:
                acts.append(self.act(e["t"], "refuge_named", f"The broadcast names {name} as a shelter.", b, shot="exterior"))
            if len(arrivals) >= 3:
                acts.append(self.act(arrivals[0]["t"], "arrive", f"{len(arrivals)} arrival{'s' if len(arrivals) > 1 else ''} recorded.",
                                     b, shot="exterior"))
            scenes.append(self.scene("People gather", acts))
        # who holds it, and how
        hold = [(eid, e) for eid, e in before if e["k"] in ("enclave", "split", "rules", "gate_policy", "took_in", "refused",
                                                             "warned_off", "shot_stranger", "radio_help")]
        if hold:
            acts = []
            took = [e for _, e in hold if e["k"] == "took_in"]
            refused = [e for _, e in hold if e["k"] in ("refused", "warned_off", "shot_stranger")]
            for eid, e in hold:
                k = e["k"]
                if k == "enclave":
                    acts.append(self.act(e["t"], k, f"{nm(e['a'])} is in charge of {e.get('size')} people at {name}.", b,
                                         subject=e["a"], shot="cutaway", eid=eid))
                elif k == "split":
                    acts.append(self.act(e["t"], k, f"{nm(e['a'])} walks out with {e.get('n')} people after a falling-out with "
                                         f"{nm(e.get('b'))}; {e.get('left')} stay.", b, subject=e["a"], shot="cutaway", eid=eid))
                elif k == "rules":
                    acts.append(self.act(e["t"], k, f"{nm(e['a'])} sets rules: no talking after dark, lamps out.", b, subject=e["a"],
                                         shot="cutaway", eid=eid))
                elif k == "radio_help" and not any(a["k"] == k for a in acts):
                    calls = [x for _, x in hold if x["k"] == k]
                    acts.append(self.act(e["t"], k, f"{nm(e['a'])} calls for help on the radio" +
                                         (f"; {len(calls) - 1} more calls go out by {cl(calls[-1]['t'])}." if len(calls) > 1 else "."),
                                         b, subject=e["a"], shot="cutaway", eid=eid))
            if took:
                acts.append(self.act(took[0]["t"], "took_in", f"{len(took)} {'person is' if len(took) == 1 else 'people are'} taken in"
                                     + (f" up to {cl(took[-1]['t'])}." if len(took) > 1 else "."), b, shot="exterior"))
            if refused:
                acts.append(self.act(refused[0]["t"], "refused", f"{len(refused)} turned away at the door.", b, shot="exterior"))
            acts = acts[:6]
        else:
            acts = []
        # earlier break-ins and the repairs that followed them, so the big one is not told as the first
        for eid, e in breaches:
            if main and e["t"] < tb:
                acts.append(self.act(e["t"], "breach", f"The undead break in once already, {cl(e['t'])}, with {e.get('n_inside')} "
                                     "people inside.", b, shot="cutaway", eid=eid))
        acts += self._mends([(eid, e) for eid, e in before], b, name)
        if acts:
            scenes.append(self.scene("Holding on", acts))
        # the undead gather; the log says what drew them. Who held the place after they came is told with the breach.
        sieges = [(eid, e) for eid, e in before if e["k"] == "horde_siege"]
        t_siege = sieges[-1][1]["t"] if sieges else None
        late = []
        if t_siege is not None and scenes and scenes[-1]["title"] == "Holding on":
            hold_acts = scenes[-1]["acts"]
            late = [a for a in hold_acts if a["t"] > t_siege]
            scenes[-1] = self.scene("Holding on", [a for a in hold_acts if a["t"] <= t_siege])
        if sieges:
            eid, e = sieges[-1]
            d = e.get("drawn") or {}
            why = (f"; the log ties {d.get('n')} of them to {nm(d['by'])}'s {d.get('sound', 'noise')}s" if d.get("by") is not None
                   else "")
            scenes.append(self.scene("The undead gather", [self.act(e["t"], "siege", f"{e.get('n')} of the undead gather at "
                                                            f"the walls of {name} with {e.get('inside')} people inside{why}.", b,
                                                            shot="neighborhood", eid=eid)]))
        outcomes = {}
        people = set()
        if main:
            eid, e = main
            d = e.get("drawn") or {}
            acts = [{**a, "shot": "cutaway"} for a in late] + \
                [self.act(max(0, e["t"] - 2), "before", f"{e.get('n_inside')} people inside {name}.", b, shot="cutaway")]
            if e["k"] == "breach":
                acts.append(self.act(e["t"], "breach", f"{e.get('pressure')} of the undead break into {name} with {e.get('n_inside')} people inside.",
                                     b, shot="cutaway", eid=eid))
            else:
                acts.append(self.act(e["t"], "refuge_fell", f"{name} falls with {e.get('n_inside')} people inside.", b, shot="cutaway", eid=eid))
            if d.get("by") is not None:
                acts.append(self.act(e["t"], "drawn", f"The log ties {d.get('n')} of them to {nm(d['by'])}'s {d.get('sound', 'noise')}s, not all {e.get('pressure')}.",
                                     b, subject=d["by"], shot="cutaway", eid=eid))
                died = self.idx.died.get(d["by"])
                if died and 0 <= died[1] - e["t"] <= 1:
                    acts.append(self.act(died[1], "death", f"{nm(d['by'])} is killed in the first minutes.", b, subject=d["by"],
                                         shot="cutaway", eid=died[0]))
            people = set(e.get("occupants") or [])
            scenes.append(self.scene("The breach", acts))
            # what happened at the site after, counted by distinct people, each count over its own window
            site = self.idx.site.get(b, [])
            hour = {a for _, t, k, a in site if k == "bitten" and tb <= t <= tb + 11}
            day = {a for _, t, k, a in site if k == "death" and tb <= t <= tb + 287}
            later_deaths = {a for _, t, k, a in site if k == "death" and t > tb + 287}
            outcomes = {"bitten_first_hour": len(hour), "died_first_day": len(day), "died_here_later": len(later_deaths),
                        "inside": e.get("n_inside"), "pressure": e.get("pressure")}
            acts = []
            if hour:
                acts.append(self.act(tb + 11, "bitten", f"In the first hour, {len(hour)} {'person is' if len(hour) == 1 else 'people are'} bitten at {name}.", b, shot="cutaway"))
            if day:
                acts.append(self.act(min(self.upto, tb + 287), "deaths", f"In the day after the breach, {len(day)} "
                                     + ("person dies there." if len(day) == 1 else "people die there (some of them among the bitten)."), b, shot="exterior"))
            scenes.append(self.scene("Afterward", acts))
            people |= hour | day
        # after: shelter again, or not
        # after: mended, sheltered in again, broken into again, told in one scene in time order
        acts = self._mends(after, b, name)
        again = [(eid, e) for eid, e in after if e["k"] in ("enclave", "took_in", "group_formed", "stand_down", "clear", "reached_refuge")
                 and e["t"] > (tb or 0) + 287]
        later = [(eid, e) for eid, e in breaches if main and e["t"] > tb]
        if again:
            eid, e = again[0]
            who = f"{nm(e['a'])} and others" if isinstance(e.get("a"), int) else "People"
            acts.append(self.act(e["t"], "again", f"{who} shelter at {name} again, {cl(e['t'])}.", b,
                                 subject=e.get("a"), shot="exterior", eid=eid))
        elif main and not later:
            acts.append(self.act(self.upto, "empty", f"Nobody is recorded sheltering at {name} again (to {cl(self.upto)}).", b,
                                 shot="exterior"))
        for eid, e in later[:3]:
            acts.append(self.act(e["t"], "breach", f"The undead break in again, {cl(e['t'])}, with {e.get('n_inside')} "
                                 "people inside.", b, shot="cutaway", eid=eid))
        if acts:
            scenes.append(self.scene("Mended" if any(a["k"] == "restored" for a in acts) else "Again", acts))
        x, y = self.bxy(b)
        summ = (f"{outcomes.get('inside')} inside when the undead broke in, {cl(tb)}." if main else
                f"{len(pl['ev'])} recorded moments.")
        return self.record(f"place:{b}", "places", name[:1].upper() + name[1:], scenes, summ,
                           {"buildings": [b], "people": sorted(people)[:60]}, {"b": b, "x": x, "y": y}, outcomes,
                           [eid for eid, _ in evs][:200])

    def _mends(self, evs, b, name):
        """Acts for the repairs among evs: each crew that got the place whole again, with the tries that failed before it."""
        acts, failed = [], []
        for eid, e in evs:
            if e["k"] == "restore_failed":
                failed.append(e.get("why") or "")
            elif e["k"] == "restored" and len(acts) < 3:
                n = len(e.get("people") or []) - 1
                tries = ""
                if failed:
                    why = ", ".join(f"{w} ({c})" if c > 1 else w for w, c in Counter(failed).most_common())
                    tries = f" after {len(failed)} tr{'y' if len(failed) == 1 else 'ies'} that failed: {why}"
                acts.append(self.act(e["t"], "restored", f"{self.nm(e['a'])}" + (f" and {n} other{'s' if n != 1 else ''}" if n > 0 else "")
                                     + (" rehang and board" if n > 0 else " rehangs and boards") + f" the door{tries}; {name} can be held again.", b,
                                     subject=e["a"], shot="exterior", eid=eid))
                failed = []
        return acts

    # ---------------------------------------------------------------- a group
    def group(self, gid) -> dict | None:
        g = self.idx.groups.get(gid)
        if g is None:
            return None
        nm, cl = self.nm, self.clock
        if g["kind"] == "rescue":
            return self._rescue(g)
        evs = self.get([eid for eid, _, _ in g["ev"]])
        members = set(g.get("members") or ())
        bname = lambda b: self.building(b) if isinstance(b, int) and b >= 0 else "the road"   # noqa: E731
        enclaves = [(eid, e) for eid, e in evs if e["k"] == "enclave"]
        acts = []
        for eid, e in evs:
            k = e["k"]
            if k == "group_formed" and not enclaves:
                acts.append(self.act(e["t"], k, f"{nm(e['a'])} leads a group of {len(e.get('members') or [])}" +
                                     (f" at {bname(e.get('bld'))}." if isinstance(e.get("bld"), int) else "."),
                                     e.get("bld"), subject=e["a"], follow=e["a"], shot="street", eid=eid))
            elif k == "enclave" and eid == enclaves[0][0]:
                big = max(x.get("size", 0) for _, x in enclaves)
                acts.append(self.act(e["t"], k, f"{nm(e['a'])} is in charge of {e.get('size')} people at {bname(e.get('bld'))}" +
                                     (f"; it grows to {big}." if big > e.get("size", 0) else "."),
                                     e.get("bld"), subject=e["a"], follow=e["a"], shot="building", eid=eid))
            elif k == "split":
                acts.append(self.act(e["t"], k, f"{nm(e['a'])} walks out with {e.get('n')} after a falling-out with {nm(e.get('b'))}; "
                                     f"{e.get('left')} stay.", e.get("bld"), subject=e["a"], follow=e["a"], shot="building", eid=eid))
            elif k == "challenge":
                acts.append(self.act(e["t"], k, f"{nm(e['a'])} challenges {nm(e.get('b'))} for the lead" +
                                     (" and wins." if e.get("outcome") == "coup" else " and loses."), e.get("bld"), subject=e["a"],
                                     shot="building", eid=eid))
            elif k == "raid":
                acts.append(self.act(e["t"], k, f"{nm(e['a'])} leads {len(e.get('party') or [])} on a raid on {bname(e.get('bld'))}" +
                                     (f" and carries off {e['food']} rations" if e.get("food") else "") +
                                     (f"; {len(e['killed'])} of the defenders die." if e.get("killed") else "."),
                                     e.get("bld"), subject=e["a"], shot="building", eid=eid))
            elif k == "cast_out":
                acts.append(self.act(e["t"], k, f"{nm(e.get('b'))} puts {nm(e['a'])}" + ("'s household" if e.get("people") else "") + " out" +
                                     {"mouths": ": too many mouths to feed.", "the food": " over the food."}.get(e.get("why"), "."), e.get("bld"),
                                     subject=e["a"], shot="building", eid=eid))
        lead = [(eid, e) for eid, e in evs if e["k"] in ("new_leader", "succession")]
        if lead:
            why = {}
            for _, e in lead:
                why[e.get("why")] = why.get(e.get("why"), 0) + 1
            eid, e = lead[-1]
            acts.append(self.act(e["t"], "new_leader", f"The lead changes hands {len(lead)} time{'s' if len(lead) > 1 else ''} ("
                                 + ", ".join(f"{n} {w}" for w, n in sorted(why.items(), key=lambda r: -r[1])) +
                                 f"); the last to take it is {nm(e['a'])}, {cl(e['t'])}.", e.get("bld"), subject=e["a"], follow=e["a"],
                                 shot="street", eid=eid))
        end = next(((eid, e) for eid, e in evs if e["k"] == "group_end"), None)
        if end:
            acts.append(self.act(end[1]["t"], "group_end", "What is left of the group breaks up.", None, eid=end[0]))
        keep = [a for a in acts if a["k"] not in ("cast_out", "raid")] + \
            [a for a in acts if a["k"] == "raid"][:3] + [a for a in acts if a["k"] == "cast_out"][:2]
        fates = self.fates(sorted(members))
        counts = {}
        for f in fates.values():
            counts[f["status"]] = counts.get(f["status"], 0) + 1
        scenes = [self.scene("The group", keep)]
        dead = [(f["t"], p) for p, f in fates.items() if f["status"] == "dead"]
        said = {"alive": "alive", "dead": "dead", "outside": "out of the county", "unknown": "not accounted for"}
        tail = ", ".join(f"{counts[s]} {w}" for s, w in said.items() if counts.get(s))
        if dead and counts.get("dead") == len(members):
            t, p = max(dead)
            scenes.append(self.scene("What became of them", [self.act(t, "fate", f"Of the {len(members)} who were ever part of it, "
                                     f"{nm(p)} is the last to die, {cl(t)}.", None, subject=p)]))
        elif members:
            scenes.append(self.scene("What became of them", [self.act(self.upto, "fate", f"Of the {len(members)} who were ever part "
                                     f"of it, by {cl(self.upto)}: {tail}.", None)]))
        leader = g.get("a")
        place = f" at {bname(g['bld'])}" if isinstance(g.get("bld"), int) and g["bld"] >= 0 else ""
        title = f"{nm(leader)}'s {g['kind'] or 'group'}{place}"
        return self.record(f"group:{gid}", "groups", title, scenes, f"{len(members)} people over time, up to {g['size']} at once; {tail}.",
                           {"people": sorted(members)[:200], "groups": [gid]}, {"person": leader}, counts, [eid for eid, _ in evs][:200])

    def _rescue(self, g) -> dict:
        nm, cl = self.nm, self.clock
        eid0 = g["ev"][0][0]
        (_, help_), = self.get([eid0])
        lead, ppl = help_["a"], [p for p in g["people"] if p != help_["a"]]
        cohort = set(ppl) | {lead}
        fates = self.fates([lead, *ppl])
        # the members' own turning points, read from their bites, turns and deaths (site lists keep them all)
        acts = [self.act(help_["t"], "help", f"{nm(lead)} gathers {len(ppl)} people and leads them out of "
                         f"{self.building(help_.get('bld'))}.", help_.get("bld"), subject=lead, follow=lead, shot="street", eid=eid0)]
        # the leader's own next moves: getting them somewhere, and what they do about a bite
        mine = [(eid, t, k) for eid, t, k in self.idx.moments.get(lead, []) if help_["t"] <= t <= help_["t"] + 24]
        for eid, e in self.get([m[0] for m in mine]):
            c = caption(e, nm, self.building, None, self.male(lead))
            if c:
                acts.append(self.act(e["t"], e["k"], c, e.get("bld"), subject=lead, follow=lead,
                                     shot="exterior" if e["k"] == "led_out" else "cutaway", eid=eid))
        dest = next((a["bld"] for a in acts if a["k"] == "led_out"), help_.get("bld"))
        # the members' own turning points: their bites, turns and deaths, indoors or out
        harm = sorted((eid, t, k, a, b) for a in cohort for eid, t, k, b in self.idx.harm.get(a, []) if t >= help_["t"])
        got = dict(self.get([h[0] for h in harm[:400]]))
        first_night, later = [], []
        for eid, t, k, a, b in harm:
            e = got.get(eid)
            if not e:
                continue
            where = " outside" if b is None else f" at {self.building(b)}" if b != dest else ""
            if k == "bitten":
                src = e.get("zp")
                if src in cohort and src != a:
                    text = f"What had been {nm(src)} bites {nm(a)}{in_room(e)}{where}."
                elif a == lead:
                    text = f"{nm(a)} is bitten{in_room(e)}{where}."
                else:
                    continue
            elif k == "turned":
                text = f"{nm(a)} dies{in_room(e)}{where} and gets back up" + (", shut away from the others." if e.get("contained") else ".")
            else:
                if e.get("cause") == "turned":
                    continue
                text = f"{nm(a)} dies{where} ({e.get('cause')})."
            act = self.act(t, k, text, b, subject=a, shot="cutaway" if b is not None else "street", eid=eid,
                           x=None if b is not None else e.get("x"), y=None if b is not None else e.get("y"))
            if a == lead and k == "bitten" and t - help_["t"] <= 24:
                acts.append(act)                      # the leader's bite belongs to getting them out
            else:
                (first_night if t - help_["t"] < 288 else later).append(act)
        scenes = [self.scene("Out", acts)]
        if first_night:
            keep = first_night if len(first_night) <= 10 else first_night[:9] + [first_night[-1]]
            scenes.append(self.scene("The first day", keep))
        dead = [p for p, f in fates.items() if p != lead and f["status"] == "dead"]
        if later:
            keep = later if len(later) <= 4 else [later[0], later[len(later) // 2], later[-1]]
            if len(dead) == len(ppl) and fates and later:
                last = max(later, key=lambda a: a["t"])
                last = {**last, "text": f"{nm(last['subject'])}, the last of the {len(ppl)}, dies ({fates[last['subject']].get('cause')})."}
                keep = [a for a in keep if a["id"] != last["id"]] + [last]
            scenes.append(self.scene("After", keep))
        counts = {}
        for p in ppl:
            s = fates[p]["status"]
            counts[s] = counts.get(s, 0) + 1
        summ = f"All {len(ppl)} died, the last {cl(max(fates[p]['t'] for p in ppl))}." if counts.get("dead") == len(ppl) and ppl \
            else ", ".join(f"{n} {s}" for s, n in counts.items()) + f" by {cl(self.upto)}."
        title = f"The {len(ppl)} {nm(lead)} led out of {self.building(help_.get('bld'))}"
        return self.record(f"group:{g['g']}", "groups", title, scenes, summ, {"people": ppl, "leader": lead},
                           {"person": lead}, counts, [eid0] + [h[0] for h in harm][:200])

    # ---------------------------------------------------------------- the county: water first
    def county(self, topic: str) -> dict | None:
        rows = self.idx.county.get(topic) or []
        if not rows:
            return None
        if topic == "water":
            return self._water(rows)
        evs = self.get([eid for eid, _, _ in rows])
        acts = []
        for eid, e in evs[:12]:
            note = e.get("note") or e["k"].replace("_", " ")
            acts.append(self.act(e["t"], e["k"], note[:1].upper() + note[1:] + ".", e.get("bld"), shot="county", eid=eid))
        return self.record(f"county:{topic}", "county", TOPIC_TITLE.get(topic, topic), [self.scene(TOPIC_TITLE.get(topic, topic), acts)],
                           f"{len(rows)} recorded changes.", {}, {"county": True}, {}, [eid for eid, _ in evs])

    def _water(self, rows) -> dict:
        nm, cl = self.nm, self.clock
        evs = self.get([eid for eid, _, _ in rows])
        plant = next((e.get("bld") for _, e in evs if isinstance(e.get("bld"), int)), self.util.get("plant"))
        ops = list(self.util.get("operators") or [])
        offs = [(eid, e) for eid, e in evs if e["k"] == "plant_off"]
        outs = [(eid, e) for eid, e in evs if e["k"] == "water_out"]
        backs = [(eid, e) for eid, e in evs if e["k"] == "water_back"]
        scenes = []
        if offs:
            eid, e = offs[0]
            first_out = outs[0][1]["t"] if outs else None
            stops = [o for o in offs if first_out is None or o[1]["t"] < first_out]
            acts = [self.act(e["t"], "plant_off", f"The water plant stops: {e.get('why')}.", plant, shot="exterior", eid=eid)]
            if len(stops) > 1:
                acts.append(self.act(stops[-1][1]["t"], "plant_off", f"It stops and starts {len(stops)} times by {cl(stops[-1][1]['t'])}; "
                                     "the water towers carry the town through each stoppage.", plant, shot="exterior"))
            scenes.append(self.scene("The plant falters", acts))
        for j, (eid, e) in enumerate(outs):
            back = next(((bid, b) for bid, b in backs if b["t"] > e["t"]), None)
            acts = [self.act(e["t"], "water_out", f"The towers run dry: water pressure in town fails "
                             f"{'(' + e['note'].split('(', 1)[1] if '(' in (e.get('note') or '') else ''}.", plant, shot="neighborhood", eid=eid)]
            if j == 0:
                acts.append(self.act(e["t"], "mains", "Only buildings on the town mains lose it: homes with their own wells, by the "
                                     "lake or the creek keep water, and country pumps run while their power holds.", plant,
                                     shot="neighborhood", eid=eid))
                fates = self.fates(ops) if ops else {}
                gone = sorted((f["t"], p) for p, f in fates.items() if f.get("status") == "dead" and f["t"] <= e["t"])
                if gone:
                    acts.append(self.act(e["t"], "operators", f"{len(gone)} of the plant's {len(ops)} operators are already dead: "
                                         + ", ".join(nm(p) for _, p in gone) + ".", plant, shot="exterior", eid=eid))
            if back:
                h = (back[1]["t"] - e["t"]) * 5 / 60
                acts.append(self.act(back[1]["t"], "water_back", f"The plant runs again, and the taps come back {h:.0f} hours later.",
                                     plant, shot="neighborhood", eid=back[0]))
            t_told = back[1]["t"] if back else e["t"]
            if j == 0:                                # operators lost while the taps were dry
                fates = self.fates(ops) if ops else {}
                for p in ops:
                    f = fates.get(p, {})
                    if f.get("status") == "dead" and e["t"] < f["t"] <= t_told:
                        acts.append(self.act(f["t"], "operator", f"{nm(p)}, one of the plant's {len(ops)} operators, dies "
                                             f"({f.get('cause')}).", f.get("bld"), subject=p, shot="street"))
            scenes.append(self.scene("The taps" if j == 0 else "Again", acts))
            # between the outages: the stop for want of staff, with the operators' fates
            if j == 0 and len(outs) > 1:
                staff = [(oid, o) for oid, o in offs if "nobody" in (o.get("why") or "") and e["t"] < o["t"] <= outs[1][1]["t"]]
                fates = self.fates(ops) if ops else {}
                acts = []
                for p in sorted(ops, key=lambda p: fates.get(p, {}).get("t") or 1e12):
                    f = fates.get(p, {})
                    if f.get("t") is not None and f["t"] <= t_told:
                        continue                      # told with the first outage
                    if f.get("status") == "dead":
                        acts.append(self.act(f["t"], "operator", f"{nm(p)}, one of the plant's {len(ops)} operators, dies ({f.get('cause')}).",
                                             f.get("bld"), subject=p, shot="street"))
                    elif f.get("status") == "outside":
                        acts.append(self.act(f["t"], "operator", f"{nm(p)}, an operator, gets out of the county.", None, subject=p))
                if staff:
                    oid, o = staff[0]
                    acts.append(self.act(o["t"], "plant_off", "The plant stops again, this time because nobody is left to run it.",
                                         plant, shot="exterior", eid=oid))
                scenes.append(self.scene("The operators", acts[-7:]))
        x, y = self.bxy(plant) if isinstance(plant, int) else (None, None)
        summary = (f"Pressure failed {cl(outs[0][1]['t'])}" + (f", came back, and failed for good {cl(outs[-1][1]['t'])}" if len(outs) > 1 else "")
                   + "." if outs else "The town's water held.")
        return self.record("county:water", "county", TOPIC_TITLE["water"], scenes, summary,
                           {"buildings": [plant] if isinstance(plant, int) else [], "people": ops},
                           {"b": plant, "x": x, "y": y}, {"outages": len(outs), "stoppages": len(offs)}, [eid for eid, _ in evs])
