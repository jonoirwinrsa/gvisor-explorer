#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    HowItWorks,
    Syscalls,
    Blocked,
    Profile,
    Performance,
    Metrics,
}

impl Tab {
    pub const ALL: [Tab; 6] = [
        Tab::HowItWorks,
        Tab::Syscalls,
        Tab::Blocked,
        Tab::Profile,
        Tab::Performance,
        Tab::Metrics,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tab::HowItWorks => "How it works",
            Tab::Syscalls => "Syscalls",
            Tab::Blocked => "Blocked",
            Tab::Profile => "Profile",
            Tab::Performance => "Performance",
            Tab::Metrics => "Metrics",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    Syscall(String),
    Thread(u32),
    Blocked(String),
    Frame(Vec<String>),
    Bench {
        run: usize,
        workload: String,
        name: String,
    },
    Metric(String),
}

#[derive(Debug, Clone, Default)]
pub struct Nav {
    pub selected: Option<Selection>,
    pub filter_thread: Option<u32>,
    pub goto: Option<Tab>,
    pub goto_run: Option<usize>,
}
