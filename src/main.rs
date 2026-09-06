#[derive(Debug)]
struct Satellite {
    name: String,
    norad_id: u32,
    orbit_type: String,
    last_seen: String
}

fn main() {
    let iss = Satellite {
        name: String::from("ISS (ZARYA)"),
        norad_id: 25544,
        orbit_type: String::from("LEO"),
        last_seen: String::from("2026-09-05")
    };

    println!("{:?}", iss);
}
