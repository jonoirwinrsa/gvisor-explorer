pub mod blocked;
pub mod host;

use std::collections::{BTreeMap, HashMap, HashSet};

use gx_model::{Support, SupportTable, SyscallEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Family {
    File,
    Network,
    Memory,
    Process,
    Sync,
    Time,
    Signal,
    Poll,
    Ipc,
    Other,
}

impl Family {
    pub const ALL: [Family; 10] = [
        Family::File,
        Family::Network,
        Family::Memory,
        Family::Process,
        Family::Sync,
        Family::Time,
        Family::Signal,
        Family::Poll,
        Family::Ipc,
        Family::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Family::File => "File & I/O",
            Family::Network => "Network",
            Family::Memory => "Memory",
            Family::Process => "Process & threads",
            Family::Sync => "Futex & sync",
            Family::Time => "Time",
            Family::Signal => "Signals",
            Family::Poll => "Polling",
            Family::Ipc => "IPC",
            Family::Other => "Other",
        }
    }

    pub fn index(self) -> usize {
        Family::ALL.iter().position(|f| *f == self).unwrap_or(0)
    }
}

pub fn family(name: &str) -> Family {
    const NET: &[&str] = &[
        "socket",
        "socketpair",
        "bind",
        "listen",
        "accept",
        "accept4",
        "connect",
        "getsockname",
        "getpeername",
        "sendto",
        "recvfrom",
        "sendmsg",
        "recvmsg",
        "sendmmsg",
        "recvmmsg",
        "shutdown",
        "setsockopt",
        "getsockopt",
    ];
    const MEM: &[&str] = &[
        "mmap",
        "munmap",
        "mprotect",
        "brk",
        "mremap",
        "madvise",
        "mlock",
        "munlock",
        "mlockall",
        "munlockall",
        "mincore",
        "msync",
        "membarrier",
        "memfd_create",
        "pkey_mprotect",
        "mbind",
        "get_mempolicy",
        "set_mempolicy",
    ];
    const PROC: &[&str] = &[
        "clone",
        "clone3",
        "fork",
        "vfork",
        "execve",
        "execveat",
        "exit",
        "exit_group",
        "wait4",
        "waitid",
        "getpid",
        "getppid",
        "gettid",
        "getuid",
        "geteuid",
        "getgid",
        "getegid",
        "setuid",
        "setgid",
        "getresuid",
        "getresgid",
        "setresuid",
        "setresgid",
        "getgroups",
        "setgroups",
        "prctl",
        "arch_prctl",
        "set_tid_address",
        "set_robust_list",
        "get_robust_list",
        "rseq",
        "sched_yield",
        "sched_getaffinity",
        "sched_setaffinity",
        "getrlimit",
        "setrlimit",
        "prlimit64",
        "getrusage",
        "uname",
        "capget",
        "capset",
        "setsid",
        "getsid",
        "setpgid",
        "getpgid",
        "getpgrp",
        "unshare",
        "setns",
        "personality",
        "getcpu",
        "getpriority",
        "setpriority",
        "sysinfo",
        "seccomp",
        "ptrace",
        "sched_getparam",
        "sched_setscheduler",
        "sched_getscheduler",
        "umask",
        "chroot",
        "pivot_root",
    ];
    const SYNC: &[&str] = &["futex", "futex_waitv", "get_robust_list"];
    const TIME: &[&str] = &[
        "clock_gettime",
        "clock_getres",
        "clock_nanosleep",
        "nanosleep",
        "gettimeofday",
        "time",
        "settimeofday",
        "clock_settime",
        "timer_create",
        "timer_settime",
        "timer_gettime",
        "timer_delete",
        "timerfd_create",
        "timerfd_settime",
        "timerfd_gettime",
        "getitimer",
        "setitimer",
        "alarm",
        "times",
    ];
    const SIG: &[&str] = &[
        "rt_sigaction",
        "rt_sigprocmask",
        "rt_sigreturn",
        "rt_sigsuspend",
        "rt_sigpending",
        "rt_sigtimedwait",
        "rt_sigqueueinfo",
        "rt_tgsigqueueinfo",
        "sigaltstack",
        "kill",
        "tkill",
        "tgkill",
        "signalfd",
        "signalfd4",
        "pause",
    ];
    const POLL: &[&str] = &[
        "poll",
        "ppoll",
        "select",
        "pselect6",
        "epoll_create",
        "epoll_create1",
        "epoll_ctl",
        "epoll_wait",
        "epoll_pwait",
        "epoll_pwait2",
        "eventfd",
        "eventfd2",
        "io_uring_setup",
        "io_uring_enter",
        "io_uring_register",
        "inotify_init",
        "inotify_init1",
        "inotify_add_watch",
        "inotify_rm_watch",
    ];
    const IPC: &[&str] = &[
        "pipe",
        "pipe2",
        "msgget",
        "msgsnd",
        "msgrcv",
        "msgctl",
        "semget",
        "semop",
        "semctl",
        "semtimedop",
        "shmget",
        "shmat",
        "shmdt",
        "shmctl",
        "mq_open",
        "mq_unlink",
        "mq_timedsend",
        "mq_timedreceive",
    ];
    let has = |list: &[&str]| list.contains(&name);
    if has(SYNC) {
        Family::Sync
    } else if has(NET) {
        Family::Network
    } else if has(MEM) {
        Family::Memory
    } else if has(PROC) {
        Family::Process
    } else if has(TIME) {
        Family::Time
    } else if has(SIG) {
        Family::Signal
    } else if has(POLL) {
        Family::Poll
    } else if has(IPC) {
        Family::Ipc
    } else if is_file(name) {
        Family::File
    } else {
        Family::Other
    }
}

fn is_file(name: &str) -> bool {
    const FILE: &[&str] = &[
        "read",
        "write",
        "pread64",
        "pwrite64",
        "readv",
        "writev",
        "preadv",
        "pwritev",
        "preadv2",
        "pwritev2",
        "open",
        "openat",
        "openat2",
        "close",
        "close_range",
        "creat",
        "lseek",
        "dup",
        "dup2",
        "dup3",
        "fcntl",
        "ioctl",
        "flock",
        "fsync",
        "fdatasync",
        "sync",
        "syncfs",
        "sync_file_range",
        "truncate",
        "ftruncate",
        "fallocate",
        "getdents",
        "getdents64",
        "getcwd",
        "chdir",
        "fchdir",
        "rename",
        "renameat",
        "renameat2",
        "mkdir",
        "mkdirat",
        "rmdir",
        "link",
        "linkat",
        "unlink",
        "unlinkat",
        "symlink",
        "symlinkat",
        "readlink",
        "readlinkat",
        "chmod",
        "fchmod",
        "fchmodat",
        "fchmodat2",
        "chown",
        "fchown",
        "lchown",
        "fchownat",
        "utime",
        "utimes",
        "utimensat",
        "futimesat",
        "access",
        "faccessat",
        "faccessat2",
        "mknod",
        "mknodat",
        "statfs",
        "fstatfs",
        "sendfile",
        "splice",
        "tee",
        "vmsplice",
        "copy_file_range",
        "fadvise64",
        "readahead",
        "mount",
        "umount2",
        "getrandom",
        "name_to_handle_at",
        "open_by_handle_at",
        "fanotify_init",
        "fanotify_mark",
    ];
    FILE.contains(&name) || name.contains("stat") || name.contains("xattr")
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    pub tid: Option<u32>,
    pub errno: Option<String>,
    pub problems_only: bool,
}

impl Filter {
    pub fn is_active(&self) -> bool {
        self.tid.is_some() || self.errno.is_some() || self.problems_only
    }
}

pub fn is_problem(support: Support) -> bool {
    matches!(support, Support::Partial | Support::Unsupported)
}

pub fn matches(e: &SyscallEvent, f: &Filter, table: &SupportTable) -> bool {
    if f.tid.is_some_and(|t| t != e.tid) {
        return false;
    }
    if let Some(want) = &f.errno {
        if e.errno.as_ref().map(|x| &x.name) != Some(want) {
            return false;
        }
    }
    if f.problems_only && !is_problem(table.support_of(&e.name)) {
        return false;
    }
    true
}

#[derive(Debug, Clone, PartialEq)]
pub struct SyscallStat {
    pub name: String,
    pub family: Family,
    pub support: Support,
    pub count: u64,
    pub errors: u64,
    pub total_ns: u64,
    pub max_ns: u64,
    pub timed: u64,
    pub threads: u64,
    pub errnos: Vec<(String, u64)>,
}

impl SyscallStat {
    pub fn mean_ns(&self) -> u64 {
        self.total_ns.checked_div(self.timed).unwrap_or(0)
    }
}

pub fn syscall_stats(events: &[SyscallEvent], filter: &Filter, table: &SupportTable) -> Vec<SyscallStat> {
    struct Acc {
        count: u64,
        errors: u64,
        total_ns: u64,
        max_ns: u64,
        timed: u64,
        threads: HashSet<u32>,
        errnos: BTreeMap<String, u64>,
    }
    let mut by: HashMap<&str, Acc> = HashMap::new();
    for e in events.iter().filter(|e| matches(e, filter, table)) {
        let a = by.entry(e.name.as_str()).or_insert_with(|| Acc {
            count: 0,
            errors: 0,
            total_ns: 0,
            max_ns: 0,
            timed: 0,
            threads: HashSet::new(),
            errnos: BTreeMap::new(),
        });
        a.count += 1;
        a.threads.insert(e.tid);
        if let Some(d) = e.duration_ns {
            a.total_ns = a.total_ns.saturating_add(d);
            a.max_ns = a.max_ns.max(d);
            a.timed += 1;
        }
        if let Some(err) = &e.errno {
            a.errors += 1;
            *a.errnos.entry(err.name.clone()).or_default() += 1;
        }
    }
    let mut out: Vec<SyscallStat> = by
        .into_iter()
        .map(|(name, a)| {
            let mut errnos: Vec<(String, u64)> = a.errnos.into_iter().collect();
            errnos.sort_by(|x, y| y.1.cmp(&x.1).then_with(|| x.0.cmp(&y.0)));
            SyscallStat {
                name: name.to_string(),
                family: family(name),
                support: table.support_of(name),
                count: a.count,
                errors: a.errors,
                total_ns: a.total_ns,
                max_ns: a.max_ns,
                timed: a.timed,
                threads: a.threads.len() as u64,
                errnos,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.total_ns
            .cmp(&a.total_ns)
            .then_with(|| b.count.cmp(&a.count))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct ThreadStat {
    pub tid: u32,
    pub pid: u32,
    pub comm: String,
    pub count: u64,
    pub total_ns: u64,
    pub first_ns: Option<u64>,
    pub last_ns: Option<u64>,
}

pub fn thread_stats(events: &[SyscallEvent]) -> Vec<ThreadStat> {
    let mut by: BTreeMap<u32, ThreadStat> = BTreeMap::new();
    for e in events {
        let t = by.entry(e.tid).or_insert_with(|| ThreadStat {
            tid: e.tid,
            pid: e.pid,
            comm: e.comm.clone(),
            count: 0,
            total_ns: 0,
            first_ns: None,
            last_ns: None,
        });
        t.count += 1;
        t.total_ns = t.total_ns.saturating_add(e.duration_ns.unwrap_or(0));
        if let Some(s) = e.start_ns {
            let end = s.saturating_add(e.duration_ns.unwrap_or(0));
            t.first_ns = Some(t.first_ns.map_or(s, |f| f.min(s)));
            t.last_ns = Some(t.last_ns.map_or(end, |l| l.max(end)));
        }
    }
    by.into_values().collect()
}

pub fn errno_counts(events: &[SyscallEvent]) -> Vec<(String, u64)> {
    let mut by: BTreeMap<&str, u64> = BTreeMap::new();
    for e in events {
        if let Some(err) = &e.errno {
            *by.entry(err.name.as_str()).or_default() += 1;
        }
    }
    let mut out: Vec<(String, u64)> = by.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct FamilyTotal {
    pub family: Family,
    pub total_ns: u64,
    pub count: u64,
    pub syscalls: Vec<(String, u64)>,
}

pub fn family_totals(stats: &[SyscallStat]) -> Vec<FamilyTotal> {
    let mut by: BTreeMap<Family, FamilyTotal> = BTreeMap::new();
    for s in stats {
        let f = by.entry(s.family).or_insert_with(|| FamilyTotal {
            family: s.family,
            total_ns: 0,
            count: 0,
            syscalls: Vec::new(),
        });
        f.total_ns = f.total_ns.saturating_add(s.total_ns);
        f.count += s.count;
        f.syscalls.push((s.name.clone(), s.total_ns));
    }
    let mut out: Vec<FamilyTotal> = by.into_values().collect();
    for f in &mut out {
        f.syscalls
            .sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    }
    out.sort_by(|a, b| b.total_ns.cmp(&a.total_ns).then_with(|| a.family.cmp(&b.family)));
    out
}

pub fn time_span(events: &[SyscallEvent]) -> Option<(u64, u64)> {
    let mut lo = u64::MAX;
    let mut hi = 0u64;
    for e in events {
        if let Some(s) = e.start_ns {
            lo = lo.min(s);
            hi = hi.max(s.saturating_add(e.duration_ns.unwrap_or(0)));
        }
    }
    (lo <= hi).then_some((lo, hi))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_model::{Errno, SupportEntry};

    fn ev(tid: u32, name: &str, start: u64, dur: u64, errno: Option<(u32, &str)>) -> SyscallEvent {
        SyscallEvent {
            pid: 1,
            tid,
            comm: "app".into(),
            name: name.into(),
            start_ns: Some(start),
            duration_ns: Some(dur),
            errno: errno.map(|(code, n)| Errno { code, name: n.into() }),
            complete: true,
            ..Default::default()
        }
    }

    fn table() -> SupportTable {
        let e = |name: &str, support| SupportEntry {
            name: name.into(),
            number: None,
            support,
            note: String::new(),
            urls: vec![],
        };
        SupportTable {
            arch: "arm64".into(),
            entries: vec![
                e("openat", Support::Full),
                e("ioctl", Support::Partial),
                e("io_uring_setup", Support::Unsupported),
            ],
        }
    }

    fn sample() -> Vec<SyscallEvent> {
        vec![
            ev(1, "openat", 0, 100, None),
            ev(1, "openat", 200, 300, Some((2, "ENOENT"))),
            ev(2, "openat", 250, 50, Some((2, "ENOENT"))),
            ev(2, "ioctl", 400, 10, Some((25, "ENOTTY"))),
            ev(2, "io_uring_setup", 500, 5, Some((38, "ENOSYS"))),
            ev(1, "futex", 600, 1000, None),
        ]
    }

    #[test]
    fn aggregates_by_syscall_sorted_by_total_time() {
        let s = syscall_stats(&sample(), &Filter::default(), &table());
        let names: Vec<&str> = s.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["futex", "openat", "ioctl", "io_uring_setup"]);
        let open = &s[1];
        assert_eq!(open.count, 3);
        assert_eq!(open.errors, 2);
        assert_eq!(open.total_ns, 450);
        assert_eq!(open.mean_ns(), 150);
        assert_eq!(open.max_ns, 300);
        assert_eq!(open.threads, 2);
        assert_eq!(open.errnos, vec![("ENOENT".to_string(), 2)]);
        assert_eq!(open.support, Support::Full);
        assert_eq!(s[0].support, Support::Unknown);
    }

    #[test]
    fn filters_by_thread_errno_and_problems() {
        let t = table();
        let by_tid = syscall_stats(
            &sample(),
            &Filter {
                tid: Some(2),
                ..Default::default()
            },
            &t,
        );
        assert_eq!(by_tid.iter().map(|s| s.count).sum::<u64>(), 3);
        let by_errno = syscall_stats(
            &sample(),
            &Filter {
                errno: Some("ENOENT".into()),
                ..Default::default()
            },
            &t,
        );
        assert_eq!(by_errno.len(), 1);
        assert_eq!(by_errno[0].count, 2);
        let problems = syscall_stats(
            &sample(),
            &Filter {
                problems_only: true,
                ..Default::default()
            },
            &t,
        );
        let names: Vec<&str> = problems.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["ioctl", "io_uring_setup"]);
    }

    #[test]
    fn untimed_events_do_not_skew_mean() {
        let mut e = sample();
        e.push(SyscallEvent {
            tid: 1,
            name: "openat".into(),
            ..Default::default()
        });
        let s = syscall_stats(&e, &Filter::default(), &table());
        let open = s.iter().find(|x| x.name == "openat").unwrap();
        assert_eq!(open.count, 4);
        assert_eq!(open.mean_ns(), 150);
    }

    #[test]
    fn threads_and_span() {
        let t = thread_stats(&sample());
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].tid, 1);
        assert_eq!(t[0].count, 3);
        assert_eq!(t[0].first_ns, Some(0));
        assert_eq!(t[0].last_ns, Some(1600));
        assert_eq!(time_span(&sample()), Some((0, 1600)));
        assert_eq!(time_span(&[]), None);
    }

    #[test]
    fn errnos_and_families() {
        assert_eq!(
            errno_counts(&sample()),
            vec![
                ("ENOENT".to_string(), 2),
                ("ENOSYS".to_string(), 1),
                ("ENOTTY".to_string(), 1)
            ]
        );
        assert_eq!(family("newfstatat"), Family::File);
        assert_eq!(family("futex"), Family::Sync);
        assert_eq!(family("recvmsg"), Family::Network);
        assert_eq!(family("whatever"), Family::Other);
        let s = syscall_stats(&sample(), &Filter::default(), &table());
        let f = family_totals(&s);
        assert_eq!(f[0].family, Family::Sync);
        assert_eq!(f[1].family, Family::File);
        assert_eq!(f[1].total_ns, 460);
        assert_eq!(f[1].syscalls[0].0, "openat");
    }
}
