//! The theme: the base text and bullet levels, the colors and fonts, and the master's title.

use pintura_export::node::{Object, items, number, same};
use pintura_export::vocabulary::{THEME_COLOR_SLOTS, scheme_to_model};
use serde_json::{Value, json};

use super::text::{Paragraph, Run};
use super::values::{Layers, box_properties, frame, merge, mode, or, paragraph_properties};
use super::{Part, PowerPointMapping};
use crate::json::{flag, float, get, length, round, text, whole};

/// What a paragraph's spacing is when it states none.
fn absent(key: &str) -> Value {
    match key {
        "align" => Value::Null,
        "line_spacing" => 1.into(),
        _ => 0.into(),
    }
}

impl<'a> PowerPointMapping<'a> {
    /// Text boxes and the body placeholders slides fill, whose text sets the base text and bullet levels.
    fn text_boxes(&mut self) -> Vec<(Vec<Paragraph>, Object)> {
        let mut boxes = Vec::new();
        for slide in items(&self.reads["slides"]) {
            let read = &slide["read"];
            let layers = Layers::of(read);
            let part = Part::Slide(whole(&slide["index"]).unwrap_or(0) as usize);
            for element in items(&read["text_elements"]) {
                let placeholder = flag(element, "is_placeholder") == Some(true);
                let base = if placeholder {
                    element["placeholder"]["role"] == "body"
                } else {
                    text(element, "shape_type").unwrap_or("rectangle") == "rectangle"
                };
                if !element["lock_source"].is_null() || !base {
                    continue;
                }
                let paragraphs = self.expand_element(element, &layers.over(element), &part, false);
                let layout = merge(&[&read["default_text_layout"], &element["text_component"]["text_layout"]]);
                boxes.push((paragraphs, box_properties(&layout, None, None)));
            }
        }
        boxes
    }

    /// The base text and bullet levels: what most of the deck's text boxes share, weighed by characters.
    pub(super) fn base(&mut self) {
        let boxes = self.text_boxes();
        let paragraphs: Vec<&Paragraph> =
            boxes.iter().flat_map(|(paragraphs, _)| paragraphs).filter(|own| !own.runs.is_empty()).collect();
        let runs: Vec<&Run> = paragraphs.iter().flat_map(|own| &own.runs).filter(|run| run.is_worded()).collect();
        let of_runs = |key: &str| mode(runs.iter().map(|run| (get(&run.properties, key).clone(), weight(run))));
        let of_boxes = |key: &str| mode(boxes.iter().map(|(_, layout)| (get(layout, key).clone(), 1.0)));
        let aligned = mode(paragraphs.iter().map(|own| (get(&own.properties, "align").clone(), 1.0)));
        let mut base = Object::from_iter([
            ("font".to_string(), or(of_runs("font"), json!({ "theme": "body" }))),
            ("size".to_string(), or(of_runs("size"), 18)),
            ("color".to_string(), or(of_runs("color"), json!({ "theme": "dark1" }))),
            ("align".to_string(), or(aligned, "left")),
            ("valign".to_string(), or(of_boxes("valign"), "top")),
            ("insets".to_string(), or(of_boxes("insets"), json!([7.2, 3.6, 7.2, 3.6]))),
        ]);
        for key in ["bold", "italic", "underline"] {
            let on = mode(runs.iter().map(|run| (or(get(&run.properties, key).clone(), false), weight(run))));
            if on == true {
                base.insert(key.to_string(), on);
            }
        }
        for key in ["space_before", "space_after", "line_spacing"] {
            let shared = mode(paragraphs.iter().map(|own| (or(get(&own.properties, key).clone(), absent(key)), 1.0)));
            if !shared.is_null() && !same(&shared, &absent(key)) {
                base.insert(key.to_string(), shared);
            }
        }

        let deepest = paragraphs.iter().map(|own| own.level).max().unwrap_or(0);
        for level in 1..=deepest {
            let at: Vec<&Paragraph> = paragraphs.iter().copied().filter(|own| own.level == level).collect();
            let above = self.levels.get(&(level - 1));
            let entry = if at.is_empty() {
                above.cloned().unwrap_or_else(|| json!({ "bullet": "•", "indent": 0, "properties": {} }))
            } else {
                bullet_level(&at, above.and_then(|above| float(above, "indent")).unwrap_or(0.0), &base)
            };
            self.levels.insert(level, entry);
        }
        self.text = base;
    }

    pub(super) fn theme(&mut self) -> Value {
        let master = self.master();
        let colors: Object = THEME_COLOR_SLOTS
            .iter()
            .map(|slot| {
                let color = self.hex.get(*slot).map_or("#000000", String::as_str);
                (scheme_to_model(slot).unwrap_or(slot).to_string(), color.into())
            })
            .collect();
        let background = self.color(&master["background"]["color"], "the master");
        let levels: Object = self.levels.iter().map(|(level, keys)| (level.to_string(), keys.clone())).collect();
        let mut theme = json!({
            "name": text(master, "theme_name").unwrap_or(&self.name),
            "colors": colors,
            "fonts": { "heading": self.heading_font, "body": self.body_font },
            "background": or(background, json!({ "theme": "light1" })),
            "text": self.text,
            "levels": levels,
            "placeholders": [],
        });
        if let Some(title) = self.master_placeholder("title") {
            theme["title"] = self.placeholder("title", "title", Some("title"), title, None, "the master");
        }
        for kind in ["shape", "picture", "text", "chart", "table", "group"] {
            if !items(&master[format!("{kind}_elements")]).is_empty() {
                self.find("the master", format!("its {kind} elements are left out; only its layouts' are read"));
            }
        }
        theme
    }

    pub(super) fn master_placeholder(&self, role: &str) -> Option<&'a Value> {
        let fallback = match role {
            "centered_title" => "title",
            "sub_title" => "body",
            _ => role,
        };
        let placeholders = items(&self.master()["placeholders"]);
        let with = |role: &str| placeholders.iter().find(|placeholder| placeholder["role"] == role);
        with(role).or_else(|| with(fallback))
    }

    /// A title or placeholder as its prompt draws it, over the master's placeholder it inherits from; the tools read a
    /// prompt's runs in full.
    pub(super) fn placeholder(
        &mut self,
        id: &str,
        role: &str,
        style: Option<&str>,
        placeholder: &Value,
        above: Option<&Value>,
        place: &str,
    ) -> Value {
        let above = above.unwrap_or(&Value::Null);
        let own = &placeholder["prompt"]["paragraph_list"][0];
        let inherited = &above["prompt"]["paragraph_list"][0];
        let run = merge(&[&inherited["runs"][0]["text_style"], &own["runs"][0]["text_style"]]);
        let layout = merge(&[&above["prompt"]["text_layout"], &placeholder["prompt"]["text_layout"]]);
        let mut paragraph = self.character(&run, place);
        paragraph.extend(paragraph_properties(&merge(&[&inherited["style"], &own["style"]])));
        let mut properties = Object::from_iter([("frame".to_string(), frame(placeholder))]);
        if let Some(style) = style {
            properties.insert("style".to_string(), style.into());
        }
        properties.extend(paragraph.clone());
        let autofit = text(placeholder, "autofit").or(text(above, "autofit"));
        properties.extend(box_properties(&layout, autofit, flag(placeholder, "wrap_text")));
        json!({
            "id": id,
            "kind": "text",
            "role": role,
            "properties": properties,
            "paragraphs": [{ "level": 0, "hanging": 0, "properties": paragraph, "runs": [] }],
        })
    }
}

fn weight(run: &Run) -> f64 {
    length(&run.text) as f64
}

/// A bullet level: what most of the text of the paragraphs `at` it shares, beyond the base text, where `above` is the
/// indent of the level above.
fn bullet_level(at: &[&Paragraph], above: f64, base: &Object) -> Value {
    let shared = |value: &dyn Fn(&Paragraph) -> Value| mode(at.iter().map(|own| (value(own), own.weight())));
    let bullet = shared(&|own| if own.numbered { Value::Null } else { own.bullet.as_deref().into() });
    let mut entry = json!({ "bullet": or(bullet, "•") });
    let color = shared(&|own| or(own.bullet_color.clone(), "text"));
    if color.is_object() {
        entry["bulletColor"] = color;
    }
    let size = shared(&|own| number(own.bullet_size.unwrap_or(1.0)));
    if size.as_f64() != Some(1.0) {
        entry["bulletSize"] = size;
    }
    let indent = shared(&|own| number(round(own.margin)));
    let hanging = shared(&|own| number(round(own.hanging.max(0.0))));
    let gap = (indent.as_f64().unwrap_or(0.0) - above).max(0.0);
    entry["indent"] = indent;
    if (hanging.as_f64().unwrap_or(0.0) - gap).abs() > 0.5 {
        entry["hanging"] = hanging;
    }
    let mut properties = Object::new();
    let runs: Vec<&Run> = at.iter().flat_map(|own| &own.runs).filter(|run| run.is_worded()).collect();
    for key in ["font", "size", "color"] {
        let value = mode(runs.iter().map(|run| (get(&run.properties, key).clone(), weight(run))));
        if !value.is_null() && !same(&value, get(base, key)) {
            properties.insert(key.to_string(), value);
        }
    }
    for key in ["align", "space_before", "space_after", "line_spacing"] {
        let value = shared(&|own| or(get(&own.properties, key).clone(), absent(key)));
        if !value.is_null() && !same(&value, &or(get(base, key).clone(), absent(key))) {
            properties.insert(key.to_string(), value);
        }
    }
    entry["properties"] = properties.into();
    entry
}
