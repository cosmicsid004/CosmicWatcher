// use eframe::egui;
// use egui_extras::{Column, TableBuilder};

// struct Satellite {
//     name: String,
//     orbit_type: String,
//     last_seen: String,
// }

// // holds whatever state the UI needs to read each frame.
// struct TrackerApp {
//     satellites: Vec<Satellite>,
//     search_input: String,
//     last_error: Option<String>,
//     loading: bool,
//     pending_receiver: Option<std::sync::mpsc::Receiver<Result<Satellite, String>>>,
//     runtime: tokio::runtime::Runtime, // The runtime field holds a persistent tokio executor that lives as long as the app does
// }

// impl eframe::App for TrackerApp {
//     // calls to draw application.
//     fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {

//         egui::CentralPanel::default().show(ui, |ui| { // "Give it ui, and it'll execute this code." (Closure)

//             TableBuilder::new(ui)
//                 // Creates a column whose width is automatically determined.
//                 .column(Column::auto())
//                 .column(Column::auto())
//                 .column(Column::auto())
//                 .header(20.0, |mut header| {
//                     header.col(|ui| { ui.strong("Name"); });
//                     header.col(|ui| { ui.strong("Orbit Type"); });
//                     header.col(|ui| { ui.strong("Last Seen"); });
//                 })

//                 .body(|mut body| {
//                     for sat in &self.satellites {
//                         body.row(18.0, |mut row| {
//                             row.col(|ui| { ui.label(&sat.name); });
//                             row.col(|ui| { ui.label(&sat.orbit_type); });
//                             row.col(|ui| { ui.label(&sat.last_seen); });
//                         });
//                     }
//                 });
//         });
//     }
// }

// fn main() -> eframe::Result<()> {
//     let app = TrackerApp {
//         satellites: vec![
//             Satellite {
//                 name: "ISS (ZARYA)".to_string(),
//                 orbit_type: "LEO".to_string(),
//                 last_seen: "2026-09-05".to_string(),
//             },
//             Satellite {
//                 name: "NOAA 20 (JPSS-1)".to_string(),
//                 orbit_type: "LEO".to_string(),
//                 last_seen: "2026-09-05".to_string(),
//             },
//         ],
//     };

//     eframe::run_native(
//         "Satellite Conjunction Tracker",
//         eframe::NativeOptions::default(),
//         Box::new(|_cc| Ok(Box::new(app))),
//     )
// }

fn main() {
    
}