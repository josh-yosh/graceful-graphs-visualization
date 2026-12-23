use petgraph::graph::{NodeIndex, UnGraph};
use std::cmp::Reverse;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

#[path = "tree_cache_disk.rs"]
mod disk_cache;

type Tree = UnGraph<usize, usize>;

/// Checks the current labeling, without searching for another labeling.
pub fn validate_graceful_labeling(tree: &Tree) -> Result<(), &'static str> {
    use petgraph::visit::EdgeRef;
    if tree.node_count() == 0
        || tree.edge_count() != tree.node_count() - 1
        || petgraph::algo::connected_components(tree) != 1
    {
        return Err("A nonempty tree is required.");
    }
    let max = tree.edge_count();
    let mut vertices = HashSet::new();
    for label in tree.node_weights() {
        if *label > max {
            return Err("Vertex labels must be in 0 through the number of edges.");
        }
        if !vertices.insert(*label) {
            return Err("Vertex labels must be distinct.");
        }
    }
    let mut edges = HashSet::new();
    for edge in tree.edge_references() {
        let value = tree[edge.source()].abs_diff(tree[edge.target()]);
        if value == 0 || value > max {
            return Err("Edge values must be in 1 through the number of edges.");
        }
        if !edges.insert(value) {
            return Err("Edge values must be distinct.");
        }
    }
    Ok(())
}

/// A branch outside the chosen spine, with its attachment vertex on the spine.
#[derive(Debug, PartialEq, Eq)]
pub struct TreeLeg {
    pub attachment: NodeIndex,
    pub vertices: Vec<NodeIndex>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct SpineAndLegs {
    /// One longest path, in path order. Ties use vertex indices, never labels.
    pub spine: Vec<NodeIndex>,
    /// Each connected component after removing the spine is one leg.
    pub legs: Vec<TreeLeg>,
}

/// Decomposes a nonempty tree using a diameter as the spine.
/// Returns None for empty, disconnected, or cyclic graphs. Does not alter labels.
pub fn find_spine_and_legs(tree: &Tree) -> Option<SpineAndLegs> {
    use std::collections::{HashMap, VecDeque};
    fn traverse(tree: &Tree, start: NodeIndex) -> (NodeIndex, HashMap<NodeIndex, NodeIndex>) {
        let mut parents = HashMap::from([(start, start)]);
        let mut queue = VecDeque::from([start]);
        let mut farthest = start;
        while let Some(node) = queue.pop_front() {
            farthest = node;
            let mut neighbors: Vec<_> = tree.neighbors(node).collect();
            neighbors.sort_unstable_by_key(|node| node.index());
            for neighbor in neighbors {
                if let std::collections::hash_map::Entry::Vacant(entry) = parents.entry(neighbor) {
                    entry.insert(node);
                    queue.push_back(neighbor);
                }
            }
        }
        (farthest, parents)
    }

    let start = tree.node_indices().next()?;
    if tree.edge_count() != tree.node_count() - 1 {
        return None;
    }
    let (end, visited) = traverse(tree, start);
    if visited.len() != tree.node_count() {
        return None;
    }
    let (mut node, parents) = traverse(tree, end);
    let mut spine = vec![node];
    while node != end {
        node = parents[&node];
        spine.push(node);
    }
    let mut seen: HashSet<_> = spine.iter().copied().collect();
    let mut legs = Vec::new();
    for &attachment in &spine {
        let mut neighbors: Vec<_> = tree.neighbors(attachment).collect();
        neighbors.sort_unstable_by_key(|node| node.index());
        for root in neighbors {
            if !seen.insert(root) {
                continue;
            }
            let mut vertices = vec![root];
            let mut cursor = 0;
            while cursor < vertices.len() {
                let mut children: Vec<_> = tree.neighbors(vertices[cursor]).collect();
                children.sort_unstable_by_key(|node| node.index());
                for child in children {
                    if seen.insert(child) {
                        vertices.push(child);
                    }
                }
                cursor += 1;
            }
            legs.push(TreeLeg {
                attachment,
                vertices,
            });
        }
    }
    Some(SpineAndLegs { spine, legs })
}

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

fn next_generation<'a>(
    current: impl IntoIterator<Item = &'a Tree>,
    mut report_completed: impl FnMut(usize),
) -> HashSet<TreeShape> {
    let mut new_generation: HashSet<TreeShape> = HashSet::new();
    let mut completed = 0;

    for tree in current {
        for node in tree.node_indices() {
            let mut new_tree = tree.clone();
            let new_node = new_tree.add_node(new_tree.node_count());
            new_tree.add_edge(node, new_node, 1);
            new_generation.insert(TreeShape::new(new_tree));
            completed += 1;
        }
        report_completed(completed);
    }

    new_generation
}

#[derive(Clone, Debug)]
pub enum TreeProgress {
    Loading,
    Generating {
        vertices: usize,
        completed: usize,
        total: usize,
    },
    Saving,
    Sorting,
}

/// Retains only the largest generation, including its canonical shape keys.
/// Use `TreeCache::open` to also load and save the largest generation on disk.
#[derive(Default)]
pub struct TreeCache {
    vertex_count: usize,
    trees: HashSet<TreeShape>,
    disk_path: Option<PathBuf>,
    disk_error: Option<String>,
    disk_vertex_count: usize,
    disk_pending: bool,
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

// Two traversals find a longest path in a tree, independent of node labels.
fn tree_diameter(tree: &Tree) -> usize {
    fn farthest(tree: &Tree, start: NodeIndex) -> (NodeIndex, usize) {
        let mut visited = HashSet::from([start]);
        let mut pending = vec![(start, 0)];
        let mut result = (start, 0);
        while let Some((node, distance)) = pending.pop() {
            if distance > result.1 {
                result = (node, distance);
            }
            for neighbor in tree.neighbors(node) {
                if visited.insert(neighbor) {
                    pending.push((neighbor, distance + 1));
                }
            }
        }
        result
    }

    let Some(start) = tree.node_indices().next() else {
        return 0;
    };
    let (endpoint, _) = farthest(tree, start);
    farthest(tree, endpoint).1
}

fn tree_sort_key(tree: &Tree) -> (usize, usize, Reverse<Vec<usize>>) {
    let (_, leaves_at_height) = tree_height_and_leaves(tree);
    let mut degrees: Vec<_> = tree
        .node_indices()
        .map(|node| tree.neighbors(node).count())
        .collect();
    degrees.sort_unstable_by(|a, b| b.cmp(a));

    // Compare the largest degrees first, placing higher degrees earlier.
    (tree_diameter(tree), leaves_at_height, Reverse(degrees))
}

/// Generates one representative of each tree shape with exactly `n` vertices.
/// Ordered by diameter, then by leaf count on the highest layer from node 0,
/// both ascending, then by descending degree sequence (higher degrees first).
/// Diameter is measured in edges, so a single node has diameter 0.
///
/// # Panics
/// Panics if `n` is zero.
pub fn generate_trees(n: usize) -> Vec<Tree> {
    generate_trees_cached(n, &mut TreeCache::default())
}

/// Reuses the largest cached generation when possible and extends it with
/// `next_generation`. Smaller requests do not replace the larger cache.
/// Returns independent graphs so editing them cannot invalidate cached keys.
///
/// # Panics
/// Panics if `n` is zero.
pub fn generate_trees_cached(n: usize, cache: &mut TreeCache) -> Vec<Tree> {
    generate_trees_cached_with_progress(n, cache, &mut |_| {})
}

/// Like `generate_trees_cached`, with progress callbacks suitable for a worker.
pub fn generate_trees_cached_with_progress(
    n: usize,
    cache: &mut TreeCache,
    report: &mut impl FnMut(TreeProgress),
) -> Vec<Tree> {
    assert!(n > 0, "n must be at least 1");
    if cache.should_load_for(n) {
        report(TreeProgress::Loading);
        cache.load_for_request();
    }

    if n < cache.vertex_count {
        return generate_trees_cached_with_progress(n, &mut TreeCache::default(), report);
    }

    let previous_vertex_count = cache.vertex_count;
    if cache.trees.is_empty() {
        let mut base_graph = Tree::new_undirected();
        base_graph.add_node(0);
        cache.trees.insert(TreeShape::new(base_graph));
        cache.vertex_count = 1;
    }

    while cache.vertex_count < n {
        let vertices = cache.vertex_count + 1;
        let total = cache.trees.len() * cache.vertex_count;
        report(TreeProgress::Generating {
            vertices,
            completed: 0,
            total,
        });
        cache.trees = next_generation(cache.trees.iter().map(|wrapped| &wrapped.0), |completed| {
            report(TreeProgress::Generating {
                vertices,
                completed,
                total,
            });
        });
        cache.vertex_count += 1;
    }

    if cache.vertex_count != previous_vertex_count {
        report(TreeProgress::Saving);
        cache.save_if_persistent();
    }

    report(TreeProgress::Sorting);
    let mut trees: Vec<_> = cache
        .trees
        .iter()
        .map(|wrapped| wrapped.0.clone())
        .collect();
    trees.sort_by_cached_key(tree_sort_key);
    trees
}

#[cfg(test)]
mod tests {
    use super::*;
    use petgraph::algo::{connected_components, is_isomorphic};

    #[test]
    fn diameter_places_paths_last_even_when_root_is_in_the_middle() {
        let make_tree = |edges: &[(usize, usize)]| {
            let mut tree = Tree::new_undirected();
            let nodes: Vec<_> = (0..5).map(|label| tree.add_node(label)).collect();
            for &(a, b) in edges {
                tree.add_edge(nodes[a], nodes[b], 1);
            }
            tree
        };
        let path = make_tree(&[(0, 1), (1, 2), (0, 3), (3, 4)]);
        let branching = make_tree(&[(0, 1), (1, 2), (2, 3), (2, 4)]);
        assert_eq!(tree_height_and_leaves(&path).0, 2);
        assert_eq!(tree_height_and_leaves(&branching).0, 3);
        assert_eq!(tree_diameter(&path), 4);
        assert_eq!(tree_diameter(&branching), 3);
        assert!(tree_sort_key(&branching) < tree_sort_key(&path));
        assert_eq!(tree_diameter(&Tree::new_undirected()), 0);

        for n in 1..=8 {
            let trees = generate_trees(n);
            let last = trees.last().unwrap();
            assert_eq!(tree_diameter(last), n - 1);
            assert!(
                last.node_indices()
                    .all(|node| last.neighbors(node).count() <= 2)
            );
        }
    }

    #[test]
    fn reports_attachment_progress_and_skips_generation_on_cache_hits() {
        let mut cache = TreeCache::default();
        let mut updates = Vec::new();
        let trees =
            generate_trees_cached_with_progress(6, &mut cache, &mut |update| updates.push(update));
        assert_eq!(trees.len(), 6);
        for vertices in 2..=6 {
            let counts: Vec<_> = updates
                .iter()
                .filter_map(|update| match update {
                    TreeProgress::Generating {
                        vertices: size,
                        completed,
                        total,
                    } if *size == vertices => Some((*completed, *total)),
                    _ => None,
                })
                .collect();
            let total = count_trees(vertices - 1).unwrap() as usize * (vertices - 1);
            assert_eq!(counts.first(), Some(&(0, total)));
            assert_eq!(counts.last(), Some(&(total, total)));
            assert!(counts.windows(2).all(|pair| pair[0].0 <= pair[1].0));
        }
        assert!(matches!(updates.last(), Some(TreeProgress::Sorting)));
        updates.clear();
        generate_trees_cached_with_progress(6, &mut cache, &mut |update| updates.push(update));
        assert!(
            updates
                .iter()
                .all(|update| matches!(update, TreeProgress::Sorting))
        );

        updates.clear();
        assert_eq!(
            generate_trees_cached_with_progress(3, &mut cache, &mut |update| updates.push(update))
                .len(),
            1
        );
        assert!(
            updates
                .iter()
                .any(|update| matches!(update, TreeProgress::Generating { vertices: 3, .. }))
        );
        assert_eq!(cache.vertex_count, 6);
    }

    #[test]
    fn cache_reuses_extends_and_preserves_largest_generation() {
        let mut cache = TreeCache::default();
        let first = generate_trees_cached(5, &mut cache);
        assert_eq!(first.len(), 3);
        assert_eq!(cache.vertex_count, 5);

        // A cache hit keeps the actual cached graph allocations intact.
        let cached_nodes: Vec<_> = cache
            .trees
            .iter()
            .map(|wrapped| wrapped.0.raw_nodes().as_ptr())
            .collect();
        let mut repeated = generate_trees_cached(5, &mut cache);
        assert_eq!(
            cached_nodes,
            cache
                .trees
                .iter()
                .map(|wrapped| wrapped.0.raw_nodes().as_ptr())
                .collect::<Vec<_>>()
        );
        for (a, b) in first.iter().zip(&repeated) {
            assert_eq!(
                a.node_weights().collect::<Vec<_>>(),
                b.node_weights().collect::<Vec<_>>()
            );
            assert_eq!(
                a.raw_edges()
                    .iter()
                    .map(|edge| (edge.source(), edge.target(), edge.weight))
                    .collect::<Vec<_>>(),
                b.raw_edges()
                    .iter()
                    .map(|edge| (edge.source(), edge.target(), edge.weight))
                    .collect::<Vec<_>>()
            );
        }

        repeated[0].clear();
        assert!(
            generate_trees_cached(5, &mut cache)
                .iter()
                .all(|tree| tree.node_count() == 5)
        );
        assert_eq!(generate_trees_cached(7, &mut cache).len(), 11);
        assert_eq!(cache.vertex_count, 7);
        assert_eq!(generate_trees_cached(3, &mut cache).len(), 1);
        assert_eq!(cache.vertex_count, 7);
        assert_eq!(cache.trees.len(), 11);
        assert_eq!(generate_trees_cached(8, &mut cache).len(), 23);
        assert_eq!(cache.vertex_count, 8);
        assert!(
            cache
                .trees
                .iter()
                .all(|wrapped| wrapped.0.node_count() == 8)
        );
    }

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

        let generated_keys: Vec<_> = generate_trees(8).iter().map(tree_sort_key).collect();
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

#[cfg(test)]
mod spine_tests {
    use super::*;

    #[test]
    fn diameter_and_branches_cover_tree_without_changing_labels() {
        let mut tree = Tree::new_undirected();
        let nodes: Vec<_> = (0..8).map(|n| tree.add_node(n)).collect();
        for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 4), (2, 5), (5, 6), (2, 7)] {
            tree.add_edge(nodes[a], nodes[b], 0);
        }
        let result = find_spine_and_legs(&tree).unwrap();
        assert_eq!(result.spine.len(), 5);
        assert_eq!(result.legs.len(), 2);
        assert!(
            result
                .spine
                .windows(2)
                .all(|pair| tree.contains_edge(pair[0], pair[1]))
        );
        let mut covered = result.spine.clone();
        for leg in &result.legs {
            assert!(result.spine.contains(&leg.attachment));
            assert!(tree.contains_edge(leg.attachment, leg.vertices[0]));
            covered.extend(&leg.vertices);
        }
        assert_eq!(covered.len(), tree.node_count());
        assert_eq!(
            covered.iter().collect::<HashSet<_>>().len(),
            tree.node_count()
        );
        for node in tree.node_indices() {
            tree[node] = 0;
        }
        assert_eq!(find_spine_and_legs(&tree).unwrap(), result);
    }

    #[test]
    fn handles_small_and_invalid_graphs() {
        let mut tree = Tree::new_undirected();
        assert!(find_spine_and_legs(&tree).is_none());
        let a = tree.add_node(0);
        assert_eq!(find_spine_and_legs(&tree).unwrap().spine, vec![a]);
        let b = tree.add_node(1);
        assert!(find_spine_and_legs(&tree).is_none());
        tree.add_edge(a, b, 0);
        assert!(find_spine_and_legs(&tree).unwrap().legs.is_empty());
        tree.add_edge(a, b, 0);
        assert!(find_spine_and_legs(&tree).is_none());
    }
}

#[cfg(test)]
mod graceful_tests {
    use super::*;
    #[test]
    fn validates_labels_and_edge_differences() {
        let mut tree = Tree::new_undirected();
        assert!(validate_graceful_labeling(&tree).is_err());
        let nodes: Vec<_> = [0, 3, 1, 2].into_iter().map(|n| tree.add_node(n)).collect();
        for pair in nodes.windows(2) {
            tree.add_edge(pair[0], pair[1], 0);
        }
        assert!(validate_graceful_labeling(&tree).is_ok());
        for (index, node) in nodes.iter().enumerate() {
            tree[*node] = index;
        }
        assert!(validate_graceful_labeling(&tree).is_err()); // repeated edge differences
        tree[nodes[1]] = 0;
        assert!(validate_graceful_labeling(&tree).is_err()); // duplicate vertex
        tree[nodes[1]] = 9;
        assert!(validate_graceful_labeling(&tree).is_err()); // out of range
        let mut singleton = Tree::new_undirected();
        singleton.add_node(0);
        assert!(validate_graceful_labeling(&singleton).is_ok());
    }
}
