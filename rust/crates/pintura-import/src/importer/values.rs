//! Comparing the model's values, and writing them as YAML.

use std::sync::LazyLock;

use indexmap::IndexMap;
use pintura_export::node::{Object, dotnet_json, same};
use pintura_model::{ChartProperties, TableFormatting, TextProperties, YamlValue};
use regex::Regex;
use serde_json::Value;

use crate::json::{get, whole};

pub type YamlMap = IndexMap<String, YamlValue>;

pub const CHARACTER: [&str; 6] = TextProperties::CHARACTER;
pub const SIDES: [&str; 4] = ["border_top", "border_bottom", "border_left", "border_right"];

pub static PARAGRAPH_KEYS: LazyLock<Vec<&str>> =
    LazyLock::new(|| [&CHARACTER[..], &TextProperties::PARAGRAPH[..]].concat());

pub static CELL_KEYS: LazyLock<Vec<String>> = LazyLock::new(|| {
    let mut keys: Vec<String> = TableFormatting::TEXT.iter().map(|key| key.to_string()).collect();
    keys.push("fill".to_string());
    for side in SIDES {
        keys.push(side.to_string());
        keys.extend(["color", "width", "dash"].map(|part| format!("{side}.{part}")));
    }
    keys
});

pub fn is_chart_key(key: &str) -> bool {
    ChartProperties::KEYS.contains(&key)
}

/// What a key the JSON leaves out means, where both PowerPoint and Pintura default it; any other key the JSON leaves
/// out is the import's to choose.
fn default(key: &str) -> Value {
    match key {
        "bold" | "italic" | "underline" | "data_labels.bold" => false.into(),
        "space_before" | "space_after" => 0.into(),
        "line_spacing" => 1.into(),
        "wrap" => true.into(),
        "fit" | "legend" | "data_labels.show" | "markers.shape" => "none".into(),
        _ => Value::Null,
    }
}

/// The value wanted for a key, its default when the JSON leaves it out.
pub fn wanted(key: &str, value: &Value) -> Value {
    if value.is_null() { default(key) } else { value.clone() }
}

/// Whether a loaded value is the one wanted, a key the JSON leaves out being its default or free.
pub fn settled(key: &str, value: &Value, loaded: &Value) -> bool {
    if value.is_null() && default(key).is_null() {
        return true;
    }
    same(&wanted(key, value), &wanted(key, loaded))
}

/// The keys of `keys` whose loaded value isn't the one wanted, with the one wanted.
pub fn difference<K: AsRef<str>>(value: &Object, loaded: &Object, keys: &[K]) -> Object {
    keys.iter()
        .map(AsRef::as_ref)
        .filter(|key| !settled(key, get(value, key), get(loaded, key)))
        .map(|key| (key.to_string(), wanted(key, get(value, key))))
        .collect()
}

/// The value most of `values` share, ties going to the first seen, or null when most have none.
pub fn mode<'a>(values: impl IntoIterator<Item = &'a Value>) -> Value {
    let mut counts: IndexMap<String, (usize, &Value)> = IndexMap::new();
    for value in values {
        counts.entry(dotnet_json(value)).or_insert((0, value)).0 += 1;
    }
    let most = counts.values().map(|(count, _)| *count).max();
    counts.values().find(|(count, _)| Some(*count) == most).map_or(Value::Null, |(_, value)| (*value).clone())
}

/// Each key and value more than half the differences share.
pub fn consensus(differences: &[Object]) -> Object {
    let mut agreed = Object::new();
    let keys: indexmap::IndexSet<&String> = differences.iter().flat_map(|difference| difference.keys()).collect();
    for key in keys {
        let values: Vec<&Value> = differences.iter().filter_map(|difference| difference.get(key)).collect();
        let common = mode(values.iter().copied());
        let count = values.iter().filter(|value| same(value, &common)).count();
        if !common.is_null() && count * 2 > differences.len() {
            agreed.insert(key.clone(), common);
        }
    }
    agreed
}

/// Sets each of `values` a map doesn't have.
pub fn fill_in(map: &mut Object, values: Object) {
    for (key, value) in values {
        map.entry(key).or_insert(value);
    }
}

/// Dotted keys as nested maps: `stroke.color` and `stroke.width` as one `stroke`.
pub fn nest(own: &Object) -> YamlMap {
    let mut map = YamlMap::new();
    for (key, value) in own {
        let path = key_path(key);
        let (last, parents) = path.split_last().expect("a key has a part");
        let mut target = &mut map;
        for part in parents {
            let nested = target.entry(part.to_string()).or_insert(YamlValue::Null);
            if !matches!(nested, YamlValue::Map(_)) {
                *nested = YamlValue::Map(YamlMap::new());
            }
            let YamlValue::Map(inner) = nested else { unreachable!("made a map above") };
            target = inner;
        }
        target.insert(last.to_string(), yaml(value));
    }
    map
}

/// A dotted key's parts, with a point's category whole, dots and all: `points.{category}.color` or `.outline`, or
/// `.data_labels.`, `.markers.`, or `.outline.` and a key after it.
fn key_path(key: &str) -> Vec<&str> {
    static POINT_GROUP_KEY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\.(?:data_labels|markers|outline)\.[^.]+$").expect("valid regex"));
    let Some(rest) = key.strip_prefix("points.") else {
        return key.split('.').collect();
    };
    let Some(end) = POINT_GROUP_KEY.find(rest).map(|found| found.start()).or_else(|| rest.rfind('.')) else {
        return vec!["points", rest];
    };
    let mut path = vec!["points", &rest[..end]];
    path.extend(rest[end + 1..].split('.'));
    path
}

/// A JSON value as YAML writes it: colors and fonts as their names, and maps key by key.
pub fn yaml(node: &Value) -> YamlValue {
    match node {
        Value::Null => YamlValue::Null,
        Value::Bool(flag) => YamlValue::Bool(*flag),
        Value::Number(number) => YamlValue::Float(number.as_f64().unwrap_or_default()),
        Value::String(text) => YamlValue::String(text.clone()),
        Value::Array(list) => YamlValue::List(list.iter().map(yaml).collect()),
        Value::Object(map) => {
            if let Some(family) = get(map, "family").as_str() {
                return family.into();
            }
            if ["theme", "hex", "none"].iter().any(|key| map.contains_key(*key)) {
                return color_name(map).into();
            }
            YamlValue::Map(map.iter().map(|(key, value)| (snake(key), yaml(value))).collect())
        }
    }
}

fn color_name(color: &Object) -> String {
    if !get(color, "none").is_null() {
        return "none".to_string();
    }
    if let Some(hex) = get(color, "hex").as_str() {
        return hex.to_string();
    }
    let name = get(color, "theme").as_str().unwrap_or_default();
    ["lighter", "darker"]
        .iter()
        .find_map(|step| whole(get(color, step)).map(|amount| format!("{name} {step} {amount}")))
        .unwrap_or_else(|| name.to_string())
}

fn snake(key: &str) -> String {
    let mut written = String::new();
    for letter in key.chars() {
        if letter.is_ascii_uppercase() {
            written.push('_');
        }
        written.push(letter.to_ascii_lowercase());
    }
    written
}
