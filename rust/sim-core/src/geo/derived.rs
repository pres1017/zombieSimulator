//! What the engine derives from a World before the first tick, as `derived.*` columns of a
//! B3 stage file (tools/phase3/export_stage.py `derived`): the rebuilt indexes (edge_of,
//! out_edges_sorted, out_ptr), the water distance grid, `b_near_water`, and the answers of
//! node_tree, b_tree and the nearest-road index to export_stage.py's fixed query script.
//!
//! PLACEHOLDER: to be ported.

use super::World;
use crate::error::Result;
use crate::state::codec::Out;

/// Append every `derived.*` column, named and typed as export_stage.py writes them.
pub fn columns(_w: &World, _o: &mut Out) -> Result<()> {
    crate::bail!("derived columns: not yet ported")
}
