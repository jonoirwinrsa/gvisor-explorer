use std::collections::BTreeMap;

use anyhow::{bail, Context, Result};
use gx_model::{Support, SupportEntry, SupportTable};
use serde::Deserialize;

const MAX_ENTRIES: usize = 4096;

#[derive(Deserialize)]
struct Raw {
    linux: BTreeMap<String, RawArch>,
}

#[derive(Deserialize)]
struct RawArch {
    syscalls: BTreeMap<String, RawEntry>,
}

#[derive(Deserialize)]
struct RawEntry {
    name: String,
    #[serde(default)]
    support: String,
    #[serde(default)]
    note: String,
    #[serde(default)]
    urls: Option<Vec<String>>,
}

pub fn normalize_arch(arch: &str) -> &str {
    match arch {
        "aarch64" | "arm64" => "arm64",
        "x86_64" | "amd64" => "amd64",
        other => other,
    }
}

fn support_level(s: &str) -> Support {
    let s = s.to_ascii_lowercase();
    if s.starts_with("full") {
        Support::Full
    } else if s.starts_with("partial") {
        Support::Partial
    } else if s.starts_with("unimplemented") || s.starts_with("unsupported") {
        Support::Unsupported
    } else {
        Support::Unknown
    }
}

pub fn parse_support_table(bytes: &[u8], arch: &str) -> Result<SupportTable> {
    let raw: Raw = serde_json::from_slice(bytes)
        .context("not the JSON that `runsc help syscalls --format=json` prints")?;
    let want = normalize_arch(arch);
    let (arch, table) = match raw.linux.get_key_value(want) {
        Some(kv) => kv,
        None => match raw.linux.iter().next() {
            Some(kv) => kv,
            None => bail!("no architectures listed"),
        },
    };
    if table.syscalls.len() > MAX_ENTRIES {
        bail!(
            "{} entries is more than the {MAX_ENTRIES} allowed",
            table.syscalls.len()
        );
    }
    let mut entries: Vec<SupportEntry> = table
        .syscalls
        .iter()
        .map(|(num, e)| SupportEntry {
            name: e.name.chars().take(64).collect(),
            number: num.parse().ok(),
            support: support_level(&e.support),
            note: e.note.chars().take(2000).collect(),
            urls: e.urls.clone().unwrap_or_default().into_iter().take(8).collect(),
        })
        .collect();
    entries.sort_by_key(|e| e.number.unwrap_or(u32::MAX));
    Ok(SupportTable {
        arch: arch.clone(),
        entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<u8> {
        std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/runsc-syscalls.json"
        ))
        .unwrap()
    }

    #[test]
    fn real_table_for_both_arches() {
        let t = parse_support_table(&fixture(), "aarch64").unwrap();
        assert_eq!(t.arch, "arm64");
        assert_eq!(t.entries.len(), 327);
        let count = |s| t.entries.iter().filter(|e| e.support == s).count();
        assert_eq!(count(Support::Full), 193);
        assert_eq!(count(Support::Partial), 65);
        assert_eq!(count(Support::Unsupported), 69);
        let perf = t.get("perf_event_open").unwrap();
        assert_eq!(perf.support, Support::Unsupported);
        assert!(perf.note.contains("perf counters"));
        assert_eq!(t.get("io_setup").unwrap().urls, vec!["gvisor.dev/issue/204"]);
        assert_eq!(t.get("io_setup").unwrap().number, Some(0));
        assert_eq!(t.support_of("fstatat"), Support::Full);
        assert_eq!(t.get("sys_440").unwrap().name, "process_madvise");

        let amd = parse_support_table(&fixture(), "x86_64").unwrap();
        assert_eq!(amd.arch, "amd64");
        assert_eq!(amd.get("read").unwrap().number, Some(0));
    }

    #[test]
    fn unknown_arch_falls_back_and_bad_json_errors() {
        assert!(parse_support_table(&fixture(), "riscv64").is_ok());
        assert!(parse_support_table(b"{}", "arm64").is_err());
        assert!(parse_support_table(br#"{"linux":{}}"#, "arm64").is_err());
        assert!(parse_support_table(b"\xff\xfe", "arm64").is_err());
        let t = parse_support_table(
            br#"{"linux":{"arm64":{"syscalls":{"x":{"name":"a","support":"Weird"}}}}}"#,
            "arm64",
        )
        .unwrap();
        assert_eq!(t.entries[0].support, Support::Unknown);
        assert_eq!(t.entries[0].number, None);
    }
}
