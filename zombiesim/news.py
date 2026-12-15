"""News of a death (the `news:` block): grief waits until word reaches them.

Without it, everyone close to someone who dies grieves the moment they die, wherever they are.

With it, only those there when it happens (in the same building, or within `there_m` outdoors)
know at once. Everyone else close to them (family, partner, bonds) hears later, or never:

  - from anyone who knows, in the same building as them (word passes on: whoever hears it can
    tell the next one),
  - by coming to the building where it happened and finding out there,
  - or from a scout sent to look for them (scout.py).

Each check is every `every_ticks`; grief logged on hearing says who told them and how long ago it
was. With news.enabled=false a run is exactly as before.
"""
from __future__ import annotations

from .constants import D_TURNED, M_ESCAPED

KINDS = ("family", "bond", "partner")


class News:
    def __init__(self, sim):
        self.sim = sim
        self.on = bool(self.cfg.get("enabled", False))
        self.pending = {}      # person -> {dead person: set of kinds}
        self.knows = {}        # dead person -> set of the living who know
        self.where = {}        # dead person -> (tick, building or -1, turned)

    @property
    def cfg(self):
        return self.sim.cfg.get("news") or {}

    # ------------------------------------------------------------ a death
    def died(self, p: int, griefs: list) -> None:
        """p has just died; griefs is (person, kind) for everyone close to them. Those there know now."""
        sim = self.sim
        H = sim.H
        b = int(H.b[p])
        turned = int(H.death[p]) == D_TURNED
        self.where[p] = (sim.tick, b, turned)
        there = set(self.witnesses(p))
        self.knows[p] = set(there)
        by_q = {}
        for q, kind in griefs:
            by_q.setdefault(int(q), set()).add(kind)
        for q, kinds in by_q.items():
            if q in there:
                self._grieve(q, p, kinds, None)
            else:
                self.pending.setdefault(q, {}).setdefault(p, set()).update(kinds)

    def witnesses(self, p: int) -> list:
        """The living who see p die: the same building, or near enough outdoors."""
        sim = self.sim
        H = sim.H
        b = int(H.b[p])
        if b >= 0:
            return [int(q) for q in sim.people_in(b) if q != p and H.alive[q]]
        r = float(self.cfg.get("there_m", 80.0))
        import numpy as np
        live = np.flatnonzero(H.alive & (H.mode != M_ESCAPED) & (H.b < 0))
        if len(live) == 0:
            return []
        d2 = (H.x[live] - H.x[p]) ** 2 + (H.y[live] - H.y[p]) ** 2
        return [int(q) for q in live[d2 <= r * r] if q != p]

    # ------------------------------------------------------------ word gets around
    def step(self) -> None:
        sim = self.sim
        if not self.on or not self.pending or sim.tick % int(self.cfg.get("every_ticks", 6)) != 0:
            return
        H = sim.H
        for q in list(self.pending):
            if not H.alive[q]:
                self.pending.pop(q, None)
                continue
            b = int(H.b[q])
            if b < 0:
                continue                                # word passes indoors, over a table, not on the run
            here = None
            news = self.pending[q]
            for p in list(news):
                tick, pb, turned = self.where[p]
                teller = None
                if pb == b:
                    teller = -1                          # they come to where it happened and find out
                else:
                    if here is None:
                        here = sim.people_in(b)
                    kn = self.knows.get(p, ())
                    for k in here:
                        if k != q and k in kn and H.alive[k]:
                            teller = int(k)
                            break
                if teller is None:
                    continue
                self._grieve(q, p, news.pop(p), teller)
            if not news:
                self.pending.pop(q, None)

    def told(self, q: int, p: int, by: int) -> bool:
        """q hears of p's death from someone who saw it (a scout's report): grieve if not already."""
        news = self.pending.get(q)
        if not news or p not in news:
            self.knows.setdefault(p, set()).add(int(q))
            return False
        self._grieve(q, p, news.pop(p), by)
        if not news:
            self.pending.pop(q, None)
        return True

    def learn(self, k: int, p: int) -> None:
        """k now knows p is dead (they found them, or saw them risen) and can tell others."""
        self.knows.setdefault(p, set()).add(int(k))
        news = self.pending.get(k)
        if news and p in news:
            self._grieve(k, p, news.pop(p), -1)
            if not news:
                self.pending.pop(k, None)

    # ------------------------------------------------------------ grief
    def _grieve(self, q: int, p: int, kinds: set, teller) -> None:
        """q knows now: the shock, the fear and the line in their story."""
        sim = self.sim
        H = sim.H
        self.knows.setdefault(p, set()).add(q)
        tick, pb, turned = self.where.get(p, (sim.tick, -1, False))
        late = sim.tick - tick
        mood = sim.mood
        if mood.on:
            if "family" in kinds and H.aware[q]:
                mood.shock[q] = min(10.0, float(mood.shock[q]) + mood._c("grief_family", 3.0))
            if "bond" in kinds and H.hh[q] != H.hh[p]:
                mood.shock[q] = min(10.0, float(mood.shock[q]) + mood._c("grief_bond", 2.0))
            if "partner" in kinds:
                mood.shock[q] = min(10.0, float(mood.shock[q]) + mood._c("grief_partner", 4.0))
        if "bond" in kinds:
            H.fear[q] = min(10.0, float(H.fear[q]) + 2.0)
        if "bond" in kinds or "partner" in kinds or ("family" in kinds and teller is not None):
            extra = {}
            if teller is not None:
                extra = {"heard": int(teller), "late": int(late), "news": "turned" if turned else "dead",
                         "bld": int(H.b[q]) if H.b[q] >= 0 else None}
            sim.log.ev("grief", a=int(q), b=int(p), partner=("partner" in kinds and "bond" not in kinds) or None, **extra)
