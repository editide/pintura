use serde_json::{Value, json};

use crate::node::{Object, items, number, same, truthy};
use crate::vocabulary::{CHARACTER_FLAGS, is_numbered, scheme_to_tool};

/// JavaScript's rounding, half up.
pub(super) fn round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// Lighter n is PowerPoint's "Lighter n%": luminance modulated by 100 - n and offset by n.
pub fn color(model: &Value, opacity: &Value) -> Value {
    if model.is_null() || truthy(&model["none"]) {
        return json!("transparent");
    }
    let mut result = Object::new();
    if truthy(&model["hex"]) {
        result.insert("rgb".into(), model["hex"].clone());
    } else if let Some(scheme) = model["theme"].as_str().and_then(scheme_to_tool) {
        result.insert("scheme".into(), json!(scheme));
    }
    if let Some(lighter) = model["lighter"].as_f64() {
        result.insert("luminance_mod".into(), number(100.0 - lighter));
        result.insert("luminance_off".into(), number(lighter));
    }
    if let Some(darker) = model["darker"].as_f64() {
        result.insert("luminance_mod".into(), number(100.0 - darker));
    }
    if !opacity.is_null() {
        result.insert("alpha".into(), opacity.clone());
    }
    Value::Object(result)
}

pub(super) fn solid(model: &Value) -> Value {
    color(model, &Value::Null)
}

pub fn font(model: &Value) -> Value {
    match model["theme"].as_str() {
        Some("heading") => json!("+mj-lt"),
        Some("body") => json!("+mn-lt"),
        _ => model["family"].clone(),
    }
}

/// With a base, only what differs from it: what a placeholder inherits stays inherited.
pub fn text_style(properties: &Value, base: &Value) -> Object {
    let mut style = Object::new();
    let mut write = |key: &str, name: &str, convert: fn(&Value) -> Value, flag: bool| {
        let (own, inherited) = (&properties[key], &base[key]);
        if !base.is_null() && same(own, inherited) {
            return;
        }
        if !own.is_null() {
            style.insert(name.into(), convert(own));
        } else if inherited.is_boolean() || (base.is_null() && flag) {
            style.insert(name.into(), json!(false));
        }
    };
    write("font", "font_family", font, false);
    write("size", "font_size", Value::clone, true);
    write("color", "font_color", solid, false);
    for (key, name) in CHARACTER_FLAGS {
        write(key, name, Value::clone, true);
    }
    style
}

pub(super) fn paragraph_style(properties: &Value, paragraph: &Value, base: &Value) -> Object {
    let mut style = Object::new();
    for (key, name) in [
        ("align", "alignment"),
        ("space_before", "space_before"),
        ("space_after", "space_after"),
        ("line_spacing", "line_spacing"),
    ] {
        let own = &properties[key];
        if !own.is_null() && (base.is_null() || !same(own, &base[key])) {
            style.insert(name.into(), own.clone());
        }
    }
    if paragraph["level"].as_f64().is_some_and(|level| level > 0.0) {
        style.insert("margin_left".into(), number(paragraph["indent"].as_f64().unwrap_or(0.0)));
        style.insert("indent".into(), number(-paragraph["hanging"].as_f64().unwrap_or(0.0)));
    } else if !paragraph.is_null() && base.is_null() {
        style.insert("margin_left".into(), json!(0));
        style.insert("indent".into(), json!(0));
    }
    if base.is_null() {
        // Unstated, the blank master's 90% line spacing shows through.
        for (name, unstated) in [("space_before", 0), ("space_after", 0), ("line_spacing", 1)] {
            style.entry(name).or_insert(json!(unstated));
        }
    }
    style
}

/// A paragraph's or a theme level's bullet or number, in its own color when it sets one. The size is always stated,
/// since the tools build a new paragraph from the one before it and an unstated size keeps that one's.
pub fn bullet(paragraph: &Value) -> Value {
    let Some(character) = paragraph["bullet"].as_str().filter(|bullet| !bullet.is_empty()) else {
        return json!({ "type": "none" });
    };
    let mut result = if is_numbered(character) {
        json!({ "type": "numbered", "numbering_scheme": "arabic_period" })
    } else {
        json!({ "type": "character", "character": character })
    };
    if truthy(&paragraph["bulletColor"]) {
        result["color"] = solid(&paragraph["bulletColor"]);
    }
    let size = paragraph["bulletSize"].as_f64().filter(|size| *size != 0.0);
    result["font_size"] = number(size.map_or(100.0, |size| round(size * 100.0)));
    result["font_size_is_percentage"] = json!(true);
    result
}

pub(super) fn text_layout(properties: &Value) -> Object {
    let mut layout = Object::new();
    if let Some(insets) = properties["insets"].as_array() {
        for (side, inset) in ["margin_left", "margin_top", "margin_right", "margin_bottom"].iter().zip(insets) {
            layout.insert(side.to_string(), inset.clone());
        }
    }
    if truthy(&properties["valign"]) {
        layout.insert("vertical_alignment".into(), properties["valign"].clone());
    }
    layout
}

fn run(model: &Value, index: usize, base: &Value) -> Value {
    let mut style = text_style(&model["properties"], base);
    if truthy(&model["link"]) {
        style.insert("link".into(), model["link"].clone());
        // The link's own color and underline are PowerPoint's to draw.
        style.shift_remove("font_color");
        style.shift_remove("is_underlined");
    }
    let mut result = json!({ "index": index });
    if model["field"] == "slide" {
        result["field"] = json!("slidenum");
    } else if !model["text"].is_null() {
        result["text"] = model["text"].clone();
    }
    if !style.is_empty() {
        result["text_style"] = style.into();
    }
    result
}

/// A base is the placeholder's own paragraph as the layout defines it; without one every property is written.
pub(super) fn text_component(item: &Value, base: &Value) -> Value {
    let mut paragraphs = Vec::new();
    for (index, paragraph) in items(&item["paragraphs"]).iter().enumerate() {
        // An empty paragraph's line is as tall as its own size, which PowerPoint reads only from a run.
        let empty = [json!({ "text": "", "properties": paragraph["properties"] })];
        let own = items(&paragraph["runs"]);
        let runs = if own.is_empty() { &empty } else { own };
        let runs: Vec<Value> = runs.iter().enumerate().map(|(at, model)| run(model, at, base)).collect();
        let mut entry = json!({ "index": index, "runs": runs });
        let style = paragraph_style(&paragraph["properties"], paragraph, base);
        if !style.is_empty() {
            entry["style"] = style.into();
        }
        if base.is_null() {
            entry["bullet"] = bullet(paragraph);
        }
        paragraphs.push(entry);
    }
    let mut component = json!({ "paragraph_list": paragraphs });
    let layout = text_layout(&item["properties"]);
    if base.is_null() && !layout.is_empty() {
        component["text_layout"] = layout.into();
    }
    component
}

/// The theme's title and body styles as the master's. PowerPoint's body level 1 is a plain paragraph, which Pintura
/// writes with no level, so Pintura's bullet levels 1 to 3 are PowerPoint's 2 to 4.
pub fn master_styles(theme: &Value) -> Value {
    let none = Value::Null;
    let level = |number: i64, properties: &Value, margin: f64, indent: f64, bullet: Value| {
        let mut paragraph = paragraph_style(properties, &none, &none);
        paragraph.insert("margin_left".into(), self::number(margin));
        paragraph.insert("indent".into(), self::number(indent));
        json!({
            "level": number,
            "text_style": text_style(properties, &none),
            "paragraph_style": paragraph,
            "bullet": bullet,
        })
    };
    let title = &theme["title"]["paragraphs"][0]["properties"];
    let text = &theme["text"];
    let mut body = vec![level(1, text, 0.0, 0.0, bullet(&none))];
    let mut numbered: Vec<(i64, &Value)> = theme["levels"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(number, level)| Some((number.parse().ok()?, level)))
        .collect();
    numbered.sort_by_key(|(number, _)| *number);
    let mut previous = 0.0;
    for (number, own) in numbered {
        let mut merged = text.as_object().cloned().unwrap_or_default();
        merged.extend(own["properties"].as_object().cloned().unwrap_or_default());
        let indent = own["indent"].as_f64().unwrap_or(0.0);
        let hanging = own["hanging"].as_f64().unwrap_or((indent - previous).max(0.0));
        let bullet = bullet(if own["bullet"] == "none" { &none } else { own });
        body.push(level(number + 1, &merged.into(), indent, -hanging, bullet));
        previous = indent;
    }
    json!({ "title": [level(1, title, 0.0, 0.0, bullet(&none))], "other": [body[0]], "body": body })
}
