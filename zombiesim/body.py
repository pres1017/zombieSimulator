"""Bodies, weapons, and the dice of a fight.

Every blow and every shot is settled the same way, for the living and the dead alike:

  1. To hit: d100 under the attacker's chance (their skill with that kind of weapon, the light,
     their nerve, the range, a long gun in a hallway).
  2. Where: the head, the torso, an arm or a leg. People who know to go for the head aim there.
  3. Through: d100 + the weapon's penetration must beat the armor on that part: a fresh zombie's
     hide and skull (about 20, less as it rots), a hard hat or a vest, a brute's frame (over 100:
     nothing without a bonus ever gets through).
  4. Damage: the weapon's damage comes off that part's health.

A zombie goes down when its head or its torso is destroyed (the torso takes a lot); a destroyed
leg leaves it crawling, a destroyed arm loosens its grip. People are built the same way, smaller,
and their wounds can go bad (see Wounds): infected, then necrotic, then the blood; a medic can
take off a limb that has gone black.

Weapons (`arms.weapons`): damage, penetration, a to-hit modifier; guns also fire so many shots a
round, hold a magazine, take rounds to reload, and lose accuracy with range (`range` by band). A
long gun is clumsy up close (`cq`). Gear (`arms.gear`) adds armor on the part it covers.
"""
from __future__ import annotations

import math

import numpy as np

HEAD, TORSO, LARM, RARM, LLEG, RLEG = range(6)
PARTS = ("head", "torso", "left arm", "right arm", "left leg", "right leg")
ARMS = (LARM, RARM)
LEGS = (LLEG, RLEG)

# gear, as bit flags: what someone had on when it started (and still has on when they rise)
G_HARDHAT, G_HELMET, G_VEST, G_JACKET = 1, 2, 4, 8
GEAR = {G_HARDHAT: "hardhat", G_HELMET: "helmet", G_VEST: "vest", G_JACKET: "jacket"}
GEAR_PARTS = {G_HARDHAT: (HEAD,), G_HELMET: (HEAD,), G_VEST: (TORSO,), G_JACKET: (TORSO, LARM, RARM)}

# what's in their hands
GUNS = {1: "handgun", 2: "rifle", 3: "shotgun", 4: "carbine"}
LONG_GUNS = (2, 3, 4)
RIFLES = (2, 4)
MELEE = {0: "fists", 1: "knife", 2: "bat", 3: "pipe", 4: "axe", 5: "machete"}

# wound stages, per part
W_OK, W_OPEN, W_INFECTED, W_NECROTIC, W_LOST = 0, 1, 2, 3, 4

BANDS = ("close", "medium", "long", "extreme")
PART_WEIGHT = (9.0, 7.0, 2.2, 2.2, 2.2, 2.2)      # a part's worst wound, on the 0-10 injury scale


class Weapon:
    __slots__ = ("name", "gun", "dmg", "pen", "hit", "shots", "per_skill", "mag", "reload", "cq", "knock",
                 "spread", "blunt", "rng", "max_m", "pen_falloff")

    def __init__(self, name: str, d: dict):
        self.name = name
        self.gun = d.get("kind", "melee") == "gun"
        self.dmg = float(d.get("dmg", 2))
        self.pen = float(d.get("pen", 0))
        self.hit = float(d.get("hit", 0))
        self.shots = int(d.get("shots", 1))
        self.per_skill = float(d.get("per_skill", 0) or 0)
        self.mag = int(d.get("mag", 0) or 0)
        self.reload = int(d.get("reload", 1) or 0)
        self.cq = float(d.get("cq", 0))
        self.knock = bool(d.get("knock", False))
        self.spread = int(d.get("spread", 1))
        self.blunt = bool(d.get("blunt", False))
        r = d.get("range") or {}
        self.rng = tuple(float(r.get(b, 0 if b == "close" else -100)) for b in BANDS)
        self.max_m = float(d.get("max_m", 2.0 if not self.gun else 60.0))
        self.pen_falloff = float(d.get("pen_falloff", 0.0))     # share of its penetration a shotgun loses per band


class Arms:
    """The weapon table and the dice, read once from `arms`."""

    def __init__(self, cfg):
        a = cfg.get("arms") or {}
        self.cfg = a
        ws = a.get("weapons") or {}
        self.w = {name: Weapon(name, d or {}) for name, d in ws.items()}
        if "fists" not in self.w:
            self.w["fists"] = Weapon("fists", {"dmg": 2, "pen": 0, "blunt": True})
        self.bands = tuple(float(x) for x in a.get("bands", (30, 100, 300)))
        self.loc = np.array(a.get("loc", (0.08, 0.42, 0.125, 0.125, 0.125, 0.125)), np.float64)
        self.loc /= self.loc.sum()
        self.z_hp = np.array(a.get("zombie_hp", (6, 30, 10, 10, 12, 12)), np.float64)
        bh = a.get("brute_hp", (2.5, 2.2, 2.0))
        self.brute_hp = np.array([bh[0], bh[1], bh[2], bh[2], bh[2], bh[2]], np.float64)
        self.h_hp = np.array(a.get("human_hp", (8, 25, 10, 10, 12, 12)), np.float64)
        self.z_armor = float(a.get("zombie_armor", 20))
        self.brute_armor = float(a.get("brute_armor", 105))
        self.brute_armor_fresh = float(a.get("brute_armor_fresh", 10))
        g = a.get("gear") or {}
        self.gear = {G_HARDHAT: float(g.get("hardhat", 25)), G_HELMET: float(g.get("helmet", 40)),
                     G_VEST: float(g.get("vest", 45)), G_JACKET: float(g.get("jacket", 10))}
        self.hit_gun = tuple(float(x) for x in a.get("hit_gun", (30, 6)))
        self.hit_melee = tuple(float(x) for x in a.get("hit_melee", (35, 6)))
        self.aim_gun = tuple(float(x) for x in a.get("aim_gun", (0.05, 0.04)))
        self.aim_melee = tuple(float(x) for x in a.get("aim_melee", (0.10, 0.04)))
        # a head at 15 m is gettable; at 150 m, for someone who hunts deer twice a year, it isn't
        self.aim_range = tuple(float(x) for x in a.get("aim_range", (1.0, 1.0, 1.0, 1.0)))
        self.aim_night = float(a.get("aim_night", 1.0))
        # with a gun, the pull toward the head climbs steeply with skill: per x 10 x (skill/10)^aim_pow
        # (1 = a straight line); a poor shot rarely finds the head at all
        self.aim_pow = float(a.get("aim_pow", 1.0))
        # ...and the same for a blade or a bar: getting one into a skull takes a practised hand
        self.aim_melee_pow = float(a.get("aim_melee_pow", 1.0))
        # nerves: a frightened shooter misses (steady); nerve and what they've lived through shield them
        nv = a.get("nerves") or {}
        self.nerves = bool(nv.get("enabled", False))
        self.calm_fear = float(nv.get("calm_fear", 3.0))
        self.hit_cut = float(nv.get("hit_cut", 0.6))
        self.aim_cut = float(nv.get("aim_cut", 0.8))
        self.nerve_w = float(nv.get("nerve_w", 0.5))
        self.hard_threats = float(nv.get("hardened_threats", 20))
        self.hard_kills = float(nv.get("hardened_kills", 30))
        self.shield_max = float(nv.get("shield_max", 0.85))
        self.torso_downs = bool(a.get("torso_downs", True))
        # cumulative location tables by aim, cached on a 0.01 grid
        self._loc_cache: dict = {}

    # ------------------------------------------------------------ what's in hand
    def gun(self, g: int) -> Weapon | None:
        return self.w.get(GUNS.get(int(g), ""))

    def melee(self, m: int) -> Weapon:
        return self.w.get(MELEE.get(int(m), "fists")) or self.w["fists"]

    def band(self, d: float) -> int:
        for k, edge in enumerate(self.bands):
            if d <= edge:
                return k
        return len(self.bands)

    # ------------------------------------------------------------ the dice
    def to_hit(self, w: Weapon, skill: float, d: float = 0.0, close_quarters: bool = False) -> float:
        """The chance (0-1) a shot or a blow lands, before the light and their nerve."""
        base, per = self.hit_gun if w.gun else self.hit_melee
        p = base + per * skill + w.hit
        if w.gun:
            p += w.rng[min(self.band(d), 3)]
            if close_quarters:
                p -= w.cq
        return max(0.0, min(95.0, p)) / 100.0

    def aim(self, w: Weapon, skill: float, knows: float, d: float = 0.0, dark: bool = False) -> float:
        """How far toward the head a landed hit is pulled: skill, whether they know to go for it, and for a
        gun the distance (aim_range by band); in the dark, less (aim_night)."""
        base, per = self.aim_gun if w.gun else self.aim_melee
        if w.gun and self.aim_pow != 1.0:
            a = max(0.0, (base + per * 10.0 * (max(0.0, skill) / 10.0) ** self.aim_pow) * knows)
        elif not w.gun and self.aim_melee_pow != 1.0:
            a = max(0.0, (base + per * 10.0 * (max(0.0, skill) / 10.0) ** self.aim_melee_pow) * knows)
        else:
            a = max(0.0, (base + per * skill) * knows)
        if w.gun:
            a *= self.aim_range[min(self.band(d), len(self.aim_range) - 1)]
        return a * (self.aim_night if dark else 1.0)

    def steady(self, H, i: int) -> tuple[float, float]:
        """Nerves (arms.nerves): what fear does to person i's shooting, as (to-hit, head aim) multipliers.
        Fear past `calm_fear` shakes the hands, up to hit_cut and aim_cut off at fear 10; their nerve and
        what they have lived through (encounters survived, the dead put down) take up to shield_max of it."""
        fear = float(H.fear[i])
        if fear <= self.calm_fear:
            return 1.0, 1.0
        panic = min(1.0, (fear - self.calm_fear) / max(0.1, 10.0 - self.calm_fear))
        hard = min(1.0, max(float(H.threats_survived[i]) / max(1.0, self.hard_threats),
                            float(H.kills[i]) / max(1.0, self.hard_kills)))
        steel = min(self.shield_max, self.nerve_w * float(H.nerve[i]) / 10.0 + (1.0 - self.nerve_w) * hard)
        shake = panic * (1.0 - steel)
        return 1.0 - self.hit_cut * shake, 1.0 - self.aim_cut * shake

    def locate(self, rng, aim: float) -> int:
        """Which part a landed hit finds: the usual spread, shifted toward the head by `aim`."""
        k = round(min(0.8, max(0.0, aim)), 2)
        c = self._loc_cache.get(k)
        if c is None:
            p = self.loc.copy()
            head = min(0.9, p[0] + k)
            rest = p[1:] * (1.0 - head) / p[1:].sum()
            c = np.cumsum(np.concatenate([[head], rest]))
            c[-1] = 1.0
            self._loc_cache[k] = c
        u = rng.random()
        for i in range(6):
            if u < c[i]:
                return i
        return 5

    @staticmethod
    def through(rng, pen: float, armor: float) -> bool:
        """d100 + penetration must beat the armor."""
        return int(rng.integers(1, 101)) + pen > armor

    @staticmethod
    def damage(rng, w: Weapon) -> float:
        return w.dmg * float(rng.uniform(0.75, 1.25))

    def pen_at(self, w: Weapon, d: float) -> float:
        if w.pen_falloff <= 0:
            return w.pen
        return w.pen * max(0.2, 1.0 - w.pen_falloff * self.band(d))

    # ------------------------------------------------------------ the dead
    def z_armor_of(self, Z, z: int, part: int, brute: bool, tough: float = 1.0) -> float:
        cond = float(Z.cond[z])
        if brute:
            a = self.brute_armor + self.brute_armor_fresh * cond
        else:
            a = self.z_armor * (0.25 + 0.75 * cond) * (0.7 + 0.3 * min(1.3, float(Z.body[z]))) * tough
        g = int(Z.gear[z])
        if g:
            for flag, parts in GEAR_PARTS.items():
                if g & flag and part in parts:
                    a += self.gear[flag]
        return a

    def z_part_max(self, Z, z: int, part: int, brute: bool, tough: float = 1.0) -> float:
        size = 0.6 + 0.4 * float(Z.body[z])
        rot = 0.5 + 0.5 * float(Z.cond[z])
        hp = float(self.z_hp[part]) * size * rot * max(0.1, tough) ** 0.75
        if brute:
            hp *= float(self.brute_hp[part])
        return hp

    # ------------------------------------------------------------ the living
    def h_armor_of(self, H, p: int, part: int) -> float:
        g = int(H.gear[p])
        a = 0.0
        if g:
            for flag, parts in GEAR_PARTS.items():
                if g & flag and part in parts:
                    a += self.gear[flag]
        return a

    def h_part_max(self, H, p: int, part: int) -> float:
        size = 0.75 + 0.05 * float(H.strength[p])
        if H.age[p] < 14:
            size *= 0.6
        return float(self.h_hp[part]) * size


def dress(rng, job: np.ndarray, age: np.ndarray) -> np.ndarray:
    """What people have on when it starts: hard hats on the plant floor and the utility crews,
    the deputies' vests, a firefighter's helmet, a biker's helmet, a heavy work jacket."""
    from .constants import J_DEPUTY, J_FACTORY, J_FIREFIGHTER, J_MECHANIC, J_WATER, J_FARMER, J_TRUCKER
    n = len(job)
    g = np.zeros(n, np.int8)
    u = rng.random(n)
    g |= np.where((job == J_FACTORY) & (u < 0.5), G_HARDHAT, 0).astype(np.int8)
    g |= np.where(np.isin(job, (J_WATER, J_MECHANIC)) & (u < 0.3), G_HARDHAT, 0).astype(np.int8)
    g |= np.where((job == J_DEPUTY) & (u < 0.8), G_VEST, 0).astype(np.int8)
    g |= np.where((job == J_FIREFIGHTER) & (u < 0.35), G_HELMET, 0).astype(np.int8)
    u2 = rng.random(n)
    g |= np.where((age >= 18) & (age < 60) & (u2 < 0.012), G_HELMET, 0).astype(np.int8)      # rode in on a motorcycle
    g |= np.where(np.isin(job, (J_FARMER, J_TRUCKER, J_FACTORY, J_MECHANIC)) & (u2 > 0.85), G_JACKET, 0).astype(np.int8)
    return g


def arm_melee(rng, job: np.ndarray, age: np.ndarray, farm: np.ndarray) -> np.ndarray:
    """What each person would pick up to fight with: a kitchen knife, a bat, a tire iron, the axe by
    the woodpile. (The unaware fight with their hands; see combat.)"""
    from .constants import J_DEPUTY, J_FARMER, J_MECHANIC, J_FACTORY, J_FIREFIGHTER
    n = len(job)
    out = np.zeros(n, np.int8)
    u = rng.random(n)
    # most homes: a knife or a bat
    out[:] = np.where(u < 0.45, 1, np.where(u < 0.72, 2, np.where(u < 0.82, 3, 0)))
    rural = farm | (job == J_FARMER)
    u2 = rng.random(n)
    out = np.where(rural & (u2 < 0.4), 4, np.where(rural & (u2 < 0.6), 5, out))
    out = np.where(np.isin(job, (J_MECHANIC, J_FACTORY)) & (u2 < 0.5), 3, out)
    out = np.where(np.isin(job, (J_DEPUTY, J_FIREFIGHTER)) & (u2 < 0.6), np.where(job == J_FIREFIGHTER, 4, 3), out)
    out = np.where(age < 12, 0, out)
    out = np.where((age >= 80) & (u2 < 0.7), 0, out)
    return out.astype(np.int8)


class Wounds:
    """Each person's six parts: how badly each is hurt (a share of what it can take), and what the
    wound has become. `H.injury` (0-10), which everything else reads, is worked out from these."""

    def __init__(self, sim):
        self.sim = sim
        self.arms: Arms = sim.arms

    @property
    def cfg(self):
        return self.sim.cfg.get("wounds") or {}

    # ------------------------------------------------------------ the summary everyone else reads
    @staticmethod
    def level(H, p: int) -> float:
        st = H.pstage[p]
        d = np.where(st == W_LOST, 0.25, H.part[p])     # a stump, healed over, is not a fresh wound
        lv = 10.0 * (0.9 * d[HEAD] + 0.7 * d[TORSO] + 0.22 * (d[LARM] + d[RARM] + d[LLEG] + d[RLEG]))
        lv += 1.2 * float((st == W_INFECTED).sum()) + 2.5 * float((st == W_NECROTIC).sum())
        return float(min(10.0, lv))

    def sync(self, p: int) -> None:
        H = self.sim.H
        H.injury[p] = self.level(H, p)
        H.wound_inf[p] = bool(((H.pstage[p] == W_INFECTED) | (H.pstage[p] == W_NECROTIC)).any())

    def absorb(self, p: int) -> None:
        """An injury written straight into H.injury (older code, a test): put it on the body."""
        H = self.sim.H
        lv = self.level(H, p)
        extra = float(H.injury[p]) - lv
        if extra > 0.05:
            self._spread(p, extra, None)
        if H.wound_inf[p] and not ((H.pstage[p] == W_INFECTED) | (H.pstage[p] == W_NECROTIC)).any():
            hurt = np.flatnonzero((H.part[p] > 0) & (H.pstage[p] < W_LOST))
            k = int(hurt[0]) if len(hurt) else TORSO
            H.pstage[p, k] = W_INFECTED
        self.sync(p)

    # ------------------------------------------------------------ getting hurt
    def _spread(self, p: int, amount: float, part) -> list:
        """Put `amount` (on the 0-10 injury scale) on a part (or a likely one)."""
        H = self.sim.H
        rng = self.sim.rng
        if part is None:
            part = int(rng.choice(6, p=(0.05, 0.35, 0.15, 0.15, 0.15, 0.15)))
        w = {HEAD: 9.0, TORSO: 7.0}.get(part, 2.2)
        frac = amount / w
        H.part[p, part] = min(1.0, float(H.part[p, part]) + frac)
        if H.pstage[p, part] == W_OK:
            H.pstage[p, part] = W_OPEN
        return [part]

    def hurt(self, p: int, amount: float, part=None, dirty: float = 0.0, cause: str = "") -> int:
        """General harm on the old 0-10 scale (a crash, a beating, a fall): on one part. Returns the part."""
        H = self.sim.H
        if not H.alive[p] or amount <= 0:
            return -1
        k = self._spread(p, float(amount), part)[0]
        if dirty > 0 and self.sim.rng.random() < dirty and H.pstage[p, k] < W_INFECTED:
            H.pstage[p, k] = W_INFECTED
            H.pclock[p, k] = 0.0
        self.sync(p)
        return k

    def strike(self, p: int, part: int, dmg: float, by: str = "") -> str:
        """Weapon damage on one part. Returns 'dead', 'down' (out of the fight), 'maimed' (a limb), or ''."""
        H = self.sim.H
        mx = self.arms.h_part_max(H, p, part)
        H.part[p, part] = min(1.0, float(H.part[p, part]) + dmg / mx)
        if H.pstage[p, part] == W_OK:
            H.pstage[p, part] = W_OPEN
        self.sync(p)
        if part in (HEAD, TORSO) and H.part[p, part] >= 1.0:
            return "dead"
        if part in (HEAD, TORSO) and H.part[p, part] >= 0.6:
            return "down"
        if part not in (HEAD, TORSO) and H.part[p, part] >= 1.0:
            return "maimed"
        return ""

    # ------------------------------------------------------------ what it does to them
    def limbs_out(self, p: int):
        """(arms, legs) that are useless: shattered, gone black, or gone."""
        H = self.sim.H
        st, d = H.pstage[p], H.part[p]
        bad = (d >= 1.0) | (st >= W_NECROTIC)
        return int(bad[LARM]) + int(bad[RARM]), int(bad[LLEG]) + int(bad[RLEG])

    def pace(self, ids: np.ndarray) -> np.ndarray:
        """Walking pace lost to the legs: one bad leg and it's a crutch."""
        H = self.sim.H
        st, d = H.pstage[ids], H.part[ids]
        bad = ((d[:, LLEG] >= 1.0) | (st[:, LLEG] >= W_NECROTIC)).astype(np.int8) + \
              ((d[:, RLEG] >= 1.0) | (st[:, RLEG] >= W_NECROTIC)).astype(np.int8)
        return np.where(bad >= 2, 0.25, np.where(bad == 1, 0.45, 1.0))

    # ------------------------------------------------------------ every day
    def daily(self, p: int) -> str:
        """One day of a person's wounds: healing, going bad, getting worse. Returns 'died' if they die of it."""
        sim = self.sim
        H = sim.H
        rng = sim.rng
        c = self.cfg
        self.absorb(p)
        died = ""
        for k in range(6):
            st = int(H.pstage[p, k])
            if st == W_OK or st == W_LOST:
                continue
            d = float(H.part[p, k])
            H.pclock[p, k] += 1.0
            if st == W_OPEN:
                # the odds go with how bad the wound is on the 0-10 scale: a gashed arm less than a torn belly
                if rng.random() < float(c.get("infect_per_point", 0.04)) * d * PART_WEIGHT[k]:
                    H.pstage[p, k] = W_INFECTED
                    H.pclock[p, k] = 0.0
                    sim.log.ev("wound_infected", a=p, part=PARTS[k])
                    H.decide_now[p] = True
                else:
                    d = max(0.0, d - float(c.get("heal_per_day", 0.035)))
                    H.part[p, k] = d
                    if d <= 0.0:
                        H.pstage[p, k] = W_OK
                        H.pclock[p, k] = 0.0
            elif st == W_INFECTED:
                pts = d * PART_WEIGHT[k]
                if pts < 6.0 and rng.random() < float(c.get("fight_off_per_day", 0.15)) * (1.0 - pts / 10.0):
                    H.pstage[p, k] = W_OPEN          # the body fights it off
                    H.pclock[p, k] = 0.0
                    continue
                # it gets worse at the same pace wherever it is, on the 0-10 scale
                H.part[p, k] = min(1.0, d + float(c.get("infected_worse_points", 0.9)) / PART_WEIGHT[k])
                if k in (HEAD, TORSO):
                    # in the gut or the head it runs its course: days of fever, then the blood
                    if H.part[p, k] >= 1.0 and H.pclock[p, k] >= float(c.get("sepsis_days", 3))                             and rng.random() < float(c.get("sepsis_per_day", 0.2)):
                        died = "sepsis"
                elif H.pclock[p, k] >= float(c.get("necrosis_days", 6)):
                    H.pstage[p, k] = W_NECROTIC
                    H.pclock[p, k] = 0.0
                    sim.log.ev("necrosis", a=p, part=PARTS[k])
                    H.decide_now[p] = True
            elif st == W_NECROTIC:
                # it spreads into the blood
                if H.pclock[p, k] >= float(c.get("sepsis_days", 3)) and rng.random() < float(c.get("sepsis_per_day", 0.3)):
                    died = "sepsis"
        self.sync(p)
        return died

    def treat(self, medic: int, p: int, has_meds: bool) -> list:
        """A medic works on them: cleans and dresses every wound; with medicine, the infections
        are beaten back; a limb gone black comes off (with a saw if there's nothing else). Returns
        what was done, for the log."""
        sim = self.sim
        H = sim.H
        rng = sim.rng
        c = self.cfg
        done = []
        skill = float(H.medical[medic])
        for k in range(6):
            st = int(H.pstage[p, k])
            if st == W_OPEN:
                H.part[p, k] = max(0.0, float(H.part[p, k]) - 0.15)
                if H.part[p, k] <= 0:
                    H.pstage[p, k] = W_OK
            elif st == W_INFECTED and has_meds:
                H.pstage[p, k] = W_OPEN
                H.pclock[p, k] = 0.0
                H.part[p, k] = max(0.0, float(H.part[p, k]) - 0.1)
                done.append(("cleared", k))
            elif st == W_NECROTIC and skill >= float(c.get("amputate_skill", 6)):
                H.pstage[p, k] = W_LOST
                H.part[p, k] = 1.0
                H.pclock[p, k] = 0.0
                risk = float(c.get("amputation_death", 0.08)) * (0.5 if has_meds else 1.5) * (1.4 - skill / 10)
                done.append(("amputated", k))
                if rng.random() < risk:
                    done.append(("died", k))
        self.sync(p)
        return done
