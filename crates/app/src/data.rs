use std::sync::Arc;

use gx_analysis::blocked::ProbeRow;
use gx_bench::{Measure, Metric};
use gx_model::{Bundle, Run, Runtime, SyscallEvent};
use gx_pprof::Profile;

#[derive(Default)]
pub struct RunExtras {
    pub measures: Vec<Measure>,
    pub probe: Vec<ProbeRow>,
    pub profile: Option<Result<Profile, String>>,
    pub metrics: Vec<Metric>,
}

pub fn build_extras(bundle: &Bundle) -> (Vec<RunExtras>, Vec<String>) {
    let mut warnings = Vec::new();
    let extras = bundle
        .runs
        .iter()
        .map(|run| {
            let mut x = RunExtras::default();
            for (name, bytes) in &run.bench {
                match gx_bench::parse_file(name, bytes) {
                    Ok(m) => x.measures.extend(m),
                    Err(e) => warnings.push(format!("run {}: bench/{name}: {e}", run.id)),
                }
            }
            if let Some(p) = &run.probe {
                match gx_bench::parse_probe(p) {
                    Ok(rows) => {
                        x.probe = rows
                            .into_iter()
                            .map(|r| ProbeRow {
                                name: r.name,
                                category: r.category,
                                ok: r.ok,
                                errno: r.errno,
                                detail: r.detail,
                            })
                            .collect()
                    }
                    Err(e) => warnings.push(format!("run {}: probe.json: {e}", run.id)),
                }
            }
            x.profile = run
                .pprof
                .as_ref()
                .map(|b| gx_pprof::parse(b).map_err(|e| format!("{e:#}")));
            if let Some(m) = run.metrics_series.as_ref().or(run.metrics.as_ref()) {
                x.metrics = gx_bench::parse_metrics(m);
            }
            x
        })
        .collect();
    (extras, warnings)
}

pub struct CheckpointData {
    pub report: gx_checkpoint::Report,
    pub mappings: Vec<gx_checkpoint::Mapping>,
}

pub fn build_checkpoint(bundle: &Bundle) -> Option<Result<CheckpointData, String>> {
    let files = bundle.checkpoint.as_ref()?;
    Some(
        gx_checkpoint::parse_report(&files.report)
            .map(|report| CheckpointData {
                report,
                mappings: files
                    .smaps
                    .as_deref()
                    .map(gx_checkpoint::parse_smaps)
                    .unwrap_or_default(),
            })
            .map_err(|e| format!("{e:#}")),
    )
}

pub struct Loaded {
    pub id: u64,
    pub bundle: Arc<Bundle>,
    pub extras: Vec<RunExtras>,
    pub checkpoint: Option<Result<CheckpointData, String>>,
    pub run: usize,
}

impl Loaded {
    #[cfg(test)]
    pub fn new(id: u64, mut bundle: Bundle) -> Self {
        let (extras, warnings) = build_extras(&bundle);
        bundle.warnings.extend(warnings);
        Self::with_extras(id, bundle, extras)
    }

    pub fn with_extras(id: u64, bundle: Bundle, extras: Vec<RunExtras>) -> Self {
        let run = bundle
            .runs
            .iter()
            .position(|r| r.strace.as_ref().is_some_and(|t| !t.events.is_empty()))
            .or_else(|| {
                bundle
                    .runs
                    .iter()
                    .position(|r| r.config.runtime == Runtime::Runsc)
            })
            .unwrap_or(0);
        Self {
            id,
            checkpoint: build_checkpoint(&bundle),
            bundle: Arc::new(bundle),
            extras,
            run,
        }
    }

    pub fn run(&self) -> Option<&Run> {
        self.bundle.runs.get(self.run)
    }

    pub fn extras(&self) -> Option<&RunExtras> {
        self.extras.get(self.run)
    }

    pub fn baseline(&self) -> Option<usize> {
        self.bundle
            .runs
            .iter()
            .position(|r| r.config.runtime == Runtime::Runc)
    }

    pub fn baseline_extras(&self) -> Option<&RunExtras> {
        self.baseline().and_then(|i| self.extras.get(i))
    }

    pub fn run_label(&self, i: usize) -> String {
        self.bundle
            .runs
            .get(i)
            .map(|r| {
                if r.config.label.is_empty() {
                    r.id.clone()
                } else {
                    r.config.label.clone()
                }
            })
            .unwrap_or_default()
    }

    pub fn events(&self) -> &[SyscallEvent] {
        self.run()
            .and_then(|r| r.strace.as_ref())
            .map(|t| t.events.as_slice())
            .unwrap_or(&[])
    }

    pub fn arch(&self) -> &str {
        match self.bundle.support.arch.as_str() {
            "" => "amd64",
            a => a,
        }
    }
}
