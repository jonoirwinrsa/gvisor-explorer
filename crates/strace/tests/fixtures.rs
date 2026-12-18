use std::path::PathBuf;

use gx_strace::{parse_host, parse_runsc, parse_unsupported};

fn fixture(name: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name);
    std::fs::read_to_string(p).unwrap()
}

#[test]
fn real_runsc_strace_log() {
    let t = parse_runsc(&fixture("runsc-strace.log"));
    let complete = t.events.iter().filter(|e| e.complete).count();
    assert!(complete > 150, "complete events: {complete}");
    assert!(t.skipped_lines > 0, "non-strace lines are skipped");
    assert!(!t.truncated);
    let tids: std::collections::BTreeSet<u32> = t.events.iter().map(|e| e.tid).collect();
    assert!(tids.len() >= 4, "{tids:?}");

    let uring = t.events.iter().find(|e| e.name == "io_uring_setup").unwrap();
    assert_eq!(uring.errno.as_ref().unwrap().name, "ENOSYS");
    assert_eq!(uring.duration_ns, Some(375));
    assert!(uring.complete);

    let mi = t
        .events
        .iter()
        .find(|e| e.name == "openat" && e.args.contains("/proc/self/mountinfo"))
        .unwrap();
    assert_eq!(mi.ret, Some(3));
    assert_eq!(mi.duration_ns, Some(33_208));
    assert!(mi.errno.is_none());

    let errnos: std::collections::BTreeSet<&str> = t
        .events
        .iter()
        .filter_map(|e| e.errno.as_ref())
        .map(|e| e.name.as_str())
        .collect();
    for want in ["ENOENT", "ENOSYS", "ENODEV", "ECONNREFUSED"] {
        assert!(errnos.contains(want), "{want} missing from {errnos:?}");
    }
    assert!(t.events.iter().all(|e| e.comm.len() < 64 && !e.name.is_empty()));
}

#[test]
fn real_host_strace_log() {
    let t = parse_host(&fixture("host-strace.log"));
    assert!(t.events.len() > 150, "{}", t.events.len());
    assert!(t.events.iter().any(|e| e.name == "futex"));
    let statx = t.events.iter().find(|e| e.name == "statx" && e.complete).unwrap();
    assert_eq!(statx.duration_ns, Some(41_000));
    assert_eq!(statx.ret, Some(0));
}

#[test]
fn real_unsupported_lines() {
    let u = parse_unsupported(&fixture("runsc-debug-unsupported.log"));
    let names: Vec<&str> = u.iter().map(|x| x.name.as_str()).collect();
    for want in ["rseq", "perf_event_open", "sys_9999"] {
        assert!(names.contains(&want), "{want} missing from {names:?}");
    }
    assert!(!names
        .iter()
        .any(|n| n.contains("nvproxy") || n.contains("Driver")));
    let rseq = u.iter().find(|x| x.name == "rseq").unwrap();
    assert_eq!(rseq.url.as_deref(), Some("https://gvisor.dev/c/linux/arm64/rseq"));
}
