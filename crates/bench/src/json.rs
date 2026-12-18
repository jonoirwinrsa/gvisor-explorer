use serde_json::Value;

use crate::{Measure, Workload};

pub struct Ctx<'a> {
    pub source: &'a str,
}

impl Ctx<'_> {
    pub fn push(
        &self,
        out: &mut Vec<Measure>,
        workload: Workload,
        name: impl Into<String>,
        value: Option<f64>,
        unit: &str,
        higher_is_better: bool,
    ) {
        if let Some(value) = value.filter(|v| v.is_finite()) {
            out.push(Measure {
                workload,
                name: name.into(),
                value,
                unit: unit.to_string(),
                higher_is_better,
                source: self.source.to_string(),
            });
        }
    }
}

pub fn get<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(v, |cur, key| cur.get(*key))
}

pub fn num(v: &Value, path: &[&str]) -> Option<f64> {
    get(v, path)?.as_f64().filter(|n| n.is_finite())
}

pub fn items<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}
