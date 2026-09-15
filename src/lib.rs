use chrono::{DateTime, Utc};
use sgp4::{Constants, Elements, MinutesSinceEpoch};

// lib

// Standard gravitational parameter for Earth (km^3/s^2)
const MU_EARTH: f64 = 398600.4418;
// Earth's equatorial radius in km
const EARTH_RADIUS: f64 = 6378.137;

#[derive(Clone)]
pub struct Satellite {
    pub name: String,
    pub norad_id: u32, // absolute source of truth for a satellite
    pub orbit_type: String,
    pub last_seen: String,

    // Cache the heavy physics data in memory
    pub elements: sgp4::Elements,   // the raw orbital data from the TLE
    pub constants: sgp4::Constants, // precomputed SGP4 parameters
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

pub fn distace_km(pos_a: [f64; 3], pos_b: [f64; 3]) -> f64 {
    let dx = pos_b[0] - pos_a[0];
    let dy = pos_b[1] - pos_a[1];
    let dz = pos_b[2] - pos_a[2];

    (dx * dx + dy * dy + dz * dz).sqrt()
}

pub fn find_closet_in_window(
    obj1_consts: &sgp4::Constants,
    obj2_consts: &sgp4::Constants,
    center_time: DateTime<Utc>, // absolute time
    epoch_a: DateTime<Utc>,     // Sat A's epoch
    epoch_b: DateTime<Utc>,     // Sat B's epoch
    window_minutes: f64,
    step_seconds: f64,
) -> (f64, DateTime<Utc>) {
    // return absolute time of closet approach
    let mut best_distance = f64::MAX;
    let mut best_time = center_time;

    let step_duration = chrono::Duration::milliseconds((step_seconds * 1000.0) as i64);
    let mut current_t =
        center_time - chrono::Duration::milliseconds((window_minutes * 60000.0) as i64); // how before center_minute
    let end_t = center_time + chrono::Duration::milliseconds((window_minutes * 60000.0) as i64); // how after center_minute

    while current_t <= end_t {
        let mins_a = (current_t - epoch_a).num_milliseconds() as f64 / 60000.0;
        let mins_b = (current_t - epoch_b).num_milliseconds() as f64 / 60000.0;

        let p1 = obj1_consts
            .propagate(sgp4::MinutesSinceEpoch(mins_a))
            .unwrap();
        let p2 = obj2_consts
            .propagate(sgp4::MinutesSinceEpoch(mins_b))
            .unwrap();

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
        if alerts.sat_a == set_a
            && alerts.sat_b == set_b
            && (alerts.time_minutes - time).abs() < 10.0
        {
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
                alerts[index] = ConjunctionAlert {
                    sat_a: set_a,
                    sat_b: set_b,
                    closest_distance_km: distance,
                    time_minutes: time,
                };
            }
        }

        None => {
            // no matching event nearby found - just add this its a new
            alerts.push(ConjunctionAlert {
                sat_a: set_a,
                sat_b: set_b,
                closest_distance_km: distance,
                time_minutes: time,
            });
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

pub async fn fetch_satellite_by_id_async(norad_id: u32) -> Result<Satellite, String> {
    // query by CATNR (catalog number)
    let url = format!(
        "https://celestrak.org/NORAD/elements/gp.php?CATNR={}&FORMAT=TLE",
        norad_id
    );

    let body = reqwest::get(url)
        .await
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;

    let lines: Vec<&str> = body.lines().collect();
    if lines.len() < 3 || body.contains("No GP data found") {
        return Err(format!(
            "No matching satellite found with NORAD ID {}",
            norad_id
        ));
    }

    let elements = Elements::from_tle(
        Some(lines[0].trim().to_owned()),
        lines[1].as_bytes(),
        lines[2].as_bytes(),
    )
    .map_err(|e| format!("{:?}", e))?;

    let constants = Constants::from_elements(&elements).map_err(|e| format!("{:?}", e))?;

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

pub fn screen_pair(
    sat_a: &Satellite,
    sat_b: &Satellite,
    simulation_start: DateTime<Utc>,
) -> Result<Vec<ConjunctionAlert>, String> {
    // Staleness guard
    if sat_a.is_stale() {
        return Err(format!(
            "{} date is expired ({:.1} days old). Please refresh.",
            sat_a.name,
            sat_a.data_age_days()
        ));
    }
    if sat_b.is_stale() {
        return Err(format!(
            "{} date is expired ({:.1} days old). Please refresh.",
            sat_b.name,
            sat_b.data_age_days()
        ));
    }

    if !orbits_can_intersect(&sat_a.elements, &sat_b.elements, 100.0) {
        return Ok(Vec::new());
    }

    let mut alerts: Vec<ConjunctionAlert> = Vec::new();

    for i in (0..1440).step_by(5) {
        // exact absolute time
        let target_time = simulation_start + chrono::Duration::minutes(i as i64);

        // minutes passed since the EACh satellit's epoch
        let minutes_since_epoch_a = (target_time - sat_a.epoch).num_milliseconds() as f64 / 60000.0;
        let minutes_since_spoch_b = (target_time - sat_b.epoch).num_milliseconds() as f64 / 60000.0;

        // propogate using their indivisual deltas
        let pred_a = sat_a
            .constants
            .propagate(MinutesSinceEpoch(minutes_since_epoch_a))
            .map_err(|e| format!("{:?}", e))?;
        let pred_b = sat_b
            .constants
            .propagate(MinutesSinceEpoch(minutes_since_spoch_b))
            .map_err(|e| format!("{:?}", e))?;

        // Calculate relative position(km) ans relative velocity(km)
        let r = vec_sub(pred_b.position, pred_a.position);
        let v = vec_sub(pred_b.velocity, pred_a.velocity);

        let r_dot_v = dot_product(r, v);
        let v_mag_sq = dot_product(v, v);

        let distance = distace_km(pred_a.position, pred_b.position);

        // if r_dov_v is negarive then satellite are moving each other
        if r_dot_v < 0.0 {
            // Predict exactly how many secondsd until they reach their closest point
            let tca_seconds = -r_dot_v / v_mag_sq;

            // check if it happens within next 5 min
            if tca_seconds > 0.0 && tca_seconds < 300.0 {
                // predict distance in future using pythagoras theorum
                let min_dist_sq = dot_product(r, r) - (r_dot_v * r_dot_v) / v_mag_sq;

                if min_dist_sq.sqrt() < 100.0 {
                    // BLIND SPOT DETECTED
                    let exact_threat_time =
                        target_time + chrono::Duration::milliseconds((tca_seconds * 1000.0) as i64);

                    // running fine grain search around this moment
                    let (best_dis, best_target_time) = find_closet_in_window(
                        &sat_a.constants,
                        &sat_b.constants,
                        exact_threat_time,
                        sat_a.epoch,
                        sat_b.epoch,
                        1.0,
                        1.0, // checking 1 min window every 1 second
                    );

                    let minute_form_now =
                        (best_target_time - simulation_start).num_milliseconds() as f64 / 60000.0;

                    upsert_alert(
                        &mut alerts,
                        sat_a.name.clone(),
                        sat_b.name.clone(),
                        best_dis,
                        minute_form_now,
                    );
                }
            }
        }
    }

    Ok(alerts)
}

fn to_utc(dt: chrono::NaiveDateTime) -> DateTime<Utc> {
    DateTime::<Utc>::from_naive_utc_and_offset(dt, Utc)
}

pub fn get_orbital_altitide(elements: &sgp4::Elements) -> (f64, f64) {
    // mean motion revolutions per day converted to radians per second
    let n_rad_per_sec = elements.mean_motion * 2.0 * std::f64::consts::PI / 86400.0;

    // Kepler's Third law: a = (mu / n^2)^(1/3)
    let semi_major_axis = (MU_EARTH / n_rad_per_sec.powi(2)).cbrt();

    // r_perigee = a * (1 - e)
    let r_perigee = semi_major_axis * (1.0 - elements.eccentricity);
    // r_apogee = a * (1 + e)
    let r_apogee = semi_major_axis * (1.0 + elements.eccentricity);

    // to get altintude above earth surface subtract earth's radius
    (r_perigee - EARTH_RADIUS, r_apogee - EARTH_RADIUS)
}

// checking if 2 planets are physically possible of crossing or not
pub fn orbits_can_intersect(
    elements_a: &sgp4::Elements,
    elements_b: &sgp4::Elements,
    threshold_km: f64,
) -> bool {
    let (perigee_a, apogee_a) = get_orbital_altitide(elements_a);
    let (perigee_b, apogee_b) = get_orbital_altitide(elements_b);

    // If A's highest point is lower than B's lowest point
    if apogee_a + threshold_km < perigee_b {
        return false;
    }
    // If B's gighest point is lower than A's lowest point
    if apogee_b + threshold_km < perigee_a {
        return false;
    }

    true
}

// Vector subtraction
fn vec_sub(b: [f64; 3], a: [f64; 3]) -> [f64; 3] {
    [b[0] - a[0], b[1] - a[1], b[2] - a[2]]
}

// Vector dot product
fn dot_product(v1: [f64; 3], v2: [f64; 3]) -> f64 {
    v1[0] * v2[0] + v1[1] * v2[1] + v1[2] * v2[2]
}
