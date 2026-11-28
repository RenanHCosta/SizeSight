//! Aggregations over a subtree: largest files, usage by category / extension
//! and cleanup candidates.

use crate::categories::{Category, extension};
use crate::tree::{NodeId, Tree, flags};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

/// FILETIME units per day.
pub const DAY: u64 = 864_000_000_000;

pub fn now_filetime() -> u64 {
    let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    (unix + 11_644_473_600) * 10_000_000
}

#[derive(Clone, Debug, Default)]
pub struct ExtStat {
    pub ext: String,
    pub size: u64,
    pub count: u32,
    pub category: Option<Category>,
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub root: NodeId,
    pub top_files: Vec<NodeId>,
    pub top_dirs: Vec<NodeId>,
    /// Indexed by `Category as usize`.
    pub by_category: [(u64, u32); 11],
    pub by_ext: Vec<ExtStat>,
}

pub fn analyze(tree: &Tree, root: NodeId, top_n: usize) -> Stats {
    let mut files: BinaryHeap<Reverse<(u64, NodeId)>> = BinaryHeap::with_capacity(top_n + 1);
    let mut dirs: BinaryHeap<Reverse<(u64, NodeId)>> = BinaryHeap::with_capacity(top_n + 1);
    let mut cats = [(0u64, 0u32); 11];
    let mut exts: HashMap<String, (u64, u32, Category)> = HashMap::new();
    tree.walk(root, |id, n| {
        if n.is_dir() {
            // Leaf-ish directories (those holding files directly) are the useful "heavy folders".
            if id != root {
                push_top(&mut dirs, top_n, (n.size, id));
            }
            return;
        }
        push_top(&mut files, top_n, (n.size, id));
        let c = &mut cats[n.category as usize];
        c.0 += n.size;
        c.1 += 1;
        let ext = extension(tree.name(id)).map(|e| e.to_ascii_lowercase()).unwrap_or_default();
        let e = exts.entry(ext).or_insert((0, 0, n.category));
        e.0 += n.size;
        e.1 += 1;
    });
    let mut by_ext: Vec<ExtStat> =
        exts.into_iter().map(|(ext, (size, count, cat))| ExtStat { ext, size, count, category: Some(cat) }).collect();
    by_ext.sort_unstable_by_key(|e| std::cmp::Reverse(e.size));
    by_ext.truncate(40);
    Stats { root, top_files: into_sorted(files), top_dirs: into_sorted(dirs), by_category: cats, by_ext }
}

fn push_top(h: &mut BinaryHeap<Reverse<(u64, NodeId)>>, n: usize, v: (u64, NodeId)) {
    if h.len() < n {
        h.push(Reverse(v));
    } else if h.peek().is_some_and(|m| m.0.0 < v.0) {
        h.pop();
        h.push(Reverse(v));
    }
}

fn into_sorted(h: BinaryHeap<Reverse<(u64, NodeId)>>) -> Vec<NodeId> {
    let mut v: Vec<_> = h.into_iter().map(|r| r.0).collect();
    v.sort_unstable_by_key(|x| std::cmp::Reverse(x.0));
    v.into_iter().map(|x| x.1).collect()
}

// ---------------------------------------------------------------------------
// Cleanup candidates

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CleanKind {
    TempFiles,
    BrowserCache,
    WindowsUpdate,
    RecycleBin,
    DevArtifacts,
    CrashDumps,
    OldInstallers,
    LargeOldFiles,
    /// Large system files (hibernation, page file). Informational only.
    SystemFiles,
}

impl CleanKind {
    pub const ALL: [CleanKind; 9] = [
        CleanKind::TempFiles,
        CleanKind::BrowserCache,
        CleanKind::WindowsUpdate,
        CleanKind::RecycleBin,
        CleanKind::DevArtifacts,
        CleanKind::CrashDumps,
        CleanKind::OldInstallers,
        CleanKind::LargeOldFiles,
        CleanKind::SystemFiles,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CleanKind::TempFiles => "Arquivos temporários",
            CleanKind::BrowserCache => "Cache de navegadores",
            CleanKind::WindowsUpdate => "Downloads do Windows Update",
            CleanKind::RecycleBin => "Lixeira",
            CleanKind::DevArtifacts => "Artefatos de desenvolvimento",
            CleanKind::CrashDumps => "Despejos de falha (dumps)",
            CleanKind::OldInstallers => "Instaladores antigos em Downloads",
            CleanKind::LargeOldFiles => "Arquivos grandes sem uso há mais de 1 ano",
            CleanKind::SystemFiles => "Arquivos de sistema grandes",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            CleanKind::TempFiles => "Pastas temporárias. Arquivos em uso não serão removidos.",
            CleanKind::BrowserCache => "Recriado automaticamente. Feche o navegador antes de limpar.",
            CleanKind::WindowsUpdate => "Atualizações já baixadas. Prefira a Limpeza de Disco do Windows.",
            CleanKind::RecycleBin => "Itens já excluídos que ainda ocupam espaço.",
            CleanKind::DevArtifacts => "node_modules, target/, __pycache__… reconstruídos pelo build.",
            CleanKind::CrashDumps => "Usados só para diagnosticar falhas.",
            CleanKind::OldInstallers => "Instaladores e imagens baixados há mais de 30 dias.",
            CleanKind::LargeOldFiles => "Revise antes de excluir: podem ser importantes.",
            CleanKind::SystemFiles => {
                "Hibernação/paginação: não exclua. Use 'powercfg /h off' ou as configurações de memória virtual."
            }
        }
    }

    pub fn deletable(self) -> bool {
        self != CleanKind::SystemFiles
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Candidate {
    pub node: NodeId,
    pub kind: CleanKind,
    pub size: u64,
}

pub fn cleanup_candidates(tree: &Tree, root: NodeId) -> Vec<Candidate> {
    let now = now_filetime();
    let mut out = Vec::new();
    // Lowercase absolute path of `root`'s parent chain.
    let base = tree.path(root).to_lowercase();
    let mut stack: Vec<(NodeId, usize)> = vec![(root, base.len())];
    let mut path = base;
    while let Some((id, plen)) = stack.pop() {
        let n = tree.node(id);
        path.truncate(plen);
        if id != root {
            if !path.ends_with('\\') {
                path.push('\\');
            }
            for ch in tree.name(id).chars() {
                path.extend(ch.to_lowercase());
            }
        }
        if n.size == 0 {
            continue;
        }
        let name = &path[path.rfind('\\').map_or(0, |i| i + 1)..];
        if n.is_dir() {
            if let Some(kind) = classify_dir(tree, id, &path, name) {
                out.push(Candidate { node: id, kind, size: n.size });
                continue;
            }
            let here = path.len();
            for c in tree.children(id) {
                stack.push((c, here));
            }
        } else if let Some(kind) = classify_file(n, &path, name, now) {
            out.push(Candidate { node: id, kind, size: n.size });
        }
    }
    out.sort_unstable_by(|a, b| a.kind.cmp(&b.kind).then(b.size.cmp(&a.size)));
    out
}

fn classify_dir(tree: &Tree, id: NodeId, path: &str, name: &str) -> Option<CleanKind> {
    if path.ends_with("\\appdata\\local\\temp") || path.ends_with(":\\windows\\temp") {
        return Some(CleanKind::TempFiles);
    }
    if path.ends_with(":\\windows\\softwaredistribution\\download") {
        return Some(CleanKind::WindowsUpdate);
    }
    if name == "$recycle.bin" && path.len() <= 16 {
        return Some(CleanKind::RecycleBin);
    }
    if path.ends_with("\\appdata\\local\\crashdumps") || path.ends_with(":\\windows\\minidump") {
        return Some(CleanKind::CrashDumps);
    }
    if matches!(name, "cache" | "cache2" | "code cache" | "gpucache" | "cache_data")
        && path.contains("\\appdata\\")
        && [
            "\\google\\chrome\\",
            "\\microsoft\\edge\\",
            "\\mozilla\\firefox\\",
            "\\bravesoftware\\",
            "\\opera software\\",
            "\\vivaldi\\",
        ]
        .iter()
        .any(|b| path.contains(b))
    {
        return Some(CleanKind::BrowserCache);
    }
    match name {
        "node_modules" | "__pycache__" => return Some(CleanKind::DevArtifacts),
        "target" if tree.children(id).any(|c| tree.name(c) == "CACHEDIR.TAG") => {
            return Some(CleanKind::DevArtifacts);
        }
        "caches" if path.ends_with("\\.gradle\\caches") => return Some(CleanKind::DevArtifacts),
        _ => {}
    }
    None
}

fn classify_file(n: &crate::tree::Node, path: &str, name: &str, now: u64) -> Option<CleanKind> {
    let ext = extension(name).unwrap_or("");
    if path.len() <= 20 && matches!(name, "hiberfil.sys" | "pagefile.sys" | "swapfile.sys") {
        return Some(CleanKind::SystemFiles);
    }
    if n.has_flag(flags::SYSTEM) {
        return None;
    }
    if matches!(ext, "dmp" | "mdmp" | "hdmp") {
        return Some(CleanKind::CrashDumps);
    }
    let age_days = if n.mtime > 0 && now > n.mtime { (now - n.mtime) / DAY } else { 0 };
    let in_downloads = path.rsplit('\\').nth(1) == Some("downloads");
    if in_downloads && age_days > 30 && matches!(ext, "exe" | "msi" | "iso" | "msix" | "appx" | "zip" | "7z" | "rar") {
        return Some(CleanKind::OldInstallers);
    }
    if n.size >= 1 << 30 && age_days > 365 {
        return Some(CleanKind::LargeOldFiles);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::Entry;

    fn e(name: &str, size: u64, dir: bool, mtime: u64) -> Entry {
        Entry { name: name.into(), size, alloc: size, mtime, flags: if dir { flags::DIR } else { 0 } }
    }

    #[test]
    fn finds_candidates_and_stats() {
        let now = now_filetime();
        let old = now - 400 * DAY;
        let mut t = Tree::new("C:\\");
        let mut d = Vec::new();
        t.add_children(Tree::ROOT, &[e("Users", 0, true, 0), e("pagefile.sys", 8 << 30, false, now)], &mut d);
        let users = d[0];
        let mut d = Vec::new();
        t.add_children(users, &[e("me", 0, true, 0)], &mut d);
        let me = d[0];
        let mut d = Vec::new();
        t.add_children(me, &[e("AppData", 0, true, 0), e("Downloads", 0, true, 0), e("proj", 0, true, 0)], &mut d);
        let (appdata, downloads, proj) = (d[0], d[1], d[2]);
        let mut d = Vec::new();
        t.add_children(appdata, &[e("Local", 0, true, 0)], &mut d);
        let mut d2 = Vec::new();
        t.add_children(d[0], &[e("Temp", 0, true, 0)], &mut d2);
        let mut d3 = Vec::new();
        t.add_children(d2[0], &[e("x.tmp", 100, false, now)], &mut d3);
        t.add_children(
            downloads,
            &[e("setup.exe", 50, false, old), e("new.exe", 50, false, now), e("movie.mkv", 2 << 30, false, old)],
            &mut Vec::new(),
        );
        let mut d = Vec::new();
        t.add_children(proj, &[e("node_modules", 0, true, 0)], &mut d);
        t.add_children(d[0], &[e("lib.js", 70, false, now)], &mut Vec::new());

        let c = cleanup_candidates(&t, Tree::ROOT);
        let kinds: Vec<_> = c.iter().map(|c| (c.kind, t.name(c.node).to_string())).collect();
        assert!(kinds.contains(&(CleanKind::TempFiles, "Temp".into())), "{kinds:?}");
        assert!(kinds.contains(&(CleanKind::OldInstallers, "setup.exe".into())));
        assert!(!kinds.iter().any(|k| k.1 == "new.exe"));
        assert!(kinds.contains(&(CleanKind::LargeOldFiles, "movie.mkv".into())));
        assert!(kinds.contains(&(CleanKind::DevArtifacts, "node_modules".into())));
        assert!(kinds.contains(&(CleanKind::SystemFiles, "pagefile.sys".into())));

        let s = analyze(&t, Tree::ROOT, 3);
        assert_eq!(t.name(s.top_files[0]), "pagefile.sys");
        assert_eq!(s.top_files.len(), 3);
        assert_eq!(s.by_category[Category::Video as usize].0, 2 << 30);
        assert_eq!(s.by_ext[0].ext, "sys");
    }
}
