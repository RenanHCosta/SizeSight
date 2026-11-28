//! Parallel directory walker.
//!
//! Each directory is enumerated by one task on a dedicated rayon pool; its
//! entries are inserted into the shared tree in a single short write-lock, and
//! sub-directories are spawned as new tasks. Reparse points (junctions,
//! symlinks) are never followed, which avoids loops and double counting.

use super::ScanState;
use crate::tree::{NodeId, Tree, flags};
use std::sync::atomic::Ordering;

pub fn scan(root: &str, st: &ScanState, threads: usize) {
    let threads = if threads == 0 {
        std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(4, 16) * 2
    } else {
        threads
    };
    let pool = match rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|i| format!("sizesight-walk-{i}"))
        .build()
    {
        Ok(p) => p,
        Err(e) => {
            *st.error.lock() = Some(e.to_string());
            return;
        }
    };
    let cluster = sys::cluster_size(root);
    pool.scope(|s| {
        visit(s, st, Tree::ROOT, root.to_string(), cluster);
    });
}

fn visit<'s>(s: &rayon::Scope<'s>, st: &'s ScanState, node: NodeId, path: String, cluster: u64) {
    if st.is_cancelled() {
        return;
    }
    let mut entries = Vec::with_capacity(64);
    let ok = sys::read_dir(&path, cluster, &mut entries);
    let p = &st.progress;
    if !ok {
        p.errors.fetch_add(1, Ordering::Relaxed);
    }
    let (mut nfiles, mut nbytes) = (0u64, 0u64);
    for e in &entries {
        if e.flags & flags::DIR == 0 {
            nfiles += 1;
            nbytes += e.size;
        }
    }
    let mut subdirs = Vec::new();
    {
        let mut tree = st.tree.write();
        if !ok {
            tree.mark(node, flags::UNREADABLE);
        }
        tree.add_children(node, &entries, &mut subdirs);
    }
    p.files.fetch_add(nfiles, Ordering::Relaxed);
    p.bytes.fetch_add(nbytes, Ordering::Relaxed);
    p.dirs.fetch_add(1, Ordering::Relaxed);
    if let Some(mut cur) = p.current.try_lock() {
        cur.clear();
        cur.push_str(&path);
    }
    // Entries and subdirs are in the same relative order (subdirs pushed while iterating).
    let mut it = subdirs.into_iter();
    for e in entries {
        if e.flags & flags::DIR == 0 {
            continue;
        }
        let Some(id) = it.next() else { break };
        if e.flags & flags::REPARSE != 0 {
            continue;
        }
        let mut child = String::with_capacity(path.len() + 1 + e.name.len());
        child.push_str(&path);
        if !child.ends_with('\\') && !child.ends_with('/') {
            child.push(std::path::MAIN_SEPARATOR);
        }
        child.push_str(&e.name);
        s.spawn(move |s| visit(s, st, id, child, cluster));
    }
}

#[cfg(windows)]
mod sys {
    use crate::tree::{Entry, flags};
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES};
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM,
        FIND_FIRST_EX_LARGE_FETCH, FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW,
        GetDiskFreeSpaceW, WIN32_FIND_DATAW,
    };
    use windows::core::PCWSTR;

    /// Converts a normal path into a `\\?\` long path (wide, NUL-terminated) with `suffix` appended.
    pub fn long_path(path: &str, suffix: &str) -> Vec<u16> {
        let mut s = String::with_capacity(path.len() + 8 + suffix.len());
        if path.starts_with("\\\\?\\") {
            s.push_str(path);
        } else if let Some(unc) = path.strip_prefix("\\\\") {
            s.push_str("\\\\?\\UNC\\");
            s.push_str(unc);
        } else {
            s.push_str("\\\\?\\");
            s.push_str(path);
        }
        if !suffix.is_empty() {
            if !s.ends_with('\\') {
                s.push('\\');
            }
            s.push_str(suffix);
        }
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn cluster_size(root: &str) -> u64 {
        let drive: String = if root.len() >= 2 && root.as_bytes()[1] == b':' {
            format!("{}\\", &root[..2])
        } else {
            return 4096;
        };
        let w: Vec<u16> = drive.encode_utf16().chain(std::iter::once(0)).collect();
        let (mut spc, mut bps, mut free, mut total) = (0u32, 0u32, 0u32, 0u32);
        let ok = unsafe {
            GetDiskFreeSpaceW(PCWSTR(w.as_ptr()), Some(&mut spc), Some(&mut bps), Some(&mut free), Some(&mut total))
        };
        if ok.is_ok() && spc > 0 && bps > 0 { (spc as u64) * (bps as u64) } else { 4096 }
    }

    pub fn read_dir(path: &str, cluster: u64, out: &mut Vec<Entry>) -> bool {
        let pattern = long_path(path, "*");
        let mut data = WIN32_FIND_DATAW::default();
        let handle = unsafe {
            FindFirstFileExW(
                PCWSTR(pattern.as_ptr()),
                FindExInfoBasic,
                &mut data as *mut _ as *mut _,
                FindExSearchNameMatch,
                None,
                FIND_FIRST_EX_LARGE_FETCH,
            )
        };
        let handle = match handle {
            Ok(h) => h,
            Err(e) => return e.code() == ERROR_FILE_NOT_FOUND.to_hresult(),
        };
        let ok;
        loop {
            push_entry(&data, cluster, out);
            if let Err(e) = unsafe { FindNextFileW(handle, &mut data) } {
                ok = e.code() == ERROR_NO_MORE_FILES.to_hresult();
                break;
            }
        }
        unsafe {
            let _ = FindClose(handle);
        }
        ok
    }

    fn push_entry(d: &WIN32_FIND_DATAW, cluster: u64, out: &mut Vec<Entry>) {
        let len = d.cFileName.iter().position(|&c| c == 0).unwrap_or(d.cFileName.len());
        let name = &d.cFileName[..len];
        if name == [b'.' as u16] || name == [b'.' as u16, b'.' as u16] {
            return;
        }
        let attrs = d.dwFileAttributes;
        let mut fl = 0u8;
        if attrs & FILE_ATTRIBUTE_DIRECTORY.0 != 0 {
            fl |= flags::DIR;
            if attrs & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                fl |= flags::REPARSE;
            }
        }
        if attrs & FILE_ATTRIBUTE_HIDDEN.0 != 0 {
            fl |= flags::HIDDEN;
        }
        if attrs & FILE_ATTRIBUTE_SYSTEM.0 != 0 {
            fl |= flags::SYSTEM;
        }
        let size = if fl & flags::DIR != 0 { 0 } else { ((d.nFileSizeHigh as u64) << 32) | d.nFileSizeLow as u64 };
        let mtime = ((d.ftLastWriteTime.dwHighDateTime as u64) << 32) | d.ftLastWriteTime.dwLowDateTime as u64;
        out.push(Entry {
            name: String::from_utf16_lossy(name),
            size,
            alloc: size.div_ceil(cluster) * cluster,
            mtime,
            flags: fl,
        });
    }
}

#[cfg(not(windows))]
mod sys {
    use crate::tree::{Entry, flags};
    use std::os::unix::fs::MetadataExt;

    pub fn cluster_size(_root: &str) -> u64 {
        4096
    }

    pub fn read_dir(path: &str, _cluster: u64, out: &mut Vec<Entry>) -> bool {
        let Ok(rd) = std::fs::read_dir(path) else { return false };
        for e in rd.flatten() {
            let Ok(md) = e.path().symlink_metadata() else { continue };
            let mut fl = 0;
            if md.is_dir() {
                fl |= flags::DIR;
            }
            if md.file_type().is_symlink() {
                continue;
            }
            let size = if md.is_dir() { 0 } else { md.len() };
            // FILETIME epoch (1601) offset in 100ns units.
            let mtime = (md.mtime().max(0) as u64 + 11_644_473_600) * 10_000_000;
            out.push(Entry {
                name: e.file_name().to_string_lossy().into_owned(),
                size,
                alloc: md.blocks() * 512,
                mtime,
                flags: fl,
            });
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::scan::{ScanOptions, start};
    use std::fs;

    #[test]
    fn scans_temp_tree() {
        let base = std::env::temp_dir().join(format!("sizesight-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("a/b/c")).unwrap();
        fs::create_dir_all(base.join("empty")).unwrap();
        fs::write(base.join("root.bin"), vec![0u8; 1000]).unwrap();
        fs::write(base.join("a/one.txt"), vec![0u8; 200]).unwrap();
        fs::write(base.join("a/b/c/deep.mp4"), vec![0u8; 3000]).unwrap();

        let st = start(base.to_str().unwrap(), ScanOptions { prefer_mft: false, threads: 4 });
        while !st.is_done() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let t = st.tree.read();
        assert_eq!(t.root().size, 4200);
        assert_eq!(t.root().files, 3);
        assert_eq!(t.children(0).count(), 3);
        let a = t.children(0).find(|c| t.name(*c) == "a").unwrap();
        assert_eq!(t.node(a).size, 3200);
        let mut deep = None;
        t.walk(0, |id, _| {
            if t.name(id) == "deep.mp4" {
                deep = Some(id)
            }
        });
        let p = t.path(deep.unwrap());
        assert!(p.ends_with("deep.mp4"), "{p}");
        assert!(std::path::Path::new(&p).exists(), "{p}");
        drop(t);
        let _ = fs::remove_dir_all(&base);
    }
}
