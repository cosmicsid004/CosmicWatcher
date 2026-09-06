use sgp4::{Constants, Elements, MinutesSinceEpoch};

// #[derive(Debug)]
// struct Satellite {
//     name: String,
//     norad_id: u32,
//     orbit_type: String,
//     last_seen: String
// }

fn main() {
    // let iss = Satellite {
    //     name: String::from("ISS (ZARYA)"),
    //     norad_id: 25544,
    //     orbit_type: String::from("LEO"),
    //     last_seen: String::from("2026-09-05")
    // };

    // println!("{:?}", iss);

    let tle_line0 = "ISS (ZARYA)";
    let tle_line1 = "1 25544U 98067A   08264.51782528 -.00002182  00000-0 -11606-4 0  2927";
    let tle_line2 = "2 25544  51.6416 247.4627 0006703 130.5360 325.0288 15.72125391563537";

    match Elements::from_tle(
        Some(tle_line0.to_owned()),
        tle_line1.as_bytes(),
        tle_line2.as_bytes(),
    ) {
        Ok(elements) => {
            // println!("Name: {:?}", elements.object_name);
            // println!("Inclination (deg): {}", elements.inclination);
            // println!("Eccentricity: {}", elements.eccentricity);
            // println!("Mean motion (revs/day): {}", elements.mean_motion);
            // println!("RAAN: {}", elements.right_ascension);
            // println!("Argument of perigee: {}", elements.argument_of_perigee);
            // println!("Mean anomaly: {}", elements.mean_anomaly);
            println!("Epoch old: {:?}", elements.epoch());

            // gets sll the constants need for SGP4 propagations calculations
            let constants = Constants::from_elements(&elements).unwrap();

            // for i in (0..=180).step_by(30) {
            //     let prediction = constants.propagate(MinutesSinceEpoch(i as f64)).unwrap();
            //     println!("Postion (km): {:?}", prediction.position);
            //     println!("Velocity (km/s): {:?}", prediction.velocity);
            // }
        }
        Err(err) => {
            eprintln!("Failed to parse TLE: {err:?}");
        }
    }

    fn eci_to_lat_lon_alt(position: [f64; 3]) -> (f64, f64, f64) {
        let (x, y, z) = (position[0], position[1], position[2]);
        let r = (x * x + y * y + z * z).sqrt(); // Distance form earth's center

        let lon = y.atan2(x).to_degrees();
        let lat = (z / r).asin().to_degrees();
        let earth_radius_km = 6378.0;
        let alt = r - earth_radius_km;

        (lat, lon, alt)
    }

    let url = "https://celestrak.org/NORAD/elements/gp.php?CATNR=25544&FORMAT=TLE";

    let body = reqwest::blocking::get(url)
        .expect("request failed")
        .text()
        .expect("failed to read response received");

    let lines: Vec<&str> = body.lines().collect();
    // line[0] = name; line[1] = line1; line[2] = line2

    let elements = Elements::from_tle(
        Some(lines[0].trim().to_owned()),
        lines[1].as_bytes(),
        lines[2].as_bytes(),
    )
    .unwrap();

    println!("Fetched: {:?}", elements.object_name);
    println!("Epoch: {:?}", elements.epoch());

    let consts = Constants::from_elements(&elements).unwrap();

    // calculation ignores Earth's rotation since the TLE epoch, so it's not a true "ground track" longitude
    for i in (0..=180).step_by(10) {
        let prediction = consts.propagate(MinutesSinceEpoch(i as f64)).unwrap();
        println!("Postion (km): {:?}", prediction.position);
        let (lat, lon, alt) = eci_to_lat_lon_alt(prediction.position);
        println!("Lat: {:.6}, Lon: {:.6}, Alt: {:.2} km", lat, lon, alt);
        println!("Velocity (km/s): {:?}", prediction.velocity);
    }
}
