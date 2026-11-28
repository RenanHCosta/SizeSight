use super::{icon_button, icon_text_button};
use crate::app::{Action, App};
use crate::settings::{ColorMode, ThemeChoice};
use crate::theme::{self, icon};
use eframe::egui::{self, Align, Layout, RichText, Sense, vec2};
use sizesight_core::scan::ScanState;
use sizesight_core::tree::{NONE, Tree};

pub fn show(app: &mut App, ui: &mut egui::Ui, scan: &ScanState, tree: &Tree) {
    let pal = theme::palette(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if icon_button(ui, icon::HOME, "Início: escolher outro disco ou pasta", true).clicked() {
            app.actions.push(Action::Home);
        }
        ui.add_space(4.0);
        if icon_button(ui, icon::BACK, "Voltar (Alt+←)", !app.back.is_empty()).clicked() {
            app.actions.push(Action::Back);
        }
        if icon_button(ui, icon::FORWARD, "Avançar (Alt+→)", !app.fwd.is_empty()).clicked() {
            app.actions.push(Action::Forward);
        }
        let can_up = tree.node(app.root).parent != NONE;
        if icon_button(ui, icon::UP, "Pasta acima (Backspace)", can_up).clicked() {
            app.actions.push(Action::Up);
        }
        ui.add_space(8.0);

        // Right side first so the breadcrumb gets the remaining width.
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let sb_tip = if app.settings.sidebar { "Ocultar painel lateral" } else { "Mostrar painel lateral" };
            if icon_button(ui, icon::SIDEBAR, sb_tip, true).clicked() {
                app.settings.sidebar = !app.settings.sidebar;
                app.settings.save();
            }
            theme_button(app, ui);
            if scan.is_done() {
                if icon_button(ui, icon::REFRESH, "Escanear novamente (F5)", true).clicked() {
                    app.actions.push(Action::Rescan);
                }
            } else if icon_text_button(ui, icon::CANCEL, "Parar").clicked() {
                app.actions.push(Action::Cancel);
            }

            // Color mode
            let mut mode = app.settings.color_mode;
            egui::ComboBox::from_id_salt("color-mode").selected_text(mode.label()).width(110.0).show_ui(ui, |ui| {
                for m in [ColorMode::Type, ColorMode::Age, ColorMode::Folder] {
                    ui.selectable_value(&mut mode, m, m.label());
                }
                if mode == ColorMode::Age {
                    ui.separator();
                    age_legend(ui);
                }
            });
            if mode != app.settings.color_mode {
                app.settings.color_mode = mode;
                app.settings.save();
            }

            // Search
            let search = egui::TextEdit::singleline(&mut app.search)
                .hint_text(format!("{}  Filtrar por nome", icon::SEARCH))
                .desired_width(190.0)
                .margin(vec2(8.0, 5.0));
            let r = ui.add(search);
            if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F)) {
                r.request_focus();
            }
            if !app.search.is_empty() && icon_button(ui, icon::CANCEL, "Limpar filtro", true).clicked() {
                app.search.clear();
            }

            ui.add_space(8.0);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| breadcrumb(app, ui, tree, pal));
        });
    });
}

fn theme_button(app: &mut App, ui: &mut egui::Ui) {
    let (glyph, tip, next) = match app.settings.theme {
        ThemeChoice::System => (icon::SYSTEM, "Tema: seguir o sistema", ThemeChoice::Light),
        ThemeChoice::Light => (icon::BRIGHTNESS, "Tema: claro", ThemeChoice::Dark),
        ThemeChoice::Dark => (icon::MOON, "Tema: escuro", ThemeChoice::System),
    };
    if icon_button(ui, glyph, tip, true).clicked() {
        app.actions.push(Action::SetTheme(next));
    }
}

pub fn age_legend(ui: &mut egui::Ui) {
    let pal = theme::palette(ui.ctx());
    for (i, l) in ["Último mês", "Até 6 meses", "Até 1 ano", "Até 3 anos", "Mais de 3 anos"].iter().enumerate() {
        ui.horizontal(|ui| {
            super::swatch(ui, crate::ui::treemap::age_color(pal, i));
            ui.label(RichText::new(*l).small());
        });
    }
}

fn breadcrumb(app: &mut App, ui: &mut egui::Ui, tree: &Tree, pal: &theme::Palette) {
    let chain = tree.ancestry(app.root);
    ui.spacing_mut().item_spacing.x = 2.0;
    // Show the root, an ellipsis, and the last few segments when the path is deep.
    let max = ((ui.available_width() / 110.0) as usize).clamp(2, 12);
    let skip = chain.len().saturating_sub(max);
    for (i, &id) in chain.iter().enumerate() {
        if i > 0 && i < skip.max(1) {
            if i == 1 {
                ui.label(RichText::new("…").color(pal.text_weak));
                ui.label(RichText::new(icon::CHEVRON).font(theme::icon_font(9.0)).color(pal.text_weak));
            }
            continue;
        }
        let last = i + 1 == chain.len();
        let name = if i == 0 {
            // Long folder roots show only their tail: "…\Temp\sizesight-demo".
            let rp = tree.root_path().trim_end_matches('\\');
            let parts: Vec<&str> = rp.split('\\').collect();
            if rp.len() > 28 && parts.len() > 2 {
                format!("…\\{}", parts[parts.len() - 2..].join("\\"))
            } else {
                rp.to_string()
            }
        } else {
            tree.name(id).to_string()
        };
        let name = crate::util::elide(&name, 32).into_owned();
        let text = if last {
            RichText::new(name).font(theme::semibold(14.0)).color(pal.text)
        } else {
            RichText::new(name).color(pal.text_weak)
        };
        let resp = ui.add(egui::Button::new(text).frame(false).sense(Sense::click()));
        let resp = resp.on_hover_text(tree.path(id));
        if resp.clicked() && !last {
            app.actions.push(Action::Navigate(id, None));
        }
        if !last {
            ui.label(RichText::new(icon::CHEVRON).font(theme::icon_font(9.0)).color(pal.text_weak));
        }
    }
}
