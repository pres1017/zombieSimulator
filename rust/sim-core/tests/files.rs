//! What is refused at the door: a state file that is damaged or does not agree with itself, and settings that make
//! no sense. And what is not refused: a state written by the engine as it was before.

mod common;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;

use common::*;
use serde_json::{json, Value};
use sim_core::error::{Error, Result};
use sim_core::fixture::{Dtype, Fixture};
use sim_core::init::stage;
use sim_core::state::codec::Source;
use sim_core::state::{generated, Snapshot};
use sim_core::tick::Run;

/// A state file taken apart: its header, and its columns as they lie in it.
#[derive(Clone, PartialEq)]
struct Parts {
    head: Value,
    cols: BTreeMap<String, (Dtype, Vec<u8>)>,
}

impl Source for Parts {
    fn has(&self, name: &str) -> bool {
        self.cols.contains_key(name)
    }
    fn column(&self, name: &str) -> Result<(Dtype, Cow<'_, [u8]>)> {
        let (d, b) = self.cols.get(name).ok_or_else(|| Error::new(format!("no column {name}")))?;
        Ok((*d, Cow::Borrowed(b)))
    }
    fn names(&self) -> Vec<String> {
        self.cols.keys().cloned().collect()
    }
}

impl Parts {
    fn of(s: &Snapshot) -> Parts {
        let fx = Fixture::parse(s.encode("t").unwrap()).unwrap();
        let col = |n: &str| fx.column(n).map(|(d, b)| (n.to_string(), (d, b.to_vec()))).unwrap();
        let mut head = fx.header.clone();
        head.as_object_mut().unwrap().remove("arrays");
        Parts { head, cols: fx.names().map(col).collect() }
    }

    fn open(&self) -> Result<Snapshot> {
        Snapshot::from_source(&self.head, self)
    }

    fn set<const N: usize>(&mut self, col: &str, k: usize, v: [u8; N]) {
        self.cols.get_mut(col).unwrap().1[k * N..][..N].copy_from_slice(&v);
    }

    /// As an engine with an earlier inventory (`generated::PREVIOUS_HASHES`) wrote it: without what that one did
    /// not know of.
    fn as_before(&self, (hash, unknown): &(&str, &[&str])) -> Parts {
        let mut p = self.clone();
        p.head["schema_hash"] = json!(hash);
        for list in ["fields", "others"] {
            p.head[list].as_array_mut().unwrap().retain(|f| !unknown.contains(&f.as_str().unwrap()));
        }
        let is_of = |col: &str, f: &str| {
            col.strip_prefix(f).is_some_and(|rest| rest.is_empty() || rest.starts_with(['#', '.', '[', '<']))
        };
        p.cols.retain(|c, _| !unknown.iter().any(|f| is_of(c, f)));
        p
    }
}

/// Each way a file can be wrong is told apart, and names what is wrong.
#[test]
fn a_damaged_state_is_refused() {
    let (s, _) = start_as(&[]);
    let (people, homes) = (s.sim.H.n, s.sim.H.hh_members.len());
    let good = Parts::of(&s);
    assert!(good.open().unwrap().sim == s.sim);
    let refused = |what: &str, says: &str, damage: &dyn Fn(&mut Parts)| {
        let mut p = good.clone();
        damage(&mut p);
        let e = p.open().err().unwrap_or_else(|| panic!("{what}: it was read")).to_string();
        assert!(e.contains(says), "{what}: {e}");
    };
    refused("another version", "version", &|p| p.head["schema_version"] = json!(2));
    refused("an unknown layout", "schema_hash", &|p| p.head["schema_hash"] = json!("0".repeat(64)));
    refused("another tick in the header", "header seed/tick", &|p| p.head["tick"] = json!(7));
    refused("fewer than it says", "sim.H.home", &|p| p.set("sim.H.home#s", 0, (people - 1).to_le_bytes()));
    refused("one person short", &format!("the inventory says [{people}]"), &|p| {
        p.set("sim.H.home#s", 0, (people - 1).to_le_bytes());
        p.cols.get_mut("sim.H.home#v").unwrap().1.truncate(4 * (people as usize - 1));
    });
    refused("no such household", &format!("sim.H.hh[17] = {homes}: not a household"), &|p| {
        p.set("sim.H.hh#v", 17, (homes as i32).to_le_bytes());
    });
    refused("a car of nobody's", "sim.V.hh[0] = -1: not a household", &|p| {
        p.set("sim.V.hh#v", 0, (-1i32).to_le_bytes())
    });
    refused("no such building", "sim.H.home[3] = 1000000", &|p| p.set("sim.H.home#v", 3, 1_000_000i32.to_le_bytes()));
    refused("a column too many", "no field reads", &|p| {
        p.cols.insert("sim.extra#v".into(), (Dtype::I64, vec![0; 8]));
    });
    refused("a column missing", "sim.H.age#v", &|p| drop(p.cols.remove("sim.H.age#v")));
    refused("numbers for yes and no", "sim.H.male#v", &|p| p.cols.get_mut("sim.H.male#v").unwrap().0 = Dtype::U8);
    refused("names that overlap", "never decrease", &|p| p.set("sim.H.first[]#o", 2, (-1i64).to_le_bytes()));
    // the last household there is, is one
    let mut p = good.clone();
    p.set("sim.H.hh#v", 17, (homes as i32 - 1).to_le_bytes());
    assert_eq!(p.open().unwrap().sim.H.hh.data[17], homes as i32 - 1);
}

/// What an earlier engine wrote is read, and goes on as the same state in the layout of today does. A file that says
/// it is from then and holds what there was not yet, is refused.
#[test]
fn a_state_from_before_goes_on() {
    let alert = ["time.broadcast_after_infected=1", "time.alert_delay_hours=0.5"];
    let mut r = Run::new(start_as(&alert).0).unwrap();
    r.run_ticks(12, "world").unwrap();
    let now = Parts::of(r.snapshot());
    let play = |p: &Parts| {
        let mut r = Run::new(p.open().unwrap()).unwrap();
        r.run_ticks(6, "fields").unwrap();
        assert_eq!(r.partial_total(), 18);
        Parts::of(r.snapshot())
    };
    let want = play(&now);
    assert!(want.head["events"].as_array().unwrap().iter().any(|e| e.as_str().unwrap().contains("\"k\":\"alert\"")));
    let mut liars = 0;
    for known in generated::PREVIOUS_HASHES {
        let old = now.as_before(known);
        let newer = old.head["fields"] != now.head["fields"];
        let got = play(&old);
        assert_eq!(got.head["schema_hash"], generated::SCHEMA_HASH);
        assert!(got.as_before(known) == want.as_before(known), "from {}: another run", known.0);
        let mut liar = now.clone();
        liar.head["schema_hash"] = json!(known.0);
        let refused = liar.open().err().map(|e| e.to_string());
        assert_eq!(refused.is_some_and(|e| e.contains("schema_hash")), newer, "from {}", known.0);
        liars += usize::from(newer);
    }
    assert!(liars > 1);
}

/// Settings that cannot be meant are refused by name, before anything is made of them.
#[test]
fn settings_that_make_no_sense_are_refused() {
    let refused = |sets: &[&str], says: &str| {
        let all: Vec<String> = sets.iter().map(|s| s.to_string()).collect();
        let e = stage::run(&root(), Some(Path::new("configs/small.yaml")), &all).err();
        let e = e.unwrap_or_else(|| panic!("{sets:?} was taken")).to_string();
        assert!(e.contains(says), "{sets:?}: {e}");
    };
    // (a setting under a number, a section that is a number, a broken list, a date, and what the reader leaves out
    // of YAML: names for values, and types)
    for set in ["run.seed.x=1", "run=3", "x=[1", "x=2001-12-14", "x=&a 1", "x=!!str 1"] {
        refused(&[set], "");
    }
    refused(&["run.seed=-1"], "run.seed");
    refused(&["run.seed=-1", "strain.enabled=false"], "run.seed");
    refused(&["strain=true"], "strain");
    refused(&["strain.fix=2"], "strain.fix");
    refused(&["strain.units=2"], "strain.units");
    refused(&["strain.virulence=.inf"], "strain.virulence");
    refused(&["strain.trait_noise=.NaN"], "strain.trait_noise");
    refused(&["strain.fix.speed=3000"], "zombies.shamble_mps");
    refused(&["strain.units.speed=.inf"], "speed");
    refused(&["infection.timer_median_min=1.0e+308", "strain.fix.incubation=0"], "infection.timer_max_min");
}
