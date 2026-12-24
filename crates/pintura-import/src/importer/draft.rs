//! Drafting each item from the JSON: what it needs to load at all.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use indexmap::IndexMap;
use pintura_export::node::{Object, dotnet_json, items, same};
use pintura_model::{BUILT_IN_FIELDS, Chart, YamlValue, YamlWriter};
use serde_json::{Value, json};

use super::markup::{self, field};
use super::values::{YamlMap, mode};
use super::{
    ChartDraft, Copied, Importer, ItemDraft, TableDraft, TableStyleDraft, items_of, paragraphs_of, place_of, position,
    runs_of, unique,
};
use crate::json::{entries, flag, float, split_name, strings, text, whole};

/// How much deeper a level the theme doesn't state indents than the one above it.
const LEVEL_STEP: f64 = 18.0;

impl Importer {
    pub(super) fn draft(&mut self) {
        for slide in items(&self.deck["slides"]).iter().filter(|slide| !slide["error"].is_null()) {
            self.findings.push(format!(
                "slide {} didn't load where it came from: {}",
                text(slide, "id").unwrap_or_default(),
                text(slide, "error").unwrap_or_default()
            ));
        }
        let drafts: Vec<ItemDraft> = items_of(&self.deck)
            .into_iter()
            .map(|(key, level, item)| ItemDraft::new(key, level, item.clone()))
            .collect();
        for run in drafts.iter().flat_map(|draft| runs_of(&draft.wanted)) {
            if let Some(name) = field(run).filter(|name| !BUILT_IN_FIELDS.contains(name)) {
                self.fields
                    .entry(name.to_string())
                    .or_insert_with(|| text(run, "text").unwrap_or_default().to_string());
            }
        }
        self.items = drafts;
        self.levels();
        self.bases();
        self.formats();
        for name in self.hinted_styles() {
            self.styles.entry(name).or_default();
        }
        // A placeholder's style and frame, by where the theme or a layout holds it.
        let above: HashMap<String, (Value, Value)> = self
            .items
            .iter()
            .filter(|draft| draft.level < 2 && draft.role().is_some())
            .map(|draft| {
                let properties = draft.properties();
                (draft.key.clone(), (properties["style"].clone(), properties["frame"].clone()))
            })
            .collect();
        for index in 0..self.items.len() {
            self.skeleton(index, &above);
        }
    }

    /// States a level for every depth the deck's text reaches, each a step past the one above, since the theme's come
    /// from slides' text boxes alone and a cell or a layout's text can go deeper; the styles made for its paragraphs
    /// then set what differs.
    fn levels(&mut self) {
        let stated = entries(&self.theme()["levels"]).clone();
        let reached = self
            .items
            .iter()
            .flat_map(|draft| paragraphs_of(&draft.wanted))
            .filter_map(|paragraph| whole(&paragraph["level"]));
        let deepest = reached.chain(stated.keys().filter_map(|level| level.parse().ok())).max().unwrap_or(0);
        // The loader reads levels numbered from 1 in order, so they are written that way, a missing one filled in.
        let mut levels = Object::new();
        let mut previous = json!({ "bullet": "•", "indent": 0, "properties": {} });
        for level in 1..=deepest {
            let key = level.to_string();
            let next = match stated.get(&key) {
                Some(own) if own.is_object() => own.clone(),
                _ => {
                    let mut next = previous;
                    next["indent"] = (float(&next, "indent").unwrap_or(0.0) + LEVEL_STEP).into();
                    if let Some(map) = next.as_object_mut() {
                        map.shift_remove("hanging");
                    }
                    next
                }
            };
            levels.insert(key, next.clone());
            previous = next;
        }
        self.deck["theme"]["levels"] = Value::Object(levels);
    }

    /// The bases every shape, line, and picture starts from, and the text in shapes, each what most of them share.
    fn bases(&mut self) {
        let of_kinds = |kinds: &'static [&str]| {
            self.items.iter().filter(move |draft| kinds.contains(&draft.kind())).collect::<Vec<&ItemDraft>>()
        };
        let shapes = of_kinds(&["shape"]);
        let mut shape_text = Object::new();
        for key in ["align", "valign"] {
            let worded = shapes.iter().filter(|shape| !shape.paragraphs().is_empty());
            let shared = mode(worded.map(|shape| &shape.properties()[key]));
            if !shared.is_null() && shared != self.theme()["text"][key] {
                shape_text.insert(key.to_string(), shared);
            }
        }
        let mut shape_base = Object::new();
        let fill = mode(shapes.iter().map(|shape| &shape.properties()["fill"]));
        if !fill.is_null() {
            shape_base.insert("fill".to_string(), fill);
        }
        let strokes = |drafts: &[&ItemDraft]| {
            let strokes: Vec<Value> = drafts.iter().map(|draft| group(draft.properties(), "stroke")).collect();
            entries(&mode(&strokes)).clone()
        };
        shape_base.extend(strokes(&shapes));
        // A shape without a shadow states none of its keys, so it couldn't clear one from the base: only a shadow every
        // shape has goes there.
        let shadows: Vec<Value> = shapes.iter().map(|shape| group(shape.properties(), "shadow")).collect();
        if let Some(first) = shadows.first()
            && shadows.iter().all(|shadow| same(shadow, first))
        {
            shape_base.extend(entries(first).clone());
        }
        let line_base = strokes(&of_kinds(&["line", "arc"]));
        let fit = mode(of_kinds(&["picture"]).iter().map(|picture| &picture.properties()["fit"]));
        self.shape_text = shape_text;
        self.shape_base = shape_base;
        self.line_base = line_base;
        self.picture_fit = fit.as_str().map(str::to_string);
    }

    /// Formats as the theme names them, with each negative color a style of its own, since a format names the style its
    /// negatives take.
    fn formats(&mut self) {
        let hinted: HashSet<String> = self.hinted_styles().into_iter().collect();
        for format in entries(&self.deck["theme"]["formats"]).values() {
            let color = &format["negativeColor"];
            let key = dotnet_json(color);
            if color.is_null() || self.negative_styles.contains_key(&key) {
                continue;
            }
            let base = match self.negative_styles.len() {
                0 => "negative".to_string(),
                count => format!("negative_{}", count + 1),
            };
            let name = unique(&base, "_", |name| hinted.contains(name));
            self.negative_styles.insert(key, name.clone());
            self.styles.insert(name, Object::from_iter([("color".to_string(), color.clone())]));
        }
    }

    /// Every style the JSON names, in the order it names them.
    fn hinted_styles(&self) -> Vec<String> {
        let mut names = Vec::new();
        for draft in &self.items {
            if matches!(draft.kind(), "text" | "shape") {
                names.extend(text(draft.properties(), "style").map(str::to_string));
            }
            names.extend(draft.paragraphs().iter().filter_map(|own| text(own, "style")).map(str::to_string));
            names.extend(runs_of(&draft.wanted).flat_map(|run| strings(&run["styles"])));
        }
        names
    }

    /// What an item needs to load at all: its kind and content, its frame, and the style it names; the keys it states
    /// come from comparing loads.
    fn skeleton(&mut self, index: usize, above: &HashMap<String, (Value, Value)>) {
        let draft = &self.items[index];
        let properties = draft.properties().clone();
        let style = text(&properties, "style").map(str::to_string);
        let frame = &properties["frame"];
        let mut own = Object::new();
        if let Some(role) = draft.role() {
            let name = if role == "title" { "title/title".to_string() } else { format!("placeholder/{}", draft.id()) };
            let theme = above.get(&format!("theme/{name}"));
            let above = match draft.level {
                0 => None,
                1 => theme,
                _ => above.get(&format!("layout:{}/{name}", self.layout_of(draft).unwrap_or_default())).or(theme),
            };
            let defines = above.is_none() && draft.level < 2;
            let style = style.filter(|style| above.is_none_or(|(theirs, _)| theirs != style));
            if defines
                || (draft.level == 1 && role == "title" && style.is_none())
                || above.is_some_and(|(_, theirs)| !same(theirs, frame))
            {
                own.insert("frame".to_string(), frame.clone());
            }
            let draft = &mut self.items[index];
            draft.defines = defines;
            draft.style = style;
            draft.own = own;
            return;
        }

        for key in ["frame", "tail"] {
            if !properties[key].is_null() {
                own.insert(key.to_string(), properties[key].clone());
            }
        }
        let kind = draft.kind().to_string();
        let id = draft.id().to_string();
        let draft = &mut self.items[index];
        draft.own = own;
        draft.style = style.filter(|_| matches!(kind.as_str(), "text" | "shape"));
        match kind.as_str() {
            "picture" => {
                let written = self.picture(index, text(&properties, "picture").unwrap_or_default());
                let draft = &mut self.items[index];
                draft.wanted["properties"]["picture"] = written.as_str().into();
                draft.picture = Some(written);
            }
            "chart" => {
                let stem = self.chart(&id, &properties);
                self.items[index].chart = Some(stem);
            }
            "table" => {
                let stem = self.table(&id, &properties);
                self.items[index].table = Some(stem);
            }
            _ => {}
        }
    }

    /// Copies a picture beside the theme when the theme or a layout shows it, and beside the slides otherwise,
    /// returning its path from the presentation folder.
    fn picture(&mut self, index: usize, path: &str) -> String {
        let target = if self.items[index].level < 2 { "theme/media" } else { "media" };
        let key = (target, path.to_string());
        if let Some(copied) = self.media.get(&key) {
            return copied.written.clone();
        }
        let from = self.source.join(Path::new(path));
        let (stem, extension) = split_name(path);
        let mut written = format!("{target}/{stem}{extension}");
        let mut suffix = 2;
        while self.media.values().any(|copied| copied.written == written) {
            written = format!("{target}/{stem}-{suffix}{extension}");
            suffix += 1;
        }
        if !from.is_file() {
            self.findings.push(format!("{}: no picture at {path}", self.items[index].key));
        }
        self.media.insert(key, Copied { written: written.clone(), from });
        written
    }

    fn chart(&mut self, id: &str, properties: &Value) -> String {
        let stem = unique(text(properties, "chart").unwrap_or(id), "_", |stem| self.charts.contains_key(stem));
        let chart_type = text(properties, "type").unwrap_or_default().to_string();
        let family = Chart::family_of(&chart_type);
        let mut grid = vec![[vec!["series".to_string()], strings(&properties["categories"])].concat()];
        let mut series = IndexMap::new();
        for entry in items(&properties["series"]) {
            let name = text(entry, "name").unwrap_or_default().to_string();
            let mut row = vec![name.clone()];
            row.extend(
                items(&entry["values"]).iter().map(|value| value.as_f64().map_or(String::new(), YamlWriter::number)),
            );
            grid.push(row);
            let mut options = Object::new();
            if let Some(own) = text(entry, "type").filter(|own| *own != family) {
                options.insert("type".to_string(), own.into());
            }
            if flag(entry, "secondary") == Some(true) {
                options.insert("axis".to_string(), "secondary".into());
            }
            if entry["dash"].is_string() {
                options.insert("dash".to_string(), entry["dash"].clone());
            }
            options.extend(entries(&entry["outline"]).clone());
            options.extend(entries(&entry["points"]).clone());
            series.insert(name, options);
        }
        let series_in_columns = text(properties, "series_in") == Some("columns");
        if series_in_columns {
            grid = (0..grid[0].len())
                .map(|line| grid.iter().map(|row| row.get(line).cloned().unwrap_or_default()).collect())
                .collect();
        }
        let csv: String = grid.iter().map(|row| markup::csv_line(row)).collect();
        let mut data = markup::csv_path(properties, &stem);
        if self.charts.values().find(|chart| chart.data == data).is_some_and(|sharing| sharing.csv != csv) {
            data = format!("{stem}.csv");
            let mut suffix = 2;
            while self.charts.values().any(|chart| chart.data == data) {
                data = format!("{stem}-{suffix}.csv");
                suffix += 1;
            }
        }
        let style = text(properties, "style").map(str::to_string);
        if let Some(style) = &style {
            self.chart_styles.entry(style.clone()).or_default();
        }
        let chart = ChartDraft {
            stem: stem.clone(),
            data,
            chart_type,
            style,
            series_in_columns,
            totals: strings(&properties["totals"]),
            own: Object::new(),
            series,
            csv,
        };
        self.charts.insert(stem.clone(), chart);
        stem
    }

    /// A table's text, merges, and the row styles its rows name; what its columns, rows, and cells state comes from
    /// comparing loads.
    fn table(&mut self, id: &str, properties: &Value) -> String {
        let stem = unique(text(properties, "table").unwrap_or(id), "_", |stem| self.tables.contains_key(stem));
        let (heights, widths) = (items(&properties["heights"]), items(&properties["widths"]));
        let mut table = TableDraft {
            stem: stem.clone(),
            data: markup::csv_path(properties, &stem),
            style: text(properties, "style").map(str::to_string),
            header_rows: whole(&properties["header_rows"]).unwrap_or(0).max(0) as usize,
            text: vec![vec![String::new(); widths.len()]; heights.len()],
            merges: Vec::new(),
            columns: Default::default(),
            rows: Default::default(),
            cells: Default::default(),
        };
        let mut style = table
            .style
            .as_ref()
            .map(|style| self.table_styles.entry(style.clone()).or_insert_with(TableStyleDraft::default));
        for cell in items(&properties["cells"]) {
            let (row, column) = position(cell);
            table.set_text(row, column, markup::markup(items(&cell["paragraphs"]), None, false));
            let spans = [("rows", place_of(cell, "rows")), ("columns", place_of(cell, "columns"))];
            if spans.iter().any(|(_, span)| *span > 1) {
                let ends = [("row", row), ("column", column)].into_iter();
                let merge: YamlMap = ends
                    .chain(spans.into_iter().filter(|(_, span)| *span > 1))
                    .map(|(key, value)| (key.to_string(), YamlValue::Int(value as i64)))
                    .collect();
                table.merges.push(YamlValue::Map(merge));
            }
            if let Some(row_style) = text(&cell["properties"], "row_style") {
                if let Some(style) = &mut style {
                    style.rows.entry(row_style.to_string()).or_default();
                }
                if row > table.header_rows || row_style != "header" {
                    table.row(row).insert("style".to_string(), row_style.into());
                }
            }
        }
        for (column, width) in widths.iter().enumerate() {
            table.column(column + 1).insert("width".to_string(), width.clone());
        }
        for (row, height) in heights.iter().enumerate().filter(|(_, height)| !height.is_null()) {
            table.row(row + 1).insert("height".to_string(), height.clone());
        }
        self.tables.insert(stem.clone(), table);
        stem
    }
}

impl TableDraft {
    pub(super) fn set_text(&mut self, row: usize, column: usize, text: String) {
        if let Some(cell) =
            self.text.get_mut(row.wrapping_sub(1)).and_then(|cells| cells.get_mut(column.wrapping_sub(1)))
        {
            *cell = text;
        }
    }

    pub(super) fn text_at(&self, row: usize, column: usize) -> &str {
        self.text
            .get(row.wrapping_sub(1))
            .and_then(|cells| cells.get(column.wrapping_sub(1)))
            .map_or("", String::as_str)
    }
}

/// A key such as `stroke` and its dotted keys, or null where the item sets none of them.
fn group(properties: &Value, group: &str) -> Value {
    let found: Object = entries(properties)
        .iter()
        .filter(|(key, value)| {
            !value.is_null() && key.strip_prefix(group).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    if found.is_empty() { Value::Null } else { Value::Object(found) }
}
