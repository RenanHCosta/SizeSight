//! Treemap canvas: layout caching, mesh rendering, labels, hover, zoom animation
//! and the item context menu.

use crate::app::{ANIM_SECS, Action, AnimFrom, App, Highlight};
use crate::settings::ColorMode;
use crate::theme::{self, Palette, darken, icon, lighten, mix, on_color};
use crate::util::{contains_ci, elide, format_age, format_date, percent};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Mesh, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, pos2,
    vec2,
};
use sizesight_core::categories::{Category, extension};
use sizesight_core::layout::{self, Kind, LRect, Params};
use sizesight_core::scan::ScanState;
use sizesight_core::tree::{NONE, NodeId, Tree, flags};
use sizesight_core::{format_count, format_size};
use std::time::{Duration, Instant};

const HEADER: f32 = 20.0;

pub fn show(app: &mut App, ui: &mut egui::Ui, scan: &ScanState, tree: &Tree) {
    let pal = theme::palette(ui.ctx());
    let canvas = ui.available_rect_before_wrap();
    let resp = ui.allocate_rect(canvas, Sense::click());
    let time = ui.input(|i| i.time);

    rebuild_layout(app, tree, scan, canvas);

    // Animation transform (canvas-local layout space → screen).
    let mut anim_t = 1.0f32;
    let mut target = Rect::from_min_size(Pos2::ZERO, canvas.size());
    if let Some(a) = app.tm.anim {
        let p = ((time - a.start) / ANIM_SECS).clamp(0.0, 1.0) as f32;
        if p >= 1.0 {
            app.tm.anim = None;
        } else if let Some(from) = a.resolved {
            anim_t = ease(p);
            target = lerp_rect(from, target, anim_t);
            ui.ctx().request_repaint();
        } else {
            app.tm.anim = None;
        }
    }
    let full = canvas.size();
    let map = |r: &layout::Rect| -> Rect {
        let sx = target.width() / full.x;
        let sy = target.height() / full.y;
        Rect::from_min_size(
            canvas.min + vec2(target.min.x + r.x * sx, target.min.y + r.y * sy),
            vec2(r.w * sx, r.h * sy),
        )
    };
    let animating = anim_t < 1.0;

    let painter = ui.painter_at(canvas);
    painter.rect_filled(canvas, CornerRadius::same(8), pal.canvas);

    let query = app.search.trim().to_lowercase();
    let filtering = !query.is_empty() || app.highlight != Highlight::None;
    let mode = app.settings.color_mode;

    // Pass 1: directory frames (rounded shapes) and leaf tiles (one mesh).
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(app.tm.rects.len() * 4);
    mesh.reserve_triangles(app.tm.rects.len() * 2);
    let mut labels: Vec<(usize, Rect, Color32)> = Vec::new();
    for (i, lr) in app.tm.rects.iter().enumerate() {
        let r = map(&lr.rect);
        if !r.intersects(canvas) || r.width() < 0.6 || r.height() < 0.6 {
            continue;
        }
        let node = tree.node(lr.node);
        match lr.kind {
            Kind::Dir { expanded: true, .. } => {
                if lr.depth == 0 {
                    continue;
                }
                let base = pal.dir_frames[(lr.depth as usize - 1) % pal.dir_frames.len()];
                let fill = if mode == ColorMode::Folder {
                    mix(base, folder_color(pal, tree, app.root, lr.node), if pal.dark { 0.28 } else { 0.35 })
                } else {
                    base
                };
                let radius = if r.width() > 16.0 && r.height() > 16.0 { 4 } else { 1 };
                painter.rect_filled(r, CornerRadius::same(radius), fill);
                labels.push((i, r, pal.dir_header_text));
            }
            _ => {
                let mut color = match lr.kind {
                    Kind::Rest { .. } => pal.rest,
                    Kind::Dir { .. } => tile_color(pal, mode, tree, app.root, lr.node, node.mtime, app.now, true),
                    _ => tile_color(pal, mode, tree, app.root, lr.node, node.mtime, app.now, false),
                };
                if filtering && !matches_filter(app, tree, lr, &query) {
                    color = mix(color, pal.canvas, 0.78);
                }
                let tile = if r.width() > 3.0 && r.height() > 3.0 { r.shrink(0.5) } else { r };
                cushion(&mut mesh, tile, color, pal.dark);
                if r.width() >= 42.0 && r.height() >= 20.0 {
                    labels.push((i, r, on_color(color)));
                }
            }
        }
    }
    painter.add(Shape::mesh(mesh));

    // Pass 2: labels.
    for &(i, r, color) in &labels {
        let lr = &app.tm.rects[i];
        draw_label(&painter, tree, lr, r, color, pal);
    }

    // Pass 3: basket marks, selection, hover.
    for lr in app.tm.rects.iter() {
        if matches!(lr.kind, Kind::Rest { .. }) || !app.in_basket(lr.node) {
            continue;
        }
        let r = map(&lr.rect);
        painter.rect_stroke(r.shrink(1.0), CornerRadius::same(3), Stroke::new(2.0, pal.danger), StrokeKind::Inside);
        if r.width() > 22.0 && r.height() > 22.0 {
            let c = pos2(r.max.x - 11.0, r.min.y + 11.0);
            painter.circle_filled(c, 8.0, pal.danger);
            painter.text(c, Align2::CENTER_CENTER, icon::DELETE, theme::icon_font(9.0), Color32::WHITE);
        }
    }
    if let Some(sel) = app.selected
        && let Some(lr) = app.tm.rects.iter().rev().find(|l| l.node == sel && !matches!(l.kind, Kind::Rest { .. }))
    {
        let r = map(&lr.rect);
        painter.rect_stroke(r, CornerRadius::same(3), Stroke::new(2.5, pal.accent), StrokeKind::Inside);
    }

    // Hover / hit testing (disabled during the zoom animation).
    app.tm.hovered = None;
    if !animating && let Some(p) = resp.hover_pos() {
        let local = p - canvas.min;
        app.tm.hovered = layout::hit(&app.tm.rects, local.x, local.y);
    }
    if let Some(h) = app.tm.hovered {
        let lr = app.tm.rects[h];
        let r = map(&lr.rect);
        let stroke_col = if pal.dark { Color32::from_white_alpha(220) } else { Color32::from_black_alpha(170) };
        painter.rect_stroke(r, CornerRadius::same(3), Stroke::new(1.5, stroke_col), StrokeKind::Inside);
    }

    if tree.root().size == 0 && scan.is_done() {
        painter.text(
            canvas.center(),
            Align2::CENTER_CENTER,
            "Nada encontrado aqui",
            FontId::proportional(16.0),
            pal.text_weak,
        );
    }

    handle_interaction(app, ui, &resp, tree, canvas, &map);
}

fn handle_interaction(
    app: &mut App,
    ui: &mut egui::Ui,
    resp: &egui::Response,
    tree: &Tree,
    canvas: Rect,
    map: &dyn Fn(&layout::Rect) -> Rect,
) {
    let hovered = app.tm.hovered.map(|h| app.tm.rects[h]);
    let local_rect = |lr: &LRect| map(&lr.rect).translate(-canvas.min.to_vec2());

    if resp.clicked() {
        let target = hovered.map(|lr| target_node(&lr));
        app.actions.push(Action::Select(target));
    }
    if resp.double_clicked()
        && let Some(lr) = hovered
    {
        match lr.kind {
            Kind::Dir { .. } => app.actions.push(Action::Navigate(lr.node, Some(local_rect(&lr)))),
            Kind::Rest { .. } => {
                if lr.node != app.root {
                    app.actions.push(Action::Navigate(lr.node, None))
                }
            }
            Kind::File => {
                let parent = tree.node(lr.node).parent;
                if parent != app.root
                    && parent != NONE
                    && let Some(pr) = app.tm.rects.iter().find(|l| l.node == parent)
                {
                    app.actions.push(Action::Navigate(parent, Some(local_rect(pr))));
                }
            }
        }
    }
    if resp.middle_clicked() {
        app.actions.push(Action::Up);
    }

    // Mouse wheel: up = zoom one level toward the pointer, down = zoom out.
    if resp.hovered() {
        let dy: f32 = ui.input(|i| {
            i.raw
                .events
                .iter()
                .map(|e| match e {
                    egui::Event::MouseWheel { delta, .. } => delta.y,
                    _ => 0.0,
                })
                .sum()
        });
        let ready = app.tm.last_wheel.is_none_or(|t| t.elapsed() > Duration::from_millis(220));
        if dy.abs() > 0.5 && ready {
            app.tm.last_wheel = Some(Instant::now());
            if dy > 0.0 {
                if let Some(lr) = hovered {
                    // Child of the current root on the path to the hovered node.
                    let mut n = target_node(&lr);
                    let mut child = NONE;
                    while n != NONE && n != app.root {
                        child = n;
                        n = tree.node(n).parent;
                    }
                    if child != NONE
                        && tree.node(child).is_dir()
                        && let Some(cr) = app.tm.rects.iter().find(|l| l.node == child)
                    {
                        app.actions.push(Action::Navigate(child, Some(local_rect(cr))));
                    }
                }
            } else {
                app.actions.push(Action::Up);
            }
        }
    }

    if resp.secondary_clicked() {
        app.tm.context_node = hovered.map(|lr| target_node(&lr));
        if let Some(n) = app.tm.context_node {
            app.actions.push(Action::Select(Some(n)));
        }
    }
    if let Some(node) = app.tm.context_node {
        let mut acts = Vec::new();
        let in_basket = app.in_basket(node);
        resp.context_menu(|ui| context_menu(ui, tree, node, in_basket, &mut acts));
        app.actions.extend(acts);
    }

    // Tooltip
    if let Some(lr) = hovered
        && !resp.context_menu_opened()
    {
        let root = app.root;
        let now = app.now;
        resp.clone().on_hover_ui_at_pointer(|ui| tooltip(ui, tree, &lr, root, now));
    }
}

/// The node an interaction targets: rest blocks stand for their parent folder.
fn target_node(lr: &LRect) -> NodeId {
    lr.node
}

pub fn context_menu(ui: &mut egui::Ui, tree: &Tree, node: NodeId, in_basket: bool, acts: &mut Vec<Action>) {
    let pal = theme::palette(ui.ctx());
    ui.set_min_width(230.0);
    let n = tree.node(node);
    ui.label(RichText::new(elide(tree.name(node), 40)).font(theme::semibold(13.0)).color(pal.text));
    ui.label(RichText::new(format_size(n.size)).small().color(pal.text_weak));
    ui.separator();
    let mut item = |ui: &mut egui::Ui, glyph: &str, text: &str, a: Action| {
        if super::icon_text_button_menu(ui, glyph, text).clicked() {
            acts.push(a);
            ui.close();
        }
    };
    if n.is_dir() && node != Tree::ROOT {
        item(ui, icon::FOLDER_OPEN, "Entrar na pasta", Action::Navigate(node, None));
    }
    item(ui, icon::OPEN, "Abrir", Action::Open(node));
    item(ui, icon::FOLDER, "Mostrar no Explorer", Action::ShowInExplorer(node));
    item(ui, icon::COPY, "Copiar caminho", Action::CopyPath(node));
    item(ui, icon::INFO, "Propriedades", Action::Properties(node));
    if node != Tree::ROOT {
        ui.separator();
        if in_basket {
            item(ui, icon::REMOVE, "Remover da cesta", Action::BasketRemove(node));
        } else {
            item(ui, icon::ADD, "Adicionar à cesta de limpeza", Action::BasketAdd(vec![node]));
        }
        item(ui, icon::DELETE, "Mover para a Lixeira…", Action::RequestDelete(vec![node], false));
        item(ui, icon::WARNING, "Excluir permanentemente…", Action::RequestDelete(vec![node], true));
    }
}

fn tooltip(ui: &mut egui::Ui, tree: &Tree, lr: &LRect, root: NodeId, now: u64) {
    let pal = theme::palette(ui.ctx());
    ui.set_max_width(420.0);
    let n = tree.node(lr.node);
    let root_size = tree.node(root).size;
    match lr.kind {
        Kind::Rest { count } => {
            ui.label(
                RichText::new(format!("{} itens menores", format_count(count as u64))).font(theme::semibold(14.0)),
            );
            ui.label(RichText::new(format!("em {}", tree.path(lr.node))).small().color(pal.text_weak));
            ui.label(format!("{} · {} do total", format_size(lr.size), percent(lr.size, root_size)));
            ui.label(RichText::new("Dê um duplo clique para abrir a pasta").small().color(pal.text_weak));
        }
        _ => {
            ui.horizontal(|ui| {
                let glyph = if n.is_dir() { icon::FOLDER } else { icon::FILE };
                ui.label(RichText::new(glyph).font(theme::icon_font(14.0)).color(pal.accent));
                ui.label(RichText::new(tree.name(lr.node)).font(theme::semibold(14.0)).color(pal.text));
            });
            ui.label(RichText::new(tree.path(lr.node)).small().color(pal.text_weak));
            ui.add_space(4.0);
            egui::Grid::new("tt").num_columns(2).spacing([14.0, 3.0]).show(ui, |ui| {
                ui.label(RichText::new("Tamanho").color(pal.text_weak));
                ui.label(RichText::new(format_size(n.size)).font(theme::semibold(14.0)));
                ui.end_row();
                if n.alloc != n.size && n.alloc > 0 {
                    ui.label(RichText::new("Em disco").color(pal.text_weak));
                    ui.label(format_size(n.alloc));
                    ui.end_row();
                }
                let parent = n.parent;
                if parent != NONE {
                    ui.label(RichText::new("Na pasta").color(pal.text_weak));
                    ui.label(percent(n.size, tree.node(parent).size));
                    ui.end_row();
                }
                if lr.node != root {
                    ui.label(RichText::new("Na vista").color(pal.text_weak));
                    ui.label(percent(n.size, root_size));
                    ui.end_row();
                }
                if n.is_dir() {
                    ui.label(RichText::new("Arquivos").color(pal.text_weak));
                    ui.label(format_count(n.files as u64));
                    ui.end_row();
                } else {
                    ui.label(RichText::new("Tipo").color(pal.text_weak));
                    let ext =
                        extension(tree.name(lr.node)).map(|e| format!(" (.{})", e.to_lowercase())).unwrap_or_default();
                    ui.label(format!("{}{ext}", n.category.label()));
                    ui.end_row();
                }
                if n.mtime > 0 {
                    ui.label(RichText::new("Modificado").color(pal.text_weak));
                    ui.label(format!("{} · {}", format_date(n.mtime), format_age(n.mtime, now)));
                    ui.end_row();
                }
            });
            if n.has_flag(flags::UNREADABLE) {
                ui.label(
                    RichText::new(format!("{} Parte do conteúdo não pôde ser lida (acesso negado)", icon::WARNING))
                        .small()
                        .color(ui.visuals().warn_fg_color),
                );
            }
            if n.has_flag(flags::REPARSE) {
                ui.label(RichText::new("Junção / link simbólico: não seguido").small().color(pal.text_weak));
            }
        }
    }
}

fn draw_label(painter: &egui::Painter, tree: &Tree, lr: &LRect, r: Rect, color: Color32, pal: &Palette) {
    match lr.kind {
        Kind::Dir { expanded: true, header } => {
            if !header || r.width() < 48.0 {
                return;
            }
            let font = theme::semibold(12.0);
            let size = format_size(lr.size);
            let size_w = size.len() as f32 * 6.4 + 8.0;
            let avail = r.width() - 12.0 - if r.width() > 150.0 { size_w } else { 0.0 };
            let name = if lr.depth == 0 { tree.root_path().to_string() } else { tree.name(lr.node).to_string() };
            let max_chars = (avail / 6.6).max(0.0) as usize;
            let y = r.min.y + HEADER * 0.5 + 0.5;
            let clip = painter.with_clip_rect(r.intersect(painter.clip_rect()));
            clip.text(pos2(r.min.x + 6.0, y), Align2::LEFT_CENTER, elide(&name, max_chars), font, color);
            if r.width() > 150.0 {
                clip.text(
                    pos2(r.max.x - 6.0, y),
                    Align2::RIGHT_CENTER,
                    size,
                    FontId::proportional(11.0),
                    color.gamma_multiply(0.7),
                );
            }
        }
        _ => {
            let clip = painter.with_clip_rect(r.shrink(2.0).intersect(painter.clip_rect()));
            let max_chars = ((r.width() - 10.0) / 6.4).max(0.0) as usize;
            if max_chars < 3 {
                return;
            }
            let (name, font) = match lr.kind {
                Kind::Rest { count } => (format!("{} itens", format_count(count as u64)), FontId::proportional(11.5)),
                _ => (tree.name(lr.node).to_string(), FontId::proportional(12.0)),
            };
            let big = r.height() >= 36.0;
            clip.text(pos2(r.min.x + 5.0, r.min.y + 4.0), Align2::LEFT_TOP, elide(&name, max_chars), font, color);
            if big {
                clip.text(
                    pos2(r.min.x + 5.0, r.min.y + 19.0),
                    Align2::LEFT_TOP,
                    format_size(lr.size),
                    FontId::proportional(11.0),
                    color.gamma_multiply(0.75),
                );
            }
            let _ = pal;
        }
    }
}

fn rebuild_layout(app: &mut App, tree: &Tree, scan: &ScanState, canvas: Rect) {
    let key = (app.root, canvas.width() as i32, canvas.height() as i32, tree.generation);
    if key == app.tm.key && !app.tm.rects.is_empty() {
        return;
    }
    // While scanning, rebuild at most ~7 times per second.
    let structural = key.0 != app.tm.key.0 || key.1 != app.tm.key.1 || key.2 != app.tm.key.2;
    if !structural && !scan.is_done() && app.tm.built_at.is_some_and(|t| t.elapsed() < Duration::from_millis(140)) {
        return;
    }
    let params = Params { header: HEADER, pad: 3.0, min_area: 30.0, root_header: false, ..Default::default() };
    let rect = layout::Rect::new(0.0, 0.0, canvas.width(), canvas.height());
    app.tm.rects = layout::layout(tree, app.root, rect, &params);
    app.tm.key = key;
    app.tm.built_at = Some(Instant::now());

    // Resolve zoom-out animations now that the new layout exists.
    if let Some(a) = &mut app.tm.anim
        && a.resolved.is_none()
    {
        a.resolved = match a.from {
            AnimFrom::Rect(r) => Some(r),
            AnimFrom::Child(old) => {
                // Find the rect of `old` (or its closest laid-out ancestor) in the new layout.
                let chain = tree.ancestry(old);
                chain.iter().rev().find_map(|n| app.tm.rects.iter().find(|l| l.node == *n && *n != app.root)).map(|l| {
                    let r = l.rect;
                    let (w, h) = (canvas.width(), canvas.height());
                    let sx = w / r.w.max(1.0);
                    let sy = h / r.h.max(1.0);
                    Rect::from_min_size(pos2(-r.x * sx, -r.y * sy), vec2(w * sx, h * sy))
                })
            }
        };
    }
}

fn matches_filter(app: &App, tree: &Tree, lr: &LRect, query: &str) -> bool {
    if matches!(lr.kind, Kind::Rest { .. }) {
        return false;
    }
    let n = tree.node(lr.node);
    let name = tree.name(lr.node);
    if !query.is_empty() && !contains_ci(name, query) {
        return false;
    }
    match &app.highlight {
        Highlight::None => true,
        Highlight::Category(c) => !n.is_dir() && n.category == *c,
        Highlight::Ext(e) => !n.is_dir() && extension(name).is_some_and(|x| x.eq_ignore_ascii_case(e)),
    }
}

#[allow(clippy::too_many_arguments)]
fn tile_color(
    pal: &Palette,
    mode: ColorMode,
    tree: &Tree,
    root: NodeId,
    id: NodeId,
    mtime: u64,
    now: u64,
    dir: bool,
) -> Color32 {
    match mode {
        ColorMode::Type => pal.category(if dir { Category::Folder } else { tree.node(id).category }),
        ColorMode::Age => age_color(pal, age_bucket(mtime, now)),
        ColorMode::Folder => folder_color(pal, tree, root, id),
    }
}

fn age_bucket(mtime: u64, now: u64) -> usize {
    if mtime == 0 || now <= mtime {
        return 0;
    }
    let days = (now - mtime) / sizesight_core::analysis::DAY;
    match days {
        0..=30 => 0,
        31..=180 => 1,
        181..=365 => 2,
        366..=1095 => 3,
        _ => 4,
    }
}

pub fn age_color(pal: &Palette, bucket: usize) -> Color32 {
    const LIGHT: [u32; 5] = [0x4FC1B3, 0x6BA6F2, 0x9B8BEA, 0xF2B35A, 0xEC7A7A];
    const DARK: [u32; 5] = [0x369E92, 0x4F86CF, 0x7A68CF, 0xCB9442, 0xC75A5A];
    let v = if pal.dark { DARK[bucket.min(4)] } else { LIGHT[bucket.min(4)] };
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Distinct hue per top-level child of the current root.
fn folder_color(pal: &Palette, tree: &Tree, root: NodeId, id: NodeId) -> Color32 {
    let mut n = id;
    let mut top = id;
    while n != NONE && n != root {
        top = n;
        n = tree.node(n).parent;
    }
    // Golden-angle hue spacing from the node id.
    let h = ((top as f32) * 0.618_034).fract();
    let (s, l) = if pal.dark { (0.45, 0.48) } else { (0.62, 0.68) };
    hsl(h, s, l)
}

fn hsl(h: f32, s: f32, l: f32) -> Color32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h * 6.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h * 6.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Color32::from_rgb(((r + m) * 255.0) as u8, ((g + m) * 255.0) as u8, ((b + m) * 255.0) as u8)
}

/// Soft diagonal gradient: a modern take on cushion shading.
fn cushion(mesh: &mut Mesh, r: Rect, c: Color32, dark: bool) {
    let (hi, lo) = if dark { (lighten(c, 0.10), darken(c, 0.22)) } else { (lighten(c, 0.22), darken(c, 0.10)) };
    let i = mesh.vertices.len() as u32;
    mesh.colored_vertex(r.left_top(), hi);
    mesh.colored_vertex(r.right_top(), c);
    mesh.colored_vertex(r.right_bottom(), lo);
    mesh.colored_vertex(r.left_bottom(), c);
    mesh.add_triangle(i, i + 1, i + 2);
    mesh.add_triangle(i, i + 2, i + 3);
}

fn ease(t: f32) -> f32 {
    // easeOutCubic
    1.0 - (1.0 - t).powi(3)
}

fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    Rect::from_min_max(a.min.lerp(b.min, t), a.max.lerp(b.max, t))
}
