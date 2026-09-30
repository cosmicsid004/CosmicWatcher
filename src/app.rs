use crate::apis::fetch_satellite_with_retry;
use crate::ground_track::{self};
use crate::models::{ConjunctionAlert, Satellite, ScreeningResult, GroundStationSettings, ScreeningThresholds};
use crate::physics::{get_orbital_altitude, screen_pair};
use crate::storage::{self, AppData};
use eframe::egui::{self};
use egui_extras::{Column, TableBuilder};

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
    pub selected_satellite_index: Option<usize>,

    pub pending_screening_receiver:
        Option<std::sync::mpsc::Receiver<Result<ScreeningResult, String>>>,

    // to show progress while screening
    pub screening_in_progress: bool,

    // to suto refresh
    pub last_refresh_time: f64,

    // stores 'now' form when data last updated
    pub last_successful_screening: Option<f64>,

    // to show failed pairs while screening
    pub failed_pairs: Vec<String>,

    // seperate error field for screening
    pub screening_error: Option<String>,

    // channels to check for background updates
    pub update_tx: std::sync::mpsc::Sender<Result<Satellite, String>>,
    pub update_rx: std::sync::mpsc::Receiver<Result<Satellite, String>>,

    // timer for background computation
    pub last_update_check_time: f64,

    // ground Station
    pub user_lat: String,
    pub user_lon: String,
    pub upcoming_passes: Vec<crate::ground_track::PassEvent>,
    pub thresholds: ScreeningThresholds,
}

impl TrackerApp {

    // packages everything into AppData, and saves it so that the state can be restoed later
    fn persist (&self) {
        let ground_station = match (self.user_lat.parse::<f64>(), self.user_lon.parse::<f64>()) {
            (Ok(lat_deg), Ok(lon_deg)) => Some(GroundStationSettings { lat_deg, lon_deg}),
            _ => None,
        };

        storage::save_app_data(&AppData { 
            norad_ids: self.satellites.iter().map(|s| s.norad_id).collect(), 
            ground_station, 
            thresholds: self.thresholds.clone(),
        });
    }

    fn start_screening(&mut self) {
        if self.satellites.len() < 2 || self.screening_in_progress {
            return;
        }

        self.screening_in_progress = true;

        // communication channel between threads/tasks
        let (tx, rx) = std::sync::mpsc::channel();

        // Store the receiver so the app can check for the result later
        self.pending_screening_receiver = Some(rx);

        // snapshotting the satellite in a variable
        let satellite_snapshot = self.satellites.clone();
        let thresholds = self.thresholds.clone();

        // spawn is like giving Tokio a task that can pause and let others work.
        // spawn_blocking is for a task that will keep the CPU busy, like calculating thousands of satellite positions.
        // we are using spawn_blocking as it a CPU heavy task
        self.runtime.spawn_blocking(move || {
            use rayon::prelude::*;

            let simulation_start = chrono::Utc::now();

            // list of all unique pairs
            let mut pairs = Vec::new();
            for i in 0..satellite_snapshot.len() {
                for j in (i + 1)..satellite_snapshot.len() {
                    pairs.push((i, j));
                }
            }

            // processing all pairs simultaneously acreoss all CPU cores
            let processed_results: Vec<_> = pairs
                .par_iter()
                .map(|&(i, j)| {
                    let sat_a = &satellite_snapshot[i];
                    let sat_b = &satellite_snapshot[j];

                    (
                        sat_a.name.clone(),
                        sat_b.name.clone(),
                        screen_pair(sat_a, sat_b, simulation_start, &thresholds),
                    )
                })
                .collect();

            // gather all parallel results back into one final vactor
            let mut all_alerts = Vec::new();
            let mut failed_pairs = Vec::new();

            for (name_a, name_b, result) in processed_results {
                match result {
                    Ok(mut pair_alerts) => all_alerts.append(&mut pair_alerts),
                    Err(e) => {
                        failed_pairs.push(format!("{} <-> {}: {}", name_a, name_b, e));
                    }
                }
            }

            let _ = tx.send(Ok(ScreeningResult {
                alerts: all_alerts,
                failed_pairs,
            }));
        });
    }

    fn render_satellite_details(ui: &mut egui::Ui, sat: &Satellite) {
        // getting derived attributes
        let (perigee, apogee) = get_orbital_altitude(&sat.elements);
        let period = 1440.0 / sat.elements.mean_motion;
        let age = sat.data_age_days();

        // handling optional fields
        let int_designator = sat
            .elements
            .international_designator
            .as_deref()
            .unwrap_or("N/A");

        ui.horizontal(|ui| {
            // identity and health
            ui.vertical(|ui| {
                ui.small("IDENTITY");
                ui.add_space(2.0);
                ui.heading(&sat.name);
                ui.label(format!("NORAD ID: {}", sat.norad_id));
                ui.label(format!("Int'l Desig: {}", int_designator));

                ui.add_space(2.0);

                ui.small("DATA HEALTH");
                ui.add_space(2.0);
                if sat.is_stale() {
                    ui.colored_label(egui::Color32::RED, format!("Stale ({:.1} days)", age));
                } else if age > 1.5 {
                    ui.colored_label(egui::Color32::YELLOW, format!("Aging ({:.1} days)", age));
                } else {
                    ui.colored_label(egui::Color32::GREEN, format!("Fresh ({:.1} days)", age));
                }
            });

            ui.add_space(40.0);

            // Geometry (Keplerian Elements)
            ui.vertical(|ui| {
                ui.small("ORBITAL GEOMETRY");
                ui.add_space(2.0);
                ui.label(format!("Inclination: {:.4}", sat.elements.inclination));
                ui.label(format!("Eccentricity: {:.6}", sat.elements.eccentricity));
                ui.label(format!("RAAN: {:.4}°", sat.elements.right_ascension));
                ui.label(format!(
                    "Arg of Perigee: {:.4}",
                    sat.elements.argument_of_perigee
                ));
                ui.label(format!("Mean Anomaly: {:.4}°", sat.elements.mean_anomaly));
            });

            ui.add_space(40.0);

            // FLIGHT DYNAMICS
            ui.vertical(|ui| {
                ui.small("FLIGHT DYNAMICS");
                ui.add_space(2.0);
                ui.label(format!("Apogee: {:.0} km", apogee));
                ui.label(format!("Perigee: {:.0} km", perigee));
                ui.label(format!("Period: {:.1} min", period));
                ui.label(format!(
                    "Mean Motion: {:.2} rev/day",
                    sat.elements.mean_motion
                ));
            });

            ui.add_space(40.0);

            // OPERATION & DECAY
            ui.vertical(|ui| {
                ui.small("OPERATIONS & DECAY");
                ui.add_space(2.0);
                // ui.label(format!(
                //     "Total Revolutions: {}",
                //     sat.elements.revolution_number
                // ));

                // format scientific notion for tiny drag numbers
                // ui.label(format!("B-star (Drag): {:.4e}", sat.elements.drag_term));
                // ui.label(format!("Decay Rate: {:.4e}", sat.elements.mean_motion_dot));

                ui.add_space(2.0);

                // orbit classification
                egui::Frame::group(ui.style())
                    .inner_margin(egui::Margin::symmetric(14, 8))
                    .corner_radius(egui::CornerRadius::same(8))
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new(&sat.orbit_type).strong());
                    });
            });
        });
    }
}

impl eframe::App for TrackerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let now = ui.ctx().input(|i| i.time);

        let mut satellite_updated = false;

        // getting all the message that arrived in the channel
        while let Ok(result) = self.update_rx.try_recv() {
            match result {
                Ok(fresh_sat) => {
                    // find existing satellite and replacing it
                    if let Some(pos) = self
                        .satellites
                        .iter()
                        .position(|s| s.norad_id == fresh_sat.norad_id)
                    {
                        self.satellites[pos] = fresh_sat;
                        println!("Silently updated satellite: {}", self.satellites[pos].name);

                        satellite_updated = true;
                    }
                }
                Err(e) => {
                    // logging silent faliures
                    println!("Background update failed: {}", e);
                }
            }
        }

        if satellite_updated {
            self.persist();
            self.start_screening();
        }

        // auto updater runs after every 1hr
        let auto_update_interval_seconds = 3600.0;

        if now - self.last_update_check_time > auto_update_interval_seconds {
            self.last_update_check_time = now;

            for sat in &self.satellites {
                // if data older than 1 day update it
                if sat.data_age_days() > 1.0 {
                    let tx = self.update_tx.clone(); // clone the sender for tread
                    let id = sat.norad_id;

                    self.runtime.spawn(async move {
                        // Re-fetch using catalog ID
                        let result = fetch_satellite_with_retry(id).await.map_err(|e| e.to_string());
                        let _ = tx.send(result);
                    });
                }
            }
        }

        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(1));

        // Top search panel.
        egui::Panel::top("search_panel")
            .frame(
                egui::Frame::default()
                    .inner_margin(egui::Margin::same(16.0 as i8))
                    .outer_margin(egui::Margin::same(8.0 as i8))
                    .corner_radius(egui::CornerRadius::same(10))
                    .fill(ui.visuals().faint_bg_color),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    // Search bar
                    let search_width = (ui.available_width() - 220.0).max(280.0);

                    ui.add_sized(
                        [search_width, 38.0],
                        egui::TextEdit::singleline(&mut self.search_input)
                            .hint_text("Search satellite...")
                            .margin(egui::vec2(12.0, 8.0)),
                    );

                    ui.add_space(8.0);

                    // Add button
                    let add_enabled = !self.loading && !self.search_input.trim().is_empty();

                    ui.add_enabled_ui(add_enabled, |ui| {
                        if ui
                            .add_sized([70.0, 38.0], egui::Button::new("＋ Add"))
                            .clicked()
                        {
                            // try to parse input as a u32 Catalog number
                            match self.search_input.trim().parse::<u32>() {
                                Ok(norad_id) => {
                                    // check if its laredy present
                                    if self.satellites.iter().any(|s| s.norad_id == norad_id) {
                                        self.last_error =
                                            Some("Satellite already added".to_string());
                                    } else {
                                        let (tx, rx) = std::sync::mpsc::channel();
                                        self.pending_receiver = Some(rx);
                                        self.loading = true;
                                        self.last_error = None;

                                        self.runtime.spawn(async move {
                                            let result: Result<Satellite, String> =
                                                fetch_satellite_with_retry(norad_id).await.map_err(|e| e.to_string());
                                            let _ = tx.send(result);
                                        });

                                        self.search_input.clear();
                                    }
                                }

                                Err(_) => {
                                    self.last_error =
                                        Some("Please enter a valid numeric NORAD ID".to_string());
                                }
                            }
                        }
                    });

                    ui.add_space(8.0);

                    // Start Screening button
                    let screening_enabled = !self.loading && self.satellites.len() >= 2;

                    ui.add_enabled_ui(screening_enabled, |ui| {
                        if ui
                            .add_sized([140.0, 38.0], egui::Button::new("▶  Start Screening"))
                            .clicked()
                        {
                            self.start_screening();
                        }
                    });
                });

                // Status / error area
                if self.loading || self.last_error.is_some() {
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        if self.loading {
                            ui.spinner();
                            ui.label("Fetching satellite...");
                        }

                        if let Some(err) = &self.last_error {
                            ui.colored_label(egui::Color32::RED, err);
                        }
                    });
                }
            });

        if let Some(rx) = &self.pending_screening_receiver {
            if let Ok(Ok(result)) = rx.try_recv() {
                self.alerts = result.alerts;

                if !result.failed_pairs.is_empty() {
                    self.screening_error = Some(format!(
                        "{} satellite pair(s) failed during screening.",
                        result.failed_pairs.iter().len()
                    ));
                } else {
                    self.screening_error = None;
                }

                self.failed_pairs = result.failed_pairs;

                self.last_successful_screening = Some(now);
                self.pending_screening_receiver = None;
                self.screening_in_progress = false;
            } else {
                ui.ctx().request_repaint();
            }
        }

        // Non-blocking check for the background task.
        // The Problem: Rust prevents you from mutating self (like pushing to self.satellites) while you are actively holding an immutable reference to one of its fields (&self.pending_receiver).
        // The Fix (Take and Put Back): We used .take() to temporarily extract the receiver from self so we could mutate the struct freely, and then put it back at the end of the loop if the background downloads weren't finished yet.
        // .take() takes the value out of an Option and replaces it with None

        if let Some(rx) = self.pending_receiver.take() {
            let mut all_tasks_finished = false;
            loop {
                match rx.try_recv() {
                    Ok(result) => match result {
                        Ok(sat) => {
                            if !self.satellites.iter().any(|s| s.norad_id == sat.norad_id) {
                                self.satellites.push(sat);
                                self.persist();
                                self.start_screening();
                            }
                            self.last_error = None;
                        }
                        Err(e) => {
                            self.last_error = Some(e);
                        }
                    },
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        // empty channel still the task is running
                        ui.ctx().request_repaint();
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        // every single background task is finished
                        all_tasks_finished = true;
                        break;
                    }
                }
            }

            // only disable loading spinner when all task is done
            if all_tasks_finished {
                self.loading = false;
                // We leave self.pending_receiver as None (it's already None because of take())
            } else {
                // ...but if tasks are still running, we PUT IT BACK for the next frame!
                self.pending_receiver = Some(rx);
            }
        }

        // Side panel for alerts
        egui::Panel::left("alerts_panel")
            .resizable(true)
            .default_size(360.0)
            .min_size(320.0)
            .max_size(500.0)
            .frame(egui::Frame::default().inner_margin(egui::Margin::same(14)))
            .show(ui, |ui| {
                // ─────────────────────────────────────────────
                // HEADER
                // ─────────────────────────────────────────────

                ui.heading("Conjunction Alerts");

                ui.add_space(4.0);

                if let Some(t) = self.last_successful_screening {
                    ui.small(format!(
                        "Updated {:.0}s ago",
                        ui.ctx().input(|i| i.time) - t
                    ));
                } else {
                    ui.small("Not yet screened");
                }

                ui.add_space(12.0);

                // ─────────────────────────────────────────────
                // ERRORS
                // ─────────────────────────────────────────────

                if let Some(err) = &self.screening_error {
                    egui::Frame::group(ui.style())
                        .inner_margin(egui::Margin::same(10))
                        .corner_radius(egui::CornerRadius::same(8))
                        .show(ui, |ui| {
                            ui.strong("Screening issue");
                            ui.add_space(4.0);
                            ui.label(err);
                        });

                    ui.add_space(8.0);
                }

                if let Some(err) = &self.last_error {
                    egui::Frame::group(ui.style())
                        .inner_margin(egui::Margin::same(10))
                        .corner_radius(egui::CornerRadius::same(8))
                        .show(ui, |ui| {
                            ui.strong("Data error");
                            ui.add_space(4.0);
                            ui.label(err);
                        });

                    ui.add_space(8.0);
                }

                if self.satellites.len() < 2 {
                    ui.label("Add at least 2 satellites to run screening.");
                    return;
                }

                // ─────────────────────────────────────────────
                // FAILED PAIRS
                // ─────────────────────────────────────────────

                if !self.failed_pairs.is_empty() {
                    ui.strong("Failed satellite pairs");
                    ui.add_space(6.0);

                    egui::ScrollArea::vertical()
                        .max_height(100.0)
                        .show(ui, |ui| {
                            for pair in &self.failed_pairs {
                                egui::Frame::group(ui.style())
                                    .inner_margin(egui::Margin::same(8))
                                    .corner_radius(egui::CornerRadius::same(6))
                                    .show(ui, |ui| {
                                        ui.label(pair);
                                    });

                                ui.add_space(5.0);
                            }
                        });

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(8.0);
                }

                // ─────────────────────────────────────────────
                // ALERT SUMMARY
                // ─────────────────────────────────────────────

                let mut sorted_alerts: Vec<&ConjunctionAlert> = self.alerts.iter().collect();

                // f64::total_cmp gives a total ordering that never fails, even on NaN/infinity, so this can never crash regardless of what a bad SGP4 propagation hands back.
                sorted_alerts.sort_by(|a, b| a.time_minutes.total_cmp(&b.time_minutes));

                if sorted_alerts.is_empty() {
                    egui::Frame::group(ui.style())
                        .inner_margin(egui::Margin::same(14))
                        .corner_radius(egui::CornerRadius::same(8))
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.strong("No conjunctions");
                                ui.add_space(4.0);
                                ui.small("No potential conjunctions detected.");
                            });
                        });
                } else {
                    ui.label(format!(
                        "{} potential conjunction{}",
                        sorted_alerts.len(),
                        if sorted_alerts.len() == 1 { "" } else { "s" }
                    ));

                    ui.add_space(8.0);

                    // ─────────────────────────────────────────
                    // SCROLLABLE ALERT LIST
                    // ─────────────────────────────────────────

                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for alert in sorted_alerts {
                                egui::Frame::group(ui.style())
                                    .inner_margin(egui::Margin::same(10))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .show(ui, |ui| {
                                        // Satellite pair
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{}  ↔  {}",
                                                alert.sat_a, alert.sat_b
                                            ))
                                            .strong(),
                                        );

                                        ui.add_space(8.0);

                                        // Metrics
                                        ui.horizontal(|ui| {
                                            ui.vertical(|ui| {
                                                ui.small("CLOSEST DISTANCE");
                                                ui.add_space(2.0);
                                                ui.label(format!(
                                                    "{:.1} km",
                                                    alert.closest_distance_km
                                                ));
                                            });

                                            ui.add_space(28.0);

                                            ui.vertical(|ui| {
                                                ui.small("TIME TO CONJUNCTION");
                                                ui.add_space(2.0);
                                                ui.label(format!("{:.1} min", alert.time_minutes));
                                            });
                                        });
                                    });

                                ui.add_space(8.0);
                            }
                        });
                }
            });

        // Detail view bottom strip
        egui::Panel::bottom("detail_panel")
            .frame(
                egui::Frame::default()
                    .inner_margin(egui::Margin::symmetric(20, 14))
                    .fill(ui.visuals().faint_bg_color),
            )
            .show(ui, |ui| {
                if let Some(index) = self.selected_satellite_index {
                    if let Some(sat) = self.satellites.get(index).cloned() {
                        ui.horizontal(|ui| {
                            // 1. Existing Telemetry Details
                            Self::render_satellite_details(ui, &sat);

                            ui.add_space(30.0);
                            ui.separator();
                            ui.add_space(30.0);

                            // 2. NEW: Ground Station UI
                            ui.vertical(|ui| {
                                ui.small("GROUND STATION VISIBILITY");
                                ui.add_space(4.0);

                                ui.horizontal(|ui| {
                                    ui.label("Lat:");
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.user_lat)
                                            .desired_width(60.0),
                                    );

                                    ui.label("Lon:");
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.user_lon)
                                            .desired_width(60.0),
                                    );

                                    if ui.button("Find Passes").clicked() {
                                        if let (Ok(lat), Ok(lon)) = (
                                            self.user_lat.parse::<f64>(),
                                            self.user_lon.parse::<f64>(),
                                        ) {
                                            // This is where your my_house logic goes!
                                            let my_house = ground_track::GroundStation {
                                                lat_deg: lat,
                                                lon_deg: lon,
                                                alt_km: 0.200, // 200m default altitude
                                            };

                                            self.upcoming_passes = ground_track::predict_passes(
                                                &sat,
                                                &my_house,
                                                chrono::Utc::now(),
                                                self.thresholds.min_elevation_deg,
                                            );

                                            self.persist();
                                        }
                                    }
                                });

                                ui.add_space(8.0);

                                // 3. Display the results
                                if self.upcoming_passes.is_empty() {
                                    ui.label("No passes in the next 24 hours.");
                                } else {
                                    egui::ScrollArea::vertical()
                                        .max_height(100.0)
                                        .show(ui, |ui| {
                                            for pass in &self.upcoming_passes {
                                                let aos_str =
                                                    pass.start_time.format("%H:%M").to_string();
                                                let los_str =
                                                    pass.end_time.format("%H:%M UTC").to_string();
                                                let duration_secs =
                                                    (pass.end_time - pass.start_time).num_seconds();

                                                ui.label(format!(
                                                    "⏱ {}–{} ({}s) | Peak: {:.1}° | Az: {:.1}°",
                                                    aos_str,
                                                    los_str,
                                                    duration_secs,
                                                    pass.max_elevation,
                                                    pass.azimuth_start,
                                                ));
                                            }
                                        });
                                }
                            });
                        });
                    }
                } else {
                    ui.vertical_centered(|ui| {
                        ui.label("No satellite selected");
                        ui.add_space(2.0);
                        ui.label("Select a satellite from the table to view its orbital telemetry");
                    });
                }
            });

        // Central panel must come after the other panels.
        egui::CentralPanel::default().show(ui, |ui| {
            // seperate cards for each elements
            ui.horizontal(|ui| {
                let card_width = (ui.available_width() - 24.0) / 3.0;

                egui::Frame::group(ui.style())
                    .inner_margin(egui::Margin::same(14.0 as i8))
                    .corner_radius(egui::CornerRadius::same(10))
                    .show(ui, |ui| {
                        ui.set_width(card_width);
                        ui.label("SATELLITES");
                        ui.heading(self.satellites.len().to_string());
                    });

                egui::Frame::group(ui.style())
                    .inner_margin(egui::Margin::same(14.0 as i8))
                    .corner_radius(egui::CornerRadius::same(10))
                    .show(ui, |ui| {
                        ui.set_width(card_width);
                        ui.label("CONJUNCTIONS");
                        ui.heading(self.alerts.len().to_string());
                    });

                egui::Frame::group(ui.style())
                    .inner_margin(egui::Margin::same(14.0 as i8))
                    .corner_radius(egui::CornerRadius::same(10))
                    .show(ui, |ui| {
                        ui.set_width(card_width);
                        ui.label("SCREENING");
                        ui.heading(if self.screening_in_progress {
                            "Running"
                        } else {
                            "Ready"
                        });
                    });
            });

            ui.add_space(16.0);

            egui::Frame::group(ui.style())
                .inner_margin(egui::Margin::same(12))
                .corner_radius(egui::CornerRadius::same(10))
                .show(ui, |ui| {
                    ui.heading("Tracked Satellites");
                    ui.add_space(8.0);

                    TableBuilder::new(ui)
                        .striped(true)
                        .resizable(true)
                        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                        .column(Column::remainder().at_least(180.0))
                        .column(Column::remainder().at_least(140.0))
                        .column(Column::remainder().at_least(180.0))
                        .header(32.0, |mut header| {
                            header.col(|ui| {
                                ui.strong("SATELLITE");
                            });

                            header.col(|ui| {
                                ui.strong("ORBIT TYPE");
                            });

                            header.col(|ui| {
                                ui.strong("LAST SEEN");
                            });
                        })
                        .body(|mut body| {
                            for (index, sat) in self.satellites.iter().enumerate() {
                                let selected = self.selected_satellite_index == Some(index);

                                body.row(34.0, |mut row| {
                                    row.col(|ui| {
                                        let response = ui.selectable_label(selected, &sat.name);

                                        if response.clicked() {
                                            self.selected_satellite_index = Some(index);
                                        }
                                    });

                                    row.col(|ui| {
                                        ui.label(&sat.orbit_type);
                                    });

                                    row.col(|ui| {
                                        let age = sat.data_age_days();
                                        let text = format!("{:.1} days ago", age);

                                        // color coded
                                        if sat.is_stale() {
                                            ui.colored_label(egui::Color32::RED, text).on_hover_text("Data is stale and unsafe for collision calculation");
                                        } else if age > 1.5 {
                                            ui.colored_label(egui::Color32::YELLOW, text).on_hover_text("Data is aging. Accuracy may be degraded.");
                                        } else {
                                            ui.colored_label(egui::Color32::GREEN, text);
                                        }
                                    });
                                });
                            }
                        });
                });
        });
    }
}
