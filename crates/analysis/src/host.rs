use std::collections::BTreeMap;

use gx_model::SyscallEvent;

use crate::{family, Family};

#[derive(Debug, Clone, PartialEq)]
pub struct FamilyCompare {
    pub family: Family,
    pub app: u64,
    pub host: u64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Comparison {
    pub app_calls: u64,
    pub host_calls: u64,
    pub app_span_ns: u64,
    pub host_span_ns: u64,
    pub families: Vec<FamilyCompare>,
    pub host_top: Vec<(String, u64)>,
}

impl Comparison {
    pub fn app_rate(&self) -> Option<f64> {
        rate(self.app_calls, self.app_span_ns)
    }

    pub fn host_rate(&self) -> Option<f64> {
        rate(self.host_calls, self.host_span_ns)
    }
}

fn rate(n: u64, span: u64) -> Option<f64> {
    (span > 0).then(|| n as f64 / (span as f64 / 1e9))
}

pub fn compare(app: &[SyscallEvent], host: &[SyscallEvent]) -> Comparison {
    let mut fam: BTreeMap<Family, (u64, u64)> = BTreeMap::new();
    for e in app {
        fam.entry(family(&e.name)).or_default().0 += 1;
    }
    let mut top: BTreeMap<&str, u64> = BTreeMap::new();
    for e in host {
        fam.entry(family(&e.name)).or_default().1 += 1;
        *top.entry(e.name.as_str()).or_default() += 1;
    }
    let mut host_top: Vec<(String, u64)> = top.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    host_top.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let span = |ev: &[SyscallEvent]| crate::time_span(ev).map(|(a, b)| b - a).unwrap_or(0);
    let mut families: Vec<FamilyCompare> = fam
        .into_iter()
        .map(|(family, (app, host))| FamilyCompare { family, app, host })
        .collect();
    families.sort_by(|a, b| (b.app + b.host).cmp(&(a.app + a.host)));
    Comparison {
        app_calls: app.len() as u64,
        host_calls: host.len() as u64,
        app_span_ns: span(app),
        host_span_ns: span(host),
        families,
        host_top,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(name: &str, start: u64) -> SyscallEvent {
        SyscallEvent {
            name: name.into(),
            start_ns: Some(start),
            duration_ns: Some(0),
            ..Default::default()
        }
    }

    #[test]
    fn compares_families_and_rates() {
        let app = vec![
            ev("openat", 0),
            ev("read", 500_000_000),
            ev("futex", 1_000_000_000),
        ];
        let host = vec![
            ev("futex", 0),
            ev("futex", 1),
            ev("epoll_pwait", 2),
            ev("read", 2_000_000_000),
        ];
        let c = compare(&app, &host);
        assert_eq!((c.app_calls, c.host_calls), (3, 4));
        assert_eq!(c.app_rate(), Some(3.0));
        assert_eq!(c.host_rate(), Some(2.0));
        assert_eq!(c.host_top[0], ("futex".to_string(), 2));
        let file = c.families.iter().find(|f| f.family == Family::File).unwrap();
        assert_eq!((file.app, file.host), (2, 1));
        assert_eq!(compare(&[], &[]).app_rate(), None);
    }
}
