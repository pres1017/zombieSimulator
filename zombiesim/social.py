"""Trust, knowledge, groups, enclaves, radio, raids.

Trust is directed and per pair (i's trust in j), 0-10, moved by events and
scaled by i's own learning rate. Knowledge is a set of places a person knows
exists (and roughly what is there); it spreads by talk between people who
share a building, by two-way radio between people who trust each other, and
by broadcasts. Groups have a leader whose choices the members follow while
they trust them; an enclave is a group that has settled in a building and
has a gate policy.
"""
from __future__ import annotations

from dataclasses import dataclass, field

import math

import numpy as np

from . import constants as K

from .gunfight import skirmish
from .constants import (A_FOLLOW, A_GUARD, A_RAID, A_STAY, M_VEHICLE, B_DEPOT, B_FARMHOUSE, B_GROCERY, B_HOSPITAL,
                        B_PHARMACY, B_SHERIFF, B_CABIN, D_HUMAN, J_DEPUTY, M_INSIDE, RESIDENTIAL, Z_CONTAINED, Z_PRESS)

STAT_KEYS = ("farming", "medical", "mechanic", "firearm", "fitness", "driving")


def youth(H, m) -> float:
    """How much being young counts against leading grown-ups."""
    a = int(H.age[m])
    return 6.0 if a < 16 else 4.0 if a < 18 else 1.5 if a < 21 else 0.0


@dataclass
class Group:
    gid: int
    kind: str                     # family | band | enclave | raid
    leader: int
    members: list = field(default_factory=list)
    base_b: int = -1
    created: int = 0
    gate_skill: float = 0.0       # 0 = open gate
    broadcast: bool = False
    quiet: bool = False           # noise discipline (no talking after dark, lamps out)
    no_engines: bool = False
    parent: int = -1              # raid party -> enclave
    target_b: int = -1
    raids: int = 0
    name: str = ""
    next_raid_tick: int = 0       # enclave: no new raid talk before this (after one is called off)
    # raid party: every raid ends in exactly one raid_end event
    raid_state: str = ""          # out | returning | done
    party0: list = field(default_factory=list)
    leader0: int = -1
    raided: bool = False
    haul: float = 0.0
    hens: int = 0                 # raid party: hens carried home (the combat log)
    why_back: str = ""            # why they turned back without raiding
    turn_tick: int = -1
    detours: int = 0
    turned_away: dict = field(default_factory=dict)   # person -> tick the gate last refused them
    # clearing parties: a raid group sent out to kill the dead near the enclave, not to take from people
    mission: str = "raid"         # raid | clear
    next_clear_tick: int = 0      # enclave: no clearing before this
    kills0: int = 0               # the party's kills when it set out
    target_n: int = 0             # how many dead they set out to deal with
    clear_score: float = 0.0      # enclave: how its clearing parties have gone (kills up, losses down a lot)
    # hunger (scarcity.py)
    ration: float = 1.0           # share of a meal each member takes from the stores
    eats_last: bool = False       # the leader takes half of that
    split_tick: int = -10 ** 9
    turn_out_tick: int = -10 ** 9
    # how it is run (rule.py)
    style: str = ""               # strong | fear | council
    style_tick: int = -10 ** 9
    away_leader: int = -1         # the leader, out on a raid or a clearing party
    rival: int = -1               # who is courting the group
    court_tick: int = 0
    court_how: str = ""
    challenge_tick: int = -10 ** 9
    shaken_until: int = -1        # lost people on a raid: looks weak for a while
    pending_split: tuple = None   # a contested succession's loser may leave with their backers
    seen_leader: int = -1
    courted: dict = None          # (rival, leader) -> last tick the rival was at it
    court_logged: bool = False
    leader_out_since: int = -1    # enclave: when the leader last left home (not on a raid)


class Social:
    def __init__(self, sim):
        self.sim = sim
        H = sim.H
        self.N = H.n
        self.trust: dict[int, float] = {}
        self.groups: dict[int, Group] = {}
        self.next_gid = 0
        self.safe_places: dict[int, dict] = {}   # building -> {"kind", "gid", "skills"}
        self.bonds: dict[int, set] = {}           # person -> people they're bonded to (trust 7+ one way, 6+ back; not family)
        self.base_known: dict[int, set] = {}      # town -> set of well-known places
        cfg = sim.cfg.social
        self.default = cfg.default_trust
        short = {"house": K.B_HOUSE, "apartment": K.B_APARTMENT, "farmhouse": K.B_FARMHOUSE, "cabin": K.B_CABIN,
                 "grocery": K.B_GROCERY, "store": K.B_STORE, "pharmacy": K.B_PHARMACY, "gunshop": K.B_GUNSHOP,
                 "hospital": K.B_HOSPITAL, "clinic": K.B_CLINIC, "school": K.B_SCHOOL, "church": K.B_CHURCH,
                 "office": K.B_OFFICE, "factory": K.B_FACTORY, "depot": K.B_DEPOT, "sheriff": K.B_SHERIFF,
                 "fire": K.B_FIRE, "gas": K.B_GAS, "restaurant": K.B_RESTAURANT, "motel": K.B_MOTEL,
                 "nursing": K.B_NURSING, "shed": K.B_SHED, "bunker": K.B_BUNKER, "radio": K.B_RADIO}
        self._enclave_types = {short[x] for x in (cfg.get("enclave_buildings") or list(short))}
        wb = sim.world.b
        public = {B_HOSPITAL, B_SHERIFF, B_GROCERY, B_PHARMACY, B_DEPOT}
        for bid in range(sim.world.n_b):
            t = int(wb["type"][bid])
            if t in public or bid in sim.world.b_names and t not in RESIDENTIAL:
                town = int(wb["town"][bid])
                self.base_known.setdefault(town, set()).add(bid)
        seat_known = self.base_known.get(0, set())
        for town in list(self.base_known):
            self.base_known[town] |= {b for b in seat_known if int(wb["type"][b]) in public}
        self.base_known.setdefault(-1, set()).update(b for b in seat_known if int(wb["type"][b]) in public)
        self.radio_pairs: set[tuple[int, int]] = set()

    # ------------------------------------------------------------ trust
    def _key(self, i: int, j: int) -> int:
        return i * self.N + j

    def base_trust(self, i: int, j: int) -> float:
        H = self.sim.H
        if H.hh[i] == H.hh[j]:
            return self.sim.cfg.social.family_trust
        if H.work[i] >= 0 and H.work[i] == H.work[j]:
            return self.sim.cfg.social.coworker_trust
        if H.job[j] == J_DEPUTY:
            return self.default + 1.5    # the uniform
        return self.default

    def get(self, i: int, j: int) -> float:
        v = self.trust.get(self._key(i, j))
        return self.base_trust(i, j) if v is None else v

    def adjust(self, i: int, j: int, delta: float, why: str, quiet: bool = False) -> None:
        if i == j:
            return
        H = self.sim.H
        old = self.get(i, j)
        new = float(np.clip(old + delta * float(H.trust_rate[i]), 0.0, 10.0))
        self.trust[self._key(i, j)] = new
        drop = old - new
        if drop > 0:
            k = (i, j)
            self._drops = getattr(self, "_drops", {})
            peak = max(self._drops.get(k, old), old)
            self._drops[k] = peak
            if peak - new > H.max_trust_drop[i]:
                H.max_trust_drop[i] = peak - new
        if not quiet and (abs(new - old) >= 0.5 or int(new) != int(old)):
            self.sim.log.ev("trust", a=i, b=j, v=round(new, 1), d=round(new - old, 2), why=why)
        if new >= 7.0 > old and j not in self.bonds.get(i, ()) and H.hh[i] != H.hh[j] and self.get(j, i) >= 6.0:
            self.bonds.setdefault(i, set()).add(j)
            self.bonds.setdefault(j, set()).add(i)
            self.sim.log.ev("bond", a=i, b=j, why=why)
        elif new < 5.0 <= old and j in self.bonds.get(i, ()):
            self.bonds[i].discard(j)
            self.bonds.get(j, set()).discard(i)
            self.sim.log.ev("bond_broken", a=i, b=j, why=why)

    def set(self, i: int, j: int, value: float, why: str, quiet: bool = False) -> None:
        self.adjust(i, j, (value - self.get(i, j)) / max(0.05, float(self.sim.H.trust_rate[i])), why, quiet=quiet)

    # ------------------------------------------------------------ knowledge
    def known_places(self, i: int) -> set:
        H = self.sim.H
        town = int(self.sim.world.b["town"][H.home[i]])
        out = set(self.base_known.get(town, ()))
        out.add(int(H.home[i]))
        if H.work[i] >= 0:
            out.add(int(H.work[i]))
        extra = H.known.get(i)
        if extra:
            out |= extra
        return out

    def learn(self, i: int, b: int, source: str, frm: int = -1, log: bool = True) -> bool:
        H = self.sim.H
        s = H.known.setdefault(i, set())
        if b in s or b == H.home[i]:
            return False
        s.add(b)
        if log and source != "visited" and (source != "talk" or self.interesting(b) >= 1.5):
            self.sim.log.ev("learn", a=i, bld=b, via=source, b=frm if frm >= 0 else None)
        return True

    def interesting(self, b: int) -> float:
        """How worth-mentioning a place is (food, safety)."""
        wb = self.sim.world.b
        v = min(1.0, float(wb["food"][b]) / 300.0) + (1.5 if b in self.safe_places else 0)
        v += 0.5 * (int(wb["hens"][b]) > 0) + 0.5 * bool(wb["well"][b])
        return v

    def gossip(self) -> None:
        """Hourly: people sharing a building talk about places they know."""
        sim = self.sim
        H = sim.H
        rng = sim.rng
        p = sim.cfg.social.gossip_prob_per_hour
        inside = np.flatnonzero(H.alive & H.aware & (H.b >= 0) & ~H.asleep & ~H.dependent)
        if len(inside) < 2:
            return
        b = H.b[inside]
        order = np.argsort(b, kind="stable")
        inside, b = inside[order], b[order]
        ub, start, cnt = np.unique(b, return_index=True, return_counts=True)
        for bb, s, c in zip(ub, start, cnt):
            if c < 2:
                continue
            ppl = inside[s:s + c]
            talkers = ppl[rng.random(len(ppl)) < p * (H.sociability[ppl] / 5.0)]
            for t in talkers[:20]:
                listener = int(ppl[rng.integers(len(ppl))])
                if listener == t:
                    continue
                self._tell(int(t), listener, "talk")

    def _tell(self, t: int, listener: int, via: str) -> None:
        sim = self.sim
        H = sim.H
        extra = H.known.get(t)
        if extra:
            cands = sorted(extra)
            weights = np.array([self.interesting(c) for c in cands])
            if weights.max() >= 0.5:
                c = cands[int(sim.rng.choice(len(cands), p=weights / weights.sum()))]
                self.learn(listener, c, via, t)
        if H.knows_sound_rule[t] and not H.knows_sound_rule[listener] and sim.rng.random() < 0.5:
            H.knows_sound_rule[listener] = True
            sim.log.ev("learn_rule", a=listener, b=t, via=via)

    # ------------------------------------------------------------ groups
    def new_group(self, kind: str, leader: int, members, base_b: int = -1, name: str = "", what: str = "") -> Group:
        g = Group(self.next_gid, kind, leader, [], base_b, self.sim.tick, name=name)
        self.next_gid += 1
        self.groups[g.gid] = g
        for m in [leader] + [m for m in members if m != leader]:
            self.join(g.gid, m, log=False)
        self.sim.log.ev("group_formed", g=g.gid, kind=kind, a=leader, members=list(map(int, g.members)), bld=base_b if base_b >= 0 else None,
                        what=what or None)
        return g

    def join(self, gid: int, i: int, log: bool = True) -> None:
        H = self.sim.H
        old = int(H.group[i])
        if old == gid:
            return
        if old >= 0:
            self.leave(i, quiet=True)
        g = self.groups[gid]
        g.members.append(i)
        H.group[i] = gid
        if not hasattr(self, "joined"):
            self.joined = {}
        self.joined[int(i)] = self.sim.tick       # when they last threw in with a group (mood.together)
        if i != g.leader:
            H.action[i] = A_FOLLOW
        if log:
            self.sim.log.ev("group_join", g=gid, a=i, leader=g.leader)

    def leave(self, i: int, quiet: bool = False, why: str = "") -> None:
        H = self.sim.H
        gid = int(H.group[i])
        if gid < 0:
            return
        g = self.groups.get(gid)
        H.group[i] = -1
        if H.action[i] == A_FOLLOW:
            H.action[i] = A_STAY
        H.decide_now[i] = True
        if g is None:
            return
        if i in g.members:
            g.members.remove(i)
        if not quiet:
            self.sim.log.ev("group_leave", g=gid, a=i, leader=g.leader, why=why)
        if g.leader == i:
            self.pick_leader(g)
        if not g.members:
            self.dissolve(g)

    def pick_leader(self, g: Group) -> None:
        H = self.sim.H
        alive = [m for m in g.members if H.alive[m] and not H.dependent[m]]
        if not alive:
            for m in list(g.members):
                H.group[m] = -1
            g.members = []
            self.dissolve(g)
            return
        def score(m):
            return float(H.leadership[m]) + 0.5 * float(H.nerve[m]) + (1.5 if H.job[m] == J_DEPUTY else 0) \
                + sum(self.get(o, m) for o in alive if o != m) / max(1, len(alive) - 1) * 0.3 \
                - youth(H, m)                             # a child leads only when no adult is left
        new = max(alive, key=score)
        old = g.leader
        quiet = getattr(self, "_quiet_leaders", False)
        before = self.sim.log.counts.get("succession", 0)
        if not quiet and self.sim.rule.on and old >= 0 and not H.alive[old]:
            new = self.sim.rule.succession(g, old, alive, score, new)
            quiet = self.sim.log.counts.get("succession", 0) > before
        g.leader = new
        H.action[new] = A_STAY if H.action[new] == A_FOLLOW else H.action[new]
        H.decide_now[new] = True
        if new != old and not quiet:
            self.sim.log.ev("new_leader", g=g.gid, a=new, old=old,
                            why=("died" if not H.alive[old] else "left") if old >= 0 else None,
                            young=int(H.age[new]) if H.age[new] < 16 else None)

    def dissolve(self, g: Group) -> None:
        H = self.sim.H
        if g.kind == "raid" and g.raid_state in ("out", "returning"):
            alive = [m for m in g.party0 if H.alive[m]]
            self._raid_end(g, "fell_apart" if alive else "wiped_out")
        for m in g.members:
            if H.group[m] == g.gid:
                H.group[m] = -1
                if H.action[m] == A_FOLLOW:
                    H.action[m] = A_STAY
                H.decide_now[m] = True
        g.members = []
        self.groups.pop(g.gid, None)
        if g.base_b in self.safe_places and self.safe_places[g.base_b].get("gid") == g.gid:
            self.safe_places.pop(g.base_b, None)
        self.sim.log.ev("group_end", g=g.gid)

    def leads_elsewhere(self, p: int, g=None) -> bool:
        """p leads (or is away from) an enclave other than g: here as a visitor, not a recruit."""
        own = self.groups.get(int(self.sim.H.group[p]))
        if own is not None and own is not g and own.kind == "enclave" and own.leader == p:
            return True
        return any(x.kind == "enclave" and x is not g and x.away_leader == p for x in self.groups.values()) \
            if own is not None and own.kind == "raid" else False

    def member_died(self, i: int) -> None:
        H = self.sim.H
        gid = int(H.group[i])
        if gid >= 0:
            self.leave(i, quiet=True)

    # ------------------------------------------------------------ enclaves
    def daily(self) -> None:
        self._form_enclaves()
        self.sim.rule.daily()
        self.sim.scarcity.daily()
        for g in list(self.groups.values()):
            if g.kind == "enclave" and g.gid in self.groups:
                self._enclave_policy(g)
        self._dissent()

    def _form_enclaves(self) -> None:
        sim = self.sim
        H = sim.H
        cfg = sim.cfg.social
        if sim.recovery.active:
            return                      # the trucks are back: nobody digs in any more
        inside = np.flatnonzero(H.alive & H.aware & (H.b >= 0) & ~H.infected)
        if len(inside) == 0:
            return
        cnt = np.bincount(H.b[inside], minlength=sim.world.n_b)
        for b in np.flatnonzero(cnt >= cfg.enclave_min_size):
            b = int(b)
            if b in self.safe_places or sim.b_breached[b] or int(sim.world.b["type"][b]) not in self._enclave_types:
                continue
            ppl = [int(p) for p in inside[H.b[inside] == b]]
            if len({int(H.hh[p]) for p in ppl}) < cfg.enclave_min_households or sim.days_elapsed < cfg.enclave_settle_days:
                continue
            # people sheltering together, not an apartment block of neighbors
            if sum(1 for p in ppl if H.home[p] != b) < cfg.enclave_min_size * 0.6:
                continue
            # settled: most of them have been here a while
            settled = sum(1 for p in ppl if sim.tick - H.action_tick[p] > cfg.enclave_settle_days * sim.ticks_per_day * 0.3)
            if settled < len(ppl) * 0.5:
                continue
            # enough food to make staying a plan rather than a wait
            food = float(sim.world.b["food"][b]) + float(H.food[ppl].sum())
            if food / len(ppl) < cfg.enclave_min_food_days and not any(
                    H.group[p] >= 0 and self.groups.get(int(H.group[p])) and self.groups[int(H.group[p])].kind == "enclave" for p in ppl):
                continue
            existing = [self.groups[int(H.group[p])] for p in ppl if H.group[p] >= 0 and self.groups.get(int(H.group[p])) and self.groups[int(H.group[p])].kind == "enclave"]
            if existing:
                g = existing[0]
            else:
                cand = [p for p in ppl if not H.dependent[p]]
                if not cand:
                    continue                # children and the bedridden: nobody to lead them
                leader = max(cand, key=lambda m: float(H.leadership[m]) + 0.5 * float(H.nerve[m]) + (2.0 if H.job[m] == J_DEPUTY else 0.0)
                             + (2.0 if H.home[m] == b else 0.0) - youth(H, m))
                g = self.new_group("enclave", leader, [], base_b=b, name=sim.world.building_label(b))
                L = leader
                pragmatic = float(H.compassion[L]) < 6.0
                g.gate_skill = 6.0 if pragmatic else 0.0
                # broadcasting takes a transmitter and a leader who wants people (or their skills)
                g.broadcast = bool((sim.world.b["radio"][b] >= 2 or H.radio[L] == 2) and
                                   (float(H.sociability[L]) >= 5.5 or g.gate_skill > 0))
            for p in ppl:
                if H.group[p] != g.gid and not (sim.rule.on and self.leads_elsewhere(p, g)):
                    self.join(g.gid, p)
            self.safe_places[b] = {"gid": g.gid, "gate": g.gate_skill}
            sim.log.ev("enclave", g=g.gid, a=g.leader, bld=b, size=len(g.members), gate=g.gate_skill)

    def _enclave_policy(self, g: Group) -> None:
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        L = g.leader
        members = [m for m in g.members if H.alive[m]]
        if not members:
            self.dissolve(g)
            return
        b = g.base_b
        here = [m for m in members if H.b[m] == b]     # who can go out: not the ones away on errands
        food_days = (float(wb["food"][b]) + float(H.food[members].sum())) / max(1, len(members))
        # leaders who know what noise does impose discipline
        if H.knows_sound_rule[L] and not g.quiet:
            g.quiet = True
            g.no_engines = float(H.nerve[L]) < 8
            sim.log.ev("rules", g=g.gid, a=L, quiet=True, no_engines=g.no_engines)
        # gate tightens as food per head drops
        # (with some give either side, and no loosening within a few days of tightening: a raid's haul
        # or a week's eating shouldn't flip the rule back and forth)
        if food_days < 120 and float(H.compassion[L]) < 7.5:
            new_gate = 7.0 if food_days < 35 else 6.0 if (food_days > 55 or g.gate_skill < 6.0) else g.gate_skill
            if sim.rule.style(g) == "fear":
                new_gate = 7.0                  # rule by fear: nobody gets in who isn't useful
            loosen = new_gate < g.gate_skill
            if new_gate != g.gate_skill and not (loosen and sim.tick - getattr(g, "gate_tick", -10 ** 9) < 4 * sim.ticks_per_day):
                g.gate_skill = new_gate
                g.gate_tick = sim.tick
                sim.log.ev("gate_policy", g=g.gid, a=L, skill=new_gate)
        if b in self.safe_places:
            self.safe_places[b]["gate"] = g.gate_skill
        # running short: a leader who'd rather not fight sends someone to trade with another enclave first
        if food_days < float(sim.cfg.social.get("trade_food_days_threshold", 30)) and len(members) >= 6 and sim.day >= 8 \
                and sim.tick >= getattr(g, "next_trade_tick", 0) \
                and (float(H.violence[L]) < 6 or float(H.compassion[L]) >= 6):
            if self._plan_trade(g, members, food_days):
                return
        # strong enough, and the dead are close: go out and clear them
        if self._plan_clearing(g, here, food_days):
            return
        # raid when food will run out and someone knows where there is more
        if food_days < sim.cfg.social.raid_food_days_threshold and g.raids < 6 and len(members) >= 8 \
                and sim.day >= 10 and sim.tick >= g.next_raid_tick:
            self._plan_raid(g, here, food_days)

    CLEAR_RADIUS_M = 2500.0
    CLEAR_PATCH_M = 300.0

    def _clear_power(self, m: int) -> float:
        """What one person brings to a fight with the dead."""
        H = self.sim.H
        if H.gun[m] > 0 and H.ammo[m] >= 10:
            return 1.0 + float(H.firearm[m]) / 4
        return float(H.melee[m]) / 6

    def _plan_clearing(self, g: Group, members, food_days: float) -> bool:
        """An enclave that feels strong goes out to kill the crowd of dead nearest its walls.
        The fewer they are against the party and the bolder the leader, the likelier;
        they judge the crowd by eye, so sometimes they take on more than they think."""
        sim = self.sim
        H, Z = sim.H, sim.Z
        wb = sim.world.b
        cfg = sim.cfg.social
        if not cfg.get("clearing", True) or sim.day < int(cfg.get("clear_min_day", 4)) or sim.tick < g.next_clear_tick:
            return False
        L = g.leader
        able = [m for m in members if not H.dependent[m] and H.age[m] >= 16 and H.mobile[m] and not H.infected[m]
                and float(H.fitness[m]) >= 4 and float(H.nerve[m]) >= 5 and m not in sim.intents.of]
        if len(able) < 4:
            return False
        party = sorted(able, key=lambda m: -self._clear_power(m))[:8]
        if L in able and L not in party:
            party = [L] + party[:7]
        strength = sum(self._clear_power(m) for m in party)
        if strength < 3.0:
            return False
        n = Z.n
        bx, by = float(wb["x"][g.base_b]), float(wb["y"][g.base_b])
        out = np.flatnonzero(Z.alive[:n] & (Z.b[:n] < 0) & (Z.state[:n] != Z_CONTAINED))   # not the ones locked away
        if len(out) == 0:
            return False
        # parties that came home with kills and nobody lost go further out next time
        reach = self.CLEAR_RADIUS_M * min(2.0, 1.0 + 0.12 * max(0.0, g.clear_score))
        near = out[np.hypot(Z.x[out] - bx, Z.y[out] - by) < reach]
        if len(near) < 4:
            return False
        cell = self.CLEAR_PATCH_M
        keys = (Z.x[near] // cell).astype(np.int64) * 1_000_000 + (Z.y[near] // cell).astype(np.int64)
        v, cnt = np.unique(keys, return_counts=True)
        k = int(np.argmax(cnt))
        patch = near[keys == v[k]]
        size = len(patch)
        if size < 3:
            return False                  # a straggler or two isn't worth the risk of going out
        seen = size * float(np.exp(sim.rng.normal(0.0, 0.4)))      # counted by eye, from a window
        # what they've learned of the dead out there: easy to put down, or not
        confidence = strength * 5.0 / max(1.0, seen) * min(3.0, max(0.3, float(np.exp(0.25 * g.clear_score))))
        bold = (float(H.nerve[L]) + 0.5 * float(H.violence[L]) + 0.3 * float(H.leadership[L])) / 10
        pressing = int(((Z.state[near] == Z_PRESS) & (Z.tb[near] == g.base_b)).sum())
        urge = 1.0 + (0.8 if pressing >= 3 else 0.0) + (0.5 if food_days < 20 else 0.0)
        p = min(0.5, 0.12 * min(confidence, 3.0) * bold * urge) if confidence >= 0.9 else 0.0
        g.next_clear_tick = sim.tick + sim.ticks_per_day           # think about it again tomorrow
        if sim.rng.random() >= p:
            return False
        tx, ty = float(Z.x[patch].mean()), float(Z.y[patch].mean())
        cand = sim.world.b_tree.query((tx, ty), k=4)[1]
        tgt = next((int(c) for c in np.atleast_1d(cand) if int(c) != g.base_b), -1)
        if tgt < 0:
            return False
        g.next_clear_tick = sim.tick + 2 * sim.ticks_per_day
        if sim.rule.style(g) == "council" and not sim.rule.vote(
                g, "clearing", lambda m: float(H.nerve[m]) / 10.0 + (0.2 if pressing >= 3 else 0.0), target=tgt):
            return False
        sim.log.ev("clear_planned", g=g.gid, a=L, bld=tgt, party=party, n=size, seen=round(seen),
                   strength=round(strength, 1), pressing=pressing or None)
        self._quiet_leaders = True
        raid = self.new_group("raid", L, party, base_b=g.base_b, name=f"clearing party from {g.name}", what="clearing party")
        self._quiet_leaders = False
        if sim.rule.on and L in party:
            sim.rule.leader_out(g, L)
        raid.mission = "clear"
        raid.parent = g.gid
        raid.target_b = tgt
        raid.raid_state = "out"
        raid.party0 = list(party)
        raid.leader0 = L
        raid.target_n = size
        raid.kills0 = int(sum(int(H.kills[m]) for m in party))
        sim.actions.start(L, A_RAID, tgt)
        return True

    def resolve_clearing(self, raid: Group, b: int) -> None:
        """The clearing party has reached the patch: what's left of the crowd, and anything worth carrying."""
        sim = self.sim
        H, Z = sim.H, sim.Z
        wb = sim.world.b
        party = [m for m in raid.members if H.alive[m]]
        x, y = float(wb["x"][b]), float(wb["y"][b])
        n = Z.n
        left = int((Z.alive[:n] & (Z.b[:n] < 0) & (Z.state[:n] != Z_CONTAINED)
                    & (np.hypot(Z.x[:n] - x, Z.y[:n] - y) < self.CLEAR_PATCH_M)).sum())
        # nobody lives here any more: whatever is in it is theirs
        took = 0.0
        if not sim.people_in(b) or all(p in raid.members for p in sim.people_in(b)):
            took = min(float(wb["food"][b]) * 0.85, sim.days_fit(sim.party_room_kg(party, b), "food"))
            wb["food"][b] -= took
            wb["food"][raid.base_b] += took
        raid.raided = True
        raid.haul = took
        raid.raid_state = "returning"
        raid.turn_tick = sim.tick
        kills = int(sum(int(H.kills[m]) for m in raid.party0)) - raid.kills0
        sim.log.ev("clear", g=raid.gid, a=raid.leader, bld=b, kills=kills, left=left, food=round(took) or None, party=party)
        sim.actions.start(raid.leader, A_RAID, raid.base_b)

    def _plan_trade(self, g: Group, members, food_days: float) -> bool:
        """Offer what we have spare (ammunition, medicine, clean water, a skill) to an enclave with food."""
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        g.next_trade_tick = sim.tick + 3 * sim.ticks_per_day
        known = set()
        for m in members:
            known |= H.known.get(m, set())
        bx, by = float(wb["x"][g.base_b]), float(wb["y"][g.base_b])
        best, bs = None, 0.0
        for c in sorted(known & self.safe_places.keys()):       # sorted: a tie goes the same way after a reload
            g2 = self.groups.get(self.safe_places[c]["gid"])
            if g2 is None or g2.gid == g.gid or g2.kind != "enclave":
                continue
            heads = max(1, sum(1 for m in g2.members if H.alive[m]))
            per = float(wb["food"][c]) / heads
            d = float(np.hypot(wb["x"][c] - bx, wb["y"][c] - by))
            if per < 40 or d > 25000:
                continue
            s = per / (1 + d / 5000)
            if s > bs:
                best, bs = c, s
        if best is None:
            return False
        b = g.base_b
        if wb["ammo"][b] >= 150:
            offer = ("ammo", 100.0)
        elif wb["meds"][b] >= 8:
            offer = ("meds", 6.0)
        elif sim.has_water(b) and not sim.has_water(best):
            offer = ("water", 40.0)
        else:
            offer = ("work", 0.0)
        able = sim.intents._able([m for m in members if m != g.leader])
        if not able:
            return False
        runner = max(able, key=lambda m: float(H.sociability[m]) + 0.5 * float(H.nerve[m]) + float(sim.rng.random()))
        sim.intents.open(runner, "trade", b, best, [m for m in members if m != runner],
                         left=food_days, offer=offer, partner=self.safe_places[best]["gid"])
        return True

    def _plan_raid(self, g: Group, members, food_days: float) -> None:
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        known = set()
        for m in members:
            known |= H.known.get(m, set())
        bx, by = float(wb["x"][g.base_b]), float(wb["y"][g.base_b])
        best, bs = None, 0.0
        for c in sorted(known):                                  # sorted: a tie goes the same way after a reload
            if c == g.base_b or c in self.safe_places and self.safe_places[c].get("gid") == g.gid:
                continue
            food = float(wb["food"][c]) + 30.0 * int(wb["hens"][c])
            d = float(np.hypot(wb["x"][c] - bx, wb["y"][c] - by))
            if food < 150 or d > 30000:
                continue
            s = food / (1 + d / 5000)
            if s > bs:
                best, bs = c, s
        if best is None:
            return
        L = g.leader
        # the leader weighs it: the hungrier, the more likely
        thr = float(sim.cfg.social.raid_food_days_threshold)
        if sim.rng.random() > min(0.9, 0.1 + 0.7 * (thr - food_days) / thr + float(H.violence[L]) / 20 - float(H.compassion[L]) / 25):
            return
        fit = sorted([m for m in members if m != L and not H.dependent[m] and H.fitness[m] >= 5],
                     key=lambda m: -float(H.fitness[m]))
        # the person who told everyone about the place is brought along
        party = [L] + fit[:7]
        src = [m for m in members if best in H.known.get(m, set()) and m not in party]
        if src:
            party.append(src[0])
        sim.log.ev("raid_planned", g=g.gid, a=L, bld=best, party=party, food_days=round(food_days, 1))
        # the party has its say: the kind-hearted, the frightened, and those who don't trust the leader object
        objectors = [m for m in party[1:] if float(H.compassion[m]) >= 6.5 or float(H.nerve[m]) < 4
                     or self.get(m, L) < 4.0]
        hunger = max(0.0, min(1.0, (thr - food_days) / thr))        # starving people argue less
        p_off = (len(objectors) / max(1, len(party) - 1)) * (0.4 + float(H.compassion[L]) / 15) * (1 - 0.6 * hunger)
        if sim.rule.style(g) == "council":
            # a council puts it to everyone, not just the party
            ok = sim.rule.vote(g, "raid", lambda m: 0.25 + 0.6 * hunger + float(H.violence[m]) / 20 - float(H.compassion[m]) / 25,
                               target=best)
            objectors = [] if ok else objectors or [m for m in party[1:]][:1]
            p_off = 0.0 if ok else 1.0
        if objectors and sim.rng.random() < p_off:
            g.next_raid_tick = sim.tick + 3 * sim.ticks_per_day
            sim.log.ev("raid_end", g=g.gid, a=L, bld=best, outcome="called_off", objectors=objectors)
            for m in objectors:
                self.adjust(m, L, 0.5, "listened to us")
            return
        self._quiet_leaders = True       # whoever minds the place while the raid is out isn't news
        raid = self.new_group("raid", L, party, base_b=g.base_b, name=f"raid from {g.name}")
        self._quiet_leaders = False
        raid.parent = g.gid
        raid.target_b = best
        g.next_raid_tick = sim.tick + int(sim.cfg.social.get("raid_gap_days", 5)) * sim.ticks_per_day
        raid.raid_state = "out"
        raid.party0 = list(party)
        raid.leader0 = L
        g.raids += 1
        if sim.rule.on:
            sim.rule.leader_out(g, L)
        sim.actions.start(L, A_RAID, best)

    def resolve_raid(self, raid: Group, b: int) -> None:
        """The raid party has arrived at the target."""
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        L = raid.leader
        defenders = [p for p in sim.people_in(b) if p not in raid.members and H.alive[p]]
        party = [m for m in raid.members if H.alive[m]]
        violent = float(H.violence[L]) >= 6.5
        killed = []
        fight = None
        rng = sim.rng
        if defenders:
            # who stands and fights: the armed and the steady. A violent party comes in shooting; a quiet one
            # is met at the door only by someone with a gun and the nerve to use it
            able = [d for d in defenders if H.aware[d] and not H.asleep[d] and not H.dependent[d] and H.mobile[d]]
            armed = [d for d in able if H.gun[d] > 0 and H.ammo[d] > 0 and H.nerve_eff(d) >= 5.5]
            stand = [d for d in able if H.nerve_eff(d) >= 5.0 and (H.gun[d] > 0 and H.ammo[d] > 0 or H.melee_w[d] > 0)]
            if violent or (armed and rng.random() < 0.5):
                # someone on watch sees them coming across the yard; otherwise it starts at the door
                watched = any(H.action[d] == A_GUARD for d in defenders) or b in self.safe_places
                d0 = 120.0 if watched and armed else 4.0
                fight = skirmish(sim, party, stand if violent else armed, d0=d0, b=b, b_cover=0.6,
                                 leaders=(L, -1))
                killed = [d for d in fight["dead"] if d in defenders]
                if fight["fired"]:
                    sim.gunshot(float(wb["x"][b]), float(wb["y"][b]), b)
                if fight["broke"] == "a":
                    self._repelled(raid, b, defenders, party, fight)
                    return
            if violent:
                # and the ones who didn't fight
                for d in [d for d in defenders if H.alive[d] and (fight is None or d not in stand)]:
                    if rng.random() < 0.35:
                        killed.append(d)
                        sim.kill(d, D_HUMAN)
                        sim.gunshot(float(wb["x"][b]), float(wb["y"][b]), b)
            party = [m for m in party if H.alive[m]]
        # what they can carry: their backs and whatever they drove; hens in sacks with what room is left
        room = sim.party_room_kg(party, b)
        took_food = min(float(wb["food"][b]) * 0.85, sim.days_fit(room, "food"))
        room -= took_food * float(sim.cfg.humans.carry.food_kg)
        hens = int(min(int(wb["hens"][b]), max(0.0, room) // 2.5))
        took_meds = float(wb["meds"][b])
        took_chronic = float(wb["chronic"][b])
        wb["food"][b] -= took_food
        wb["hens"][b] -= hens
        wb["meds"][b] = 0
        wb["chronic"][b] = 0
        base = raid.base_b
        wb["food"][base] += took_food + hens * 6
        wb["meds"][base] += took_meds
        wb["chronic"][base] += took_chronic
        sim.log.ev("raid", g=raid.gid, a=L, bld=b, food=round(took_food), hens=hens, meds=round(took_meds),
                   defenders=defenders, killed=killed, party=party,
                   lost=[m for m in raid.party0 if not H.alive[m]] or None,
                   shots=fight["shots"] if fight else None)
        for d in defenders:
            for m in party:
                self.set(d, m, min(self.get(d, m), 1.0), "raided", quiet=True)
            # relatives in the party: the worst betrayal
            for m in party:
                if H.hh[m] == H.hh[d] or self.get(d, m) >= 6:
                    self.set(d, m, 1.0, "betrayed")
        for m in party:
            for d in defenders:
                self.adjust(m, d, -0.5, "raided them", quiet=True)
            if float(H.compassion[m]) >= 7 and m != L:
                self.adjust(m, L, -2.5, "made me raid")
        sim.counters["raids"] += 1
        raid.raided = True
        raid.haul = took_food
        raid.hens = hens
        raid.raid_state = "returning"
        raid.turn_tick = sim.tick
        # head home
        sim.actions.start(L, A_RAID, base)

    def _repelled(self, raid: Group, b: int, defenders: list, party: list, fight: dict) -> None:
        """The people inside fought them off: nothing taken, the dead and the wounded to carry home."""
        sim = self.sim
        H = sim.H
        sim.counters["raids_repelled"] = sim.counters.get("raids_repelled", 0) + 1
        sim.log.ev("raid_repelled", g=raid.gid, a=raid.leader, bld=b, defenders=defenders,
                   killed=[p for p in fight["dead"] if p in defenders] or None,
                   lost=[m for m in party if not H.alive[m]] or None, down=fight["down"] or None, shots=fight["shots"])
        for d in defenders:
            for m in party:
                self.set(d, m, min(self.get(d, m), 1.0), "raided", quiet=True)
        for d in defenders:
            for q in defenders:
                if d != q and H.alive[d] and H.alive[q]:
                    self.adjust(d, q, 0.8, "held the door with me", quiet=True)
        raid.raided = False
        raid.haul = 0.0
        raid.raid_state = "returning"
        raid.why_back = "repelled"
        raid.turn_tick = sim.tick
        L = raid.leader
        if H.alive[L]:
            sim.actions.start(L, A_RAID, raid.base_b)

    RAID_OUT_DAYS = 1.5            # to reach the target, or they give up
    RAID_BACK_DAYS = 1.5           # to get home once they've turned for home, or they scatter
    RAID_MAX_DETOURS = 5           # times the dead can drive them off course

    def raid_watch(self) -> None:
        """Keep raid parties moving, and end the ones that can't go on."""
        sim = self.sim
        H = sim.H
        for g in [g for g in self.groups.values() if g.kind == "raid" and g.raid_state in ("out", "returning")]:
            dead = [m for m in g.party0 if not H.alive[m]]
            if g.raid_state == "out":
                why = None
                if not H.alive[g.leader0]:
                    why = "lost_leader"
                elif len(dead) >= max(2, (len(g.party0) + 1) // 2):
                    why = "losses"
                elif sim.tick - g.created > self.RAID_OUT_DAYS * sim.ticks_per_day:
                    why = "too_long"
                elif g.detours > self.RAID_MAX_DETOURS:
                    why = "cut_off"
                if why:
                    g.raid_state = "returning"
                    g.why_back = why
                    g.turn_tick = sim.tick
                    sim.log.ev("raid_turn_back", g=g.gid, a=g.leader, bld=g.target_b, why=why, lost=dead or None)
                    if H.alive[g.leader]:
                        sim.actions.start(g.leader, A_RAID, g.base_b)
                    continue
            elif sim.tick - g.turn_tick > self.RAID_BACK_DAYS * sim.ticks_per_day:
                self._raid_end(g, "scattered")
                party = list(g.members)
                self.dissolve(g)
                if sim.rule.on:
                    sim.rule.scattered(g, party)
                continue
            # the leader got pulled away (fled, hid, sheltered for the night): back on course once it's quiet
            L = g.leader
            if not H.alive[L] or H.action[L] == A_RAID or sim.threat[L] >= 1.0 or H.moving[L] or H.mode[L] == M_VEHICLE:
                continue
            goal = g.target_b if g.raid_state == "out" else g.base_b
            if H.b[L] == goal:
                if g.raid_state == "out" and g.mission == "clear":
                    self.resolve_clearing(g, goal)
                elif g.raid_state == "out":
                    self.resolve_raid(g, goal)
                else:
                    self.raid_returned(g)
                continue
            g.detours += 1
            sim.actions.start(L, A_RAID, goal)

    def _raid_end(self, g: Group, outcome: str, **extra) -> None:
        sim = self.sim
        H = sim.H
        if g.raid_state == "done":
            return
        g.raid_state = "done"
        alive = [m for m in g.party0 if H.alive[m]]
        lost = [m for m in g.party0 if not H.alive[m]]
        if sim.rule.on:
            sim.rule.raid_lost(self.groups.get(g.parent), len(lost))
        if g.mission == "clear":
            kills = int(sum(int(H.kills[m]) for m in g.party0)) - g.kills0
            home = self.groups.get(g.parent)
            if home is not None:
                home.clear_score += 0.5 * kills / max(1, len(g.party0)) - 1.5 * len(lost)
                if not lost and kills >= 3:
                    home.next_clear_tick = min(home.next_clear_tick, sim.tick + sim.ticks_per_day // 2)
            sim.log.ev("clear_end", g=g.parent, a=g.leader, bld=g.target_b, outcome=outcome, why=g.why_back or None,
                       party=alive, lost=lost or None, kills=kills, n=g.target_n, food=round(g.haul) or None,
                       hours=round((sim.tick - g.created) * sim.dt_min / 60), **extra)
            return
        sim.log.ev("raid_end", g=g.parent, a=g.leader, bld=g.target_b, outcome=outcome,
                   why=g.why_back or None, party=alive, lost=lost or None,
                   food=round(g.haul) if g.raided else None, hens=getattr(g, "hens", 0) or None,
                   hours=round((sim.tick - g.created) * sim.dt_min / 60), **extra)

    def raid_returned(self, raid: Group) -> None:
        sim = self.sim
        H = sim.H
        parent = self.groups.get(raid.parent)
        members = list(raid.members)
        self._raid_end(raid, "home" if raid.raided else "home_empty", home_gone=parent is None or None)
        self.dissolve(raid)
        if parent is None:
            return
        for m in members:
            if H.alive[m]:
                self.join(parent.gid, m, log=False)
        if sim.rule.on:
            sim.rule.came_home(parent, raid, members)
        elif raid.leader in members and H.alive[raid.leader]:
            parent.leader = raid.leader
        if raid.mission == "clear":
            # back with the dead thinned out: the people who stayed think better of the ones who went
            lost = [m for m in raid.party0 if not H.alive[m]]
            kills = int(sum(int(H.kills[m]) for m in raid.party0)) - raid.kills0
            if kills > 0:
                for m in parent.members:
                    if H.alive[m] and m not in raid.party0:
                        self.adjust(m, raid.leader, 0.6 if not lost else 0.2, "cleared the undead")
            for m in members:
                if H.alive[m] and m != raid.leader:
                    self.adjust(m, raid.leader, -1.5 * len(lost) if lost else 0.4, "the clearing")
            return
        # members who disapprove may walk out
        for m in list(parent.members):
            if m == parent.leader or not H.alive[m] or H.age[m] < 13:
                continue
            if float(H.compassion[m]) >= 7.0:
                self.adjust(m, parent.leader, -2.0, "the raid")
                if self.get(m, parent.leader) < 3.0 and sim.rng.random() < 0.6:
                    self.leave(m, why="disgusted by the raid")
                    sim.log.ev("walked_out", a=m, g=parent.gid, why="raid")

    def _dissent(self) -> None:
        """Members whose trust in the leader has collapsed leave."""
        sim = self.sim
        H = sim.H
        for g in list(self.groups.values()):
            if g.kind == "raid":
                continue
            for m in list(g.members):
                if m == g.leader or H.dependent[m] or H.age[m] < 13 or not H.alive[m]:
                    continue
                if self.get(m, g.leader) < 1.5 and sim.rng.random() < (0.1 if g.style == "fear" and sim.rule.on else 0.3):
                    self.leave(m, why="lost trust in leader")

    def gate(self, i: int, g: Group) -> bool:
        """Someone asks to be let into an enclave. The leader's rule decides."""
        sim = self.sim
        H = sim.H
        L = g.leader
        if not H.alive[L]:
            return True
        skill = max(float(getattr(H, s)[i]) for s in STAT_KEYS)
        brings = float(H.food[i]) >= 10 or H.ammo[i] >= 100 or H.meds[i] >= 3
        family = any(H.hh[m] == H.hh[i] for m in g.members)
        ok = family or g.gate_skill <= 0 or skill >= g.gate_skill or brings or H.age[i] < 13
        if not ok and sim.tick - g.turned_away.get(i, -10**9) < sim.ticks_per_day:
            return False                    # asked again the same day: same answer, nothing new to say
        if sim.scarcity.barred_from(i, g.base_b):
            return False                    # they left, or were thrown out, over the food: not back so soon
        if not ok and sim.rng.random() < float(H.compassion[L]) / 25:
            ok = True
        if not ok:
            g.turned_away[i] = sim.tick
        sim.log.ev("gate", a=i, g=g.gid, leader=L, bld=g.base_b, ok=ok, skill=round(skill, 1))
        if ok:
            self.join(g.gid, i)
            mo = sim.mood
            q = int(mo.partner[i]) if mo.on and mo.cfg.get("together", False) else -1
            if q >= 0 and H.alive[q] and H.group[q] != g.gid and H.b[q] == H.b[i] and \
                    math.hypot(float(H.x[q] - H.x[i]), float(H.y[q] - H.y[i])) < 60:
                self.join(g.gid, q)                       # their partner, at the gate with them, comes in too
            for m in g.members:
                if m != i:
                    self.adjust(i, m, 0.3, "let me in", quiet=True)
            self.adjust(i, L, 1.0, "let me in")
            sim.intents.owe(i, L, "let me in")
        else:
            self.adjust(i, L, -2.0, "turned away")
            sim.intents.left_out(i, L, "turned them away at the gate")
            sim.counters["turned_away"] += 1
            sim._refused = getattr(sim, "_refused", {})
            sim._refused.setdefault(i, set()).add(g.base_b)
        return ok

    # ------------------------------------------------------------ radio
    def radio_hour(self) -> None:
        """At 20:00: enclave broadcasts and two-way radio check-ins."""
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        listeners = np.flatnonzero(H.alive & (H.mode != 3) & H.aware & ~H.asleep &
                                   ((H.radio >= 1) | ((H.b >= 0) & (wb["radio"][np.maximum(H.b, 0)] >= 1))))
        for g in list(self.groups.values()):
            if g.kind != "enclave" or not g.broadcast or not H.alive[g.leader]:
                continue
            b = g.base_b
            # the set in the building needs power; a handheld needs batteries
            if not sim.util.b_power[b] and not sim.b_gen_on[b] and H.radio[g.leader] < 2:
                g.broadcast = False
                sim.log.ev("broadcast_lost", g=g.gid, a=g.leader, bld=b)
                continue
            n = 0
            # not everyone is tuned in on a given night
            heard = listeners[sim.rng.random(len(listeners)) < 0.25]
            heard = heard[H.group[heard] != g.gid]
            for p in heard:
                if self.learn(int(p), b, "radio", log=False):
                    n += 1
            if n:
                sim.log.ev("broadcast", g=g.gid, a=g.leader, bld=b, heard=n, gate=g.gate_skill)
        # two-way pairs: family or trusted contacts apart from each other
        def two_way(p):
            return H.radio[p] >= 2 or (H.b[p] >= 0 and wb["radio"][H.b[p]] >= 2)
        silent = self.__dict__.setdefault("_silent", set())
        # a set's order is not part of the run: it can differ after a checkpoint is loaded, and the
        # order here decides who draws which random number. Walk the pairs in one order, always.
        for (a, b2) in sorted(self.radio_pairs):
            if not (H.alive[a] and H.alive[b2]) or not two_way(a) or not two_way(b2):
                # one end stops answering: the other is left listening to static
                for x, y in ((a, b2), (b2, a)):
                    if (x, y) not in silent and H.alive[x] and two_way(x) and H.mode[x] != 3:
                        silent.add((x, y))
                        why = "dead" if not H.alive[y] else "escaped" if H.mode[y] == 3 else "batteries"
                        sim.log.ev("radio_silent", a=int(x), b=int(y), why=why)
                continue
            if self.get(a, b2) < 2.5 or self.get(b2, a) < 2.5:
                continue      # stopped answering
            self._tell(a, b2, "radio")
            self._tell(b2, a, "radio")
            # where they are is the first thing they say
            if H.b[a] >= 0:
                self.learn(b2, int(H.b[a]), "radio", a)
            if H.b[b2] >= 0:
                self.learn(a, int(H.b[b2]), "radio", b2)
            self.adjust(a, b2, 0.15, "radio")
            self.adjust(b2, a, 0.15, "radio")
