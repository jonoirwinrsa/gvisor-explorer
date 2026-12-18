use std::collections::HashMap;

pub const MAX_SAMPLES: usize = 100_000;
pub const MAX_LABELS: usize = 64;
pub const MAX_LABEL_LEN: usize = 1024;
const MAX_LINE_LEN: usize = 64 * 1024;
const MAX_METRICS: usize = 20_000;
const MAX_HELP_LEN: usize = 4096;

#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub labels: Vec<(String, String)>,
    pub value: f64,
    pub timestamp_ms: Option<i64>,
}

impl Sample {
    fn counts_toward_total(&self) -> bool {
        !self
            .labels
            .iter()
            .any(|(k, v)| k == "le" || k == "quantile" || (k == "__series" && (v == "bucket" || v == "sum")))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Metric {
    pub name: String,
    pub help: String,
    pub kind: String,
    pub samples: Vec<Sample>,
}

impl Metric {
    pub fn latest(&self) -> Vec<&Sample> {
        match self.samples.iter().filter_map(|s| s.timestamp_ms).max() {
            Some(t) => self
                .samples
                .iter()
                .filter(|s| s.timestamp_ms == Some(t))
                .collect(),
            None => self.samples.iter().collect(),
        }
    }

    pub fn total(&self) -> f64 {
        self.latest()
            .into_iter()
            .filter(|s| s.counts_toward_total())
            .map(|s| s.value)
            .sum()
    }

    pub fn series(&self) -> Vec<(f64, f64)> {
        let mut by: std::collections::BTreeMap<i64, f64> = Default::default();
        for s in self.samples.iter().filter(|s| s.counts_toward_total()) {
            if let Some(t) = s.timestamp_ms {
                *by.entry(t).or_default() += s.value;
            }
        }
        let Some(&t0) = by.keys().next() else {
            return Vec::new();
        };
        by.into_iter()
            .map(|(t, v)| (t.saturating_sub(t0) as f64 / 1000.0, v))
            .collect()
    }
}

pub fn rate(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    points
        .windows(2)
        .filter_map(|w| {
            let (dt, dv) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
            (dt > 0.0 && dv >= 0.0).then(|| (w[1].0, dv / dt))
        })
        .collect()
}

#[derive(Default)]
struct Parser {
    metrics: Vec<Metric>,
    index: HashMap<String, usize>,
    sample_count: usize,
}

pub fn parse_metrics(text: &str) -> Vec<Metric> {
    let mut p = Parser::default();
    for line in text.lines() {
        if line.len() > MAX_LINE_LEN {
            continue;
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix('#') {
            p.comment(rest);
        } else if p.sample_count < MAX_SAMPLES {
            p.sample(line);
        }
    }
    p.metrics
}

impl Parser {
    fn entry(&mut self, name: &str) -> Option<usize> {
        if let Some(&i) = self.index.get(name) {
            return Some(i);
        }
        if self.metrics.len() >= MAX_METRICS {
            return None;
        }
        self.metrics.push(Metric {
            name: name.to_string(),
            help: String::new(),
            kind: "untyped".to_string(),
            samples: Vec::new(),
        });
        self.index.insert(name.to_string(), self.metrics.len() - 1);
        Some(self.metrics.len() - 1)
    }

    fn comment(&mut self, rest: &str) {
        let rest = rest.trim_start();
        let (directive, rest) = split_word(rest);
        if directive != "HELP" && directive != "TYPE" {
            return;
        }
        let (name, value) = split_word(rest);
        if name.is_empty() || !valid_name(name) {
            return;
        }
        let Some(i) = self.entry(name) else { return };
        let value = value.trim();
        if directive == "HELP" {
            self.metrics[i].help = unescape_help(value).chars().take(MAX_HELP_LEN).collect();
        } else if matches!(value, "counter" | "gauge" | "histogram" | "summary" | "untyped") {
            self.metrics[i].kind = value.to_string();
        }
    }

    fn sample(&mut self, line: &str) {
        let Some((name, labels, value, timestamp_ms)) = parse_sample_line(line) else {
            return;
        };
        let (target, series) = self.resolve(name);
        let mut labels = labels;
        if let Some(series) = series {
            labels.insert(0, ("__series".to_string(), series.to_string()));
        }
        let Some(i) = self.entry(&target) else { return };
        self.metrics[i].samples.push(Sample {
            labels,
            value,
            timestamp_ms,
        });
        self.sample_count += 1;
    }

    fn resolve(&self, name: &str) -> (String, Option<&'static str>) {
        for (suffix, series) in [("_bucket", "bucket"), ("_sum", "sum"), ("_count", "count")] {
            if let Some(base) = name.strip_suffix(suffix) {
                if let Some(&i) = self.index.get(base) {
                    let kind = self.metrics[i].kind.as_str();
                    if kind == "histogram" || (kind == "summary" && series != "bucket") {
                        return (base.to_string(), Some(series));
                    }
                }
            }
        }
        (name.to_string(), None)
    }
}

fn split_word(s: &str) -> (&str, &str) {
    match s.find(char::is_whitespace) {
        Some(i) => (&s[..i], s[i..].trim_start()),
        None => (s, ""),
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':')
}

fn unescape_help(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

type Labels = Vec<(String, String)>;

fn parse_sample_line(line: &str) -> Option<(&str, Labels, f64, Option<i64>)> {
    let name_end = line
        .find(|c: char| c == '{' || c.is_whitespace())
        .unwrap_or(line.len());
    let name = &line[..name_end];
    if !valid_name(name) {
        return None;
    }
    let mut rest = &line[name_end..];
    let mut labels = Vec::new();
    if rest.starts_with('{') {
        let (parsed, after) = parse_labels(&rest[1..])?;
        labels = parsed;
        rest = after;
    }
    let mut toks = rest.split_whitespace();
    let value: f64 = toks.next()?.parse().ok().filter(|v: &f64| v.is_finite())?;
    let timestamp_ms = match toks.next() {
        Some(t) => Some(t.parse().ok()?),
        None => None,
    };
    if toks.next().is_some() {
        return None;
    }
    Some((name, labels, value, timestamp_ms))
}

fn parse_labels(s: &str) -> Option<(Labels, &str)> {
    let mut labels = Vec::new();
    let mut rest = s;
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix('}') {
            return Some((labels, after));
        }
        let eq = rest.find('=')?;
        let key = rest[..eq].trim();
        if !valid_name(key) || key.len() > MAX_LABEL_LEN {
            return None;
        }
        let after_eq = rest[eq + 1..].trim_start().strip_prefix('"')?;
        let (value, after) = parse_quoted(after_eq)?;
        if labels.len() >= MAX_LABELS {
            return None;
        }
        labels.push((key.to_string(), value));
        rest = after.trim_start();
        if let Some(after) = rest.strip_prefix(',') {
            rest = after;
        } else if !rest.starts_with('}') {
            return None;
        }
    }
}

fn parse_quoted(s: &str) -> Option<(String, &str)> {
    let mut out = String::new();
    let mut iter = s.char_indices();
    while let Some((i, c)) = iter.next() {
        match c {
            '"' => return Some((out, &s[i + 1..])),
            '\\' => match iter.next()?.1 {
                'n' => push_capped(&mut out, '\n'),
                '"' => push_capped(&mut out, '"'),
                '\\' => push_capped(&mut out, '\\'),
                other => {
                    push_capped(&mut out, '\\');
                    push_capped(&mut out, other);
                }
            },
            c => push_capped(&mut out, c),
        }
    }
    None
}

fn push_capped(out: &mut String, c: char) {
    if out.len() + c.len_utf8() <= MAX_LABEL_LEN {
        out.push(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(s: &Sample) -> Vec<(&str, &str)> {
        s.labels.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect()
    }

    #[test]
    fn real_dump() {
        let ms = parse_metrics(include_str!("../../../fixtures/metrics.txt"));
        assert_eq!(ms.len(), 26);
        let opens = ms.iter().find(|m| m.name == "runsc_fs_opens").unwrap();
        assert_eq!(opens.kind, "counter");
        assert_eq!(opens.help, "Number of file opens.");
        assert_eq!(opens.samples.len(), 1);
        assert_eq!(opens.samples[0].value, 824.0);
        let l = labels(&opens.samples[0]);
        assert_eq!(l[0].0, "iteration");
        assert_eq!(l[1].0, "sandbox");
        let sys = ms
            .iter()
            .find(|m| m.name == "runsc_unimplemented_syscalls")
            .unwrap();
        assert!(sys.samples.iter().any(|s| labels(s).contains(&("sysno", "293"))));
        assert!(ms.iter().all(|m| !m.samples.is_empty() && !m.help.is_empty()));
    }

    #[test]
    fn escapes_and_timestamps() {
        let ms = parse_metrics(
            "# HELP m_total A \\\\ help\\nline\n# TYPE m_total counter\nm_total{a=\"x\\\"y\",b=\"p\\\\q\\n\",c=\"\"} 3 1797611060172\nm_total 4\n",
        );
        assert_eq!(ms.len(), 1);
        assert_eq!(ms[0].help, "A \\ help\nline");
        assert_eq!(ms[0].samples[0].value, 3.0);
        assert_eq!(
            labels(&ms[0].samples[0]),
            [("a", "x\"y"), ("b", "p\\q\n"), ("c", "")]
        );
        assert_eq!(ms[0].samples[1].value, 4.0);
        assert!(ms[0].samples[1].labels.is_empty());
    }

    #[test]
    fn histogram_grouped() {
        let text = "# HELP lat Latency.\n# TYPE lat histogram\nlat_bucket{le=\"0.1\"} 1\nlat_bucket{le=\"+Inf\"} 3\nlat_sum 0.5\nlat_count 3\n";
        let ms = parse_metrics(text);
        assert_eq!(ms.len(), 1);
        assert_eq!(ms[0].kind, "histogram");
        assert_eq!(ms[0].samples.len(), 4);
        assert_eq!(labels(&ms[0].samples[0]), [("__series", "bucket"), ("le", "0.1")]);
        assert_eq!(
            labels(&ms[0].samples[1]),
            [("__series", "bucket"), ("le", "+Inf")]
        );
        assert_eq!(labels(&ms[0].samples[2]), [("__series", "sum")]);
        assert_eq!(ms[0].samples[3].value, 3.0);
    }

    #[test]
    fn undeclared_suffix_not_grouped() {
        let ms = parse_metrics("# TYPE x_count counter\nx_count 1\ny_sum 2\n");
        assert_eq!(
            ms.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
            ["x_count", "y_sum"]
        );
    }

    #[test]
    fn malformed_lines_skipped() {
        let text = "good 1\nWrote 2411 bytes of Prometheus metric data to stdout\nx 1 2 3\nbad{a=\"x\" 2\nbad2{a=x} 2\n{} 3\nnoval\nnan_m NaN\ninf_m +Inf\nbad name 1\n9x 1\nalso_good{a=\"b\"} 2.5e1\n";
        let ms = parse_metrics(text);
        let names: Vec<_> = ms.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["good", "also_good"]);
        assert_eq!(ms[1].samples[0].value, 25.0);
    }

    #[test]
    fn caps_samples_and_labels() {
        let mut text = String::new();
        for i in 0..MAX_SAMPLES + 50 {
            text.push_str(&format!("m{{i=\"{i}\"}} 1\n"));
        }
        let ms = parse_metrics(&text);
        assert_eq!(ms[0].samples.len(), MAX_SAMPLES);

        let many: String = (0..=MAX_LABELS).map(|i| format!("l{i}=\"v\",")).collect();
        assert!(parse_metrics(&format!("m{{{many}}} 1\n")).is_empty());

        let long = "x".repeat(10_000);
        let ms = parse_metrics(&format!("m{{a=\"{long}\"}} 1\n"));
        assert_eq!(ms[0].samples[0].labels[0].1.len(), MAX_LABEL_LEN);
    }

    #[test]
    fn series_groups_by_timestamp() {
        let text = "# TYPE c counter\nc{a=\"x\"} 1 1000\nc{a=\"y\"} 2 1000\nc{a=\"x\"} 5 1500\nc{a=\"y\"} 4 1500\nc{a=\"x\"} 9 2500\nc{a=\"y\"} 9 2500\n";
        let ms = parse_metrics(text);
        assert_eq!(ms.len(), 1);
        let m = &ms[0];
        assert_eq!(m.samples[0].timestamp_ms, Some(1000));
        assert_eq!(m.series(), [(0.0, 3.0), (0.5, 9.0), (1.5, 18.0)]);
        assert_eq!(m.latest().len(), 2);
        assert_eq!(m.total(), 18.0);
        assert_eq!(rate(&m.series()), [(0.5, 12.0), (1.5, 9.0)]);
    }

    #[test]
    fn single_snapshot_has_no_series_and_untimed_samples_count() {
        let ms = parse_metrics("m{a=\"1\"} 2\nm{a=\"2\"} 3\n");
        assert!(ms[0].series().is_empty());
        assert_eq!(ms[0].latest().len(), 2);
        assert_eq!(ms[0].total(), 5.0);
        let one = parse_metrics("m 2 1000\n");
        assert_eq!(one[0].series(), [(0.0, 2.0)]);
    }

    #[test]
    fn total_skips_buckets_and_rate_skips_resets() {
        let text = "# TYPE lat histogram\nlat_bucket{le=\"1\"} 7 10\nlat_sum 2 10\nlat_count 7 10\n";
        assert_eq!(parse_metrics(text)[0].total(), 7.0);
        assert_eq!(
            rate(&[(0.0, 10.0), (1.0, 2.0), (2.0, 6.0), (2.0, 9.0)]),
            [(2.0, 4.0)]
        );
    }

    #[test]
    fn empty_and_garbage() {
        assert!(parse_metrics("").is_empty());
        assert!(parse_metrics("# just a comment\n\n   \n# UNKNOWN x y\n").is_empty());
    }
}
