mod workspace;

use crate::algorithms::{
    TreeCache, TreeProgress, count_trees, generate_trees_cached_with_progress,
};
use eframe::egui;
use petgraph::graph::{NodeIndex, UnGraph};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

const MAX_VERTICES: usize = 20;

// Add future screens here, then provide their rendering in the dispatch below.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum AppTab {
    #[default]
    GeneratedTrees,
    LabelingWorkspace,
}

impl AppTab {
    const ALL: [Self; 2] = [Self::GeneratedTrees, Self::LabelingWorkspace];

    fn title(self) -> &'static str {
        match self {
            Self::GeneratedTrees => "Generated trees",
            Self::LabelingWorkspace => "Labeling workspace",
        }
    }
}

type GenerationResult = (TreeCache, Vec<UnGraph<usize, usize>>);

struct GenerationJob {
    result: mpsc::Receiver<GenerationResult>,
    progress: Arc<Mutex<TreeProgress>>,
}

pub struct GraphApp {
    active_tab: AppTab,
    workspace: workspace::LabelingWorkspace,
    vertex_count: usize,
    total_trees: Option<u128>,
    graphs: Vec<UnGraph<usize, usize>>,
    tree_cache: Option<TreeCache>,
    generation: Option<GenerationJob>,
    generation_error: Option<String>,
    selected: usize,
    selected_input: String,
}

impl GraphApp {
    pub fn new(vertex_count: usize) -> Self {
        let vertex_count = vertex_count.clamp(1, MAX_VERTICES);
        Self {
            active_tab: AppTab::default(),
            workspace: workspace::LabelingWorkspace::default(),
            vertex_count,
            total_trees: count_trees(vertex_count),
            graphs: Vec::new(),
            tree_cache: None,
            generation: None,
            generation_error: None,
            selected: 0,
            selected_input: "1".to_owned(),
        }
    }

    fn start_generation(&mut self) {
        let cache = self.tree_cache.take();
        let vertices = self.vertex_count;
        let progress = Arc::new(Mutex::new(TreeProgress::Loading));
        let worker_progress = Arc::clone(&progress);
        let (sender, result) = mpsc::channel();
        self.generation_error = None;
        self.generation = Some(GenerationJob { result, progress });

        std::thread::spawn(move || {
            let mut cache = cache.unwrap_or_else(|| {
                TreeCache::open_deferred(
                    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".cache/trees-v1.txt"),
                )
            });
            let mut last_update = Instant::now();
            let graphs = generate_trees_cached_with_progress(vertices, &mut cache, &mut |update| {
                let important = match &update {
                    TreeProgress::Generating {
                        completed, total, ..
                    } => *completed == 0 || completed == total,
                    _ => true,
                };
                if important || last_update.elapsed() >= Duration::from_millis(50) {
                    *worker_progress.lock().unwrap() = update;
                    last_update = Instant::now();
                }
            });
            let _ = sender.send((cache, graphs));
        });
    }

    fn poll_generation(&mut self) {
        let Some(job) = &self.generation else {
            return;
        };
        match job.result.try_recv() {
            Ok((cache, graphs)) => {
                self.tree_cache = Some(cache);
                self.graphs = graphs;
                self.selected = 0;
                self.selected_input = "1".to_owned();
                self.generation = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.generation = None;
                self.generation_error = Some("Tree computation stopped unexpectedly.".to_owned());
            }
        }
    }
}

impl Default for GraphApp {
    fn default() -> Self {
        Self::new(5)
    }
}

impl eframe::App for GraphApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_generation();
        if self.generation.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        if self.graphs.is_empty() && self.generation.is_none() && self.generation_error.is_none() {
            self.start_generation();
        }
        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                for tab in AppTab::ALL {
                    ui.selectable_value(&mut self.active_tab, tab, tab.title());
                }
            });
            ui.separator();
            match self.active_tab {
                AppTab::GeneratedTrees => self.generated_trees_ui(ui),
                AppTab::LabelingWorkspace => {
                    if self
                        .workspace
                        .ui(ui, &self.graphs, self.generation.is_some())
                    {
                        self.active_tab = AppTab::GeneratedTrees;
                    }
                }
            }
        });
    }
}

impl GraphApp {
    fn generated_trees_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
                ui.label("Vertices:");
                if ui.add_enabled(self.generation.is_none(), egui::DragValue::new(&mut self.vertex_count).range(1..=MAX_VERTICES))
                    .on_hover_text("Choose 1–20 vertices. Generating every tree becomes expensive at larger sizes.")
                    .changed()
                {
                    self.total_trees = count_trees(self.vertex_count);
                    self.start_generation();
                }
            });
        let total = self.total_trees.map_or_else(
            || "Count exceeds supported precision".to_owned(),
            |count| count.to_string(),
        );
        ui.label(format!("Total possible trees: {total}"))
                .on_hover_text("Exact count of unlabeled, unrooted tree shapes using Otter’s formula. Isomorphic trees count once.");
        ui.separator();

        if let Some(job) = &self.generation {
            let progress = job.progress.lock().unwrap().clone();
            match progress {
                TreeProgress::Generating {
                    vertices,
                    completed,
                    total,
                } => {
                    let fraction = completed as f32 / total.max(1) as f32;
                    ui.add(egui::ProgressBar::new(fraction).show_percentage().text(format!(
                            "Building {vertices}-vertex trees: {completed} / {total} attachments"
                        )));
                }
                phase => {
                    let message = match phase {
                        TreeProgress::Loading => "Loading cached trees…",
                        TreeProgress::Saving => "Saving tree cache…",
                        _ => "Sorting trees…",
                    };
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(message);
                    });
                }
            }
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            return;
        }

        if let Some(error) = &self.generation_error {
            ui.colored_label(ui.visuals().error_fg_color, error);
            if ui.button("Retry computation").clicked() {
                self.start_generation();
                return;
            }
        }

        if let Some(error) = self.tree_cache.as_ref().and_then(TreeCache::disk_error) {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }

        if self.graphs.is_empty() {
            ui.label("No graphs generated.");
            return;
        }

        ui.horizontal(|ui| {
            if ui.button("Previous").clicked() {
                self.selected = self.selected.saturating_sub(1);
                self.selected_input = (self.selected + 1).to_string();
            }

            ui.label("Graph");
            let input = ui.add(
                egui::TextEdit::singleline(&mut self.selected_input)
                    .desired_width(65.0)
                    .hint_text("Number"),
            );
            input
                .clone()
                .on_hover_text("Type a graph number to jump directly to that tree.");
            let graph_number = self
                .selected_input
                .trim()
                .parse::<usize>()
                .ok()
                .filter(|&number| (1..=self.graphs.len()).contains(&number));
            if input.changed() {
                if let Some(number) = graph_number {
                    self.selected = number - 1;
                }
            }
            ui.label(format!("of {}", self.graphs.len()));
            if graph_number.is_none() && !self.selected_input.is_empty() {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    format!("Enter 1–{}", self.graphs.len()),
                );
            }

            if ui.button("Next").clicked() {
                self.selected = (self.selected + 1).min(self.graphs.len() - 1);
                self.selected_input = (self.selected + 1).to_string();
            }
        });

        if ui.button("Copy tree to labeling workspace").clicked() {
            self.workspace
                .add(&self.graphs[self.selected], self.selected + 1);
            self.active_tab = AppTab::LabelingWorkspace;
        }
        display_graph(ui, &self.graphs[self.selected], false);
    }
}

fn draw_node(painter: &egui::Painter, center: egui::Pos2, radius: f32, label: &str) {
    painter.circle_filled(center, radius, egui::Color32::from_rgb(60, 110, 180));

    painter.circle_stroke(center, radius, egui::Stroke::new(2.0, egui::Color32::WHITE));

    painter.text(
        center,
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(16.0),
        egui::Color32::WHITE,
    );
}

fn display_graph(ui: &mut egui::Ui, graph: &UnGraph<usize, usize>, show_edge_values: bool) {
    use petgraph::visit::EdgeRef;

    let (response, painter) = ui.allocate_painter(ui.available_size(), egui::Sense::hover());

    let positions = tree_positions(graph, response.rect);

    for edge in graph.edge_references() {
        painter.line_segment(
            [positions[&edge.source()], positions[&edge.target()]],
            egui::Stroke::new(2.0, egui::Color32::GRAY),
        );
    }

    if show_edge_values {
        // Graceful edge values are the absolute differences of endpoint labels.
        // Draw badges after all edges so crossing lines cannot obscure the text.
        for edge in graph.edge_references() {
            let midpoint = positions[&edge.source()].lerp(positions[&edge.target()], 0.5);
            let value = graph[edge.source()].abs_diff(graph[edge.target()]);
            let text = painter.layout_no_wrap(
                value.to_string(),
                egui::FontId::proportional(14.0),
                ui.visuals().text_color(),
            );
            let badge = egui::Rect::from_center_size(midpoint, text.size() + egui::vec2(10.0, 6.0));
            painter.rect_filled(badge, 4.0, ui.visuals().panel_fill);
            painter.galley(
                midpoint - text.size() / 2.0,
                text,
                ui.visuals().text_color(),
            );
        }
    }

    for node in graph.node_indices() {
        draw_node(&painter, positions[&node], 20.0, &graph[node].to_string());
    }
}

fn tree_positions(
    graph: &UnGraph<usize, usize>,
    rect: egui::Rect,
) -> HashMap<NodeIndex, egui::Pos2> {
    let mut positions = HashMap::new();
    let Some(root) = graph
        .node_indices()
        .find(|&node| graph[node] == 0)
        .or_else(|| graph.node_indices().next())
    else {
        return positions;
    };

    // Discover layers and orient each edge away from the root.
    let mut order = vec![root];
    let mut depths = HashMap::from([(root, 0usize)]);
    let mut children: HashMap<NodeIndex, Vec<NodeIndex>> = HashMap::new();
    let mut cursor = 0;
    while cursor < order.len() {
        let node = order[cursor];
        let mut neighbors: Vec<_> = graph.neighbors(node).collect();
        neighbors.sort_unstable_by_key(|neighbor| neighbor.index());
        for neighbor in neighbors {
            if !depths.contains_key(&neighbor) {
                depths.insert(neighbor, depths[&node] + 1);
                children.entry(node).or_default().push(neighbor);
                order.push(neighbor);
            }
        }
        cursor += 1;
    }

    // Reserve horizontal space in proportion to each subtree's leaf count.
    let mut widths: HashMap<NodeIndex, usize> = HashMap::new();
    for &node in order.iter().rev() {
        let width = children
            .get(&node)
            .map(|branches| branches.iter().map(|child| widths[child]).sum::<usize>())
            .unwrap_or(1);
        widths.insert(node, width);
    }

    let margin = 30.0_f32.min(rect.width().min(rect.height()).max(0.0) / 2.0);
    let bounds = rect.shrink(margin);
    let max_depth = depths.values().copied().max().unwrap_or(0);
    let layer_height = bounds.height() / max_depth.max(1) as f32;
    let mut pending = vec![(root, bounds.left(), bounds.right())];

    while let Some((node, left, right)) = pending.pop() {
        positions.insert(
            node,
            egui::pos2(
                (left + right) / 2.0,
                bounds.bottom() - depths[&node] as f32 * layer_height,
            ),
        );

        if let Some(branches) = children.get(&node) {
            let mut offset = 0;
            for &child in branches {
                let child_left = left + (right - left) * offset as f32 / widths[&node] as f32;
                offset += widths[&child];
                let child_right = left + (right - left) * offset as f32 / widths[&node] as f32;
                pending.push((child, child_left, child_right));
            }
        }
    }

    positions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas() -> egui::Rect {
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 400.0))
    }

    #[test]
    fn path_is_vertical_with_evenly_spaced_layers() {
        let mut graph = UnGraph::<usize, usize>::new_undirected();
        let nodes: Vec<_> = (0..4).map(|label| graph.add_node(label)).collect();
        for pair in nodes.windows(2) {
            graph.add_edge(pair[0], pair[1], 1);
        }
        let positions = tree_positions(&graph, canvas());
        for &node in &nodes {
            assert_eq!(positions[&node].x, 300.0);
        }
        let gap = positions[&nodes[0]].y - positions[&nodes[1]].y;
        assert!(gap > 0.0);
        for pair in nodes.windows(2) {
            assert!((positions[&pair[0]].y - positions[&pair[1]].y - gap).abs() < 0.001);
        }
    }

    #[test]
    fn branches_split_and_single_children_align_with_their_parent() {
        let mut graph = UnGraph::<usize, usize>::new_undirected();
        let nodes: Vec<_> = (0..4).map(|label| graph.add_node(label)).collect();
        graph.add_edge(nodes[0], nodes[1], 1);
        graph.add_edge(nodes[0], nodes[2], 1);
        graph.add_edge(nodes[1], nodes[3], 1);
        let positions = tree_positions(&graph, canvas());
        assert!(positions[&nodes[1]].x < positions[&nodes[0]].x);
        assert!(positions[&nodes[2]].x > positions[&nodes[0]].x);
        assert_eq!(positions[&nodes[1]].y, positions[&nodes[2]].y);
        assert_eq!(positions[&nodes[1]].x, positions[&nodes[3]].x);
        assert!(positions[&nodes[3]].y < positions[&nodes[1]].y);
    }

    #[test]
    fn handles_empty_and_single_node_trees() {
        let mut graph = UnGraph::<usize, usize>::new_undirected();
        assert!(tree_positions(&graph, canvas()).is_empty());
        let root = graph.add_node(0);
        let positions = tree_positions(&graph, canvas());
        assert_eq!(positions[&root], egui::pos2(300.0, 370.0));
    }
}
