//! Squares of the county, made on a thread of their own. Each frame the screen says which squares it
//! lacks, nearest first, and that takes the place of what it said before: whoever flies over ten
//! towns leaves no work behind for places nobody looks at any more.

use std::collections::HashSet;
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::chunk::{make, Chunk, Key};
use super::land::Land;
use crate::map::Map;

/// Squares made and not taken yet: past these the thread waits.
const READY: usize = 3;
/// After so many, and so long without another, memory is handed back.
const A_VIEW: u32 = 8;
const STILL: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Wish {
    /// The first to be made is last.
    list: Vec<Key>,
    /// Being made, or made and not taken yet.
    out: HashSet<Key>,
    over: bool,
}

/// The thread that makes squares. It ends when this is let go of.
pub struct Loader {
    wish: Arc<(Mutex<Wish>, Condvar)>,
    done: Receiver<(Key, Chunk, f32)>,
    wanted: HashSet<Key>,
    /// Made, and by then wanted no longer.
    pub in_vain: u32,
}

impl Loader {
    pub fn new(map: Arc<Map>, land: Arc<Land>) -> Loader {
        let wish = Arc::new((Mutex::new(Wish::default()), Condvar::new()));
        let (tell, done) = sync_channel(READY);
        let asked = wish.clone();
        // (squares made since memory was last handed back, and when the last one was)
        let (mut since, mut last) = (0, Instant::now());
        let work = move || loop {
            let (lock, bell) = &*asked;
            let mut w = lock.lock().unwrap_or_else(PoisonError::into_inner);
            let k = loop {
                if w.over {
                    return;
                }
                if let Some(k) = w.list.pop() {
                    break k;
                }
                if since < A_VIEW {
                    w = bell.wait(w).unwrap_or_else(PoisonError::into_inner);
                } else if last.elapsed() < STILL {
                    w = bell.wait_timeout(w, STILL).unwrap_or_else(PoisonError::into_inner).0;
                } else {
                    // Making a view of the town takes far more than what is left of it on the graphics card.
                    drop(w);
                    crate::heap::give_back();
                    since = 0;
                    w = lock.lock().unwrap_or_else(PoisonError::into_inner);
                }
            };
            w.out.insert(k);
            drop(w);
            let t = Instant::now();
            let c = make(&map, &land, &map.floors, k);
            if tell.send((k, c, t.elapsed().as_secs_f32() * 1e3)).is_err() {
                return;
            }
            (since, last) = (since + 1, Instant::now());
        };
        let _ = std::thread::Builder::new().name("squares".into()).spawn(work);
        Loader { wish, done, wanted: HashSet::new(), in_vain: 0 }
    }

    /// The squares that are lacking now, the most wanted first. All asked for before is forgotten.
    pub fn want(&mut self, keys: &[Key]) {
        self.wanted = keys.iter().copied().collect();
        let (lock, bell) = &*self.wish;
        let mut w = lock.lock().unwrap_or_else(PoisonError::into_inner);
        w.list = keys.iter().rev().filter(|k| !w.out.contains(k)).copied().collect();
        drop(w);
        bell.notify_one();
    }

    /// One that is ready and still wanted, and how long it took, ms.
    pub fn take(&mut self) -> Option<(Key, Chunk, f32)> {
        loop {
            let got = self.done.try_recv().ok()?;
            self.wish.0.lock().unwrap_or_else(PoisonError::into_inner).out.remove(&got.0);
            if self.wanted.remove(&got.0) {
                return Some(got);
            }
            self.in_vain += 1;
        }
    }

    /// How many are wanted and not there.
    pub fn waiting(&self) -> usize {
        self.wanted.len()
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.wish.0.lock().unwrap_or_else(PoisonError::into_inner).over = true;
        self.wish.1.notify_one();
    }
}
