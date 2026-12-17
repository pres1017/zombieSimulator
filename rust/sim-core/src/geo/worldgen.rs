//! `zombiesim/worldgen.py::generate`: the synthetic county (configs/small.yaml).
//!
//! PLACEHOLDER: to be ported.

use super::World;
use crate::error::Result;
use crate::init::py::Py;
use crate::rng::Generator;

/// `generate(cfg, rng)` with rng = `default_rng([world_seed, 11])`.
pub fn generate(_cfg: &Py, _rng: &mut Generator) -> Result<World> {
    crate::bail!("synthetic county: not yet ported")
}
