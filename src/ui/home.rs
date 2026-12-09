use super::theme::{self, TEXT_PRIMARY, TEXT_SECONDARY};
use super::Screen;
use eframe::egui::{self, Color32, Margin, RichText};

impl super::TrackerApp {
    pub(super) fn show_home(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(12, 14, 18))
                    .inner_margin(Margin::same(32)),
            )
            .show(ui, |ui| {
                ui.label(
                    RichText::new("CosmicWatcher")
                        .size(32.0)
                        .color(TEXT_PRIMARY)
                        .strong(),
                );
                ui.label(RichText::new("What would you like to do?").color(TEXT_SECONDARY));
                ui.add_space(24.0);

                let tiles = [
                    (
                        "Dashboard",
                        "Tracked satellites, conjunction alerts, telemetry",
                        Screen::Dashboard,
                    ),
                    (
                        "World Map",
                        "Live satellite paths on a flat map",
                        Screen::Map,
                    ),
                ];
                ui.columns(3, |cols| {
                    for (i, (title, desc, target)) in tiles.iter().enumerate() {
                        if Self::home_tile(&mut cols[i % 3], title, desc) {
                            self.screen = *target;
                        }
                    }
                });
            });
    }

    pub(super) fn home_tile(ui: &mut egui::Ui, title: &str, desc: &str) -> bool {
        let resp = theme::card_frame()
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(120.0);
                ui.label(RichText::new(title).size(18.0).color(TEXT_PRIMARY).strong());
                ui.add_space(6.0);
                ui.label(RichText::new(desc).color(TEXT_SECONDARY).small());
            })
            .response
            .interact(egui::Sense::click());

        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        resp.clicked()
    }
}
