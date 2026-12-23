//! What each style sets, from the first load, in which every style was empty.

use indexmap::IndexMap;
use pintura_export::node::{Object, items, same};
use pintura_model::{ChartProperties, TableFormatting, TextProperties};
use serde_json::Value;

use super::values::{CELL_KEYS, consensus, difference, fill_in, mode, settled, wanted};
use super::{Importer, TableDraft, TableStyleDraft, cells_by_position, place_of, position};
use crate::json::{entries, get, text};

struct CellView<'a> {
    row: usize,
    column: usize,
    /// The last column it spans.
    last: usize,
    wanted: &'a Object,
    difference: Object,
}

impl Importer {
    /// Gives each style what most of the things naming it differ from the first load by.
    pub(super) fn infer_styles(&mut self, loaded: &IndexMap<String, &Value>) {
        let mut observed: IndexMap<&str, Vec<Object>> = IndexMap::new();
        for draft in &self.items {
            let (Some(style), Some(item)) = (text(draft.properties(), "style"), loaded.get(&draft.key)) else {
                continue;
            };
            if matches!(draft.kind(), "text" | "shape") {
                let had = entries(&item["properties"]);
                let own = difference(entries(draft.properties()), had, &TextProperties::STYLE);
                observed.entry(style).or_default().push(own);
            }
        }
        for (style, differences) in observed {
            fill_in(self.styles.entry(style.to_string()).or_default(), consensus(&differences));
        }
        self.infer_charts(loaded);
        for draft in &self.items {
            if let Some(item) = loaded.get(&draft.key)
                && let Some(table) = draft.table.as_ref().and_then(|stem| self.tables.get_mut(stem))
            {
                let cells = cell_views(draft.properties(), &item["properties"]);
                infer_columns(table, &cells);
                infer_rows(table, &cells);
                if let Some(style) = table.style.as_ref().and_then(|style| self.table_styles.get_mut(style)) {
                    infer_table_style(table, style, &cells);
                }
            }
        }
    }

    fn infer_charts(&mut self, loaded: &IndexMap<String, &Value>) {
        let charted: Vec<(Option<&String>, Object)> = self
            .items
            .iter()
            .filter_map(|draft| {
                let chart = &self.charts[draft.chart.as_ref()?];
                let had = &loaded.get(&draft.key)?["properties"];
                Some((chart.style.as_ref(), chart_difference(draft.properties(), had)))
            })
            .collect();
        if charted.len() > 1 {
            for (key, value) in &charted[0].1 {
                if charted.iter().all(|(_, other)| other.get(key).is_some_and(|other| same(other, value))) {
                    self.chart_base.insert(key.clone(), value.clone());
                }
            }
        }
        let mut styled: IndexMap<&String, Vec<Object>> = IndexMap::new();
        for (style, difference) in &charted {
            if let Some(style) = style {
                let mut own = difference.clone();
                own.retain(|key, _| !self.chart_base.contains_key(key));
                styled.entry(style).or_default().push(own);
            }
        }
        for (style, differences) in styled {
            self.chart_styles.entry(style.clone()).or_default().extend(consensus(&differences));
        }
    }
}

fn chart_difference(properties: &Value, loaded: &Value) -> Object {
    ChartProperties::KEYS
        .iter()
        .filter(|key| !properties[**key].is_null() && !settled(key, &properties[**key], &loaded[**key]))
        .map(|key| (key.to_string(), properties[*key].clone()))
        .collect()
}

fn cell_views<'a>(properties: &'a Value, loaded: &Value) -> Vec<CellView<'a>> {
    let first = cells_by_position(loaded);
    items(&properties["cells"])
        .iter()
        .map(|cell| {
            let (row, column) = position(cell);
            let wanted = entries(&cell["properties"]);
            let had = first.get(&(row, column)).map_or(&Value::Null, |cell| &cell["properties"]);
            CellView {
                row,
                column,
                last: column + place_of(cell, "columns") - 1,
                wanted,
                difference: difference(wanted, entries(had), &CELL_KEYS),
            }
        })
        .collect()
}

/// A column sets what most of its cells differ by, and a left or right border every cell on that edge has alike.
fn infer_columns(table: &mut TableDraft, cells: &[CellView]) {
    for column in 1..=table.column_count() {
        let in_column: Vec<&CellView> = cells.iter().filter(|cell| cell.column == column).collect();
        let texts: Vec<Object> = in_column
            .iter()
            .map(|cell| {
                let mut own = cell.difference.clone();
                own.retain(|key, _| TableFormatting::TEXT.contains(&key.as_str()));
                own
            })
            .collect();
        table.column(column).extend(consensus(&texts));

        let body: Vec<&CellView> = in_column.into_iter().filter(|cell| cell.row > table.header_rows).collect();
        let formats = body.iter().map(|cell| get(cell.wanted, "format")).filter(|format| !format.is_null());
        let format = mode(formats.clone());
        if !format.is_null() {
            let alike = formats.filter(|other| same(other, &format)).count();
            let worded = body.iter().filter(|cell| !table.text_at(cell.row, cell.column).is_empty()).count();
            if alike * 2 > worded {
                table.column(column).insert("format".to_string(), format);
            }
        }

        // A cell can't clear what its column sets unless the JSON says none, so a column takes only a border every cell
        // on its edge has.
        for side in ["border_left", "border_right"] {
            let on_edge =
                cells.iter().filter(|cell| column == if side == "border_left" { cell.column } else { cell.last });
            let edge: Vec<Value> = on_edge
                .map(|cell| {
                    let mut border = cell.difference.clone();
                    border.retain(|key, _| key.strip_prefix(side).is_some_and(|rest| rest.starts_with('.')));
                    border.sort_keys();
                    Value::Object(border)
                })
                .collect();
            if let Some(border) = edge.first()
                && edge.iter().all(|other| same(other, border))
            {
                table.column(column).extend(entries(border).clone());
            }
        }
    }
}

/// A text property every cell of a row wants alike goes on the row, when some cell doesn't get it from its column.
fn infer_rows(table: &mut TableDraft, cells: &[CellView]) {
    for row in 1..=table.row_count() {
        let in_row: Vec<&CellView> = cells.iter().filter(|cell| cell.row == row).collect();
        if in_row.len() < 2 {
            continue;
        }
        for key in TableFormatting::TEXT {
            let shared = wanted(key, get(in_row[0].wanted, key));
            if shared.is_null() || !in_row.iter().all(|cell| same(&wanted(key, get(cell.wanted, key)), &shared)) {
                continue;
            }
            let missing = in_row.iter().any(|cell| {
                match table.columns.get(&cell.column).and_then(|own| own.get(key)).filter(|set| !set.is_null()) {
                    Some(set) => !same(set, &shared),
                    None => cell.difference.contains_key(key),
                }
            });
            if missing {
                table.row(row).insert(key.to_string(), shared);
            }
        }
    }
}

/// A row style sets what most of its rows' cells differ by beyond their columns, and banding is the fill most even body
/// rows without a row style share.
fn infer_table_style(table: &TableDraft, style: &mut TableStyleDraft, cells: &[CellView]) {
    let row_style =
        |row: usize| cells.iter().find(|cell| cell.row == row).and_then(|cell| get(cell.wanted, "row_style").as_str());
    for (name, set) in &mut style.rows {
        let differences: Vec<Object> = cells
            .iter()
            .filter(|cell| row_style(cell.row) == Some(name.as_str()))
            .map(|cell| {
                let column = table.columns.get(&cell.column);
                let mut own = cell.difference.clone();
                own.retain(|key, value| {
                    let from_column = column.and_then(|column| column.get(key)).is_some_and(|set| same(set, value));
                    !key.starts_with("border_left") && !key.starts_with("border_right") && !from_column
                });
                own
            })
            .collect();
        let mut agreed = consensus(&differences);
        // Likewise, a row style takes only a border all its cells have.
        agreed.retain(|key, value| {
            !key.starts_with("border_")
                || differences.iter().all(|own| own.get(key).is_some_and(|other| same(other, value)))
        });
        fill_in(set, agreed);
    }
    let even: Vec<&CellView> = cells
        .iter()
        .filter(|cell| {
            cell.row > table.header_rows
                && (cell.row - table.header_rows).is_multiple_of(2)
                && row_style(cell.row).is_none()
        })
        .collect();
    let fills = even.iter().map(|cell| get(cell.wanted, "fill"));
    let banded = mode(fills.clone());
    if style.banded.is_null() && !banded.is_null() && fills.filter(|fill| same(fill, &banded)).count() * 2 > even.len()
    {
        style.banded = banded;
    }
}
