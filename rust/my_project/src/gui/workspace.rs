use crate::algorithms::{SpineAndLegs, find_spine_and_legs};
use eframe::egui;
use petgraph::graph::{NodeIndex, UnGraph};
use std::collections::HashMap;

struct TreeCopy {
    viewport: super::GraphViewport,
    labels: HashMap<NodeIndex, String>,
    structure: Option<SpineAndLegs>,
    source_number: usize,
    original: UnGraph<usize, usize>,
    graph: UnGraph<usize, usize>,
}

#[derive(Default)]
pub(super) struct LabelingWorkspace {
    trees: Vec<TreeCopy>,
    selected: usize,
    source: usize,
    spine_layout: bool,
}

impl LabelingWorkspace {
    pub(super) fn add(&mut self, graph: &UnGraph<usize, usize>, source_number: usize) {
        self.trees.push(TreeCopy {
            viewport: super::GraphViewport::default(),
            labels: graph
                .node_indices()
                .map(|node| (node, String::new()))
                .collect(),
            structure: find_spine_and_legs(graph),
            source_number,
            original: graph.clone(),
            graph: graph.clone(),
        });
        self.selected = self.trees.len() - 1;
    }

    /// Returns true when the user wants to browse generated trees.
    pub(super) fn ui(
        &mut self,
        ui: &mut egui::Ui,
        generated: &[UnGraph<usize, usize>],
        generating: bool,
    ) -> bool {
        let mut browse = false;
        let sidebar_width = (ui.available_width() * 0.3).clamp(180.0, 280.0);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(sidebar_width, ui.available_height()),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("workspace_controls")
                        .show(ui, |ui| {
                            ui.set_max_width(sidebar_width);
                            browse = self.controls_ui(ui, generated, generating);
                        });
                },
            );
            ui.separator();
            ui.allocate_ui_with_layout(
                ui.available_size(),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    if self.trees.is_empty() {
                        ui.centered_and_justified(|ui| {
                            ui.label("Add a tree copy to begin.");
                        });
                        return;
                    }
                    let (status_rect, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 55.0),
                        egui::Sense::hover(),
                    );
                    let tree = &mut self.trees[self.selected];
                    ui.push_id(self.selected, |ui| {
                        super::display_graph(
                            ui,
                            &mut tree.graph,
                            true,
                            tree.structure.as_ref(),
                            Some(&mut tree.labels),
                            self.spine_layout,
                            Some(&mut tree.viewport),
                        );
                    });
                    let missing = tree
                        .labels
                        .values()
                        .filter(|text| text.trim().is_empty())
                        .count();
                    let status = if tree
                        .labels
                        .values()
                        .any(|text| text.trim().parse::<usize>().is_err())
                    {
                        Err("Enter a nonnegative whole number in every node.")
                    } else {
                        crate::algorithms::validate_graceful_labeling(&tree.graph)
                    };
                    let (message, color) = if missing > 0 {
                        (
                            format!("Incomplete labeling · {missing} unlabeled vertices"),
                            ui.visuals().text_color(),
                        )
                    } else {
                        match status {
                            Ok(()) => ("✓ Graceful labeling".to_owned(), super::LEG_COLOR),
                            Err(reason) => {
                                (format!("Not graceful: {reason}"), super::DUPLICATE_COLOR)
                            }
                        }
                    };
                    let galley = ui.painter().layout(
                        message,
                        egui::FontId::proportional(14.0),
                        color,
                        status_rect.width(),
                    );
                    ui.painter().galley(status_rect.min, galley, color);
                },
            );
        });
        browse
    }

    fn controls_ui(
        &mut self,
        ui: &mut egui::Ui,
        generated: &[UnGraph<usize, usize>],
        generating: bool,
    ) -> bool {
        ui.heading("Labeling workspace");
        ui.small("Independent copies · saved for this session.");
        let browse = ui.button("Browse generated trees").clicked();
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if generating {
                ui.spinner();
                ui.label("Generating trees… Your existing copies are ready to use.");
            } else if generated.is_empty() {
                ui.label("Generate trees first to add a copy.");
            } else {
                self.source = self.source.min(generated.len() - 1);
                ui.label("Generated tree:");
                let mut number = self.source + 1;
                ui.add(egui::DragValue::new(&mut number).range(1..=generated.len()));
                self.source = number - 1;
                ui.label(format!("of {}", generated.len()));
                if ui.button("Add copy").clicked() {
                    self.add(&generated[self.source], self.source + 1);
                }
            }
        });
        ui.separator();
        if self.trees.is_empty() {
            ui.heading("No trees selected yet");
            ui.label(
                "Browse the generated trees and copy one here, or choose a tree number above.",
            );
            ui.label("Future results will show all graceful labelings for each selected tree.");
            return browse;
        }

        egui::ComboBox::from_id_salt("working_copy")
            .width(ui.available_width().min(245.0))
            .selected_text(self.copy_title(self.selected))
            .show_ui(ui, |ui| {
                for index in 0..self.trees.len() {
                    let title = self.copy_title(index);
                    ui.selectable_value(&mut self.selected, index, title);
                }
            });
        let mut remove = false;
        ui.horizontal(|ui| {
            if ui.button("Clear labels").clicked() {
                let tree = &mut self.trees[self.selected];
                tree.graph = tree.original.clone();
                tree.labels = tree
                    .graph
                    .node_indices()
                    .map(|node| (node, String::new()))
                    .collect();
            }
            remove = ui.button("Remove copy").clicked();
        });
        if remove {
            self.trees.remove(self.selected);
            self.selected = self.selected.min(self.trees.len().saturating_sub(1));
            return browse;
        }

        ui.collapsing("Spine and legs", |ui| {
            let vertex_names = |nodes: &[petgraph::graph::NodeIndex]| {
                nodes
                    .iter()
                    .map(|node| node.index().to_string())
                    .collect::<Vec<_>>()
                    .join(" → ")
            };
            if let Some(structure) = &self.trees[self.selected].structure {
                ui.label("Vertex numbers identify vertices, independent of their editable labels.");
                ui.label(format!(
                    "Spine (longest path): {}",
                    vertex_names(&structure.spine)
                ));
                for (index, leg) in structure.legs.iter().enumerate() {
                    ui.label(format!(
                        "Leg {} · attaches at vertex {} · vertices: {}",
                        index + 1,
                        leg.attachment.index(),
                        leg.vertices
                            .iter()
                            .map(|node| node.index().to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                if structure.legs.is_empty() {
                    ui.label("No legs — all vertices are on the spine.");
                }
            } else {
                ui.label("Spine analysis requires a nonempty tree.");
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.spine_layout, false, "Original");
            ui.selectable_value(&mut self.spine_layout, true, "Spine layout");
        });
        let camera = &mut self.trees[self.selected].viewport;
        ui.horizontal(|ui| {
            if ui.button("−").clicked() {
                camera.zoom_at(1.0 / 1.25, egui::Vec2::ZERO);
            }
            ui.label(format!("{:.0}%", camera.zoom * 100.0));
            if ui.button("+").clicked() {
                camera.zoom_at(1.25, egui::Vec2::ZERO);
            }
            if ui.button("Fit view").clicked() {
                *camera = super::GraphViewport::default();
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled(false, egui::Button::new("Find all graceful labelings"));
            ui.label("Coming later — no labelings computed.");
        });
        browse
    }

    fn copy_title(&self, index: usize) -> String {
        let tree = &self.trees[index];
        format!(
            "Copy {} · Tree {} · {} vertices",
            index + 1,
            tree.source_number,
            tree.graph.node_count()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_start_unset_and_keep_separate_labels_and_viewports() {
        let mut source = UnGraph::new_undirected();
        let a = source.add_node(0);
        let b = source.add_node(1);
        source.add_edge(a, b, 1);
        let mut workspace = LabelingWorkspace::default();
        workspace.add(&source, 1);
        workspace.add(&source, 1);
        assert!(
            workspace
                .trees
                .iter()
                .all(|tree| tree.labels.values().all(String::is_empty))
        );
        workspace.trees[0].labels.insert(a, "0".to_owned());
        workspace.trees[0].viewport.zoom = 2.0;
        assert_eq!(workspace.trees[0].labels[&a].parse::<usize>(), Ok(0));
        assert!(workspace.trees[0].labels[&b].parse::<usize>().is_err());
        assert!(workspace.trees[1].labels[&a].is_empty());
        assert_eq!(workspace.trees[1].viewport.zoom, 1.0);
        assert_eq!(source[b], 1);
    }

    #[test]
    fn copies_are_independent_of_source_and_each_other() {
        let mut source = UnGraph::new_undirected();
        let node = source.add_node(0);
        let mut workspace = LabelingWorkspace::default();
        workspace.add(&source, 1);
        workspace.add(&source, 1);
        workspace.trees[0].graph[node] = 7;
        assert_eq!(source[node], 0);
        assert_eq!(workspace.trees[1].graph[node], 0);
        assert_eq!(workspace.trees[0].original[node], 0);
        assert_eq!(workspace.selected, 1);
    }
}
