"""Build the compact name tables the native population generator embeds (B3b.1).

Build time only: the engine never downloads or reads these sources at runtime.

Inputs (pinned by SHA-256 in rust/sim-core/assets/names/manifest.json):
  --census-first   Names2020_FirstNames_Sex.xlsx           (2020 Census, first names by sex)
  --census-first-race Names2020_FirstNames_RaceHispanic.xlsx (2020 Census, first names by group)
  --census-last    Names2020_LastNames_RaceHispanic.xlsx   (2020 Census, last names by group)
  --ssa-tx         TX.TXT from SSA namesbystate.zip         (optional: Texas births by year)
  --supplement     rust/sim-core/assets/names/supplement.tsv (reviewed display forms)

Without --ssa-tx the given-name table has the same weights for every birth decade (the
census counts of living people). The manifest then says `"cohorts": "pending"` and the engine
reports it: names are spelled correctly but not yet matched to the decade a person was born in.

Outputs, in --out (UTF-8, LF, deterministic):
  given.tsv     display  sex(F|M)  w_1920 .. w_2020 (11 decades, integer weights)  g0..g5 (per mille)
  surnames.tsv  display  c0..c5 (integer counts by group)
  manifest.json source editions, sha256 of inputs and outputs, row counts, cohort status

Groups (columns g/c, in the Census order): 0 White non-Hispanic, 1 Black non-Hispanic,
2 American Indian and Alaska Native, 3 Asian and Pacific Islander, 4 two or more races,
5 Hispanic or Latino. They only weight which names a *family naming tradition* draws; the
engine never stores a group on a person and nothing else reads it.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path

DECADES = list(range(1920, 2030, 10))
N_GIVEN_PER_SEX = 2600
N_SURNAMES = 9000
MIN_SSA_TOTAL = 60
SURNAME_RATIO = 25  # see the given-name filter  # a Texas name must have this many births 1920-2029 to enter the table


def sha(p: Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()


def xlsx_rows(path: Path):
    import openpyxl

    wb = openpyxl.load_workbook(path, read_only=True)
    ws = wb.worksheets[0]
    for i, r in enumerate(ws.iter_rows(values_only=True)):
        if i < 3 or r[0] is None:
            continue
        yield r


def num(x) -> int:
    return int(x) if isinstance(x, (int, float)) else 0


def load_supplement(path: Path):
    """kind -> {KEY: (display, extra)}"""
    out: dict[str, dict[str, tuple[str, str]]] = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        kind, key, display, *extra = line.split("\t")
        out.setdefault(kind, {})[key] = (display, extra[0] if extra else "")
    return out


def title(name: str, overrides: dict[str, tuple[str, str]]) -> str:
    """Census spells names in capitals without punctuation; give them a readable form."""
    if name in overrides:
        return overrides[name][0]
    parts = []
    for word in name.split(" "):
        w = "-".join(p[:1].upper() + p[1:].lower() for p in word.split("-"))
        if w.startswith("Mc") and len(w) > 3:
            w = "Mc" + w[2].upper() + w[3:]
        parts.append(w)
    return " ".join(parts)


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--census-first", type=Path, required=True)
    ap.add_argument("--census-first-race", type=Path, required=True)
    ap.add_argument("--census-last", type=Path, required=True)
    ap.add_argument("--ssa-tx", type=Path)
    ap.add_argument("--supplement", type=Path, default=Path(__file__).resolve().parents[3] / "rust/sim-core/assets/names/supplement.tsv")
    ap.add_argument("--out", type=Path, required=True)
    a = ap.parse_args()
    sup = load_supplement(a.supplement)
    given_disp = sup.get("given", {})
    last_disp = sup.get("surname", {})

    # P(group | first name), from the census (both sexes)
    race: dict[str, list[int]] = {}
    for r in xlsx_rows(a.census_first_race):
        race[str(r[0])] = [num(x) for x in r[5:11]]
    # surnames that people also wrote in the first-name box (e.g. NGUYEN): leave them out of
    # the given names when the surname is far more common
    sur_total: dict[str, int] = {}
    for r in xlsx_rows(a.census_last):
        sur_total[str(r[0])] = num(r[2])

    by_sex: dict[tuple[str, str], list[int]] = {}  # (KEY, sex) -> 11 decade weights
    display: dict[str, str] = {}
    if a.ssa_tx:
        cohorts = "ssa_tx"
        for line in a.ssa_tx.read_text(encoding="utf-8").splitlines():
            st, sex, year, name, count = line.strip().split(",")
            d = (int(year) // 10) * 10
            if d < 1920:
                d = 1920
            key = name.upper()
            display.setdefault(key, name)
            by_sex.setdefault((key, sex), [0] * len(DECADES))[DECADES.index(d)] += int(count)
        by_sex = {k: v for k, v in by_sex.items() if sum(v) >= MIN_SSA_TOTAL}
    else:
        cohorts = "pending"
        for r in xlsx_rows(a.census_first):
            key, m, f = str(r[0]), num(r[5]), num(r[6])
            for sex, c in (("M", m), ("F", f)):
                if c > 0:
                    by_sex[(key, sex)] = [c] * len(DECADES)

    given_rows = []
    for sex in ("F", "M"):
        keys = sorted((k for k in by_sex if k[1] == sex), key=lambda k: (-sum(by_sex[k]), k[0]))
        keys = [k for k in keys if k[0] != "ALL OTHER NAMES"
                and sur_total.get(k[0], 0) <= SURNAME_RATIO * sum(race.get(k[0], [0]))]
        for key, _ in keys[:N_GIVEN_PER_SEX]:
            w = by_sex[(key, sex)]
            g = race.get(key)
            if g and sum(g) > 0:
                t = sum(g)
                share = [round(1000 * x / t) for x in g]
            else:
                share = [0] * 6  # unknown: the engine uses the tradition's prior
            disp = given_disp[key][0] if key in given_disp else display.get(key) or title(key, {})
            given_rows.append([disp, sex, *map(str, w), *map(str, share)])

    surname_rows = []
    rows = []
    for r in xlsx_rows(a.census_last):
        c = [num(x) for x in r[5:11]]
        if sum(c) > 0 and str(r[0]) != "ALL OTHER NAMES":
            rows.append((str(r[0]), c))
    rows.sort(key=lambda kc: (-sum(kc[1]), kc[0]))
    for key, c in rows[:N_SURNAMES]:
        surname_rows.append([title(key, last_disp), *map(str, c)])

    a.out.mkdir(parents=True, exist_ok=True)
    given_txt = "".join("\t".join(r) + "\n" for r in given_rows)
    sur_txt = "".join("\t".join(r) + "\n" for r in surname_rows)
    (a.out / "given.tsv").write_text(given_txt, encoding="utf-8", newline="\n")
    (a.out / "surnames.tsv").write_text(sur_txt, encoding="utf-8", newline="\n")
    sources = {
        "census_first_sex": {"file": a.census_first.name, "sha256": sha(a.census_first),
                             "edition": "2020 Census, Frequently Occurring First Names by Sex"},
        "census_first_race": {"file": a.census_first_race.name, "sha256": sha(a.census_first_race),
                              "edition": "2020 Census, Frequently Occurring First Names by Race and Hispanic Origin"},
        "census_last_race": {"file": a.census_last.name, "sha256": sha(a.census_last),
                             "edition": "2020 Census, Frequently Occurring Last Names by Race and Hispanic Origin"},
        "supplement": {"file": "rust/sim-core/assets/names/supplement.tsv", "sha256": sha(a.supplement)},
    }
    if a.ssa_tx:
        sources["ssa_tx"] = {"file": a.ssa_tx.name, "sha256": sha(a.ssa_tx),
                             "edition": "SSA state-specific data (namesbystate.zip), TX"}
    manifest = {
        "schema": "zsim-name-tables",
        "version": 1,
        "cohorts": cohorts,
        "decades": DECADES,
        "groups": ["white_nh", "black_nh", "aian_nh", "api_nh", "multi_nh", "hispanic"],
        "given_rows": len(given_rows),
        "surname_rows": len(surname_rows),
        "sources": sources,
        "outputs": {
            "given.tsv": hashlib.sha256(given_txt.encode()).hexdigest(),
            "surnames.tsv": hashlib.sha256(sur_txt.encode()).hexdigest(),
        },
    }
    (a.out / "manifest.json").write_text(json.dumps(manifest, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    print(json.dumps({k: manifest[k] for k in ("cohorts", "given_rows", "surname_rows")}))


if __name__ == "__main__":
    main()
