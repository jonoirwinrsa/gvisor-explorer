use std::collections::HashMap;

use anyhow::{bail, Context, Result};

mod decode;
mod proto;
#[cfg(test)]
mod tests;

pub const MAX_DEPTH: usize = 128;
pub const MAX_FRAMES: usize = 200_000;
pub const ROOT_NAME: &str = "all";
pub const OTHER_NAME: &str = "(other)";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub sample_type: String,
    pub unit: String,
    pub period_ns: i64,
    pub duration_ns: i64,
    pub total: i64,
    pub root: Frame,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub name: String,
    pub package: String,
    pub subsystem: Subsystem,
    pub self_value: i64,
    pub total: i64,
    pub children: Vec<Frame>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Subsystem {
    Syscalls,
    Vfs,
    Fsimpl,
    Gofer,
    Netstack,
    Platform,
    Memory,
    Kernel,
    GoRuntime,
    Other,
}

impl Subsystem {
    pub const ALL: [Subsystem; 10] = [
        Subsystem::Syscalls,
        Subsystem::Vfs,
        Subsystem::Fsimpl,
        Subsystem::Gofer,
        Subsystem::Netstack,
        Subsystem::Platform,
        Subsystem::Memory,
        Subsystem::Kernel,
        Subsystem::GoRuntime,
        Subsystem::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Subsystem::Syscalls => "syscalls",
            Subsystem::Vfs => "VFS",
            Subsystem::Fsimpl => "filesystems",
            Subsystem::Gofer => "gofer",
            Subsystem::Netstack => "netstack",
            Subsystem::Platform => "platform",
            Subsystem::Memory => "memory",
            Subsystem::Kernel => "kernel",
            Subsystem::GoRuntime => "Go runtime",
            Subsystem::Other => "other",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

const GVISOR_PREFIX: &str = "gvisor.dev/gvisor/";

const GVISOR_RULES: &[(&str, Subsystem)] = &[
    ("pkg/sentry/syscalls", Subsystem::Syscalls),
    ("pkg/sentry/vfs", Subsystem::Vfs),
    ("pkg/sentry/fsimpl/gofer", Subsystem::Gofer),
    ("pkg/lisafs", Subsystem::Gofer),
    ("pkg/p9", Subsystem::Gofer),
    ("pkg/sentry/fsimpl", Subsystem::Fsimpl),
    ("pkg/sentry/fsutil", Subsystem::Fsimpl),
    ("pkg/tcpip", Subsystem::Netstack),
    ("pkg/sentry/socket", Subsystem::Netstack),
    ("pkg/sentry/inet", Subsystem::Netstack),
    ("pkg/buffer", Subsystem::Netstack),
    ("pkg/sentry/platform", Subsystem::Platform),
    ("pkg/ring0", Subsystem::Platform),
    ("pkg/sentry/arch", Subsystem::Platform),
    ("pkg/hostsyscall", Subsystem::Platform),
    ("pkg/sentry/mm", Subsystem::Memory),
    ("pkg/sentry/pgalloc", Subsystem::Memory),
    ("pkg/safemem", Subsystem::Memory),
    ("pkg/usermem", Subsystem::Memory),
    ("pkg/sync", Subsystem::GoRuntime),
    ("pkg/atomicbitops", Subsystem::GoRuntime),
    ("pkg/syncevent", Subsystem::GoRuntime),
    ("pkg/sentry", Subsystem::Kernel),
    ("pkg/abi", Subsystem::Kernel),
    ("pkg", Subsystem::Kernel),
];

const GO_RUNTIME_PACKAGES: &[&str] = &["runtime", "sync", "internal", "syscall", "golang.org/x/sys"];

fn has_path_prefix(path: &str, prefix: &str) -> bool {
    path.strip_prefix(prefix)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

pub fn package_of(function_name: &str) -> &str {
    let head_end = function_name.find(['(', '[']).unwrap_or(function_name.len());
    let head = &function_name[..head_end];
    let base = head.rfind('/').map_or(0, |i| i + 1);
    match head[base..].find('.') {
        Some(dot) => &function_name[..base + dot],
        None if base > 0 => head,
        None => "",
    }
}

pub fn classify(function_name: &str) -> Subsystem {
    let package = package_of(function_name);
    if let Some(path) = package.strip_prefix(GVISOR_PREFIX) {
        return GVISOR_RULES
            .iter()
            .find(|(prefix, _)| has_path_prefix(path, prefix))
            .map_or(Subsystem::Other, |&(_, s)| s);
    }
    if GO_RUNTIME_PACKAGES.iter().any(|p| has_path_prefix(package, p)) {
        return Subsystem::GoRuntime;
    }
    Subsystem::Other
}

pub fn parse(bytes: &[u8]) -> Result<Profile> {
    let raw = decode::decode(bytes)?;
    fold(&raw)
}

fn fold(raw: &proto::Profile) -> Result<Profile> {
    let string = |i: i64| -> Option<String> {
        let s = raw.string_table.get(usize::try_from(i).ok()?)?;
        Some(String::from_utf8_lossy(s).into_owned())
    };
    if raw.sample_type.is_empty() {
        bail!("profile has no sample types");
    }
    let value_index = raw
        .sample_type
        .iter()
        .position(|t| string(t.r#type).as_deref() == Some("cpu"))
        .unwrap_or(raw.sample_type.len() - 1);
    let chosen = &raw.sample_type[value_index];

    let mut tree = Tree::new();
    let mut function_names: HashMap<u64, u32> = HashMap::with_capacity(raw.function.len());
    for f in &raw.function {
        if let Some(name) = string(f.name).filter(|n| !n.is_empty()) {
            let id = tree.intern(&name);
            function_names.entry(f.id).or_insert(id);
        }
    }
    let mut location_index: HashMap<u64, usize> = HashMap::with_capacity(raw.location.len());
    let mut location_frames: Vec<Vec<u32>> = Vec::with_capacity(raw.location.len());
    for loc in &raw.location {
        let mut frames: Vec<u32> = loc
            .line
            .iter()
            .rev()
            .filter_map(|l| function_names.get(&l.function_id).copied())
            .take(MAX_DEPTH + 1)
            .collect();
        if frames.is_empty() && loc.address != 0 {
            frames.push(tree.intern(&format!("0x{:x}", loc.address)));
        }
        location_index.entry(loc.id).or_insert(location_frames.len());
        location_frames.push(frames);
    }

    let mut total: i64 = 0;
    let mut stack: Vec<u32> = Vec::with_capacity(MAX_DEPTH + 1);
    for sample in &raw.sample {
        let Some(&v) = sample.value.get(value_index) else {
            continue;
        };
        if v <= 0 {
            continue;
        }
        total = total.checked_add(v).context("sample values overflow i64")?;
        stack.clear();
        'locations: for id in sample.location_id.iter().rev() {
            let Some(&i) = location_index.get(id) else {
                continue;
            };
            for &name in &location_frames[i] {
                if stack.len() > MAX_DEPTH {
                    break 'locations;
                }
                stack.push(name);
            }
        }
        tree.add(&stack, v);
    }

    Ok(Profile {
        sample_type: string(chosen.r#type).unwrap_or_default(),
        unit: string(chosen.unit).unwrap_or_default(),
        period_ns: raw.period,
        duration_ns: raw.duration_nanos,
        total,
        root: tree.into_frame(),
    })
}

struct Node {
    name: u32,
    self_value: i64,
    total: i64,
    children: HashMap<u32, usize>,
}

struct Tree {
    names: Vec<String>,
    name_ids: HashMap<String, u32>,
    nodes: Vec<Node>,
    other: u32,
}

impl Tree {
    fn new() -> Self {
        let mut t = Tree {
            names: Vec::new(),
            name_ids: HashMap::new(),
            nodes: Vec::new(),
            other: 0,
        };
        let root = t.intern(ROOT_NAME);
        t.other = t.intern(OTHER_NAME);
        t.nodes.push(Node {
            name: root,
            self_value: 0,
            total: 0,
            children: HashMap::new(),
        });
        t
    }

    fn intern(&mut self, name: &str) -> u32 {
        if let Some(&id) = self.name_ids.get(name) {
            return id;
        }
        let id = self.names.len() as u32;
        self.names.push(name.to_owned());
        self.name_ids.insert(name.to_owned(), id);
        id
    }

    fn child(&mut self, parent: usize, name: u32) -> usize {
        if let Some(&c) = self.nodes[parent].children.get(&name) {
            return c;
        }
        let c = self.nodes.len();
        self.nodes.push(Node {
            name,
            self_value: 0,
            total: 0,
            children: HashMap::new(),
        });
        self.nodes[parent].children.insert(name, c);
        c
    }

    fn add(&mut self, stack: &[u32], v: i64) {
        let mut node = 0;
        self.nodes[0].total = self.nodes[0].total.saturating_add(v);
        for (depth, &name) in stack.iter().enumerate() {
            let exists = self.nodes[node].children.contains_key(&name);
            let truncate = depth >= MAX_DEPTH || (!exists && self.nodes.len() >= MAX_FRAMES);
            node = self.child(node, if truncate { self.other } else { name });
            self.nodes[node].total = self.nodes[node].total.saturating_add(v);
            if truncate {
                break;
            }
        }
        self.nodes[node].self_value = self.nodes[node].self_value.saturating_add(v);
    }

    fn into_frame(self) -> Frame {
        let meta: Vec<(String, Subsystem)> = self
            .names
            .iter()
            .map(|n| (package_of(n).to_owned(), classify(n)))
            .collect();
        self.build(0, &meta)
    }

    fn build(&self, i: usize, meta: &[(String, Subsystem)]) -> Frame {
        let node = &self.nodes[i];
        let (package, subsystem) = &meta[node.name as usize];
        let mut children: Vec<Frame> = node.children.values().map(|&c| self.build(c, meta)).collect();
        children.sort_by(|a, b| b.total.cmp(&a.total).then_with(|| a.name.cmp(&b.name)));
        Frame {
            name: self.names[node.name as usize].clone(),
            package: package.clone(),
            subsystem: *subsystem,
            self_value: node.self_value,
            total: node.total,
            children,
        }
    }
}

pub fn subsystem_totals(p: &Profile) -> Vec<(Subsystem, i64)> {
    let mut sums = [0i64; Subsystem::ALL.len()];
    let mut pending = vec![&p.root];
    while let Some(f) = pending.pop() {
        let s = &mut sums[f.subsystem.index()];
        *s = s.saturating_add(f.self_value);
        pending.extend(&f.children);
    }
    let mut out: Vec<(Subsystem, i64)> = Subsystem::ALL.iter().map(|&s| (s, sums[s.index()])).collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    out
}

pub fn top_functions(p: &Profile, n: usize) -> Vec<(String, Subsystem, i64, i64)> {
    let mut acc: HashMap<&str, (Subsystem, i64, i64)> = HashMap::new();
    let mut path: Vec<&str> = Vec::new();
    for child in &p.root.children {
        accumulate(child, &mut path, &mut acc);
    }
    let mut out: Vec<(String, Subsystem, i64, i64)> = acc
        .into_iter()
        .map(|(name, (s, self_v, cum))| (name.to_owned(), s, self_v, cum))
        .collect();
    out.sort_by(|a, b| b.2.cmp(&a.2).then(b.3.cmp(&a.3)).then_with(|| a.0.cmp(&b.0)));
    out.truncate(n);
    out
}

fn accumulate<'a>(f: &'a Frame, path: &mut Vec<&'a str>, acc: &mut HashMap<&'a str, (Subsystem, i64, i64)>) {
    let recursive = path.contains(&f.name.as_str());
    let e = acc.entry(f.name.as_str()).or_insert((f.subsystem, 0, 0));
    e.1 = e.1.saturating_add(f.self_value);
    if !recursive {
        e.2 = e.2.saturating_add(f.total);
    }
    path.push(&f.name);
    for c in &f.children {
        accumulate(c, path, acc);
    }
    path.pop();
}
