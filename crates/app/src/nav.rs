#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    Syscall(String),
    Thread(u32),
}

#[derive(Debug, Clone, Default)]
pub struct Nav {
    pub selected: Option<Selection>,
    pub filter_thread: Option<u32>,
}
