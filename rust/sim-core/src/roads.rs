//! The road network: nodes, directed edges, lengths and speeds, as a county map stores them.

use std::path::Path;

use crate::bail;
use crate::error::Result;
use crate::npz;

/// The roads of a map. Edge `e` runs from node `e_u[e]` to node `e_v[e]`, `e_len[e]` metres
/// long at `e_speed[e]` metres per second. Field types are those of `world.npz`.
#[derive(Debug, Clone, PartialEq)]
pub struct Roads {
    pub node_x: Vec<f32>,
    pub node_y: Vec<f32>,
    pub e_u: Vec<u32>,
    pub e_v: Vec<u32>,
    pub e_len: Vec<f32>,
    pub e_speed: Vec<f32>,
}

/// What `Roads::validate` found that the router handles but a reader may want to know.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RoadReport {
    pub duplicate_edges: usize,
    pub self_loops: usize,
    pub zero_length_edges: usize,
}

impl Roads {
    pub fn n_nodes(&self) -> usize {
        self.node_x.len()
    }

    pub fn n_edges(&self) -> usize {
        self.e_u.len()
    }

    /// Build from the arrays as Python holds them (`int32` node ids). Checks them.
    pub fn new(
        node_x: Vec<f32>,
        node_y: Vec<f32>,
        e_u: &[i32],
        e_v: &[i32],
        e_len: Vec<f32>,
        e_speed: Vec<f32>,
    ) -> Result<Roads> {
        let id = |v: &[i32], what: &str| -> Result<Vec<u32>> {
            v.iter()
                .map(|&x| {
                    if x < 0 || x as usize >= node_x.len() {
                        bail!("{what}: node {x} out of range (0..{})", node_x.len())
                    }
                    Ok(x as u32)
                })
                .collect()
        };
        let roads = Roads { e_u: id(e_u, "e_u")?, e_v: id(e_v, "e_v")?, node_x, node_y, e_len, e_speed };
        roads.validate()?;
        Ok(roads)
    }

    /// Load the roads of a built map (`maps/<name>/world.npz`).
    pub fn load_map(map_dir: impl AsRef<Path>) -> Result<Roads> {
        let names = ["node_x", "node_y", "e_u", "e_v", "e_len", "e_speed"];
        let z = npz::read(map_dir.as_ref().join("world.npz"), &names)?;
        let ids = |k: &str| -> Result<Vec<i32>> {
            z[k].to_i64(k)?
                .into_iter()
                .map(|v| i32::try_from(v).map_err(|_| crate::Error::new(format!("{k}: {v} too big"))))
                .collect()
        };
        Roads::new(
            z["node_x"].to_f32("node_x")?,
            z["node_y"].to_f32("node_y")?,
            &ids("e_u")?,
            &ids("e_v")?,
            z["e_len"].to_f32("e_len")?,
            z["e_speed"].to_f32("e_speed")?,
        )
    }

    /// Errors for what the router can't route on: mismatched lengths, and lengths or
    /// speeds that make a negative or NaN cost (Dijkstra needs costs of 0 or more). Linear time.
    pub fn validate(&self) -> Result<()> {
        let (n, m) = (self.n_nodes(), self.n_edges());
        if self.node_y.len() != n {
            bail!("node_x has {n} nodes, node_y {}", self.node_y.len());
        }
        if self.e_u.len() != m || self.e_v.len() != m || self.e_len.len() != m || self.e_speed.len() != m {
            bail!("edge arrays differ in length");
        }
        if n >= u32::MAX as usize / 2 || m >= u32::MAX as usize {
            bail!("too many nodes or edges for 32-bit ids");
        }
        for e in 0..m {
            let (len, speed) = (self.e_len[e], self.e_speed[e]);
            let t = len / speed;
            if len.is_nan() || len < 0.0 || t.is_nan() || t < 0.0 {
                bail!("edge {e}: length {len} m at {speed} m/s gives no usable cost");
            }
            if self.e_u[e] as usize >= n || self.e_v[e] as usize >= n {
                bail!("edge {e}: node out of range");
            }
        }
        Ok(())
    }

    /// What the router handles but a reader may want to know about the map.
    pub fn report(&self) -> RoadReport {
        let mut pairs: Vec<(u32, u32)> = self.e_u.iter().copied().zip(self.e_v.iter().copied()).collect();
        pairs.sort_unstable();
        RoadReport {
            duplicate_edges: pairs.windows(2).filter(|w| w[0] == w[1]).count(),
            self_loops: pairs.iter().filter(|(u, v)| u == v).count(),
            zero_length_edges: self.e_len.iter().filter(|&&l| l == 0.0).count(),
        }
    }
}
