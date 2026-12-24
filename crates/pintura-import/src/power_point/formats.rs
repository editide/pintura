//! Number and date formats: Excel's codes, and the numbers a table's cells spell, as the theme's named formats.

use std::sync::LazyLock;

use indexmap::IndexSet;
use pintura_export::node::{Object, number, same};
use pintura_export::vocabulary::date_to_pattern;
use pintura_model::NumberFormat;
use regex::Regex;
use serde_json::Value;

use super::{PowerPointMapping, take};
use crate::json::{integer, round_to, text};

static QUOTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""([^"]*)""#).expect("valid regex"));

impl PowerPointMapping<'_> {
    /// An Excel number code as a named format, or none for `General` or a code the format can't spell.
    pub(super) fn number_format(&mut self, code: &Value, place: &str) -> Option<String> {
        static NUMBER_CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[#,0.%]+$").expect("valid regex"));
        let code = code.as_str().filter(|code| *code != "General")?;
        let mut sections = code.split(';');
        let positive = sections.next().unwrap_or_default();
        let mut quoted: Vec<&str> =
            QUOTED.captures_iter(positive).filter_map(|found| Some(found.get(1)?.as_str())).collect();
        let mut prefix = String::new();
        if let (Some(quote), Some(digit)) = (positive.find('"'), positive.find(['#', '0']))
            && quote < digit
            && !quoted.is_empty()
        {
            prefix = quoted.remove(0).to_string();
        }
        let suffix = quoted.concat();
        let mut bare = QUOTED.replace_all(positive, "").replace("_)", "").replace(['\\', '(', ')'], "");
        if let Some(rest) = bare.strip_prefix('$') {
            prefix.insert(0, '$');
            bare = rest.to_string();
        }
        if !NUMBER_CODE.is_match(&bare) {
            self.find(
                place,
                format!("the number format {code} has no match in the format, so its numbers show unformatted"),
            );
            return None;
        }
        // Each comma after the last digit divides by a thousand.
        let digits = bare.trim_end_matches(',');
        let thousands = bare.len() - digits.len();
        let decimals = digits.split_once('.').map_or(0, |(_, places)| places.matches('0').count());
        let percent = digits.contains('%');
        let mut format = Object::new();
        let scale = if percent { 100.0 } else { 1.0 } / 1000_f64.powi(thousands as i32);
        if scale != 1.0 {
            format.insert("scale".to_string(), number(scale));
        }
        format.insert("decimals".to_string(), decimals.into());
        format.insert("separator".to_string(), digits.contains(',').into());
        if !prefix.is_empty() {
            format.insert("prefix".to_string(), prefix.into());
        }
        if percent || !suffix.is_empty() {
            let suffix = if percent { format!("%{suffix}") } else { suffix };
            format.insert("suffix".to_string(), suffix.into());
        }
        let parenthesized = sections.next().is_some_and(|negative| negative.contains('('));
        format.insert("negative".to_string(), if parenthesized { "parentheses" } else { "minus" }.into());
        let format = Value::Object(format);
        let hint = describe(&format);
        Some(self.format_name(format, &hint))
    }

    /// The name of a format alike, or `hint` for a new one.
    pub(super) fn format_name(&mut self, format: Value, hint: &str) -> String {
        if let Some((known, _)) = self.formats.iter().find(|(_, existing)| same(existing, &format)) {
            return known.clone();
        }
        let mut taken: IndexSet<String> = self.formats.keys().cloned().collect();
        let name = take(hint, "_", &mut taken);
        self.formats.insert(name.clone(), format);
        name
    }

    /// An Excel date code as a date pattern, or none when it has a time, a weekday, or a literal Y, M, or D.
    pub fn date_pattern(code: Option<&str>) -> Option<String> {
        static ESCAPED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^(?:\\(.)|"([^"]*)")"#).expect("valid regex"));
        static DATE_TOKEN: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^(?:[yY]+|[mM]+|[dD]+)").expect("valid regex"));
        const PARTS: [char; 3] = ['Y', 'M', 'D'];
        let mut rest = code.filter(|code| *code != "General")?;
        let mut pattern = String::new();
        while let Some(next) = rest.chars().next() {
            let length = if let Some(escaped) = ESCAPED.captures(rest) {
                let literal = escaped.get(1).or(escaped.get(2)).map_or("", |literal| literal.as_str());
                if literal.contains(PARTS) {
                    return None;
                }
                pattern.push_str(literal);
                escaped[0].len()
            } else if let Some(token) = DATE_TOKEN.find(rest) {
                pattern.push_str(date_to_pattern(&token.as_str().to_ascii_lowercase())?);
                token.len()
            } else if "-/ ,.'".contains(next) {
                pattern.push(next);
                next.len_utf8()
            } else {
                return None;
            };
            rest = &rest[length..];
        }
        pattern.contains(PARTS).then_some(pattern)
    }

    /// A cell's text as a number and the format that spells it back exactly, or none when none can.
    pub fn read_number(shown: &str) -> Option<(f64, Value)> {
        static SPELLED: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(concat!(
                r"^(?<open>\()?(?<minus>-)?(?<prefix>[$€£¥]?)(?<whole>[0-9]{1,3}(?:,[0-9]{3})+|[0-9]+)",
                r"(?:\.(?<fraction>[0-9]+))?(?<suffix>%|x|K|M|B)?(?<close>\))?$"
            ))
            .expect("valid regex")
        });
        let found = SPELLED.captures(shown)?;
        let group = |name: &str| found.name(name).map_or("", |group| group.as_str());
        let (open, minus) = (!group("open").is_empty(), !group("minus").is_empty());
        if open == group("close").is_empty() || (open && minus) {
            return None;
        }
        let (whole, fraction, suffix) = (group("whole"), group("fraction"), group("suffix"));
        let digits = whole.replace(',', "");
        let unsigned: f64 = format!("{digits}.{}", if fraction.is_empty() { "0" } else { fraction }).parse().ok()?;
        let signed = if open || minus { -unsigned } else { unsigned };
        let percent = suffix == "%";
        let value = if percent { round_to(signed / 100.0, fraction.len() as i32 + 2) } else { signed };
        let mut format = Object::new();
        if percent {
            format.insert("scale".to_string(), 100.into());
        }
        format.insert("decimals".to_string(), fraction.len().into());
        let separated = whole.contains(',') || digits.len() <= 3;
        format.insert("separator".to_string(), separated.into());
        for key in ["prefix", "suffix"] {
            if !group(key).is_empty() {
                format.insert(key.to_string(), group(key).into());
            }
        }
        let negative = if minus { "minus" } else { "parentheses" };
        format.insert("negative".to_string(), negative.into());
        let own = |key: &str| Some(group(key).to_string()).filter(|group| !group.is_empty());
        let spelled = NumberFormat {
            scale: percent.then_some(100.0),
            decimals: Some(fraction.len() as i32),
            separator: Some(if separated { "," } else { "" }.to_string()),
            prefix: own("prefix"),
            suffix: own("suffix"),
            negative: Some(negative.to_string()),
            ..NumberFormat::default()
        };
        (spelled.spell(value) == shown).then(|| (value, format.into()))
    }
}

/// A name for a format from what it spells, such as `percent` or `dollars_billions_1`.
pub fn describe(format: &Value) -> String {
    let suffix = text(format, "suffix").unwrap_or_default();
    let currency = match text(format, "prefix") {
        Some("$") => Some("dollars"),
        Some("€") => Some("euros"),
        Some("£") => Some("pounds"),
        Some("¥") => Some("yen"),
        _ => None,
    };
    let unit = match suffix.trim_start_matches('%').trim() {
        "B" | "bn" => Some("billions"),
        "M" | "m" | "mm" => Some("millions"),
        "K" | "k" => Some("thousands"),
        "x" => Some("multiple"),
        _ => None,
    };
    let percent = suffix.starts_with('%').then_some("percent");
    let mut words: Vec<String> = [currency, unit, percent].into_iter().flatten().map(str::to_string).collect();
    if words.is_empty() {
        words.push("number".to_string());
    }
    if let Some(decimals) = integer(format, "decimals").filter(|decimals| *decimals > 0) {
        words.push(decimals.to_string());
    }
    words.join("_")
}
