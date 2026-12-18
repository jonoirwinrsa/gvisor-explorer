use std::io::Write;

use prost::Message;

use crate::decode::{decompress, MAX_SAMPLES};
use crate::proto;
use crate::*;

const SYSCALLS_READ: &str = "gvisor.dev/gvisor/pkg/sentry/syscalls/linux.Read";
const VFS_READ: &str = "gvisor.dev/gvisor/pkg/sentry/vfs.(*FileDescription).Read";
const TMPFS_READ: &str = "gvisor.dev/gvisor/pkg/sentry/fsimpl/tmpfs.(*regularFileFD).Read";
const TASK_RUN: &str = "gvisor.dev/gvisor/pkg/sentry/kernel.(*Task).run";
const NANOTIME: &str = "runtime.nanotime";

#[derive(Default)]
struct Builder {
    p: proto::Profile,
}

impl Builder {
    fn new(types: &[(&str, &str)]) -> Self {
        let mut b = Builder::default();
        b.p.string_table.push(Vec::new());
        for (t, u) in types {
            let vt = proto::ValueType {
                r#type: b.s(t),
                unit: b.s(u),
            };
            b.p.sample_type.push(vt);
        }
        b.p.period = 10_000_000;
        b.p.duration_nanos = 5_000_000_000;
        b
    }

    fn cpu() -> Self {
        Self::new(&[("samples", "count"), ("cpu", "nanoseconds")])
    }

    fn s(&mut self, v: &str) -> i64 {
        if let Some(i) = self.p.string_table.iter().position(|x| x == v.as_bytes()) {
            return i as i64;
        }
        self.p.string_table.push(v.as_bytes().to_vec());
        self.p.string_table.len() as i64 - 1
    }

    fn func(&mut self, name: &str) -> u64 {
        let name = self.s(name);
        if let Some(f) = self.p.function.iter().find(|f| f.name == name) {
            return f.id;
        }
        let id = self.p.function.len() as u64 + 1;
        self.p.function.push(proto::Function {
            id,
            name,
            ..Default::default()
        });
        id
    }

    fn loc(&mut self, inner_first: &[&str]) -> u64 {
        let line = inner_first
            .iter()
            .map(|n| proto::Line {
                function_id: self.func(n),
                ..Default::default()
            })
            .collect();
        let id = self.p.location.len() as u64 + 1;
        self.p.location.push(proto::Location {
            id,
            line,
            address: 0x1000 + id,
            ..Default::default()
        });
        id
    }

    fn sample(&mut self, leaf_first: &[&str], cpu: i64) {
        let location_id = leaf_first.iter().map(|n| self.loc(&[n])).collect();
        self.sample_locs(location_id, cpu);
    }

    fn sample_locs(&mut self, location_id: Vec<u64>, cpu: i64) {
        self.p.sample.push(proto::Sample {
            location_id,
            value: vec![cpu / 10_000_000, cpu],
            label: Vec::new(),
        });
    }

    fn raw(&self) -> Vec<u8> {
        self.p.encode_to_vec()
    }

    fn gz(&self) -> Vec<u8> {
        gzip(&self.raw())
    }
}

fn gzip(b: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(b).unwrap();
    e.finish().unwrap()
}

fn child<'a>(f: &'a Frame, name: &str) -> &'a Frame {
    f.children
        .iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("no child {name} under {}", f.name))
}

fn depth(f: &Frame) -> usize {
    1 + f.children.iter().map(depth).max().unwrap_or(0)
}

fn count(f: &Frame) -> usize {
    1 + f.children.iter().map(count).sum::<usize>()
}

fn check_invariants(f: &Frame) {
    let kids: i64 = f.children.iter().map(|c| c.total).sum();
    assert_eq!(f.total, f.self_value + kids, "{}", f.name);
    assert!(f.children.windows(2).all(|w| w[0].total >= w[1].total));
    f.children.iter().for_each(check_invariants);
}

fn sample_profile() -> Builder {
    let mut b = Builder::cpu();
    b.sample(&[TMPFS_READ, VFS_READ, SYSCALLS_READ, TASK_RUN], 30_000_000);
    b.sample(&[VFS_READ, SYSCALLS_READ, TASK_RUN], 10_000_000);
    b.sample(&[NANOTIME, TASK_RUN], 20_000_000);
    b.sample(&[NANOTIME], 10_000_000);
    b
}

#[test]
fn folds_root_to_leaf_and_merges() {
    let p = parse(&sample_profile().gz()).unwrap();
    assert_eq!(p.sample_type, "cpu");
    assert_eq!(p.unit, "nanoseconds");
    assert_eq!(p.period_ns, 10_000_000);
    assert_eq!(p.duration_ns, 5_000_000_000);
    assert_eq!(p.total, 70_000_000);
    assert_eq!(p.root.name, ROOT_NAME);
    assert_eq!(p.root.total, 70_000_000);
    check_invariants(&p.root);

    assert_eq!(p.root.children.len(), 2);
    let task = &p.root.children[0];
    assert_eq!(task.name, TASK_RUN);
    assert_eq!(task.total, 60_000_000);
    assert_eq!(task.subsystem, Subsystem::Kernel);
    assert_eq!(task.package, "gvisor.dev/gvisor/pkg/sentry/kernel");
    let read = &task.children[0];
    assert_eq!(read.name, SYSCALLS_READ);
    assert_eq!((read.total, read.self_value), (40_000_000, 0));
    let vfs = child(read, VFS_READ);
    assert_eq!((vfs.total, vfs.self_value), (40_000_000, 10_000_000));
    let tmpfs = child(vfs, TMPFS_READ);
    assert_eq!((tmpfs.total, tmpfs.self_value), (30_000_000, 30_000_000));
    assert_eq!(tmpfs.subsystem, Subsystem::Fsimpl);
    assert_eq!(child(task, NANOTIME).self_value, 20_000_000);
    let top_nano = child(&p.root, NANOTIME);
    assert_eq!(
        (top_nano.total, top_nano.package.as_str()),
        (10_000_000, "runtime")
    );
}

#[test]
fn inline_lines_expand_outermost_first() {
    let mut b = Builder::cpu();
    let leaf = b.loc(&["pkg.inlinedLeaf", "pkg.middle", "pkg.outer"]);
    let caller = b.loc(&["main.main"]);
    b.sample_locs(vec![leaf, caller], 10);
    let p = parse(&b.gz()).unwrap();
    let names: Vec<&str> = std::iter::successors(p.root.children.first(), |f| f.children.first())
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(names, ["main.main", "pkg.outer", "pkg.middle", "pkg.inlinedLeaf"]);
}

#[test]
fn accepts_uncompressed_input() {
    let b = sample_profile();
    assert_eq!(parse(&b.raw()).unwrap(), parse(&b.gz()).unwrap());
}

#[test]
fn prefers_cpu_sample_type_else_last() {
    let mut b = Builder::new(&[("cpu", "nanoseconds"), ("samples", "count")]);
    let f = b.loc(&["f"]);
    b.p.sample.push(proto::Sample {
        location_id: vec![f],
        value: vec![7, 1],
        label: Vec::new(),
    });
    let p = parse(&b.gz()).unwrap();
    assert_eq!((p.sample_type.as_str(), p.total), ("cpu", 7));

    let mut b = Builder::new(&[("alloc_space", "bytes"), ("inuse_space", "bytes")]);
    let f = b.loc(&["f"]);
    b.p.sample.push(proto::Sample {
        location_id: vec![f],
        value: vec![7, 3],
        label: Vec::new(),
    });
    let p = parse(&b.gz()).unwrap();
    assert_eq!(
        (p.sample_type.as_str(), p.unit.as_str(), p.total),
        ("inuse_space", "bytes", 3)
    );
}

#[test]
fn bad_references_are_skipped() {
    let mut b = Builder::cpu();
    let good = b.loc(&["main.good"]);
    let bad_fn = b.loc(&["main.alsoGood"]);
    b.p.location[bad_fn as usize - 1].line.push(proto::Line {
        function_id: 999,
        ..Default::default()
    });
    b.p.function.push(proto::Function {
        id: 50,
        name: 10_000,
        ..Default::default()
    });
    b.p.function.push(proto::Function {
        id: 51,
        name: -3,
        ..Default::default()
    });
    b.p.location.push(proto::Location {
        id: 77,
        line: vec![
            proto::Line {
                function_id: 50,
                ..Default::default()
            },
            proto::Line {
                function_id: 51,
                ..Default::default()
            },
        ],
        address: 0xdead,
        ..Default::default()
    });
    b.p.location.push(proto::Location {
        id: 78,
        ..Default::default()
    });
    b.sample_locs(vec![good, 12345, bad_fn, 77, 78], 10);
    b.p.sample.push(proto::Sample {
        location_id: vec![good],
        value: vec![1],
        label: Vec::new(),
    });
    b.sample_locs(vec![good], -5);
    b.sample_locs(vec![], 4);
    b.p.sample_type.push(proto::ValueType {
        r#type: 9999,
        unit: -1,
    });
    let p = parse(&b.gz()).unwrap();
    assert_eq!(p.sample_type, "cpu");
    assert_eq!(p.total, 14);
    assert_eq!(p.root.self_value, 4);
    let names: Vec<&str> = std::iter::successors(p.root.children.first(), |f| f.children.first())
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(names, ["0xdead", "main.alsoGood", "main.good"]);
    check_invariants(&p.root);
}

#[test]
fn missing_sample_types_is_an_error() {
    let mut b = Builder::cpu();
    b.p.sample_type.clear();
    assert!(parse(&b.gz()).is_err());
}

#[test]
fn value_overflow_is_an_error() {
    let mut b = Builder::cpu();
    b.sample(&["f"], i64::MAX);
    b.sample(&["f"], i64::MAX);
    assert!(parse(&b.gz()).is_err());
}

#[test]
fn deep_stacks_are_capped() {
    let mut b = Builder::cpu();
    let names: Vec<String> = (0..400).map(|i| format!("pkg.f{i}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    b.sample(&refs, 10);
    let p = parse(&b.gz()).unwrap();
    assert_eq!(depth(&p.root), MAX_DEPTH + 2);
    let mut f = &p.root;
    while let Some(c) = f.children.first() {
        f = c;
    }
    assert_eq!((f.name.as_str(), f.self_value), (OTHER_NAME, 10));
    check_invariants(&p.root);
}

#[test]
fn frame_count_is_capped() {
    let mut b = Builder::cpu();
    let parent = b.loc(&["pkg.parent"]);
    for i in 0..MAX_FRAMES + 1000 {
        let id = 1_000 + i as u64;
        b.p.string_table.push(format!("pkg.f{i}").into_bytes());
        b.p.function.push(proto::Function {
            id,
            name: b.p.string_table.len() as i64 - 1,
            ..Default::default()
        });
        b.p.location.push(proto::Location {
            id,
            line: vec![proto::Line {
                function_id: id,
                ..Default::default()
            }],
            ..Default::default()
        });
        b.sample_locs(vec![id, parent], 1);
    }
    let p = parse(&b.raw()).unwrap();
    assert!(count(&p.root) <= MAX_FRAMES + 1, "{}", count(&p.root));
    assert_eq!(p.total, (MAX_FRAMES + 1000) as i64);
    let other = child(&p.root.children[0], OTHER_NAME);
    assert_eq!(other.self_value, 1002);
    check_invariants(&p.root);
}

#[test]
fn classify_by_package() {
    let cases = [
        (SYSCALLS_READ, Subsystem::Syscalls),
        (VFS_READ, Subsystem::Vfs),
        (TMPFS_READ, Subsystem::Fsimpl),
        (
            "gvisor.dev/gvisor/pkg/sentry/fsimpl/gofer.(*inode).Read",
            Subsystem::Gofer,
        ),
        (
            "gvisor.dev/gvisor/pkg/lisafs.(*Client).SndRcvMessage",
            Subsystem::Gofer,
        ),
        ("gvisor.dev/gvisor/pkg/p9.(*Client).sendRecv", Subsystem::Gofer),
        (
            "gvisor.dev/gvisor/pkg/sentry/fsutil.(*FrameRefSet).IncRefAndAccount",
            Subsystem::Fsimpl,
        ),
        (
            "gvisor.dev/gvisor/pkg/tcpip/transport/tcp.(*Endpoint).Write",
            Subsystem::Netstack,
        ),
        (
            "gvisor.dev/gvisor/pkg/sentry/socket/netstack.(*sock).SendMsg",
            Subsystem::Netstack,
        ),
        (
            "gvisor.dev/gvisor/pkg/buffer.(*Buffer).PullUp",
            Subsystem::Netstack,
        ),
        (
            "gvisor.dev/gvisor/pkg/sentry/platform/systrap.cputicks",
            Subsystem::Platform,
        ),
        ("gvisor.dev/gvisor/pkg/ring0.Halt", Subsystem::Platform),
        (
            "gvisor.dev/gvisor/pkg/hostsyscall.RawSyscall",
            Subsystem::Platform,
        ),
        (
            "gvisor.dev/gvisor/pkg/sentry/mm.(*MemoryManager).HandleUserFault",
            Subsystem::Memory,
        ),
        ("gvisor.dev/gvisor/pkg/safemem.CopySeq", Subsystem::Memory),
        (
            "gvisor.dev/gvisor/pkg/usermem.IOSequence.CopyOutFrom",
            Subsystem::Memory,
        ),
        (TASK_RUN, Subsystem::Kernel),
        ("gvisor.dev/gvisor/pkg/sentry/time.Rdtsc", Subsystem::Kernel),
        (
            "gvisor.dev/gvisor/pkg/abi/linux.(*Stat).MarshalBytes",
            Subsystem::Kernel,
        ),
        ("gvisor.dev/gvisor/pkg/waiter.(*Queue).Notify", Subsystem::Kernel),
        (
            "gvisor.dev/gvisor/pkg/sync.(*CrossGoroutineRWMutex).RUnlock",
            Subsystem::GoRuntime,
        ),
        (NANOTIME, Subsystem::GoRuntime),
        ("runtime/internal/atomic.Load", Subsystem::GoRuntime),
        ("internal/runtime/syscall/linux.Syscall6", Subsystem::GoRuntime),
        ("sync.(*Pool).pin", Subsystem::GoRuntime),
        ("sync/atomic.(*Int64).Add", Subsystem::GoRuntime),
        ("syscall.Syscall6", Subsystem::GoRuntime),
        ("golang.org/x/sys/unix.Getrandom", Subsystem::GoRuntime),
        ("runtimex.foo", Subsystem::Other),
        ("gvisor.dev/gvisor/pkg/tcpipx.foo", Subsystem::Kernel),
        ("gvisor.dev/gvisor/runsc/boot.(*Loader).Run", Subsystem::Other),
        ("bufio.(*Reader).Read", Subsystem::Other),
        ("0x1234", Subsystem::Other),
        ("", Subsystem::Other),
    ];
    for (name, want) in cases {
        assert_eq!(classify(name), want, "{name}");
    }
}

#[test]
fn package_paths() {
    let cases = [
        (TASK_RUN, "gvisor.dev/gvisor/pkg/sentry/kernel"),
        (NANOTIME, "runtime"),
        ("sync/atomic.(*Int64).Add", "sync/atomic"),
        (
            "gvisor.dev/gvisor/pkg/sync.(*Map[gvisor.dev/gvisor/pkg/x.K,go.shape.int]).Load",
            "gvisor.dev/gvisor/pkg/sync",
        ),
        ("pkg.Generic[go.shape.struct { a/b.c }].f", "pkg"),
        ("0x1234", ""),
        ("(other)", ""),
        ("all", ""),
    ];
    for (name, want) in cases {
        assert_eq!(package_of(name), want, "{name}");
    }
}

#[test]
fn subsystem_ids_are_consistent() {
    for (i, s) in Subsystem::ALL.iter().enumerate() {
        assert_eq!(s.index(), i);
        assert!(!s.label().is_empty());
    }
}

#[test]
fn subsystem_and_function_rollups() {
    let mut b = sample_profile();
    b.sample(&["pkg.rec", "pkg.rec", "pkg.rec"], 5);
    let p = parse(&b.gz()).unwrap();
    let totals = subsystem_totals(&p);
    assert_eq!(totals.len(), Subsystem::ALL.len());
    assert_eq!(totals[0], (Subsystem::Fsimpl, 30_000_000));
    assert_eq!(totals[1], (Subsystem::GoRuntime, 30_000_000));
    assert_eq!(totals[2], (Subsystem::Vfs, 10_000_000));
    assert!(totals.windows(2).all(|w| w[0].1 >= w[1].1));
    assert_eq!(totals.iter().map(|t| t.1).sum::<i64>(), p.total);

    let top = top_functions(&p, 3);
    assert_eq!(top.len(), 3);
    assert_eq!(
        top[0],
        (TMPFS_READ.to_owned(), Subsystem::Fsimpl, 30_000_000, 30_000_000)
    );
    assert_eq!(
        top[1],
        (NANOTIME.to_owned(), Subsystem::GoRuntime, 30_000_000, 30_000_000)
    );
    let all = top_functions(&p, usize::MAX);
    let task = all.iter().find(|t| t.0 == TASK_RUN).unwrap();
    assert_eq!((task.2, task.3), (0, 60_000_000));
    let rec = all.iter().find(|t| t.0 == "pkg.rec").unwrap();
    assert_eq!((rec.2, rec.3), (5, 5));
    assert!(all.iter().all(|t| t.0 != ROOT_NAME));
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}

#[test]
fn random_bytes_never_panic() {
    let mut rng = Rng(0x9e3779b97f4a7c15);
    for i in 0..3000 {
        let len = (rng.next() % 512) as usize;
        let mut b = rng.bytes(len);
        if i % 3 == 0 && b.len() >= 2 {
            b[0] = 0x1f;
            b[1] = 0x8b;
        }
        let _ = parse(&b);
    }
}

#[test]
fn every_truncation_never_panics() {
    let b = sample_profile();
    for data in [b.raw(), b.gz()] {
        for n in 0..data.len() {
            let _ = parse(&data[..n]);
        }
    }
}

#[test]
fn byte_mutations_never_panic() {
    let raw = sample_profile().raw();
    let mut rng = Rng(42);
    for i in 0..raw.len() {
        for flip in [0xff, 0x80, 0x01, (rng.next() as u8) | 1] {
            let mut m = raw.clone();
            m[i] ^= flip;
            if let Ok(p) = parse(&m) {
                check_invariants(&p.root);
            }
        }
    }
}

#[test]
fn huge_declared_lengths_are_rejected() {
    let cases: [&[u8]; 4] = [
        &[0x12, 0xff, 0xff, 0xff, 0xff, 0x0f],
        &[0x12, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01],
        &[0x32, 0x80, 0x80, 0x80, 0x80, 0x08, b'a'],
        &[0x12, 0x05, 0x0a, 0xff, 0xff, 0xff, 0x7f],
    ];
    for c in cases {
        assert!(parse(c).is_err(), "{c:?}");
        assert!(parse(&gzip(c)).is_err(), "{c:?}");
    }
}

#[test]
fn too_many_samples_are_rejected() {
    let mut b = Builder::cpu().raw();
    for _ in 0..=MAX_SAMPLES {
        b.extend_from_slice(&[0x12, 0x00]);
    }
    let err = parse(&gzip(&b)).unwrap_err().to_string();
    assert!(err.contains("too many samples"), "{err}");
}

#[test]
fn decompression_is_bounded() {
    let bomb = gzip(&vec![0u8; 1 << 20]);
    assert!(decompress(&bomb, 1 << 20).is_ok());
    assert!(decompress(&bomb, (1 << 20) - 1).is_err());
    assert!(decompress(&[0u8; 100], 99).is_err());
}

#[test]
fn empty_input_is_an_error() {
    assert!(parse(&[]).is_err());
    assert!(parse(&gzip(&[])).is_err());
}
