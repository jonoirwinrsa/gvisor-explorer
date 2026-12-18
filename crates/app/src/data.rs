use std::sync::Arc;

use gx_model::{Bundle, Run, Runtime, SyscallEvent};

pub struct Loaded {
    pub id: u64,
    pub bundle: Arc<Bundle>,
    pub run: usize,
}

impl Loaded {
    pub fn new(id: u64, bundle: Bundle) -> Self {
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
            bundle: Arc::new(bundle),
            run,
        }
    }

    pub fn run(&self) -> Option<&Run> {
        self.bundle.runs.get(self.run)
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
