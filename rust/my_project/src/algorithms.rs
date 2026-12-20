use petgraph::graph::{NodeIndex, UnGraph};
use std::cmp::Reverse;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};

type Tree = UnGraph<usize, usize>;

/// Counts unlabeled, unrooted trees using Otter's exact formula.
/// Returns `None` if an intermediate calculation exceeds `u128`.
/// There is no nonempty tree on zero vertices.
///
/// Reference: https://graph-tool.skewed.de/static/docs/stable/autosummary/graph_tool.generation.count_nonisomorphic_trees.html
pub fn count_trees(n: usize) -> Option<u128> {
    if n == 0 {
        return Some(0);
    }

    let mut rooted = vec![0_u128; n + 1];
    rooted[1] = 1;
    for m in 2..=n {
        let mut sum = 0_u128;
        for k in 1..m {
            let mut divisor_sum = 0_u128;
            for (d, &count) in rooted.iter().enumerate().take(k + 1).skip(1) {
                if k.is_multiple_of(d) {
                    divisor_sum = divisor_sum.checked_add((d as u128).checked_mul(count)?)?;
                }
            }
            sum = sum.checked_add(divisor_sum.checked_mul(rooted[m - k])?)?;
        }
        rooted[m] = sum / (m - 1) as u128;
    }

    // Add the even-n correction before subtraction to avoid unsigned underflow.
    let mut total = rooted[n];
    if n.is_multiple_of(2) {
        let middle = rooted[n / 2];
        let correction = middle.checked_mul(middle.checked_add(1)?)? / 2;
        total = total.checked_add(correction)?;
    }
    for j in 1..=n / 2 {
        total = total.checked_sub(rooted[j].checked_mul(rooted[n - j])?)?;
    }
    Some(total)
}

// Tuple fields: .0 is the graph; .1 is its canonical shape encoding.
// Keep both private so the graph and its encoding stay consistent.
#[derive(Clone)]
struct TreeShape(Tree, String);

impl TreeShape {
    fn new(tree: Tree) -> Self {
        let encoding = canonical_tree_encoding(&tree);
        Self(tree, encoding)
    }
}

impl PartialEq for TreeShape {
    fn eq(&self, other: &Self) -> bool {
        self.1 == other.1
    }
}

impl Eq for TreeShape {}

impl Hash for TreeShape {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.1.hash(state);
    }
}

// Requires a connected, undirected tree without cycles.
// Sort child encodings, then choose the minimum over every possible root.
// Node indices and node/edge weights do not affect the result.
fn canonical_tree_encoding(tree: &Tree) -> String {
    fn rooted_encoding(tree: &Tree, node: NodeIndex, parent: Option<NodeIndex>) -> String {
        let mut children: Vec<String> = tree
            .neighbors(node)
            .filter(|&neighbor| Some(neighbor) != parent)
            .map(|neighbor| rooted_encoding(tree, neighbor, Some(node)))
            .collect();

        children.sort_unstable();
        format!("({})", children.concat())
    }

    tree.node_indices()
        .map(|root| rooted_encoding(tree, root, None))
        .min()
        .unwrap_or_default()
}

fn next_generation(current: &[Tree]) -> Vec<Tree> {
    let mut new_generation: HashSet<TreeShape> = HashSet::new();

    for tree in current {
        for node in tree.node_indices() {
            let mut new_tree = tree.clone();
            let new_node = new_tree.add_node(new_tree.node_count());
            new_tree.add_edge(node, new_node, 1);
            new_generation.insert(TreeShape::new(new_tree));
        }
    }

    new_generation
        .into_iter()
        .map(|wrapped| wrapped.0)
        .collect()
}

// Height counts edges from the same root used by the visualization.
// Every node at maximum depth is a leaf in a rooted tree.
fn tree_height_and_leaves(tree: &Tree) -> (usize, usize) {
    let Some(root) = tree
        .node_indices()
        .find(|&node| tree[node] == 0)
        .or_else(|| tree.node_indices().next())
    else {
        return (0, 0);
    };

    let mut visited = HashSet::from([root]);
    let mut pending = vec![(root, 0)];
    let mut height = 0;
    let mut leaves_at_height = 0;

    while let Some((node, depth)) = pending.pop() {
        if depth > height {
            height = depth;
            leaves_at_height = 1;
        } else if depth == height {
            leaves_at_height += 1;
        }

        for neighbor in tree.neighbors(node) {
            if visited.insert(neighbor) {
                pending.push((neighbor, depth + 1));
            }
        }
    }

    (height, leaves_at_height)
}

fn tree_sort_key(tree: &Tree) -> (usize, usize, Reverse<Vec<usize>>) {
    let (height, leaves_at_height) = tree_height_and_leaves(tree);
    let mut degrees: Vec<_> = tree
        .node_indices()
        .map(|node| tree.neighbors(node).count())
        .collect();
    degrees.sort_unstable_by(|a, b| b.cmp(a));

    // Compare the largest degrees first, placing higher degrees earlier.
    (height, leaves_at_height, Reverse(degrees))
}

/// Generates one representative of each tree shape with exactly `n` vertices.
/// Ordered by height from node 0, then by leaf count on the highest layer,
/// both ascending, then by descending degree sequence (higher degrees first).
/// Height is measured in edges, so a single node has height 0.
///
/// # Panics
/// Panics if `n` is zero.
pub fn generate_trees(n: usize) -> Vec<Tree> {
    assert!(n > 0, "n must be at least 1");

    let mut base_graph = Tree::new_undirected();
    base_graph.add_node(0);
    let mut trees = vec![base_graph];

    for _ in 1..n {
        trees = next_generation(&trees);
    }

    trees.sort_by_cached_key(tree_sort_key);
    trees
}

#[cfg(test)]
mod tests {
    use super::*;
    use petgraph::algo::{connected_components, is_isomorphic};

    #[test]
    fn degree_tie_breaker_places_higher_degrees_first() {
        let make_tree = |edges: &[(usize, usize)]| {
            let mut tree = Tree::new_undirected();
            let nodes: Vec<_> = (0..8).map(|label| tree.add_node(label)).collect();
            for &(a, b) in edges {
                tree.add_edge(nodes[a], nodes[b], 1);
            }
            tree
        };
        let higher_degrees = make_tree(&[(0, 1), (0, 2), (1, 3), (1, 4), (1, 5), (2, 6), (6, 7)]);
        let lower_degrees = make_tree(&[(0, 1), (0, 2), (1, 3), (1, 4), (2, 5), (2, 6), (6, 7)]);
        assert_eq!(tree_height_and_leaves(&higher_degrees), (3, 1));
        assert_eq!(tree_height_and_leaves(&lower_degrees), (3, 1));
        assert!(tree_sort_key(&higher_degrees) < tree_sort_key(&lower_degrees));

        let mut trees = vec![lower_degrees, higher_degrees];
        trees.sort_by_cached_key(tree_sort_key);
        assert_eq!(tree_sort_key(&trees[0]).2.0, [4, 2, 2, 2, 1, 1, 1, 1]);
        assert_eq!(tree_sort_key(&trees[1]).2.0, [3, 3, 2, 2, 1, 1, 1, 1]);

        let keys: Vec<_> = generate_trees(8).iter().map(tree_sort_key).collect();
        assert!(keys.windows(2).all(|pair| pair[0] <= pair[1]));
    }

    #[test]
    fn sorts_by_height_then_leaves_at_maximum_depth() {
        let make_tree = |edges: &[(usize, usize)]| {
            let mut tree = Tree::new_undirected();
            let nodes: Vec<_> = (0..5).map(|label| tree.add_node(label)).collect();
            for &(a, b) in edges {
                tree.add_edge(nodes[a], nodes[b], 1);
            }
            tree
        };

        let fewer_leaves = make_tree(&[(0, 1), (0, 2), (0, 3), (1, 4)]);
        let more_leaves = make_tree(&[(0, 1), (0, 2), (1, 3), (2, 4)]);
        let taller = make_tree(&[(0, 1), (1, 2), (2, 3), (3, 4)]);
        assert_eq!(tree_height_and_leaves(&fewer_leaves), (2, 1));
        assert_eq!(tree_height_and_leaves(&more_leaves), (2, 2));
        assert_eq!(tree_height_and_leaves(&taller), (4, 1));

        let mut trees = vec![taller, more_leaves, fewer_leaves];
        trees.sort_by_cached_key(tree_height_and_leaves);
        let keys: Vec<_> = trees.iter().map(tree_height_and_leaves).collect();
        assert_eq!(keys, [(2, 1), (2, 2), (4, 1)]);

        let generated_keys: Vec<_> = generate_trees(8)
            .iter()
            .map(tree_height_and_leaves)
            .collect();
        assert!(generated_keys.windows(2).all(|pair| pair[0] <= pair[1]));
    }

    #[test]
    fn otter_counts_match_known_tree_counts() {
        let expected = [
            0, 1, 1, 1, 2, 3, 6, 11, 23, 47, 106, 235, 551, 1301, 3159, 7741, 19320, 48629, 123867,
            317955, 823065,
        ];
        for (n, count) in expected.into_iter().enumerate() {
            assert_eq!(count_trees(n), Some(count), "wrong Otter count for n={n}");
        }
    }

    #[test]
    fn otter_count_reports_overflow() {
        assert_eq!(count_trees(200), None);
    }

    #[test]
    fn otter_count_matches_generation_at_viewer_limit() {
        assert_eq!(count_trees(12), Some(generate_trees(12).len() as u128));
    }

    #[test]
    fn equality_ignores_indices_and_weights_but_distinguishes_shapes() {
        let path = Tree::from_edges([(0, 1, 1), (1, 2, 1), (2, 3, 1)]);
        let mut relabeled_path = Tree::from_edges([(2, 0, 7), (0, 3, 7), (3, 1, 7)]);
        for weight in relabeled_path.node_weights_mut() {
            *weight = 99;
        }
        let star = Tree::from_edges([(0, 1, 1), (0, 2, 1), (0, 3, 1)]);

        let mut shapes = HashSet::new();
        assert!(shapes.insert(TreeShape::new(path)));
        assert!(!shapes.insert(TreeShape::new(relabeled_path)));
        assert!(shapes.insert(TreeShape::new(star)));
    }

    #[test]
    fn generates_all_small_tree_shapes_once() {
        for (n, expected) in (1..=8).zip([1, 1, 1, 2, 3, 6, 11, 23]) {
            let trees = generate_trees(n);
            assert_eq!(trees.len(), expected, "wrong count for n={n}");
            assert_eq!(count_trees(n), Some(trees.len() as u128));

            for (i, tree) in trees.iter().enumerate() {
                assert_eq!(tree.node_count(), n);
                assert_eq!(tree.edge_count(), n - 1);
                assert_eq!(connected_components(tree), 1);
                assert!(trees[..i].iter().all(|other| !is_isomorphic(tree, other)));
            }
        }
    }
}
