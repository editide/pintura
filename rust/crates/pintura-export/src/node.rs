//! Reading the model's JSON, where `node[key]` answers null for whatever is missing, and so null means unset.

use pintura_model::json::clean_f64_i64;
use serde_json::{Map, Value};

pub type Object = Map<String, Value>;

pub fn items(node: &Value) -> &[Value] {
    node.as_array().map_or(&[], Vec::as_slice)
}

/// The number as JSON, whole ones without a point.
pub fn number(value: f64) -> Value {
    clean_f64_i64(value).map_or_else(|| Value::from(value), Value::from)
}

/// The model's notion of set: not missing, false, zero, or empty text.
pub fn truthy(node: &Value) -> bool {
    match node {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// Equality by value, so 1 is 1.0 and an object's keys come in any order.
pub fn same(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => left.as_f64() == right.as_f64(),
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len() && left.iter().zip(right).all(|(left, right)| same(left, right))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left.iter().all(|(key, value)| right.get(key).is_some_and(|other| same(value, other)))
        }
        _ => left == right,
    }
}

/// The node exactly as .NET's `JsonNode.ToJsonString` writes it, so its hashes match those the C# build stored.
pub fn dotnet_json(node: &Value) -> String {
    let mut text = String::new();
    write_dotnet(node, &mut text);
    text
}

fn write_dotnet(node: &Value, out: &mut String) {
    match node {
        Value::Null => out.push_str("null"),
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Number(number) => match number.as_f64() {
            Some(value) if number.is_f64() => out.push_str(&dotnet_number(value)),
            _ => out.push_str(&number.to_string()),
        },
        Value::String(text) => write_dotnet_string(text, out),
        Value::Array(entries) => {
            out.push('[');
            for (index, entry) in entries.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_dotnet(entry, out);
            }
            out.push(']');
        }
        Value::Object(entries) => {
            out.push('{');
            for (index, (key, value)) in entries.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_dotnet_string(key, out);
                out.push(':');
                write_dotnet(value, out);
            }
            out.push('}');
        }
    }
}

/// The shortest digits that read back the same, with an exponent below 1E-05 and from 1E+15.
fn dotnet_number(value: f64) -> String {
    let scientific = format!("{value:e}");
    let (digits, exponent) = scientific.split_once('e').expect("scientific notation has an exponent");
    let exponent: i32 = exponent.parse().expect("an exponent is a whole number");
    if (-5..15).contains(&exponent) {
        return value.to_string();
    }
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{digits}E{sign}{:02}", exponent.abs())
}

fn write_dotnet_string(text: &str, out: &mut String) {
    out.push('"');
    for letter in text.chars() {
        match letter {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' if !matches!(letter, '"' | '&' | '\'' | '+' | '<' | '>' | '`') => out.push(letter),
            _ => {
                for unit in letter.encode_utf16(&mut [0; 2]) {
                    out.push_str(&format!("\\u{unit:04X}"));
                }
            }
        }
    }
    out.push('"');
}
