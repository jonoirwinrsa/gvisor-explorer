use serde_json::Value;

use crate::json::items;

const MAX_RESULTS: usize = 10_000;
const MAX_TEXT: usize = 4096;

#[derive(Debug, Clone, PartialEq)]
pub struct ProbeResult {
    pub name: String,
    pub category: String,
    pub ok: bool,
    pub errno: Option<String>,
    pub detail: String,
}

pub fn parse_probe(bytes: &[u8]) -> Result<Vec<ProbeResult>, String> {
    if bytes.len() > crate::MAX_FILE_BYTES {
        return Err(format!(
            "probe.json: file larger than {} MiB",
            crate::MAX_FILE_BYTES >> 20
        ));
    }
    let root: Value = serde_json::from_slice(bytes).map_err(|e| format!("probe.json: {e}"))?;
    Ok(items(&root, "results")
        .iter()
        .take(MAX_RESULTS)
        .filter_map(|r| {
            let name = text(r, "name")?;
            Some(ProbeResult {
                name,
                category: text(r, "category").unwrap_or_default(),
                ok: r.get("ok").and_then(Value::as_bool).unwrap_or(false),
                errno: text(r, "errno"),
                detail: text(r, "detail").unwrap_or_default(),
            })
        })
        .collect())
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(|s| s.chars().take(MAX_TEXT).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture() {
        let rs = parse_probe(include_bytes!("../../../fixtures/bench/probe.json")).unwrap();
        assert_eq!(rs.len(), 4);
        assert_eq!(rs[0].name, "io_uring_setup");
        assert!(!rs[0].ok);
        assert_eq!(rs[0].errno.as_deref(), Some("ENOSYS"));
        assert_eq!(rs[1].errno, None);
        assert!(rs[1].ok);
        assert_eq!(rs[2].category, "procfs");
    }

    #[test]
    fn tolerates_wrong_shapes() {
        assert!(parse_probe(b"{}").unwrap().is_empty());
        assert!(parse_probe(b"[1,2]").unwrap().is_empty());
        let rs = parse_probe(br#"{"results":[1,{"ok":true},{"name":"a","ok":"yes","errno":5}]}"#).unwrap();
        assert_eq!(rs.len(), 1);
        assert!(!rs[0].ok);
        assert_eq!(rs[0].errno, None);
        assert!(parse_probe(b"nope").is_err());
    }

    #[test]
    fn truncates_long_text() {
        let long = "x".repeat(100_000);
        let json = format!(r#"{{"results":[{{"name":"a","detail":"{long}"}}]}}"#);
        assert_eq!(
            parse_probe(json.as_bytes()).unwrap()[0].detail.chars().count(),
            MAX_TEXT
        );
    }
}
