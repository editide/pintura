//! Layouts, with their placeholders, areas, and elements.

use std::collections::HashMap;

use indexmap::{IndexMap, IndexSet};
use pintura_export::node::{Object, dotnet_json, items, same};
use pintura_model::TextProperties;
use serde_json::{Value, json};

use super::text::characters;
use super::values::{Layers, frame, kebab, words};
use super::{Ids, Part, PowerPointMapping, elements, take};
use crate::json::{entries, flag, get, integer, text};

/// A layout's JSON, with what its slides need to find their placeholders: each by the index PowerPoint gave it, and
/// each area's frame.
pub struct LayoutDraft {
    pub id: String,
    pub read_id: Value,
    pub json: Value,
    pub title: Option<Value>,
    pub placeholders: HashMap<i64, Value>,
    pub areas: IndexMap<String, Value>,
}

impl PowerPointMapping<'_> {
    pub(super) fn layouts(&mut self) -> Vec<LayoutDraft> {
        let mut stems = IndexSet::new();
        items(&self.reads["layouts"])
            .iter()
            .filter(|layout| self.whole_theme || !items(&layout["slides"]).is_empty())
            .collect::<Vec<&Value>>()
            .into_iter()
            .map(|layout| self.layout(layout, &mut stems))
            .collect()
    }

    fn layout(&mut self, summary: &Value, stems: &mut IndexSet<String>) -> LayoutDraft {
        let read = &summary["read"];
        let name = text(summary, "name").unwrap_or_default();
        let part = Part::Layout(name.to_string());
        let place = part.to_string();
        let mut draft = LayoutDraft {
            id: take(&kebab(name).unwrap_or_else(|| "layout".to_string()), "-", stems),
            read_id: summary["id"].clone(),
            json: Value::Null,
            title: None,
            placeholders: HashMap::new(),
            areas: IndexMap::new(),
        };
        let mut names = IndexSet::new();
        let mut ids = Ids::default();
        let mut placeholders = Vec::new();
        let mut own = Vec::new();
        let all = items(&read["placeholders"]);
        let title = all.iter().position(|other| matches!(text(other, "role"), Some("title" | "centered_title")));
        if let Some(title) = title {
            let above = self.master_placeholder("title");
            draft.title = Some(self.placeholder("title", "title", Some("title"), &all[title], above, &place));
        }

        for (_, placeholder) in all.iter().enumerate().filter(|(index, _)| Some(*index) != title) {
            let role = text(placeholder, "role").unwrap_or("body");
            let above = self.master_placeholder(role);
            if role == "slide_number" {
                let id = ids.next("slide-number");
                own.push(slide_number(self.placeholder(&id, role, None, placeholder, above, &place)));
                continue;
            }
            if matches!(role, "date_and_time" | "footer" | "header") {
                self.find(&place, format!("its {} placeholder is left out", role.replace('_', " ")));
                continue;
            }
            let name = placeholder_name(placeholder, &mut names);
            let prompts = items(&placeholder["prompt"]["paragraph_list"]);
            let bullet = prompts.first().and_then(|prompt| text(&prompt["bullet"], "type"));
            if prompts.len() != 1
                || bullet.is_some_and(|bullet| bullet != "none")
                || matches!(role, "object" | "chart" | "table" | "picture" | "media")
            {
                draft.areas.insert(name, frame(placeholder));
                continue;
            }
            let mut item = self.placeholder(&name, "placeholder", None, placeholder, above, &place);
            if TextProperties::STYLE.iter().any(|key| !same(&item["properties"][*key], get(&self.text, key))) {
                let style = self.placeholder_style(&item, &name);
                if let Some(properties) = item["properties"].as_object_mut() {
                    properties.shift_insert(1, "style".to_string(), style.into());
                }
            }
            if let Some(index) = integer(placeholder, "index") {
                draft.placeholders.insert(index, item.clone());
            }
            placeholders.push(item);
        }

        // The reads can't tell which layouts hide the master's shapes, and few do, so every layout shows them, behind
        // its own.
        let master = self.master();
        let mut drawn = Vec::new();
        for element in elements::ordered(master) {
            self.workarounds.add(
                "master shapes: read tools can't say which layouts hide master shapes, so every layout copies them",
            );
            drawn.extend(self.element(&element, master, &Layers::of(master), &mut ids, &Part::Master, None));
        }
        drawn.append(&mut own);
        let layers = Layers::of(read);
        for element in elements::ordered(read) {
            if flag(&element, "is_placeholder") != Some(true) {
                drawn.extend(self.element(&element, read, &layers, &mut ids, &part, None));
            }
        }

        let mut json = json!({ "id": draft.id, "name": name });
        // The tools leave follows_theme out when false.
        let background = &read["background"];
        if background.is_object() && flag(background, "follows_theme") != Some(true) {
            let color = self.color(&background["color"], &place);
            if color.is_object() {
                if background["follows_theme"].is_null() {
                    self.workarounds.add("layout background: read tools omit follows_theme when false");
                }
                json["background"] = color;
            }
        }
        json["titleRemoved"] = draft.title.is_none().into();
        json["placeholders"] = placeholders.into();
        json["elements"] = drawn.into();
        if let Some(title) = &draft.title {
            json["title"] = title.clone();
        }
        if !draft.areas.is_empty() {
            json["areas"] =
                draft.areas.iter().map(|(name, area)| (name.clone(), area.clone())).collect::<Object>().into();
        }
        draft.json = json;
        draft
    }

    /// The style a placeholder names: one an earlier placeholder drawn alike already named, or its own.
    fn placeholder_style(&mut self, item: &Value, name: &str) -> String {
        let own = entries(&item["properties"]);
        let set: Object =
            TextProperties::STYLE.iter().filter_map(|key| Some((key.to_string(), own.get(*key)?.clone()))).collect();
        self.placeholder_styles.entry(dotnet_json(&set.into())).or_insert_with(|| name.to_string()).clone()
    }
}

/// A slide number's placeholder as an element showing the slide's number.
fn slide_number(mut item: Value) -> Value {
    let properties = characters(&item["paragraphs"][0]["properties"]);
    item["paragraphs"][0]["runs"] = json!([{ "text": "", "field": "slide", "properties": properties }]);
    if let Some(item) = item.as_object_mut() {
        item.shift_remove("role");
    }
    item
}

fn placeholder_name(placeholder: &Value, taken: &mut IndexSet<String>) -> String {
    let prompt = words(&placeholder["prompt"]);
    let role = text(placeholder, "role").unwrap_or("body");
    let named = |prompt: &str| kebab(prompt).map(|name| name.replace('-', "_"));
    let bracketed = prompt.strip_prefix('[').and_then(|rest| rest.strip_suffix(']'));
    // A prompt of a word or two names the placeholder; PowerPoint's own prompts are sentences.
    let short = (1..=30).contains(&crate::json::length(&prompt))
        && prompt.split(' ').count() <= 3
        && !prompt.starts_with("Click");
    let name = (role == "sub_title")
        .then(|| "subtitle".to_string())
        .or_else(|| bracketed.and_then(named))
        .or_else(|| named(&prompt).filter(|_| short))
        .unwrap_or_else(|| match (role, integer(placeholder, "index")) {
            ("body", _) => "content".to_string(),
            (_, Some(index)) => format!("{role}_{index}"),
            (_, None) => format!("{role}_"),
        });
    take(&name, "_", taken)
}
