"""Synthetic population: households, people, jobs, stats, belongings.

Each household is placed in one residence slot from the world. Jobs are
filled from workplace slots so that the hospital, sheriff's office, depot and
so on are staffed by people who live in the county.
"""
from __future__ import annotations

import math

import numpy as np

from .constants import *  # noqa: F403
from .humans import Humans
from .names import FIRST_F, FIRST_M, LAST

# workplace type -> list of (job, slots for seat-size building)
JOB_SLOTS = {
    B_HOSPITAL: [(J_NURSE, 130), (J_DOCTOR, 30), (J_HOSPITAL_STAFF, 190)],
    B_CLINIC: [(J_NURSE, 5), (J_DOCTOR, 2), (J_HOSPITAL_STAFF, 3)],
    B_SHERIFF: [(J_DEPUTY, 46)],
    B_FIRE: [(J_FIREFIGHTER, 14)],
    B_SCHOOL: [(J_TEACHER, 40)],
    B_GROCERY: [(J_CLERK, 45)],
    B_STORE: [(J_CLERK, 5)],
    B_RESTAURANT: [(J_COOK, 9)],
    B_OFFICE: [(J_OFFICE, 18)],
    B_FACTORY: [(J_FACTORY, 260)],
    B_DEPOT: [(J_DEPOT, 75), (J_TRUCKER, 25)],
    B_RADIO: [(J_RADIO, 6)],
    B_GUNSHOP: [(J_GUNSHOP, 1), (J_CLERK, 2)],
    B_PHARMACY: [(J_PHARMACIST, 2), (J_CLERK, 3)],
    B_GAS: [(J_CLERK, 3), (J_MECHANIC, 2)],
    B_NURSING: [(J_CAREGIVER, 45), (J_NURSE, 8)],
    B_MOTEL: [(J_CLERK, 6)],
}
SHIFT_JOBS = {B_HOSPITAL, B_NURSING, B_SHERIFF, B_FIRE, B_DEPOT}


def _clip(v, lo=0.0, hi=10.0):
    return float(min(hi, max(lo, v)))


def household_sizes(rng, n):
    return rng.choice([1, 2, 3, 4, 5, 6], size=n, p=[0.27, 0.34, 0.16, 0.13, 0.07, 0.03])


# mean body weight (kg) by age, boys and girls; adults from Texas averages (men ~91, women ~78)
_KID_AGE = [0, 2, 5, 8, 11, 14, 17, 20]
_KID_M = [7, 12, 19, 27, 38, 55, 70, 87]
_KID_F = [7, 12, 18, 26, 38, 51, 60, 74]


def _bodies(H, rng: np.random.Generator) -> None:
    """Body weight and strength, drawn on their own stream so nothing else about a person moves."""
    n = H.n
    age = H.age.astype(np.float64)
    male = H.male
    mean = np.where(male, np.interp(age, _KID_AGE, _KID_M), np.interp(age, _KID_AGE, _KID_F))
    adult = age >= 20
    mean = np.where(adult, np.where(male, 91.0, 78.0), mean)
    mean -= np.where(age > 65, 0.3 * (age - 65), 0.0)
    w = mean * np.exp(rng.normal(0.0, np.where(adult, 0.17, 0.12), n))
    w = np.clip(w, 0.6 * mean, 2.2 * mean)
    # strength: sex and growth, fitness, size, and the years after forty
    s = np.where(male, 6.2, 4.0) * np.minimum(1.0, age / 17.0) ** 1.3
    s += 0.4 * (H.fitness.astype(np.float64) - 5.0)
    s += 0.02 * (w - mean)
    s -= np.where(age > 40, 0.05 * (age - 40), 0.0)
    job = H.job
    s += np.select([job == J_FARMER, job == J_FIREFIGHTER, job == J_MECHANIC, job == J_TRUCKER, job == J_DEPUTY],
                   [1.2, 1.0, 0.8, 0.5, 0.5], 0.0)
    s += rng.normal(0.0, 1.0, n)
    H.weight[:] = np.round(w, 1)
    H.strength[:] = np.clip(s, 0.3, 10.0)


def generate(world, cfg, rng: np.random.Generator):
    """Returns (Humans, vehicle_specs, hospital_info)."""
    wb = world.b
    residences = list(world.residences)
    rng.shuffle(residences)
    nursing = world.pois.get("nursing_home")

    # ------------------------------------------------------------ households
    sizes = household_sizes(rng, len(residences))
    target = int(cfg.county.population)
    n_nursing = 80 if nursing is not None else 0
    # trim / pad to hit the target population
    total = int(sizes.sum()) + n_nursing
    k = len(sizes) - 1
    while total > target and k >= 0:
        cut = min(sizes[k] - 1, total - target)
        sizes[k] -= cut
        total -= cut
        k -= 1
    k = 0
    while total < target:
        sizes[k % len(sizes)] += 1
        total += 1
        k += 1

    N = total
    H = Humans(N)
    hh_members: list[list[int]] = []
    pid = 0
    is_rural_hh: list[bool] = []
    hh_home: list[int] = []

    def new_person(age, male, hh, home):
        nonlocal pid
        i = pid
        pid += 1
        H.age[i] = age
        H.male[i] = male
        H.first[i] = (FIRST_M if male else FIRST_F)[rng.integers(len(FIRST_M if male else FIRST_F))]
        H.hh[i] = hh
        H.home[i] = home
        return i

    for h, (home, size) in enumerate(zip(residences, sizes)):
        home = int(home)
        btype = int(wb["type"][home])
        rural = int(wb["town"][home]) < 0
        last = LAST[rng.integers(len(LAST))]
        members = []
        if size == 1:
            age = int(rng.choice([rng.integers(19, 40), rng.integers(40, 65), rng.integers(65, 92)], p=[0.35, 0.35, 0.3]))
            members.append(new_person(age, rng.random() < 0.5, h, home))
        else:
            pa = int(rng.integers(21, 80)) if size == 2 else int(rng.integers(24, 56))
            members.append(new_person(pa, True, h, home))
            single_parent = size >= 2 and rng.random() < 0.18 and pa < 50
            if not single_parent:
                members.append(new_person(int(np.clip(pa + rng.integers(-5, 6), 18, 95)), False, h, home))
            elif size == 2:
                members.append(new_person(int(rng.integers(1, max(2, pa - 18))), rng.random() < 0.5, h, home))
            while len(members) < size:
                if rng.random() < 0.08 and pa > 45:
                    a = int(min(95, pa + rng.integers(22, 32)))   # grandparent
                else:
                    a = int(rng.integers(0, max(1, min(20, pa - 18))))
                members.append(new_person(a, rng.random() < 0.5, h, home))
        for m in members:
            H.last[m] = last
        hh_members.append(members)
        is_rural_hh.append(rural or btype in (B_FARMHOUSE, B_CABIN))
        hh_home.append(home)

    # nursing home residents: each their own household
    for _ in range(n_nursing):
        h = len(hh_members)
        i = new_person(int(rng.integers(72, 97)), rng.random() < 0.4, h, nursing)
        H.last[i] = LAST[rng.integers(len(LAST))]
        hh_members.append([i])
        is_rural_hh.append(False)
        hh_home.append(nursing)
    assert pid == N, (pid, N)
    H.hh_members = hh_members

    # ------------------------------------------------------------ jobs
    slots: list[tuple[int, int]] = []  # (job, building)
    for bid in range(world.n_b):
        t = int(wb["type"][bid])
        for job, n in JOB_SLOTS.get(t, []):
            sc = 1.0 if int(wb["town"][bid]) == 0 or t in (B_DEPOT, B_HOSPITAL, B_FACTORY) else 0.45
            slots += [(job, bid)] * max(1, int(round(n * sc)))
    rng.shuffle(slots)
    # gun shop owner and deputies are filled first so they exist
    slots.sort(key=lambda s: 0 if s[0] in (J_GUNSHOP, J_DEPUTY, J_DOCTOR, J_NURSE, J_RADIO) else 1)

    adults = [i for i in range(N) if 19 <= H.age[i] <= 66 and H.home[i] != nursing]
    rng.shuffle(adults)
    rural_set = {i for i in adults if is_rural_hh[H.hh[i]]}
    # farmers: rural adults on farms
    for i in adults:
        home = H.home[i]
        if wb["type"][home] == B_FARMHOUSE and rng.random() < 0.7:
            H.job[i] = J_FARMER
            H.work[i] = home
    pool = [i for i in adults if H.job[i] == 0]
    town_pool = [i for i in pool if i not in rural_set]
    rural_pool = [i for i in pool if i in rural_set]
    ti = ri = 0
    for job, bid in slots:
        # 75% of town jobs go to town residents
        use_town = rng.random() < 0.75 and ti < len(town_pool)
        if use_town:
            i = town_pool[ti]
            ti += 1
        elif ri < len(rural_pool):
            i = rural_pool[ri]
            ri += 1
        elif ti < len(town_pool):
            i = town_pool[ti]
            ti += 1
        else:
            break
        H.job[i] = job
        H.work[i] = bid
        if int(wb["type"][bid]) in SHIFT_JOBS:
            H.shift[i] = int(rng.choice([0, 1, 2], p=[0.45, 0.32, 0.23]))
    left = town_pool[ti:] + rural_pool[ri:]
    for i in left:
        r = rng.random()
        if r < 0.10:
            H.job[i] = J_TRUCKER   # long-haul owner-operator, home tonight
        elif r < 0.16:
            H.job[i] = J_MECHANIC
        elif r < 0.22:
            H.job[i] = J_FARMER if i in rural_set else J_NONE
    for i in np.flatnonzero(H.job == J_DEPUTY):
        H.gun[i] = 1                      # duty weapon
        H.ammo[i] = 45
    for i in range(N):
        if H.job[i] == 0:
            if H.age[i] >= 65:
                H.job[i] = J_RETIRED
            elif 5 <= H.age[i] <= 18:
                H.job[i] = J_STUDENT
        if H.age[i] < 10:
            H.dependent[i] = True
    # students attend the nearest school
    schools = np.flatnonzero(wb["type"] == B_SCHOOL)
    if len(schools):
        sx, sy = wb["x"][schools], wb["y"][schools]
        for i in np.flatnonzero(H.job == J_STUDENT):
            hx, hy = wb["x"][H.home[i]], wb["y"][H.home[i]]
            H.work[i] = int(schools[np.argmin((sx - hx) ** 2 + (sy - hy) ** 2)])

    # ------------------------------------------------------------ stats and traits
    for i in range(N):
        a = int(H.age[i])
        job = int(H.job[i])
        rural = is_rural_hh[H.hh[i]]
        nerve = rng.normal(5.0, 1.8)
        if a < 18:
            nerve -= 1.5
        elif a > 60:
            nerve += 0.8
        fit_mu = 7.5 if a < 30 else 6.0 if a < 45 else 4.8 if a < 60 else 3.6 if a < 72 else 2.4
        if a < 10:
            fit_mu = 3.0
        fitness = rng.normal(fit_mu, 1.3)
        firearm = rng.normal(4.5 if rural else 2.5, 1.8)
        melee = rng.normal(3.0, 1.5) + (fitness - 5) * 0.3
        medical = rng.normal(1.5, 1.0)
        driving = rng.normal(5.0, 1.3) if a >= 17 else rng.normal(1.5, 1.0) if a >= 14 else 0
        farming = rng.normal(5.5 if rural else 1.5, 1.6)
        mechanic = rng.normal(3.5 if rural else 2.0, 1.6) + (1.0 if H.male[i] else 0.0)
        leadership = rng.normal(4.0, 1.7)
        survival = rng.normal(4.5 if rural else 2.5, 1.6)
        compassion = rng.normal(5.5, 2.0)
        sociability = rng.normal(5.0, 2.0)
        trust_rate = float(np.clip(rng.lognormal(0.0, 0.35), 0.3, 1.8))
        independence = rng.normal(4.5 if not rural else 5.5, 2.0)
        violence = rng.normal(3.0, 1.8)
        attachment = rng.normal(3.0 + (3.0 if a > 65 else 0) + (2.0 if job == J_FARMER else 0), 1.5)
        if job == J_DEPUTY:
            nerve += 2
            firearm = rng.normal(7.5, 1.0)
            leadership += 1.5
            melee += 2
        elif job == J_FIREFIGHTER:
            nerve += 1.5
            fitness += 1
            medical += 3
            leadership += 1
        elif job == J_NURSE:
            nerve += 1.0
            medical = rng.normal(7.5, 1.0)
            compassion += 1.5
        elif job == J_DOCTOR:
            nerve += 0.8
            medical = rng.normal(9.0, 0.7)
            leadership += 1
        elif job == J_HOSPITAL_STAFF:
            medical = rng.normal(4.0, 1.0)
        elif job == J_TRUCKER:
            driving = rng.normal(8.8, 0.6)
            mechanic += 2
            independence += 2.5
            nerve += 0.5
        elif job == J_FARMER:
            farming = rng.normal(8.2, 0.9)
            mechanic += 2
            firearm += 1.5
            survival += 2
        elif job == J_MECHANIC:
            mechanic = rng.normal(8.0, 0.8)
            driving += 1.5
        elif job == J_GUNSHOP:
            firearm = rng.normal(9.0, 0.4)
            nerve = max(nerve, rng.normal(8.5, 0.6))
            independence += 2
        elif job == J_PHARMACIST:
            medical = rng.normal(7.0, 0.8)
        elif job == J_RADIO:
            sociability += 2
        elif job == J_TEACHER:
            leadership += 1
            compassion += 1
        elif job == J_CAREGIVER:
            medical += 2.5
            compassion += 1.5
        if rng.random() < 0.06 and 22 <= a <= 70:       # veterans
            firearm = max(firearm, rng.normal(7.0, 1.0))
            nerve += 1.5
            survival += 2
        H.nerve[i] = _clip(nerve, 1, 10)
        H.fitness[i] = _clip(fitness, 1, 10)
        H.firearm[i] = _clip(firearm)
        H.melee[i] = _clip(melee)
        H.medical[i] = _clip(medical)
        H.driving[i] = _clip(driving)
        H.farming[i] = _clip(farming)
        H.mechanic[i] = _clip(mechanic)
        H.leadership[i] = _clip(leadership)
        H.survival[i] = _clip(survival)
        H.compassion[i] = _clip(compassion)
        H.sociability[i] = _clip(sociability)
        H.trust_rate[i] = trust_rate if job != J_TRUCKER else trust_rate * 0.6
        H.independence[i] = _clip(independence)
        H.violence[i] = _clip(violence)
        H.attachment[i] = _clip(attachment)
        if a >= 60 and rng.random() < 0.35:
            H.chronic[i] = True
            H.chronic_days[i] = float(rng.integers(4, 31))

    # ------------------------------------------------------------ belongings
    vehicle_specs = []   # (kind, home building, household, owner person)
    for h, members in enumerate(hh_members):
        home = hh_home[h]
        if home == nursing:
            continue
        rural = is_rural_hh[h]
        adults_h = [m for m in members if H.age[m] >= 18]
        drivers = [m for m in members if H.age[m] >= 16]
        # food at home (person-days)
        per = rng.uniform(4, 14) if not rural else rng.uniform(14, 70)
        wb["food"][home] += per * len(members)
        if rng.random() < (0.12 if rural else 0.05):   # well-stocked pantry
            wb["food"][home] += rng.uniform(60, 250)
        # dogs
        if rng.random() < (0.55 if rural else 0.33):
            wb["dogs"][home] = min(3, int(wb["dogs"][home]) + 1)
        # firearms
        if adults_h and rng.random() < (0.62 if rural else 0.33):
            owner = max(adults_h, key=lambda m: H.firearm[m])
            H.gun[owner] = int(rng.choice([1, 2, 3], p=[0.45, 0.3, 0.25]))
            if H.gun[owner] == 2 and rng.random() < 0.4:
                H.gun[owner] = 4              # the AR in the closet rather than the deer rifle
            H.ammo[owner] = int(rng.integers(20, 300))
            if rng.random() < 0.2:
                H.ammo[owner] += int(rng.integers(200, 1500))
            # most guns stay in the house; a few handgun owners carry
            if not (H.gun[owner] == 1 and rng.random() < 0.25) and H.job[owner] != J_DEPUTY:
                wb["guns"][home] += 1
                wb["ammo"][home] += H.ammo[owner]
                H.gun[owner] = 0
                H.ammo[owner] = 0
        # radios
        if rng.random() < (0.5 if rural else 0.25):
            wb["radio"][home] = max(1, int(wb["radio"][home]))
        if rng.random() < 0.06 and drivers:
            H.radio[drivers[0]] = 2     # CB / two-way
        # vehicles
        if drivers:
            nveh = 1 if rng.random() < 0.93 else 0
            if len(drivers) >= 2 and rng.random() < 0.6:
                nveh += 1
            for v in range(nveh):
                owner = drivers[min(v, len(drivers) - 1)]
                kind = V_PICKUP if rng.random() < (0.65 if rural else 0.3) else V_CAR
                if H.job[owner] == J_TRUCKER and v == 0:
                    kind = V_SEMI
                    H.radio[owner] = 2   # CB radio in the cab
                vehicle_specs.append((kind, home, h, owner))
        # chronic meds at home
        for m in members:
            if H.chronic[m]:
                wb["chronic"][home] += rng.uniform(5, 40)
        # medicine cabinet
        if rng.random() < 0.15:
            wb["meds"][home] += 1

    # ------------------------------------------------------------ starting location (day 0, start hour)
    start_h = float(cfg.run.start_hour)
    for i in range(N):
        H.b[i] = H.home[i]
    place_by_schedule(H, world, start_h, int(cfg.run.start_day_of_week), rng, initial=True)
    for i in range(N):
        b = int(H.b[i])
        H.x[i] = wb["x"][b] + rng.uniform(-6, 6)
        H.y[i] = wb["y"][b] + rng.uniform(-6, 6)
        H.floor[i] = 0 if int(wb["floors"][b]) <= 1 else int(rng.integers(0, wb["floors"][b]))
        if not (6.0 <= start_h % 24 <= 22.5) and b == H.home[i]:
            H.asleep[i] = True
        if H.age[i] < 8 and start_h % 24 >= 20.0 and b == H.home[i]:
            H.asleep[i] = True

    # ------------------------------------------------------------ hospital patients and ER
    hosp = world.pois["hospital"]
    candidates = [i for i in range(N) if H.age[i] >= 40 and H.job[i] not in (J_NURSE, J_DOCTOR, J_HOSPITAL_STAFF, J_DEPUTY)
                  and not H.dependent[i] and H.home[i] != nursing]
    rng.shuffle(candidates)
    candidates.sort(key=lambda i: -H.age[i] + rng.uniform(0, 40))
    n_in = int(95 * cfg.county.population / 57200)
    n_er = 16
    patients = candidates[:n_in]
    for i in patients:
        H.b[i] = hosp
        H.floor[i] = int(rng.integers(1, wb["floors"][hosp]))
        H.patient[i] = True
        H.asleep[i] = rng.random() < 0.5
        H.mobile[i] = rng.random() < 0.55
        H.fitness[i] = min(H.fitness[i], 2.5)
    er = [i for i in candidates[n_in:n_in + 400] if H.age[i] < 75][:n_er]
    for i in er:
        H.b[i] = hosp
        H.floor[i] = 0
        H.patient[i] = True
    # a few visitors
    for i in [m for i in patients[:25] for m in hh_members[H.hh[i]] if m != i and H.age[m] >= 18][:30]:
        H.b[i] = hosp
        H.floor[i] = H.floor[patients[0]]
    # patient zero: an adult man brought in by ambulance with a bite on his forearm
    pz_cands = [i for i in range(N) if H.male[i] and 25 <= H.age[i] <= 60 and not H.patient[i]
                and H.job[i] not in (J_NURSE, J_DOCTOR, J_HOSPITAL_STAFF)]
    pz = int(pz_cands[rng.integers(len(pz_cands))])
    H.b[pz] = hosp
    H.floor[pz] = 0
    H.patient[pz] = True
    H.asleep[pz] = False
    for i in list(patients) + er + [pz]:
        H.x[i] = wb["x"][hosp] + rng.uniform(-20, 20)
        H.y[i] = wb["y"][hosp] + rng.uniform(-20, 20)

    H.stats0 = H.stat_matrix()
    _bodies(H, rng.spawn(1)[0])
    # what they'd fight with, and what they have on (their own dice: nothing above changes)
    from .body import arm_melee, dress
    kit = rng.spawn(1)[0]
    homes = np.maximum(H.home, 0)
    farm = (wb["type"][homes] == B_FARMHOUSE) & (H.home >= 0)
    H.melee_w[:] = arm_melee(kit, H.job, H.age, farm)
    H.gear[:] = dress(kit, H.job, H.age)
    return H, vehicle_specs, {"patient_zero": pz, "patients": patients, "er": er}


RETAIL = np.array([B_STORE, B_GROCERY, B_GAS, B_PHARMACY, B_MOTEL, B_GUNSHOP])


def scheduled_building(H: Humans, world, hour: float, dow: int) -> np.ndarray:
    """Where each person's routine puts them at this hour (vectorized)."""
    hour = hour % 24
    wt = np.where(H.work >= 0, world.b["type"][np.maximum(H.work, 0)], -1)
    s = H.shift
    weekend = dow % 7 >= 5
    at = np.zeros(H.n, dtype=bool)
    at |= (s == 0) & (7 <= hour < 15)
    at |= (s == 1) & (15 <= hour < 23)
    at |= (s == 2) & (hour >= 23 or hour < 7)
    reg = s < 0
    rest = wt == B_RESTAURANT
    retail = np.isin(wt, RETAIL)
    school = wt == B_SCHOOL
    farm = wt == B_FARMHOUSE
    at |= reg & rest & (10 <= hour < 22)
    at |= reg & retail & (8 <= hour < 20)
    if not weekend:
        at |= reg & school & (7.5 <= hour < 15.5)
        at |= reg & ~rest & ~retail & ~school & ~farm & (8 <= hour < 17)
    want = np.where(at & (H.work >= 0), H.work, H.home)
    return want.astype(np.int32)


def place_by_schedule(H: Humans, world, hour: float, dow: int, rng, initial: bool = False, idx=None) -> np.ndarray:
    """Set H.b for unaware people from their work schedule. Returns ids that changed building."""
    want = scheduled_building(H, world, hour, dow)
    ok = H.alive & ~H.patient & (want != H.b)
    if idx is not None:
        m = np.zeros(H.n, dtype=bool)
        m[idx] = True
        ok &= m
    changed = np.flatnonzero(ok)
    if initial:
        H.b[changed] = want[changed]
    return changed
