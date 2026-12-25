//! What the outbreak leaves behind (`marks`): the same whether one watched or not, whether a run was
//! played through or opened again, there to stay, and never there for no reason.

use std::sync::Arc;

use sim_host::marks::{tally, What};
use sim_host::{Host, Phase, Setup, Snap};

mod common;
use common::{begin, digest, wait, Dir, TICKS};

fn at(h: &mut Host, t: i64) -> Arc<Snap> {
    h.until(t);
    let mut out = None;
    wait(h, |h| h.status().tick >= t && h.status().phase == Phase::Paused);
    for _ in 0..500 {
        out = h.snap().or(out);
        if out.as_ref().is_some_and(|s| s.tick == t) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    out.unwrap()
}

#[test]
fn marks_are_the_same_after_opening_the_run_again_and_none_goes() {
    let d = Dir::new("marks");
    let mut h = begin(&d, "through");
    let half = at(&mut h, TICKS / 2).marks.since(0);
    let whole = at(&mut h, TICKS);
    let all = whole.marks.since(0);
    let how = tally(&whole.marks);
    assert!(how[&What::Bitten] > 3 && how[&What::Turned] + how[&What::Died] > 0, "{how:?}");
    // what was there is there still, in its place
    assert!(half.len() < all.len() && all[..half.len()] == half);
    assert!(all.iter().is_sorted_by_key(|m| m.t) && all.iter().all(|m| i64::from(m.t) <= whole.tick));
    let end = digest(&mut h);
    drop(h);

    // put away half way and taken up again
    let dir = d.0.join("parts");
    let mut h = begin(&d, "parts");
    at(&mut h, TICKS / 2);
    drop(h);
    let mut h = Host::start(Setup::Open { dir, save: None });
    wait(&h, |h| h.status().phase != Phase::Starting);
    let again = at(&mut h, TICKS);
    assert_eq!(again.marks.since(0), all);
    assert_eq!(digest(&mut h), end);
    // (and those who were put down before it was opened lie where they did)
    let lie = |s: &Snap| {
        let u = &s.undead;
        (0..u.s.len()).map(|k| (u.s[k] & 1, u.at[k], u.x[k].to_bits(), u.y[k].to_bits())).collect::<Vec<_>>()
    };
    assert_eq!(lie(&again), lie(&whole));
}
