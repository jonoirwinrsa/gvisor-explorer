mod disk;
mod json;
mod metrics;
mod net;
mod probe;
mod simple;

pub mod help;

pub use metrics::{parse_metrics, rate, Metric, Sample};
pub use probe::{parse_probe, ProbeResult};

pub const MAX_FILE_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Measure {
    pub workload: Workload,
    pub name: String,
    pub value: f64,
    pub unit: String,
    pub higher_is_better: bool,
    pub source: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Workload {
    Syscall,
    Disk,
    Metadata,
    Network,
    Latency,
    Startup,
}

impl Workload {
    pub const ALL: [Workload; 6] = [
        Workload::Syscall,
        Workload::Disk,
        Workload::Metadata,
        Workload::Network,
        Workload::Latency,
        Workload::Startup,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Workload::Syscall => "Syscalls",
            Workload::Disk => "Disk I/O",
            Workload::Metadata => "File metadata",
            Workload::Network => "Network throughput",
            Workload::Latency => "Network latency",
            Workload::Startup => "Startup",
        }
    }
}

pub fn parse_file(file_name: &str, bytes: &[u8]) -> Result<Vec<Measure>, String> {
    let kind = match classify(file_name) {
        Some(kind) => kind,
        None => return Ok(Vec::new()),
    };
    if bytes.len() > MAX_FILE_BYTES {
        return Err(format!(
            "{file_name}: file larger than {} MiB",
            MAX_FILE_BYTES >> 20
        ));
    }
    let root: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| format!("{file_name}: {e}"))?;
    let m = json::Ctx { source: file_name };
    Ok(match kind {
        Kind::Syscall => simple::syscall(&m, &root),
        Kind::Fio(job) => disk::fio(&m, job, &root),
        Kind::Metadata => simple::metadata(&m, &root),
        Kind::Iperf(label) => net::iperf(&m, label, &root),
        Kind::Netlat => simple::netlat(&m, &root),
        Kind::Startup => simple::startup(&m, &root),
    })
}

enum Kind<'a> {
    Syscall,
    Fio(&'a str),
    Metadata,
    Iperf(&'static str),
    Netlat,
    Startup,
}

fn classify(file_name: &str) -> Option<Kind<'_>> {
    match file_name {
        "syscall.json" => Some(Kind::Syscall),
        "metadata.json" => Some(Kind::Metadata),
        "iperf3-host.json" => Some(Kind::Iperf("container to host")),
        "iperf3-c2c.json" => Some(Kind::Iperf("container to container")),
        "netlat.json" => Some(Kind::Netlat),
        "startup.json" => Some(Kind::Startup),
        _ => {
            let job = file_name.strip_prefix("fio-")?.strip_suffix(".json")?;
            (!job.is_empty()).then_some(Kind::Fio(job))
        }
    }
}

pub fn overhead_pct(baseline: f64, value: f64, higher_is_better: bool) -> Option<f64> {
    if !baseline.is_finite() || !value.is_finite() || baseline <= 0.0 {
        return None;
    }
    let ratio = if higher_is_better {
        if value <= 0.0 {
            return None;
        }
        baseline / value
    } else {
        value / baseline
    };
    let pct = (ratio - 1.0) * 100.0;
    pct.is_finite().then_some(pct)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overhead_signs() {
        assert_eq!(overhead_pct(100.0, 150.0, false), Some(50.0));
        assert_eq!(overhead_pct(100.0, 50.0, true), Some(100.0));
        assert_eq!(overhead_pct(100.0, 0.0, true), None);
        assert_eq!(overhead_pct(100.0, 50.0, false), Some(-50.0));
        assert!((overhead_pct(100.0, 200.0, true).unwrap() + 50.0).abs() < 1e-9);
    }

    #[test]
    fn overhead_rejects_bad_baseline() {
        assert_eq!(overhead_pct(0.0, 1.0, false), None);
        assert_eq!(overhead_pct(-1.0, 1.0, false), None);
        assert_eq!(overhead_pct(f64::NAN, 1.0, false), None);
        assert_eq!(overhead_pct(f64::INFINITY, 1.0, true), None);
        assert_eq!(overhead_pct(1.0, f64::NAN, true), None);
        assert_eq!(overhead_pct(f64::MIN_POSITIVE, f64::MAX, false), None);
    }

    #[test]
    fn workload_all_is_sorted_and_labelled() {
        let mut sorted = Workload::ALL;
        sorted.sort();
        assert_eq!(sorted, Workload::ALL);
        assert!(Workload::ALL.iter().all(|w| !w.label().is_empty()));
    }

    #[test]
    fn unknown_file_is_empty() {
        assert_eq!(parse_file("config.json", b"not json").unwrap(), vec![]);
        assert_eq!(parse_file("fio-.json", b"{}").unwrap(), vec![]);
    }

    #[test]
    fn oversized_file_is_error() {
        let big = vec![b' '; MAX_FILE_BYTES + 1];
        assert!(parse_file("syscall.json", &big).is_err());
    }

    #[test]
    fn invalid_json_is_error() {
        assert!(parse_file("netlat.json", b"{").is_err());
    }
}
