//! Numbers, sizes and times as text.

use std::time::{SystemTime, UNIX_EPOCH};

fn grouped(digits: &str) -> String {
    let n = digits.len();
    digits.chars().enumerate().flat_map(|(i, c)| (i > 0 && (n - i).is_multiple_of(3)).then_some(',').into_iter().chain([c])).collect()
}

/// A length with as many digits as `like` deserves. Lengths come from the file, which has no unit, so none is shown.
pub fn num_like(v: f64, like: f64) -> String {
    let a = like.abs();
    if v == 0. {
        return "0".into();
    }
    if !(1e-4..1e6).contains(&a) {
        return format!("{v:.2e}");
    }
    let digits = match a {
        1000.0.. => 0,
        100.0.. => 1,
        10.0.. => 2,
        0.1.. => 3,
        _ => 5,
    };
    let text = format!("{:.digits$}", v.abs());
    let (whole, rest) = text.split_once('.').unwrap_or((&text, ""));
    let rest = rest.trim_end_matches('0');
    let sign = if v < 0. { "-" } else { "" };
    format!("{sign}{}{}{rest}", grouped(whole), if rest.is_empty() { "" } else { "." })
}
pub fn num(v: f64) -> String {
    num_like(v, v)
}
pub fn int(v: usize) -> String {
    grouped(&v.to_string())
}

pub fn bytes(n: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * KB;
    match n {
        0..KB => format!("{n} B"),
        KB..MB => format!("{:.0} KB", n as f64 / KB as f64),
        _ => format!("{:.1} MB", n as f64 / MB as f64),
    }
}

pub fn plural(n: usize, one: &str) -> String {
    format!("{} {one}{}", int(n), if n == 1 { "" } else { "s" })
}

/// Seconds since 1970 of a time such as 2026-12-30T10:20:30+01:00.
pub fn seconds(iso: &str) -> Option<i64> {
    let part = |a: usize, b: usize| iso.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (part(0, 4)?, part(5, 7)?, part(8, 10)?);
    let time = part(11, 13).unwrap_or(0) * 3600 + part(14, 16).unwrap_or(0) * 60 + part(17, 19).unwrap_or(0);
    let zone = iso.get(19..).unwrap_or("");
    let zone = &zone[zone.find(['+', '-', 'Z']).unwrap_or(zone.len())..];
    let shift = match (zone.chars().next(), zone.get(1..3).and_then(|h| h.parse::<i64>().ok()), zone.get(zone.len().saturating_sub(2)..).and_then(|m| m.parse::<i64>().ok())) {
        (Some('+'), Some(h), Some(m)) => h * 3600 + m * 60,
        (Some('-'), Some(h), Some(m)) => -(h * 3600 + m * 60),
        _ => 0,
    };
    // Days since 1970, with years that start in March so that the odd day comes last.
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (m * 306 + 5) / 10 + d - 1 - 719_468;
    Some(days * 86_400 + time - shift)
}

pub fn ago(iso: &str) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let gone = now - seconds(iso).unwrap_or(now);
    const UNITS: [(i64, &str); 6] = [(31_536_000, "year"), (2_592_000, "month"), (604_800, "week"), (86_400, "day"), (3600, "hour"), (60, "minute")];
    let unit = UNITS.iter().find(|(n, _)| gone >= *n);
    unit.map_or("just now".into(), |(n, word)| format!("{} ago", plural((gone / n) as usize, word)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_in_their_own_zone() {
        assert_eq!(seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(seconds("2026-12-30T10:00:00+01:00"), Some(1_798_621_200));
        assert_eq!(seconds("2024-02-29T00:00:00-02:30"), Some(1_709_173_800));
    }

    #[test]
    fn numbers_have_the_digits_they_deserve() {
        let shown = [0., 0.5, 12.346, 1234.4, -0.012346, 2e7].map(num);
        assert_eq!(shown, ["0", "0.5", "12.35", "1,234", "-0.01235", "2.00e7"]);
        assert_eq!(int(1_234_567), "1,234,567");
    }
}
