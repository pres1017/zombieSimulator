"""Directed trust between people, stored compactly.

Social.trust held one dict entry per directed pair ever adjusted, keyed
i * N + j: about 100 bytes a pair once the key and value objects are counted
(1.64 million pairs, roughly 174 MB, in seed 1 by day 20). Most of them come
from the enclave gate, which writes the newcomer's trust in every member.

Here each holder i has one row: the people j it holds a value for, sorted, in
a 32-bit array, and the values beside them in a 64-bit float array. About 12
bytes a pair, plus one small row object per holder. The values are the same
Python floats bit for bit (a float64 holds a float exactly), a pair that was
never written still reads as missing (the caller falls back to base trust),
and nothing is ever dropped: not a value equal to today's default, not a
dead holder's row. Pair keys are a pair of ints, so nothing can overflow.

    t = TrustStore()
    t.put(i, j, 3.3)
    t.get(i, j)          # 3.3, or None if (i, j) was never written
    (i, j) in t; len(t)
    t.items()            # (i, j, value), sorted: the logical state, whatever the representation

A checkpoint stores it as four flat arrays (holders, row lengths, the js, the
values), and a checkpoint from before this class (a plain dict keyed
i * N + j) is converted on load (Social.__setstate__, from_dict).
"""
from __future__ import annotations

from array import array
from bisect import bisect_left

import numpy as np


class TrustStore:
    __slots__ = ("rows", "n")

    def __init__(self):
        self.rows: dict[int, tuple[array, array]] = {}     # holder -> (js sorted, int32; values, float64)
        self.n = 0

    # -- reading and writing
    def get(self, i, j):
        r = self.rows.get(i)
        if r is None:
            return None
        js = r[0]
        k = bisect_left(js, j)
        if k < len(js) and js[k] == j:
            return r[1][k]
        return None

    def put(self, i, j, v: float) -> None:
        r = self.rows.get(i)
        if r is None:
            r = self.rows[int(i)] = (array("i"), array("d"))
        js, vs = r
        k = bisect_left(js, j)
        if k < len(js) and js[k] == j:
            vs[k] = v
        else:
            js.insert(k, int(j))
            vs.insert(k, v)
            self.n += 1

    def __contains__(self, ij) -> bool:
        return self.get(ij[0], ij[1]) is not None

    def __len__(self) -> int:
        return self.n

    def row(self, i) -> dict:
        r = self.rows.get(i)
        return {} if r is None else dict(zip(r[0], r[1]))

    def items(self):
        """(i, j, value) for every stored pair, by holder then by j."""
        for i in sorted(self.rows):
            js, vs = self.rows[i]
            for j, v in zip(js, vs):
                yield i, j, v

    def nbytes(self) -> int:
        """Memory held, in bytes: the arrays, the row tuples and the holder table (not shared ints)."""
        import sys
        b = sys.getsizeof(self.rows)
        for i, (js, vs) in self.rows.items():
            b += sys.getsizeof(js) + sys.getsizeof(vs) + sys.getsizeof((js, vs)) + sys.getsizeof(i)
        return b

    # -- conversion and checkpoints
    @classmethod
    def from_dict(cls, d: dict, N: int) -> "TrustStore":
        """From the old form, {i * N + j: value}. Exact: every pair, every value."""
        t = cls()
        if not d:
            return t
        keys = np.fromiter(d.keys(), np.int64, len(d))
        vals = np.fromiter(d.values(), np.float64, len(d))
        if keys.min() < 0 or keys.max() >= np.int64(N) * N:
            raise ValueError("trust key outside [0, N*N): this checkpoint's trust cannot be read")
        t._fill(keys // N, keys % N, vals)
        return t

    def _fill(self, i, j, v) -> None:
        if len(i) > 1:
            # sorted by holder, then by the other (a checkpoint holds them so: then no sort is needed)
            step_i, step_j = np.diff(i), np.diff(j)
            if not np.all((step_i > 0) | ((step_i == 0) & (step_j > 0))):
                order = np.lexsort((j, i))
                i, j, v = i[order], j[order], v[order]
                if np.any((i[1:] == i[:-1]) & (j[1:] == j[:-1])):
                    raise ValueError("a pair appears twice")
        holders, start, count = np.unique(i, return_index=True, return_counts=True)
        jb = j.astype(np.int32).tobytes()
        vb = v.astype(np.float64).tobytes()
        rows = {}
        for h, s, c in zip(holders.tolist(), start.tolist(), count.tolist()):
            js, vs = array("i"), array("d")
            js.frombytes(jb[4 * s:4 * (s + c)])
            vs.frombytes(vb[8 * s:8 * (s + c)])
            rows[h] = (js, vs)
        self.rows = rows
        self.n = int(len(i))

    def __getstate__(self):
        hs = sorted(self.rows)
        counts = np.fromiter((len(self.rows[h][0]) for h in hs), np.int32, len(hs))
        js = np.frombuffer(b"".join(self.rows[h][0].tobytes() for h in hs), np.int32)
        vs = np.frombuffer(b"".join(self.rows[h][1].tobytes() for h in hs), np.float64)
        return {"v": 1, "holders": np.asarray(hs, np.int32), "counts": counts, "js": js.copy(), "vals": vs.copy()}

    def __replay__(self):
        """The logical state for replay checks (replay.py): every pair and value, sorted by pair."""
        return self.__getstate__()

    def __setstate__(self, st) -> None:
        self.rows, self.n = {}, 0
        if isinstance(st, tuple):            # a slots-only pickle: (None, {slot: value})
            st = st[1]
        hs, counts = st["holders"], st["counts"]
        i = np.repeat(hs.astype(np.int64), counts)
        if len(i):
            self._fill(i, st["js"].astype(np.int64), st["vals"])


def trust_arrays(t, N: int):
    """(i, j, value) as numpy arrays, sorted by pair, from either form: a TrustStore or the old dict
    keyed i * N + j. For comparing logical state across representations and checkpoints."""
    if isinstance(t, dict):
        keys = np.fromiter(t.keys(), np.int64, len(t))
        vals = np.fromiter(t.values(), np.float64, len(t))
        i, j = keys // N, keys % N
        o = np.lexsort((j, i))
        return i[o], j[o], vals[o]
    st = t.__getstate__()
    return np.repeat(st["holders"].astype(np.int64), st["counts"]), st["js"].astype(np.int64), st["vals"].astype(np.float64)


def has_pair(t, i, j, N: int) -> bool:
    return (i * N + j) in t if isinstance(t, dict) else (i, j) in t

