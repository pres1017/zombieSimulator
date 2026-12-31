//! The fights of a tick, blow by blow, tell the same as the log does in sum.

mod common;

use common::{attached, parse, resumed, start_as, state};
use serde_json::Value;
use sim_core::tick::blows::{Came, Clash, Deed, How};
use sim_core::tick::{Run, STAGES};

/// A tick, and the `combat` lines it logged.
fn tick(r: &mut Run) -> Vec<Value> {
    let reps = r.run_ticks(1, STAGES[STAGES.len() - 1]).unwrap();
    parse(&reps.iter().flat_map(|x| x.events.clone()).collect::<Vec<_>>(), "combat")
}

fn number(v: &Value) -> usize {
    v.as_u64().unwrap_or(0) as usize
}

fn told(c: &Clash, line: &Value) {
    let of = |id: u32, what: &dyn Fn(Deed, Came) -> bool| {
        c.blows.iter().filter(|b| b.by == id && what(b.deed, b.came)).count()
    };
    let through = |c: Came| c > Came::Stopped;
    let mut shots = 0;
    for p in line["p"].as_array().unwrap() {
        let id = number(&p[0]) as u32;
        assert!(c.people.iter().any(|x| x.id == id));
        shots += number(&p[2]);
        if c.more == 0 {
            assert_eq!(of(id, &|d, _| d == Deed::Shot), number(&p[2]), "shots of {id}: {line}");
        }
        // (what rocks one back need not get through)
        let landed = of(id, &|d, c| matches!(d, Deed::Shot | Deed::Swing) && through(c));
        assert!(landed >= number(&p[3]), "hits of {id}: {line}");
        assert_eq!(of(id, &|_, c| c == Came::Down), number(&p[4]), "put down by {id}: {line}");
        let hurt: Vec<Came> = (c.blows.iter())
            .filter(|b| matches!(b.deed, Deed::Bite | Deed::Feed) && b.at == id && b.came != Came::Nothing)
            .map(|b| b.came)
            .collect();
        // (somebody can be wounded more than once: the line says the worst of it, and nobody is hurt once
        // they are dead)
        let dead = hurt.iter().position(|&c| c == Came::Killed);
        assert!(dead.is_none_or(|k| k + 1 == hurt.len()), "hurt after they died, {id}: {hurt:?}");
        // (only a brute kills somebody on their feet; and what puts them out is a bite, their first or one more)
        let felled = hurt.iter().position(|&c| c == Came::Felled);
        assert!(
            felled.is_none_or(|k| hurt[k + 1..].iter().all(|c| matches!(c, Came::Torn | Came::Killed))),
            "{hurt:?}"
        );
        let first = !hurt.iter().take(felled.unwrap_or(0)).any(|c| matches!(c, Came::Bitten | Came::Torn));
        let hurt: Vec<Came> = (hurt.into_iter())
            .map(|c| {
                if c != Came::Felled {
                    c
                } else if first && p[5] != "torn" {
                    Came::Bitten
                } else {
                    Came::Torn
                }
            })
            .collect();
        let worst = [Came::Killed, Came::Bitten, Came::Scratched, Came::Torn].into_iter().find(|c| hurt.contains(c));
        let how = match p[5].as_str() {
            Some("killed") => Some(Came::Killed),
            Some("bitten") => Some(Came::Bitten),
            Some("scratched") => Some(Came::Scratched),
            Some("torn") => Some(Came::Torn),
            _ => None,
        };
        assert_eq!(worst, how, "what became of {id}: {line}");
    }
    for z in line["z"].as_array().unwrap() {
        let id = number(&z[0]) as u32;
        assert!(c.undead.iter().any(|x| x.id == id));
        let mut last =
            c.blows.iter().filter(|b| b.at == id && matches!(b.deed, Deed::Shot | Deed::Swing)).map(|b| b.came);
        let down = last.clone().filter(|c| *c == Came::Down).count();
        assert_eq!(down, usize::from(z[2] == "down"), "{id}: {line}");
        // nobody strikes at one that is down, and it does nothing more
        assert!(down == 0 || last.next_back() == Some(Came::Down));
        let fell = c.blows.iter().position(|b| b.at == id && b.came == Came::Down);
        assert!(fell.is_none_or(|f| c.blows[f..].iter().all(|b| b.by != id || !b.deed.of_the_undead())));
    }
    assert_eq!(shots > 0, c.blows.iter().any(|b| b.deed == Deed::Shot));
    assert!(c.blows.windows(2).all(|w| w[0].round <= w[1].round), "round after round");
    assert_eq!(
        (c.b, i64::from(c.floor)),
        (line["bld"].as_i64().unwrap_or(-1) as i32, line["fl"].as_i64().unwrap_or(0))
    );
}

#[test]
fn a_fight_blow_by_blow_is_the_one_in_the_log() {
    let (snap, native) = start_as(&["run.seed=3", "strain.virulence=2.5"]);
    let mut r = attached(snap, &native);
    let (mut close, mut shot, mut hurt, mut down) = (0, 0, 0, 0);
    let mut other: Option<Run> = None;
    for t in 0..220 {
        let lines = tick(&mut r);
        // (an approach nobody fired at has no line)
        let fights: Vec<&Clash> = (r.clashes().iter())
            .filter(|c| c.how == How::Close || c.how == How::Approach && !c.blows.is_empty())
            .collect();
        assert_eq!(fights.len(), lines.len(), "tick {t}");
        for (c, l) in fights.iter().zip(&lines) {
            assert_eq!(if c.how == How::Close { "close" } else { "shoot" }, l["ph"]);
            told(c, l);
            *(if c.how == How::Close { &mut close } else { &mut shot }) += 1;
            hurt += c.blows.iter().filter(|b| b.deed == Deed::Bite && b.came > Came::Down).count();
            down += c.blows.iter().filter(|b| b.came == Came::Down).count();
        }
        // a run that was opened again has none, and then the very same
        if let Some(o) = &mut other {
            tick(o);
            assert_eq!(o.clashes(), r.clashes(), "tick {t}");
        }
        if t == 120 {
            let o = resumed(&mut r, &native);
            assert!(o.clashes().is_empty());
            other = Some(o);
        }
    }
    assert_eq!(state(other.as_mut().unwrap()), state(&mut r));
    assert!(close > 20 && shot > 0 && hurt > 5 && down > 5, "{close} close, {shot} shot, {hurt} hurt, {down} down");
}
