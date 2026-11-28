//! Scanning engines and shared scan state.
//!
//! A scan runs on background threads and writes into a [`Tree`] behind a
//! `RwLock`, so the UI can render the treemap while it grows.

pub mod mft;
pub mod walk;

use crate::tree::Tree;
use parking_lot::{Mutex, RwLock};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    /// Reads the NTFS Master File Table directly (admin, NTFS volume roots only).
    Mft,
    /// Parallel directory enumeration (works everywhere).
    Walk,
}

impl Engine {
    pub fn label(self) -> &'static str {
        match self {
            Engine::Mft => "Leitura direta da MFT",
            Engine::Walk => "Varredura paralela",
        }
    }
}

#[derive(Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub dirs: AtomicU64,
    pub bytes: AtomicU64,
    pub errors: AtomicU64,
    /// MFT engine: records processed / total records.
    pub records_done: AtomicU64,
    pub records_total: AtomicU64,
    pub current: Mutex<String>,
}

pub struct ScanState {
    pub tree: RwLock<Tree>,
    pub progress: Progress,
    cancel: AtomicBool,
    done: AtomicBool,
    pub engine: Mutex<Engine>,
    pub error: Mutex<Option<String>>,
    pub started: Instant,
    pub elapsed: Mutex<Option<Duration>>,
}

impl ScanState {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    pub fn is_done(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }
    pub fn elapsed(&self) -> Duration {
        self.elapsed.lock().unwrap_or_else(|| self.started.elapsed())
    }
}

#[derive(Clone, Debug)]
pub struct ScanOptions {
    /// Try the MFT engine when scanning an NTFS volume root with admin rights.
    pub prefer_mft: bool,
    /// Worker threads for the walk engine (0 = automatic).
    pub threads: usize,
}

impl Default for ScanOptions {
    fn default() -> Self {
        ScanOptions { prefer_mft: true, threads: 0 }
    }
}

/// Starts scanning `path` on background threads.
pub fn start(path: &str, opts: ScanOptions) -> Arc<ScanState> {
    let tree = Tree::new(path);
    let root = tree.root_path().to_string();
    let state = Arc::new(ScanState {
        tree: RwLock::new(tree),
        progress: Progress::default(),
        cancel: AtomicBool::new(false),
        done: AtomicBool::new(false),
        engine: Mutex::new(Engine::Walk),
        error: Mutex::new(None),
        started: Instant::now(),
        elapsed: Mutex::new(None),
    });
    let st = state.clone();
    std::thread::Builder::new()
        .name("sizesight-scan".into())
        .spawn(move || {
            let mut used_mft = false;
            if opts.prefer_mft && mft::can_use(&root) {
                *st.engine.lock() = Engine::Mft;
                match mft::scan(&root, &st) {
                    Ok(()) => used_mft = true,
                    Err(e) => {
                        *st.error.lock() = Some(format!("MFT indisponível ({e}); usando varredura paralela"));
                        *st.tree.write() = Tree::new(&root);
                        *st.engine.lock() = Engine::Walk;
                    }
                }
            }
            if !used_mft && !st.is_cancelled() {
                walk::scan(&root, &st, opts.threads);
            }
            *st.elapsed.lock() = Some(st.started.elapsed());
            st.progress.current.lock().clear();
            st.done.store(true, Ordering::Release);
        })
        .expect("spawn scan thread");
    state
}

#[cfg(test)]
pub(crate) fn start_idle_for_tests() -> ScanState {
    ScanState {
        tree: RwLock::new(Tree::new("C:\\")),
        progress: Progress::default(),
        cancel: AtomicBool::new(false),
        done: AtomicBool::new(false),
        engine: Mutex::new(Engine::Mft),
        error: Mutex::new(None),
        started: Instant::now(),
        elapsed: Mutex::new(None),
    }
}
