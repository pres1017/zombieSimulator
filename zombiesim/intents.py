"""Intentions and bonds: what people set out to do for others, and what they owe.

Errands. Every six hours each building with people in it is checked: if the
water or food per head is about to run out, or someone's insulin is, the most
able person there is sent to fetch it. An errand has a start (`errand`), an
end (`errand_end`: back, back empty-handed, gave up, died, left) and a reason
(the building, who it is for, how many days were left). While out, the runner
keeps going unless the dead are right there; once it's quiet again they are
put back on course, so an errand ends one way or another within 1.5 days.

Debts. Being taken in, found as a lost child, led out, treated or brought
medicine puts you in someone's debt (`owe`). Guilt comes from turning someone
away, or leaving them behind, who then dies within a day (`guilt`). Both feed
`sacrifice()`, which other rules use to decide who risks themselves for whom
(holding a door, waiting for the slowest).

Bonds (trust of 7+ one way and 6+ back, between people who aren't family) live in
`Social.bonds`; a bonded partner's death is logged as `grief`.
"""
from __future__ import annotations

import math

import numpy as np

from .constants import A_ERRAND, A_ISOLATE, A_STAY, M_ESCAPED, M_INSIDE, M_VEHICLE, M_WALK

ERRAND_DAYS = 1.5           # an errand that takes longer than this is given up
WATER_LOW = 1.5             # days of water per head that start a water run
FOOD_LOW = 2.0
MEDS_LOW = 3.0


class Intents:
    def __init__(self, sim):
        self.sim = sim
        self.of: dict[int, dict] = {}            # runner -> errand
        self.overdue: dict[int, tuple] = {}      # gave up and heading home: (base, tick, who was waiting)
        self.busy: dict[tuple, int] = {}         # (base building, what) -> runner
        self.next_id = 1
        self.debt: dict[int, dict] = {}          # debtor -> {creditor: (tick, why)}
        self.guilt: dict[int, tuple] = {}        # person -> (tick, about whom, why)
        self.shut_out: dict[int, tuple] = {}     # person -> (tick, by whom, why): for guilt if they die
        self.counts = {"errands": 0, "back": 0}

    # ------------------------------------------------------------ every tick
    def step(self) -> None:
        t = self.sim.tick
        if t % 6 == 2 and self.of:
            self._watch()
        if t % 72 == 41:
            self._plan()

    # ------------------------------------------------------------ debts and guilt
    def owe(self, debtor: int, creditor: int, why: str) -> None:
        if debtor == creditor or debtor < 0 or creditor < 0:
            return
        if self.sim.H.hh[debtor] == self.sim.H.hh[creditor]:
            return                       # family doesn't keep score
        d = self.debt.setdefault(int(debtor), {})
        if creditor not in d:
            self.sim.log.ev("owe", a=int(debtor), b=int(creditor), why=why)
        d[int(creditor)] = (self.sim.tick, why)

    def owes(self, debtor: int, creditor: int) -> bool:
        return creditor in self.debt.get(debtor, {})

    def left_out(self, p: int, by: int, why: str) -> None:
        """p was turned away or left behind by `by`: if p dies soon, `by` carries it."""
        if by >= 0 and by != p:
            self.shut_out[int(p)] = (self.sim.tick, int(by), why)

    def sacrifice(self, i: int, for_whom=()) -> float:
        """0-10: how far i would go for these people (compassion, family, bonds, debts, guilt)."""
        sim = self.sim
        H = sim.H
        s = float(H.compassion[i]) * 0.6
        bonds = sim.social.bonds.get(i, ())
        debts = self.debt.get(i, {})
        for p in for_whom:
            if H.hh[p] == H.hh[i]:
                s += 3.0 if H.dependent[p] else 1.5
            if p in bonds:
                s += 2.0
            if p in debts:
                s += 1.5
        g = self.guilt.get(i)
        if g is not None and sim.tick - g[0] < 10 * sim.ticks_per_day:
            s += 2.0
        return min(10.0, s)

    def on_death(self, p: int) -> None:
        sim = self.sim
        if p in self.of:
            self.close(p, "died")
        so = self.shut_out.pop(p, None)
        if so is not None and sim.tick - so[0] < sim.ticks_per_day and sim.H.alive[so[1]] and sim.H.compassion[so[1]] >= 4:
            self.guilt[so[1]] = (sim.tick, p, so[2])
            sim.log.ev("guilt", a=so[1], b=p, why=so[2])
        for q in sorted(sim.social.bonds.get(p, ())) if not sim.news.on else ():    # news.py: grief waits for word; sorted: the log's order
            if sim.H.alive[q]:
                sim.log.ev("grief", a=int(q), b=int(p))
                sim.H.fear[q] = min(10.0, float(sim.H.fear[q]) + 2.0)

    # ------------------------------------------------------------ errands
    def _able(self, ppl, exclude=()) -> list:
        sim = self.sim
        H = sim.H
        return [p for p in ppl if not H.dependent[p] and 16 <= H.age[p] <= 70 and H.mobile[p]
                and not (H.infected[p] and H.knows_bitten[p]) and p not in self.of and float(H.injury[p]) < 4
                and not sim.actions.isolated[p] and H.action[p] != A_ISOLATE and p not in exclude and H.aware[p]]

    def _plan(self) -> None:
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        nb = sim.world.n_b
        ins = np.flatnonzero(H.alive & (H.mode == M_INSIDE) & (H.b >= 0) & H.aware)
        if len(ins) == 0:
            return
        b = H.b[ins]
        heads = np.bincount(b, minlength=nb).astype(np.float64)
        wdays = (wb["water"] + np.bincount(b, weights=H.water[ins], minlength=nb)) / np.maximum(heads, 1)
        fdays = (wb["food"] + np.bincount(b, weights=H.food[ins], minlength=nb)) / np.maximum(heads, 1)
        short = np.flatnonzero((heads >= 2) & ((wdays < WATER_LOW) | (fdays < FOOD_LOW)))
        sim.rng.shuffle(short)
        for bb in short[:400]:
            bb = int(bb)
            for what in ("water", "food"):
                if (bb, what) in self.busy:
                    continue
                if what == "water" and (wdays[bb] >= WATER_LOW or sim.has_water(bb)):
                    continue
                if what == "food" and fdays[bb] >= FOOD_LOW:
                    continue
                ppl = sim.people_in(bb)
                able = self._able(ppl)
                if not able:
                    continue
                runner = max(able, key=lambda p: float(H.fitness[p]) + 0.6 * float(H.nerve[p]) +
                             0.3 * float(H.compassion[p]) + float(sim.rng.random()))
                src = sim.find_supplies(runner, water=(what == "water"))
                if src < 0 or src == bb:
                    continue
                left = wdays[bb] if what == "water" else fdays[bb]
                self.open(runner, what, bb, src, ppl, left=float(left))
        # someone's medicine runs out: family or a group-mate goes for it
        sick = np.flatnonzero(H.alive & H.chronic & (H.chronic_days < MEDS_LOW) & (H.mode == M_INSIDE) & (H.b >= 0))
        for p in sick[:200]:
            p = int(p)
            bb = int(H.b[p])
            if (bb, ("meds", p)) in self.busy or wb["chronic"][bb] > 1:
                continue
            ppl = sim.people_in(bb)
            close = [q for q in ppl if q != p and (H.hh[q] == H.hh[p] or (H.group[q] >= 0 and H.group[q] == H.group[p]))]
            able = self._able(close)
            if not able:
                continue
            runner = max(able, key=lambda q: (2.0 if H.hh[q] == H.hh[p] else 0.0) + float(H.fitness[q]) +
                         0.5 * float(H.nerve[q]) + float(sim.rng.random()))
            src = sim.find_supplies(runner, meds=True)
            if src < 0 or src == bb:
                continue
            self.open(runner, ("meds", p), bb, src, [p], left=float(H.chronic_days[p]), patient=p)

    def open(self, p: int, what, base: int, src: int, for_people, left: float, patient: int = -1,
             offer=None, partner: int = -1, extra: dict | None = None, walk: bool = False) -> None:
        sim = self.sim
        H = sim.H
        kind = what if isinstance(what, str) else what[0]
        g = sim.social.groups.get(int(H.group[p]))
        sent_by = g.leader if g is not None and g.leader != p and H.b[g.leader] == base and H.alive[g.leader] else -1
        e = {"id": self.next_id, "what": kind, "key": what, "base": base, "src": src, "for": [int(q) for q in for_people if q != p],
             "patient": patient, "stage": "out", "since": sim.tick, "until": sim.tick + int(ERRAND_DAYS * sim.ticks_per_day),
             "got": 0.0, "tries": 0, "detours": 0, "offer": offer, "partner": partner, "walk": walk}
        if extra:
            e.update(extra)
        self.next_id += 1
        self.of[p] = e
        self.busy[(base, what)] = p
        self.counts["errands"] += 1
        for f in np.flatnonzero(sim.actions.tow == p):
            sim.actions.tow[int(f)] = -1
        sim.log.ev("errand", a=p, id=e["id"], what=kind, bld=base, to=src, n=len(e["for"]), people=e["for"][:12],
                   patient=patient if patient >= 0 else None, sent_by=sent_by if sent_by >= 0 else None,
                   days_left=round(left, 1), offer=list(offer) if offer else None, **(extra or {}))
        H.action[p] = A_ERRAND
        H.action_tick[p] = sim.tick
        H.target_b[p] = src
        # whoever stays behind minds the place: an errand is one person's (or their partner's) walk, not the group's
        if walk:                         # a scout: on foot and alone (scout.py)
            sim.actions.travel(p, src, drive_ok=False, alone=True)
        else:
            sim.actions.travel(p, src, alone=bool(sim.cfg.humans.get("food_run_alone", False)) and self._minded(p, base))

    def _minded(self, p: int, base: int) -> bool:
        """Is there someone grown, of p's group or family, staying at base with whoever p would otherwise take?"""
        H = self.sim.H
        return any(q != p and (H.group[q] == H.group[p] >= 0 or H.hh[q] == H.hh[p]) and not H.dependent[q]
                   and H.age[q] >= 16 and H.mobile[q] for q in self.sim.people_in(base))

    def close(self, p: int, outcome: str) -> None:
        sim = self.sim
        H = sim.H
        e = self.of.pop(p, None)
        if e is None:
            return
        self.busy.pop((e["base"], e["key"]), None)
        if e["what"] == "scout" and outcome == "back" and sim.scout.chasers(p):
            outcome = "chased"
            e.setdefault("end", {})["chasers"] = sim.scout.chasers(p)
        sim.log.ev("errand_end", a=p, id=e["id"], what=e["what"], outcome=outcome, bld=e["base"],
                   got=round(e["got"], 1) or None, days=round((sim.tick - e["since"]) / sim.ticks_per_day, 1),
                   **({"why": e["why"], **(e.get("end") or {})} if e["what"] == "scout" else {}))
        if e["what"] == "scout":
            sim.scout.closed(p, e, outcome)
            if outcome == "gave_up" and H.alive[p]:
                base = int(e["base"])
                if base >= 0 and not sim.b_breached[base] and H.b[p] != base:
                    self.overdue[p] = (base, sim.tick, [q for q in e["for"] if H.alive[q] and H.b[q] == base][:30])
                    H.action[p] = A_ERRAND
                    H.target_b[p] = base
                    sim.actions.travel(p, base, drive_ok=False, alone=True)
            return
        waiting = [q for q in e["for"] if H.alive[q] and H.b[q] == e["base"]][:30]
        if outcome == "back" and e["got"] > 0:
            self.counts["back"] += 1
            for q in waiting:
                sim.social.adjust(q, p, 0.8, "came back with " + e["what"], quiet=True)    # errand_end says it
            if e["patient"] >= 0 and H.alive[e["patient"]]:
                self.owe(e["patient"], p, "brought medicine")
        elif outcome == "gave_up" and H.alive[p]:
            # they head home empty-handed; only if they still aren't back a day later did they walk away
            for q in waiting:
                sim.social.adjust(q, p, -0.3, "gave up on the " + e["what"])
            base = int(e["base"])
            if base >= 0 and not sim.b_breached[base] and H.b[p] != base:
                self.overdue[p] = (base, sim.tick, waiting)
                H.action[p] = A_ERRAND
                H.target_b[p] = base
                sim.actions.travel(p, base)

    def arrived(self, p: int, b: int) -> bool:
        """Called on every arrival. True if the errand handled it (no ordinary looting)."""
        e = self.of.get(p)
        if e is None:
            return False
        sim = self.sim
        H = sim.H
        if e["stage"] == "out" and b == e["src"] and e["what"] == "scout":
            sim.scout.arrived(p, b, e)
            return True
        if e["stage"] == "out" and b == e["src"] and e["what"] == "trade":
            e["got"] = self._trade(p, b, e)
            e["stage"] = "back"
            H.target_b[p] = e["base"]
            sim.actions.travel(p, e["base"])
            return True
        if e["stage"] == "out" and b == e["src"]:
            got = self._collect(p, b, e)
            hs = sim.cfg.humans
            min_haul = float(hs.get("run_min_haul", 0.0) or 0.0)
            stops = 3
            if min_haul > 0 and e["what"] in ("food", "water"):
                # scraps aren't worth the walk home: go on to the next place until the bag is worth carrying back
                e["got"] += got
                n = len(e["for"]) + 1
                full = (6.0 + 4.0 * n) if e["what"] == "food" else (3.0 + 1.5 * n)
                short = e["got"] < min_haul * full
                stops = int(hs.get("run_max_stops", 3))
            else:
                e["got"] = got
                short = got <= 0
            if short and e["tries"] < stops - 1:
                e["tries"] += 1
                sim._refused = getattr(sim, "_refused", {})
                sim._refused.setdefault(p, set()).add(b)
                nxt = sim.find_supplies(p, water=e["what"] == "water", meds=e["what"] == "meds")
                if nxt >= 0 and nxt != e["base"]:
                    e["src"] = nxt
                    H.target_b[p] = nxt
                    sim.actions.travel(p, nxt)
                    return True
            e["stage"] = "back"
            H.target_b[p] = e["base"]
            sim.actions.travel(p, e["base"])
            return True
        if e["stage"] == "back" and b == e["base"]:
            self._hand_over(p, b, e)
            self.close(p, "back" if e["got"] > 0 or e["what"] == "scout" else "empty")
            H.action[p] = A_STAY
            return True
        return False

    def _trade(self, p: int, b: int, e: dict) -> float:
        """At the other enclave's gate: their leader trades, says no, or takes what was brought."""
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        soc = sim.social
        g2 = soc.groups.get(e["partner"])
        if g2 is None or not H.alive[g2.leader]:
            sim.log.ev("trade", a=p, bld=b, outcome="nobody", g2=e["partner"])
            return 0.0
        L2 = g2.leader
        heads = max(1, sum(1 for m in g2.members if H.alive[m]))
        surplus = float(wb["food"][b]) - 45.0 * heads
        kind, amount = e["offer"] or ("work", 0.0)
        worth = {"ammo": 0.25, "meds": 0.3, "water": 0.2, "work": 0.1}.get(kind, 0.1)
        if kind == "work":
            worth += max(float(H.medical[p]), float(H.mechanic[p]), float(H.farming[p])) / 40
        if float(H.violence[L2]) >= 7.5 and sim.rng.random() < 0.35:
            outcome, food = "robbed", 0.0
            if kind == "ammo":
                H.ammo[p] = 0
            soc.adjust(p, L2, -4.0, "robbed me at the gate")
            for q in e["for"][:30]:
                soc.adjust(q, L2, -2.0, "robbed us")
        elif surplus <= 0 or sim.rng.random() > min(0.9, 0.2 + worth + float(H.compassion[L2]) / 25 + soc.get(L2, p) / 25):
            outcome, food = "turned_down", 0.0
            soc.adjust(p, L2, -1.0, "wouldn't trade")
        else:
            outcome = "traded"
            need = 4.0 * (len(e["for"]) + 1)
            food = float(min(max(surplus, 0.0) * 0.3, need * 4, sim.days_fit(sim.room_kg(p, b), "food")))
            wb["food"][b] -= food
            H.food[p] += food
            if kind in ("ammo", "meds", "water") and amount > 0:
                take = min(float(wb[kind][e["base"]]), amount)
                wb[kind][e["base"]] -= take
                wb[kind][b] += take
            soc.adjust(p, L2, 1.5, "traded fairly")
            soc.adjust(L2, p, 1.0, "traded fairly")
        sim.log.ev("trade", a=p, b=L2, bld=b, home=e["base"], outcome=outcome, offer=kind, food=round(food, 1) or None, g2=g2.gid)
        e["what_got"] = "food"
        return food

    def _collect(self, p: int, b: int, e: dict) -> float:
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        n = len(e["for"]) + 1
        room = sim.room_kg(p, b)
        if e["what"] == "water":
            cap = min(3.0 + 1.5 * n, float(H.water[p]) + sim.days_fit(room, "water"))
            if sim.has_water(b):
                got = max(0.0, cap - float(H.water[p]))
            else:
                got = min(float(wb["water"][b]), cap)
                wb["water"][b] -= got
            H.water[p] += got
            src = "well" if wb["well"][b] else "creek" if sim.b_near_water[b] else "tap" if sim.has_water(b) else "stores"
            sim.log.ev("scavenged", a=p, bld=b, water=round(got, 1), source=src, errand=e["id"])
        elif e["what"] == "food":
            cap = min(6.0 + 4.0 * n, sim.days_fit(room, "food"))
            got = max(0.0, min(float(wb["food"][b]), cap))
            wb["food"][b] -= got
            H.food[p] += got
            sim.log.ev("scavenged", a=p, bld=b, food=round(got, 1), errand=e["id"])
        else:
            got = min(float(wb["chronic"][b]), 45.0)
            wb["chronic"][b] -= got
            sim.log.ev("scavenged", a=p, bld=b, chronic=round(got), errand=e["id"])
        return got

    def _hand_over(self, p: int, b: int, e: dict) -> None:
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        if e["what"] == "water":
            give = max(0.0, float(H.water[p]) - 1.0)
            H.water[p] -= give
            wb["water"][b] += give
        elif e["what"] in ("food", "trade") or (e["what"] == "scout" and e["got"] > 0):
            give = max(0.0, float(H.food[p]) - 2.0)
            H.food[p] -= give
            wb["food"][b] += give
        elif e["got"] > 0:
            q = e["patient"]
            if q >= 0 and H.alive[q]:
                H.chronic_days[q] += e["got"]
            else:
                wb["chronic"][b] += e["got"]

    def _watch(self) -> None:
        """Runners who stopped (a fight, the night, a door shut in their face) get back on course."""
        sim = self.sim
        H = sim.H
        for p, (base, t0, waiting) in list(self.overdue.items()):
            if not H.alive[p] or H.b[p] == base:
                self.overdue.pop(p)
            elif sim.tick - t0 > sim.ticks_per_day:
                self.overdue.pop(p)
                for q in waiting:
                    if H.alive[q] and H.mode[q] != M_ESCAPED:
                        sim.social.adjust(q, p, -1.0, "never came back")
        for p, e in list(self.of.items()):
            if H.mode[p] == M_ESCAPED:
                self.close(p, "left")
                continue
            if not H.alive[p]:
                self.close(p, "died")
                continue
            if sim.tick > e["until"]:
                self.close(p, "gave_up")
                continue
            if sim.actions.isolated[p] or (H.infected[p] and H.knows_bitten[p] and e["stage"] == "out"):
                self.close(p, "bitten")
                continue
            if e["what"] == "scout" and e["stage"] == "out" and H.mode[p] == M_WALK and \
                    math.hypot(float(H.x[p]) - float(sim.world.b["x"][e["src"]]),
                               float(H.y[p]) - float(sim.world.b["y"][e["src"]])) < 60.0:
                self.arrived(p, e["src"])           # a scout only needs to get to the door and look
                continue
            if H.moving[p] or H.mode[p] == M_VEHICLE or sim.threat[p] >= 1.0:
                continue
            tgt = e["src"] if e["stage"] == "out" else e["base"]
            if H.mode[p] == M_INSIDE and H.b[p] == tgt:
                self.arrived(p, tgt)
                continue
            # driven off by the dead on the way: they wait for them to move off before setting out again
            if sim.ai.mind_on and (sim.ai.lying_low(p) or tgt in (sim.refused_for(p) or ())):
                continue
            e["detours"] += 1
            if e["detours"] > 10:
                self.close(p, "gave_up")
                continue
            H.action[p] = A_ERRAND
            H.target_b[p] = tgt
            if e.get("walk"):
                sim.actions.travel(p, tgt, drive_ok=False, alone=True)
            else:
                sim.actions.travel(p, tgt)

    def on_errand(self, p: int) -> bool:
        return p in self.of
