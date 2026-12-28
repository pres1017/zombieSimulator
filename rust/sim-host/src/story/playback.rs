//! The county from the first hour on, seen from above: where the undead were, and for how long.
//!
//! The county is laid out in squares. For every step of it the squares that changed are told, each with
//! how long there have been undead in it so far, and how many are in it now. Nothing is made up between
//! two steps: it is counted from where the record has each of them, tick after tick.

use serde_json::{json, Value};
use sim_core::history::record::{state as bit, OUT};
use sim_core::history::View;

use super::report::{beginning, may_tell, outcome};
use super::Result;

/// So many squares across a county, and never smaller than this, m.
const ACROSS: f64 = 200.0;
const LEAST_M: f64 = 60.0;
/// It takes no more steps than this, however long the run was.
const STEPS: i64 = 1200;
/// And goes on for so long after the last of them was there.
const AFTER_DAYS: i64 = 3;
/// How long they were there is told in so many shades: as much darker from an hour to six as from a day to
/// six. The last is for two weeks and more.
pub const SHADES: f64 = 64.0;
pub const DARKEST_H: f64 = 336.0;

/// The shade of a square after `ticks` with undead in it.
pub fn shade(ticks: u32, tick_min: f64) -> u8 {
    let hours = f64::from(ticks) * tick_min / 60.0;
    let s = SHADES * (1.0 + hours).ln() / (1.0 + DARKEST_H).ln();
    if ticks == 0 {
        0
    } else {
        s.clamp(1.0, SHADES) as u8
    }
}

/// And of how many are there: two more for twice as many.
fn crowd(n: i32) -> u8 {
    (2.0 * f64::from(1 + n.max(0)).log2()).min(255.0) as u8
}

fn base64(bytes: &[u8]) -> String {
    const OF: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = c.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - c.len()));
        for k in 0..4 {
            let at = (n >> (18 - 6 * k) & 63) as usize;
            out.push(if k > c.len() { '=' } else { OF[at] as char });
        }
    }
    out
}

/// `closed`: the player has closed the book. Where it began would show at once, so it is not to be had
/// before the report tells that.
///
/// `data` (base64) holds for each step how many squares changed (4 bytes, the lowest first), and then each
/// of them: which, row by row from the southwest (2 bytes), its shade, and how many are there (1 each).
pub fn playback(v: View, closed: bool) -> Result<Value> {
    let f = v.facts();
    let Some(fr) = v.frame()? else { return Ok(json!({"error": "nothing was noted yet"})) };
    if !may_tell(f, outcome(&v, &fr)?.0, closed) {
        return Ok(json!({"error": "it would show how it began"}));
    }
    let from = beginning(&v)?.map_or(0, |e| e.t);
    let cell = (f.width / ACROSS).max(LEAST_M);
    let across = (f.width / cell).ceil() as i32;
    let all = (across * across) as usize;
    // (by the tick: whose square is which from then on)
    let square = |x: f64, y: f64| {
        let k = |m: f64| ((m / cell) as i32).clamp(0, across - 1);
        k(y) * across + k(x)
    };
    let mut moves: Vec<(i32, i32, i32)> = vec![];
    v.undead_steps(|r| {
        let at = match r.at {
            _ if r.s & (bit::DEAD | bit::GONE) != 0 => -1,
            b if b >= 0 => square(f64::from(f.b_x[b as usize]), f64::from(f.b_y[b as usize])),
            OUT => {
                let m = |c: i16| (f64::from(c) + 0.5) * sim_core::history::record::CELL_M;
                square(m(r.x), m(r.y))
            }
            _ => return,
        };
        moves.push((r.t, r.who, at));
    })?;
    // (until some days after the last of them was seen, or to now)
    let last = moves.last().map_or(from, |m| i64::from(m.0));
    let none = fr.undead.iter().all(|r| r.s & (bit::DEAD | bit::GONE) != 0);
    let to = if none { v.tick().min(last + AFTER_DAYS * f.per_day) } else { v.tick() }.max(from + 1);
    let step = ((to - from) as u64).div_ceil(STEPS as u64) as i64;
    let steps = ((to - from) as u64).div_ceil(step as u64) as usize;
    let mut fell = vec![0u32; steps];
    // (whoever left bitten may die of it on the way)
    for e in v.since(0, |k| matches!(k, "death" | "turned_outside"))?.iter().filter(|e| e.t < to) {
        fell[(((e.t - from).max(0) / step) as usize).min(steps - 1)] += 1;
    }

    let mut now: Vec<i32> = vec![]; // where each of them is
    let (mut there, mut long) = (vec![0i32; all], vec![0u32; all]);
    let mut told = vec![(0u8, 0u8); all];
    let mut with: Vec<u32> = vec![]; // squares that have, or just had, undead in them
    let mut data: Vec<u8> = vec![];
    let (mut undead, mut dead) = (vec![], vec![]);
    let (mut next, mut up, mut lost) = (0, 0i64, 0);
    for (k, fell) in fell.iter().enumerate() {
        for t in from + k as i64 * step..(from + (k as i64 + 1) * step).min(to) {
            while let Some(&(at, who, to)) = moves.get(next).filter(|m| i64::from(m.0) <= t) {
                next += 1;
                debug_assert!(i64::from(at) <= t);
                now.resize(now.len().max(who as usize + 1), -1);
                let was = std::mem::replace(&mut now[who as usize], to);
                up += i64::from(to >= 0) - i64::from(was >= 0);
                if was >= 0 {
                    there[was as usize] -= 1;
                }
                if to >= 0 {
                    there[to as usize] += 1;
                    with.push(to as u32);
                }
            }
            with.sort_unstable();
            with.dedup();
            for &c in &with {
                long[c as usize] += u32::from(there[c as usize] > 0);
            }
        }
        let at = data.len();
        data.extend([0; 4]);
        let mut n = 0u32;
        with.retain(|&c| {
            let c = c as usize;
            let is = (shade(long[c], f.tick_min), crowd(there[c]));
            if is != told[c] {
                told[c] = is;
                data.extend((c as u16).to_le_bytes());
                data.extend([is.0, is.1]);
                n += 1;
            }
            there[c] > 0
        });
        data[at..at + 4].copy_from_slice(&n.to_le_bytes());
        lost += fell;
        undead.push(up);
        dead.push(lost);
    }
    Ok(json!({"across": across, "cell": cell, "from": from, "step": step, "to": to, "undead": undead,
              "dead": dead, "start": f.start_min, "tick_min": f.tick_min,
              "shades": SHADES, "darkest": DARKEST_H, "data": base64(&data)}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_can_be_read_again() {
        for (what, is) in [("", ""), ("M", "TQ=="), ("Ma", "TWE="), ("Man", "TWFu"), ("Many", "TWFueQ==")] {
            assert_eq!(base64(what.as_bytes()), is);
        }
    }

    #[test]
    fn it_only_gets_darker() {
        let all: Vec<u8> = (0..6000).map(|t| shade(t, 5.0)).collect();
        assert!(all.windows(2).all(|w| w[0] <= w[1]) && all[0] == 0 && all[1] > 0);
        assert_eq!(shade(12 * 336, 5.0), 64);
        // (an hour, a day and a week are told apart at a glance)
        assert!(all[12] >= 6 && all[288] > all[12] + 20 && all[2016] > all[288] + 15, "{} {}", all[12], all[288]);
    }
}
