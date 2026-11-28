//! Start screen: pick a drive or folder.

use super::{icon_text_button, primary_button};
use crate::app::{Action, App};
use crate::settings::ThemeChoice;
use crate::theme::{self, icon};
use eframe::egui::{self, CornerRadius, Frame, Margin, RichText, Sense, Stroke, StrokeKind, vec2};
use sizesight_core::format_size;

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let pal = theme::palette(ui.ctx());
    egui::CentralPanel::default().frame(Frame::new().fill(pal.bg)).show(ui, |ui| {
        // Theme toggle in the corner.
        let corner = egui::Rect::from_min_size(ui.max_rect().right_top() + vec2(-46.0, 12.0), vec2(34.0, 30.0));
        let (glyph, next) = match app.settings.theme {
            ThemeChoice::System => (icon::SYSTEM, ThemeChoice::Light),
            ThemeChoice::Light => (icon::BRIGHTNESS, ThemeChoice::Dark),
            ThemeChoice::Dark => (icon::MOON, ThemeChoice::System),
        };
        if ui
            .put(corner, egui::Button::new(RichText::new(glyph).font(theme::icon_font(14.0))))
            .on_hover_text("Alternar tema (sistema / claro / escuro)")
            .clicked()
        {
            app.actions.push(Action::SetTheme(next));
        }

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let width = (ui.available_width() - 32.0).min(760.0);
            let margin = ((ui.available_width() - width) / 2.0).max(16.0);
            ui.add_space(48.0);
            ui.horizontal(|ui| {
                ui.add_space(margin);
                ui.vertical(|ui| {
                    ui.set_max_width(width);
                    content(app, ui, width);
                    ui.add_space(32.0);
                });
            });
        });
    });
}

fn content(app: &mut App, ui: &mut egui::Ui, width: f32) {
    let pal = theme::palette(ui.ctx());
    ui.horizontal(|ui| {
        logo(ui, 44.0);
        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.label(RichText::new("SizeSight").font(theme::semibold(30.0)).color(pal.text));
            ui.label(RichText::new("Veja o que ocupa seu disco e libere espaço em segundos.").color(pal.text_weak));
        });
    });
    ui.add_space(28.0);
    ui.label(RichText::new("Escolha um disco").font(theme::semibold(16.0)).color(pal.text));
    ui.add_space(8.0);

    let cols = if width > 600.0 { 2 } else { 1 };
    let card_w = (width - 12.0 * (cols as f32 - 1.0)) / cols as f32;
    let drives = app.drives.clone();
    for row in drives.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            for d in row {
                drive_card(app, ui, d, card_w);
            }
        });
        ui.add_space(12.0);
    }

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if icon_text_button(ui, icon::FOLDER_OPEN, "Escolher pasta…").clicked() {
            app.actions.push(Action::PickFolder);
        }
        ui.label(RichText::new("ou arraste uma pasta para esta janela").color(pal.text_weak));
    });

    ui.add_space(24.0);
    if !app.elevated {
        Frame::new().fill(pal.accent_soft).corner_radius(12).inner_margin(Margin::same(14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon::BOLT).font(theme::icon_font(18.0)).color(pal.accent));
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Escaneamento muito mais rápido").font(theme::semibold(14.0)).color(pal.text),
                    );
                    ui.label(
                        RichText::new(
                            "Como administrador, o SizeSight lê a tabela mestre do NTFS (MFT) diretamente \
                             e analisa discos inteiros em segundos.",
                        )
                        .small()
                        .color(pal.text_weak),
                    );
                });
            });
            ui.add_space(6.0);
            if primary_button(ui, "Reiniciar como administrador", pal.accent).clicked() {
                app.actions.push(Action::RelaunchAdmin);
            }
        });
    } else {
        ui.horizontal(|ui| {
            ui.label(RichText::new(icon::SHIELD).font(theme::icon_font(13.0)).color(pal.success));
            ui.label(
                RichText::new("Executando como administrador: discos NTFS usam a leitura rápida da MFT.")
                    .small()
                    .color(pal.text_weak),
            );
        });
    }
}

fn drive_card(app: &mut App, ui: &mut egui::Ui, d: &crate::platform::Drive, w: f32) {
    let pal = theme::palette(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 92.0), Sense::click());
    let hovered = resp.hovered();
    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(12),
        pal.surface,
        Stroke::new(1.0, if hovered { pal.accent } else { pal.border }),
        StrokeKind::Inside,
    );
    let glyph = if d.network {
        icon::NETWORK
    } else if d.removable {
        icon::USB
    } else {
        icon::DRIVE
    };
    let ic = rect.left_top() + vec2(18.0, 18.0);
    p.rect_filled(egui::Rect::from_min_size(ic, vec2(36.0, 36.0)), CornerRadius::same(9), pal.accent_soft);
    p.text(ic + vec2(18.0, 18.0), egui::Align2::CENTER_CENTER, glyph, theme::icon_font(17.0), pal.accent);
    let label = if d.label.is_empty() {
        if d.removable {
            "Unidade removível"
        } else if d.network {
            "Unidade de rede"
        } else {
            "Disco local"
        }
        .to_string()
    } else {
        d.label.clone()
    };
    let letter = d.root.trim_end_matches('\\');
    p.text(
        rect.left_top() + vec2(66.0, 16.0),
        egui::Align2::LEFT_TOP,
        format!("{label} ({letter})"),
        theme::semibold(15.0),
        pal.text,
    );
    let used = d.total.saturating_sub(d.free);
    let frac = if d.total > 0 { used as f32 / d.total as f32 } else { 0.0 };
    p.text(
        rect.left_top() + vec2(66.0, 37.0),
        egui::Align2::LEFT_TOP,
        format!("{} livres de {}", format_size(d.free), format_size(d.total)),
        egui::FontId::proportional(12.5),
        pal.text_weak,
    );
    if !d.fs.is_empty() {
        p.text(
            rect.right_top() + vec2(-16.0, 18.0),
            egui::Align2::RIGHT_TOP,
            &d.fs,
            egui::FontId::proportional(11.0),
            pal.text_weak,
        );
    }
    // usage bar
    let bar = egui::Rect::from_min_size(rect.left_bottom() + vec2(18.0, -22.0), vec2(w - 36.0, 7.0));
    p.rect_filled(bar, CornerRadius::same(4), pal.surface2);
    let color = if frac > 0.9 { pal.danger } else { pal.accent };
    let mut fill = bar;
    fill.set_width((bar.width() * frac).max(7.0));
    p.rect_filled(fill, CornerRadius::same(4), color);
    let resp = resp.on_hover_text(format!("Escanear {}", d.root)).on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        app.actions.push(Action::Scan(d.root.clone()));
    }
}

/// The app mark, drawn with shapes (matches the .ico).
pub fn logo(ui: &mut egui::Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same((size * 0.22) as u8), egui::Color32::from_rgb(0x6A, 0x51, 0xEE));
    let u = |x: f32, y: f32, w: f32, h: f32| {
        egui::Rect::from_min_size(rect.min + vec2(x * size, y * size), vec2(w * size, h * size))
    };
    let r = CornerRadius::same((size * 0.06) as u8);
    let white = egui::Color32::WHITE;
    p.rect_filled(u(0.16, 0.16, 0.40, 0.68), r, white.gamma_multiply(0.95));
    p.rect_filled(u(0.60, 0.16, 0.24, 0.38), r, white.gamma_multiply(0.75));
    p.rect_filled(u(0.60, 0.58, 0.24, 0.26), r, white.gamma_multiply(0.5));
}
