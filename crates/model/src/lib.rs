use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const BUNDLE_VERSION: u32 = 1;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    #[serde(default)]
    pub synthetic: bool,
    #[serde(default)]
    pub created: String,
    #[serde(default)]
    pub host: HostInfo,
    #[serde(default)]
    pub runsc_version: String,
    #[serde(default)]
    pub docker_version: String,
    #[serde(default)]
    pub commands: BTreeMap<String, String>,
    #[serde(default)]
    pub runs: Vec<String>,
    #[serde(default)]
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostInfo {
    #[serde(default)]
    pub kernel: String,
    #[serde(default)]
    pub arch: String,
    #[serde(default)]
    pub cpu: String,
    #[serde(default)]
    pub cpus: u32,
    #[serde(default)]
    pub memory_mb: u64,
    #[serde(default)]
    pub kvm: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Runtime {
    #[default]
    Runc,
    Runsc,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RunConfig {
    #[serde(default)]
    pub runtime: Runtime,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub flags: BTreeMap<String, String>,
    #[serde(default)]
    pub skipped: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Support {
    Full,
    Partial,
    Unsupported,
    Unknown,
}

impl Support {
    pub fn label(self) -> &'static str {
        match self {
            Support::Full => "Full",
            Support::Partial => "Partial",
            Support::Unsupported => "Unsupported",
            Support::Unknown => "Not listed",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SupportEntry {
    pub name: String,
    pub number: Option<u32>,
    pub support: Support,
    pub note: String,
    pub urls: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct SupportTable {
    pub arch: String,
    pub entries: Vec<SupportEntry>,
}

impl SupportTable {
    pub fn get(&self, name: &str) -> Option<&SupportEntry> {
        if let Some(e) = self.entries.iter().find(|e| e.name == name) {
            return Some(e);
        }
        let alias = match name {
            "fstatat" => "newfstatat",
            "newfstatat" => "fstatat",
            "fadvise64_64" => "fadvise64",
            _ => "",
        };
        if let Some(e) = self.entries.iter().find(|e| !alias.is_empty() && e.name == alias) {
            return Some(e);
        }
        let nr: u32 = name.strip_prefix("sys_")?.parse().ok()?;
        self.entries.iter().find(|e| e.number == Some(nr))
    }

    pub fn support_of(&self, name: &str) -> Support {
        self.get(name).map(|e| e.support).unwrap_or(Support::Unknown)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Errno {
    pub code: u32,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SyscallEvent {
    pub pid: u32,
    pub tid: u32,
    pub comm: String,
    pub name: String,
    pub args: String,
    pub start_ns: Option<u64>,
    pub duration_ns: Option<u64>,
    pub ret: Option<i64>,
    pub errno: Option<Errno>,
    pub complete: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Trace {
    pub events: Vec<SyscallEvent>,
    pub lines: usize,
    pub skipped_lines: usize,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Unsupported {
    pub name: String,
    pub args: String,
    pub url: Option<String>,
    pub time_ns: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct Run {
    pub id: String,
    pub config: RunConfig,
    pub strace: Option<Trace>,
    pub host_strace: Option<Trace>,
    pub unsupported: Vec<Unsupported>,
    pub bench: Vec<(String, Vec<u8>)>,
    pub probe: Option<Vec<u8>>,
    pub pprof: Option<Vec<u8>>,
    pub metrics: Option<String>,
    pub metrics_series: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Bundle {
    pub name: String,
    pub manifest: Manifest,
    pub support: SupportTable,
    pub runs: Vec<Run>,
    pub checkpoint: Option<CheckpointFiles>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct CheckpointFiles {
    pub report: Vec<u8>,
    pub smaps: Option<String>,
}

const ERRNO_NAMES: &[&str] = &[
    "",
    "EPERM",
    "ENOENT",
    "ESRCH",
    "EINTR",
    "EIO",
    "ENXIO",
    "E2BIG",
    "ENOEXEC",
    "EBADF",
    "ECHILD",
    "EAGAIN",
    "ENOMEM",
    "EACCES",
    "EFAULT",
    "ENOTBLK",
    "EBUSY",
    "EEXIST",
    "EXDEV",
    "ENODEV",
    "ENOTDIR",
    "EISDIR",
    "EINVAL",
    "ENFILE",
    "EMFILE",
    "ENOTTY",
    "ETXTBSY",
    "EFBIG",
    "ENOSPC",
    "ESPIPE",
    "EROFS",
    "EMLINK",
    "EPIPE",
    "EDOM",
    "ERANGE",
    "EDEADLK",
    "ENAMETOOLONG",
    "ENOLCK",
    "ENOSYS",
    "ENOTEMPTY",
    "ELOOP",
    "",
    "ENOMSG",
    "EIDRM",
    "ECHRNG",
    "EL2NSYNC",
    "EL3HLT",
    "EL3RST",
    "ELNRNG",
    "EUNATCH",
    "ENOCSI",
    "EL2HLT",
    "EBADE",
    "EBADR",
    "EXFULL",
    "ENOANO",
    "EBADRQC",
    "EBADSLT",
    "",
    "EBFONT",
    "ENOSTR",
    "ENODATA",
    "ETIME",
    "ENOSR",
    "ENONET",
    "ENOPKG",
    "EREMOTE",
    "ENOLINK",
    "EADV",
    "ESRMNT",
    "ECOMM",
    "EPROTO",
    "EMULTIHOP",
    "EDOTDOT",
    "EBADMSG",
    "EOVERFLOW",
    "ENOTUNIQ",
    "EBADFD",
    "EREMCHG",
    "ELIBACC",
    "ELIBBAD",
    "ELIBSCN",
    "ELIBMAX",
    "ELIBEXEC",
    "EILSEQ",
    "ERESTART",
    "ESTRPIPE",
    "EUSERS",
    "ENOTSOCK",
    "EDESTADDRREQ",
    "EMSGSIZE",
    "EPROTOTYPE",
    "ENOPROTOOPT",
    "EPROTONOSUPPORT",
    "ESOCKTNOSUPPORT",
    "EOPNOTSUPP",
    "EPFNOSUPPORT",
    "EAFNOSUPPORT",
    "EADDRINUSE",
    "EADDRNOTAVAIL",
    "ENETDOWN",
    "ENETUNREACH",
    "ENETRESET",
    "ECONNABORTED",
    "ECONNRESET",
    "ENOBUFS",
    "EISCONN",
    "ENOTCONN",
    "ESHUTDOWN",
    "ETOOMANYREFS",
    "ETIMEDOUT",
    "ECONNREFUSED",
    "EHOSTDOWN",
    "EHOSTUNREACH",
    "EALREADY",
    "EINPROGRESS",
    "ESTALE",
    "EUCLEAN",
    "ENOTNAM",
    "ENAVAIL",
    "EISNAM",
    "EREMOTEIO",
    "EDQUOT",
    "ENOMEDIUM",
    "EMEDIUMTYPE",
    "ECANCELED",
    "ENOKEY",
    "EKEYEXPIRED",
    "EKEYREVOKED",
    "EKEYREJECTED",
    "EOWNERDEAD",
    "ENOTRECOVERABLE",
    "ERFKILL",
    "EHWPOISON",
];

pub fn errno_name(code: u32) -> Option<&'static str> {
    match code {
        512 => Some("ERESTARTSYS"),
        513 => Some("ERESTARTNOINTR"),
        514 => Some("ERESTARTNOHAND"),
        516 => Some("ERESTART_RESTARTBLOCK"),
        _ => ERRNO_NAMES.get(code as usize).copied().filter(|s| !s.is_empty()),
    }
}

pub fn errno_code(name: &str) -> Option<u32> {
    ERRNO_NAMES
        .iter()
        .position(|n| !n.is_empty() && *n == name)
        .map(|i| i as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errno_lookup_both_ways() {
        assert_eq!(errno_name(2), Some("ENOENT"));
        assert_eq!(errno_name(38), Some("ENOSYS"));
        assert_eq!(errno_name(95), Some("EOPNOTSUPP"));
        assert_eq!(errno_name(41), None);
        assert_eq!(errno_name(9999), None);
        assert_eq!(errno_code("EAGAIN"), Some(11));
        assert_eq!(errno_code(""), None);
    }

    #[test]
    fn manifest_accepts_minimal_json() {
        let m: Manifest = serde_json::from_str(r#"{"version":1}"#).unwrap();
        assert_eq!(m.version, 1);
        assert!(m.runs.is_empty());
    }

    #[test]
    fn support_lookup_defaults_to_unknown() {
        let t = SupportTable {
            arch: "arm64".into(),
            entries: vec![SupportEntry {
                name: "read".into(),
                number: Some(63),
                support: Support::Full,
                note: String::new(),
                urls: vec![],
            }],
        };
        assert_eq!(t.support_of("read"), Support::Full);
        assert_eq!(t.get("sys_63").unwrap().name, "read");
        assert!(t.get("sys_64").is_none());
        assert!(t.get("sys_x").is_none());
        assert_eq!(t.support_of("nope"), Support::Unknown);
    }
}
