"""How a group is run (roadmap part D).

Once a day, for every enclave and band with its leader at home and four or
more adults:

* A style of rule, from who is in it and how they feel about each other:
  - strong: one leader, followed willingly. The default.
  - fear: a leader quick to violence and short on compassion. The gate is
    strict, the leader's family eats while the rest are on rations, the hard
    measures of hunger (throwing people out) come easily, and people are too
    afraid to walk out alone; but a rival who outgrows them can still bring
    them down.
  - council: people who trust each other, kind and sociable, nobody standing
    far above the rest. Raids, clearing parties and throwing people out go to
    a vote, weighted by standing. Food is shared alike, so hunger erodes less
    trust, and they split less.
  A style changes no more than every few days, and each change is an event.
* Rivals. When the leader looks weak (low nerve or leadership, just lost
  people, has the group on rations, or rules by fear with little support),
  the most respected ambitious member starts courting the others: sharing
  food, looking out for them, promising things will be different. Once more
  of the group trusts the rival than the leader, the rival challenges. It ends
  in a backdown, an exile, a coup, a split, or a killing.
* Drift. A council that is starving hands power to whoever promises to fix
  it. A leader who loses people on a raid is shaken for a while. A leader's
  death with two near-equal heirs is a contested succession, and the loser
  may leave with their people.
* A leader out on a raid or a clearing party is still the leader: whoever
  minds the place is only minding it, and the leader takes over again when
  they get back (or the group picks a successor if they don't).

Everything here is off with rule.enabled: false, and then a run is exactly
what it was without it.
"""
from __future__ import annotations

import numpy as np

from .constants import D_HUMAN, M_INSIDE
from .social import youth


class Rule:
    def __init__(self, sim):
        self.sim = sim

    @property
    def cfg(self):
        return self.sim.cfg.rule

    @property
    def on(self) -> bool:
        return bool(self.sim.cfg.get("rule", {}).get("enabled", False))

    # ------------------------------------------------------------ helpers
    def _adults(self, g, b) -> list:
        H = self.sim.H
        return [int(m) for m in g.members if H.alive[m] and not H.dependent[m] and H.age[m] >= 16
                and H.b[m] == b and H.mode[m] == M_INSIDE]

    def _sample(self, people, k):
        if len(people) <= k:
            return list(people)
        return [people[i] for i in self.sim.rng.choice(len(people), k, replace=False)]

    def standing(self, p, judges) -> float:
        soc = self.sim.social
        js = [o for o in judges if o != p]
        return sum(soc.get(o, p) for o in js) / max(1, len(js))

    def support(self, L, adults) -> float:
        soc = self.sim.social
        xs = [soc.get(m, L) for m in adults if m != L]
        return sum(xs) / max(1, len(xs))

    def style(self, g) -> str:
        return getattr(g, "style", "") if self.on else ""

    def harsh(self, L) -> bool:
        H = self.sim.H
        return float(H.violence[L]) / 10.0 + (10.0 - float(H.compassion[L])) / 10.0 >= float(self.cfg.fear_harshness)

    # ------------------------------------------------------------ daily
    def daily(self) -> None:
        sim = self.sim
        soc = sim.social
        on = self.on
        for g in list(soc.groups.values()):
            if g.kind != "enclave" or g.gid not in soc.groups:
                continue
            # leader changes, as the group lives them (a leader out on a raid is still its leader)
            lead = g.away_leader if on and getattr(g, "away_leader", -1) >= 0 else g.leader
            if getattr(g, "seen_leader", -1) not in (-1, lead):
                sim.counters["leader_changes"] = sim.counters.get("leader_changes", 0) + 1
            g.seen_leader = lead
        if not on:
            return
        for g in list(soc.groups.values()):
            if g.kind not in ("enclave", "band") or g.gid not in soc.groups:
                continue
            if getattr(g, "away_leader", -1) >= 0:
                self._still_away(g)
                continue
            if getattr(g, "pending_split", None):
                self._after_succession(g)
                if g.gid not in soc.groups:
                    continue
            if g.kind == "enclave" and self._gone_too_long(g):
                continue
            self._group(g)

    def _place(self, g) -> int:
        return self.sim.scarcity._place(g)

    def _group(self, g) -> None:
        sim = self.sim
        H = sim.H
        L = int(g.leader)
        if not H.alive[L]:
            return
        b = self._place(g)
        if b < 0 or H.b[L] != b or H.mode[L] != M_INSIDE:
            return
        adults = self._adults(g, b)
        if len(adults) < 4:
            return
        judges = self._sample(adults, 14)
        S_L = self.support(L, judges)
        members = [int(m) for m in g.members if H.alive[m]]
        food_days = (float(sim.world.b["food"][b]) + float(H.food[members].sum())) / max(1, len(members))
        self._set_style(g, L, b, adults, judges, S_L, food_days)
        if g.gid not in self.sim.social.groups or g.leader != L:
            return
        if g.style != "council":
            self._rival(g, L, b, adults, judges, S_L)

    # ------------------------------------------------------------ style
    def _set_style(self, g, L, b, adults, judges, S_L, food_days) -> None:
        sim = self.sim
        H = sim.H
        cfg = self.cfg
        soc = sim.social
        old = getattr(g, "style", "")
        others = [m for m in judges if m != L]
        if old == "council" and food_days < float(cfg.council_starve_days) and getattr(g, "ration", 1.0) < 1.0 \
                and len(adults) >= 5 and sim.rng.random() < float(cfg.council_starve_prob):
            # a starving council hands power to whoever promises to fix it
            P = max((m for m in adults if m != L),
                    key=lambda m: float(H.leadership[m]) + float(H.nerve[m]) + 0.3 * float(H.violence[m]) - youth(H, m))
            new = "fear" if self.harsh(P) else "strong"
            g.leader = P
            g.style = new
            g.style_tick = sim.tick
            sim.log.ev("rule", g=g.gid, a=P, b=L, bld=b, style=new, was=old, why="hunger", food_days=round(food_days, 1))
            for m in adults:
                if m != P and float(H.independence[m]) >= 7.0:
                    soc.adjust(m, P, -0.5, "took over")
            return
        if self.harsh(L):
            new = "fear"
        else:
            mutual = 0.0
            pairs = 0
            for i in others[:10]:
                for j in others[:10]:
                    if i != j:
                        mutual += soc.get(i, j)
                        pairs += 1
            mutual /= max(1, pairs)
            top = max((self.standing(m, judges) for m in others), default=0.0)
            kind = sum(float(H.compassion[m]) + float(H.sociability[m]) for m in adults) / (2 * len(adults))
            # harder to start a council than to keep one going
            slack = 1.0 if old == "council" else 0.0
            if len(adults) >= 5 and mutual >= float(cfg.council_trust) - 0.3 * slack \
                    and S_L - top < float(cfg.council_gap) + 0.7 * slack \
                    and kind >= float(cfg.council_kindness) - 0.4 * slack and float(H.compassion[L]) >= 6.0 - slack \
                    and float(H.leadership[L]) < float(cfg.council_max_leadership) + slack:
                new = "council"
            else:
                new = "strong"
        if new == old:
            return
        if old and sim.tick - int(getattr(g, "style_tick", -10 ** 9)) < int(cfg.style_gap_days) * sim.ticks_per_day:
            return
        g.style = new
        g.style_tick = sim.tick
        if old or new != "strong":              # one leader, followed: the usual, not news
            sim.log.ev("rule", g=g.gid, a=L, bld=b, style=new, was=old or None, support=round(S_L, 1), n=len(adults))

    # ------------------------------------------------------------ rivals and challenges
    def _weak(self, g, L, S_L) -> bool:
        H = self.sim.H
        return (float(H.nerve[L]) < 5.0 or float(H.leadership[L]) < 5.0
                or getattr(g, "shaken_until", -1) > self.sim.tick or getattr(g, "ration", 1.0) < 1.0
                or S_L < 3.5)

    def _rival(self, g, L, b, adults, judges, S_L) -> None:
        sim = self.sim
        H = sim.H
        cfg = self.cfg
        soc = sim.social
        rng = sim.rng
        if len(adults) < int(cfg.challenge_min_adults):
            g.rival = -1
            return
        cand = [m for m in adults if m != L and H.hh[m] != H.hh[L] and H.age[m] >= 18
                and (float(H.leadership[m]) >= float(cfg.ambition_leadership)
                     or (float(H.nerve[m]) >= 6.0 and float(H.violence[m]) >= 5.0))]
        if not cand:
            g.rival = -1
            return
        def pull(m):
            return self.standing(m, judges) + 0.3 * float(H.leadership[m])
        R = max(cand, key=pull)
        cur = int(getattr(g, "rival", -1))
        if cur in cand and pull(R) < pull(cur) + 1.0:
            R = cur                             # a rival already at work keeps at it
        S_R = self.support(R, [m for m in judges if m != L])
        weak = self._weak(g, L, S_L)
        if sim.tick - int(g.created) < int(cfg.court_min_days) * sim.ticks_per_day:
            return                              # nobody makes a play in the first days
        if not weak and S_L >= 5.0:
            g.rival = -1
            return
        if getattr(g, "rival", -1) != R:
            g.rival = R
            g.court_tick = sim.tick
            how = ("shares food" if H.food[R] >= 3 and getattr(g, "ration", 1.0) < 1.0
                   else "looks out for people" if float(H.compassion[R]) >= 6.0
                   else "promises things will be different")
            g.court_how = how
            g.court_logged = False
        # news once the rival has a following worth the name
        if not getattr(g, "court_logged", False) and S_R >= S_L - 0.5:
            g.court_logged = True
            if g.courted is None:
                g.courted = {}
            if sim.tick - g.courted.get((R, L), -10 ** 9) > int(cfg.court_relog_days) * sim.ticks_per_day:
                sim.log.ev("courting", g=g.gid, a=R, b=L, bld=b, how=g.court_how, support=round(S_L, 1), rival=round(S_R, 1))
            g.courted[(R, L)] = sim.tick
        # winning people over, a few a day
        how = getattr(g, "court_how", "promises things will be different")
        pool = [m for m in adults if m not in (L, R) and soc.get(m, L) < 6.5]
        for m in self._sample(pool, int(cfg.court_per_day)):
            if how == "shares food" and H.food[R] >= 1.5:
                H.food[R] -= 1.0
                H.food[m] += 1.0
                soc.adjust(m, R, float(cfg.court_trust) * 1.5, "shared food with us")
            elif how == "looks out for people":
                soc.adjust(m, R, float(cfg.court_trust), "looked out for us")
            else:
                soc.adjust(m, R, float(cfg.court_trust) * 0.8, "promised things would change")
        # a challenge, once more of them trust the rival than the leader
        if sim.tick - int(getattr(g, "court_tick", sim.tick)) < int(cfg.court_days) * sim.ticks_per_day:
            return
        if sim.tick - int(getattr(g, "challenge_tick", -10 ** 9)) < int(cfg.challenge_gap_days) * sim.ticks_per_day:
            return
        S_R = self.support(R, [m for m in judges if m != L])
        if S_R < S_L + float(cfg.challenge_margin):
            return
        if rng.random() >= float(cfg.challenge_prob):
            return
        self.challenge(g, L, R, b, adults, S_L, S_R)

    def challenge(self, g, L, R, b, adults, S_L, S_R) -> str:
        sim = self.sim
        H = sim.H
        soc = sim.social
        rng = sim.rng
        cfg = self.cfg
        g.challenge_tick = sim.tick
        g.rival = -1
        fear = getattr(g, "style", "") == "fear"
        strL = S_L + 0.25 * float(H.nerve[L]) + 0.15 * float(H.violence[L]) + (1.5 if fear else 0.0) + float(rng.normal(0, 1))
        strR = S_R + 0.25 * float(H.nerve[R]) + 0.15 * float(H.violence[R]) + float(rng.normal(0, 1))
        won = R if strR > strL else L
        lost = L if won == R else R
        violent = max(float(H.violence[L]), float(H.violence[R])) >= float(cfg.kill_violence) \
            and rng.random() < float(cfg.kill_prob)
        loyal_L = [m for m in adults if m not in (L, R) and soc.get(m, L) > soc.get(m, R) + 0.5]
        loyal_R = [m for m in adults if m not in (L, R) and soc.get(m, R) > soc.get(m, L) + 0.5]
        ev = dict(g=g.gid, a=R, b=L, bld=b, support=round(S_L, 1), rival=round(S_R, 1), n=len(adults))
        if violent:
            outcome = "killed_leader" if won == R else "killed_rival"
            sim.log.ev("challenge", outcome=outcome, **ev)
            soc._quiet_leaders = True
            if H.gun[won] > 0:
                sim.gunshot(float(sim.world.b["x"][b]), float(sim.world.b["y"][b]), b)
            # it was a fight before it was a killing: the loser marks the winner first
            from .gunfight import exchange
            exchange(sim, lost, won, 2, 2.0, lethal=False)
            if H.alive[lost]:
                sim.kill(lost, D_HUMAN)
            soc._quiet_leaders = False
            if won == R and H.alive[R] and H.group[R] == g.gid:
                g.leader = R
            g.style = "fear"
            g.style_tick = sim.tick
            for m in (loyal_L if won == R else loyal_R):
                soc.adjust(m, won, -2.5, "killed " + ("our leader" if won == R else "the one who stood up"))
            for m in adults:
                if m not in (L, R) and H.alive[m] and float(H.compassion[m]) >= 6.5:
                    soc.adjust(m, won, -1.0, "the killing")
            return outcome
        if won == R:
            sim.log.ev("challenge", outcome="coup", **ev)
            g.leader = R
            g.style_tick = sim.tick
            soc.adjust(L, R, -3.0, "took the group from me")
            for m in loyal_R:
                soc.adjust(m, R, 0.3, "stood up to them")
            if len(loyal_L) >= 2 and rng.random() < float(cfg.loser_leaves_prob):
                self.break_away(g, R, L, b, loyal_L, "coup")
            return "coup"
        # the leader holds on
        soc.adjust(L, R, -1.5, "challenged me")
        if len(loyal_R) >= 2 and rng.random() < float(cfg.loser_leaves_prob):
            sim.log.ev("challenge", outcome="split", **ev)
            self.break_away(g, L, R, b, loyal_R, "challenge")
            return "split"
        if fear and H.hh[R] != H.hh[L]:
            sim.log.ev("challenge", outcome="exiled", **ev)
            sim.scarcity._cast_out(g, L, b, [R], "challenge")
            for m in loyal_R:
                soc.adjust(m, L, -1.0, "threw them out")
            return "exiled"
        sim.log.ev("challenge", outcome="backdown", **ev)
        soc.adjust(R, L, -1.0, "made me back down")
        for m in adults:
            if m not in (L, R):
                soc.adjust(m, R, -0.4, "backed down")
                soc.adjust(m, L, 0.3, "held on")
        return "backdown"

    def break_away(self, g, keeps, goes, b, followers, why) -> None:
        """`goes` leaves with the members who'd rather follow them, and their families."""
        sim = self.sim
        H = sim.H
        here = [int(m) for m in g.members if H.alive[m] and H.b[m] == b and H.mode[m] == M_INSIDE]
        hhs = {int(H.hh[m]) for m in followers + [goes]} - {int(H.hh[keeps])}
        faction = [m for m in here if int(H.hh[m]) in hhs and m != keeps]
        if goes not in faction:
            faction.append(goes)
        if len(faction) < 2 or len(faction) >= len(here):
            return
        members = [int(m) for m in g.members if H.alive[m]]
        food_days = (float(sim.world.b["food"][b]) + float(H.food[members].sum())) / max(1, len(members))
        soc = sim.social
        trust = sum(soc.get(m, keeps) for m in followers) / max(1, len(followers))
        sim.scarcity.do_split(g, keeps, goes, b, here, faction, food_days, trust, why=why)

    # ------------------------------------------------------------ council votes
    def vote(self, g, what: str, lean, bld: int = -1, about: int = -1, target: int = -1) -> bool:
        """The members present vote, weighted by how the others regard them."""
        sim = self.sim
        H = sim.H
        b = bld if bld >= 0 else self._place(g)
        adults = self._adults(g, b) if b >= 0 else []
        if len(adults) < 3:
            return True
        voters = self._sample(adults, 15)
        judges = self._sample(adults, 12)
        yes = no = 0
        wy = wn = 0.0
        for m in voters:
            w = max(0.5, self.standing(m, judges))
            p = min(0.95, max(0.05, float(lean(m))))
            if sim.rng.random() < p:
                yes += 1
                wy += w
            else:
                no += 1
                wn += w
        passed = wy > wn
        sim.log.ev("vote", g=g.gid, a=g.leader, b=about if about >= 0 else None, bld=b if b >= 0 else None, what=what,
                   to=target if target >= 0 else None, yes=yes, no=no, passed=passed)
        return passed

    # ------------------------------------------------------------ succession
    def succession(self, g, old, alive, score, new):
        """The leader is gone for good. With two near-equal heirs, the group takes sides."""
        sim = self.sim
        H = sim.H
        soc = sim.social
        cfg = self.cfg
        if g.kind not in ("enclave", "band"):
            return new
        adults = [m for m in alive if H.age[m] >= 16]
        if len(adults) < int(cfg.succession_min_adults):
            return new
        ranked = sorted(adults, key=score, reverse=True)
        A, B = ranked[0], ranked[1]
        if H.hh[A] == H.hh[B] or score(A) - score(B) > float(cfg.succession_gap):
            return new
        judges = self._sample([m for m in adults if m not in (A, B)], 20)
        for_a = [m for m in judges if soc.get(m, A) > soc.get(m, B) + 0.3]
        for_b = [m for m in judges if soc.get(m, B) > soc.get(m, A) + 0.3]
        wa = len(for_a) + 0.3 * float(H.leadership[A]) + float(sim.rng.normal(0, 1))
        wb_ = len(for_b) + 0.3 * float(H.leadership[B]) + float(sim.rng.normal(0, 1))
        if min(len(for_a), len(for_b)) < int(cfg.succession_min_backers):
            return new                      # one of them plainly has the room: no contest
        win, lose = (A, B) if wa >= wb_ else (B, A)
        backers = for_b if win == A else for_a
        why = "died" if not H.alive[old] else "gone"
        sim.log.ev("succession", g=g.gid, a=win, b=lose, old=old, why=why,
                   backed=len(for_a if win == A else for_b), against=len(backers))
        soc.adjust(lose, win, -1.0, "took the leader's place")
        if len(backers) >= 2:
            g.pending_split = (lose, win, list(backers), sim.tick)
        return win

    def _after_succession(self, g) -> None:
        sim = self.sim
        H = sim.H
        lose, win, backers, t = g.pending_split
        g.pending_split = None
        if g.leader != win or not H.alive[lose] or H.group[lose] != g.gid:
            return
        b = self._place(g)
        if b < 0 or H.b[lose] != b:
            return
        if sim.rng.random() < float(self.cfg.loser_leaves_prob):
            backers = [m for m in backers if H.alive[m] and H.group[m] == g.gid]
            self.break_away(g, win, lose, b, backers, "succession")

    # ------------------------------------------------------------ the leader out on a raid
    def leader_out(self, g, L) -> None:
        g.away_leader = int(L)

    def came_home(self, parent, raid, members) -> None:
        """The raid is back. The leader who led it out leads again; if they didn't come back, someone else does."""
        sim = self.sim
        H = sim.H
        A = int(getattr(parent, "away_leader", -1))
        parent.away_leader = -1
        if A < 0:
            if raid.leader in members and H.alive[raid.leader]:
                parent.leader = raid.leader
            return
        if H.alive[A] and H.group[A] == parent.gid:
            parent.leader = A
            return
        self._successor(parent, A)

    def scattered(self, raid, party) -> None:
        """A raid party that lost its way home is still the enclave's: each makes their own way back."""
        sim = self.sim
        H = sim.H
        home = sim.social.groups.get(raid.parent)
        if home is None:
            return
        for m in party:
            if H.alive[m] and H.group[m] < 0:
                sim.social.join(home.gid, m, log=False)
                H.decide_now[m] = True

    def _still_away(self, g) -> None:
        """The leader's party never came home as a party (it scattered, or fell apart)."""
        sim = self.sim
        H = sim.H
        soc = sim.social
        A = int(g.away_leader)
        if any(r.kind == "raid" and r.parent == g.gid and r.raid_state in ("out", "returning") for r in soc.groups.values()):
            return
        g.away_leader = -1
        if H.alive[A] and H.group[A] == g.gid:
            g.leader = A
            return
        self._successor(g, A)

    def _successor(self, g, A) -> None:
        sim = self.sim
        H = sim.H
        soc = sim.social
        alive = [m for m in g.members if H.alive[m] and not H.dependent[m]]
        if not alive:
            return
        acting = g.leader

        def score(m):
            return float(H.leadership[m]) + 0.5 * float(H.nerve[m]) \
                + sum(soc.get(o, m) for o in alive[:20] if o != m) / max(1, min(20, len(alive)) - 1) * 0.3 \
                - youth(H, m)
        new = max(alive, key=score)
        before = sim.log.counts.get("succession", 0)
        new = self.succession(g, A, alive, score, new)
        g.leader = new
        if sim.log.counts.get("succession", 0) > before:
            return                          # the succession line says it
        sim.log.ev("new_leader", g=g.gid, a=new, old=A, why="died on the raid" if not H.alive[A] else "never came back",
                   acting=acting if acting != new else None)

    def _gone_too_long(self, g) -> bool:
        """An enclave's leader who hasn't been home for days (and isn't on a raid) is replaced."""
        sim = self.sim
        H = sim.H
        L = int(g.leader)
        if not H.alive[L] or (H.b[L] == g.base_b and H.mode[L] == M_INSIDE):
            g.leader_out_since = -1
            return False
        if getattr(g, "leader_out_since", -1) < 0:
            g.leader_out_since = sim.tick
            return False
        if sim.tick - g.leader_out_since < int(self.cfg.away_days) * sim.ticks_per_day:
            return False
        g.leader_out_since = -1
        soc = sim.social
        soc._quiet_leaders = True
        soc.leave(L, quiet=True)
        soc._quiet_leaders = False
        if g.gid in soc.groups and g.leader != L:
            sim.log.ev("new_leader", g=g.gid, a=g.leader, old=L, why="stayed away")
        return True

    def raid_lost(self, parent, lost: int) -> None:
        if parent is not None and lost:
            parent.shaken_until = self.sim.tick + int(self.cfg.shaken_days) * self.sim.ticks_per_day
