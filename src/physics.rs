use crate::errors::ScreeningError;
use crate::models::{
    Satellite,
    ConjunctionAlert,
    ScreeningThresholds,
};
use chrono::{
    DateTime, Utc
};
use sgp4::{
    MinutesSinceEpoch
};

// Standard gravitational parameter for Earth (km^3/s^2)
const MU_EARTH: f64 = 398600.4418;
// Earth's equatorial radius in km
const EARTH_RADIUS: f64 = 6378.137;

pub fn screen_pair(
    sat_a: &Satellite,
    sat_b: &Satellite,
    simulation_start: DateTime<Utc>,
    thresholds: &ScreeningThresholds
) -> Result<Vec<ConjunctionAlert>, ScreeningError> {

    if sat_a.norad_id == sat_b.norad_id {
        return Ok(Vec::new());
    }

    if are_docked_or_formation(&sat_a.elements, &sat_b.elements) {
        return Ok(Vec::new());
    }

    if sat_a.is_stale() {
        return Err(ScreeningError::StaleData { name: sat_a.name.clone(), age_days: sat_a.data_age_days() });
    }
    if sat_b.is_stale() {
        return Err(ScreeningError::StaleData { name: sat_b.name.clone(), age_days: sat_b.data_age_days() });
    }

    if !orbits_can_intersect(&sat_a.elements, &sat_b.elements, 100.0) {
        return Ok(Vec::new());
    }

    let mut alerts: Vec<ConjunctionAlert> = Vec::new();

    let total_steps = 1440 * 2;
    let coarse_threshold_km = thresholds.coarse_threshold_km;
    let alert_threshold_km = thresholds.alert_threshold_km;

    for step in 0..total_steps {
        let elapsed_seconds = step as f64 * 30.0;
        let target_time = simulation_start + chrono::Duration::milliseconds((elapsed_seconds * 1000.0) as i64);

        let mins_a = (target_time - sat_a.epoch).num_milliseconds() as f64 / 60000.0;
        let mins_b = (target_time - sat_b.epoch).num_milliseconds() as f64 / 60000.0;

        let pred_a = match sat_a.constants.propagate(MinutesSinceEpoch(mins_a)) {
            Ok(p) => p,
            Err(e) => return Err(ScreeningError::PropagationFailed(format!("{:?}", e))),
        };
        let pred_b = match sat_b.constants.propagate(MinutesSinceEpoch(mins_b)) {
            Ok(p) => p,
            Err(e) => return Err(ScreeningError::PropagationFailed(format!("{:?}", e))),
        };

        let dist = distance_km(pred_a.position, pred_b.position);

        if dist < coarse_threshold_km {
            let (closest_dist, closest_time) = find_closet_in_window(
                &sat_a.constants,
                &sat_b.constants,
                target_time,
                sat_a.epoch,
                sat_b.epoch,
                30.0, 1.0
            );

            if closest_dist < alert_threshold_km {
                let time_minutes = (closest_time - simulation_start).num_milliseconds() as f64 / 60000.0;
                upsert_alert(
                    &mut alerts,
                    sat_a.name.clone(),
                    sat_b.name.clone(),
                    closest_dist,
                    time_minutes
                );
            }
        }
    }

    Ok(alerts)
}

pub fn find_closet_in_window(
    obj1_consts: &sgp4::Constants,
    obj2_consts: &sgp4::Constants,
    center_time: DateTime<Utc>, // absolute time
    epoch_a: DateTime<Utc>,     // Sat A's epoch
    epoch_b: DateTime<Utc>,     // Sat B's epoch
    half_window_second: f64,
    step_seconds: f64,
) -> (f64, DateTime<Utc>) {
    // return absolute time of closet approach
    let mut best_distance = f64::MAX;
    let mut best_time = center_time;

    let total_steps = ((2.0 * half_window_second) / step_seconds).round() as i64;
    let start_time = center_time - chrono::Duration::milliseconds((half_window_second * 1000.0) as i64);

    for s in 0..=total_steps {
        let current_t = start_time + chrono::Duration::milliseconds((s as f64 * step_seconds * 1000.0) as i64);

        let mins_a = (current_t - epoch_a).num_milliseconds() as f64 / 60000.0;
        let mins_b = (current_t - epoch_b).num_milliseconds() as f64 / 60000.0;

        if let (Ok(p1), Ok(p2)) = (
            obj1_consts.propagate(MinutesSinceEpoch(mins_a)),
            obj2_consts.propagate(
                MinutesSinceEpoch(mins_b)),
        ) {
            let d = distance_km(p1.position, p2.position);
            if d < best_distance {
                best_distance = d;
                best_time = current_t;
            }
        }
    }

    (best_distance, best_time)
}

pub fn get_orbital_altitude(elements: &sgp4::Elements) -> (f64, f64) {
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
    let (perigee_a, apogee_a) = get_orbital_altitude(elements_a);
    let (perigee_b, apogee_b) = get_orbital_altitude(elements_b);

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

pub fn distance_km(pos_a: [f64; 3], pos_b: [f64; 3]) -> f64 {
    let dx = pos_b[0] - pos_a[0];
    let dy = pos_b[1] - pos_a[1];
    let dz = pos_b[2] - pos_a[2];

    (dx * dx + dy * dy + dz * dz).sqrt()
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

// if the satellite are physically docked or in strict formation
pub fn are_docked_or_formation(elements_a: &sgp4::Elements, elements_b: &sgp4::Elements) -> bool {
    // inlcination difference (radians)
    let inc_diff = (elements_a.inclination - elements_b.inclination).abs();
    // right ascension difference (radians)
    let raan_diff = (elements_a.right_ascension - elements_b.right_ascension).abs();
    // mean motion difference
    let mm_diff = (elements_a.mean_motion - elements_b.mean_motion).abs();

    // if virtually identical they are same physical clusters
    inc_diff < 0.005 && raan_diff < 0.005 && mm_diff < 0.01
}

#[cfg(test)]
mod tests {
    use super::*;

    // Two independently-checksummed TLE fixtures with deliberately different
    // orbits (so they don't trip are_docked_or_formation against each other).
    // Not live data — built offline so these tests never depend on the network.
    const ISS_LINE0: &str = "ISS (ZARYA)";
    const ISS_LINE1: &str =
        "1 25544U 98067A   24001.50000000  .00016717  00000-0  10270-3 0  9997";
    const ISS_LINE2: &str =
        "2 25544  51.6400 208.9163 0006317  69.9862  25.2906 15.49560971426209";

    const SSO_LINE0: &str = "SSO-TEST";
    const SSO_LINE1: &str =
        "1 43013U 17073A   24001.50000000  .00000500  00000-0  20000-4 0  9992";
        const SSO_LINE2: &str =
        "2 43013  98.1200 120.0000 0001200  90.0000 270.0000 14.20000000123459";

    fn iss_elements() -> sgp4::Elements {
        sgp4::Elements::from_tle(Some(ISS_LINE0.into()), ISS_LINE1.as_bytes(), ISS_LINE2.as_bytes())
            .expect("fixture TLE should always parse")
    }

    fn sso_elements() -> sgp4::Elements {
        sgp4::Elements::from_tle(Some(SSO_LINE0.into()), SSO_LINE1.as_bytes(), SSO_LINE2.as_bytes())
            .expect("fixture TLE should always parse")
    }

    fn satellite_from(elements: sgp4::Elements, norad_id: u32) -> Satellite {
        let constants = sgp4::Constants::from_elements(&elements).expect("fixture should init");
        let epoch = DateTime::<Utc>::from_naive_utc_and_offset(elements.datetime, Utc);
        Satellite {
            name: "TEST".to_string(),
            norad_id,
            orbit_type: "LEO".to_string(),
            last_seen: String::new(),
            elements,
            constants,
            epoch,
        }
    }

    #[test]
    fn distance_km_zero_for_identical_points() {
        let p = [1000.0, 2000.0, 3000.0];
        assert_eq!(distance_km(p, p), 0.0);
    }

    #[test]
    fn distance_km_matches_3_4_5_triangle() {
        let a = [0.0, 0.0, 0.0];
        let b = [3.0, 4.0, 0.0];
        assert!((distance_km(a, b) - 5.0).abs() < 1e-9);
    }

    #[test]
    fn get_orbital_altitude_matches_independently_computed_values() {
        let (perigee, apogee) = get_orbital_altitude(&iss_elements());
        // Computed by hand from this fixture's mean motion (15.49560971 rev/day)
        // and eccentricity (0.0006317) via a = (mu/n^2)^(1/3), r = a*(1 ∓ e) - R_earth.
        assert!((perigee - 413.716).abs() < 0.01, "perigee was {perigee}");
        assert!((apogee - 422.303).abs() < 0.01, "apogee was {apogee}");
    }

    #[test]
    fn orbits_can_intersect_true_for_identical_shells() {
        let e = iss_elements();
        assert!(orbits_can_intersect(&e, &e, 0.0));
    }

    #[test]
    fn orbits_can_intersect_false_when_shells_dont_overlap() {
        let (iss_perigee, iss_apogee) = get_orbital_altitude(&iss_elements());
        let (sso_perigee, sso_apogee) = get_orbital_altitude(&sso_elements());
        // Sanity-check the fixtures actually occupy different altitude bands
        // before trusting the orbits_can_intersect result below.
        assert!(iss_apogee < sso_perigee || sso_apogee < iss_perigee,
            "fixtures overlap ({iss_perigee}-{iss_apogee} vs {sso_perigee}-{sso_apogee}), test needs different fixtures");
        assert!(!orbits_can_intersect(&iss_elements(), &sso_elements(), 0.0));
    }

    #[test]
    fn are_docked_or_formation_true_for_identical_elements() {
        let e = iss_elements();
        assert!(are_docked_or_formation(&e, &e));
    }

    #[test]
    fn are_docked_or_formation_false_for_different_orbits() {
        assert!(!are_docked_or_formation(&iss_elements(), &sso_elements()));
    }

    #[test]
    fn upsert_alert_adds_new_alert_when_none_nearby() {
        let mut alerts = Vec::new();
        upsert_alert(&mut alerts, "A".into(), "B".into(), 10.0, 100.0);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].closest_distance_km, 10.0);
    }

    #[test]
    fn upsert_alert_keeps_closer_distance_within_dedup_window() {
        let mut alerts = Vec::new();
        upsert_alert(&mut alerts, "A".into(), "B".into(), 10.0, 100.0);
        upsert_alert(&mut alerts, "A".into(), "B".into(), 5.0, 102.0); // closer, 2 min later
        assert_eq!(alerts.len(), 1, "should update in place, not duplicate");
        assert_eq!(alerts[0].closest_distance_km, 5.0);
    }

    #[test]
    fn upsert_alert_ignores_farther_distance_within_dedup_window() {
        let mut alerts = Vec::new();
        upsert_alert(&mut alerts, "A".into(), "B".into(), 5.0, 100.0);
        upsert_alert(&mut alerts, "A".into(), "B".into(), 10.0, 101.0); // worse reading
        assert_eq!(alerts[0].closest_distance_km, 5.0);
    }

    #[test]
    fn upsert_alert_creates_separate_entry_outside_dedup_window() {
        let mut alerts = Vec::new();
        upsert_alert(&mut alerts, "A".into(), "B".into(), 10.0, 100.0);
        upsert_alert(&mut alerts, "A".into(), "B".into(), 8.0, 120.0); // 20 min later: different event
        assert_eq!(alerts.len(), 2);
    }

    #[test]
    fn screen_pair_skips_identical_norad_id() {
        let sat = satellite_from(iss_elements(), 25544);
        let thresholds = ScreeningThresholds::default();
        let result = screen_pair(&sat, &sat, Utc::now(), &thresholds).unwrap();
        assert!(result.is_empty());
    }

    #[test]
    fn screen_pair_skips_docked_pair() {
        let sat_a = satellite_from(iss_elements(), 1);
        let sat_b = satellite_from(iss_elements(), 2); // identical elements -> "docked"
        let thresholds = ScreeningThresholds::default();
        let result = screen_pair(&sat_a, &sat_b, Utc::now(), &thresholds).unwrap();
        assert!(result.is_empty());
    }

    #[test]
    fn screen_pair_rejects_stale_satellite() {
        let mut stale_sat = satellite_from(iss_elements(), 1);
        stale_sat.epoch = Utc::now() - chrono::Duration::days(10); // forces is_stale() true
        let fresh_sat = satellite_from(sso_elements(), 2);
        let thresholds = ScreeningThresholds::default();
        let result = screen_pair(&stale_sat, &fresh_sat, Utc::now(), &thresholds);
        assert!(matches!(result, Err(ScreeningError::StaleData { .. })));
    }
}