//! The tools' values as the model's: layers, colors, fonts, and properties.

use std::sync::LazyLock;

use icu_normalizer::DecomposingNormalizerBorrowed;
use indexmap::IndexMap;
use pintura_export::node::{Object, dotnet_json, items, number};
use pintura_export::vocabulary::{CHARACTER_FLAGS, autofit_to_model, scheme_to_model};
use pintura_model::ColorMath;
use regex::Regex;
use serde_json::{Value, json};

use super::PowerPointMapping;
use crate::json::{entries, flag, float, numbers, round, text};

/// The styles a paragraph takes from the slide and element around it.
#[derive(Debug, Clone, Default)]
pub struct Layers {
    pub text: Value,
    pub paragraph: Value,
    pub bullet: Value,
}

impl Layers {
    /// A slide's, layout's, or table's own defaults.
    pub fn of(read: &Value) -> Self {
        Self {
            text: read["default_text_style"].clone(),
            paragraph: read["default_paragraph_style"].clone(),
            bullet: read["default_bullet"].clone(),
        }
    }

    /// These with the defaults of an element, a row, or a cell over them.
    pub fn over(&self, element: &Value) -> Self {
        Self {
            text: merge(&[&self.text, &element["default_text_style"]]),
            paragraph: merge(&[&self.paragraph, &element["default_paragraph_style"]]),
            bullet: merge(&[&self.bullet, &element["default_bullet"]]),
        }
    }
}

/// Layers merged key by key, a color replacing the one below it whole, since a theme color without a step leaves out
/// the step it replaces.
pub fn merge(layers: &[&Value]) -> Value {
    let mut result = Object::new();
    for (key, value) in layers.iter().flat_map(|layer| entries(layer)) {
        let merged = match result.get(key) {
            Some(existing) if existing.is_object() && value.is_object() && !is_color(value) => {
                merge(&[existing, value])
            }
            _ => value.clone(),
        };
        result.insert(key.clone(), merged);
    }
    Value::Object(result)
}

fn is_color(value: &Value) -> bool {
    let keys = entries(value);
    keys.contains_key("scheme") || keys.contains_key("rgb")
}

/// The value most of `entries` share, each weighed by its weight, ties going to the first seen; null when none has a
/// value.
pub fn mode(entries: impl IntoIterator<Item = (Value, f64)>) -> Value {
    let mut weights: IndexMap<String, (f64, Value)> = IndexMap::new();
    for (value, weight) in entries.into_iter().filter(|(value, _)| !value.is_null()) {
        weights.entry(dotnet_json(&value)).or_insert((0.0, value)).0 += weight;
    }
    let mut most: Option<(f64, Value)> = None;
    for (weight, value) in weights.into_values() {
        if most.as_ref().is_none_or(|(heaviest, _)| weight > *heaviest) {
            most = Some((weight, value));
        }
    }
    most.map_or(Value::Null, |(_, value)| value)
}

/// `value`, or `fallback` where it is null.
pub fn or(value: Value, fallback: impl Into<Value>) -> Value {
    if value.is_null() { fallback.into() } else { value }
}

/// Whether a mapped color, fill, or stroke is there and draws.
pub fn draws(color: &Value) -> bool {
    color.is_object() && color["none"].is_null()
}

impl PowerPointMapping<'_> {
    /// A color the tools read as the model's: a theme color with its step, a hex, or `none`. Null has none.
    pub fn color(&mut self, value: &Value, place: &str) -> Value {
        match value {
            Value::String(plain) if plain == "transparent" => return json!({ "none": true }),
            Value::String(plain) => return json!({ "hex": plain.to_uppercase() }),
            Value::Object(_) => {}
            _ => return Value::Null,
        }
        let luminance = float(value, "luminance_mod");
        let offset = float(value, "luminance_off");
        let tint = float(value, "tint");
        let scheme = text(value, "scheme");
        let themed = scheme.and_then(scheme_to_model);
        if let (Some(themed), None) = (themed, tint) {
            match (luminance, offset) {
                (None, None) => return json!({ "theme": themed }),
                (Some(luminance), Some(offset))
                    if (luminance + offset - 100.0).abs() < 0.5 && (offset - offset.round_ties_even()).abs() < 0.01 =>
                {
                    return json!({ "theme": themed, "lighter": offset.round_ties_even() as i64 });
                }
                (Some(luminance), None) if (luminance - luminance.round_ties_even()).abs() < 0.01 => {
                    return json!({ "theme": themed, "darker": (100.0 - luminance).round_ties_even() as i64 });
                }
                _ => {}
            }
        }
        let base = text(value, "rgb").map(str::to_string).or_else(|| self.hex.get(scheme?).cloned());
        let Some(base) = base else {
            self.find(place, format!("color {} has no mapping", dotnet_json(value)));
            return Value::Null;
        };
        if luminance.is_none() && offset.is_none() && tint.is_none() {
            return json!({ "hex": base.to_uppercase() });
        }
        let (luminance, offset) = (luminance.unwrap_or(100.0), offset.unwrap_or(0.0));
        if let Some(themed) = themed {
            let step = match tint {
                None => format!("at luminance {luminance}/{offset}"),
                Some(tint) => format!("at a {tint}% tint"),
            };
            self.find(place, format!("{themed} {step} has no step in the format, so it is fixed as hex"));
        }
        let (hue, saturation, mut lightness) = ColorMath::to_hsl(&base);
        if let Some(tint) = tint {
            lightness += (1.0 - lightness) * (1.0 - tint / 100.0);
        }
        lightness = (lightness * luminance / 100.0 + offset / 100.0).clamp(0.0, 1.0);
        json!({ "hex": ColorMath::from_hsl(hue, saturation, lightness) })
    }

    pub fn font(&self, family: &str) -> Value {
        if family.starts_with("+mj") || (family == self.heading_font && family != self.body_font) {
            json!({ "theme": "heading" })
        } else if family.starts_with("+mn") || family == self.body_font {
            json!({ "theme": "body" })
        } else {
            json!({ "family": family })
        }
    }

    /// A text style the tools read as character properties, with bold, italic, and underline only when on.
    pub fn character(&mut self, style: &Value, place: &str) -> Object {
        let mut result = Object::new();
        if let Some(family) = text(style, "font_family") {
            result.insert("font".to_string(), self.font(family));
        }
        if let Some(size) = float(style, "font_size") {
            result.insert("size".to_string(), number(round(size)));
        }
        let color = self.color(&style["font_color"], place);
        if draws(&color) {
            result.insert("color".to_string(), color);
        }
        for (key, read) in CHARACTER_FLAGS {
            if flag(style, read) == Some(true) {
                result.insert(key.to_string(), true.into());
            }
        }
        result
    }

    pub fn fill(&mut self, style: &Value, place: &str) -> Value {
        self.color(&style["fill"], place)
    }

    /// A stroke as the model's dotted keys, or `stroke: none`, or null where the style says nothing of one.
    pub fn stroke(&mut self, style: &Value, place: &str) -> Value {
        let border = &style["border_color"];
        if border.is_null() {
            return Value::Null;
        }
        let weight = float(style, "border_weight");
        if border == "transparent" || weight == Some(0.0) {
            return json!({ "stroke": "none" });
        }
        let mut stroke = Object::new();
        let color = self.color(border, place);
        if color.is_object() {
            stroke.insert("stroke.color".to_string(), color);
        }
        if let Some(weight) = weight {
            stroke.insert("stroke.width".to_string(), number(round(weight)));
        }
        if let Some(dash) = dash(&style["border_dash_type"]) {
            stroke.insert("stroke.dash".to_string(), dash.into());
        }
        Value::Object(stroke)
    }

    /// A border as `outline.color`, `outline.width`, and `outline.dash`, or null for none. A width PowerPoint leaves
    /// out is its 0.75 points, Pintura's default too, and a solid border is left solid unless `solid` says so, as a
    /// point must over a dashed series.
    pub fn outline(&mut self, border: &Value, place: &str, solid: bool) -> Value {
        let color = self.color(&border["color"], place);
        if !draws(&color) {
            return Value::Null;
        }
        let mut outline = json!({
            "outline.color": color,
            "outline.width": number(float(border, "weight").unwrap_or(0.75)),
        });
        if let Some(dash) = dash(&border["dash_type"]).or(solid.then_some("solid")) {
            outline["outline.dash"] = dash.into();
        }
        outline
    }
}

pub fn dash(kind: &Value) -> Option<&'static str> {
    match kind.as_str()? {
        "solid" => None,
        dotted if dotted.contains("dot") => Some("dot"),
        _ => Some("dash"),
    }
}

pub fn paragraph_properties(style: &Value) -> Object {
    let mut result = Object::new();
    if let Some(align) = text(style, "alignment") {
        let align = if matches!(align, "justified" | "distributed") { "justify" } else { align };
        result.insert("align".to_string(), align.into());
    }
    for (key, absent) in [("space_before", 0.0), ("space_after", 0.0), ("line_spacing", 1.0)] {
        if let Some(space) = float(style, key).filter(|space| (space - absent).abs() > 0.005) {
            result.insert(key.to_string(), number(round(space)));
        }
    }
    result
}

pub fn box_properties(layout: &Value, autofit: Option<&str>, wrap: Option<bool>) -> Object {
    let mut result = Object::new();
    if let Some(valign) = text(layout, "vertical_alignment") {
        let valign = if valign == "center" { "middle" } else { valign };
        result.insert("valign".to_string(), valign.into());
    }
    let margins = ["margin_left", "margin_top", "margin_right", "margin_bottom"].map(|key| float(layout, key));
    if let [Some(left), Some(top), Some(right), Some(bottom)] = margins {
        result.insert("insets".to_string(), numbers(&[left, top, right, bottom].map(round)));
    }
    if let Some(fit) = autofit.and_then(autofit_to_model) {
        result.insert("fit".to_string(), fit.into());
    }
    if wrap == Some(false) {
        result.insert("wrap".to_string(), false.into());
    }
    result
}

pub fn frame(element: &Value) -> Value {
    let (at, size) = (&element["position"], &element["size"]);
    let sides = [float(at, "left"), float(at, "top"), float(size, "width"), float(size, "height")];
    numbers(&sides.map(|side| round(side.unwrap_or(0.0))))
}

/// The words of a text component on one line.
pub fn words(component: &Value) -> String {
    let paragraph = |own: &Value| items(&own["runs"]).iter().filter_map(|run| text(run, "text")).collect::<String>();
    let lines: Vec<String> = items(&component["paragraph_list"]).iter().map(paragraph).collect();
    lines.join(" ").trim().to_string()
}

/// The first five words of a name, hyphenated, or none when it has no word.
pub fn kebab(name: &str) -> Option<String> {
    // Letters past the basic plane count as symbols, as they do to .NET, so both builds name a slide's file alike.
    static NON_WORD: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[^\p{L}\p{Mn}\p{Nd}\p{Pc}-]|[\x{10000}-\x{10FFFF}]").expect("valid regex"));
    let lower: String = name.chars().map(lowercase).collect();
    let decomposed = DecomposingNormalizerBorrowed::new_nfkd().normalize(&lower).into_owned();
    let spaced = NON_WORD.replace_all(&decomposed, " ");
    let parts: Vec<&str> = spaced.split([' ', '_', '-']).filter(|part| !part.is_empty()).take(5).collect();
    (!parts.is_empty()).then(|| parts.join("-"))
}

/// A letter's one-letter lowercase, without the forms that depend on its neighbors or add a letter.
fn lowercase(letter: char) -> char {
    let mut lower = letter.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(only), None) => only,
        _ => letter,
    }
}
