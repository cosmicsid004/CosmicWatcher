use super::theme::{
    self, BG_PANEL, BG_PILL, BG_SURFACE, BORDER_SUBTLE, STATUS_CRIT, STATUS_OK, STATUS_WARN,
    TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
use super::Screen;
use crate::physics::get_orbital_altitude;
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke};

impl super::TrackerApp {
    pub(super) fn show_map_screen(&mut self, ui: &mut egui::Ui) {
        // ── Top Navigation & Ground Station Bar ─────────────────────────────
        egui::Panel::top("map_top_bar")
            .frame(
                egui::Frame::new()
                    .fill(BG_PANEL)
                    .inner_margin(Margin::symmetric(16, 12))
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let home_btn = egui::Button::new(RichText::new("← Home").color(TEXT_PRIMARY))
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(1.0, BORDER_SUBTLE));
                    if ui.add_sized([76.0, 30.0], home_btn).clicked() {
                        self.screen = Screen::Home;
                    }

                    let dash_btn =
                        egui::Button::new(RichText::new("Dashboard").color(TEXT_SECONDARY))
                            .fill(BG_SURFACE)
                            .stroke(Stroke::new(1.0, BORDER_SUBTLE));
                    if ui.add_sized([88.0, 30.0], dash_btn).clicked() {
                        self.screen = Screen::Dashboard;
                    }

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(8.0);

                    ui.label(
                        RichText::new("Ground Track Map")
                            .size(16.0)
                            .color(TEXT_PRIMARY)
                            .strong(),
                    );

                    // Right-aligned Ground Station & UTC clock
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let utc_now = chrono::Utc::now().format("%H:%M:%S UTC").to_string();
                        ui.label(RichText::new(utc_now).color(TEXT_MUTED).monospace().small());

                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(12.0);

                        // Compact Ground Station Lat/Lon inputs
                        let lon_resp = ui.add(
                            egui::TextEdit::singleline(&mut self.user_lon)
                                .hint_text("Lon")
                                .desired_width(56.0),
                        );
                        ui.label(RichText::new("Lon").color(TEXT_MUTED).small());

                        let lat_resp = ui.add(
                            egui::TextEdit::singleline(&mut self.user_lat)
                                .hint_text("Lat")
                                .desired_width(56.0),
                        );
                        ui.label(RichText::new("Lat").color(TEXT_MUTED).small());

                        if lon_resp.changed() || lat_resp.changed() {
                            self.persist();
                        }

                        let has_gs = self.user_lat.parse::<f64>().is_ok()
                            && self.user_lon.parse::<f64>().is_ok();
                        theme::status_dot(ui, if has_gs { STATUS_OK } else { TEXT_MUTED });
                        ui.label(
                            RichText::new("Ground Station")
                                .color(if has_gs { TEXT_PRIMARY } else { TEXT_MUTED })
                                .small(),
                        );
                    });
                });
            });

        // ── Bottom Selected-Satellite Telemetry Strip ───────────────────────
        if let Some(idx) = self.selected_satellite_index {
            if let Some(sat) = self.satellites.get(idx).cloned() {
                let (perigee, apogee) = get_orbital_altitude(&sat.elements);
                let period = 1440.0 / sat.elements.mean_motion;
                let age = sat.data_age_days();
                let (age_color, age_label) = if sat.is_stale() {
                    (STATUS_CRIT, format!("Stale ({:.1}d)", age))
                } else if age > 1.5 {
                    (STATUS_WARN, format!("Aging ({:.1}d)", age))
                } else {
                    (STATUS_OK, format!("Fresh ({:.1}d)", age))
                };

                egui::Panel::bottom("map_telemetry_bar")
                    .frame(
                        egui::Frame::new()
                            .fill(BG_PANEL)
                            .inner_margin(Margin::symmetric(20, 10))
                            .stroke(Stroke::new(1.0, BORDER_SUBTLE)),
                    )
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&sat.name).color(TEXT_PRIMARY).strong());
                            theme::neutral_pill(ui, &sat.orbit_type);

                            ui.add_space(16.0);
                            ui.separator();
                            ui.add_space(16.0);

                            Self::map_metric(ui, "NORAD", &sat.norad_id.to_string());
                            ui.add_space(16.0);
                            Self::map_metric(
                                ui,
                                "ALTITUDE",
                                &format!("{:.0} × {:.0} km", perigee, apogee),
                            );
                            ui.add_space(16.0);
                            Self::map_metric(
                                ui,
                                "INCLINATION",
                                &format!("{:.2}°", sat.elements.inclination),
                            );
                            ui.add_space(16.0);
                            Self::map_metric(ui, "PERIOD", &format!("{:.1} min", period));
                            ui.add_space(16.0);

                            ui.horizontal(|ui| {
                                theme::status_dot(ui, age_color);
                                ui.label(RichText::new(age_label).color(age_color).small());
                            });

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .small_button(
                                            RichText::new("Deselect").color(TEXT_SECONDARY),
                                        )
                                        .clicked()
                                    {
                                        self.selected_satellite_index = None;
                                    }
                                },
                            );
                        });
                    });
            }
        }

        // ── Main Map Canvas & Satellite Filter Bar ──────────────────────────
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(12, 14, 18))
                    .inner_margin(Margin::same(16)),
            )
            .show(ui, |ui| {
                // Satellite Selector Pill Strip
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("TRACKING:").color(TEXT_MUTED).small());
                    ui.add_space(4.0);

                    if self.satellites.is_empty() {
                        ui.label(
                            RichText::new("No satellites tracked. Add one from the Dashboard.")
                                .color(TEXT_SECONDARY)
                                .small(),
                        );
                    } else {
                        for (i, sat) in self.satellites.iter().enumerate() {
                            let is_sel = self.selected_satellite_index == Some(i);
                            let fill = if is_sel { BG_PILL } else { BG_SURFACE };
                            let stroke_color = if is_sel { TEXT_PRIMARY } else { BORDER_SUBTLE };
                            let text_color = if is_sel { TEXT_PRIMARY } else { TEXT_SECONDARY };

                            let btn = egui::Button::new(
                                RichText::new(format!("{}  [{}]", sat.name, sat.orbit_type))
                                    .color(text_color)
                                    .small(),
                            )
                            .fill(fill)
                            .stroke(Stroke::new(1.0, stroke_color))
                            .corner_radius(CornerRadius::same(6));

                            if ui.add(btn).clicked() {
                                // Clicking an already selected satellite deselects it
                                self.selected_satellite_index = if is_sel { None } else { Some(i) };
                            }
                        }

                        if self.selected_satellite_index.is_some() {
                            ui.add_space(4.0);
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Clear").color(TEXT_MUTED).small(),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                self.selected_satellite_index = None;
                            }
                        }
                    }
                });

                ui.add_space(10.0);

                // Ground station (only if valid lat/lon are entered)
                let station = match (self.user_lat.parse::<f64>(), self.user_lon.parse::<f64>()) {
                    (Ok(lat), Ok(lon))
                        if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) =>
                    {
                        Some((lat, lon))
                    }
                    _ => None,
                };

                // Framed Map Viewport
                egui::Frame::new()
                    .fill(BG_PANEL)
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(4))
                    .show(ui, |ui| {
                        crate::world_map::show(
                            ui,
                            &self.satellites,
                            &mut self.selected_satellite_index,
                            station,
                        );
                    });
            });
    }

    pub(super) fn map_metric(ui: &mut egui::Ui, label: &str, value: &str) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).color(TEXT_MUTED).small());
            ui.label(RichText::new(value).color(TEXT_PRIMARY).monospace().small());
        });
    }
}
