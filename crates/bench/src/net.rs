use serde_json::Value;

use crate::json::{num, Ctx};
use crate::{Measure, Workload};

pub fn iperf(ctx: &Ctx, label: &str, root: &Value) -> Vec<Measure> {
    let bps = num(root, &["end", "sum_received", "bits_per_second"])
        .or_else(|| num(root, &["end", "sum_sent", "bits_per_second"]));
    let mut out = Vec::new();
    ctx.push(
        &mut out,
        Workload::Network,
        format!("throughput {label}"),
        bps.map(|b| b / 1e9),
        "Gbit/s",
        true,
    );
    out
}

#[cfg(test)]
mod tests {
    use crate::parse_file;

    #[test]
    fn real_c2c() {
        let bytes = include_bytes!("../../../fixtures/bench/iperf3-c2c.json");
        let ms = parse_file("iperf3-c2c.json", bytes).unwrap();
        assert_eq!(ms.len(), 1);
        assert_eq!(ms[0].name, "throughput container to container");
        assert_eq!(ms[0].unit, "Gbit/s");
        assert!((ms[0].value - 90.098187113).abs() < 1e-6);
    }

    #[test]
    fn real_host() {
        let bytes = include_bytes!("../../../fixtures/bench/iperf3-host.json");
        let ms = parse_file("iperf3-host.json", bytes).unwrap();
        assert_eq!(ms[0].name, "throughput container to host");
        assert!(ms[0].value > 0.0);
    }

    #[test]
    fn falls_back_to_sum_sent() {
        let ms = parse_file(
            "iperf3-host.json",
            br#"{"end":{"sum_sent":{"bits_per_second":2e9}}}"#,
        )
        .unwrap();
        assert_eq!(ms[0].value, 2.0);
    }

    #[test]
    fn error_output_is_empty() {
        assert!(
            parse_file("iperf3-host.json", br#"{"error":"unable to connect"}"#)
                .unwrap()
                .is_empty()
        );
    }
}
