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

            // gets sll the constants need for SGP4 propagations calculations
            let constants = Constants::from_elements(&elements).unwrap();

            for i in (0..=180).step_by(30) {
                let prediction = constants.propagate(MinutesSinceEpoch(i as f64)).unwrap();
                println!("Postion (km): {:?}", prediction.position);
                println!("Velocity (km/s): {:?}", prediction.velocity);
            }
        }
        Err(err) => {
            eprintln!("Failed to parse TLE: {err:?}");
        }
    }
}
