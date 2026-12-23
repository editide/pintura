//! editide's reads of a `.pptx` as the model's JSON, in effective values, for the importer to write.
//!
//! The read tools compress their reads: a run's style is the slide's default, then the element's, the paragraph's, and
//! the run's own, merged. The mapping expands every level, and leaves which of the values a file states to the
//! importer. Values PowerPoint and Pintura both default, such as bold off or no space before, are left out.

mod charts;
mod elements;
mod formats;
mod layouts;
mod package;
mod series;
mod slides;
mod tables;
mod text;
mod theme;
mod values;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use indexmap::{IndexMap, IndexSet};
use pintura_export::Workarounds;
use pintura_export::node::{Object, items};
use serde_json::{Value, json};

use crate::json::{distinct, entries, float, numbers, round, split_name, strings, text};
use package::Package;

/// What a mapping of the tools' reads made: the model's JSON, with pictures relative to `media`, and everything in the
/// deck it had no place for.
#[derive(Debug, Clone)]
pub struct PowerPointDeck {
    pub deck: Value,
    pub media: PathBuf,
    pub findings: Vec<String>,
    pub workarounds: Workarounds,
}

pub struct PowerPointMapping<'a> {
    reads: &'a Value,
    name: String,
    package: Package,
    workarounds: Workarounds,
    findings: Vec<String>,
    whole_theme: bool,
    /// The theme's colors, by the tools' names.
    hex: HashMap<String, String>,
    heading_font: String,
    body_font: String,
    formats: IndexMap<String, Value>,
    chart_stems: IndexSet<String>,
    table_stems: IndexSet<String>,
    /// The base text, and each bullet level's keys.
    text: Object,
    levels: BTreeMap<i64, Value>,
    /// The style each placeholder's text goes by, keyed by the JSON of what it sets.
    placeholder_styles: HashMap<String, String>,
}

/// A slide, layout, or master in the deck, which formats to its human-readable finding location.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Part {
    Master,
    Slide(usize),
    Layout(String),
}

impl std::fmt::Display for Part {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Master => write!(f, "the master"),
            Self::Slide(number) => write!(f, "slide {number}"),
            Self::Layout(name) => write!(f, "layout {name}"),
        }
    }
}

impl<'a> PowerPointMapping<'a> {
    /// Maps the reads to the model's JSON. A deck takes only the layouts its slides use, unless `whole_theme`, as for a
    /// theme imported alone, the template it is; one whose slides use none, such as a template, takes them all.
    pub fn map(reads: &'a Value, deck: &Path, media: &Path, whole_theme: bool) -> Result<PowerPointDeck, String> {
        let master = &reads["master"];
        let font = |key: &str, fallback: &str| text(&master["theme_fonts"], key).unwrap_or(fallback).to_string();
        let unused = items(&reads["layouts"]).iter().all(|layout| items(&layout["slides"]).is_empty());
        let mut mapping = Self {
            reads,
            name: split_name(&deck.to_string_lossy()).0.to_string(),
            package: Package::open(deck, media)?,
            workarounds: Workarounds::default(),
            findings: strings(&reads["findings"]),
            whole_theme: whole_theme || unused,
            hex: entries(&master["theme_colors"])
                .iter()
                .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_uppercase())))
                .collect(),
            heading_font: font("major", "Calibri Light"),
            body_font: font("minor", "Calibri"),
            formats: IndexMap::new(),
            chart_stems: IndexSet::new(),
            table_stems: IndexSet::new(),
            text: Object::new(),
            levels: BTreeMap::new(),
            placeholder_styles: HashMap::new(),
        };
        let deck = mapping.build();
        if let Some(error) = mapping.package.failure() {
            return Err(error);
        }
        mapping.workarounds.extend(&mapping.package.workarounds);
        Ok(PowerPointDeck {
            deck,
            media: media.to_path_buf(),
            findings: distinct(mapping.findings),
            workarounds: mapping.workarounds,
        })
    }

    fn master(&self) -> &'a Value {
        &self.reads["master"]
    }

    fn build(&mut self) -> Value {
        self.base();
        let mut theme = self.theme();
        let layouts = self.layouts();
        let slides = self.slides(&layouts);
        theme["formats"] = Value::Object(std::mem::take(&mut self.formats).into_iter().collect());
        let size = ["width", "height"].map(|key| round(float(self.master(), key).unwrap_or(0.0)));
        json!({
            "name": self.name,
            "size": numbers(&size),
            "theme": theme,
            "layouts": layouts.into_iter().map(|layout| layout.json).collect::<Vec<Value>>(),
            "slides": slides,
        })
    }

    /// Notes something in the deck the model has no place for.
    fn find(&mut self, place: impl std::fmt::Display, finding: impl std::fmt::Display) {
        self.findings.push(format!("{place}: {finding}"));
    }
}

/// Ids for one scope, clear of the ones the theme and layout already hold.
#[derive(Default)]
struct Ids {
    taken: IndexSet<String>,
    counts: HashMap<String, usize>,
}

impl Ids {
    fn next(&mut self, kind: &str) -> String {
        let count = self.counts.entry(kind.to_string()).or_default();
        loop {
            *count += 1;
            let bare = *count == 1 && matches!(kind, "slide-number" | "title");
            let id = if bare { kind.to_string() } else { format!("{kind}-{count}") };
            if self.taken.insert(id.clone()) {
                return id;
            }
        }
    }
}

/// `name`, or it with the first number from 2 that `taken` leaves free, taking it.
fn take(name: &str, separator: &str, taken: &mut IndexSet<String>) -> String {
    let mut candidate = name.to_string();
    let mut suffix = 2;
    while !taken.insert(candidate.clone()) {
        candidate = format!("{name}{separator}{suffix}");
        suffix += 1;
    }
    candidate
}

type Indices = HashSet<usize>;
