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
    out = {"status": "unknown", "t": None}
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
    when = clock(t) if t is not None else ""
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
