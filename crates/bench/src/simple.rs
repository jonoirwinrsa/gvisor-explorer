use serde_json::Value;

use crate::json::{items, num, Ctx};
use crate::{Measure, Workload};

const MAX_RESULTS: usize = 10_000;

pub fn syscall(ctx: &Ctx, root: &Value) -> Vec<Measure> {
    let mut out = Vec::new();
    for r in items(root, "results").iter().take(MAX_RESULTS) {
        if let Some(name) = r.get("name").and_then(Value::as_str) {
            ctx.push(
                &mut out,
                Workload::Syscall,
                name,
                num(r, &["ns_per_call"]),
                "ns",
                false,
            );
        }
    }
    out
}

pub fn metadata(ctx: &Ctx, root: &Value) -> Vec<Measure> {
    let mut out = Vec::new();
    let Some(files) = num(root, &["files"]).filter(|f| *f > 0.0) else {
        return out;
    };
    for (name, key) in [("create", "create_s"), ("stat", "stat_s"), ("delete", "delete_s")] {
        let rate = num(root, &[key]).filter(|s| *s > 0.0).map(|s| files / s);
        ctx.push(&mut out, Workload::Metadata, name, rate, "files/s", true);
    }
    out
}

pub fn netlat(ctx: &Ctx, root: &Value) -> Vec<Measure> {
    let mut out = Vec::new();
    for (name, key) in [
        ("p50 latency", "p50_us"),
        ("p99 latency", "p99_us"),
        ("mean latency", "mean_us"),
    ] {
        ctx.push(&mut out, Workload::Latency, name, num(root, &[key]), "µs", false);
    }
    out
}

pub fn startup(ctx: &Ctx, root: &Value) -> Vec<Measure> {
    let mut samples: Vec<f64> = items(root, "samples_ms")
        .iter()
        .take(1_000_000)
        .filter_map(Value::as_f64)
        .filter(|v| v.is_finite())
        .collect();
    let mut out = Vec::new();
    if samples.is_empty() {
        return out;
    }
    samples.sort_by(|a, b| a.total_cmp(b));
    ctx.push(
        &mut out,
        Workload::Startup,
        "median startup",
        Some(quantile(&samples, 0.5)),
        "ms",
        false,
    );
    ctx.push(
        &mut out,
        Workload::Startup,
        "p90 startup",
        Some(quantile(&samples, 0.9)),
        "ms",
        false,
    );
    out
}

fn quantile(sorted: &[f64], q: f64) -> f64 {
    let pos = q * (sorted.len() - 1) as f64;
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo as f64)
}

#[cfg(test)]
mod tests {
    use crate::{parse_file, Workload};

    #[test]
    fn syscall_fixture() {
        let ms = parse_file(
            "syscall.json",
            include_bytes!("../../../fixtures/bench/syscall.json"),
        )
        .unwrap();
        assert_eq!(ms.len(), 3);
        assert_eq!(ms[0].name, "getpid");
        assert_eq!(ms[0].value, 1840.5);
        assert_eq!(ms[0].unit, "ns");
        assert!(!ms[0].higher_is_better);
        assert_eq!(ms[0].workload, Workload::Syscall);
    }

    #[test]
    fn metadata_fixture() {
        let ms = parse_file(
            "metadata.json",
            include_bytes!("../../../fixtures/bench/metadata.json"),
        )
        .unwrap();
        let names: Vec<_> = ms.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["create", "stat", "delete"]);
        assert!((ms[0].value - 5000.0 / 0.84).abs() < 1e-9);
        assert!(ms.iter().all(|m| m.unit == "files/s" && m.higher_is_better));
    }

    #[test]
    fn metadata_zero_seconds_skipped() {
        let ms = parse_file(
            "metadata.json",
            br#"{"files":10,"create_s":0,"stat_s":1,"delete_s":-1}"#,
        )
        .unwrap();
        assert_eq!(ms.len(), 1);
        assert_eq!(ms[0].name, "stat");
    }

    #[test]
    fn netlat_fixture() {
        let ms = parse_file(
            "netlat.json",
            include_bytes!("../../../fixtures/bench/netlat.json"),
        )
        .unwrap();
        assert_eq!(ms.len(), 3);
        assert_eq!(ms[1].name, "p99 latency");
        assert_eq!(ms[1].value, 112.9);
        assert_eq!(ms[1].unit, "µs");
        assert_eq!(ms[1].workload, Workload::Latency);
    }

    #[test]
    fn startup_fixture() {
        let ms = parse_file(
            "startup.json",
            include_bytes!("../../../fixtures/bench/startup.json"),
        )
        .unwrap();
        assert_eq!(ms.len(), 2);
        assert_eq!(ms[0].name, "median startup");
        assert!((ms[0].value - 403.85).abs() < 1e-9);
        assert!(ms[1].value > 441.9 && ms[1].value < 610.5);
        assert_eq!(ms[0].unit, "ms");
    }

    #[test]
    fn startup_ignores_non_numbers() {
        let ms = parse_file("startup.json", br#"{"samples_ms":["x",null,5,7]}"#).unwrap();
        assert_eq!(ms[0].value, 6.0);
        assert!(parse_file("startup.json", br#"{"samples_ms":[]}"#)
            .unwrap()
            .is_empty());
    }
}
