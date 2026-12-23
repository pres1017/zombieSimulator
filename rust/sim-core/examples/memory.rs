//! What of a run's state grows: the uncompressed size of each column group in some of its saves.
//!
//! ```text
//! cargo run --release -p sim-core --example memory -- RUN SEQ SEQ ...
//! ```

use std::collections::BTreeMap;

use sim_core::save::Store;
use sim_core::state::codec::Out;

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = args.next().expect("a run's folder");
    let seqs: Vec<u64> = args.map(|a| a.parse().expect("the number of a save")).collect();
    let mut all: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut ticks = vec![];
    for (k, &seq) in seqs.iter().enumerate() {
        let mut store = Store::open_read_only(dir.as_ref()).expect("a run");
        let mut run = store.restore(seq).expect("a save").run;
        ticks.push(run.sim().tick);
        let mut add = |name: String, bytes: usize| {
            let group: Vec<&str> = name.split(['.', ':']).take(3).collect();
            all.entry(group.join(".")).or_insert_with(|| vec![0.0; seqs.len()])[k] += bytes as f64 / 1048576.0;
        };
        let snap = run.snapshot();
        let head = {
            let mut out = Out::to_sink(|name, col| {
                let a = col.as_array();
                add(name, a.len() * a.dtype().size());
            });
            snap.encode_into(&mut out, "memory").expect("encodes")
        };
        add("header".into(), serde_json::Value::Object(head).to_string().len());
    }
    let mut rows: Vec<_> = all.into_iter().collect();
    rows.sort_by(|a, b| b.1.iter().cloned().fold(0.0, f64::max).total_cmp(&a.1.iter().cloned().fold(0.0, f64::max)));
    println!("MiB at tick {ticks:?}");
    for (name, sizes) in rows.iter().take(25) {
        println!("{name:34}{}", sizes.iter().map(|s| format!("{s:9.2}")).collect::<String>());
    }
    let sum = |k: usize| rows.iter().map(|r| r.1[k]).sum::<f64>();
    println!("{:34}{}", "all", (0..seqs.len()).map(|k| format!("{:9.2}", sum(k))).collect::<String>());
}
