use std::path::PathBuf;

use gx_pprof::{parse, subsystem_totals, top_functions, Frame, Subsystem};

fn fixture(name: &str) -> Vec<u8> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name);
    std::fs::read(p).unwrap()
}

fn check(f: &Frame) {
    let kids: i64 = f.children.iter().map(|c| c.total).sum();
    assert_eq!(f.total, f.self_value + kids, "{}", f.name);
    assert!(f.children.windows(2).all(|w| w[0].total >= w[1].total));
    f.children.iter().for_each(check);
}

#[test]
fn real_runsc_cpu_profile() {
    let p = parse(&fixture("cpu-runsc.pprof")).unwrap();
    assert_eq!(p.sample_type, "cpu");
    assert_eq!(p.unit, "nanoseconds");
    assert_eq!(p.period_ns, 10_000_000);
    assert!(
        (5_000_000_000..5_100_000_000).contains(&p.duration_ns),
        "{}",
        p.duration_ns
    );
    assert_eq!(p.total, 4_920_000_000);
    assert_eq!(p.root.total, p.total);
    check(&p.root);

    let totals = subsystem_totals(&p);
    assert_eq!(totals.iter().map(|t| t.1).sum::<i64>(), p.total);
    let get = |s: Subsystem| totals.iter().find(|t| t.0 == s).unwrap().1;
    for s in [
        Subsystem::Syscalls,
        Subsystem::Vfs,
        Subsystem::Fsimpl,
        Subsystem::Netstack,
        Subsystem::Platform,
        Subsystem::Memory,
        Subsystem::Kernel,
        Subsystem::GoRuntime,
    ] {
        assert!(get(s) > 0, "{s:?} has no self time: {totals:?}");
    }
    assert!(get(Subsystem::Other) < p.total / 20, "{totals:?}");

    let top = top_functions(&p, 10);
    assert_eq!(top[0].0, "gvisor.dev/gvisor/pkg/sentry/platform/systrap.cputicks");
    assert_eq!((top[0].1, top[0].2), (Subsystem::Platform, 680_000_000));
    let all = top_functions(&p, usize::MAX);
    let syscall = all
        .iter()
        .find(|t| t.0 == "gvisor.dev/gvisor/pkg/sentry/kernel.(*Task).doSyscall")
        .unwrap();
    assert_eq!((syscall.2, syscall.3), (20_000_000, 1_820_000_000));
}
