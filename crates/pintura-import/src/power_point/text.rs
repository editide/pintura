//! Paragraphs, expanded from the layers the tools compress them into, and written as the model's.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use pintura_export::node::{Object, items, number, same};
use regex::Regex;
use serde_json::{Value, json};

use super::package::Break;
use super::values::{Layers, box_properties, merge, mode, paragraph_properties};
use super::{Part, PowerPointMapping};
use crate::json::{entries, first, flag, float, get, integer, length, round, text};

#[derive(Debug, Clone, Default)]
pub struct Run {
    pub text: String,
    pub field: Option<&'static str>,
    pub link: Option<String>,
    pub properties: Object,
}

impl Run {
    pub fn is_worded(&self) -> bool {
        !self.text.trim().is_empty()
    }

    fn is_empty(&self) -> bool {
        self.text.is_empty() && self.field.is_none()
    }
}

/// A paragraph expanded: its bullet level from 1, or 0 for none, its bullet's keys, and its runs.
#[derive(Debug, Clone, Default)]
pub struct Paragraph {
    pub level: i64,
    pub depth: i64,
    pub bullet: Option<String>,
    pub numbered: bool,
    pub margin: f64,
    pub hanging: f64,
    pub bullet_color: Value,
    pub bullet_size: Option<f64>,
    pub properties: Object,
    pub runs: Vec<Run>,
}

impl Paragraph {
    pub fn weight(&self) -> f64 {
        self.runs.iter().map(|run| length(&run.text)).sum::<usize>().max(1) as f64
    }

    pub fn text(&self) -> String {
        self.runs.iter().map(|run| run.text.as_str()).collect()
    }
}

impl PowerPointMapping<'_> {
    /// An element's paragraphs, with its line breaks kept where `lines` says the text takes them, as the title and
    /// placeholders do, and otherwise as spaces.
    pub(super) fn expand_element(
        &mut self,
        element: &Value,
        layers: &Layers,
        part: &Part,
        lines: bool,
    ) -> Vec<Paragraph> {
        let breaks = self.package.breaks(part, integer(element, "id"));
        self.expand(&element["text_component"], layers, &part.to_string(), &breaks, lines)
    }

    pub fn expand(
        &mut self,
        component: &Value,
        layers: &Layers,
        place: &str,
        breaks: &[Break],
        lines: bool,
    ) -> Vec<Paragraph> {
        static LINE_BREAKS: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"\r\n|[\r\n\x0B\u{2028}\u{2029}]").expect("valid regex"));
        let mut paragraphs = Vec::new();
        for (number, paragraph) in items(&component["paragraph_list"]).iter().enumerate() {
            let read = items(&paragraph["runs"]);
            // The read tools leave line breaks out, so the package says which runs follow one.
            let broken = breaks.get(number).filter(|own| own.runs == read.len());
            let style = merge(&[&layers.paragraph, &paragraph["style"]]);
            let bullet = merge(&[&layers.bullet, &paragraph["bullet"]]);
            let mut runs: Vec<Run> = Vec::new();
            for (index, run) in read.iter().enumerate() {
                let (field, link, character) = self.run(run, layers, place);
                let mut words = LINE_BREAKS
                    .replace_all(text(run, "text").unwrap_or_default(), if lines { "\n" } else { " " })
                    .into_owned();
                if index > 0 && broken.is_some_and(|own| own.after.contains(&index)) {
                    if lines {
                        words.insert(0, '\n');
                    } else {
                        self.find(place, "a line break inside a paragraph is kept as a space");
                        if !words.starts_with(' ') && runs.last().is_some_and(|last| !last.text.ends_with(' ')) {
                            words.insert(0, ' ');
                        }
                    }
                }
                runs.push(Run { text: words, field, link, properties: character });
            }
            let runs = joined(runs);
            let mark = self.character(&merge(&[&layers.text, &paragraph["end_paragraph_run_style"]]), place);
            let mut properties = if runs.iter().any(Run::is_worded) { common(&runs) } else { mark };
            properties.extend(paragraph_properties(&style));
            paragraphs.push(self.bulleted(paragraph, &style, &bullet, properties, runs, place));
        }
        while paragraphs.last().is_some_and(|last| last.runs.iter().all(Run::is_empty)) {
            paragraphs.pop();
        }
        paragraphs
    }

    fn run(&mut self, run: &Value, layers: &Layers, place: &str) -> (Option<&'static str>, Option<String>, Object) {
        let field = text(run, "field");
        if let Some(field) = field.filter(|field| *field != "slidenum") {
            self.find(place, format!("the {field} field is kept as the text it showed"));
        }
        let style = &run["text_style"];
        let link = first(&[&run["hyperlink"], &run["link"], &style["link"]]).as_str().map(str::to_string);
        let mut character = self.character(&merge(&[&layers.text, style]), place);
        if link.is_some() {
            // PowerPoint draws a link without a fill of its own in the theme's link color, underlined, and the tools
            // read that missing fill as tx1.
            let color = &style["font_color"];
            if !color.is_object() || color["scheme"] == "tx1" {
                self.workarounds.add("link color: read tools report a link following the theme hyperlink color as tx1");
                character.insert("color".to_string(), json!({ "theme": "hyperlink" }));
            }
            if flag(style, "is_underlined") != Some(false) {
                character.insert("underline".to_string(), true.into());
            }
        }
        (field.filter(|field| *field == "slidenum").map(|_| "slide"), link, character)
    }

    fn bulleted(
        &mut self,
        paragraph: &Value,
        style: &Value,
        bullet: &Value,
        properties: Object,
        runs: Vec<Run>,
        place: &str,
    ) -> Paragraph {
        let kind = text(bullet, "type");
        let numbered = matches!(kind, Some("number" | "numbered" | "auto_number"));
        let depth = integer(paragraph, "indent_level").unwrap_or(0);
        let mut expanded = Paragraph {
            depth,
            margin: float(style, "margin_left").unwrap_or(0.0),
            hanging: -float(style, "indent").unwrap_or(0.0),
            properties,
            runs,
            ..Paragraph::default()
        };
        if !numbered && kind != Some("character") {
            return expanded;
        }
        expanded.level = depth + 1;
        expanded.numbered = numbered;
        let character = if numbered { "1." } else { text(bullet, "character").unwrap_or("•") };
        expanded.bullet = Some(character.to_string());
        if flag(bullet, "font_size_is_percentage") == Some(true) {
            let percent = float(bullet, "font_size").filter(|percent| (percent - 100.0).abs() > 0.5);
            expanded.bullet_size = percent.map(|percent| round(percent / 100.0));
        }
        if bullet["color"]["scheme"] == "tx1" {
            self.workarounds.add("bullet color: read tools report a bullet following its text color as tx1");
        } else {
            expanded.bullet_color = self.color(&bullet["color"], place);
        }
        expanded
    }

    /// Sets a box's text properties: what most of its runs and paragraphs share, and its box's own.
    pub fn box_text(&self, properties: &mut Object, paragraphs: &[Paragraph], layout: &Value, element: &Value) {
        // A shape without text has no text to state properties for.
        if paragraphs.is_empty() {
            return;
        }
        // The box takes what most of its paragraphs share, so a big figure under its label doesn't restyle the label. A
        // bullet that has what its level gives it shares nothing with the box, since the box's keys would cover the
        // level for every paragraph, an empty one included.
        let mut worded: Vec<&Paragraph> =
            paragraphs.iter().filter(|paragraph| paragraph.runs.iter().any(Run::is_worded)).collect();
        if worded.is_empty() {
            worded.push(&paragraphs[0]);
        }
        let own = |paragraph: &Paragraph, key: &str| {
            let value = get(&paragraph.properties, key);
            let level = self.levels.get(&self.level_for(paragraph));
            let from_level = level.is_some_and(|level| same(value, &level["properties"][key]));
            // Text of none, which no property is, so that having none of its own can be what most share.
            if value.is_null() || from_level { Value::from("") } else { value.clone() }
        };
        for key in ["font", "size", "color", "align", "space_before", "space_after", "line_spacing"] {
            let shared = mode(worded.iter().map(|paragraph| (own(paragraph, key), 1.0)));
            if shared != "" {
                properties.insert(key.to_string(), shared);
            }
        }
        for key in ["bold", "italic", "underline"] {
            if worded.iter().all(|paragraph| *get(&paragraph.properties, key) == true) {
                properties.insert(key.to_string(), true.into());
            }
        }
        properties.extend(box_properties(layout, text(element, "autofit"), flag(element, "wrap_text")));
    }

    pub fn paragraphs(&mut self, paragraphs: &[Paragraph], place: &str) -> Value {
        let mut result = Vec::new();
        // A numbered list counts on at its level, and starts again after anything shallower or unnumbered there.
        let mut counts: BTreeMap<i64, usize> = BTreeMap::new();
        for paragraph in paragraphs {
            if paragraph.level == 0 && (paragraph.depth > 0 || paragraph.margin > 1.0) {
                self.find(place, "an indented paragraph without a bullet loses its indent");
            }
            let level = self.level_for(paragraph);
            counts.retain(|other, _| *other < level || (*other == level && paragraph.numbered));
            let mut json = json!({ "level": level });
            if level > 0 {
                json["bullet"] = if paragraph.numbered {
                    let count = counts.entry(level).or_default();
                    *count += 1;
                    format!("{count}.").into()
                } else {
                    paragraph.bullet.as_deref().into()
                };
                if !paragraph.bullet_color.is_null() {
                    json["bulletColor"] = paragraph.bullet_color.clone();
                }
                if let Some(size) = paragraph.bullet_size {
                    json["bulletSize"] = number(size);
                }
                json["indent"] = number(round(paragraph.margin));
                json["hanging"] = number(round(paragraph.hanging.max(0.0)));
            } else {
                json["hanging"] = 0.into();
            }
            json["properties"] = paragraph.properties.clone().into();
            json["runs"] = paragraph.runs.iter().filter(|run| !run.is_empty()).map(run_json).collect();
            result.push(json);
        }
        Value::Array(result)
    }

    /// A bulleted paragraph's level: the one PowerPoint gives it, or the theme's level whose bullet and indent it has,
    /// for a deck that indents paragraphs by hand rather than by level.
    fn level_for(&self, paragraph: &Paragraph) -> i64 {
        if paragraph.level == 0 {
            return 0;
        }
        let matches = |level: &Value| {
            float(level, "indent").is_some_and(|indent| (indent - paragraph.margin).abs() < 0.5)
                && (paragraph.numbered || text(level, "bullet") == paragraph.bullet.as_deref())
        };
        if self.levels.get(&paragraph.level).is_some_and(matches) {
            return paragraph.level;
        }
        self.levels.iter().find(|(_, level)| matches(level)).map_or(paragraph.level, |(number, _)| *number)
    }
}

fn run_json(run: &Run) -> Value {
    let mut entry = json!({ "text": run.text });
    if let Some(field) = run.field {
        entry["field"] = field.into();
    }
    if let Some(link) = &run.link {
        entry["link"] = link.as_str().into();
    }
    entry["properties"] = run.properties.clone().into();
    entry
}

/// Runs with neighbors alike made one, as the markup reads them back.
fn joined(runs: Vec<Run>) -> Vec<Run> {
    let mut result: Vec<Run> = Vec::new();
    for run in runs {
        match result.last_mut() {
            Some(last)
                if last.field.is_none()
                    && run.field.is_none()
                    && last.link == run.link
                    && last.properties.len() == run.properties.len()
                    && last.properties.iter().all(|(key, value)| same(value, get(&run.properties, key))) =>
            {
                last.text.push_str(&run.text);
            }
            _ => result.push(run),
        }
    }
    result
}

/// The character properties most of the runs' text shares, with a flag on only when every run has it.
pub fn common<'r>(runs: impl IntoIterator<Item = &'r Run>) -> Object {
    let worded: Vec<&Run> = runs.into_iter().filter(|run| run.is_worded() || run.field.is_some()).collect();
    let mut result = Object::new();
    for key in ["font", "size", "color"] {
        let shared =
            mode(worded.iter().map(|run| (get(&run.properties, key).clone(), length(&run.text).max(1) as f64)));
        if !shared.is_null() {
            result.insert(key.to_string(), shared);
        }
    }
    for key in ["bold", "italic", "underline"] {
        if !worded.is_empty() && worded.iter().all(|run| *get(&run.properties, key) == true) {
            result.insert(key.to_string(), true.into());
        }
    }
    result
}

/// The keys of `properties` a character has, in the order the model lists them.
pub fn characters(properties: &Value) -> Object {
    let own = entries(properties);
    pintura_model::TextProperties::CHARACTER
        .iter()
        .filter_map(|key| Some((key.to_string(), own.get(*key)?.clone())))
        .collect()
}
