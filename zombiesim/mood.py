"""Strain, the small social life of people shut in together, and what happens when someone breaks.

Everyone aware of the outbreak carries a strain, 0-10. It drifts toward a target set by hunger,
thirst, wounds, fear and a hidden bite, steadied by nerve and by having family or a partner in
the same room, and pushed up by shocks (a death in the family, a partner lost, the dead coming
through the wall) that fade over days.

Every few hours people sharing a building talk:

    small talk     trust up a little, both ways (not logged)
    a long talk    more trust, strain down; enough of these and two people bond
    kind words     a kind person sees someone near the edge and talks them down
    a slight       from someone strained, violent, who doesn't trust the other: trust down, strain up
    a brawl        a slight answered with fists: both hurt, the room turns on whoever started it,
                   and the shouting carries outside to the dead. Rarely, a gun comes out.
    together       two unattached adults who have come to trust each other become a couple;
                   they part when the trust is gone

Past a breaking point (higher the more nerve they have) someone can snap: a screaming fit that
draws the dead, walking out alone, shutting down for half a day, eating the group's stores,
or turning on the person they trust least. Afterwards the worst of it has passed.

Only the notable moments are logged: brawl, breakdown, talked_down, together, breakup, and
grief for a partner.
"""
from __future__ import annotations

import numpy as np

from .constants import A_GO_RURAL, A_STAY, D_HUMAN, M_ESCAPED, M_INSIDE

BREAKS = ("scream", "walk_off", "shut_down", "binge", "lash_out")


class Mood:
    def __init__(self, sim):
        self.sim = sim
        H = sim.H
        n = H.n
        self.strain = np.zeros(n, np.float32)
        self.shock = np.zeros(n, np.float32)            # grief and horror on top, fading over days
        self.partner = np.full(n, -1, np.int32)
        self.broke = np.full(n, -10 ** 6, np.int32)     # when they last broke
        self.shut_until = np.full(n, -1, np.int32)
        rng = np.random.default_rng([int(sim.seed), 31])
        # who they could fall for: 0 the other sex, 1 their own, 2 either
        self.drawn_to = rng.choice(3, n, p=[0.93, 0.035, 0.035]).astype(np.int8)
        self.fights = 0

    def affinity(self, i: int, j: int) -> float:
        """How well two people get on, -1..1: fixed for the pair, the same both ways. Some people just click."""
        a, b = (i, j) if i < j else (j, i)
        h = (a * 2654435761 + b * 40503 + int(self.sim.seed) * 97) & 0xFFFFFFFF
        h = ((h ^ (h >> 15)) * 2246822519) & 0xFFFFFFFF
        return (h % 2001) / 1000.0 - 1.0

    @property
    def cfg(self):
        return self.sim.cfg.get("mood") or {}

    @property
    def on(self) -> bool:
        return bool(self.cfg.get("enabled", True))

    def _c(self, k: str, d: float) -> float:
        return float(self.cfg.get(k, d))

    def _able(self) -> np.ndarray:
        """Old enough and aware enough to be strained, and still in the county."""
        H = self.sim.H
        return H.alive & H.aware & ~H.dependent & (H.age >= 12) & (H.mode != M_ESCAPED)

    # ------------------------------------------------------------ shocks
    def on_death(self, p: int) -> None:
        if not self.on:
            return
        sim = self.sim
        H = sim.H
        news = sim.news.on                                  # news.py: grief waits for word
        for m in H.hh_members[H.hh[p]] if not news else ():
            if m != p and H.alive[m] and H.aware[m]:
                self.shock[m] = min(10.0, float(self.shock[m]) + self._c("grief_family", 3.0))
        for q in sim.social.bonds.get(p, ()) if not news else ():
            if H.alive[q] and H.hh[q] != H.hh[p]:
                self.shock[q] = min(10.0, float(self.shock[q]) + self._c("grief_bond", 2.0))
        q = int(self.partner[p])
        if q >= 0:
            self.partner[q] = -1
            self.partner[p] = -1
            if H.alive[q] and not news:
                self.shock[q] = min(10.0, float(self.shock[q]) + self._c("grief_partner", 4.0))
                if p not in sim.social.bonds.get(q, ()):    # a bond's grief is logged already
                    sim.log.ev("grief", a=q, b=int(p), partner=True)

    def on_breach(self, ppl) -> None:
        if not self.on or not ppl:
            return
        ids = np.asarray(ppl, np.int64)
        self.shock[ids] = np.minimum(10.0, self.shock[ids] + self._c("breach_shock", 2.0))

    # ------------------------------------------------------------ hourly: strain and breaking points
    def hourly(self) -> None:
        if not self.on:
            return
        sim = self.sim
        H = sim.H
        able = self._able()
        ids = np.flatnonzero(able)
        if len(ids) == 0:
            return
        t = (1.0 + np.minimum(3.0, H.hunger[ids] * 0.8) + np.minimum(3.0, H.thirst[ids] * 1.5)
             + H.injury[ids] * 0.3 + H.fear[ids] * 0.25 + 3.0 * (H.infected[ids] & H.knows_bitten[ids]))
        # company: family under the same roof, a partner in the room
        inside = ids[(H.mode[ids] == M_INSIDE) & (H.b[ids] >= 0)]
        calm = np.zeros(H.n, np.float32)
        if len(inside):
            key = H.hh[inside].astype(np.int64) * sim.world.n_b + H.b[inside]
            _, inv, cnt = np.unique(key, return_inverse=True, return_counts=True)
            calm[inside[cnt[inv] >= 2]] += self._c("family_calm", 0.8)
        pa = self.partner[ids]
        has = pa >= 0
        if has.any():
            w = ids[has]
            q = pa[has]
            together = (H.b[w] >= 0) & (H.b[w] == H.b[q]) & H.alive[q]
            calm[w[together]] += self._c("partner_calm", 1.0)
        t = (t - calm[ids]) * (1.25 - H.nerve[ids] / 20.0)
        target = np.clip(t + self.shock[ids], 0.0, 10.0)
        rate = self._c("drift_per_hour", 0.12)
        self.strain[ids] += (target - self.strain[ids]) * rate
        self.shock[ids] *= np.float32(0.5 ** (1.0 / (24.0 * self._c("shock_halflife_days", 3.0))))
        # breaking points
        thr = self._c("break_at", 7.5) + 0.2 * H.nerve[ids]
        gap = int(self._c("break_gap_days", 3.0) * sim.ticks_per_day)
        near = ids[(self.strain[ids] >= thr) & (sim.tick - self.broke[ids] > gap) & ~H.asleep[ids]]
        if len(near) == 0:
            return
        over = self.strain[near] - (self._c("break_at", 7.5) + 0.2 * H.nerve[near])
        p = self._c("break_prob_per_hour", 0.03) * (1.0 + over)
        for i in near[sim.rng.random(len(near)) < p]:
            self._break(int(i))

    def _break(self, i: int) -> None:
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        rng = sim.rng
        b = int(H.b[i]) if H.mode[i] == M_INSIDE else -1
        # the grown people in the room (nobody's breakdown is taken out on a child here)
        others = [p for p in sim.people_in(b) if p != i and H.age[p] >= 14 and not H.dependent[p]] if b >= 0 else []
        w = {"scream": 1.0 + (5.0 - float(H.nerve[i])) * 0.3,
             "walk_off": 0.6 + float(H.independence[i]) / 10.0 if b >= 0 else 0.0,
             "shut_down": 1.0,
             "binge": 0.7 if b >= 0 and float(wb["food"][b]) >= 3.0 and H.hunger[i] > 0.5 else 0.0,
             "lash_out": max(0.0, float(H.violence[i]) - 4.0) * 0.5
             if others and H.age[i] >= 14 and any(H.age[q] >= 14 for q in others) else 0.0}
        ks = [k for k in BREAKS if w[k] > 0]
        pw = np.array([max(0.0, w[k]) for k in ks])
        how = ks[int(rng.choice(len(ks), p=pw / pw.sum()))]
        self.broke[i] = sim.tick
        self.strain[i] = min(float(self.strain[i]), self._c("after_break", 5.0))
        self.shock[i] *= 0.5
        ev = {"a": i, "how": how, "bld": b if b >= 0 else None, "x": round(float(H.x[i])), "y": round(float(H.y[i]))}
        if how == "scream":
            sim.scream(float(H.x[i]), float(H.y[i]), b, i)
            for o in others[:12]:
                sim.social.adjust(o, i, -0.3, "screamed with the undead outside", quiet=True)
        elif how == "walk_off":
            soc = sim.social
            if H.group[i] >= 0:
                soc.leave(i, quiet=True)
            sim._refused = getattr(sim, "_refused", {})
            sim._refused.setdefault(i, set()).add(b)
            tgt = sim.rural_target(i)
            if tgt >= 0 and tgt != b:
                sim.actions.start(i, A_GO_RURAL, tgt)
                ev["to"] = tgt
            H.decide_now[i] = tgt < 0
        elif how == "shut_down":
            hrs = float(rng.uniform(12, 24))
            self.shut_until[i] = sim.tick + int(hrs * 12)
            H.action[i] = A_STAY
            H.decide_now[i] = False
            H.next_decide[i] = int(self.shut_until[i])
            ev["hours"] = round(hrs)
        elif how == "binge":
            ate = min(float(wb["food"][b]), self._c("binge_days", 3.0))
            wb["food"][b] -= ate
            H.hunger[i] = 0.0
            ev["food"] = round(ate, 1)
            for o in others[:20]:
                if H.hh[o] != H.hh[i]:
                    sim.social.adjust(o, i, -0.4, "ate the stores", quiet=True)
        elif how == "lash_out":
            soc = sim.social
            grown = [o for o in others if H.age[o] >= 14]      # a breakdown doesn't come to blows with a child
            if grown and H.age[i] >= 14:
                j = min(grown, key=lambda o: soc.get(i, o) + 0.1 * rng.random())
                ev["b"] = int(j)
                sim.log.ev("breakdown", **ev)
                self._brawl(i, j, b, others, "lashed out")
                return
        sim.log.ev("breakdown", **ev)

    def shut_down(self, i: int) -> bool:
        """Still sitting where they broke, staring at nothing."""
        return int(self.shut_until[i]) > self.sim.tick

    # ------------------------------------------------------------ talk
    def talk(self) -> None:
        """Every few hours: people under one roof talk, help, needle each other, fight, fall for each other."""
        if not self.on:
            return
        sim = self.sim
        H = sim.H
        rng = sim.rng
        soc = sim.social
        ids = np.flatnonzero(self._able() & (H.mode == M_INSIDE) & (H.b >= 0) & ~H.asleep)
        if len(ids) < 2:
            return
        ids = ids[self.shut_until[ids] <= sim.tick]
        b = H.b[ids]
        o = np.argsort(b, kind="stable")
        ids, b = ids[o], b[o]
        _, start, cnt = np.unique(b, return_index=True, return_counts=True)
        per = np.repeat(cnt, cnt)
        st = np.repeat(start, cnt)
        ok = per >= 2
        p_talk = self._c("talk_prob", 0.15) * H.sociability[ids] / 5.0
        go = np.flatnonzero(ok & (rng.random(len(ids)) < p_talk))
        if len(go) == 0:
            return
        k = (rng.random(len(go)) * (per[go] - 1)).astype(np.int64)
        k += (st[go] + k >= go).astype(np.int64)          # skip themselves
        js = ids[st[go] + k]
        cap = int(self._c("max_talks", 4000))
        for i, j in zip(ids[go][:cap].tolist(), js[:cap].tolist()):
            self._talk(i, j, int(H.b[i]))

    def _talk(self, i: int, j: int, b: int) -> None:
        sim = self.sim
        H = sim.H
        soc = sim.social
        rng = sim.rng
        s_i, s_j = float(self.strain[i]), float(self.strain[j])
        tij = soc.get(i, j)
        comp = float(H.compassion[i])
        viol = float(H.violence[i])
        aff = self.affinity(i, j)
        w_chat = 1.0
        w_deep = 0.2 * tij / 5.0 * max(0.2, 1.0 - s_i / 10.0) * (1.0 + aff)
        w_kind = 0.5 * comp / 5.0 * max(0.0, s_j - 5.0) / 5.0 * max(0.2, 1.0 - s_i / 10.0)
        w_slight = (self._c("slight", 0.06) * (s_i / 5.0) ** 2 * (0.5 + viol / 10.0) * (1.6 - comp / 10.0)
                    * (1.0 + max(0.0, 5.0 - tij) / 2.0) * (1.0 - 0.7 * aff))
        w_love = 0.0
        if self._could_love(i, j) and tij >= self._c("love_trust", 6.5):
            w_love = self._c("love", 0.06) * (tij - 5.5)
        w = np.array([w_chat, w_deep, w_kind, w_slight, w_love])
        pick = int(rng.choice(5, p=w / w.sum()))
        if pick == 0:
            d = self._c("chat_trust", 0.15) * (0.5 + aff) if tij < 6.0 or aff > 0 else 0.0
            soc.adjust(i, j, d, "talked", quiet=True)
            soc.adjust(j, i, d, "talked", quiet=True)
        elif pick == 1:
            d = self._c("deep_trust", 0.5) * (1.0 + 0.5 * aff)
            soc.adjust(i, j, d, "long talks", quiet=True)
            soc.adjust(j, i, d, "long talks", quiet=True)
            self.strain[i] = max(0.0, s_i - 0.4)
            self.strain[j] = max(0.0, s_j - 0.4)
        elif pick == 2:
            self.strain[j] = max(0.0, s_j - self._c("kind_relief", 1.2))
            soc.adjust(j, i, 0.6, "kind words", quiet=True)
            if s_j >= 7.5 + 0.2 * float(H.nerve[j]) - 0.5:
                sim.log.ev("talked_down", a=i, b=j, bld=b)
        elif pick == 3:
            self._slight(i, j, b)
        else:
            self._court(i, j, b)

    def _slight(self, i: int, j: int, b: int) -> None:
        sim = self.sim
        H = sim.H
        soc = sim.social
        soc.adjust(j, i, -0.8, "an insult", quiet=True)
        self.strain[j] = min(10.0, float(self.strain[j]) + 0.5)
        p = (self._c("brawl_prob", 0.12) * float(H.violence[j]) / 5.0 * float(self.strain[j]) / 5.0
             * (1.0 + max(0.0, 5.0 - soc.get(j, i)) / 5.0))
        if sim.rng.random() < min(0.6, p) and H.age[i] >= 14 and H.age[j] >= 14:
            others = [o for o in sim.people_in(b) if o not in (i, j) and not H.dependent[o]]
            self._brawl(j, i, b, others, "an insult")

    def _brawl(self, i: int, j: int, b: int, others, why: str) -> None:
        """i goes for j: fists, a knife, once in a while a gun. Loud enough to carry outside."""
        sim = self.sim
        H = sim.H
        rng = sim.rng
        soc = sim.social
        self.fights += 1
        for p in (i, j):
            sim.wounds.hurt(p, float(rng.uniform(0.3, 1.5)), part=int(rng.choice(6, p=(0.35, 0.25, 0.1, 0.1, 0.1, 0.1))),
                            cause="brawl")
            H.fear[p] = min(10.0, float(H.fear[p]) + 2.0)
        soc.adjust(i, j, -1.5, "fought", quiet=True)
        soc.adjust(j, i, -1.5, "fought", quiet=True)
        x, y = float(H.x[i]), float(H.y[i])
        r, loud = sim.cfg.sound.shout
        sim.sound.emit(x, y, r, loud, sim.SND["shout"], b)
        sim.note_noise("shout", x, y, i, b)
        if b >= 0:
            sim.b_noise_tick[b] = sim.tick
        killed = False
        shot = ""
        armed = H.gun[i] > 0 and H.ammo[i] > 0
        if (armed and H.violence[i] >= self._c("shoot_violence", 8.0) and self.strain[i] >= self._c("shoot_strain", 8.0)
                and rng.random() < self._c("shoot_prob", 0.2)):
            from .gunfight import exchange
            shot = exchange(sim, i, j, 2, 3.0) or "missed"     # across the room: it may not kill
            sim.gunshot(x, y, b, i)
            killed = True
        broke_up = [q for q in others[:12] if H.alive[q]]
        for q in broke_up:
            if H.hh[q] != H.hh[i]:
                soc.adjust(q, i, -2.5 if killed else -0.4, "killed someone in front of them" if killed else "started a fight",
                           quiet=not killed)
        sim.log.ev("brawl", a=i, b=j, bld=b if b >= 0 else None, why=why, gun=killed or None,
                   shot=shot or None, seen=len(broke_up) or None, x=round(x), y=round(y))

    # ------------------------------------------------------------ couples
    def _could_love(self, i: int, j: int) -> bool:
        H = self.sim.H
        if self.partner[i] >= 0 or self.partner[j] >= 0 or H.hh[i] == H.hh[j]:
            return False
        if H.age[i] < 18 or H.age[j] < 18 or abs(int(H.age[i]) - int(H.age[j])) > 12:
            return False
        same = bool(H.male[i]) == bool(H.male[j])

        def drawn(a):
            d = int(self.drawn_to[a])
            return d == 2 or (d == 1) == same
        return drawn(i) and drawn(j)

    def _court(self, i: int, j: int, b: int) -> None:
        sim = self.sim
        soc = sim.social
        tji = soc.get(j, i)
        if tji >= self._c("love_trust", 6.5) and sim.rng.random() < 0.3 + 0.1 * (tji - 6.5):
            self.partner[i] = j
            self.partner[j] = i
            soc.adjust(i, j, 1.0, "together", quiet=True)
            soc.adjust(j, i, 1.0, "together", quiet=True)
            self.strain[i] = max(0.0, float(self.strain[i]) - 1.0)
            self.strain[j] = max(0.0, float(self.strain[j]) - 1.0)
            sim.log.ev("together", a=i, b=j, bld=b)
        else:
            soc.adjust(i, j, -0.2, "turned them down", quiet=True)

    def together(self) -> None:
        """A couple who've ended up in different groups (one knocked on another gate, one was led out
        without the other): one goes to the other (mood.together). The one who leads stays; otherwise
        whoever moved last goes back; someone barred from the other's place takes their partner with them."""
        if not self.on or not bool(self.cfg.get("together", False)):
            return
        sim = self.sim
        H = sim.H
        soc = sim.social
        joined = getattr(soc, "joined", {})
        if not hasattr(self, "rejoined"):
            self.rejoined = {}
        busy = sim.intents.of
        for i in np.flatnonzero(self.partner >= 0).tolist():
            j = int(self.partner[i])
            if j < i or not (H.alive[i] and H.alive[j]) or H.mode[i] == M_ESCAPED or H.mode[j] == M_ESCAPED:
                continue
            gi, gj = int(H.group[i]), int(H.group[j])
            if gi == gj or i in busy or j in busy:
                continue
            Gi, Gj = soc.groups.get(gi), soc.groups.get(gj)
            if (Gi is not None and Gi.kind == "raid") or (Gj is not None and Gj.kind == "raid"):
                continue                                  # out on a raid or a clearing: back soon
            if sim.tick - self.rejoined.get(i, -10 ** 9) < sim.ticks_per_day:
                continue
            lead_i = Gi is not None and Gi.leader == i
            lead_j = Gj is not None and Gj.leader == j
            bar = sim.scarcity.barred_from
            if Gj is not None and Gj.base_b >= 0 and bar(i, Gj.base_b):
                mover, to = j, i                          # i can't go back there: j goes with i
            elif Gi is not None and Gi.base_b >= 0 and bar(j, Gi.base_b):
                mover, to = i, j
            elif lead_i != lead_j:
                mover, to = (j, i) if lead_i else (i, j)
            elif gi < 0 or gj < 0:
                mover, to = (i, j) if gi < 0 else (j, i)
            else:
                mover, to = (i, j) if joined.get(i, -1) >= joined.get(j, -1) else (j, i)
            gt = int(H.group[to])
            if gt < 0:
                g = soc.new_group("band", to, [mover], what="together")
                gt = g.gid
            else:
                soc.join(gt, mover, log=False)
            H.decide_now[mover] = True
            self.rejoined[i] = sim.tick
            b = int(H.b[to])
            if b >= 0 and H.b[mover] == b:
                continue                                  # under the same roof already: no journey to tell
            sim.log.ev("with_partner", a=int(mover), b=int(to), g=gt, bld=b if b >= 0 else None,
                       left=int(H.b[mover]) if H.b[mover] >= 0 else None)

    def daily(self) -> None:
        """Couples whose trust has gone part."""
        if not self.on:
            return
        sim = self.sim
        H = sim.H
        soc = sim.social
        for i in np.flatnonzero(self.partner >= 0).tolist():
            j = int(self.partner[i])
            if j < i or not (H.alive[i] and H.alive[j]):
                continue
            lo = min(soc.get(i, j), soc.get(j, i))
            if lo < self._c("breakup_trust", 4.0):
                self.partner[i] = self.partner[j] = -1
                sim.log.ev("breakup", a=i if soc.get(i, j) <= soc.get(j, i) else j,
                           b=j if soc.get(i, j) <= soc.get(j, i) else i, trust=round(lo, 1))
