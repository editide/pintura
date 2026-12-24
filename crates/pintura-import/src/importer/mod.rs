//! Writes a presentation folder, with its theme inside, from the model's JSON as `--export-json` writes it: effective
//! values, with style names where the deck kept them.
//!
//! Rather than working out the style ladder itself, the importer lets the loader do it. It writes the folder, loads it,
//! exports the load, and states a key wherever the two disagree, the theme first, then the layouts, then the slides, so
//! a value the theme can state is never repeated below it. The first load, with every style empty, tells each style
//! what it sets: what most of the things naming it differ from the bases by.

mod compare;
mod draft;
mod infer;
mod markup;
mod style_text;
mod values;
mod write;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use pintura_export::ExportBuilder;
use pintura_export::node::{Object, items};
use pintura_loader::load_presentation;
use pintura_model::{Presentation, YamlValue, full_path};
use serde_json::Value;

use crate::command::Discarded;
use crate::json::{distinct, file_name, text, unique_suffix};
use compare::Key;

const PASSES: usize = 8;

/// What an import wrote, and everything in the model's JSON it couldn't write back.
#[derive(Debug, Clone, Default)]
pub struct ImportResult {
    pub findings: Vec<String>,
}

pub struct Importer {
    deck: Value,
    source: PathBuf,
    folder: PathBuf,
    findings: Vec<String>,
    fields: IndexMap<String, String>,
    items: Vec<ItemDraft>,
    styles: IndexMap<String, Object>,
    chart_styles: IndexMap<String, Object>,
    chart_base: Object,
    table_styles: IndexMap<String, TableStyleDraft>,
    /// The style each format's negative color goes by, keyed by the color's JSON.
    negative_styles: IndexMap<String, String>,
    shape_text: Object,
    shape_base: Object,
    line_base: Object,
    picture_fit: Option<String>,
    charts: IndexMap<String, ChartDraft>,
    tables: IndexMap<String, TableDraft>,
    /// Each picture, by the folder it goes in and its path in the JSON.
    media: IndexMap<(&'static str, String), Copied>,
}

/// Where a picture was copied to, from the presentation folder, and the file it was.
struct Copied {
    written: String,
    from: PathBuf,
}

/// An item's level: 0 for the theme, 1 for a layout, 2 for a slide.
type Depth = u8;

struct ItemDraft {
    key: String,
    level: Depth,
    wanted: Value,
    style: Option<String>,
    /// Keys the item states, dotted as the JSON writes them.
    own: Object,
    /// A placeholder this level defines rather than overrides: the theme's, or a layout's own.
    defines: bool,
    picture: Option<String>,
    chart: Option<String>,
    table: Option<String>,
    /// Its paragraphs' styles and spans, once the text is styled, and until then none, when the markup is plain.
    styling: Option<Styling>,
}

impl ItemDraft {
    fn new(key: String, level: Depth, wanted: Value) -> Self {
        Self {
            key,
            level,
            wanted,
            style: None,
            own: Object::new(),
            defines: false,
            picture: None,
            chart: None,
            table: None,
            styling: None,
        }
    }

    fn id(&self) -> &str {
        text(&self.wanted, "id").unwrap_or_default()
    }

    fn kind(&self) -> &str {
        text(&self.wanted, "kind").unwrap_or_default()
    }

    fn role(&self) -> Option<&str> {
        text(&self.wanted, "role")
    }

    fn properties(&self) -> &Value {
        &self.wanted["properties"]
    }

    fn paragraphs(&self) -> &[Value] {
        items(&self.wanted["paragraphs"])
    }

    /// The slide the item is on, for one on a slide.
    fn slide(&self) -> Option<&str> {
        self.key.strip_prefix("slide:")?.split('/').next()
    }
}

/// Each paragraph's style, and each of its runs' spans.
#[derive(Default)]
struct Styling {
    paragraphs: Vec<Option<String>>,
    spans: Vec<Vec<RunSpan>>,
}

/// What a run states in its markup: bold and italic, its span's styles, and its span's attributes.
struct RunSpan {
    bold: bool,
    italic: bool,
    styles: Vec<String>,
    own: Object,
}

struct ChartDraft {
    stem: String,
    data: String,
    chart_type: String,
    style: Option<String>,
    series_in_columns: bool,
    totals: Vec<String>,
    own: Object,
    /// Each series' own keys, by name, dotted as the JSON writes them.
    series: IndexMap<String, Object>,
    csv: String,
}

/// A table's file: each cell's text as drawn, and what its columns, rows, and cells state, dotted as the JSON writes
/// them. Rows and columns are numbered from 1.
struct TableDraft {
    stem: String,
    data: String,
    style: Option<String>,
    header_rows: usize,
    /// Each cell's markup, empty where a merge covers it.
    text: Vec<Vec<String>>,
    merges: Vec<YamlValue>,
    columns: BTreeMap<usize, Object>,
    rows: BTreeMap<usize, Object>,
    cells: BTreeMap<(usize, usize), Object>,
}

impl TableDraft {
    fn row_count(&self) -> usize {
        self.text.len()
    }

    fn column_count(&self) -> usize {
        self.text.first().map_or(0, Vec::len)
    }

    fn column(&mut self, column: usize) -> &mut Object {
        self.columns.entry(column).or_default()
    }

    fn row(&mut self, row: usize) -> &mut Object {
        self.rows.entry(row).or_default()
    }

    fn cell(&mut self, row: usize, column: usize) -> &mut Object {
        self.cells.entry((row, column)).or_default()
    }
}

/// A table style's row styles, dotted as the JSON writes them, and the color of its banded rows.
#[derive(Default)]
struct TableStyleDraft {
    rows: IndexMap<String, Object>,
    banded: Value,
}

impl Importer {
    /// Imports the model `deck` into `folder`, which must be empty or missing, with pictures read from `source`, the
    /// folder the model's picture paths are relative to.
    pub fn import(deck: Value, source: &Path, folder: &Path) -> Result<ImportResult, String> {
        let target = full_path(folder);
        refuse_unless_empty(&target)?;
        // The import rewrites its folder on every pass, so it works beside the destination and moves in once it loads.
        let scratch = Discarded(scratch(&target));
        let result = Self::new(deck, full_path(source), scratch.0.clone()).run()?;
        place(&scratch.0, &target)?;
        Ok(result)
    }

    /// The model's JSON for a loaded presentation, as the import compares it.
    pub fn snapshot(presentation: &Presentation) -> Result<Value, String> {
        serde_json::to_value(ExportBuilder::build(presentation)?).map_err(|error| error.to_string())
    }

    fn new(deck: Value, source: PathBuf, folder: PathBuf) -> Self {
        Self {
            deck,
            source,
            folder,
            findings: Vec::new(),
            fields: IndexMap::new(),
            items: Vec::new(),
            styles: IndexMap::new(),
            chart_styles: IndexMap::new(),
            chart_base: Object::new(),
            table_styles: IndexMap::new(),
            negative_styles: IndexMap::new(),
            shape_text: Object::new(),
            shape_base: Object::new(),
            line_base: Object::new(),
            picture_fit: None,
            charts: IndexMap::new(),
            tables: IndexMap::new(),
            media: IndexMap::new(),
        }
    }

    fn run(mut self) -> Result<ImportResult, String> {
        self.draft();
        let first = self.write_and_load()?;
        self.infer_styles(&by_key(&first));
        let mut actual = first;
        for _ in 0..PASSES {
            actual = self.write_and_load()?;
            let loaded = by_key(&actual);
            let residues: Vec<(usize, IndexMap<Key, Value>)> = (0..self.items.len())
                .map(|index| {
                    let draft = &self.items[index];
                    (index, compare::residue(draft, loaded.get(&draft.key).copied().unwrap_or(&Value::Null)))
                })
                .filter(|(_, residue)| !residue.is_empty())
                .collect();
            let Some(level) = residues.iter().map(|(index, _)| self.items[*index].level).min() else {
                break;
            };
            for (index, residue) in &residues {
                if self.items[*index].level != level {
                    continue;
                }
                for (key, value) in residue {
                    // A label's position resolves once labels show, and a pie's ring takes none of its own.
                    if key.waits_for_labels(residue) {
                        continue;
                    }
                    self.state(*index, key, value);
                }
            }
        }
        self.style_text(&by_key(&actual));
        self.merge_negative_styles();
        let settled = self.write_and_load()?;
        self.verify(&by_key(&settled));
        Ok(ImportResult { findings: distinct(self.findings) })
    }

    fn theme(&self) -> &Value {
        &self.deck["theme"]
    }

    fn layouts(&self) -> &[Value] {
        items(&self.deck["layouts"])
    }

    fn slides(&self) -> &[Value] {
        items(&self.deck["slides"])
    }

    /// The layout of the slide the item is on.
    fn layout_of(&self, draft: &ItemDraft) -> Option<&str> {
        let id = draft.slide()?;
        self.slides().iter().find(|slide| slide["id"] == id).and_then(|slide| text(slide, "layout"))
    }
}

/// Every item in a deck's JSON, keyed by where it sits, with the level that owns it.
fn items_of(deck: &Value) -> Vec<(String, Depth, &Value)> {
    let mut found = Vec::new();
    collect_scope("theme", 0, &deck["theme"], &mut found);
    for layout in items(&deck["layouts"]) {
        collect_scope(&format!("layout:{}", text(layout, "id").unwrap_or_default()), 1, layout, &mut found);
    }
    for slide in items(&deck["slides"]) {
        let id = text(slide, "id").unwrap_or_default();
        for item in items(&slide["items"]) {
            let role = text(item, "role").unwrap_or("element");
            found.push((format!("slide:{id}/{role}/{}", text(item, "id").unwrap_or_default()), 2, item));
        }
    }
    found
}

fn collect_scope<'a>(scope: &str, level: Depth, owner: &'a Value, found: &mut Vec<(String, Depth, &'a Value)>) {
    if owner["title"].is_object() {
        found.push((format!("{scope}/title/title"), level, &owner["title"]));
    }
    for (role, key) in [("placeholder", "placeholders"), ("element", "elements")] {
        for item in items(&owner[key]) {
            found.push((format!("{scope}/{role}/{}", text(item, "id").unwrap_or_default()), level, item));
        }
    }
}

fn by_key(deck: &Value) -> IndexMap<String, &Value> {
    items_of(deck).into_iter().map(|(key, _, item)| (key, item)).collect()
}

/// An item's paragraphs, with its table's cells'.
fn paragraphs_of(item: &Value) -> impl Iterator<Item = &Value> {
    let cells = items(&item["properties"]["cells"]).iter().flat_map(|cell| items(&cell["paragraphs"]));
    items(&item["paragraphs"]).iter().chain(cells)
}

fn runs_of(item: &Value) -> impl Iterator<Item = &Value> {
    paragraphs_of(item).flat_map(|paragraph| items(&paragraph["runs"]))
}

/// A table's row and column number, or a cell's span.
fn place_of(cell: &Value, key: &str) -> usize {
    cell[key].as_u64().unwrap_or(1) as usize
}

fn position(cell: &Value) -> (usize, usize) {
    (place_of(cell, "row"), place_of(cell, "column"))
}

/// A table's cells, by the row and column each starts at.
fn cells_by_position(table: &Value) -> IndexMap<(usize, usize), &Value> {
    items(&table["cells"]).iter().map(|cell| (position(cell), cell)).collect()
}

/// `name`, or it with the first number from 2 that `taken` leaves free.
fn unique(name: &str, separator: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut candidate = name.to_string();
    let mut suffix = 2;
    while taken(&candidate) {
        candidate = format!("{name}{separator}{suffix}");
        suffix += 1;
    }
    candidate
}

pub(crate) fn refuse_unless_empty(target: &Path) -> Result<(), String> {
    let holds = target.is_file() || fs::read_dir(target).is_ok_and(|mut entries| entries.next().is_some());
    if holds {
        return Err(format!("{} isn't empty; pick an empty folder, or one that doesn't exist yet", target.display()));
    }
    Ok(())
}

/// A folder beside `target`, on the same volume, so `place` can move it.
pub(crate) fn scratch(target: &Path) -> PathBuf {
    target.with_file_name(format!(".{}.importing-{}", file_name(target), unique_suffix()))
}

pub(crate) fn place(from: &Path, target: &Path) -> Result<(), String> {
    refuse_unless_empty(target)?;
    let failed = |error| format!("{}: {error}", target.display());
    if target.is_dir() {
        fs::remove_dir(target).map_err(failed)?;
    }
    fs::rename(from, target).map_err(failed)
}

/// Loads what the import wrote, whose paths in messages are from its own folder.
fn load(folder: &Path) -> Result<Presentation, pintura_model::LoadError> {
    load_presentation(folder, None, None, None)
}
