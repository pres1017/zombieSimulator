//! `sim-host` as a class of Godot's: the only crate that knows Godot.
//!
//! What crosses over is one call a frame for all that moves, one buffer, and text for what is read
//! by people. Nothing here waits for the simulation, but `rest` and letting go of a run.

use std::path::PathBuf;
use std::time::Duration;

use godot::classes::{MultiMesh, RefCounted};
use godot::prelude::*;
use sim_host::ground::{self, Tile};
use sim_host::scene::{Drawn, Window, FLOATS};
use sim_host::{runs, Host, Kind, Phase, Scene, Setup};

mod proto;

struct Zsim;

#[gdextension]
unsafe impl ExtensionLibrary for Zsim {}

/// A run in play, and what of it is in view.
#[derive(GodotClass)]
#[class(init, base=RefCounted)]
struct SimHost {
    host: Option<Host>,
    scene: Option<Scene>,
    /// Only while the Phase 3F prototype shows the run.
    stage: Option<proto::Stage>,
    buffer: Vec<f32>,
    drawn: Drawn,
    dev: bool,
    base: Base<RefCounted>,
}

fn kind(k: i64) -> Option<Kind> {
    [Kind::Person, Kind::Undead, Kind::Car, Kind::Building, Kind::Town].get(usize::try_from(k).ok()?).copied()
}

fn tiles(all: Vec<Tile>) -> Array<Gd<MultiMesh>> {
    all.iter()
        .map(|t| {
            let mut m = MultiMesh::new_gd();
            m.set_use_custom_data(true);
            m.set_instance_count(t.count() as i32);
            m.set_buffer(&PackedFloat32Array::from(t.buffer.as_slice()));
            // (what the shader makes of it is larger than what Godot sees in the buffer)
            let [x0, y0, x1, y1] = t.bounds();
            m.set_custom_aabb(Aabb::new(Vector3::new(x0, y0, -1.0), Vector3::new(x1 - x0, y1 - y0, 2.0)));
            m
        })
        .collect()
}

#[godot_api]
impl SimHost {
    #[func]
    fn engine_rev(&self) -> i64 {
        sim_host::ENGINE_REV.into()
    }

    /// Put the maps where a new run looks for them. What went wrong, or "".
    #[func]
    fn lay_out(&self, root: String) -> String {
        runs::lay_out(&PathBuf::from(root)).err().unwrap_or_default()
    }

    /// The counties one can play: `[[key, name, about], ...]`.
    #[func]
    fn counties(&self) -> Array<PackedStringArray> {
        runs::COUNTIES.iter().map(|c| [c.0, c.1, c.2].iter().map(|s| GString::from(*s)).collect()).collect()
    }

    /// The outbreaks one can ask for, mildest first: `[[key, name, about], ...]`.
    #[func]
    fn severities(&self) -> Array<PackedStringArray> {
        let all = sim_host::severity::SEVERITIES.iter();
        all.map(|s| [s.key, s.name, s.about].iter().map(|x| GString::from(*x)).collect()).collect()
    }

    /// The runs under a folder, as JSON (`runs::list`).
    #[func]
    fn runs(&self, dir: String) -> String {
        runs::list(&PathBuf::from(dir)).to_string()
    }

    /// How an outbreak can begin: `[[key, name, about], ...]`.
    #[func]
    fn beginnings(&self) -> Array<PackedStringArray> {
        let all = sim_host::rules::BEGINNINGS.iter();
        all.map(|b| [b.0, b.1, b.2].iter().map(|x| GString::from(*x)).collect()).collect()
    }

    /// The special undead there are: `[[key, name, about], ...]`.
    #[func]
    fn specials(&self) -> Array<PackedStringArray> {
        let all = sim_host::rules::KINDS.iter();
        all.map(|b| [b.0, b.1, b.2].iter().map(|x| GString::from(*x)).collect()).collect()
    }

    /// What rules (`rules::Rules::read`, as JSON) come to in a county: all of them, what they are called
    /// and which were changed by hand; or `{"error": why}`.
    #[func]
    fn rules(&self, county: String, asked: String) -> String {
        runs::told(&county, &asked).to_string()
    }

    /// Begin a new run in a new folder: a county, its rules (`rules`), and settings over both.
    /// What is wrong with the rules, or "". `status` tells when it is there.
    #[func]
    fn begin(&mut self, dir: String, root: String, county: String, asked: String, sets: PackedStringArray) -> String {
        self.close();
        let sets: Vec<String> = sets.as_slice().iter().map(ToString::to_string).collect();
        let sets = match runs::rules(&county, &asked).and_then(|r| r.sets(&county, sets)) {
            Ok(sets) => sets,
            Err(why) => return why,
        };
        self.host = Some(Host::start(Setup::New {
            dir: dir.into(),
            root: root.into(),
            config: Some(format!("configs/{county}.yaml").into()),
            sets,
        }));
        String::new()
    }

    /// Open the run in a folder, at one of its saves or (-1) the newest that can be read.
    #[func]
    fn open(&mut self, dir: String, save: i64) {
        self.close();
        self.host = Some(Host::start(Setup::Open { dir: dir.into(), save: u64::try_from(save).ok() }));
    }

    /// Save the run and let go of it. Waits for the tick in hand and the save.
    #[func]
    fn close(&mut self) {
        self.stage = None;
        self.scene = None;
        self.host = None;
        self.drawn = Drawn::default();
    }

    /// `ticks_per_s`: 0 is as fast as it can go.
    #[func]
    fn play(&self, ticks_per_s: f64) {
        self.host.iter().for_each(|h| h.play(ticks_per_s));
    }

    #[func]
    fn pause(&self) {
        self.host.iter().for_each(Host::pause);
    }

    /// Go on to a tick, as fast as it can, and pause there.
    #[func]
    fn until(&self, tick: i64) {
        self.host.iter().for_each(|h| h.until(tick));
    }

    /// Ask for a save. One with a name is kept until it is deleted by hand. It is on the disk once
    /// `saves` says so under this number.
    #[func]
    fn save(&mut self, name: String) -> i64 {
        self.host.as_mut().map_or(-1, |h| h.save(Some(name).filter(|n| !n.is_empty())) as i64)
    }

    /// Save, and keep nothing of what follows: opened again, the run is where it is now. Told of in
    /// `saves` too.
    #[func]
    fn trial(&mut self) -> i64 {
        self.host.as_mut().map_or(-1, |h| h.trial() as i64)
    }

    /// What became of the saves asked for: `[[number, "" or why it failed], ...]`.
    #[func]
    fn saves(&self) -> Array<VarArray> {
        let all = self.host.as_ref().map(Host::saves).unwrap_or_default();
        all.into_iter().map(|(n, r)| varray![n as i64, r.err().unwrap_or_default()]).collect()
    }

    /// The app goes out of sight: pause, save, and wait for it up to `ms`. Whether it was done.
    #[func]
    fn rest(&self, ms: i64) -> bool {
        self.host.as_ref().is_none_or(|h| h.rest(Duration::from_millis(ms.max(0) as u64)))
    }

    /// Stop after the tick in hand; the engine's thread ends by itself.
    #[func]
    fn stop(&self, save: bool) {
        self.host.iter().for_each(|h| h.stop(save));
    }

    /// Whether the engine's thread has ended.
    #[func]
    fn ended(&self) -> bool {
        self.host.as_ref().is_none_or(Host::ended)
    }

    /// Ask something, as JSON (`card`). The answer comes by `answers` under this number.
    #[func]
    fn ask(&mut self, question: String) -> i64 {
        self.host.as_mut().map_or(-1, |h| h.question(question) as i64)
    }

    /// `[[number, JSON], ...]`.
    #[func]
    fn answers(&self) -> Array<VarArray> {
        let all = self.host.as_ref().map(Host::answers).unwrap_or_default();
        all.into_iter().map(|(n, a)| varray![n as i64, a]).collect()
    }

    /// What happened since this was last asked.
    #[func]
    fn news(&self) -> Array<VarDictionary> {
        let all = self.host.as_ref().map(Host::news).unwrap_or_default();
        all.into_iter()
            .map(|n| {
                let (x, y) = n.at.unwrap_or((f32::NAN, f32::NAN));
                vdict! { "tick" => n.tick, "text" => n.text, "county" => n.county, "at" => Vector2::new(x, -y), "person" => n.person.unwrap_or(-1) }
            })
            .collect()
    }

    /// Show and tell also what the people in the story do not know.
    #[func]
    fn set_dev(&mut self, on: bool) {
        self.dev = on;
        self.host.iter().for_each(|h| h.dev(on));
        self.scene.iter_mut().for_each(|s| s.dev = on);
        self.stage.iter_mut().for_each(|s| s.live.dev = on);
    }

    /// How the run is doing, as JSON (`host::Status`); "" without one.
    #[func]
    fn status(&self) -> String {
        self.host.as_ref().map_or(String::new(), |h| h.status().to_json().to_string())
    }

    #[func]
    fn failed(&self) -> bool {
        self.host.as_ref().is_some_and(|h| h.status().phase == Phase::Failed)
    }

    /// Whether the county is there to be drawn. Its parts are then to be asked for once.
    #[func]
    fn ready(&mut self) -> bool {
        if self.scene.is_none() {
            let map = self.host.as_ref().and_then(Host::map);
            self.scene = map.map(Scene::new);
            self.scene.iter_mut().for_each(|s| s.dev = self.dev);
        }
        self.scene.is_some()
    }

    /// Name, size, towns, lake, water squares.
    #[func]
    fn county(&self) -> VarDictionary {
        let Some(m) = self.scene.as_ref().map(Scene::map) else { return VarDictionary::new() };
        let towns: Array<VarDictionary> = m
            .towns
            .iter()
            .map(|t| vdict! { "name" => t.name.as_str(), "at" => Vector2::new(t.x, -t.y), "r" => t.r, "rank" => i64::from(t.rank) })
            .collect();
        let (lake, at) = m.lake.as_ref().map_or(("", Vector2::ZERO), |l| (l.0.as_str(), Vector2::new(l.1, -l.2)));
        vdict! {
            "name" => m.name.as_str(), "size" => Vector2::new(m.width, m.height), "towns" => &towns, "lake" => lake, "lake_at" => at,
            "attribution" => m.attribution.as_str(), "buildings" => m.houses.len() as i64, "roads" => m.roads.len() as i64,
            "water_size" => Vector2i::new(m.water_nx as i32, m.water_ny as i32), "water_cell" => m.water_cell,
        }
    }

    /// A gray picture: 0 land, 127 water, 254 deep water; the northernmost row first.
    #[func]
    fn water(&self) -> PackedByteArray {
        let Some(m) = self.scene.as_ref().map(Scene::map) else { return PackedByteArray::new() };
        let rows: Vec<u8> = m.water.chunks(m.water_nx.max(1)).rev().flatten().map(|w| w * 127).collect();
        PackedByteArray::from(rows)
    }

    #[func]
    fn road_tiles(&self, big: bool) -> Array<Gd<MultiMesh>> {
        self.scene.as_ref().map_or_else(Array::new, |s| tiles(ground::roads(s.map(), big)))
    }

    #[func]
    fn building_tiles(&self) -> Array<Gd<MultiMesh>> {
        self.scene.as_ref().map_or_else(Array::new, |s| tiles(ground::houses(s.map())))
    }

    /// Take the newest snapshot. Whether there was a new one.
    #[func]
    fn poll(&mut self) -> bool {
        let (Some(h), Some(s)) = (&self.host, &mut self.scene) else { return false };
        let Some(new) = h.snap() else { return false };
        let old = s.take(new);
        proto::follow(&mut self.stage, s.now());
        if let Some(old) = old {
            h.done_with(old);
        }
        true
    }

    /// Of the snapshot on the screen.
    #[func]
    fn tick(&self) -> i64 {
        self.scene.as_ref().and_then(Scene::now).map_or(-1, |s| s.tick)
    }

    /// Minutes since midnight of day 0.
    #[func]
    fn minute(&self) -> f64 {
        self.scene.as_ref().and_then(Scene::now).map_or(0.0, |s| s.minute)
    }

    /// The living in the county (those who carry it counted in only for a developer's eyes as
    /// "infected"), the undead, the dead who lie still, those who left.
    #[func]
    fn census(&self) -> VarDictionary {
        let Some(s) = self.scene.as_ref().and_then(Scene::now) else { return VarDictionary::new() };
        let c = &s.census;
        let mut d = vdict! {
            "living" => c.healthy + c.infected, "undead" => c.undead, "dead" => c.dead - c.risen, "gone" => c.gone,
            "aware" => c.aware, "on_foot" => c.on_foot, "driving" => c.driving,
        };
        if self.dev {
            d.set("infected", c.infected);
        }
        d
    }

    /// Four bytes a building (`Snap::houses`), then zeros to fill a picture of this many.
    #[func]
    fn building_states(&self, pixels: i64) -> PackedByteArray {
        let Some(s) = self.scene.as_ref().and_then(Scene::now) else { return PackedByteArray::new() };
        let mut v = s.houses.clone();
        v.resize((pixels.max(0) as usize) * 4, 0);
        PackedByteArray::from(v)
    }

    /// How each town fares: 0 ordinary life, 1 the outbreak is known, 2 recovering.
    #[func]
    fn towns(&self) -> PackedByteArray {
        let s = self.scene.as_ref().and_then(Scene::now);
        s.map_or_else(PackedByteArray::new, |s| PackedByteArray::from(s.towns.as_slice()))
    }

    /// Write all that moves and is in `view` (as on the screen, south is down) into `to`, at
    /// `share` of the way from the last tick to this one.
    #[func]
    fn draw(&mut self, view: Rect2, ppm: f64, share: f64, mut to: Gd<MultiMesh>) {
        let Some(s) = &mut self.scene else { return };
        let (a, b) = (view.position, view.end());
        let w = Window { x0: a.x, y0: -b.y, x1: b.x, y1: -a.y, ppm: ppm as f32 };
        self.drawn = s.frame(w, share as f32, &mut self.buffer);
        let n = self.drawn.total();
        // room in steps, and given back only when most of it stands empty
        let mut room = to.get_instance_count().max(0) as usize;
        if n > room || n * 8 < room {
            room = n.next_power_of_two().max(256);
            if room != to.get_instance_count() as usize {
                to.set_instance_count(room as i32);
            }
        }
        self.buffer.resize(room * FLOATS, 0.0);
        to.set_buffer(&PackedFloat32Array::from(self.buffer.as_slice()));
        to.set_visible_instance_count(n as i32);
    }

    /// People, undead, cars, squares of the overview, left out of a crowd, how close (0 to 3).
    #[func]
    fn drawn(&self) -> PackedInt32Array {
        let d = &self.drawn;
        let all = [d.people, d.undead, d.cars, d.blobs, d.left_out, d.level as usize];
        all.iter().map(|&n| n as i32).collect()
    }

    /// What was touched: its kind (0 person, 1 undead, 2 car, 3 building, 4 town) and number, or
    /// (-1, -1).
    #[func]
    fn at(&self, place: Vector2, reach: f64) -> Vector2i {
        let hit = self.scene.as_ref().and_then(|s| s.at(place.x, -place.y, reach as f32));
        hit.map_or(Vector2i::new(-1, -1), |(k, id)| Vector2i::new(k as i32, id as i32))
    }

    #[func]
    fn choose(&mut self, what: i64, id: i64) {
        self.scene.iter_mut().for_each(|s| s.chosen = kind(what).map(|k| (k, id)));
    }

    /// Where someone or something is now; not finite if nowhere.
    #[func]
    fn place(&self, what: i64, id: i64, share: f64) -> Vector2 {
        let s = self.scene.as_ref().zip(kind(what));
        let at = s.and_then(|(s, k)| s.place_of(k, id, share as f32));
        at.map_or(Vector2::new(f32::NAN, f32::NAN), |(x, y)| Vector2::new(x, -y))
    }

    /// Where the memory is, MiB, by what it was taken for: what is in use of each kind of mapping. Takes some
    /// milliseconds. Empty where there is no /proc.
    #[func]
    fn memory_parts(&self) -> VarDictionary {
        let mut all: std::collections::BTreeMap<String, u64> = Default::default();
        let mut of = String::new();
        for l in std::fs::read_to_string("/proc/self/smaps").unwrap_or_default().lines() {
            if let Some(kb) = l.strip_prefix("Rss:") {
                *all.entry(std::mem::take(&mut of)).or_default() +=
                    kb.trim().trim_end_matches(" kB").parse::<u64>().unwrap_or(0);
            } else if l.split(' ').next().is_some_and(|a| a.contains('-') && !a.ends_with(':')) {
                of = part_of(l.splitn(6, ' ').nth(5).unwrap_or("").trim());
            }
        }
        let mut d = VarDictionary::new();
        for (k, kb) in all.into_iter().filter(|x| x.1 >= 1024) {
            d.set(k, (kb as f64 / 102.4).round() / 10.0);
        }
        d
    }

    /// Hand freed memory back to the system. How long it took, ms.
    #[func]
    fn give_back(&self) -> f64 {
        let t = std::time::Instant::now();
        sim_host::heap::give_back();
        t.elapsed().as_secs_f64() * 1e3
    }

    /// Forget the most memory there was so far (`VmHWM`), if the system lets one: it is counted anew from now.
    #[func]
    fn forget_peak(&self) -> bool {
        std::fs::write("/proc/self/clear_refs", "5").is_ok()
    }

    /// kB, as the system counts them (`VmRSS`, `VmHWM`, `VmSwap`, ...), and `Threads`. Empty where
    /// there is no /proc.
    #[func]
    fn memory(&self) -> VarDictionary {
        let mut d = VarDictionary::new();
        for l in std::fs::read_to_string("/proc/self/status").unwrap_or_default().lines() {
            let Some((k, v)) = l.split_once(':') else { continue };
            if ["VmRSS", "VmHWM", "VmSwap", "RssAnon", "Threads"].contains(&k) {
                d.set(k, v.trim().trim_end_matches(" kB").parse::<i64>().unwrap_or(0));
            }
        }
        d
    }
}

/// What a mapping is for, by its name.
fn part_of(name: &str) -> String {
    let has = |all: &[&str]| all.iter().any(|a| name.contains(a));
    let kind = match name {
        "" => "nameless",
        "[heap]" => "heap",
        n if n.starts_with("[stack") => "stacks",
        n if n.starts_with("[anon:scudo") || n.contains("malloc") => "heap",
        n if n.starts_with("[anon:stack") || n.starts_with("[anon:thread") => "stacks",
        _ if has(&["dalvik", ".art", ".oat", ".odex", ".vdex", ".jar", ".dex"]) => "java",
        _ if has(&["mali", "kgsl", "dma_buf", "dmabuf", "/dev/dri", "ion"]) && !name.ends_with(".so") => "graphics",
        n if n.contains("libsim_godot") => "simulation's code",
        n if n.contains("libgodot") || n.contains("Godot_v") => "Godot's code",
        n if n.contains(".so") => "other libraries",
        n if n.ends_with(".apk") => "the app's file",
        n if n.starts_with("[anon:") => "other named",
        _ => "files",
    };
    kind.to_string()
}
