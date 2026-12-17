//! `World.load(map_dir)` and `World.add_lake_refuge()` (zombiesim/world.py).
//!
//! PLACEHOLDER: to be ported.

use std::path::Path;

use super::World;
use crate::error::Result;

/// `World.load(map_dir)`: world.json plus world.npz.
pub fn load(_map_dir: &Path) -> Result<World> {
    crate::bail!("map loading: not yet ported")
}

/// `World.add_lake_refuge()`: the building id it added, or None.
pub fn add_lake_refuge(_w: &mut World) -> Result<Option<i64>> {
    crate::bail!("lake refuge: not yet ported")
}
