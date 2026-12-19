use crate::algorithms::{count_trees, generate_trees};
use eframe::egui;
use petgraph::graph::UnGraph;

pub struct GraphApp {
    vertex_count: usize,
    total_trees: Option<u128>,
    graphs: Vec<UnGraph<usize, usize>>,
    selected: usize,
}

impl GraphApp {
    pub fn new(vertex_count: usize) -> Self {
        let vertex_count = vertex_count.clamp(1, 12);
        Self {
            vertex_count,
            total_trees: count_trees(vertex_count),
            graphs: generate_trees(vertex_count),
            selected: 0,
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
        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Vertices:");
                if ui.add(egui::DragValue::new(&mut self.vertex_count).range(1..=12))
                    .on_hover_text("Choose 1–12 vertices. Generating every tree becomes expensive at larger sizes.")
                    .changed()
                {
                    self.total_trees = count_trees(self.vertex_count);
                    self.graphs = generate_trees(self.vertex_count);
                    self.selected = 0;
                }
            });
            let total = self.total_trees.map_or_else(
                || "Count exceeds supported precision".to_owned(),
                |count| count.to_string(),
            );
            ui.label(format!("Total possible trees: {total}"))
                .on_hover_text("Exact count of unlabeled, unrooted tree shapes using Otter’s formula. Isomorphic trees count once.");
            ui.separator();

            if self.graphs.is_empty() {
                ui.label("No graphs generated.");
                return;
            }

            ui.horizontal(|ui| {
                if ui.button("Previous").clicked() {
                    self.selected = self.selected.saturating_sub(1);
                }

                ui.label(format!(
                    "Graph {} of {}",
                    self.selected + 1,
                    self.graphs.len(),
                ));

                if ui.button("Next").clicked() {
                    self.selected =
                        (self.selected + 1).min(self.graphs.len() - 1);
                }
            });

            display_graph(ui, &self.graphs[self.selected]);
        });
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

fn display_graph(ui: &mut egui::Ui, graph: &UnGraph<usize, usize>) {
    use petgraph::visit::EdgeRef;
    use std::collections::HashMap;

    let (response, painter) = ui.allocate_painter(ui.available_size(), egui::Sense::hover());

    let center = response.rect.center();
    let radius = (response.rect.width().min(response.rect.height()) / 2.0 - 30.0).max(0.0);

    let mut positions = HashMap::new();

    for (i, node) in graph.node_indices().enumerate() {
        let angle = std::f32::consts::TAU * i as f32 / graph.node_count() as f32;

        positions.insert(node, center + egui::vec2(angle.cos(), angle.sin()) * radius);
    }

    for edge in graph.edge_references() {
        painter.line_segment(
            [positions[&edge.source()], positions[&edge.target()]],
            egui::Stroke::new(2.0, egui::Color32::GRAY),
        );
    }

    for node in graph.node_indices() {
        draw_node(&painter, positions[&node], 20.0, &graph[node].to_string());
    }
}
