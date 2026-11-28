//! Application state, actions and background jobs.

use crate::platform::{self, Drive};
use crate::settings::{Settings, ThemeChoice};
use crate::theme;
use crate::ui;
use eframe::egui::{self, Rect};
use sizesight_core::analysis::{self, Candidate, Stats};
use sizesight_core::categories::Category;
use sizesight_core::scan::{self, ScanOptions, ScanState};
use sizesight_core::tree::{NodeId, Tree, flags};
use sizesight_core::{format_size, layout::LRect};
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum Highlight {
    None,
    Category(Category),
    Ext(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarTab {
    Largest,
    Types,
    Cleanup,
    Basket,
}

/// Everything the UI can ask for; processed once per frame after drawing.
#[derive(Clone, Debug)]
pub enum Action {
    Scan(String),
    Rescan,
    Cancel,
    Home,
    PickFolder,
    RelaunchAdmin,
    /// Navigate into `node`; the optional rect (canvas-local) animates the zoom.
    Navigate(NodeId, Option<Rect>),
    Back,
    Forward,
    Up,
    Select(Option<NodeId>),
    /// Navigate to the parent of `node` and select it.
    Reveal(NodeId),
    Open(NodeId),
    ShowInExplorer(NodeId),
    Properties(NodeId),
    CopyPath(NodeId),
    BasketAdd(Vec<NodeId>),
    BasketRemove(NodeId),
    BasketClear,
    RequestDelete(Vec<NodeId>, bool),
    ConfirmDelete,
    CancelDelete,
    SetHighlight(Highlight),
    SetTheme(ThemeChoice),
}

type DeleteResults = Vec<(NodeId, Result<(), String>)>;

pub struct DeleteRequest {
    pub nodes: Vec<NodeId>,
    pub paths: Vec<String>,
    pub total: u64,
    pub permanent: bool,
    pub running: bool,
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

/// Navigation + zoom animation state of the treemap.
#[derive(Default)]
pub struct TreemapState {
    pub rects: Vec<LRect>,
    pub key: (NodeId, i32, i32, u64),
    pub built_at: Option<Instant>,
    pub hovered: Option<usize>,
    pub anim: Option<Anim>,
    pub context_node: Option<NodeId>,
    pub last_wheel: Option<Instant>,
}

#[derive(Clone, Copy, Debug)]
pub enum AnimFrom {
    /// Zoom in: the new root used to occupy this canvas-local rect.
    Rect(Rect),
    /// Zoom out: the previous root; its rect in the new layout is found on rebuild.
    Child(NodeId),
}

#[derive(Clone, Copy, Debug)]
pub struct Anim {
    pub from: AnimFrom,
    pub resolved: Option<Rect>,
    pub start: f64,
}

pub const ANIM_SECS: f64 = 0.24;

pub struct App {
    pub settings: Settings,
    pub drives: Vec<Drive>,
    pub elevated: bool,
    pub scan: Option<Arc<ScanState>>,
    pub scan_path: String,
    pub root: NodeId,
    pub back: Vec<NodeId>,
    pub fwd: Vec<NodeId>,
    pub selected: Option<NodeId>,
    pub tm: TreemapState,
    pub sidebar_tab: SidebarTab,
    pub largest_dirs: bool,
    pub search: String,
    pub highlight: Highlight,
    pub basket: Vec<NodeId>,
    pub basket_set: HashSet<NodeId>,
    pub stats: Option<Stats>,
    pub stats_key: (NodeId, u64),
    pub candidates: Option<Vec<Candidate>>,
    pub candidates_gen: u64,
    stats_job: Option<Receiver<(NodeId, u64, Stats)>>,
    cand_job: Option<Receiver<(u64, Vec<Candidate>)>>,
    pub delete: Option<DeleteRequest>,
    delete_job: Option<Receiver<DeleteResults>>,
    pending_removals: Vec<NodeId>,
    picker: Option<Receiver<Option<String>>>,
    pub toasts: Vec<Toast>,
    pub disk: Option<(u64, u64)>,
    pub actions: Vec<Action>,
    drives_refreshed: Instant,
    pub now: u64,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_scan: Option<String>) -> Self {
        theme::install(&cc.egui_ctx);
        let settings = Settings::load();
        apply_theme(&cc.egui_ctx, settings.theme);
        let mut app = App {
            settings,
            drives: platform::drives(),
            elevated: platform::is_elevated(),
            scan: None,
            scan_path: String::new(),
            root: Tree::ROOT,
            back: Vec::new(),
            fwd: Vec::new(),
            selected: None,
            tm: TreemapState::default(),
            sidebar_tab: SidebarTab::Largest,
            largest_dirs: false,
            search: String::new(),
            highlight: Highlight::None,
            basket: Vec::new(),
            basket_set: HashSet::new(),
            stats: None,
            stats_key: (u32::MAX, u64::MAX),
            candidates: None,
            candidates_gen: u64::MAX,
            stats_job: None,
            cand_job: None,
            delete: None,
            delete_job: None,
            pending_removals: Vec::new(),
            picker: None,
            toasts: Vec::new(),
            disk: None,
            actions: Vec::new(),
            drives_refreshed: Instant::now(),
            now: analysis::now_filetime(),
        };
        if let Some(p) = initial_scan {
            app.start_scan(p);
        }
        app
    }

    pub fn is_scanning(&self) -> bool {
        self.scan.as_ref().is_some_and(|s| !s.is_done())
    }

    pub fn in_basket(&self, id: NodeId) -> bool {
        self.basket_set.contains(&id)
    }

    fn start_scan(&mut self, path: String) {
        if let Some(s) = &self.scan {
            s.cancel();
        }
        let opts = ScanOptions { prefer_mft: self.settings.fast_scan, threads: 0 };
        self.scan = Some(scan::start(&path, opts));
        self.disk = platform::disk_space(&path);
        self.scan_path = path;
        self.root = Tree::ROOT;
        self.back.clear();
        self.fwd.clear();
        self.selected = None;
        self.tm = TreemapState::default();
        self.basket.clear();
        self.basket_set.clear();
        self.stats = None;
        self.stats_key = (u32::MAX, u64::MAX);
        self.candidates = None;
        self.candidates_gen = u64::MAX;
        self.stats_job = None;
        self.cand_job = None;
        self.highlight = Highlight::None;
        self.now = analysis::now_filetime();
    }

    fn navigate(&mut self, to: NodeId, from: Option<AnimFrom>, ctx: &egui::Context) {
        if to == self.root {
            return;
        }
        self.back.push(self.root);
        self.fwd.clear();
        self.set_root(to, from, ctx);
    }

    fn set_root(&mut self, to: NodeId, from: Option<AnimFrom>, ctx: &egui::Context) {
        self.root = to;
        if self.selected == Some(to) {
            self.selected = None;
        }
        self.tm.anim = from.map(|f| Anim { from: f, resolved: None, start: ctx.input(|i| i.time) });
        self.tm.hovered = None;
    }

    pub fn toast(&mut self, text: impl Into<String>, error: bool) {
        self.toasts.push(Toast { text: text.into(), error, at: Instant::now() });
    }

    // ---------------------------------------------------------------------

    fn process_actions(&mut self, ctx: &egui::Context) {
        let actions = std::mem::take(&mut self.actions);
        let scan = self.scan.clone();
        for a in actions {
            match a {
                Action::Scan(p) => self.start_scan(p),
                Action::Rescan => {
                    if !self.scan_path.is_empty() {
                        self.start_scan(self.scan_path.clone());
                    }
                }
                Action::Cancel => {
                    if let Some(s) = &self.scan {
                        s.cancel();
                    }
                }
                Action::Home => {
                    if let Some(s) = self.scan.take() {
                        s.cancel();
                    }
                    self.scan_path.clear();
                    self.drives = platform::drives();
                }
                Action::PickFolder => {
                    if self.picker.is_none() {
                        let (tx, rx) = channel();
                        let ctx2 = ctx.clone();
                        std::thread::spawn(move || {
                            let _ = tx.send(platform::pick_folder());
                            ctx2.request_repaint();
                        });
                        self.picker = Some(rx);
                    }
                }
                Action::RelaunchAdmin => {
                    let arg = if self.scan_path.is_empty() {
                        String::new()
                    } else {
                        format!("--scan \"{}\"", self.scan_path.trim_end_matches('\\').to_string() + "\\")
                    };
                    if platform::relaunch_as_admin(&arg) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    } else {
                        self.toast("Não foi possível reiniciar como administrador.", true);
                    }
                }
                Action::Navigate(id, rect) => {
                    let Some(scan) = &scan else { continue };
                    let (is_dir, zoom_out_from) = {
                        let t = scan.tree.read();
                        // Going to an ancestor (breadcrumb): zoom out from the child on the path.
                        let mut child = None;
                        if id != self.root && t.is_ancestor_or_self(id, self.root) {
                            let mut c = self.root;
                            while t.node(c).parent != id {
                                c = t.node(c).parent;
                            }
                            child = Some(c);
                        }
                        (t.node(id).is_dir(), child)
                    };
                    if is_dir {
                        let anim = rect.map(AnimFrom::Rect).or(zoom_out_from.map(AnimFrom::Child));
                        self.navigate(id, anim, ctx);
                    }
                }
                Action::Back => {
                    if let Some(p) = self.back.pop() {
                        self.fwd.push(self.root);
                        let old = self.root;
                        let anim = scan
                            .as_ref()
                            .and_then(|s| s.tree.read().is_ancestor_or_self(p, old).then_some(AnimFrom::Child(old)));
                        self.set_root(p, anim, ctx);
                    }
                }
                Action::Forward => {
                    if let Some(n) = self.fwd.pop() {
                        self.back.push(self.root);
                        self.set_root(n, None, ctx);
                    }
                }
                Action::Up => {
                    let Some(scan) = &scan else { continue };
                    let parent = scan.tree.read().node(self.root).parent;
                    if parent != sizesight_core::tree::NONE {
                        let old = self.root;
                        self.navigate(parent, Some(AnimFrom::Child(old)), ctx);
                    }
                }
                Action::Select(s) => self.selected = s,
                Action::Reveal(id) => {
                    let Some(scan) = &scan else { continue };
                    let parent = scan.tree.read().node(id).parent;
                    if parent != sizesight_core::tree::NONE && parent != self.root {
                        self.navigate(parent, None, ctx);
                    }
                    self.selected = Some(id);
                }
                Action::Open(id) => {
                    if let Some(s) = &scan {
                        platform::open(&s.tree.read().path(id));
                    }
                }
                Action::ShowInExplorer(id) => {
                    if let Some(s) = &scan {
                        platform::reveal(&s.tree.read().path(id));
                    }
                }
                Action::Properties(id) => {
                    if let Some(s) = &scan {
                        platform::properties(&s.tree.read().path(id));
                    }
                }
                Action::CopyPath(id) => {
                    if let Some(s) = &scan {
                        ctx.copy_text(s.tree.read().path(id));
                        self.toast("Caminho copiado", false);
                    }
                }
                Action::BasketAdd(ids) => {
                    let Some(scan) = &scan else { continue };
                    let t = scan.tree.read();
                    for id in ids {
                        if id == Tree::ROOT || self.basket_set.contains(&id) {
                            continue;
                        }
                        // Adding a folder supersedes items inside it; skip items inside a basket folder.
                        if self.basket.iter().any(|b| t.is_ancestor_or_self(*b, id)) {
                            continue;
                        }
                        self.basket.retain(|b| !t.is_ancestor_or_self(id, *b));
                        self.basket.push(id);
                    }
                    self.basket_set = self.basket.iter().copied().collect();
                }
                Action::BasketRemove(id) => {
                    self.basket.retain(|b| *b != id);
                    self.basket_set.remove(&id);
                }
                Action::BasketClear => {
                    self.basket.clear();
                    self.basket_set.clear();
                }
                Action::RequestDelete(ids, permanent) => {
                    let Some(scan) = &scan else { continue };
                    if self.delete.as_ref().is_some_and(|d| d.running) {
                        continue;
                    }
                    let t = scan.tree.read();
                    let ids: Vec<NodeId> = ids
                        .into_iter()
                        .filter(|id| *id != Tree::ROOT && !t.node(*id).has_flag(flags::REMOVED))
                        .collect();
                    if ids.is_empty() {
                        continue;
                    }
                    let paths = ids.iter().map(|id| t.path(*id)).collect();
                    let total = ids.iter().map(|id| t.node(*id).size).sum();
                    self.delete = Some(DeleteRequest { nodes: ids, paths, total, permanent, running: false });
                }
                Action::CancelDelete => {
                    if self.delete.as_ref().is_some_and(|d| !d.running) {
                        self.delete = None;
                    }
                }
                Action::ConfirmDelete => {
                    if let Some(d) = &mut self.delete
                        && !d.running
                    {
                        d.running = true;
                        let jobs: Vec<(NodeId, String)> =
                            d.nodes.iter().copied().zip(d.paths.iter().cloned()).collect();
                        let permanent = d.permanent;
                        let (tx, rx) = channel();
                        let ctx2 = ctx.clone();
                        std::thread::spawn(move || {
                            let res =
                                jobs.into_iter().map(|(id, p)| (id, platform::delete_path(&p, permanent))).collect();
                            let _ = tx.send(res);
                            ctx2.request_repaint();
                        });
                        self.delete_job = Some(rx);
                    }
                }
                Action::SetHighlight(h) => {
                    self.highlight = if self.highlight == h { Highlight::None } else { h };
                }
                Action::SetTheme(t) => {
                    self.settings.theme = t;
                    apply_theme(ctx, t);
                    self.settings.save();
                }
            }
        }
    }

    fn poll_jobs(&mut self, ctx: &egui::Context) {
        // Folder picker
        if let Some(rx) = &self.picker
            && let Ok(r) = rx.try_recv()
        {
            self.picker = None;
            if let Some(p) = r {
                self.start_scan(p);
            }
        }
        if self.picker.is_some() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }

        // Deletion results
        if let Some(rx) = &self.delete_job
            && let Ok(results) = rx.try_recv()
        {
            self.delete_job = None;
            let total = self.delete.as_ref().map(|d| d.total).unwrap_or(0);
            let permanent = self.delete.as_ref().is_some_and(|d| d.permanent);
            self.delete = None;
            let mut ok = 0usize;
            let mut errors = Vec::new();
            let mut freed_ids = Vec::new();
            for (id, r) in results {
                match r {
                    Ok(()) => {
                        ok += 1;
                        freed_ids.push(id);
                    }
                    Err(e) => errors.push(e),
                }
            }
            for id in &freed_ids {
                self.basket.retain(|b| b != id);
                self.basket_set.remove(id);
            }
            self.pending_removals.extend(freed_ids);
            if ok > 0 {
                let verb = if permanent { "excluídos" } else { "movidos para a Lixeira" };
                let freed =
                    if errors.is_empty() { format!(" · {} liberados", format_size(total)) } else { String::new() };
                self.toast(format!("{ok} {} {verb}{freed}", if ok == 1 { "item" } else { "itens" }), false);
            }
            if let Some(e) = errors.first() {
                self.toast(format!("{} falha(s): {e}", errors.len()), true);
            }
            if let Some(p) = self.scan.as_ref().map(|_| self.scan_path.clone()) {
                self.disk = platform::disk_space(&p);
            }
        }
        if self.delete_job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        // Apply removals when the tree is free.
        if !self.pending_removals.is_empty()
            && let Some(scan) = self.scan.clone()
            && let Some(mut t) = scan.tree.try_write()
        {
            for id in self.pending_removals.drain(..) {
                t.remove(id);
            }
            // If the current root disappeared, climb to the closest live ancestor.
            while self.root != Tree::ROOT && t.node(self.root).has_flag(flags::REMOVED) {
                self.root = t.node(self.root).parent;
            }
            let mut walk = |id: &mut NodeId| {
                let mut a = *id;
                while a != Tree::ROOT {
                    if t.node(a).has_flag(flags::REMOVED) {
                        return false;
                    }
                    a = t.node(a).parent;
                }
                true
            };
            self.back.retain_mut(&mut walk);
            self.fwd.retain_mut(&mut walk);
            if let Some(s) = self.selected
                && t.node(s).has_flag(flags::REMOVED)
            {
                self.selected = None;
            }
        }

        // Background analysis (only once the scan is complete).
        let Some(scan) = self.scan.clone() else { return };
        if !scan.is_done() {
            return;
        }
        if let Some(rx) = &self.stats_job
            && let Ok((root, generation, stats)) = rx.try_recv()
        {
            self.stats_job = None;
            self.stats_key = (root, generation);
            self.stats = Some(stats);
        }
        if let Some(rx) = &self.cand_job
            && let Ok((generation, c)) = rx.try_recv()
        {
            self.cand_job = None;
            self.candidates_gen = generation;
            self.candidates = Some(c);
        }
        let generation = scan.tree.read().generation;
        if self.stats_job.is_none() && self.stats_key != (self.root, generation) {
            let (tx, rx) = channel();
            let (s, root, ctx2) = (scan.clone(), self.root, ctx.clone());
            std::thread::spawn(move || {
                let t = s.tree.read();
                let st = analysis::analyze(&t, root, 200);
                let _ = tx.send((root, t.generation, st));
                ctx2.request_repaint();
            });
            self.stats_job = Some(rx);
        }
        if self.cand_job.is_none() && self.candidates_gen != generation {
            let (tx, rx) = channel();
            let (s, ctx2) = (scan.clone(), ctx.clone());
            std::thread::spawn(move || {
                let t = s.tree.read();
                let c = analysis::cleanup_candidates(&t, Tree::ROOT);
                let _ = tx.send((t.generation, c));
                ctx2.request_repaint();
            });
            self.cand_job = Some(rx);
        }
        if self.stats_job.is_some() || self.cand_job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        // Dropped folders start a scan.
        let dropped: Option<String> =
            ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_string_lossy().into_owned()));
        if let Some(p) = dropped {
            let p = if std::path::Path::new(&p).is_dir() {
                p
            } else {
                std::path::Path::new(&p).parent().map(|x| x.to_string_lossy().into_owned()).unwrap_or(p)
            };
            self.actions.push(Action::Scan(p));
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        use egui::{Key, Modifiers};
        let (back, fwd, up, del, sdel, f5, esc) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::ALT, Key::ArrowLeft) || i.consume_key(Modifiers::NONE, Key::Backspace),
                i.consume_key(Modifiers::ALT, Key::ArrowRight),
                i.consume_key(Modifiers::ALT, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::Delete),
                i.consume_key(Modifiers::SHIFT, Key::Delete),
                i.consume_key(Modifiers::NONE, Key::F5),
                i.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        if self.scan.is_none() {
            return;
        }
        if back {
            self.actions.push(if self.back.is_empty() { Action::Up } else { Action::Back });
        }
        if fwd {
            self.actions.push(Action::Forward);
        }
        if up {
            self.actions.push(Action::Up);
        }
        if let Some(sel) = self.selected
            && (del || sdel)
        {
            self.actions.push(Action::RequestDelete(vec![sel], sdel));
        }
        if f5 {
            self.actions.push(Action::Rescan);
        }
        if esc {
            if self.delete.is_some() {
                self.actions.push(Action::CancelDelete);
            } else if self.is_scanning() {
                self.actions.push(Action::Cancel);
            } else {
                self.actions.push(Action::Select(None));
            }
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, t: ThemeChoice) {
    ctx.set_theme(match t {
        ThemeChoice::System => egui::ThemePreference::System,
        ThemeChoice::Light => egui::ThemePreference::Light,
        ThemeChoice::Dark => egui::ThemePreference::Dark,
    });
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.drives_refreshed.elapsed() > Duration::from_secs(5) && self.scan.is_none() {
            self.drives = platform::drives();
            self.drives_refreshed = Instant::now();
        }
        self.handle_input(&ctx);
        self.poll_jobs(&ctx);

        match self.scan.clone() {
            None => ui::welcome::show(self, ui),
            Some(scan) => {
                {
                    let tree = scan.tree.read();
                    ui::main_view(self, ui, &scan, &tree);
                }
                if !scan.is_done() {
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
            }
        }
        ui::overlays(self, &ctx);
        self.process_actions(&ctx);
    }
}
