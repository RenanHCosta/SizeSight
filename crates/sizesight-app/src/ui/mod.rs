pub mod sidebar;
pub mod toolbar;
pub mod treemap;
pub mod welcome;
mod widgets;

pub use widgets::*;

use crate::app::{Action, App};
use crate::theme::{self, icon};
use eframe::egui::{self, Align, Align2, Frame, Layout, Margin, RichText, Stroke};
use sizesight_core::scan::ScanState;
use sizesight_core::tree::Tree;
use sizesight_core::{format_count, format_size};
use std::time::Duration;

pub fn main_view(app: &mut App, ui: &mut egui::Ui, scan: &ScanState, tree: &Tree) {
    let pal = theme::palette(ui.ctx());
    egui::Panel::top("toolbar")
        .frame(Frame::new().fill(pal.surface).inner_margin(Margin::symmetric(10, 8)).stroke(Stroke::NONE))
        .show(ui, |ui| toolbar::show(app, ui, scan, tree));
    egui::Panel::bottom("status")
        .frame(Frame::new().fill(pal.surface).inner_margin(Margin::symmetric(12, 5)))
        .show(ui, |ui| status_bar(app, ui, scan, tree));
    if app.settings.sidebar {
        egui::Panel::right("sidebar")
            .resizable(true)
            .default_size(360.0)
            .size_range(280.0..=640.0)
            .frame(Frame::new().fill(pal.surface).inner_margin(Margin::same(12)))
            .show(ui, |ui| sidebar::show(app, ui, scan, tree));
    }
    egui::CentralPanel::default()
        .frame(Frame::new().fill(pal.bg).inner_margin(Margin::same(8)))
        .show(ui, |ui| treemap::show(app, ui, scan, tree));
}

fn status_bar(app: &mut App, ui: &mut egui::Ui, scan: &ScanState, tree: &Tree) {
    let pal = theme::palette(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        let p = &scan.progress;
        use std::sync::atomic::Ordering::Relaxed;
        if !scan.is_done() {
            ui.add(egui::Spinner::new().size(14.0).color(pal.accent));
            let total = p.records_total.load(Relaxed);
            let msg = if total > 0 && tree.len() <= 1 {
                let done = p.records_done.load(Relaxed);
                format!("Lendo a MFT… {}%", done * 100 / total.max(1))
            } else {
                format!(
                    "Escaneando… {} arquivos · {}",
                    format_count(p.files.load(Relaxed)),
                    format_size(tree.root().size)
                )
            };
            ui.label(RichText::new(msg).color(pal.text));
            let elapsed = scan.elapsed().as_secs();
            ui.label(RichText::new(format!("{:02}:{:02}", elapsed / 60, elapsed % 60)).color(pal.text_weak));
            let cur = p.current.lock().clone();
            ui.add(egui::Label::new(RichText::new(cur).color(pal.text_weak).small()).truncate());
        } else {
            let root = tree.root();
            ui.label(
                RichText::new(format!("{} · {} arquivos", format_size(root.size), format_count(root.files as u64)))
                    .color(pal.text),
            );
            let engine = *scan.engine.lock();
            let e = scan.elapsed();
            let secs = e.as_secs_f32();
            let t = if secs < 60.0 {
                format!("{secs:.1} s").replace('.', ",")
            } else {
                format!("{}m{:02}s", e.as_secs() / 60, e.as_secs() % 60)
            };
            ui.label(RichText::new(format!("{} em {t}", engine.label())).color(pal.text_weak)).on_hover_text(
                match engine {
                    sizesight_core::scan::Engine::Mft => "Tabela mestre de arquivos do NTFS lida diretamente do disco.",
                    sizesight_core::scan::Engine::Walk => "Enumeração paralela das pastas.",
                },
            );
            if scan.is_cancelled() {
                ui.label(
                    RichText::new("Escaneamento interrompido: resultados parciais").color(ui.visuals().warn_fg_color),
                );
            }
            if let Some(err) = scan.error.lock().as_ref() {
                ui.label(RichText::new(format!("{} {err}", icon::WARNING)).color(ui.visuals().warn_fg_color).small());
            }
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some((free, total)) = app.disk {
                ui.label(
                    RichText::new(format!("{} livres de {}", format_size(free), format_size(total)))
                        .color(pal.text_weak),
                );
            }
            if !app.elevated && is_drive_root(&app.scan_path) {
                let r = ui.add(
                    egui::Button::new(
                        RichText::new(format!("{}  Modo rápido", icon::SHIELD)).small().color(pal.accent),
                    )
                    .frame(false),
                );
                if r.on_hover_text(
                    "Reiniciar como administrador para ler a MFT diretamente: escaneamento muito mais rápido.",
                )
                .clicked()
                {
                    app.actions.push(Action::RelaunchAdmin);
                }
            }
            if let Some(sel) = app.selected.filter(|s| (*s as usize) < tree.len()) {
                let n = tree.node(sel);
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{}  ·  {}", tree.path(sel), format_size(n.size)))
                            .color(pal.text_weak)
                            .small(),
                    )
                    .truncate(),
                );
            }
        });
    });
}

pub fn is_drive_root(p: &str) -> bool {
    let b = p.as_bytes();
    (b.len() == 2 || (b.len() == 3 && b[2] == b'\\')) && b[1] == b':'
}

/// Modal dialogs and toasts drawn above everything.
pub fn overlays(app: &mut App, ctx: &egui::Context) {
    let pal = theme::palette(ctx);
    if app.delete.is_some() {
        delete_modal(app, ctx);
    }
    // Toasts
    app.toasts.retain(|t| t.at.elapsed() < Duration::from_secs(5));
    if !app.toasts.is_empty() {
        ctx.request_repaint_after(Duration::from_millis(250));
        egui::Area::new(egui::Id::unique("toasts"))
            .anchor(Align2::RIGHT_BOTTOM, [-16.0, -44.0])
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                for t in app.toasts.iter().rev().take(4) {
                    Frame::new()
                        .fill(pal.surface)
                        .stroke(Stroke::new(1.0, if t.error { pal.danger } else { pal.border }))
                        .corner_radius(10)
                        .shadow(ui.visuals().popup_shadow)
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (ic, col) =
                                    if t.error { (icon::WARNING, pal.danger) } else { (icon::CHECK, pal.success) };
                                ui.label(RichText::new(ic).font(theme::icon_font(14.0)).color(col));
                                ui.label(RichText::new(&t.text).color(pal.text));
                            });
                        });
                    ui.add_space(6.0);
                }
            });
    }
}

fn delete_modal(app: &mut App, ctx: &egui::Context) {
    let pal = theme::palette(ctx);
    let Some(d) = &app.delete else { return };
    let mut actions = Vec::new();
    let resp = egui::Modal::new(egui::Id::unique("confirm-delete"))
        .frame(
            Frame::new()
                .fill(pal.surface)
                .corner_radius(14)
                .stroke(Stroke::new(1.0, pal.border))
                .inner_margin(Margin::same(22))
                .shadow(ctx.global_style().visuals.window_shadow),
        )
        .show(ctx, |ui| {
            ui.set_width(460.0);
            let (title, col) = if d.permanent {
                ("Excluir permanentemente?", pal.danger)
            } else {
                ("Mover para a Lixeira?", pal.text)
            };
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(if d.permanent { icon::WARNING } else { icon::DELETE })
                        .font(theme::icon_font(20.0))
                        .color(col),
                );
                ui.label(RichText::new(title).font(theme::semibold(19.0)).color(pal.text));
            });
            ui.add_space(6.0);
            let n = d.paths.len();
            ui.label(
                RichText::new(format!("{} {} · {}", n, if n == 1 { "item" } else { "itens" }, format_size(d.total)))
                    .color(pal.text_weak),
            );
            ui.add_space(8.0);
            Frame::new().fill(pal.surface2).corner_radius(8).inner_margin(Margin::same(10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                    for p in d.paths.iter() {
                        ui.add(egui::Label::new(RichText::new(p).small().color(pal.text)).truncate());
                    }
                });
            });
            ui.add_space(8.0);
            let msg = if d.permanent {
                "Esta ação não pode ser desfeita. Os itens não irão para a Lixeira."
            } else {
                "Você poderá restaurá-los pela Lixeira. O espaço só é liberado ao esvaziá-la."
            };
            ui.label(RichText::new(msg).small().color(if d.permanent { pal.danger } else { pal.text_weak }));
            ui.add_space(14.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if d.running {
                    ui.add(egui::Spinner::new().color(pal.accent));
                    ui.label(RichText::new("Excluindo…").color(pal.text_weak));
                    return;
                }
                let label = if d.permanent { "Excluir permanentemente" } else { "Mover para a Lixeira" };
                let fill = if d.permanent { pal.danger } else { pal.accent };
                if primary_button(ui, label, fill).clicked() {
                    actions.push(Action::ConfirmDelete);
                }
                if ui.button("Cancelar").clicked() {
                    actions.push(Action::CancelDelete);
                }
            });
        });
    if resp.should_close() {
        actions.push(Action::CancelDelete);
    }
    app.actions.extend(actions);
}

pub fn spinner_label(ui: &mut egui::Ui, text: &str) {
    let pal = theme::palette(ui.ctx());
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(14.0).color(pal.accent));
        ui.label(RichText::new(text).color(pal.text_weak));
    });
}

pub fn weak(ui: &egui::Ui, text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(theme::palette(ui.ctx()).text_weak)
}
