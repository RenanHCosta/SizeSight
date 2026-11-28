//! Small reusable widgets with the SizeSight look.

use crate::theme::{self, icon_font};
use eframe::egui::{self, Color32, CornerRadius, Response, RichText, Sense, Stroke, StrokeKind, Ui, vec2};

/// Square icon-only button with tooltip.
pub fn icon_button(ui: &mut Ui, glyph: &str, tooltip: &str, enabled: bool) -> Response {
    let pal = theme::palette(ui.ctx());
    let color = if enabled { pal.text } else { pal.text_weak.gamma_multiply(0.5) };
    let b = egui::Button::new(RichText::new(glyph).font(icon_font(14.0)).color(color)).min_size(vec2(30.0, 28.0));
    ui.add_enabled(enabled, b).on_hover_text(tooltip)
}

/// Icon + label button.
pub fn icon_text_button(ui: &mut Ui, glyph: &str, text: &str) -> Response {
    let pal = theme::palette(ui.ctx());
    let mut job = egui::text::LayoutJob::default();
    job.append(glyph, 0.0, egui::TextFormat { font_id: icon_font(13.0), color: pal.text, ..Default::default() });
    job.append(
        text,
        7.0,
        egui::TextFormat { font_id: egui::FontId::proportional(14.0), color: pal.text, ..Default::default() },
    );
    ui.add(egui::Button::new(job).min_size(vec2(0.0, 28.0)))
}

/// Full-width, frameless menu entry with an icon.
pub fn icon_text_button_menu(ui: &mut Ui, glyph: &str, text: &str) -> Response {
    let pal = theme::palette(ui.ctx());
    let mut job = egui::text::LayoutJob::default();
    job.append(glyph, 0.0, egui::TextFormat { font_id: icon_font(13.0), color: pal.text_weak, ..Default::default() });
    job.append(
        text,
        10.0,
        egui::TextFormat { font_id: egui::FontId::proportional(14.0), color: pal.text, ..Default::default() },
    );
    ui.add(egui::Button::new(job).frame_when_inactive(false).min_size(vec2(236.0, 28.0)))
}

/// Filled accent button.
pub fn primary_button(ui: &mut Ui, text: &str, fill: Color32) -> Response {
    let fg = theme::on_color(fill);
    ui.add(
        egui::Button::new(RichText::new(text).color(fg).font(theme::semibold(14.0)))
            .fill(fill)
            .stroke(Stroke::NONE)
            .corner_radius(8)
            .min_size(vec2(0.0, 32.0)),
    )
}

/// Segmented control; returns the newly selected index if it changed.
pub fn segmented(ui: &mut Ui, labels: &[&str], selected: usize) -> Option<usize> {
    let pal = theme::palette(ui.ctx());
    let mut out = None;
    egui::Frame::new().fill(pal.surface2).corner_radius(9).inner_margin(3).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.horizontal(|ui| {
            let w = ((ui.available_width() - 2.0 * (labels.len() as f32 - 1.0)) / labels.len() as f32).max(40.0);
            for (i, l) in labels.iter().enumerate() {
                let sel = i == selected;
                let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
                let fill = if sel {
                    pal.surface
                } else if resp.hovered() {
                    pal.surface.gamma_multiply(0.5)
                } else {
                    Color32::TRANSPARENT
                };
                ui.painter().rect(
                    rect,
                    CornerRadius::same(7),
                    fill,
                    if sel { Stroke::new(1.0, pal.border) } else { Stroke::NONE },
                    StrokeKind::Inside,
                );
                let font = if sel { theme::semibold(13.0) } else { egui::FontId::proportional(13.0) };
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    l,
                    font,
                    if sel { pal.text } else { pal.text_weak },
                );
                if resp.clicked() && !sel {
                    out = Some(i);
                }
            }
        });
    });
    out
}

/// Horizontal usage bar.
pub fn bar(ui: &mut Ui, fraction: f32, color: Color32, height: f32) {
    let pal = theme::palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let r = CornerRadius::same((height / 2.0) as u8);
    ui.painter().rect_filled(rect, r, pal.surface2);
    let mut fill = rect;
    fill.set_width((rect.width() * fraction.clamp(0.0, 1.0)).max(if fraction > 0.0 { height } else { 0.0 }));
    if fraction > 0.0 {
        ui.painter().rect_filled(fill, r, color);
    }
}

/// Small rounded color swatch.
pub fn swatch(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(3), color);
}
