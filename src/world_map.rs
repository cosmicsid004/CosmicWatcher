// world_map.rs
use crate::ground_track::datetime_to_gmst;
use crate::models::Satellite;
use chrono::{DateTime, Duration, Utc};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use sgp4::MinutesSinceEpoch;
use std::sync::OnceLock;

// Earth shape numbers (same as in ground_track.rs)
const WGS84_A: f64 = 6378.137;
const WGS84_E2: f64 = 0.00669437999014;

// Colors
const OCEAN: Color32 = Color32::from_rgb(14, 18, 26);
const GRID: Color32 = Color32::from_rgb(30, 36, 48);
const GRID_EQUATOR: Color32 = Color32::from_rgb(48, 56, 72);
const LAND_LINE: Color32 = Color32::from_rgb(88, 100, 122);
const BORDER: Color32 = Color32::from_rgb(42, 47, 58);

const DIM_TRACK: Color32 = Color32::from_rgba_premultiplied(60, 80, 110, 110);
const DIM_DOT: Color32 = Color32::from_rgb(120, 140, 170);
const DIM_TEXT: Color32 = Color32::from_rgb(120, 130, 150);

const ACCENT: Color32 = Color32::from_rgb(90, 200, 250);      // selected satellite
const ACCENT_GLOW: Color32 = Color32::from_rgba_premultiplied(20, 50, 62, 70);
const STATION: Color32 = Color32::from_rgb(217, 160, 67);     // your ground station

// ── 1. LAND DATA ────────────────────────────────────────────────────────────
// include_str! puts the text file inside the program at compile time.
// OnceLock = parse it only once, the first time we need it.
static LAND: OnceLock<Vec<Vec<(f32, f32)>>> = OnceLock::new();

fn land_rings() -> &'static Vec<Vec<(f32, f32)>> {
    LAND.get_or_init(|| {
        include_str!("../assets/world_land.txt")
            .lines()                       // each line = one coastline piece
            .map(|line| {
                line.split_whitespace()    // "lon,lat" pairs
                    .filter_map(|pair| {
                        let (lon, lat) = pair.split_once(',')?;
                        Some((lon.parse::<f32>().ok()?, lat.parse::<f32>().ok()?))
                    })
                    .collect()
            })
            .collect()
    })
}

// ── 2. ORBIT MATHS ──────────────────────────────────────────────────────────

/// Space position (km) -> (lat, lon) of the point on Earth directly below.
pub fn subpoint(pos_teme: [f64; 3], time: DateTime<Utc>) -> (f64, f64) {
    // Rotate by Earth's rotation angle: space frame -> Earth-fixed frame
    let (s, c) = datetime_to_gmst(time).sin_cos();
    let x = pos_teme[0] * c + pos_teme[1] * s;
    let y = -pos_teme[0] * s + pos_teme[1] * c;
    let z = pos_teme[2];

    let lon = y.atan2(x);

    // Latitude: Earth is slightly flat, so repeat a few times to converge
    let p = (x * x + y * y).sqrt();
    let mut lat = z.atan2(p * (1.0 - WGS84_E2));
    for _ in 0..5 {
        let sin_lat = lat.sin();
        let n = WGS84_A / (1.0 - WGS84_E2 * sin_lat * sin_lat).sqrt();
        lat = (z + WGS84_E2 * n * sin_lat).atan2(p);
    }
    (lat.to_degrees(), lon.to_degrees())
}

/// Where is this satellite on the map at `time`?
pub fn sub_point_at(sat: &Satellite, time: DateTime<Utc>) -> Option<(f64, f64)> {
    let minutes = (time - sat.epoch).num_milliseconds() as f64 / 60000.0;
    let pred = sat.constants.propagate(MinutesSinceEpoch(minutes)).ok()?;
    Some(subpoint(pred.position, time))
}

fn orbit_period_secs(sat: &Satellite) -> i64 {
    let n = sat.elements.mean_motion; // orbits per day
    if n > 0.0 { (86400.0 / n) as i64 } else { 5700 }
}

/// Path for one full orbit, starting at `start`.
pub fn compute_track(sat: &Satellite, start: DateTime<Utc>) -> Vec<(f64, f64)> {
    let period = orbit_period_secs(sat);
    let step = (period / 200).clamp(10, 300); // ~200 points per orbit

    let mut points = Vec::new();
    let mut t = 0;
    while t <= period {
        if let Some(p) = sub_point_at(sat, start + Duration::seconds(t)) {
            points.push(p);
        }
        t += step;
    }
    points
}

// ── 3. DRAWING HELPERS ──────────────────────────────────────────────────────

/// lat/lon -> pixel position on screen
fn project(rect: Rect, lat: f64, lon: f64) -> Pos2 {
    Pos2::new(
        rect.left() + ((lon + 180.0) / 360.0) as f32 * rect.width(),
        rect.top() + ((90.0 - lat) / 180.0) as f32 * rect.height(),
    )
}

/// Draw a path. If it jumps across the ±180° edge, cut the line there.
fn draw_track(painter: &egui::Painter, rect: Rect, points: &[(f64, f64)], stroke: Stroke) {
    let mut segment: Vec<Pos2> = Vec::new();
    let mut prev_lon: Option<f64> = None;

    for &(lat, lon) in points {
        if let Some(pl) = prev_lon {
            if (lon - pl).abs() > 180.0 {            // big jump = crossed the edge
                if segment.len() > 1 {
                    painter.add(Shape::line(std::mem::take(&mut segment), stroke));
                } else {
                    segment.clear();
                }
            }
        }
        segment.push(project(rect, lat, lon));
        prev_lon = Some(lon);
    }
    if segment.len() > 1 {
        painter.add(Shape::line(segment, stroke));
    }
}

/// Ocean, grid lines, coastlines
fn draw_base_map(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, 0.0, OCEAN);

    for lon in (-180..=180).step_by(30) {
        let a = project(rect, 90.0, lon as f64);
        let b = project(rect, -90.0, lon as f64);
        painter.line_segment([a, b], Stroke::new(1.0, GRID));
    }
    for lat in (-90..=90).step_by(30) {
        let a = project(rect, lat as f64, -180.0);
        let b = project(rect, lat as f64, 180.0);
        let color = if lat == 0 { GRID_EQUATOR } else { GRID };
        painter.line_segment([a, b], Stroke::new(1.0, color));
    }

    let stroke = Stroke::new(1.0, LAND_LINE);
    for ring in land_rings() {
        let pts: Vec<Pos2> = ring
            .iter()
            .map(|&(lon, lat)| project(rect, lat as f64, lon as f64))
            .collect();
        if pts.len() > 2 {
            painter.add(Shape::closed_line(pts, stroke));
        }
    }

    painter.rect_stroke(rect, 0.0, Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
}

// ── 4. MAIN FUNCTION (called from app.rs) ───────────────────────────────────

pub fn show(
    ui: &mut egui::Ui,
    satellites: &[Satellite],
    selected: &mut Option<usize>,
    station: Option<(f64, f64)>,
) {
    // Fit a 2:1 rectangle into the free space
    let avail = ui.available_size();
    let mut w = avail.x.max(200.0);
    let mut h = w / 2.0;
    if h > avail.y.max(100.0) {
        h = avail.y.max(100.0);
        w = h * 2.0;
    }

    let (response, painter) = ui.allocate_painter(Vec2::new(w, h), Sense::click());
    let rect = response.rect;
    let click_pos = if response.clicked() { response.interact_pointer_pos() } else { None };

    draw_base_map(&painter, rect);

    let now = Utc::now();
    let mut clicked_sat: Option<(usize, f32)> = None; // (which satellite, distance in px)

    // STEP A: all NON-selected satellites: dim and thin
    for (i, sat) in satellites.iter().enumerate() {
        if Some(i) == *selected {
            continue; // draw the selected one later, on top
        }
        draw_track(&painter, rect, &compute_track(sat, now), Stroke::new(1.0, DIM_TRACK));

        if let Some((lat, lon)) = sub_point_at(sat, now) {
            let p = project(rect, lat, lon);
            painter.circle_filled(p, 3.5, DIM_DOT);
            painter.text(
                p + Vec2::new(6.0, -4.0),
                Align2::LEFT_BOTTOM,
                &sat.name,
                FontId::proportional(10.0),
                DIM_TEXT,
            );

            // Did the user click near this dot?
            if let Some(c) = click_pos {
                let d = p.distance(c);
                if d < 14.0 && clicked_sat.map_or(true, |(_, best)| d < best) {
                    clicked_sat = Some((i, d));
                }
            }
        }
    }

    // STEP B: the SELECTED satellite: bright, thick, glow, big marker
    if let Some(sat) = selected.and_then(|i| satellites.get(i)) {
        let track = compute_track(sat, now);
        draw_track(&painter, rect, &track, Stroke::new(6.0, ACCENT_GLOW)); // soft glow
        draw_track(&painter, rect, &track, Stroke::new(2.0, ACCENT));      // bright line

        if let Some((lat, lon)) = sub_point_at(sat, now) {
            let p = project(rect, lat, lon);
            painter.circle_stroke(p, 10.0, Stroke::new(1.5, ACCENT));
            painter.circle_filled(p, 5.0, ACCENT);
            painter.text(
                p + Vec2::new(12.0, -6.0),
                Align2::LEFT_BOTTOM,
                format!("{}  {:.1}°, {:.1}°", sat.name, lat, lon),
                FontId::proportional(12.0),
                ACCENT,
            );
        }
    }

    // STEP C: your ground station
    if let Some((lat, lon)) = station {
        let p = project(rect, lat, lon);
        painter.circle_stroke(p, 6.0, Stroke::new(1.5, STATION));
        painter.circle_filled(p, 2.0, STATION);
        painter.text(p + Vec2::new(8.0, 4.0), Align2::LEFT_TOP, "Ground station",
                     FontId::proportional(10.0), STATION);
    }

    // If a dot was clicked, select that satellite
    if let Some((i, _)) = clicked_sat {
        *selected = Some(i);
    }
}