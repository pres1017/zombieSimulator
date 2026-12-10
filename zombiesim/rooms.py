"""Rooms inside buildings, and who is in which (the `interiors:` block). Phase 1: rooms you can see.

The sim's buildings are floors, and a floor is one space: everyone on it is in the same fight. This
module gives each floor rooms (a house has a living room, a kitchen, bedrooms and a bathroom; a school
classrooms off a hallway, a gym and a cafeteria; a church its nave and a back office) and places the
living and the dead in them by what they are doing:

  - locked away, or shut in by their own choice: a room with a lock (a bathroom, a storeroom, a cell)
  - asleep, or lying down with a fever (know.py): a bedroom (their own, at home), a ward, a bunk room;
    whoever sits with them is in there too
  - hiding: the smallest room that locks
  - fighting, freezing, going up to one: where the dead are
  - a crowd at a refuge (refuge.py): the biggest room
  - at work: the rooms people work in; at home, awake: the kitchen at mealtimes, else the living room
  - the dead come in by the front (the hall, the sales floor), get up where the person they were
    died, and go after the rooms with people in them

Nothing here changes what happens: no dice are thrown (choices are hashed from who and where), and no
state the rest of the sim reads is touched. With interiors.enabled=false a run is exactly as before;
with it on, the outcome is the same and the frames and some events also say which room.

Layouts are made from the building's type, floor count and (for homes) how many live there, so the
viewer makes the same ones (`layout`). Rooms are rectangles on a 0-1 square: x along the street front,
y from the front (0) to the back (1); the viewer stretches them over the building's footprint.
"""
from __future__ import annotations

import math

import numpy as np

from .constants import (A_APPROACH, A_BUNKER, A_FIGHT, A_FLEE, A_FREEZE, A_HELP, A_HIDE, A_ISOLATE, A_ROUTINE,
                        B_APARTMENT, B_BUNKER, B_CABIN, B_CHURCH, B_CLINIC, B_DEPOT, B_DOCK, B_FACTORY, B_FARMHOUSE,
                        B_FIRE, B_GAS, B_GROCERY, B_GUNSHOP, B_HOSPITAL, B_HOUSE, B_MOTEL, B_NURSING, B_OFFICE,
                        B_PHARMACY, B_RADIO, B_RESTAURANT, B_SCHOOL, B_SHED, B_SHERIFF, B_STORE, M_INSIDE)

# a room: name, weight (its share of the floor), and flags
#   hub  the way in and through (the dead come in here)    lock  a door that locks
#   bed  somewhere to lie down                             big   where a crowd goes
#   work where the people who work here are                home  the family's day room
#   meal the kitchen
HUB, LOCK, BED, BIG, WORK, HOME, MEAL = 1, 2, 4, 8, 16, 32, 64
CORRIDOR = {"hallway", "corridor", "landing", "walkway"}


def _r(name, w, *flags):
    f = 0
    for x in flags:
        f |= x
    return (name, float(w), f)


def _home_floors(floors: int, residents: int, cabin: bool = False, farm: bool = False) -> list:
    beds = 1 if cabin or residents <= 2 else min(4, 1 + math.ceil((residents - 2) / 2))
    names = ["bedroom"] if beds == 1 else ["main bedroom"] + [f"{w} bedroom" for w in ("back", "small", "spare")][:beds - 1]
    bedrooms = [_r(n, 2.2 if k == 0 else 1.8, BED, LOCK) for k, n in enumerate(names)]
    day = [_r("living room", 3.2, HUB, HOME, BIG), _r("kitchen", 2.2, MEAL, HOME)]
    if farm:
        day.append(_r("mudroom", 0.9))
    if floors <= 1 or cabin:
        return [day + bedrooms + [_r("bathroom", 1.0, LOCK)]]
    up = [_r("landing", 1.0, HUB)] + bedrooms + [_r("bathroom", 1.0, LOCK)]
    return [day + [_r("half bath", 0.7, LOCK)], up] + [[_r("attic", 1.0, LOCK)]] * (floors - 2)


def _spec(btype: int, floors: int, cap: int, residents: int) -> list:
    """The rooms on each floor, before they are laid out."""
    floors = max(1, int(floors))
    if btype in (B_HOUSE, B_FARMHOUSE, B_CABIN):
        return _home_floors(floors, residents, cabin=btype == B_CABIN, farm=btype == B_FARMHOUSE)
    if btype == B_APARTMENT:
        per = max(2, min(8, round(max(cap, 4) / floors / 3)))
        return [[_r("hallway", 1.5, HUB, BIG)] + [_r(f"apartment {f + 1}{'ABCDEFGH'[k]}", 2.0, BED, LOCK, HOME, MEAL)
                                                  for k in range(per)] + [_r("stairwell", 0.6, LOCK)] for f in range(floors)]
    if btype == B_MOTEL:
        per = max(3, min(12, round(max(cap, 6) / floors / 2)))
        out = []
        for f in range(floors):
            rooms = [_r("walkway", 1.2, HUB)] + [_r(f"room {(f + 1) * 100 + k + 1}", 1.2, BED, LOCK) for k in range(per)]
            if f == 0:
                rooms.insert(1, _r("front office", 1.5, WORK, BIG))
            out.append(rooms)
        return out
    if btype == B_NURSING:
        out = []
        for f in range(floors):
            rooms = [_r("corridor", 1.5, HUB)] + [_r(f"resident room {k + 1}", 1.2, BED, LOCK) for k in range(6)]
            rooms += [_r("dining room", 2.5, BIG, MEAL), _r("nurses' station", 1.0, WORK)] if f == 0 else [_r("day room", 2.0, BIG)]
            out.append(rooms)
        return out
    if btype == B_HOSPITAL:
        out = [[_r("corridor", 1.5, HUB), _r("emergency room", 3.0, WORK, BIG, BED), _r("waiting room", 2.0, BIG),
                _r("ward A", 2.5, BED, WORK), _r("pharmacy", 1.0, LOCK, WORK), _r("supply room", 0.8, LOCK)]]
        for f in range(1, floors):
            out.append([_r("corridor", 1.5, HUB), _r(f"ward {'BCDEFGH'[(f - 1) % 7]}", 2.5, BED, WORK, BIG),
                        _r("operating room" if f == 1 else "patient rooms", 2.0, BED, WORK), _r("nurses' station", 1.0, WORK),
                        _r("linen room", 0.7, LOCK)])
        return out
    if btype == B_CLINIC:
        return [[_r("waiting room", 2.5, HUB, BIG), _r("exam room 1", 1.0, BED, WORK, LOCK), _r("exam room 2", 1.0, BED, WORK, LOCK),
                 _r("office", 1.0, WORK, LOCK), _r("restroom", 0.6, LOCK)]] + \
            [[_r("hallway", 1.0, HUB), _r("offices", 2.0, WORK), _r("storage", 1.0, LOCK)]] * (floors - 1)
    if btype == B_SCHOOL:
        out = [[_r("hallway", 1.6, HUB), _r("gym", 4.0, BIG), _r("cafeteria", 3.0, BIG, MEAL), _r("front office", 1.2, WORK, LOCK),
                _r("classroom 1", 1.5, WORK), _r("classroom 2", 1.5, WORK), _r("nurse's office", 0.8, BED, LOCK),
                _r("janitor's closet", 0.5, LOCK)]]
        for f in range(1, floors):
            out.append([_r("hallway", 1.6, HUB)] + [_r(f"classroom {f * 10 + k + 1}", 1.5, WORK) for k in range(6)]
                       + [_r("restroom", 0.6, LOCK)])
        return out
    if btype == B_CHURCH:
        return [[_r("nave", 5.0, HUB, BIG), _r("fellowship hall", 3.0, BIG, MEAL), _r("pastor's office", 1.0, WORK, LOCK),
                 _r("vestry", 0.8, LOCK)]] + [[_r("choir loft", 1.0, HUB), _r("classrooms", 2.0)]] * (floors - 1)
    if btype in (B_GROCERY, B_STORE, B_PHARMACY, B_GUNSHOP, B_GAS):
        first = {B_GROCERY: "shop floor", B_STORE: "sales floor", B_PHARMACY: "shop floor", B_GUNSHOP: "showroom",
                 B_GAS: "store"}[btype]
        rooms = [_r(first, 5.0, HUB, BIG, WORK), _r("stockroom", 2.0, LOCK, WORK), _r("office", 1.0, LOCK, WORK),
                 _r("restroom", 0.6, LOCK)]
        if btype == B_PHARMACY:
            rooms.insert(1, _r("dispensary", 1.2, LOCK, WORK))
        if btype == B_GUNSHOP:
            rooms.insert(1, _r("gun vault", 0.8, LOCK))
        if btype == B_GROCERY:
            rooms.insert(2, _r("walk-in cooler", 0.8, LOCK))
        return [rooms] + [[_r("landing", 1.0, HUB), _r("storage", 2.0, LOCK), _r("apartment upstairs", 2.0, BED, HOME, MEAL)]] * (floors - 1)
    if btype == B_RESTAURANT:
        return [[_r("dining room", 4.0, HUB, BIG), _r("kitchen", 2.5, WORK, MEAL), _r("walk-in cooler", 0.8, LOCK),
                 _r("office", 0.8, LOCK, WORK), _r("restroom", 0.6, LOCK)]] + [[_r("storage", 1.0, HUB, LOCK)]] * (floors - 1)
    if btype == B_OFFICE:
        out = []
        for f in range(floors):
            out.append([_r("lobby" if f == 0 else "hallway", 1.5, HUB, BIG if f == 0 else 0), _r("offices", 3.0, WORK),
                        _r("conference room", 1.5, BIG), _r("break room", 1.0, MEAL), _r("supply closet", 0.5, LOCK)])
        return out
    if btype in (B_FACTORY, B_DEPOT):
        return [[_r("factory floor" if btype == B_FACTORY else "warehouse", 6.0, HUB, BIG, WORK), _r("loading dock", 2.0, WORK),
                 _r("office", 1.0, WORK, LOCK), _r("break room", 1.0, MEAL), _r("tool crib" if btype == B_FACTORY else "cold store", 0.7, LOCK)]] + \
            [[_r("mezzanine", 1.0, HUB), _r("offices", 1.0, WORK, LOCK)]] * (floors - 1)
    if btype == B_SHERIFF:
        return [[_r("front desk", 2.0, HUB, BIG), _r("offices", 2.0, WORK), _r("holding cells", 1.5, LOCK, BED),
                 _r("armory", 0.8, LOCK), _r("break room", 1.0, MEAL)]] + [[_r("hallway", 1.0, HUB), _r("offices", 2.0, WORK)]] * (floors - 1)
    if btype == B_FIRE:
        return [[_r("apparatus bay", 5.0, HUB, BIG, WORK), _r("bunk room", 2.0, BED, LOCK), _r("kitchen", 1.5, MEAL),
                 _r("office", 0.8, WORK, LOCK)]] + [[_r("bunk room", 2.0, HUB, BED)]] * (floors - 1)
    if btype == B_RADIO:
        return [[_r("lobby", 1.5, HUB, BIG), _r("studio", 1.5, WORK, LOCK), _r("transmitter room", 1.2, LOCK, WORK),
                 _r("office", 1.0, WORK)]] + [[_r("hallway", 1.0, HUB), _r("offices", 2.0, WORK)]] * (floors - 1)
    if btype == B_BUNKER:
        return [[_r("bunker", 1.0, HUB, BED, LOCK, BIG)]]
    if btype == B_SHED:
        return [[_r("shed", 1.0, HUB, LOCK)]]
    if btype == B_DOCK:
        return [[_r("boathouse", 1.0, HUB, BIG)]]
    return [[_r("main room", 3.0, HUB, BIG, WORK), _r("back room", 1.0, LOCK, BED)]] * floors


def _pack(rooms: list) -> list:
    """Lay a floor's rooms out as rectangles on the unit square. A hallway runs across the middle with
    rooms on both sides (the front row and the back row); a hub room (a living room, a shop floor) sits
    at the front with the others. Each row's rooms get widths by weight."""
    hub = rooms[0]
    rest = rooms[1:]
    out = []
    if hub[0] in CORRIDOR and rest:
        front, back = [], []
        wf = wb = 0.0
        for r in rest:                     # balance the two sides
            if wf <= wb:
                front.append(r); wf += r[1]
            else:
                back.append(r); wb += r[1]
        cd = 0.18 if len(rest) > 2 else 0.24
        tot = wf + wb
        hf = (1 - cd) * wf / tot
        if not back:
            hf = 1 - cd
        rows = [(front, 0.0, hf), (None, hf, hf + cd), (back, hf + cd, 1.0)]
    else:
        rows_r = [hub] + rest
        tot = sum(r[1] for r in rows_r)
        if len(rows_r) <= 3:
            rows = [(rows_r, 0.0, 1.0)]
        else:
            front, acc = [hub], hub[1]
            k = 1
            while k < len(rows_r) - 1 and acc + rows_r[k][1] <= tot / 2 + 1e-9:
                front.append(rows_r[k]); acc += rows_r[k][1]; k += 1
            back = rows_r[k:]
            rows = [(front, 0.0, acc / tot), (back, acc / tot, 1.0)]
    for row, y0, y1 in rows:
        if row is None:
            out.append((hub, 0.0, y0, 1.0, y1))
            continue
        if not row:
            continue
        s = sum(r[1] for r in row)
        x = 0.0
        for r in row:
            w = r[1] / s
            out.append((r, x, y0, x + w, y1))
            x += w
    # back in the spec's order, so a room's index is the same whatever the geometry
    order = {id(r): k for k, r in enumerate(rooms)}
    out.sort(key=lambda t: order[id(t[0])])
    return [{"name": r[0], "flags": r[2], "rect": [round(x0, 4), round(y0, 4), round(x1, 4), round(y1, 4)]}
            for r, x0, y0, x1, y1 in out]


def layout(btype: int, floors: int, cap: int, residents: int) -> list:
    """Every floor's rooms: [{name, flags, rect}] per floor, ground first. The same for the same inputs."""
    return [_pack(f) for f in _spec(int(btype), int(floors), int(cap), int(residents))]


def _h(*xs) -> int:
    """A fixed hash: the same people in the same place get the same room, without the sim's dice."""
    v = 2166136261
    for x in xs:
        v = ((v ^ (int(x) & 0xFFFFFFFF)) * 16777619) & 0xFFFFFFFF
    return v


class Interiors:
    def __init__(self, sim):
        self.sim = sim
        H, Z = sim.H, sim.Z
        self.h = np.full(H.n, -1, np.int16)            # room of each person (on their floor), -1 outside
        self.z = np.full(Z.cap, -1, np.int16)          # room of each of the dead
        self._key = np.full(H.n, -1, np.int64)
        self._zkey = np.full(Z.cap, -1, np.int64)
        self._lay: dict[int, list] = {}
        self._res = None

    @property
    def on(self) -> bool:
        return bool(self.sim.cfg.get("interiors", {}).get("enabled", False))

    # ------------------------------------------------------------ layouts
    def residents(self) -> np.ndarray:
        if self._res is None:
            H = self.sim.H
            hm = H.home[H.home >= 0]
            self._res = np.bincount(hm, minlength=self.sim.world.n_b)
        return self._res

    def rooms(self, b: int, floor: int) -> list:
        lay = self._lay.get(b)
        if lay is None:
            wb = self.sim.world.b
            lay = self._lay[b] = layout(int(wb["type"][b]), int(wb["floors"][b]), int(wb["cap"][b]), int(self.residents()[b]))
        return lay[min(max(0, int(floor)), len(lay) - 1)]

    def name(self, b: int, floor: int, room: int) -> str | None:
        if b < 0 or room < 0:
            return None
        rs = self.rooms(b, floor)
        return rs[room]["name"] if room < len(rs) else None

    def room_of(self, p: int) -> str | None:
        """The name of the room person p is in (for an event), or None."""
        H = self.sim.H
        if H.mode[p] != M_INSIDE or H.b[p] < 0:
            return None
        return self.name(int(H.b[p]), int(H.floor[p]), int(self.h[p]))

    def lock_room(self, b: int, floor: int) -> str | None:
        """The room someone is shut in on this floor: the smallest that locks."""
        if b < 0:
            return None
        rs = self.rooms(b, floor)
        k = self._pick(rs, LOCK, 0, prefer_small=True)
        return rs[k]["name"] if k >= 0 else None

    def _pick(self, rs: list, flag: int, salt: int, prefer_small: bool = False) -> int:
        idx = [k for k, r in enumerate(rs) if r["flags"] & flag]
        if not idx:
            return -1
        if prefer_small:
            area = lambda k: (rs[k]["rect"][2] - rs[k]["rect"][0]) * (rs[k]["rect"][3] - rs[k]["rect"][1])  # noqa: E731
            return min(idx, key=lambda k: (area(k), k))
        return idx[salt % len(idx)]

    def _bedroom(self, p: int, b: int, rs: list) -> int:
        """At home, their own bed: the couple in the first bedroom, the others shared out."""
        H = self.sim.H
        beds = [k for k, r in enumerate(rs) if r["flags"] & BED]
        if not beds:
            return -1
        flats = [k for k in beds if rs[k]["flags"] & HOME]
        if flats:                                  # an apartment block: the family's own flat
            return flats[_h(H.hh[p], b) % len(flats)]
        if H.home[p] == b:
            mem = sorted(int(m) for m in H.hh_members[H.hh[p]])
            adults = [m for m in mem if H.age[m] >= 18][:2]
            if p in adults or len(beds) == 1:
                return beds[0]
            kids = [m for m in mem if m not in adults]
            k = kids.index(p) if p in kids else 0
            return beds[1 + (k // 2) % (len(beds) - 1)]
        return beds[_h(H.hh[p], b) % len(beds)]     # a family sleeps in one room away from home

    def _place(self, p: int, b: int, fl: int, act: int, asleep: bool, zfloor: int, hour: int) -> int:
        sim = self.sim
        H = sim.H
        rs = self.rooms(b, fl)
        n = len(rs)
        if n <= 1:
            return 0
        kn = sim.know
        if sim.actions.isolated[p] or act == A_ISOLATE:
            k = self._pick(rs, LOCK, _h(b, fl), prefer_small=True)
            return k if k >= 0 else 0
        if kn.on and (p in kn.fever):
            k = self._bedroom(p, b, rs)
            return k if k >= 0 else 0
        if kn.on and p in kn.carer:
            q = kn.carer[p]
            if H.b[q] == b and H.floor[q] == fl and self.h[q] >= 0:
                return int(self.h[q])
        if zfloor >= 0 and act in (A_FIGHT, A_APPROACH, A_FREEZE, A_HELP, A_FLEE):
            return zfloor
        if act in (A_HIDE, A_BUNKER):
            k = self._pick(rs, LOCK, _h(p, b), prefer_small=True)
            return k if k >= 0 else 0
        if asleep:
            k = self._bedroom(p, b, rs)
            return k if k >= 0 else 0
        if sim.refuge.on and b in sim.refuge.places:
            k = self._pick(rs, BIG, 0)
            return k if k >= 0 else 0
        if H.home[p] == b:
            fam = _h(H.hh[p], b)
            if hour in (7, 12, 18, 19):
                k = self._pick(rs, MEAL, fam)
                if k >= 0:
                    return k
            if (H.age[p] < 13 or H.dependent[p]) and hour >= 20:
                k = self._bedroom(p, b, rs)
                if k >= 0:
                    return k
            k = self._pick(rs, HOME, fam)
            return k if k >= 0 else 0
        if act == A_ROUTINE and H.work[p] == b:
            k = self._pick(rs, WORK, _h(p, b))
            return k if k >= 0 else 0
        if hour in (7, 12, 18):
            k = self._pick(rs, MEAL, 0)
            if k >= 0:
                return k
        # somewhere public: the big rooms first, else anywhere that doesn't lock
        k = self._pick(rs, BIG, _h(p, b))
        if k >= 0:
            return k
        open_ = [i for i, r in enumerate(rs) if not r["flags"] & LOCK]
        return open_[_h(p, b) % len(open_)] if open_ else 0

    # ------------------------------------------------------------ every tick
    def tick(self) -> None:
        sim = self.sim
        H, Z = sim.H, sim.Z
        n = Z.n
        # the dead first: in at the front, up where they died
        zin = np.flatnonzero(Z.alive[:n] & (Z.b[:n] >= 0))
        gone = np.flatnonzero((self.z[:n] >= 0) & ~(Z.alive[:n] & (Z.b[:n] >= 0)))
        self.z[gone] = -1
        self._zkey[gone] = -1
        zkey = Z.b[zin].astype(np.int64) * 64 + Z.floor[zin]
        for z in zin[zkey != self._zkey[zin]].tolist():
            b, fl = int(Z.b[z]), int(Z.floor[z])
            p = int(Z.person[z])
            if self._zkey[z] < 0 and sim.tick - int(Z.turned_tick[z]) <= 1 and p >= 0 and self.h[p] >= 0:
                self.z[z] = self.h[p]                  # got up where they lay
            else:
                self.z[z] = max(0, self._pick(self.rooms(b, fl), HUB, 0))
        self._zkey[zin] = zkey
        # the people
        inside = H.alive & (H.mode == M_INSIDE) & (H.b >= 0)
        self.h[~inside] = -1
        self._key[~inside] = -1
        ids = np.flatnonzero(inside)
        if not len(ids):
            return
        hour = int(sim.hour)
        pkey = H.b[ids].astype(np.int64) * 64 + H.floor[ids]
        # floors with both the living and the dead on them, and the room the dead are in (the first one's)
        zroom = {}
        both = np.zeros(0, np.int64)
        if len(zin):
            both = np.intersect1d(zkey, pkey)
            if len(both):
                sel = np.isin(zkey, both)
                uk, first = np.unique(zkey[sel], return_index=True)
                zs = zin[sel]
                zroom = {int(k): int(self.z[zs[f]]) for k, f in zip(uk, first)}
        kn = sim.know
        flag = np.zeros(H.n, np.int64)
        if kn.on:
            for p in kn.fever:
                flag[p] = 1
            for p in kn.carer:
                flag[p] = 2
        flag[np.asarray(sim.actions.isolated, bool)] = 3
        zf = np.isin(pkey, both).astype(np.int64) if len(both) else np.zeros(len(ids), np.int64)
        meal = 1 if hour in (7, 12, 18, 19) else 2 if hour >= 20 else 0
        key = ((((pkey * 64 + H.action[ids]) * 2 + H.asleep[ids]) * 8 + flag[ids] * 2 + zf) * 4 + meal)
        for p, k in zip(ids[key != self._key[ids]].tolist(), pkey[key != self._key[ids]].tolist()):
            self.h[p] = self._place(p, k // 64, k % 64, int(H.action[p]), bool(H.asleep[p]), zroom.get(k, -1), hour)
        self._key[ids] = key
        # the dead go for the room where most of the people on their floor are (not through a locked door),
        # a room every few ticks rather than every tick
        if len(both) and (sim.tick % 3 == 0):
            iso = np.asarray(sim.actions.isolated, bool)
            selp = np.isin(pkey, both)
            qs, qk = ids[selp], pkey[selp]
            o = np.argsort(qk, kind="stable")
            qs, qk = qs[o], qk[o]
            selz = np.isin(zkey, both)
            zs2, zk2 = zin[selz], zkey[selz]
            oz = np.argsort(zk2, kind="stable")
            zs2, zk2 = zs2[oz], zk2[oz]
            for k in both.tolist():
                b, fl = k // 64, k % 64
                rs = self.rooms(b, fl)
                cnt = {}
                lo, hi = np.searchsorted(qk, k, "left"), np.searchsorted(qk, k, "right")
                for q in qs[lo:hi].tolist():
                    r = int(self.h[q])
                    if r >= 0 and not (iso[q] and rs[r]["flags"] & LOCK):
                        cnt[r] = cnt.get(r, 0) + 1
                if cnt:
                    best = max(cnt, key=lambda r: (cnt[r], -r))
                    lo, hi = np.searchsorted(zk2, k, "left"), np.searchsorted(zk2, k, "right")
                    self.z[zs2[lo:hi]] = best

    def gather(self, people: list, zs) -> None:
        """A fight indoors: whoever is in it is in the room with the dead (combat.fight)."""
        sim = self.sim
        H = sim.H
        zs = [int(z) for z in zs]
        if not zs or not people:
            return
        r = int(self.z[zs[0]])
        if r < 0:
            return
        for p in people:
            if not sim.actions.isolated[p] and H.action[p] not in (A_HIDE, A_BUNKER, A_ISOLATE):
                self.h[p] = r
