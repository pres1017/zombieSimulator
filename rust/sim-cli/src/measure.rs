//! Time, CPU, memory and allocation counts for the benchmarks (Linux `/proc`; elsewhere the
//! CPU and memory figures are `null`).

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use serde_json::{json, Value};

static ALLOCS: AtomicU64 = AtomicU64::new(0);
static ALLOC_BYTES: AtomicU64 = AtomicU64::new(0);
static LIVE: AtomicU64 = AtomicU64::new(0);
static PEAK: AtomicU64 = AtomicU64::new(0);

/// The system allocator, counting allocations, bytes asked for, and the most heap held at once.
pub struct Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            note_alloc(l.size() as u64);
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        LIVE.fetch_sub(l.size() as u64, Relaxed);
    }

    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        let q = unsafe { System.realloc(p, l, new) };
        if !q.is_null() {
            LIVE.fetch_sub(l.size() as u64, Relaxed);
            note_alloc(new as u64);
        }
        q
    }
}

fn note_alloc(size: u64) {
    ALLOCS.fetch_add(1, Relaxed);
    ALLOC_BYTES.fetch_add(size, Relaxed);
    let live = LIVE.fetch_add(size, Relaxed) + size;
    PEAK.fetch_max(live, Relaxed);
}

#[derive(Clone, Copy)]
pub struct Mark {
    wall: Instant,
    cpu: Option<f64>,
    allocs: u64,
    bytes: u64,
}

pub struct Span {
    pub wall_s: f64,
    pub cpu_s: Option<f64>,
    pub allocs: u64,
    pub alloc_bytes: u64,
    pub heap_peak_mib: f64,
}

impl Span {
    pub fn json(&self) -> Value {
        json!({"wall_s": self.wall_s, "cpu_s": self.cpu_s, "allocs": self.allocs,
               "alloc_mib": self.alloc_bytes as f64 / 1048576.0, "heap_peak_mib": self.heap_peak_mib})
    }
}

pub fn now() -> Mark {
    PEAK.store(LIVE.load(Relaxed), Relaxed);
    Mark { wall: Instant::now(), cpu: cpu_seconds(), allocs: ALLOCS.load(Relaxed), bytes: ALLOC_BYTES.load(Relaxed) }
}

/// Heap held now, in MiB.
pub fn live_mib() -> f64 {
    LIVE.load(Relaxed) as f64 / 1048576.0
}

/// Since `m`; the heap peak is the most held at once since `m`.
pub fn since(m: Mark) -> Span {
    Span {
        wall_s: m.wall.elapsed().as_secs_f64(),
        cpu_s: cpu_seconds().zip(m.cpu).map(|(b, a)| b - a),
        allocs: ALLOCS.load(Relaxed) - m.allocs,
        alloc_bytes: ALLOC_BYTES.load(Relaxed) - m.bytes,
        heap_peak_mib: PEAK.load(Relaxed) as f64 / 1048576.0,
    }
}

/// CPU time of this thread (user and system), from `/proc/thread-self/schedstat` (nanoseconds).
fn cpu_seconds() -> Option<f64> {
    let s = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
    s.split_whitespace().next()?.parse::<f64>().ok().map(|ns| ns / 1e9)
}

/// The process's peak resident memory, in MiB.
pub fn peak_rss_mib() -> Option<f64> {
    status_mib("VmHWM:")
}

/// Its resident memory now, in MiB.
pub fn rss_mib() -> Option<f64> {
    status_mib("VmRSS:")
}

fn status_mib(key: &str) -> Option<f64> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = s.lines().find(|l| l.starts_with(key))?;
    line.split_whitespace().nth(1)?.parse::<f64>().ok().map(|kb| kb / 1024.0)
}
