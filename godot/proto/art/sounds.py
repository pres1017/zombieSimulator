"""All that is heard in Phase 5A, made from numbers: python3 sounds.py (writes ../sounds/*.wav).

No recording is in it. The layers (wind, insects, birds, steps, blows) hold up on their own; voices are the weak point of
what can be made this way, and are the first that recorded sounds should replace (docs/phase-5a.md). Same numbers,
same files.
"""
import os
import wave
import numpy as np
from scipy import signal

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "sounds")
SR = 22050
R = np.random.default_rng(1999)


def t(s):
    return np.arange(int(s * SR)) / SR


def noise(s):
    return R.normal(0, 1, int(s * SR))


def band(x, lo, hi, n=2):
    lo, hi = max(lo, 10), min(hi, SR / 2 * .98)
    return signal.sosfilt(signal.butter(n, [lo, hi], "band", fs=SR, output="sos"), x)


def low(x, f, n=2):
    return signal.sosfilt(signal.butter(n, f, "low", fs=SR, output="sos"), x)


def slow(s, every, lo=0., hi=1.):
    """Something that wanders between two values, and comes back to where it began."""
    n = max(3, int(s / every))
    p = R.random(n)
    return lo + (hi - lo) * np.interp(np.linspace(0, n, int(s * SR), endpoint=False), np.arange(n + 1), np.append(p, p[0]))


def round_(x, s=1.0):
    """The end runs over into the beginning."""
    k = int(s * SR)
    w = np.sin(np.linspace(0, np.pi / 2, k))
    out = x[:-k].copy()
    out[:k] = x[:k] * w + x[-k:] * w[::-1]
    return out


def ring(s, f, decay):
    a = t(s)
    return np.sin(2 * np.pi * f * a) * np.exp(-a / decay)


def fade(x, a=.004, b=.03):
    a, b = int(a * SR), int(b * SR)
    x = x.copy()
    x[:a] *= np.linspace(0, 1, a)
    x[-b:] *= np.linspace(1, 0, b)
    return x


def room(x, s=.5, much=.25, dull=2500):
    """Walls, or the street, giving it back."""
    a = t(s)
    ir = low(R.normal(0, 1, len(a)), dull) * np.exp(-a / (s / 5))
    ir /= np.sqrt((ir ** 2).sum())
    wet = signal.fftconvolve(x, ir)
    out = wet * much
    out[:len(x)] += x
    return out


def save(name, x, peak=.8, rough=True):
    x = x - x.mean()
    x = x / np.abs(x).max() * peak
    if rough: # (a little of the grain of an old sample)
        x = np.round(x * 900) / 900
    with wave.open(os.path.join(OUT, name + ".wav"), "wb") as f:
        f.setnchannels(1)
        f.setsampwidth(2)
        f.setframerate(SR)
        f.writeframes((np.clip(x, -1, 1) * 32767).astype(np.int16).tobytes())


# --- what is always there -------------------------------------------------------
def wind(s=13):
    n = noise(s)
    gust = slow(s, 1.7, .25, 1) ** 1.5
    x = band(n, 90, 420) * gust + band(n, 500, 900, 3) * gust ** 3 * .5
    whistle = signal.sosfilt(signal.butter(2, [560, 640], "band", fs=SR, output="sos"), noise(s)) * slow(s, 2.5) ** 4
    return round_(x + whistle * .8)


def crickets(s=11):
    a = t(s)
    x = np.zeros(len(a))
    for f, rate, much in ((4350, 2.6, .8), (4720, 3.1, .5), (3900, 2.1, .6), (5150, 3.7, .25)):
        phase = R.random()
        chirp = ((a * rate + phase) % 1 < .42) * np.abs(np.sin(np.pi * a * rate * 11))
        x += np.sin(2 * np.pi * f * a + .4 * np.sin(2 * np.pi * 31 * a)) * low(chirp, 120) * much * slow(s, 3, .3, 1)
    x += band(noise(s), 5200, 7800) * .10 * (1 + .5 * np.sin(2 * np.pi * 17 * a)) # (katydids, far off)
    return round_(x)


def birds(s=17):
    x = band(noise(s), 200, 700) * .010
    for _ in range(15):
        at, kind = R.random() * (s - 2.2), R.integers(3)
        far = R.uniform(.15, 1) ** 1.5
        for k in range(R.integers(2, 6)):
            n = t(R.uniform(.06, .16))
            f0, f1 = R.uniform(2300, 4400), R.uniform(2100, 4600)
            f = np.linspace(f0, f1, len(n)) + (180 * np.sin(2 * np.pi * 42 * n) if kind == 1 else 0)
            note = np.sin(2 * np.pi * np.cumsum(f) / SR) * np.hanning(len(n))
            i = int((at + k * R.uniform(.16, .24)) * SR)
            x[i:i + len(note)] += note * far * .5
    return round_(room(x, .7, .3)[:len(x)])


def hum(s=9):
    """A county with its power on: transformers, a road somewhere."""
    a = t(s)
    x = sum(np.sin(2 * np.pi * 60 * k * a) * m for k, m in ((1, .3), (2, 1), (4, .35), (6, .12)))
    x = x * .10 + low(noise(s), 160, 3) * slow(s, 2.2, .5, 1) * .9 + band(noise(s), 200, 500) * slow(s, 3) ** 3 * .16
    return round_(x)


def tubes(s=6):
    a = t(s)
    x = sum(np.sin(2 * np.pi * 120 * k * a + k) * m for k, m in ((1, .5), (2, 1), (3, .7), (5, .5), (8, .25), (13, .1)))
    return round_(x * (1 + .1 * slow(s, .3)) + band(noise(s), 3000, 6000) * .08)


def nothing(s=15):
    """Where nobody is left: the air itself, and something very low."""
    a = t(s)
    x = band(noise(s), 40, 110, 3) * slow(s, 3, .4, 1) + np.sin(2 * np.pi * 41 * a + 1.5 * np.sin(2 * np.pi * .13 * a)) * .5 * slow(s, 4)
    x += band(noise(s), 900, 1300, 4) * slow(s, 2) ** 5 * .5
    return round_(x)


def drips(s=9):
    x = band(noise(s), 1500, 6000) * .012
    for _ in range(34):
        f = R.uniform(700, 2300)
        n = t(.08)
        d = np.sin(2 * np.pi * (f + 2600 * n) * n) * np.exp(-n / .014) * R.uniform(.15, 1) ** 2
        i = int(R.random() * (s - 1.2) * SR)
        x[i:i + len(d)] += d
    return round_(room(x, .4, .5)[:len(x)])


def engine(s=4):
    a = t(s)
    f = 34 * (1 + .015 * np.sin(2 * np.pi * .5 * a))
    x = sum(np.sin(2 * np.pi * np.cumsum(f * k) / SR + k * k) / k ** .8 for k in range(1, 14))
    return round_(low(x * (1 + .25 * noise(s) * .3), 500) + band(noise(s), 250, 1400) * .8)


# --- what happens ----------------------------------------------------------------
def shot(long=False):
    s = 1.5 if long else 1.1
    a = t(s)
    x = noise(s) * np.exp(-a / .012) * 1.5 + low(noise(s), 900) * np.exp(-a / .06) * 1.6
    x += np.sin(2 * np.pi * (70 + 90 * np.exp(-a / .02)) * a) * np.exp(-a / .09) * (2.2 if long else 1.3)
    x = np.tanh(x * 1.6)
    echo = np.zeros(len(x) + SR)
    echo[:len(x)] += x
    for at, much in ((.16, .20), (.31, .15), (.55, .10), (.83, .05)): # (from the houses, the trees)
        i = int((at + R.uniform(-.02, .02)) * SR)
        echo[i:i + len(x)] += low(x, 1100) * much
    return fade(room(echo, 1.6, .5, 1300), .0005, .3)


def step(k):
    a = t(.16)
    heel = low(noise(.16), 420 + 60 * k) * np.exp(-a / .014)
    grit = band(noise(.16), 1800, 5200) * np.exp(-np.abs(a - .035) / .016) * .22
    return fade(heel + grit + ring(.16, 88 + 7 * k, .02) * .5, .001)


def drag():
    a = t(.5)
    x = band(noise(.5), 500, 2600) * np.hanning(len(a)) ** .7 * (.5 + .5 * low(np.abs(noise(.5)), 40))
    return fade(x + low(noise(.5), 300) * np.exp(-a / .03))


def blow(wet=True):
    a = t(.3)
    x = low(noise(.3), 260) * np.exp(-a / .03) * 2 + ring(.3, 74, .045) * 1.4
    if wet:
        x += band(noise(.3), 700, 2600) * np.exp(-np.abs(a - .03) / .03) * .5
    return fade(room(np.tanh(x * 1.6), .3, .2), .001)


def wood():
    """A door that gives way."""
    s = 1.3
    x = np.zeros(int(s * SR))
    for at, m in ((0, .7), (.27, .9), (.52, 1.3)):
        i = int(at * SR)
        a = t(.7)
        x[i:i + len(a)] += (low(noise(.7), 380) * np.exp(-a / .05) * 2 + ring(.7, 63, .09) + ring(.7, 171, .04)) * m
    i = int(.52 * SR)
    for _ in range(26):
        n = t(.05)
        j = i + int(abs(R.normal(0, .16)) * SR)
        if j + len(n) < len(x):
            x[j:j + len(n)] += band(noise(.05), 900, 4200) * np.exp(-n / .006) * R.uniform(.3, 1.3)
    return fade(room(np.tanh(x), .8, .4), .001, .2)


def wreck():
    s = 1.6
    a = t(s)
    x = noise(s) * np.exp(-a / .09) * 1.3 + low(noise(s), 200) * np.exp(-a / .2) * 3
    for f in (310, 523, 787, 1130, 1710, 2430):
        x += ring(s, f * R.uniform(.97, 1.03), R.uniform(.05, .28)) * .4
    for _ in range(40):
        j = int((.05 + abs(R.normal(0, .35))) * SR)
        n = t(.05)
        if j + len(n) < len(x):
            x[j:j + len(n)] += np.sin(2 * np.pi * R.uniform(3000, 7000) * n) * np.exp(-n / .012) * R.uniform(.1, .5)
    return fade(room(np.tanh(x), 1.2, .4), .001, .3)


def voice(s, pitch, vowels, breath, rough):
    """A throat: a buzz, or what is left of one, through the shapes of a mouth."""
    n = int(s * SR)
    f = np.interp(np.linspace(0, 1, n), np.linspace(0, 1, len(pitch)), pitch)
    f = f * (1 + rough * low(R.normal(0, 1, n), 24) * 6)
    phase = np.cumsum(f) / SR
    buzz = 2 * (phase % 1) - 1
    under = np.where((phase / 2) % 1 < .5, 1, .45) # (every other beat of it weaker: a croak)
    src = low(buzz * under, 3000) + breath * R.normal(0, 1, n)
    out = np.zeros(n)
    k = len(vowels) - 1
    w = np.linspace(0, k, n)
    for i, v in enumerate(vowels):
        near = np.clip(1 - np.abs(w - i), 0, 1)
        for form, much in zip(v, (1, .6, .28)):
            out += band(src, form * .88, form * 1.12, 1) * much * near
    return out


OH, AH, UH, EH = (420, 800, 2300), (680, 1120, 2450), (480, 1050, 2200), (560, 1650, 2450)


def moan(k):
    r = np.random.default_rng(70 + k)
    s = r.uniform(1.3, 2.5)
    p = r.uniform(66, 104)
    x = voice(s, [p * .8, p * r.uniform(.95, 1.2), p, p * .72], [UH, (OH, AH, UH, OH)[k % 4], (OH, UH)[k % 2]], .35, .05)
    a = np.linspace(0, 1, len(x))
    return fade(room(np.tanh(x * 2 / np.abs(x).max()) * np.sin(np.pi * a ** .7) ** .8, .7, .3), .08, .3)


def snarl(k):
    s = .75
    x = voice(s, [120 + 20 * k, 190, 150, 96], [EH, AH, EH], .9, .16)
    a = np.linspace(0, 1, len(x))
    return fade(room(np.tanh(x * 5 / np.abs(x).max()) * (1 - a) ** .6, .5, .25), .01, .1)


def cry(k):
    s = (.8, .55)[k]
    x = voice(s, [(330, 280)[k], (560, 430)[k], (500, 390)[k], (300, 260)[k]], [AH, AH, EH], .22, .02)
    a = np.linspace(0, 1, len(x))
    return fade(room(np.tanh(x * 2.4 / np.abs(x).max()) * np.sin(np.pi * a ** .5) ** .6, 1.1, .45), .02, .15)


def key():
    a = t(.05)
    return fade(band(noise(.05), 1200, 5000) * np.exp(-a / .004) + ring(.05, 210, .008) * .8, .0005, .01)


def alert():
    """Two tones of an office's radio, and its noise. (Not those of the real warning system, which must not be played.)"""
    a = t(.62)
    x = np.where(a < .2, np.sin(2 * np.pi * 523 * a), np.where((a > .26) & (a < .5), np.sin(2 * np.pi * 415 * a), 0))
    return fade(low(np.tanh(x * 2) * .6 + band(noise(.62), 900, 3000) * .10, 2600), .004, .1)


# --- music -------------------------------------------------------------------------
def tone(f, s, decay, soft=.02):
    """A piano that nobody has tuned for years, on a worn tape."""
    a = t(s)
    wow = 1 + .0016 * np.sin(2 * np.pi * .7 * a + R.random() * 6)
    x = 0
    for k, m in ((1, 1), (2, .5), (3, .26), (4, .13), (5, .08), (7, .03)):
        for d in (-.0014, .0011):
            x = x + np.sin(2 * np.pi * np.cumsum(f * k * (1 + d) * (1 + .0004 * k * k) * wow) / SR) * m * np.exp(-a * k ** .7 / decay)
    return x * np.minimum(a / soft, 1)


def line(s, notes, pad, dull):
    x = np.zeros(int((s + 6) * SR))
    for at, f, much in notes:
        n = tone(f, 6, 1.7) * much
        i = int(at * SR)
        x[i:i + len(n)] += n[:len(x) - i]
    for at, for_, f, much in pad:
        a = t(for_)
        swell = np.sin(np.pi * np.linspace(0, 1, len(a))) ** 1.3
        n = sum(np.sin(2 * np.pi * f * (1 + d) * a + 2 * np.sin(2 * np.pi * .1 * a)) + .35 * np.sin(4 * np.pi * f * (1 - d) * a) for d in (-.003, 0, .0035))
        i = int(at * SR)
        x[i:i + len(n)] += (n * swell * much)[:len(x) - i]
    x = low(room(x, 3.5, .55, 1500)[:len(x)], dull)
    return fade(x + band(noise(s + 6), 700, 3500) * .004 * np.abs(x).max(), .05, 3)


D, F, GS, A, AS, C, E_, G = 146.83, 174.61, 207.65, 220., 233.08, 261.63, 164.81, 196.


def unease():
    return line(34, [(0, D * 2, .8), (3.1, F * 2, .6), (6.0, E_ * 2, .7), (11.5, D * 2, .7), (14.2, GS, .6), (19.4, A, .7), (21.0, AS, .45), (26.5, D, .9)],
                [(2, 14, D / 2, .16), (12, 15, GS / 2, .11), (22, 12, D / 2, .16)], 1900)


def after():
    """For what is left: the same, but it finds its way home."""
    return line(36, [(0, A, .7), (2.6, C, .55), (5.2, F * 2, .6), (9.8, E_ * 2, .6), (12.4, C, .5), (17.5, D * 2, .65), (20.2, A, .55), (24.8, F, .6), (28.6, D, .8)],
                [(1, 15, F / 2, .13), (15, 14, A / 2, .10), (24, 12, D / 2, .15)], 2300)


os.makedirs(OUT, exist_ok=True)
for f, peak in ((wind, .6), (crickets, .5), (birds, .6), (hum, .5), (tubes, .4), (nothing, .6), (drips, .5), (engine, .6), (drag, .6), (wood, .9), (wreck, .9), (key, .5), (alert, .5), (unease, .7), (after, .7)):
    save(f.__name__, f(), peak)
for k in range(5):
    save(f"moan{k}", moan(k), .7)
for k in range(3):
    save(f"step{k}", step(k), .6)
for k in range(2):
    save(f"snarl{k}", snarl(k), .8)
    save(f"cry{k}", cry(k), .8)
    save(f"blow{k}", blow(k == 0), .8)
    save(f"shot{k}", shot(k == 1), .95)
# (Phase 5B; its own numbers, so that the files before it stay as they are)
R = np.random.default_rng(2005)


def rain(s=11):
    """Rain on roofs, leaves and the road: a wide hiss, and drops of all sizes in it."""
    x = band(noise(s), 500, 9000) * .5 * slow(s, 2.5, .8, 1) + band(noise(s), 120, 600) * .5
    hits = np.zeros(int(s * SR))
    k = R.integers(0, len(hits), 5200)
    hits[k] += R.random(len(k)) ** 5 * 26
    return round_(x + band(hits, 700, 5200))


save("rain", rain(), .6)
