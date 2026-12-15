"""Scouting: from a holdout, the stealthiest slips out to look (the `scout:` block).

Every six hours each building people are holding out in may send someone out, not for supplies
that have run out (intents.py errands) but to find something out:

    family    someone there has family who isn't: go where they were last, and bring them back,
              or come back with what became of them
    refuge    the place the broadcast named (refuge.py): does it still hold?
    supplies  food is getting low but hasn't run out: find more before it does, and bring a pack
    look      how many of the undead are out there, as far as a building down the road

The trip is an errand (`errand` / `errand_end`, what="scout"), so the miner and the director tell
it like one: who went, why, and whether they came back. The scout goes on foot, alone (or with the
one they found), and always moves carefully (stealth.py); they are picked for stealth and nerve,
and family goes after family even when they aren't the best at it. They come back with news
(`errand_end` outcome "back"), with the undead on their heels ("chased": those follow them to the
door), or not at all ("died", "bitten", "gave_up").

What they bring back changes things at home: a relative brought back, or grief and fear for one
found dead or turned; a refuge found fallen stops anyone there from setting out for it; a street
found crawling with the undead frightens them, an empty one steadies them.
With scout.enabled=false (or stealth off) a run is exactly as before.
"""
from __future__ import annotations

import numpy as np

from .constants import A_SEEK_SAFE, A_STAY, M_ESCAPED, M_INSIDE, M_WALK, Z_PURSUE


class Scout:
    def __init__(self, sim):
        self.sim = sim
        self.last: dict[int, int] = {}            # building -> tick a scout last set out from it
        self.sought: dict[int, int] = {}          # missing person -> times someone went looking
        self.learned: dict[int, set] = {}         # building -> refuges whose fate it has heard
        self.counts = {"trips": 0, "back": 0, "chased": 0, "lost": 0, "found": 0}

    @property
    def cfg(self):
        return self.sim.cfg.get("scout") or {}

    @property
    def on(self) -> bool:
        return bool(self.cfg.get("enabled", False)) and self.sim.stealth.on

    # ------------------------------------------------------------ every tick
    def step(self) -> None:
        sim = self.sim
        if not self.on or sim.tick % 72 != 53 or sim.alert_tick < 0:
            return
        if sim.tick - sim.alert_tick < float(self.cfg.get("after_days", 1.5)) * sim.ticks_per_day:
            return
        self._plan()

    # ------------------------------------------------------------ who goes, and why
    def _plan(self) -> None:
        sim = self.sim
        H = sim.H
        c = self.cfg
        wb = sim.world.b
        nb = sim.world.n_b
        ins = np.flatnonzero(H.alive & (H.mode == M_INSIDE) & (H.b >= 0) & H.aware)
        if len(ins) == 0:
            return
        heads = np.bincount(H.b[ins], minlength=nb)
        fdays = (wb["food"] + np.bincount(H.b[ins], weights=H.food[ins], minlength=nb)) / np.maximum(heads, 1)
        # nobody slips out of a building the undead have surrounded (stealth.at_the_door)
        blds = np.flatnonzero((heads > 0) & ~sim.b_breached & (sim.z_in_b == 0)
                              & (sim.b_pressure < int(sim.stealth.cfg.get("wall_crowd", 3))))
        sim.rng.shuffle(blds)
        gap = float(c.get("gap_days", 2.0)) * sim.ticks_per_day
        night = 1.0 if sim.is_night else float(c.get("day_factor", 0.5))
        rate = float(c.get("rate", 1.0)) * night
        kin_by_hh = self._kin_index()
        it = sim.intents
        n_out = 0
        for bb in blds[: int(c.get("max_checked", 400))]:
            bb = int(bb)
            if (bb, "scout") in it.busy or sim.tick - self.last.get(bb, -10 ** 9) < gap:
                continue
            ppl = sim.people_in(bb)
            able = it._able(ppl)
            if not able:
                continue
            lvl = sim.stealth.level(np.array(able))
            nerve = np.array([H.nerve_eff(p) for p in able])
            fit = (lvl >= float(c.get("min_stealth", 5.0))) & (nerve >= float(c.get("min_nerve", 4.0)))
            plan = self._purpose(bb, ppl, able, lvl, nerve, fit, kin_by_hh, float(fdays[bb]), rate)
            if plan is None:
                continue
            why, p, src, about = plan
            self.last[bb] = sim.tick
            self._send(p, why, bb, src, ppl, about, float(fdays[bb]))
            n_out += 1
            if n_out >= int(c.get("max_per_check", 60)):
                break

    def _kin_index(self) -> dict:
        """Household -> its members (households don't change, so this is built once)."""
        if getattr(self, "_hh", None) is None:
            H = self.sim.H
            o = np.argsort(H.hh, kind="stable")
            hs = H.hh[o]
            cut = np.flatnonzero(np.diff(hs)) + 1
            self._hh = {int(g[0]): m for g, m in zip(np.split(hs, cut), np.split(o, cut)) if len(g) and g[0] >= 0}
        return self._hh

    def _purpose(self, bb, ppl, able, lvl, nerve, fit, kin_by_hh, food_days, rate):
        sim = self.sim
        H = sim.H
        c = self.cfg
        rng = sim.rng
        wb = sim.world.b
        x0, y0 = float(wb["x"][bb]), float(wb["y"][bb])
        reach = float(c.get("range_m", 3000.0))
        here = set(ppl)
        # family elsewhere: the people here and their households
        if rng.random() < float(c.get("p_family", 0.35)) * rate:
            hhs = {int(H.hh[q]) for q in ppl if H.hh[q] >= 0}
            missing = []
            for h in hhs:
                for q in kin_by_hh.get(h, ()):
                    q = int(q)
                    if q in here or H.mode[q] == M_ESCAPED or self.sought.get(q, 0) >= 2 or sim.intents.on_errand(q):
                        continue
                    if H.alive[q] and not (H.mode[q] == M_INSIDE and H.b[q] >= 0):
                        continue                       # on the move: nowhere to look for them
                    tb = int(H.b[q]) if H.alive[q] else int(sim.world.b_tree.query((float(H.x[q]), float(H.y[q])))[1])
                    if tb < 0 or tb == bb or np.hypot(float(wb["x"][tb]) - x0, float(wb["y"][tb]) - y0) > reach:
                        continue
                    missing.append((q, tb))
            if missing:
                q, tb = missing[int(rng.integers(len(missing)))]
                # family goes after family, even the ones who aren't much good at it
                kin = np.array([H.hh[p] == H.hh[q] for p in able])
                ok = fit | (kin & (lvl >= float(c.get("min_stealth", 5.0)) - 2.0) & (nerve >= 2.0))
                if ok.any():
                    score = lvl + 2.5 * kin + rng.random(len(able))
                    p = int(np.array(able)[ok][np.argmax(score[ok])])
                    return "family", p, tb, q
        if not fit.any():
            return None
        pick = lambda: int(np.array(able)[fit][np.argmax((lvl + 0.3 * nerve + rng.random(len(able)))[fit])])
        # the refuge on the radio: does it still hold?
        rf = sim.refuge
        if rf.on and rf.places and rng.random() < float(c.get("p_refuge", 0.15)) * rate:
            known = self.learned.setdefault(bb, set())
            if any(rf.heard[q] for q in ppl):
                cand = [b for b, r in rf.places.items() if b not in known and b != bb and sim.tick - r["t"] >= sim.ticks_per_day
                        and np.hypot(float(wb["x"][b]) - x0, float(wb["y"][b]) - y0) <= reach]
                if cand:
                    return "refuge", pick(), int(cand[int(rng.integers(len(cand)))]), -1
        # supplies before they run out
        if food_days < float(c.get("supplies_days", 10.0)) and rng.random() < float(c.get("p_supplies", 0.3)) * rate:
            p = pick()
            src = sim.find_supplies(p)
            if src >= 0 and src != bb:
                return "supplies", p, src, -1
        # just to see
        if rng.random() < float(c.get("p_look", 0.03)) * rate:
            near = sim.world.b_tree.query_ball_point((x0, y0), float(c.get("look_m", 1500.0)))
            far = [b for b in near if np.hypot(float(wb["x"][b]) - x0, float(wb["y"][b]) - y0) >= 400.0]
            if far:
                return "look", pick(), int(far[int(rng.integers(len(far)))]), -1
        return None

    def _send(self, p: int, why: str, base: int, src: int, ppl, about: int, food_days: float) -> None:
        sim = self.sim
        if about >= 0:
            self.sought[about] = self.sought.get(about, 0) + 1
        sim.stealth.scouting[p] = True
        self.counts["trips"] += 1
        sim.intents.open(p, "scout", base, src, [q for q in ppl if q != p], left=food_days,
                         extra={"why": why, "about": about if about >= 0 else None}, walk=True)

    # ------------------------------------------------------------ there
    def arrived(self, p: int, b: int, e: dict) -> None:
        """At the place they set out for: look, and turn for home."""
        sim = self.sim
        H, Z = sim.H, sim.Z
        why = e["why"]
        end = {"to": int(b)}
        fol = -1
        if why == "family":
            q = int(e["about"])
            end["about"] = q
            if H.alive[q] and H.mode[q] == M_INSIDE and H.b[q] == b:
                end["found"] = "alive"
                fol = q
                self.counts["found"] += 1
                sim.social.adjust(q, p, 2.0, "came looking for me")
                if H.hh[q] != H.hh[p]:
                    sim.intents.owe(q, p, "came looking for me")
            elif H.alive[q]:
                end["found"] = "gone"
            else:
                n = Z.n
                zq = np.flatnonzero(Z.alive[:n] & (Z.person[:n] == q))
                near = len(zq) and np.hypot(float(Z.x[zq[0]]) - float(sim.world.b["x"][b]),
                                            float(Z.y[zq[0]]) - float(sim.world.b["y"][b])) < 250.0
                end["found"] = "turned" if near else ("gone" if len(zq) else "dead")
        elif why == "refuge":
            r = sim.refuge.places.get(b) or {}
            ppl = sim.people_in(b)
            end["found"] = "fallen" if r.get("fell", -1) >= 0 or not ppl else "held"
            end["n"] = len(ppl)
            self.learned.setdefault(int(e["base"]), set()).add(int(b))
        elif why == "supplies":
            wb = sim.world.b
            got = float(max(0.0, min(float(wb["food"][b]), float(self.cfg.get("pack_days", 5.0)),
                                     sim.days_fit(sim.room_kg(p, b), "food"))))
            wb["food"][b] -= got
            H.food[p] += got
            e["got"] = got
            end["found"] = "food" if got > 0 else "nothing"
            if got > 0:
                sim.log.ev("scavenged", a=p, bld=b, food=round(got, 1), errand=e["id"])
        else:
            n = Z.n
            al = np.flatnonzero(Z.alive[:n] & (Z.b[:n] < 0))
            wb = sim.world.b
            d = np.hypot(Z.x[al] - float(wb["x"][b]), Z.y[al] - float(wb["y"][b]))
            end["n"] = int((d < float(self.cfg.get("count_m", 200.0))).sum())
        e["end"] = end
        e["stage"] = "back"
        H.target_b[p] = e["base"]
        sim.actions.travel(p, e["base"], drive_ok=False, alone=True)
        if fol >= 0 and H.mode[p] == M_WALK:
            A = sim.actions
            A.tow[fol] = p
            H.mode[fol] = M_WALK
            H.b[fol] = -1
            H.moving[fol] = True
            H.action[fol] = A_SEEK_SAFE
            H.target_b[fol] = e["base"]
            H.speed[p] = min(float(H.speed[p]), sim.walk_speed(fol))

    # ------------------------------------------------------------ home again
    def chasers(self, p: int) -> int:
        Z = self.sim.Z
        n = Z.n
        return int((Z.alive[:n] & (Z.state[:n] == Z_PURSUE) & (Z.th[:n] == p)).sum())

    def report(self, p: int, e: dict, outcome: str) -> None:
        """Back at the holdout: what they found changes things there."""
        sim = self.sim
        H = sim.H
        base = int(e["base"])
        here = [q for q in sim.people_in(base) if q != p]
        end = e.get("end") or {}
        found = end.get("found")
        self.counts["chased" if outcome == "chased" else "back"] += 1
        for q in here[:30]:
            sim.social.adjust(q, p, 0.5, "went out to look", quiet=True)
        if e["why"] == "family" and found in ("dead", "turned"):
            q0 = int(end["about"])
            if sim.news.on:
                sim.news.learn(p, q0)                         # the scout's own story already says it
            for q in [p] + here:
                if H.hh[q] == H.hh[q0]:
                    if sim.news.on:
                        if q != p:
                            sim.news.told(q, q0, p)
                    elif q != p:
                        sim.log.ev("grief", a=int(q), b=q0, news=found)
                    H.fear[q] = min(10.0, float(H.fear[q]) + 1.5)
        elif e["why"] == "refuge" and found == "fallen":
            for q in [p] + here:
                sim.refuge.heard[q] = False
                H.fear[q] = min(10.0, float(H.fear[q]) + 0.5)
        elif e["why"] == "look":
            n = int(end.get("n", 0))
            dv = 0.7 if n >= 20 else -0.7 if n <= 2 else 0.0
            for q in [p] + here:
                H.fear[q] = float(np.clip(float(H.fear[q]) + dv, 0.0, 10.0))

    def closed(self, p: int, e: dict, outcome: str) -> None:
        sim = self.sim
        sim.stealth.scouting[p] = False
        if outcome in ("back", "empty", "chased"):
            sim.stealth.back(p)
            self.report(p, e, outcome)
        elif outcome in ("died", "bitten", "gave_up", "left"):
            self.counts["lost"] += 1
        if sim.H.alive[p] and sim.H.mode[p] == M_INSIDE:
            sim.H.action[p] = A_STAY
