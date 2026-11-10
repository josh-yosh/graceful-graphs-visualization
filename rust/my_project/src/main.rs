use eframe::egui;

#[derive(Default)]
struct GraphApp {

}

impl eframe::App for GraphApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Hello, World!");
        });
    }
}


fn main() -> eframe::Result {
    eframe::run_native(
        "Graph App",
        Default::default(),
        Box::new(|_cc| Ok(Box::new(GraphApp::default()))),
    )
}
