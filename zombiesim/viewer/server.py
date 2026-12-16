"""Local viewer server.

    python -m zombiesim view runs/seed_0002

The first time a run is opened its event log is indexed into a SQLite file
(runs/<run>/viewer.db) so the page can ask for one person's whole life, or
for everything that happened in an hour, without re-reading the log. The
page itself is static (viewer/static) and talks to a small JSON/binary API:

A run that is still going (progress.json, no summary.json yet) opens live:
a background thread indexes each new piece of the event log as events.idx
lists it, and picks up new frames, until the run ends; then it loads the
life summaries and the run is like any other.

  /api/meta              run summary, timing, towns, POIs, exits
  /api/roads.bin         float32 [x1, y1, x2, y2, class] per road segment
  /api/buildings.bin     float32 [x, y, type] per building
  /api/water.bin         uint8 water raster (ny * nx), 2 = deep
  /api/elev.bin          float32 elevation in metres, the water raster's cells (maps built with terrain)
  /api/bfront.bin        float32 [front angle, metres to the road] per building
  /api/bflags.bin        uint8 per building: generator, floodlight, fence, well, crops, hens, lakeside, in town
  /api/looks.bin         what people look like: uint8 [age, sex, job, weight] per person, then the person
                         each zombie was (int32, -1 for none); see looks_bin
  /api/polys.bin         real building outlines (maps built from OpenStreetMap): int32 n, int32 ptr[n+1], float32 xy
  /api/history           what the outbreak left: bites, deaths, bodies; when each home was left empty
  /api/rooms?b=1,2       each building's rooms by floor (rooms.py): [{name, flags, rect}] per floor
  /api/day/<d>           int32 frames for one sim day (see Snapshots)
  /api/events?t0=&t1=    markers and headlines between two ticks
  /api/person/<id>       card, life summary, timeline, decisions, trust
  /api/zombie/<z>        who that zombie used to be
  /api/search?q=         people by name
  /api/top               the story miner's lives worth watching
"""
from __future__ import annotations

import gzip
import json
import mimetypes
import sqlite3
import threading
import time
from collections import OrderedDict
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlparse

import numpy as np

from ..body import GEAR
from ..constants import A_NAMES, B_NAMES
from ..events import frame_files, load_frames, read_index, read_members
from ..rooms import layout as room_layout
from ..stories import (COUNTY_TOPICS, FATE_KINDS, GROUP_KINDS, PERSON_W, PLACE_KINDS, SITE_HARM, StoryIndex, Teller, fate,
                       fate_text, story_text, TOPIC_TITLE)
from ..miner import (EVAC_EVENTS, evacuation_sentence, in_room, Gazetteer, _sentence, _who, collapse_doors, combat_sentence, mine_run, mood_sentence, raid_end_text,
                     RAID_WHY)

STATIC = Path(__file__).with_name("static")
DB_VERSION = 3

# events drawn on the map as a brief ripple
MARKER_KINDS = {"bitten", "death", "turned", "rose", "crash", "drowned", "escaped", "lure", "offroad",
                "breach", "help", "led_out", "raid", "decoy", "harvest_start", "bunker", "radio_help",
                "isolate", "locked_away", "turned_back", "turned_back_cordon", "enclave", "exiled", "raid_end",
                "brawl", "breakdown", "together", "sniped", "shot_stranger", "mistaken", "warned_off", "raid_repelled",
                "scratched", "amputation", "turned_from_door", "held_off"}
COMBAT_KINDS = {"sniped", "shot_stranger", "mistaken", "warned_off", "raid_repelled", "scratched", "amputation",
                "scratch_clean", "held_off"}
MOOD_KINDS = {"brawl", "breakdown", "talked_down", "together", "breakup"}
# events worth a line in the ticker
HEADLINE_KINDS = {"refuge_fell", "refuge_toll", "turned_outside", "route_incident", "returned", "screened", "start", "reports", "alert", "roadblocks", "roadblock_overrun", "cordon", "cordon_lifted",
                  "power_out", "water_out", "radio_station_silent", "crash", "help", "led_out", "raid",
                  "raid_planned", "decoy", "harvest_start", "bunker", "enclave", "rules", "gate_policy",
                  "walked_out", "locked_away", "exiled", "turned_back", "generator_dry", "lure", "breach",
                  "radio_help", "confess", "isolate", "lifts", "raid_end", "raid_turn_back",
                  "outside", "storm", "blackouts", "plant_off", "plant_on", "water_back", "outside_staff",
                  "fuel_delivery", "quit_post", "all_clear", "sweep", "stand_down", "off_watch",
                  "restored", "restore_failed"} | MOOD_KINDS | (COMBAT_KINDS - {"sniped", "scratched", "held_off"})
# utility and outside-world events: their note is the headline (with the person's name first, if any)
NOTE_KINDS = {"outside", "storm", "blackouts", "plant_off", "plant_on", "water_back", "outside_staff",
              "fuel_delivery", "quit_post"}


SCHEMA = """
    CREATE TABLE info (k TEXT PRIMARY KEY, v TEXT);
    CREATE TABLE ev (id INTEGER PRIMARY KEY, t INTEGER, k TEXT, j TEXT);
    CREATE TABLE evp (p INTEGER, e INTEGER);
    CREATE TABLE people (id INTEGER PRIMARY KEY, j TEXT);
    CREATE TABLE lives (id INTEGER PRIMARY KEY, j TEXT);
    CREATE TABLE zmap (z INTEGER PRIMARY KEY, p INTEGER, t INTEGER);
"""
INDEXES = """
    CREATE INDEX ev_t ON ev(t);
    CREATE INDEX evp_p ON evp(p);
"""
SKIP_PER_PERSON = {"learn", "near_miss"}          # too many to be worth indexing per person
# raw fields a timeline line keeps, for the replay to link and place its scenes
STORY_FIELDS = ("g", "infected", "bld", "room", "contained", "via", "how", "level", "z", "cause", "exit", "n")
# headlines the cinematic view says in plain words, without the sim's numbers (gate skill and the like)
CINE_CAPTION = {"enclave", "gate_policy", "isolate", "locked_away", "rules"}



# fights: the sim logs one for every tick of contact; ticks this close together, this near, are one engagement
ENGAGE_GAP = 6
ENGAGE_M = 150.0
HOW_RANK = {"killed": 6, "bitten": 5, "torn": 4, "scratched": 3, "broke": 2}
# fights between the living: each one event, each its own line in a combat history
LIVING_FIGHTS = {"mistaken", "shot_stranger", "warned_off", "brawl", "raid", "raid_repelled"}


def _living_fight(e: dict) -> bool:
    """Was there a fight in it? A raid on an empty house, or one nobody stood against, is not one."""
    if e["k"] == "raid":
        return bool(e.get("defenders")) and bool(e.get("killed") or e.get("shots") or e.get("lost"))
    return e["k"] in LIVING_FIGHTS


def _living_roles(e: dict) -> dict:
    """Everyone in a fight between the living -> (what they were in it, how it ended for them)."""
    k, a, b = e["k"], e.get("a"), e.get("b")
    hit = {"dead": "killed", "down": "shot down", "maimed": "badly hurt", "hit": "hit"}
    out = {}
    if k in ("mistaken", "shot_stranger", "warned_off"):
        role = {"mistaken": ("fired, taking them for one of the undead", "taken for one of the undead"),
                "shot_stranger": ("on the gate", "the stranger at the gate"),
                "warned_off": ("fired warning shots", "turned away")}[k]
        out[a] = (role[0], "")
        out[b] = (role[1], hit.get(e.get("outcome") or "", "missed" if k != "warned_off" else "unhurt"))
    elif k == "brawl":
        out[a] = ("started it" + (" and drew a gun" if e.get("gun") else ""), "")
        out[b] = ("on the other end", hit.get(e.get("shot") or "", "missed" if e.get("gun") else ""))
    else:
        dead = set(e.get("killed") or ()) | set(e.get("lost") or ())
        for m in e.get("party") or ():
            out[m] = ("raider", "")
        for m in e.get("lost") or ():
            out[m] = ("raider", "")
        if isinstance(a, int):
            out[a] = ("led the raid", "")
        for d in e.get("defenders") or ():
            out[d] = ("defender", "")
        for m in list(out):
            if m in dead:
                out[m] = (out[m][0], "killed")
    return {int(m): v for m, v in out.items() if isinstance(m, int) and m >= 0}


def _merge_fights(evs: list) -> dict:
    """Sum the ticks of one engagement: per person their weapon, shots, hits, kills and the worst that
    happened to them; per one of the dead how it ended, who got through to it, and whom it got."""
    P, Z = {}, {}
    ph, night = "shoot", False
    for e in evs:
        if e.get("ph") == "close":
            ph = "close"
        night = night or bool(e.get("night"))
        for r in e.get("p") or []:
            i, w, shots, hits, kills, how, g = (list(r) + [None] * 7)[:7]
            q = P.setdefault(i, {"w": None, "shots": 0, "hits": 0, "kills": 0, "how": None, "gear": None})
            q["w"] = q["w"] or w
            q["shots"] += shots or 0
            q["hits"] += hits or 0
            q["kills"] += kills or 0
            if HOW_RANK.get(how or "", 0) > HOW_RANK.get(q["how"] or "", 0):
                q["how"] = how
            q["gear"] = g if g is not None else q["gear"]
        for r in e.get("z") or []:
            z, kind, end, by, got, g = (list(r) + [None] * 6)[:6]
            q = Z.setdefault(z, {"kind": kind, "end": None, "by": [], "got": None, "gear": g})
            if end == "down" or (end == "crippled" and q["end"] is None):
                q["end"] = end
            for b in by or ():
                if b not in q["by"]:
                    q["by"].append(b)
            if got is not None and q["got"] is None:
                q["got"] = got
    return {"p": P, "z": Z, "ph": ph, "night": night}
def index_lines(c: sqlite3.Connection, lines, n: int, verbose: bool = False) -> int:
    """Insert log lines into ev / evp / zmap, numbering events on from n. Returns the new n."""
    rows, prow, zrows = [], [], []
    zp = {}                                       # the dead who turned in this batch -> who they were
    for line in lines:
        if not line.strip():
            continue
        e = json.loads(line)
        k = e["k"]
        n += 1
        rows.append((n, e["t"], k, line.rstrip("\n")))
        if k not in SKIP_PER_PERSON or e.get("via") in ("radio", "smoke"):
            who = set(_who(e))
            if k == "combat":                     # a fight is in the history of the dead ones' former selves too
                for r in e.get("z") or ():
                    p = zp.get(r[0])
                    if p is None:
                        got = c.execute("SELECT p FROM zmap WHERE z=?", (r[0],)).fetchone()
                        p = zp[r[0]] = got[0] if got else -1
                    if p >= 0:
                        who.add(p)
            for p in who:
                prow.append((p, n))
        if k in ("turned", "rose") and "z" in e:
            zrows.append((e["z"], e["a"], e["t"]))
            zp[e["z"]] = e["a"]
        if len(rows) >= 200_000:
            c.executemany("INSERT INTO ev VALUES (?,?,?,?)", rows)
            c.executemany("INSERT INTO evp VALUES (?,?)", prow)
            rows, prow = [], []
            if verbose:
                print(f"  {n:,} events", flush=True)
    c.executemany("INSERT INTO ev VALUES (?,?,?,?)", rows)
    c.executemany("INSERT INTO evp VALUES (?,?)", prow)
    c.executemany("INSERT OR REPLACE INTO zmap VALUES (?,?,?)", zrows)
    return n


def _read_json(p: Path, tries: int = 20):
    for k in range(tries):
        try:
            return json.loads(p.read_text(encoding="utf-8"))
        except (PermissionError, json.JSONDecodeError):     # being replaced just now
            if k == tries - 1:
                raise
            time.sleep(0.05)


class Run:
    def __init__(self, run_dir: Path, rebuild: bool = False, follow: bool = True):
        self.dir = Path(run_dir)
        self.meta = json.loads((self.dir / "world.json").read_text(encoding="utf-8"))
        self.live = not (self.dir / "summary.json").exists()
        if self.live and not (self.dir / "progress.json").exists():
            raise FileNotFoundError(f"{self.dir} has neither summary.json (a finished run) nor progress.json (a live one)")
        self.summary = _read_json(self.dir / ("progress.json" if self.live else "summary.json"))
        s = self.summary
        self.tick_minutes = float(s.get("tick_minutes", 5))
        self.start_hour = float(s.get("start_hour", 20))
        self.snap_every = int(s.get("snapshot_every", 12))
        self.ticks_per_day = int(s.get("ticks_per_day", round(1440 / self.tick_minutes)))
        self.world = np.load(self.dir / "world.npz")
        self.bx = self.world["b_x"]
        self.by = self.world["b_y"]
        self.gz = Gazetteer(self.dir)
        self.gz.tick_minutes = self.tick_minutes
        self.gz.start_min = self.start_hour * 60
        self.db_path = self.dir / "viewer.db"
        self._local = threading.local()
        self._day_cache: OrderedDict = OrderedDict()
        self._part_cache: OrderedDict = OrderedDict()
        self._lock = threading.Lock()
        self._map_lock = threading.Lock()
        self._map_id = 0
        self._away = {}
        self._outside = []
        self._parked = {}
        self._cars = []
        self._places = []
        self._bases = {}
        self._risen = []
        self._breaches = set()
        # a live run: the newest tick whose frames and events the page can have (progress.json's tick
        # once the log pieces up to it are indexed)
        self.frontier = -1
        if self.live:
            self._open_live_db(rebuild)
        elif rebuild or not self._db_ok():
            self.build_db()
        self.names = {}
        self.ages = {}
        self.male = {}
        for pid, j in self.db().execute("SELECT id, j FROM people"):
            r = json.loads(j)
            self.names[pid] = r["name"]
            self.male[pid] = r.get("male")
        self._scan_frames()
        if self.live:
            c = sqlite3.connect(self.db_path, timeout=30)
            c.execute("PRAGMA synchronous=OFF")
            print("a run still going: following it as it's written", flush=True)
            self.refresh(c)                   # what's on disk already, before the page asks
            c.close()
            if self.live and follow:
                threading.Thread(target=self._follow, name="live-index", daemon=True).start()

    def _scan_frames(self) -> None:
        self.frames = frame_files(self.dir / "frames")
        self.frame_days = list(self.frames)

    # ------------------------------------------------------------ database
    def db(self) -> sqlite3.Connection:
        c = getattr(self._local, "db", None)
        if c is None:
            c = sqlite3.connect(self.db_path, check_same_thread=False, timeout=30)
            self._local.db = c
        return c

    def _info(self, c: sqlite3.Connection) -> dict:
        return dict(c.execute("SELECT k, v FROM info").fetchall())

    def _db_ok(self) -> bool:
        if not self.db_path.exists():
            return False
        if self.db_path.stat().st_mtime < (self.dir / "events.jsonl.gz").stat().st_mtime:
            return False
        try:
            c = sqlite3.connect(self.db_path)
            info = self._info(c)
            c.close()
            return int(info.get("version", -1)) == DB_VERSION and info.get("live", "0") == "0"
        except (sqlite3.Error, ValueError):
            return False

    # ------------------------------------------------------------ a run still going
    def _open_live_db(self, rebuild: bool) -> None:
        """The index of a live run: built as the log grows (WAL, so pages read while it's written).
        Opening the viewer again mid-run carries on from where the last one left off."""
        if not rebuild and self.db_path.exists():
            try:
                c = sqlite3.connect(self.db_path)
                info = self._info(c)
                c.close()
                if int(info.get("version", -1)) == DB_VERSION and info.get("live") == "1":
                    return
            except (sqlite3.Error, ValueError):
                pass
        for suf in ("", "-wal", "-shm"):
            p = Path(str(self.db_path) + suf)
            if p.exists():
                p.unlink()
        c = sqlite3.connect(self.db_path)
        c.execute("PRAGMA journal_mode=WAL")
        c.executescript(SCHEMA + INDEXES)
        c.executemany("INSERT INTO info VALUES (?,?)", [("version", str(DB_VERSION)), ("live", "1"),
                                                         ("members", "0"), ("n", "0")])
        with gzip.open(self.dir / "people.jsonl.gz", "rt", encoding="utf-8") as f:
            c.executemany("INSERT INTO people VALUES (?,?)", ((json.loads(l)["id"], l.strip()) for l in f))
        c.commit()
        c.close()

    def _follow(self) -> None:
        c = sqlite3.connect(self.db_path, timeout=30)
        c.execute("PRAGMA synchronous=OFF")      # an index we can rebuild: no waiting on the disk
        while True:
            try:
                if self.refresh(c):
                    print("the run has finished; the viewer has all of it", flush=True)
                    return
            except Exception as ex:                       # keep following; say why it missed a beat
                print(f"live: {type(ex).__name__}: {ex}", flush=True)
            time.sleep(1.0)

    def refresh(self, c: sqlite3.Connection) -> bool:
        """Index the pieces of the log written since last time, pick up new frames and progress.
        Returns True once the run is over and everything is in."""
        prog = _read_json(self.dir / "progress.json")
        done = not prog.get("running", True) and (self.dir / "summary.json").exists()
        self.index_new(c)                 # everything up to prog's tick is in events.idx by now
        self._scan_frames()
        self.summary = prog
        self.frontier = int(prog.get("tick", -1))
        if not done:
            return False
        if (self.dir / "lives.jsonl.gz").exists():
            with gzip.open(self.dir / "lives.jsonl.gz", "rt", encoding="utf-8") as f:
                c.executemany("INSERT OR REPLACE INTO lives VALUES (?,?)", ((json.loads(l)["id"], l.strip()) for l in f))
        c.execute("UPDATE info SET v='0' WHERE k='live'")
        c.commit()
        c.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        self.summary = _read_json(self.dir / "summary.json")
        self.live = False
        return True

    def index_new(self, c: sqlite3.Connection) -> int:
        """Index the log pieces listed in events.idx and not yet in the database. Returns how many."""
        info = self._info(c)
        k, n = int(info["members"]), int(info["n"])
        new = read_index(self.dir)[k:]
        if not new:
            return 0
        with open(self.dir / "events.jsonl.gz", "rb") as f:
            for r in new:
                text = read_members(f, int(r["o"]), int(r["n"])).decode("utf-8")
                n = index_lines(c, text.splitlines(), n)
                k += 1
        # one transaction for all of it (the count of pieces with them, so a restart carries on right)
        c.execute("UPDATE info SET v=? WHERE k='members'", (str(k),))
        c.execute("UPDATE info SET v=? WHERE k='n'", (str(n),))
        c.commit()
        return len(new)

    def build_db(self) -> None:
        t0 = time.time()
        print(f"indexing {self.dir / 'events.jsonl.gz'} (first open of this run only)...", flush=True)
        tmp = self.db_path.with_suffix(".tmp")
        if tmp.exists():
            tmp.unlink()
        c = sqlite3.connect(tmp)
        c.executescript("PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF;" + SCHEMA)
        with gzip.open(self.dir / "events.jsonl.gz", "rt", encoding="utf-8") as f:
            n = index_lines(c, f, 0, verbose=True)
        with gzip.open(self.dir / "people.jsonl.gz", "rt", encoding="utf-8") as f:
            c.executemany("INSERT INTO people VALUES (?,?)", ((json.loads(l)["id"], l.strip()) for l in f))
        if (self.dir / "lives.jsonl.gz").exists():
            with gzip.open(self.dir / "lives.jsonl.gz", "rt", encoding="utf-8") as f:
                c.executemany("INSERT INTO lives VALUES (?,?)", ((json.loads(l)["id"], l.strip()) for l in f))
        c.executescript(INDEXES)
        c.execute("INSERT INTO info VALUES ('version', ?)", (str(DB_VERSION),))
        c.commit()
        c.close()
        tmp.replace(self.db_path)
        print(f"indexed {n:,} events in {time.time() - t0:.0f}s", flush=True)

    # ------------------------------------------------------------ static world
    def _record_site(self, e):
        """Attach the end of an enclave to its original building, once per group."""
        k, t, b = e["k"], e["t"], e.get("bld")
        if k == "group_end":
            b = self._bases.pop(e["g"], None)
        if not isinstance(b, int) or not 0 <= b < len(self.bx):
            return
        if k == "enclave":
            if self._bases.get(e["g"]) == b:
                return
            self._bases[e["g"]] = b
        if k == "breach":
            if b in self._breaches:
                return  # the first breach starts the visual aging clock
            self._breaches.add(b)
        if k == "restored":
            self._breaches.discard(b)             # mended (restore.py): a later breach is news again
        if k == "clear" and e.get("left") != 0:
            return
        if k == "trade" and e.get("outcome") != "traded":
            return
        fields = {"enclave": "size", "refuge_fell": "n_inside", "refuge_toll": "dead",
                  "breach": "n_inside", "harvest_end": "food", "trade": "home"}
        self._places.append((t, k, b, e.get(fields.get(k))))

    def _map_history(self):
        """Compact, seekable changes. Only read new rows on each live refresh."""
        with self._map_lock:
            db = self.db()
            last = db.execute("SELECT max(id) FROM ev").fetchone()[0] or 0
            q = """SELECT j FROM ev WHERE id > ? AND id <= ? AND
                   k IN ('drive','abandon_car','escaped','returned','bitten_outside','turned_outside',
                         'turned','rose','start','enclave','group_end','refuge_named','refuge_fell','refuge_toll',
                         'refuge_closed','harvest_start','harvest_end','breach','clear','trade','restored')
                   ORDER BY id"""
            for (j,) in db.execute(q, (self._map_id, last)):
                e = json.loads(j)
                k, t = e["k"], e["t"]
                if k in ("turned", "rose"):
                    self._risen.append(t)
                    continue
                if k not in ("drive", "abandon_car", "escaped", "returned", "bitten_outside", "turned_outside"):
                    self._record_site(e)
                    continue
                if k in ("drive", "abandon_car"):
                    v = e["v"]
                    if v in self._parked:
                        idx = self._parked.pop(v)
                        self._cars[idx] = (*self._cars[idx][:3], t, *self._cars[idx][4:])
                    if k == "abandon_car":
                        self._parked[v] = len(self._cars)
                        self._cars.append((t, e["x"], e["y"], None, v, e.get("a", -1)))
                    continue
                p = e["a"]
                counts = list(self._outside[-1][1:]) if self._outside else [0, 0, 0]
                if p in self._away:
                    counts[self._away.pop(p)] -= 1
                if k != "returned":
                    status = 2 if k == "turned_outside" else int(bool(e.get("infected")) or k == "bitten_outside")
                    self._away[p] = status
                    counts[status] += 1
                self._outside.append((t, *counts))
            self._map_id = last
            return self._outside.copy(), self._cars.copy(), self._places.copy(), self._risen.copy()

    def history_json(self) -> dict:
        """What the outbreak left behind, for the viewer to draw where and when it happened:
        scars [t, x, y, kind, bld or -1, person] (kind 0 a bite, 1 someone killed, 2 someone who turned,
        3 one put down before they turned) and vacated {home: t}, when the last of a home's residents
        was gone (dead, turned, out of the county or gone to a refuge)."""
        db = self.db()
        last = db.execute("SELECT max(id) FROM ev").fetchone()[0] or 0
        if getattr(self, "_hist", None) is not None and self._hist_id == last:
            return self._hist
        scars, gone = [], {}
        q = "SELECT j FROM ev WHERE k IN ('bitten','death','put_down_turning','escaped','reached_refuge') ORDER BY id"
        for (j,) in db.execute(q):
            e = json.loads(j)
            k, t = e["k"], e["t"]
            b = e.get("bld")
            b = b if isinstance(b, int) else -1
            if k == "bitten" and "x" in e:
                scars.append([t, e["x"], e["y"], 0, b, e.get("a", -1)])
            elif k == "death" and "x" in e:
                scars.append([t, e["x"], e["y"], 2 if e.get("cause") == "turned" else 1, b, e.get("a", -1)])
            elif k == "put_down_turning" and "x" in e:
                scars.append([t, e["x"], e["y"], 3, b, e.get("b", -1)])
            if k in ("death", "escaped", "reached_refuge") and e.get("a") is not None:
                p = int(e["a"])
                if k == "reached_refuge" and p in gone:
                    continue
                gone[p] = t if k != "reached_refuge" else gone.get(p, t)
        if getattr(self, "_homes", None) is None:
            homes = {}
            with gzip.open(self.dir / "people.jsonl.gz", "rt", encoding="utf-8") as f:
                for line in f:
                    pr = json.loads(line)
                    if isinstance(pr.get("home"), int) and pr["home"] >= 0:
                        homes.setdefault(pr["home"], []).append(int(pr["id"]))
            self._homes = homes
        vacated = {}
        for b, ids in self._homes.items():
            if all(p in gone for p in ids):
                vacated[str(b)] = max(gone[p] for p in ids)
        self._hist, self._hist_id = {"scars": scars, "vacated": vacated}, last
        return self._hist

    def _roadblocks(self) -> list:
        """The sheriff's roadblocks: [t, x, y, until] for each post, until it was overrun (None while it holds)."""
        if getattr(self, "_rb", None) is None:
            self._rb, self._rb_id = [], 0
        db = self.db()
        last = db.execute("SELECT max(id) FROM ev").fetchone()[0] or 0
        if last > self._rb_id:
            for (j,) in db.execute("SELECT j FROM ev WHERE id > ? AND id <= ? AND k IN ('roadblocks','roadblock_overrun') ORDER BY id",
                                   (self._rb_id, last)):
                e = json.loads(j)
                if e["k"] == "roadblocks":
                    self._rb += [[e["t"], float(x), float(y), None] for x, y in e.get("posts", [])]
                else:
                    for r in self._rb:
                        if r[3] is None and abs(r[1] - e.get("x", -1e9)) < 8 and abs(r[2] - e.get("y", -1e9)) < 8:
                            r[3] = e["t"]
            self._rb_id = last
        return [list(r) for r in self._rb]

    def meta_json(self) -> dict:
        outside, cars, places, risen = self._map_history()
        m = self.meta
        s = self.summary
        return {
            "name": m["name"], "seat": m["seat"], "width": m["width"], "height": m["height"],
            "water_cell": m["water_cell"], "towns": m["towns"], "exits": m["exits"], "lake": m.get("lake", {}),
            "pois": {k: {"id": v, "x": float(self.bx[v]), "y": float(self.by[v]), "name": self.gz.building(v)}
                     for k, v in m["pois"].items()},
            "outside": outside, "abandoned": cars, "places": places, "risen": risen, "roadblocks": self._roadblocks(),
            "seed": s["seed"], "population": s["population"], "curve": s["curve"],
            # a live run: the ticks the page can show so far, and where the run means to stop
            "ticks": self.frontier + 1 if self.live else s["ticks"], "planned_ticks": s.get("ticks"),
            "live": self.live, "running": bool(s.get("running", False)) if self.live else False,
            "counters": s["counters"], "power_fail_day": s.get("power_fail_day"), "water_fail_day": s.get("water_fail_day"),
            "tick_minutes": self.tick_minutes, "start_hour": self.start_hour, "snap_every": self.snap_every,
            "ticks_per_day": self.ticks_per_day, "frame_days": self.frame_days,
            "max_zombies": int(s["population"]) + 16,
            "btypes": {int(k): v for k, v in B_NAMES.items()}, "actions": {int(k): v for k, v in A_NAMES.items()},
            "patient_zero": s.get("patient_zero"),
            "frame_format": s.get("frame_format", 1), "sound_kinds": s.get("sound_kinds", []),
            "bcols": 10, "polys": "foot_poly_ptr" in self.world.files,
            "utilities": s.get("utilities"), "has_power": (self.dir / "power.json").exists(),
            "attribution": m.get("attribution", ""),
            "water_ny": int(self.world["water"].shape[0]), "water_nx": int(self.world["water"].shape[1]),
            "has_elev": "elev_dm" in self.world.files,
            # runs from before every fight was logged have no combat histories
            "has_combat": self.live or "combat" in (s.get("events") or {}),
        }

    def roads_bin(self) -> bytes:
        """Road segments [x0, y0, x1, y1, class (+10 on a bridge)], then a farm track or
        driveway (class 5) from every building set back from the road."""
        w = self.world
        u, v = w["e_u"], w["e_v"]
        m = u < v
        a = np.stack([w["node_x"][u[m]], w["node_y"][u[m]], w["node_x"][v[m]], w["node_y"][v[m]],
                      w["e_class"][m].astype(np.float32) + w["e_bridge"][m] * 10], axis=1)
        return np.concatenate([a.astype(np.float32), self.tracks()]).astype(np.float32).tobytes()

    def _road_points(self) -> np.ndarray:
        """Each building's nearest point on a road (the same line people and cars take to it)."""
        if getattr(self, "_roadpt", None) is None:
            from ..world import RoadIndex
            w = self.world
            idx = RoadIndex(w["node_x"], w["node_y"], w["e_u"], w["e_v"], w["e_len"])
            self._roadpt = np.array([idx.nearest(bx, by)[1:3] for bx, by in zip(w["b_x"].tolist(), w["b_y"].tolist())],
                                    np.float64).reshape(-1, 2)
        return self._roadpt

    def tracks(self, min_m: float = 35.0) -> np.ndarray:
        """The same line people and cars take between a building and the road."""
        if getattr(self, "_tracks", None) is None:
            w = self.world
            bx, by = w["b_x"].astype(np.float64), w["b_y"].astype(np.float64)
            rp = self._road_points()
            far = (rp[:, 0] - bx) ** 2 + (rp[:, 1] - by) ** 2 > min_m * min_m
            self._tracks = np.column_stack([bx[far], by[far], rp[far, 0], rp[far, 1],
                                            np.full(int(far.sum()), 5.0)]).astype(np.float32).reshape(-1, 5)
        return self._tracks

    def bfront_bin(self) -> bytes:
        """float32 per building: which way its front faces (radians, toward its road) and how far the road is."""
        w = self.world
        bx, by = w["b_x"].astype(np.float64), w["b_y"].astype(np.float64)
        rp = self._road_points()
        return np.column_stack([np.arctan2(rp[:, 1] - by, rp[:, 0] - bx), np.hypot(rp[:, 0] - bx, rp[:, 1] - by)]).astype("<f4").tobytes()

    # footprint (width, depth) in meters by building type
    FOOT = {0: (11, 9), 1: (34, 18), 2: (15, 11), 3: (9, 7), 4: (45, 30), 5: (16, 12), 6: (18, 14),
            7: (14, 12), 8: (90, 55), 9: (22, 16), 10: (70, 40), 11: (24, 16), 12: (22, 16), 13: (90, 50),
            14: (130, 70), 15: (32, 22), 16: (24, 18), 17: (20, 14), 18: (18, 14), 19: (16, 12), 20: (40, 14),
            21: (50, 24), 22: (6, 6), 23: (6, 5), 24: (12, 6)}

    def buildings_bin(self) -> bytes:
        """float32 per building: x, y, type, floors, barricade hp at start, capacity,
        angle (radians, along the nearest road), footprint width, footprint depth, parent (bunker -> building)."""
        from scipy.spatial import cKDTree
        w = self.world
        u, v = w["e_u"], w["e_v"]
        m = u < v
        mx = (w["node_x"][u[m]] + w["node_x"][v[m]]) / 2
        my = (w["node_y"][u[m]] + w["node_y"][v[m]]) / 2
        ang_e = np.arctan2(w["node_y"][v[m]] - w["node_y"][u[m]], w["node_x"][v[m]] - w["node_x"][u[m]])
        _, k = cKDTree(np.column_stack([mx, my])).query(np.column_stack([w["b_x"], w["b_y"]]))
        ang = ang_e[k]
        t = w["b_type"].astype(int)
        fw = np.array([self.FOOT.get(int(x), (12, 10))[0] for x in t], np.float32)
        fd = np.array([self.FOOT.get(int(x), (12, 10))[1] for x in t], np.float32)
        bx, by = w["b_x"], w["b_y"]
        if "foot_fw" in w.files:   # a real map: the buildings' own size and heading
            n = min(len(t), len(w["foot_fw"]))   # buildings added at run time keep the defaults
            fw[:n], fd[:n], ang[:n] = w["foot_fw"][:n], w["foot_fd"][:n], w["foot_fang"][:n]
        else:                      # the synthetic county: lay out footprints that face and clear their roads
            from .layout import layout
            bx, by, ang, fw, fd = layout(w["b_x"], w["b_y"], t, w["b_cap"], w["node_x"], w["node_y"],
                                         w["e_u"], w["e_v"], w["e_class"])
        cols = [bx, by, t.astype(np.float32), w["b_floors"].astype(np.float32),
                w["b_hp"].astype(np.float32), w["b_cap"].astype(np.float32), ang.astype(np.float32), fw, fd,
                w["b_parent"].astype(np.float32)]
        return np.stack(cols, axis=1).astype(np.float32).tobytes()

    # per building, one byte: what it has that shows from outside (absent from older maps: 0)
    BFLAGS = (("b_generator", 1), ("b_floodlight", 2), ("b_fenced", 4), ("b_well", 8), ("b_crop", 16),
              ("b_hens", 32), ("b_lakeside", 64))

    def bflags_bin(self) -> bytes:
        """uint8 per building: generator 1, floodlight 2, fenced 4, well 8, crops 16, hens 32,
        lakeside 64, in a town 128."""
        w = self.world
        out = np.zeros(len(w["b_x"]), np.uint8)
        for key, bit in self.BFLAGS:
            if key in w.files:
                out[:len(w[key])] |= (w[key][:len(out)] > 0).astype(np.uint8) * bit
        if "b_town" in w.files:
            out[:len(w["b_town"])] |= (w["b_town"][:len(out)] >= 0).astype(np.uint8) * 128
        return out.tobytes()

    # job codes for looks_bin, in this order (anything else is 0); the viewer (pawn.js) keeps the same list
    LOOK_JOBS = ("", "factory worker", "student", "farmer", "unemployed", "retired", "store clerk", "hospital orderly",
                 "nurse", "office worker", "teacher", "sheriff's deputy", "doctor", "cook", "firefighter", "mechanic",
                 "water plant operator", "pharmacist", "gun shop owner")

    def looks_bin(self) -> bytes:
        """What the viewer needs to dress people: int32 n_people, int32 n_zombies, then per person uint8
        [age, 1 if male, job code (LOOK_JOBS), weight kg], then per zombie the person it was (int32, -1)."""
        if getattr(self, "_looks_people", None) is None:
            code = {j: k for k, j in enumerate(self.LOOK_JOBS)}
            rows, homes = [], []
            with gzip.open(self.dir / "people.jsonl.gz", "rt", encoding="utf-8") as f:
                for line in f:
                    p = json.loads(line)
                    rows.append((int(p["id"]), min(255, max(0, int(p.get("age", 30)))), 1 if p.get("male") else 0,
                                 code.get(p.get("job", ""), 0), min(255, max(0, int(round(p.get("weight", 70)))))))
                    if isinstance(p.get("home"), int) and p["home"] >= 0:
                        homes.append(p["home"])
            self._residents = np.bincount(np.array(homes, np.int64), minlength=len(self.world["b_type"]))
            a = np.zeros((max((r[0] for r in rows), default=-1) + 1, 4), np.uint8)
            for i, *v in rows:
                a[i] = v
            self._looks_people = a
        people = self._looks_people
        zm = self.db().execute("SELECT z, p FROM zmap").fetchall()
        nz = max(int(self.meta_json().get("max_zombies", 0)), max((z for z, _ in zm), default=-1) + 1)
        zp = np.full(nz, -1, np.int32)
        for z, p in zm:
            if p is not None and 0 <= z < nz:
                zp[z] = p
        return np.array([len(people), nz], np.int32).tobytes() + people.tobytes() + zp.tobytes()

    def rooms_json(self, bs: list[int]) -> dict:
        """The rooms of some buildings (rooms.py), floor by floor, as the sim lays them out: {b: [[room]]}.
        The frames say which room each person and each of the dead is in when the run had interiors on."""
        if getattr(self, "_residents", None) is None:
            self._looks_people = None
            self.looks_bin()
        w, out = self.world, {}
        for b in bs[:64]:
            if 0 <= b < len(w["b_type"]):
                res = int(self._residents[b]) if b < len(self._residents) else 0
                out[str(b)] = room_layout(int(w["b_type"][b]), int(w["b_floors"][b]), int(w["b_cap"][b]), res)
        return out

    def power_json(self) -> dict:
        """Feeders, outages and dry taps (utilities.py), with each building's feeder."""
        p = json.loads((self.dir / "power.json").read_text(encoding="utf-8"))
        keys = np.array(p["keys"], np.int64)
        cell, nxc = float(p["cell"]), int(p["nxc"])
        key = (self.world["b_y"] // cell).astype(np.int64) * nxc + (self.world["b_x"] // cell).astype(np.int64)
        p["bf"] = np.searchsorted(keys, key).tolist()
        return p

    def polys_bin(self) -> bytes:
        w = self.world
        if "foot_poly_ptr" not in w.files:
            return np.zeros(1, np.int32).tobytes()
        ptr = w["foot_poly_ptr"].astype(np.int32)
        xy = w["foot_poly_xy"].astype(np.float32)
        nb = len(w["b_x"])
        if len(ptr) - 1 < nb:
            # buildings added at run time on an older run: a small square each
            extra = []
            for b in range(len(ptr) - 1, nb):
                x, y = float(w["b_x"][b]), float(w["b_y"][b])
                extra += [x - 6, y - 3, x + 6, y - 3, x + 6, y + 3, x - 6, y + 3, x - 6, y - 3]
            xy = np.concatenate([xy, np.array(extra, np.float32)])
            ptr = np.concatenate([ptr, ptr[-1] + 5 * np.arange(1, nb - len(ptr) + 2, dtype=np.int32)])
        return np.array([len(ptr) - 1], np.int32).tobytes() + ptr.tobytes() + xy.tobytes()

    def elev_bin(self) -> bytes:
        if "elev_dm" not in self.world.files:
            return b""
        return (self.world["elev_dm"].astype(np.float32) / 10).astype("<f4").tobytes()

    def water_bin(self) -> bytes:
        w = self.world
        g = w["water"].astype(np.uint8)
        if "deep" in w.files:
            g = g + w["deep"].astype(np.uint8)
        return g.tobytes()

    # ------------------------------------------------------------ frames
    def prewarm(self) -> None:
        """Convert every day of frames to the page's binary format, in the background."""
        def work():
            for d in self.frame_days:
                if self._day_done(d):
                    self.day_bin(d, keep=False)
        threading.Thread(target=work, daemon=True).start()

    def _day_done(self, d: int) -> bool:
        """A day whose frames won't change: any day of a finished run; in a live run, days before the newest."""
        return not self.live or (bool(self.frame_days) and d < self.frame_days[-1])

    def day_bin(self, d: int, keep: bool = True, after: int = -1) -> bytes:
        if not self._day_done(d) or after >= 0:
            return self._convert_day(d, after)  # still being written: read fresh (only what's new)
        with self._lock:
            hit = self._day_cache.get(d)
            if hit is not None:
                self._day_cache.move_to_end(d)
                return hit
        cache = self.dir / "viewer_frames" / f"day_{d:03d}.v3.bin.gz"
        if cache.exists():
            out = gzip.decompress(cache.read_bytes())
        else:
            out = self._convert_day(d)
            cache.parent.mkdir(exist_ok=True)
            tmp = cache.with_name(f"{cache.name}.{threading.get_ident()}.tmp")
            tmp.write_bytes(gzip.compress(out, compresslevel=1))
            tmp.replace(cache)
        if keep:
            with self._lock:
                self._day_cache[d] = out
                if len(self._day_cache) > 12:
                    self._day_cache.popitem(last=False)
        return out

    def _load_day(self, paths) -> dict:
        """A day's frames. Hourly parts never change once written, so each is read once."""
        if len(paths) == 1 and not self.live:
            return load_frames(paths)
        out = {}
        for p in paths:
            with self._lock:
                arr = self._part_cache.get(p)
            if arr is None:
                arr = load_frames([p])
                with self._lock:
                    self._part_cache[p] = arr
                    while len(self._part_cache) > 96:
                        self._part_cache.popitem(last=False)
            out.update(arr)
        return out

    def _convert_day(self, d: int, after: int = -1) -> bytes:
        paths = self.frames.get(d)
        if not paths:
            return np.zeros(1, np.int32).tobytes()
        f = self._load_day(paths)
        if self.live:                           # only up to what the events are indexed for
            f = {k: v for k, v in f.items() if int(k[2:]) <= self.frontier}
        if after >= 0:                          # the frames after one the page already has
            f = {k: v for k, v in f.items() if int(k[2:]) > after}
        ticks = sorted({int(k[2:]) for k in f if k[0] in "hz"})
        if not ticks:
            return np.zeros(6, np.int32).tobytes()
        t0 = ticks[0]

        def get(prefix, t, cols):
            key = f"{prefix}_{t}"
            if key in f:
                a = f[key].astype(np.int32)
                return a.reshape(-1, a.shape[1] if a.ndim == 2 and a.shape[1] else cols)
            return np.zeros((0, cols), np.int32)
        hc = f[f"h_{t0}"].shape[1]
        zc = f[f"z_{t0}"].shape[1]
        bc, sc, pc = 6, 4, 3
        # header: frame count and the column count of each kind of row
        parts = [np.array([len(ticks), hc, zc, bc, sc, pc], np.int32)]
        for t in ticks:
            h, z, b, s, c = get("h", t, hc), get("z", t, zc), get("b", t, bc), get("s", t, sc), get("p", t, pc)
            parts.append(np.array([t, len(h), len(z), len(b), len(s), len(c)], np.int32))
            parts += [h.ravel(), z.ravel(), b.ravel(), s.ravel(), c.ravel()]
        return np.concatenate(parts).astype("<i4").tobytes()

    # ------------------------------------------------------------ events
    def xy_of(self, e: dict):
        if "x" in e and "y" in e:
            return float(e["x"]), float(e["y"])
        b = e.get("bld")
        if isinstance(b, int) and b >= 0:
            return float(self.bx[b]), float(self.by[b])
        return None

    def nm(self, p) -> str:
        return self.names.get(p, f"#{p}") if isinstance(p, int) else "someone"

    def headline(self, e: dict) -> str | None:
        k = e["k"]
        g = self.gz
        nm = self.nm
        b = g.building(e["bld"]) if isinstance(e.get("bld"), int) else None
        if k in EVAC_EVENTS:
            return evacuation_sentence(e, nm)
        if k in ("refuge_fell", "refuge_toll"):
            return _sentence(e, -1, g, self.names)
        if k in ("start", "reports", "alert", "roadblocks", "cordon", "cordon_lifted", "power_out", "water_out"):
            return e.get("note", k.replace("_", " ")).capitalize()
        if k in NOTE_KINDS and e.get("note"):
            txt = e["note"]
            return f"{nm(e['a'])} {txt}." if isinstance(e.get("a"), int) else txt[0].upper() + txt[1:] + "."
        if k == "radio_station_silent":
            return "The radio station goes silent."
        if k == "roadblock_overrun":
            return f"The roadblock on the bridge is overrun after {e.get('held_hours')} hours."
        if k == "crash":
            return f"Two cars collide {g.place(e['x'], e['y'])}; nothing behind them can move."
        if k == "help":
            return f"{nm(e['a'])} gathers {len(e.get('people', []))} people and leads them out of {b}."
        if k == "led_out":
            return f"{nm(e['a'])} gets {e['n']} people to {b}."
        if k == "raid":
            return f"Raid on {b}: {e.get('food')} days of food and {e.get('hens', 0)} hens taken" + \
                (f", {len(e['killed'])} killed." if e.get("killed") else ".")
        if k == "raid_planned":
            return f"{nm(e['a'])} plans a raid on {b}."
        if k == "raid_turn_back":
            return f"The raid on {b} turns back: {RAID_WHY.get(e.get('why'), e.get('why'))}."
        if k == "raid_end":
            return raid_end_text(e, nm, b)
        if k == "decoy":
            return f"{nm(e['a'])} drives at a horde with the horn down, leading it toward {e.get('exit')}."
        if k == "harvest_start":
            return f"{nm(e['a'])} starts the combine at {b}. It can be heard for 3 km."
        if k == "bunker":
            return f"{nm(e['a'])} climbs down into {b} and closes the hatch."
        if k == "enclave":
            return f"{nm(e['a'])} is in charge of {e['size']} people at {b}" + (f" (gate: skill {e['gate']:.0f}+)." if e.get("gate") else ".")
        if k == "rules":
            return f"{nm(e['a'])} sets rules at their shelter: no talking after dark, lamps out" + (", no engines." if e.get("no_engines") else ".")
        if k == "gate_policy":
            return f"{nm(e['a'])} tightens the gate: skill {e['skill']:.0f} or more."
        if k == "walked_out":
            return f"{nm(e['a'])} walks out over the raid."
        if k == "locked_away":
            if e.get("b") in (None, e["a"]):     # nobody else to do it: they shut themselves in
                return f"{nm(e['a'])} shuts themselves away after a bite."
            return f"{nm(e.get('b'))} locks {nm(e['a'])} away after a bite."
        if k == "exiled":
            return f"{nm(e.get('b'))} sends {nm(e['a'])} away after a bite."
        if k == "confess":
            return f"{nm(e['a'])} confesses a bite to {nm(e.get('b'))}."
        if k in ("restored", "restore_failed", "restore_start"):
            return self.caption(e, "")
        if k == "isolate":
            return self.caption(e, "")            # stories.caption says it; "" so caption does not ask headline again
        if k == "turned_back":
            return f"A deputy finds the bite on {nm(e['a'])} at the roadblock."
        if k == "generator_dry":
            return e.get("note", "A generator runs out of fuel.").capitalize()
        if k == "lure":
            return f"{nm(e['a'])} pulls a string of tin cans to draw the undead away."
        if k == "breach":
            if e.get("n_inside", 0) == 0:
                return None
            return f"The undead break into {e.get('name', b)} ({e.get('pressure')} pressing, {e.get('n_inside')} inside)."
        if k == "radio_help":
            return f"{nm(e['a'])} calls for help on the radio from {b}."
        if k == "lifts":
            return f"{nm(e['a'])} panics and runs for the lifts at {b}."
        if k in MOOD_KINDS:
            return mood_sentence(e, k, b, nm)
        if k in COMBAT_KINDS:
            return combat_sentence(e, k, b, nm)
        if k in ("all_clear", "sweep", "stand_down", "off_watch"):
            return _sentence(e, -1, self.gz, self.names)
        return None

    def events(self, t0: int, t1: int) -> dict:
        kinds = tuple(MARKER_KINDS | HEADLINE_KINDS)
        q = f"SELECT j FROM ev WHERE t >= ? AND t <= ? AND k IN ({','.join('?' * len(kinds))}) ORDER BY id"
        markers, heads = [], []
        for (j,) in self.db().execute(q, (t0, t1, *kinds)):
            e = json.loads(j)
            k = e["k"]
            xy = self.xy_of(e)
            if k in MARKER_KINDS and xy is not None and len(markers) < 8000:
                m = [e["t"], k, round(xy[0]), round(xy[1]), e.get("a", -1)]
                if e.get("tx") is not None and e.get("ty") is not None:
                    m += [round(e["tx"]), round(e["ty"])]        # a shot across the map: drawn as a tracer
                    if isinstance(e.get("h"), (int, float)):
                        m.append(e["h"])                         # the shooter's eye height (a roof, a window)
                markers.append(m)
            if k in HEADLINE_KINDS:
                h = self.headline(e)
                if h:
                    item = {"t": e["t"], "k": k, "text": h, "x": xy[0] if xy else None, "y": xy[1] if xy else None, "a": e.get("a")}
                    if k in CINE_CAPTION:                     # the cinematic view says it without the sim's numbers
                        c = self.caption(e, h)
                        if c and c != h:
                            item["cap"] = c
                    heads.append(item)
        return {"markers": markers, "headlines": heads[-400:]}

    # ------------------------------------------------------------ people
    def person(self, pid: int) -> dict | None:
        c = self.db()
        row = c.execute("SELECT j FROM people WHERE id=?", (pid,)).fetchone()
        if row is None:
            return None
        p = json.loads(row[0])
        lr = c.execute("SELECT j FROM lives WHERE id=?", (pid,)).fetchone()
        life = json.loads(lr[0]) if lr else None
        timeline, decisions, trust = [], [], []
        zombie = None
        combat, living = [], []
        for (eid, j) in c.execute("SELECT ev.id, ev.j FROM evp JOIN ev ON ev.id = evp.e WHERE evp.p = ? AND ev.id <= ? ORDER BY ev.id",
                                  (pid, self.last_id())):
            e = json.loads(j)
            k = e["k"]
            if k == "combat":
                combat.append((eid, e))
                continue
            if k in LIVING_FIGHTS and _living_fight(e):
                living.append(self._living_line(eid, e, pid))
            if k == "decide":
                decisions.append({"t": e["t"], "pick": e["pick"], "opts": e.get("opts", []), "cut": e.get("cut") or [],
                                  "ne": e.get("ne"), "fear": e.get("fear"), "danger": e.get("danger"),
                                  "odd": bool(e.get("odd")), "w": e.get("w"), "need": e.get("need") or [], "tgt": self.gz.building(e["tgt"]) if e.get("tgt") is not None else None,
                                  "tgt_xy": [float(self.bx[e["tgt"]]), float(self.by[e["tgt"]])] if isinstance(e.get("tgt"), int) and e["tgt"] >= 0 else None})
                continue
            if k == "trust":
                trust.append({"t": e["t"], "a": e["a"], "b": e["b"], "v": e["v"], "d": e.get("d"), "why": e.get("why"),
                              "name": self.nm(e["b"] if e["a"] == pid else e["a"])})
                if abs(e.get("d", 0)) < 1.0:
                    continue
            if k in ("turned", "rose") and e.get("a") == pid:
                zombie = e.get("z")
            s = _sentence(e, pid, self.gz, self.names)
            if s:
                xy = self.xy_of(e)
                timeline.append({"id": eid, "t": e["t"], "k": k, "text": s, "actor": e.get("a"), "other": e.get("b"),
                                 **{key: e[key] for key in STORY_FIELDS if key in e},
                                 **self._story_links(e),
                                 "cap": self.caption(e, s),
                                 "x": xy[0] if xy else None, "y": xy[1] if xy else None, "e": e})
        timeline = [{k: v for k, v in it.items() if k != "e"} for it in collapse_doors(timeline, pid, self.names, self.gz)]
        return {"id": pid, "name": p["name"], "age": p["age"], "job": p["job"], "male": p.get("male"),
                "stats": p["stats"], "traits": p["traits"], "home": self.gz.building(p["home"]),
                "home_xy": [float(self.bx[p["home"]]), float(self.by[p["home"]])] if p["home"] >= 0 else None,
                "work": self.gz.building(p["work"]) if p["work"] >= 0 else None,
                "life": life, "timeline": timeline, "decisions": decisions, "trust": trust, "zombie": zombie,
                "combat": sorted(self._engagements(combat, pid, zombie) + living, key=lambda f: f["t"])}

    def last_id(self) -> int:
        """The newest event the page may see: everything indexed (a live run's index runs ahead of nothing
        the page can't show, since events are indexed only up to progress.json's tick)."""
        return self.db().execute("SELECT max(id) FROM ev").fetchone()[0] or 0

    def former(self, z):
        """The person a zombie id used to be, or None (zombie 0 is a real id: patient zero)."""
        if not isinstance(z, int) or z < 0:
            return None
        r = self.db().execute("SELECT p FROM zmap WHERE z=?", (z,)).fetchone()
        return r[0] if r else None

    def caption(self, e: dict, plain: str | None = None) -> str | None:
        """The event for a replay caption: its subject named, no internal numbers (stories.caption)."""
        a = e.get("a")
        return story_text(e, plain if plain is not None else self.headline(e), self.nm, self.gz.building, self.gz.place,
                          self.male.get(a) if isinstance(a, int) else None, self.former)

    def _story_links(self, e: dict) -> dict:
        """Who else an event names, for linking scenes and following the people a protagonist affected:
        the people led out or told, a group's members, and the person a biting corpse used to be."""
        k, a = e["k"], e.get("a")
        out = {}
        if k in ("help", "led_out"):
            out["people"] = [p for p in e.get("people") or [] if p != a]
        elif k == "isolate":
            out["people"] = [p for p in e.get("told") or [] if p != a]
        elif k == "group_formed":
            out["people"] = [p for p in e.get("members") or [] if p != a]
        if k in ("bitten", "scratched"):
            by = e["zp"] if isinstance(e.get("zp"), int) else self.former(e.get("z"))
            if by is not None:
                out["by"] = by
        return out

    # ------------------------------------------------------------ the story index (Stories tab)
    STORY_SCAN = tuple(sorted(PLACE_KINDS | SITE_HARM | GROUP_KINDS | set(PERSON_W) | {"help", "group_join"} |
                              set().union(*COUNTY_TOPICS.values())))

    def story_index(self) -> StoryIndex:
        """People, groups, places and county stories, read once and extended with each new piece of a live run."""
        with self._map_lock:
            idx = getattr(self, "_sidx", None)
            if idx is None:
                idx = self._sidx = StoryIndex()
                self._story_cache = {}
            last = self.last_id()
            if last > idx.last:
                q = f"SELECT id, j FROM ev WHERE id > ? AND id <= ? AND k IN ({','.join('?' * len(self.STORY_SCAN))}) ORDER BY id"
                for eid, j in self.db().execute(q, (idx.last, last, *self.STORY_SCAN)):
                    idx.add(eid, json.loads(j))
                idx.last = last
                self._story_cache = {}            # new evidence: tell them again when asked
            return idx

    def _get_events(self, eids) -> list:
        out = []
        eids = sorted({int(e) for e in eids})
        for i in range(0, len(eids), 900):
            part = eids[i:i + 900]
            out += [(eid, json.loads(j)) for eid, j in
                    self.db().execute(f"SELECT id, j FROM ev WHERE id IN ({','.join('?' * len(part))}) ORDER BY id", part)]
        return out

    def teller(self) -> Teller:
        idx = self.story_index()
        last = idx.last
        upto = self.frontier if self.live else int(self.summary.get("ticks", 0)) - 1
        return Teller(idx, self._get_events, self.nm, self.gz.building, lambda t: " ".join(self.gz.clock(t).split()),
                      lambda b: (float(self.bx[b]), float(self.by[b])), lambda ids: self._fates(ids, last), upto, self.live,
                      self.summary.get("utilities") or {}, male=lambda p: self.male.get(p))

    def stories_json(self, scope: str) -> dict:
        """A short list for one scope: id, title, when, a line of summary and where to look. Details: story_json."""
        idx = self.story_index()
        out = []
        cl = lambda t: " ".join(self.gz.clock(t).split())   # noqa: E731
        if scope == "people":
            for p in idx.top("people", 30):
                eid, t, _, k, b = p["best"]
                out.append({"id": f"person:{p['id']}", "scope": scope, "title": self.nm(p["id"]), "t0": t,
                            "summary": f"{k.replace('_', ' ')}, {cl(t)}" + (f", {self.gz.building(b)}" if isinstance(b, int) else ""),
                            "focus": {"person": p["id"]}})
        elif scope == "places":
            for pl in idx.top("places", 30):
                b = pl["b"]
                kinds = [k for _, _, k in pl["ev"]]
                bits = [f"{kinds.count(k)} {w}" for k, w in (("breach", "breach"), ("refuge_fell", "fall"), ("enclave", "enclave"),
                                                             ("split", "split"), ("took_in", "taken in")) if kinds.count(k)]
                out.append({"id": f"place:{b}", "scope": scope, "title": self.gz.building(b)[:1].upper() + self.gz.building(b)[1:],
                            "t0": pl["t0"], "summary": ", ".join(bits) or f"{len(kinds)} moments",
                            "focus": {"b": b, "x": float(self.bx[b]), "y": float(self.by[b])}})
        elif scope == "groups":
            for g in idx.top("groups", 30):
                at = f" at {self.gz.building(g['bld'])}" if isinstance(g.get("bld"), int) and g["bld"] >= 0 else ""
                if g["kind"] == "rescue":
                    title = f"The {g['size'] - 1} {self.nm(g['a'])} led out of {self.gz.building(g['bld'])}"
                else:
                    title = f"{self.nm(g['a'])}'s {g['kind'] or 'group'}{at}"
                kinds = [k for _, _, k in g["ev"]]
                bits = [f"{kinds.count(k)} {w}" for k, w in (("split", "split"), ("new_leader", "new leader"), ("succession", "succession"),
                                                             ("raid", "raid")) if kinds.count(k)]
                out.append({"id": f"group:{g['g']}", "scope": scope, "title": title, "t0": g["t0"],
                            "summary": f"{len(g['members'])} people, from {cl(g['t0'])}" + (f"; {', '.join(bits)}" if bits else ""),
                            "focus": {"person": g["a"]}})
        elif scope == "county":
            for c in idx.top("county"):
                out.append({"id": f"county:{c['topic']}", "scope": scope, "title": TOPIC_TITLE.get(c["topic"], c["topic"]),
                            "t0": c["ev"][0][1], "summary": f"{len(c['ev'])} changes, {cl(c['ev'][0][1])} to {cl(c['ev'][-1][1])}",
                            "focus": {"county": True}})
        return {"scope": scope, "live": self.live, "upto": idx.t_last, "stories": out}

    def story_json(self, rid: str) -> dict | None:
        self.story_index()                        # brings the index up to date (and drops stale tellings)
        hit = self._story_cache.get(rid)
        if hit is not None:
            return hit
        kind, _, key = rid.partition(":")
        T = self.teller()
        if kind == "person" and key.isdigit():
            rec = {"id": rid, "scope": "people", "person": int(key), "title": self.nm(int(key))}
        elif kind == "place" and key.lstrip("-").isdigit():
            rec = T.place(int(key))
        elif kind == "group":
            rec = T.group(key if key.startswith("rescue:") else int(key) if key.lstrip("-").isdigit() else key)
        elif kind == "county":
            rec = T.county(key)
        else:
            rec = None
        if rec is not None:
            rec["names"] = {str(p): self.nm(p) for p in (rec.get("entities", {}).get("people") or [])[:24]}
            self._story_cache[rid] = rec
        return rec

    # ------------------------------------------------------------ what happened next
    def _fates(self, ids, last: int) -> dict:
        """Each person's fate as of the newest indexed event (stories.fate)."""
        ids = [int(i) for i in ids]
        if not ids:
            return {}
        c = self.db()
        evs = {i: [] for i in ids}
        kinds = ",".join("?" * len(FATE_KINDS))
        for i in range(0, len(ids), 500):
            part = ids[i:i + 500]
            q = (f"SELECT evp.p, ev.j FROM evp JOIN ev ON ev.id = evp.e WHERE evp.p IN ({','.join('?' * len(part))}) "
                 f"AND ev.k IN ({kinds}) AND ev.id <= ? ORDER BY ev.id")
            for p, j in c.execute(q, (*part, *FATE_KINDS, last)):
                evs[p].append(json.loads(j))
        upto = self.frontier if self.live else int(self.summary.get("ticks", 0)) - 1
        lives = {}
        if not self.live:
            for i in range(0, len(ids), 500):
                part = ids[i:i + 500]
                for pid, j in c.execute(f"SELECT id, j FROM lives WHERE id IN ({','.join('?' * len(part))})", part):
                    lives[pid] = json.loads(j)
        seen = self._alive_in_newest_frame(ids) if self.live else {}
        return {i: fate(evs[i], i, lives.get(i), not self.live, upto, seen.get(i)) for i in ids}

    def _alive_in_newest_frame(self, ids) -> dict:
        """Who is alive (and in the county) in the newest frame the page may show: a live run's proof of life."""
        if not self.frame_days:
            return {}
        day = self.frontier // int(self.summary.get("ticks_per_day", 288))
        days = [d for d in self.frame_days if d <= day] or self.frame_days[:1]   # frames may run ahead of the indexed log
        ts, f = [], None
        for path in [p for d in reversed(days[-2:]) for p in reversed(self.frames[d])][:30]:
            try:
                f = load_frames([path])
            except (OSError, ValueError):
                continue
            ts = sorted(int(k[2:]) for k in f if k.startswith("h_") and int(k[2:]) <= self.frontier)
            if ts:
                break
        if not ts:
            return {}
        h = f[f"h_{ts[-1]}"]
        alive = {int(r[0]) for r in h if r[5]}
        return {i: i in alive for i in ids}

    def next_json(self, pid: int) -> dict | None:
        """What happened next to the people someone's story touched: whom they led out (followed as one
        group even after it split), their family, who owed them, who went out on errands for them, who took
        over from them, and who met what they became. Each person once, under the strongest tie, with their
        fate as of the newest indexed event. Links between them (a bite from one of the group to another) come
        from the log's own fields, never from being near."""
        c = self.db()
        if c.execute("SELECT 1 FROM people WHERE id=?", (pid,)).fetchone() is None:
            return None
        last = self.last_id()
        me = json.loads(c.execute("SELECT j FROM people WHERE id=?", (pid,)).fetchone()[0])
        zid = None
        evs = [(eid, json.loads(j)) for eid, j in c.execute(
            "SELECT ev.id, ev.j FROM evp JOIN ev ON ev.id = evp.e WHERE evp.p = ? AND ev.id <= ? ORDER BY ev.id", (pid, last))]
        for _, e in evs:
            if e["k"] in ("turned", "rose") and e.get("a") == pid:
                zid = e.get("z")
        groups, why = [], {}            # why: person -> [(rank, kind, sentence, t)]

        def tie(p, rank, kind, text, t):
            if p != pid and isinstance(p, int):
                why.setdefault(p, []).append((rank, kind, text, t))
        g = self.gz
        for _, e in evs:
            k, a = e["k"], e.get("a")
            if k == "help" and a == pid:
                ppl = [p for p in e.get("people") or [] if p != pid]
                arrive = next((x for _, x in evs if x["k"] == "led_out" and x.get("a") == pid and x["t"] >= e["t"]
                               and set(x.get("people") or []) & set(ppl)), None)
                text = (f"{self.nm(pid)} led {len(ppl)} {'person' if len(ppl) == 1 else 'people'} out of {g.building(e.get('bld'))}"
                        + (f" and got them to {g.building(arrive.get('bld'))}" if arrive else "") + ".")
                groups.append({"kind": "rescue", "t": e["t"], "text": text, "people": ppl, "g": e.get("g")})
                for p in ppl:
                    tie(p, 0, "rescue", text, e["t"])
            elif k == "owe" and e.get("b") == pid:
                tie(a, 2, "debt", f"{self.nm(a)} owed {self.nm(pid)} ({e.get('why')}).", e["t"])
            elif k == "errand" and a != pid and pid in (e.get("people") or []):
                tie(a, 2, "errand", f"{self.nm(a)} went out for {e.get('what')} for {self.nm(pid)} and others.", e["t"])
            elif k in ("new_leader", "succession") and e.get("old") == pid:
                tie(a, 1, "succession", f"{self.nm(a)} took over from {self.nm(pid)}.", e["t"])
            elif k in ("bond", "together") and pid in (a, e.get("b")):
                o = e.get("b") if a == pid else a
                tie(o, 1, "bond", f"{self.nm(pid)} and {self.nm(o)} grew close ({e.get('why') or 'together'}).", e["t"])
            elif k in ("bitten", "scratched") and e.get("zp") == pid and a != pid:
                tie(a, 1, "encounter", f"What had been {self.nm(pid)} {'bit' if k == 'bitten' else 'scratched'} {self.nm(a)}.", e["t"])
            elif k == "combat" and zid is not None:
                for r in e.get("z") or []:
                    if r[0] == zid and r[2] == "down":
                        for b in r[3] or []:
                            tie(b, 1, "encounter", f"{self.nm(b)} put down what had been {self.nm(pid)}.", e["t"])
        hh = me.get("hh")
        if isinstance(hh, int) and hh >= 0:
            for (q,) in c.execute("SELECT id FROM people WHERE json_extract(j, '$.hh') = ? AND id != ?", (hh, pid)):
                tie(q, 0, "family", f"{self.nm(q)} lived with {self.nm(pid)}.", 0)
        fates = self._fates([pid, *why], last)
        clock = lambda t: " ".join(g.clock(t).split()) if t is not None else "the end"   # noqa: E731
        cohort = {p for gr in groups for p in gr["people"]} | {pid}
        # links inside the cohort: who bit whom, from the bite's own record of what bit them
        links = []
        for gr in groups:
            ids = [p for p in gr["people"]]
            q = (f"SELECT ev.j FROM ev JOIN evp ON evp.e = ev.id WHERE evp.p IN ({','.join('?' * len(ids))}) "
                 "AND ev.k IN ('bitten', 'scratched') AND ev.id <= ? ORDER BY ev.id")
            seen = set()
            for (j,) in c.execute(q, (*ids, last)):
                e = json.loads(j)
                if e.get("zp") in cohort and e.get("a") in ids and e.get("zp") != e.get("a") and (e["a"], e["k"]) not in seen:
                    seen.add((e["a"], e["k"]))
                    links.append({"t": e["t"], "a": e["zp"], "b": e["a"], "kind": e["k"],
                                  "text": f"What had been {self.nm(e['zp'])} {'bit' if e['k'] == 'bitten' else 'scratched'} "
                                          f"{self.nm(e['a'])}{in_room(e)}, {clock(e['t'])}."})
        people = []
        for p, ws in why.items():
            ws.sort(key=lambda w: (w[0], w[3]))
            f = fates.get(p, {"status": "unknown"})
            people.append({"id": p, "name": self.nm(p), "kind": ws[0][1], "why": ws[0][2], "also": [w[1] for w in ws[1:]],
                           "fate": f, "fate_text": fate_text(self.nm(p), f, clock, self.nm)})
        order = {"rescue": 0, "family": 1, "succession": 2, "encounter": 3, "bond": 4, "debt": 5, "errand": 6}
        people.sort(key=lambda r: (order.get(r["kind"], 9), r["fate"].get("t") is None, r["fate"].get("t") or 0))
        for gr in groups:
            fs = [fates.get(p, {}).get("status", "unknown") for p in gr["people"]]
            gr["counts"] = {s: fs.count(s) for s in ("alive", "dead", "outside", "unknown") if fs.count(s)}
            last_dead = max((fates[p]["t"] for p in gr["people"] if fates.get(p, {}).get("status") == "dead"), default=None)
            gr["last_death"] = last_dead
            gr["summary"] = (f"All {len(fs)} died; the last on {clock(last_dead)}." if fs and all(x == "dead" for x in fs)
                             else ", ".join(f"{n} {s}" for s, n in gr["counts"].items()) + " by the newest record.")
        upto = self.frontier if self.live else int(self.summary.get("ticks", 0)) - 1
        return {"id": pid, "name": self.nm(pid), "upto": upto, "upto_clock": clock(upto), "live": self.live,
                "ending": {**fates[pid], "text": fate_text(self.nm(pid), fates[pid], clock, self.nm)},
                "groups": groups, "links": links, "people": people}

    # ------------------------------------------------------------ fights
    def _engagements(self, evs: list, pid: int, z_me) -> list:
        """Someone's fights, one line per engagement: the sim logs a fight for every tick of contact,
        so back-to-back ticks in the same place are one engagement."""
        out, cur = [], None
        for eid, e in evs:
            xy = self.xy_of(e) or (0.0, 0.0)
            # near where the last tick of it was: a fight on the move (backing off down a road) is still one fight
            if cur and e["t"] - cur["t1"] <= ENGAGE_GAP and abs(xy[0] - cur["lx"]) + abs(xy[1] - cur["ly"]) <= ENGAGE_M:
                cur["evs"].append(e)
                cur["ids"].append(eid)
                cur["t1"], cur["lx"], cur["ly"] = e["t"], xy[0], xy[1]
            else:
                cur = {"evs": [e], "ids": [eid], "t1": e["t"], "x": xy[0], "y": xy[1], "lx": xy[0], "ly": xy[1]}
                out.append(cur)
        return [self._engagement_line(g, pid, z_me) for g in out]

    def _engagement_line(self, g: dict, pid: int, z_me) -> dict:
        """One engagement, as a line in someone's combat history."""
        m = _merge_fights(g["evs"])
        me = m["p"].get(pid)
        if me is not None:
            side, how, kills = "alive", me["how"] or ("fought" if me["w"] else ""), me["kills"]
            if z_me is not None and z_me in m["z"]:
                how = "rose"                      # died in it and got back up while it was still going
        else:                                     # one of the dead that was once them
            r = m["z"].get(z_me) if z_me is not None else None
            side, how, kills = "dead", (r["end"] if r else None) or "", 0
            if r and r["got"] is not None:
                how = (how + ", " if how else "") + "got " + self.nm(r["got"])
        e0 = g["evs"][0]
        b = next((e["bld"] for e in g["evs"] if isinstance(e.get("bld"), int)), None)
        return {"ids": g["ids"], "t": e0["t"], "t1": g["t1"], "ticks": len(g["evs"]), "ph": m["ph"], "side": side,
                "how": how, "kills": kills, "n_p": len(m["p"]), "n_z": len(m["z"]),
                "down": sum(1 for r in m["z"].values() if r["end"] == "down"),
                "where": self.gz.building(b) if b is not None else None, "night": m["night"], "x": g["x"], "y": g["y"]}

    def _living_line(self, eid: int, e: dict, pid: int) -> dict:
        """A fight with the living, as a line in someone's combat history."""
        role, how = _living_roles(e).get(pid, ("there", ""))
        xy = self.xy_of(e)
        b = e.get("bld")
        return {"ids": [eid], "t": e["t"], "t1": e["t"], "ticks": 1, "ph": "living", "side": "living", "kind": e["k"],
                "role": role, "how": how, "kills": 0, "text": self.headline(e) or self._plain(e) or e["k"],
                "where": self.gz.building(b) if isinstance(b, int) else None, "night": bool(e.get("night")),
                "x": xy[0] if xy else None, "y": xy[1] if xy else None}

    def _person_info(self, c, pid: int) -> dict:
        pr = c.execute("SELECT j FROM people WHERE id=?", (pid,)).fetchone()
        if not pr:
            return {"name": self.nm(pid)}
        p = json.loads(pr[0])
        st = p.get("stats") or {}
        return {"name": p["name"], "age": p["age"], "job": p["job"],
                "melee": st.get("melee"), "firearm": st.get("firearm"), "nerve": st.get("nerve")}

    def living_fight(self, eid: int) -> dict | None:
        """Everyone in one fight between the living: what they were in it and how it ended for them."""
        c = self.db()
        row = c.execute("SELECT j FROM ev WHERE id=?", (eid,)).fetchone()
        if not row:
            return None
        e = json.loads(row[0])
        if e["k"] not in LIVING_FIGHTS:
            return None
        xy = self.xy_of(e)
        b = e.get("bld")
        people = [{"id": i, **self._person_info(c, i), "role": r, "how": h} for i, (r, h) in _living_roles(e).items()]
        return {"living": True, "kind": e["k"], "t": e["t"], "text": self.headline(e) or self._plain(e) or e["k"],
                "where": self.gz.building(b) if isinstance(b, int) else None, "night": bool(e.get("night")),
                "shots": e.get("shots"), "d": e.get("d"), "food": e.get("food"),
                "x": xy[0] if xy else None, "y": xy[1] if xy else None, "people": people}

    def combat(self, eids: list) -> dict | None:
        """Everyone in one engagement: who they were, what they had, what they did, how it ended for them."""
        c = self.db()
        if len(eids) == 1:
            k = c.execute("SELECT k FROM ev WHERE id=?", (eids[0],)).fetchone()
            if k and k[0] in LIVING_FIGHTS:
                return self.living_fight(eids[0])
        evs = []
        for eid in eids[:2000]:
            row = c.execute("SELECT j FROM ev WHERE id=? AND k='combat'", (eid,)).fetchone()
            if row:
                evs.append(json.loads(row[0]))
        if not evs:
            return None
        evs.sort(key=lambda e: e["t"])
        m = _merge_fights(evs)
        ids = set(m["p"])
        zp = {}
        for z in m["z"]:
            got = c.execute("SELECT p FROM zmap WHERE z=?", (z,)).fetchone()
            if got:
                zp[z] = got[0]
                ids.add(got[0])
        info = {}
        for pid in ids:
            pr = c.execute("SELECT j FROM people WHERE id=?", (pid,)).fetchone()
            if pr:
                p = json.loads(pr[0])
                st = p.get("stats") or {}
                info[pid] = {"name": p["name"], "age": p["age"], "job": p["job"],
                             "melee": st.get("melee"), "firearm": st.get("firearm"), "nerve": st.get("nerve")}

        def gear(g):
            return [nm for bit, nm in GEAR.items() if g and g & bit]

        rose = set(zp.values())                   # died during it and got back up, still in it
        people = [{"id": i, **info.get(i, {"name": self.nm(i)}), "weapon": r["w"], "shots": r["shots"], "hits": r["hits"],
                   "kills": r["kills"], "how": "rose" if i in rose else r["how"] or ("fought" if r["w"] else "did not fight"),
                   "gear": gear(r["gear"])}
                  for i, r in m["p"].items()]
        dead = []
        for z, r in m["z"].items():
            was = zp.get(z)
            dead.append({"z": z, "kind": r["kind"] or "ordinary", "end": r["end"] or "still standing",
                         "by": [{"id": b, "name": self.nm(b)} for b in r["by"]],
                         "got": {"id": r["got"], "name": self.nm(r["got"])} if r["got"] is not None else None,
                         "was": {"id": was, **info.get(was, {"name": self.nm(was)})} if was is not None else None,
                         "gear": gear(r["gear"])})
        e0 = evs[0]
        xy = self.xy_of(e0)
        b = next((e["bld"] for e in evs if isinstance(e.get("bld"), int)), None)
        fl = next((e["fl"] for e in evs if e.get("fl") is not None), None)
        return {"t": e0["t"], "t1": evs[-1]["t"], "ticks": len(evs), "ph": m["ph"], "night": m["night"],
                "where": self.gz.building(b) if b is not None else None, "floor": fl,
                "x": xy[0] if xy else None, "y": xy[1] if xy else None, "people": people, "dead": dead}

    def building(self, b: int) -> dict:
        """A building's name, what it holds and what happened there."""
        w = self.world
        name = self.gz.building(b)
        ids = [pid for (pid,) in self.db().execute("SELECT id FROM people WHERE json_extract(j, '$.home') = ?", (b,))]
        residents = [{"id": pid, "name": self.names.get(pid, "")} for pid in ids[:40]]
        # the rooms (rooms.py), made the same way the sim made them: a run with interiors on puts
        # each person's and each of the dead's room in the frames, as an index into their floor's list
        rooms = room_layout(int(w["b_type"][b]), int(w["b_floors"][b]), int(w["b_cap"][b]), len(ids)) \
            if b < len(w["b_type"]) else None
        evs = []
        pat = f'%"bld":{b},%'
        pat2 = f'%"bld":{b}}}'
        for (j,) in self.db().execute("SELECT j FROM ev WHERE (j LIKE ? OR j LIKE ?) AND k NOT IN ('decide','learn','trust','scavenged') ORDER BY CASE WHEN k IN ('refuge_fell','refuge_toll') THEN 0 ELSE 1 END, id DESC LIMIT 400", (pat, pat2)):
            e = json.loads(j)
            h = self.headline(e) or self._plain(e)
            if h:
                evs.append({"t": e["t"], "k": e["k"], "text": h, "a": e.get("a")})
        return {"id": b, "name": name, "type": B_NAMES.get(int(w["b_type"][b]), "building"),
                "floors": int(w["b_floors"][b]), "cap": int(w["b_cap"][b]), "hp0": float(w["b_hp"][b]),
                "food0": float(w["b_food"][b]), "x": float(self.bx[b]), "y": float(self.by[b]),
                "residents": residents, "events": sorted(evs, key=lambda e: e["t"]), "rooms": rooms}

    def _plain(self, e: dict) -> str | None:
        k = e["k"]
        nm = self.nm
        if k == "bitten":
            return f"{nm(e['a'])} is bitten{in_room(e) or ' here'}."
        if k == "death":
            return f"{nm(e['a'])} dies here ({e.get('cause')})."
        if k == "turned":
            return f"{nm(e['a'])} dies{in_room(e)} and gets back up."
        if k == "kill":
            return f"{nm(e['a'])} destroys {e.get('n', 1)} of the undead."
        if k == "took_in":
            return f"{nm(e['a'])} takes in {nm(e.get('b'))}."
        if k == "refused":
            return f"{nm(e['a'])} turns {nm(e.get('b'))} away."
        if k == "gate":
            return f"{nm(e['a'])} {'is let in' if e.get('ok') else 'is turned away'} at the gate."
        return None

    def zombie(self, z: int) -> dict:
        r = self.db().execute("SELECT p, t FROM zmap WHERE z=?", (z,)).fetchone()
        if r is None:
            return {"z": z, "person": None}
        return {"z": z, "person": r[0], "name": self.nm(r[0]), "since": r[1]}

    def search(self, q: str) -> list:
        q = q.strip().lower()
        if not q:
            return []
        if q.lstrip("#").isdigit():
            pid = int(q.lstrip("#"))
            return [{"id": pid, "name": self.nm(pid)}] if pid in self.names else []
        out = []
        for pid, name in self.names.items():
            if q in name.lower():
                out.append({"id": pid, "name": name})
                if len(out) >= 40:
                    break
        return out

    def specials(self) -> list:
        """Every special infected the run made: [zombie id, kind code] (1 brute, 2 howler, 3 lurker, 4 runner)."""
        code = {"brute": 1, "howler": 2, "lurker": 3, "runner": 4}
        out = []
        for (j,) in self.db().execute("SELECT j FROM ev WHERE k = 'special' ORDER BY id"):
            e = json.loads(j)
            if isinstance(e.get("z"), int) and e.get("kind") in code:
                out.append([e["z"], code[e["kind"]]])
        return out

    def top(self) -> list:
        if self.live:                 # the miner reads the whole run (summary, lives): it waits for the end
            return []
        cache = self.dir / "viewer_top.json"
        if cache.exists() and cache.stat().st_mtime >= max((self.dir / "events.jsonl.gz").stat().st_mtime,
                                                          Path(__file__).stat().st_mtime):
            return json.loads(cache.read_text(encoding="utf-8"))
        m = mine_run(self.dir, top=25)["top"]
        for r in m:
            r["changes"] = {k: list(v) for k, v in r["changes"].items()}
        cache.write_text(json.dumps(m), encoding="utf-8")
        return m


def make_handler(run: Run):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, fmt, *args):   # quiet
            pass

        def _send(self, body: bytes, ctype: str, code: int = 200):
            self.send_response(code)
            self.send_header("Content-Type", ctype)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(body)

        def _json(self, obj, code: int = 200):
            self._send(json.dumps(obj, separators=(",", ":")).encode("utf-8"), "application/json", code)

        def do_GET(self):
            u = urlparse(self.path)
            path = u.path
            qs = parse_qs(u.query)
            try:
                if path == "/api/meta":
                    return self._json(run.meta_json())
                if path == "/api/roads.bin":
                    return self._send(run.roads_bin(), "application/octet-stream")
                if path == "/api/buildings.bin":
                    return self._send(run.buildings_bin(), "application/octet-stream")
                if path == "/api/bfront.bin":
                    return self._send(run.bfront_bin(), "application/octet-stream")
                if path == "/api/bflags.bin":
                    return self._send(run.bflags_bin(), "application/octet-stream")
                if path == "/api/looks.bin":
                    return self._send(run.looks_bin(), "application/octet-stream")
                if path == "/api/history":
                    return self._json(run.history_json())
                if path == "/api/rooms":
                    return self._json(run.rooms_json([int(x) for x in qs.get("b", [""])[0].split(",") if x.strip().lstrip("-").isdigit()]))
                if path == "/api/power":
                    return self._json(run.power_json())
                if path == "/api/polys.bin":
                    return self._send(run.polys_bin(), "application/octet-stream")
                if path == "/api/elev.bin":
                    return self._send(run.elev_bin(), "application/octet-stream")
                if path == "/api/water.bin":
                    return self._send(run.water_bin(), "application/octet-stream")
                if path.startswith("/api/day/"):
                    after = int(qs.get("after", ["-1"])[0])
                    return self._send(run.day_bin(int(path.rsplit("/", 1)[1]), after=after), "application/octet-stream")
                if path == "/api/events":
                    return self._json(run.events(int(qs["t0"][0]), int(qs["t1"][0])))
                if path.startswith("/api/person/"):
                    p = run.person(int(path.rsplit("/", 1)[1]))
                    return self._json(p if p else {"error": "no such person"}, 200 if p else 404)
                if path == "/api/stories":
                    return self._json(run.stories_json(qs.get("scope", ["people"])[0]))
                if path.startswith("/api/story/"):
                    from urllib.parse import unquote
                    r = run.story_json(unquote(path[len("/api/story/"):]))
                    return self._json(r if r else {"error": "no such story"}, 200 if r else 404)
                if path.startswith("/api/next/"):
                    n = run.next_json(int(path.rsplit("/", 1)[1]))
                    return self._json(n if n else {"error": "no such person"}, 200 if n else 404)
                if path.startswith("/api/building/"):
                    return self._json(run.building(int(path.rsplit("/", 1)[1])))
                if path.startswith("/api/combat/"):
                    f = run.combat([int(x) for x in path.rsplit("/", 1)[1].split(",") if x])
                    return self._json(f if f else {"error": "no such fight"}, 200 if f else 404)
                if path.startswith("/api/zombie/"):
                    return self._json(run.zombie(int(path.rsplit("/", 1)[1])))
                if path == "/api/names":
                    n = int(run.summary["population"])
                    return self._json([run.names.get(i, "") for i in range(n)])
                if path == "/api/search":
                    return self._json(run.search(qs.get("q", [""])[0]))
                if path == "/api/top":
                    return self._json(run.top())
                if path == "/api/specials":
                    return self._json(run.specials())
                # static files
                rel = "index.html" if path in ("/", "") else path.lstrip("/")
                f = (STATIC / rel).resolve()
                if STATIC.resolve() not in f.parents or not f.is_file():
                    return self._send(b"not found", "text/plain", 404)
                ctype = mimetypes.guess_type(f.name)[0] or "application/octet-stream"
                if f.suffix == ".js":
                    ctype = "text/javascript"
                return self._send(f.read_bytes(), ctype)
            except Exception as ex:  # report, don't crash the server
                return self._json({"error": f"{type(ex).__name__}: {ex}"}, 500)

    return Handler


def serve(run_dir: str | Path, port: int = 8765, host: str = "127.0.0.1", rebuild: bool = False) -> None:
    run = Run(Path(run_dir), rebuild=rebuild)
    run.prewarm()
    httpd = ThreadingHTTPServer((host, port), make_handler(run))
    print(f"viewer for {run_dir}: http://{host}:{port}/", flush=True)
    try:
        httpd.serve_forever()
    except KeyboardInterrupt:
        pass
