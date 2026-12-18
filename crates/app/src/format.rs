pub fn format_count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn format_ns(ns: u64) -> String {
    let v = ns as f64;
    if ns < 1_000 {
        format!("{ns} ns")
    } else if ns < 1_000_000 {
        format!("{:.1} µs", v / 1e3)
    } else if ns < 1_000_000_000 {
        format!("{:.1} ms", v / 1e6)
    } else {
        format!("{:.2} s", v / 1e9)
    }
}

pub fn format_ns_f(ns: f64) -> String {
    format_ns(ns.max(0.0).round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(format_count(1234567), "1,234,567");
        assert_eq!(format_count(12), "12");
        assert_eq!(format_ns(375), "375 ns");
        assert_eq!(format_ns(33_208), "33.2 µs");
        assert_eq!(format_ns(1_500_000), "1.5 ms");
        assert_eq!(format_ns(2_250_000_000), "2.25 s");
    }
}

pub fn format_bytes(b: u64) -> String {
    const UNITS: [&str; 4] = ["KiB", "MiB", "GiB", "TiB"];
    if b < 1024 {
        return format!("{b} B");
    }
    let mut v = b as f64 / 1024.0;
    let mut u = 0;
    while v >= 1024.0 && u + 1 < UNITS.len() {
        v /= 1024.0;
        u += 1;
    }
    if v >= 100.0 {
        format!("{v:.0} {}", UNITS[u])
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

pub fn format_ms(ms: f64) -> String {
    if ms >= 1000.0 {
        format!("{:.2} s", ms / 1000.0)
    } else if ms >= 10.0 {
        format!("{ms:.0} ms")
    } else {
        format!("{ms:.1} ms")
    }
}

#[cfg(test)]
mod size_tests {
    use super::*;

    #[test]
    fn bytes_and_ms() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(129_451), "126 KiB");
        assert_eq!(format_bytes(12_574), "12.3 KiB");
        assert_eq!(format_bytes(549_232_640), "524 MiB");
        assert_eq!(format_bytes(67_912_390), "64.8 MiB");
        assert_eq!(format_bytes(u64::MAX), "16777216 TiB");
        assert_eq!(format_ms(1090.4), "1.09 s");
        assert_eq!(format_ms(180.1), "180 ms");
        assert_eq!(format_ms(4.25), "4.2 ms");
    }
}
