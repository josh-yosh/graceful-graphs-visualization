mod algorithms;
mod gui;

fn main() -> eframe::Result<()> {
    eframe::run_native(
        "Graph App",
        eframe::NativeOptions::default(),
        Box::new(move |_cc| Ok(Box::new(gui::GraphApp::default()))),
    )
}
