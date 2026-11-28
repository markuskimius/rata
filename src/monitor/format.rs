//! How the monitor and `rata mon` print sizes, durations, and numbers.

use std::time::Duration;

/// `0 B`, `340 KiB`, `1.2 MiB`, `9.0 GiB`: one decimal below 10.
pub fn bytes(n: u64) -> String {
    const UNITS: [&str; 6] = ["KiB", "MiB", "GiB", "TiB", "PiB", "EiB"];
    if n < 1024 {
        return format!("{n} B");
    }
    let mut v = n as f64 / 1024.0;
    let mut unit = 0;
    while v >= 1024.0 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    if v < 10.0 {
        format!("{v:.1} {}", UNITS[unit])
    } else {
        format!("{v:.0} {}", UNITS[unit])
    }
}

/// `42s`, `5m 03s`, `2h 01m`, `6d 03:12`.
pub fn duration(secs: u64) -> String {
    let (d, h, m, s) = (secs / 86400, secs / 3600 % 24, secs / 60 % 60, secs % 60);
    if d > 0 {
        format!("{d}d {h:02}:{m:02}")
    } else if h > 0 {
        format!("{h}h {m:02}m")
    } else if m > 0 {
        format!("{m}m {s:02}s")
    } else {
        format!("{s}s")
    }
}

/// A config-style duration: `30s`, `2m`, `1h`, `3d`, in the largest unit
/// that divides it exactly.
pub fn short_duration(d: Duration) -> String {
    let s = d.as_secs();
    if s == 0 {
        "0s".into()
    } else if s.is_multiple_of(86400) {
        format!("{}d", s / 86400)
    } else if s.is_multiple_of(3600) {
        format!("{}h", s / 3600)
    } else if s.is_multiple_of(60) {
        format!("{}m", s / 60)
    } else {
        format!("{s}s")
    }
}

/// A number with at most `decimals` decimals and no trailing zeros:
/// `95`, `95.5`, `0.25`.
pub fn number(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(1023), "1023 B");
        assert_eq!(bytes(1024), "1.0 KiB");
        assert_eq!(bytes(340 * 1024), "340 KiB");
        assert_eq!(bytes(1258291), "1.2 MiB");
        assert_eq!(bytes(17179869184), "16 GiB");
        assert_eq!(bytes(9663676416), "9.0 GiB");
        assert_eq!(duration(42), "42s");
        assert_eq!(duration(303), "5m 03s");
        assert_eq!(duration(7260), "2h 01m");
        assert_eq!(duration(529920), "6d 03:12");
        assert_eq!(short_duration(Duration::from_secs(90)), "90s");
        assert_eq!(short_duration(Duration::from_secs(3600)), "1h");
        assert_eq!(short_duration(Duration::from_secs(120)), "2m");
        assert_eq!(number(95.0, 1), "95");
        assert_eq!(number(95.54, 1), "95.5");
        assert_eq!(number(0.25, 2), "0.25");
    }
}
