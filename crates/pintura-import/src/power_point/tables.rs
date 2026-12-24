//! Tables, with each cell's properties in full, and their rules and number formats settled between cells.

use std::collections::HashSet;

use indexmap::IndexMap;
use pintura_export::node::{Object, dotnet_json, items, number, same};
use pintura_model::TextProperties;
use serde_json::{Value, json};

use super::elements::{is_drawn_stroke, item};
use super::formats::describe;
use super::text::{Paragraph, Run, common};
use super::values::{Layers, box_properties, draws, frame, merge, paragraph_properties};
use super::{Ids, Part, PowerPointMapping, take};
use crate::json::{entries, first, flag, float, get, integer, round, text, whole};

/// A number a body cell spells, by the cell's index, and the format that spells it.
struct Spelled {
    cell: usize,
    column: i64,
    value: f64,
    format: Value,
}

impl PowerPointMapping<'_> {
    pub(super) fn table(&mut self, element: &Value, slide: &str, ids: &mut Ids, part: &Part) -> Value {
        let place = part.to_string();
        let id = self.id(element, "table", ids, part);
        let stem = take(slide, "-", &mut self.table_stems);
        let layers = Layers::of(element);
        let rows = items(&element["rows"]);
        let mut properties = Object::from_iter([
            ("frame".to_string(), frame(element)),
            ("table".to_string(), stem.as_str().into()),
            ("data".to_string(), format!("{stem}.csv").into()),
        ]);
        let headed = flag(&element["properties"], "first_row") == Some(true);
        let header_rows = if headed { header_rows(element, rows) } else { 0 };
        if header_rows > 0 {
            properties.insert("header_rows".to_string(), header_rows.into());
        }
        properties.extend(self.text.clone());
        let width = |column: &Value| number(round(float(column, "width").unwrap_or(0.0)));
        properties.insert("widths".to_string(), items(&element["columns"]).iter().map(width).collect());

        let mut cells = Vec::new();
        let mut heights = Vec::new();
        let mut numbers = Vec::new();
        for row in rows {
            let row_number = integer(row, "index").unwrap_or(0) + 1;
            for cell in uncovered(row) {
                let (mapped, shown) = self.cell(element, row, cell, &layers, row_number, &place);
                if row_number > header_rows as i64
                    && let Some((value, format)) = Self::read_number(shown.trim())
                {
                    let column = whole(&mapped["column"]).unwrap_or(0);
                    numbers.push(Spelled { cell: cells.len(), column, value, format });
                }
                cells.push(mapped);
            }
            let height = float(row, "height").unwrap_or(0.0);
            // The tools' content height includes the cells' insets.
            let content = float(row, "content_height").unwrap_or(height);
            heights.push(if height - content > 1.0 { number(round(height)) } else { Value::Null });
        }
        share_rules(&mut cells, header_rows as i64);
        self.name_formats(&mut cells, numbers);
        properties.insert("heights".to_string(), heights.into());
        properties.insert("cells".to_string(), cells.into());
        item(id, "table", properties, None)
    }

    /// A cell as the model's, and its text on one line.
    fn cell(
        &mut self,
        element: &Value,
        row: &Value,
        cell: &Value,
        layers: &Layers,
        row_number: i64,
        place: &str,
    ) -> (Value, String) {
        let bare;
        let component = if cell["text_component"].is_null() {
            let words = text(cell, "text").unwrap_or_default();
            bare = json!({ "paragraph_list": [{ "runs": [{ "text": words }] }] });
            &bare
        } else {
            &cell["text_component"]
        };
        let layers = Layers {
            text: merge(&[&layers.text, &row["default_text_style"], &cell["default_text_style"]]),
            paragraph: merge(&[&layers.paragraph, &row["default_paragraph_style"], &cell["default_paragraph_style"]]),
            bullet: layers.bullet.clone(),
        };
        let mut paragraphs = self.expand(component, &layers, place, &[], false);
        if paragraphs.is_empty() {
            let mut properties = self.character(&layers.text, place);
            properties.extend(paragraph_properties(&layers.paragraph));
            paragraphs.push(Paragraph { properties, ..Paragraph::default() });
        }

        let runs = || paragraphs.iter().flat_map(|paragraph| &paragraph.runs);
        let character = if runs().any(Run::is_worded) { common(runs()) } else { paragraphs[0].properties.clone() };
        let mut properties: Object = TextProperties::CHARACTER
            .iter()
            .filter_map(|key| Some((key.to_string(), character.get(*key)?.clone())))
            .collect();
        if let Some(align) = paragraphs[0].properties.get("align") {
            properties.insert("align".to_string(), align.clone());
        }
        let layout = merge(&[&element["default_text_layout"], &row["default_text_layout"], &component["text_layout"]]);
        properties.extend(box_properties(&layout, None, None));
        let fill = self.color(cell_fill(element, row, cell), place);
        if draws(&fill) {
            properties.insert("fill".to_string(), fill);
        }
        let borders =
            merge(&[&element["default_borders"], &row["default_borders"], &cell["style"]["borders"], &cell["borders"]]);
        for side in ["top", "bottom", "left", "right"] {
            let border = &borders[side];
            let style = json!({
                "border_color": border["color"],
                "border_weight": border["weight"],
                "border_dash_type": border["dash_type"],
            });
            let stroke = self.stroke(&style, place);
            if is_drawn_stroke(&stroke) {
                let keys = entries(&stroke).iter();
                properties.extend(
                    keys.map(|(key, value)| (key.replacen("stroke", &format!("border_{side}"), 1), value.clone())),
                );
            }
        }
        let shown = paragraphs.iter().map(Paragraph::text).collect::<Vec<String>>().join(" ");
        let spans = [first(&[&cell["column_span"], &cell["grid_span"]]), &cell["row_span"]];
        let [columns, rows] = spans.map(|span| whole(span).unwrap_or(1).max(1));
        let paragraphs = self.paragraphs(&paragraphs, place);
        let mapped = json!({
            "row": row_number,
            "column": integer(cell, "index").unwrap_or(0) + 1,
            "rows": rows,
            "columns": columns,
            "properties": properties,
            "paragraphs": paragraphs,
        });
        (mapped, shown)
    }

    /// Names a table's number formats. A positive number doesn't show how its format spells a negative, so it takes
    /// what its column's negatives show, or the table's; and negatives in a color of their own, where the positives
    /// beside them have another, give their format that color.
    fn name_formats(&mut self, cells: &mut [Value], mut numbers: Vec<Spelled>) {
        let shape = |format: &Value| {
            let mut shape = entries(format).clone();
            shape.shift_remove("negative");
            dotnet_json(&shape.into())
        };
        let color = |cell: usize| {
            let color = &cells[cell]["properties"]["color"];
            (!color.is_null()).then(|| dotnet_json(color))
        };
        let negatives: Vec<(i64, String, Value)> = numbers
            .iter()
            .filter(|own| own.value < 0.0)
            .map(|own| (own.column, shape(&own.format), own.format["negative"].clone()))
            .collect();
        let reddened: HashSet<String> =
            numbers.iter().filter(|own| own.value < 0.0).map(|own| dotnet_json(&own.format)).collect();
        for own in numbers.iter_mut().filter(|own| own.value >= 0.0) {
            let alike = shape(&own.format);
            let shown = negatives
                .iter()
                .find(|(column, shape, _)| *column == own.column && *shape == alike)
                .or_else(|| negatives.iter().find(|(_, shape, _)| *shape == alike))
                .or(negatives.first());
            own.format["negative"] = shown.map_or_else(|| "parentheses".into(), |(_, _, negative)| negative.clone());
        }
        let colors: HashSet<Option<String>> =
            numbers.iter().filter(|own| own.value < 0.0).map(|own| color(own.cell)).collect();
        let shared = colors.iter().next().filter(|_| colors.len() == 1).cloned().flatten();
        let columns: HashSet<i64> = negatives.iter().map(|(column, _, _)| *column).collect();
        let red = shared.is_some()
            && numbers
                .iter()
                .filter(|own| own.value >= 0.0 && columns.contains(&own.column))
                .all(|own| color(own.cell) != shared);
        let red =
            numbers.iter().find(|own| red && own.value < 0.0).map(|own| cells[own.cell]["properties"]["color"].clone());
        for Spelled { cell, mut format, .. } in numbers {
            if let Some(red) = red.as_ref().filter(|_| reddened.contains(&dotnet_json(&format))) {
                format["negativeColor"] = red.clone();
            }
            let hint = describe(&format);
            cells[cell]["properties"]["format"] = self.format_name(format, &hint).into();
        }
    }
}

fn uncovered(row: &Value) -> impl Iterator<Item = &Value> {
    items(&row["cells"]).iter().filter(|cell| flag(cell, "is_covered") != Some(true))
}

fn cell_fill<'a>(element: &'a Value, row: &'a Value, cell: &'a Value) -> &'a Value {
    first(&[&cell["style"]["fill"], &cell["fill"], &row["default_cell_fill"], &element["default_cell_fill"]])
}

/// PowerPoint marks only the first row a header, so the header runs on through the rows a cell of the first spans, and
/// those filled as the first is.
fn header_rows(element: &Value, rows: &[Value]) -> usize {
    let Some(top) = rows.first() else {
        return 0;
    };
    let mut count = uncovered(top).filter_map(|cell| integer(cell, "row_span")).max().unwrap_or(1).max(1) as usize;
    let fill = uncovered(top).next().map_or(&Value::Null, |cell| cell_fill(element, top, cell));
    let filled_alike = |row: &Value| {
        uncovered(row).next().is_some() && uncovered(row).all(|cell| same(cell_fill(element, row, cell), fill))
    };
    while fill.is_object() && count + 1 < rows.len() && filled_alike(&rows[count]) {
        count += 1;
    }
    count.min(rows.len())
}

/// Leaves each rule between two cells on one of them, where PowerPoint keeps it on both. A rule between rows stays on
/// the one whose row shows more: its other rule, bold, or being the header; the lower one when they show as much, as a
/// rule above a total. A rule between columns stays on the left one, as its right border.
fn share_rules(cells: &mut [Value], header_rows: i64) {
    let at = |cell: &Value, key: &str| whole(&cell[key]).unwrap_or(0);
    let rule = |cell: &Value, side: &str| -> Option<Object> {
        let mut keys: Object = entries(&cell["properties"])
            .iter()
            .filter_map(|(key, value)| Some((key.strip_prefix(side)?.to_string(), value.clone())))
            .collect();
        keys.sort_keys();
        (!keys.is_empty()).then_some(keys)
    };
    let alike = |one: &Value, side: &str, other: &Value, other_side: &str| {
        let drawn = |cell: &Value, side: &str| rule(cell, side).map(|rule| dotnet_json(&rule.into()));
        drawn(one, side).is_some_and(|rule| drawn(other, other_side) == Some(rule))
    };
    let weight = |cell: &Value| {
        let shows = [
            rule(cell, "border_top").is_some(),
            rule(cell, "border_bottom").is_some(),
            *get(entries(&cell["properties"]), "bold") == true,
            at(cell, "row") <= header_rows,
        ];
        shows.into_iter().filter(|shown| *shown).count()
    };
    let mut drops: Vec<(usize, &str)> = Vec::new();
    // One side for every rule along a boundary, so a rule across the row stays the row's.
    let mut boundaries: IndexMap<i64, Vec<(usize, usize)>> = IndexMap::new();
    for (upper, cell) in cells.iter().enumerate() {
        let below = at(cell, "row") + at(cell, "rows");
        let lower = cells.iter().position(|other| {
            at(other, "row") == below && ["column", "columns"].iter().all(|key| at(other, key) == at(cell, key))
        });
        if let Some(lower) = lower.filter(|lower| alike(cell, "border_bottom", &cells[*lower], "border_top")) {
            boundaries.entry(below).or_default().push((upper, lower));
        }
    }
    for boundary in boundaries.values() {
        let uppers: usize = boundary.iter().map(|(upper, _)| weight(&cells[*upper])).sum();
        let lowers: usize = boundary.iter().map(|(_, lower)| weight(&cells[*lower])).sum();
        drops.extend(
            boundary.iter().map(
                |(upper, lower)| {
                    if lowers >= uppers { (*upper, "border_bottom") } else { (*lower, "border_top") }
                },
            ),
        );
    }
    for cell in cells.iter() {
        let beside = at(cell, "column") + at(cell, "columns");
        let right = cells.iter().position(|other| {
            at(other, "column") == beside && ["row", "rows"].iter().all(|key| at(other, key) == at(cell, key))
        });
        if let Some(right) = right.filter(|right| alike(cell, "border_right", &cells[*right], "border_left")) {
            drops.push((right, "border_left"));
        }
    }
    for (cell, side) in drops {
        if let Some(properties) = cells[cell]["properties"].as_object_mut() {
            properties.retain(|key, _| !key.starts_with(side));
        }
    }
}
