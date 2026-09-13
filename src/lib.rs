use sgp4::{Constants, Elements, MinutesSinceEpoch};
use chrono::{DateTime, Utc};

// lib
pub struct Satellite {
    pub name: String,
    pub orbit_type: String,
    pub last_seen: String,
}

pub struct ConjunctionAlert {
    pub sat_a: String,
    pub sat_b: String,
    pub closest_distance_km: f64,
    // Absolute UTC time of closest approach
    pub time_minutes: f64
}

pub fn distace_km(pos_a: [f64; 3], pos_b: [f64; 3]) -> f64 {
    let dx = pos_b[0] - pos_a[0];
    let dy = pos_b[1] - pos_a[1];
    let dz = pos_b[2] - pos_a[2];

    (dx * dx + dy * dy + dz * dz).sqrt()
}

pub fn find_closet_in_window(
    obj1_consts: &sgp4::Constants,
    obj2_consts: &sgp4::Constants,
    center_time: DateTime<Utc>,       // absolute time
    epoch_a: DateTime<Utc>,           // Sat A's epoch
    epoch_b: DateTime<Utc>,          // Sat B's epoch
    window_minutes: f64,
    step_seconds: f64,
) -> (f64, DateTime<Utc>) { // return absolute time of closet approach
    let mut best_distance = f64::MAX;
    let mut best_time = center_time;

    let step_duration = chrono::Duration::milliseconds((step_seconds * 1000.0) as i64);
    let mut current_t = center_time - chrono::Duration::microseconds((window_minutes * 60000.0) as i64); // how before center_minute
    let end_t = center_time + chrono::Duration::milliseconds((window_minutes * 60000.0) as i64); // how after center_minute

    while current_t <= end_t {
        let mins_a = (current_t - epoch_a).num_milliseconds() as f64 / 60000.0;
        let mins_b = (current_t - epoch_b).num_milliseconds() as f64 / 60000.0;

        let p1 = obj1_consts.propagate(sgp4::MinutesSinceEpoch(mins_a)).unwrap();
        let p2 = obj2_consts.propagate(sgp4::MinutesSinceEpoch(mins_b)).unwrap();

        let dx = p2.position[0] - p1.position[0];
        let dy = p2.position[1] - p1.position[1];
        let dz = p2.position[2] - p1.position[2];
        let d = (dx * dx + dy * dy + dz * dz).sqrt();

        if d < best_distance {
            best_distance = d;
            best_time = current_t;
        }

        current_t += step_duration;
    }

    (best_distance, best_time)
}

pub fn find_existing_alert_index(
    alerts: &Vec<ConjunctionAlert>,
    set_a: &str,
    set_b: &str,
    time: f64,
) -> Option<usize> {
    for (index, alerts) in alerts.iter().enumerate() {
        if alerts.sat_a == set_a && alerts.sat_b == set_b && (alerts.time_minutes - time).abs() < 10.0 {
            return Some(index);
        }
    }
    None
}

pub fn upsert_alert(
    alerts: &mut Vec<ConjunctionAlert>,
    set_a: String,
    set_b: String,
    distance: f64,
    time: f64,
) {
    match find_existing_alert_index(alerts, &set_a, &set_b, time) {
        Some(index) => {
            // found an exixting alert for this event - inly overwrite when closer point is detected
            if distance < alerts[index].closest_distance_km {
                // .2 is used to access the third elemnt in the tuple
                alerts[index] = ConjunctionAlert { sat_a: set_a, sat_b: set_b, closest_distance_km: distance, time_minutes: time };
            }
        }

        None => {
            // no matching event nearby found - just add this its a new
            alerts.push(ConjunctionAlert { sat_a: set_a, sat_b: set_b, closest_distance_km: distance, time_minutes: time });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_zero_for_identical_points() {
        let p = [1000.0, 2000.0, 3000.0];
        assert_eq!(distace_km(p, p), 0.0);
    }

    #[test]
    fn distance_known_case() {
        let a = [0.0, 0.0, 0.0];
        let b = [3.0, 4.0, 0.0];
        assert_eq!(distace_km(a, b), 5.0); // classic 3-4-5 triangle
    }
}

pub async fn fetch_satellite_by_name_async(name: String) -> Result<Satellite, String> {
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

    let elements = Elements::from_tle(
        Some(lines[0].trim().to_owned()), 
        lines[1].as_bytes(),
        lines[2].as_bytes(), 
    ).map_err(|e| format!("{:?}", e))?;

    Ok(Satellite {
        name: lines[0].trim().to_string(),
        orbit_type: classify_orbit(elements.mean_motion),
        last_seen: format_epoch(&elements),
    })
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

pub async fn screen_pair(sat_a_name: String, sat_b_name: String) -> Result<Vec<ConjunctionAlert>, String> {
    // Fetch fretch TLEs
    let url_a = format!("https://celestrak.org/NORAD/elements/gp.php?NAME={}&FORMAT=TLE", sat_a_name.replace(' ', "%20"));
    let url_b = format!("https://celestrak.org/NORAD/elements/gp.php?NAME={}&FORMAT=TLE", sat_b_name.replace(' ', "%20"));

    let body_a = reqwest::get(&url_a).await.map_err(|e| e.to_string())?.text().await.map_err(|e| e.to_string())?;
    let body_b = reqwest::get(&url_b).await.map_err(|e| e.to_string())?.text().await.map_err(|e| e.to_string())?;

    let lines_a: Vec<&str> = body_a.lines().collect();
    let lines_b: Vec<&str> = body_b.lines().collect();
    if lines_a.len() < 3 || lines_b.len() < 3 {
        return Err(format!("Could not fetch TLEs for {} and/or {}", sat_a_name, sat_b_name));
    }

    let elements_a = Elements::from_tle(Some(lines_a[0].trim().to_owned()), lines_a[1].as_bytes(), lines_a[2].as_bytes()).map_err(|e| e.to_string())?;
    let elements_b = Elements::from_tle(Some(lines_b[0].trim().to_owned()), lines_b[1].as_bytes(), lines_b[2].as_bytes()).map_err(|e| e.to_string())?;

    let const_a = Constants::from_elements(&elements_a).map_err(|e| format!("{:?}", e))?;
    let const_b = Constants::from_elements(&elements_b).map_err(|e| format!("{:?}", e))?;

    // get epoch time of bith satellite
    let epoch_a = to_utc(elements_a.datetime);
    let epoch_b = to_utc(elements_b.datetime);

    // simulation start time (Absolute UTC)
    let simulation_start = Utc::now();

    let mut alerts: Vec<ConjunctionAlert> = Vec::new();

    for i in (0..1440).step_by(5) {
        // exact absolute time 
        let target_time = simulation_start + chrono::Duration::minutes(i as i64);

        // minutes passed since the EACh satellit's epoch
        let minutes_since_epoch_a = (target_time - epoch_a).num_milliseconds() as f64 / 60000.0;
        let minutes_since_spoch_b = (target_time - epoch_b).num_milliseconds() as f64 / 60000.0;

        // propogate using their indivisual deltas
        let pred_a = const_a.propagate(MinutesSinceEpoch(minutes_since_epoch_a)).map_err(|e| format!("{:?}", e))?;
        let pred_b = const_b.propagate(MinutesSinceEpoch(minutes_since_spoch_b)).map_err(|e| format!("{:?}", e))?;

        let distance = distace_km(pred_a.position, pred_b.position);

        if distance < 100.0 {
            // we must pass the target_time and epochs down to the fine-grain searcher
            let (best_dis, best_target_time) = find_closet_in_window(
                &const_a, &const_b,
                target_time, // absolute value of time
                epoch_a, epoch_b,
                3.0, 5.0
            );

            let minutes_from_now = (best_target_time - simulation_start).num_milliseconds() as f64 / 60000.0;

            upsert_alert(
                &mut alerts, 
                sat_a_name.clone(),
                sat_b_name.clone(), 
                best_dis, 
                minutes_from_now
            );
        }
    }

    Ok(alerts)
}

fn to_utc(dt: chrono::NaiveDateTime) -> DateTime<Utc> {
    DateTime::<Utc>::from_naive_utc_and_offset(dt, Utc)
}