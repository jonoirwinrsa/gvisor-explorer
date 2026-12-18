use anyhow::{bail, Context, Result};
use serde_json::{Map, Value};

const MAX_VALUES: usize = 1000;
const MAX_FILES: usize = 64;
const MAX_META: usize = 256;
const MAX_STR: usize = 4096;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    pub runsc_version: String,
    pub workload: String,
    pub cache_dropped: bool,
    pub cold: Vec<ColdSample>,
    pub checkpoint_ms: Vec<f64>,
    pub restore_ms: Vec<f64>,
    pub restore_full_ms: Vec<f64>,
    pub files: Vec<ImageFile>,
    pub compressed: Option<Compressed>,
    pub metadata: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColdSample {
    pub start_ms: f64,
    pub setup_ms: f64,
    pub total_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageFile {
    pub name: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Compressed {
    pub checkpoint_ms: Vec<f64>,
    pub restore_ms: Vec<f64>,
    pub files: Vec<ImageFile>,
}

pub fn median(xs: &[f64]) -> Option<f64> {
    let mut v: Vec<f64> = xs.iter().copied().filter(|x| !x.is_nan()).collect();
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    if n % 2 == 1 {
        Some(v[n / 2])
    } else {
        Some((v[n / 2 - 1] + v[n / 2]) / 2.0)
    }
}

impl Report {
    pub fn cold_median(&self) -> Option<ColdSample> {
        let start_ms = median(&self.cold.iter().map(|c| c.start_ms).collect::<Vec<_>>())?;
        let setup_ms = median(&self.cold.iter().map(|c| c.setup_ms).collect::<Vec<_>>())?;
        let total_ms = median(&self.cold.iter().map(|c| c.total_ms).collect::<Vec<_>>())?;
        Some(ColdSample {
            start_ms,
            setup_ms,
            total_ms,
        })
    }

    pub fn image_bytes(&self) -> u64 {
        sum_bytes(&self.files)
    }
}

impl Compressed {
    pub fn image_bytes(&self) -> u64 {
        sum_bytes(&self.files)
    }
}

fn sum_bytes(files: &[ImageFile]) -> u64 {
    files.iter().fold(0u64, |a, f| a.saturating_add(f.bytes))
}

pub fn parse_report(bytes: &[u8]) -> Result<Report> {
    let root: Value = serde_json::from_slice(bytes).context("checkpoint.json is not valid JSON")?;
    let Some(obj) = root.as_object() else {
        bail!("checkpoint.json is not a JSON object");
    };
    if obj.get("tool").and_then(Value::as_str) != Some("gx-checkpoint") {
        bail!("checkpoint.json was not written by gx-checkpoint");
    }
    let compressed = obj
        .get("compressed")
        .and_then(Value::as_object)
        .map(|c| Compressed {
            checkpoint_ms: ms_array(c.get("checkpoint_ms")),
            restore_ms: ms_array(c.get("restore_ms")),
            files: files(c.get("files")),
        });
    Ok(Report {
        runsc_version: string(obj.get("runsc_version")),
        workload: string(obj.get("workload")),
        cache_dropped: obj.get("cache_dropped").and_then(Value::as_bool).unwrap_or(false),
        cold: cold(obj.get("cold")),
        checkpoint_ms: ms_array(obj.get("checkpoint_ms")),
        restore_ms: ms_array(obj.get("restore_ms")),
        restore_full_ms: ms_array(obj.get("restore_full_ms")),
        files: files(obj.get("files")),
        compressed,
        metadata: metadata(obj.get("metadata")),
    })
}

fn truncate(s: &str) -> String {
    if s.len() <= MAX_STR {
        return s.to_string();
    }
    let mut end = MAX_STR;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

fn string(v: Option<&Value>) -> String {
    v.and_then(Value::as_str).map(truncate).unwrap_or_default()
}

fn ms(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64).filter(|x| x.is_finite() && *x >= 0.0)
}

fn ms_array(v: Option<&Value>) -> Vec<f64> {
    let Some(arr) = v.and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter().take(MAX_VALUES).filter_map(|x| ms(Some(x))).collect()
}

fn cold(v: Option<&Value>) -> Vec<ColdSample> {
    let Some(arr) = v.and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .take(MAX_VALUES)
        .filter_map(|s| {
            let o = s.as_object()?;
            Some(ColdSample {
                start_ms: ms(o.get("start_ms"))?,
                setup_ms: ms(o.get("setup_ms"))?,
                total_ms: ms(o.get("total_ms"))?,
            })
        })
        .collect()
}

fn files(v: Option<&Value>) -> Vec<ImageFile> {
    let Some(arr) = v.and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .take(MAX_FILES)
        .filter_map(|f| {
            let o = f.as_object()?;
            Some(ImageFile {
                name: truncate(o.get("name")?.as_str()?),
                bytes: o.get("bytes")?.as_u64()?,
            })
        })
        .collect()
}

fn metadata(v: Option<&Value>) -> Vec<(String, String)> {
    let Some(obj) = v.and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut out: Vec<(String, String)> = sorted(obj)
        .into_iter()
        .filter_map(|(k, v)| {
            let val = match v {
                Value::String(s) => truncate(s),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => return None,
            };
            Some((truncate(k), val))
        })
        .take(MAX_META)
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn sorted(obj: &Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut v: Vec<_> = obj.iter().collect();
    v.sort_by(|a, b| a.0.cmp(b.0));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &[u8] = include_bytes!("../../../fixtures/checkpoint.json");

    #[test]
    fn fixture_round_trip() {
        let r = parse_report(FIXTURE).unwrap();
        assert_eq!(r.runsc_version, "release-20261214.0");
        assert!(r.cache_dropped);
        assert_eq!(r.cold.len(), 3);
        assert_eq!(r.checkpoint_ms, vec![170.3, 165.9, 174.8]);
        assert_eq!(r.restore_ms.len(), 3);
        assert_eq!(r.restore_full_ms.len(), 3);
        assert_eq!(r.files.len(), 3);
        assert_eq!(r.image_bytes(), 129451 + 549232640 + 12574);
        let c = r.compressed.as_ref().unwrap();
        assert_eq!(c.checkpoint_ms.len(), 3);
        assert_eq!(c.image_bytes(), 67912390 + 18211840 + 12574);
        assert_eq!(r.metadata.len(), 8);
        let keys: Vec<_> = r.metadata.iter().map(|(k, _)| k.as_str()).collect();
        let mut sorted = keys.clone();
        sorted.sort();
        assert_eq!(keys, sorted);
    }

    #[test]
    fn cold_median_per_field() {
        let r = parse_report(FIXTURE).unwrap();
        let m = r.cold_median().unwrap();
        assert_eq!(m.start_ms, 410.2);
        assert_eq!(m.setup_ms, 640.8);
        assert_eq!(m.total_ms, 1090.4);
        assert!(Report::default().cold_median().is_none());
    }

    #[test]
    fn medians() {
        assert_eq!(median(&[]), None);
        assert_eq!(median(&[3.0]), Some(3.0));
        assert_eq!(median(&[3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), Some(2.5));
        assert_eq!(median(&[f64::NAN, 5.0, f64::NAN]), Some(5.0));
        assert_eq!(median(&[f64::NAN]), None);
    }

    #[test]
    fn rejects_wrong_tool_and_garbage() {
        assert!(parse_report(br#"{"tool":"other"}"#).is_err());
        assert!(parse_report(br#"{}"#).is_err());
        assert!(parse_report(b"").is_err());
        assert!(parse_report(b"[]").is_err());
        assert!(parse_report(&[0xff, 0xfe, 0x00, 0x80]).is_err());
        assert!(parse_report(br#"{"tool":1}"#).is_err());
    }

    #[test]
    fn minimal_defaults() {
        let r = parse_report(br#"{"tool":"gx-checkpoint"}"#).unwrap();
        assert_eq!(r, Report::default());
        assert!(r.compressed.is_none());
    }

    #[test]
    fn drops_bad_values() {
        let r = parse_report(
            br#"{"tool":"gx-checkpoint","checkpoint_ms":[1.0,-2.0,"x",null,3.0],
            "cold":[{"start_ms":1,"setup_ms":2,"total_ms":3},{"start_ms":-1,"setup_ms":2,"total_ms":3},
            {"start_ms":1,"setup_ms":2}]}"#,
        )
        .unwrap();
        assert_eq!(r.checkpoint_ms, vec![1.0, 3.0]);
        assert_eq!(r.cold.len(), 1);
    }

    #[test]
    fn deeply_wrong_types() {
        let r = parse_report(
            br#"{"tool":"gx-checkpoint","runsc_version":5,"cache_dropped":"yes","cold":{"a":1},
            "checkpoint_ms":"no","files":[1,{"name":2,"bytes":"x"},{"name":"a","bytes":-1}],
            "compressed":[],"metadata":[1,2]}"#,
        )
        .unwrap();
        assert_eq!(r, Report::default());
        let r = parse_report(br#"{"tool":"gx-checkpoint","compressed":{"files":7}}"#).unwrap();
        assert_eq!(r.compressed, Some(Compressed::default()));
    }

    #[test]
    fn caps() {
        let big: Vec<String> = (0..5000).map(|i| i.to_string()).collect();
        let files: Vec<String> = (0..200)
            .map(|i| format!(r#"{{"name":"f{i}","bytes":{i}}}"#))
            .collect();
        let meta: Vec<String> = (0..600).map(|i| format!(r#""k{i:04}":{i}"#)).collect();
        let doc = format!(
            r#"{{"tool":"gx-checkpoint","restore_ms":[{}],"files":[{}],"metadata":{{{}}}}}"#,
            big.join(","),
            files.join(","),
            meta.join(",")
        );
        let r = parse_report(doc.as_bytes()).unwrap();
        assert_eq!(r.restore_ms.len(), 1000);
        assert_eq!(r.files.len(), 64);
        assert_eq!(r.metadata.len(), 256);
    }

    #[test]
    fn metadata_values() {
        let long = "é".repeat(5000);
        let doc = format!(
            r#"{{"tool":"gx-checkpoint","metadata":{{"b":"x","a":12,"c":true,"d":null,"e":[1],"f":{{}},"long":"{long}"}}}}"#
        );
        let r = parse_report(doc.as_bytes()).unwrap();
        let keys: Vec<_> = r.metadata.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, vec!["a", "b", "c", "long"]);
        assert_eq!(r.metadata[0].1, "12");
        assert_eq!(r.metadata[2].1, "true");
        assert!(r.metadata[3].1.len() <= 4096);
        assert!(r.metadata[3].1.chars().all(|c| c == 'é'));
    }

    #[test]
    fn image_bytes_saturates() {
        let r = Report {
            files: vec![
                ImageFile {
                    name: "a".into(),
                    bytes: u64::MAX,
                },
                ImageFile {
                    name: "b".into(),
                    bytes: 10,
                },
            ],
            ..Default::default()
        };
        assert_eq!(r.image_bytes(), u64::MAX);
        let c = Compressed {
            files: r.files.clone(),
            ..Default::default()
        };
        assert_eq!(c.image_bytes(), u64::MAX);
    }

    #[test]
    fn deep_nesting_does_not_panic() {
        let doc = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
        let _ = parse_report(doc.as_bytes());
    }
}
