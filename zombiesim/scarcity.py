"""Hunger strains a group, and can break it (roadmap part C).

Once a day, for every enclave and band of four or more:

* Rations. A group short of food cuts what each member takes from its stores,
  to three quarters and then half. A careful leader (high leadership) cuts
  sooner. A kind leader eats last, on half of what the others get. What
  people carry in their own packs is theirs, and isn't rationed.
* Strain. Each member who has gone hungry loses some trust in the leader:
  faster when the leader is in the room and plainly well fed, much slower
  when the leader is as hungry as they are. Forgiving people (high
  compassion) blame less.
* Theft and blame. When the stores are rationed or nearly gone, the hungry,
  the hard-hearted and the independent sometimes help themselves, and a
  parent with a child in the group is likelier to. A thief keeps it rather
  than sharing it. When food goes missing the leader blames someone: the
  thief, or else whoever has the fewest friends. The others believe it if
  they trust the leader more than the accused, and a hard leader throws the
  accused (and their family) out.
* Mouths. A hard leader with almost nothing left turns out the people the
  group values least.
* Splits. When the leader has lost the room, the member most trusted
  instead leaves with everyone who trusts them more than the leader, and
  their families, taking a share of the stores, or fighting over it.

Everything here is off with scarcity.enabled: false, and then a run is
exactly what it was without it.
"""
from __future__ import annotations

import numpy as np

from .constants import A_GO_RURAL, A_SEEK_SAFE, M_INSIDE


class Scarcity:
    def __init__(self, sim):
        self.sim = sim
        n = sim.H.n
        self.ration = np.ones(n, np.float32)            # share of a meal taken from the group's stores
        self.ration_g = np.full(n, -1, np.int32)        # ...while in this group
        self.ration_b = np.full(n, -1, np.int32)        # ...and in this building
        self.hoard_until = np.zeros(n, np.int32)        # keeps their pack to themselves until this tick
        self.fed_note = np.full(n, -10 ** 9, np.int32)  # last "goes hungry with us"
        self.barred: dict[int, dict[int, int]] = {}     # person -> {building: tick its gate opens to them again}

    def barred_from(self, i: int, b: int) -> bool:
        """Split off from, or thrown out of, the group at b not long ago: the gate stays shut."""
        return self.barred.get(i, {}).get(b, -1) > self.sim.tick

    def _bar(self, people, b: int, days: float) -> None:
        until = self.sim.tick + int(days * self.sim.ticks_per_day)
        for m in people:
            self.barred.setdefault(int(m), {})[int(b)] = until

    @property
    def cfg(self):
        return self.sim.cfg.scarcity

    @property
    def on(self) -> bool:
        return bool(self.cfg.get("enabled", False))

    # ------------------------------------------------------------ meals (sim._eat_drink)
    def meal_share(self, ids: np.ndarray, b: np.ndarray) -> np.ndarray:
        """Each person's share of a meal from the building's stores."""
        H = self.sim.H
        r = self.ration[ids]
        ok = (self.ration_g[ids] == H.group[ids]) & (self.ration_b[ids] == b)
        return np.where(ok, r, np.float32(1.0))

    def hoarding(self) -> np.ndarray:
        """People who don't share what they carry (sim._share)."""
        return self.hoard_until > self.sim.tick

    # ------------------------------------------------------------ daily
    def daily(self) -> None:
        if not self.on:
            return
        sim = self.sim
        soc = sim.social
        for g in list(soc.groups.values()):
            if g.kind not in ("enclave", "band") or g.gid not in soc.groups:
                continue
            self._group(g)

    def _place(self, g) -> int:
        H = self.sim.H
        if g.kind == "enclave" and g.base_b >= 0:
            return int(g.base_b)
        return int(H.b[g.leader]) if H.mode[g.leader] == M_INSIDE else -1

    def _group(self, g) -> None:
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        cfg = self.cfg
        L = int(g.leader)
        members = [int(m) for m in g.members if H.alive[m]]
        if len(members) < 4 or not H.alive[L]:
            return
        b = self._place(g)
        if b < 0:
            return
        here = [m for m in members if H.b[m] == b and H.mode[m] == M_INSIDE]
        if len(here) < 4 or L not in here:
            return
        store = float(wb["food"][b])
        food_days = (store + float(H.food[members].sum())) / len(members)
        adults = [m for m in here if m != L and not H.dependent[m] and H.age[m] >= 14]
        level = self._rations(g, L, b, here, food_days)
        self._strain(g, L, adults, level)
        if level < 1.0 or food_days < float(cfg.theft_below_days):
            self._theft(g, L, b, here, adults)
        if self._mouths(g, L, b, here, adults, food_days):
            return
        self._split(g, L, b, here, food_days, level)

    # ------------------------------------------------------------ rations
    def _rations(self, g, L, b, here, food_days) -> float:
        sim = self.sim
        H = sim.H
        cfg = self.cfg
        start = float(cfg.ration_start_days) + float(cfg.ration_per_leadership) * float(H.leadership[L])
        old = float(getattr(g, "ration", 1.0))
        level = 1.0 if food_days >= start else 0.75 if food_days >= start / 2 else 0.5
        if level > old and food_days < start * 1.3:
            level = old                         # not loosened again on the first good day
        eats_last = level < 1.0 and float(H.compassion[L]) >= float(cfg.eats_last_compassion)
        if level != old:
            g.ration = level
            sim.log.ev("rations", g=g.gid, a=L, bld=b, level=level, food_days=round(food_days, 1),
                       eats_last=eats_last or None, n=len(here))
        g.eats_last = eats_last
        ids = np.array(here, np.int64)
        self.ration[ids] = level
        self.ration_g[ids] = g.gid
        self.ration_b[ids] = b
        if eats_last:
            self.ration[L] = level * 0.5
        elif level < 1.0 and sim.rule.style(g) == "fear":
            fam = np.array([m for m in here if H.hh[m] == H.hh[L]], np.int64)
            self.ration[fam] = 1.0              # rule by fear: the leader's own don't go short
        return level

    # ------------------------------------------------------------ strain
    def _strain(self, g, L, adults, level) -> None:
        sim = self.sim
        H = sim.H
        cfg = self.cfg
        soc = sim.social
        hl = float(H.hunger[L])
        eats_last = bool(getattr(g, "eats_last", False))
        council = sim.rule.style(g) == "council"
        week = 5 * sim.ticks_per_day
        for m in adults:
            h = float(H.hunger[m])
            if eats_last and sim.tick - int(self.fed_note[m]) > week:
                self.fed_note[m] = sim.tick
                soc.adjust(m, L, float(cfg.eats_last_trust), "goes hungry so we can eat")
            if h < 0.75:
                continue
            d = float(cfg.strain_trust_per_day) * min(3.0, h)
            if hl < 0.25 and h >= 1.0 and not eats_last:
                d *= 2.5
                why = "the leader eats while we go hungry"
            elif hl >= 0.6 * h or eats_last:
                d *= 0.35
                why = "hungry, and so is the leader"
            elif council:
                d *= 0.5
                why = "hungry, though we share alike"
            else:
                why = "hungry under their rule"
            d *= max(0.2, 1.3 - float(H.compassion[m]) / 15.0)
            soc.adjust(m, L, -d, why)

    # ------------------------------------------------------------ theft and blame
    def _theft(self, g, L, b, here, adults) -> None:
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        cfg = self.cfg
        rng = sim.rng
        if float(wb["food"][b]) < 1.0 or not adults:
            return
        kids = {}
        for m in here:
            if H.age[m] < 13:
                kids.setdefault(int(H.hh[m]), m)
        took = []
        for m in adults:
            if len(took) >= 2 or float(wb["food"][b]) < 1.0:
                break
            child = kids.get(int(H.hh[m]))
            temper = 0.5 + (10.0 - float(H.compassion[m])) / 10.0 + float(H.independence[m]) / 20.0 + float(H.violence[m]) / 20.0
            p = float(cfg.theft_base) * (1.0 + min(3.0, float(H.hunger[m]))) * temper * (2.0 if child is not None else 1.0)
            if rng.random() >= p:
                continue
            amt = float(min(float(wb["food"][b]) * 0.5, rng.uniform(1.5, 4.0)))
            wb["food"][b] -= amt
            to = child if child is not None else m
            H.food[to] += amt
            until = sim.tick + int(cfg.hoard_days * sim.ticks_per_day)
            self.hoard_until[m] = until
            self.hoard_until[to] = until
            took.append((m, amt))
            sim.log.ev("stole_food", a=m, g=g.gid, bld=b, food=round(amt, 1),
                       why="for their child" if child is not None else "hoarding", b=child if child is not None else None)
        if not took:
            return
        total = sum(a for _, a in took)
        if rng.random() >= min(1.0, total / 2.0) * float(cfg.notice_prob):
            return
        thief = max(took, key=lambda t: t[1])[0]
        soc = sim.social
        right = rng.random() < float(cfg.blame_right_base) + 0.04 * max(0.0, float(H.leadership[L]) - 4.0)
        blamed = thief
        if not right:
            others = [m for m in adults if m != thief and H.hh[m] != H.hh[L]]
            if not others:
                blamed, right = thief, True
            else:
                sample = others if len(others) <= 12 else [others[k] for k in rng.choice(len(others), 12, replace=False)]
                judges = here if len(here) <= 16 else [here[k] for k in rng.choice(len(here), 16, replace=False)]

                def standing(p):
                    return sum(soc.get(o, p) for o in judges if o != p) / max(1, len(judges) - 1)
                blamed = min(sample, key=standing)
                right = blamed == thief
        council = sim.rule.style(g) == "council"
        cast = not council and float(H.compassion[L]) < float(cfg.harsh_compassion) \
            and rng.random() < 0.5 + (5.0 - float(H.compassion[L])) / 10.0
        sim.log.ev("food_missing", g=g.gid, a=L, b=blamed, bld=b, food=round(total, 1), right=right, thief=thief,
                   cast_out=cast or None)
        for o in here:
            if o in (blamed, L) or H.dependent[o]:
                continue
            if soc.get(o, L) - soc.get(o, blamed) > -1.0:
                soc.adjust(o, blamed, -1.2, "took food")
        if not right:
            soc.adjust(blamed, L, -2.5, "blamed me for the food")
        if council and blamed != L and H.hh[blamed] != H.hh[L]:
            cast = sim.rule.vote(g, "cast_out", lambda m: (0.0 if H.hh[m] == H.hh[blamed] else
                                                           (10.0 - float(H.compassion[m])) / 12.0 + 0.1 * min(3.0, float(H.hunger[m]))), b, about=blamed)
        if blamed != L and cast and H.hh[blamed] != H.hh[L]:
            self._cast_out(g, L, b, [blamed], "the food")

    # ------------------------------------------------------------ turning people out
    def _mouths(self, g, L, b, here, adults, food_days) -> bool:
        sim = self.sim
        H = sim.H
        cfg = self.cfg
        council = sim.rule.style(g) == "council"
        if food_days >= float(cfg.turn_out_days) or len(here) < 6 or \
                (float(H.compassion[L]) >= float(cfg.harsh_compassion) and not council):
            return False
        if sim.tick - int(getattr(g, "turn_out_tick", -10 ** 9)) < 4 * sim.ticks_per_day:
            return False
        soc = sim.social
        cand = [m for m in adults if H.hh[m] != H.hh[L] and soc.get(L, m) < 6.0]
        if not cand:
            return False
        g.turn_out_tick = sim.tick
        worst = sorted(cand, key=lambda m: soc.get(L, m) + 0.3 * max(float(getattr(H, s)[m]) for s in
                                                                    ("farming", "medical", "mechanic", "firearm")))[:2]
        if council:
            out = {int(H.hh[w]) for w in worst}
            if not sim.rule.vote(g, "turn_out", lambda m: 0.0 if int(H.hh[m]) in out else
                                 (10.0 - float(H.compassion[m])) / 14.0 + 0.1 * min(3.0, float(H.hunger[m])), b, about=worst[0]):
                return False
        gone = self._cast_out(g, L, b, worst, "mouths")
        for o in adults:
            if o not in gone and float(H.compassion[o]) >= 6.0:
                soc.adjust(o, L, -1.0, "turned people out")
        return True

    def _cast_out(self, g, L, b, people, why) -> list:
        """people and their families in the group leave, and aren't let back in."""
        sim = self.sim
        H = sim.H
        soc = sim.social
        hhs = {int(H.hh[p]) for p in people}
        gone = [int(m) for m in g.members if H.alive[m] and int(H.hh[m]) in hhs and m != L]
        if not gone:
            return []
        sim.log.ev("cast_out", a=people[0], b=L, g=g.gid, bld=b, why=why,
                   people=gone if len(gone) > 1 else None)
        sim._refused = getattr(sim, "_refused", {})
        self._bar(gone, b, float(self.cfg.get("barred_cast_out_days", 30)))
        for m in gone:
            soc.leave(m, quiet=True)
            sim._refused.setdefault(m, set()).add(b)
            sim.intents.left_out(m, L, "threw them out" if why == "the food" else "turned them out to save food")
            soc.adjust(m, L, -3.0, "threw us out")
        self._go(people[0], gone, b)
        return gone

    def _go(self, lead, people, b) -> None:
        """Leave the building together, for somewhere they know, or the farms."""
        sim = self.sim
        H = sim.H
        tgt, how = -1, A_SEEK_SAFE
        sp, _ = sim.best_safe_place(lead)
        if sp >= 0 and sp != b:
            tgt = sp
        else:
            r = sim.rural_target(lead)
            if r >= 0 and r != b:
                tgt, how = r, A_GO_RURAL
            else:
                s = sim.nearest_shelter(lead, radius=2500.0)
                if s >= 0 and s != b:
                    tgt = s
        if len(people) > 1 and H.group[lead] < 0:
            sim.social.new_group("band", lead, people, what="cast out together")
        if tgt >= 0:
            sim.actions.start(lead, how, tgt)
        for m in people:
            H.decide_now[m] = True

    # ------------------------------------------------------------ splits
    def _split(self, g, L, b, here, food_days, level) -> None:
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        cfg = self.cfg
        rng = sim.rng
        soc = sim.social
        if len(here) < int(cfg.split_min_size):
            return
        if sim.tick - int(getattr(g, "split_tick", -10 ** 9)) < int(cfg.split_gap_days) * sim.ticks_per_day:
            return
        adults = [m for m in here if m != L and not H.dependent[m] and H.age[m] >= 16]
        if len(adults) < 5:
            return
        support = sum(soc.get(m, L) for m in adults) / len(adults)
        hunger = sum(min(3.0, float(H.hunger[m])) for m in adults) / len(adults)
        strain = (1.0 - level) * 2.0 + max(0.0, 5.0 - support) / 3.0 + hunger / 3.0
        if strain < 0.5:
            return
        rivals = [m for m in adults if H.hh[m] != H.hh[L] and soc.get(m, L) < 4.5]
        if not rivals:
            return
        judges = adults if len(adults) <= 20 else [adults[k] for k in rng.choice(len(adults), 20, replace=False)]

        def standing(r):
            return (sum(soc.get(o, r) for o in judges if o != r) / max(1, len(judges) - 1)
                    + 0.4 * float(H.leadership[r]) + 0.2 * float(H.nerve[r]))
        R = max(rivals, key=standing)
        core = [m for m in adults if m != R and H.hh[m] != H.hh[L] and soc.get(m, R) > soc.get(m, L) + 0.5]
        if len(core) + 1 < 3:
            return
        hhs = {int(H.hh[m]) for m in core + [R]}
        faction = [m for m in here if int(H.hh[m]) in hhs and m != L]
        if len(faction) > 0.7 * len(here):
            return
        council = sim.rule.style(g) == "council"
        if rng.random() >= float(cfg.split_prob) * strain * (float(sim.cfg.rule.council_split_factor) if council else 1.0):
            return
        trust = sum(soc.get(m, L) for m in core) / len(core)
        self.do_split(g, L, R, b, here, faction, food_days, trust)

    def do_split(self, g, L, R, b, here, faction, food_days, trust, why=None) -> None:
        """R walks out of L's group with `faction`, taking a share of the food (or fighting over it)."""
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        rng = sim.rng
        soc = sim.social
        g.split_tick = sim.tick
        store = float(wb["food"][b])
        share = store * len(faction) / len(here)
        fought = (float(H.violence[L]) >= 6 or float(H.violence[R]) >= 6) and rng.random() < 0.5
        if fought:
            share *= 0.5
            for p in (L, R):
                H.injury[p] = min(10.0, float(H.injury[p]) + float(rng.uniform(0.5, 2.0)))
            soc.adjust(L, R, -2.0, "fought over the food")
            soc.adjust(R, L, -2.0, "fought over the food")
        if share > 0:
            wb["food"][b] -= share
            H.food[np.array(faction, np.int64)] += share / len(faction)
        new = soc.new_group("band", R, faction, what="split")
        sim.log.ev("split", g=g.gid, g2=new.gid, a=R, b=L, bld=b, members=faction, n=len(faction), left=len(here) - len(faction),
                   food=round(share, 1), fought=fought or None, food_days=round(food_days, 1),
                   trust=round(trust, 1), why=why)
        for m in faction:
            if not H.dependent[m] and H.age[m] >= 14:
                soc.adjust(m, L, -0.8, "split from them")
        soc.adjust(L, R, -2.0, "split the group")
        sim._refused = getattr(sim, "_refused", {})
        for m in faction:
            sim._refused.setdefault(m, set()).add(b)
        self._bar(faction, b, float(self.cfg.get("barred_split_days", 10)))
        self._go(R, faction, b)
