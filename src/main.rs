use sgp4::{Constants, Elements, MinutesSinceEpoch};

fn eci_to_lat_lon_alt(position: [f64; 3]) -> (f64, f64, f64) {
    let (x, y, z) = (position[0], position[1], position[2]);
    let r = (x * x + y * y + z * z).sqrt(); // Distance form earth's center

    let lon = y.atan2(x).to_degrees();
    let lat = (z / r).asin().to_degrees();
    let earth_radius_km = 6378.0;
    let alt = r - earth_radius_km;

    (lat, lon, alt)
}

fn distace_km(pos_a: [f64; 3], pos_b: [f64; 3]) -> f64 {
    let dx = pos_b[0] - pos_a[0];
    let dy = pos_b[1] - pos_a[1];
    let dz = pos_b[2] - pos_a[2];

    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn find_closet_in_window(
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

fn find_existing_alert_index(
    alerts: &Vec<(String, String, f64, f64)>,
    set_a: &str,
    set_b: &str,
    time: f64,
) -> Option<usize> {
    for (index, (a, b, _dist, existing_time)) in alerts.iter().enumerate() {
        if a == set_a && b == set_b && (existing_time - time).abs() < 10.0 {
            return Some(index);
        }
    }
    None
}

fn upsert_alert(
    alerts: &mut Vec<(String, String, f64, f64)>,
    set_a: String,
    set_b: String,
    distance: f64,
    time: f64,
) {
    match find_existing_alert_index(alerts, &set_a, &set_b, time) {
        Some(index) => {
            // found an exixting alert for this event - inly overwrite when closer point is detected
            if distance < alerts[index].2 {
                // .2 is used to access the third elemnt in the tuple
                alerts[index] = (set_a, set_b, distance, time);
            }
        }
        None => {
            // no matching event nearby found - just add this its a new
            alerts.push((set_a, set_b, distance, time));
        }
    }
}

#[tokio::main]
async fn main() {
    let obj1_url = reqwest::get(
        "https://celestrak.org/NORAD/elements/gp.php?CATNR=25544&FORMAT=TLE",
    )
    .await
    .expect("Could not reach URL")
    .text()
    .await
    .expect("Failed to read the data");

    let obj2_url = reqwest::get(
        "https://celestrak.org/NORAD/elements/gp.php?CATNR=43013&FORMAT=TLE",
    )
    .await
    .expect("Could not reach URL")
    .text()
    .await
    .expect("Failed to read the data");

    let obj1_lines: Vec<&str> = obj1_url.lines().collect();
    let obj2_lines: Vec<&str> = obj2_url.lines().collect();

    // This parses the raw TLE text into an Elements structure.
    let obj1_elements = Elements::from_tle(
        Some(obj1_lines[0].trim().to_owned()),
        obj1_lines[1].as_bytes(),
        obj1_lines[2].as_bytes(),
    )
    .unwrap();

    // This parses the raw TLE text into an Elements structure.
    let obj2_elements = Elements::from_tle(
        Some(obj2_lines[0].trim().to_owned()),
        obj2_lines[1].as_bytes(),
        obj2_lines[2].as_bytes(),
    )
    .unwrap();

    println!("Object 1: {:?}", obj1_elements.object_name);
    println!("Epoch: {:?}", obj1_elements.epoch());

    println!("Object 2: {:?}", obj2_elements.object_name);
    println!("Epoch: {:?}", obj2_elements.epoch());

    // It takes the already-parsed Elements and prepares the constants required by the SGP4 propagator.
    let obj1_consts = Constants::from_elements(&obj1_elements).unwrap();
    let obj2_consts = Constants::from_elements(&obj2_elements).unwrap();

    let mut alerts: Vec<(String, String, f64, f64)> = Vec::new();

    for i in (0..1440).step_by(5) {
        let obj1_predection = obj1_consts.propagate(MinutesSinceEpoch(i as f64)).unwrap();

        let obj2_predection = obj2_consts.propagate(MinutesSinceEpoch(i as f64)).unwrap();

        let distance = distace_km(obj1_predection.position, obj2_predection.position);

        println!("t = {:.4} minutes | distace = {:.2} km", i, distance);

        if distance < 100.0 {
            let center_minute = i as f64;
            let window_minutes = 3.0;
            let step_seconds = 5.0;

            let (best_dis, best_time) = find_closet_in_window(
                &obj1_consts,
                &obj2_consts,
                center_minute,
                window_minutes,
                step_seconds,
            );

            println!(
                "Close approach detected at t = {} minutes | {:.2} km",
                best_time, best_dis
            );

            upsert_alert(
                &mut alerts,
                obj1_elements
                    .object_name
                    .clone()
                    .unwrap_or("Unknown".to_string()),
                obj2_elements
                    .object_name
                    .clone()
                    .unwrap_or("Unknown".to_string()),
                best_dis,
                best_time,
            );
        }
    }

    for (sat_a, sat_b, distance, time) in &alerts {
        println!(
            "{} <-> {} | closest distace: {:.2} km | time: {:.2} minutes",
            sat_a, sat_b, distance, time
        );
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