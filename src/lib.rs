use sgp4::{Constants, Elements, MinutesSinceEpoch};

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
    center_minute: f64,
    window_minutes: f64,
    step_seconds: f64,
) -> (f64, f64) {
    let mut best_distance = f64::MAX;
    let mut best_time = center_minute;

    let step_minute = step_seconds / 60.0;
    let mut t = center_minute - window_minutes; // how before center_minute
    let end = center_minute + window_minutes; // how after center_minute

    while t <= end {
        let p1 = obj1_consts.propagate(sgp4::MinutesSinceEpoch(t)).unwrap();
        let p2 = obj2_consts.propagate(sgp4::MinutesSinceEpoch(t)).unwrap();

        let dx = p2.position[0] - p1.position[0];
        let dy = p2.position[1] - p1.position[1];
        let dz = p2.position[2] - p1.position[2];
        let d = (dx * dx + dy * dy + dz * dz).sqrt();

        if d < best_distance {
            best_distance = d;
            best_time = t;
        }

        t += step_minute;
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

    let mut alerts: Vec<ConjunctionAlert> = Vec::new();

    for i in (0..1440).step_by(5) {
        let pred_a = const_a.propagate(MinutesSinceEpoch(i as f64)).map_err(|e| format!("{:?}", e))?;
        let pred_b = const_b.propagate(MinutesSinceEpoch(i as f64)).map_err(|e| format!("{:?}", e))?;

        let distance = distace_km(pred_a.position, pred_b.position);

        if distance < 10000.0 {
            let (best_dis, best_time) = find_closet_in_window(&const_a, &const_b, i as f64, 3.0, 5.0);
            upsert_alert(&mut alerts, sat_a_name.clone(), sat_b_name.clone(), best_dis, best_time);
        }
    }

    Ok(alerts)
}