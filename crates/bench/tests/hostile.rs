use gx_bench::{parse_file, parse_metrics, parse_probe};

const FILES: [&str; 11] = [
    "syscall.json",
    "fio-randread.json",
    "fio-seqwrite.json",
    "metadata.json",
    "iperf3-host.json",
    "iperf3-c2c.json",
    "netlat.json",
    "startup.json",
    "fio-fsync.json",
    "probe.json",
    "metrics.txt",
];

fn fixture(name: &str) -> Vec<u8> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/");
    let path = if name == "metrics.txt" {
        format!("{root}{name}")
    } else {
        format!("{root}bench/{name}")
    };
    std::fs::read(&path).unwrap_or_else(|_| b"{}".to_vec())
}

fn run_all(name: &str, bytes: &[u8]) {
    let _ = parse_file(name, bytes);
    let _ = parse_probe(bytes);
    let _ = parse_metrics(&String::from_utf8_lossy(bytes));
}

#[test]
fn every_truncation_of_every_fixture() {
    for name in FILES {
        let bytes = fixture(name);
        for len in 0..=bytes.len().min(7000) {
            run_all(name, &bytes[..len]);
        }
    }
}

#[test]
fn random_bytes() {
    let mut state = 0x9e3779b97f4a7c15u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for round in 0..300 {
        let len = (next() % 2048) as usize;
        let bytes: Vec<u8> = (0..len).map(|_| next() as u8).collect();
        for name in FILES {
            run_all(if round % 2 == 0 { name } else { "x" }, &bytes);
        }
    }
}

#[test]
fn deeply_nested_json() {
    for depth in [10, 200, 100_000] {
        let arr = format!("{}{}", "[".repeat(depth), "]".repeat(depth));
        let obj = format!("{}1{}", r#"{"a":"#.repeat(depth), "}".repeat(depth));
        for name in FILES {
            run_all(name, arr.as_bytes());
            run_all(name, obj.as_bytes());
        }
    }
}

#[test]
fn huge_and_odd_numbers() {
    let cases = [
        r#"{"results":[{"name":"a","ns_per_call":1e999}]}"#,
        r#"{"results":[{"name":"a","ns_per_call":-1e308},{"name":"b","ns_per_call":1.7976931348623157e308}]}"#,
        r#"{"files":1e308,"create_s":1e-320,"stat_s":5e-324,"delete_s":0}"#,
        r#"{"samples_ms":[1e308,1e308,-1e308,18446744073709551616]}"#,
        r#"{"jobs":[{"read":{"io_bytes":1e999,"bw":1e308,"iops":-0.0,"clat_ns":{"percentile":{"50.000000":1e400}}}}]}"#,
        r#"{"end":{"sum_received":{"bits_per_second":1e308}}}"#,
        r#"{"p50_us":18446744073709551615,"p99_us":-1,"mean_us":null}"#,
    ];
    for case in cases {
        for name in FILES {
            if let Ok(ms) = parse_file(name, case.as_bytes()) {
                assert!(ms.iter().all(|m| m.value.is_finite()), "{name}: {case}");
            }
        }
    }
}

#[test]
fn huge_metrics_text() {
    let line = format!("m{{a=\"{}\"}} 1\n", "\\".repeat(200_000));
    let _ = parse_metrics(&line);
    let _ = parse_metrics(&"{".repeat(1_000_000));
    let _ = parse_metrics(&"# HELP ".repeat(100_000));
}
