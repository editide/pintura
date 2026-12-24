//! Comparing what loads with what was wanted, and stating what differs.

use std::sync::LazyLock;

use indexmap::{IndexMap, IndexSet};
use pintura_export::node::{Object, dotnet_json, items, same};
use pintura_model::{LoadError, Presentation};
use regex::Regex;
use serde_json::Value;

use super::values::{SIDES, is_chart_key, settled, wanted};
use super::{Importer, ItemDraft, cells_by_position, load, place_of, position};
use crate::json::{entries, get, text};

/// File names, which the import chooses, and values its files carry rather than its keys.
const UNSTATED: [&str; 4] = ["chart", "data", "table", "categories"];
const STRUCTURE: [&str; 8] = ["shape", "picture", "type", "header_rows", "from", "to", "arc.from", "arc.to"];

/// What a key belongs to: the item, one of its chart's series, or the table cell at a row and column.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    Item(String),
    Series(String, String),
    Cell(usize, usize, String),
}

impl Key {
    /// Whether this is a label's position, and `residue` is yet to show those labels.
    pub fn waits_for_labels(&self, residue: &IndexMap<Key, Value>) -> bool {
        let show = || "data_labels.show".to_string();
        match self {
            Self::Item(key) if key == "data_labels.position" => residue.contains_key(&Self::Item(show())),
            Self::Series(name, key) if key == "data_labels.position" => {
                residue.contains_key(&Self::Series(name.clone(), show()))
            }
            _ => false,
        }
    }
}

/// How a load of the drafts went.
enum Attempt {
    Loaded(Box<Presentation>),
    /// What failed, each with the scope it is in: `slide:id/` or `layout:id/`.
    Broken(Vec<(LoadError, String)>),
}

impl Importer {
    /// Loads what the drafts write, as the model's JSON.
    pub(super) fn write_and_load(&mut self) -> Result<Value, String> {
        // One element the format can't hold costs that element, not the whole import.
        loop {
            let failures = match self.attempt()? {
                Attempt::Loaded(presentation) => return Self::snapshot(&presentation),
                Attempt::Broken(failures) => failures,
            };
            for (error, scope) in failures {
                let (culprit, error) = match self.named(&error, &scope) {
                    Some(named) => (named, error),
                    None => self.culprit(error, &scope)?,
                };
                let left = self.items.remove(culprit);
                let problem = error.problem;
                self.findings.push(format!("{}: left out, since it doesn't load as written: {problem}", left.key));
            }
        }
    }

    /// The element of `scope` the error's key path names, as `elements.id` or a key under it.
    fn named(&self, error: &LoadError, scope: &str) -> Option<usize> {
        let path = error.origin.path.strip_prefix("elements.")?;
        let element = format!("{scope}element/");
        self.items.iter().position(|item| {
            let rest = item.key.strip_prefix(&element).and_then(|id| path.strip_prefix(id));
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '[']))
        })
    }

    fn attempt(&self) -> Result<Attempt, String> {
        static LAYOUT_FILE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"theme/layouts/([^/]+)\.yaml$").expect("valid regex"));
        self.write()?;
        match load(&self.folder) {
            Ok(presentation) => {
                let failures: Vec<_> = presentation
                    .slides
                    .iter()
                    .filter_map(|slide| Some((slide.error.clone()?, format!("slide:{}/", slide.id))))
                    .collect();
                Ok(if failures.is_empty() {
                    Attempt::Loaded(Box::new(presentation))
                } else {
                    Attempt::Broken(failures)
                })
            }
            Err(error) => {
                let scope = LAYOUT_FILE.captures(&error.origin.file).map(|found| format!("layout:{}/", &found[1]));
                match scope {
                    Some(scope) => Ok(Attempt::Broken(vec![(error, scope)])),
                    None => Err(error.to_string()),
                }
            }
        }
    }

    /// An item of `scope` it can't load with, and that item's error, for an error that names no element: takes the scope's
    /// items away in turn until it loads, and answers the last, since several may each fail alone and `write_and_load`
    /// asks again.
    fn culprit(&mut self, mut error: LoadError, scope: &str) -> Result<(usize, LoadError), String> {
        let mut taken: Vec<(usize, ItemDraft)> = Vec::new();
        let mut found = None;
        while found.is_none() {
            let Some(index) = self.items.iter().position(|item| item.key.starts_with(scope)) else {
                let kind = scope.split(':').next().unwrap_or_default();
                found = Some(Err(format!("the import wrote a {kind} that doesn't load: {error}")));
                break;
            };
            taken.push((index, self.items.remove(index)));
            match self.attempt() {
                Ok(Attempt::Broken(failures)) => match failures.into_iter().find(|(_, broken)| broken == scope) {
                    Some((still, _)) => error = still,
                    None => found = Some(Ok(index + taken.len() - 1)),
                },
                Ok(Attempt::Loaded(_)) => found = Some(Ok(index + taken.len() - 1)),
                Err(failure) => found = Some(Err(failure)),
            }
        }
        for (index, item) in taken.into_iter().rev() {
            self.items.insert(index, item);
        }
        found.expect("the search ends with an answer").map(|index| (index, error))
    }

    /// States a key where the item's level can: on the item, its chart, or its table.
    pub(super) fn state(&mut self, index: usize, key: &Key, value: &Value) {
        let draft = &mut self.items[index];
        let key = match key {
            Key::Series(name, key) => {
                if value.is_null() {
                    self.findings.push(format!("{}: series {name} can't leave out {key}", draft.key));
                } else if let Some(series) = draft
                    .chart
                    .as_ref()
                    .and_then(|stem| self.charts.get_mut(stem))
                    .and_then(|chart| chart.series.get_mut(name))
                {
                    series.insert(key.clone(), value.clone());
                }
                return;
            }
            Key::Cell(row, column, key) => return self.state_cell(index, *row, *column, key, value),
            Key::Item(key) => key.as_str(),
        };
        if value.is_null() {
            return;
        }
        if key == "style" {
            draft.style = value.as_str().map(str::to_string);
            return;
        }
        if is_chart_key(key)
            && let Some(chart) = draft.chart.as_ref().and_then(|stem| self.charts.get_mut(stem))
        {
            chart.own.insert(key.to_string(), value.clone());
            return;
        }
        if let Some(table) = draft.table.as_ref().and_then(|stem| self.tables.get_mut(stem)) {
            match key {
                "widths" => {
                    for column in 1..=table.column_count() {
                        table.column(column).insert("width".to_string(), value[column - 1].clone());
                    }
                    return;
                }
                "heights" => {
                    for row in 1..=table.row_count() {
                        let height = &value[row - 1];
                        if height.is_null() {
                            table.row(row).shift_remove("height");
                        } else {
                            table.row(row).insert("height".to_string(), height.clone());
                        }
                    }
                    return;
                }
                _ => {}
            }
        }
        let framed = matches!(key, "frame" | "rotate" | "flip" | "opacity");
        if STRUCTURE.contains(&key) || (matches!(draft.kind(), "chart" | "table") && !framed) {
            self.findings.push(format!("{}: can't state {key}", draft.key));
            return;
        }
        draft.own.insert(key.to_string(), value.clone());
    }

    /// States a cell's key on the cell, or on its row for what only rows set, its row style, and a top or bottom border
    /// every cell on that edge of the row wants alike, a bottom border going on the last row a merge spans.
    fn state_cell(&mut self, index: usize, row: usize, column: usize, key: &str, value: &Value) {
        let draft = &self.items[index];
        let Some(table) = draft.table.as_ref().and_then(|stem| self.tables.get_mut(stem)) else {
            return;
        };
        let cells = items(&draft.properties()["cells"]);
        if key == "row_style" {
            if value.is_null() {
                self.findings.push(format!("{}: row {row} can't leave out its table style's header", draft.key));
            } else {
                table.row(row).insert("style".to_string(), value.clone());
            }
            return;
        }
        if let Some(side) = SIDES.into_iter().find(|side| key.starts_with(side)) {
            let last = |cell: &Value| place_of(cell, "row") + place_of(cell, "rows") - 1;
            let own = cells.iter().find(|cell| position(cell) == (row, column));
            let edge = match side {
                "border_top" => Some(row),
                "border_bottom" => own.map(last),
                _ => None,
            };
            let on_edge = |cell: &Value, edge: usize| {
                edge == if side == "border_top" { place_of(cell, "row") } else { last(cell) }
            };
            let shared = edge.filter(|edge| {
                cells.iter().filter(|cell| on_edge(cell, *edge)).all(|cell| same(&cell["properties"][key], value))
            });
            let target = match shared {
                Some(edge) => table.row(edge),
                None => table.cell(row, column),
            };
            if value.is_null() {
                if key == side {
                    target.shift_remove(side);
                }
                return;
            }
            if key == side {
                target.retain(|other, _| !other.strip_prefix(side).is_some_and(|rest| rest.starts_with('.')));
            } else {
                target.shift_remove(side);
            }
            target.insert(key.to_string(), value.clone());
            return;
        }
        if value.is_null() {
            self.findings.push(format!("{}: cell {row},{column} can't leave out {key}", draft.key));
            return;
        }
        table.cell(row, column).insert(key.to_string(), value.clone());
    }

    pub(super) fn verify(&mut self, loaded: &IndexMap<String, &Value>) {
        for draft in &self.items {
            let Some(item) = loaded.get(&draft.key) else {
                self.findings.push(format!("{}: missing from the import", draft.key));
                continue;
            };
            let mut found = Vec::new();
            differences(&draft.wanted, item, "", &mut found);
            self.findings.extend(found.into_iter().map(|difference| format!("{}: {difference}", draft.key)));
        }
    }
}

/// The keys whose values differ, with the value wanted, or null for a key only the load has.
pub fn residue(draft: &ItemDraft, actual: &Value) -> IndexMap<Key, Value> {
    let mut residue = IndexMap::new();
    let properties = entries(draft.properties());
    let loaded = entries(&actual["properties"]);
    for (key, value) in unsettled(properties, loaded) {
        if !UNSTATED.contains(&key) && !matches!(key, "series" | "cells") {
            residue.insert(Key::Item(key.to_string()), value);
        }
    }
    // A series takes the chart's labels and markers, so its own wait until the chart's settle.
    let settling = residue.keys().any(|key| matches!(key, Key::Item(key) if is_chart_key(key)));
    if !settling {
        for entry in items(get(properties, "series")) {
            let name = text(entry, "name").unwrap_or_default();
            let other = items(get(loaded, "series")).iter().find(|other| other["name"] == name).unwrap_or(&Value::Null);
            for group in ["labels", "markers"] {
                for (key, value) in unsettled(entries(&entry[group]), entries(&other[group])) {
                    residue.insert(Key::Series(name.to_string(), key.to_string()), value);
                }
            }
        }
    }
    let loaded_cells = cells_by_position(&actual["properties"]);
    for cell in items(get(properties, "cells")) {
        let (row, column) = position(cell);
        let had = loaded_cells.get(&(row, column)).map_or(&Value::Null, |cell| &cell["properties"]);
        for (key, value) in unsettled(entries(&cell["properties"]), entries(had)) {
            residue.insert(Key::Cell(row, column, key.to_string()), value);
        }
    }
    residue
}

/// The keys of either side that aren't as wanted, with the value wanted.
fn unsettled<'a>(properties: &'a Object, loaded: &'a Object) -> Vec<(&'a str, Value)> {
    either(properties, loaded)
        .into_iter()
        .filter(|key| !settled(key, get(properties, key), get(loaded, key)))
        .map(|key| (key.as_str(), wanted(key, get(properties, key))))
        .collect()
}

fn either<'a>(first: &'a Object, second: &'a Object) -> IndexSet<&'a String> {
    first.keys().chain(second.keys()).collect()
}

fn differences(value: &Value, actual: &Value, path: &str, found: &mut Vec<String>) {
    let shown = |value: &Value| if value.is_null() { "missing".to_string() } else { dotnet_json(value) };
    match (value, actual) {
        (Value::Object(left), Value::Object(right)) => {
            for key in either(left, right) {
                if matches!(key.as_str(), "chart" | "data" | "table") && path.ends_with("properties") {
                    continue;
                }
                let inner = if path.is_empty() { key.clone() } else { format!("{path}.{key}") };
                let (left, right) = (get(left, key), get(right, key));
                if !left.is_null() && !right.is_null() {
                    differences(left, right, &inner, found);
                } else if !settled(key, left, right) {
                    found.push(format!("{inner} is {}, not {}", shown(right), shown(&wanted(key, left))));
                }
            }
        }
        (Value::Array(first), Value::Array(second)) if first.len() == second.len() => {
            for (index, (first, second)) in first.iter().zip(second).enumerate() {
                differences(first, second, &format!("{path}[{index}]"), found);
            }
        }
        _ if !same(value, actual) => found.push(format!("{path} is {}, not {}", shown(actual), shown(value))),
        _ => {}
    }
}
