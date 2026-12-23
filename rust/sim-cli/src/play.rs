//! `zsim play` and `zsim play-bench`: a recorded run played back (sim-core `observe`).

use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use serde_json::json;
use sim_core::history::What;
use sim_core::observe::play::{population, Find};
use sim_core::observe::{Lens, Player, Scope, Session, Update, Weight};
use sim_core::save::SaveError;

use crate::history::open;
use crate::measure;

fn say(e: SaveError) -> String {
    e.to_string()
}

/// `zsim play DIR [--save SEQ]`: a question a line in, an answer a line out, both JSON
/// (`observe::session` lists them), until there are no more.
pub fn cmd_play(args: &[String]) -> Result<u8, String> {
    let (dir, seq) = match args {
        [dir] => (dir, None),
        [dir, s, n] if s == "--save" => (dir, Some(n.parse().map_err(|e| format!("--save {n}: {e}"))?)),
        _ => return Err("usage: play DIR [--save SEQ], then a question a line".into()),
    };
    let mut s = Session::new(Arc::new(open(dir, seq)?.0)).map_err(say)?;
    let mut out = std::io::stdout().lock();
    for q in std::io::stdin().lock().lines() {
        let q = q.map_err(|e| e.to_string())?;
        if !q.trim().is_empty() && writeln!(out, "{}", s.answer(&q)).and_then(|_| out.flush()).is_err() {
            break; // nobody listens any more
        }
    }
    Ok(0)
}

/// `zsim play-bench DIR`: what playing the run back costs: ms and MiB for an hour, a day and a jump
/// at a time, on the whole county and on what is near one person, and to look things up.
pub fn cmd_play_bench(args: &[String]) -> Result<u8, String> {
    let [dir] = args else { return Err("usage: play-bench DIR".into()) };
    let live = measure::live_mib();
    let h = Arc::new(open(Path::new(dir).to_str().unwrap_or_default(), None)?.0);
    let (end, day) = (h.end(), h.facts.per_day);
    let mut out = json!({"ticks": end, "people": h.facts.people()});
    let mut time = |name: &str, n: i64, f: &mut dyn FnMut(i64) -> Result<usize, SaveError>| -> Result<(), String> {
        let (mut sum, mut most, mut told) = (0.0, 0.0f64, 0);
        let m = measure::now();
        for k in 0..n {
            let t = Instant::now();
            told += f(k).map_err(say)?;
            let ms = t.elapsed().as_secs_f64() * 1e3;
            (sum, most) = (sum + ms, most.max(ms));
        }
        let held = measure::since(m).heap_peak_mib - live;
        out[name] = json!({"n": n, "mean_ms": sum / n as f64, "max_ms": most, "mean_told": told / n as usize, "held_mib": held});
        Ok(())
    };
    let told = |u: Update| u.people.len() + u.undead.len() + u.houses.len() + u.events.len();
    let near = Lens { scope: Scope::Around((h.facts.people() / 2) as i32, 500.0), ..Lens::default() };
    for (who, lens) in [("county", Lens::default()), ("near_one", near)] {
        let mut p = Player::new(h.clone(), lens).map_err(say)?;
        time(&format!("{who}_jump"), 24, &mut |k| Ok(told(p.seek(k * 7919 % (end + 1))?)))?;
        p.seek(0).map_err(say)?;
        time(&format!("{who}_tick_on"), end.min(2 * day), &mut |_| Ok(told(p.step(1)?)))?;
        p.seek(0).map_err(say)?;
        time(&format!("{who}_hour_on"), end / 12, &mut |_| Ok(told(p.step(12)?)))?;
        time(&format!("{who}_tick_back"), end.min(48), &mut |_| Ok(told(p.step(-1)?)))?;
        time(&format!("{who}_day_back"), (end / day - 1).max(1), &mut |_| Ok(told(p.step(-day)?)))?;
    }
    time("population_by_day", 3, &mut |_| Ok(population(&h, 0, end, day)?.len()))?;
    time("population_by_hour", 1, &mut |_| Ok(population(&h, 0, end, day / 24)?.len()))?;
    let mut p = Player::new(h.clone(), Lens::default()).map_err(say)?;
    p.seek(end / 2).map_err(say)?;
    let county = Find { weight: Some(Weight::County), ..Find::default() };
    time("next_news", 10, &mut |_| Ok(p.find(&county, false)?.map_or(0, |_| 1)))?;
    let people = h.facts.people() as i64;
    time("next_of_someone", 50, &mut |k| {
        let of = Find { about: Some((What::Person, k * 7919 % people)), ..Find::default() };
        Ok(p.find(&of, k % 2 == 0)?.map_or(0, |_| 1))
    })?;
    out["peak_rss_mib"] = json!(measure::peak_rss_mib());
    println!("{out}");
    Ok(0)
}
