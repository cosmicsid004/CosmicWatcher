mod dashboard;
mod home;
mod map_screen;
pub mod theme;

use crate::apis::fetch_satellite_with_retry;
use crate::models::{
    ConjunctionAlert, GroundStationSettings, Satellite, ScreeningResult, ScreeningThresholds,
};
use crate::physics::screen_pair;
use crate::storage::{self, AppData};
use eframe::egui;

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
            Screen::Home => self.show_home(ui),
            Screen::Map => self.show_map_screen(ui),
            Screen::Dashboard => self.show_dashboard(ui, now),
        }
    }
}
