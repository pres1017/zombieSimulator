//! Replay NumPy's recorded draws (`tests/phase3/rng/golden.zsfx`, written by
//! `tools/phase3/rng_golden.py`) through [`Generator`] and name the first draw that differs.
//!
//! The file's header holds a script: cases, each a list of operations on numbered
//! generators (`new`, `spawn`, `clone`, then draws such as `normal` or `choice`). Array `out`
//! holds every operation's outputs as raw 64-bit words (a double's bits, an integer as two's
//! complement, a generator's state as six words), array `state` the state of the generator
//! the operation used, after it, six words per operation. Floats in the script are written
//! as their bits (`"0x3ff0000000000000"`), so no decimal parsing stands between NumPy's
//! arguments and ours.
//!
//! A test-only `hook` can stand in for any operation; the negative controls in this file's
//! tests use it to swap in a wrong algorithm and check the report names the right draw.

use std::collections::BTreeMap;
use std::fmt;

use serde_json::{json, Value};

use super::{Generator, Pcg64};
use crate::error::Result;
use crate::fixture::{Dtype, Fixture};
use crate::{bail, Error};

/// Six words: state high/low, increment high/low, has_uint32, uinteger (as in the tickzero
/// snapshot's `rng` columns).
pub fn state_words(p: &Pcg64) -> [u64; 6] {
    [
        (p.state >> 64) as u64,
        p.state as u64,
        (p.inc >> 64) as u64,
        p.inc as u64,
        u64::from(p.has_uint32),
        u64::from(p.uinteger),
    ]
}

pub fn state_from_words(w: &[u64]) -> Pcg64 {
    Pcg64 {
        state: (u128::from(w[0]) << 64) | u128::from(w[1]),
        inc: (u128::from(w[2]) << 64) | u128::from(w[3]),
        has_uint32: w[4] != 0,
        uinteger: w[5] as u32,
    }
}

fn hex(p: &Pcg64) -> String {
    format!(
        "{{state: 0x{:032x}, inc: 0x{:032x}, has_uint32: {}, uinteger: {}}}",
        p.state,
        p.inc,
        u8::from(p.has_uint32),
        p.uinteger
    )
}

/// The recorded script and NumPy's answers.
pub struct Golden {
    pub header: Value,
    out: Vec<u64>,
    states: Vec<u64>,
}

fn u64s(fx: &Fixture, name: &str) -> Result<Vec<u64>> {
    let (dt, b) = fx.column(name)?;
    if dt != Dtype::U64 {
        bail!("array {name:?} is {}, wanted <u8", dt.as_str());
    }
    Ok(b.chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).collect())
}

impl Golden {
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Golden> {
        let fx = Fixture::open(path)?;
        if fx.head_str("schema") != Some("rng-golden") {
            bail!("not an rng-golden fixture (schema {:?})", fx.head_str("schema"));
        }
        Ok(Golden { out: u64s(&fx, "out")?, states: u64s(&fx, "state")?, header: fx.header })
    }

    fn cases(&self) -> Result<&Vec<Value>> {
        self.header.get("cases").and_then(Value::as_array).ok_or_else(|| Error::new("header has no cases"))
    }
}

/// Where one operation sits in the script, handed to a test hook.
pub struct Ctx<'a> {
    pub case: &'a str,
    pub index: usize,
    pub op: &'a Value,
}

/// The generators of one case, by number, and how each was made (for the report).
#[derive(Default)]
pub struct Gens {
    pub g: Vec<Option<Generator>>,
    pub made: Vec<String>,
    /// Generator states by inventory path, for `snapshot` operations (from a tick-zero
    /// snapshot read by [`crate::state::Snapshot::generators`]).
    pub source: BTreeMap<String, Pcg64>,
}

impl Gens {
    pub fn get(&mut self, i: usize) -> Result<&mut Generator> {
        self.g.get_mut(i).and_then(Option::as_mut).ok_or_else(|| Error::new(format!("generator {i} not made yet")))
    }

    pub fn put(&mut self, i: usize, g: Generator, made: String) {
        if self.g.len() <= i {
            self.g.resize(i + 1, None);
            self.made.resize(i + 1, String::new());
        }
        self.g[i] = Some(g);
        self.made[i] = made;
    }
}

/// The first place Rust and NumPy part ways.
#[derive(Debug, Clone, PartialEq)]
pub struct Divergence {
    pub case: String,
    /// How the generator was made, e.g. `default_rng([1, 44])` or `default_rng([1, 22]).spawn(2)[1]`.
    pub stream: String,
    pub op_index: usize,
    pub method: String,
    /// The operation as recorded (floats as bits).
    pub args: Value,
    /// `Some(k)`: the k-th output of the operation differs. `None`: every output matched (or
    /// the counts differ, see `observed_len`) and the generator's state after it differs.
    pub draw: Option<usize>,
    /// A long draw stored as ends + digest (`digest` op field): the ends match, a draw
    /// between them differs; `expected`/`observed` are then the digests.
    pub digest_differs: bool,
    pub expected: Option<u64>,
    pub observed: Option<u64>,
    pub expected_len: usize,
    pub observed_len: usize,
    pub state_before: Pcg64,
    pub expected_state_after: Pcg64,
    pub observed_state_after: Pcg64,
}

impl Divergence {
    pub fn to_json(&self) -> Value {
        json!({
            "case": self.case, "stream": self.stream, "op_index": self.op_index, "method": self.method,
            "args": self.args, "draw": self.draw, "digest_differs": self.digest_differs,
            "expected_bits": self.expected.map(|b| format!("0x{b:016x}")),
            "observed_bits": self.observed.map(|b| format!("0x{b:016x}")),
            "expected_value_if_f64": self.expected.map(f64::from_bits),
            "observed_value_if_f64": self.observed.map(f64::from_bits),
            "expected_len": self.expected_len, "observed_len": self.observed_len,
            "state_before": hex(&self.state_before),
            "expected_state_after": hex(&self.expected_state_after),
            "observed_state_after": hex(&self.observed_state_after),
        })
    }
}

impl fmt::Display for Divergence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "first divergence: case {:?}, stream {}, op {} ({})",
            self.case, self.stream, self.op_index, self.method
        )?;
        writeln!(f, "  args: {}", self.args)?;
        match (self.draw, self.expected, self.observed) {
            (Some(k), Some(e), Some(o)) => writeln!(
                f,
                "  draw {k}: expected 0x{e:016x} ({:e} as f64, {} as i64), observed 0x{o:016x} ({:e} as f64, {} as i64)",
                f64::from_bits(e),
                e as i64,
                f64::from_bits(o),
                o as i64
            )?,
            _ if self.digest_differs => writeln!(
                f,
                "  a draw between the stored ends differs: digest expected 0x{:016x}, observed 0x{:016x}",
                self.expected.unwrap_or(0),
                self.observed.unwrap_or(0)
            )?,
            _ if self.expected_len != self.observed_len => {
                writeln!(f, "  output count: expected {}, observed {}", self.expected_len, self.observed_len)?
            }
            _ => writeln!(f, "  outputs match; state after the op differs")?,
        }
        writeln!(f, "  state before:         {}", hex(&self.state_before))?;
        writeln!(f, "  expected state after: {}", hex(&self.expected_state_after))?;
        write!(f, "  observed state after: {}", hex(&self.observed_state_after))
    }
}

/// What a clean replay covered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Totals {
    pub cases: usize,
    pub ops: usize,
    pub outputs: usize,
}

pub type Hook<'h> = &'h mut dyn FnMut(&Ctx, &mut Gens) -> Option<Result<Vec<u64>>>;

fn f(v: &Value) -> Result<f64> {
    let s = v.as_str().ok_or_else(|| Error::new(format!("float bits expected, got {v}")))?;
    let h = s.strip_prefix("0x").ok_or_else(|| Error::new(format!("float bits expected, got {s}")))?;
    Ok(f64::from_bits(u64::from_str_radix(h, 16).map_err(|e| Error::new(format!("{s}: {e}")))?))
}

fn floats(v: &Value) -> Result<Vec<f64>> {
    match v.as_array() {
        Some(a) => a.iter().map(f).collect(),
        None => Ok(vec![f(v)?]),
    }
}

fn ints(v: &Value) -> Result<Vec<i64>> {
    let one = |x: &Value| x.as_i64().ok_or_else(|| Error::new(format!("integer expected, got {x}")));
    match v.as_array() {
        Some(a) => a.iter().map(one).collect(),
        None => Ok(vec![one(v)?]),
    }
}

fn uint(op: &Value, k: &str) -> Result<u64> {
    op.get(k).and_then(Value::as_u64).ok_or_else(|| Error::new(format!("{k} missing in {op}")))
}

fn size(op: &Value) -> Option<usize> {
    op.get("size").and_then(Value::as_u64).map(|s| s as usize)
}

fn bits(v: &[f64]) -> Vec<u64> {
    v.iter().map(|x| x.to_bits()).collect()
}

/// The generator an operation draws from (`into` for `new` and `clone`).
fn target(op: &Value) -> Result<usize> {
    match op.get("op").and_then(Value::as_str) {
        Some("new" | "clone" | "snapshot") => Ok(uint(op, "into")? as usize),
        _ => Ok(uint(op, "g")? as usize),
    }
}

/// Run one recorded operation with the real [`Generator`].
pub fn run_op(op: &Value, gens: &mut Gens) -> Result<Vec<u64>> {
    let name = op.get("op").and_then(Value::as_str).unwrap_or("");
    let n = size(op);
    Ok(match name {
        "new" => {
            let seed: Vec<u64> = op
                .get("seed")
                .and_then(Value::as_array)
                .ok_or_else(|| Error::new("new: no seed"))?
                .iter()
                .map(|s| s.as_u64().ok_or_else(|| Error::new(format!("seed word {s}"))))
                .collect::<Result<_>>()?;
            let g = Generator::new(&seed);
            let w = state_words(&g.state()).to_vec();
            let label = format!("default_rng({seed:?})");
            gens.put(uint(op, "into")? as usize, g, label);
            w
        }
        "spawn" => {
            let gi = uint(op, "g")? as usize;
            let k = uint(op, "children")?;
            let into = ints(op.get("into").ok_or_else(|| Error::new("spawn: no into"))?)?;
            let before = gens.get(gi)?.seed_seq().map(|s| s.n_children_spawned()).unwrap_or(0);
            let kids = gens.get(gi)?.spawn(k)?;
            let parent = gens.made[gi].clone();
            let mut w = vec![];
            for (c, (kid, &slot)) in kids.into_iter().zip(&into).enumerate() {
                w.extend(state_words(&kid.state()));
                gens.put(slot as usize, kid, format!("{parent}.spawn({k})[{c}] (child {})", before + c as u64));
            }
            w
        }
        "snapshot" => {
            let path = op.get("path").and_then(Value::as_str).ok_or_else(|| Error::new("snapshot: no path"))?;
            let Some(&st) = gens.source.get(path) else {
                bail!("snapshot: no state for {path:?} (zsim rng-check --snapshots DIR reads DIR/<scenario>.zsfx)")
            };
            gens.put(uint(op, "into")? as usize, Generator::from_state(st), format!("{path} (from the snapshot)"));
            state_words(&st).to_vec()
        }
        "clone" => {
            let gi = uint(op, "g")? as usize;
            let st = gens.get(gi)?.state();
            let label = format!("state of [{}] restored", gens.made[gi]);
            gens.put(uint(op, "into")? as usize, Generator::from_state(st), label);
            state_words(&st).to_vec()
        }
        _ => {
            let g = gens.get(uint(op, "g")? as usize)?;
            draw(name, op, n, g)?
        }
    })
}

fn draw(name: &str, op: &Value, n: Option<usize>, g: &mut Generator) -> Result<Vec<u64>> {
    let arg = |k: &str| op.get(k).ok_or_else(|| Error::new(format!("{name}: no {k}")));
    let is_arr = |k: &str| op.get(k).is_some_and(Value::is_array);
    Ok(match name {
        "raw" => (0..n.unwrap_or(1)).map(|_| g.next_u64()).collect(),
        "u32" => (0..n.unwrap_or(1)).map(|_| u64::from(g.next_u32())).collect(),
        "random" => match n {
            None => vec![g.random().to_bits()],
            Some(n) => {
                let mut v = vec![0.0; n];
                g.random_fill(&mut v);
                bits(&v)
            }
        },
        "uniform" | "normal" | "lognormal" => {
            let (ka, kb) = match name {
                "uniform" => ("low", "high"),
                "normal" => ("loc", "scale"),
                _ => ("mean", "sigma"),
            };
            if is_arr(ka) || is_arr(kb) {
                let (a, b) = (floats(arg(ka)?)?, floats(arg(kb)?)?);
                let mut v = vec![0.0; n.unwrap_or(a.len().max(b.len()))];
                match name {
                    "uniform" => g.uniform_each(&a, &b, &mut v)?,
                    "normal" => g.normal_each(&a, &b, &mut v)?,
                    _ => bail!("lognormal with array arguments is not recorded"),
                }
                bits(&v)
            } else {
                let (a, b) = (f(arg(ka)?)?, f(arg(kb)?)?);
                match n {
                    None => vec![match name {
                        "uniform" => g.uniform(a, b)?,
                        "normal" => g.normal(a, b)?,
                        _ => g.lognormal(a, b)?,
                    }
                    .to_bits()],
                    Some(n) => {
                        let mut v = vec![0.0; n];
                        match name {
                            "uniform" => g.uniform_fill(a, b, &mut v)?,
                            "normal" => g.normal_fill(a, b, &mut v)?,
                            _ => g.lognormal_fill(a, b, &mut v)?,
                        }
                        bits(&v)
                    }
                }
            }
        }
        "exponential" => {
            let s = f(arg("scale")?)?;
            match n {
                None => vec![g.exponential(s)?.to_bits()],
                Some(n) => {
                    let mut v = vec![0.0; n];
                    g.exponential_fill(s, &mut v)?;
                    bits(&v)
                }
            }
        }
        "integers" => {
            if is_arr("low") || is_arr("high") {
                let (lo, hi) = (ints(arg("low")?)?, ints(arg("high")?)?);
                let mut v = vec![0i64; n.unwrap_or(lo.len().max(hi.len()))];
                g.integers_each(&lo, &hi, &mut v)?;
                v.into_iter().map(|x| x as u64).collect()
            } else {
                let (lo, hi) = (ints(arg("low")?)?[0], ints(arg("high")?)?[0]);
                if op.get("endpoint").and_then(Value::as_bool) == Some(true) {
                    (0..n.unwrap_or(1)).map(|_| g.integers_closed(lo, hi).map(|x| x as u64)).collect::<Result<_>>()?
                } else {
                    match n {
                        None => vec![g.integers(lo, hi)? as u64],
                        Some(n) => {
                            let mut v = vec![0i64; n];
                            g.integers_fill(lo, hi, &mut v)?;
                            v.into_iter().map(|x| x as u64).collect()
                        }
                    }
                }
            }
        }
        "choice" => {
            let a = arg("a")?;
            let values: Option<Vec<i64>> = if a.is_array() { Some(ints(a)?) } else { None };
            let pop = match &values {
                Some(v) => v.len(),
                None => a.as_u64().ok_or_else(|| Error::new("choice: a"))? as usize,
            };
            let p = match op.get("p") {
                Some(Value::Null) | None => None,
                Some(p) => Some(floats(p)?),
            };
            let replace = op.get("replace").and_then(Value::as_bool).unwrap_or(true);
            let shuffle = op.get("shuffle").and_then(Value::as_bool).unwrap_or(true);
            let idx: Vec<i64> = match (replace, &p) {
                (true, None) => match n {
                    None => vec![g.choice(pop)? as i64],
                    Some(n) => {
                        let mut v = vec![0usize; n];
                        g.choice_fill(pop, &mut v)?;
                        v.into_iter().map(|x| x as i64).collect()
                    }
                },
                (true, Some(p)) => {
                    if p.len() != pop {
                        bail!("a and p must have same size");
                    }
                    match n {
                        None => vec![g.choice_p(p)? as i64],
                        Some(n) => {
                            let mut v = vec![0usize; n];
                            g.choice_p_fill(p, &mut v)?;
                            v.into_iter().map(|x| x as i64).collect()
                        }
                    }
                }
                (false, None) => g.choice_without_replacement(pop, n.unwrap_or(1), shuffle)?,
                (false, Some(p)) => {
                    if p.len() != pop {
                        bail!("a and p must have same size");
                    }
                    g.choice_p_without_replacement(p, n.unwrap_or(1))?
                }
            };
            match values {
                Some(v) => idx.iter().map(|&i| v[i as usize] as u64).collect(),
                None => idx.into_iter().map(|x| x as u64).collect(),
            }
        }
        "shuffle" => {
            let mut v: Vec<i64> = (0..uint(op, "len")? as i64).collect();
            g.shuffle(&mut v);
            v.into_iter().map(|x| x as u64).collect()
        }
        "permutation" => g.permutation(uint(op, "len")? as usize).into_iter().map(|x| x as u64).collect(),
        other => bail!("unknown operation {other:?}"),
    })
}

/// FNV-1a over 64-bit words: one xor and one multiply per word (tools/phase3/rng_continue.py).
pub fn fnv(words: &[u64]) -> u64 {
    words.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &w| (h ^ w).wrapping_mul(0x0100_0000_01b3))
}

/// A long draw as stored with `digest: {n, keep}`: first `keep`, last `keep`, then the FNV
/// digest of all `n`. Anything else (a count other than `n`) is left whole, so it shows up as
/// a count mismatch.
fn compress(op: &Value, got: Vec<u64>) -> Vec<u64> {
    let Some(d) = op.get("digest") else { return got };
    let n = d.get("n").and_then(Value::as_u64).unwrap_or(0) as usize;
    let keep = d.get("keep").and_then(Value::as_u64).unwrap_or(0) as usize;
    if got.len() != n || 2 * keep > n {
        return got;
    }
    let mut v = got[..keep].to_vec();
    v.extend_from_slice(&got[n - keep..]);
    v.push(fnv(&got));
    v
}

/// The draw index in the whole operation of stored output `k` of a digest op, or `None` for
/// the digest itself (some draw between the kept ends differs).
fn whole_index(op: &Value, k: usize) -> Option<usize> {
    let Some(d) = op.get("digest") else { return Some(k) };
    let n = d.get("n").and_then(Value::as_u64).unwrap_or(0) as usize;
    let keep = d.get("keep").and_then(Value::as_u64).unwrap_or(0) as usize;
    match k {
        k if k < keep => Some(k),
        k if k < 2 * keep => Some(n - 2 * keep + k),
        _ => None,
    }
}

/// Replay every case; `Ok(Err(d))` is the first divergence.
pub fn check(golden: &Golden) -> Result<std::result::Result<Totals, Box<Divergence>>> {
    check_with(golden, &mut |_, _| None)
}

/// As [`check`], letting `hook` perform any operation instead (returning its outputs).
pub fn check_with(golden: &Golden, hook: Hook) -> Result<std::result::Result<Totals, Box<Divergence>>> {
    check_from(golden, &mut |name| bail!("case {name:?} starts from a snapshot; none given"), hook)
}

/// As [`check_with`]; a case whose first operation names a `snapshot` scenario gets its
/// generator states from `sources(scenario)`.
pub fn check_from(
    golden: &Golden,
    sources: &mut dyn FnMut(&str) -> Result<BTreeMap<String, Pcg64>>,
    hook: Hook,
) -> Result<std::result::Result<Totals, Box<Divergence>>> {
    let mut t = Totals::default();
    let mut at_out = 0usize;
    let mut at_op = 0usize;
    for case in golden.cases()? {
        let name = case.get("name").and_then(Value::as_str).unwrap_or("?");
        let ops = case.get("ops").and_then(Value::as_array).ok_or_else(|| Error::new(format!("{name}: no ops")))?;
        let mut gens = Gens::default();
        if let Some(sc) = ops.first().and_then(|o| o.get("snapshot")).and_then(Value::as_str) {
            gens.source = sources(sc)?;
        }
        for (i, op) in ops.iter().enumerate() {
            let want_n = uint(op, "n")? as usize;
            let Some(want) = golden.out.get(at_out..at_out + want_n) else {
                bail!("{name} op {i}: out array too short")
            };
            let Some(want_state) = golden.states.get(at_op * 6..at_op * 6 + 6) else {
                bail!("{name} op {i}: state array too short")
            };
            let want_state = state_from_words(want_state);
            let ti = target(op)?;
            let before = gens.g.get(ti).and_then(Option::as_ref).map(Generator::state).unwrap_or(Pcg64 {
                state: 0,
                inc: 0,
                has_uint32: false,
                uinteger: 0,
            });
            let ctx = Ctx { case: name, index: i, op };
            let got = match hook(&ctx, &mut gens) {
                Some(r) => r,
                None => run_op(op, &mut gens),
            }
            .map_err(|e| Error::new(format!("{name} op {i} ({op}): {e}")))?;
            let got = compress(op, got);
            let after = gens.get(ti)?.state();
            let first = want.iter().zip(&got).position(|(a, b)| a != b);
            if first.is_some() || got.len() != want.len() || after != want_state {
                let draw = first.or(if got.len() != want.len() { Some(want.len().min(got.len())) } else { None });
                return Ok(Err(Box::new(Divergence {
                    case: name.to_string(),
                    stream: gens.made.get(ti).cloned().unwrap_or_default(),
                    op_index: i,
                    method: op.get("op").and_then(Value::as_str).unwrap_or("?").to_string(),
                    args: op.clone(),
                    draw: draw.and_then(|k| whole_index(op, k)),
                    digest_differs: draw.is_some_and(|k| whole_index(op, k).is_none()),
                    expected: draw.and_then(|k| want.get(k).copied()),
                    observed: draw.and_then(|k| got.get(k).copied()),
                    expected_len: want.len(),
                    observed_len: got.len(),
                    state_before: before,
                    expected_state_after: want_state,
                    observed_state_after: after,
                })));
            }
            at_out += want_n;
            at_op += 1;
            t.ops += 1;
            t.outputs += want_n;
        }
        t.cases += 1;
    }
    if at_out != golden.out.len() || at_op * 6 != golden.states.len() {
        bail!(
            "script covers {at_out} outputs and {at_op} ops; the arrays hold {} and {}",
            golden.out.len(),
            golden.states.len() / 6
        );
    }
    Ok(Ok(t))
}

#[cfg(test)]
mod tests {
    //! Negative controls: each swaps one detail of NumPy's algorithm for a plausible wrong
    //! one and checks the replay stops at exactly the right operation and draw.
    use super::*;
    use crate::rng::{cdf, search_right};
    use std::path::PathBuf;

    fn golden() -> Golden {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/phase3/rng/golden.zsfx");
        Golden::open(p).expect("golden file (python tools/phase3/rng_golden.py write)")
    }

    fn op_name<'a>(c: &Ctx<'a>) -> &'a str {
        c.op.get("op").and_then(Value::as_str).unwrap_or("")
    }

    /// The first operation in the file satisfying `pred`: (case, index).
    fn first_op(g: &Golden, pred: impl Fn(&Value) -> bool) -> (String, usize) {
        for case in g.cases().unwrap() {
            for (i, op) in case["ops"].as_array().unwrap().iter().enumerate() {
                if pred(op) {
                    return (case["name"].as_str().unwrap().to_string(), i);
                }
            }
        }
        panic!("no such op in the golden file");
    }

    fn diverge(g: &Golden, hook: Hook) -> Divergence {
        *check_with(g, hook).unwrap().expect_err("the control must be caught")
    }

    #[test]
    fn rust_matches_numpy_on_every_recorded_draw() {
        let g = golden();
        match check(&g).unwrap() {
            Ok(t) => {
                assert!(t.cases >= 60 && t.outputs > 100_000, "{t:?}");
            }
            Err(d) => panic!("{d}"),
        }
    }

    #[test]
    fn a_flipped_state_bit_is_caught_at_that_op() {
        let g = golden();
        let (case, idx) = first_op(&g, |op| op["op"] == "normal");
        let d = diverge(&g, &mut |c, gens| {
            if c.case == case && c.index == idx {
                let gi = c.op["g"].as_u64().unwrap() as usize;
                gens.get(gi).unwrap().bits.state ^= 1 << 77;
            }
            None
        });
        assert_eq!((d.case.as_str(), d.op_index, d.draw), (case.as_str(), idx, Some(0)));
    }

    #[test]
    fn dropping_the_buffered_half_on_restore_is_caught() {
        let g = golden();
        // the restore case clones a generator with has_uint32 set, then draws 32 bits
        let (case, idx) = first_op(&g, |op| op["op"] == "clone" && op["note"] == "odd-u32");
        let d = diverge(&g, &mut |c, gens| {
            if c.case == case && c.index == idx {
                let src = gens.get(c.op["g"].as_u64().unwrap() as usize).unwrap().state();
                let lost = Pcg64 { has_uint32: false, uinteger: 0, ..src };
                gens.put(c.op["into"].as_u64().unwrap() as usize, Generator::from_state(lost), "lossy restore".into());
                return Some(Ok(state_words(&src).to_vec())); // claim the right state in the outputs
            }
            None
        });
        // caught at the restore itself: the restored generator's state lacks the buffered half
        assert_eq!((d.case.as_str(), d.op_index, d.draw), (case.as_str(), idx, None), "{d}");
        assert!(d.expected_state_after.has_uint32 && !d.observed_state_after.has_uint32);
    }

    #[test]
    fn lemire_on_64_bit_draws_for_a_small_range_is_caught() {
        let g = golden();
        let (case, idx) = first_op(&g, |op| op["op"] == "integers" && op["note"] == "small");
        let d = diverge(&g, &mut |c, gens| {
            if c.case == case && c.index == idx {
                let r = gens.get(c.op["g"].as_u64().unwrap() as usize).unwrap();
                let (lo, hi) = (c.op["low"].as_i64().unwrap(), c.op["high"].as_i64().unwrap());
                let n = c.op["size"].as_u64().unwrap_or(1);
                let rng = (hi - lo - 1) as u64;
                return Some(Ok((0..n).map(|_| (lo as u64).wrapping_add(r.lemire_u64(rng))).collect()));
            }
            None
        });
        assert_eq!((d.case.as_str(), d.op_index, d.draw), (case.as_str(), idx, Some(0)), "{d}");
    }

    #[test]
    fn lemire_in_place_of_masked_rejection_in_shuffle_is_caught() {
        let g = golden();
        let (case, idx) = first_op(&g, |op| op["op"] == "shuffle");
        let d = diverge(&g, &mut |c, gens| {
            if c.case == case && c.index == idx {
                let r = gens.get(c.op["g"].as_u64().unwrap() as usize).unwrap();
                let mut v: Vec<i64> = (0..c.op["len"].as_i64().unwrap()).collect();
                for i in (1..v.len()).rev() {
                    let j = r.bounded_u64(0, i as u64) as usize;
                    v.swap(i, j);
                }
                return Some(Ok(v.into_iter().map(|x| x as u64).collect()));
            }
            None
        });
        assert_eq!((d.case.as_str(), d.op_index), (case.as_str(), idx), "{d}");
        assert!(d.draw.is_some(), "{d}");
    }

    #[test]
    fn a_compensated_cumsum_in_choice_is_caught() {
        // The golden file has a case whose p was built so the drawn double lands between the
        // left-to-right running sum and a Kahan-compensated one: summation order matters.
        let g = golden();
        let (case, idx) = first_op(&g, |op| op["op"] == "choice" && op["note"] == "cumsum-order");
        let d = diverge(&g, &mut |c, gens| {
            if op_name(c) == "choice" && c.op["note"] == "cumsum-order" {
                let r = gens.get(c.op["g"].as_u64().unwrap() as usize).unwrap();
                let p = floats(&c.op["p"]).unwrap();
                let (mut s, mut comp) = (0.0f64, 0.0f64);
                let mut kahan: Vec<f64> = p
                    .iter()
                    .map(|&x| {
                        let y = x - comp;
                        let t = s + y;
                        comp = (t - s) - y;
                        s = t;
                        s
                    })
                    .collect();
                let last = *kahan.last().unwrap();
                kahan.iter_mut().for_each(|v| *v /= last);
                assert_ne!(kahan, cdf(&p), "the case must make the two sums differ");
                let u = r.random();
                return Some(Ok(vec![search_right(&kahan, u) as u64]));
            }
            None
        });
        assert_eq!((d.case.as_str(), d.op_index, d.draw), (case.as_str(), idx, Some(0)), "{d}");
    }

    #[test]
    fn one_ulp_in_one_output_is_caught_with_its_index() {
        let g = golden();
        let (case, idx) = first_op(&g, |op| op["op"] == "lognormal" && op["size"].as_u64().unwrap_or(0) > 10);
        let d = diverge(&g, &mut |c, gens| {
            if c.case == case && c.index == idx {
                let mut out = run_op(c.op, gens).unwrap();
                out[7] += 1;
                return Some(Ok(out));
            }
            None
        });
        assert_eq!((d.case.as_str(), d.op_index, d.draw), (case.as_str(), idx, Some(7)), "{d}");
        assert_eq!(d.observed.unwrap() - d.expected.unwrap(), 1);
    }

    #[test]
    fn a_state_only_difference_is_reported_as_such() {
        // same outputs, but the generator ends somewhere else (e.g. an extra hidden draw)
        let g = golden();
        let (case, idx) = first_op(&g, |op| op["op"] == "random" && op["size"].is_null());
        let d = diverge(&g, &mut |c, gens| {
            if c.case == case && c.index == idx {
                let out = run_op(c.op, gens).unwrap();
                gens.get(c.op["g"].as_u64().unwrap() as usize).unwrap().next_u32();
                return Some(Ok(out));
            }
            None
        });
        assert_eq!((d.case.as_str(), d.op_index, d.draw), (case.as_str(), idx, None), "{d}");
        assert!(d.observed_state_after.has_uint32 && !d.expected_state_after.has_uint32);
    }
}
