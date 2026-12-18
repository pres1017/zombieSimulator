"""Generate the Rust tick-zero state types from the inventory (Phase 3, Milestone B1).

    python tools/phase3/gen_rust_state.py            # write rust/sim-core/src/state/generated.rs
    python tools/phase3/gen_rust_state.py --check    # CI: fail if the file is not what the inventory gives

One Rust struct per engine object (Sim, World, Humans, ...), one field per stored attribute, typed by
the inventory's `type` column (tools/phase3/tickzero.py has the grammar): `nd<i4,1>` is `Nd<i32, 1>`,
`dict<int,set<int>>` is `Dict<i64, Set<i64>>`, a record is a struct of its own, a union an enum. A field
or object present only in some constructor branches (presence `cond:`) is an `Option`. Alias, rebuilt
and transient fields have no Rust field: aliases are tied by the engine that loads the state, the
others are rebuilt (see the inventory's `init`). The inventory's `shape` and `ref` columns become
checks (`check_rules`), and its schema hash a constant the reader compares with the file's.
"""
from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import tickzero as tz  # noqa: E402

OUT = tz.ROOT / "rust" / "sim-core" / "src" / "state" / "generated.rs"
PRIM = {"b1": "bool", "i1": "i8", "i2": "i16", "i4": "i32", "i8": "i64", "u1": "u8", "u2": "u16", "u4": "u32",
        "u8": "u64", "f4": "f32", "f8": "f64"}
KEYWORDS = {"as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn", "for", "if", "impl",
            "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static",
            "struct", "super", "trait", "true", "type", "unsafe", "use", "where", "while", "async", "await", "dyn",
            "abstract", "become", "box", "do", "final", "macro", "override", "priv", "typeof", "unsized", "virtual",
            "yield", "try", "gen"}
REF_COUNT = {"building": "sim.world.n_b", "person": "sim.H.n", "zslot": "sim.Z.cap", "vehicle": "sim.V.n",
             "node": "sim.world.n_nodes", "edge": "sim.world.n_edges", "household": "#sim.H.hh_members"}


def ident(name: str) -> str:
    if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name):
        raise SystemExit(f"{name!r} is not usable as a Rust name")
    return f"r#{name}" if name in KEYWORDS else name


def camel(s: str) -> str:
    return "".join(p[:1].upper() + p[1:] for p in re.split(r"[^A-Za-z0-9]+", s) if p)


class Gen:
    def __init__(self, fields):
        self.fields = fields
        self.by_path = {f.path: f for f in fields}
        self.types: dict[str, str] = {}       # type string -> generated Rust name
        self.items: list[str] = []            # generated records and unions
        self.taken: set[str] = set()

    def name(self, base: str) -> str:
        n, i = base, 2
        while n in self.taken:
            n, i = f"{base}{i}", i + 1
        self.taken.add(n)
        return n

    def rt(self, t: tz.T, base: str) -> str:
        n = t.name
        if n in ("bool", "int", "float", "str"):
            return {"bool": "bool", "int": "i64", "float": "f64", "str": "String"}[n]
        if n.startswith("np."):
            return PRIM[n[3:]]
        if n == "cfg":
            return "Cfg"
        if n == "rng":
            return "Pcg64"
        if n == "nd":
            return f"Nd<{PRIM[t.args[0]]}, {t.args[1]}>"
        if n == "arr":
            return f"PyArr<{PRIM[tz.ARR_CODES[t.args[0]]]}>"
        if n == "opt":
            return f"Option<{self.rt(t.args[0], base)}>"
        if n in ("list", "vtuple"):
            return f"Vec<{self.rt(t.args[0], base + 'Item')}>"
        if n == "deque":
            return f"VecDeque<{self.rt(t.args[0], base + 'Item')}>"
        if n in ("set", "frozenset"):
            return f"Set<{self.rt(t.args[0], base + 'Item')}>"
        if n in ("dict", "odict"):
            return f"Dict<{self.rt(t.args[0], base + 'Key')}, {self.rt(t.args[1], base + 'Val')}>"
        if n == "tuple":
            return "(" + "".join(self.rt(a, f"{base}{i}") + ", " for i, a in enumerate(t.args)).rstrip() + ")"
        if n in ("struct", "inst"):
            return self.record(t, base)
        if n == "union":
            return self.union(t, base)
        raise SystemExit(f"no Rust type for {t}")

    def record(self, t: tz.T, base: str) -> str:
        key = str(t)
        if key in self.types:
            return self.types[key]
        name = self.name(camel(t.cls.rpartition(".")[2]) if t.name == "inst" else base)
        self.types[key] = name
        rows = []
        for k, a in zip(t.keys, t.args):
            opt = k.endswith("?")
            k = k.rstrip("?")
            ty = self.rt(a, name + camel(k))
            rows.append((k, ident(k), ty, opt))
        what = f"`{t.cls}` object" if t.name == "inst" else "record (a dict with these keys)"
        out = [f"/// A {what}: `{key[:150]}{'...' if len(key) > 150 else ''}`",
               "#[derive(Debug, Clone, PartialEq)]", f"pub struct {name} {{"]
        out += [f"    pub {r}: {f'Option<{ty}>' if opt else ty}," for k, r, ty, opt in rows]
        out += ["}", "", f"impl Codec for {name} {{",
                "    fn decode(c: &mut Cols, p: &str, n: usize) -> Result<Vec<Self>> {"]
        for i, (k, r, ty, opt) in enumerate(rows):
            out.append(f'        let mut f{i} = decode_key::<{ty}>(c, p, "{k}", n, {str(opt).lower()})?.into_iter();')
        out.append(f"        Ok((0..n).map(|_| {name} {{")
        for i, (k, r, ty, opt) in enumerate(rows):
            out.append(f"            {r}: f{i}.next().unwrap(){'' if opt else '.unwrap()'},")
        out += ["        }).collect())", "    }", "", "    fn encode(items: &[&Self], o: &mut Out, p: &str) {"]
        for k, r, ty, opt in rows:
            get = f"x.{r}.as_ref()" if opt else f"Some(&x.{r})"
            out.append(f'        encode_key::<{ty}>(items.iter().map(|x| {get}).collect(), o, p, "{k}", {str(opt).lower()});')
        out += ["    }", "}", ""]
        self.items.append("\n".join(out))
        return name

    def union(self, t: tz.T, base: str) -> str:
        key = str(t)
        if key in self.types:
            return self.types[key]
        name = self.name(base + "Union")
        self.types[key] = name
        tys = [self.rt(a, f"{name}V{i}") for i, a in enumerate(t.args)]
        k = len(tys)
        out = [f"/// One of: `{key[:150]}`", "#[derive(Debug, Clone, PartialEq)]", f"pub enum {name} {{"]
        out += [f"    V{i}({ty})," for i, ty in enumerate(tys)]
        out += ["}", "", f"impl Codec for {name} {{",
                "    fn decode(c: &mut Cols, p: &str, n: usize) -> Result<Vec<Self>> {",
                f"        let tags = decode_tags(c, p, n, {k})?;"]
        for i, ty in enumerate(tys):
            out.append(f'        let mut v{i} = <{ty}>::decode(c, &format!("{{p}}|{i}"), '
                       f"tags.iter().filter(|&&g| g == {i}).count())?.into_iter();")
        out.append("        Ok(tags.iter().map(|&g| match g {")
        for i in range(k):
            out.append(f"            {i} => {name}::V{i}(v{i}.next().unwrap()),")
        out += ["            _ => unreachable!(),", "        }).collect())", "    }", "",
                "    fn encode(items: &[&Self], o: &mut Out, p: &str) {",
                f'        o.put(format!("{{p}}#t"), items.iter().map(|x| match x {{ '
                + " ".join(f"{name}::V{i}(_) => {i}u8," for i in range(k)) + " }).collect::<Vec<u8>>());"]
        for i, ty in enumerate(tys):
            out.append(f"        let v{i}: Vec<&{ty}> = items.iter().filter_map(|x| match x {{ {name}::V{i}(v) => Some(v), "
                       f"#[allow(unreachable_patterns)] _ => None }}).collect();")
            out.append(f'        <{ty}>::encode(&v{i}, o, &format!("{{p}}|{i}"));')
        out += ["    }", "}", ""]
        self.items.append("\n".join(out))
        return name

    # ------------------------------------------------------------------ owners
    def owners(self):
        """The engine objects and their direct fields, in inventory order."""
        objs = {"sim": "zombiesim.sim.Sim"}
        objs.update({f.path: f.type[4:-1] for f in self.fields if f.kind == "object"})
        kids = {p: [] for p in objs}
        for f in self.fields:
            parent = f.path.rpartition(".")[0]
            if parent in kids:
                kids[parent].append(f)
        return objs, kids

    def generate(self) -> str:
        objs, kids = self.owners()
        sig_name: dict[tuple, str] = {}
        struct_of: dict[str, str] = {}
        bodies = []
        for p in reversed(list(objs)):        # children first, so their struct names exist
            sig = (objs[p], tuple((f.path.rpartition(".")[2], f.kind, f.presence, f.type) for f in kids[p]))
            if sig in sig_name:
                struct_of[p] = sig_name[sig]
                continue
            name = self.name(objs[p].rpartition(".")[2])
            sig_name[sig] = struct_of[p] = name
            bodies.append(self.owner(p, name, objs[p], kids[p], struct_of))
        head = HEADER.format(hash=tz.schema_hash(self.fields), version=tz.SCHEMA_VERSION)
        consts = ["/// The stored fields, in inventory order: (path, always present).",
                  "pub const STORED: &[(&str, bool)] = &["]
        consts += [f'    ("{f.path}", {str(f.presence == "always").lower()}),' for f in self.fields if f.kind == "stored"]
        consts += ["];", "", "/// The fields kept some other way: (path, kind, always present). Objects are listed with their class.",
                   "pub const OTHERS: &[(&str, &str, bool)] = &["]
        consts += [f'    ("{f.path}", "{f.kind}", {str(f.presence == "always").lower()}),'
                   for f in self.fields if f.kind != "stored"]
        consts += ["];", "", "/// The engine objects: (path, Python class).", "pub const OBJECTS: &[(&str, &str)] = &["]
        consts += [f'    ("{p}", "{c}"),' for p, c in objs.items()]
        consts += ["];", ""]
        tz.check_previous(self.fields)
        consts += ["/// Earlier inventories whose files are still read: (schema hash, fields that inventory did not",
                   "/// store; a file with that hash must hold none of them). Any other hash is refused.",
                   "pub const PREVIOUS_HASHES: &[(&str, &[&str])] = &["]
        consts += [f'    ("{h}", &[{", ".join(chr(34) + p + chr(34) for p in tz.absent_in(h))}]),'
                   for h in tz.PREVIOUS_HASHES]
        consts += ["];", ""]
        return "\n".join([head, *consts, *reversed(bodies), *self.items, self.rules()]) + "\n"

    def owner(self, path, name, cls, kids, struct_of) -> str:
        rows = []
        for f in kids:
            attr = f.path.rpartition(".")[2]
            if f.kind == "stored":
                ty = self.rt(f.t, name + camel(attr))
            elif f.kind == "object":
                ty = struct_of[f.path]
            else:
                continue
            rows.append((attr, ident(attr), ty, f.presence != "always", f.kind))
        out = [f"/// `{cls}` (the object at `{path}`{' and others of its class' if False else ''}).",
               "#[derive(Debug, Clone, PartialEq)]", f"pub struct {name} {{"]
        for attr, r, ty, opt, kind in rows:
            out.append(f"    pub {r}: {f'Option<{ty}>' if opt else ty},")
        out += ["}", "", f"impl {name} {{",
                "    /// Decode the object stored at `at` (`have`: the paths the file says are present).",
                "    pub fn decode(c: &mut Cols, have: &Have, at: &str) -> Result<Self> {",
                f"        Ok({name} {{"]
        for attr, r, ty, opt, kind in rows:
            here = f'&format!("{{at}}.{attr}")'
            get = (f"{ty}::decode(c, have, {here})?" if kind == "object"
                   else f"one(<{ty}>::decode(c, {here}, 1)?)")
            if opt:
                get = f"if have.contains({here}) {{ Some({get}) }} else {{ None }}"
            out.append(f"            {r}: {get},")
        out += ["        })", "    }", "",
                "    /// Encode under `at`, listing the stored fields written in `fields`.",
                "    pub fn encode(&self, o: &mut Out, at: &str, fields: &mut Vec<String>) {"]
        for attr, r, ty, opt, kind in rows:
            here = f'&format!("{{at}}.{attr}")'
            val = "v" if opt else f"&self.{r}"
            if kind == "object":
                body = f"{'v' if opt else f'self.{r}'}.encode(o, {here}, fields);"
            else:
                body = f'<{ty}>::encode(&[{val}], o, {here}); fields.push(format!("{{at}}.{attr}"));'
            out.append(f"        if let Some(v) = &self.{r} {{ {body} }}" if opt else f"        {body}")
        out += ["    }", "}", ""]
        return "\n".join(out)

    # ------------------------------------------------------------------ rules
    def access(self, path: str):
        """Rust expressions to reach a field from `s: &Sim`, as nested optional steps:
        returns (lets, expr) where lets are `if let` bindings for optional steps."""
        parts = path.split(".")[1:]
        expr, lets, cur = "s", [], "sim"
        for i, part in enumerate(parts):
            cur = f"{cur}.{part}"
            f = self.by_path[cur]
            expr = f"{expr}.{ident(part)}"
            if f.presence != "always":
                var = f"x{len(lets)}"
                lets.append(f"if let Some({var}) = &{expr}")
                expr = var
        return lets, expr

    def scalar(self, term: str):
        if term.startswith("#"):
            lets, e = self.access(term[1:])
            return lets, f"({e}.extents()[0] as i64)"
        if term.lstrip("-").isdigit():
            return [], term
        lets, e = self.access(term)
        return lets, f"({e} as i64)"

    def rules(self) -> str:
        out = ["/// The inventory's shape and ref rules, checked on the decoded state.",
               "#[allow(clippy::cast_possible_wrap, clippy::unnecessary_cast)]",
               "pub fn check_rules(s: &Sim) -> Result<()> {"]
        for f in self.fields:
            if f.kind != "stored":
                continue
            checks = []
            if f.shape:
                lets_all, dims = [], []
                for d in f.shape.strip("[]").split(","):
                    terms = []
                    for term in d.split("*"):
                        lets, e = self.scalar(term.strip())
                        lets_all += lets
                        terms.append(e)
                    dims.append(" * ".join(terms))
                lets, e = self.access(f.path)
                checks.append((lets_all + lets, f'check_shape("{f.path}", {e}.extents(), &[{", ".join(dims)}])?;'))
            if f.ref:
                target, *sent = f.ref.split(",")
                lets_n, n = self.scalar(REF_COUNT[target])
                lets, e = self.access(f.path)
                checks.append((lets_n + lets, f'check_ref("{f.path}", {"" if re.fullmatch(r"x\d+", e) else "&"}{e}, "{target}", {n}, &[{", ".join(sent)}])?;'))
            for lets, stmt in checks:
                body = stmt
                for let in reversed(lets):
                    body = f"{let} {{ {body} }}"
                out.append(f"    {body}")
        out += ["    Ok(())", "}"]
        return "\n".join(out)


HEADER = """// @generated by tools/phase3/gen_rust_state.py from tools/phase3/state_inventory.tsv. Do not edit:
// change the inventory and run `python tools/phase3/gen_rust_state.py` (CI checks this file is current).
#![allow(non_snake_case, non_camel_case_types, unused_variables, unused_parens, clippy::type_complexity, clippy::all)]
#![allow(clippy::pedantic)]

use std::collections::VecDeque;

use super::codec::*;
use super::{{one, Have}};
use crate::error::Result;

/// SHA-256 over the inventory's path, kind, presence and type lines: a file written from another
/// inventory is refused.
pub const SCHEMA_HASH: &str = "{hash}";
pub const SCHEMA_VERSION: u32 = {version};
"""


def main(argv=None) -> int:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--check", action="store_true")
    a = p.parse_args(argv)
    text = Gen(tz.load_inventory()).generate()
    if a.check:
        if not OUT.exists() or OUT.read_text(encoding="utf-8") != text:
            print(f"{OUT} is not what the inventory gives: run python tools/phase3/gen_rust_state.py")
            return 1
        print(f"{OUT.name} is current")
        return 0
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(text, encoding="utf-8")
    print(f"wrote {OUT} ({text.count(chr(10))} lines)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
