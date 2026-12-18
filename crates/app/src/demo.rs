use anyhow::Result;
use gx_bundle::MemSource;
use gx_model::Bundle;

const FILES: &[(&str, &[u8])] = &[
    ("manifest.json", include_bytes!("../../../demo/manifest.json")),
    ("syscalls.json", include_bytes!("../../../demo/syscalls.json")),
    (
        "runs/runc/config.json",
        include_bytes!("../../../demo/runs/runc/config.json"),
    ),
    (
        "runs/runsc-default/config.json",
        include_bytes!("../../../demo/runs/runsc-default/config.json"),
    ),
    (
        "runs/runsc-default/strace.log",
        include_bytes!("../../../demo/runs/runsc-default/strace.log"),
    ),
    (
        "runs/runsc-default/host-strace.log",
        include_bytes!("../../../demo/runs/runsc-default/host-strace.log"),
    ),
];

pub fn bundle() -> Result<Bundle> {
    let mut src = MemSource::default();
    for (path, bytes) in FILES {
        src.files.insert(path.to_string(), bytes.to_vec());
    }
    gx_bundle::load(&src, "Demo capture")
}

#[cfg(test)]
mod tests {
    #[test]
    fn demo_bundle_loads_with_a_trace() {
        let b = super::bundle().unwrap();
        assert!(b.warnings.is_empty(), "{:?}", b.warnings);
        assert_eq!(b.support.arch, "arm64");
        let run = b.runs.iter().find(|r| r.id == "runsc-default").unwrap();
        let t = run.strace.as_ref().unwrap();
        assert!(t.events.len() > 2000, "{}", t.events.len());
        assert!(run.host_strace.as_ref().unwrap().events.len() > 1000);
    }
}
