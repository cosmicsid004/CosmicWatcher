// main

use eframe::egui;
use egui_extras::{Column, TableBuilder};

use CosmicWatcher::{ConjunctionAlert, Satellite, fetch_satellite_by_name_async};

pub struct TrackerApp {
    pub satellites: Vec<Satellite>,
    pub alerts: Vec<ConjunctionAlert>,
    pub search_input: String,
    pub last_error: Option<String>,
    pub loading: bool,
    pub pending_receiver: Option<std::sync::mpsc::Receiver<Result<Satellite, String>>>,

    // The runtime field holds a persistent tokio executor that lives as long as the app does
    pub runtime: tokio::runtime::Runtime,

    // we can't have window object so we have a variable cheecking if something is selected
    pub selected_satellite_index: Option<usize>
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
        if let Some(rx) = &self.pending_receiver {
            // checks if something is arrived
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

        // Side panel for alerts
        egui::Panel::left("alerts_panel").show(ui, |ui| {
            ui.heading("Conjection Alerts");

            let mut sorted_alerts: Vec<&ConjunctionAlert> = self.alerts.iter().collect();
            sorted_alerts.sort_by(|a, b| a.time_minutes.partial_cmp(&b.time_minutes).unwrap());

            for alert in sorted_alerts {
                ui.label(format!(
                    "{} <-> {}\n{:.1} km at t = {:.1} min",
                    alert.sat_a, alert.sat_b, alert.closest_distance_km, alert.time_minutes
                ));
                ui.separator();
            }
        });

        // Detail view bottom strip
        egui::Panel::bottom("detail_panel").show(ui, |ui| {
            if let Some(index) = self.selected_satellite_index {
                if let Some(sat) = self.satellites.get(index) {
                    ui.heading(format!("Details: {}", sat.name));
                    ui.label(format!("Orbit Type: {}", sat.orbit_type));
                    ui.label(format!("Last Seen: {}", sat.last_seen));

                    ui.label("Status: Predicted"); // hardcoded for now 
                }
            } else {
                ui.label("Select a satellite to see details.");
            }
        });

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
                    for (index, sat) in self.satellites.iter().enumerate() {
                        body.row(18.0, |mut row| {
                            row.col(|ui| {
                                if ui.selectable_label(self.selected_satellite_index == Some(index), &sat.name).clicked() {
                                    self.selected_satellite_index = Some(index);
                                }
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
        alerts: vec![
            ConjunctionAlert {
                sat_a: "ISS".to_string(),
                sat_b: "NOAA 20".to_string(),
                closest_distance_km: 4.2,
                time_minutes: 300.0,
            },
            ConjunctionAlert {
                sat_a: "ISS".to_string(),
                sat_b: "HUBBLE".to_string(),
                closest_distance_km: 45.0,
                time_minutes: 60.0,
            },
            ConjunctionAlert {
                sat_a: "NOAA 20".to_string(),
                sat_b: "STARLINK-1".to_string(),
                closest_distance_km: 12.0,
                time_minutes: 900.0,
            },
        ],
        search_input: String::new(),
        last_error: None,
        loading: false,
        pending_receiver: None,
        runtime: tokio::runtime::Runtime::new().unwrap(),
        selected_satellite_index: None
    };

    eframe::run_native(
        "Satellite Conjunction Tracker",
        eframe::NativeOptions::default(),
        Box::new(|_cc| Ok(Box::new(app))),
    )
}
