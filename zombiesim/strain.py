"""The strain: what kind of dead this run has, drawn once from the seed.

Every run draws a hidden virulence score v (a z-score: 0 is the typical
strain, +2 is the worst one in twenty runs or so) and then each trait from

    z_trait = weight * v + noise * N(0, 1)

so traits mostly move together (a bad strain tends to be fast AND hard to put
down AND quick to spread) but not in lockstep. A trait then scales its config
value: multiplicatively for sizes and speeds, on the logit for chances.

The draw is written into the config before anything reads it, logged as the
run's first event (`strain`), and kept in summary.json, so a sweep can line up
outcomes against strains. Pin one with --set strain.virulence=1.5, pin a trait
with --set strain.fix.speed=0.4, widen or narrow one trait's spread with
--set strain.units.toughness=0.8 (how far one unit of z moves it), or turn it all off with strain.enabled=false.
"""
from __future__ import annotations

import math

import numpy as np

# name: (config key, how it scales, weight on v, noise, size of one unit of z)
#   scale "mul": value * exp(unit * z)      "logit": logistic(logit(value) + unit * z)
TRAITS = {
    # how fast they move
    "speed":      (("zombies.shamble_mps", "zombies.pursue_mps", "zombies.drift_mps"), "mul", 0.6, 0.6, 0.30),
    # how far they hear: a lower threshold hears fainter sounds
    "hearing":    (("zombies.hear_threshold",), "mul", -0.5, 0.7, 0.35),
    "sight":      (("zombies.sight_m_day", "zombies.sight_m_night"), "mul", 0.4, 0.7, 0.25),
    # how hard to put down: divides every chance of a kill
    "toughness":  (("encounter.zombie_toughness",), "mul", 0.7, 0.6, 0.55),
    # whether they know someone is behind a door, however quiet
    "scent":      (("zombies.scent_prob",), "mul", 1.0, 0.5, 0.9),
    # how hard they lean on a door
    "strength":   (("zombies.push_strength",), "mul", 0.8, 0.5, 0.45),
    # how hard they go for you once they're on you
    "aggression": (("encounter.bite_mult",), "mul", 0.6, 0.6, 0.30),
    # whether a bite carries it at all
    "infectious": (("infection.bite_infect_prob", "infection.scratch_infect_prob"), "logit", 0.7, 0.6, 1.2),
    # whether the dead who were never bitten rise anyway
    "rising":     (("infection.reanimate_prob",), "logit", 0.6, 0.7, 1.2),
    # how long from bite to turning: both ways are dangerous (fast is a surprise
    # in the open; slow is a hidden bite inside a shelter), so it does not follow v
    "incubation": (("infection.timer_median_min", "infection.timer_max_min"), "mul", 0.0, 1.0, 0.8),
    # how long the dead last before they rot and slow down (decay, see zombies.py)
    "endurance":  (("zombies.decay_halflife_days",), "mul", 0.9, 0.4, 1.0),
    # how many come back as something worse (specials.py)
    # (not brutes: those stay one in `specials.brute` of the dead, whatever the strain)
    "specials":   (("specials.howler", "specials.lurker", "specials.runner"), "mul", 0.8, 0.7, 0.9),
    # whether their legs give out before the rest of them (they crawl) or carry them to the end at a
    # floor pace: a bad strain keeps them walking (drawn last, so older seeds keep their other traits)
    "legs":       (("zombies.legs_fail",), "logit", -0.6, 0.8, 1.0),
}


def _get(cfg, dotted):
    cur = cfg
    for p in dotted.split("."):
        cur = cur[p]
    return cur


def _set(cfg, dotted, value):
    parts = dotted.split(".")
    cur = cfg
    for p in parts[:-1]:
        cur = cur[p]
    cur[parts[-1]] = value


def draw(cfg, seed: int) -> dict | None:
    """Draw this run's strain, write it into cfg, and return what was drawn (None if off)."""
    sc = cfg.get("strain") or {}
    if not sc.get("enabled", True):
        return None
    rng = np.random.default_rng([int(seed), 99])
    v = sc.get("virulence")
    v = float(rng.normal(0.0, float(sc.get("virulence_sd", 1.0)))) if v is None else float(v)
    noise_scale = float(sc.get("trait_noise", 1.0))
    fix = sc.get("fix") or {}
    units = sc.get("units") or {}             # how far one unit of z moves a trait, by name (TRAITS' default if absent)
    out = {"virulence": round(v, 3), "z": {}, "values": {}}
    for name, (keys, how, w, noise, unit) in TRAITS.items():
        e = rng.normal()                      # drawn every time, so pinning one trait leaves the others as they were
        z = float(fix[name]) if name in fix else w * v + noise * noise_scale * e
        unit = float(units.get(name, unit))
        out["z"][name] = round(z, 3)
        for key in keys:
            base = float(_get(cfg, key))
            if how == "mul":
                val = base * math.exp(unit * z)
            else:
                p = min(max(base, 1e-4), 1 - 1e-4)
                val = 1.0 / (1.0 + math.exp(-(math.log(p / (1 - p)) + unit * z)))
            _set(cfg, key, val)
            out["values"][key] = round(val, 4)
    # keep the timer limits sensible around the new median
    inf = cfg.infection
    inf.timer_min_min = min(float(inf.timer_min_min), 0.5 * float(inf.timer_median_min))
    inf.timer_max_min = max(float(inf.timer_max_min), 3.0 * float(inf.timer_median_min))
    return out


def describe(st: dict) -> str:
    """One line for the log and the miner, e.g. 'fast and hard to put down; a bite turns you in about 40 minutes'."""
    if not st:
        return "the usual undead"
    z = st["z"]
    words = []
    for trait, hi, lo in (("speed", "fast", "slow"), ("toughness", "hard to put down", "easy to put down"),
                          ("endurance", "slow to rot", "quick to rot"), ("hearing", "deaf to all but loud noise", "quick to hear")):
        v = z.get(trait, 0)
        if v > 0.8:
            words.append(hi)
        elif v < -0.8:
            words.append(lo)
    what = (", ".join(words[:-1]) + " and " + words[-1]) if len(words) > 1 else words[0] if words else "ordinary"
    m = st["values"].get("infection.timer_median_min")
    turn = f"about {round(m)} minutes" if m and m < 90 else f"about {m / 60:.0f} hours" if m else "a few hours"
    tail = "; not every bite takes" if z.get("infectious", 0) < -1.0 else ""
    if z.get("scent", 0) > 1.2:
        tail += "; they find you however quiet you keep"
    if z.get("specials", 0) > 1.0:
        tail += "; more than a few come back as something worse"
    return f"The undead are {what}; a bite turns you in {turn}{tail}."
