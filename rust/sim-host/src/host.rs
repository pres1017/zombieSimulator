//! A run played on a thread of its own.
//!
//! Whoever shows it sends messages and reads what is ready; neither ever waits for the other. Of
//! snapshots only the newest is kept: a slow screen misses some, the run misses no tick. What
//! must not be missed (answers, news) waits in line, and the line has an end.

use std::collections::hash_map::{Entry, HashMap};
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sim_core::observe::Weight;
use sim_core::save::{self, Restored, Store};
use sim_core::tick::Run;

use crate::card::Asker;
use crate::map::Map;
use crate::snap::{Eyes, Snap};
use crate::tell;

/// What to play.
#[derive(Debug, Clone)]
pub enum Setup {
    /// A new run in a folder that does not exist yet.
    New {
        dir: PathBuf,
        /// Where the maps are.
        root: PathBuf,
        config: Option<PathBuf>,
        /// `key=value` over the configuration.
        sets: Vec<String>,
    },
    /// The run in a folder, from its newest save or from one of them.
    Open { dir: PathBuf, save: Option<u64> },
}

impl Setup {
    pub fn dir(&self) -> &PathBuf {
        match self {
            Setup::New { dir, .. } | Setup::Open { dir, .. } => dir,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    /// Being made or read; nothing to see yet.
    #[default]
    Starting,
    Paused,
    Playing,
    /// It cannot go on (`Status::error`). The last save is as it was.
    Failed,
    /// Saved, if it was asked to, and let go of: the folder is free.
    Stopped,
}

#[derive(Debug, Clone, Default)]
pub struct Status {
    pub phase: Phase,
    pub tick: i64,
    /// The tick the outbreak begins at, if there is to be one: until then the days are ordinary ones.
    pub begins: Option<i64>,
    /// How it came out (`Run::outcome`), once it has.
    pub outcome: Option<&'static str>,
    /// Ticks a second it is asked to go; 0: as fast as it can.
    pub speed: f64,
    pub error: Option<String>,
    /// What there was to say on opening it: a damaged save passed over, history lost.
    pub notices: Vec<String>,
    /// The tick of the last save, how long it took (ms), and how many were made since opening.
    pub saved: Option<(i64, f64, u64)>,
    /// The save the run stands on, by its number: the last one made, or the one it was opened at. Not always the
    /// newest in its folder: an older one can be opened.
    pub save: Option<u64>,
    /// The last save failed: why. The run goes on, and the save before it stands.
    pub save_error: Option<String>,
    /// ms: the ticks' mean over the last few, and the longest since the run was opened.
    pub tick_ms: f64,
    pub tick_ms_max: f64,
    /// ms, of the last tick: noting how everyone stands, and copying it out.
    pub look_ms: f64,
    pub copy_ms: f64,
    /// Snapshots made, and those replaced before anyone looked.
    pub snaps: u64,
    pub unseen: u64,
    /// What making or opening the run took, ms.
    pub start_ms: f64,
}

/// Something that happened, in words.
#[derive(Debug, Clone, PartialEq)]
pub struct News {
    pub tick: i64,
    pub text: String,
    /// News to the whole county, not a turn in one life.
    pub county: bool,
    /// Where, if that is known, m.
    pub at: Option<(f32, f32)>,
    pub person: Option<i64>,
}

enum Ask {
    /// Ticks a second (0: as fast as it can go).
    Play(f64),
    Pause,
    /// Go to this tick and pause there.
    Until(i64),
    Save(u64, Option<String>),
    /// Save, and from then on play without keeping anything.
    Trial(u64),
    /// Pause, save and say when it is done.
    Rest(Sender<bool>),
    Question(u64, String),
    Dev(bool),
    Stop(bool),
}

#[derive(Default)]
struct Shared {
    status: Mutex<Status>,
    map: Mutex<Option<Arc<Map>>>,
    snap: Mutex<Option<Arc<Snap>>>,
    /// Old snapshots, to be written over.
    spare: Mutex<Vec<Snap>>,
    answers: Mutex<VecDeque<(u64, String)>>,
    news: Mutex<VecDeque<News>>,
    saves: Mutex<VecDeque<(u64, Result<(), String>)>>,
    /// Stop after the tick in hand, whatever else was asked.
    quit: AtomicBool,
}

const NEWS: usize = 256;
const ANSWERS: usize = 64;

/// A panic elsewhere leaves these as they were after some whole step: they can be read on.
fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A run in play, as whoever shows it holds it. Letting go of it saves the run and waits for its
/// thread to end.
pub struct Host {
    ask: Sender<Ask>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    asked: u64,
}

/// How often a run in play is saved, by the clock on the wall: what a crash can cost at most.
/// (Every six hours of the story besides, as [`save::Policy`] has it.)
const SAVE_EVERY: Duration = Duration::from_secs(60);

impl Host {
    pub fn start(setup: Setup) -> Host {
        Host::start_with(setup, save::Policy::default(), SAVE_EVERY)
    }

    pub fn start_with(setup: Setup, policy: save::Policy, every: Duration) -> Host {
        let (ask, asked) = channel();
        let shared = Arc::new(Shared::default());
        let s = shared.clone();
        let play = move || {
            let done =
                catch_unwind(AssertUnwindSafe(|| Worker::open(setup, policy, &s).and_then(|w| w.play(&asked, every))));
            let failed = match done {
                Ok(Ok(())) => None,
                Ok(Err(e)) => Some(e),
                Err(p) => Some(format!("the engine stopped: {}", said(&p))),
            };
            let mut st = hold(&s.status);
            st.phase = if failed.is_some() { Phase::Failed } else { Phase::Stopped };
            st.error = failed;
        };
        // (reading a county's map and state goes deep: more stack than Android gives by itself)
        let thread = std::thread::Builder::new().name("zsim".into()).stack_size(8 << 20).spawn(play);
        if let Err(e) = &thread {
            let mut st = hold(&shared.status);
            (st.phase, st.error) = (Phase::Failed, Some(format!("no thread to play on: {e}")));
        }
        Host { ask, shared, thread: thread.ok(), asked: 0 }
    }

    fn send(&self, a: Ask) {
        // (nobody listens once the run has failed or stopped: the status says so)
        let _ = self.ask.send(a);
    }

    /// `ticks_per_s`: 0 is as fast as it can go.
    pub fn play(&self, ticks_per_s: f64) {
        self.send(Ask::Play(ticks_per_s.max(0.0)));
    }

    pub fn pause(&self) {
        self.send(Ask::Pause);
    }

    pub fn until(&self, tick: i64) {
        self.send(Ask::Until(tick));
    }

    /// Asks for a save. What became of it comes in [`Host::saves`] under the number given back:
    /// only then is it on the disk, or not.
    pub fn save(&mut self, name: Option<String>) -> u64 {
        self.asked += 1;
        self.send(Ask::Save(self.asked, name));
        self.asked
    }

    /// Save, then go on without keeping anything: no save is made any more, whoever asks. For
    /// measuring. Opened again at the save it then stands on ([`Status::save`]), the run is where it was at this moment. If that first save fails
    /// ([`Host::saves`] says so) the run stays as it is, with its saves.
    pub fn trial(&mut self) -> u64 {
        self.asked += 1;
        self.send(Ask::Trial(self.asked));
        self.asked
    }

    /// The saves asked for that were made, or failed and why. (Not those the run makes by itself.)
    pub fn saves(&self) -> Vec<(u64, Result<(), String>)> {
        hold(&self.shared.saves).drain(..).collect()
    }

    /// The app is going out of sight: pause and save, and wait for it up to `most`. False if it was
    /// not done by then (it goes on being done, if the system lets it).
    pub fn rest(&self, most: Duration) -> bool {
        let (done, wait) = channel();
        self.send(Ask::Rest(done));
        wait.recv_timeout(most).unwrap_or(false)
    }

    /// Ask something (`card`); the answer comes in [`Host::answers`] under the number given back.
    pub fn question(&mut self, q: String) -> u64 {
        self.asked += 1;
        self.send(Ask::Question(self.asked, q));
        self.asked
    }

    /// Tell everything, also what the people in the story do not know.
    pub fn dev(&self, on: bool) {
        self.send(Ask::Dev(on));
    }

    pub fn status(&self) -> Status {
        hold(&self.shared.status).clone()
    }

    pub fn map(&self) -> Option<Arc<Map>> {
        hold(&self.shared.map).clone()
    }

    /// The newest snapshot, if there is one nobody has taken.
    pub fn snap(&self) -> Option<Arc<Snap>> {
        hold(&self.shared.snap).take()
    }

    /// Give a snapshot back, for the next one to be written over it.
    pub fn done_with(&self, s: Arc<Snap>) {
        if let Ok(s) = Arc::try_unwrap(s) {
            spare(&self.shared, s);
        }
    }

    pub fn answers(&self) -> Vec<(u64, String)> {
        hold(&self.shared.answers).drain(..).collect()
    }

    pub fn news(&self) -> Vec<News> {
        hold(&self.shared.news).drain(..).collect()
    }

    /// End after the tick in hand, with a save or without. `status` says when it has.
    pub fn stop(&self, save: bool) {
        self.send(Ask::Stop(save));
        self.shared.quit.store(true, Relaxed);
    }

    pub fn ended(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop(true);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn said(p: &Box<dyn std::any::Any + Send>) -> String {
    let s = p.downcast_ref::<String>().map(String::as_str).or(p.downcast_ref::<&str>().copied());
    s.unwrap_or("no reason given").to_string()
}

fn spare(shared: &Shared, s: Snap) {
    let mut v = hold(&shared.spare);
    if v.len() < 2 {
        v.push(s);
    }
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

struct Worker<'a> {
    shared: &'a Shared,
    store: Store,
    run: Run,
    eyes: Eyes,
    asker: Asker,
    /// The tick of the last save, and when it was made.
    saved: (i64, Instant),
    /// Nothing is kept from here on.
    trial: bool,
}

/// What it is doing.
#[derive(Clone, Copy, PartialEq)]
enum Pace {
    Still,
    /// The time from one tick to the next.
    Every(Duration),
    Until(i64),
}

impl<'a> Worker<'a> {
    fn open(setup: Setup, policy: save::Policy, shared: &'a Shared) -> Result<Worker<'a>, String> {
        let t = Instant::now();
        let mut notices = vec![];
        let (mut store, run) = match setup {
            Setup::New { dir, root, config, sets } => {
                let (snap, native) =
                    sim_core::start::from_config(&root, config.as_deref(), &sets).map_err(|e| e.to_string())?;
                Store::create(&dir, snap, native).map_err(|e| e.to_string())?
            }
            Setup::Open { dir, save } => {
                let mut store = Store::open(&dir).map_err(|e| e.to_string())?;
                let Restored { run, skipped, lost_history, other_engine, .. } = match save {
                    Some(seq) => store.restore(seq),
                    None => store.restore_latest(),
                }
                .map_err(|e| e.to_string())?;
                notices.extend(
                    skipped.iter().map(|x| format!("A save could not be read, so an older one was opened: {}", x.1)),
                );
                notices.extend(lost_history.iter().map(|x| format!("Part of the past is lost: {}", x.1)));
                notices.extend(
                    other_engine
                        .map(|e| format!("Saved by an older engine ({e}); from here on it plays as this one does.")),
                );
                (store, run)
            }
        };
        store.policy = policy;
        let map = Arc::new(Map::read(run.sim(), &store.facts().map_err(|e| e.to_string())?.hh));
        let mut eyes = Eyes::new(&run, &map);
        let asker = Asker::new(&store, &run, map.clone()).map_err(|e| e.to_string())?;
        if let Some(past) = asker.past() {
            eyes.recall(past, &run).map_err(|e| e.to_string())?;
        }
        *hold(&shared.map) = Some(map);
        hold(&shared.status).save = store.head().map(|h| h.seq);
        let w = Worker { shared, saved: (run.sim().tick, Instant::now()), store, run, eyes, asker, trial: false };
        w.show();
        // (what it took to get here is far more than what is kept of it)
        crate::heap::give_back();
        let mut st = hold(&shared.status);
        (st.phase, st.tick, st.notices, st.start_ms) = (Phase::Paused, w.run.sim().tick, notices, ms(t));
        (st.begins, st.outcome) = (sim_core::tick::origin::begins(&w.run).unwrap_or(None), w.run.outcome());
        drop(st);
        Ok(w)
    }

    /// Put the newest snapshot where it is looked for.
    fn show(&self) {
        let t = Instant::now();
        let old = hold(&self.shared.spare).pop();
        let new = Arc::new(self.eyes.copy(old));
        let unseen = hold(&self.shared.snap).replace(new);
        let mut st = hold(&self.shared.status);
        st.snaps += 1;
        st.copy_ms = ms(t);
        if let Some(s) = unseen {
            st.unseen += 1;
            drop(st);
            if let Ok(s) = Arc::try_unwrap(s) {
                spare(self.shared, s);
            }
        }
    }

    fn tick(&mut self) -> Result<(), String> {
        let t = Instant::now();
        self.run.run_ticks(1, "day").map_err(|e| e.to_string())?;
        let took = ms(t);
        let t = Instant::now();
        let u = self.eyes.look(&self.run);
        self.asker.stale();
        self.tell(&u.events);
        let look = ms(t);
        self.show();
        {
            let mut st = hold(&self.shared.status);
            st.tick = self.run.sim().tick;
            st.outcome = self.run.outcome();
            st.look_ms = look;
            st.tick_ms = if st.tick_ms == 0.0 { took } else { st.tick_ms * 0.9 + took * 0.1 };
            st.tick_ms_max = st.tick_ms_max.max(took);
        }
        let every = self.store.policy.every;
        if every > 0 && self.run.sim().tick % every == 0 {
            self.save(None);
        }
        Ok(())
    }

    fn tell(&self, events: &[sim_core::observe::Event]) {
        let mut news = hold(&self.shared.news);
        // what many do in the same tick is told once: who, what, the line's place, how many more
        let mut same: HashMap<String, (usize, usize)> = HashMap::new();
        let mut all: Vec<News> = vec![];
        for e in events {
            let (kind, a) = (e.kind.as_str(), e.says["a"].as_u64());
            let slept = kind == "bitten" && a.is_some_and(|a| !self.run.sim().H.knows_bitten.data[a as usize]);
            if slept && !self.asker.dev {
                continue; // they do not know of it themselves
            }
            let county = sim_core::observe::weight(&e.kind) == Weight::County;
            let Some(text) = tell::sentence(self.asker.facts(), e, self.asker.dev) else { continue };
            // (scratched and bitten in one tick: it may have been either)
            let h = &self.run.sim().H;
            let nails = |p: i64| usize::try_from(p).is_ok_and(|p| h.scratched_tick.data[p] == h.bitten_tick.data[p]);
            let text = if tell::has_the_wound(e).is_some_and(nails) { tell::of_a("wound", &text) } else { text };
            let n = |k: &str| e.says[k].as_f64().map(|x| x as f32);
            let house = e.says["bld"].as_u64().and_then(|b| self.asker.map.houses.get(b as usize));
            let at = n("x").zip(n("y")).or(house.map(|h| (h.x, h.y)));
            let person = e.says["a"].as_i64();
            let what = person.and_then(|p| text.strip_prefix(&self.asker.facts().person(p)));
            if let Some(what) = what {
                match same.entry(what.to_string()) {
                    Entry::Occupied(mut l) => {
                        l.get_mut().1 += 1;
                        continue;
                    }
                    Entry::Vacant(l) => l.insert((all.len(), 0)),
                };
            }
            all.push(News { tick: e.t, text, county, at, person });
        }
        for (line, more) in same.into_values().filter(|l| l.1 > 0) {
            let text = &mut all[line].text;
            text.truncate(text.trim_end_matches('.').len());
            text.push_str(&format!(" (and {more} more)."));
        }
        for n in all {
            if news.len() == NEWS {
                // (the county's news outlast a stranger's)
                let k = news.iter().position(|x| !x.county).unwrap_or(0);
                news.remove(k);
            }
            news.push_back(n);
        }
    }

    fn save(&mut self, name: Option<String>) -> bool {
        if self.trial {
            return true; // what is to be kept has been
        }
        let t = Instant::now();
        let done = self.store.checkpoint(&mut self.run, name.as_deref()).map(drop);
        self.saved = (self.run.sim().tick, Instant::now()); // (if it failed: not again at once)
        self.asker.stale();
        let mut st = hold(&self.shared.status);
        match &done {
            Ok(()) => {
                st.saved = Some((self.run.sim().tick, ms(t), st.saved.map_or(0, |s| s.2) + 1));
                st.save = self.store.head().map(|h| h.seq);
                st.save_error = None;
            }
            Err(e) => st.save_error = Some(e.to_string()),
        }
        done.is_ok()
    }

    /// Save, unless there is a save of this very moment.
    fn save_new(&mut self) -> bool {
        self.store.head().is_some_and(|h| h.tick == self.run.sim().tick) || self.save(None)
    }

    fn play(mut self, asked: &Receiver<Ask>, every: Duration) -> Result<(), String> {
        let mut pace = Pace::Still;
        let mut due = Instant::now();
        loop {
            // everything asked so far, then a tick if it is time for one
            let ask = match pace {
                _ if self.shared.quit.load(Relaxed) => asked.recv().ok(),
                Pace::Still => asked.recv().ok(),
                Pace::Until(_) => match asked.try_recv() {
                    Ok(a) => Some(a),
                    Err(std::sync::mpsc::TryRecvError::Empty) => None,
                    Err(_) => return Ok(()),
                },
                Pace::Every(_) => match asked.recv_timeout(due.saturating_duration_since(Instant::now())) {
                    Ok(a) => Some(a),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return Ok(()),
                },
            };
            let resting = pace == Pace::Still;
            match ask {
                Some(Ask::Play(speed)) => {
                    let step =
                        if speed > 0.0 { Duration::from_secs_f64((1.0 / speed).min(60.0)) } else { Duration::ZERO };
                    if resting {
                        due = Instant::now();
                    }
                    pace = Pace::Every(step);
                    let mut st = hold(&self.shared.status);
                    (st.phase, st.speed) = (Phase::Playing, speed);
                }
                Some(Ask::Until(t)) => {
                    pace = Pace::Until(t);
                    hold(&self.shared.status).phase = Phase::Playing;
                }
                Some(Ask::Pause) => self.still(&mut pace),
                Some(Ask::Save(n, name)) => {
                    let done = match name {
                        _ if self.trial => Err("only trying: nothing is kept".into()),
                        None if self.save_new() => Ok(()),
                        Some(name) if self.save(Some(name.clone())) => Ok(()),
                        _ => Err(self.why_not()),
                    };
                    self.answer_save(n, done);
                }
                Some(Ask::Trial(n)) => {
                    self.trial = self.save_new(); // (measured several times from one moment, it is saved once)
                    let done = if self.trial { Ok(()) } else { Err(self.why_not()) };
                    self.answer_save(n, done);
                }
                Some(Ask::Rest(done)) => {
                    self.still(&mut pace);
                    let _ = done.send(self.save_new());
                }
                Some(Ask::Question(n, q)) => {
                    let a = self.asker.answer(&self.store, &mut self.run, &q);
                    let mut all = hold(&self.shared.answers);
                    if all.len() == ANSWERS {
                        all.pop_front();
                    }
                    all.push_back((n, a.to_string()));
                }
                Some(Ask::Dev(on)) => self.asker.dev = on,
                Some(Ask::Stop(save)) => {
                    if save && !self.save_new() {
                        return Err(self.why_not());
                    }
                    return Ok(());
                }
                None if pace == Pace::Still => return Ok(()), // nobody is left to ask anything
                None => {
                    if matches!(pace, Pace::Until(t) if self.run.sim().tick >= t) {
                        self.still(&mut pace);
                        continue;
                    }
                    self.tick()?;
                    if let Pace::Every(step) = pace {
                        // late: go on from now. The run is then slower than asked; no tick is left out
                        due = (due + step).max(Instant::now());
                    }
                    if self.saved.1.elapsed() >= every {
                        self.save_new();
                    }
                }
            }
        }
    }

    fn why_not(&self) -> String {
        hold(&self.shared.status).save_error.clone().unwrap_or_default()
    }

    fn answer_save(&self, n: u64, done: Result<(), String>) {
        let mut all = hold(&self.shared.saves);
        if all.len() == ANSWERS {
            all.pop_front();
        }
        all.push_back((n, done));
    }

    fn still(&self, pace: &mut Pace) {
        *pace = Pace::Still;
        hold(&self.shared.status).phase = Phase::Paused;
    }
}

impl Status {
    pub fn to_json(&self) -> Value {
        let phase = match self.phase {
            Phase::Starting => "starting",
            Phase::Paused => "paused",
            Phase::Playing => "playing",
            Phase::Failed => "failed",
            Phase::Stopped => "stopped",
        };
        json!({
            "phase": phase, "tick": self.tick, "begins": self.begins, "outcome": self.outcome, "speed": self.speed, "error": self.error, "notices": self.notices,
            "saved_tick": self.saved.map(|s| s.0), "save_ms": self.saved.map(|s| s.1),
            "save": self.save, "saves": self.saved.map_or(0, |s| s.2), "save_error": self.save_error,
            "tick_ms": self.tick_ms, "tick_ms_max": self.tick_ms_max, "look_ms": self.look_ms, "copy_ms": self.copy_ms,
            "snaps": self.snaps, "unseen": self.unseen, "start_ms": self.start_ms,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(what: impl Fn() -> bool) {
        let t = Instant::now();
        while !what() {
            assert!(t.elapsed() < Duration::from_secs(60), "nothing came of it");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn names(dir: &std::path::Path) -> Vec<Option<String>> {
        let all = Store::open_read_only(dir).unwrap().list().unwrap();
        all.into_iter().filter_map(|c| c.1.ok()).map(|c| c.name).collect()
    }

    fn begin(name: &str) -> (PathBuf, PathBuf, Host) {
        let root = std::env::temp_dir().join(format!("zsim-host-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        crate::runs::lay_out(&root).unwrap();
        let dir = root.join("r");
        let setup = Setup::New {
            dir: dir.clone(),
            root: root.clone(),
            config: Some("configs/small.yaml".into()),
            sets: vec!["run.seed=3".into()],
        };
        // (it saves by itself after every tick: none of these answers for one that was asked for)
        let h = Host::start_with(setup, save::Policy { every: 1, ..Default::default() }, SAVE_EVERY);
        wait(|| h.status().phase == Phase::Paused);
        (root, dir, h)
    }

    #[test]
    fn a_save_is_told_of_once_it_is_on_the_disk() {
        let (root, dir, mut h) = begin("told");
        // hold the run up in the middle of a tick: it cannot get to the save
        let shared = h.shared.clone();
        let held = hold(&shared.snap);
        h.play(0.0);
        std::thread::sleep(Duration::from_millis(300));
        let n = h.save(Some("by hand".into()));
        std::thread::sleep(Duration::from_millis(200));
        assert!(h.saves().is_empty(), "told of before it was made");
        assert!(!names(&dir).contains(&Some("by hand".into())));
        drop(held);
        wait(|| !hold(&h.shared.saves).is_empty());
        assert_eq!(h.saves(), [(n, Ok(()))]);
        assert!(names(&dir).contains(&Some("by hand".into())));
        wait(|| h.status().tick > 5);
        assert!(h.status().saved.is_some_and(|s| s.2 > 3), "it saved by itself too");
        assert!(h.saves().is_empty(), "and that is no answer");

        // no room for a save: said, with the reason, and the run goes on
        h.pause();
        wait(|| h.status().phase == Phase::Paused);
        std::fs::rename(dir.join("ck"), dir.join("away")).unwrap();
        std::fs::write(dir.join("ck"), "in the way").unwrap();
        let n = h.save(Some("lost".into()));
        wait(|| !hold(&h.shared.saves).is_empty());
        let said = h.saves();
        assert!(matches!(&said[..], [(m, Err(why))] if *m == n && !why.is_empty()), "{said:?}");
        std::fs::remove_file(dir.join("ck")).unwrap();
        std::fs::rename(dir.join("away"), dir.join("ck")).unwrap();
        let n = h.save(Some("found".into()));
        wait(|| !hold(&h.shared.saves).is_empty());
        assert_eq!(h.saves(), [(n, Ok(()))]);
        drop(h);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn nothing_of_a_trial_is_kept() {
        let (root, dir, mut h) = begin("trial");
        h.until(12);
        wait(|| h.status().tick == 12 && h.status().phase == Phase::Paused);
        let n = h.trial();
        wait(|| !hold(&h.shared.saves).is_empty());
        assert_eq!(h.saves(), [(n, Ok(()))]);
        let files = |d: &str| {
            let mut all: Vec<_> = std::fs::read_dir(dir.join(d)).unwrap().map(|f| f.unwrap()).collect();
            all.sort_by_key(|f| f.file_name());
            all.iter().map(|f| (f.file_name(), std::fs::read(f.path()).unwrap())).collect::<Vec<_>>()
        };
        let before = (files("ck"), files("hist"));
        h.until(40);
        wait(|| h.status().tick == 40 && h.status().phase == Phase::Paused);
        h.save(Some("no".into()));
        assert!(h.rest(Duration::from_secs(10)));
        assert!(matches!(&h.saves()[..], [(_, Err(_))]));
        drop(h);
        assert!(before == (files("ck"), files("hist")), "something was written");
        let h = Host::start(Setup::Open { dir, save: None });
        wait(|| h.status().phase == Phase::Paused);
        assert_eq!(h.status().tick, 12);
        drop(h);
        let _ = std::fs::remove_dir_all(root);
    }
}
