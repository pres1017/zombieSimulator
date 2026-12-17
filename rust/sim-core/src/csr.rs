//! Compressed sparse row graphs, built exactly as SciPy builds the router's.
//!
//! The Python router calls `csr_matrix((w, (e_v, e_u)), shape=(n, n))`: the reversed graph,
//! one row per node listing the edges that arrive at it. SciPy puts each row's entries in
//! column order and adds duplicate (row, column) pairs together in the weights' own type
//! (`float32` for driving times), then `dijkstra` reads the weights as `float64`. Explicit
//! zeros stay: a zero-length edge is still an edge. The same steps here give the same
//! arrays bit for bit; `tests/` checks them against the ones the fixtures record from SciPy.
//!
//! One case can't be promised: SciPy orders three or more duplicates of one edge with an
//! unstable sort before adding them, and float addition depends on order. They are added
//! here in edge order. No county map has duplicate directed edges (`Roads::validate` reports
//! them), so this has no effect on any real run.

/// A directed graph in CSR form; `data` holds the weights as Dijkstra reads them.
#[derive(Debug, Clone, PartialEq)]
pub struct Csr {
    pub indptr: Vec<u32>,
    pub indices: Vec<u32>,
    pub data: Vec<f64>,
}

/// The arithmetic a weight type adds duplicates in.
pub trait Weight: Copy {
    fn add(self, other: Self) -> Self;
    fn widen(self) -> f64;
}

impl Weight for f32 {
    fn add(self, other: f32) -> f32 {
        self + other
    }
    fn widen(self) -> f64 {
        self as f64
    }
}

impl Weight for f64 {
    fn add(self, other: f64) -> f64 {
        self + other
    }
    fn widen(self) -> f64 {
        self
    }
}

impl Csr {
    /// The graph with one row per `rows[i]` holding column `cols[i]` and weight `w[i]`.
    pub fn from_edges<W: Weight>(n: usize, rows: &[u32], cols: &[u32], w: &[W]) -> Csr {
        assert!(rows.len() == cols.len() && cols.len() == w.len());
        // Two stable counting sorts, by column then by row: rows come out with their columns
        // in order and duplicates in edge order, in linear time.
        let bucket = |keys: &[u32], items: &[u32]| -> (Vec<u32>, Vec<u32>) {
            let mut ptr = vec![0u32; n + 1];
            for &i in items {
                ptr[keys[i as usize] as usize + 1] += 1;
            }
            for k in 0..n {
                ptr[k + 1] += ptr[k];
            }
            let mut fill = ptr.clone();
            let mut out = vec![0u32; items.len()];
            for &i in items {
                let k = keys[i as usize] as usize;
                out[fill[k] as usize] = i;
                fill[k] += 1;
            }
            (ptr, out)
        };
        let edges: Vec<u32> = (0..rows.len() as u32).collect();
        let (_, by_col) = bucket(cols, &edges);
        let (indptr, order) = bucket(rows, &by_col);
        let mut indices = Vec::with_capacity(rows.len());
        let mut data = Vec::with_capacity(rows.len());
        let mut out_ptr = vec![0u32; n + 1];
        for i in 0..n {
            let row = &order[indptr[i] as usize..indptr[i + 1] as usize];
            let mut k = 0;
            while k < row.len() {
                let c = cols[row[k] as usize];
                let mut sum = w[row[k] as usize];
                k += 1;
                while k < row.len() && cols[row[k] as usize] == c {
                    sum = sum.add(w[row[k] as usize]);
                    k += 1;
                }
                indices.push(c);
                data.push(sum.widen());
            }
            out_ptr[i + 1] = indices.len() as u32;
        }
        Csr { indptr: out_ptr, indices, data }
    }

    pub fn n_nodes(&self) -> usize {
        self.indptr.len() - 1
    }

    /// The edges leaving `v`: (target, weight).
    #[inline]
    pub fn row(&self, v: u32) -> (&[u32], &[f64]) {
        let (a, b) = (self.indptr[v as usize] as usize, self.indptr[v as usize + 1] as usize);
        (&self.indices[a..b], &self.data[a..b])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorted_rows_summed_duplicates_kept_zeros() {
        // rows 0 and 2; row 0 has columns 2, 1, 2 (a duplicate) and a zero weight
        let rows = [0, 0, 2, 0];
        let cols = [2, 1, 0, 2];
        let w = [1.0f32, 0.0, 5.0, 3.0];
        let g = Csr::from_edges(3, &rows, &cols, &w);
        assert_eq!(g.indptr, vec![0, 2, 2, 3]);
        assert_eq!(g.indices, vec![1, 2, 0]);
        assert_eq!(g.data, vec![0.0, 4.0, 5.0]);
    }

    #[test]
    fn duplicates_add_in_the_weight_type() {
        // in f32, 1e8 + 1 is 1e8; in f64 it isn't
        let g = Csr::from_edges(1, &[0, 0], &[0, 0], &[1e8f32, 1.0]);
        assert_eq!(g.data, vec![1e8]);
        let g = Csr::from_edges(1, &[0, 0], &[0, 0], &[1e8f64, 1.0]);
        assert_eq!(g.data, vec![1e8 + 1.0]);
    }
}
