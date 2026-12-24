//! Shorthand for reading and building the JSON of decks and models, over `pintura_export::node`.

use std::path::Path;
use std::sync::LazyLock;

use pintura_export::node::{Object, number};
use serde_json::Value;

static EMPTY: LazyLock<Object> = LazyLock::new(Object::new);

/// The node's keys, none for anything but an object.
pub fn entries(node: &Value) -> &Object {
    node.as_object().unwrap_or(&EMPTY)
}

/// The value under a key, null when it is missing.
pub fn get<'a>(map: &'a Object, key: &str) -> &'a Value {
    map.get(key).unwrap_or(&Value::Null)
}

/// The first of `nodes` that isn't null.
pub fn first<'a>(nodes: &[&'a Value]) -> &'a Value {
    nodes.iter().copied().find(|node| !node.is_null()).unwrap_or(&Value::Null)
}

pub fn text<'a>(node: &'a Value, key: &str) -> Option<&'a str> {
    node[key].as_str()
}

pub fn float(node: &Value, key: &str) -> Option<f64> {
    node[key].as_f64()
}

pub fn integer(node: &Value, key: &str) -> Option<i64> {
    whole(&node[key])
}

pub fn whole(node: &Value) -> Option<i64> {
    node.as_i64().or_else(|| node.as_f64().filter(|value| value.fract() == 0.0).map(|value| value as i64))
}

pub fn flag(node: &Value, key: &str) -> Option<bool> {
    node[key].as_bool()
}

pub fn strings(node: &Value) -> Vec<String> {
    node.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
}

/// Rounded to `digits` places, halves going to the even neighbor.
pub fn round_to(value: f64, digits: i32) -> f64 {
    let power = 10_f64.powi(digits);
    (value * power).round_ties_even() / power
}

pub fn round(value: f64) -> f64 {
    round_to(value, 2)
}

pub fn numbers(values: &[f64]) -> Value {
    Value::Array(values.iter().copied().map(number).collect())
}

/// A text's length in UTF-16 units, as PowerPoint counts it and as the C# build weighs it.
pub fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// A path's file name split before its extension's dot.
pub fn split_name(path: &str) -> (&str, &str) {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rfind('.').map_or((name, ""), |dot| name.split_at(dot))
}

pub fn file_name(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Eight characters no other run or call picks, for naming a folder of one's own.
pub fn unique_suffix() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    format!("{:08x}", RandomState::new().build_hasher().finish() as u32)
}

/// Keeps the first of each finding.
pub fn distinct(findings: Vec<String>) -> Vec<String> {
    findings.into_iter().collect::<indexmap::IndexSet<String>>().into_iter().collect()
}
