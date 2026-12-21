use super::{Tree, TreeCache, TreeShape, count_trees};
use petgraph::algo::connected_components;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::Path;

const FORMAT: &str = "tree-cache-v2";
const LEGACY_FORMAT: &str = "tree-cache-v1";

// Check the saved encoding's syntax and vertex count without recomputing it.
fn valid_encoding(encoding: &str, vertices: usize) -> bool {
    if vertices.checked_mul(2) != Some(encoding.len()) {
        return false;
    }
    let mut depth = 0usize;
    for (index, byte) in encoding.bytes().enumerate() {
        match byte {
            b'(' => depth += 1,
            b')' if depth > 0 => depth -= 1,
            _ => return false,
        }
        if depth == 0 && index + 1 != encoding.len() {
            return false;
        }
    }
    depth == 0
}

impl TreeCache {
    /// Opens a persistent cache. Missing or invalid files start an empty cache.
    /// Generated nodes use their index as their label and edges have weight 1.
    pub fn open(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref().to_owned();
        let mut upgrade = false;
        let mut cache = match Self::read_from_disk(&path) {
            Ok((cache, legacy)) => {
                upgrade = legacy;
                cache
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(error) => Self {
                disk_error: Some(format!("Could not load tree cache: {error}")),
                ..Self::default()
            },
        };
        if upgrade {
            cache.disk_error = cache
                .write_to_disk(&path)
                .err()
                .map(|error| format!("Could not upgrade tree cache: {error}"));
        }
        cache.disk_path = Some(path);
        cache.disk_vertex_count = cache.vertex_count;
        cache
    }

    /// Reads only the header. The full generation is loaded when a request
    /// can reuse it, avoiding loading a huge cache to display a small tree.
    pub fn open_deferred(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref().to_owned();
        let header = (|| -> io::Result<usize> {
            let mut lines = BufReader::new(File::open(&path)?).lines();
            if !matches!(
                lines.next().transpose()?.as_deref(),
                Some(FORMAT | LEGACY_FORMAT)
            ) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid tree cache header",
                ));
            }
            lines
                .next()
                .transpose()?
                .and_then(|line| line.parse::<usize>().ok())
                .filter(|&n| n > 0)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid vertex count"))
        })();
        match header {
            Ok(vertex_count) => Self {
                disk_path: Some(path),
                disk_vertex_count: vertex_count,
                disk_pending: true,
                ..Self::default()
            },
            Err(error) => Self {
                disk_path: Some(path),
                disk_error: (error.kind() != io::ErrorKind::NotFound)
                    .then(|| format!("Could not load tree cache: {error}")),
                ..Self::default()
            },
        }
    }

    pub(super) fn should_load_for(&self, vertices: usize) -> bool {
        self.disk_pending && self.disk_vertex_count <= vertices
    }

    pub(super) fn load_for_request(&mut self) {
        let Some(path) = self.disk_path.clone() else {
            return;
        };
        let loaded = Self::open(path);
        self.disk_pending = false;
        self.disk_vertex_count = loaded.disk_vertex_count;
        if loaded.vertex_count > self.vertex_count {
            self.vertex_count = loaded.vertex_count;
            self.trees = loaded.trees;
        }
        self.disk_error = loaded.disk_error;
    }

    pub fn disk_error(&self) -> Option<&str> {
        self.disk_error.as_deref()
    }

    pub(super) fn save_if_persistent(&mut self) {
        // A smaller in-memory generation must not replace the larger disk cache.
        if self.vertex_count <= self.disk_vertex_count {
            return;
        }
        if let Some(path) = &self.disk_path {
            self.disk_error = self
                .write_to_disk(path)
                .err()
                .map(|error| format!("Could not save tree cache: {error}"));
            if self.disk_error.is_none() {
                self.disk_vertex_count = self.vertex_count;
                self.disk_pending = false;
            }
        }
    }

    fn read_from_disk(path: &Path) -> io::Result<(Self, bool)> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid tree cache");
        let mut lines = BufReader::new(File::open(path)?).lines();
        let legacy = match lines.next().transpose()?.as_deref() {
            Some(FORMAT) => false,
            Some(LEGACY_FORMAT) => true,
            _ => return Err(invalid()),
        };
        let vertex_count: usize = lines
            .next()
            .transpose()?
            .ok_or_else(invalid)?
            .parse()
            .map_err(|_| invalid())?;
        if vertex_count == 0 {
            return Err(invalid());
        }

        let mut trees = HashSet::new();
        for line in lines {
            let line = line?;
            let (encoding, edges) = if legacy {
                (None, line.as_str())
            } else {
                let (encoding, edges) = line.split_once('\t').ok_or_else(invalid)?;
                if !valid_encoding(encoding, vertex_count) {
                    return Err(invalid());
                }
                (Some(encoding), edges)
            };
            let endpoints: Vec<usize> = edges
                .split_whitespace()
                .map(str::parse)
                .collect::<Result<_, _>>()
                .map_err(|_| invalid())?;
            if vertex_count.checked_sub(1).and_then(|n| n.checked_mul(2)) != Some(endpoints.len()) {
                return Err(invalid());
            }
            let mut tree = Tree::new_undirected();
            let nodes: Vec<_> = (0..vertex_count)
                .map(|label| tree.add_node(label))
                .collect();
            for pair in endpoints.chunks_exact(2) {
                if pair[0] >= vertex_count || pair[1] >= vertex_count {
                    return Err(invalid());
                }
                tree.add_edge(nodes[pair[0]], nodes[pair[1]], 1);
            }
            // With n-1 edges, connectivity also guarantees there are no cycles.
            if connected_components(&tree) != 1 {
                return Err(invalid());
            }
            // v2 uses the key saved by this app; legacy caches calculate it once.
            // Syntax is checked above, but a saved key is not re-canonicalized.
            let shape = match encoding {
                Some(key) => TreeShape(tree, key.to_owned()),
                None => TreeShape::new(tree),
            };
            if !trees.insert(shape) {
                return Err(invalid());
            }
        }
        if trees.is_empty() || count_trees(vertex_count) != Some(trees.len() as u128) {
            return Err(invalid());
        }
        Ok((
            Self {
                vertex_count,
                trees,
                ..Self::default()
            },
            legacy,
        ))
    }

    fn write_to_disk(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent)?;
        }
        // Write beside the destination and rename only after a complete save,
        // preserving the previous cache if writing is interrupted.
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        let result = (|| {
            let mut writer = BufWriter::new(File::create(&temporary)?);
            writeln!(writer, "{FORMAT}\n{}", self.vertex_count)?;
            for wrapped in &self.trees {
                write!(writer, "{}\t", wrapped.1)?;
                for edge in wrapped.0.raw_edges() {
                    write!(
                        writer,
                        "{} {} ",
                        edge.source().index(),
                        edge.target().index()
                    )?;
                }
                writeln!(writer)?;
            }
            writer.flush()?;
            writer.get_ref().sync_all()?;
            drop(writer);
            fs::rename(&temporary, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::algorithms::generate_trees_cached;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn test_path() -> std::path::PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        std::env::temp_dir()
            .join(format!(
                "tree-cache-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ))
            .join("trees.txt")
    }

    #[test]
    fn legacy_cache_is_upgraded_with_encodings_and_reloads() {
        let path = test_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "tree-cache-v1\n3\n0 1 1 2\n").unwrap();
        let mut deferred = TreeCache::open_deferred(&path);
        assert!(deferred.disk_pending);
        assert_eq!(generate_trees_cached(3, &mut deferred).len(), 1);
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.starts_with("tree-cache-v2\n3\n"));
        let key = &deferred.trees.iter().next().unwrap().1;
        assert!(
            saved
                .lines()
                .nth(2)
                .unwrap()
                .starts_with(&format!("{key}\t"))
        );
        let loaded = TreeCache::open(&path);
        assert!(loaded.disk_error().is_none());
        assert_eq!(&loaded.trees.iter().next().unwrap().1, key);
        assert_eq!(fs::read_to_string(&path).unwrap(), saved);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn malformed_saved_encodings_are_rejected() {
        let path = test_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        for key in ["invalid", "()()()", "((()))x", "(())))", "((()"] {
            fs::write(&path, format!("{FORMAT}\n3\n{key}\t0 1 1 2\n")).unwrap();
            let cache = TreeCache::open(&path);
            assert!(cache.disk_error().is_some());
            assert!(cache.trees.is_empty());
        }
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn deferred_loading_skips_large_cache_until_it_can_be_reused() {
        let path = test_path();
        let mut original = TreeCache::open(&path);
        generate_trees_cached(8, &mut original);
        let saved = fs::read(&path).unwrap();
        let mut cache = TreeCache::open_deferred(&path);
        assert!(cache.trees.is_empty());
        assert!(cache.disk_pending);
        assert_eq!(generate_trees_cached(3, &mut cache).len(), 1);
        assert_eq!(cache.vertex_count, 3);
        assert!(cache.disk_pending);
        assert_eq!(fs::read(&path).unwrap(), saved);
        assert_eq!(generate_trees_cached(8, &mut cache).len(), 23);
        assert!(!cache.disk_pending);
        assert_eq!(cache.vertex_count, 8);
        assert_eq!(fs::read(&path).unwrap(), saved);
        assert_eq!(generate_trees_cached(9, &mut cache).len(), 47);
        assert_eq!(TreeCache::open(&path).vertex_count, 9);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn saves_reloads_extends_and_preserves_largest_generation() {
        let path = test_path();
        let mut cache = TreeCache::open(&path);
        assert_eq!(generate_trees_cached(1, &mut cache).len(), 1);
        assert_eq!(TreeCache::open(&path).vertex_count, 1);
        let original = generate_trees_cached(6, &mut cache);
        assert!(cache.disk_error().is_none());
        drop(cache);

        let mut loaded = TreeCache::open(&path);
        assert_eq!(loaded.vertex_count, 6);
        assert_eq!(loaded.trees.len(), 6);
        for tree in &original {
            let cached = loaded.trees.get(&TreeShape::new(tree.clone())).unwrap();
            assert_eq!(
                cached.0.node_weights().collect::<Vec<_>>(),
                tree.node_weights().collect::<Vec<_>>()
            );
            assert_eq!(
                cached
                    .0
                    .raw_edges()
                    .iter()
                    .map(|e| (e.source(), e.target()))
                    .collect::<Vec<_>>(),
                tree.raw_edges()
                    .iter()
                    .map(|e| (e.source(), e.target()))
                    .collect::<Vec<_>>()
            );
        }
        let saved = fs::read(&path).unwrap();
        assert_eq!(generate_trees_cached(6, &mut loaded).len(), 6);
        assert_eq!(generate_trees_cached(3, &mut loaded).len(), 1);
        assert_eq!(fs::read(&path).unwrap(), saved);
        assert_eq!(generate_trees_cached(7, &mut loaded).len(), 11);
        assert_eq!(TreeCache::open(&path).vertex_count, 7);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn invalid_cache_is_regenerated_and_save_errors_are_nonfatal() {
        let path = test_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        for invalid in [
            "invalid",
            "tree-cache-v1\n3\n0 1 0 1\n",
            "tree-cache-v1\n4\n0 1 1 2 2 3\n",
        ] {
            fs::write(&path, invalid).unwrap();
            let mut cache = TreeCache::open(&path);
            assert!(cache.disk_error().is_some());
            assert_eq!(generate_trees_cached(3, &mut cache).len(), 1);
            assert_eq!(TreeCache::open(&path).vertex_count, 3);
        }
        // A file cannot serve as the parent directory for another cache file.
        let mut cache = TreeCache::open(path.join("blocked.txt"));
        assert_eq!(generate_trees_cached(4, &mut cache).len(), 2);
        assert!(cache.disk_error().is_some());
        assert_eq!(generate_trees_cached(5, &mut cache).len(), 3);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
