"""Ordinary life's supply line: what keeps a county fed while the world works.

Without this, nothing ever comes in: every pantry and every shelf only runs
down, and a county with no outbreak at all starves by the fifth week.

Once a day (06:00):

  shelves   Grocery stores, general stores, gas stations, restaurants and the
            food depot restock toward their normal stock, and pharmacies their
            prescriptions, at a rate set by `level`: how well trucks are still
            getting through. A shop restocks only while its street is calm (no
            dead within ~800 m) and its doors are whole.
  shopping  Every lived-in home in a calm street tops its pantry up from the
            nearest shop with stock (`shop_km`): a week of food a head, two
            weeks once the alert has gone out (panic buying strips the shelves
            first). A home whose taps are dry buys bottled water. People on
            prescriptions refill them at the nearest pharmacy with stock.

At each meal, anyone outside in a calm street who is thirsty or hungry stops
in at a building nearby (`stop_in_m`): a tap, a gas station, a store.

`level` is the outside world's state times the county's own: trucks come
while the rest of Texas works (utilities' `stress`) and while the county
still has the people to run its shops; a sealed county line halves them.
Turn it all off with supplies.enabled=false.
"""
from __future__ import annotations

import numpy as np
from scipy.spatial import cKDTree

from .constants import (B_APARTMENT, B_CABIN, B_DEPOT, B_FARMHOUSE, B_GAS, B_GROCERY, B_HOSPITAL, B_HOUSE, B_NURSING,
                        B_PHARMACY, B_RESTAURANT, B_STORE, M_ESCAPED, M_INSIDE, M_VEHICLE, M_WALK)

FOOD_SHOPS = (B_GROCERY, B_STORE, B_GAS, B_RESTAURANT, B_DEPOT)
HOMES = (B_HOUSE, B_APARTMENT, B_FARMHOUSE, B_CABIN, B_NURSING, B_HOSPITAL)    # places people eat where they live


class Supplies:
    def __init__(self, sim):
        self.sim = sim
        self.rng = np.random.default_rng([int(sim.seed), 77])     # its own dice: turning it off changes nothing else
        wb = sim.world.b
        self.shops = np.flatnonzero(np.isin(wb["type"], FOOD_SHOPS) & (wb["food"] > 0))
        self.shelf_food = wb["food"][self.shops].astype(np.float64).copy()
        self.shelf_water = wb["water"][self.shops].astype(np.float64).copy()
        self.pharm = np.flatnonzero((wb["type"] == B_PHARMACY) & (wb["chronic"] > 0))
        self.shelf_chronic = wb["chronic"][self.pharm].astype(np.float64).copy()
        xy = lambda bs: np.column_stack([wb["x"][bs], wb["y"][bs]])  # noqa: E731
        self.shop_tree = cKDTree(xy(self.shops)) if len(self.shops) else None
        self.pharm_tree = cKDTree(xy(self.pharm)) if len(self.pharm) else None
        self.empty = np.zeros(len(self.shops), bool)       # shelves logged as stripped
        self.level = 1.0
        self.bought = 0.0
        self.days: list = []

    @property
    def cfg(self):
        return self.sim.cfg.get("supplies") or {}

    @property
    def on(self) -> bool:
        return bool(self.cfg.get("enabled", True))

    # ------------------------------------------------------------ how well trucks get through
    def _level(self) -> float:
        sim = self.sim
        H = sim.H
        u = sim.util
        oc = u.oc
        if u.mode == "collapse":
            outside = 1.0 if sim.alert_tick < 0 else max(0.0, 1.0 - (sim.tick - sim.alert_tick) / (3.0 * sim.ticks_per_day))
        else:
            lo, hi = float(oc.strained_at), float(oc.grid_fails_at)
            outside = float(np.clip(1.0 - (u.stress - lo) / max(1e-6, hi - lo), 0.0, 1.0))
        gone = int(((~H.alive | H.infected) & (H.mode != M_ESCAPED)).sum())
        local = float(np.clip(1.0 - (gone / max(1, H.n)) / float(self.cfg.get("county_loss_closes", 0.35)), 0.0, 1.0))
        sealed = 0.5 if (sim.cordon_tick >= 0 and sim.cordon_tick <= sim.tick < sim.cordon_end_tick) else 1.0
        return outside * local * sealed

    def _calm(self, bs: np.ndarray) -> np.ndarray:
        sim = self.sim
        wb = sim.world.b
        cells = sim.sound.cells(wb["x"][bs], wb["y"][bs])
        return (sim.z_far[cells] == 0) & ~sim.b_breached[bs] & (sim.z_in_b[bs] == 0)

    # ------------------------------------------------------------ once a day
    def daily(self) -> None:
        if not self.on:
            return
        sim = self.sim
        wb = sim.world.b
        cfg = self.cfg
        self.level = lvl = self._level()
        restocked = 0.0
        if lvl > 0 and len(self.shops):
            ok = self._calm(self.shops)
            rate = float(cfg.get("restock_per_day", 0.35)) * lvl
            if sim.recovery.active:
                rate = min(1.0, rate * float(sim.recovery.cfg.get("restock_mult", 3.0)))   # relief trucks
            s = self.shops[ok]
            add = np.maximum(0.0, self.shelf_food[ok] - wb["food"][s]) * rate
            wb["food"][s] += add.astype(np.float32)
            restocked = float(add.sum())
            wb["water"][s] += (np.maximum(0.0, self.shelf_water[ok] - wb["water"][s]) * rate).astype(np.float32)
            if len(self.pharm):
                okp = self._calm(self.pharm)
                p = self.pharm[okp]
                wb["chronic"][p] += (np.maximum(0.0, self.shelf_chronic[okp] - wb["chronic"][p]) * rate).astype(np.float32)
            self.empty[ok & (wb["food"][self.shops] > 0.2 * self.shelf_food)] = False
        bought = self._shopping(lvl)
        self._prescriptions()
        stripped = (wb["food"][self.shops] < 0.05 * self.shelf_food) & ~self.empty
        if sim.alert_tick >= 0:                       # an ordinary day's empty shelf isn't news
            for k in np.flatnonzero(stripped)[:20].tolist():
                sim.log.ev("shelves_empty", bld=int(self.shops[k]), level=round(lvl, 2))
        self.empty |= stripped
        self.bought += bought
        self.days.append((sim.day, round(lvl, 3), round(restocked), round(bought)))
        sim.log.ev("supply", level=round(lvl, 2), restocked=round(restocked), bought=round(bought),
                   empty=int((wb["food"][self.shops] < 0.05 * self.shelf_food).sum()))

    def _homes(self) -> np.ndarray:
        """Homes someone is living in: people inside them, or a household still going to work and back."""
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        occ = np.flatnonzero((sim.b_occ > 0) & np.isin(wb["type"], HOMES))
        routine = H.alive & ~H.aware & (H.mode != M_ESCAPED) & (H.home >= 0)
        homes = np.unique(np.concatenate([occ, H.home[routine].astype(np.int64)]))
        if sim.recovery.active:
            # relief: wherever people are sheltering draws food like a home
            return np.unique(np.concatenate([homes[np.isin(wb["type"][homes], HOMES)], np.flatnonzero(sim.b_occ > 0)]))
        return homes[np.isin(wb["type"][homes], HOMES)]

    def _shopping(self, lvl: float) -> float:
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        cfg = self.cfg
        if self.shop_tree is None:
            return 0.0
        homes = self._homes()
        if len(homes) == 0:
            return 0.0
        homes = homes[self._calm(homes)]
        if len(homes) == 0:
            return 0.0
        live = H.alive & (H.mode != M_ESCAPED)
        hh_n = np.bincount(H.home[live & (H.home >= 0)], minlength=sim.world.n_b)
        n = np.maximum(sim.b_occ[homes], hh_n[homes]).astype(np.float64)
        n = np.maximum(n, 1.0)
        days = float(cfg.get("panic_days", 14) if sim.alert_tick >= 0 else cfg.get("pantry_days", 7))
        want = n * days - wb["food"][homes]
        dry = np.array([not sim.has_water(int(b)) for b in homes])
        want_w = np.where(dry, n * 3.0 - wb["water"][homes], 0.0)
        need = (want > 0.3 * n * days) | (want_w > n)
        homes, want, want_w = homes[need], want[need], want_w[need]
        if len(homes) == 0:
            return 0.0
        k = min(12, len(self.shops))
        d, j = self.shop_tree.query(np.column_stack([wb["x"][homes], wb["y"][homes]]), k=k,
                                    distance_upper_bound=float(cfg.get("shop_km", 30)) * 1000.0)
        d, j = d.reshape(len(homes), k), j.reshape(len(homes), k)
        shop_ok = self._calm(self.shops)
        food = wb["food"]
        water = wb["water"]
        total = 0.0
        for r in self.rng.permutation(len(homes)).tolist():            # no household always first in line
            f_need, w_need = max(0.0, float(want[r])), max(0.0, float(want_w[r]))
            for c in range(k):
                if not np.isfinite(d[r, c]):
                    break
                si = int(j[r, c])
                if not shop_ok[si]:
                    continue
                s = int(self.shops[si])
                if f_need > 0 and food[s] > 0:
                    take = min(f_need, float(food[s]))
                    food[s] -= take
                    food[homes[r]] += take
                    f_need -= take
                    total += take
                if w_need > 0 and water[s] > 0:
                    take = min(w_need, float(water[s]))
                    water[s] -= take
                    water[homes[r]] += take
                    w_need -= take
                if f_need <= 0 and w_need <= 0:
                    break
        return total

    def _prescriptions(self) -> None:
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        if self.pharm_tree is None:
            return
        p = np.flatnonzero(H.alive & H.chronic & (H.mode == M_INSIDE) & (H.b >= 0) & (H.chronic_days < 5))
        if len(p) == 0:
            return
        p = p[self._calm(H.b[p].astype(np.int64))]
        if len(p) == 0:
            return
        ok = self._calm(self.pharm)
        k = min(4, len(self.pharm))
        d, j = self.pharm_tree.query(np.column_stack([H.x[p], H.y[p]]), k=k,
                                     distance_upper_bound=float(self.cfg.get("shop_km", 30)) * 1000.0)
        d, j = d.reshape(len(p), k), j.reshape(len(p), k)
        for r, q in enumerate(p.tolist()):
            for c in range(k):
                if not np.isfinite(d[r, c]):
                    break
                if not ok[j[r, c]]:
                    continue
                ph = int(self.pharm[j[r, c]])
                take = min(30.0, float(wb["chronic"][ph]))
                if take >= 1:
                    wb["chronic"][ph] -= take
                    H.chronic_days[q] += take
                    break

    # ------------------------------------------------------------ at meals
    def stop_in(self) -> None:
        """People outside in a calm street, thirsty or hungry: a tap, a store or a gas station nearby."""
        if not self.on:
            return
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        need = H.alive & ((H.thirst > 0.5) | (H.hunger > 1.0))
        outside = need & ((H.mode == M_WALK) | (H.mode == M_VEHICLE))
        # inside somewhere with nothing to eat or drink (a workplace, a stranger's empty house)
        ins = np.flatnonzero(need & (H.mode == M_INSIDE) & (H.b >= 0))
        if len(ins):
            b = H.b[ins].astype(np.int64)
            bare = ((H.hunger[ins] > 1.0) & (wb["food"][b] < 1.0) & (H.food[ins] < 0.25)) | \
                   ((H.thirst[ins] > 0.5) & (wb["water"][b] < 1.0) & (H.water[ins] < 0.25) &
                    ~np.array([sim.has_water(int(x)) for x in b], bool))
            ins = ins[bare]
        out = np.concatenate([np.flatnonzero(outside), ins]).astype(np.int64)
        if len(out) == 0:
            return
        cells = sim.sound.cells(H.x[out], H.y[out])
        out = out[sim.z_far[cells] == 0]
        if len(out) == 0:
            return
        r = float(self.cfg.get("stop_in_m", 500))
        near = sim.world.b_tree.query_ball_point(np.column_stack([H.x[out], H.y[out]]), r)
        for i, bs in zip(out.tolist(), near):
            if not bs:
                continue
            bs = np.asarray(bs, np.int64)
            bs = bs[self._calm(bs)]
            if H.thirst[i] > 0.5:
                tap = next((b for b in bs.tolist() if sim.has_water(b)), None)
                if tap is not None:
                    H.thirst[i] = 0.0
                    H.water[i] = max(float(H.water[i]), 1.0)
                else:
                    w = bs[wb["water"][bs] >= 1.0]
                    if len(w):
                        b = int(w[0])
                        wb["water"][b] -= 1.0
                        H.thirst[i] = 0.0
            if H.hunger[i] > 1.0:
                f = bs[np.isin(wb["type"][bs], FOOD_SHOPS) & (wb["food"][bs] >= 1.0)]
                if len(f):
                    b = int(f[0])
                    take = min(2.0, float(wb["food"][b]))
                    wb["food"][b] -= take
                    H.hunger[i] = max(0.0, float(H.hunger[i]) - take)

    def summary(self) -> dict:
        return {"level": round(self.level, 3), "bought": round(self.bought),
                "shops_empty": int((self.sim.world.b["food"][self.shops] < 0.05 * self.shelf_food).sum())}
