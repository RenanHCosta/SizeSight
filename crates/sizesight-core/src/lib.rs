//! Core of SizeSight: scanning engines, tree model, treemap layout and analysis.
//! Has no UI dependencies.

pub mod analysis;
pub mod categories;
pub mod layout;
pub mod scan;
pub mod tree;

pub use tree::{NodeId, Tree};

/// Formats a byte count with binary units, e.g. `1.4 GB`.
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    let s = if v >= 100.0 {
        format!("{v:.0}")
    } else if v >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    };
    format!("{} {}", s.replace('.', ","), UNITS[u])
}

/// Formats an integer with thousands separators (pt-BR style: `1.234.567`).
pub fn format_count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1536), "1,50 KB");
        assert_eq!(format_size(10 * 1024 * 1024 * 1024), "10,0 GB");
        assert_eq!(format_count(1234567), "1.234.567");
        assert_eq!(format_count(12), "12");
    }
}
