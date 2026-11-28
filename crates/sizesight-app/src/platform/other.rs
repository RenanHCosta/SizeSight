use super::Drive;

pub fn drives() -> Vec<Drive> {
    vec![Drive {
        root: "/".into(),
        label: String::new(),
        fs: String::new(),
        total: 0,
        free: 0,
        removable: false,
        network: false,
    }]
}
pub fn disk_space(_path: &str) -> Option<(u64, u64)> {
    None
}
pub fn is_elevated() -> bool {
    false
}
pub fn relaunch_as_admin(_args: &str) -> bool {
    false
}
pub fn open(path: &str) {
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}
pub fn reveal(path: &str) {
    if let Some(parent) = std::path::Path::new(path).parent() {
        open(&parent.to_string_lossy());
    }
}
pub fn properties(_path: &str) {}
pub fn recycle(path: &str) -> Result<(), String> {
    super::delete_path(path, true)
}
pub fn pick_folder() -> Option<String> {
    None
}
