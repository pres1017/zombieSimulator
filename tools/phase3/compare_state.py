"""Compare two tickzero snapshots (.zsfx) logically, field by field.

A snapshot holds the whole simulation as `Sim.__init__` leaves it (docs/phase3-fixture-format.md,
"Schema `tickzero`, version 1"). This comparator is written from that document and the inventory
(tools/phase3/state_inventory.tsv) alone: it has its own type parser and column decoder and shares
no code with the encoder/decoder (tools/phase3/tickzero.py, export_state.py), so it can catch their
bugs. Only the container reader (zsfx.read) is shared.

    # are two snapshots the same state? (exit 0 identical, 1 different, 2 malformed/unreadable)
    python tools/phase3/compare_state.py A.zsfx B.zsfx
    # another inventory, at most 5 differing fields reported, a JSON report
    python tools/phase3/compare_state.py A.zsfx B.zsfx --inventory inv.tsv --max 5 --json diff.json

Each stored field is decoded into a neutral logical value:

    bool, int, str          Python bool / int / str
    float, np.f4, np.f8     Float (the raw bits; equal only when the bits are equal, so NaN payloads
                            and the sign of zero count)
    np.<int>, np.b1         Python int / bool
    cfg                     the parsed JSON (objects as ("{}", ((key, value), ...)) in key order,
                            arrays as ("[]", (...)), true/false as ("bool", b), numbers as int / Float)
    rng                     the 6 integers (state hi, state lo, inc hi, inc lo, has_uint32, uinteger)
    nd<DT,R>, arr<i|d>      ND (a numpy array with its dtype and shape; compared bit for bit)
    opt<T>                  None or the value
    list, deque, vtuple     list; set, frozenset: list of the members in stored (sorted) order
    tuple<..>               tuple
    dict, odict             list of (key, value) in insertion order
    struct, inst            dict {key: value} in type order; an absent optional key is left out
    union<..>               (variant index, value)

The header is compared on schema, schema_version, schema_hash, seed, tick, config_before,
config_after, strain (parsed JSON, key order significant), events, map_sha256, fields, others and
classes; provenance and the array layout are ignored. The digest printed for each file is SHA-256
over those header keys and every field's logical value in a canonical byte form, so two files that
compare equal print the same digest whatever their layout.

Each differing field is reported once, at its first difference, by the deepest location: `[i]` a list
position, array index or tuple element, `<key K>` a dict key, `<member M>` a set member, `<position i>`
a dict whose keys are the same but in another order, `{a}` a struct key, `.a` an inst attribute or a
JSON key. When the inventory `shape` of the field starts with a count (sim.H.n, sim.Z.cap, ...) the
entity is named too (person 17 with A's name, zombie slot, building, vehicle, edge, node). n_diff is
how many leaf elements of the field differ (an item or key present on one side only counts once).

While decoding, every column must be read exactly once with the dtype and length the spec gives;
offsets start at 0, never decrease and end at the child count; booleans are 0/1; union tags are in
range; sets are strictly sorted and dicts have no repeated keys; strings are UTF-8; an rng is a
PCG64 state (has_uint32 0/1, uinteger 32-bit, inc odd); the header's
schema_hash must match the inventory. Any of these failing is an error (exit 2) naming the column.
The inventory's `shape` and `ref` rules, and the header against the fields it restates (seed,
tick 0, config_after = sim.cfg), are checked too, but reported as warnings, so that a damaged value
still shows up as a difference.

From Python: compare(path_a, path_b) returns the same dict as --json; it raises Malformed (a
ValueError) for a bad file. Run from the repository root with OPENBLAS_NUM_THREADS=1.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import re
import struct
import sys
import time
from dataclasses import dataclass
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))

import zsfx  # noqa: E402

INVENTORY = Path(__file__).resolve().parent / "state_inventory.tsv"
SCHEMA, SCHEMA_VERSION = "tickzero", 1
# header keys that are state (compared and digested), in digest order
HEADER_KEYS = ("schema", "schema_version", "schema_hash", "seed", "tick", "config_before", "config_after",
               "strain", "events", "map_sha256", "fields", "others", "classes")
JSON_TEXT_KEYS = ("config_before", "config_after", "strain")     # JSON text, compared parsed
DTYPES = {"b1": "|b1", "i1": "|i1", "u1": "|u1", "i2": "<i2", "u2": "<u2", "i4": "<i4", "u4": "<u4",
          "i8": "<i8", "u8": "<u8", "f4": "<f4", "f8": "<f8"}
# the first extent of an inventory `shape` -> what one index along it is
ENTITIES = {"sim.H.n": "person", "sim.Z.cap": "zombie slot", "sim.world.n_b": "building",
            "sim.V.n": "vehicle", "sim.world.n_edges": "edge", "sim.world.n_nodes": "node"}
# an inventory `ref` -> how many there are: an int field, or (#) the length of a list field
REF_COUNTS = {"building": "sim.world.n_b", "person": "sim.H.n", "zslot": "sim.Z.cap", "vehicle": "sim.V.n",
              "node": "sim.world.n_nodes", "edge": "sim.world.n_edges", "household": "#sim.H.hh_members"}


class Malformed(ValueError):
    """A file that cannot be read, or that breaks the format (exit 2)."""


# ---------------------------------------------------------------- logical leaf values

class Float:
    """A floating-point value by its raw bits (width 32 or 64): equal only when the bits are."""
    __slots__ = ("bits", "width")

    def __init__(self, bits: int, width: int = 64):
        self.bits, self.width = bits, width

    @property
    def value(self) -> float:
        if self.width == 64:
            return struct.unpack("<d", struct.pack("<Q", self.bits))[0]
        return struct.unpack("<f", struct.pack("<I", self.bits))[0]

    def __eq__(self, other):
        return isinstance(other, Float) and self.bits == other.bits and self.width == other.width

    def __hash__(self):
        return hash((self.bits, self.width))

    def __repr__(self):
        v = self.value
        text = repr(v) if self.width == 64 else str(np.float32(v))     # shortest text for the width
        if math.isnan(v) or v == 0.0:
            return f"{text} (0x{self.bits:0{self.width // 4}x})"
        return text


def _bits(a: np.ndarray) -> np.ndarray:
    """The array's elements as unsigned integers of the same width (bit-exact comparison)."""
    if a.dtype == np.bool_:
        return a.view(np.uint8)
    return a.view(np.dtype(f"<u{a.dtype.itemsize}"))


class ND:
    """An n-dimensional array (nd<DT,R>, arr<i|d>): equal when dtype, shape and every bit are."""
    __slots__ = ("arr",)

    def __init__(self, arr: np.ndarray):
        self.arr = arr

    def __eq__(self, other):
        return (isinstance(other, ND) and self.arr.dtype == other.arr.dtype and self.arr.shape == other.arr.shape
                and np.array_equal(_bits(self.arr), _bits(other.arr)))

    def __hash__(self):
        return hash((self.arr.dtype.str, self.arr.shape, _bits(self.arr).tobytes()))

    def __repr__(self):
        a = self.arr
        if a.size <= 8:
            return f"array({_plain_list(a)}, {a.dtype.str})"
        return f"array(shape {list(a.shape)}, {a.dtype.str})"


def _scalar(dtype: np.dtype, raw):
    """One array element as a logical leaf (bool, int or Float)."""
    if dtype == np.bool_:
        return bool(raw)
    if dtype.kind == "f":
        return Float(int(np.asarray(raw, dtype).view(f"<u{dtype.itemsize}")), dtype.itemsize * 8)
    return int(raw)


def _plain_list(a: np.ndarray):
    return [_scalar(a.dtype, x) for x in a.reshape(-1)] if a.ndim <= 1 else [_plain_list(x) for x in a]


MISSING = type("Missing", (), {"__repr__": lambda self: "(absent)"})()


# ---------------------------------------------------------------- inventory and type grammar

@dataclass(frozen=True)
class Type:
    """A parsed inventory type. kind: bool int float str cfg rng np nd arr opt list set tuple dict struct
    union. items: the child types (opt/list/set: (T,); tuple/union: (T0, ..); dict: (K, V); struct: one per
    key). keys: struct/inst ((name, optional), ..). dtype: np/nd/arr column dtype. rank: nd. cls: inst."""
    kind: str
    text: str
    dtype: str = ""
    rank: int = 0
    items: tuple = ()
    keys: tuple = ()
    cls: str = ""


_TOKEN = re.compile(r"\s*(?:([A-Za-z_][A-Za-z0-9_.]*)|(\d+)|(\S))")
_SIMPLE = {"bool", "int", "float", "str", "cfg", "rng"}
_SEQ = {"list": "list", "deque": "list", "vtuple": "list", "set": "set", "frozenset": "set"}


class _TypeParser:
    def __init__(self, text: str):
        self.text = text
        self.toks = []                                   # (kind, value, start, end)
        pos = 0
        while pos < len(text):
            m = _TOKEN.match(text, pos)
            if not m or m.end() == pos:
                break
            kind = "id" if m.group(1) else "num" if m.group(2) else "sym"
            self.toks.append((kind, m.group(m.lastindex), m.start(m.lastindex), m.end()))
            pos = m.end()
        self.i = 0

    def fail(self, why):
        raise ValueError(f"type {self.text!r}: {why}")

    def peek(self):
        return self.toks[self.i] if self.i < len(self.toks) else (None, None, len(self.text), len(self.text))

    def take(self, kind=None, value=None):
        tok = self.peek()
        if tok[0] is None or (kind and tok[0] != kind) or (value is not None and tok[1] != value):
            self.fail(f"expected {value or kind} at {tok[2]}")
        self.i += 1
        return tok

    def accept(self, value):
        if self.peek()[0] == "sym" and self.peek()[1] == value:
            self.i += 1
            return True
        return False

    def parse_all(self) -> Type:
        t = self.parse()
        if self.peek()[0] is not None:
            self.fail(f"trailing text at {self.peek()[2]}")
        return t

    def parse(self) -> Type:
        _, name, start, _ = self.take("id")
        if name in _SIMPLE:
            return Type(name, name)
        if name.startswith("np."):
            if name[3:] not in DTYPES:
                self.fail(f"unknown numpy type {name}")
            return Type("np", name, dtype=DTYPES[name[3:]])
        self.take("sym", "<")
        kw = {}
        if name == "nd":
            dt = self.take("id")[1]
            if dt not in DTYPES:
                self.fail(f"unknown dtype {dt}")
            self.take("sym", ",")
            kind, kw = "nd", {"dtype": DTYPES[dt], "rank": int(self.take("num")[1])}
        elif name == "arr":
            el = self.take("id")[1]
            if el not in ("i", "d"):
                self.fail("arr<i> or arr<d>")
            kind, kw = "arr", {"dtype": "<i4" if el == "i" else "<f8"}
        elif name == "opt":
            inner = self.parse()
            if inner.kind == "opt":
                self.fail("opt<opt<..>> is not supported")
            kind, kw = "opt", {"items": (inner,)}
        elif name in _SEQ:
            kind, kw = _SEQ[name], {"items": (self.parse(),)}
        elif name in ("tuple", "union"):
            items = [self.parse()]
            while self.accept(","):
                items.append(self.parse())
            kind, kw = name, {"items": tuple(items)}
        elif name in ("dict", "odict"):
            k = self.parse()
            self.take("sym", ",")
            kind, kw = "dict", {"items": (k, self.parse())}
        elif name in ("struct", "inst"):
            if name == "inst":
                kw["cls"] = self.take("id")[1]
                self.take("sym", ";")
            keys, items = [], []
            while True:
                key = self.take("id")[1]
                optional = self.accept("?")
                self.take("sym", ":")
                if key in (k for k, _ in keys):
                    self.fail(f"key {key} repeated")
                keys.append((key, optional))
                items.append(self.parse())
                if not self.accept(","):
                    break
            kind = "struct"
            kw.update(keys=tuple(keys), items=tuple(items))
        else:
            self.fail(f"unknown type {name}")
        end = self.take("sym", ">")[3]
        return Type(kind, self.text[start:end], **kw)


def parse_type(text: str) -> Type:
    return _TypeParser(text).parse_all()


def load_inventory(path=None) -> tuple[list[dict], str]:
    """The inventory rows (dicts by column name) and its schema hash: SHA-256 over
    "path<TAB>kind<TAB>presence<TAB>type<LF>" of every row (comments and the column-name row left out)."""
    lines = [ln.rstrip("\n").rstrip("\r") for ln in Path(path or INVENTORY).read_text(encoding="utf-8").splitlines()]
    lines = [ln for ln in lines if ln.strip() and not ln.startswith("#")]
    cols = lines[0].split("\t")
    rows = [dict(zip(cols, ln.split("\t"))) for ln in lines[1:]]
    h = hashlib.sha256()
    for r in rows:
        h.update(("\t".join(r.get(c, "") for c in ("path", "kind", "presence", "type")) + "\n").encode())
    for r in rows:
        if r.get("kind") == "stored":
            r["parsed"] = parse_type(r["type"])
    return rows, h.hexdigest()


# ---------------------------------------------------------------- JSON (header, cfg) as logical values

def _json_logical(x):
    if isinstance(x, bool):
        return ("bool", x)
    if isinstance(x, float):
        return Float(struct.unpack("<Q", struct.pack("<d", x))[0])
    if isinstance(x, list):
        return ("[]", tuple(_json_logical(v) for v in x))
    if isinstance(x, tuple) and x and x[0] == "{}":
        return x
    return x                                              # int, str, None


def parse_json(text: str):
    """JSON text as a logical value: key order kept, floats by bits, true/false apart from 1/0."""
    def obj(pairs):
        return ("{}", tuple((k, _json_logical(v)) for k, v in pairs))
    return _json_logical(json.loads(text, object_pairs_hook=obj))


def _json_plain(x):
    """A logical JSON value back to plain Python (for display)."""
    if isinstance(x, tuple) and x and x[0] == "{}":
        return {k: _json_plain(v) for k, v in x[1]}
    if isinstance(x, tuple) and x and x[0] == "[]":
        return [_json_plain(v) for v in x[1]]
    if isinstance(x, tuple) and x and x[0] == "bool":
        return x[1]
    if isinstance(x, Float):
        return x.value
    return x


# ---------------------------------------------------------------- decoding one file

class Snapshot:
    """One decoded snapshot: header, {field: logical value} in the header's field order."""

    def __init__(self, path, rows: list[dict], schema_hash: str):
        self.path = str(path)
        try:
            header, arrays = zsfx.read(path)
        except Exception as e:                            # noqa: BLE001 - any read failure is "unreadable"
            raise Malformed(f"{path}: unreadable: {type(e).__name__}: {e}") from None
        self.header, self.arrays, self.consumed = header, arrays, set()
        self._check_header(rows, schema_hash)
        self._check_layout()
        types = {r["path"]: r["parsed"] for r in rows if r.get("kind") == "stored"}
        self.values = {}
        for f in header["fields"]:
            self.field = f
            try:
                self.values[f] = self.decode(types[f], f, 1)[0]
            except (IndexError, KeyError, TypeError, ValueError, StopIteration) as e:
                if isinstance(e, Malformed):
                    raise
                raise Malformed(f"{path}: field {f}: cannot decode: {type(e).__name__}: {e}") from None
        extra = sorted(set(arrays) - self.consumed)
        if extra:
            raise Malformed(f"{path}: column {extra[0]} is read by no field ({len(extra)} extra columns)")
        self.logical_header = {k: self._header_value(k) for k in HEADER_KEYS}

    # -- header

    def bad(self, column, why):
        raise Malformed(f"{self.path}: column {column}: {why}")

    def _check_header(self, rows, schema_hash):
        h, p = self.header, self.path
        if h.get("schema") != SCHEMA or h.get("schema_version") != SCHEMA_VERSION:
            raise Malformed(f"{p}: schema {h.get('schema')!r} version {h.get('schema_version')!r}, "
                            f"this comparator reads {SCHEMA!r} version {SCHEMA_VERSION}")
        missing = [k for k in HEADER_KEYS + ("arrays",) if k not in h]
        if missing:
            raise Malformed(f"{p}: header key {missing[0]} missing")
        import tickzero
        prev = tickzero.PREVIOUS_HASHES.get(h["schema_hash"])
        if h["schema_hash"] != schema_hash and (
                prev is None or set(tickzero.absent_in(h["schema_hash"])) & set(h.get("fields") or [])):
            raise Malformed(f"{p}: schema_hash {h['schema_hash']} is not the inventory's ({schema_hash}); "
                            "the file was written from another inventory (use --inventory)")
        fields = h["fields"]
        if not isinstance(fields, list) or not all(isinstance(f, str) for f in fields):
            raise Malformed(f"{p}: header fields is not a list of strings")
        stored = [r for r in rows if r.get("kind") == "stored"]
        order = {r["path"]: i for i, r in enumerate(stored)}
        for f in fields:
            if f not in order:
                raise Malformed(f"{p}: field {f} is not a stored field of the inventory")
        if [order[f] for f in fields] != sorted(order[f] for f in fields) or len(set(fields)) != len(fields):
            raise Malformed(f"{p}: header fields are not in inventory order (or repeat)")
        for r in stored:
            if r["presence"] == "always" and r["path"] not in fields:
                raise Malformed(f"{p}: field {r['path']} (presence always) missing")
        for k in ("events", "others"):
            if not isinstance(h[k], list) or not all(isinstance(x, str) for x in h[k]):
                raise Malformed(f"{p}: header {k} is not a list of strings")
        for k in ("map_sha256", "classes"):
            if not isinstance(h[k], dict):
                raise Malformed(f"{p}: header {k} is not an object")

    def _check_layout(self):
        size = Path(self.path).stat().st_size
        for name, e in self.header["arrays"].items():
            shape = e.get("shape")
            if not isinstance(shape, list) or len(shape) != 1:
                self.bad(name, f"shape {shape}, every column is 1-D")
            item = np.dtype(zsfx.DTYPES[e["dtype"]]).itemsize
            off, nbytes = e.get("offset"), e.get("nbytes")
            if not isinstance(off, int) or nbytes != shape[0] * item or off % 8 or off + nbytes > size:
                self.bad(name, f"layout offset {off} nbytes {nbytes} for {shape[0]} x {e['dtype']}")

    def _header_value(self, key):
        v = self.header[key]
        try:
            if key in JSON_TEXT_KEYS:
                if v is None and key == "strain":
                    return None
                if not isinstance(v, str):
                    raise Malformed(f"{self.path}: header {key} is not JSON text")
                return parse_json(v)
        except json.JSONDecodeError as e:
            raise Malformed(f"{self.path}: header {key} is not valid JSON: {e}") from None
        if key in ("map_sha256", "classes"):           # the writer sorts header keys: order is not state
            v = {k: v[k] for k in sorted(v)}
        return parse_json(json.dumps(v))

    # -- columns

    def column(self, name, dtype, n):
        if name not in self.arrays:
            self.bad(name, f"missing (field {self.field})")
        if name in self.consumed:
            self.bad(name, "read twice")
        self.consumed.add(name)
        got = self.header["arrays"][name]["dtype"]
        if got != dtype:
            self.bad(name, f"dtype {got}, expected {dtype}")
        a = self.arrays[name]
        if a.shape[0] != n:
            self.bad(name, f"length {a.shape[0]}, expected {n}")
        if dtype == "|b1":
            u = a.view(np.uint8)
            if n and u.max() > 1:
                self.bad(name, f"boolean value {int(u.max())} at [{int(np.argmax(u > 1))}]")
            return u.astype(bool)
        return a

    def offsets(self, name, n):
        o = self.column(name, "<i8", n + 1)
        if o[0] != 0:
            self.bad(name, f"offsets start at {int(o[0])}, not 0")
        if n and np.any(np.diff(o) < 0):
            self.bad(name, f"offsets decrease at [{int(np.argmax(np.diff(o) < 0)) + 1}]")
        return o

    # -- decoding: decode(t, P, n) returns the n items of type t stored at name P

    def decode(self, t: Type, P: str, n: int) -> list:
        k = t.kind
        if k == "bool":
            return self.column(P + "#v", "|b1", n).tolist()
        if k == "int":
            return self.column(P + "#v", "<i8", n).tolist()
        if k == "float":
            return [Float(b) for b in self.column(P + "#v", "<f8", n).view("<u8").tolist()]
        if k == "np":
            a = self.column(P + "#v", t.dtype, n)
            if a.dtype.kind == "f":
                return [Float(b, a.dtype.itemsize * 8) for b in _bits(a).tolist()]
            return a.tolist()
        if k in ("str", "cfg"):
            strs = self.strings(P, n)
            if k == "str":
                return strs
            out = []
            for s in strs:
                try:
                    out.append(parse_json(s))
                except json.JSONDecodeError as e:
                    self.bad(P + "#b", f"config is not valid JSON: {e}")
            return out
        if k == "rng":
            a = self.column(P + "#v", "<u8", 6 * n).reshape(n, 6)
            if n and (np.any(a[:, 4] > 1) or np.any(a[:, 5] >> np.uint64(32)) or np.any((a[:, 3] & np.uint64(1)) == 0)):
                self.bad(P + "#v", "not a PCG64 state (has_uint32 0/1, uinteger 32-bit, inc odd)")
            return [tuple(r) for r in a.tolist()]
        if k == "nd":
            s = self.column(P + "#s", "<i8", n * t.rank).reshape(n, t.rank)
            if s.size and s.min() < 0:
                self.bad(P + "#s", "negative extent")
            sizes = np.prod(s, axis=1, dtype=np.int64) if t.rank else np.ones(n, np.int64)
            ends = np.cumsum(sizes)
            v = self.column(P + "#v", t.dtype, int(ends[-1]) if n else 0)
            starts = ends - sizes
            return [ND(v[a:b].reshape(shape)) for a, b, shape in zip(starts.tolist(), ends.tolist(), s.tolist())]
        if k == "arr":
            o = self.offsets(P + "#o", n)
            v = self.column(P + "#v", t.dtype, int(o[-1]))
            return [ND(v[a:b]) for a, b in zip(o[:-1].tolist(), o[1:].tolist())]
        if k == "opt":
            m = self.column(P + "#m", "|b1", n)
            inner = iter(self.decode(t.items[0], P + "?", int(m.sum())))
            return [next(inner) if present else None for present in m.tolist()]
        if k in ("list", "set"):
            o = self.offsets(P + "#o", n)
            el = self.decode(t.items[0], P + "[]", int(o[-1]))
            out = [el[a:b] for a, b in zip(o[:-1].tolist(), o[1:].tolist())]
            if k == "set":
                for i, members in enumerate(out):
                    self._check_sorted(P, i, members)
            return out
        if k == "tuple":
            cols = [self.decode(ti, f"{P}[{i}]", n) for i, ti in enumerate(t.items)]
            return list(zip(*cols)) if cols else [()] * n
        if k == "dict":
            o = self.offsets(P + "#o", n)
            m = int(o[-1])
            keys = self.decode(t.items[0], P + "<k>", m)
            vals = self.decode(t.items[1], P + "<v>", m)
            out = []
            for a, b in zip(o[:-1].tolist(), o[1:].tolist()):
                ks = keys[a:b]
                if len(set(ks)) != len(ks):
                    self.bad(P + "<k>", f"repeated key in item {len(out)}")
                out.append(list(zip(ks, vals[a:b])))
            return out
        if k == "struct":
            out = [{} for _ in range(n)]
            for (key, optional), kt in zip(t.keys, t.items):
                name = f"{P}{{{key}}}"
                if optional:
                    present = self.column(name + "#p", "|b1", n)
                    vals = iter(self.decode(kt, name, int(present.sum())))
                    for d, p in zip(out, present.tolist()):
                        if p:
                            d[key] = next(vals)
                else:
                    for d, v in zip(out, self.decode(kt, name, n)):
                        d[key] = v
            return out
        if k == "union":
            tags = self.column(P + "#t", "|u1", n)
            if n and tags.max() >= len(t.items):
                self.bad(P + "#t", f"union tag {int(tags.max())} at [{int(np.argmax(tags >= len(t.items)))}], "
                                   f"only {len(t.items)} variants")
            variants = [iter(self.decode(vt, f"{P}|{i}", int((tags == i).sum()))) for i, vt in enumerate(t.items)]
            return [(tag, next(variants[tag])) for tag in tags.tolist()]
        raise AssertionError(k)

    def strings(self, P, n):
        o = self.offsets(P + "#o", n)
        buf = self.column(P + "#b", "|u1", int(o[-1])).tobytes()
        out = []
        for a, b in zip(o[:-1].tolist(), o[1:].tolist()):
            try:
                out.append(buf[a:b].decode("utf-8"))
            except UnicodeDecodeError as e:
                self.bad(P + "#b", f"item {len(out)} is not UTF-8: {e}")
        return out

    def _check_sorted(self, P, i, members):
        """Set members must be strictly increasing: numbers by value, tuples element by element, strings."""
        try:
            keys = [_order_key(m) for m in members]
        except TypeError:                                 # members with no defined order: only no repeats
            if len(set(members)) != len(members):
                self.bad(P + "[]", f"set {i} has repeated members")
            return
        for j in range(1, len(keys)):
            if not keys[j - 1] < keys[j]:
                self.bad(P + "[]", f"set {i} not strictly sorted at member {j}: {members[j - 1]!r}, {members[j]!r}")


def _order_key(v):
    if isinstance(v, bool):
        return (0, int(v))
    if isinstance(v, int):
        return (0, v)
    if isinstance(v, Float):
        return (0, v.value)
    if isinstance(v, tuple):
        return (1, tuple(_order_key(x) for x in v))
    if isinstance(v, str):
        return (2, v)
    raise TypeError(type(v).__name__)


# ---------------------------------------------------------------- inventory rules and header consistency (warnings)

def consistency_warnings(snap: Snapshot) -> list[str]:
    """The header against the fields it restates: seed = sim.seed, tick 0, config_after = sim.cfg."""
    h, v, out = snap.header, snap.values, []
    if "sim.seed" in v and h["seed"] != v["sim.seed"]:
        out.append(f"{snap.path}: header seed {h['seed']} but sim.seed {v['sim.seed']}")
    if h["tick"] != 0:
        out.append(f"{snap.path}: header tick {h['tick']}, a tick-zero snapshot has 0")
    n, first = json_diff(snap.logical_header["config_after"], v["sim.cfg"], []) if "sim.cfg" in v else (0, None)
    if n:
        steps, _, x, y = first
        out.append(f"{snap.path}: header config_after differs from sim.cfg at {fmt_loc('cfg', steps)}: "
                   f"{show(None, x)} vs {show(None, y)}")
    return out


def _length(v):
    if isinstance(v, ND):
        return v.arr.shape[0] if v.arr.ndim else None
    return len(v) if isinstance(v, (list, tuple)) else None


def rule_warnings(snap: Snapshot, rows: list[dict]) -> list[str]:
    """Check each present field's `shape` (extents by other fields) and `ref` (ids in range or sentinels)."""
    out, vals = [], snap.values

    def extent(term):
        if term.startswith("#"):
            return _length(vals[term[1:]]) if term[1:] in vals else None
        prod = 1
        for f in term.split("*"):
            x = int(f) if f.isdigit() else vals.get(f)
            if not isinstance(x, int):
                return None
            prod *= x
        return prod

    for r in rows:
        f = r["path"]
        if r.get("kind") != "stored" or f not in vals:
            continue
        v = vals[f]
        shape = (r.get("shape") or "").strip()
        if shape and v is not None:
            want = [extent(e.strip()) for e in shape.strip("[]").split(",")]
            if None not in want:
                got = list(v.arr.shape) if isinstance(v, ND) else [_length(v)]
                if got != want:
                    out.append(f"{snap.path}: {f}: shape {got}, inventory says {shape} = {want}")
        ref = (r.get("ref") or "").strip()
        if ref:
            what, *sentinels = [x.strip() for x in ref.split(",")]
            src = REF_COUNTS.get(what, "")
            count = (_length(vals[src[1:]]) if src[1:] in vals else None) if src.startswith("#") else vals.get(src)
            if isinstance(count, int):
                bad = _first_bad_ref(v, count, {int(s) for s in sentinels})
                if bad is not None:
                    out.append(f"{snap.path}: {f}: value {bad} is not a {what} id (0..{count - 1})"
                               + (f" or one of {', '.join(sentinels)}" if sentinels else ""))
    return out


def _first_bad_ref(v, count, sentinels):
    if isinstance(v, ND) and v.arr.dtype.kind in "iu":
        a = v.arr.reshape(-1)
        bad = (a < 0) | (a >= count)
        if sentinels:
            bad &= ~np.isin(a, list(sentinels))
        return int(a[np.argmax(bad)]) if bad.any() else None
    if isinstance(v, bool) or v is None or isinstance(v, (str, Float, ND)):
        return None
    if isinstance(v, int):
        return None if 0 <= v < count or v in sentinels else v
    items = v.values() if isinstance(v, dict) else v
    for x in items:
        b = _first_bad_ref(x, count, sentinels)
        if b is not None:
            return b
    return None


# ---------------------------------------------------------------- comparing logical values

def diff(t: Type, a, b, loc: list) -> tuple[int, tuple | None]:
    """How many elements of a and b (logical values of type t) differ, and the first difference as
    (location steps, type there, value in a, value in b). Equal subtrees are skipped with ==."""
    if a == b:
        return 0, None
    k = t.kind
    if k == "cfg":
        return json_diff(a, b, loc)
    if k in ("nd", "arr"):
        x, y = a.arr, b.arr
        if x.shape != y.shape or x.dtype != y.dtype:
            return 1, (loc, t, a, b)
        mask = _bits(x) != _bits(y)
        idx = np.unravel_index(int(np.argmax(mask)), x.shape)
        el = Type("np", "element", dtype=x.dtype.str)
        return int(mask.sum()), (loc + [("nd", tuple(int(i) for i in idx))], el,
                                 _scalar(x.dtype, x[idx]), _scalar(y.dtype, y[idx]))
    if k == "opt":
        if a is None or b is None:
            return 1, (loc, t, a, b)
        return diff(t.items[0], a, b, loc)
    if k == "union":
        if a[0] != b[0]:
            return 1, (loc, t, a, b)
        return diff(t.items[a[0]], a[1], b[1], loc)
    if k == "list":
        vt = t.items[0]
        return _diff_pairs(list(enumerate(a)), list(enumerate(b)), loc, "idx", lambda x, y, at: diff(vt, x, y, at), vt)
    if k == "tuple":
        n, first = 0, None
        for i, (ti, x, y) in enumerate(zip(t.items, a, b)):
            c, f = diff(ti, x, y, loc + [("idx", i)])
            n, first = n + c, first or f
        return n, first
    if k == "set":
        sb, sa = set(b), set(a)
        only_a = [m for m in a if m not in sb]
        only_b = [m for m in b if m not in sa]
        if not only_a and not only_b:                     # same members, another order (cannot be: sorted)
            return 1, (loc, t, a, b)
        m = only_a[0] if only_a else only_b[0]
        return len(only_a) + len(only_b), (loc + [("member", m)], t.items[0],
                                           m if only_a else MISSING, MISSING if only_a else m)
    if k == "dict":
        vt = t.items[1]
        return _diff_pairs(a, b, loc, "key", lambda x, y, at: diff(vt, x, y, at), vt)
    if k == "struct":
        n, first = 0, None
        step = "attr" if t.cls else "fld"
        for (key, _), kt in zip(t.keys, t.items):
            x, y = a.get(key, MISSING), b.get(key, MISSING)
            if x is MISSING or y is MISSING:
                c, f = (0, None) if x is y else (1, (loc + [(step, key)], kt, x, y))
            else:
                c, f = diff(kt, x, y, loc + [(step, key)])
            n, first = n + c, first or f
        return n, first
    return 1, (loc, t, a, b)                              # bool int float str np rng


def _diff_pairs(a: list, b: list, loc, step, sub, vt=None):
    """Compare (key, value) lists: values matched by key (dict keys, or list positions) and compared with
    sub(x, y, loc); a key on one side only counts once. Only when nothing else differs is a different
    insertion order reported (counting the positions whose keys differ). vt: the values' type, for display."""
    da, db = dict(a), dict(b)
    n, first = 0, None
    for key, x in a:
        c, f = sub(x, db[key], loc + [(step, key)]) if key in db else (1, (loc + [(step, key)], vt, x, MISSING))
        n, first = n + c, first or f
    for key, y in b:
        if key not in da:
            n, first = n + 1, first or (loc + [(step, key)], vt, MISSING, y)
    if n == 0:
        moved = [i for i, (p, q) in enumerate(zip(a, b)) if p[0] != q[0]]
        i = moved[0]
        n, first = len(moved), (loc + [("pos", i)], None, _Raw(f"key {_short(a[i][0])}"), _Raw(f"key {_short(b[i][0])}"))
    return n, first


def json_diff(a, b, loc):
    """Differences between two logical JSON values (objects by key, then key order; arrays by position)."""
    if a == b:                                            # exact: booleans are wrapped, floats are bits
        return 0, None
    if isinstance(a, tuple) and isinstance(b, tuple) and a and b and a[0] == b[0] and a[0] in ("{}", "[]"):
        if a[0] == "{}":
            return _diff_pairs(list(a[1]), list(b[1]), loc, "jkey", json_diff)
        return _diff_pairs(list(enumerate(a[1])), list(enumerate(b[1])), loc, "jidx", json_diff)
    return 1, (loc, None, a, b)


# ---------------------------------------------------------------- display

def fmt_loc(base: str, steps: list) -> str:
    s = base
    for kind, v in steps:
        if kind == "idx":
            s += f"[{v}]"
        elif kind == "nd":
            s += "[" + ",".join(map(str, v)) + "]"
        elif kind == "key":
            s += f"<key {_short(v)}>"
        elif kind == "member":
            s += f"<member {_short(v)}>"
        elif kind == "pos":
            s += f"<position {v}>"
        elif kind == "attr":
            s += f".{v}"
        elif kind == "fld":
            s += f"{{{v}}}"
        elif kind == "jkey":
            s += f".{v}"
        elif kind == "jidx":
            s += f"[{v}]"
    return s


def _short(v, limit=60) -> str:
    s = repr(_plain(v))
    return s if len(s) <= limit else s[:limit - 3] + "..."


class _Raw(str):
    """Display text that is shown as it is (not quoted)."""
    def __repr__(self):
        return str(self)


def _plain(v):
    """A typed logical value as something readable: structs as dicts, arrays and floats by their repr."""
    if isinstance(v, dict):
        return {k: _plain(x) for k, x in v.items()}
    if isinstance(v, tuple):
        return tuple(_plain(x) for x in v)
    if isinstance(v, list):
        return [_plain(x) for x in v]
    return v


def show(t: Type | None, v, limit=160) -> str:
    """A value for a report line; t is its type, or None for a JSON value (header, cfg)."""
    if v is MISSING:
        return "(absent)"
    if isinstance(v, _Raw):
        return v
    if t is None:
        p = _json_plain(v)
        s = json.dumps(p) if isinstance(p, (dict, list, str)) else repr(p)
    elif t.kind == "union":
        return f"{show(t.items[v[0]], v[1], limit)} (as {t.items[v[0]].text})"
    elif t.kind == "opt" and v is None:
        s = "None (absent)"
    else:
        s = repr(_plain(v))
    return s if len(s) <= limit else s[:limit - 3] + "..."


def _show_pair(t, x, y, limit=160) -> dict:
    """{"a", "b"} for a report line; two long strings are shown from a little before where they part."""
    if isinstance(x, str) and isinstance(y, str) and not isinstance(x, _Raw) and max(len(x), len(y)) > limit // 2:
        i = next((j for j, (p, q) in enumerate(zip(x, y)) if p != q), min(len(x), len(y)))
        cut = max(0, i - 20)
        if cut:
            return {"a": f"(from char {cut}) {x[cut:cut + limit // 2]!r}", "b": f"(from char {cut}) {y[cut:cut + limit // 2]!r}"}
        return {"a": repr(x[:limit // 2]), "b": repr(y[:limit // 2])}
    return {"a": show(t, x, limit), "b": show(t, y, limit)}


# ---------------------------------------------------------------- digest

def _canon(v, out: list):
    """Append a canonical byte form of a logical value (types tagged, lengths prefixed)."""
    if v is None:
        out.append(b"n")
    elif v is True or v is False:
        out.append(b"t" if v else b"f")
    elif isinstance(v, int):
        out.append(b"i%d;" % v)
    elif isinstance(v, str):
        e = v.encode("utf-8")
        out.append(b"s%d:" % len(e))
        out.append(e)
    elif isinstance(v, Float):
        out.append(b"F%d:%x;" % (v.width, v.bits))
    elif isinstance(v, ND):
        a = v.arr
        out.append(f"a{a.dtype.str}{list(a.shape)}:".encode())
        out.append(np.ascontiguousarray(a, a.dtype.newbyteorder("<")).tobytes())
    elif isinstance(v, tuple):
        out.append(b"(%d:" % len(v))
        for x in v:
            _canon(x, out)
        out.append(b")")
    elif isinstance(v, list):
        out.append(b"[%d:" % len(v))
        for x in v:
            _canon(x, out)
        out.append(b"]")
    elif isinstance(v, dict):
        out.append(b"{%d:" % len(v))
        for k, x in v.items():
            _canon(k, out)
            _canon(x, out)
        out.append(b"}")
    else:
        raise TypeError(f"no canonical form for {type(v).__name__}")


def digest(snap: Snapshot) -> str:
    h = hashlib.sha256(b"zsfx tickzero logical digest 1\n")
    for k in HEADER_KEYS:
        out = [k.encode(), b"="]
        _canon(snap.logical_header[k], out)
        h.update(b"".join(out))
    for f in snap.header["fields"]:
        out = [b"field ", f.encode(), b"="]
        _canon(snap.values[f], out)
        h.update(b"".join(out))
    return h.hexdigest()


# ---------------------------------------------------------------- the comparison

def _entity(row: dict, steps: list, snap: Snapshot) -> str | None:
    """Which person / zombie slot / building / ... the first index of the location is, from the inventory shape."""
    shape = (row.get("shape") or "").strip()
    first = shape.strip("[]").split(",")[0].strip() if shape else ""
    what = ENTITIES.get(first)
    if not what or not steps or steps[0][0] not in ("idx", "nd"):
        return None
    i = steps[0][1][0] if steps[0][0] == "nd" else steps[0][1]
    s = f"{what} {i}"
    if what == "person":
        first_names, last_names = snap.values.get("sim.H.first"), snap.values.get("sim.H.last")
        name = [x[i] for x in (first_names, last_names) if isinstance(x, list) and 0 <= i < len(x)]
        if name:
            s += ", " + " ".join(name)
    return s


# Left out by --ignore-c4a: who learns what, how and from whom became the Rust engine's own in C4a
# (docs/engine-phase3-c4a.md): the evidence fields, the typed ties, family groups by kinship rather
# than address, the official word only through a channel. The comparisons of earlier stages keep
# exact equality everywhere else.
# the family group's bookkeeping only (groups, ids, join times): the rest of sim.social (trust,
# door-holding, ...) is still compared
C4A_IGNORE = ("sim.ties", "sim.aware_how", "sim.aware_from", "sim.evac_how", "sim.evac_from", "sim.cordon_how",
              "sim.cordon_from", "sim.H.aware", "sim.H.aware_tick", "sim.H.heard_evac", "sim.cordon_heard",
              "sim.H.action", "sim.H.group", "sim.H.decide_now", "sim.H.fear", "sim.social.groups",
              "sim.social.next_gid", "sim.social.joined", "sim.log", "sim.know")
IGNORED_EVENTS = ("aware", "group_formed", "group_join")


def _drop_ignored(k, v, ignore):
    """The header's field list or event lines without the ignored ones (any nesting of lists)."""
    if isinstance(v, (list, tuple)):
        return [_drop_ignored(k, x, ignore) for x in v if not _ignored(k, x, ignore)]
    return v


def _ignored(k, x, ignore) -> bool:
    if not isinstance(x, str):
        return False
    if k == "fields":
        return any(x == p or x.startswith(p + ".") for p in ignore)
    return any(f'"k":"{e}"' in x for e in IGNORED_EVENTS)


def compare(path_a, path_b, inventory=None, max_fields=None, ignore=()) -> dict:
    """Compare two snapshots. Returns {"identical", "digest_a", "digest_b", "header_diffs", "field_diffs",
    "n_fields", "n_field_diffs", "warnings"}; field_diffs holds at most max_fields entries (None: all).
    Raises Malformed for an unreadable or malformed file."""
    rows, schema_hash = load_inventory(inventory)
    by_path = {r["path"]: r for r in rows}
    a = Snapshot(path_a, rows, schema_hash)
    b = Snapshot(path_b, rows, schema_hash)
    warnings = [w for s in (a, b) for w in rule_warnings(s, rows) + consistency_warnings(s)]

    header_diffs = []
    for k in HEADER_KEYS:
        ha, hb = a.logical_header[k], b.logical_header[k]
        if ignore and k in ("fields", "events"):
            ha, hb = _drop_ignored(k, ha, ignore), _drop_ignored(k, hb, ignore)
        n, first = json_diff(ha, hb, [])
        if n:
            steps, _, x, y = first
            header_diffs.append({"key": k, "where": fmt_loc(k, steps), **_show_pair(None, x, y), "n_diff": n})

    names = list(a.header["fields"]) + [f for f in b.header["fields"] if f not in a.values]
    # --ignore: fields left out of the comparison (and of the header's field list and events)
    skip = lambda f: any(f == p or f.startswith(p + ".") or f.startswith(p + "<") for p in ignore)  # noqa: E731
    names = [f for f in names if not skip(f)]
    field_diffs, n_differ = [], 0
    for f in names:
        t = by_path[f]["parsed"]
        if f not in a.values or f not in b.values:
            n, first = 1, ([], t, a.values.get(f, MISSING), b.values.get(f, MISSING))
            if f not in a.values:
                first = ([], t, MISSING, b.values[f])
        else:
            n, first = diff(t, a.values[f], b.values[f], [])
        if not n:
            continue
        n_differ += 1
        if max_fields is not None and len(field_diffs) >= max_fields:
            continue
        steps, ft, x, y = first
        field_diffs.append({"path": f, "where": fmt_loc(f, steps), "entity": _entity(by_path[f], steps, a),
                            **_show_pair(ft, x, y), "n_diff": n})

    da, db = digest(a), digest(b)
    identical = not header_diffs and not n_differ
    if identical and da != db:                             # cannot happen: equal values have equal canonical bytes
        warnings.append("logical values compare equal but the digests differ (comparator bug)")
    return {"identical": identical, "digest_a": da, "digest_b": db, "header_diffs": header_diffs,
            "field_diffs": field_diffs, "n_fields": len(names), "n_field_diffs": n_differ, "warnings": warnings}


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("a", help="first snapshot (.zsfx)")
    ap.add_argument("b", help="second snapshot (.zsfx)")
    ap.add_argument("--inventory", default=None, help=f"state inventory (default {INVENTORY})")
    ap.add_argument("--ignore-c4a", action="store_true", help="leave out the awareness path (C4A_IGNORE)")
    ap.add_argument("--max", type=int, default=20, help="report at most this many differing fields (default 20)")
    ap.add_argument("--json", default=None, help="also write the report as JSON here")
    args = ap.parse_args(argv)
    t0 = time.perf_counter()
    try:
        r = compare(args.a, args.b, args.inventory, max_fields=args.max, ignore=C4A_IGNORE if args.ignore_c4a else ())
    except Malformed as e:
        print(f"MALFORMED: {e}", file=sys.stderr)
        return 2
    except (OSError, ValueError) as e:                     # an unreadable inventory, a bad type string
        print(f"ERROR: {e}", file=sys.stderr)
        return 2
    print(f"A {args.a}: digest {r['digest_a']}")
    print(f"B {args.b}: digest {r['digest_b']}")
    for w in r["warnings"]:
        print(f"warning: {w}")
    for h in r["header_diffs"]:
        print(f"header {h['where']}: A={h['a']} B={h['b']}" + (f"  ({h['n_diff']} differences)" if h["n_diff"] > 1 else ""))
    for d in r["field_diffs"]:
        ent = f" ({d['entity']})" if d["entity"] else ""
        print(f"{d['where']}{ent}: A={d['a']} B={d['b']}  [{d['n_diff']} element{'s' if d['n_diff'] != 1 else ''} "
              f"of {d['path']} differ{'s' if d['n_diff'] == 1 else ''}]")
    if r["n_field_diffs"] > len(r["field_diffs"]):
        print(f"... and {r['n_field_diffs'] - len(r['field_diffs'])} more differing fields (--max {args.max})")
    if args.json:
        Path(args.json).write_text(json.dumps(r, indent=1) + "\n")
    dt = time.perf_counter() - t0
    if r["identical"]:
        print(f"IDENTICAL: {r['n_fields']} fields, digest {r['digest_a']}  ({dt:.1f} s)")
        return 0
    print(f"DIFFERENT: {r['n_field_diffs']} of {r['n_fields']} fields, {len(r['header_diffs'])} header keys  ({dt:.1f} s)")
    return 1


if __name__ == "__main__":
    sys.exit(main())
