//! Squares of the county, made on a thread of their own: the screen asks for those it is about to
//! need, and takes them when they are there.

use std::collections::HashSet;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use super::chunk::{make, Chunk, Key};
use super::land::Land;
use crate::map::Map;

/// The thread that makes squares. It ends when this is let go of.
pub struct Loader {
    ask: Sender<Key>,
    done: Receiver<(Key, Chunk, f32)>,
    /// Asked for and not taken yet.
    pub waiting: HashSet<Key>,
}

impl Loader {
    pub fn new(map: Arc<Map>, land: Arc<Land>) -> Loader {
        let (ask, asked) = channel::<Key>();
        let (tell, done) = channel();
        let work = move || {
            for k in asked {
                let t = std::time::Instant::now();
                let c = make(&map, &land, &map.floors, k);
                if tell.send((k, c, t.elapsed().as_secs_f32() * 1e3)).is_err() {
                    return;
                }
            }
        };
        let _ = std::thread::Builder::new().name("squares".into()).spawn(work);
        Loader { ask, done, waiting: HashSet::new() }
    }

    pub fn want(&mut self, k: Key) {
        if self.waiting.insert(k) {
            let _ = self.ask.send(k);
        }
    }

    /// One that is ready, and how long it took, ms.
    pub fn take(&mut self) -> Option<(Key, Chunk, f32)> {
        let got = self.done.try_recv().ok()?;
        self.waiting.remove(&got.0);
        Some(got)
    }
}
