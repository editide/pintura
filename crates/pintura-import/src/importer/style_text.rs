//! Styling text: a style for each paragraph, and a span for each run.

use std::collections::HashSet;

use indexmap::IndexMap;
use pintura_export::node::{Object, dotnet_json, items, same};
use serde_json::{Value, json};

use super::values::{CHARACTER, PARAGRAPH_KEYS, consensus, difference, fill_in, settled};
use super::{Importer, RunSpan, Styling, cells_by_position, markup, position, unique};
use crate::json::{entries, get, strings, text, whole};

/// A box's paragraphs, or a table cell's, as wanted and as loaded.
struct TextBlock {
    item: usize,
    /// The row and column of the table cell the text is in.
    cell: Option<(usize, usize)>,
    wanted: Vec<Value>,
    loaded: Vec<Value>,
}

impl Importer {
    fn text_blocks(&self, loaded: &IndexMap<String, &Value>) -> Vec<TextBlock> {
        let mut blocks = Vec::new();
        for (item, draft) in self.items.iter().enumerate() {
            let Some(had) = loaded.get(&draft.key) else {
                continue;
            };
            if draft.role().is_none() && !draft.paragraphs().is_empty() {
                let (wanted, loaded) = (draft.paragraphs().to_vec(), items(&had["paragraphs"]).to_vec());
                blocks.push(TextBlock { item, cell: None, wanted, loaded });
            }
            if draft.table.is_none() {
                continue;
            }
            let loaded_cells = cells_by_position(&had["properties"]);
            for cell in items(&draft.properties()["cells"]) {
                let wanted = items(&cell["paragraphs"]);
                if let Some(had) = loaded_cells.get(&position(cell)).map(|had| items(&had["paragraphs"]))
                    && had.len() == wanted.len()
                {
                    let cell = Some(position(cell));
                    blocks.push(TextBlock { item, cell, wanted: wanted.to_vec(), loaded: had.to_vec() });
                }
            }
        }
        blocks
    }

    /// Gives each paragraph the style that turns what it loads as into what it should be, naming one where none does,
    /// and each run the span that does the same for the run.
    pub(super) fn style_text(&mut self, loaded: &IndexMap<String, &Value>) {
        let blocks = self.text_blocks(loaded);
        self.observe_text_styles(&blocks);
        let mut generated = 0;
        for block in &blocks {
            let mut styling = Styling::default();
            for (index, wanted) in block.wanted.iter().enumerate() {
                let had = block.loaded.get(index).unwrap_or(&Value::Null);
                let had_properties = entries(&had["properties"]);
                let mut own = difference(entries(&wanted["properties"]), had_properties, &PARAGRAPH_KEYS);
                own.extend(self.bullet_difference(block.item, index, wanted, had));
                let hint = text(wanted, "style");
                let fitting = |style: &Object| satisfies(style, &own, had_properties);
                let mut chosen = match hint {
                    Some(hint) if self.styles.get(hint).is_some_and(fitting) => Some(hint.to_string()),
                    _ if own.is_empty() => None,
                    _ => self.styles.iter().find(|(_, style)| fitting(style)).map(|(name, _)| name.clone()),
                };
                if chosen.is_none() && !own.is_empty() {
                    let base = hint.map(str::to_string).unwrap_or_else(|| {
                        generated += 1;
                        format!("paragraph_{generated}")
                    });
                    let name = unique(&base, "_", |name| self.styles.contains_key(name));
                    self.styles.insert(name.clone(), own);
                    chosen = Some(name);
                }
                styling.paragraphs.push(chosen);
                styling.spans.push(items(&wanted["runs"]).iter().map(|run| self.span(run, wanted)).collect());
            }
            let draft = &mut self.items[block.item];
            match block.cell {
                None => draft.styling = Some(styling),
                Some((row, column)) => {
                    if let Some(table) = draft.table.as_ref().and_then(|stem| self.tables.get_mut(stem)) {
                        table.set_text(row, column, markup::markup(&block.wanted, Some(&styling), false));
                    }
                }
            }
        }
    }

    /// What each style without keys yet sets, from the paragraphs and runs that name it.
    fn observe_text_styles(&mut self, blocks: &[TextBlock]) {
        let defined: HashSet<&String> =
            self.styles.iter().filter(|(_, style)| !style.is_empty()).map(|(name, _)| name).collect();
        let mut observed: IndexMap<String, Vec<Object>> = IndexMap::new();
        for block in blocks {
            for (index, wanted) in block.wanted.iter().enumerate() {
                let properties = entries(&wanted["properties"]);
                if let Some(style) = text(wanted, "style").map(str::to_string).filter(|style| !defined.contains(style))
                {
                    let had = block.loaded.get(index).map_or(&Value::Null, |had| &had["properties"]);
                    let own = difference(properties, entries(had), &PARAGRAPH_KEYS);
                    observed.entry(style).or_default().push(own);
                }
                for run in items(&wanted["runs"]) {
                    if let [only] = &strings(&run["styles"])[..]
                        && !defined.contains(only)
                    {
                        let own = difference(entries(&run["properties"]), &linked(wanted, run), &CHARACTER);
                        observed.entry(only.clone()).or_default().push(own);
                    }
                }
            }
        }
        for (style, differences) in observed {
            fill_in(self.styles.entry(style).or_default(), consensus(&differences));
        }
    }

    /// The bullet keys a paragraph wants and doesn't load with, as a style's `levels` state them, for a level the theme
    /// has; a bullet going back to its text's color or size has no key.
    fn bullet_difference(&mut self, item: usize, index: usize, wanted: &Value, actual: &Value) -> Object {
        let mut difference = Object::new();
        let level = whole(&wanted["level"]).unwrap_or(0);
        let stated = level != 0 && !self.theme()["levels"][level.to_string()].is_null();
        for (key, yaml) in super::write::LEVEL_KEYS {
            // A level's hanging defaults to its gap from the level above, so moving the indent moves it too.
            let moved = key == "hanging" && !same(&wanted["indent"], &actual["indent"]);
            if same(&wanted[key], &actual[key]) && !moved {
                continue;
            }
            // A bullet in its text's size or color states the size as 1 and the color as the text's.
            let value = match key {
                _ if !wanted[key].is_null() => wanted[key].clone(),
                "bulletSize" => 1.into(),
                "bulletColor" => wanted["properties"]["color"].clone(),
                _ => Value::Null,
            };
            if !stated || value.is_null() {
                let shown = if wanted[key].is_null() { "none".to_string() } else { dotnet_json(&wanted[key]) };
                self.findings.push(format!(
                    "{}: paragraph {} wants {key} {shown}, which no style's levels can set",
                    self.items[item].key,
                    index + 1
                ));
                continue;
            }
            difference.insert(format!("levels.{level}.{yaml}"), value);
        }
        difference
    }

    /// Points each format at a style the deck already names, when one sets the negative color and nothing else, in
    /// place of the style made for it.
    pub(super) fn merge_negative_styles(&mut self) {
        for (color, made) in &mut self.negative_styles {
            let named = self.styles.iter().find(|(name, style)| {
                *name != made && style.len() == 1 && style.get("color").is_some_and(|set| dotnet_json(set) == *color)
            });
            if let Some(name) = named.map(|(name, _)| name.clone()) {
                self.styles.shift_remove(made);
                *made = name;
            }
        }
    }

    fn span(&mut self, run: &Value, paragraph: &Value) -> RunSpan {
        let mut before = linked(paragraph, run);
        let mut styles = strings(&run["styles"]);
        for style in styles.iter().filter_map(|name| self.styles.get(name)) {
            let own = style.iter().filter(|(key, _)| CHARACTER.contains(&key.as_str()));
            before.extend(own.map(|(key, value)| (key.clone(), value.clone())));
        }
        let mut span = RunSpan { bold: false, italic: false, styles: Vec::new(), own: Object::new() };
        for (key, value) in difference(entries(&run["properties"]), &before, &CHARACTER) {
            match key.as_str() {
                "bold" if value == true => span.bold = true,
                "italic" if value == true => span.italic = true,
                "bold" | "italic" => styles.push(self.off(&key)),
                _ if !value.is_null() => {
                    span.own.insert(key, value);
                }
                _ => {}
            }
        }
        span.styles = styles;
        span
    }

    /// The style a run takes to turn bold or italic off, one the deck names when it sets nothing else.
    fn off(&mut self, key: &str) -> String {
        let named = self.styles.iter().find(|(_, style)| style.len() == 1 && *get(style, key) == false);
        if let Some((name, _)) = named {
            return name.clone();
        }
        let base = if key == "bold" { "regular" } else { "upright" };
        let name = unique(base, "_", |name| self.styles.contains_key(name));
        self.styles.insert(name.clone(), Object::from_iter([(key.to_string(), false.into())]));
        name
    }
}

/// A run's character properties before its span: its paragraph's, with a link's color and underline.
fn linked(paragraph: &Value, run: &Value) -> Object {
    let mut properties: Object = CHARACTER
        .iter()
        .map(|key| (key.to_string(), paragraph["properties"][*key].clone()))
        .filter(|(_, value)| !value.is_null())
        .collect();
    if !run["link"].is_null() {
        properties.insert("color".to_string(), json!({ "theme": "hyperlink" }));
        properties.insert("underline".to_string(), true.into());
    }
    properties
}

/// Whether a style turns `loaded` into what `difference` wants: it sets every key that differs as wanted, and any other
/// key as it already was.
fn satisfies(style: &Object, difference: &Object, loaded: &Object) -> bool {
    difference.iter().all(|(key, value)| style.get(key).is_some_and(|set| same(set, value)))
        && style
            .iter()
            .filter(|(key, _)| PARAGRAPH_KEYS.contains(&key.as_str()) && !difference.contains_key(*key))
            .all(|(key, value)| settled(key, value, get(loaded, key)))
}
