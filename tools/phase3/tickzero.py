"""Tick-zero state snapshots (schema "tickzero"): the type grammar, the columnar codec, the walk.

A snapshot is the whole simulation as `Sim.__init__` leaves it (after `_seed_outbreak` and
`_recount_occupancy`, before the first `step`), written as a .zsfx file: every stored field is a
handful of flat little-endian arrays, laid out by the field's declared type. The inventory
(tools/phase3/state_inventory.tsv) declares each field once: its type, how it is kept (stored,
rebuilt, transient, alias, object) and why. The format is described in docs/phase3-fixture-format.md
("tickzero"); Rust reads and writes the same files (rust/sim-core/src/state/).

This module never imports the engine at import time: `use_engine(path)` puts the checkout to test
first on sys.path, so the tooling and the engine under test can be different commits.

Types (the inventory's `type` column):
    bool int float str                      Python scalars (int as i64, float as f64 bits)
    np.b1 np.i1 ... np.u8 np.f4 np.f8       numpy scalars, kept as their own type
    nd<DT,RANK>                             numpy array (DT one of DTYPES' keys), any shape of that rank
    arr<i> arr<d>                           array.array of C int / double
    opt<T>                                  None or T
    list<T> deque<T>                        variable length, order kept
    tuple<T1,...,Tk>                        fixed length
    vtuple<T>                               variable-length tuple of one type
    set<T> frozenset<T>                     stored sorted (a set's order is not state: code that walks
                                            one sorts it, docs/engine-phase1.md); read back as a set
    dict<K,V> odict<K,V>                    insertion order kept
    struct<a:T,b?:U,...>                    a dict with exactly these string keys, in this order; a key
                                            marked ? may be absent (the others keep their order)
    inst<mod.Class;a:T,b?:U,...>            an engine object kept inside a container (its attributes)
    union<A,B,...>                          a value of one of these types (the first that fits)
    rng                                     numpy Generator over PCG64: its full position
    cfg                                     the config tree (Cfg), as canonical JSON text
    ?                                       not yet known (an empty container); never valid in the inventory
"""
from __future__ import annotations

import array as pyarray
import hashlib
import json
import math
import subprocess
import sys
from collections import OrderedDict, deque
from pathlib import Path

import numpy as np

SCHEMA = "tickzero"
SCHEMA_VERSION = 1
ROOT = Path(__file__).resolve().parents[2]
INVENTORY = Path(__file__).resolve().with_name("state_inventory.tsv")

DTYPES = {"b1": np.bool_, "i1": np.int8, "i2": np.int16, "i4": np.int32, "i8": np.int64,
          "u1": np.uint8, "u2": np.uint16, "u4": np.uint32, "u8": np.uint64, "f4": np.float32, "f8": np.float64}
DT_OF = {np.dtype(v): k for k, v in DTYPES.items()}
ARR_CODES = {"i": "i4", "d": "f8"}            # array.array typecode -> column dtype
KINDS = ("stored", "rebuilt", "transient", "alias", "object", "unsupported")


class SchemaError(ValueError):
    pass


# ============================================================================ type grammar

class T:
    """A parsed type: name plus arguments (child types, or field names for struct, dtype/rank for nd)."""
    __slots__ = ("name", "args", "keys", "cls")

    def __init__(self, name, args=(), keys=(), cls=""):
        self.name, self.args, self.keys, self.cls = name, tuple(args), tuple(keys), cls

    def __eq__(self, o):
        return isinstance(o, T) and (self.name, self.args, self.keys, self.cls) == (o.name, o.args, o.keys, o.cls)

    def __hash__(self):
        return hash((self.name, self.args, self.keys, self.cls))

    def __str__(self):
        if self.name == "nd":
            return f"nd<{self.args[0]},{self.args[1]}>"
        if self.name == "arr":
            return f"arr<{self.args[0]}>"
        if self.name == "struct":
            return "struct<" + ",".join(f"{k}:{a}" for k, a in zip(self.keys, self.args)) + ">"
        if self.name == "inst":
            return f"inst<{self.cls};" + ",".join(f"{k}:{a}" for k, a in zip(self.keys, self.args)) + ">"
        if self.args:
            return f"{self.name}<" + ",".join(str(a) for a in self.args) + ">"
        return self.name

    __repr__ = __str__

    @property
    def known(self) -> bool:
        if self.name == "?":
            return False
        if self.name in ("nd", "arr"):
            return True
        return all(a.known for a in self.args)


SCALARS = {"bool", "int", "float", "str", "rng", "cfg", "?"} | {f"np.{k}" for k in DTYPES}
UNARY = {"opt", "list", "deque", "vtuple", "set", "frozenset"}
BINARY = {"dict", "odict"}


def parse(s: str) -> T:
    s = s.replace(" ", "")
    t, i = _parse(s, 0)
    if i != len(s):
        raise SchemaError(f"type {s!r}: trailing text at {i}")
    return t


def _parse(s, i):
    j = i
    while j < len(s) and (s[j].isalnum() or s[j] in "._?"):
        j += 1
    name = s[i:j]
    if not name:
        raise SchemaError(f"type {s!r}: name expected at {i}")
    if j < len(s) and s[j] == "<":
        j += 1
        if name == "nd":
            k = s.index(">", j)
            dt, rank = s[j:k].split(",")
            if dt not in DTYPES or not rank.isdigit():
                raise SchemaError(f"type {s!r}: bad nd<{dt},{rank}>")
            return T("nd", (dt, int(rank))), k + 1
        if name == "arr":
            k = s.index(">", j)
            if s[j:k] not in ARR_CODES:
                raise SchemaError(f"type {s!r}: arr<{s[j:k]}> (arr<i> or arr<d>)")
            return T("arr", (s[j:k],)), k + 1
        args, keys, cls = [], [], ""
        if name == "inst":
            k = s.index(";", j)
            cls, j = s[j:k], k + 1
        while True:
            if name in ("struct", "inst"):
                k = s.index(":", j)
                keys.append(s[j:k])
                j = k + 1
            a, j = _parse(s, j)
            args.append(a)
            if s[j] == ",":
                j += 1
                continue
            if s[j] == ">":
                j += 1
                break
            raise SchemaError(f"type {s!r}: ',' or '>' expected at {j}")
        want = 1 if name in UNARY else 2 if name in BINARY else None
        if name not in UNARY | BINARY | {"tuple", "struct", "inst", "union"}:
            raise SchemaError(f"type {s!r}: unknown container {name!r}")
        if want is not None and len(args) != want:
            raise SchemaError(f"type {s!r}: {name} takes {want} argument(s)")
        return T(name, args, keys, cls), j
    if name not in SCALARS:
        raise SchemaError(f"type {s!r}: unknown type {name!r}")
    return T(name), j


UNKNOWN = T("?")


# ============================================================================ inference

def infer(v) -> T:
    """A type that fits v. Empty containers and None leave '?' inside, for the inventory to fill."""
    if v is None:
        return T("opt", (UNKNOWN,))
    if isinstance(v, (bool, np.bool_)):
        return T("bool") if isinstance(v, bool) else T("np.b1")
    if isinstance(v, int):
        return T("int")
    if isinstance(v, float):
        return T("float")
    if isinstance(v, str):
        return T("str")
    if isinstance(v, np.generic):
        dt = DT_OF.get(v.dtype)
        if dt is None:
            raise SchemaError(f"numpy scalar of dtype {v.dtype}")
        return T(f"np.{dt}")
    if isinstance(v, np.ndarray):
        dt = DT_OF.get(v.dtype.newbyteorder("=")) if v.dtype.byteorder not in ("=", "|") else DT_OF.get(v.dtype)
        if dt is None:
            raise SchemaError(f"array of dtype {v.dtype}")
        return T("nd", (dt, v.ndim))
    if isinstance(v, pyarray.array):
        if v.typecode not in ARR_CODES:
            raise SchemaError(f"array.array typecode {v.typecode!r}")
        return T("arr", (v.typecode,))
    if isinstance(v, np.random.Generator):
        return T("rng")
    if type(v).__name__ == "Cfg":
        return T("cfg")
    if isinstance(v, (set, frozenset)):
        return T("frozenset" if isinstance(v, frozenset) else "set", (_unify_all(infer(x) for x in v),))
    if isinstance(v, deque):
        return T("deque", (_unify_all(infer(x) for x in v),))
    if isinstance(v, list):
        return T("list", (_unify_all(infer(x) for x in v),))
    if isinstance(v, tuple):
        return T("tuple", [infer(x) for x in v])
    if isinstance(v, OrderedDict):
        return T("odict", (_unify_all(infer(k) for k in v), _unify_all(infer(x) for x in v.values())))
    if isinstance(v, dict):
        kt = _unify_all(infer(k) for k in v)
        vts = [infer(x) for x in v.values()]
        if kt == T("str") and len({str(x) for x in vts}) > 1:
            return T("struct", vts, list(v))     # differently typed values under fixed names: a record
        return T("dict", (kt, _unify_all(vts)))
    if type(v).__module__.startswith("zombiesim.") and (hasattr(v, "__dict__") or hasattr(type(v), "__slots__")):
        at = [(k, x) for k, x in _attrs(v)]
        return T("inst", [infer(x) for _, x in at], [k for k, _ in at], f"{type(v).__module__}.{type(v).__qualname__}")
    raise SchemaError(f"no type for {type(v).__module__}.{type(v).__qualname__}")


def _attrs(obj):
    d = list(getattr(obj, "__dict__", {}).items())
    for s in getattr(type(obj), "__slots__", ()):
        if hasattr(obj, s):
            d.append((s, getattr(obj, s)))
    return d


def _unify_all(ts) -> T:
    out = UNKNOWN
    for t in ts:
        out = unify(out, t)
    return out


def unify(a: T, b: T) -> T:
    if a == b:
        return a
    if a.name == "?":
        return b
    if b.name == "?":
        return a
    if a.name == "opt" or b.name == "opt":
        ia = a.args[0] if a.name == "opt" else a
        ib = b.args[0] if b.name == "opt" else b
        return T("opt", (unify(ia, ib),))
    if a.name == b.name == "tuple" and len(a.args) != len(b.args):
        return T("vtuple", (_unify_all(a.args + b.args),))
    if {a.name, b.name} == {"tuple", "vtuple"}:
        return T("vtuple", (_unify_all(a.args + b.args),))
    if a.name == "union" or b.name == "union":
        return _union(a, b)
    if a.name == b.name and a.keys == b.keys and a.cls == b.cls and len(a.args) == len(b.args) \
            and a.name not in ("nd", "arr"):
        return T(a.name, [unify(x, y) for x, y in zip(a.args, b.args)], a.keys, a.cls)
    if a.name == b.name and a.name in ("struct", "inst") and a.cls == b.cls:
        return _merge_records(a, b)
    if a.name in ("struct", "inst") and a.name == b.name:
        raise SchemaError(f"cannot unify {a} with {b}")
    return _union(a, b)                        # values of two shapes in one place: keep both, tagged


def _union(a: T, b: T) -> T:
    """Variants of both, each kind of value once (two variants of one container kind are unified)."""
    vs: list[T] = []
    for x in (a.args if a.name == "union" else (a,)) + (b.args if b.name == "union" else (b,)):
        for i, y in enumerate(vs):
            if y == x or (y.name == x.name and x.name not in SCALARS and not x.name.startswith("np.")
                          and x.name != "nd" and len(x.args) == len(y.args)):
                vs[i] = x if y == x else unify(y, x)
                break
        else:
            vs.append(x)
    return vs[0] if len(vs) == 1 else T("union", vs)


def _merge_records(a: T, b: T) -> T:
    """Records with different keys: one record whose keys missing from either side are optional,
    in an order both sides keep (else an error: the order would be lost)."""
    ka = [k.rstrip("?") for k in a.keys]
    kb = [k.rstrip("?") for k in b.keys]
    order: list[str] = []
    ia = ib = 0
    while ia < len(ka) or ib < len(kb):
        if ia < len(ka) and ib < len(kb) and ka[ia] == kb[ib]:
            order.append(ka[ia]); ia += 1; ib += 1
        elif ia < len(ka) and ka[ia] not in kb[ib:]:
            order.append(ka[ia]); ia += 1
        elif ib < len(kb) and kb[ib] not in ka[ia:]:
            order.append(kb[ib]); ib += 1
        else:
            raise SchemaError(f"records with keys in different orders: {a} vs {b}")
    ta = dict(zip(ka, a.args)); tb = dict(zip(kb, b.args))
    opt_a = {k.rstrip("?") for k in a.keys if k.endswith("?")} | (set(order) - set(ka))
    opt_b = {k.rstrip("?") for k in b.keys if k.endswith("?")} | (set(order) - set(kb))
    keys, args = [], []
    for k in order:
        t = unify(ta.get(k, UNKNOWN), tb.get(k, UNKNOWN))
        keys.append(k + "?" if k in opt_a | opt_b else k)
        args.append(t)
    return T(a.name, args, keys, a.cls)


def conforms(v, t: T, where: str = "") -> None:
    """Raise SchemaError naming the first place where v does not have type t."""
    n = t.name
    if n == "?":
        raise SchemaError(f"{where}: type unknown ('?') for a {type(v).__name__}")
    if n == "opt":
        if v is not None:
            conforms(v, t.args[0], where)
        return
    ok = {
        "bool": lambda: type(v) is bool,
        "int": lambda: type(v) is int and -2**63 <= v < 2**63,
        "float": lambda: type(v) is float,
        "str": lambda: type(v) is str,
        "rng": lambda: isinstance(v, np.random.Generator) and type(v.bit_generator).__name__ == "PCG64",
        "cfg": lambda: type(v).__name__ == "Cfg",
        "nd": lambda: isinstance(v, np.ndarray) and v.dtype == np.dtype(DTYPES[t.args[0]]) and v.ndim == t.args[1],
        "arr": lambda: isinstance(v, pyarray.array) and v.typecode == t.args[0],
        "list": lambda: type(v) is list,
        "deque": lambda: type(v) is deque,
        "tuple": lambda: type(v) is tuple and len(v) == len(t.args),
        "vtuple": lambda: type(v) is tuple,
        "set": lambda: type(v) is set,
        "frozenset": lambda: type(v) is frozenset,
        "dict": lambda: type(v) is dict,
        "odict": lambda: type(v) is OrderedDict,
        "struct": lambda: type(v) is dict and _record_keys(t, list(v)),
        "inst": lambda: f"{type(v).__module__}.{type(v).__qualname__}" == t.cls
        and _record_keys(t, [k for k, _ in _attrs(v)]),
        "union": lambda: _variant(v, t) is not None,
    }
    if n.startswith("np."):
        good = isinstance(v, np.generic) and v.dtype == np.dtype(DTYPES[n[3:]])
    else:
        good = ok[n]()
    if not good:
        got = type(v).__name__ + (f"[{v.dtype}, ndim {v.ndim}]" if isinstance(v, np.ndarray) else "")
        if n == "struct" and type(v) is dict:
            got = f"dict with keys {list(v)}"
        raise SchemaError(f"{where}: expected {t}, found {got}")
    if n in ("list", "deque", "vtuple", "set", "frozenset"):
        for i, x in enumerate(v):
            conforms(x, t.args[0], f"{where}[{i}]")
    elif n == "tuple":
        for i, (x, a) in enumerate(zip(v, t.args)):
            conforms(x, a, f"{where}[{i}]")
    elif n in ("dict", "odict"):
        for k, x in v.items():
            conforms(k, t.args[0], f"{where}<key {k!r}>")
            conforms(x, t.args[1], f"{where}[{k!r}]")
    elif n in ("struct", "inst"):
        get = v.get if n == "struct" else (lambda k, d=None: getattr(v, k, d))
        for k, a in zip(t.keys, t.args):
            k = k.rstrip("?")
            x = get(k, _ABSENT)
            if x is not _ABSENT:
                conforms(x, a, f"{where}{{{k}}}")
    elif n == "union":
        conforms(v, t.args[_variant(v, t)], where)


_ABSENT = object()


def _record_keys(t: T, have: list) -> bool:
    """The keys a record holds are its declared keys, less some optional ones, in the declared order."""
    want = [k.rstrip("?") for k in t.keys if not k.endswith("?") or k.rstrip("?") in have]
    return have == want


def _variant(v, t: T):
    for i, a in enumerate(t.args):
        try:
            conforms(v, a)
            return i
        except SchemaError:
            continue
    return None


# ============================================================================ config as canonical JSON

def cfg_to_json(c) -> str:
    """The config tree as JSON text, keys in their order. Non-string keys (YAML reads `on:` as True)
    and tuples are tagged so the tree comes back exactly; floats are written so they read back bit for bit."""
    def enc(o):
        if isinstance(o, dict):
            if all(type(k) is str for k in o):
                return {k: enc(x) for k, x in o.items()}
            return {"$pairs": [[enc(k), enc(x)] for k, x in o.items()]}
        if type(o) is list:
            return [enc(x) for x in o]
        if type(o) is tuple:
            return {"$tuple": [enc(x) for x in o]}
        if type(o) is float and not math.isfinite(o):
            return {"$float": repr(o)}
        if o is None or type(o) in (bool, int, float, str):
            return o
        raise SchemaError(f"config holds a {type(o).__name__}: {o!r}")
    return json.dumps(enc(c), separators=(",", ":"), ensure_ascii=False, allow_nan=False)


def cfg_from_json(s: str, wrap):
    def dec(o):
        if isinstance(o, dict):
            if set(o) == {"$pairs"}:
                return {dec(k): dec(x) for k, x in o["$pairs"]}
            if set(o) == {"$tuple"}:
                return tuple(dec(x) for x in o["$tuple"])
            if set(o) == {"$float"}:
                return float(o["$float"])
            return {k: dec(x) for k, x in o.items()}
        if isinstance(o, list):
            return [dec(x) for x in o]
        return o
    return wrap(dec(json.loads(s)))


# ============================================================================ columnar codec

def _sort_key(v):
    if isinstance(v, tuple):
        return tuple(_sort_key(x) for x in v)
    if isinstance(v, (bool, np.bool_)):
        return (0, int(v))
    if isinstance(v, (int, float, np.integer, np.floating)):
        return (0, v)
    return (1, v)


def _canon_set(v):
    try:
        return sorted(v, key=_sort_key)
    except TypeError as e:
        raise SchemaError(f"set members cannot be ordered: {e}") from None


def encode(items: list, t: T, path: str, out: dict) -> None:
    """Columns for these items (all of type t) under `path`, added to out {name: array}."""
    n = t.name
    col = lambda suffix, a: out.__setitem__(path + suffix, a)
    if n == "bool":
        col("#v", np.array(items, np.bool_).reshape(len(items)))
    elif n == "int":
        col("#v", np.array(items, np.int64).reshape(len(items)))
    elif n == "float":
        col("#v", np.array(items, np.float64).reshape(len(items)))
    elif n.startswith("np."):
        col("#v", np.array(items, DTYPES[n[3:]]).reshape(len(items)))
    elif n in ("str", "cfg"):
        bs = [(cfg_to_json(x) if n == "cfg" else x).encode("utf-8") for x in items]
        col("#o", np.concatenate([[0], np.cumsum([len(b) for b in bs], dtype=np.int64)]).astype(np.int64))
        col("#b", np.frombuffer(b"".join(bs), np.uint8).copy())
    elif n == "rng":
        rows = []
        for g in items:
            st = g.bit_generator.state
            s, inc = int(st["state"]["state"]), int(st["state"]["inc"])
            rows.append([s >> 64, s & (2**64 - 1), inc >> 64, inc & (2**64 - 1), int(st["has_uint32"]), int(st["uinteger"])])
        col("#v", np.array(rows, np.uint64).reshape(len(items) * 6))
    elif n == "nd":
        dt, rank = t.args
        col("#s", np.array([d for a in items for d in a.shape], np.int64).reshape(len(items) * rank))
        col("#v", np.concatenate([a.reshape(-1) for a in items]).astype(DTYPES[dt], copy=False) if items
            else np.zeros(0, DTYPES[dt]))
    elif n == "arr":
        col("#o", np.concatenate([[0], np.cumsum([len(a) for a in items], dtype=np.int64)]).astype(np.int64))
        col("#v", np.array([x for a in items for x in a], DTYPES[ARR_CODES[t.args[0]]]))
    elif n == "opt":
        mask = np.array([x is not None for x in items], np.bool_).reshape(len(items))
        col("#m", mask)
        encode([x for x in items if x is not None], t.args[0], path + "?", out)
    elif n in ("list", "deque", "vtuple", "set", "frozenset"):
        seqs = [_canon_set(x) if n in ("set", "frozenset") else list(x) for x in items]
        col("#o", np.concatenate([[0], np.cumsum([len(s) for s in seqs], dtype=np.int64)]).astype(np.int64))
        encode([x for s in seqs for x in s], t.args[0], path + "[]", out)
    elif n == "tuple":
        for i, a in enumerate(t.args):
            encode([x[i] for x in items], a, f"{path}[{i}]", out)
    elif n in ("dict", "odict"):
        col("#o", np.concatenate([[0], np.cumsum([len(d) for d in items], dtype=np.int64)]).astype(np.int64))
        encode([k for d in items for k in d], t.args[0], path + "<k>", out)
        encode([x for d in items for x in d.values()], t.args[1], path + "<v>", out)
    elif n in ("struct", "inst"):
        get = (lambda d, k: d.get(k, _ABSENT)) if n == "struct" else (lambda d, k: getattr(d, k, _ABSENT))
        for k, a in zip(t.keys, t.args):
            name = k.rstrip("?")
            xs = [get(d, name) for d in items]
            if k.endswith("?"):
                col(f"{{{name}}}#p", np.array([x is not _ABSENT for x in xs], np.bool_).reshape(len(xs)))
                xs = [x for x in xs if x is not _ABSENT]
            encode(xs, a, f"{path}{{{name}}}", out)
    elif n == "union":
        tags = [_variant(x, t) for x in items]
        col("#t", np.array(tags, np.uint8).reshape(len(items)))
        for i, a in enumerate(t.args):
            encode([x for x, g in zip(items, tags) if g == i], a, f"{path}|{i}", out)
    else:
        raise SchemaError(f"{path}: cannot encode type {t}")


class Columns:
    """The arrays of a snapshot, handed out by name; every name must be used exactly once."""

    def __init__(self, arrays: dict):
        self.arrays = arrays
        self.used: set[str] = set()

    def take(self, name: str, dt: str, n: int | None) -> np.ndarray:
        a = self.arrays.get(name)
        if a is None:
            raise SchemaError(f"missing column {name}")
        if name in self.used:
            raise SchemaError(f"column {name} read twice")
        self.used.add(name)
        want = np.dtype(DTYPES[dt])
        if a.dtype != want:
            raise SchemaError(f"column {name}: dtype {a.dtype}, expected {want}")
        if a.ndim != 1:
            raise SchemaError(f"column {name}: rank {a.ndim}, expected 1")
        if n is not None and len(a) != n:
            raise SchemaError(f"column {name}: {len(a)} values, expected {n}")
        if dt == "b1" and a.size and a.view(np.uint8).max() > 1:
            raise SchemaError(f"column {name}: a boolean that is neither 0 nor 1")
        return a

    def offsets(self, name: str, n: int) -> np.ndarray:
        o = self.take(name, "i8", n + 1)
        if o[0] != 0 or (np.diff(o) < 0).any():
            raise SchemaError(f"column {name}: offsets must start at 0 and never decrease")
        return o

    def unused(self) -> list[str]:
        return sorted(set(self.arrays) - self.used)


def decode(cols: Columns, t: T, path: str, n: int, cfg_wrap=None) -> list:
    """The n items of type t stored under path, as the exact Python types the engine holds."""
    nm = t.name
    if nm == "bool":
        return [bool(x) for x in cols.take(path + "#v", "b1", n)]
    if nm == "int":
        return [int(x) for x in cols.take(path + "#v", "i8", n)]
    if nm == "float":
        return [float(x) for x in cols.take(path + "#v", "f8", n)]
    if nm.startswith("np."):
        a = cols.take(path + "#v", nm[3:], n)
        return [a[i] for i in range(n)]
    if nm in ("str", "cfg"):
        o = cols.offsets(path + "#o", n)
        b = cols.take(path + "#b", "u1", int(o[-1])).tobytes()
        try:
            ss = [b[o[i]:o[i + 1]].decode("utf-8") for i in range(n)]
        except UnicodeDecodeError as e:
            raise SchemaError(f"{path}: invalid UTF-8 ({e})") from None
        if nm == "cfg":
            if cfg_wrap is None:
                return ss
            return [cfg_from_json(s, cfg_wrap) for s in ss]
        return ss
    if nm == "rng":
        a = cols.take(path + "#v", "u8", n * 6).reshape(n, 6)
        out = []
        for r in a:
            if r[4] > 1 or r[5] > 2**32 - 1:
                raise SchemaError(f"{path}: bad PCG64 has_uint32/uinteger")
            # PCG64(0), not PCG64(): nothing here may read OS entropy. The state is replaced next;
            # the seed sequence is not (numpy keeps it outside bit_generator.state), so a restored
            # generator cannot spawn the original's children. The engine spawns only during setup.
            g = np.random.Generator(np.random.PCG64(0))
            g.bit_generator.state = {"bit_generator": "PCG64",
                                     "state": {"state": (int(r[0]) << 64) | int(r[1]), "inc": (int(r[2]) << 64) | int(r[3])},
                                     "has_uint32": int(r[4]), "uinteger": int(r[5])}
            out.append(g)
        return out
    if nm == "nd":
        dt, rank = t.args
        s = cols.take(path + "#s", "i8", n * rank).reshape(n, rank)
        if (s < 0).any():
            raise SchemaError(f"{path}: negative array extent")
        sizes = [int(np.prod(r)) if rank else 1 for r in s]
        v = cols.take(path + "#v", dt, sum(sizes))
        out, pos = [], 0
        for r, k in zip(s, sizes):
            out.append(v[pos:pos + k].reshape([int(d) for d in r]).copy())
            pos += k
        return out
    if nm == "arr":
        o = cols.offsets(path + "#o", n)
        v = cols.take(path + "#v", ARR_CODES[t.args[0]], int(o[-1]))
        return [pyarray.array(t.args[0], v[o[i]:o[i + 1]].tolist()) for i in range(n)]
    if nm == "opt":
        m = cols.take(path + "#m", "b1", n)
        inner = iter(decode(cols, t.args[0], path + "?", int(m.sum()), cfg_wrap))
        return [next(inner) if x else None for x in m]
    if nm in ("list", "deque", "vtuple", "set", "frozenset"):
        o = cols.offsets(path + "#o", n)
        flat = decode(cols, t.args[0], path + "[]", int(o[-1]), cfg_wrap)
        mk = {"list": list, "deque": deque, "vtuple": tuple, "set": set, "frozenset": frozenset}[nm]
        out = [mk(flat[o[i]:o[i + 1]]) for i in range(n)]
        if nm in ("set", "frozenset"):
            for i, s in enumerate(out):
                if len(s) != o[i + 1] - o[i]:
                    raise SchemaError(f"{path}[{i}]: a set with repeated members")
        return out
    if nm == "tuple":
        parts = [decode(cols, a, f"{path}[{i}]", n, cfg_wrap) for i, a in enumerate(t.args)]
        return [tuple(p[i] for p in parts) for i in range(n)]
    if nm in ("dict", "odict"):
        o = cols.offsets(path + "#o", n)
        ks = decode(cols, t.args[0], path + "<k>", int(o[-1]), cfg_wrap)
        vs = decode(cols, t.args[1], path + "<v>", int(o[-1]), cfg_wrap)
        mk = OrderedDict if nm == "odict" else dict
        out = [mk(zip(ks[o[i]:o[i + 1]], vs[o[i]:o[i + 1]])) for i in range(n)]
        for i, d in enumerate(out):
            if len(d) != o[i + 1] - o[i]:
                raise SchemaError(f"{path}[{i}]: a dict with repeated keys")
        return out
    if nm in ("struct", "inst"):
        recs = [[] for _ in range(n)]
        for k, a in zip(t.keys, t.args):
            name = k.rstrip("?")
            if k.endswith("?"):
                has = cols.take(f"{path}{{{name}}}#p", "b1", n)
                xs = iter(decode(cols, a, f"{path}{{{name}}}", int(has.sum()), cfg_wrap))
                for i in np.flatnonzero(has):
                    recs[i].append((name, next(xs)))
            else:
                for i, x in enumerate(decode(cols, a, f"{path}{{{name}}}", n, cfg_wrap)):
                    recs[i].append((name, x))
        if nm == "struct":
            return [dict(r) for r in recs]
        import importlib
        mod, _, cname = t.cls.rpartition(".")
        k = getattr(importlib.import_module(mod), cname)
        out = []
        for r in recs:
            o = k.__new__(k)
            for a, x in r:
                setattr(o, a, x)
            out.append(o)
        return out
    if nm == "union":
        tags = cols.take(path + "#t", "u1", n)
        if tags.size and tags.max() >= len(t.args):
            raise SchemaError(f"{path}: union tag out of range")
        parts = [iter(decode(cols, a, f"{path}|{i}", int((tags == i).sum()), cfg_wrap)) for i, a in enumerate(t.args)]
        return [next(parts[g]) for g in tags]
    raise SchemaError(f"{path}: cannot decode type {t}")


# ============================================================================ inventory

COLUMNS = ("path", "kind", "presence", "type", "shape", "ref", "units", "sentinel", "init", "test", "notes")


class Field:
    __slots__ = COLUMNS + ("_t",)

    def __init__(self, row: dict):
        for c in COLUMNS:
            setattr(self, c, row.get(c, ""))
        self._t = None

    @property
    def t(self) -> T:
        if self._t is None or str(self._t) != self.type.replace(" ", ""):
            self._t = parse(self.type)
        return self._t

    def row(self) -> dict:
        return {c: getattr(self, c) for c in COLUMNS}


def load_inventory(path=INVENTORY, strict: bool = True) -> list[Field]:
    lines = Path(path).read_text(encoding="utf-8").splitlines()
    rows = [ln for ln in lines if ln and not ln.startswith("#")]
    head = rows[0].split("\t")
    if tuple(head) != COLUMNS:
        raise SchemaError(f"{path}: columns {head}, expected {list(COLUMNS)}")
    out, seen = [], set()
    for i, ln in enumerate(rows[1:], 2):
        cells = ln.split("\t")
        if len(cells) != len(COLUMNS):
            raise SchemaError(f"{path}: row {i} has {len(cells)} cells, expected {len(COLUMNS)}: {ln[:80]}")
        f = Field(dict(zip(COLUMNS, cells)))
        if f.kind not in KINDS:
            raise SchemaError(f"{path}: {f.path}: kind {f.kind!r}")
        if f.path in seen:
            raise SchemaError(f"{path}: {f.path} listed twice")
        if strict and f.kind == "stored":
            f.t  # noqa: B018  (a type that does not parse is an error here)
        seen.add(f.path)
        out.append(f)
    return out


def write_inventory(fields: list[Field], path=INVENTORY, preamble: str = "") -> None:
    lines = [preamble.rstrip("\n")] if preamble else []
    lines.append("\t".join(COLUMNS))
    for f in fields:
        cells = [str(getattr(f, c)).replace("\t", " ").replace("\n", " ") for c in COLUMNS]
        lines.append("\t".join(cells))
    Path(path).write_text("\n".join(lines) + "\n", encoding="utf-8")


def inventory_preamble(path=INVENTORY) -> str:
    out = []
    for ln in Path(path).read_text(encoding="utf-8").splitlines():
        if not ln.startswith("#"):
            break
        out.append(ln)
    return "\n".join(out)


# Earlier field tables whose files are still read: their schema hash -> how this inventory differs.
# "added": conditional fields added since (an earlier file simply lacks them); "aliased": fields that
# were inventoried as an alias of another and are now conditional stored fields that are absent
# while still that alias (export_state.ALIAS_UNTIL_RECOUNT). check_previous (run by
# gen_rust_state.py) proves each hash is this inventory changed back. Any other hash is refused, and
# files are always written with the current hash.
_HAD_ADDED = ("sim.reunited",)
_APART_ADDED = ("sim.word_left", "sim.whereabouts", "sim.rejoined") + _HAD_ADDED
_FRIGHT_ADDED = ("sim.fright",) + _APART_ADDED
_MIND_ADDED = ("sim.z_off", "sim.z_seen", "sim.z_hunt") + _FRIGHT_ADDED
_MET_ADDED = ("sim.met", "sim.met_tick", "sim.recovery.front") + _MIND_ADDED
_D1R_ADDED = ("sim.recovery.places", "sim.recovery.life", "sim.recovery.ease", "sim.recovery.setbacks",
              "sim.recovery.did", "sim.recovery.base", "sim.recovery.open") + _MET_ADDED
_C5R_ADDED = ("sim.bare", "sim.intents.stops") + _D1R_ADDED
_C54B_ADDED = ("sim.social.stocked", "sim.mood.rejoined") + _C5R_ADDED
_C54_ADDED = ("sim._last_call", "sim._unanswered", "sim.social._silent", "sim.social.raid_loads") + _C54B_ADDED
_C53_ADDED = ("sim.radio_batt",) + _C54_ADDED
_C5_ADDED = ("sim.seen_scratch_turn",) + _C53_ADDED
_C4E_ADDED = ("sim.social._drops", "sim.actions._chose") + _C5_ADDED
_C4A_ADDED = ("sim.ties", "sim.aware_how", "sim.aware_from", "sim.evac_how", "sim.evac_from", "sim.cordon_how",
              "sim.cordon_from") + ("sim.refuge.news",) + _C4E_ADDED
_C4B_ADDED = ("sim.refuge.news",) + _C4E_ADDED
_C3_ALIASED = {"sim.z_near": "sim.z_cnt3", "sim.z_far": "sim.z_cnt3"}
PREVIOUS_HASHES: dict[str, dict] = {
    # before C2 (PR #13): the dog warning's weekly log and the group join times; then C3's
    "86218afc31e8430a5beb67ac2b393dc1d7a62de0d0079b59a5044f3900ab923b": {
        "added": ("sim.b_dog_logged", "sim.social.joined", "sim.b_scent_tick", "sim._swept") + _C4A_ADDED,
        "aliased": _C3_ALIASED},
    # C2 (PR #13), before C3: the scent and wall-sweep records, and z_near/z_far of their own
    "0777d585f7159c9ead5fe2a4393a20572f09222b82759f07f2e094a165223b58": {
        "added": ("sim.b_scent_tick", "sim._swept") + _C4A_ADDED, "aliased": _C3_ALIASED},
    # C3 (PR #14), before C4a: typed relationships and each person's evidence (native only)
    "9e265eed1226e67d8cbef58f1fb09477749d0ed5c34bc095d97699bb981b8eb1": {"added": _C4A_ADDED, "aliased": {}},
    # C4a (PR #16), before C4b: what each resident has heard about each refuge (native only)
    "636dc44befddcda4ea1d27a4401b07b13a4b8690d3e26c683ba94c85ab5aa8be": {"added": _C4B_ADDED, "aliased": {}},
    # C4b-C4d (PRs #17-#19), before C4e: falls in trust from their peak, and a leader's waits
    "b9d2c77b51a5011ea531985fc4eb02c11284a0e81f92aad6e81c7c13615f9391": {"added": _C4E_ADDED, "aliased": {}},
    # C4e (PRs #20-#22), before C5: who has watched a scratch turn someone
    "b5e4781b05834d4eb8736cbd1bc66634eaf7373e2c8be74ffbe8b9a4badfa307": {"added": _C5_ADDED, "aliased": {}},
    # C5.1-C5.2 (PRs #23-#24), before C5.3: what is left in each radio's batteries
    "43d9f521b2f8247faa6949da57a7a819c57d9d9ace080b861abc4b51dbfd5523": {"added": _C53_ADDED, "aliased": {}},
    # C5.3 (PR #25), before C5.4: calls for help, radio partners missed, what raiders carry home
    "32538c4f883aca545fa3074aabb8aa5ec911d5af3d24f7274b6064aad81e874e": {"added": _C54_ADDED, "aliased": {}},
    # C5.4 first half (PR #26), before the second: word of food to spare, couples come back together
    "aa83fa63ce28d3f8d37ab9ccb386c68b322696fee1b36c9f82cdd3247a23f492": {"added": _C54B_ADDED, "aliased": {}},
    # PR #27 as first opened, before its review: what each place has run out of, an errand's stops
    "dff2303c16c961654f072e2bd97e2323f00bee4f4e34ff456a6582ace8abc746": {"added": _C5R_ADDED, "aliased": {}},
    # C5 to the Phase D audit (PRs #27-#31), before the return to ordinary life (native only)
    "969e6cc8359756f363704c14376727067a919510c189e38a0822af00c39c6709": {"added": _D1R_ADDED, "aliased": {}},
    # 3D.1 to 3E (PRs #32-#35), before experience from encounters and the Guard coming in (native only)
    "7de33a6bdad98332bd7306450b2d0049011e86186190496952c2f6afbe3bf673": {"added": _MET_ADDED, "aliased": {}},
    # named severities to 3F (PRs #37-#41), before what the undead keep in mind (native only)
    "a416ebf6a1a10438e53a9313544f82d003bac7581cb34e4189ed9ea00a80ba80": {"added": _MIND_ADDED, "aliased": {}},
    # 3G to 4C (PRs #42-#46), before who is held by fear (native only)
    "defbc17613a8845f5a3f137bc92182f92b0241687c766a83584832f25737d6ba": {"added": _FRIGHT_ADDED, "aliased": {}},
    # 4D (PR #47), before the word that is left of children and where they are looked for (native only)
    "40a9449dea04c5d2f4e38e53bcfeb127907529b01fbd2e31d7718b7be0d18325": {"added": _APART_ADDED, "aliased": {}},
    # PR #48 up to engine 15, before each parent's own knowledge of who has a child again (native only)
    "c8e1a9f42feec8609ad7ff0b38784ac10dc685d685b63724740cbb62f0a6e198": {"added": _HAD_ADDED, "aliased": {}},
}


def previous_fields(fields: list[Field], h: str) -> list[Field]:
    """This inventory as the earlier one with hash h had it."""
    prev = PREVIOUS_HASHES[h]
    out = []
    for f in fields:
        if f.path in prev["added"]:
            continue
        if f.path in prev["aliased"]:
            row = {c: getattr(f, c) for c in COLUMNS}
            row.update(kind="alias", presence="always", type=f"alias<{prev['aliased'][f.path]}>")
            f = Field(row)
        out.append(f)
    return out


def absent_in(h: str) -> tuple[str, ...]:
    """The fields a file written under the earlier hash h cannot hold."""
    prev = PREVIOUS_HASHES[h]
    return tuple(prev["added"]) + tuple(prev["aliased"])


def check_previous(fields: list[Field]) -> None:
    by = {f.path: f for f in fields}
    for h in PREVIOUS_HASHES:
        for p in absent_in(h):
            if p not in by or not by[p].presence.startswith("cond") or by[p].kind != "stored":
                raise SchemaError(f"previous schema {h[:8]}: {p} is not a conditional stored field here")
        if schema_hash(previous_fields(fields, h)) != h:
            raise SchemaError(f"previous schema {h[:8]} is not this inventory changed back")


def accepts_hash(h: str, file_fields, fields: list[Field]) -> bool:
    """A file's schema hash is readable: the inventory's own, or a known earlier one whose file holds
    none of the fields that inventory did not store."""
    if h == schema_hash(fields):
        return True
    return h in PREVIOUS_HASHES and not set(absent_in(h)) & set(file_fields)


def schema_hash(fields: list[Field]) -> str:
    """What a reader must agree on: each field's path, kind, presence and type (and alias targets)."""
    h = hashlib.sha256()
    for f in fields:
        h.update(f"{f.path}\t{f.kind}\t{f.presence}\t{f.type}\n".encode())
    return h.hexdigest()


# ============================================================================ the engine and its object graph

def use_engine(engine: str | Path | None):
    """Import zombiesim from this checkout (the repository itself by default). Returns provenance."""
    engine = Path(engine or ROOT).resolve()
    if "zombiesim" in sys.modules:
        mod = sys.modules["zombiesim"]
        if Path(mod.__file__).resolve().parents[1] != engine:
            raise RuntimeError(f"zombiesim already imported from {mod.__file__}, not {engine}")
    else:
        sys.path.insert(0, str(engine))
    import zombiesim
    return {"engine_module": str(Path(zombiesim.__file__).resolve()), "engine_sha": git_sha(engine),
            "engine_dirty": git_dirty(engine, "zombiesim")}


def git_sha(path) -> str | None:
    try:
        return subprocess.run(["git", "-C", str(path), "rev-parse", "HEAD"], capture_output=True, text=True,
                              check=True).stdout.strip()
    except (OSError, subprocess.CalledProcessError):
        return None


def git_dirty(path, sub: str) -> bool | None:
    try:
        r = subprocess.run(["git", "-C", str(path), "status", "--porcelain", "--", sub], capture_output=True,
                           text=True, check=True)
        return bool(r.stdout.strip())
    except (OSError, subprocess.CalledProcessError):
        return None


def is_engine_object(v) -> bool:
    m = type(v).__module__
    return m.startswith("zombiesim.") and (hasattr(v, "__dict__") or hasattr(type(v), "__slots__")) \
        and not isinstance(v, (dict, list, tuple, set)) and type(v).__name__ != "Cfg" and not callable(v)


def attrs(obj) -> list[tuple[str, object]]:
    """An object's attributes in their own order (__dict__, then __slots__)."""
    d = list(getattr(obj, "__dict__", {}).items())
    for s in getattr(type(obj), "__slots__", ()):
        if hasattr(obj, s):
            d.append((s, getattr(obj, s)))
    return d


def _mutable(v) -> bool:
    return isinstance(v, (dict, list, set, deque, np.ndarray, pyarray.array, np.random.Generator)) \
        or is_engine_object(v) or (hasattr(v, "__dict__") and not callable(v))


def walk(sim) -> tuple[list[tuple[str, str, object]], dict]:
    """Every attribute reachable from sim through engine objects, in order:
    [(path, what, value)] where what is 'object' (an engine object, walked into), 'alias' (value is the
    path it is the same object as), or 'value'. Also returns {path: class} for the objects."""
    seen: dict[int, str] = {id(sim): "sim"}
    rows: list[tuple[str, str, object]] = []
    classes = {"sim": f"{type(sim).__module__}.{type(sim).__qualname__}"}

    def note_inner(v, path, depth=0):
        """Remember the containers inside a value, so a field that is one of them is an alias to it."""
        if depth > 4:
            return
        if isinstance(v, dict):
            for k, x in v.items():
                if _mutable(x):
                    seen.setdefault(id(x), f"{path}[{k!r}]")
                    note_inner(x, f"{path}[{k!r}]", depth + 1)

    def go(obj, path):
        for k, v in attrs(obj):
            p = f"{path}.{k}"
            if _mutable(v) and id(v) in seen:
                rows.append((p, "alias", seen[id(v)]))
                continue
            if is_engine_object(v):
                seen[id(v)] = p
                classes[p] = f"{type(v).__module__}.{type(v).__qualname__}"
                rows.append((p, "object", v))
                go(v, p)
                continue
            if _mutable(v):
                seen[id(v)] = p
                note_inner(v, p)
            rows.append((p, "value", v))
    go(sim, "sim")
    return rows, classes


def shared_memory(rows) -> list[tuple[str, str]]:
    """Pairs of different arrays that share memory (a view of another field): not representable."""
    arrs = [(p, v) for p, what, v in rows if what == "value" and isinstance(v, np.ndarray) and v.size]
    out = []
    for i in range(len(arrs)):
        for j in range(i + 1, len(arrs)):
            if np.may_share_memory(arrs[i][1], arrs[j][1]) and np.shares_memory(arrs[i][1], arrs[j][1]):
                out.append((arrs[i][0], arrs[j][0]))
    return out
