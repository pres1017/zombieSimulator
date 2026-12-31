"""The inventory of the simulation's state (schema "tickzero") and the grammar of its types.

A state file is the whole simulation written as a .zsfx file: every stored field is a handful of flat
little-endian arrays, laid out by the field's declared type. The inventory
(tools/phase3/state_inventory.tsv) declares each field once: its type, how it is kept (stored,
rebuilt, transient, alias, object) and why. gen_rust_state.py turns it into the Rust types; Rust reads
and writes the files (rust/sim-core/src/state/). The format is described in
docs/phase3-fixture-format.md ("tickzero"). The types carry the names that the old Python simulation
gave them. (The Python that read and wrote these files, this module's other half, went with that
simulation: it is in the history up to 240028c.)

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

import hashlib
from pathlib import Path

SCHEMA = "tickzero"
SCHEMA_VERSION = 1
ROOT = Path(__file__).resolve().parents[2]
INVENTORY = Path(__file__).resolve().with_name("state_inventory.tsv")

DTYPES = {"b1", "i1", "i2", "i4", "i8", "u1", "u2", "u4", "u8", "f4", "f8"}   # little-endian, as NumPy names them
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


def schema_hash(fields: list[Field]) -> str:
    """What a reader must agree on: each field's path, kind, presence and type (and alias targets)."""
    h = hashlib.sha256()
    for f in fields:
        h.update(f"{f.path}\t{f.kind}\t{f.presence}\t{f.type}\n".encode())
    return h.hexdigest()
