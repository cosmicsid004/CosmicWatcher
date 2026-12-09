use crate::apis::fetch_satellite_with_retry;
use crate::ground_track::{self};
use crate::models::{
    ConjunctionAlert, GroundStationSettings, Satellite, ScreeningResult, ScreeningThresholds,
};
use crate::physics::{get_orbital_altitude, screen_pair};
use crate::storage::{self, AppData};
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke};
use egui_extras::{Column, TableBuilder};

// Sober, monochrome-first dark palette
const BG_PANEL: Color32 = Color32::from_rgb(17, 19, 24);
const BG_SURFACE: Color32 = Color32::from_rgb(24, 27, 34);
const BG_PILL: Color32 = Color32::from_rgb(34, 38, 48);
const BORDER_SUBTLE: Color32 = Color32::from_rgb(42, 47, 58);

const TEXT_PRIMARY: Color32 = Color32::from_rgb(235, 238, 244);
const TEXT_SECONDARY: Color32 = Color32::from_rgb(140, 149, 166);
const TEXT_MUTED: Color32 = Color32::from_rgb(98, 106, 122);

// Muted semantic status colors (used sparingly)
const STATUS_OK: Color32 = Color32::from_rgb(74, 189, 128);
const STATUS_WARN: Color32 = Color32::from_rgb(217, 160, 67);
const STATUS_CRIT: Color32 = Color32::from_rgb(214, 92, 92);

pub struct TrackerApp {
    pub screen: Screen,
    pub satellites: Vec<Satellite>,
    pub alerts: Vec<ConjunctionAlert>,
    pub search_input: String,
    pub last_error: Option<String>,
    pub loading: bool,
    pub pending_receiver: Option<std::sync::mpsc::Receiver<Result<Satellite, String>>>,
    pub runtime: tokio::runtime::Runtime,
    pub selected_satellite_index: Option<usize>,
    pub pending_screening_receiver:
        Option<std::sync::mpsc::Receiver<Result<ScreeningResult, String>>>,
    pub screening_in_progress: bool,
    pub last_refresh_time: f64,
    pub last_successful_screening: Option<f64>,
    pub failed_pairs: Vec<String>,
    pub screening_error: Option<String>,
    pub update_tx: std::sync::mpsc::Sender<Result<Satellite, String>>,
    pub update_rx: std::sync::mpsc::Receiver<Result<Satellite, String>>,
    pub last_update_check_time: f64,
    pub user_lat: String,
    pub user_lon: String,
    pub upcoming_passes: Vec<crate::ground_track::PassEvent>,
    pub thresholds: ScreeningThresholds,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Screen {
    Home,
    Dashboard,
    Map,
}

impl TrackerApp {
    // The map page
    fn show_map_screen(&mut self, ui: &mut egui::Ui) {
        // ── Top Navigation & Ground Station Bar ─────────────────────────────
        egui::Panel::top("map_top_bar")
            .frame(
                egui::Frame::new()
                    .fill(BG_PANEL)
                    .inner_margin(Margin::symmetric(16, 12))
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let home_btn = egui::Button::new(RichText::new("← Home").color(TEXT_PRIMARY))
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(1.0, BORDER_SUBTLE));
                    if ui.add_sized([76.0, 30.0], home_btn).clicked() {
                        self.screen = Screen::Home;
                    }

                    let dash_btn =
                        egui::Button::new(RichText::new("Dashboard").color(TEXT_SECONDARY))
                            .fill(BG_SURFACE)
                            .stroke(Stroke::new(1.0, BORDER_SUBTLE));
                    if ui.add_sized([88.0, 30.0], dash_btn).clicked() {
                        self.screen = Screen::Dashboard;
                    }

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(8.0);

                    ui.label(
                        RichText::new("Ground Track Map")
                            .size(16.0)
                            .color(TEXT_PRIMARY)
                            .strong(),
                    );

                    // Right-aligned Ground Station & UTC clock
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let utc_now = chrono::Utc::now().format("%H:%M:%S UTC").to_string();
                        ui.label(RichText::new(utc_now).color(TEXT_MUTED).monospace().small());

                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(12.0);

                        // Compact Ground Station Lat/Lon inputs
                        let lon_resp = ui.add(
                            egui::TextEdit::singleline(&mut self.user_lon)
                                .hint_text("Lon")
                                .desired_width(56.0),
                        );
                        ui.label(RichText::new("Lon").color(TEXT_MUTED).small());

                        let lat_resp = ui.add(
                            egui::TextEdit::singleline(&mut self.user_lat)
                                .hint_text("Lat")
                                .desired_width(56.0),
                        );
                        ui.label(RichText::new("Lat").color(TEXT_MUTED).small());

                        if lon_resp.changed() || lat_resp.changed() {
                            self.persist();
                        }

                        let has_gs = self.user_lat.parse::<f64>().is_ok()
                            && self.user_lon.parse::<f64>().is_ok();
                        Self::status_dot(ui, if has_gs { STATUS_OK } else { TEXT_MUTED });
                        ui.label(
                            RichText::new("Ground Station")
                                .color(if has_gs { TEXT_PRIMARY } else { TEXT_MUTED })
                                .small(),
                        );
                    });
                });
            });

        // ── Bottom Selected-Satellite Telemetry Strip ───────────────────────
        if let Some(idx) = self.selected_satellite_index {
            if let Some(sat) = self.satellites.get(idx).cloned() {
                let (perigee, apogee) = get_orbital_altitude(&sat.elements);
                let period = 1440.0 / sat.elements.mean_motion;
                let age = sat.data_age_days();
                let (age_color, age_label) = if sat.is_stale() {
                    (STATUS_CRIT, format!("Stale ({:.1}d)", age))
                } else if age > 1.5 {
                    (STATUS_WARN, format!("Aging ({:.1}d)", age))
                } else {
                    (STATUS_OK, format!("Fresh ({:.1}d)", age))
                };

                egui::Panel::bottom("map_telemetry_bar")
                    .frame(
                        egui::Frame::new()
                            .fill(BG_PANEL)
                            .inner_margin(Margin::symmetric(20, 10))
                            .stroke(Stroke::new(1.0, BORDER_SUBTLE)),
                    )
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&sat.name).color(TEXT_PRIMARY).strong());
                            Self::neutral_pill(ui, &sat.orbit_type);

                            ui.add_space(16.0);
                            ui.separator();
                            ui.add_space(16.0);

                            Self::map_metric(ui, "NORAD", &sat.norad_id.to_string());
                            ui.add_space(16.0);
                            Self::map_metric(
                                ui,
                                "ALTITUDE",
                                &format!("{:.0} × {:.0} km", perigee, apogee),
                            );
                            ui.add_space(16.0);
                            Self::map_metric(
                                ui,
                                "INCLINATION",
                                &format!("{:.2}°", sat.elements.inclination),
                            );
                            ui.add_space(16.0);
                            Self::map_metric(ui, "PERIOD", &format!("{:.1} min", period));
                            ui.add_space(16.0);

                            ui.horizontal(|ui| {
                                Self::status_dot(ui, age_color);
                                ui.label(RichText::new(age_label).color(age_color).small());
                            });

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .small_button(
                                            RichText::new("Deselect").color(TEXT_SECONDARY),
                                        )
                                        .clicked()
                                    {
                                        self.selected_satellite_index = None;
                                    }
                                },
                            );
                        });
                    });
            }
        }

        // ── Main Map Canvas & Satellite Filter Bar ──────────────────────────
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(12, 14, 18))
                    .inner_margin(Margin::same(16)),
            )
            .show(ui, |ui| {
                // Satellite Selector Pill Strip
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("TRACKING:").color(TEXT_MUTED).small());
                    ui.add_space(4.0);

                    if self.satellites.is_empty() {
                        ui.label(
                            RichText::new("No satellites tracked. Add one from the Dashboard.")
                                .color(TEXT_SECONDARY)
                                .small(),
                        );
                    } else {
                        for (i, sat) in self.satellites.iter().enumerate() {
                            let is_sel = self.selected_satellite_index == Some(i);
                            let fill = if is_sel { BG_PILL } else { BG_SURFACE };
                            let stroke_color = if is_sel {
                                TEXT_PRIMARY
                            } else {
                                BORDER_SUBTLE
                            };
                            let text_color = if is_sel {
                                TEXT_PRIMARY
                            } else {
                                TEXT_SECONDARY
                            };

                            let btn = egui::Button::new(
                                RichText::new(format!("{}  [{}]", sat.name, sat.orbit_type))
                                    .color(text_color)
                                    .small(),
                            )
                            .fill(fill)
                            .stroke(Stroke::new(1.0, stroke_color))
                            .corner_radius(CornerRadius::same(6));

                            if ui.add(btn).clicked() {
                                // Clicking an already selected satellite deselects it
                                self.selected_satellite_index =
                                    if is_sel { None } else { Some(i) };
                            }
                        }

                        if self.selected_satellite_index.is_some() {
                            ui.add_space(4.0);
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Clear").color(TEXT_MUTED).small(),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                self.selected_satellite_index = None;
                            }
                        }
                    }
                });

                ui.add_space(10.0);

                // Ground station (only if valid lat/lon are entered)
                let station = match (self.user_lat.parse::<f64>(), self.user_lon.parse::<f64>()) {
                    (Ok(lat), Ok(lon)) if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) => {
                        Some((lat, lon))
                    }
                    _ => None,
                };

                // Framed Map Viewport
                egui::Frame::new()
                    .fill(BG_PANEL)
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(4))
                    .show(ui, |ui| {
                        crate::world_map::show(
                            ui,
                            &self.satellites,
                            &mut self.selected_satellite_index,
                            station,
                        );
                    });
            });
    }

    fn map_metric(ui: &mut egui::Ui, label: &str, value: &str) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).color(TEXT_MUTED).small());
            ui.label(RichText::new(value).color(TEXT_PRIMARY).monospace().small());
        });
    }

    fn persist(&self) {
        let ground_station = match (self.user_lat.parse::<f64>(), self.user_lon.parse::<f64>()) {
            (Ok(lat_deg), Ok(lon_deg)) => Some(GroundStationSettings { lat_deg, lon_deg }),
            _ => None,
        };

        storage::save_app_data(&AppData {
            norad_ids: self.satellites.iter().map(|s| s.norad_id).collect(),
            ground_station,
            thresholds: self.thresholds.clone(),
        });
    }

    fn try_add_satellite(&mut self) {
        let trimmed = self.search_input.trim();
        if trimmed.is_empty() || self.loading {
            return;
        }

        match trimmed.parse::<u32>() {
            Ok(norad_id) => {
                if self.satellites.iter().any(|s| s.norad_id == norad_id) {
                    self.last_error = Some(format!("NORAD {} is already tracked.", norad_id));
                } else {
                    let (tx, rx) = std::sync::mpsc::channel();
                    self.pending_receiver = Some(rx);
                    self.loading = true;
                    self.last_error = None;

                    self.runtime.spawn(async move {
                        let result: Result<Satellite, String> =
                            fetch_satellite_with_retry(norad_id)
                                .await
                                .map_err(|e| e.to_string());
                        let _ = tx.send(result);
                    });

                    self.search_input.clear();
                }
            }
            Err(_) => {
                self.last_error = Some("Enter a valid numeric NORAD ID (e.g. 25544).".to_string());
            }
        }
    }

    fn start_screening(&mut self) {
        if self.satellites.len() < 2 || self.screening_in_progress {
            return;
        }

        self.screening_in_progress = true;
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending_screening_receiver = Some(rx);

        let satellite_snapshot = self.satellites.clone();
        let thresholds = self.thresholds.clone();

        self.runtime.spawn_blocking(move || {
            use rayon::prelude::*;

            let simulation_start = chrono::Utc::now();
            let mut pairs = Vec::new();
            for i in 0..satellite_snapshot.len() {
                for j in (i + 1)..satellite_snapshot.len() {
                    pairs.push((i, j));
                }
            }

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

            let mut all_alerts = Vec::new();
            let mut failed_pairs = Vec::new();

            for (name_a, name_b, result) in processed_results {
                match result {
                    Ok(mut pair_alerts) => all_alerts.append(&mut pair_alerts),
                    Err(e) => failed_pairs.push(format!("{} / {}: {}", name_a, name_b, e)),
                }
            }

            let _ = tx.send(Ok(ScreeningResult {
                alerts: all_alerts,
                failed_pairs,
            }));
        });
    }

    /// Crisp vector status dot (avoids missing Unicode glyphs)
    fn status_dot(ui: &mut egui::Ui, color: Color32) {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 3.5, color);
    }

    /// Neutral monochrome pill for orbit class
    fn neutral_pill(ui: &mut egui::Ui, text: &str) {
        egui::Frame::new()
            .fill(BG_PILL)
            .stroke(Stroke::new(1.0, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(7, 2))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(text)
                        .color(TEXT_SECONDARY)
                        .monospace()
                        .small(),
                );
            });
    }

    fn card_frame() -> egui::Frame {
        egui::Frame::new()
            .fill(BG_SURFACE)
            .stroke(Stroke::new(1.0, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(14))
    }

    fn kv_row(ui: &mut egui::Ui, label: &str, value: String) {
        ui.label(RichText::new(label).color(TEXT_MUTED).small());
        ui.label(RichText::new(value).color(TEXT_PRIMARY).monospace().small());
        ui.end_row();
    }

    fn render_satellite_details(ui: &mut egui::Ui, sat: &Satellite) {
        let (perigee, apogee) = get_orbital_altitude(&sat.elements);
        let period = 1440.0 / sat.elements.mean_motion;
        let age = sat.data_age_days();
        let int_designator = sat
            .elements
            .international_designator
            .as_deref()
            .unwrap_or("N/A");

        ui.horizontal_top(|ui| {
            // 1. Identity & Health
            ui.vertical(|ui| {
                ui.label(RichText::new("IDENTITY").color(TEXT_MUTED).small());
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&sat.name)
                            .color(TEXT_PRIMARY)
                            .size(16.0)
                            .strong(),
                    );
                    Self::neutral_pill(ui, &sat.orbit_type);
                });
                ui.add_space(6.0);

                egui::Grid::new("identity_grid")
                    .num_columns(2)
                    .spacing([14.0, 4.0])
                    .show(ui, |ui| {
                        Self::kv_row(ui, "NORAD ID", sat.norad_id.to_string());
                        Self::kv_row(ui, "Int'l Desig", int_designator.to_string());
                    });

                ui.add_space(8.0);
                let (status_text, status_color) = if sat.is_stale() {
                    (format!("Stale ({:.1}d)", age), STATUS_CRIT)
                } else if age > 1.5 {
                    (format!("Aging ({:.1}d)", age), STATUS_WARN)
                } else {
                    (format!("Fresh ({:.1}d)", age), STATUS_OK)
                };
                ui.horizontal(|ui| {
                    Self::status_dot(ui, status_color);
                    ui.label(RichText::new(status_text).color(status_color).small());
                });
            });

            ui.add_space(28.0);
            ui.separator();
            ui.add_space(28.0);

            // 2. Orbital Geometry
            ui.vertical(|ui| {
                ui.label(RichText::new("ORBITAL GEOMETRY").color(TEXT_MUTED).small());
                ui.add_space(6.0);
                egui::Grid::new("geometry_grid")
                    .num_columns(2)
                    .spacing([16.0, 4.0])
                    .show(ui, |ui| {
                        Self::kv_row(
                            ui,
                            "Inclination",
                            format!("{:.4} deg", sat.elements.inclination),
                        );
                        Self::kv_row(
                            ui,
                            "Eccentricity",
                            format!("{:.6}", sat.elements.eccentricity),
                        );
                        Self::kv_row(
                            ui,
                            "RAAN",
                            format!("{:.4} deg", sat.elements.right_ascension),
                        );
                        Self::kv_row(
                            ui,
                            "Arg of Perigee",
                            format!("{:.4} deg", sat.elements.argument_of_perigee),
                        );
                        Self::kv_row(
                            ui,
                            "Mean Anomaly",
                            format!("{:.4} deg", sat.elements.mean_anomaly),
                        );
                    });
            });

            ui.add_space(28.0);
            ui.separator();
            ui.add_space(28.0);

            // 3. Flight Dynamics
            ui.vertical(|ui| {
                ui.label(RichText::new("FLIGHT DYNAMICS").color(TEXT_MUTED).small());
                ui.add_space(6.0);
                egui::Grid::new("dynamics_grid")
                    .num_columns(2)
                    .spacing([16.0, 4.0])
                    .show(ui, |ui| {
                        Self::kv_row(ui, "Apogee", format!("{:.0} km", apogee));
                        Self::kv_row(ui, "Perigee", format!("{:.0} km", perigee));
                        Self::kv_row(ui, "Period", format!("{:.1} min", period));
                        Self::kv_row(
                            ui,
                            "Mean Motion",
                            format!("{:.2} rev/d", sat.elements.mean_motion),
                        );
                    });
            });
        });
    }

    fn home_tile(ui: &mut egui::Ui, title: &str, desc: &str) -> bool {
        let resp = Self::card_frame()
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(120.0);
                ui.label(RichText::new(title).size(18.0).color(TEXT_PRIMARY).strong());
                ui.add_space(6.0);
                ui.label(RichText::new(desc).color(TEXT_SECONDARY).small());
            })
            .response
            .interact(egui::Sense::click());

        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        resp.clicked()
    }

    fn show_home(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(12, 14, 18))
                    .inner_margin(Margin::same(32)),
            )
            .show(ui, |ui| {
                ui.label(
                    RichText::new("CosmicWatcher")
                        .size(32.0)
                        .color(TEXT_PRIMARY)
                        .strong(),
                );
                ui.label(RichText::new("What would you like to do?").color(TEXT_SECONDARY));
                ui.add_space(24.0);

                let tiles = [
                    (
                        "Dashboard",
                        "Tracked satellites, conjunction alerts, telemetry",
                        Screen::Dashboard,
                    ),
                    (
                        "World Map",
                        "Live satellite paths on a flat map",
                        Screen::Map,
                    ),
                ];
                ui.columns(3, |cols| {
                    for (i, (title, desc, target)) in tiles.iter().enumerate() {
                        if Self::home_tile(&mut cols[i % 3], title, desc) {
                            self.screen = *target;
                        }
                    }
                });
            });
    }
}

impl eframe::App for TrackerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let now = ui.ctx().input(|i| i.time);

        // ── Background channel polling ──────────────────────────────────────
        let mut satellite_updated = false;
        while let Ok(result) = self.update_rx.try_recv() {
            match result {
                Ok(fresh_sat) => {
                    if let Some(pos) = self
                        .satellites
                        .iter()
                        .position(|s| s.norad_id == fresh_sat.norad_id)
                    {
                        self.satellites[pos] = fresh_sat;
                        satellite_updated = true;
                    }
                }
                Err(e) => println!("Background update failed: {}", e),
            }
        }

        if satellite_updated {
            self.persist();
            self.start_screening();
        }

        let auto_update_interval_seconds = 3600.0;
        if now - self.last_update_check_time > auto_update_interval_seconds {
            self.last_update_check_time = now;
            for sat in &self.satellites {
                if sat.data_age_days() > 1.0 {
                    let tx = self.update_tx.clone();
                    let id = sat.norad_id;
                    self.runtime.spawn(async move {
                        let result = fetch_satellite_with_retry(id)
                            .await
                            .map_err(|e| e.to_string());
                        let _ = tx.send(result);
                    });
                }
            }
        }

        if let Some(rx) = &self.pending_screening_receiver {
            if let Ok(Ok(result)) = rx.try_recv() {
                self.alerts = result.alerts;
                self.screening_error = if !result.failed_pairs.is_empty() {
                    Some(format!(
                        "{} pair(s) failed during screening.",
                        result.failed_pairs.len()
                    ))
                } else {
                    None
                };
                self.failed_pairs = result.failed_pairs;
                self.last_successful_screening = Some(now);
                self.pending_screening_receiver = None;
                self.screening_in_progress = false;
            } else {
                ui.ctx().request_repaint();
            }
        }

        if self.screen == Screen::Dashboard && ui.button("< Home").clicked() {
            self.screen = Screen::Home;
        }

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
                        Err(e) => self.last_error = Some(e),
                    },
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        ui.ctx().request_repaint();
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        all_tasks_finished = true;
                        break;
                    }
                }
            }

            if all_tasks_finished {
                self.loading = false;
            } else {
                self.pending_receiver = Some(rx);
            }
        }

        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(1));

        match self.screen {
            Screen::Home => {
                self.show_home(ui);
                return;
            }
            Screen::Map => {
                self.show_map_screen(ui);
                return;
            }
            Screen::Dashboard => {}
        }

        // ── Top Command Bar ─────────────────────────────────────────────────
        egui::Panel::top("search_panel")
            .frame(
                egui::Frame::new()
                    .fill(BG_PANEL)
                    .inner_margin(Margin::symmetric(16, 12))
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let search_width = (ui.available_width() - 240.0).max(220.0);
                    let search_resp = ui.add_sized(
                        [search_width, 34.0],
                        egui::TextEdit::singleline(&mut self.search_input)
                            .hint_text("Add satellite by NORAD ID (e.g. 25544)...")
                            .margin(egui::vec2(12.0, 8.0)),
                    );

                    if search_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        self.try_add_satellite();
                    }

                    ui.add_space(6.0);

                    let add_enabled = !self.loading && !self.search_input.trim().is_empty();
                    ui.add_enabled_ui(add_enabled, |ui| {
                        let add_btn = egui::Button::new(RichText::new("+ Add").color(TEXT_PRIMARY))
                            .fill(BG_SURFACE)
                            .stroke(Stroke::new(1.0, BORDER_SUBTLE));
                        if ui.add_sized([74.0, 34.0], add_btn).clicked() {
                            self.try_add_satellite();
                        }
                    });

                    ui.add_space(6.0);

                    let screening_enabled =
                        !self.loading && !self.screening_in_progress && self.satellites.len() >= 2;
                    ui.add_enabled_ui(screening_enabled, |ui| {
                        let label = if self.screening_in_progress {
                            "Screening..."
                        } else {
                            "Run Screening"
                        };
                        let btn = egui::Button::new(RichText::new(label).color(BG_PANEL).strong())
                            .fill(TEXT_PRIMARY);
                        if ui.add_sized([132.0, 34.0], btn).clicked() {
                            self.start_screening();
                        }
                    });
                });

                if self.loading || self.last_error.is_some() {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if self.loading {
                            ui.spinner();
                            ui.label(
                                RichText::new("Fetching TLE data...")
                                    .color(TEXT_SECONDARY)
                                    .small(),
                            );
                        }
                        if let Some(err) = self.last_error.clone() {
                            Self::status_dot(ui, STATUS_CRIT);
                            ui.label(RichText::new(err).color(STATUS_CRIT).small());
                            if ui.small_button("Dismiss").clicked() {
                                self.last_error = None;
                            }
                        }
                    });
                }
            });

        // ── Left Conjunction Alerts Panel ───────────────────────────────────
        egui::Panel::left("alerts_panel")
            .resizable(true)
            .default_size(330.0)
            .min_size(280.0)
            .max_size(440.0)
            .frame(
                egui::Frame::new()
                    .fill(BG_PANEL)
                    .inner_margin(Margin::same(16))
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Conjunctions")
                            .color(TEXT_PRIMARY)
                            .size(16.0)
                            .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.screening_in_progress {
                            ui.spinner();
                        } else if let Some(t) = self.last_successful_screening {
                            ui.label(
                                RichText::new(format!("{:.0}s ago", now - t))
                                    .color(TEXT_MUTED)
                                    .small(),
                            );
                        }
                    });
                });

                ui.add_space(12.0);

                if let Some(err) = &self.screening_error {
                    egui::Frame::new()
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(1.0, STATUS_WARN.linear_multiply(0.5)))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Screening issue")
                                    .color(STATUS_WARN)
                                    .small()
                                    .strong(),
                            );
                            ui.label(RichText::new(err).color(TEXT_SECONDARY).small());
                        });
                    ui.add_space(10.0);
                }

                if self.satellites.len() < 2 {
                    ui.label(
                        RichText::new("Add at least 2 satellites to run screening.")
                            .color(TEXT_MUTED)
                            .small(),
                    );
                    return;
                }

                if !self.failed_pairs.is_empty() {
                    egui::CollapsingHeader::new(
                        RichText::new(format!("Failed pairs ({})", self.failed_pairs.len()))
                            .color(STATUS_WARN)
                            .small(),
                    )
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(90.0)
                            .show(ui, |ui| {
                                for pair in &self.failed_pairs {
                                    ui.label(RichText::new(pair).small().color(TEXT_MUTED));
                                }
                            });
                    });
                    ui.add_space(8.0);
                }

                let mut sorted_alerts: Vec<&ConjunctionAlert> = self.alerts.iter().collect();
                sorted_alerts.sort_by(|a, b| a.time_minutes.total_cmp(&b.time_minutes));

                if sorted_alerts.is_empty() {
                    Self::card_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            Self::status_dot(ui, STATUS_OK);
                            ui.label(RichText::new("All clear").color(TEXT_PRIMARY).strong());
                        });
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new("No potential conjunctions detected.")
                                .color(TEXT_MUTED)
                                .small(),
                        );
                    });
                } else {
                    ui.label(
                        RichText::new(format!(
                            "{} event{}",
                            sorted_alerts.len(),
                            if sorted_alerts.len() == 1 { "" } else { "s" }
                        ))
                        .color(TEXT_MUTED)
                        .small(),
                    );
                    ui.add_space(8.0);

                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for alert in sorted_alerts {
                                let severity_color = if alert.closest_distance_km < 5.0 {
                                    STATUS_CRIT
                                } else if alert.closest_distance_km < 25.0 {
                                    STATUS_WARN
                                } else {
                                    TEXT_SECONDARY
                                };

                                Self::card_frame()
                                    .inner_margin(Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            Self::status_dot(ui, severity_color);
                                            ui.label(
                                                RichText::new(format!(
                                                    "{}  /  {}",
                                                    alert.sat_a, alert.sat_b
                                                ))
                                                .color(TEXT_PRIMARY)
                                                .strong(),
                                            );
                                        });
                                        ui.add_space(10.0);

                                        ui.columns(2, |cols| {
                                            cols[0].label(
                                                RichText::new("MISS DISTANCE")
                                                    .color(TEXT_MUTED)
                                                    .small(),
                                            );
                                            cols[0].label(
                                                RichText::new(format!(
                                                    "{:.2} km",
                                                    alert.closest_distance_km
                                                ))
                                                .color(severity_color)
                                                .monospace()
                                                .strong(),
                                            );

                                            cols[1].label(
                                                RichText::new("TCA").color(TEXT_MUTED).small(),
                                            );
                                            cols[1].label(
                                                RichText::new(format!(
                                                    "T+{:.1} min",
                                                    alert.time_minutes
                                                ))
                                                .color(TEXT_PRIMARY)
                                                .monospace(),
                                            );
                                        });
                                    });

                                ui.add_space(8.0);
                            }
                        });
                }
            });

        // ── Bottom Telemetry & Ground Station Panel ─────────────────────────
        egui::Panel::bottom("detail_panel")
            .frame(
                egui::Frame::new()
                    .fill(BG_PANEL)
                    .inner_margin(Margin::symmetric(20, 14))
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE)),
            )
            .show(ui, |ui| {
                if let Some(index) = self.selected_satellite_index {
                    if let Some(sat) = self.satellites.get(index).cloned() {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("TELEMETRY")
                                    .color(TEXT_MUTED)
                                    .small(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .small_button(RichText::new("Close").color(TEXT_SECONDARY))
                                        .clicked()
                                    {
                                        self.selected_satellite_index = None;
                                        self.upcoming_passes.clear();
                                    }
                                },
                            );
                        });
                        ui.add_space(8.0);

                        egui::ScrollArea::horizontal().show(ui, |ui| {
                            ui.horizontal_top(|ui| {
                                Self::render_satellite_details(ui, &sat);

                                ui.add_space(28.0);
                                ui.separator();
                                ui.add_space(28.0);

                                // Ground Station Visibility
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new("GROUND STATION PASSES")
                                            .color(TEXT_MUTED)
                                            .small(),
                                    );
                                    ui.add_space(6.0);

                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("Lat").color(TEXT_MUTED).small());
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.user_lat)
                                                .desired_width(64.0),
                                        );

                                        ui.label(RichText::new("Lon").color(TEXT_MUTED).small());
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.user_lon)
                                                .desired_width(64.0),
                                        );

                                        if ui.button("Find Passes").clicked() {
                                            if let (Ok(lat), Ok(lon)) = (
                                                self.user_lat.parse::<f64>(),
                                                self.user_lon.parse::<f64>(),
                                            ) {
                                                let gs = ground_track::GroundStation {
                                                    lat_deg: lat,
                                                    lon_deg: lon,
                                                    alt_km: 0.200,
                                                };
                                                self.upcoming_passes =
                                                    ground_track::predict_passes(
                                                        &sat,
                                                        &gs,
                                                        chrono::Utc::now(),
                                                        self.thresholds.min_elevation_deg,
                                                    );
                                                self.persist();
                                            }
                                        }
                                    });

                                    ui.add_space(8.0);

                                    if self.upcoming_passes.is_empty() {
                                        ui.label(
                                            RichText::new("No passes calculated (next 24h).")
                                                .color(TEXT_MUTED)
                                                .small(),
                                        );
                                    } else {
                                        egui::ScrollArea::vertical()
                                            .max_height(92.0)
                                            .show(ui, |ui| {
                                                for pass in &self.upcoming_passes {
                                                    let aos = pass.start_time.format("%H:%M");
                                                    let los = pass.end_time.format("%H:%M UTC");
                                                    let dur = (pass.end_time - pass.start_time)
                                                        .num_seconds();
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{}-{} ({}s)  |  Peak {:.1} deg  |  Az {:.1} deg",
                                                            aos,
                                                            los,
                                                            dur,
                                                            pass.max_elevation,
                                                            pass.azimuth_start,
                                                        ))
                                                        .color(TEXT_SECONDARY)
                                                        .monospace()
                                                        .small(),
                                                    );
                                                }
                                            });
                                    }
                                });
                            });
                        });
                    }
                } else {
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Select a satellite from the table to inspect telemetry and ground passes.")
                                .color(TEXT_MUTED)
                                .small(),
                        );
                    });
                }
            });

        // ── Central Panel: KPI Cards & Satellite Table ──────────────────────
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(12, 14, 18))
                    .inner_margin(Margin::same(16)),
            )
            .show(ui, |ui| {
                // 3-column KPI strip
                ui.columns(3, |cols| {
                    Self::card_frame().show(&mut cols[0], |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("TRACKED SATELLITES").color(TEXT_MUTED).small());
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(self.satellites.len().to_string())
                                .color(TEXT_PRIMARY)
                                .monospace()
                                .size(24.0),
                        );
                    });

                    let alert_color = if self.alerts.is_empty() {
                        TEXT_PRIMARY
                    } else {
                        STATUS_CRIT
                    };
                    Self::card_frame().show(&mut cols[1], |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("CONJUNCTIONS").color(TEXT_MUTED).small());
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(self.alerts.len().to_string())
                                .color(alert_color)
                                .monospace()
                                .size(24.0),
                        );
                    });

                    Self::card_frame().show(&mut cols[2], |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("SCREENING STATUS").color(TEXT_MUTED).small());
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if self.screening_in_progress {
                                ui.spinner();
                                ui.label(
                                    RichText::new("Running")
                                        .color(TEXT_PRIMARY)
                                        .size(22.0),
                                );
                            } else {
                                Self::status_dot(ui, STATUS_OK);
                                ui.label(
                                    RichText::new("Ready")
                                        .color(TEXT_PRIMARY)
                                        .size(22.0),
                                );
                            }
                        });
                    });
                });

                ui.add_space(14.0);

                // Tracked Satellites Table
                let mut remove_index: Option<usize> = None;

                Self::card_frame().show(ui, |ui| {
                    ui.label(
                        RichText::new("Tracked Satellites")
                            .color(TEXT_PRIMARY)
                            .size(16.0)
                            .strong(),
                    );
                    ui.add_space(10.0);

                    if self.satellites.is_empty() {
                        ui.vertical_centered(|ui| {
                            ui.add_space(28.0);
                            ui.label(
                                RichText::new("No satellites tracked yet. Enter a NORAD ID above.")
                                    .color(TEXT_MUTED),
                            );
                            ui.add_space(28.0);
                        });
                    } else {
                        TableBuilder::new(ui)
                            .striped(true)
                            .resizable(true)
                            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                            .column(Column::remainder().at_least(160.0))
                            .column(Column::exact(90.0))
                            .column(Column::exact(90.0))
                            .column(Column::remainder().at_least(120.0))
                            .column(Column::exact(36.0))
                            .header(28.0, |mut header| {
                                header.col(|ui| {
                                    ui.label(RichText::new("SATELLITE").color(TEXT_MUTED).small());
                                });
                                header.col(|ui| {
                                    ui.label(RichText::new("NORAD").color(TEXT_MUTED).small());
                                });
                                header.col(|ui| {
                                    ui.label(RichText::new("ORBIT").color(TEXT_MUTED).small());
                                });
                                header.col(|ui| {
                                    ui.label(RichText::new("TLE AGE").color(TEXT_MUTED).small());
                                });
                                header.col(|_ui| {});
                            })
                            .body(|mut body| {
                                for (index, sat) in self.satellites.iter().enumerate() {
                                    let selected = self.selected_satellite_index == Some(index);

                                    body.row(36.0, |mut row| {
                                        row.col(|ui| {
                                            if ui.selectable_label(selected, &sat.name).clicked() {
                                                if self.selected_satellite_index != Some(index) {
                                                    self.selected_satellite_index = Some(index);
                                                    self.upcoming_passes.clear();
                                                }
                                            }
                                        });

                                        row.col(|ui| {
                                            ui.label(
                                                RichText::new(sat.norad_id.to_string())
                                                    .monospace()
                                                    .color(TEXT_SECONDARY),
                                            );
                                        });

                                        row.col(|ui| {
                                            Self::neutral_pill(ui, &sat.orbit_type);
                                        });

                                        row.col(|ui| {
                                            let age = sat.data_age_days();
                                            let (color, tip) = if sat.is_stale() {
                                                (
                                                    STATUS_CRIT,
                                                    "Data is stale and unsafe for collision calculation",
                                                )
                                            } else if age > 1.5 {
                                                (
                                                    STATUS_WARN,
                                                    "Data is aging. Accuracy may be degraded.",
                                                )
                                            } else {
                                                (STATUS_OK, "Fresh TLE data")
                                            };

                                            ui.horizontal(|ui| {
                                                Self::status_dot(ui, color);
                                                ui.label(
                                                    RichText::new(format!("{:.1}d ago", age))
                                                        .color(TEXT_SECONDARY)
                                                        .monospace()
                                                        .small(),
                                                )
                                                .on_hover_text(tip);
                                            });
                                        });

                                        row.col(|ui| {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new("x").color(TEXT_MUTED),
                                                    )
                                                    .frame(false),
                                                )
                                                .on_hover_text("Remove satellite")
                                                .clicked()
                                            {
                                                remove_index = Some(index);
                                            }
                                        });
                                    });
                                }
                            });
                    }
                });

                if let Some(idx) = remove_index {
                    self.satellites.remove(idx);
                    self.selected_satellite_index = match self.selected_satellite_index {
                        Some(sel) if sel == idx => {
                            self.upcoming_passes.clear();
                            None
                        }
                        Some(sel) if sel > idx => Some(sel - 1),
                        other => other,
                    };
                    self.persist();
                }
            });
    }
}
