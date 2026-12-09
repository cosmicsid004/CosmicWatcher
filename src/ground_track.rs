use chrono::{
    DateTime, Utc
};
use std::f64::consts::PI;

// WGS84 Earth constants: WGS84 stands for World Geodetic System 1984. It's the standard mathematical model used to describe the shape and size of Earth and to define positions on it.
const EARTH_RADIUS_A: f64 = 6378.137; //km
const EARTH_ECCENTRICITY_SQ: f64 = 0.00669437999014; // how much the Earth is flattened compared with a perfect sphere.

pub struct GroundStation {
    pub lat_deg: f64,
    pub lon_deg: f64,
    pub alt_km: f64,
}

pub struct LookAngle {
    pub elevation_deg: f64,
    pub azimuth_deg: f64, // compass direction from the observer toward the satellite, measured in degrees.
    pub range_km: f64,
}

//TEME = satellite's space coordinates
// ECEF = satellite's Earth-fixed coordinates
// ENU = satellite's coordinates relative to observer
// Azimuth = which direction
// Elevation = how high
// Range = how far

// Calculate Greenwich Mean Sidereal Time (GMST) in radians: Greenwich Mean Sidereal Time is an angle representing the orientation of the Earth relative to the distant stars, measured at the Greenwich meridian.
pub(crate) fn datetime_to_gmst(dt: DateTime<Utc>) -> f64 {
    // to Julian date
    let jd = 2440587.5 + dt.timestamp() as f64 / 86400.0 + dt.timestamp_subsec_nanos() as f64 / 86_400_000_000_000.0;
    let d = jd - 2451545.0;

    // GMST in hours
    let gmst_hours = 18.697374558 + 24.06570982441908 * d;

    // convert to radians and wrap between 0 and 2*PI
    // (rem_euclid already guarantees a non-negative result, so no extra correction is needed)
    gmst_hours.rem_euclid(24.0) * 15.0 * PI / 180.0
}

// Main visibility function
pub fn calculate_look_angle(
    sat_pos_teme: [f64; 3],
    dt: DateTime<Utc>,
    station: &GroundStation,
) -> LookAngle {
    let lat_rad = station.lat_deg * PI / 180.0;
    let lon_rad = station.lon_deg * PI / 180.0;

    // TEME to ECEF
    let gmst = datetime_to_gmst(dt);
    let cos_g = gmst.cos();
    let sin_g = gmst.sin();

    let sat_x_ecef = sat_pos_teme[0] * cos_g + sat_pos_teme[1] * sin_g;
    let sat_y_ecef = -sat_pos_teme[0] * sin_g + sat_pos_teme[1] * cos_g;
    let sat_z_ecef = sat_pos_teme[2];

    // Ground station to ECEF
    let sin_lat = lat_rad.sin();
    let cos_lat = lat_rad.cos();
    let sin_lon = lon_rad.sin();
    let cos_lon = lon_rad.cos();

    let n_val = EARTH_RADIUS_A / (1.0 - EARTH_ECCENTRICITY_SQ * sin_lat * sin_lat).sqrt();

    let obs_x = (n_val + station.alt_km) * cos_lat * cos_lon;
    let obs_y = (n_val + station.alt_km) * cos_lat * sin_lon;
    let obs_z = (n_val * (1.0 - EARTH_ECCENTRICITY_SQ) + station.alt_km) * sin_lat;

    // Relative vector (Observer to Satellite)
    let rx = sat_x_ecef - obs_x;
    let ry = sat_y_ecef - obs_y;
    let rz = sat_z_ecef - obs_z;

    // ECEF to ENU (East, North, Up)
    let east = -sin_lon * rx + cos_lon * ry;
    let north = -sin_lat * cos_lon * rx - sin_lat * sin_lon * ry + cos_lat * rz;
    let up = cos_lat * cos_lon * rx + cos_lat * sin_lon * ry + sin_lat * rz;

    // Calculate Elevation, Azimuth and Range
    let range_km = (east * east + north * north + up * up).sqrt();

    let elevation_rad = up.atan2((east * east + north * north).sqrt());
    let mut azimuth_rad = east.atan2(north);

    if azimuth_rad < 0.0 {
        azimuth_rad += 2.0 * PI;
    }

    LookAngle { 
        elevation_deg: elevation_rad * 180.0 / PI, 
        azimuth_deg: azimuth_rad * 180.0 / PI, 
        range_km 
    }
}

use crate::models::Satellite;
use sgp4::MinutesSinceEpoch;

const COARSE_STEP_SECS: i64 = 10;
const FINE_STEP_SECS: i64 = 2; // denser sampling once inside a pass, for max elevation estimate
const CROSSING_REFINE_ITERS: u32 = 20; // bisection iteration -> sub-second precision on AOS/LOS

#[derive(Clone)]
pub struct PassEvent {
    pub start_time: DateTime<Utc>,
    pub end_time: DateTime<Utc>,
    pub max_elevation: f64,
    pub azimuth_start: f64
}

// Propogate the satellite and compute its look angle at 'time'
// Returns None if SGP4 propogation failes at this instant
fn look_angle_at (
    sat: &Satellite,
    station: &GroundStation,
    time: DateTime<Utc>,
) -> Option<LookAngle> {
    let min_since_epoch = (time - sat.epoch).num_milliseconds() as f64 / 60000.0;
    sat.constants.propagate(MinutesSinceEpoch(min_since_epoch)).ok().map(|pred| calculate_look_angle(pred.position, time, station))
}

// Binary search b/w 'lo' and 'hi'
// (elevation > threshold) 
fn refine_crossing (
    sat: &Satellite,
    station: &GroundStation,
    mut lo: DateTime<Utc>,
    mut hi: DateTime<Utc>,
    min_elevation_deg: f64,
) -> DateTime<Utc> {
    for _ in 0..CROSSING_REFINE_ITERS {
        let mid = lo + (hi - lo) / 2;
        match look_angle_at(sat, station, mid) {
            Some(look) if look.elevation_deg > min_elevation_deg => hi = mid,
            Some(_) => lo = mid,

            // Propogation failed
            None => break,
        }
    }

    hi
}

pub fn predict_passes (
    sat: &Satellite,
    station: &GroundStation,
    start_time: DateTime<Utc>,
    min_elevation_deg: f64,
) -> Vec<PassEvent> {
    let mut passes = Vec::new();

    let mut in_pass = false;
    let mut current_pass_start = start_time;
    let mut current_pass_max_el = 0.0;
    let mut current_pass_az = 0.0;

    let mut prev_time = start_time;
    let mut prev_elevation: Option<f64> = look_angle_at(sat, station, start_time).map(|l| l.elevation_deg);

    let mut second: i64 = 0;
    while second < 86400 {
        let step = if in_pass { FINE_STEP_SECS } else { COARSE_STEP_SECS };
        second += step;
        let target_time = start_time + chrono::Duration::seconds(second.min(86400));

        let look = look_angle_at(sat, station, target_time);

        match (prev_elevation, look.as_ref().map(|l| l.elevation_deg)) {
            // Rising edge: crossed above visibility threshold
            (Some(prev_el), Some(cur_el)) 
                if prev_el <= min_elevation_deg && cur_el > min_elevation_deg => {
                    let aos = refine_crossing(sat, station, prev_time, target_time, min_elevation_deg);
                    in_pass = true;
                    current_pass_start = aos;
                    current_pass_max_el = cur_el;
                    current_pass_az = look.as_ref().unwrap().azimuth_deg;
                }

            // Still in pass: track higest point in the sky
            (Some(_), Some(cur_el)) if in_pass && cur_el > min_elevation_deg => {
                if cur_el > current_pass_max_el {
                    current_pass_max_el = cur_el;
                }
            }

            // Falling edge: crossed below visibility range
            (Some(prev_el), Some(cur_el)) if in_pass && prev_el > min_elevation_deg && cur_el <= min_elevation_deg => {
                let los = refine_crossing(sat, station, prev_time, target_time, min_elevation_deg);
                passes.push(PassEvent { 
                    start_time: current_pass_start, 
                    end_time: los, 
                    max_elevation: current_pass_max_el, 
                    azimuth_start: current_pass_az 
                });
                in_pass = false;
            }

            // Propogation failed while in the mid pass
            // taking the last goof sample
            (Some(_), None) if in_pass => {
                passes.push(PassEvent { 
                    start_time: current_pass_start, 
                    end_time: prev_time, 
                    max_elevation: current_pass_max_el, 
                    azimuth_start: current_pass_az 
                });
                in_pass = false;
            }
            _ => {}
        }

        prev_time = target_time;
        prev_elevation = look.map(|l| l.elevation_deg);
    }

    // if still in progress after 24h window flush it in passes
    if in_pass {
        passes.push(PassEvent { start_time: current_pass_start, end_time: prev_time, max_elevation: current_pass_max_el, azimuth_start: current_pass_az });
    }

    passes
}

// EARTH_RADIUS_A        : WGS84 equatorial radius of the Earth, in km.
// EARTH_ECCENTRICITY_SQ : WGS84 ellipsoid eccentricity squared (how flattened the Earth is vs. a sphere).
// MIN_ELEVATION_DEG     : Minimum elevation (deg) counted as "visible" — filters out horizon clutter.
// COARSE_STEP_SECS      : Time step (s) used while scanning outside a pass (cheap, low-resolution).
// FINE_STEP_SECS        : Time step (s) used while inside a pass (denser, for accurate max elevation).
// CROSSING_REFINE_ITERS : Number of bisection iterations used to pin down AOS/LOS to sub-second precision.
//
// -- STRUCTS & FIELDS --
// GroundStation     : Observer's location (lat_deg, lon_deg, alt_km).
// lat_deg / lon_deg : Observer's latitude/longitude in degrees.
// alt_km            : Observer's altitude above the WGS84 ellipsoid, in km.
// LookAngle         : Result of a visibility calculation at one instant (elevation, azimuth, range).
// elevation_deg     : Angle above the horizon, in degrees (0 = horizon, 90 = overhead).
// azimuth_deg       : Compass heading toward the satellite, in degrees (0 = North, clockwise).
// range_km          : Straight-line distance from observer to satellite, in km.
// PassEvent         : One predicted visibility window (start_time, end_time, max_elevation, azimuth_start).
// start_time        : Refined AOS timestamp of the pass.
// end_time          : Refined LOS timestamp of the pass.
// max_elevation     : Highest elevation (deg) reached during the pass.
// azimuth_start     : Azimuth (deg) at the moment of AOS.
//
// -- calculate_look_angle() LOCALS --
// sat_pos_teme      : Satellite's [x, y, z] position in the TEME frame (input, from SGP4).
// dt                : The UTC instant the look angle is being computed for.
// station           : Reference to the GroundStation being observed from.
// lat_rad / lon_rad : Observer's latitude/longitude converted to radians.
// gmst              : GMST at time `dt`, in radians.
// cos_g / sin_g     : cos(gmst) / sin(gmst) — reused for the TEME->ECEF rotation.
// sat_x_ecef/y/z_ecef : Satellite position rotated into the ECEF frame.
// sin_lat/cos_lat/sin_lon/cos_lon : Trig values of the observer's lat/lon, reused across the ECEF/ENU math.
// n_val             : Prime vertical radius of curvature N(lat) — part of the WGS84 geodetic->ECEF formula.
// obs_x/obs_y/obs_z : Ground station position in the ECEF frame.
// rx / ry / rz      : Vector from observer to satellite, in ECEF (satellite ECEF minus observer ECEF).
// east / north / up : The same relative vector, rotated into the observer's local ENU frame.
// elvevation_rad    : Elevation angle in radians (note: kept the original variable name/typo from the source).
// azimuth_rad       : Azimuth angle in radians, wrapped into [0, 2*PI).
//
// -- look_angle_at() LOCALS --
// sat               : Reference to the Satellite (holds SGP4 constants + TLE epoch).
// time              : The UTC instant to propagate to and compute a look angle for.
// min_since_epoch   : Minutes elapsed between `time` and the satellite's TLE epoch (SGP4 input unit).
// pred              : SGP4 propagation result (satellite position/velocity) at that time, if successful.
//
// -- refine_corssing() LOCALS --
// lo / hi           : Bisection search bounds — timestamps known to be below/above the elevation threshold.
// mid               : Midpoint timestamp tested on each bisection iteration.
//
// -- predict_passes() LOCALS --
// passes            : The Vec<PassEvent> being accumulated and returned.
// in_pass           : Bool flag — true while currently inside a visible pass.
// current_pass_start: AOS time of the pass currently being tracked (before it's pushed to `passes`).
// current_pass_max_el: Running maximum elevation of the pass currently being tracked.
// current_pass_az   : Azimuth at AOS of the pass currently being tracked.
// prev_time         : Timestamp of the previous sample in the scan loop.
// prev_elevation    : Elevation (if propagation succeeded) at `prev_time`.
// second            : Loop counter — seconds elapsed since `start_time`.
// step              : Current sampling step size in seconds (COARSE_STEP_SECS or FINE_STEP_SECS).
// target_time       : Timestamp of the current sample in the scan loop.
// look              : Option<LookAngle> result at `target_time` (None if propagation failed).
// aos               : Refined AOS timestamp returned by refine_corssing() on a rising edge.
// los               : Refined LOS timestamp returned by refine_corssing() on a falling edge.
 


#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn gmst_matches_known_j2000_epoch_value() {
        // At 2000-01-01T12:00:00 UTC (the J2000.0 epoch), this module's JD
        // formula gives d = 0, so GMST should equal exactly its own J2000
        // constant. This is a regression test on the JD conversion/wrapping
        // logic, not an independent check of the constant itself.
        let dt = Utc.with_ymd_and_hms(2000, 1, 1, 12, 0, 0).unwrap();
        let gmst_rad = datetime_to_gmst(dt);
        let expected_rad = 18.697374558 * 15.0 * PI / 180.0;
        assert!((gmst_rad - expected_rad).abs() < 1e-9);
    }

    #[test]
    fn gmst_always_wraps_into_0_to_2pi() {
        let dates = [
            Utc.with_ymd_and_hms(1998, 6, 15, 3, 0, 0).unwrap(),
            Utc.with_ymd_and_hms(2026, 10, 2, 23, 59, 0).unwrap(),
            Utc.with_ymd_and_hms(2040, 1, 1, 0, 0, 0).unwrap(),
        ];
        for dt in dates {
            let g = datetime_to_gmst(dt);
            assert!(g >= 0.0 && g < 2.0 * PI, "gmst out of range: {g}");
        }
    }

    #[test]
    fn satellite_directly_overhead_reads_90_degrees_elevation() {
        let station = GroundStation { lat_deg: 0.0, lon_deg: 0.0, alt_km: 0.0 };
        let dt = Utc.with_ymd_and_hms(2024, 3, 15, 7, 30, 0).unwrap();

        // Whatever GMST this instant happens to produce, construct a TEME
        // position that rotates to "500km directly above the equator at
        // lon=0" in ECEF -- this makes the test independent of GMST's value.
        let gmst = datetime_to_gmst(dt);
        let altitude_km = 500.0;
        let ecef_radius = EARTH_RADIUS_A + altitude_km; // flattening ~0 at the equator
        let sat_pos_teme = [ecef_radius * gmst.cos(), ecef_radius * gmst.sin(), 0.0];

        let look = calculate_look_angle(sat_pos_teme, dt, &station);

        assert!((look.elevation_deg - 90.0).abs() < 1e-6, "elevation was {}", look.elevation_deg);
        assert!((look.range_km - altitude_km).abs() < 1e-6, "range was {}", look.range_km);
    }
}