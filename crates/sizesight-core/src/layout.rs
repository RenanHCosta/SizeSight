//! Nested squarified treemap layout with level-of-detail.
//!
//! Produces a flat list of rectangles in drawing order (parents before
//! children). Directories get a header band and inner padding; children whose
//! area would be smaller than a few pixels are merged into a single "rest"
//! block, so the output size is bounded by screen area, not by tree size.

use crate::tree::{NodeId, Tree};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Rect { x, y, w, h }
    }
    #[inline]
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }
    #[inline]
    pub fn area(&self) -> f32 {
        self.w * self.h
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Directory; `expanded` when its children were laid out inside it.
    Dir {
        expanded: bool,
        header: bool,
    },
    File,
    /// Many small children of `node` merged into one block.
    Rest {
        count: u32,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct LRect {
    pub node: NodeId,
    pub rect: Rect,
    pub depth: u16,
    pub kind: Kind,
    pub size: u64,
}

#[derive(Clone, Debug)]
pub struct Params {
    /// Height of a directory header band in px.
    pub header: f32,
    /// Padding between a directory frame and its children in px.
    pub pad: f32,
    /// Children with a smaller area (px²) are merged into a "rest" block.
    pub min_area: f32,
    /// Do not descend deeper than this (relative to the layout root).
    pub max_depth: u16,
    /// Hard cap on emitted rectangles.
    pub max_rects: usize,
    /// Whether the layout root itself gets a header.
    pub root_header: bool,
}

impl Default for Params {
    fn default() -> Self {
        Params { header: 18.0, pad: 2.0, min_area: 24.0, max_depth: 64, max_rects: 200_000, root_header: false }
    }
}

pub fn layout(tree: &Tree, root: NodeId, rect: Rect, p: &Params) -> Vec<LRect> {
    let mut out = Vec::with_capacity(4096);
    if rect.w < 1.0 || rect.h < 1.0 {
        return out;
    }
    let mut cx = Ctx { tree, p, out: &mut out, scratch: Vec::new() };
    cx.dir(root, rect, 0, p.root_header);
    out
}

/// Index of the deepest rectangle containing the point.
pub fn hit(rects: &[LRect], x: f32, y: f32) -> Option<usize> {
    rects.iter().rposition(|r| r.rect.contains(x, y))
}

struct Ctx<'a> {
    tree: &'a Tree,
    p: &'a Params,
    out: &'a mut Vec<LRect>,
    scratch: Vec<(f64, Item)>,
}

#[derive(Clone, Copy)]
enum Item {
    Node(NodeId),
    Rest(u32, u64),
}

impl Ctx<'_> {
    fn dir(&mut self, id: NodeId, rect: Rect, depth: u16, want_header: bool) {
        let node = self.tree.node(id);
        let slot = self.out.len();
        self.out.push(LRect {
            node: id,
            rect,
            depth,
            kind: Kind::Dir { expanded: false, header: false },
            size: node.size,
        });
        if node.size == 0 || depth >= self.p.max_depth || self.out.len() >= self.p.max_rects {
            return;
        }
        let pad = self.p.pad;
        let header = want_header && rect.h >= self.p.header * 2.0 && rect.w >= 48.0;
        let top = if header { self.p.header } else { pad };
        let inner = Rect::new(rect.x + pad, rect.y + top, rect.w - 2.0 * pad, rect.h - top - pad);
        if inner.w < 3.0 || inner.h < 3.0 || inner.area() < self.p.min_area * 2.0 {
            self.out[slot].kind = Kind::Dir { expanded: false, header };
            return;
        }
        self.out[slot].kind = Kind::Dir { expanded: true, header };

        // Collect children by size, merging the tail into a rest block.
        let mut kids: Vec<NodeId> = Vec::new();
        self.tree.sorted_children(id, &mut kids);
        let total: u64 = kids.iter().map(|k| self.tree.node(*k).size).sum();
        if total == 0 {
            self.out[slot].kind = Kind::Dir { expanded: false, header };
            return;
        }
        let scale = inner.area() as f64 / total as f64;
        let mut items = std::mem::take(&mut self.scratch);
        items.clear();
        let mut rest = (0u32, 0u64);
        for &k in &kids {
            let s = self.tree.node(k).size;
            if s == 0 {
                continue;
            }
            if rest.0 > 0 || (s as f64 * scale) < self.p.min_area as f64 {
                rest.0 += 1;
                rest.1 += s;
            } else {
                items.push((s as f64 * scale, Item::Node(k)));
            }
        }
        if rest.0 > 0 {
            // A single leftover child is shown as itself.
            if rest.0 == 1 {
                let last = *kids.iter().rev().find(|k| self.tree.node(**k).size > 0).unwrap();
                items.push((rest.1 as f64 * scale, Item::Node(last)));
            } else {
                items.push((rest.1 as f64 * scale, Item::Rest(rest.0, rest.1)));
            }
        }
        let rects = squarify(&items, inner);
        let placed: Vec<(Item, Rect)> = items.iter().map(|i| i.1).zip(rects).collect();
        items.clear();
        self.scratch = items;

        for (item, r) in placed {
            if self.out.len() >= self.p.max_rects {
                break;
            }
            match item {
                Item::Node(k) => {
                    let n = self.tree.node(k);
                    if n.is_dir() {
                        self.dir(k, r, depth + 1, true);
                    } else {
                        self.out.push(LRect { node: k, rect: r, depth: depth + 1, kind: Kind::File, size: n.size });
                    }
                }
                Item::Rest(count, size) => {
                    self.out.push(LRect { node: id, rect: r, depth: depth + 1, kind: Kind::Rest { count }, size });
                }
            }
        }
    }
}

/// Squarified layout of `areas` (sorted descending, summing to `rect` area).
fn squarify(items: &[(f64, Item)], rect: Rect) -> Vec<Rect> {
    let mut out = Vec::with_capacity(items.len());
    let (mut x, mut y, mut w, mut h) = (rect.x as f64, rect.y as f64, rect.w as f64, rect.h as f64);
    let n = items.len();
    let mut i = 0;
    while i < n {
        let side = w.min(h).max(1e-9);
        let mut sum = items[i].0;
        let mut j = i + 1;
        let mut best = worst(items[i].0, items[i].0, sum, side);
        while j < n {
            let s = sum + items[j].0;
            let wr = worst(items[i].0, items[j].0, s, side);
            if wr > best {
                break;
            }
            best = wr;
            sum = s;
            j += 1;
        }
        // The last row takes all remaining space to absorb rounding.
        let last_row = j == n;
        if w >= h {
            let thick = if last_row { w } else { (sum / h).min(w) };
            let mut yy = y;
            for (k, it) in items[i..j].iter().enumerate() {
                let hh = if i + k + 1 == j { y + h - yy } else { it.0 / thick.max(1e-9) };
                out.push(Rect::new(x as f32, yy as f32, thick as f32, hh.max(0.0) as f32));
                yy += hh;
            }
            x += thick;
            w -= thick;
        } else {
            let thick = if last_row { h } else { (sum / w).min(h) };
            let mut xx = x;
            for (k, it) in items[i..j].iter().enumerate() {
                let ww = if i + k + 1 == j { x + w - xx } else { it.0 / thick.max(1e-9) };
                out.push(Rect::new(xx as f32, y as f32, ww.max(0.0) as f32, thick as f32));
                xx += ww;
            }
            y += thick;
            h -= thick;
        }
        i = j;
    }
    out
}

#[inline]
fn worst(max: f64, min: f64, sum: f64, side: f64) -> f64 {
    let s2 = side * side;
    let sum2 = sum * sum;
    (s2 * max / sum2).max(sum2 / (s2 * min.max(1e-12)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::{Entry, flags};

    fn file(name: &str, size: u64) -> Entry {
        Entry { name: name.into(), size, alloc: size, mtime: 0, flags: 0 }
    }

    fn overlap(a: &Rect, b: &Rect) -> f32 {
        let w = (a.right().min(b.right()) - a.x.max(b.x)).max(0.0);
        let h = (a.bottom().min(b.bottom()) - a.y.max(b.y)).max(0.0);
        w * h
    }

    #[test]
    fn squarify_partitions_area() {
        let sizes = [600.0, 300.0, 200.0, 100.0, 50.0, 30.0, 20.0];
        let total: f64 = sizes.iter().sum();
        let r = Rect::new(10.0, 20.0, 400.0, 300.0);
        let scale = r.area() as f64 / total;
        let items: Vec<_> = sizes.iter().map(|s| (s * scale, Item::Rest(0, 0))).collect();
        let rects = squarify(&items, r);
        assert_eq!(rects.len(), sizes.len());
        for (i, a) in rects.iter().enumerate() {
            let expect = items[i].0 as f32;
            assert!((a.area() - expect).abs() / expect < 0.02, "area {i}: {} vs {}", a.area(), expect);
            assert!(a.x >= r.x - 0.01 && a.y >= r.y - 0.01);
            assert!(a.right() <= r.right() + 0.01 && a.bottom() <= r.bottom() + 0.01);
            for b in &rects[i + 1..] {
                assert!(overlap(a, b) < 0.5, "{a:?} overlaps {b:?}");
            }
        }
        let sum: f32 = rects.iter().map(|r| r.area()).sum();
        assert!((sum - r.area()).abs() < 1.0);
    }

    #[test]
    fn nested_layout_with_rest() {
        let mut t = Tree::new("C:\\");
        let mut entries =
            vec![Entry { name: "dir".into(), size: 0, alloc: 0, mtime: 0, flags: flags::DIR }, file("big", 1_000_000)];
        for i in 0..500 {
            entries.push(file(&format!("tiny{i}"), 1));
        }
        let mut dirs = Vec::new();
        t.add_children(Tree::ROOT, &entries, &mut dirs);
        let mut d2 = Vec::new();
        t.add_children(dirs[0], &[file("x", 500_000), file("y", 250_000)], &mut d2);

        let r = Rect::new(0.0, 0.0, 800.0, 600.0);
        let out = layout(&t, Tree::ROOT, r, &Params::default());
        assert!(matches!(out[0].kind, Kind::Dir { expanded: true, .. }));
        let rest: Vec<_> = out.iter().filter(|l| matches!(l.kind, Kind::Rest { .. })).collect();
        assert_eq!(rest.len(), 1);
        assert!(matches!(rest[0].kind, Kind::Rest { count: 500 }));
        // x and y are laid out inside dir
        let dir_rect = out.iter().find(|l| l.node == dirs[0]).unwrap().rect;
        let xs: Vec<_> = out.iter().filter(|l| t.name(l.node) == "x" || t.name(l.node) == "y").collect();
        assert_eq!(xs.len(), 2);
        for l in xs {
            assert!(dir_rect.contains(l.rect.x, l.rect.y));
            assert!(l.rect.right() <= dir_rect.right() + 0.01);
        }
        // hit test finds the deepest
        let x = out.iter().find(|l| t.name(l.node) == "x").unwrap().rect;
        let h = hit(&out, x.x + 1.0, x.y + 1.0).unwrap();
        assert_eq!(t.name(out[h].node), "x");
    }
}
