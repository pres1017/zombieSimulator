"""The people and the undead of the 3F prototype: small jointed bodies, posed and drawn offline
from eight sides as the game's camera sees them. Run `python3 godot/proto/art/figures.py`.

figures_shade.png  R how light, G blood (more of it on the undead), B a fixed dark part (shoes,
                   outline, eyes), A whether there is anything
figures_parts.png  R skin, G hair, B what is worn above, A 255 minus what is worn below (so that
                   nothing is lost where alpha is 0)

One body thus serves everybody: the colors of skin, hair and clothes come with each person, and
stay theirs when they get up again. A row is a body and a pose, a column a side.
"""
import os
from multiprocessing import Pool
import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
W, H = 48, 64
PX = 30.0                       # pixels to the meter
PITCH = np.radians(38)
SKIN, HAIR, TOP, BOTTOM, DARK = range(5)
BODIES = ["man", "woman", "child"]
# (rust proto/live.rs `pose` knows them by their place in this list)
POSES = [("stand", 0)] + [("walk", k) for k in range(6)] + [("sit", 0), ("crouch", 0), ("lie", 0), ("work", 0)] \
    + [("hips", 0), ("arms", 0), ("look", 0)] + [("run", k) for k in range(6)] \
    + [(p, k) for p in ("drag", "stiff", "stoop") for k in range(6)] \
    + [(p, k) for p in ("slack", "aside", "sag", "gape") for k in range(2)] \
    + [(p, k) for p in ("beat", "pound", "claw", "lean") for k in range(2)] \
    + [("crawl", 0), ("crawl", 1), ("corpse", 0), ("back", 0), ("curl", 0)] \
    + [(p, k) for p in ("lurch", "reel") for k in range(6)] + [("fight", 0), ("fight", 1), ("cower", 0)] \
    + [("rifle", 0), ("rifle", 1), ("pistol", 0), ("pistol", 1), ("load", 0), ("guard", 0)] \
    + [("swing", k) for k in range(4)] + [("stab", k) for k in range(3)] + [("pull", 0)] \
    + [(p, k) for p in ("held", "fall", "grab", "jolt", "drop") for k in range(2)] \
    + [(p, k) for p in ("shove", "fend") for k in range(2)] + [("nurse", 0), ("low", 0), ("lowp", 0), ("wince", 0)]
# In the look of Phase 5 only (people_pack.py): steps of one movement, or rounds of it. A figure that is a picture
# shows the nearest of those above (rust proto/live.rs `pose::plain`).
MORE = [(p, k) for p in ("press", "seize", "feed", "grip", "writhe") for k in range(4)] + [("buckle", k) for k in range(3)] \
    + [("rock", k) for k in range(4)] + [("sprawl", k) for k in range(2)] + [("limp", 0), ("supine", 0), ("supine", 1)]
DEAD = {"press", "seize", "feed", "rock", "drag", "stiff", "stoop", "slack", "aside", "sag", "gape", "beat", "pound", "claw", "lean", "crawl", "corpse", "back", "curl", "lurch", "reel", "grab", "jolt", "drop"}
LAST = {"rifle": 1, "pistol": 1, "swing": 3, "stab": 2, "held": 1, "fall": 1, "grab": 1, "jolt": 1, "drop": 1, "shove": 1, "fend": 1}
ARMED = ("rifle", "pistol", "load", "guard", "swing", "fend", "low", "lowp")    # (what is in their hands may leave the picture, they do not)
LAID = ("lie", "corpse", "crawl", "back", "curl", "writhe", "limp", "supine")
TURNED = ("writhe", "supine")                               # the head is where the back was: so they come to lie who fall over backwards


def rot(v, a, axis):
    c, s = np.cos(a), np.sin(a)
    x, y, z = v
    return np.array({"x": (x, y * c - z * s, y * s + z * c), "y": (x * c + z * s, y, -x * s + z * c), "z": (x * c - y * s, x * s + y * c, z)}[axis])


def skeleton(body, pose, k):
    """Capsules (from, to, radius, radius, part, blood), y up, facing +z, meters."""
    s = {"man": 1.0, "woman": .94, "child": .66}[body]
    bulk = {"man": 1.0, "woman": .86, "child": .84}[body]
    head = {"man": .125, "woman": .12, "child": .125}[body]
    dead = pose in DEAD
    if pose in LAST:                                     # (none of these goes round)
        k = min(k, LAST[pose])
    ph = k / 6 * 2 * np.pi
    hip = np.array([0, .90 * s, 0.])
    lean, side, look, turn = .05, 0., 0., 0.
    thigh, shin = .43 * s, .43 * s
    up, fore = .29 * s, .27 * s
    la, ra, lk, rk = 0., 0., .05, .05                    # hips forward, knees back
    lsh, rsh, lel, rel = .12, .12, .15, .15              # shoulders forward, elbows
    spread = .10
    lsp = rsp = spread
    if pose == "walk":
        a = .52
        la, ra = a * np.sin(ph), -a * np.sin(ph)
        lk, rk = .15 + .75 * max(0, np.cos(ph)), .15 + .75 * max(0, -np.cos(ph))
        lsh, rsh = -.55 * np.sin(ph), .55 * np.sin(ph)
        lel = rel = .5
        lean = .10
        hip[1] -= .02 * abs(np.sin(ph))
    elif pose == "run":
        a = .85
        la, ra = a * np.sin(ph), -a * np.sin(ph)
        lk, rk = .35 + 1.25 * max(0, np.cos(ph)), .35 + 1.25 * max(0, -np.cos(ph))
        lsh, rsh = -.95 * np.sin(ph), .95 * np.sin(ph)
        lel = rel = 1.5
        lean = .30
        hip[1] += .03 * abs(np.cos(ph))
    elif pose == "hips":
        lsh = rsh = -.35
        lel = rel = 1.25
        lsp = rsp = .62
        la, ra, side = .08, -.06, .04
    elif pose == "arms":                                 # crossed before the chest
        lsh = rsh = .55
        lel = rel = 1.75
        lsp, rsp = -.35, -.30
        look = .08
    elif pose == "look":                                 # a hand over the eyes
        rsh, rel, rsp = 1.55, 1.85, .30
        la, ra, look, turn = .16, -.12, -.10, .30
    elif pose == "drag":                                 # one leg comes after, one shoulder hangs
        a = .34
        la, ra = a * np.sin(ph) + .05, -.5 * a * np.sin(ph) - .05
        lk, rk = .2 + .4 * max(0, np.cos(ph)), .10
        lean, side, look, turn = .34, .14 + .07 * np.sin(ph), .40, .35
        lsh, rsh = .75 + .12 * np.sin(ph), .20 - .12 * np.sin(ph)
        lel, rel, lsp, rsp = .35, .12, .16, .24
        hip[1] -= .05
    elif pose == "stiff":                                # upright, on knees that will not bend
        a = .30
        la, ra = a * np.sin(ph), -a * np.sin(ph)
        lk, rk = .06, .06
        lean, side, look, turn = .02, -.13 * np.sin(ph), -.32, -.45
        lsh, rsh = .12 + .10 * np.sin(ph), 1.05 + .08 * np.cos(ph)
        lel, rel, lsp, rsp = .05, .55, .20, .10
    elif pose == "stoop":                                # bent double, both arms to the ground
        a = .42
        la, ra = a * np.sin(ph) + .25, -a * np.sin(ph) + .25
        lk, rk = .55 + .3 * max(0, np.cos(ph)), .55 + .3 * max(0, -np.cos(ph))
        lean, side, look = .85, -.08 + .05 * np.sin(ph), -.25
        lsh, rsh = .55 + .22 * np.sin(ph), .55 - .22 * np.sin(ph)
        lel, rel, lsp, rsp = .10, .25, .12, .18
        hip[1] -= .10
    elif pose == "lurch":                                # after somebody: it all but falls forward, arms out
        a = .62
        la, ra = a * np.sin(ph) + .18, -.8 * a * np.sin(ph) + .10
        lk, rk = .25 + .8 * max(0, np.cos(ph)), .15 + .45 * max(0, -np.cos(ph))
        lean, side, look, turn = .50, .10 * np.sin(ph) + .05, -.42, .18
        lsh, rsh = 1.25 + .20 * np.sin(ph), .95 - .25 * np.sin(ph)
        lel, rel, lsp, rsp = .20, .45, .05, .14
        hip[1] -= .05
    elif pose == "reel":                                 # wide-legged, from one side to the other
        a = .36
        la, ra = a * np.sin(ph), -a * np.sin(ph)
        lk, rk = .12 + .35 * max(0, np.cos(ph)), .30
        lean, side, look, turn = .12 + .10 * np.cos(ph), .30 * np.sin(ph), .55, -.8 * np.sin(ph)
        lsh, rsh = -.10 - .30 * np.sin(ph), .45 + .25 * np.sin(ph)
        lel, rel, lsp, rsp = .10, .70, .42, .30
        hip[1] -= .04
    elif pose == "fight":                                # both hands on something, over the shoulder and down
        lean, look = (.32, .05) if k else (-.05, .0)
        lsh, rsh = (1.05, 1.15) if k else (2.35, 2.25)
        lel, rel = (.25, .30) if k else (1.25, 1.35)
        lsp, rsp = -.22, -.22
        la, ra, lk, rk = .45, -.40, .35, .12
    elif pose == "cower":                                # small, the arms over the head
        hip[1] = .52 * s
        la, ra, lk, rk = 1.25, 1.05, 1.95, 1.85
        lean, look = .62, .55
        lsh, rsh, lel, rel = 2.10, 2.20, 1.95, 1.85
        lsp, rsp = .10, .10
    elif pose == "rifle":                                # a long gun at the shoulder; k: the kick of it
        lean, look = -.02 - .09 * k, .10
        rsh, rel, rsp = 1.02 + .10 * k, 1.20, .30
        lsh, lel, lsp = 1.60 + .14 * k, .12, -.42
        la, ra, lk, rk = .30, -.28, .16, .08
    elif pose == "pistol":                               # both hands, the arms out
        lean = .06 - .08 * k
        lsh = rsh = 1.48 + .30 * k
        lel = rel = .10 + .12 * k
        lsp = rsp = -.36
        la, ra, lk, rk = .24, -.24, .22, .16
    elif pose == "load":                                 # the head over what the hands do
        lean, look = .12, .50
        lsh, rsh, lel, rel = .62, .55, 1.15, 1.25
        lsp, rsp = -.40, -.34
        la, ra, lk, rk = .16, -.14, .20, .12
    elif pose == "guard":                                # something held up between them and it
        lean = .12
        lsh, rsh, lel, rel = .70, .62, 1.05, 1.25
        lsp, rsp = -.34, -.26
        la, ra, lk, rk = .30, -.30, .30, .20
    elif pose == "swing":                                # back over the shoulder, over, down, and up again
        n = k
        lean, side = (-.12, .16, .44, .28)[n], (.10, .04, -.08, -.04)[n]
        lsh, rsh = (2.30, 1.80, .92, .62)[n], (2.55, 1.90, .98, .70)[n]
        lel, rel = (1.05, .35, .15, .55)[n], (1.25, .35, .15, .60)[n]
        lsp = rsp = -.30
        la, ra, lk, rk = .48, -.40, .38, .12
    elif pose == "stab":                                 # one hand back, in, and out; the other keeps it off
        n = k
        lean = (.02, .34, .16)[n]
        rsh, rel, rsp = (-.55, 1.62, .98)[n], (1.70, .05, .85)[n], .06
        lsh, lel, lsp = (1.30, .55, .90)[n], (.45, 1.2, .8)[n], .02
        la, ra, lk, rk = (.24, .55, .34)[n], (-.24, -.48, -.30)[n], .30, .10
    elif pose == "pull":                                 # hands on it, the weight behind
        lean, look = -.30, .15
        lsh = rsh = 1.55
        lel = rel = .55
        lsp = rsp = -.12
        la, ra, lk, rk = .62, .10, .35, .50
        hip[1] -= .06
    elif pose == "held":                                 # bent away from what has them, the arms before the face
        lean, side, look, turn = -.24, .16 - .30 * k, -.10, .5 - .9 * k
        lsh, rsh, lel, rel = 1.25 + .3 * k, 1.60 - .3 * k, 1.0, .75
        lsp = rsp = -.05
        la, ra, lk, rk = .42 - .3 * k, -.12 + .4 * k, .50, .42
        hip[1] -= .06
    elif pose == "shove":                                # both hands before the chest, and out against it
        lean = (-.10, .36)[k]
        lsh, rsh = ((.55, .50), (1.42, 1.50))[k]
        lel = rel = (1.75, .10)[k]
        lsp = rsp = (.10, -.04)[k]
        la, ra, lk, rk = ((.30, -.20, .35, .15), (.62, -.50, .42, .10))[k]
        hip[1] -= .04
    elif pose == "fend":                                 # the gun across, held off with it
        lean = (-.08, .32)[k]
        lsh, rsh = ((.75, .60), (1.45, 1.35))[k]
        lel, rel = ((1.45, 1.45), (.12, .20))[k]
        lsp = rsp = .06
        la, ra, lk, rk = ((.28, -.22, .32, .15), (.60, -.48, .42, .10))[k]
        hip[1] -= .04
    elif pose == "nurse":                                # a hand on the shoulder, and that arm hangs
        lean, side, look, turn = .30, .10, .34, .25
        lsh, lel, lsp = .02, .22, .05
        rsh, rel, rsp = .40, 2.05, -.72
        la, ra, lk, rk = .22, -.12, .42, .20
        hip[1] -= .05
    elif pose == "low":                                  # a long gun before the body, its muzzle to the ground
        lean, look = .04, -.04
        rsh, rel, rsp = -.25, 1.05, .10
        lsh, lel, lsp = .42, .30, -.42
        la, ra, lk, rk = .14, -.14, .12, .06
    elif pose == "lowp":                                 # both hands on it, down before them
        lean, look = .03, -.04
        lsh = rsh = .42
        lel = rel = .42
        lsp = rsp = -.34
        la, ra, lk, rk = .12, -.12, .10, .06
    elif pose == "wince":                                # snatched back from the teeth, turned away
        lean, side, look, turn = -.30, -.24, .10, -.70
        lsh, lel, lsp = 1.70, 1.75, .55
        rsh, rel, rsp = .75, 1.60, -.40
        la, ra, lk, rk = .52, -.34, .55, .62
        hip[1] -= .08
    elif pose == "fall":                                 # the knees go, and they with them
        hip[1] = (.62, .22)[k] * s
        lean, side, look = (-.28, -.42)[k], .12, -.20
        la, ra = (.90, 1.50)[k], (.60, 1.35)[k]
        lk, rk = (1.50, .25)[k], (1.62, .60)[k]
        lsh, rsh, lel, rel, lsp, rsp = .9, .3, .5, .6, .50, .70
    elif pose == "grab":                                 # the hands on somebody, then the teeth
        lean, look, side = (.28, .50)[k], (-.30, .10)[k], .06 - .10 * k
        lsh, rsh, lel, rel = 1.36, 1.20, .30 + .4 * k, .45 + .4 * k
        lsp = rsp = -.06
        la, ra, lk, rk = .48, -.30, .38, .16
        hip[1] -= .04
    elif pose == "jolt":                                 # thrown back by what hit it
        lean, side, look, turn = (-.42, -.20)[k], (.22, -.14)[k], -.45 + .5 * k, .7
        lsh, rsh, lel, rel = .75, -.45 + .5 * k, .5, .25
        lsp, rsp = .55, .62
        la, ra, lk, rk = .40, -.30 + .2 * k, .30, .45
        hip[1] -= .05
    elif pose == "drop":                                 # to its knees, and on its face
        hip[1] = (.58, .42)[k] * s
        lean, look, side = (.22, .78)[k], .65, .12
        la, ra, lk, rk = .55 + .2 * k, .30 + .3 * k, 1.75 + .35 * k, 1.60 + .4 * k
        lsh, rsh, lel, rel, lsp, rsp = .10, .05, .10, .15, .20, .24
    elif pose == "press":                                # upon somebody and not yet got hold: the hands go for them in turn
        n = np.pi / 2 * k
        lean, side, look, turn = .36 + .06 * np.sin(n), .09 * np.cos(n), -.38, .25 * np.cos(n)
        lsh, rsh = 1.42 + .34 * np.cos(n), 1.42 - .34 * np.cos(n)
        lel, rel = .30 - .28 * np.cos(n), .30 + .28 * np.cos(n)
        lsp, rsp = .02, .02
        la, ra, lk, rk = .42 + .10 * np.cos(n), -.26 - .10 * np.cos(n), .38, .22
        hip[1] -= .05
    elif pose == "seize":                                # arms around them, the teeth in the neck, and it tears
        lean, look = (.30, .46, .40, .50)[k], (-.45, .12, -.02, .16)[k]
        side, turn = (.02, .13, -.10, .16)[k], (0., .55, -.40, .65)[k]
        lsh, rsh = (1.34, 1.24, 1.30, 1.20)[k], (1.24, 1.32, 1.18, 1.34)[k]
        lel, rel = (.45, .85, .70, .90)[k], (.55, .75, .90, .70)[k]
        lsp, rsp = (.20, -.12, -.06, -.14)[k], (.20, -.06, -.14, -.08)[k]
        la, ra, lk, rk = .46, -.36, .40, .22
        hip[1] -= .05
    elif pose == "feed":                                 # on its knees over them, down with the teeth and up with what it has
        lean, look = (1.18, 1.30, .92, .62)[k], (.30, .42, .10, -.10)[k]
        side, turn = (.05, -.10, .12, .04)[k], (.2, -.5, .6, .3)[k]
        lsh, rsh = (.62, .50, .75, 1.00)[k], (.50, .66, .80, 1.05)[k]
        lel, rel = (.55, .70, 1.05, 1.75)[k], (.70, .50, 1.20, 1.60)[k]
        lsp, rsp = .10, .10
        la, ra, lk, rk = .30, .55, 1.95, 2.15
        hip[1] = .42 * s
    elif pose == "grip":                                 # held: they push at its face and chest, and twist to get free
        lean, look = (-.10, -.24, -.16, -.28)[k], (-.20, -.05, -.25, .05)[k]
        side, turn = (.08, -.18, .20, -.12)[k], (.5, -.7, .8, -.5)[k]
        lsh, rsh = (1.55, 1.25, 1.75, 1.10)[k], (1.20, 1.70, 1.05, 1.80)[k]
        lel, rel = (.95, 1.35, .60, 1.45)[k], (1.40, .70, 1.50, .55)[k]
        lsp = rsp = -.05
        la, ra = (.40, .10, -.15, .30)[k], (-.20, .25, .45, -.10)[k]
        lk, rk = (.45, .30, .55, .40)[k], (.50, .45, .35, .60)[k]
        hip[1] -= .06
    elif pose == "writhe":                               # on their back, the knees up, the hands against what is over them
        la, ra = (.95, .55, .80, .35)[k], (.40, .90, .60, 1.00)[k]
        lk, rk = (1.50, .80, 1.30, .45)[k], (.60, 1.45, .95, 1.55)[k]
        side = (.06, -.08, .10, -.05)[k]
        turn, look = (.6, -.5, .8, -.7)[k], .10
    elif pose == "buckle":                               # the legs go, they sink against it, and over backwards
        hip[1] = (.80, .50, .24)[k] * s
        lean, side, look = (.10, -.18, -.95)[k], (.06, .14, .12)[k], (.45, -.30, -.25)[k]
        la, ra = (.50, 1.10, 1.45)[k], (.35, .80, 1.20)[k]
        lk, rk = (.95, 1.95, .90)[k], (.80, 1.90, 1.10)[k]
        lsh, rsh = (.75, .60, 1.30)[k], (.45, .25, .90)[k]
        lel, rel, lsp, rsp = .6, .5, (.15, .35, .75)[k], (.20, .45, .85)[k]
    elif pose == "rock":                                 # struck or thrown off: back on one leg, the arms go up, and it finds its feet
        lean, side = (-.34, -.52, -.26, .06)[k], (.16, .26, -.10, -.06)[k]
        look, turn = (-.55, -.35, .30, .35)[k], (.7, .9, .2, -.2)[k]
        lsh, rsh = (.95, 1.35, .80, .50)[k], (.20, .75, .95, .40)[k]
        lel, rel, lsp, rsp = .4, .3, (.45, .70, .50, .25)[k], (.55, .80, .45, .25)[k]
        la, ra = (.35, .72, .10, .15)[k], (-.10, -.42, -.50, -.18)[k]
        lk, rk = (.30, .85, .20, .20)[k], (.35, .30, .75, .30)[k]
        hip[1] -= .05
    elif pose == "limp" or pose == "supine" and k:       # one knee fallen to the side
        la, lk, ra, rk, turn, side = .55, 1.15, .06, .10, .9, .06
    elif pose == "sprawl":                               # over forwards, onto the hands
        hip[1] = (.62, .30)[k] * s
        lean, look, side = (.70, 1.25)[k], (.05, -.30)[k], .08
        la, ra, lk, rk = (.75, .35)[k], (.30, .05)[k], (1.35, .75)[k], (1.10, .55)[k]
        lsh, rsh, lel, rel, lsp, rsp = 1.25, 1.05, .35, .45, .28, .32
    elif pose == "slack":                                # the head on the chest
        lean, look, side = .16 + .03 * k, .95, .03 - .06 * k
        lsh, rsh, lel, rel = .10, .16, .08, .10
        la, ra, lk, rk = .06, -.10, .10, .05
    elif pose == "aside":                                # the neck will not hold it
        lean, side, look, turn = .08, .16 + .04 * k, .05, 1.10
        lsh, rsh, lel, rel = .42, -.08, .75, .05
        lsp, rsp = .12, .26
        la, ra, lk, rk = -.12, .16, .02, .30
    elif pose == "sag":                                  # arms before it, as if it had forgotten them
        lean, side, look = .52, -.10 + .05 * k, .15
        lsh, rsh, lel, rel = .95 + .08 * k, .60, .25, .55
        la, ra, lk, rk = .35, .10, .50, .35
        hip[1] -= .07
    elif pose == "gape":                                 # looks up at nothing
        lean, side, look, turn = -.10, -.06, -.62 - .08 * k, -.30
        lsh, rsh, lel, rel = -.10, .05, .05, .15
        lsp, rsp = .22, .18
        la, ra, lk, rk = .10, -.06, .04, .12
    elif pose == "beat":                                 # both fists, one after the other
        lean, side, look, turn = .22, .05 - .10 * k, .10, -.15
        lsh, rsh = (2.45, 1.35) if k else (1.35, 2.45)
        lel, rel = (.65, .20) if k else (.20, .65)
        la, ra, lk, rk = .35, -.35, .25, .15
        lsp = rsp = .08
    elif pose == "pound":                                # one arm, the other hangs
        lean, side, look, turn = .30 + .10 * k, .10, .35, .20
        rsh, rel, rsp = (1.55, .15, .05) if k else (2.30, 1.10, .22)
        lsh, lel, lsp = .20, .15, .20
        la, ra, lk, rk = -.20, .30, .10, .30
    elif pose == "claw":                                 # down the boards, from above to below
        lean, look = .48, -.35
        lsh, rsh = (1.15, 1.95) if k else (1.95, 1.15)
        lel, rel = .45, .45
        la, ra, lk, rk = .45, -.25, .55, .30
        lsp = rsp = .12
        hip[1] -= .06
    elif pose == "lean":                                 # its whole weight, the face to the wall
        lean, side, look, turn = .42, .04 - .08 * k, .22, .55 - .20 * k
        lsh, rsh, lel, rel = 2.15, .35, 1.55, .20
        la, ra, lk, rk = -.42, -.22, .05, .20
        lsp, rsp = .30, .16
        hip[1] -= .03
    elif pose == "sit":
        hip[1] = .46 * s
        la = ra = 1.45
        lk = rk = 1.45
        lsh = rsh = .65
        lel = rel = .9
    elif pose == "crouch":
        hip[1] = .34 * s
        la, ra, lk, rk = 1.75, 1.55, 2.3, 2.2
        lean, look = .55, .05
        lsh = rsh = .60
        lel = rel = 1.0
    elif pose == "work":
        lsh = rsh = .95
        lel = rel = .7
        lean = .18
    out = []
    fwd = lambda v, a: rot(v, -a, "x")                   # turn towards +z
    if pose not in LAID:                                 # (who bends far forward stands with the feet behind)
        hip[2] -= .36 * s * np.sin(max(lean - .25, 0))
    tilt = lambda v, a: rot(v, a if pose not in LAID else -a, "x")  # (what is up goes towards +z the other way round)
    down = np.array([0, -1., 0])
    sw = .17 * s * bulk + .02
    hw = .085 * s * bulk + .01
    spine = rot(tilt(np.array([0, 1., 0]), lean), side, "z")
    chest = hip + spine * .42 * s
    neck = hip + spine * .52 * s
    top = neck + rot(tilt(np.array([0, 1., 0]), lean + look), side * 2.2 + turn * .5, "z") * (head * 1.15)
    out.append((hip + spine * .05, chest, .135 * s * bulk, .155 * s * bulk, TOP, .9))
    out.append((hip - spine * .03, hip + spine * .06, .13 * s * bulk, .13 * s * bulk, BOTTOM, .3))
    out.append((neck - spine * .04, top, .055 * s, .055 * s, SKIN, .8))
    out.append((top + np.array([0, .0, .01]), top + np.array([0, .035, 0]), head * .93, head * .9, SKIN, .7))
    # hair: a cap that sits back, and for some it falls to the shoulders
    back = tilt(np.array([0, 0, -1.]), lean)
    out.append((top + back * .035 + np.array([0, .05, 0]), top + back * .03 + np.array([0, .065, 0]), head * .98, head * .96, HAIR, .3))
    if body == "woman":
        out.append((top + back * .07, top + back * .11 - np.array([0, .24, 0]), head * .8, head * .55, HAIR, .3))
    arms = len(out)                                      # (three to an arm, left then right)
    for sx, sh, el, sp in ((-1, lsh, lel, lsp), (1, rsh, rel, rsp)):
        a = chest + rot(np.array([sx * sw, .03, 0]), side, "z")
        d = rot(fwd(down, lean * .3 + sh), sx * sp, "z")
        b = a + d * up
        c = b + rot(fwd(down, lean * .3 + sh + el), sx * sp * .6, "z") * fore
        out.append((a, b, .052 * s * bulk + .008, .046 * s, TOP, .5))
        out.append((b, c, .042 * s, .036 * s, SKIN if not body == "man" or dead else TOP, 1.))
        out.append((c, c + (c - b) * .16, .044 * s, .040 * s, SKIN, 1.))
    for sx, ang, kn in ((-1, la, lk), (1, ra, rk)):
        a = hip + np.array([sx * hw, -.03, 0])
        b = a + fwd(down, ang) * thigh
        c = b + fwd(down, ang - kn) * shin
        out.append((a, b, .082 * s * bulk, .062 * s * bulk, BOTTOM, .5))
        out.append((b, c, .060 * s * bulk, .048 * s, BOTTOM, .6))
        out.append((c, c + fwd(np.array([0, 0, 1.]), (ang - kn) * .4) * .13 * s + np.array([0, .005, 0]), .052 * s, .045 * s, DARK, .2))
    # what they have in their hands, as dark as iron and old wood are
    rh, lh = out[arms + 5][0], out[arms + 2][0]
    if pose == "rifle":
        a = rh + np.array([-.02, .05, -.10])
        d = np.array([0, .02 + .22 * k, 1.]) / np.hypot(1, .02 + .22 * k)
        out.append((a - d * .12, a + d * .28, .034 * s, .026 * s, DARK, 0))
        out.append((a + d * .28, a + d * .62, .021 * s, .017 * s, DARK, 0))
    elif pose == "pistol":
        a = (rh + lh) / 2
        out.append((a + np.array([0, .03, .02]), a + np.array([0, .04 + .08 * k, .19]), .026 * s, .022 * s, DARK, 0))
    elif pose == "fend":
        a, d = (rh + lh) / 2 + np.array([0, 0, .05]), np.array([.96, .27, 0])
        out.append((a - d * .30 * s, a + d * .10 * s, .034 * s, .026 * s, DARK, 0))
        out.append((a + d * .10 * s, a + d * .44 * s, .021 * s, .017 * s, DARK, 0))
    elif pose == "low":
        a = rh + np.array([.02, .05, -.04])
        d = (lh - rh) / np.linalg.norm(lh - rh)
        out.append((a - d * .14, a + d * .26, .034 * s, .026 * s, DARK, 0))
        out.append((a + d * .26, a + d * .60, .021 * s, .017 * s, DARK, 0))
    elif pose == "lowp":
        a = (rh + lh) / 2
        out.append((a + np.array([0, .02, .02]), a + np.array([0, -.13, .10]), .026 * s, .022 * s, DARK, 0))
    elif pose == "load":
        a = (rh + lh) / 2
        out.append((a + np.array([.16, -.04, .02]), a + np.array([-.20, .05, .06]), .030 * s, .024 * s, DARK, 0))
    elif pose in ("guard", "swing"):
        n = k
        a = (rh + lh) / 2
        up_, on = {"guard": ((.95, .30),), "swing": ((.35, -.94), (.90, .44), (-.42, .90), (-.55, .83))}[pose][n if pose == "swing" else 0]
        d = np.array([-.10, up_, on])
        out.append((a, a + d / np.linalg.norm(d) * (.46, .44, .40, .40)[k] * s, .020 * s, .032 * s, DARK, .4))
    if pose == "fall":                                   # (on its way to the size of those who lie there)
        out = [(a * m, b * m, r * m, q * m, *rest) for m in ((.93, .84)[k],) for a, b, r, q, *rest in out]
    if pose in LAID:                                     # laid down: the same body, tipped over
        def tip(p):
            q = np.array([p[0], p[2], p[1] - .85 * s])   # y (up) becomes along the ground
            if pose in ("lie", "back", "writhe", "limp", "supine"):
                return np.array([q[0], .16 + .7 * q[1], q[2]])
            if pose == "curl":                           # on its side, drawn up
                return np.array([.35 * q[2] * q[2] - .75 * q[1], .17 + .8 * q[0], q[2] * .82])
            return np.array([q[0], .15 - .6 * q[1], q[2]])
        if pose == "back" or pose == "supine" and k == 0:  # one leg turned out
            bend = lambda p: tip(p) + np.array([.16 * np.sin(tip(p)[2] * 4), 0, 0])
        elif pose in ("lie", "curl", "writhe", "limp", "supine"):
            bend = tip
        elif pose == "crawl":                            # the chest off the ground, the legs behind it
            def bend(p):
                q = tip(p)
                return q + np.array([(.10 if k else -.02) * np.sign(p[0]) * (q[2] < -.2), .32 * max(0, q[2] - .1), 0])
        else:
            bend = lambda p: tip(p) + np.array([.22 * np.sin(tip(p)[2] * 3), 0, 0])
        out = [(bend(a), bend(b), r, q, part, bl) for a, b, r, q, part, bl in out]
        # an arm that lies otherwise than it hung is put in the other's place: two arms, whatever they do
        def arm(n, elbow, hand):
            a, _, r0, r1, pt, bl = out[arms + 3 * n]
            out[arms + 3 * n] = (a, elbow, r0, r1, pt, bl)
            _, _, r0, r1, pt, bl = out[arms + 3 * n + 1]
            out[arms + 3 * n + 1] = (elbow, hand, r0, r1, pt, bl)
            _, _, r0, r1, pt, bl = out[arms + 3 * n + 2]
            out[arms + 3 * n + 2] = (hand, hand + (hand - elbow) * .16, r0, r1, pt, bl)
        def reach(n, up_, fore_):                        # from the shoulder, as long as arms are
            a = out[arms + 3 * n][0]
            b = a + np.array(up_) / np.linalg.norm(up_) * up
            b[1] = max(b[1], .06)
            c = b + np.array(fore_) / np.linalg.norm(fore_) * fore
            c[1] = max(c[1], .05)
            arm(n, b, c)
        if pose == "crawl":                              # one pulls while the other reaches
            far, near = ((.50, -.30, .80), (.30, -.45, .84)), ((.80, -.50, -.10), (.10, -.55, .75))
            for n, sx in ((0, -1), (1, 1)):
                u_, f_ = far if (n == 0) == (k == 0) else near
                reach(n, (sx * u_[0], u_[1], u_[2]), (-sx * f_[0], f_[1], f_[2]))
        elif pose == "limp" or pose == "supine" and k:   # both thrown up beside the head
            reach(1, (.85, -.10, .45), (.10, -.05, .95))
            reach(0, (-.95, -.10, -.05), (-.55, -.05, .80))
        elif pose in ("back", "supine"):                 # one over the head, one beside it
            reach(1, (.90, -.10, .30), (.20, -.10, .95))
            reach(0, (-.80, -.10, -.55), (-.25, -.05, -.95))
        elif pose == "writhe":                           # up against it, and down again
            u_ = ((-.35, .85, .15), (-.75, .40, .30), (-.20, .90, -.10), (-.85, .15, -.20))[k]
            f_ = ((.45, .70, .10), (.30, .85, -.10), (.60, .50, .30), (.20, .60, .60))[k]
            reach(0, u_, f_)
            u_ = ((.80, .25, .20), (.30, .90, .05), (.80, .20, -.35), (.25, .90, .20))[k]
            f_ = ((-.20, .80, .30), (-.50, .60, .20), (-.10, .70, .50), (-.45, .75, -.10))[k]
            reach(1, u_, f_)
        elif pose == "corpse":                           # under it, and thrown out
            reach(0, (-.90, -.08, .40), (.10, -.05, .95))
            reach(1, (.60, -.08, -.75), (.35, -.05, -.90))
        # in the middle of its frame, arms and all
        ends = np.array([p + e * q for a, b, r0, r1, *_ in out for p, q in ((a, r0), (b, r1)) for e in (-1, 1)])
        mid = (ends.min(0) + ends.max(0)) / 2 * np.array([1, 0, 1])
        out = [(a - mid, b - mid, *rest) for a, b, *rest in out]
    return out


def draw(job):
    body, pose, k, d = job
    caps = skeleton(body, pose, k)
    ang = -d * np.pi / 4
    # the camera looks along -v; u to the right, w up on the screen
    u = np.array([1., 0, 0])
    w = np.array([0, np.cos(PITCH), -np.sin(PITCH)])
    v = np.array([0, np.sin(PITCH), np.cos(PITCH)])     # towards the camera
    feet = 14 if pose not in LAID else 24
    yy, xx = np.mgrid[0:H, 0:W]
    ox = (xx - W / 2 + .5) / PX
    oy = (H - feet - yy - .5) / PX
    o = ox[..., None] * u + oy[..., None] * w + 3 * v
    best = np.full((H, W), 1e9)
    part = np.full((H, W), -1)
    blood = np.zeros((H, W))
    nrm = np.zeros((H, W, 3))
    small = 1.
    if pose in LAID:                                     # as large as fits, the same at every step
        far = max(np.hypot(p[0], p[2]) + q for n in range(2) for a, b, r0, r1, *_ in skeleton(body, pose, n)
                  for p, q in ((a, r0), (b, r1)))
        small = min(.86, (W / 2 - 1) / PX / far)
    else:                                                # and who reaches far out steps back, the same at every step
        ends = [(p, q) for n in range(6 if k or (pose, 1) in POSES else 1) for a, b, r0, r1, *_ in skeleton(body, pose, n)[:-1 if pose in ARMED else None]
                for p, q in ((a, r0), (b, r1))]
        most = (W / 2 - 1.5) / PX
        by = min(0, most - max(p[2] + q for p, q in ends)) + max(0, max(q - p[2] for p, q in ends) - most)
        # (seen from behind, what is before them is higher in the picture)
        by = min(by, min((H - feet - 2) / PX - p[1] * w[1] + p[2] * w[2] - q for p, q in ends) / -w[2])
        if pose == "fall":                               # (the legs go out before them)
            by = min(by, min((feet - 1.5) / PX + p[1] * w[1] + p[2] * w[2] - q for p, q in ends) / -w[2])
        caps = [(a + np.array([0, 0, by]), b + np.array([0, 0, by]), *rest) for a, b, *rest in caps]
    for a, b, r0, r1, pt, bl in caps:
        a, b, r0, r1 = a * small, b * small, r0 * small, r1 * small
        a, b = rot(a, ang, "y"), rot(b, ang, "y")
        t = np.full((H, W), 1.2)
        for _ in range(26):                              # walk each ray up to the capsule
            p = o - v * t[..., None]
            ab = b - a
            h = np.clip(((p - a) @ ab) / max(1e-9, ab @ ab), 0, 1)
            q = p - a - h[..., None] * ab
            dist = np.linalg.norm(q, axis=-1) - (r0 + (r1 - r0) * h)
            t = t + np.clip(dist, -.05, 1)
        hit = (np.abs(dist) < .008) & (t < best)
        best = np.where(hit, t, best)
        part = np.where(hit, pt, part)
        blood = np.where(hit, bl, blood)
        nrm = np.where(hit[..., None], q / (np.linalg.norm(q, axis=-1, keepdims=True) + 1e-9), nrm)
    if pose in ARMED:
        part[[0, -1]] = part[:, [0, -1]] = -1
    solid = part >= 0
    assert not (solid[0].any() or solid[-1].any() or solid[:, 0].any() or solid[:, -1].any()), f"cut off: {body} {pose} {k} {d}"
    light = np.array([-.55, .74, .38])
    light /= np.linalg.norm(light)
    lum = .46 + .54 * np.clip(nrm @ light, -.35, 1)
    # a fold of shadow where something lies behind something nearer
    for dy, dx in ((1, 0), (0, 1), (0, -1)):
        near = np.roll(np.roll(best, dy, 0), dx, 1)
        lum = np.where(solid & (best - near > .07) & (near < 1e8), lum * .74, lum)
    lum = np.round(lum * 6) / 6
    r = np.random.default_rng(d * 7 + k + len(pose) * 31 + BODIES.index(body))
    # blood in spots that belong to the body, not to the noise of a frame
    seedp = np.random.default_rng(BODIES.index(body) + 5).random((8, 6))
    spots = seedp[(yy // 5) % 8, (xx // 4) % 6]
    bl = np.where(solid, np.clip((spots * blood - .28) * 2.6, 0, 1), 0)
    if pose in DEAD:                                     # days in the same clothes: torn, and filthy
        tears = np.random.default_rng(BODIES.index(body) + 11).random((9, 7))
        rent = tears[(yy // 3) % 9, (xx // 3) % 7]
        part = np.where((part == TOP) & (rent > .91), SKIN, part)
        part = np.where((part == BOTTOM) & (rent > .95), SKIN, part)
        lum = np.where((part == SKIN) & (rent > .91), lum * .85, lum)
        lum = np.where(((part == TOP) | (part == BOTTOM)) & (rent < .22), lum * .80, lum)
    dark = (part == DARK).astype(float)
    # an outline, a pixel wide, outside the body
    ring = np.zeros_like(solid)
    ring[1:] |= solid[:-1]
    ring[:-1] |= solid[1:]
    ring[:, 1:] |= solid[:, :-1]
    ring[:, :-1] |= solid[:, 1:]
    ring &= ~solid
    # eyes
    if pose not in LAID and d in (0, 1, 7):
        head = caps[3]
        c = rot(head[0], ang, "y")
        for sx in (-1, 1):
            e = rot(head[0] + np.array([sx * .045, .012, .11]), ang, "y")
            if (e - c) @ v > .03:
                px = int(round(e @ u * PX + W / 2 - .5))
                py = int(round(H - feet - .5 - (e @ w) * PX))
                if part[py, px] == SKIN:
                    dark[py, px] = 1
    shade = np.zeros((H, W, 4))
    shade[..., 0] = np.where(solid, lum, .10)
    shade[..., 1] = bl
    shade[..., 2] = np.where(ring, 1, dark)
    shade[..., 3] = solid | ring
    parts = np.zeros((H, W, 4))
    for ch, pt in enumerate((SKIN, HAIR, TOP)):
        parts[..., ch] = (part == pt) & (dark == 0)
    parts[..., 3] = 1 - ((part == BOTTOM) & (dark == 0))
    # let the colors run out under the outline, so that shrinking it takes no black from nowhere
    return shade, parts


def heads(parts):
    """Where the top of each picture's head is: a quarter of a pixel from the left, and pixels from above (255: none)."""
    rows = parts.shape[0] // H
    out = np.full((rows, 32, 3), 255, np.uint8)
    for r in range(rows):
        for c in range(32):
            y, x = np.nonzero(parts[r * H:(r + 1) * H, c * W:(c + 1) * W, 1] > .5)
            if len(y):
                near = y < y.min() + 6
                out[r, c, :2] = round((x[near] + .5).mean() * 4), y.min()
    return out


if __name__ == "__main__":
    jobs = [(b, p, k, d) for b in BODIES for p, k in POSES for d in range(8)]
    with Pool() as pool:
        got = pool.map(draw, jobs, chunksize=8)
    # 16 across: two poses to a row
    rows = -(-len(BODIES) * len(POSES) // 4)
    for which, name in ((0, "shade"), (1, "parts")):
        sheet = np.zeros((rows * H, 32 * W, 4))
        if which:
            sheet[..., 3] = 1
        for n, g in enumerate(got):
            f, d = n // 8, n % 8
            y, x = f // 4 * H, (f % 4 * 8 + d) * W
            sheet[y:y + H, x:x + W] = g[which]
        Image.fromarray((sheet * 255 + .5).astype(np.uint8), "RGBA").save(os.path.join(HERE, "..", f"figures_{name}.png"))
    Image.fromarray(heads(sheet)).save(os.path.join(HERE, "..", "figures_heads.png"))
    print(len(POSES), "poses", sheet.shape)
