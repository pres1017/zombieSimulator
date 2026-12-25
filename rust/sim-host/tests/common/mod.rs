//! A small county that runs, for the tests of what is drawn of it.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sim_host::proto::live::Eye;
use sim_host::{Host, Phase, Setup};

pub struct Dir(pub PathBuf);

impl Dir {
    pub fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("zsim-proto-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub const TICKS: i64 = 160;

pub fn begin(d: &Dir, name: &str) -> Host {
    begin_in(d, name, "configs/small.yaml")
}

pub fn begin_in(d: &Dir, name: &str, config: &str) -> Host {
    begin_with(d, name, config, &[])
}

pub fn begin_with(d: &Dir, name: &str, config: &str, more: &[&str]) -> Host {
    sim_host::runs::lay_out(&d.0).unwrap();
    let h = Host::start(Setup::New {
        dir: d.0.join(name),
        root: d.0.clone(),
        config: Some(config.into()),
        sets: ["run.seed=3", "strain.virulence=1"].iter().chain(more).map(|s| s.to_string()).collect(),
    });
    wait(&h, |h| h.status().phase != Phase::Starting);
    h
}

pub fn wait(h: &Host, what: impl Fn(&Host) -> bool) {
    let t = Instant::now();
    while !what(h) {
        let s = h.status();
        assert!(s.phase != Phase::Failed && t.elapsed() < Duration::from_secs(300), "{s:?}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

pub fn digest(h: &mut Host) -> Value {
    h.until(TICKS);
    wait(h, |h| h.status().tick >= TICKS && h.status().phase == Phase::Paused);
    let n = h.question(json!({"do": "digest"}).to_string());
    loop {
        if let Some(a) = h.answers().into_iter().find(|a| a.0 == n) {
            return serde_json::from_str(&a.1).unwrap();
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

pub fn eye(x: f32, y: f32, ppm: f32, time: f32) -> Eye {
    let r = 500.0 / ppm;
    Eye { x0: x - r, y0: y - r, x1: x + r, y1: y + r, ppm, yaw: -0.6, time, lasts: 0.2, night: 0.7, hour: 20.0 }
}

/// The last ticks of a run, kept to be shown at different speeds.
pub fn ticks(h: &mut Host, from: i64, to: i64) -> Vec<Arc<sim_host::Snap>> {
    (from..to)
        .map(|t| {
            h.until(t);
            loop {
                if let Some(s) = h.snap().filter(|s| s.tick == t) {
                    return s;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        })
        .collect()
}
