//! Compact arena-backed file tree.
//!
//! Every file and directory is one [`Node`] in a single `Vec`, addressed by a
//! `u32` [`NodeId`]. Names live in one shared string buffer, so a tree with
//! millions of entries needs no per-node heap allocation.

use crate::categories::{Category, category_of};

pub type NodeId = u32;
/// Sentinel meaning "no node".
pub const NONE: NodeId = u32::MAX;

pub mod flags {
    pub const DIR: u8 = 1 << 0;
    /// Directory contents could not be read (access denied, ...).
    pub const UNREADABLE: u8 = 1 << 1;
    /// Directory is a reparse point (junction / symlink) and was not followed.
    pub const REPARSE: u8 = 1 << 2;
    /// Node was removed from the tree (deleted by the user).
    pub const REMOVED: u8 = 1 << 3;
    pub const HIDDEN: u8 = 1 << 4;
    pub const SYSTEM: u8 = 1 << 5;
    /// Directory has been fully enumerated (its direct children are known).
    pub const DONE: u8 = 1 << 6;
}

#[derive(Clone, Debug)]
pub struct Node {
    pub parent: NodeId,
    pub first_child: NodeId,
    pub next_sibling: NodeId,
    /// Logical size in bytes (for directories: sum of all descendants).
    pub size: u64,
    /// Size on disk in bytes (for directories: sum of all descendants).
    pub alloc: u64,
    /// Last modification time as Windows FILETIME (100ns since 1601), 0 = unknown.
    /// For directories this is the newest descendant time.
    pub mtime: u64,
    /// Number of files below (1 for a file itself).
    pub files: u32,
    name_off: u32,
    name_len: u16,
    pub flags: u8,
    pub category: Category,
}

impl Node {
    #[inline]
    pub fn is_dir(&self) -> bool {
        self.flags & flags::DIR != 0
    }
    #[inline]
    pub fn has_flag(&self, f: u8) -> bool {
        self.flags & f != 0
    }
}

/// Data needed to insert one directory entry.
#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub alloc: u64,
    pub mtime: u64,
    pub flags: u8,
}

pub struct Tree {
    nodes: Vec<Node>,
    names: String,
    /// Absolute path of the root node, e.g. `C:\` or `D:\Projects`.
    root_path: String,
    /// Incremented on every structural / size change; used for cache invalidation.
    pub generation: u64,
}

impl Tree {
    pub fn new(root_path: &str) -> Self {
        let mut t = Tree {
            nodes: Vec::with_capacity(1 << 16),
            names: String::with_capacity(1 << 20),
            root_path: normalize_root(root_path),
            generation: 0,
        };
        let name = t.root_path.clone();
        t.push(NONE, &name, 0, 0, 0, flags::DIR);
        t.nodes[0].files = 0;
        t
    }

    pub const ROOT: NodeId = 0;

    #[inline]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
    #[inline]
    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id as usize]
    }
    #[inline]
    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.nodes[id as usize]
    }
    #[inline]
    pub fn name(&self, id: NodeId) -> &str {
        let n = &self.nodes[id as usize];
        &self.names[n.name_off as usize..n.name_off as usize + n.name_len as usize]
    }
    pub fn root_path(&self) -> &str {
        &self.root_path
    }
    pub fn root(&self) -> &Node {
        &self.nodes[0]
    }

    /// Appends a node without linking it into a parent (used by bulk builders).
    fn push(&mut self, parent: NodeId, name: &str, size: u64, alloc: u64, mtime: u64, fl: u8) -> NodeId {
        let id = self.nodes.len() as NodeId;
        assert!(id != NONE, "tree is full");
        let name_off = self.names.len() as u32;
        let name = truncate_name(name);
        self.names.push_str(name);
        let category = if fl & flags::DIR != 0 { Category::Folder } else { category_of(name) };
        self.nodes.push(Node {
            parent,
            first_child: NONE,
            next_sibling: NONE,
            size,
            alloc,
            mtime,
            files: if fl & flags::DIR != 0 { 0 } else { 1 },
            name_off,
            name_len: name.len() as u16,
            flags: fl,
            category,
        });
        id
    }

    /// Inserts all entries of one directory as children of `dir` and adds their
    /// sizes to every ancestor. Returns the ids of the inserted sub-directories.
    pub fn add_children(&mut self, dir: NodeId, entries: &[Entry], out_dirs: &mut Vec<NodeId>) {
        let (mut size, mut alloc, mut files, mut mtime) = (0u64, 0u64, 0u32, 0u64);
        for e in entries {
            let id = self.push(dir, &e.name, e.size, e.alloc, e.mtime, e.flags);
            let head = self.nodes[dir as usize].first_child;
            self.nodes[id as usize].next_sibling = head;
            self.nodes[dir as usize].first_child = id;
            if e.flags & flags::DIR != 0 {
                out_dirs.push(id);
            } else {
                size += e.size;
                alloc += e.alloc;
                files += 1;
                mtime = mtime.max(e.mtime);
            }
        }
        self.nodes[dir as usize].flags |= flags::DONE;
        self.add_up(dir, size, alloc, files, mtime);
        self.generation += 1;
    }

    /// Adds sizes to `id` and all its ancestors.
    fn add_up(&mut self, mut id: NodeId, size: u64, alloc: u64, files: u32, mtime: u64) {
        while id != NONE {
            let n = &mut self.nodes[id as usize];
            n.size += size;
            n.alloc += alloc;
            n.files += files;
            n.mtime = n.mtime.max(mtime);
            id = n.parent;
        }
    }

    pub fn mark(&mut self, id: NodeId, f: u8) {
        self.nodes[id as usize].flags |= f;
    }

    /// Unlinks a node (and implicitly its subtree) and subtracts its sizes from
    /// all ancestors. Used after the user deletes something.
    pub fn remove(&mut self, id: NodeId) {
        if id == Self::ROOT || self.nodes[id as usize].has_flag(flags::REMOVED) {
            return;
        }
        let (parent, size, alloc, files) = {
            let n = &self.nodes[id as usize];
            (n.parent, n.size, n.alloc, n.files)
        };
        // unlink from sibling list
        let mut cur = self.nodes[parent as usize].first_child;
        if cur == id {
            self.nodes[parent as usize].first_child = self.nodes[id as usize].next_sibling;
        } else {
            while cur != NONE {
                let next = self.nodes[cur as usize].next_sibling;
                if next == id {
                    self.nodes[cur as usize].next_sibling = self.nodes[id as usize].next_sibling;
                    break;
                }
                cur = next;
            }
        }
        self.nodes[id as usize].flags |= flags::REMOVED;
        let mut p = parent;
        while p != NONE {
            let n = &mut self.nodes[p as usize];
            n.size = n.size.saturating_sub(size);
            n.alloc = n.alloc.saturating_sub(alloc);
            n.files = n.files.saturating_sub(files);
            p = n.parent;
        }
        self.generation += 1;
    }

    pub fn children(&self, id: NodeId) -> Children<'_> {
        Children { tree: self, cur: self.nodes[id as usize].first_child }
    }

    /// Children sorted by size, largest first.
    pub fn sorted_children(&self, id: NodeId, out: &mut Vec<NodeId>) {
        out.clear();
        out.extend(self.children(id));
        out.sort_unstable_by(|a, b| self.nodes[*b as usize].size.cmp(&self.nodes[*a as usize].size));
    }

    /// Ancestors from the root down to `id` (inclusive).
    pub fn ancestry(&self, mut id: NodeId) -> Vec<NodeId> {
        let mut v = Vec::new();
        while id != NONE {
            v.push(id);
            id = self.nodes[id as usize].parent;
        }
        v.reverse();
        v
    }

    pub fn is_ancestor_or_self(&self, ancestor: NodeId, mut id: NodeId) -> bool {
        while id != NONE {
            if id == ancestor {
                return true;
            }
            id = self.nodes[id as usize].parent;
        }
        false
    }

    /// Full absolute path of a node.
    pub fn path(&self, id: NodeId) -> String {
        let chain = self.ancestry(id);
        let mut s = String::with_capacity(128);
        s.push_str(&self.root_path);
        for (i, n) in chain.iter().enumerate().skip(1) {
            if i > 1 || !s.ends_with('\\') {
                s.push('\\');
            }
            s.push_str(self.name(*n));
        }
        s
    }

    /// Depth-first visit of the subtree at `id` (pre-order), skipping removed nodes.
    pub fn walk(&self, id: NodeId, mut f: impl FnMut(NodeId, &Node)) {
        let mut stack = vec![id];
        while let Some(n) = stack.pop() {
            let node = &self.nodes[n as usize];
            f(n, node);
            let mut c = node.first_child;
            while c != NONE {
                stack.push(c);
                c = self.nodes[c as usize].next_sibling;
            }
        }
    }

    // ----- bulk building (used by the MFT scanner) -----

    /// Creates an unlinked node; link it with [`Tree::link`] and finish with
    /// [`Tree::finish_bulk`].
    pub fn bulk_push(&mut self, name: &str, size: u64, alloc: u64, mtime: u64, fl: u8) -> NodeId {
        self.push(NONE, name, size, alloc, mtime, fl)
    }

    pub fn link(&mut self, child: NodeId, parent: NodeId) {
        self.nodes[child as usize].parent = parent;
        self.nodes[child as usize].next_sibling = self.nodes[parent as usize].first_child;
        self.nodes[parent as usize].first_child = child;
    }

    /// Recomputes directory aggregates bottom-up for everything reachable from the root.
    pub fn finish_bulk(&mut self) {
        // Post-order via explicit stack.
        let mut order = Vec::with_capacity(self.nodes.len());
        let mut stack = vec![Self::ROOT];
        while let Some(n) = stack.pop() {
            order.push(n);
            let mut c = self.nodes[n as usize].first_child;
            while c != NONE {
                stack.push(c);
                c = self.nodes[c as usize].next_sibling;
            }
        }
        for &n in order.iter().rev() {
            let node = &self.nodes[n as usize];
            if !node.is_dir() {
                continue;
            }
            let (mut size, mut alloc, mut files, mut mtime) = (0u64, 0u64, 0u32, 0u64);
            let mut c = node.first_child;
            while c != NONE {
                let cn = &self.nodes[c as usize];
                size += cn.size;
                alloc += cn.alloc;
                files += cn.files;
                mtime = mtime.max(cn.mtime);
                c = cn.next_sibling;
            }
            let node = &mut self.nodes[n as usize];
            node.size = size;
            node.alloc = alloc;
            node.files = files;
            node.mtime = node.mtime.max(mtime);
            node.flags |= flags::DONE;
        }
        self.generation += 1;
    }

    /// Approximate heap memory used by the tree.
    pub fn memory_bytes(&self) -> usize {
        self.nodes.capacity() * std::mem::size_of::<Node>() + self.names.capacity()
    }
}

pub struct Children<'a> {
    tree: &'a Tree,
    cur: NodeId,
}

impl Iterator for Children<'_> {
    type Item = NodeId;
    #[inline]
    fn next(&mut self) -> Option<NodeId> {
        if self.cur == NONE {
            return None;
        }
        let c = self.cur;
        self.cur = self.tree.nodes[c as usize].next_sibling;
        Some(c)
    }
}

fn truncate_name(name: &str) -> &str {
    if name.len() <= u16::MAX as usize {
        return name;
    }
    let mut end = u16::MAX as usize;
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    &name[..end]
}

/// `c:` → `C:\`, strips trailing separators except on drive roots.
pub fn normalize_root(p: &str) -> String {
    let mut s = p.replace('/', "\\");
    if s.len() == 2 && s.as_bytes()[1] == b':' {
        s.push('\\');
    }
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    if s.len() >= 2 && s.as_bytes()[1] == b':' {
        let first = s[..1].to_ascii_uppercase();
        s.replace_range(..1, &first);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, size: u64) -> Entry {
        Entry { name: name.into(), size, alloc: size.div_ceil(4096) * 4096, mtime: 10, flags: 0 }
    }
    fn dir(name: &str) -> Entry {
        Entry { name: name.into(), size: 0, alloc: 0, mtime: 0, flags: flags::DIR }
    }

    fn sample() -> Tree {
        let mut t = Tree::new("C:\\data\\");
        let mut dirs = Vec::new();
        t.add_children(Tree::ROOT, &[file("a.txt", 100), dir("sub"), file("b.mp4", 1000)], &mut dirs);
        let sub = dirs[0];
        let mut d2 = Vec::new();
        t.add_children(sub, &[file("c.png", 50), file("d.zip", 7)], &mut d2);
        t
    }

    #[test]
    fn sizes_propagate() {
        let t = sample();
        assert_eq!(t.root().size, 1157);
        assert_eq!(t.root().files, 4);
        let sub = t.children(Tree::ROOT).find(|c| t.name(*c) == "sub").unwrap();
        assert_eq!(t.node(sub).size, 57);
        assert_eq!(t.path(sub), "C:\\data\\sub");
        let png = t.children(sub).find(|c| t.name(*c) == "c.png").unwrap();
        assert_eq!(t.path(png), "C:\\data\\sub\\c.png");
        assert_eq!(t.node(png).category, Category::Image);
    }

    #[test]
    fn remove_subtracts() {
        let mut t = sample();
        let sub = t.children(Tree::ROOT).find(|c| t.name(*c) == "sub").unwrap();
        t.remove(sub);
        assert_eq!(t.root().size, 1100);
        assert_eq!(t.root().files, 2);
        assert_eq!(t.children(Tree::ROOT).count(), 2);
        let mp4 = t.children(Tree::ROOT).find(|c| t.name(*c) == "b.mp4").unwrap();
        t.remove(mp4);
        assert_eq!(t.root().size, 100);
    }

    #[test]
    fn drive_root_paths() {
        let mut t = Tree::new("c:");
        assert_eq!(t.root_path(), "C:\\");
        let mut d = Vec::new();
        t.add_children(Tree::ROOT, &[dir("Windows")], &mut d);
        assert_eq!(t.path(d[0]), "C:\\Windows");
    }

    #[test]
    fn bulk_build() {
        let mut t = Tree::new("C:\\");
        let a = t.bulk_push("a", 0, 0, 0, flags::DIR);
        let f1 = t.bulk_push("f1.bin", 10, 4096, 5, 0);
        let f2 = t.bulk_push("f2.bin", 20, 4096, 9, 0);
        t.link(f1, a);
        t.link(a, Tree::ROOT);
        t.link(f2, Tree::ROOT);
        t.finish_bulk();
        assert_eq!(t.root().size, 30);
        assert_eq!(t.node(a).size, 10);
        assert_eq!(t.root().files, 2);
        assert_eq!(t.root().mtime, 9);
    }
}
