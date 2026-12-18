mod support;

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use gx_model::{Bundle, Manifest, Run, RunConfig, BUNDLE_VERSION};

pub use support::parse_support_table;

pub const MAX_RUNS: usize = 64;
pub const MANIFEST_CAP: u64 = 1 << 20;
pub const CONFIG_CAP: u64 = 64 << 10;
pub const SYSCALLS_CAP: u64 = 16 << 20;
pub const LOG_CAP: u64 = 256 << 20;
pub const DEBUG_LOG_CAP: u64 = 64 << 20;
pub const BENCH_CAP: u64 = 32 << 20;
pub const PPROF_CAP: u64 = 64 << 20;
pub const METRICS_CAP: u64 = 32 << 20;
pub const MAX_BENCH_FILES: usize = 64;
pub const CHECKPOINT_CAP: u64 = 1 << 20;
pub const SMAPS_CAP: u64 = 16 << 20;

pub trait Source {
    fn read(&self, rel: &str, cap: u64) -> Result<Option<Vec<u8>>>;
    fn list(&self, dir: &str) -> Vec<String>;
}

pub fn valid_file_name(name: &str) -> bool {
    valid_run_id(name) && name.len() <= 64
}

pub struct DirSource {
    root: PathBuf,
}

impl DirSource {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

impl Source for DirSource {
    fn read(&self, rel: &str, cap: u64) -> Result<Option<Vec<u8>>> {
        let path = self.root.join(rel);
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).with_context(|| format!("reading {rel}")),
        };
        if !meta.file_type().is_file() {
            bail!("{rel} is not a regular file");
        }
        if meta.len() > cap {
            bail!("{rel} is {} bytes, over the {cap} byte limit", meta.len());
        }
        let mut buf = Vec::new();
        std::fs::File::open(&path)
            .with_context(|| format!("opening {rel}"))?
            .take(cap.saturating_add(1))
            .read_to_end(&mut buf)
            .with_context(|| format!("reading {rel}"))?;
        if buf.len() as u64 > cap {
            bail!("{rel} grew past the {cap} byte limit while reading");
        }
        Ok(Some(buf))
    }

    fn list(&self, dir: &str) -> Vec<String> {
        let Ok(rd) = std::fs::read_dir(self.root.join(dir)) else {
            return Vec::new();
        };
        let mut out: Vec<String> = rd
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| e.file_name().to_str().map(str::to_string))
            .take(1024)
            .collect();
        out.sort();
        out
    }
}

#[derive(Default)]
pub struct MemSource {
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Source for MemSource {
    fn read(&self, rel: &str, cap: u64) -> Result<Option<Vec<u8>>> {
        match self.files.get(rel) {
            Some(b) if b.len() as u64 > cap => bail!("{rel} is over the {cap} byte limit"),
            Some(b) => Ok(Some(b.clone())),
            None => Ok(None),
        }
    }

    fn list(&self, dir: &str) -> Vec<String> {
        let prefix = format!("{dir}/");
        self.files
            .keys()
            .filter_map(|k| k.strip_prefix(&prefix))
            .filter(|rest| !rest.contains('/'))
            .map(str::to_string)
            .collect()
    }
}

pub fn valid_run_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id != "."
        && id != ".."
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

fn text(bytes: Vec<u8>) -> String {
    match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    }
}

pub fn load_dir(path: &Path) -> Result<Bundle> {
    if !path.is_dir() {
        bail!(
            "{} is not a directory; open the bundle folder that contains manifest.json",
            path.display()
        );
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "bundle".into());
    load(&DirSource::new(path), &name)
}

pub fn load(src: &dyn Source, name: &str) -> Result<Bundle> {
    let raw = src
        .read("manifest.json", MANIFEST_CAP)?
        .context("manifest.json not found; is this a capture bundle?")?;
    let manifest: Manifest = serde_json::from_slice(&raw).context("manifest.json is not valid")?;
    if manifest.version != BUNDLE_VERSION {
        bail!(
            "bundle version {} is not supported (this app reads version {BUNDLE_VERSION})",
            manifest.version
        );
    }
    if manifest.runs.len() > MAX_RUNS {
        bail!(
            "manifest lists {} runs; the limit is {MAX_RUNS}",
            manifest.runs.len()
        );
    }
    let mut warnings = Vec::new();

    let support = match src.read("syscalls.json", SYSCALLS_CAP) {
        Ok(Some(b)) => match parse_support_table(&b, &manifest.host.arch) {
            Ok(t) => t,
            Err(e) => {
                warnings.push(format!("syscalls.json: {e:#}"));
                Default::default()
            }
        },
        Ok(None) => {
            warnings.push("syscalls.json is missing, so support levels are not shown".into());
            Default::default()
        }
        Err(e) => {
            warnings.push(format!("syscalls.json: {e:#}"));
            Default::default()
        }
    };

    let mut runs = Vec::new();
    for id in &manifest.runs {
        if !valid_run_id(id) {
            warnings.push(format!(
                "skipped run {id:?}: run ids may only use letters, digits, '-', '_' and '.'"
            ));
            continue;
        }
        if runs.iter().any(|r: &Run| &r.id == id) {
            warnings.push(format!("skipped duplicate run {id}"));
            continue;
        }
        match load_run(src, id, &mut warnings) {
            Ok(r) => runs.push(r),
            Err(e) => warnings.push(format!("run {id}: {e:#}")),
        }
    }

    let checkpoint = match src.read("checkpoint/checkpoint.json", CHECKPOINT_CAP) {
        Ok(Some(report)) => {
            let smaps = match src.read("checkpoint/smaps.txt", SMAPS_CAP) {
                Ok(b) => b.map(text),
                Err(e) => {
                    warnings.push(format!("checkpoint: {e:#}"));
                    None
                }
            };
            Some(gx_model::CheckpointFiles { report, smaps })
        }
        Ok(None) => None,
        Err(e) => {
            warnings.push(format!("checkpoint: {e:#}"));
            None
        }
    };

    Ok(Bundle {
        name: name.to_string(),
        manifest,
        support,
        runs,
        checkpoint,
        warnings,
    })
}

fn load_run(src: &dyn Source, id: &str, warnings: &mut Vec<String>) -> Result<Run> {
    let dir = format!("runs/{id}");
    let config: RunConfig = match src.read(&format!("{dir}/config.json"), CONFIG_CAP)? {
        Some(b) => serde_json::from_slice(&b).context("config.json is not valid")?,
        None => bail!("config.json is missing"),
    };
    let mut optional = |file: &str, cap: u64| -> Option<String> {
        match src.read(&format!("{dir}/{file}"), cap) {
            Ok(b) => b.map(text),
            Err(e) => {
                warnings.push(format!("run {id}: {e:#}"));
                None
            }
        }
    };
    let strace_text = optional("strace.log", LOG_CAP);
    let strace = strace_text.as_deref().map(gx_strace::parse_runsc);
    let host_strace = optional("host-strace.log", LOG_CAP).map(|t| gx_strace::parse_host(&t));
    let debug_log = optional("debug.log", DEBUG_LOG_CAP);
    let mut unsupported = strace_text
        .as_deref()
        .map(gx_strace::parse_unsupported)
        .unwrap_or_default();
    if let Some(d) = &debug_log {
        for u in gx_strace::parse_unsupported(d) {
            if !unsupported.contains(&u) {
                unsupported.push(u);
            }
        }
    }
    drop(strace_text);
    let metrics = optional("metrics.txt", METRICS_CAP);
    let metrics_series = optional("metrics-series.txt", METRICS_CAP);
    let probe = match src.read(&format!("{dir}/probe.json"), BENCH_CAP) {
        Ok(b) => b,
        Err(e) => {
            warnings.push(format!("run {id}: {e:#}"));
            None
        }
    };
    let pprof = match src.read(&format!("{dir}/cpu.pprof"), PPROF_CAP) {
        Ok(b) => b,
        Err(e) => {
            warnings.push(format!("run {id}: {e:#}"));
            None
        }
    };
    let mut bench = Vec::new();
    for name in src
        .list(&format!("{dir}/bench"))
        .into_iter()
        .filter(|n| n.ends_with(".json"))
    {
        if !valid_file_name(&name) || bench.len() >= MAX_BENCH_FILES {
            warnings.push(format!("run {id}: skipped bench file {name:?}"));
            continue;
        }
        match src.read(&format!("{dir}/bench/{name}"), BENCH_CAP) {
            Ok(Some(b)) => bench.push((name, b)),
            Ok(None) => {}
            Err(e) => warnings.push(format!("run {id}: {e:#}")),
        }
    }
    for (file, t) in [("strace.log", &strace), ("host-strace.log", &host_strace)] {
        if let Some(t) = t {
            if t.truncated {
                warnings.push(format!(
                    "run {id}: {file} has more events than the app keeps; only the first {} are shown",
                    t.events.len()
                ));
            }
        }
    }
    Ok(Run {
        id: id.to_string(),
        config,
        strace,
        host_strace,
        unsupported,
        bench,
        probe,
        pprof,
        metrics,
        metrics_series,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem(files: &[(&str, &str)]) -> MemSource {
        MemSource {
            files: files
                .iter()
                .map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))
                .collect(),
        }
    }

    #[test]
    fn run_ids_cannot_escape_the_bundle() {
        for bad in [
            "",
            ".",
            "..",
            "../x",
            "a/b",
            "a\\b",
            "/abs",
            "x\0y",
            &"a".repeat(65),
        ] {
            assert!(!valid_run_id(bad), "{bad:?}");
        }
        for good in ["runc", "runsc-default", "runsc_kvm.2"] {
            assert!(valid_run_id(good));
        }
    }

    #[test]
    fn loads_a_minimal_bundle_and_skips_bad_runs() {
        let src = mem(&[
            (
                "manifest.json",
                r#"{"version":1,"runs":["runc","../etc","runc","missing"]}"#,
            ),
            ("runs/runc/config.json", r#"{"runtime":"runc","label":"runc"}"#),
        ]);
        let b = load(&src, "x").unwrap();
        assert_eq!(b.runs.len(), 1);
        assert_eq!(b.runs[0].id, "runc");
        assert!(b.runs[0].strace.is_none());
        let w = b.warnings.join("\n");
        assert!(w.contains("\"../etc\""), "{w}");
        assert!(w.contains("duplicate"), "{w}");
        assert!(w.contains("run missing: config.json is missing"), "{w}");
        assert!(w.contains("syscalls.json is missing"), "{w}");
    }

    #[test]
    fn rejects_wrong_version_and_missing_manifest() {
        assert!(load(&mem(&[]), "x").is_err());
        let e = load(&mem(&[("manifest.json", r#"{"version":7}"#)]), "x").unwrap_err();
        assert!(format!("{e:#}").contains("version 7"));
        assert!(load(&mem(&[("manifest.json", "{not json")]), "x").is_err());
    }

    #[test]
    fn caps_are_enforced() {
        let big = "x".repeat(MANIFEST_CAP as usize + 1);
        assert!(load(&mem(&[("manifest.json", &big)]), "x").is_err());
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("f"), "hello").unwrap();
        let s = DirSource::new(dir.path());
        assert!(s.read("f", 4).is_err());
        assert_eq!(s.read("f", 5).unwrap().unwrap(), b"hello");
        assert!(s.read("nope", 5).unwrap().is_none());
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink("/etc/hosts", dir.path().join("manifest.json")).unwrap();
        assert!(load_dir(dir.path()).is_err());
    }

    #[test]
    fn reads_optional_run_files_and_lists_bench() {
        let src = mem(&[
            ("manifest.json", r#"{"version":1,"runs":["r"]}"#),
            ("runs/r/config.json", r#"{"runtime":"runsc"}"#),
            ("runs/r/bench/a.json", "{}"),
            ("runs/r/bench/notes.txt", "x"),
            ("runs/r/bench/deep/b.json", "{}"),
            ("runs/r/probe.json", "{}"),
            ("runs/r/metrics.txt", "m 1"),
            ("runs/r/metrics-series.txt", "m 1 5"),
            (
                "runs/r/strace.log",
                "I1218 11:06:19.806696       1 compat.go:130] Unsupported syscall rseq(0x0). See https://gvisor.dev/c/linux/arm64/rseq for more information.",
            ),
        ]);
        let b = load(&src, "x").unwrap();
        let r = &b.runs[0];
        assert_eq!(r.bench.len(), 1);
        assert_eq!(r.bench[0].0, "a.json");
        assert!(r.probe.is_some());
        assert_eq!(r.metrics.as_deref(), Some("m 1"));
        assert_eq!(r.metrics_series.as_deref(), Some("m 1 5"));
        assert_eq!(r.unsupported.len(), 1);
        assert_eq!(r.unsupported[0].name, "rseq");
    }

    #[test]
    fn reads_optional_checkpoint() {
        let base = ("manifest.json", r#"{"version":1,"runs":[]}"#);
        assert!(load(&mem(&[base]), "x").unwrap().checkpoint.is_none());
        let b = load(
            &mem(&[
                base,
                ("checkpoint/checkpoint.json", "{}"),
                ("checkpoint/smaps.txt", "s"),
            ]),
            "x",
        )
        .unwrap();
        let c = b.checkpoint.unwrap();
        assert_eq!(c.report, b"{}");
        assert_eq!(c.smaps.as_deref(), Some("s"));
        let big = "x".repeat(CHECKPOINT_CAP as usize + 1);
        let b = load(&mem(&[base, ("checkpoint/checkpoint.json", &big)]), "x").unwrap();
        assert!(b.checkpoint.is_none());
        assert!(b.warnings.iter().any(|w| w.starts_with("checkpoint")));
    }

    #[test]
    fn too_many_runs_is_an_error() {
        let runs: Vec<String> = (0..=MAX_RUNS).map(|i| format!("\"r{i}\"")).collect();
        let m = format!(r#"{{"version":1,"runs":[{}]}}"#, runs.join(","));
        assert!(load(&mem(&[("manifest.json", &m)]), "x").is_err());
    }
}
