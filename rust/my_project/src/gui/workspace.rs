use eframe::egui;
use petgraph::graph::UnGraph;

struct TreeCopy {
    source_number: usize,
    original: UnGraph<usize, usize>,
    graph: UnGraph<usize, usize>,
}

#[derive(Default)]
pub(super) struct LabelingWorkspace {
    trees: Vec<TreeCopy>,
    selected: usize,
    source: usize,
}

impl LabelingWorkspace {
    pub(super) fn add(&mut self, graph: &UnGraph<usize, usize>, source_number: usize) {
        self.trees.push(TreeCopy {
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
        ui.heading("Labeling workspace");
        ui.label("Select generated trees and explore labels on independent copies.");
        ui.small("Copies stay here when you generate another set of trees. This workspace lasts for the current session.");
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

        egui::ComboBox::from_label("Working copy")
            .selected_text(self.copy_title(self.selected))
            .show_ui(ui, |ui| {
                for index in 0..self.trees.len() {
                    let title = self.copy_title(index);
                    ui.selectable_value(&mut self.selected, index, title);
                }
            });
        let mut remove = false;
        ui.horizontal(|ui| {
            if ui.button("Reset labels").clicked() {
                let tree = &mut self.trees[self.selected];
                tree.graph = tree.original.clone();
            }
            remove = ui.button("Remove copy").clicked();
        });
        if remove {
            self.trees.remove(self.selected);
            self.selected = self.selected.min(self.trees.len().saturating_sub(1));
            return browse;
        }

        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled(false, egui::Button::new("Find all graceful labelings"));
            ui.label("Coming later — no labelings computed.");
        });
        ui.collapsing("Edit vertex labels manually", |ui| {
            ui.label(
                "These are trial labels; graceful labeling validation is not implemented yet.",
            );
            let graph = &mut self.trees[self.selected].graph;
            let max = graph.node_count().saturating_sub(1);
            ui.horizontal_wrapped(|ui| {
                for node in graph.node_indices().collect::<Vec<_>>() {
                    ui.push_id(node.index(), |ui| {
                        ui.label(format!("Vertex {}", node.index()));
                        ui.add(egui::DragValue::new(&mut graph[node]).range(0..=max));
                    });
                }
            });
        });
        ui.small("Edge values = absolute difference between endpoint labels.");
        super::display_graph(ui, &self.trees[self.selected].graph, true);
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
