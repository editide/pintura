use indexmap::IndexMap;
use regex::Regex;
use std::sync::OnceLock;

/// A value written by `YamlWriter`: maps, lists, or scalars.
#[derive(Debug, Clone, PartialEq)]
pub enum YamlValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
    List(Vec<YamlValue>),
    Map(IndexMap<String, YamlValue>),
}

impl From<bool> for YamlValue {
    fn from(v: bool) -> Self {
        Self::Bool(v)
    }
}

impl From<i32> for YamlValue {
    fn from(v: i32) -> Self {
        Self::Int(v as i64)
    }
}

impl From<i64> for YamlValue {
    fn from(v: i64) -> Self {
        Self::Int(v)
    }
}

impl From<f64> for YamlValue {
    fn from(v: f64) -> Self {
        Self::Float(v)
    }
}

impl From<String> for YamlValue {
    fn from(v: String) -> Self {
        Self::String(v)
    }
}

impl From<&str> for YamlValue {
    fn from(v: &str) -> Self {
        Self::String(v.to_string())
    }
}

impl From<Vec<YamlValue>> for YamlValue {
    fn from(v: Vec<YamlValue>) -> Self {
        Self::List(v)
    }
}

impl From<IndexMap<String, YamlValue>> for YamlValue {
    fn from(v: IndexMap<String, YamlValue>) -> Self {
        Self::Map(v)
    }
}

/// YAML in the repository's own style: block maps at the top, small maps and lists inline,
/// markup as literal blocks, and a blank line around each top-level key holding a block.
pub struct YamlWriter;

const WIDTH: usize = 110;

impl YamlWriter {
    pub fn write(map: &IndexMap<String, YamlValue>) -> String {
        format!("{}\n", Self::map(map, "", true))
    }

    /// A map as one entry of a top-level list, in block style whatever its length.
    pub fn item(map: &IndexMap<String, YamlValue>) -> String {
        let body = Self::map(map, "  ", false);
        format!("- {}", &body[2..])
    }

    /// The shortest digits that read back the same, with an exponent below 0.0001 and from 1E+17, as .NET writes them.
    pub fn number(value: f64) -> String {
        let scientific = format!("{value:e}");
        let (digits, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
        let exponent: i32 = exponent.parse().unwrap_or(0);
        if value == 0.0 {
            "0".to_string()
        } else if (-4..17).contains(&exponent) {
            value.to_string()
        } else {
            format!("{digits}E{}{:02}", if exponent < 0 { '-' } else { '+' }, exponent.abs())
        }
    }

    /// Text as a scalar in a block list or map: plain where it reads back as itself,
    /// double-quoted where it wouldn't, such as one starting with `#` or `[`.
    pub fn text(text: &str) -> String {
        Self::scalar(&YamlValue::String(text.to_string()), false)
    }

    /// Text as a double-quoted scalar, which reads back as the same text anywhere.
    pub fn quoted(text: &str) -> String {
        let mut out = String::with_capacity(text.len() + 2);
        out.push('"');
        for ch in text.chars() {
            match ch {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\u{0008}' => out.push_str("\\b"),
                '\u{000C}' => out.push_str("\\f"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                ' '..='~' => out.push(ch),
                _ if escaped_re().is_match(ch.encode_utf8(&mut [0; 4])) => {
                    for unit in ch.encode_utf16(&mut [0; 2]) {
                        out.push_str(&format!("\\u{unit:04X}"));
                    }
                }
                c => out.push(c),
            }
        }
        out.push('"');
        out
    }

    fn unprintable(ch: char) -> bool {
        (ch != '\n' && ch != '\t' && ch.is_control()) || matches!(ch, '\u{2028}' | '\u{2029}')
    }

    fn is_block(text: &str) -> bool {
        text.contains('\n') && !text.chars().any(Self::unprintable)
    }

    fn is_plain(text: &str, flow: bool) -> bool {
        if text.is_empty() {
            return false;
        }
        let first = text.chars().next().unwrap();
        let last = text.chars().next_back().unwrap();
        if first.is_whitespace()
            || last.is_whitespace()
            || text.contains('\n')
            || text.contains('\t')
            || text.chars().any(Self::unprintable)
        {
            return false;
        }
        if "-?:,[]{}#&*!|>'\"%@`".contains(first)
            || text.contains(": ")
            || text.contains(" #")
            || text.ends_with(':')
        {
            return false;
        }
        if flow && text.chars().any(|c| matches!(c, ',' | '[' | ']' | '{' | '}')) {
            return false;
        }
        !reserved_re().is_match(text) && (text.parse::<f64>().is_err() || text.eq_ignore_ascii_case("inf"))
    }

    fn scalar(value: &YamlValue, flow: bool) -> String {
        match value {
            YamlValue::Null => "null".to_string(),
            YamlValue::Bool(flag) => {
                if *flag {
                    "true".to_string()
                } else {
                    "false".to_string()
                }
            }
            YamlValue::Float(number) => Self::number(*number),
            YamlValue::Int(number) => number.to_string(),
            YamlValue::String(text) => {
                if Self::is_plain(text, flow) {
                    text.clone()
                } else {
                    Self::quoted(text)
                }
            }
            YamlValue::List(_) | YamlValue::Map(_) => unreachable!("not a scalar"),
        }
    }

    fn is_scalar(value: &YamlValue) -> bool {
        !matches!(value, YamlValue::List(_) | YamlValue::Map(_))
    }

    fn inline(value: &YamlValue) -> String {
        match value {
            YamlValue::List(list) => {
                let items: Vec<String> = list.iter().map(Self::inline).collect();
                format!("[{}]", items.join(", "))
            }
            YamlValue::Map(map) => {
                if map.is_empty() {
                    "{}".to_string()
                } else {
                    let items: Vec<String> = map
                        .iter()
                        .map(|(k, v)| format!("{k}: {}", Self::inline(v)))
                        .collect();
                    format!("{{ {} }}", items.join(", "))
                }
            }
            _ => Self::scalar(value, true),
        }
    }

    fn flat(value: &YamlValue, depth: usize) -> bool {
        if Self::is_scalar(value) {
            return !matches!(value, YamlValue::String(text) if Self::is_block(text));
        }
        if depth > 1 {
            return false;
        }
        match value {
            YamlValue::List(list) => list.iter().all(|item| Self::flat(item, depth + 1)),
            YamlValue::Map(map) => map.values().all(|item| Self::flat(item, depth + 1)),
            _ => true,
        }
    }

    fn block(text: &str, pad: &str) -> String {
        let indicator = if text.starts_with(' ') { "2" } else { "" };
        let (chomp, body) = match text.strip_suffix('\n') {
            Some(stripped) => ("", stripped),
            None => ("-", text),
        };
        let lines: Vec<String> = body
            .split('\n')
            .map(|line| {
                if line.is_empty() {
                    String::new()
                } else {
                    format!("{pad}{line}")
                }
            })
            .collect();
        format!("|{indicator}{chomp}\n{}", lines.join("\n"))
    }

    fn value(item: &YamlValue, pad: &str, room: isize) -> String {
        if let YamlValue::String(text) = item {
            if Self::is_block(text) {
                return format!(" {}", Self::block(text, pad));
            }
        }
        if Self::is_scalar(item) {
            return format!(" {}", Self::inline(item));
        }
        if Self::flat(item, 0) {
            let inlined = Self::inline(item);
            if length(&inlined) <= room {
                return format!(" {inlined}");
            }
        }
        match item {
            YamlValue::List(list) => format!("\n{}", Self::list(list, pad)),
            YamlValue::Map(map) => format!("\n{}", Self::map(map, pad, false)),
            _ => unreachable!(),
        }
    }

    fn map(map: &IndexMap<String, YamlValue>, pad: &str, spaced: bool) -> String {
        let mut lines: Vec<String> = Vec::new();
        let next_pad = format!("{pad}  ");
        for (key, item) in map {
            let room = WIDTH as isize - pad.len() as isize - length(key) - 2;
            let text = format!("{pad}{}:{}", Self::key(key), Self::value(item, &next_pad, room));
            let block = text.contains('\n');
            if spaced && block && !lines.is_empty() && !lines.last().unwrap().is_empty() {
                lines.push(String::new());
            }
            lines.push(text);
            if spaced && block {
                lines.push(String::new());
            }
        }
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines.join("\n")
    }

    fn key(key: &str) -> String {
        if Self::is_plain(key, true) || key.parse::<i32>().is_ok() {
            key.to_string()
        } else {
            Self::quoted(key)
        }
    }

    fn list(items: &[YamlValue], pad: &str) -> String {
        let mut out = String::new();
        let next_pad = format!("{pad}  ");
        for item in items {
            if !out.is_empty() {
                out.push('\n');
            }
            let room = WIDTH as isize - pad.len() as isize - 2;
            if Self::is_scalar(item) {
                out.push_str(&format!("{pad}- {}", Self::inline(item)));
                continue;
            }
            if Self::flat(item, 0) {
                let inlined = Self::inline(item);
                if length(&inlined) <= room {
                    out.push_str(&format!("{pad}- {inlined}"));
                    continue;
                }
            }
            let body = match item {
                YamlValue::List(nested) => Self::list(nested, &next_pad),
                YamlValue::Map(map) => Self::map(map, &next_pad, false),
                _ => unreachable!(),
            };
            out.push_str(&format!("{pad}- {}", &body[pad.len() + 2..]));
        }
        out
    }
}

/// A text's width on a line, in UTF-16 units.
fn length(text: &str) -> isize {
    text.encode_utf16().count() as isize
}

/// What a double-quoted scalar escapes besides its quotes and backslashes: anything unseen or unassigned, spaces other
/// than the plain one, and everything past the basic plane.
fn escaped_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"[\p{Cc}\p{Zs}\p{Zl}\p{Zp}\p{Co}\p{Cn}\x{FEFF}\x{10000}-\x{10FFFF}]").expect("valid regex")
    })
}

fn reserved_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^(true|false|yes|no|on|off|null|y|n|~)$").expect("valid regex")
    })
}
