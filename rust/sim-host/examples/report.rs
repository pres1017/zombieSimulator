//! The closing report of a kept run: `report DIR [TICK] [ID ..]` (the people to follow). JSON.

use sim_core::history::view::Area;
use sim_core::save::Store;
use sim_host::story;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let store = Store::open_read_only(std::path::Path::new(&a[0])).unwrap();
    let ck = store.list().unwrap().into_iter().rev().find_map(|c| c.1.ok()).expect("a save");
    let h = store.history(&ck).unwrap();
    let v = h.at(a.get(1).and_then(|t| t.parse().ok()).filter(|t| *t > 0).unwrap_or(h.end()));
    let who: Vec<i64> = a.iter().skip(2).map(|p| p.parse().unwrap()).collect();
    let towns: Vec<_> = v
        .facts()
        .towns()
        .map(|(name, x, y, r)| story::Town { name: name.into(), area: Area { x, y, r: r.max(400.0) } })
        .collect();
    let began = std::time::Instant::now();
    let said = story::report(v, "the county", &towns, &who, true).unwrap();
    eprintln!("{:.0} ms", began.elapsed().as_secs_f64() * 1e3);
    let began = std::time::Instant::now();
    let p = story::playback(v, true).unwrap();
    let (kb, steps) = (p["data"].as_str().map_or(0, str::len) / 1024, p["undead"].as_array().map_or(0, Vec::len));
    eprintln!("played back: {:.0} ms, {kb} KB, {steps} steps", began.elapsed().as_secs_f64() * 1e3);
    println!("{}", serde_json::to_string_pretty(&said).unwrap());
}
