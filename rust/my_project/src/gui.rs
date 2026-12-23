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
        display_graph(
            ui,
            &mut self.graphs[self.selected],
            false,
            None,
            None,
            false,
            None,
        );
    }
}

const SPINE_COLOR: egui::Color32 = egui::Color32::from_rgb(45, 100, 190);
const LEG_COLOR: egui::Color32 = egui::Color32::from_rgb(25, 130, 95);
const DUPLICATE_COLOR: egui::Color32 = egui::Color32::from_rgb(220, 65, 65);

fn draw_node(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    label: &str,
    color: egui::Color32,
) {
    painter.circle_filled(center, radius, color);

    painter.circle_stroke(center, radius, egui::Stroke::new(2.0, egui::Color32::WHITE));

    painter.text(
        center,
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(16.0),
        egui::Color32::WHITE,
    );
}

#[derive(Clone, Debug)]
struct GraphViewport {
    zoom: f32,
    pan: egui::Vec2,
}

impl Default for GraphViewport {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
        }
    }
}

impl GraphViewport {
    fn zoom_at(&mut self, factor: f32, anchor: egui::Vec2) {
        let next = (self.zoom * factor).clamp(0.25, 8.0);
        self.pan = anchor - (anchor - self.pan) * (next / self.zoom);
        self.zoom = next;
    }
}

fn display_graph(
    ui: &mut egui::Ui,
    graph: &mut UnGraph<usize, usize>,
    show_edge_values: bool,
    structure: Option<&crate::algorithms::SpineAndLegs>,
    mut editors: Option<&mut HashMap<NodeIndex, String>>,
    spine_layout: bool,
    viewport: Option<&mut GraphViewport>,
) {
    use petgraph::visit::EdgeRef;

    let interactive = viewport.is_some();
    let (response, painter) = ui.allocate_painter(
        ui.available_size(),
        if interactive {
            egui::Sense::drag()
        } else {
            egui::Sense::hover()
        },
    );
    ui.set_clip_rect(ui.clip_rect().intersect(response.rect));

    let mut positions = if spine_layout {
        structure
            .map(|parts| spine_positions(graph, parts, response.rect))
            .unwrap_or_else(|| tree_positions(graph, response.rect))
    } else {
        tree_positions(graph, response.rect)
    };

    if let Some(viewport) = viewport {
        if response.dragged() {
            viewport.pan += ui.input(|input| input.pointer.delta());
        }
        if let Some(pointer) = ui
            .input(|input| input.pointer.hover_pos())
            .filter(|pos| response.rect.contains(*pos))
        {
            let factor =
                ui.input(|input| input.zoom_delta() * (input.smooth_scroll_delta.y * 0.003).exp());
            viewport.zoom_at(factor, pointer - response.rect.center());
        }
        for position in positions.values_mut() {
            *position = response.rect.center()
                + (*position - response.rect.center()) * viewport.zoom
                + viewport.pan;
        }
    }
    // Text buffers are authoritative: blank or invalid labels have no edge value.
    let values: HashMap<_, _> = graph
        .node_indices()
        .map(|node| {
            let value = if let Some(labels) = editors.as_deref() {
                labels
                    .get(&node)
                    .and_then(|text| text.trim().parse::<usize>().ok())
            } else {
                Some(graph[node])
            };
            (node, value)
        })
        .collect();
    let edge_value = |a, b| values[&a].zip(values[&b]).map(|(a, b)| a.abs_diff(b));
    let mut edge_counts = HashMap::new();
    if show_edge_values {
        for edge in graph.edge_references() {
            if let Some(value) = edge_value(edge.source(), edge.target()) {
                *edge_counts.entry(value).or_insert(0usize) += 1;
            }
        }
    }
    let is_spine = |node| structure.is_some_and(|parts| parts.spine.contains(&node));
    let duplicate_color = DUPLICATE_COLOR;
    for edge in graph.edge_references() {
        let value = edge_value(edge.source(), edge.target());
        let duplicate = value
            .and_then(|v| edge_counts.get(&v))
            .is_some_and(|count| *count > 1);
        let endpoints = [positions[&edge.source()], positions[&edge.target()]];
        // A red outline preserves the structural color even for duplicate values.
        if duplicate {
            painter.line_segment(endpoints, egui::Stroke::new(8.0, duplicate_color));
        }
        let color = if structure.is_some() {
            if is_spine(edge.source()) && is_spine(edge.target()) {
                SPINE_COLOR
            } else {
                LEG_COLOR
            }
        } else {
            egui::Color32::GRAY
        };
        painter.line_segment(endpoints, egui::Stroke::new(3.0, color));
    }

    if show_edge_values {
        // Graceful edge values are the absolute differences of endpoint labels.
        // Draw badges after all edges so crossing lines cannot obscure the text.
        for edge in graph.edge_references() {
            let midpoint = positions[&edge.source()].lerp(positions[&edge.target()], 0.5);
            let Some(value) = edge_value(edge.source(), edge.target()) else {
                continue;
            };
            let duplicate = edge_counts[&value] > 1;
            let text_color = if duplicate {
                egui::Color32::WHITE
            } else {
                ui.visuals().text_color()
            };
            let text = painter.layout_no_wrap(
                if duplicate {
                    format!("{value} !")
                } else {
                    value.to_string()
                },
                egui::FontId::proportional(14.0),
                text_color,
            );
            let badge = egui::Rect::from_center_size(midpoint, text.size() + egui::vec2(10.0, 6.0));
            painter.rect_filled(
                badge,
                4.0,
                if duplicate {
                    duplicate_color
                } else {
                    ui.visuals().panel_fill
                },
            );
            painter.galley(midpoint - text.size() / 2.0, text, text_color);
        }
    }

    for node in graph.node_indices() {
        let color = if structure.is_some() {
            if is_spine(node) {
                SPINE_COLOR
            } else {
                LEG_COLOR
            }
        } else {
            egui::Color32::from_rgb(60, 110, 180)
        };
        if let Some(editors) = editors.as_deref_mut() {
            let text = editors
                .entry(node)
                .or_insert_with(|| graph[node].to_string());
            let rect = egui::Rect::from_center_size(positions[&node], egui::vec2(48.0, 30.0));
            if !rect.expand(4.0).intersects(ui.clip_rect()) {
                continue;
            }
            painter.rect_filled(rect.expand(3.0), 5.0, color);
            let response = ui.put(
                rect,
                egui::TextEdit::singleline(text)
                    .id(ui.scope_id().with(("node_label", node.index())))
                    .align(egui::Align2::CENTER_CENTER)
                    .hint_text("—")
                    .desired_width(48.0),
            );
            response.clone().on_hover_text(format!(
                "Vertex {} · enter a label from 0 to {}",
                node.index(),
                graph.edge_count()
            ));
            if response.changed() {
                if let Ok(value) = text.trim().parse::<usize>() {
                    graph[node] = value;
                }
                ui.ctx().request_repaint();
            }
            if !text.trim().is_empty() && text.trim().parse::<usize>().is_err() {
                painter.rect_stroke(
                    rect.expand(3.0),
                    5.0,
                    egui::Stroke::new(2.0, DUPLICATE_COLOR),
                    egui::StrokeKind::Outside,
                );
            }
        } else {
            draw_node(
                &painter,
                positions[&node],
                20.0,
                &graph[node].to_string(),
                color,
            );
        }
    }
}

fn tree_positions(
    graph: &UnGraph<usize, usize>,
    rect: egui::Rect,
) -> HashMap<NodeIndex, egui::Pos2> {
    let mut positions = HashMap::new();
    // Layout depends on vertex identity so typing labels never moves the fields.
    let Some(root) = graph.node_indices().next() else {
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

/// Places the diameter horizontally; each off-spine subtree keeps its branching structure.
fn spine_positions(
    graph: &UnGraph<usize, usize>,
    parts: &crate::algorithms::SpineAndLegs,
    rect: egui::Rect,
) -> HashMap<NodeIndex, egui::Pos2> {
    let mut positions = HashMap::new();
    if parts.spine.is_empty() {
        return positions;
    }
    let margin = 35.0_f32.min(rect.width().min(rect.height()).max(0.0) / 2.0);
    let bounds = rect.shrink(margin);
    let cell = bounds.width() / parts.spine.len() as f32;
    let mid = bounds.center().y;
    for (index, &node) in parts.spine.iter().enumerate() {
        positions.insert(
            node,
            egui::pos2(bounds.left() + cell * (index as f32 + 0.5), mid),
        );
    }
    let mut max_depth = 1;
    let mut branches = Vec::new();
    for leg in &parts.legs {
        let root = leg.vertices[0];
        let mut order = vec![root];
        let mut depths = HashMap::from([(root, 1usize)]);
        let mut children: HashMap<NodeIndex, Vec<NodeIndex>> = HashMap::new();
        let mut cursor = 0;
        while cursor < order.len() {
            let node = order[cursor];
            let mut neighbors: Vec<_> = graph
                .neighbors(node)
                .filter(|n| leg.vertices.contains(n) && !depths.contains_key(n))
                .collect();
            neighbors.sort_unstable_by_key(|n| n.index());
            for child in neighbors {
                let depth = depths[&node] + 1;
                max_depth = max_depth.max(depth);
                depths.insert(child, depth);
                children.entry(node).or_default().push(child);
                order.push(child);
            }
            cursor += 1;
        }
        let mut widths = HashMap::new();
        for &node in order.iter().rev() {
            let width = children
                .get(&node)
                .map(|list| list.iter().map(|child| widths[child]).sum::<usize>())
                .unwrap_or(1);
            widths.insert(node, width);
        }
        branches.push((leg.attachment, root, depths, children, widths));
    }
    let step_y = bounds.height() / (2.0 * max_depth as f32);
    for &attachment in &parts.spine {
        let attached: Vec<_> = branches
            .iter()
            .filter(|branch| branch.0 == attachment)
            .collect();
        for (index, branch) in attached.iter().enumerate() {
            let (_, root, depths, children, widths) = branch;
            let side = index % 2;
            let count = (attached.len() + 1 - side) / 2;
            let slot = cell * 0.9 / count as f32;
            let left = positions[&attachment].x - cell * 0.45 + (index / 2) as f32 * slot;
            let mut pending = vec![(*root, left, left + slot)];
            while let Some((node, left, right)) = pending.pop() {
                positions.insert(
                    node,
                    egui::pos2(
                        (left + right) / 2.0,
                        mid + if side == 0 { -1.0 } else { 1.0 } * depths[&node] as f32 * step_y,
                    ),
                );
                let mut offset = 0;
                if let Some(list) = children.get(&node) {
                    for &child in list {
                        let child_left =
                            left + (right - left) * offset as f32 / widths[&node] as f32;
                        offset += widths[&child];
                        let child_right =
                            left + (right - left) * offset as f32 / widths[&node] as f32;
                        pending.push((child, child_left, child_right));
                    }
                }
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
    fn zoom_keeps_the_pointer_anchor_fixed_and_obeys_limits() {
        let mut camera = GraphViewport {
            zoom: 1.0,
            pan: egui::vec2(10.0, -20.0),
        };
        let anchor = egui::vec2(100.0, 50.0);
        let world = (anchor - camera.pan) / camera.zoom;
        camera.zoom_at(2.0, anchor);
        assert_eq!(world * camera.zoom + camera.pan, anchor);
        camera.zoom_at(1000.0, anchor);
        assert_eq!(camera.zoom, 8.0);
        assert_eq!(world * camera.zoom + camera.pan, anchor);
        camera.zoom_at(0.00001, anchor);
        assert_eq!(camera.zoom, 0.25);
        assert_eq!(world * camera.zoom + camera.pan, anchor);
    }

    #[test]
    fn spine_layout_is_horizontal_and_covers_branched_legs() {
        let mut graph = UnGraph::new_undirected();
        let nodes: Vec<_> = (0..12).map(|n| graph.add_node(n)).collect();
        for (a, b) in [
            (0, 1),
            (1, 2),
            (2, 3),
            (3, 4),
            (4, 5),
            (5, 6),
            (3, 7),
            (7, 8),
            (7, 9),
            (3, 10),
            (3, 11),
        ] {
            graph.add_edge(nodes[a], nodes[b], 0);
        }
        let parts = crate::algorithms::find_spine_and_legs(&graph).unwrap();
        let positions = spine_positions(&graph, &parts, canvas());
        assert_eq!(positions.len(), graph.node_count());
        for pair in parts.spine.windows(2) {
            assert_eq!(positions[&pair[0]].y, canvas().center().y);
            assert!(positions[&pair[0]].x < positions[&pair[1]].x);
        }
        for leg in &parts.legs {
            for node in &leg.vertices {
                assert_ne!(positions[node].y, canvas().center().y);
            }
        }
        for position in positions.values() {
            assert!(canvas().contains(*position));
        }
        for node in graph.node_indices() {
            graph[node] = 0;
        }
        assert_eq!(spine_positions(&graph, &parts, canvas()), positions);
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
