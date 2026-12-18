use std::collections::BTreeMap;

use gx_model::{Support, SupportTable, SyscallEvent, Unsupported};

#[derive(Debug, Clone, PartialEq)]
pub struct ProbeRow {
    pub name: String,
    pub category: String,
    pub ok: bool,
    pub errno: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    UnsupportedLog,
    Strace,
    Probe,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::UnsupportedLog => "debug log",
            Source::Strace => "strace",
            Source::Probe => "probe",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlockedItem {
    pub name: String,
    pub category: String,
    pub sources: Vec<Source>,
    pub count: u64,
    pub errnos: Vec<String>,
    pub support: Support,
    pub url: Option<String>,
    pub detail: String,
    pub baseline: Option<ProbeRow>,
}

impl BlockedItem {
    pub fn differs_from_baseline(&self) -> Option<bool> {
        self.baseline.as_ref().map(|b| b.ok)
    }
}

const TELLING: &[&str] = &[
    "ENOSYS",
    "EOPNOTSUPP",
    "ENODEV",
    "EPERM",
    "EACCES",
    "ENOTSUP",
    "EPROTONOSUPPORT",
    "EAFNOSUPPORT",
];

fn strace_blocked(e: &SyscallEvent, support: Support) -> bool {
    let Some(err) = &e.errno else { return false };
    TELLING.contains(&err.name.as_str())
        || (err.name == "EINVAL" && support == Support::Partial)
        || support == Support::Unsupported
}

fn entry<'a>(
    by: &'a mut BTreeMap<String, BlockedItem>,
    table: &SupportTable,
    name: &str,
    category: &str,
) -> &'a mut BlockedItem {
    by.entry(name.to_string()).or_insert_with(|| {
        let support = if category == "syscall" {
            table.support_of(name)
        } else {
            Support::Unknown
        };
        BlockedItem {
            name: name.to_string(),
            category: category.to_string(),
            sources: Vec::new(),
            count: 0,
            errnos: Vec::new(),
            support,
            url: None,
            detail: String::new(),
            baseline: None,
        }
    })
}

pub fn blocked_items(
    events: &[SyscallEvent],
    unsupported: &[Unsupported],
    table: &SupportTable,
    probe: &[ProbeRow],
    baseline: &[ProbeRow],
) -> Vec<BlockedItem> {
    let mut by: BTreeMap<String, BlockedItem> = BTreeMap::new();
    let add_src = |it: &mut BlockedItem, s: Source| {
        if !it.sources.contains(&s) {
            it.sources.push(s);
            it.sources.sort();
        }
    };
    let add_errno = |it: &mut BlockedItem, e: &str| {
        if !it.errnos.iter().any(|x| x == e) {
            it.errnos.push(e.to_string());
        }
    };
    for u in unsupported {
        let it = entry(&mut by, table, &u.name, "syscall");
        add_src(it, Source::UnsupportedLog);
        if it.url.is_none() {
            it.url = u.url.clone();
        }
    }
    for e in events {
        let support = table.support_of(&e.name);
        if !strace_blocked(e, support) {
            continue;
        }
        let it = entry(&mut by, table, &e.name, "syscall");
        add_src(it, Source::Strace);
        it.count += 1;
        if let Some(err) = &e.errno {
            add_errno(it, &err.name);
        }
        if it.detail.is_empty() {
            it.detail = format!("{}({})", e.name, e.args);
        }
    }
    for p in probe.iter().filter(|p| !p.ok) {
        let it = entry(&mut by, table, &p.name, &p.category);
        add_src(it, Source::Probe);
        if let Some(e) = &p.errno {
            add_errno(it, e);
        }
        if !p.detail.is_empty() {
            it.detail = p.detail.clone();
        }
        it.baseline = baseline.iter().find(|b| b.name == p.name).cloned();
    }
    let mut out: Vec<BlockedItem> = by.into_values().collect();
    out.sort_by(|a, b| {
        b.sources
            .len()
            .cmp(&a.sources.len())
            .then_with(|| b.count.cmp(&a.count))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_model::{Errno, SupportEntry};

    fn table() -> SupportTable {
        let e = |name: &str, number, support| SupportEntry {
            name: name.into(),
            number: Some(number),
            support,
            note: String::new(),
            urls: vec![],
        };
        SupportTable {
            arch: "arm64".into(),
            entries: vec![
                e("openat", 56, Support::Full),
                e("perf_event_open", 241, Support::Unsupported),
                e("ioctl", 29, Support::Partial),
                e("io_uring_setup", 425, Support::Partial),
            ],
        }
    }

    fn ev(name: &str, errno: Option<(u32, &str)>) -> SyscallEvent {
        SyscallEvent {
            name: name.into(),
            args: "0x0".into(),
            errno: errno.map(|(code, n)| Errno { code, name: n.into() }),
            complete: true,
            ..Default::default()
        }
    }

    fn probe(name: &str, ok: bool, errno: Option<&str>) -> ProbeRow {
        ProbeRow {
            name: name.into(),
            category: "syscall".into(),
            ok,
            errno: errno.map(str::to_string),
            detail: String::new(),
        }
    }

    #[test]
    fn merges_sources_and_ignores_ordinary_errors() {
        let events = vec![
            ev("openat", Some((2, "ENOENT"))),
            ev("perf_event_open", Some((19, "ENODEV"))),
            ev("io_uring_setup", Some((38, "ENOSYS"))),
            ev("ioctl", Some((22, "EINVAL"))),
            ev("ioctl", Some((25, "ENOTTY"))),
            ev("openat", None),
        ];
        let unsupported = vec![Unsupported {
            name: "perf_event_open".into(),
            args: String::new(),
            url: Some("https://gvisor.dev/c/linux/arm64/perf_event_open".into()),
            time_ns: None,
        }];
        let probes = vec![
            probe("perf_event_open", false, Some("ENODEV")),
            probe("getpid", true, None),
        ];
        let baseline = vec![probe("perf_event_open", true, None)];
        let items = blocked_items(&events, &unsupported, &table(), &probes, &baseline);
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["perf_event_open", "io_uring_setup", "ioctl"]);
        let perf = &items[0];
        assert_eq!(
            perf.sources,
            vec![Source::UnsupportedLog, Source::Strace, Source::Probe]
        );
        assert_eq!(perf.support, Support::Unsupported);
        assert_eq!(perf.errnos, vec!["ENODEV"]);
        assert_eq!(perf.differs_from_baseline(), Some(true));
        assert!(perf.url.is_some());
        assert_eq!(items[2].count, 1);
    }

    #[test]
    fn probe_only_items_keep_their_category() {
        let mut p = probe("AF_PACKET raw socket", false, Some("EAFNOSUPPORT"));
        p.category = "socket".into();
        let items = blocked_items(&[], &[], &table(), &[p], &[]);
        assert_eq!(items[0].category, "socket");
        assert_eq!(items[0].support, Support::Unknown);
        assert_eq!(items[0].differs_from_baseline(), None);
    }
}
