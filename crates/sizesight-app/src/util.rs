//! Small helpers: dates, case-insensitive matching, text elision.

/// Formats a Windows FILETIME as `dd/mm/aaaa` (UTC).
pub fn format_date(ft: u64) -> String {
    if ft == 0 {
        return "—".into();
    }
    let secs = (ft / 10_000_000) as i64 - 11_644_473_600;
    let days = secs.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{d:02}/{m:02}/{y}")
}

/// Human age like "há 3 meses".
pub fn format_age(ft: u64, now: u64) -> String {
    if ft == 0 || now <= ft {
        return String::new();
    }
    let days = (now - ft) / sizesight_core::analysis::DAY;
    match days {
        0 => "hoje".into(),
        1 => "ontem".into(),
        2..=30 => format!("há {days} dias"),
        31..=364 => {
            let m = days / 30;
            if m <= 1 { "há 1 mês".into() } else { format!("há {m} meses") }
        }
        _ => {
            let y = days / 365;
            if y == 1 { "há 1 ano".into() } else { format!("há {y} anos") }
        }
    }
}

// Howard Hinnant's days-from-civil inverse.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// ASCII-case-insensitive substring test (`needle` must already be lowercase).
pub fn contains_ci(hay: &str, needle_lower: &str) -> bool {
    let (h, n) = (hay.as_bytes(), needle_lower.as_bytes());
    if n.is_empty() {
        return true;
    }
    if n.len() > h.len() {
        return false;
    }
    if !n.is_ascii() || !h.is_ascii() {
        return hay.to_lowercase().contains(needle_lower);
    }
    h.windows(n.len()).any(|w| w.iter().zip(n).all(|(a, b)| a.to_ascii_lowercase() == *b))
}

/// Cuts `s` to roughly `max_chars`, appending an ellipsis.
pub fn elide(s: &str, max_chars: usize) -> std::borrow::Cow<'_, str> {
    if max_chars == 0 {
        return "".into();
    }
    let mut it = s.char_indices();
    match it.nth(max_chars) {
        None => s.into(),
        Some(_) => {
            let keep = max_chars.saturating_sub(1).max(1);
            let end = s.char_indices().nth(keep).map(|(i, _)| i).unwrap_or(s.len());
            format!("{}…", &s[..end]).into()
        }
    }
}

pub fn percent(part: u64, whole: u64) -> String {
    if whole == 0 {
        return "0%".into();
    }
    let p = part as f64 * 100.0 / whole as f64;
    if p >= 10.0 { format!("{p:.0}%") } else { format!("{p:.1}%").replace('.', ",") }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates() {
        // 2024-02-29 00:00 UTC
        let unix = 1_709_164_800u64;
        let ft = (unix + 11_644_473_600) * 10_000_000;
        assert_eq!(format_date(ft), "29/02/2024");
        assert!(contains_ci("Hello.TXT", "o.tx"));
        assert_eq!(elide("abcdefgh", 4), "abc…");
        assert_eq!(elide("abc", 4), "abc");
    }
}
