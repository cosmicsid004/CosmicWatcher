use super::theme::{
    self, BG_PANEL, BG_SURFACE, BORDER_SUBTLE, STATUS_CRIT, STATUS_OK, STATUS_WARN, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ground_track;
use crate::models::{ConjunctionAlert, Satellite};
use crate::physics::get_orbital_altitude;
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke};
use egui_extras::{Column, TableBuilder};

impl super::TrackerApp {
    pub(super) fn show_dashboard(&mut self, ui: &mut egui::Ui, now: f64) {
        egui::Panel::top("search_panel")
            .frame(
                egui::Frame::new()
                    .fill(BG_PANEL)
                    .inner_margin(Margin::symmetric(16, 12))
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let search_width = (ui.available_width() - 240.0).max(220.0);
                    let search_resp = ui.add_sized(
                        [search_width, 34.0],
                        egui::TextEdit::singleline(&mut self.search_input)
                            .hint_text("Add satellite by NORAD ID (e.g. 25544)...")
                            .margin(egui::vec2(12.0, 8.0)),
                    );

                    if search_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        self.try_add_satellite();
                    }

                    ui.add_space(6.0);

                    let add_enabled = !self.loading && !self.search_input.trim().is_empty();
                    ui.add_enabled_ui(add_enabled, |ui| {
                        let add_btn = egui::Button::new(RichText::new("+ Add").color(TEXT_PRIMARY))
                            .fill(BG_SURFACE)
                            .stroke(Stroke::new(1.0, BORDER_SUBTLE));
                        if ui.add_sized([74.0, 34.0], add_btn).clicked() {
                            self.try_add_satellite();
                        }
                    });

                    ui.add_space(6.0);

                    let screening_enabled =
                        !self.loading && !self.screening_in_progress && self.satellites.len() >= 2;
                    ui.add_enabled_ui(screening_enabled, |ui| {
                        let label = if self.screening_in_progress {
                            "Screening..."
                        } else {
                            "Run Screening"
                        };
                        let btn = egui::Button::new(RichText::new(label).color(BG_PANEL).strong())
                            .fill(TEXT_PRIMARY);
                        if ui.add_sized([132.0, 34.0], btn).clicked() {
                            self.start_screening();
                        }
                    });
                });

                if self.loading || self.last_error.is_some() {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if self.loading {
                            ui.spinner();
                            ui.label(
                                RichText::new("Fetching TLE data...")
                                    .color(TEXT_SECONDARY)
                                    .small(),
                            );
                        }
                        if let Some(err) = self.last_error.clone() {
                            theme::status_dot(ui, STATUS_CRIT);
                            ui.label(RichText::new(err).color(STATUS_CRIT).small());
                            if ui.small_button("Dismiss").clicked() {
                                self.last_error = None;
                            }
                        }
                    });
                }
            });

        // ── Left Conjunction Alerts Panel ───────────────────────────────────
        egui::Panel::left("alerts_panel")
            .resizable(true)
            .default_size(330.0)
            .min_size(280.0)
            .max_size(440.0)
            .frame(
                egui::Frame::new()
                    .fill(BG_PANEL)
                    .inner_margin(Margin::same(16))
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Conjunctions")
                            .color(TEXT_PRIMARY)
                            .size(16.0)
                            .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.screening_in_progress {
                            ui.spinner();
                        } else if let Some(t) = self.last_successful_screening {
                            ui.label(
                                RichText::new(format!("{:.0}s ago", now - t))
                                    .color(TEXT_MUTED)
                                    .small(),
                            );
                        }
                    });
                });

                ui.add_space(12.0);

                if let Some(err) = &self.screening_error {
                    egui::Frame::new()
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(1.0, STATUS_WARN.linear_multiply(0.5)))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Screening issue")
                                    .color(STATUS_WARN)
                                    .small()
                                    .strong(),
                            );
                            ui.label(RichText::new(err).color(TEXT_SECONDARY).small());
                        });
                    ui.add_space(10.0);
                }

                if self.satellites.len() < 2 {
                    ui.label(
                        RichText::new("Add at least 2 satellites to run screening.")
                            .color(TEXT_MUTED)
                            .small(),
                    );
                    return;
                }

                if !self.failed_pairs.is_empty() {
                    egui::CollapsingHeader::new(
                        RichText::new(format!("Failed pairs ({})", self.failed_pairs.len()))
                            .color(STATUS_WARN)
                            .small(),
                    )
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(90.0)
                            .show(ui, |ui| {
                                for pair in &self.failed_pairs {
                                    ui.label(RichText::new(pair).small().color(TEXT_MUTED));
                                }
                            });
                    });
                    ui.add_space(8.0);
                }

                let mut sorted_alerts: Vec<&ConjunctionAlert> = self.alerts.iter().collect();
                sorted_alerts.sort_by(|a, b| a.time_minutes.total_cmp(&b.time_minutes));

                if sorted_alerts.is_empty() {
                    theme::card_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            theme::status_dot(ui, STATUS_OK);
                            ui.label(RichText::new("All clear").color(TEXT_PRIMARY).strong());
                        });
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new("No potential conjunctions detected.")
                                .color(TEXT_MUTED)
                                .small(),
                        );
                    });
                } else {
                    ui.label(
                        RichText::new(format!(
                            "{} event{}",
                            sorted_alerts.len(),
                            if sorted_alerts.len() == 1 { "" } else { "s" }
                        ))
                        .color(TEXT_MUTED)
                        .small(),
                    );
                    ui.add_space(8.0);

                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for alert in sorted_alerts {
                                let severity_color = if alert.closest_distance_km < 5.0 {
                                    STATUS_CRIT
                                } else if alert.closest_distance_km < 25.0 {
                                    STATUS_WARN
                                } else {
                                    TEXT_SECONDARY
                                };

                                theme::card_frame()
                                    .inner_margin(Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            theme::status_dot(ui, severity_color);
                                            ui.label(
                                                RichText::new(format!(
                                                    "{}  /  {}",
                                                    alert.sat_a, alert.sat_b
                                                ))
                                                .color(TEXT_PRIMARY)
                                                .strong(),
                                            );
                                        });
                                        ui.add_space(10.0);

                                        ui.columns(2, |cols| {
                                            cols[0].label(
                                                RichText::new("MISS DISTANCE")
                                                    .color(TEXT_MUTED)
                                                    .small(),
                                            );
                                            cols[0].label(
                                                RichText::new(format!(
                                                    "{:.2} km",
                                                    alert.closest_distance_km
                                                ))
                                                .color(severity_color)
                                                .monospace()
                                                .strong(),
                                            );

                                            cols[1].label(
                                                RichText::new("TCA").color(TEXT_MUTED).small(),
                                            );
                                            cols[1].label(
                                                RichText::new(format!(
                                                    "T+{:.1} min",
                                                    alert.time_minutes
                                                ))
                                                .color(TEXT_PRIMARY)
                                                .monospace(),
                                            );
                                        });
                                    });

                                ui.add_space(8.0);
                            }
                        });
                }
            });

        // ── Bottom Telemetry & Ground Station Panel ─────────────────────────
        egui::Panel::bottom("detail_panel")
            .frame(
                egui::Frame::new()
                    .fill(BG_PANEL)
                    .inner_margin(Margin::symmetric(20, 14))
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE)),
            )
            .show(ui, |ui| {
                if let Some(index) = self.selected_satellite_index {
                    if let Some(sat) = self.satellites.get(index).cloned() {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("TELEMETRY")
                                    .color(TEXT_MUTED)
                                    .small(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .small_button(RichText::new("Close").color(TEXT_SECONDARY))
                                        .clicked()
                                    {
                                        self.selected_satellite_index = None;
                                        self.upcoming_passes.clear();
                                    }
                                },
                            );
                        });
                        ui.add_space(8.0);

                        egui::ScrollArea::horizontal().show(ui, |ui| {
                            ui.horizontal_top(|ui| {
                                Self::render_satellite_details(ui, &sat);

                                ui.add_space(28.0);
                                ui.separator();
                                ui.add_space(28.0);

                                // Ground Station Visibility
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new("GROUND STATION PASSES")
                                            .color(TEXT_MUTED)
                                            .small(),
                                    );
                                    ui.add_space(6.0);

                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("Lat").color(TEXT_MUTED).small());
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.user_lat)
                                                .desired_width(64.0),
                                        );

                                        ui.label(RichText::new("Lon").color(TEXT_MUTED).small());
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.user_lon)
                                                .desired_width(64.0),
                                        );

                                        if ui.button("Find Passes").clicked() {
                                            if let (Ok(lat), Ok(lon)) = (
                                                self.user_lat.parse::<f64>(),
                                                self.user_lon.parse::<f64>(),
                                            ) {
                                                let gs = ground_track::GroundStation {
                                                    lat_deg: lat,
                                                    lon_deg: lon,
                                                    alt_km: 0.200,
                                                };
                                                self.upcoming_passes =
                                                    ground_track::predict_passes(
                                                        &sat,
                                                        &gs,
                                                        chrono::Utc::now(),
                                                        self.thresholds.min_elevation_deg,
                                                    );
                                                self.persist();
                                            }
                                        }
                                    });

                                    ui.add_space(8.0);

                                    if self.upcoming_passes.is_empty() {
                                        ui.label(
                                            RichText::new("No passes calculated (next 24h).")
                                                .color(TEXT_MUTED)
                                                .small(),
                                        );
                                    } else {
                                        egui::ScrollArea::vertical()
                                            .max_height(92.0)
                                            .show(ui, |ui| {
                                                for pass in &self.upcoming_passes {
                                                    let aos = pass.start_time.format("%H:%M");
                                                    let los = pass.end_time.format("%H:%M UTC");
                                                    let dur = (pass.end_time - pass.start_time)
                                                        .num_seconds();
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{}-{} ({}s)  |  Peak {:.1} deg  |  Az {:.1} deg",
                                                            aos,
                                                            los,
                                                            dur,
                                                            pass.max_elevation,
                                                            pass.azimuth_start,
                                                        ))
                                                        .color(TEXT_SECONDARY)
                                                        .monospace()
                                                        .small(),
                                                    );
                                                }
                                            });
                                    }
                                });
                            });
                        });
                    }
                } else {
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Select a satellite from the table to inspect telemetry and ground passes.")
                                .color(TEXT_MUTED)
                                .small(),
                        );
                    });
                }
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(12, 14, 18))
                    .inner_margin(Margin::same(16)),
            )
            .show(ui, |ui| {
                // 3-column KPI strip
                ui.columns(3, |cols| {
                    theme::card_frame().show(&mut cols[0], |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("TRACKED SATELLITES").color(TEXT_MUTED).small());
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(self.satellites.len().to_string())
                                .color(TEXT_PRIMARY)
                                .monospace()
                                .size(24.0),
                        );
                    });

                    let alert_color = if self.alerts.is_empty() {
                        TEXT_PRIMARY
                    } else {
                        STATUS_CRIT
                    };
                    theme::card_frame().show(&mut cols[1], |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("CONJUNCTIONS").color(TEXT_MUTED).small());
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(self.alerts.len().to_string())
                                .color(alert_color)
                                .monospace()
                                .size(24.0),
                        );
                    });

                    theme::card_frame().show(&mut cols[2], |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("SCREENING STATUS").color(TEXT_MUTED).small());
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if self.screening_in_progress {
                                ui.spinner();
                                ui.label(
                                    RichText::new("Running")
                                        .color(TEXT_PRIMARY)
                                        .size(22.0),
                                );
                            } else {
                                theme::status_dot(ui, STATUS_OK);
                                ui.label(
                                    RichText::new("Ready")
                                        .color(TEXT_PRIMARY)
                                        .size(22.0),
                                );
                            }
                        });
                    });
                });

                ui.add_space(14.0);

                // Tracked Satellites Table
                let mut remove_index: Option<usize> = None;

                theme::card_frame().show(ui, |ui| {
                    ui.label(
                        RichText::new("Tracked Satellites")
                            .color(TEXT_PRIMARY)
                            .size(16.0)
                            .strong(),
                    );
                    ui.add_space(10.0);

                    if self.satellites.is_empty() {
                        ui.vertical_centered(|ui| {
                            ui.add_space(28.0);
                            ui.label(
                                RichText::new("No satellites tracked yet. Enter a NORAD ID above.")
                                    .color(TEXT_MUTED),
                            );
                            ui.add_space(28.0);
                        });
                    } else {
                        TableBuilder::new(ui)
                            .striped(true)
                            .resizable(true)
                            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                            .column(Column::remainder().at_least(160.0))
                            .column(Column::exact(90.0))
                            .column(Column::exact(90.0))
                            .column(Column::remainder().at_least(120.0))
                            .column(Column::exact(36.0))
                            .header(28.0, |mut header| {
                                header.col(|ui| {
                                    ui.label(RichText::new("SATELLITE").color(TEXT_MUTED).small());
                                });
                                header.col(|ui| {
                                    ui.label(RichText::new("NORAD").color(TEXT_MUTED).small());
                                });
                                header.col(|ui| {
                                    ui.label(RichText::new("ORBIT").color(TEXT_MUTED).small());
                                });
                                header.col(|ui| {
                                    ui.label(RichText::new("TLE AGE").color(TEXT_MUTED).small());
                                });
                                header.col(|_ui| {});
                            })
                            .body(|mut body| {
                                for (index, sat) in self.satellites.iter().enumerate() {
                                    let selected = self.selected_satellite_index == Some(index);

                                    body.row(36.0, |mut row| {
                                        row.col(|ui| {
                                            if ui.selectable_label(selected, &sat.name).clicked() {
                                                if self.selected_satellite_index != Some(index) {
                                                    self.selected_satellite_index = Some(index);
                                                    self.upcoming_passes.clear();
                                                }
                                            }
                                        });

                                        row.col(|ui| {
                                            ui.label(
                                                RichText::new(sat.norad_id.to_string())
                                                    .monospace()
                                                    .color(TEXT_SECONDARY),
                                            );
                                        });

                                        row.col(|ui| {
                                            theme::neutral_pill(ui, &sat.orbit_type);
                                        });

                                        row.col(|ui| {
                                            let age = sat.data_age_days();
                                            let (color, tip) = if sat.is_stale() {
                                                (
                                                    STATUS_CRIT,
                                                    "Data is stale and unsafe for collision calculation",
                                                )
                                            } else if age > 1.5 {
                                                (
                                                    STATUS_WARN,
                                                    "Data is aging. Accuracy may be degraded.",
                                                )
                                            } else {
                                                (STATUS_OK, "Fresh TLE data")
                                            };

                                            ui.horizontal(|ui| {
                                                theme::status_dot(ui, color);
                                                ui.label(
                                                    RichText::new(format!("{:.1}d ago", age))
                                                        .color(TEXT_SECONDARY)
                                                        .monospace()
                                                        .small(),
                                                )
                                                .on_hover_text(tip);
                                            });
                                        });

                                        row.col(|ui| {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new("x").color(TEXT_MUTED),
                                                    )
                                                    .frame(false),
                                                )
                                                .on_hover_text("Remove satellite")
                                                .clicked()
                                            {
                                                remove_index = Some(index);
                                            }
                                        });
                                    });
                                }
                            });
                    }
                });

                if let Some(idx) = remove_index {
                    self.satellites.remove(idx);
                    self.selected_satellite_index = match self.selected_satellite_index {
                        Some(sel) if sel == idx => {
                            self.upcoming_passes.clear();
                            None
                        }
                        Some(sel) if sel > idx => Some(sel - 1),
                        other => other,
                    };
                    self.persist();
                }
            });
    }

    fn render_satellite_details(ui: &mut egui::Ui, sat: &Satellite) {
        let (perigee, apogee) = get_orbital_altitude(&sat.elements);
        let period = 1440.0 / sat.elements.mean_motion;
        let age = sat.data_age_days();
        let int_designator = sat
            .elements
            .international_designator
            .as_deref()
            .unwrap_or("N/A");

        ui.horizontal_top(|ui| {
            // 1. Identity & Health
            ui.vertical(|ui| {
                ui.label(RichText::new("IDENTITY").color(TEXT_MUTED).small());
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&sat.name)
                            .color(TEXT_PRIMARY)
                            .size(16.0)
                            .strong(),
                    );
                    theme::neutral_pill(ui, &sat.orbit_type);
                });
                ui.add_space(6.0);

                egui::Grid::new("identity_grid")
                    .num_columns(2)
                    .spacing([14.0, 4.0])
                    .show(ui, |ui| {
                        theme::kv_row(ui, "NORAD ID", sat.norad_id.to_string());
                        theme::kv_row(ui, "Int'l Desig", int_designator.to_string());
                    });

                ui.add_space(8.0);
                let (status_text, status_color) = if sat.is_stale() {
                    (format!("Stale ({:.1}d)", age), STATUS_CRIT)
                } else if age > 1.5 {
                    (format!("Aging ({:.1}d)", age), STATUS_WARN)
                } else {
                    (format!("Fresh ({:.1}d)", age), STATUS_OK)
                };
                ui.horizontal(|ui| {
                    theme::status_dot(ui, status_color);
                    ui.label(RichText::new(status_text).color(status_color).small());
                });
            });

            ui.add_space(28.0);
            ui.separator();
            ui.add_space(28.0);

            // 2. Orbital Geometry
            ui.vertical(|ui| {
                ui.label(RichText::new("ORBITAL GEOMETRY").color(TEXT_MUTED).small());
                ui.add_space(6.0);
                egui::Grid::new("geometry_grid")
                    .num_columns(2)
                    .spacing([16.0, 4.0])
                    .show(ui, |ui| {
                        theme::kv_row(
                            ui,
                            "Inclination",
                            format!("{:.4} deg", sat.elements.inclination),
                        );
                        theme::kv_row(
                            ui,
                            "Eccentricity",
                            format!("{:.6}", sat.elements.eccentricity),
                        );
                        theme::kv_row(
                            ui,
                            "RAAN",
                            format!("{:.4} deg", sat.elements.right_ascension),
                        );
                        theme::kv_row(
                            ui,
                            "Arg of Perigee",
                            format!("{:.4} deg", sat.elements.argument_of_perigee),
                        );
                        theme::kv_row(
                            ui,
                            "Mean Anomaly",
                            format!("{:.4} deg", sat.elements.mean_anomaly),
                        );
                    });
            });

            ui.add_space(28.0);
            ui.separator();
            ui.add_space(28.0);

            // 3. Flight Dynamics
            ui.vertical(|ui| {
                ui.label(RichText::new("FLIGHT DYNAMICS").color(TEXT_MUTED).small());
                ui.add_space(6.0);
                egui::Grid::new("dynamics_grid")
                    .num_columns(2)
                    .spacing([16.0, 4.0])
                    .show(ui, |ui| {
                        theme::kv_row(ui, "Apogee", format!("{:.0} km", apogee));
                        theme::kv_row(ui, "Perigee", format!("{:.0} km", perigee));
                        theme::kv_row(ui, "Period", format!("{:.1} min", period));
                        theme::kv_row(
                            ui,
                            "Mean Motion",
                            format!("{:.2} rev/d", sat.elements.mean_motion),
                        );
                    });
            });
        });
    }
}
