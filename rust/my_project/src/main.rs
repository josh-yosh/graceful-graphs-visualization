mod algorithms;
mod gui;

fn main() -> eframe::Result<()> {
    let trees = algorithms::generate_trees(5); // Generate 5 trees

    eframe::run_native(
        "Graph App",
        eframe::NativeOptions::default(),
        Box::new(move |_cc| {
            Ok(Box::new(gui::GraphApp::new(trees)))
    }),
    )
}
