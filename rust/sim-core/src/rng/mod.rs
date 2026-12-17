//! Random numbers exactly as NumPy 2.5.3 makes them (Phase 3, Milestone B2).
//!
//! The Python engine draws every random number from `numpy.random.default_rng([seed, k])`:
//! a [`SeedSequence`] expands the seed material, [`Pcg64`] (NumPy's PCG64, XSL-RR 128/64, not
//! DXSM) makes the bits, and `numpy.random.Generator` turns them into doubles, bounded
//! integers, normals and choices. This module is a line-by-line port of those three pieces,
//! read from NumPy 2.5.3's own source (`bit_generator.pyx`, `src/pcg64/pcg64.h`,
//! `src/distributions/distributions.c`, `_bounded_integers.pyx.in`, `_generator.pyx`):
//! same algorithms, same draw order, same buffered 32-bit half, same rejection loops.
//! `tests/phase3/rng/golden.zsfx` holds NumPy's answers and [`golden`] checks this port
//! against them draw by draw.
//!
//! Each method's doc names the NumPy function it mirrors. Methods that NumPy can refuse
//! (a negative scale, probabilities that do not sum to 1, an empty range) return `Err`
//! *before* drawing anything, as NumPy validates before it draws.
//!
//! Floating point: `exp` and `log1p` are Rust's `f64::exp` / `f64::ln_1p`, which on Linux call
//! the same glibc `exp` / `log1p` NumPy's C code calls, so results agree bit for bit there.
//! Another platform's libm may round a last bit differently in `lognormal` (it returns
//! `exp(..)` directly) or, very rarely, flip a ziggurat wedge test; see docs/engine-phase3-b2.md.
//! Everything else is integer arithmetic or a single IEEE operation (`a + b * c` is never
//! fused here, and NumPy's x86-64 baseline build has no FMA either).

pub mod golden;
#[rustfmt::skip]
#[allow(clippy::excessive_precision, clippy::unreadable_literal)]
mod ziggurat;

use crate::bail;
use crate::error::Result;
use ziggurat::*;

// ---------------------------------------------------------------------------------------------
// SeedSequence (numpy/random/bit_generator.pyx)
// ---------------------------------------------------------------------------------------------

const POOL_SIZE: usize = 4;
const INIT_A: u32 = 0x43b0_d7e5;
const MULT_A: u32 = 0x931e_8875;
const INIT_B: u32 = 0x8b51_f9dd;
const MULT_B: u32 = 0x58f3_8ded;
const MIX_MULT_L: u32 = 0xca01_f9dd;
const MIX_MULT_R: u32 = 0x4973_f715;
const XSHIFT: u32 = 16;

/// `numpy.random.SeedSequence` with the default pool of four 32-bit words.
///
/// `entropy` is the seed material as given to `default_rng` (`[seed, 44]`, or one integer),
/// `spawn_key` the path from the root when this sequence was spawned. `n_children_spawned`
/// is state: a second `spawn(1)` gives a different child than the first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeedSequence {
    entropy: Vec<u64>,
    spawn_key: Vec<u64>,
    pool: [u32; POOL_SIZE],
    n_children_spawned: u64,
}

/// `_int_to_uint32_array`: lowest 32 bits first; zero is one word.
fn int_to_u32s(n: u64, out: &mut Vec<u32>) {
    if n == 0 {
        out.push(0);
    }
    let mut n = n;
    while n > 0 {
        out.push(n as u32);
        n >>= 32;
    }
}

#[inline]
fn hashmix(value: u32, hash_const: &mut u32) -> u32 {
    let mut v = value ^ *hash_const;
    *hash_const = hash_const.wrapping_mul(MULT_A);
    v = v.wrapping_mul(*hash_const);
    v ^ (v >> XSHIFT)
}

#[inline]
fn mix(x: u32, y: u32) -> u32 {
    let r = MIX_MULT_L.wrapping_mul(x).wrapping_sub(MIX_MULT_R.wrapping_mul(y));
    r ^ (r >> XSHIFT)
}

impl SeedSequence {
    /// `SeedSequence(entropy)`: each integer is split into little-endian 32-bit words and the
    /// words concatenated (`_coerce_to_uint32_array`), so `[7]` and `7` are the same seed.
    pub fn new(entropy: &[u64]) -> Self {
        Self::with_spawn_key(entropy, &[], 0)
    }

    /// `SeedSequence(entropy, spawn_key=..., n_children_spawned=...)`.
    pub fn with_spawn_key(entropy: &[u64], spawn_key: &[u64], n_children_spawned: u64) -> Self {
        let mut run = Vec::with_capacity(entropy.len() + POOL_SIZE);
        for &e in entropy {
            int_to_u32s(e, &mut run);
        }
        let mut spawn = Vec::with_capacity(spawn_key.len());
        for &k in spawn_key {
            int_to_u32s(k, &mut spawn);
        }
        // get_assembled_entropy: a spawned child pads its run entropy to the pool size first
        if !spawn.is_empty() && run.len() < POOL_SIZE {
            run.resize(POOL_SIZE, 0);
        }
        run.extend_from_slice(&spawn);
        SeedSequence {
            entropy: entropy.to_vec(),
            spawn_key: spawn_key.to_vec(),
            pool: Self::mix_entropy(&run),
            n_children_spawned,
        }
    }

    /// `SeedSequence.mix_entropy`.
    fn mix_entropy(entropy: &[u32]) -> [u32; POOL_SIZE] {
        let mut hash_const = INIT_A;
        let mut m = [0u32; POOL_SIZE];
        for (i, slot) in m.iter_mut().enumerate() {
            *slot = hashmix(entropy.get(i).copied().unwrap_or(0), &mut hash_const);
        }
        for i_src in 0..POOL_SIZE {
            for i_dst in 0..POOL_SIZE {
                if i_src != i_dst {
                    m[i_dst] = mix(m[i_dst], hashmix(m[i_src], &mut hash_const));
                }
            }
        }
        for &e in entropy.iter().skip(POOL_SIZE) {
            for slot in m.iter_mut() {
                *slot = mix(*slot, hashmix(e, &mut hash_const));
            }
        }
        m
    }

    /// `SeedSequence.generate_state(n_words, np.uint32)`.
    pub fn generate_state_u32(&self, n_words: usize) -> Vec<u32> {
        let mut hash_const = INIT_B;
        (0..n_words)
            .map(|i| {
                let mut v = self.pool[i % POOL_SIZE] ^ hash_const;
                hash_const = hash_const.wrapping_mul(MULT_B);
                v = v.wrapping_mul(hash_const);
                v ^ (v >> XSHIFT)
            })
            .collect()
    }

    /// `SeedSequence.generate_state(n_words, np.uint64)`: twice the 32-bit words, paired
    /// little-endian.
    pub fn generate_state_u64(&self, n_words: usize) -> Vec<u64> {
        let w = self.generate_state_u32(2 * n_words);
        w.chunks_exact(2).map(|p| u64::from(p[0]) | (u64::from(p[1]) << 32)).collect()
    }

    /// `SeedSequence.spawn(n)`: children keyed `spawn_key + (i,)` for the next `n` values of
    /// `i`; the counter advances, so spawning again gives new children.
    pub fn spawn(&mut self, n: u64) -> Vec<SeedSequence> {
        let start = self.n_children_spawned;
        self.n_children_spawned += n;
        (start..start + n)
            .map(|i| {
                let mut key = self.spawn_key.clone();
                key.push(i);
                SeedSequence::with_spawn_key(&self.entropy, &key, 0)
            })
            .collect()
    }

    pub fn entropy(&self) -> &[u64] {
        &self.entropy
    }

    pub fn spawn_key(&self) -> &[u64] {
        &self.spawn_key
    }

    pub fn n_children_spawned(&self) -> u64 {
        self.n_children_spawned
    }

    pub fn pool(&self) -> [u32; POOL_SIZE] {
        self.pool
    }
}

// ---------------------------------------------------------------------------------------------
// PCG64 (numpy/random/src/pcg64/pcg64.h, _pcg64.pyx)
// ---------------------------------------------------------------------------------------------

const PCG_MULT: u128 = (2_549_297_995_355_413_924u128 << 64) | 4_865_540_595_714_422_341u128;

/// NumPy's `PCG64` bit generator and its whole state, as `bit_generator.state` shows it:
/// the 128-bit LCG state and increment, plus the buffered upper half of the last 64-bit
/// output that a 32-bit draw left behind (`has_uint32`, `uinteger`). All four must survive
/// a save for the stream to continue exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Pcg64 {
    pub state: u128,
    pub inc: u128,
    pub has_uint32: bool,
    pub uinteger: u32,
}

impl Pcg64 {
    /// `PCG64(seed_seq)`: `generate_state(4, uint64)`, the first two words (high first) are the
    /// initial state, the last two the stream; then `pcg_setseq_128_srandom_r`.
    pub fn from_seed_seq(seq: &SeedSequence) -> Self {
        let v = seq.generate_state_u64(4);
        let initstate = (u128::from(v[0]) << 64) | u128::from(v[1]);
        let initseq = (u128::from(v[2]) << 64) | u128::from(v[3]);
        let mut g = Pcg64 { state: 0, inc: (initseq << 1) | 1, has_uint32: false, uinteger: 0 };
        g.step();
        g.state = g.state.wrapping_add(initstate);
        g.step();
        g
    }

    #[inline(always)]
    fn step(&mut self) {
        self.state = self.state.wrapping_mul(PCG_MULT).wrapping_add(self.inc);
    }

    /// `pcg64_next64`: step, then XSL-RR output of the new state.
    #[inline(always)]
    pub fn next_u64(&mut self) -> u64 {
        self.step();
        let hi = (self.state >> 64) as u64;
        let lo = self.state as u64;
        (hi ^ lo).rotate_right((self.state >> 122) as u32)
    }

    /// `pcg64_next32`: the low half of a fresh 64-bit output, keeping the high half for the
    /// next call.
    #[inline(always)]
    pub fn next_u32(&mut self) -> u32 {
        if self.has_uint32 {
            self.has_uint32 = false;
            return self.uinteger;
        }
        let next = self.next_u64();
        self.has_uint32 = true;
        self.uinteger = (next >> 32) as u32;
        next as u32
    }

    /// `pcg64_double` / `uint64_to_double`: the top 53 bits over 2^53.
    #[inline(always)]
    pub fn next_double(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / 9_007_199_254_740_992.0)
    }
}

impl From<crate::state::codec::Pcg64> for Pcg64 {
    fn from(p: crate::state::codec::Pcg64) -> Self {
        Pcg64 { state: p.state, inc: p.inc, has_uint32: p.has_uint32, uinteger: p.uinteger }
    }
}

impl From<Pcg64> for crate::state::codec::Pcg64 {
    fn from(p: Pcg64) -> Self {
        crate::state::codec::Pcg64 { state: p.state, inc: p.inc, has_uint32: p.has_uint32, uinteger: p.uinteger }
    }
}

// ---------------------------------------------------------------------------------------------
// Generator (numpy/random/_generator.pyx + src/distributions/distributions.c)
// ---------------------------------------------------------------------------------------------

/// `_gen_mask`: the smallest all-ones mask covering `max`.
#[inline]
fn gen_mask(max: u64) -> u64 {
    let mut m = max;
    m |= m >> 1;
    m |= m >> 2;
    m |= m >> 4;
    m |= m >> 8;
    m |= m >> 16;
    m |= m >> 32;
    m
}

/// `check_constraint(.., CONS_NON_NEGATIVE)`: NumPy refuses a set sign bit (so `-0.0` too)
/// and lets NaN through.
#[inline]
fn non_negative(v: f64, name: &str) -> Result<()> {
    if !v.is_nan() && v.is_sign_negative() {
        bail!("{name} < 0");
    }
    Ok(())
}

/// The length NumPy broadcasts two 1-d argument arrays to (each of length n or 1).
fn broadcast_len(a: usize, b: usize, out: usize) -> Result<usize> {
    let n = a.max(b);
    if (a != n && a != 1) || (b != n && b != 1) || a == 0 || b == 0 {
        bail!("arguments of lengths {a} and {b} do not broadcast");
    }
    if out != n {
        bail!("output has length {out}, arguments broadcast to {n}");
    }
    Ok(n)
}

#[inline]
fn at<T: Copy>(v: &[T], i: usize) -> T {
    if v.len() == 1 {
        v[0]
    } else {
        v[i]
    }
}

/// `numpy.random.Generator` over [`Pcg64`].
///
/// Each owner in the engine holds its own `Generator`, even when two owners start from the
/// same seed material (`[seed, 44]` for zombies and utility timers, `[seed, 55]` for
/// specials and utilities): they are separate values that advance separately.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Generator {
    pub bits: Pcg64,
    /// The seed sequence, kept for `spawn`. `None` after [`Generator::from_state`]: NumPy's
    /// `bit_generator.state` holds no seed sequence either, so a restored generator draws the
    /// same numbers but cannot spawn the same children.
    seed_seq: Option<SeedSequence>,
}

impl Generator {
    /// `np.random.default_rng(entropy)` for a list of non-negative integers (or one, as a
    /// one-element slice).
    pub fn new(entropy: &[u64]) -> Self {
        Self::from_seed_seq(SeedSequence::new(entropy))
    }

    /// `Generator(PCG64(seed_seq))`.
    pub fn from_seed_seq(seq: SeedSequence) -> Self {
        Generator { bits: Pcg64::from_seed_seq(&seq), seed_seq: Some(seq) }
    }

    /// A generator continuing from a saved state (`g.bit_generator.state = saved`).
    pub fn from_state(bits: Pcg64) -> Self {
        Generator { bits, seed_seq: None }
    }

    pub fn state(&self) -> Pcg64 {
        self.bits
    }

    pub fn seed_seq(&self) -> Option<&SeedSequence> {
        self.seed_seq.as_ref()
    }

    /// `Generator.spawn(n)`: children from the seed sequence's next `n` spawn keys. The
    /// parent's draws are untouched.
    pub fn spawn(&mut self, n: u64) -> Result<Vec<Generator>> {
        let Some(seq) = self.seed_seq.as_mut() else {
            bail!("this generator was restored from a state and has no seed sequence to spawn from")
        };
        Ok(seq.spawn(n).into_iter().map(Generator::from_seed_seq).collect())
    }

    // ---- raw ----------------------------------------------------------------------------

    /// `bit_generator.random_raw()`.
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.bits.next_u64()
    }

    /// `next_uint32` (what `integers(0, 2**32 - 1, endpoint=True, dtype=np.uint32)` returns).
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        self.bits.next_u32()
    }

    // ---- uniform doubles ----------------------------------------------------------------

    /// `Generator.random()` (`random_standard_uniform`).
    #[inline]
    pub fn random(&mut self) -> f64 {
        self.bits.next_double()
    }

    /// `Generator.random(size)` (`random_standard_uniform_fill`).
    pub fn random_fill(&mut self, out: &mut [f64]) {
        for o in out {
            *o = self.bits.next_double();
        }
    }

    #[inline]
    fn uniform_range(low: f64, high: f64) -> Result<f64> {
        let range = high - low;
        if !range.is_finite() {
            bail!("high - low range exceeds valid bounds");
        }
        non_negative(range, "high - low")?;
        Ok(range)
    }

    /// `Generator.uniform(low, high)`: `low + (high - low) * next_double` (`random_uniform`).
    #[inline]
    pub fn uniform(&mut self, low: f64, high: f64) -> Result<f64> {
        let range = Self::uniform_range(low, high)?;
        Ok(low + range * self.bits.next_double())
    }

    /// `Generator.uniform(low, high, size)` with scalar bounds.
    pub fn uniform_fill(&mut self, low: f64, high: f64, out: &mut [f64]) -> Result<()> {
        let range = Self::uniform_range(low, high)?;
        for o in out {
            *o = low + range * self.bits.next_double();
        }
        Ok(())
    }

    /// `Generator.uniform(lows, highs)` with array bounds (each of length `out.len()` or 1):
    /// NumPy forms `high - low` for every element and checks them all before drawing.
    pub fn uniform_each(&mut self, lows: &[f64], highs: &[f64], out: &mut [f64]) -> Result<()> {
        let n = broadcast_len(lows.len(), highs.len(), out.len())?;
        for i in 0..n {
            let r = at(highs, i) - at(lows, i);
            if !r.is_finite() {
                bail!("Range exceeds valid bounds");
            }
        }
        for i in 0..n {
            non_negative(at(highs, i) - at(lows, i), "high - low")?;
        }
        for (i, o) in out.iter_mut().enumerate() {
            *o = at(lows, i) + (at(highs, i) - at(lows, i)) * self.bits.next_double();
        }
        Ok(())
    }

    // ---- normal family --------------------------------------------------------------------

    /// `random_standard_normal`: the 256-strip ziggurat, with the tail (strip 0) and wedge
    /// rejections drawing extra doubles.
    #[inline]
    pub fn standard_normal(&mut self) -> f64 {
        loop {
            let mut r = self.bits.next_u64();
            let idx = (r & 0xff) as usize;
            r >>= 8;
            let sign = r & 0x1;
            let rabs = (r >> 1) & 0x000f_ffff_ffff_ffff;
            let mut x = rabs as f64 * WI_DOUBLE[idx];
            if sign & 0x1 != 0 {
                x = -x;
            }
            if rabs < KI_DOUBLE[idx] {
                return x; // 99.3% of the time
            }
            if idx == 0 {
                loop {
                    let xx = -ZIGGURAT_NOR_INV_R * (-self.bits.next_double()).ln_1p();
                    let yy = -(-self.bits.next_double()).ln_1p();
                    if yy + yy > xx * xx {
                        return if (rabs >> 8) & 0x1 != 0 { -(ZIGGURAT_NOR_R + xx) } else { ZIGGURAT_NOR_R + xx };
                    }
                }
            } else if (FI_DOUBLE[idx - 1] - FI_DOUBLE[idx]) * self.bits.next_double() + FI_DOUBLE[idx]
                < (-0.5 * x * x).exp()
            {
                return x;
            }
        }
    }

    /// `Generator.normal(loc, scale)`: `loc + scale * standard_normal` (`random_normal`).
    #[inline]
    pub fn normal(&mut self, loc: f64, scale: f64) -> Result<f64> {
        non_negative(scale, "scale")?;
        Ok(loc + scale * self.standard_normal())
    }

    /// `Generator.normal(loc, scale, size)` with scalar parameters.
    pub fn normal_fill(&mut self, loc: f64, scale: f64, out: &mut [f64]) -> Result<()> {
        non_negative(scale, "scale")?;
        for o in out {
            *o = loc + scale * self.standard_normal();
        }
        Ok(())
    }

    /// `Generator.normal(locs, scales)` with array parameters (each of length `out.len()` or 1).
    pub fn normal_each(&mut self, locs: &[f64], scales: &[f64], out: &mut [f64]) -> Result<()> {
        broadcast_len(locs.len(), scales.len(), out.len())?;
        for &s in scales {
            non_negative(s, "scale")?;
        }
        for (i, o) in out.iter_mut().enumerate() {
            *o = at(locs, i) + at(scales, i) * self.standard_normal();
        }
        Ok(())
    }

    /// `Generator.lognormal(mean, sigma)`: `exp(mean + sigma * standard_normal)`.
    #[inline]
    pub fn lognormal(&mut self, mean: f64, sigma: f64) -> Result<f64> {
        non_negative(sigma, "sigma")?;
        Ok((mean + sigma * self.standard_normal()).exp())
    }

    /// `Generator.lognormal(mean, sigma, size)` with scalar parameters.
    pub fn lognormal_fill(&mut self, mean: f64, sigma: f64, out: &mut [f64]) -> Result<()> {
        non_negative(sigma, "sigma")?;
        for o in out {
            *o = (mean + sigma * self.standard_normal()).exp();
        }
        Ok(())
    }

    /// `random_standard_exponential`: the 256-strip exponential ziggurat.
    #[inline]
    pub fn standard_exponential(&mut self) -> f64 {
        loop {
            let mut ri = self.bits.next_u64();
            ri >>= 3;
            let idx = (ri & 0xff) as usize;
            ri >>= 8;
            let x = ri as f64 * WE_DOUBLE[idx];
            if ri < KE_DOUBLE[idx] {
                return x; // 98.9% of the time
            }
            // standard_exponential_unlikely
            if idx == 0 {
                return ZIGGURAT_EXP_R - (-self.bits.next_double()).ln_1p();
            } else if (FE_DOUBLE[idx - 1] - FE_DOUBLE[idx]) * self.bits.next_double() + FE_DOUBLE[idx] < (-x).exp() {
                return x;
            }
            // else: NumPy calls random_standard_exponential again, i.e. loops
        }
    }

    /// `Generator.exponential(scale)`: `scale * standard_exponential` (`random_exponential`).
    #[inline]
    pub fn exponential(&mut self, scale: f64) -> Result<f64> {
        non_negative(scale, "scale")?;
        Ok(scale * self.standard_exponential())
    }

    /// `Generator.exponential(scale, size)`.
    pub fn exponential_fill(&mut self, scale: f64, out: &mut [f64]) -> Result<()> {
        non_negative(scale, "scale")?;
        for o in out {
            *o = scale * self.standard_exponential();
        }
        Ok(())
    }

    // ---- bounded integers ---------------------------------------------------------------

    /// `buffered_bounded_lemire_uint32`: Lemire's method on 32-bit draws (which use the
    /// buffered half).
    #[inline]
    fn lemire_u32(&mut self, rng: u32) -> u32 {
        let rng_excl = rng.wrapping_add(1);
        let mut m = u64::from(self.bits.next_u32()) * u64::from(rng_excl);
        let mut leftover = m as u32;
        if leftover < rng_excl {
            let threshold = (u32::MAX - rng) % rng_excl;
            while leftover < threshold {
                m = u64::from(self.bits.next_u32()) * u64::from(rng_excl);
                leftover = m as u32;
            }
        }
        (m >> 32) as u32
    }

    /// `bounded_lemire_uint64`.
    #[inline]
    fn lemire_u64(&mut self, rng: u64) -> u64 {
        let rng_excl = rng.wrapping_add(1);
        let mut m = u128::from(self.bits.next_u64()) * u128::from(rng_excl);
        let mut leftover = m as u64;
        if leftover < rng_excl {
            let threshold = (u64::MAX - rng) % rng_excl;
            while leftover < threshold {
                m = u128::from(self.bits.next_u64()) * u128::from(rng_excl);
                leftover = m as u64;
            }
        }
        (m >> 64) as u64
    }

    /// `random_bounded_uint64(off, rng, use_masked=False)`: a value in `[off, off + rng]`.
    /// A range that fits 32 bits draws 32 bits at a time.
    #[inline]
    pub fn bounded_u64(&mut self, off: u64, rng: u64) -> u64 {
        if rng == 0 {
            off
        } else if rng <= 0xFFFF_FFFF {
            if rng == 0xFFFF_FFFF {
                return off.wrapping_add(u64::from(self.bits.next_u32()));
            }
            off.wrapping_add(u64::from(self.lemire_u32(rng as u32)))
        } else if rng == u64::MAX {
            off.wrapping_add(self.bits.next_u64())
        } else {
            off.wrapping_add(self.lemire_u64(rng))
        }
    }

    /// `random_interval(max)`: masked rejection in `[0, max]` (what `shuffle` uses).
    #[inline]
    pub fn interval(&mut self, max: u64) -> u64 {
        if max == 0 {
            return 0;
        }
        let mask = gen_mask(max);
        if max <= 0xFFFF_FFFF {
            loop {
                let v = u64::from(self.bits.next_u32()) & mask;
                if v <= max {
                    return v;
                }
            }
        } else {
            loop {
                let v = self.bits.next_u64() & mask;
                if v <= max {
                    return v;
                }
            }
        }
    }

    /// `(off, rng)` for int64 `[low, high)`, as `_rand_int64` computes them.
    #[inline]
    fn int_range(low: i64, high: i64) -> Result<(u64, u64)> {
        let top = i128::from(high) - 1;
        if i128::from(low) > top {
            bail!("low >= high");
        }
        Ok((low as u64, (top - i128::from(low)) as u64))
    }

    /// `Generator.integers(low, high)` (int64, `endpoint=False`).
    #[inline]
    pub fn integers(&mut self, low: i64, high: i64) -> Result<i64> {
        let (off, rng) = Self::int_range(low, high)?;
        Ok(self.bounded_u64(off, rng) as i64)
    }

    /// `Generator.integers(low, high, endpoint=True)`: `[low, high]`, so the whole int64 range
    /// is reachable (that range draws plain 64-bit words).
    #[inline]
    pub fn integers_closed(&mut self, low: i64, high: i64) -> Result<i64> {
        if low > high {
            bail!("low > high");
        }
        Ok(self.bounded_u64(low as u64, (i128::from(high) - i128::from(low)) as u64) as i64)
    }

    /// `Generator.integers(low, high, size)` (`random_bounded_uint64_fill`).
    pub fn integers_fill(&mut self, low: i64, high: i64, out: &mut [i64]) -> Result<()> {
        let (off, rng) = Self::int_range(low, high)?;
        for o in out {
            *o = self.bounded_u64(off, rng) as i64;
        }
        Ok(())
    }

    /// `Generator.integers(lows, highs)` with array bounds (`_rand_int64_broadcast`): every
    /// pair is checked before any draw.
    pub fn integers_each(&mut self, lows: &[i64], highs: &[i64], out: &mut [i64]) -> Result<()> {
        let n = broadcast_len(lows.len(), highs.len(), out.len())?;
        for i in 0..n {
            Self::int_range(at(lows, i), at(highs, i))?;
        }
        for (i, o) in out.iter_mut().enumerate() {
            let (off, rng) = Self::int_range(at(lows, i), at(highs, i))?;
            *o = self.bounded_u64(off, rng) as i64;
        }
        Ok(())
    }

    // ---- choice ---------------------------------------------------------------------------

    /// `Generator.choice(n)` / `choice(a)` without `p`: an index in `[0, n)`
    /// (`integers(0, n)`). Index `a` with it for a sequence.
    #[inline]
    pub fn choice(&mut self, n: usize) -> Result<usize> {
        if n == 0 {
            bail!("a must be a positive integer unless no samples are taken");
        }
        Ok(self.integers(0, n as i64)? as usize)
    }

    /// `Generator.choice(n, size)` with replacement, no `p`.
    pub fn choice_fill(&mut self, n: usize, out: &mut [usize]) -> Result<()> {
        if n == 0 && !out.is_empty() {
            bail!("a must be a positive integer unless no samples are taken");
        }
        if out.is_empty() {
            return Ok(());
        }
        let rng = n as u64 - 1;
        for o in out {
            *o = self.bounded_u64(0, rng) as usize;
        }
        Ok(())
    }

    /// The checks `Generator.choice` makes on `p` (float64 weights: `atol = sqrt(eps)`).
    pub fn check_p(p: &[f64], pop_size: usize) -> Result<()> {
        Self::check_p_atol(p, pop_size, f64::EPSILON.sqrt())
    }

    /// As [`Generator::check_p`], with NumPy's tolerance for `p` of another float type
    /// (`max(sqrt(eps64), sqrt(eps of p's dtype))`, e.g. `f32::EPSILON.sqrt() as f64`).
    pub fn check_p_atol(p: &[f64], pop_size: usize, atol: f64) -> Result<()> {
        if p.len() != pop_size {
            bail!("a and p must have same size");
        }
        let s = kahan_sum(p);
        if s.is_nan() {
            bail!("Probabilities contain NaN");
        }
        if p.iter().any(|&x| x < 0.0) {
            bail!("Probabilities are not non-negative");
        }
        if (s - 1.0).abs() > atol {
            bail!("Probabilities do not sum to 1");
        }
        Ok(())
    }

    /// `Generator.choice(len(p), p=p)`: one `random()` against the normalised running sum,
    /// `searchsorted(side='right')`.
    pub fn choice_p(&mut self, p: &[f64]) -> Result<usize> {
        Self::check_p(p, p.len())?;
        if p.is_empty() {
            bail!("a cannot be empty unless no samples are taken");
        }
        let u = self.bits.next_double();
        // one draw: search the cdf without building it, in the same order NumPy sums it
        let total = p.iter().fold(0.0, |s, &x| s + x);
        let mut c = 0.0;
        for (i, &x) in p.iter().enumerate() {
            c += x;
            if c / total > u {
                return Ok(i);
            }
        }
        Ok(p.len()) // u >= every cdf entry: NumPy's searchsorted returns len(p) too
    }

    /// `Generator.choice(len(p), size, p=p)` with replacement.
    pub fn choice_p_fill(&mut self, p: &[f64], out: &mut [usize]) -> Result<()> {
        Self::check_p(p, p.len())?;
        if p.is_empty() && !out.is_empty() {
            bail!("a cannot be empty unless no samples are taken");
        }
        let cdf = cdf(p);
        for o in out {
            let u = self.bits.next_double();
            *o = search_right(&cdf, u);
        }
        Ok(())
    }

    /// `Generator.choice(pop, size, replace=False, shuffle=shuffle)` without `p`: Floyd's
    /// algorithm with an open-addressed set, or a partial Fisher-Yates over `arange(pop)`
    /// when the population is over 10,000 and the sample a large part of it.
    pub fn choice_without_replacement(&mut self, pop: usize, size: usize, shuffle: bool) -> Result<Vec<i64>> {
        if pop == 0 && size != 0 {
            bail!("a must be a positive integer unless no samples are taken");
        }
        if size > pop {
            bail!("Cannot take a larger sample than population when replace is False");
        }
        let (pop_i, size_i) = (pop as i64, size as i64);
        let cutoff = if shuffle { 50 } else { 20 };
        if pop_i > 10000 && size_i > pop_i / cutoff {
            let mut idx: Vec<i64> = (0..pop_i).collect();
            self.shuffle_int(&mut idx, (pop - size).max(1));
            return Ok(idx[pop - size..].to_vec());
        }
        let mut idx = vec![0i64; size];
        let set_size = (1.2 * size_i as f64) as u64;
        let mask = gen_mask(set_size);
        let mut hash_set = vec![u64::MAX; (mask + 1) as usize];
        for j in (pop_i - size_i)..pop_i {
            let val = self.bounded_u64(0, j as u64);
            let mut loc = val & mask;
            while hash_set[loc as usize] != u64::MAX && hash_set[loc as usize] != val {
                loc = (loc + 1) & mask;
            }
            let slot = (j - pop_i + size_i) as usize;
            if hash_set[loc as usize] == u64::MAX {
                hash_set[loc as usize] = val;
                idx[slot] = val as i64;
            } else {
                loc = (j as u64) & mask;
                while hash_set[loc as usize] != u64::MAX {
                    loc = (loc + 1) & mask;
                }
                hash_set[loc as usize] = j as u64;
                idx[slot] = j;
            }
        }
        if shuffle {
            self.shuffle_int(&mut idx, 1);
        }
        Ok(idx)
    }

    /// `Generator.choice(len(p), size, replace=False, p=p)`: draw `size - found` doubles,
    /// zero the weights already taken, keep the new indices in order of first appearance,
    /// repeat until `size` are found.
    pub fn choice_p_without_replacement(&mut self, p: &[f64], size: usize) -> Result<Vec<i64>> {
        Self::check_p(p, p.len())?;
        if p.is_empty() && size != 0 {
            bail!("a cannot be empty unless no samples are taken");
        }
        if size > p.len() {
            bail!("Cannot take a larger sample than population when replace is False");
        }
        if p.iter().filter(|&&x| x > 0.0).count() < size {
            bail!("Fewer non-zero entries in p than size");
        }
        let mut p = p.to_vec();
        let mut found: Vec<i64> = Vec::with_capacity(size);
        let mut x = vec![0.0; size];
        let mut new: Vec<usize> = Vec::with_capacity(size);
        while found.len() < size {
            let want = size - found.len();
            self.random_fill(&mut x[..want]);
            for &f in &found {
                p[f as usize] = 0.0;
            }
            let cdf = cdf(&p);
            new.clear();
            new.extend(x[..want].iter().map(|&u| search_right(&cdf, u)));
            // np.unique(new, return_index=True), indices sorted: first appearances, in order
            for (k, &v) in new.iter().enumerate() {
                if !new[..k].contains(&v) {
                    found.push(v as i64);
                }
            }
        }
        Ok(found)
    }

    // ---- shuffles -------------------------------------------------------------------------

    /// `Generator.shuffle(x)`: Fisher-Yates from the end with `random_interval`. The 1-d
    /// array path, the n-d path and the list path draw identically.
    pub fn shuffle<T>(&mut self, x: &mut [T]) {
        for i in (1..x.len()).rev() {
            let j = self.interval(i as u64) as usize;
            x.swap(i, j);
        }
    }

    /// `Generator.permutation(n)`: `arange(n)` shuffled.
    pub fn permutation(&mut self, n: usize) -> Vec<i64> {
        let mut v: Vec<i64> = (0..n as i64).collect();
        self.shuffle(&mut v);
        v
    }

    /// `_shuffle_int(n, first, data)`: Fisher-Yates down to `first` with Lemire draws
    /// (`random_bounded_uint64`), used only inside `choice(replace=False)`.
    fn shuffle_int(&mut self, data: &mut [i64], first: usize) {
        for i in (first..data.len()).rev() {
            let j = self.bounded_u64(0, i as u64) as usize;
            data.swap(i, j);
        }
    }
}

/// `kahan_sum` from `_common.pyx`.
fn kahan_sum(d: &[f64]) -> f64 {
    let Some((&first, rest)) = d.split_first() else { return 0.0 };
    let mut sum = first;
    let mut c = 0.0;
    for &x in rest {
        let y = x - c;
        let t = sum + y;
        c = (t - sum) - y;
        sum = t;
    }
    sum
}

/// `p.cumsum(); cdf /= cdf[-1]`: a running sum left to right (`np.add.accumulate`), then
/// every entry divided by the last.
pub(crate) fn cdf(p: &[f64]) -> Vec<f64> {
    let mut c = Vec::with_capacity(p.len());
    let mut s = 0.0;
    for &x in p {
        s += x;
        c.push(s);
    }
    if let Some(&last) = c.last() {
        for v in &mut c {
            *v /= last;
        }
    }
    c
}

/// `cdf.searchsorted(u, side='right')`: the first index whose entry exceeds `u`.
#[inline]
pub(crate) fn search_right(cdf: &[f64], u: f64) -> usize {
    cdf.partition_point(|&c| c <= u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_words_split_like_numpy() {
        let mut v = vec![];
        int_to_u32s(0, &mut v);
        int_to_u32s(0x10_dead_beef, &mut v);
        assert_eq!(v, vec![0, 0xdead_beef, 0x10]);
    }

    #[test]
    fn seeds_padded_with_zero_words_collide_as_in_numpy() {
        assert_eq!(Generator::new(&[7]).state(), Generator::new(&[7]).state());
        // NumPy's pool pads short entropy with zero words, so trailing zeros do not change a
        // seed: default_rng([7, 0]) == default_rng(7) (checked against NumPy 2.5.3)
        assert_eq!(Generator::new(&[7, 0]).state(), Generator::new(&[7]).state());
        assert_ne!(Generator::new(&[7, 1]).state(), Generator::new(&[7]).state());
    }

    #[test]
    fn spawning_twice_gives_different_children() {
        let mut g = Generator::new(&[1, 22]);
        let a = g.spawn(1).unwrap().remove(0);
        let b = g.spawn(1).unwrap().remove(0);
        assert_ne!(a.state(), b.state());
        assert_eq!(g.seed_seq().unwrap().n_children_spawned(), 2);
        assert!(Generator::from_state(g.state()).spawn(1).is_err());
    }

    #[test]
    fn refusals_draw_nothing() {
        let mut g = Generator::new(&[3, 7]);
        let before = g.state();
        assert!(g.normal(0.0, -1.0).is_err());
        assert!(g.normal(0.0, -0.0).is_err());
        assert!(g.uniform(2.0, 1.0).is_err());
        assert!(g.integers(5, 5).is_err());
        assert!(g.choice_p(&[0.5, 0.6]).is_err());
        assert!(g.choice_without_replacement(3, 4, true).is_err());
        assert_eq!(g.state(), before);
    }

    #[test]
    fn choice_p_scalar_matches_the_cdf_path() {
        let p = [0.1, 0.0, 0.25, 0.3, 0.35];
        let mut a = Generator::new(&[9, 9]);
        let mut b = a.clone();
        let mut out = [0usize; 1];
        for _ in 0..10_000 {
            b.choice_p_fill(&p, &mut out).unwrap();
            assert_eq!(a.choice_p(&p).unwrap(), out[0]);
        }
    }
}
