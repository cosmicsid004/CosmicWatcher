use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke};

// Sober, monochrome-first dark palette
pub const BG_PANEL: Color32 = Color32::from_rgb(17, 19, 24);
pub const BG_SURFACE: Color32 = Color32::from_rgb(24, 27, 34);
pub const BG_PILL: Color32 = Color32::from_rgb(34, 38, 48);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(42, 47, 58);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(235, 238, 244);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(140, 149, 166);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(98, 106, 122);

// Muted semantic status colors (used sparingly)
pub const STATUS_OK: Color32 = Color32::from_rgb(74, 189, 128);
pub const STATUS_WARN: Color32 = Color32::from_rgb(217, 160, 67);
pub const STATUS_CRIT: Color32 = Color32::from_rgb(214, 92, 92);

/// Crisp vector status dot (avoids missing Unicode glyphs)
pub fn status_dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

/// Neutral monochrome pill for orbit class
pub fn neutral_pill(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .fill(BG_PILL)
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .color(TEXT_SECONDARY)
                    .monospace()
                    .small(),
            );
        });
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14))
}

pub fn kv_row(ui: &mut egui::Ui, label: &str, value: String) {
    ui.label(RichText::new(label).color(TEXT_MUTED).small());
    ui.label(RichText::new(value).color(TEXT_PRIMARY).monospace().small());
    ui.end_row();
}
