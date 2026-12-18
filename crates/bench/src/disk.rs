use serde_json::Value;

use crate::json::{get, items, num, Ctx};
use crate::{Measure, Workload};

pub fn fio(ctx: &Ctx, file_job: &str, root: &Value) -> Vec<Measure> {
    let jobs = items(root, "jobs");
    let mut out = Vec::new();
    for job in jobs.iter().take(64) {
        let name = if jobs.len() == 1 {
            file_job
        } else {
            job.get("jobname").and_then(Value::as_str).unwrap_or(file_job)
        };
        let side = ["read", "write"]
            .iter()
            .filter_map(|k| job.get(*k))
            .find(|s| num(s, &["io_bytes"]).is_some_and(|b| b > 0.0));
        let kind = kind_of(job, name);
        if kind == Kind::Fsync {
            if let Some(side) = side {
                ctx.push(
                    &mut out,
                    Workload::Disk,
                    "write+fsync pairs/s".to_string(),
                    num(side, &["iops"]),
                    "ops/s",
                    true,
                );
            }
            sync_measures(ctx, job, &mut out);
        } else if let Some(side) = side {
            side_measures(ctx, name, side, kind, &mut out);
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Sequential,
    Random,
    Fsync,
}

fn kind_of(job: &Value, name: &str) -> Kind {
    let synced = job
        .get("sync")
        .and_then(|s| num(s, &["total_ios"]))
        .is_some_and(|n| n > 0.0);
    let opt = |k: &str| get(job, &["job options", k]).and_then(Value::as_str);
    if synced || opt("fsync").is_some_and(|v| v != "0") {
        return Kind::Fsync;
    }
    let rw = opt("rw").unwrap_or(name);
    if rw.contains("rand") {
        Kind::Random
    } else {
        Kind::Sequential
    }
}

fn side_measures(ctx: &Ctx, job: &str, side: &Value, kind: Kind, out: &mut Vec<Measure>) {
    if kind == Kind::Random {
        ctx.push(
            out,
            Workload::Disk,
            format!("{job} IOPS"),
            num(side, &["iops"]),
            "IOPS",
            true,
        );
    } else {
        let bw_mib = num(side, &["bw"])
            .map(|kib| kib / 1024.0)
            .or_else(|| num(side, &["bw_bytes"]).map(|b| b / (1024.0 * 1024.0)));
        ctx.push(
            out,
            Workload::Disk,
            format!("{job} bandwidth"),
            bw_mib,
            "MiB/s",
            true,
        );
    }
    for (label, key) in [("p50", "50.000000"), ("p99", "99.000000")] {
        let ns = get(side, &["clat_ns", "percentile"]).and_then(|p| num(p, &[key]));
        ctx.push(
            out,
            Workload::Disk,
            format!("{job} {label} latency"),
            ns.map(|n| n / 1000.0),
            "µs",
            false,
        );
    }
}

fn sync_measures(ctx: &Ctx, job_v: &Value, out: &mut Vec<Measure>) {
    let Some(sync) = job_v.get("sync") else { return };
    if !num(sync, &["total_ios"]).is_some_and(|n| n > 0.0) {
        return;
    }
    let mean = num(sync, &["lat_ns", "mean"]);
    ctx.push(
        out,
        Workload::Disk,
        "fsync() latency mean".to_string(),
        mean.map(|n| n / 1000.0),
        "µs",
        false,
    );
    let p99 = get(sync, &["lat_ns", "percentile"]).and_then(|p| num(p, &["99.000000"]));
    ctx.push(
        out,
        Workload::Disk,
        "fsync() latency p99".to_string(),
        p99.map(|n| n / 1000.0),
        "µs",
        false,
    );
}

#[cfg(test)]
mod tests {
    use crate::parse_file;

    fn find<'a>(ms: &'a [crate::Measure], name: &str) -> &'a crate::Measure {
        ms.iter()
            .find(|m| m.name == name)
            .unwrap_or_else(|| panic!("missing {name}: {ms:?}"))
    }

    #[test]
    fn real_randread() {
        let bytes = include_bytes!("../../../fixtures/bench/fio-randread.json");
        let ms = parse_file("fio-randread.json", bytes).unwrap();
        assert!(ms.iter().all(|m| m.name != "randread bandwidth"));
        let iops = find(&ms, "randread IOPS");
        assert!(iops.value > 1000.0);
        let p50 = find(&ms, "randread p50 latency");
        assert!((p50.value - 2.288).abs() < 1e-9);
        assert_eq!(p50.unit, "µs");
        assert!(!p50.higher_is_better);
        assert!(find(&ms, "randread p99 latency").value >= p50.value);
        assert!(ms
            .iter()
            .all(|m| m.source == "fio-randread.json" && m.workload == crate::Workload::Disk));
        assert!(iops.higher_is_better);
        assert_eq!(ms.len(), 3);
    }

    #[test]
    fn real_seqwrite_uses_write_side() {
        let bytes = include_bytes!("../../../fixtures/bench/fio-seqwrite.json");
        let ms = parse_file("fio-seqwrite.json", bytes).unwrap();
        assert!((find(&ms, "seqwrite bandwidth").value - 6591040.0 / 1024.0).abs() < 1e-6);
        assert!((find(&ms, "seqwrite p99 latency").value - 86.528).abs() < 1e-9);
        assert!(ms.iter().all(|m| m.name != "seqwrite IOPS"));
    }

    #[test]
    fn fsync_job_reports_sync_latency() {
        let json = r#"{"jobs":[{"jobname":"fsync","read":{"io_bytes":0},"write":{"io_bytes":4096,"bw":100,"iops":25.0,
            "clat_ns":{"percentile":{"50.000000":1000,"99.000000":5000}}},
            "sync":{"total_ios":10,"lat_ns":{"mean":2500.0,"percentile":{"99.000000":9000}}}}]}"#;
        let ms = parse_file("fio-fsync.json", json.as_bytes()).unwrap();
        assert_eq!(find(&ms, "fsync() latency mean").value, 2.5);
        assert_eq!(find(&ms, "fsync() latency p99").value, 9.0);
        assert_eq!(find(&ms, "write+fsync pairs/s").value, 25.0);
        assert_eq!(ms.len(), 3);
    }

    #[test]
    fn missing_fields_are_skipped() {
        let ms = parse_file(
            "fio-seqread.json",
            br#"{"jobs":[{"read":{"io_bytes":5,"bw":2048}}]}"#,
        )
        .unwrap();
        assert_eq!(ms.len(), 1);
        assert_eq!(ms[0].value, 2.0);
        assert!(parse_file("fio-seqread.json", br#"{"jobs":"x"}"#)
            .unwrap()
            .is_empty());
        assert!(parse_file("fio-seqread.json", b"[]").unwrap().is_empty());
    }
}
