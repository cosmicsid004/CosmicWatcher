use eframe::egui;
use egui_extras::{Column, TableBuilder};

struct Satellite {
    name: String,
    orbit_type: String,
    last_seen: String,
}

// holds whatever state the UI needs to read each frame.
struct TrackerApp {
    satellites: Vec<Satellite>,
    search_input: String,
    last_error: Option<String>,
    loading: bool,
    pending_receiver: Option<std::sync::mpsc::Receiver<Result<Satellite, String>>>,
    runtime: tokio::runtime::Runtime, // The runtime field holds a persistent tokio executor that lives as long as the app does
}

async fn fetch_satellite_by_name_async(name: String) -> Result<Satellite, String> {
    let url = format!(
        "https://celestrak.org/NORAD/elements/gp.php?NAME={}&FORMAT=TLE",
        name.replace(' ', "%20")
    );

    let body = reqwest::get(url)
        .await
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;

    let lines: Vec<&str> = body.lines().collect();
    if lines.len() < 3 {
        return Err("No matching satellite found".to_string());
    }

    Ok(Satellite {
        name: lines[0].trim().to_string(),
        orbit_type: "LEO".to_string(),
        last_seen: "just now".to_string(),
    })
}

impl eframe::App for TrackerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Top search panel.
        egui::Panel::top("search_panel").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.text_edit_singleline(&mut self.search_input);

                if ui.button("Add").clicked()
                    && !self.loading
                    && !self.search_input.trim().is_empty()
                {
                    let (tx, rx) = std::sync::mpsc::channel();

                    self.pending_receiver = Some(rx); // listning end 
                    self.loading = true;
                    self.last_error = None;

                    let name = self.search_input.clone();

                    self.runtime.spawn(async move {
                        let result = fetch_satellite_by_name_async(name).await;
                        let _ = tx.send(result); // put the result in the pipe once its fetched
                    });
                }

                if self.loading {
                    ui.label("Fetching...");
                }

                if let Some(err) = &self.last_error {
                    ui.colored_label(egui::Color32::RED, err);
                }
            });
        });

        // Non-blocking check for the background task.
        if let Some(rx) = &self.pending_receiver { // checks if something is arrived
            if let Ok(result) = rx.try_recv() {
                match result {
                    Ok(sat) => {
                        self.satellites.push(sat);
                        self.last_error = None;
                    }
                    Err(e) => {
                        self.last_error = Some(e);
                    }
                }

                self.loading = false;
                self.pending_receiver = None;
            } else {
                // Ask egui to call ui() again so we can poll the receiver.
                ui.ctx().request_repaint();
            }
        }

        // Central panel must come after the other panels.
        egui::CentralPanel::default().show(ui, |ui| {
            TableBuilder::new(ui)
                .column(Column::auto())
                .column(Column::auto())
                .column(Column::auto())
                .header(20.0, |mut header| {
                    header.col(|ui| {
                        ui.strong("Name");
                    });

                    header.col(|ui| {
                        ui.strong("Orbit Type");
                    });

                    header.col(|ui| {
                        ui.strong("Last Seen");
                    });
                })
                .body(|mut body| {
                    for sat in &self.satellites {
                        body.row(18.0, |mut row| {
                            row.col(|ui| {
                                ui.label(&sat.name);
                            });

                            row.col(|ui| {
                                ui.label(&sat.orbit_type);
                            });

                            row.col(|ui| {
                                ui.label(&sat.last_seen);
                            });
                        });
                    }
                });
        });
    }
}

fn main() -> eframe::Result<()> {
    let app = TrackerApp {
        satellites: vec![/* ... */],
        search_input: String::new(),
        last_error: None,
        loading: false,
        pending_receiver: None,
        runtime: tokio::runtime::Runtime::new().unwrap(),
    };

    eframe::run_native(
        "Satellite Conjunction Tracker",
        eframe::NativeOptions::default(),
        Box::new(|_cc| Ok(Box::new(app))),
    )
}
