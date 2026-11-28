//! Right-hand panel: largest items, usage by type, cleanup suggestions and the
//! cleanup basket.

use super::{bar, primary_button, segmented, spinner_label, swatch, weak};
use crate::app::{Action, App, Highlight, SidebarTab};
use crate::theme::{self, icon};
use crate::util::{elide, format_age, percent};
use eframe::egui::{self, Align, Color32, CornerRadius, Layout, RichText, Sense, StrokeKind, vec2};
use sizesight_core::analysis::{CleanKind, Stats};
use sizesight_core::categories::Category;
use sizesight_core::scan::ScanState;
use sizesight_core::tree::{NodeId, Tree, flags};
use sizesight_core::{format_count, format_size};

pub fn show(app: &mut App, ui: &mut egui::Ui, scan: &ScanState, tree: &Tree) {
    let basket_label =
        if app.basket.is_empty() { "Cesta".to_string() } else { format!("Cesta ({})", app.basket.len()) };
    let tabs = ["Maiores", "Tipos", "Limpeza", basket_label.as_str()];
    let idx = match app.sidebar_tab {
        SidebarTab::Largest => 0,
        SidebarTab::Types => 1,
        SidebarTab::Cleanup => 2,
        SidebarTab::Basket => 3,
    };
    if let Some(i) = segmented(ui, &tabs, idx) {
        app.sidebar_tab = [SidebarTab::Largest, SidebarTab::Types, SidebarTab::Cleanup, SidebarTab::Basket][i];
    }
    ui.add_space(10.0);

    if app.sidebar_tab == SidebarTab::Basket {
        basket(app, ui, tree);
        return;
    }
    if !scan.is_done() {
        spinner_label(ui, "A análise fica disponível quando o escaneamento terminar.");
        return;
    }
    match app.sidebar_tab {
        SidebarTab::Largest => match app.stats.clone() {
            Some(s) if s.root == app.root => largest(app, ui, tree, &s),
            _ => spinner_label(ui, "Analisando…"),
        },
        SidebarTab::Types => match app.stats.clone() {
            Some(s) if s.root == app.root => types(app, ui, tree, &s),
            _ => spinner_label(ui, "Analisando…"),
        },
        SidebarTab::Cleanup => cleanup(app, ui, tree),
        SidebarTab::Basket => {}
    }
}

fn section_title(ui: &mut egui::Ui, text: &str, sub: &str) {
    let pal = theme::palette(ui.ctx());
    ui.label(RichText::new(text).font(theme::semibold(15.0)).color(pal.text));
    if !sub.is_empty() {
        ui.label(RichText::new(sub).small().color(pal.text_weak));
    }
    ui.add_space(6.0);
}

/// One clickable row: color mark, name, path hint and size. Returns the row response.
fn item_row(
    app: &mut App,
    ui: &mut egui::Ui,
    tree: &Tree,
    id: NodeId,
    sub: &str,
    color: Color32,
    fraction: f32,
) -> egui::Response {
    let pal = theme::palette(ui.ctx());
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 40.0), Sense::click());
    let selected = app.selected == Some(id);
    if resp.hovered() || selected {
        ui.painter().rect_filled(rect, CornerRadius::same(7), if selected { pal.accent_soft } else { pal.surface2 });
    }
    let p = ui.painter();
    // proportion bar at the bottom
    let bar_rect = egui::Rect::from_min_size(
        rect.left_bottom() + vec2(10.0, -4.0),
        vec2((w - 20.0) * fraction.clamp(0.0, 1.0), 2.0),
    );
    p.rect_filled(bar_rect, CornerRadius::same(1), color.gamma_multiply(0.8));
    p.rect_filled(
        egui::Rect::from_min_size(rect.left_top() + vec2(10.0, 11.0), vec2(10.0, 10.0)),
        CornerRadius::same(3),
        color,
    );
    let size = format_size(tree.node(id).size);
    let name_chars = ((w - 110.0) / 7.0).max(4.0) as usize;
    p.text(
        rect.left_top() + vec2(28.0, 7.0),
        egui::Align2::LEFT_TOP,
        elide(tree.name(id), name_chars),
        egui::FontId::proportional(13.5),
        pal.text,
    );
    p.text(
        rect.left_top() + vec2(28.0, 23.0),
        egui::Align2::LEFT_TOP,
        elide(sub, ((w - 40.0) / 6.0).max(4.0) as usize),
        egui::FontId::proportional(11.0),
        pal.text_weak,
    );
    p.text(rect.right_top() + vec2(-10.0, 7.0), egui::Align2::RIGHT_TOP, size, theme::semibold(13.0), pal.text);
    if app.in_basket(id) {
        p.text(
            rect.right_top() + vec2(-10.0, 23.0),
            egui::Align2::RIGHT_TOP,
            icon::DELETE,
            theme::icon_font(10.0),
            pal.danger,
        );
    }
    let resp = resp.on_hover_text(tree.path(id));
    if resp.clicked() {
        app.actions.push(Action::Reveal(id));
    }
    if resp.double_clicked() && tree.node(id).is_dir() {
        app.actions.push(Action::Navigate(id, None));
    }
    let in_basket = app.in_basket(id);
    let mut acts = Vec::new();
    resp.context_menu(|ui| super::treemap::context_menu(ui, tree, id, in_basket, &mut acts));
    app.actions.extend(acts);
    resp
}

fn relative_parent(tree: &Tree, id: NodeId, root: NodeId) -> String {
    let parent = tree.node(id).parent;
    if parent == sizesight_core::tree::NONE {
        return String::new();
    }
    let full = tree.path(parent);
    let base = tree.path(root);
    match full.strip_prefix(&base) {
        Some(rest) if parent != root => format!("…{}", rest),
        _ => full,
    }
}

fn largest(app: &mut App, ui: &mut egui::Ui, tree: &Tree, s: &Stats) {
    let pal = theme::palette(ui.ctx());
    ui.horizontal(|ui| {
        if ui.selectable_label(!app.largest_dirs, "Arquivos").clicked() {
            app.largest_dirs = false;
        }
        if ui.selectable_label(app.largest_dirs, "Pastas").clicked() {
            app.largest_dirs = true;
        }
    });
    ui.add_space(4.0);
    let ids: Vec<NodeId> = if app.largest_dirs { s.top_dirs.clone() } else { s.top_files.clone() };
    let ids: Vec<NodeId> = ids.into_iter().filter(|i| !tree.node(*i).has_flag(flags::REMOVED)).collect();
    let max = ids.first().map(|i| tree.node(*i).size).unwrap_or(1).max(1);
    let root = app.root;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for id in ids {
            let n = tree.node(id);
            let color = if n.is_dir() { pal.category(Category::Folder) } else { pal.category(n.category) };
            let sub = if n.is_dir() {
                format!("{} arquivos · {}", format_count(n.files as u64), relative_parent(tree, id, root))
            } else {
                let age = format_age(n.mtime, app.now);
                format!("{}{}{}", relative_parent(tree, id, root), if age.is_empty() { "" } else { " · " }, age)
            };
            item_row(app, ui, tree, id, &sub, color, n.size as f32 / max as f32);
        }
    });
}

fn types(app: &mut App, ui: &mut egui::Ui, tree: &Tree, s: &Stats) {
    let pal = theme::palette(ui.ctx());
    let total: u64 = s.by_category.iter().map(|c| c.0).sum::<u64>().max(1);
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        section_title(ui, "Por categoria", "Clique para destacar no mapa");
        let mut cats: Vec<Category> = Category::ALL_FILES.to_vec();
        cats.sort_by_key(|c| std::cmp::Reverse(s.by_category[*c as usize].0));
        for c in cats {
            let (size, count) = s.by_category[c as usize];
            if size == 0 && count == 0 {
                continue;
            }
            let active = app.highlight == Highlight::Category(c);
            let resp = ui
                .scope(|ui| {
                    ui.horizontal(|ui| {
                        swatch(ui, pal.category(c));
                        let t = RichText::new(c.label()).color(pal.text);
                        ui.label(if active { t.strong() } else { t });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(format_size(size)).font(theme::semibold(13.0)));
                            ui.label(
                                weak(ui, format!("{} · {}", percent(size, total), format_count(count as u64))).small(),
                            );
                        });
                    });
                    bar(ui, size as f32 / total as f32, pal.category(c), 5.0);
                })
                .response;
            let resp = ui.interact(resp.rect, ui.scope_id().with(("cat", c as u8)), Sense::click());
            if resp.hovered() || active {
                ui.painter().rect_stroke(
                    resp.rect.expand(3.0),
                    CornerRadius::same(6),
                    egui::Stroke::new(1.0, if active { pal.accent } else { pal.border }),
                    StrokeKind::Outside,
                );
            }
            if resp.clicked() {
                app.actions.push(Action::SetHighlight(Highlight::Category(c)));
            }
            ui.add_space(6.0);
        }

        ui.add_space(10.0);
        section_title(ui, "Por extensão", "");
        let max = s.by_ext.first().map(|e| e.size).unwrap_or(1).max(1);
        egui::Grid::new("exts").num_columns(3).striped(false).spacing([10.0, 4.0]).show(ui, |ui| {
            for e in &s.by_ext {
                let label = if e.ext.is_empty() { "(sem extensão)".to_string() } else { format!(".{}", e.ext) };
                let active = app.highlight == Highlight::Ext(e.ext.clone());
                let color = e.category.map(|c| pal.category(c)).unwrap_or(pal.rest);
                ui.horizontal(|ui| {
                    swatch(ui, color);
                    if ui.selectable_label(active, label).clicked() && !e.ext.is_empty() {
                        app.actions.push(Action::SetHighlight(Highlight::Ext(e.ext.clone())));
                    }
                });
                ui.label(weak(ui, format_count(e.count as u64)).small());
                ui.horizontal(|ui| {
                    ui.set_min_width(120.0);
                    ui.label(RichText::new(format_size(e.size)).font(theme::semibold(13.0)));
                    let _ = max;
                });
                ui.end_row();
            }
        });
        let _ = tree;
    });
}

fn cleanup(app: &mut App, ui: &mut egui::Ui, tree: &Tree) {
    let pal = theme::palette(ui.ctx());
    let Some(cands) = app.candidates.clone() else {
        spinner_label(ui, "Procurando o que pode ser limpo…");
        return;
    };
    let cands: Vec<_> = cands.into_iter().filter(|c| !tree.node(c.node).has_flag(flags::REMOVED)).collect();
    if cands.is_empty() {
        section_title(ui, "Tudo limpo", "Nenhum candidato óbvio à limpeza foi encontrado.");
        return;
    }
    let deletable_total: u64 = cands.iter().filter(|c| c.kind.deletable()).map(|c| tree.node(c.node).size).sum();
    section_title(
        ui,
        &format!("Até {} recuperáveis", format_size(deletable_total)),
        "Sugestões automáticas: revise antes de excluir.",
    );
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for kind in CleanKind::ALL {
            let items: Vec<_> = cands.iter().filter(|c| c.kind == kind).collect();
            if items.is_empty() {
                continue;
            }
            let total: u64 = items.iter().map(|c| tree.node(c.node).size).sum();
            egui::Frame::new().fill(pal.surface2).corner_radius(10).inner_margin(egui::Margin::same(10)).show(
                ui,
                |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(kind.label()).font(theme::semibold(14.0)).color(pal.text));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(format_size(total)).font(theme::semibold(14.0)).color(pal.accent));
                        });
                    });
                    ui.label(RichText::new(kind.hint()).small().color(pal.text_weak));
                    ui.add_space(4.0);
                    let id = ui.scope_id().with(("clean", kind as u8));
                    egui::CollapsingHeader::new(
                        weak(ui, format!("{} {}", items.len(), if items.len() == 1 { "item" } else { "itens" }))
                            .small(),
                    )
                    .id_salt(id)
                    .show(ui, |ui| {
                        for c in items.iter().take(200) {
                            let n = tree.node(c.node);
                            ui.horizontal(|ui| {
                                let in_b = app.in_basket(c.node);
                                if kind.deletable() {
                                    let glyph = if in_b { icon::CHECK } else { icon::ADD };
                                    let tip = if in_b { "Na cesta" } else { "Adicionar à cesta" };
                                    if super::icon_button(ui, glyph, tip, !in_b).clicked() {
                                        app.actions.push(Action::BasketAdd(vec![c.node]));
                                    }
                                }
                                let r = ui.add(
                                    egui::Label::new(
                                        RichText::new(elide(&tree.path(c.node), 60)).small().color(pal.text),
                                    )
                                    .sense(Sense::click())
                                    .truncate(),
                                );
                                if r.clicked() {
                                    app.actions.push(Action::Reveal(c.node));
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(format_size(n.size)).small().color(pal.text_weak));
                                });
                            });
                        }
                    });
                    if kind.deletable() {
                        let ids: Vec<NodeId> = items.iter().map(|c| c.node).filter(|n| !app.in_basket(*n)).collect();
                        if !ids.is_empty()
                            && super::icon_text_button(ui, icon::BASKET, "Adicionar tudo à cesta").clicked()
                        {
                            app.actions.push(Action::BasketAdd(ids));
                            app.sidebar_tab = SidebarTab::Basket;
                        }
                    }
                },
            );
            ui.add_space(8.0);
        }
    });
}

fn basket(app: &mut App, ui: &mut egui::Ui, tree: &Tree) {
    let pal = theme::palette(ui.ctx());
    if app.basket.is_empty() {
        section_title(ui, "Cesta de limpeza vazia", "");
        ui.label(
            RichText::new(
                "Adicione arquivos e pastas pelo menu de contexto (botão direito) do mapa, \
                 pelas listas ou pelas sugestões de Limpeza. Depois exclua tudo de uma vez.",
            )
            .color(pal.text_weak),
        );
        return;
    }
    let items: Vec<NodeId> = app.basket.iter().copied().filter(|i| !tree.node(*i).has_flag(flags::REMOVED)).collect();
    let total: u64 = items.iter().map(|i| tree.node(*i).size).sum();
    egui::Frame::new().fill(pal.accent_soft).corner_radius(10).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new("Espaço a liberar").small().color(pal.text_weak));
        ui.label(RichText::new(format_size(total)).font(theme::semibold(26.0)).color(pal.text));
        ui.label(
            RichText::new(format!(
                "{} {}",
                items.len(),
                if items.len() == 1 { "item selecionado" } else { "itens selecionados" }
            ))
            .small()
            .color(pal.text_weak),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if primary_button(ui, "Mover para a Lixeira", pal.accent).clicked() {
                app.actions.push(Action::RequestDelete(items.clone(), false));
            }
            let perm =
                egui::Button::new(RichText::new("Excluir permanentemente").color(pal.danger)).min_size(vec2(0.0, 32.0));
            if ui.add(perm).clicked() {
                app.actions.push(Action::RequestDelete(items.clone(), true));
            }
        });
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(weak(ui, "Itens").small());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(egui::Button::new(RichText::new("Limpar cesta").small()).frame(false)).clicked() {
                app.actions.push(Action::BasketClear);
            }
        });
    });
    let max = items.iter().map(|i| tree.node(*i).size).max().unwrap_or(1).max(1);
    let root = app.root;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for id in items {
            let n = tree.node(id);
            let color = if n.is_dir() { pal.category(Category::Folder) } else { pal.category(n.category) };
            let sub = relative_parent(tree, id, root);
            let resp = item_row(app, ui, tree, id, &sub, color, n.size as f32 / max as f32);
            // inline remove button
            let btn = egui::Rect::from_center_size(resp.rect.right_center() + vec2(-90.0, 0.0), vec2(22.0, 22.0));
            if resp.hovered() || ui.rect_contains_pointer(btn) {
                let r = ui
                    .put(btn, egui::Button::new(RichText::new(icon::CANCEL).font(theme::icon_font(10.0))).frame(false));
                if r.on_hover_text("Remover da cesta").clicked() {
                    app.actions.push(Action::BasketRemove(id));
                }
            }
        }
    });
}
