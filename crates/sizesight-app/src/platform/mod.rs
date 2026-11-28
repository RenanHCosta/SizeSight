//! OS integration. Windows is the primary target; other platforms get
//! reasonable fallbacks so the crate still builds.

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::*;

#[derive(Clone, Debug)]
pub struct Drive {
    /// Root path, e.g. `C:\`.
    pub root: String,
    pub label: String,
    pub fs: String,
    pub total: u64,
    pub free: u64,
    pub removable: bool,
    pub network: bool,
}

/// Moves a file or folder to the Recycle Bin, or deletes it permanently.
pub fn delete_path(path: &str, permanent: bool) -> Result<(), String> {
    if permanent {
        let p = std::path::Path::new(path);
        let md = std::fs::symlink_metadata(p).map_err(|e| e.to_string())?;
        let r = if md.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
        r.map_err(|e| e.to_string())
    } else {
        recycle(path)
    }
}
