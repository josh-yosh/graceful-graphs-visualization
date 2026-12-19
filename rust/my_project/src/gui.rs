use eframe::egui;
use petgraph::graph::UnGraph;


pub struct GraphApp {
    graphs: Vec<UnGraph<usize, usize>>,
    selected: usize,
}


impl GraphApp {
    pub fn new(graphs: Vec<UnGraph<usize, usize>>) -> Self {
        Self {
            graphs,
            selected: 0,
        }
    }
}


impl Default for GraphApp {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl eframe::App for GraphApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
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


fn draw_node(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    label: &str,
) {
    painter.circle_filled(
        center,
        radius,
        egui::Color32::from_rgb(60, 110, 180),
    );

    painter.circle_stroke(
        center,
        radius,
        egui::Stroke::new(2.0, egui::Color32::WHITE),
    );

    painter.text(
        center,
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(16.0),
        egui::Color32::WHITE,
    );
}

fn display_graph(
    ui: &mut egui::Ui,
    graph: &UnGraph<usize, usize>,
) {
    use petgraph::visit::EdgeRef;
    use std::collections::HashMap;

    let (response, painter) = ui.allocate_painter(ui.available_size(), egui::Sense::hover());

    let center = response.rect.center();
    let radius =(response.rect.width().min(response.rect.height()) / 2.0 - 30.0)
        .max(0.0);

    let mut positions = HashMap::new();

    for (i, node) in graph.node_indices().enumerate() {
        let angle =
            std::f32::consts::TAU * i as f32 / graph.node_count() as f32;

        positions.insert(
            node,
            center + egui::vec2(angle.cos(), angle.sin()) * radius,
        );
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
