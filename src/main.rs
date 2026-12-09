// main
mod models;
mod physics;
mod apis;
mod storage;
mod ground_track;
mod errors;
mod ui;
mod world_map;

use ui::{Screen, TrackerApp};
use apis::fetch_satellite_with_retry;

use eframe::egui::self;

fn main() -> eframe::Result<()> {
    let (update_tx, update_rx) = std::sync::mpsc::channel();

    let runtime = tokio::runtime::Runtime::new().unwrap();

    // inital startup channel + settings from disk
    let (startup_tx, startup_rx) = std::sync::mpsc::channel();

    // load IDs from disk
    let saved_data = storage::load_app_data();
    let is_loading = !saved_data.norad_ids.is_empty();

    // fetch for each ID
    for id in saved_data.norad_ids {
        let tx = startup_tx.clone();
        runtime.spawn(async move {
            let result = fetch_satellite_with_retry(id).await.map_err(|e| e.to_string());
            let _ = tx.send(result);
        });
    }

    drop(startup_tx);

    let (user_lat, user_lon) = match &saved_data.ground_station {
        Some(gs) => (gs.lat_deg.to_string(), gs.lon_deg.to_string()),
        None => (String::new(), String::new()),
    };

    let app = TrackerApp {
        screen: Screen::Home,
        satellites: Vec::new(),
        alerts: Vec::new(),
        search_input: String::new(),
        last_error: None,
        loading: is_loading,
        pending_receiver: Some(startup_rx),
        runtime: runtime,
        selected_satellite_index: None,
        pending_screening_receiver: None,
        screening_in_progress: false,
        last_refresh_time: 0.0,
        last_successful_screening: None,
        failed_pairs: Vec::new(),
        screening_error: None,
        update_rx,
        update_tx,
        last_update_check_time: 0.0,

        user_lat,
        user_lon,
        upcoming_passes: Vec::new(),
        thresholds: saved_data.thresholds,
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1480.0, 820.0])
            .with_resizable(false),
        ..Default::default()
    };

    eframe::run_native("CosmicWatcher", options, Box::new(|_cc| Ok(Box::new(app))))
}
