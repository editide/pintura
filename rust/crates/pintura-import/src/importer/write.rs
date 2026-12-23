//! Writing the drafts as a presentation folder.

use std::fs;

use indexmap::IndexMap;
use pintura_export::node::{Object, dotnet_json, items, same};
use pintura_model::{NumberFormat, YamlValue, YamlWriter};
use serde_json::Value;

use super::markup::{csv_line, markup, plain};
use super::values::{YamlMap, nest, yaml};
use super::{ChartDraft, Depth, Importer, ItemDraft, TableDraft};
use crate::json::{entries, float, get, round_to, text, whole};

/// A level's bullet keys as the model's JSON writes them, and as the theme's files do.
pub const LEVEL_KEYS: [(&str, &str); 5] = [
    ("bullet", "bullet"),
    ("bulletColor", "bullet_color"),
    ("bulletSize", "bullet_size"),
    ("indent", "indent"),
    ("hanging", "hanging"),
];

impl Importer {
    pub(super) fn write(&self) -> Result<(), String> {
        for sub in ["theme", "slides", "charts", "tables"] {
            let path = self.folder.join(sub);
            if path.is_dir() {
                fs::remove_dir_all(&path).map_err(|error| format!("{}: {error}", path.display()))?;
            }
        }
        self.write_yaml("presentation.yaml", &self.presentation())?;
        self.write_yaml("theme/theme.yaml", &self.theme_file())?;
        self.write_yaml("theme/styles.yaml", &self.styles_file())?;
        for layout in self.layouts() {
            let id = text(layout, "id").unwrap_or_default();
            self.write_yaml(&format!("theme/layouts/{id}.yaml"), &self.layout_file(layout))?;
        }
        for slide in self.loaded_slides() {
            let id = text(slide, "id").unwrap_or_default();
            self.write_yaml(&format!("slides/{id}.yaml"), &self.slide_file(slide))?;
        }
        for chart in self.charts.values() {
            self.write_yaml(&format!("charts/{}.yaml", chart.stem), &chart_file(chart))?;
            self.write_file(&format!("charts/{}", chart.data), &chart.csv)?;
        }
        for table in self.tables.values() {
            self.write_yaml(&format!("tables/{}.yaml", table.stem), &table_file(table))?;
            self.write_file(&format!("tables/{}", table.data), &self.table_csv(table))?;
        }
        for copied in self.media.values().filter(|copied| copied.from.is_file()) {
            let target = self.folder.join(&copied.written);
            if !target.exists() {
                target
                    .parent()
                    .map_or(Ok(()), fs::create_dir_all)
                    .and_then(|()| fs::copy(&copied.from, &target))
                    .map_err(|error| format!("{}: {error}", copied.from.display()))?;
            }
        }
        Ok(())
    }

    fn write_yaml(&self, relative: &str, map: &YamlMap) -> Result<(), String> {
        self.write_file(relative, &YamlWriter::write(map))
    }

    fn write_file(&self, relative: &str, text: &str) -> Result<(), String> {
        let path = self.folder.join(relative);
        path.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&path, text))
            .map_err(|error| format!("{}: {error}", path.display()))
    }

    /// The slides that loaded where the JSON came from.
    fn loaded_slides(&self) -> impl Iterator<Item = &Value> {
        self.slides().iter().filter(|slide| slide["error"].is_null())
    }

    fn presentation(&self) -> YamlMap {
        let mut map = YamlMap::new();
        put(&mut map, "name", yaml(&self.deck["name"]));
        put(&mut map, "theme", "theme".into());
        put(&mut map, "size", yaml(&self.deck["size"]));
        if !self.fields.is_empty() {
            let fields = self.fields.iter().map(|(name, text)| (name.clone(), text.as_str().into())).collect();
            put(&mut map, "fields", YamlValue::Map(fields));
        }
        let mut slides = Vec::new();
        let mut section = None;
        for slide in self.loaded_slides() {
            let current = text(slide, "section");
            if let Some(name) = current.filter(|_| current != section) {
                slides.push(single("section", name.into()));
            }
            section = current;
            slides.push(yaml(&slide["id"]));
        }
        put(&mut map, "slides", YamlValue::List(slides));
        map
    }

    fn theme_file(&self) -> YamlMap {
        let theme = self.theme();
        let mut map: YamlMap =
            ["name", "colors", "fonts", "background"].iter().map(|key| (key.to_string(), yaml(&theme[*key]))).collect();
        if !entries(&theme["areas"]).is_empty() {
            put(&mut map, "areas", yaml(&theme["areas"]));
        }
        self.scope(&mut map, "theme/", 0);
        map
    }

    /// A level's title, placeholders, and elements.
    fn scope(&self, map: &mut YamlMap, scope: &str, level: Depth) {
        let owned: Vec<&ItemDraft> =
            self.items.iter().filter(|item| item.level == level && item.key.starts_with(scope)).collect();
        if let Some(title) = owned.iter().find(|item| item.role() == Some("title")) {
            put(map, "title", placeholder(title));
        }
        let placeholders: YamlMap = owned
            .iter()
            .filter(|item| {
                item.role() == Some("placeholder")
                    && (level == 2 || item.defines || item.style.is_some() || !item.own.is_empty())
            })
            .map(|item| (item.id().to_string(), placeholder(item)))
            .collect();
        if !placeholders.is_empty() {
            put(map, "placeholders", YamlValue::Map(placeholders));
        }
        // A slide's title or placeholder drawn over one of its elements is named in its elements where it's drawn.
        let mut stacking = false;
        let mut elements = Vec::new();
        for item in owned {
            match item.role() {
                None => {
                    elements.push(YamlValue::Map(self.element(item)));
                    stacking = level == 2;
                }
                Some(role) if stacking => elements.push(if role == "title" { role } else { item.id() }.into()),
                Some(_) => {}
            }
        }
        if !elements.is_empty() {
            put(map, "elements", YamlValue::List(elements));
        }
    }

    fn layout_file(&self, layout: &Value) -> YamlMap {
        let mut map = YamlMap::new();
        put(&mut map, "name", yaml(&layout["name"]));
        if !layout["background"].is_null() {
            put(&mut map, "background", yaml(&layout["background"]));
        }
        if layout["titleRemoved"] == true {
            put(&mut map, "title", "none".into());
        }
        let areas: YamlMap = entries(&layout["areas"])
            .iter()
            .filter(|(name, area)| !same(area, &self.theme()["areas"][name.as_str()]))
            .map(|(name, area)| (name.clone(), yaml(area)))
            .collect();
        if !areas.is_empty() {
            put(&mut map, "areas", YamlValue::Map(areas));
        }
        self.scope(&mut map, &format!("layout:{}/", text(layout, "id").unwrap_or_default()), 1);
        map
    }

    fn slide_file(&self, slide: &Value) -> YamlMap {
        let mut map = YamlMap::new();
        put(&mut map, "layout", yaml(&slide["layout"]));
        if !slide["background"].is_null() {
            put(&mut map, "background", yaml(&slide["background"]));
        }
        self.scope(&mut map, &format!("slide:{}/", text(slide, "id").unwrap_or_default()), 2);
        if !items(&slide["hide"]).is_empty() {
            put(&mut map, "hide", yaml(&slide["hide"]));
        }
        map
    }

    fn element(&self, draft: &ItemDraft) -> YamlMap {
        let mut map = YamlMap::new();
        put(&mut map, "id", draft.id().into());
        let properties = draft.properties();
        let ends = |from: &str, to: &str| {
            YamlValue::Map(IndexMap::from([
                ("from".to_string(), yaml(&properties[from])),
                ("to".to_string(), yaml(&properties[to])),
            ]))
        };
        let words = || markup(draft.paragraphs(), draft.styling.as_ref(), true).into();
        let content = match draft.kind() {
            "text" => words(),
            "shape" => yaml(&properties["shape"]),
            "line" => ends("from", "to"),
            "arc" => ends("arc.from", "arc.to"),
            "picture" => {
                let written = draft.picture.as_deref().unwrap_or_default();
                match draft.level {
                    0 => written.trim_start_matches("theme/").into(),
                    1 => format!("../{}", written.trim_start_matches("theme/")).into(),
                    _ => format!("../{written}").into(),
                }
            }
            "chart" => draft.chart.as_deref().unwrap_or_default().into(),
            "table" => draft.table.as_deref().unwrap_or_default().into(),
            _ => YamlValue::Null,
        };
        if content != YamlValue::Null {
            put(&mut map, draft.kind(), content);
        }
        if let Some(style) = &draft.style {
            put(&mut map, "style", style.as_str().into());
        }
        map.extend(nest(&draft.own));
        if let Some(area) = self.area(draft) {
            put(&mut map, "frame", area.into());
        }
        if draft.kind() == "shape" && !draft.paragraphs().is_empty() {
            put(&mut map, "text", words());
        }
        map
    }

    /// The area of a slide's layout its item's frame matches, which the slide names in place of the numbers.
    fn area(&self, draft: &ItemDraft) -> Option<&str> {
        let frame = draft.own.get("frame")?;
        let layout = self.layout_of(draft)?;
        let layout = self.layouts().iter().find(|candidate| candidate["id"] == layout)?;
        entries(&layout["areas"]).iter().find(|(_, area)| same(area, frame)).map(|(name, _)| name.as_str())
    }

    fn styles_file(&self) -> YamlMap {
        let theme = self.theme();
        let mut base = as_map(yaml(&theme["text"]));
        let mut levels = YamlMap::new();
        for (number, node) in entries(&theme["levels"]) {
            let mut level = YamlMap::new();
            for (key, written) in LEVEL_KEYS {
                if !node[key].is_null() {
                    put(&mut level, written, yaml(&node[key]));
                }
            }
            level.extend(as_map(yaml(&node["properties"])));
            levels.insert(number.clone(), YamlValue::Map(level));
        }
        put_map(&mut base, "levels", levels);
        let mut map = YamlMap::new();
        put(&mut map, "text", YamlValue::Map(base));
        put_map(&mut map, "shape_text", nest(&self.shape_text));
        put_map(&mut map, "shape", nest(&self.shape_base));
        if let Some(fit) = &self.picture_fit {
            put(&mut map, "picture", single("fit", fit.as_str().into()));
        }
        put_map(&mut map, "line", nest(&self.line_base));
        put_map(&mut map, "chart", nest(&self.chart_base));
        put_map(&mut map, "styles", nest_each(&self.styles));
        let tables = self.table_styles.iter().map(|(name, style)| {
            let mut table = nest_each(&style.rows);
            if !style.banded.is_null() {
                put(&mut table, "banded", yaml(&style.banded));
            }
            (name.clone(), YamlValue::Map(table))
        });
        put_map(&mut map, "tables", tables.collect());
        put_map(&mut map, "charts", nest_each(&self.chart_styles));
        let formats = entries(&theme["formats"]).iter().map(|(name, node)| {
            let format = entries(node).iter().map(|(key, value)| {
                if key == "negativeColor" {
                    let style = self.negative_styles.get(&dotnet_json(value)).map(String::as_str);
                    return ("negative_style".to_string(), style.unwrap_or_default().into());
                }
                (key.clone(), yaml(value))
            });
            (name.clone(), YamlValue::Map(format.collect()))
        });
        put_map(&mut map, "formats", formats.collect());
        map
    }

    /// The table's CSV: a cell a format spells as the value it spells, and any other as its text.
    fn table_csv(&self, table: &TableDraft) -> String {
        let formats = &self.theme()["formats"];
        let written = |row: usize, column: usize| {
            let shown = table.text_at(row, column);
            let levels = [table.cells.get(&(row, column)), table.rows.get(&row), table.columns.get(&column)];
            let format = levels.into_iter().flatten().find_map(|level| get(level, "format").as_str());
            format
                .filter(|_| row > table.header_rows)
                .and_then(|format| formats[format].as_object())
                .and_then(|definition| unspell(shown, definition))
                .map_or_else(|| shown.to_string(), YamlWriter::number)
        };
        (1..=table.row_count())
            .map(|row| csv_line(&(1..=table.column_count()).map(|column| written(row, column)).collect::<Vec<_>>()))
            .collect()
    }
}

fn put(map: &mut YamlMap, key: &str, value: YamlValue) {
    map.insert(key.to_string(), value);
}

/// Sets a map's key to another, unless that one is empty.
fn put_map(map: &mut YamlMap, key: &str, value: YamlMap) {
    if !value.is_empty() {
        put(map, key, YamlValue::Map(value));
    }
}

fn single(key: &str, value: YamlValue) -> YamlValue {
    YamlValue::Map(IndexMap::from([(key.to_string(), value)]))
}

fn as_map(value: YamlValue) -> YamlMap {
    match value {
        YamlValue::Map(map) => map,
        _ => YamlMap::new(),
    }
}

fn nest_each(maps: &IndexMap<String, Object>) -> YamlMap {
    maps.iter().map(|(name, own)| (name.clone(), YamlValue::Map(nest(own)))).collect()
}

/// A placeholder at the theme or a layout, or a slide's words with any key it states: plain text when it states none.
fn placeholder(draft: &ItemDraft) -> YamlValue {
    let mut map = YamlMap::new();
    if draft.level == 2 {
        let words = draft.paragraphs().first().map_or(String::new(), |first| plain(items(&first["runs"]), true, false));
        if draft.style.is_none() && draft.own.is_empty() {
            return words.into();
        }
        put(&mut map, "text", words.into());
    }
    if let Some(frame) = draft.own.get("frame") {
        put(&mut map, "frame", yaml(frame));
    }
    if let Some(style) = &draft.style {
        put(&mut map, "style", style.as_str().into());
    }
    map.extend(nest(&draft.own));
    YamlValue::Map(map)
}

fn chart_file(chart: &ChartDraft) -> YamlMap {
    let mut map = YamlMap::new();
    put(&mut map, "type", chart.chart_type.as_str().into());
    if let Some(style) = &chart.style {
        put(&mut map, "style", style.as_str().into());
    }
    put(&mut map, "data", chart.data.as_str().into());
    if chart.series_in_columns {
        put(&mut map, "series_in", "columns".into());
    }
    if !chart.totals.is_empty() {
        put(&mut map, "totals", YamlValue::List(chart.totals.iter().map(|total| total.as_str().into()).collect()));
    }
    map.extend(nest(&chart.own));
    let mut series = nest_each(&chart.series);
    series.retain(|_, own| !matches!(own, YamlValue::Map(own) if own.is_empty()));
    put_map(&mut map, "series", series);
    map
}

fn table_file(table: &TableDraft) -> YamlMap {
    let mut map = YamlMap::new();
    put(&mut map, "data", table.data.as_str().into());
    if let Some(style) = &table.style {
        put(&mut map, "style", style.as_str().into());
    }
    if table.header_rows > 0 {
        put(&mut map, "header_rows", YamlValue::Int(table.header_rows as i64));
    }
    let columns = table.columns.iter().filter(|(_, own)| !own.is_empty()).map(|(column, _)| *column).max();
    if let Some(columns) = columns {
        let own = |column: usize| table.columns.get(&column).map_or(YamlMap::new(), nest);
        put(&mut map, "columns", YamlValue::List((1..=columns).map(|column| YamlValue::Map(own(column))).collect()));
    }
    let rows = table.rows.iter().filter(|(_, own)| !own.is_empty());
    put_map(&mut map, "rows", rows.map(|(row, own)| (row.to_string(), YamlValue::Map(nest(own)))).collect());
    let cells: Vec<YamlValue> = table
        .cells
        .iter()
        .filter(|(_, own)| !own.is_empty())
        .map(|((row, column), own)| {
            let mut cell = YamlMap::new();
            put(&mut cell, "row", YamlValue::Int(*row as i64));
            put(&mut cell, "column", YamlValue::Int(*column as i64));
            cell.extend(nest(own));
            YamlValue::Map(cell)
        })
        .collect();
    if !cells.is_empty() {
        put(&mut map, "cells", YamlValue::List(cells));
    }
    if !table.merges.is_empty() {
        put(&mut map, "merge", YamlValue::List(table.merges.clone()));
    }
    map
}

/// The number a format spells as `text`, or none when it spells none that way.
fn unspell(shown: &str, definition: &Object) -> Option<f64> {
    let definition = &Value::Object(definition.clone());
    if !definition["date"].is_null() {
        return None;
    }
    let own = |key: &str| text(definition, key).map(str::to_string);
    let format = NumberFormat {
        scale: float(definition, "scale"),
        decimals: whole(&definition["decimals"]).map(|decimals| decimals as i32),
        separator: match &definition["separator"] {
            Value::Bool(separated) => Some(if *separated { "," } else { "" }.to_string()),
            _ => own("separator"),
        },
        decimal: own("decimal"),
        prefix: own("prefix"),
        suffix: own("suffix"),
        negative: own("negative"),
        ..NumberFormat::default()
    };
    let (negative, digits) = match shown.strip_prefix('(').and_then(|rest| rest.strip_suffix(')')) {
        Some(inner) => (true, inner),
        None => shown.strip_prefix('-').map_or((false, shown), |rest| (true, rest)),
    };
    let digits = digits.strip_prefix(format.prefix.as_deref().unwrap_or("")).unwrap_or(digits);
    let digits = digits.strip_suffix(format.suffix.as_deref().unwrap_or("")).unwrap_or(digits);
    let mark = format.decimal.as_deref().unwrap_or(".");
    let decimals = format.decimals.unwrap_or(0).max(0);
    let (whole, fraction) = if decimals > 0 {
        // The fixed number of decimal places identifies the mark even when it also groups thousands.
        let at = digits.len().checked_sub(decimals as usize + mark.len()).filter(|at| *at > 0)?;
        (digits.get(..at)?, digits.get(at..)?.strip_prefix(mark)?)
    } else {
        (digits, "")
    };
    let separator = format.separator.as_deref().unwrap_or(",");
    let whole = if separator.is_empty() { whole.to_string() } else { whole.replace(separator, "") };
    let value = decimal(&if fraction.is_empty() { whole } else { format!("{whole}.{fraction}") })?;
    let scale = format.scale.unwrap_or(1.0);
    let places = (decimals + scale.log10().round_ties_even() as i32).clamp(0, 15);
    let value = round_to(if negative { -value } else { value } / scale, places);
    (format.spell(value) == shown).then_some(value)
}

/// Digits with at most one point, and nothing else.
fn decimal(text: &str) -> Option<f64> {
    let plain = text.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.');
    text.parse().ok().filter(|_| plain)
}
