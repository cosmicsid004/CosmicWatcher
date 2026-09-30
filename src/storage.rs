use crate::models::{
    GroundStationSettings,
    ScreeningThresholds,
};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::PathBuf
};

#[derive(Serialize, Deserialize, Default)]
pub struct AppData {
    pub norad_ids: Vec<u32>,
    pub ground_station: Option<GroundStationSettings>,

    #[serde(default)] // old files before this change
    pub thresholds: ScreeningThresholds,
}

fn data_file_path() -> Option<PathBuf> { // Returns an optional file path
    let dirs = ProjectDirs::from("dev", "CosmicWatcher", "CosmicWatcher")?; // Gets the app's OS-specific data directory
    let dir = dirs.data_dir(); // Gets the directory where app data should be stored
    let _ = fs::create_dir_all(dir); // Creates the directory if it doesn't exist
    Some(dir.join("app_data.json")) // Returns the full path to app_data.json
}

pub fn load_app_data() -> AppData {
    let Some(path) = data_file_path() else {
        return AppData::default();
    };

    fs::read_to_string(&path)
        .ok()
        .and_then(|contents| serde_json::from_str(&contents).ok())
        .unwrap_or_default()
}

pub fn save_app_data(data: &AppData) {
    let Some(path) = data_file_path() else {
        eprintln!("Could not resolve app data directory; settings will not persist.");
        return;
    };

    match serde_json::to_string_pretty(data) {
        Ok(json) => {
            if let Err(e) = fs::write(&path, json) {
                eprintln!("Failed to save app data to {:?}: {}", path, e);
            }
        }
        Err(e) => eprintln!("Failed to serialize app data: {}", e),
    };
}
