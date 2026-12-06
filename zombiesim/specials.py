"""Special infected: a few of the dead come back as something worse.

When a body rises it may become one of these (chances in `specials`, scaled by
the strain, and by who the person was):

  brute   a big body that kept its strength. It takes several hits to the head
          (`brute_hp`), shrugs off body hits, can't be pulled off anyone, and
          what it grabs it crushes. At a barricade it pushes like `brute_push`
          of the others. People with little nerve break and run when they see
          one. Strong, fit adults are the likeliest to come back this way.
  howler  screams at whatever it's after: a sound that carries a kilometer and
          brings the dead from all around. Put it down first, and quietly.
  lurker  makes no sound and pays little mind to any; it waits where it rose,
          and its first lunge in a fight comes before anyone sees it.
  runner  fast. Young, fit people come back as runners more often.

Brutes and howlers are tracked from the moment they rise: who they were, who
they kill, the doors they break, and who finally puts them down (events
`special`, `brute_breach`, `special_down`). Turn it all off with
specials.enabled=false, or one kind with e.g. specials.brute=0.
"""
from __future__ import annotations

import numpy as np

from .constants import J_DEPUTY, J_FARMER, J_FIREFIGHTER, J_FACTORY, Z_PRESS, Z_PURSUE, Z_INSIDE

ORDINARY, BRUTE, HOWLER, LURKER, RUNNER = 0, 1, 2, 3, 4
NAMES = {ORDINARY: "ordinary", BRUTE: "brute", HOWLER: "howler", LURKER: "lurker", RUNNER: "runner"}
TRACKED = (BRUTE, HOWLER)


class Specials:
    def __init__(self, sim):
        self.sim = sim
        self.rng = np.random.default_rng([int(sim.seed), 55])     # its own dice: turning specials off changes nothing else
        self.rec: dict[int, dict] = {}                            # zombie -> history (brutes and howlers)
        self.counts = {k: 0 for k in NAMES}

    @property
    def cfg(self):
        return self.sim.cfg.get("specials") or {}

    def on_rise(self, z: int, p: int) -> int:
        """A body has just risen as zombie z: decide what it is."""
        cfg = self.cfg
        r = float(self.rng.random())
        if not cfg.get("enabled", True) or p < 0:
            return ORDINARY
        sim = self.sim
        H, Z = sim.H, sim.Z
        age, fit = float(H.age[p]), float(H.fitness[p])
        big = 1.5 if int(H.job[p]) in (J_FARMER, J_FIREFIGHTER, J_DEPUTY, J_FACTORY) else 1.0
        w = (
            (BRUTE, float(cfg.get("brute", 0.0)) * (16 <= age <= 65) * (fit / 5.0) ** 2 * big),
            (HOWLER, float(cfg.get("howler", 0.0)) * (age >= 10)),
            (LURKER, float(cfg.get("lurker", 0.0))),
            (RUNNER, float(cfg.get("runner", 0.0)) * (age >= 10) * (fit / 5.0) * (1.5 if age < 40 else 0.5)),
        )
        acc = 0.0
        kind = ORDINARY
        for k, pk in w:
            acc += pk
            if r < acc:
                kind = k
                break
        if kind == ORDINARY:
            return kind
        Z.kind[z] = kind
        self.counts[kind] += 1
        if kind == BRUTE:
            Z.hp[z] = float(cfg.get("brute_hp", 4))
        if kind in TRACKED:
            b = int(Z.b[z])
            self.rec[z] = {"kind": kind, "person": p, "born": sim.tick, "kills": 0, "bitten": 0, "breaches": [],
                           "howls": 0}
            sim.log.ev("special", z=z, a=p, kind=NAMES[kind], bld=b if b >= 0 else None,
                       x=round(float(Z.x[z])), y=round(float(Z.y[z])))
        return kind

    # ------------------------------------------------------------ during a fight (combat.py)
    def struck(self, z: int, victim: int, killed: bool) -> None:
        r = self.rec.get(z)
        if r is not None:
            r["kills" if killed else "bitten"] += 1

    def down(self, z: int, by: list, shots: int, indoors_b: int) -> None:
        """A tracked special has been put down."""
        sim = self.sim
        r = self.rec.pop(z, None)
        if r is None:
            return
        sim.log.ev("special_down", z=z, kind=NAMES[r["kind"]], a=by[0] if by else None, people=by[:8] or None,
                   was=r["person"], kills=r["kills"], bitten=r["bitten"], breaches=len(r["breaches"]) or None,
                   days=round((sim.tick - r["born"]) / sim.ticks_per_day, 1), shots=shots or None,
                   bld=indoors_b if indoors_b >= 0 else None)

    # ------------------------------------------------------------ every tick (sim.step)
    def step(self) -> None:
        sim = self.sim
        Z = sim.Z
        cfg = self.cfg
        every = int(cfg.get("howl_every_ticks", 6))
        if not self.rec or sim.tick % max(1, every):
            return
        r_m, loud = cfg.get("howl", [1000, 0.85])
        snd = sim.SND.get("howl", sim.SND.get("scream"))
        for z, r in list(self.rec.items()):
            if not Z.alive[z]:
                self.rec.pop(z, None)          # rotted away, or put down without anyone seeing which one it was
                continue
            if r["kind"] != HOWLER:
                continue
            st = int(Z.state[z])
            b = int(Z.b[z])
            after_someone = st in (Z_PURSUE, Z_PRESS) or (st == Z_INSIDE and b >= 0 and sim.b_occ[b] > 0)
            if not after_someone:
                continue
            x, y = float(Z.x[z]), float(Z.y[z])
            sim.sound.emit(x, y, float(r_m), float(loud), snd, b)
            sim.note_noise("howl", x, y, -1, b)
            r["howls"] += 1
            if r["howls"] in (1, 12, 48):
                sim.log.ev("howl", z=z, was=r["person"], n=r["howls"], bld=b if b >= 0 else None,
                           x=round(x), y=round(y))

    def breach(self, b: int, pressers: np.ndarray) -> None:
        """A barricade gave: if a brute was at it, that's its doing."""
        Z = self.sim.Z
        br = pressers[Z.kind[pressers] == BRUTE]
        for z in br.tolist():
            r = self.rec.get(z)
            if r is not None:
                r["breaches"].append(b)
                self.sim.log.ev("brute_breach", z=z, was=r["person"], bld=b, n=len(pressers),
                                kills=r["kills"])
