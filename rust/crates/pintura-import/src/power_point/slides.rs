//! Slides, with their title and placeholders filled.

use indexmap::IndexSet;
use pintura_export::node::{Object, items, same};
use serde_json::{Value, json};

use super::elements::{ordered, text_layout};
use super::layouts::LayoutDraft;
use super::text::{Paragraph, Run};
use super::values::{Layers, frame, kebab, words};
use super::{Ids, Part, PowerPointMapping, take};
use crate::json::{entries, flag, integer, text, whole};

fn is_title(placeholder: &Value) -> bool {
    matches!(text(&placeholder["placeholder"], "role"), Some("title" | "centered_title"))
}

fn is_placeholder(element: &Value) -> bool {
    flag(element, "is_placeholder") == Some(true)
}

impl PowerPointMapping<'_> {
    pub(super) fn slides(&mut self, layouts: &[LayoutDraft]) -> Value {
        let mut slides = Vec::new();
        let mut stems = IndexSet::new();
        let sections = self.package.sections();
        for slide in items(&self.reads["slides"]) {
            let index = whole(&slide["index"]).unwrap_or(0) as usize;
            let read = &slide["read"];
            let part = Part::Slide(index);
            let Some(layout) = layouts.iter().find(|layout| same(&layout.read_id, &slide["layout"])) else {
                self.find(part, "its layout isn't one the master holds, so the slide is left out");
                continue;
            };
            let title = items(&read["text_elements"]).iter().find(|own| is_placeholder(own) && is_title(own));
            let stem = title.and_then(|title| kebab(&words(&title["text_component"])));
            let stem = take(&stem.unwrap_or_else(|| format!("slide-{index}")), "-", &mut stems);
            let taken = items(&layout.json["elements"]).iter().filter_map(|own| text(own, "id")).map(str::to_string);
            let mut ids = Ids { taken: taken.collect(), ..Ids::default() };
            let layers = Layers::of(read);
            let mut own = Vec::new();
            for element in ordered(read) {
                if is_placeholder(&element) && element["kind"] == "text_elements" {
                    let (matched, filled) = self.slide_placeholder(&element, read, &layers, layout, &part);
                    own.extend(filled);
                    if matched || element["placeholder"]["role"] == "slide_number" {
                        continue;
                    }
                }
                if let Some(mut item) = self.element(&element, read, &layers, &mut ids, &part, Some(&stem)) {
                    room_to_grow(&mut item, layout);
                    own.push(item);
                }
            }
            let hides = flag(&read["header_footer"], "slide_number") == Some(false);
            let number = ids.taken.iter().find(|id| id.starts_with("slide-number"));
            let hide: Vec<&String> = number.filter(|_| hides).into_iter().collect();
            slides.push(json!({
                "id": stem,
                "number": index,
                "section": sections.get(&index),
                "layout": layout.id,
                "items": own,
                "hide": hide,
            }));
        }
        Value::Array(slides)
    }

    /// Whether an element is a slide's title or one of its layout's placeholders, and that filled, or none when it is
    /// empty. One the layout makes an area is unmatched, as the slide fills it with an element.
    fn slide_placeholder(
        &mut self,
        element: &Value,
        read: &Value,
        layers: &Layers,
        layout: &LayoutDraft,
        part: &Part,
    ) -> (bool, Option<Value>) {
        let title = is_title(element);
        let target = if title {
            layout.title.as_ref()
        } else {
            integer(&element["placeholder"], "index").and_then(|index| layout.placeholders.get(&index))
        };
        let Some(target) = target else {
            return (false, None);
        };
        let mut paragraphs = self.expand_element(element, &layers.over(element), part, true);
        if paragraphs.is_empty() {
            return (true, None);
        }
        if paragraphs.len() > 1 {
            let kind = if title { "title" } else { "placeholder" };
            self.find(part, format!("a {kind} of {} paragraphs is joined into one, a line each", paragraphs.len()));
        }
        let rest = paragraphs.split_off(1);
        let mut joined: Paragraph = paragraphs.remove(0);
        for paragraph in rest {
            let properties = paragraph.runs.first().map(|run| run.properties.clone()).unwrap_or_default();
            joined.runs.push(Run { text: "\n".to_string(), properties, ..Run::default() });
            joined.runs.extend(paragraph.runs);
        }
        let joined = [joined];
        let mut properties = Object::from_iter([("frame".to_string(), frame(element))]);
        let inherited = entries(&target["properties"]);
        if let Some(style) = inherited.get("style") {
            properties.insert("style".to_string(), style.clone());
        }
        self.box_text(&mut properties, &joined, &text_layout(read, element), element);
        for key in ["valign", "insets", "fit", "wrap"] {
            if let Some(value) = inherited.get(key) {
                properties.entry(key).or_insert_with(|| value.clone());
            }
        }
        let paragraphs = self.paragraphs(&joined, &part.to_string());
        let filled = json!({
            "id": target["id"],
            "kind": "text",
            "role": if title { "title" } else { "placeholder" },
            "properties": properties,
            "paragraphs": paragraphs,
        });
        (true, Some(filled))
    }
}

/// Gives a table at the top of an area, as wide, the area. PowerPoint sizes a table's frame to its rows, where the
/// format's frame is the room they have.
fn room_to_grow(item: &mut Value, layout: &LayoutDraft) {
    if item["kind"] != "table" {
        return;
    }
    let sides = |frame: &Value| items(frame).iter().filter_map(Value::as_f64).collect::<Vec<f64>>();
    let rect = sides(&item["properties"]["frame"]);
    let area = layout.areas.values().find(|area| {
        let room = sides(area);
        (0..3).all(|index| (room[index] - rect[index]).abs() < 0.5) && room[3] >= rect[3] - 0.5
    });
    if let Some(area) = area {
        item["properties"]["frame"] = area.clone();
    }
}
