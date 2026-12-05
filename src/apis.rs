use crate::models::Satellite;
use chrono::{
    DateTime,
    Utc
};
use sgp4::{
    Constants,
    Elements
};
use crate::errors::FetchError;
use tokio::sync::Semaphore;

use once_cell::sync::Lazy; // way to create single-assignment cells that can store values that are initialized only once, allowing for lazy initialization of data.
use std::time::Duration;

// so this basically makes a client which will later data from apis when called.
// Lazy allows us to define escape initialisation at compile time, so when we call it later then only its initialized
static HTTP_CLIENT: Lazy<reqwest::Client> = Lazy::new(|| {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent("CosmicWatcher v1.0")
        .build()
        .expect("failed to build HTTP CLIENT")
});
// Caps concurrent CelesTrak requests app-wide, regardless of how many
// satellites get spawned at once (startup load, hourly refresh, etc.)
static FETCH_LIMITER: Lazy<Semaphore> = Lazy::new(|| Semaphore::new(5));

pub async fn fetch_satellite_by_id_async(norad_id: u32) -> Result<Satellite, FetchError> {
    // query by CATNR (catalog number)
    let url = format!(
        "https://celestrak.org/NORAD/elements/gp.php?CATNR={}&FORMAT=TLE",
        norad_id
    );

    let body = HTTP_CLIENT
        .get(&url)
        .send()
        .await?
        .text()
        .await?;

    let lines: Vec<&str> = body.lines().collect();
    if lines.len() < 3 || body.contains("No GP data found") {
        return Err(FetchError::NotFound(norad_id))
    }

    let elements = Elements::from_tle(
        Some(lines[0].trim().to_owned()),
        lines[1].as_bytes(),
        lines[2].as_bytes(),
    )
    .map_err(|e| FetchError::TleParse(format!("{:?}", e)))?;

    let constants = Constants::from_elements(&elements).map_err(|e| FetchError::Sgp4Init(format!("{:?}", e)))?;

    let epoch = to_utc(elements.datetime);

    Ok(Satellite {
        name: lines[0].trim().to_string(),
        norad_id,
        orbit_type: classify_orbit(elements.mean_motion),
        last_seen: format_epoch(&elements),

        //cahced data
        elements,
        constants,
        epoch,
    })
}

/// Fetches one satellite, automatically retrying on transient network
/// failures (a dropped connection, a timeout) with a short backoff.
/// Does NOT retry NotFound/TleParse/Sgp4Init — those won't succeed on
/// a second try, so retrying would just waste time.
pub async fn fetch_satellite_with_retry(norad_id: u32) -> Result<Satellite, FetchError> {
    // Wait for a free slot before doing anything — this is what stops
    // all satellites from all hitting the network simultaneously.
    let _permit = FETCH_LIMITER.acquire().await.expect("semaphore closed");

    const MAX_ATTEMPTS: u32 = 3;
    let mut last_err = None;

    for attempts in 0..MAX_ATTEMPTS {
        match fetch_satellite_by_id_async(norad_id).await {
            Ok(sat) => return Ok(sat),
            Err(FetchError::Network(e)) => {
                last_err = Some(FetchError::Network(e));
                if attempts + 1 < MAX_ATTEMPTS {
                    let backoff_ms = 500u64 * 2u64.pow(attempts);
                    tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                }
            }
            Err(other) => return Err(other) // don't try permanent error
        }
    }

    Err(last_err.expect("loop always sets this before exiting"))
}

pub fn classify_orbit(mean_motion: f64) -> String {
    let period_minutes = 1440.0 / mean_motion;

    if period_minutes < 128.0 {
        "LEO".to_string()
    } else if period_minutes < 1400.0 {
        "MEO".to_string()
    } else {
        "GEO".to_string()
    }
}

// elements.datetime gives the parsed epoch as a proper date/time type
pub fn format_epoch(elements: &sgp4::Elements) -> String {
    format!("{}", elements.datetime)
}

fn to_utc(dt: chrono::NaiveDateTime) -> DateTime<Utc> {
    DateTime::<Utc>::from_naive_utc_and_offset(dt, Utc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_iss_like_orbit_as_leo() {
        assert_eq!(classify_orbit(15.4956), "LEO");
    }

    #[test]
    fn classifies_gps_like_orbit_as_meo() {
        assert_eq!(classify_orbit(2.0), "MEO"); // ~718 min period
    }

    #[test]
    fn classifies_geostationary_orbit_as_geo() {
        assert_eq!(classify_orbit(1.0027), "GEO"); // true sidereal day, ~1436 min
    }

    #[test]
    fn classification_boundary_pinned_at_128_minutes() {
        // Locks down current boundary behavior so a future threshold tweak
        // is a deliberate, visible diff rather than an accidental one.
        let mean_motion = 1440.0 / 128.0;
        assert_eq!(classify_orbit(mean_motion), "MEO");
    }
}