//! `scipy.sparse.csgraph.connected_components(graph, directed=False)` (scipy 1.18.1,
//! `_traversal.pyx::_connected_components_undirected2`).
//!
//! scipy visits the nodes in index order; each node not yet labelled starts a new label and a
//! depth-first search over the graph and its transpose labels everything it reaches. So the
//! components are numbered by their smallest node, whatever order the search takes inside one:
//! that is all the labels depend on, and what this port reproduces.

/// `(n_components, labels)` of the undirected graph on `n` nodes with these edges (either
/// direction; repeats are harmless, as summed duplicates are in scipy's CSR matrix).
pub fn connected_components(n: usize, edges: &[(usize, usize)]) -> (usize, Vec<i32>) {
    let mut deg = vec![0usize; n + 1];
    for &(a, b) in edges {
        deg[a + 1] += 1;
        deg[b + 1] += 1;
    }
    for i in 0..n {
        deg[i + 1] += deg[i];
    }
    let mut fill = deg.clone();
    let mut adj = vec![0usize; deg[n]];
    for &(a, b) in edges {
        adj[fill[a]] = b;
        fill[a] += 1;
        adj[fill[b]] = a;
        fill[b] += 1;
    }
    const VOID: i32 = -1;
    let mut labels = vec![VOID; n];
    let mut label = 0i32;
    let mut stack = vec![];
    for v in 0..n {
        if labels[v] != VOID {
            continue;
        }
        labels[v] = label;
        stack.push(v);
        while let Some(u) = stack.pop() {
            for &w in &adj[deg[u]..deg[u + 1]] {
                if labels[w] == VOID {
                    labels[w] = label;
                    stack.push(w);
                }
            }
        }
        label += 1;
    }
    (label as usize, labels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbered_by_smallest_node() {
        // scipy's docstring example, and isolated nodes
        let (n, l) = connected_components(5, &[(0, 1), (0, 2), (1, 2), (3, 4)]);
        assert_eq!((n, l), (2, vec![0, 0, 0, 1, 1]));
        let (n, l) = connected_components(6, &[(5, 1), (4, 2), (2, 0)]);
        assert_eq!((n, l), (3, vec![0, 1, 0, 2, 0, 1]));
    }
}
