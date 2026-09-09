use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions::default();
    let mut satellite_count = 0;

    eframe::run_ui_native("Satellite Conjunction Tracker", options, move |ctx, _frame| {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.label("Hello, Satellite Tracker!");
            ui.label(format!("Tracking {} Satellite currently", satellite_count));

            if ui.button("Fetch").clicked() {
                satellite_count += 1;
            }
        });
    })
}