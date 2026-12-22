//! Phase 3 D1: saves. A run stopped and carried on is the run that was never stopped; a save cut
//! short at any point leaves the one before; a damaged save is never played.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use common::start_as;
use serde_json::{json, Value};
use sim_core::fixture::Array;
use sim_core::save::archive::{Reader, Writer};
use sim_core::save::disk::Disk;
use sim_core::save::{digest, Kind, Policy, Restored, Store};
use sim_core::state::codec::Source;
use sim_core::state::Snapshot;
use sim_core::tick::Run;

/// A folder of its own for a test, gone when it is done.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("zsim-save-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn copy(&self, name: &str) -> Dir {
        let d = Dir::new(name);
        for sub in ["", "ck", "hist"] {
            fs::create_dir_all(d.0.join(sub)).unwrap();
            for f in files(&self.0.join(sub)) {
                fs::copy(&f, d.0.join(sub).join(f.file_name().unwrap())).unwrap();
            }
        }
        d
    }

    fn ck(&self, seq: u64) -> PathBuf {
        self.0.join(format!("ck/{seq:08}.zsav"))
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn files(d: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(d).unwrap().map(|f| f.unwrap().path()).filter(|p| p.is_file()).collect();
    v.sort();
    v
}

/// The small county with an outbreak.
fn county() -> (Snapshot, Vec<u8>) {
    static C: OnceLock<(Snapshot, Vec<u8>)> = OnceLock::new();
    C.get_or_init(|| start_as(&[])).clone()
}

fn made(d: &Dir, every: i64) -> (Store, Run) {
    let (snap, native) = county();
    let (mut s, r) = Store::create(&d.0, snap, native).unwrap();
    s.policy = Policy { every, ..Policy::default() };
    (s, r)
}

fn play(s: &mut Store, r: &mut Run, ticks: i64) {
    for _ in 0..ticks {
        r.run_ticks(1, "day").unwrap();
        s.after_tick(r).unwrap();
    }
}

/// What a run is and all that happened in it, saved or not.
fn whole(s: &Store, r: &Run) -> (String, Vec<String>) {
    let mut log = s.head().map_or(vec![], |h| s.log(h, i64::MIN, i64::MAX).unwrap());
    log.extend(r.snap.meta.events.iter().cloned());
    // where everyone was is there too, without a gap or a tick told twice
    let past = s.history_of(r).unwrap();
    assert_eq!(past.recorded(), [(0, r.sim().tick)]);
    let there = past.now().frame().unwrap().unwrap();
    assert!(there.people.iter().zip(&r.sim().H.b.data).all(|(p, &b)| p.at == b || p.at < 0 && (b < 0 || p.at < -1)));
    (digest(&r.snap).unwrap(), log)
}

/// Two days of an outbreak, played through and never saved: what every other way of playing them
/// must come to.
fn straight(ticks: i64) -> (String, Vec<String>) {
    static S: OnceLock<BTreeMap<i64, (String, Vec<String>)>> = OnceLock::new();
    let marks = [10, 24, 30, 60, 576];
    let all = S.get_or_init(|| {
        let (snap, native) = county();
        let mut r = common::attached(snap, &native);
        let mut out = BTreeMap::new();
        for m in marks {
            r.run_ticks(m - r.sim().tick, "day").unwrap();
            out.insert(m, (digest(&r.snap).unwrap(), r.snap.meta.events.clone()));
        }
        out
    });
    all[&ticks].clone()
}

/// Two days with the app closed ten times, at any hour and mostly not when a checkpoint had just
/// been made: the people, the dead and every line of the log are those of a run never stopped.
#[test]
fn closed_and_opened_it_is_the_same_run() {
    let d = Dir::new("resume");
    let (mut s, mut r) = made(&d, 24);
    let mut lost = 0;
    for stop in [1, 13, 47, 48, 101, 210, 287, 288, 289, 430, 576] {
        while r.sim().tick < stop {
            play(&mut s, &mut r, 1);
        }
        drop((s, r)); // as a phone ends a process: nobody is asked
        s = Store::open(&d.0).unwrap();
        s.policy.every = 24;
        let back = s.restore_latest().unwrap();
        assert!(back.skipped.is_empty() && back.lost_history.is_empty() && back.other_engine.is_none());
        r = back.run;
        assert_eq!(r.sim().tick, stop / 24 * 24, "not back at the last checkpoint");
        lost += stop - r.sim().tick;
    }
    assert!(lost > 60, "no ticks had to be played again: {lost}");
    let (state, log) = whole(&s, &r);
    let (state2, log2) = straight(576);
    assert_eq!(log.len(), log2.len());
    assert!(log.iter().zip(&log2).all(|(a, b)| a == b), "the log differs");
    assert_eq!(state, state2);
    // days that are over are one part each
    let parts = &s.head().unwrap().history;
    assert_eq!(parts.iter().map(|p| p.day).collect::<Vec<_>>(), [0, 1, 2]);
    let h = s.head().unwrap();
    let day2 = s.log(h, 288, 576).unwrap();
    assert!(day2.iter().eq(log2.iter().filter(|l| (288..576).contains(&sim_core::save::store::tick_of(l).unwrap()))));
}

/// Saving stops at every single thing it does to the disk, as a killed process or a full disk
/// would: the checkpoint before, or the new one if it was done, is there and plays on to the
/// same end. And a process that lives on after the failure saves the next time.
#[test]
fn cut_short_anywhere_it_can_go_on() {
    let d = Dir::new("cut");
    let (mut s, mut r) = made(&d, 0);
    play(&mut s, &mut r, 10);
    s.checkpoint(&mut r, None).unwrap();
    drop((s, r));
    let run = |d: &Dir, stop: Option<u64>| {
        let mut s = Store::open(&d.0).unwrap();
        let mut r = s.restore_latest().unwrap().run;
        r.run_ticks(24 - r.sim().tick, "day").unwrap();
        let ops = s.disk.ops();
        if let Some(n) = stop {
            s.disk.stop_after(n);
        }
        let ok = s.checkpoint(&mut r, None).is_ok();
        (ok, s.disk.ops() - ops, s, r)
    };
    let ops = {
        let c = d.copy("cut-all");
        let (ok, n, ..) = run(&c, None);
        assert!(ok);
        n
    };
    assert!(ops > 8, "{ops} operations");
    let (mut before, mut after) = (0, 0);
    for n in 0..ops {
        let c = d.copy("cut-one");
        let (ok, _, s, mut r) = run(&c, Some(n));
        assert_eq!(r.sim().log.n as usize, straight(24).1.len(), "the failed save lost some of the log");
        // killed there: opened again
        drop(s);
        let mut s = Store::open(&c.0).unwrap();
        let left = [files(&c.0), files(&c.0.join("ck")), files(&c.0.join("hist"))].concat();
        assert!(!left.iter().any(|f| f.to_string_lossy().ends_with(".tmp")), "cut at {n}: {left:?}");
        let back = s.restore_latest().unwrap();
        assert!(back.skipped.is_empty() && back.lost_history.is_empty(), "cut at {n}: a broken save was left");
        let mut again = back.run;
        match again.sim().tick {
            10 => before += 1,
            24 => after += 1,
            t => panic!("cut at {n}: at tick {t}"),
        }
        assert!(!ok || again.sim().tick == 24, "cut at {n}: it said it was saved");
        again.run_ticks(30 - again.sim().tick, "day").unwrap();
        s.checkpoint(&mut again, None).unwrap();
        assert!(whole(&s, &again) == straight(30), "cut at {n}: not the same run after");
        // the disk was full for a while, and the process lived
        if !ok && n % 3 == 0 {
            drop(s);
            let c = d.copy("cut-alive");
            let mut s = Store::open(&c.0).unwrap();
            r = s.restore_latest().unwrap().run;
            r.run_ticks(24 - 10, "day").unwrap();
            s.disk.stop_after(n);
            s.checkpoint(&mut r, None).unwrap_err();
            s.disk = Disk::default();
            r.run_ticks(6, "day").unwrap();
            s.checkpoint(&mut r, None).unwrap();
            assert!(whole(&s, &r) == straight(30), "a failed save at {n} changed the run");
        }
    }
    assert!(before > 4 && after > 0, "{before} before, {after} after");
}

/// Making a run can be cut short too: then there is no run, and it can be made again.
#[test]
fn cut_short_at_the_start_there_is_no_run() {
    let (snap, native) = county();
    let make = |d: &Dir, stop: u64| {
        let disk = Disk::default();
        disk.stop_after(stop);
        Store::create_on(disk, &d.0, snap.clone(), native.clone())
    };
    let d = Dir::new("start");
    let mut n = 0;
    while let Err(e) = make(&d, n) {
        assert_eq!(e.kind, Kind::Io, "{e}");
        match Store::open(&d.0) {
            Err(e) => assert_eq!(e.kind, Kind::Missing),
            // named, and only the folder not yet synced: whole
            Ok(mut s) => {
                s.restore_latest().unwrap();
                fs::remove_file(d.0.join("base.zsav")).unwrap();
            }
        }
        n += 1;
    }
    assert!(n > 10, "{n}");
    // and there it is, once
    assert_eq!(make(&d, u64::MAX / 2).err().unwrap().kind, Kind::Refused);
}

/// A checkpoint that is damaged, cut off, emptied or not a save at all is passed over for the one
/// before, and said to be; when none is left that is said too, not a new game begun.
#[test]
fn a_damaged_save_is_passed_over() {
    let d = Dir::new("damage");
    let (mut s, mut r) = made(&d, 10);
    play(&mut s, &mut r, 30);
    drop((s, r));
    let good = fs::read(d.ck(3)).unwrap();
    let mut flipped = good.clone();
    flipped[good.len() / 2] ^= 4;
    let spoilt = [
        (flipped, Kind::Damaged),
        (good[..good.len() - 1].to_vec(), Kind::Incomplete),
        (good[..good.len() / 2].to_vec(), Kind::Incomplete),
        (vec![], Kind::Incomplete),
        (vec![0; good.len()], Kind::NotASave),
        (b"hello there, this is no save".to_vec(), Kind::NotASave),
    ];
    for (bytes, kind) in spoilt {
        fs::write(d.ck(3), &bytes).unwrap();
        let mut s = Store::open(&d.0).unwrap();
        let back = s.restore_latest().unwrap();
        assert_eq!(back.skipped.iter().map(|x| x.1.kind).collect::<Vec<_>>(), [kind], "{:?}", back.skipped);
        assert_eq!(back.from.unwrap().tick, 20);
        let mut r = back.run;
        r.run_ticks(10, "day").unwrap();
        // the next save does not take the damaged one's number
        assert_eq!(s.checkpoint(&mut r, None).unwrap().seq, 4);
        assert!(whole(&s, &r) == straight(30));
        s.delete(4).unwrap();
    }
    for k in 1..=2 {
        fs::write(d.ck(k), &good[..100]).unwrap();
    }
    let mut s = Store::open(&d.0).unwrap();
    let e = s.restore_latest().err().unwrap();
    assert!(e.what.contains("none of the 3 saves"), "{e}");
    assert_eq!(s.restore_start().unwrap().run.sim().tick, 0);
}

/// The save that was gone back to because a newer one is damaged stays until there are enough
/// good ones after it, whether the damage was found by a restore or nobody has met it yet, and
/// with the app closed in between.
#[test]
fn the_last_good_save_stays() {
    let d = Dir::new("fallback");
    let (mut s, mut r) = made(&d, 10);
    play(&mut s, &mut r, 20);
    drop((s, r));
    let flip = |f: PathBuf| {
        let mut b = fs::read(&f).unwrap();
        b[40] ^= 1; // the state, not the index: the list still shows it
        fs::write(&f, b).unwrap();
    };
    let ticks = |s: &Store| s.list().unwrap().iter().map(|c| c.1.as_ref().unwrap().tick).collect::<Vec<_>>();
    let keep = |keep| Policy { every: 10, keep, keep_days: 0 };
    // wrong in its bytes, or every byte as written but no state that can be played
    let wrong = |f: PathBuf| rewrite(&f, |m| m["tick"] = json!(19));

    for (met, bytes) in [(true, true), (false, true), (true, false)] {
        let d = d.copy("fallback-2");
        if bytes {
            flip(d.ck(2))
        } else {
            wrong(d.ck(2))
        };
        let mut s = Store::open(&d.0).unwrap();
        s.policy = keep(2);
        let back = if met { s.restore_latest() } else { s.restore(1) }.unwrap();
        assert_eq!((back.skipped.len(), back.from.unwrap().seq), (usize::from(met), 1));
        let mut r = back.run;
        play(&mut s, &mut r, 10);
        let listed = if bytes { 20 } else { 19 };
        assert_eq!(ticks(&s), [10, listed, 20], "met: {met}");
        drop((s, r));
        // the new one goes bad too: there is still one to play
        let new = fs::read(d.ck(3)).unwrap();
        flip(d.ck(3));
        let mut s = Store::open(&d.0).unwrap();
        let back = s.restore_latest().unwrap();
        assert_eq!((back.skipped.len(), back.from.as_ref().unwrap().seq), (2, 1));
        assert!(whole(&s, &back.run) == straight(10));
        drop(s);

        // opened again, three to keep: the damaged one still does not count
        fs::write(d.ck(3), new).unwrap();
        let mut s = Store::open(&d.0).unwrap();
        s.policy = keep(3);
        let mut r = s.restore_latest().unwrap().run;
        play(&mut s, &mut r, 10);
        if bytes {
            assert_eq!(ticks(&s), [10, 20, 20, 30]);
        }
        assert!(whole(&s, &r) == straight(30));
        // enough good ones: both go
        play(&mut s, &mut r, 10);
        assert_eq!(ticks(&s), [20, 30, 40]);
    }
}

/// Every byte of a small file changed, one at a time, and the file cut off at every length: it is
/// refused, or what is read is what was written; nothing panics.
#[test]
fn no_byte_can_change_unseen() {
    let d = Dir::new("bytes");
    let f = d.0.join("x.zsav");
    let long: Vec<i32> = (0..400).map(|x| x % 7).collect();
    let mut b = vec![];
    let mut w = Writer::new(&mut b, None).unwrap();
    w.put_array("long".into(), &Array::I32(&long));
    w.put_array("few".into(), &Array::F64(&[0.5, f64::NAN, -0.0]));
    w.put_array("none".into(), &Array::U8(&[]));
    let (id, size) = w.finish(json!({"what": "test"})).unwrap();
    assert_eq!(size as usize, b.len());
    let read = |b: &[u8]| {
        fs::write(&f, b).unwrap();
        let r = Reader::open(&f)?;
        let mut v = vec![r.id.clone(), r.meta.to_string()];
        for n in r.names() {
            let (dt, c) = r.column(&n).map_err(|e| sim_core::save::SaveError::new(Kind::Damaged, e.to_string()))?;
            v.push(format!("{n} {} {c:?}", dt.as_str()));
        }
        Ok::<_, sim_core::save::SaveError>(v)
    };
    let good = read(&b).unwrap();
    assert_eq!(good[0], id);
    let mut same = 0;
    for i in 0..b.len() {
        for bit in [0, 7] {
            let mut c = b.clone();
            c[i] ^= 1 << bit;
            match read(&c) {
                Ok(v) => {
                    assert_eq!(v, good, "byte {i}");
                    same += 1;
                }
                Err(e) => assert!(e.kind != Kind::Newer || (8..12).contains(&i), "byte {i}: {e}"),
            }
        }
        assert!(matches!(read(&b[..i]).unwrap_err().kind, Kind::Incomplete), "cut at {i}");
    }
    // the padding of the head and the tail, and the odd unused bit at the end of a packed block
    assert!(same <= 24, "{same} changes went unseen");
}

/// A file with its index changed: what another version of the engine might have written.
fn rewrite(f: &Path, change: impl FnOnce(&mut Value)) {
    let base = std::sync::Arc::new(Reader::open(&f.parent().unwrap().join("../base.zsav")).unwrap());
    let r = Reader::open(f).unwrap().with_base(&base).unwrap();
    let mut out = vec![];
    let mut w = Writer::new(&mut out, Some(base.as_base())).unwrap();
    for n in r.names() {
        let (d, b) = r.column(&n).unwrap();
        w.put_bytes(n, d, &b);
    }
    let mut m = r.meta.clone();
    change(&mut m);
    w.finish(m).unwrap();
    fs::write(f, out).unwrap();
}

/// Saves of other versions: the state laid out as this engine reads it goes on, and it is said
/// that the run is no longer a fresh run's; a layout it does not know, or a newer file format, is
/// refused and nothing older is played in its place, nor is any of its history thrown away.
#[test]
fn other_versions() {
    let d = Dir::new("versions");
    let (mut s, mut r) = made(&d, 10);
    play(&mut s, &mut r, 20);
    drop((s, r));
    let good = fs::read(d.ck(2)).unwrap();
    let first = fs::read(d.ck(1)).unwrap();

    rewrite(&d.ck(2), |m| m["engines"] = json!([[0, 0]]));
    let mut s = Store::open(&d.0).unwrap();
    let Restored { mut run, other_engine, .. } = s.restore_latest().unwrap();
    assert_eq!(other_engine, Some(0));
    run.run_ticks(1, "day").unwrap();
    assert_eq!(s.checkpoint(&mut run, None).unwrap().engines, [(0, 0), (sim_core::ENGINE_REV, 20)]);
    s.delete(3).unwrap();

    for (engine, kind) in [(json!(99), Kind::Newer), (json!(0), Kind::Unsupported)] {
        fs::write(d.ck(2), &good).unwrap();
        rewrite(&d.ck(2), |m| {
            m["engine"] = engine;
            m["state"]["schema_hash"] = json!("another");
        });
        drop(s);
        s = Store::open(&d.0).unwrap();
        assert_eq!(s.restore_latest().err().unwrap().kind, kind);
    }

    // its layout has not changed, only what it does: still not for us to play or to tidy away
    fs::write(d.ck(2), &good).unwrap();
    rewrite(&d.ck(2), |m| m["engine"] = json!(sim_core::ENGINE_REV + 1));
    let theirs = fs::read(d.ck(2)).unwrap();
    let past: Vec<_> = Reader::open(&d.ck(2)).unwrap().meta["history"].as_array().unwrap().clone();
    let past: Vec<PathBuf> = past.iter().map(|p| d.0.join("hist").join(p[0].as_str().unwrap())).collect();
    assert_eq!(s.restore_latest().err().unwrap().kind, Kind::Newer);
    assert_eq!(s.restore(2).err().unwrap().kind, Kind::Newer);
    assert_eq!(s.list().unwrap()[1].1.as_ref().unwrap_err().kind, Kind::Newer);
    let mut r = s.restore(1).unwrap().run;
    s.policy = Policy { every: 1, keep: 2, keep_days: 0 };
    play(&mut s, &mut r, 12);
    let ticks: Vec<_> = s.list().unwrap().iter().map(|c| c.1.as_ref().ok().map(|c| c.tick)).collect();
    assert_eq!(ticks, [None, Some(21), Some(22)], "past what is kept");
    assert!(fs::read(d.ck(2)).unwrap() == theirs && past.iter().all(|f| f.exists()));
    // the first save is tidied away by now: back to where it was for what follows
    fs::write(d.ck(1), &first).unwrap();
    for seq in [13, 14] {
        s.delete(seq).unwrap();
    }

    let mut newer = good.clone();
    let n = newer.len();
    newer[8] += 1;
    newer[n - 16] += 1;
    fs::write(d.ck(2), &newer).unwrap();
    assert_eq!(s.restore_latest().err().unwrap().kind, Kind::Newer);
    let parts = files(&d.0.join("hist")).len();
    let mut r = s.restore(1).unwrap().run;
    s.policy.every = 1;
    play(&mut s, &mut r, 6);
    assert!(d.ck(2).exists() && files(&d.0.join("hist")).len() >= parts);
    fs::write(d.ck(2), &good).unwrap();
    assert!(s.restore(2).unwrap().lost_history.is_empty(), "the past of a save it could not read is gone");

    drop(s);
    let d = Dir::new("versions-base");
    drop(made(&d, 0));
    let base = Reader::open(&d.0.join("base.zsav")).unwrap();
    let mut out = vec![];
    let mut w = Writer::new(&mut out, None).unwrap();
    for n in base.names() {
        let (dt, b) = base.column(&n).unwrap();
        w.put_bytes(n, dt, &b);
    }
    let mut m = base.meta.clone();
    m["engine"] = json!(sim_core::ENGINE_REV + 1);
    w.finish(m).unwrap();
    fs::write(d.0.join("base.zsav"), out).unwrap();
    assert_eq!(Store::open(&d.0).unwrap().restore_latest().err().unwrap().kind, Kind::Newer);
}

/// Going back to a named save and playing on: the save made later keeps its own past and can
/// still be opened; with nothing changed the same days come again. A named save is never tidied
/// away, automatic ones are, and with them the history nobody needs.
#[test]
fn going_back() {
    let d = Dir::new("back");
    let (mut s, mut r) = made(&d, 0);
    play(&mut s, &mut r, 10);
    let first = s.checkpoint(&mut r, Some("before the storm")).unwrap().seq;
    play(&mut s, &mut r, 20);
    let later = s.checkpoint(&mut r, Some("after")).unwrap().seq;

    let mut r = s.restore(first).unwrap().run;
    assert_eq!(r.sim().tick, 10);
    r.kill(0, 2).unwrap(); // here it goes another way
    s.policy = Policy { every: 1, keep: 2, keep_days: 0 };
    play(&mut s, &mut r, 14);
    assert!(whole(&s, &r) != straight(24));
    let list = s.list().unwrap();
    let list: Vec<_> = list.iter().map(|x| x.1.as_ref().unwrap()).collect();
    assert_eq!(
        list.iter().map(|c| (c.seq, c.parent, c.tick, c.name.as_deref())).collect::<Vec<_>>(),
        [
            (1, None, 10, Some("before the storm")),
            (2, Some(1), 30, Some("after")),
            (15, Some(14), 23, None),
            (16, Some(15), 24, None)
        ]
    );
    let r = s.restore(later).unwrap().run;
    assert!(whole(&s, &r) == straight(30), "the later save lost its past");
    let r = s.restore(first).unwrap().run;
    assert!(whole(&s, &r) == straight(10));

    // only what the four need is left
    let needed: std::collections::BTreeSet<_> =
        list.iter().flat_map(|c| c.history.iter().map(|p| p.file.clone())).collect();
    assert_eq!(files(&d.0.join("hist")).len(), needed.len());
    for seq in [2, 15, 16] {
        s.delete(seq).unwrap();
    }
    assert_eq!(files(&d.0.join("hist")).len(), 1);
}

/// The last checkpoint of each day is kept for as many days as asked.
#[test]
fn a_save_a_day() {
    let d = Dir::new("days");
    let (mut s, mut r) = made(&d, 96);
    s.policy.keep_days = 2;
    s.policy.keep = 1; // still two: one to go back to
    play(&mut s, &mut r, 576);
    let ticks: Vec<i64> = s.list().unwrap().iter().map(|c| c.1.as_ref().unwrap().tick).collect();
    assert_eq!(ticks, [288, 480, 576]);
}

/// A part of the past that is damaged is reported, and the run is still played.
#[test]
fn a_hole_in_the_past() {
    let d = Dir::new("hole");
    let (mut s, mut r) = made(&d, 10);
    play(&mut s, &mut r, 24);
    let parts = s.head().unwrap().history.clone();
    drop((s, r));
    fs::write(d.0.join("hist").join(&parts[0].file), b"").unwrap();
    let mut s = Store::open(&d.0).unwrap();
    let back = s.restore_latest().unwrap();
    assert_eq!(back.lost_history.iter().map(|x| &x.0).collect::<Vec<_>>(), [&parts[0]]);
    let mut r = back.run;
    s.policy.every = 10;
    r.run_ticks(4, "day").unwrap();
    play(&mut s, &mut r, 276);
    assert_eq!(s.head().unwrap().tick, 300);
    assert_eq!(digest(&r.snap).unwrap(), {
        let (snap, native) = county();
        let mut r = common::attached(snap, &native);
        r.run_ticks(300, "day").unwrap();
        digest(&r.snap).unwrap()
    });
    let h = s.head().unwrap().clone();
    assert!(s.log(&h, 0, 10).is_err() && !s.log(&h, 10, 20).unwrap().is_empty());
}

/// One bit wrong inside the packed lines of a part, with its index whole: the run is played as
/// ever, a restore does not notice, a full check does and says which part.
#[test]
fn a_full_check_reads_the_past() {
    let d = Dir::new("check");
    let (mut s, mut r) = made(&d, 10);
    play(&mut s, &mut r, 20);
    let ck = s.head().unwrap().clone();
    assert!(ck.history.len() == 2 && s.check_history(&ck.history).is_empty());
    drop((s, r));
    let f = d.0.join("hist").join(&ck.history[0].file);
    let mut b = fs::read(&f).unwrap();
    b[40] ^= 1; // the head is 16 bytes, then the lines
    fs::write(&f, &b).unwrap();
    assert_eq!(Reader::open(&f).unwrap().id, ck.history[0].id, "the index was hit, not the lines");
    let mut s = Store::open(&d.0).unwrap();
    let back = s.restore_latest().unwrap();
    assert!(back.from.unwrap().tick == 20 && back.skipped.is_empty() && back.lost_history.is_empty());
    let bad = s.check_history(&ck.history);
    assert_eq!(bad.iter().map(|x| (&x.0, x.1.kind)).collect::<Vec<_>>(), [(&ck.history[0], Kind::Damaged)]);
    let mut r = back.run;
    r.run_ticks(280, "day").unwrap();
    assert!(s.checkpoint(&mut r, None).unwrap().history.iter().any(|p| *p == ck.history[0]), "joined over a hole");
}

/// What is refused: a run open twice, saving in the middle of a tick, saving another run here,
/// a folder that is not a run, a base of another run. Looking on while it is played is not.
#[test]
fn refusals() {
    let d = Dir::new("refuse");
    let (mut s, mut r) = made(&d, 5);
    let kind = |e: sim_core::save::SaveError| e.kind;
    assert_eq!(Store::open(&d.0).err().map(kind), Some(Kind::Busy));
    let (snap, native) = start_as(&["run.seed=5"]);
    let e = Dir::new("refuse-other");
    let (_, mut other) = Store::create(&e.0, snap, native).unwrap();
    other.run_ticks(5, "day").unwrap();
    assert_eq!(s.checkpoint(&mut other, None).err().map(kind), Some(Kind::Refused), "another run");
    play(&mut s, &mut r, 5);
    let mut look = Store::open_read_only(&d.0).unwrap();
    assert_eq!(look.list().unwrap().len(), 1);
    let mut seen = look.restore_latest().unwrap().run;
    assert_eq!(look.checkpoint(&mut seen, None).err().map(kind), Some(Kind::Refused));
    assert_eq!(look.delete(1).err().map(kind), Some(Kind::Refused));

    play(&mut s, &mut r, 5);
    seen.run_ticks(1, "day").unwrap();
    assert_eq!(s.checkpoint(&mut seen, None).err().map(kind), Some(Kind::Refused), "from another of its saves");

    r.world_stage().unwrap();
    assert_eq!(s.checkpoint(&mut r, None).err().map(kind), Some(Kind::Refused));

    assert_eq!(Store::open(&std::env::temp_dir()).err().map(kind), Some(Kind::Missing));

    drop(s);
    fs::copy(e.0.join("base.zsav"), d.0.join("base.zsav")).unwrap();
    let mut s = Store::open(&d.0).unwrap();
    assert_eq!(s.restore(1).err().map(kind), Some(Kind::Damaged));
    assert_eq!(s.restore_start().err().map(kind), Some(Kind::Damaged), "the plans of another run");
}
