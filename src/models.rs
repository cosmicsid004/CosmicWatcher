use chrono::{
    DateTime, 
    Utc
};

use sgp4::{
    Constants,
    Elements
};

use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
pub struct GroundStationSettings {
    pub lat_deg: f64,
    pub lon_deg: f64,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ScreeningThresholds {
    pub coarse_threshold_km: f64,
    pub alert_threshold_km: f64,
    pub min_elevation_deg: f64,
}

impl Default for ScreeningThresholds {
    fn default() -> Self {
        Self { 
            coarse_threshold_km: 150.0, 
            alert_threshold_km: 50.0, 
            min_elevation_deg: 10.0 
        }
    }
}

#[derive(Clone)]
pub struct Satellite {
    pub name: String,
    pub norad_id: u32, // absolute source of truth for a satellite
    pub orbit_type: String,
    pub last_seen: String,

    // Cache the heavy physics data in memory
    pub elements: Elements,   // the raw orbital data from the TLE
    pub constants: Constants, // precomputed SGP4 parameters
    pub epoch: DateTime<Utc>,
}

impl Satellite {
    // Returns how old TLE is
    pub fn data_age_days(&self) -> f64 {
        let now = chrono::Utc::now();
        let diff = now - self.epoch;
        diff.num_seconds() as f64 / 86400.0
    }

    // Is it gone stale (industry standard is ~3 days for LEO)
    pub fn is_stale(&self) -> bool {
        //LEO degrades faster then others
        if self.orbit_type == "LEO" {
            self.data_age_days() > 3.0
        } else {
            self.data_age_days() > 7.0
        }
    }
}

pub struct ConjunctionAlert {
    pub sat_a: String,
    pub sat_b: String,
    pub closest_distance_km: f64,
    // Absolute UTC time of closest approach
    pub time_minutes: f64,
}

pub struct ScreeningResult {
    pub alerts: Vec<ConjunctionAlert>,
    pub failed_pairs: Vec<String>,
}