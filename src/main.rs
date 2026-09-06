use sgp4::{Constants, Elements, MinutesSinceEpoch};

fn main() {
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

    let obj1_url = reqwest::blocking::get("https://celestrak.org/NORAD/elements/gp.php?CATNR=33591&FORMAT=TLE")
        .expect("Could not reach URL")
        .text()
        .expect("Failed to read the data");

    let obj2_url = reqwest::blocking::get("https://celestrak.org/NORAD/elements/gp.php?CATNR=25544&FORMAT=TLE")
        .expect("Could not reach URL")
        .text()
        .expect("Failed to read the data");;

    let obj1_lines: Vec<&str> = obj1_url.lines().collect();
    let obj2_lines: Vec<&str> = obj2_url.lines().collect();

    let obj1_elements = Elements::from_tle(
        Some(obj1_lines[0].trim().to_owned()), 
        obj1_lines[1].as_bytes(), 
        obj1_lines[2].as_bytes()
    ).unwrap();

    let obj2_elements = Elements::from_tle(
        Some(obj2_lines[0].trim().to_owned()), 
        obj2_lines[1].as_bytes(), 
        obj2_lines[2].as_bytes()
    ).unwrap();

    println!("Object 1: {:?}", obj1_elements.object_name);
    println!("Epoch: {:?}", obj1_elements.epoch());

    println!("Object 2: {:?}", obj2_elements.object_name);
    println!("Epoch: {:?}", obj2_elements.epoch());

    let obj1_consts = Constants::from_elements(&obj1_elements).unwrap();
    let obj2_consts = Constants::from_elements(&obj2_elements).unwrap();

    for i in (0..1440).step_by(5) {
        let obj1_predection = obj1_consts.propagate(MinutesSinceEpoch(i as f64)).unwrap();

        let obj2_predection = obj2_consts.propagate(MinutesSinceEpoch(i as f64)).unwrap();

        let distance = distace_km(
            obj1_predection.position, 
            obj2_predection.position
        );

        println!(
            "t = {:.4} minutes | distace = {:.2} km", 
            i, distance
        );

        if 50.0 >= distance {
            println!("Close approach detected at t = {} minutes | {:.2} km", i, distance);
        }
    }
}
