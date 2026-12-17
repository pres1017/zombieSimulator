//! `scipy.ndimage.distance_transform_edt` (no sampling): for each true cell, the Euclidean
//! distance in cells to the nearest false cell; 0 on false cells.
//!
//! PLACEHOLDER: to be ported.

/// `distance_transform_edt(mask)` of a row-major `ny x nx` grid.
pub fn edt(_mask: &[bool], _ny: usize, _nx: usize) -> crate::error::Result<Vec<f64>> {
    crate::bail!("edt: not yet ported")
}
