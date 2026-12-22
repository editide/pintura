use chrono::{Datelike, NaiveDate};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::colors::Color;
use crate::files::{DiskFiles, FileSystem};
use crate::slide_selection::SlideSelection;
use crate::theme_fonts::FontFace;
use crate::yaml::{LoadError, Origin};

pub const BUILT_IN_FIELDS: [&str; 2] = ["slide", "section"];

pub fn iso_date(text: &str) -> Option<NaiveDate> {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    if !bytes[0..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()
}

pub fn is_slide_stem(stem: &str) -> bool {
    !stem.is_empty()
        && stem != "."
        && stem != ".."
        && !stem.chars().any(char::is_control)
        && !stem
            .chars()
            .any(|c| matches!(c, '/' | '\\' | ':' | '\u{2028}' | '\u{2029}' | '\0'))
        && !Path::new(stem).is_absolute()
}

/// The folder of the git repository holding `folder`, where shared pictures can live.
pub fn repository(folder: &Path) -> Option<PathBuf> {
    let mut current = Some(folder);
    while let Some(dir) = current {
        let marker = dir.join(".git");
        if marker.join("HEAD").is_file() || marker.is_file() {
            return Some(dir.to_path_buf());
        }
        current = dir.parent();
    }
    None
}

pub fn is_svg(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".svg")
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Presentation {
    pub name: String,
    #[serde(with = "crate::json::vec_f64")]
    pub size: Vec<f64>,
    pub fields: IndexMap<String, Field>,
    pub books: IndexMap<String, Book>,
    pub references: IndexMap<String, BookValue>,
    pub theme: Theme,
    pub sections: Vec<Section>,
    pub slides: Vec<Slide>,
    pub charts: IndexMap<String, Chart>,
    pub tables: IndexMap<String, Table>,
    #[serde(skip)]
    pub comments: Vec<Comment>,
    #[serde(skip)]
    pub picks: Vec<Pick>,
    #[serde(skip)]
    pub resolved_picks: Vec<Pick>,
    #[serde(skip)]
    pub variants: Vec<Slide>,
    #[serde(skip)]
    pub root: String,
    #[serde(skip)]
    pub files: Arc<dyn FileSystem>,
    #[serde(skip)]
    pub origin: Origin,
    #[serde(skip)]
    pub origins: IndexMap<String, Origin>,
}

impl Default for Presentation {
    fn default() -> Self {
        Self {
            name: String::new(),
            size: vec![960.0, 540.0],
            fields: IndexMap::new(),
            books: IndexMap::new(),
            references: IndexMap::new(),
            theme: Theme::default(),
            sections: Vec::new(),
            slides: Vec::new(),
            charts: IndexMap::new(),
            tables: IndexMap::new(),
            comments: Vec::new(),
            picks: Vec::new(),
            resolved_picks: Vec::new(),
            variants: Vec::new(),
            root: String::new(),
            files: Arc::new(DiskFiles),
            origin: Origin::default(),
            origins: IndexMap::new(),
        }
    }
}

impl fmt::Debug for Presentation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Presentation")
            .field("name", &self.name)
            .field("size", &self.size)
            .field("slides_len", &self.slides.len())
            .finish()
    }
}

impl Presentation {
    /// Every slide in deck order, each pick's later variants after its first.
    pub fn offered(&self) -> Vec<&Slide> {
        self.with_variants(self.slides.iter().collect())
    }

    fn with_variants<'a>(&'a self, slides: Vec<&'a Slide>) -> Vec<&'a Slide> {
        let mut out = Vec::new();
        for slide in slides {
            out.push(slide);
            if let Some(pick) = &slide.pick {
                for variant in &self.variants {
                    if variant.pick.as_deref() == Some(pick.as_str()) {
                        out.push(variant);
                    }
                }
            }
        }
        out
    }

    /// The slides `only` names, each pick's variants in its place.
    pub fn named(
        &self,
        only: &SlideSelection,
    ) -> Result<Vec<&Slide>, crate::slide_selection::SlideSelectionError> {
        let picked = only.pick_with_aliases(
            &self.slides,
            |slide| Some(slide.id.as_str()),
            |slide| match &slide.pick {
                None => Vec::new(),
                Some(pick) => {
                    let mut aliases = vec![pick.clone()];
                    for variant in &self.variants {
                        if variant.pick.as_deref() == Some(pick.as_str()) {
                            aliases.push(variant.id.clone());
                        }
                    }
                    aliases
                }
            },
        )?;
        Ok(self.with_variants(picked))
    }

    /// The slide with the stem, whether the deck draws it or a pick offers it as a later variant.
    pub fn find(&self, id: &str) -> Option<&Slide> {
        self.slides
            .iter()
            .find(|s| s.id == id)
            .or_else(|| self.variants.iter().find(|s| s.id == id))
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    pub value: String,
    #[serde(skip)]
    pub origin: Origin,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Book {
    pub id: String,
    pub path: String,
    #[serde(skip)]
    pub root: String,
    #[serde(skip)]
    pub origin: Origin,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BookValue {
    pub text: String,
    pub book: String,
    pub line: String,
    pub column: String,
    #[serde(skip)]
    pub origin: Origin,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip)]
    pub origin: Option<Origin>,
    pub slides: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Theme {
    pub name: String,
    pub colors: IndexMap<String, String>,
    pub named_colors: IndexMap<String, Color>,
    pub fonts: IndexMap<String, String>,
    #[serde(skip)]
    pub faces: Vec<FontFace>,
    pub background: Color,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<Placeholder>,
    pub placeholders: IndexMap<String, Placeholder>,
    pub areas: IndexMap<String, Area>,
    pub styles: StyleSheet,
    pub layouts: IndexMap<String, Layout>,
    #[serde(skip)]
    pub checks: ThemeChecks,
    #[serde(skip)]
    pub root: String,
    #[serde(skip)]
    pub display: String,
    #[serde(skip)]
    pub origins: IndexMap<String, Origin>,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            name: String::new(),
            colors: IndexMap::new(),
            named_colors: IndexMap::new(),
            fonts: IndexMap::new(),
            faces: Vec::new(),
            background: Color::theme("light1"),
            title: None,
            placeholders: IndexMap::new(),
            areas: IndexMap::new(),
            styles: StyleSheet::default(),
            layouts: IndexMap::new(),
            checks: ThemeChecks::default(),
            root: String::new(),
            display: String::new(),
            origins: IndexMap::new(),
        }
    }
}

impl Theme {
    pub fn areas_of<'a>(&'a self, layout: &'a Layout) -> Vec<(&'a str, &'a Area, &'static str)> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for name in self.areas.keys().chain(layout.areas.keys()) {
            if seen.insert(name.as_str()) {
                if let Some(own) = layout.areas.get(name) {
                    out.push((name.as_str(), own, "layout"));
                } else if let Some(base) = self.areas.get(name) {
                    out.push((name.as_str(), base, "theme"));
                }
            }
        }
        out
    }

    pub fn placeholder_names<'a>(&'a self, layout: &'a Layout) -> Vec<&'a str> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for name in self.placeholders.keys().chain(layout.placeholders.keys()) {
            if seen.insert(name.as_str()) {
                out.push(name.as_str());
            }
        }
        out
    }

    pub fn has_title(&self, layout: &Layout) -> bool {
        !layout.title_removed && (layout.title.is_some() || self.title.is_some())
    }

    pub fn placeholder_levels<'a>(
        &'a self,
        layout: &'a Layout,
        name: &str,
    ) -> (Option<&'a Placeholder>, Option<&'a Placeholder>) {
        if name == "title" {
            (self.title.as_ref(), layout.title.as_ref())
        } else {
            (
                self.placeholders.get(name),
                layout.placeholders.get(name),
            )
        }
    }

    pub fn placeholder_frame<'a>(
        &'a self,
        layout: &'a Layout,
        name: &str,
        own: Option<&'a Placeholder>,
    ) -> (Option<&'a Frame>, &'static str) {
        if let Some(slide_frame) = own.and_then(|p| p.frame.as_ref()) {
            return (Some(slide_frame), "slide");
        }
        let (theme_level, layout_level) = self.placeholder_levels(layout, name);
        if let Some(layout_frame) = layout_level.and_then(|p| p.frame.as_ref()) {
            (Some(layout_frame), "layout")
        } else {
            (theme_level.and_then(|p| p.frame.as_ref()), "theme")
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ThemeChecks {
    pub shrink: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Layout {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<Placeholder>,
    pub title_removed: bool,
    pub placeholders: IndexMap<String, Placeholder>,
    pub areas: IndexMap<String, Area>,
    pub elements: Vec<Element>,
    #[serde(skip)]
    pub origins: IndexMap<String, Origin>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Slide {
    pub id: String,
    pub number: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    pub layout: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<Placeholder>,
    pub placeholders: IndexMap<String, Placeholder>,
    pub elements: Vec<Element>,
    pub stacked: Vec<Stacked>,
    pub hide: Vec<String>,
    #[serde(skip)]
    pub pick: Option<String>,
    #[serde(skip)]
    pub rejected: Option<Rejection>,
    #[serde(skip)]
    pub error: Option<LoadError>,
    #[serde(skip)]
    pub origin: Origin,
    #[serde(skip)]
    pub background_origin: Option<Origin>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rejection {
    pub pick: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stacked {
    pub id: String,
    pub over: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Area {
    #[serde(with = "crate::json::vec_f64")]
    pub rect: Vec<f64>,
    #[serde(skip)]
    pub origin: Origin,
}

impl Default for Area {
    fn default() -> Self {
        Self {
            rect: vec![0.0, 0.0, 0.0, 0.0],
            origin: Origin::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    #[serde(with = "crate::json::vec_f64")]
    pub rect: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<String>,
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            rect: vec![0.0, 0.0, 0.0, 0.0],
            area: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Placeholder {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<Frame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    pub properties: TextProperties,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<Vec<Run>>,
    #[serde(skip)]
    pub origin: Origin,
    #[serde(skip)]
    pub origins: IndexMap<String, Origin>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Element {
    pub id: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<Frame>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub rotate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<Stroke>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow: Option<Shadow>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub opacity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decorative: Option<bool>,
    pub properties: TextProperties,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<Vec<Paragraph>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_map_f64")]
    pub adjust: Option<IndexMap<String, f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_vec_f64")]
    pub tail: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_vec_f64")]
    pub from: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_vec_f64")]
    pub to: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_vec_f64")]
    pub arc: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_vec_f64")]
    pub crop: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chart: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
    #[serde(skip)]
    pub picture_path: Option<String>,
    #[serde(skip)]
    pub origin: Origin,
    #[serde(skip)]
    pub origins: IndexMap<String, Origin>,
}

impl Element {
    pub const SHAPES: [&str; 16] = [
        "rectangle",
        "rounded_rectangle",
        "ellipse",
        "triangle",
        "right_triangle",
        "diamond",
        "parallelogram",
        "trapezoid",
        "pentagon",
        "hexagon",
        "chevron",
        "home_plate",
        "arrow",
        "brace",
        "bracket",
        "callout",
    ];

    pub const DIRECTIONAL_SHAPES: [&str; 7] = [
        "triangle",
        "right_triangle",
        "chevron",
        "home_plate",
        "arrow",
        "brace",
        "bracket",
    ];

    pub const MARKERS: [&str; 5] = ["arrow", "triangle", "stealth", "diamond", "oval"];
    pub const MARKER_SHAPES: [&str; 5] = ["circle", "square", "diamond", "triangle", "none"];
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stroke {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub none: Option<bool>,
    #[serde(skip)]
    pub origins: IndexMap<String, Origin>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shadow {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub opacity: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub blur: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub distance: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub angle: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub none: Option<bool>,
    #[serde(skip)]
    pub origins: IndexMap<String, Origin>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PropertyValue {
    String(String),
    Number(f64),
    Integer(i32),
    Bool(bool),
    Color(Color),
    Numbers(Vec<f64>),
    Colors(Vec<Color>),
    Strings(Vec<String>),
    DateStep(DateStep),
}

pub trait PropertyLayer {
    fn get(&self, key: &str) -> Option<PropertyValue>;
    fn origins(&self) -> &IndexMap<String, Origin>;
}

pub struct PropertyLayers;

impl PropertyLayers {
    pub fn cascade<'a, I>(layers: I, key: &str) -> Option<(PropertyValue, Origin)>
    where
        I: IntoIterator<Item = &'a dyn PropertyLayer>,
    {
        let mut found: Option<(PropertyValue, Origin)> = None;
        for layer in layers {
            if let Some(value) = layer.get(key) {
                if let Some(origin) = layer.origins().get(key) {
                    found = Some((value, origin.clone()));
                }
            }
        }
        found
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextProperties {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub valign: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub space_before: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub space_after: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub line_spacing: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_vec_f64")]
    pub insets: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrap: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns: Option<i32>,
    #[serde(skip)]
    pub origins: IndexMap<String, Origin>,
}

impl TextProperties {
    pub const CHARACTER: [&str; 6] = ["font", "size", "color", "bold", "italic", "underline"];
    pub const PARAGRAPH: [&str; 4] = ["align", "space_before", "space_after", "line_spacing"];
    pub const BOX: [&str; 5] = ["valign", "insets", "fit", "wrap", "columns"];
    pub const STYLE: [&str; 11] = [
        "font",
        "size",
        "color",
        "bold",
        "italic",
        "underline",
        "align",
        "space_before",
        "space_after",
        "line_spacing",
        "valign",
    ];
    pub const NAMED: [&str; 12] = [
        "font",
        "size",
        "color",
        "bold",
        "italic",
        "underline",
        "align",
        "space_before",
        "space_after",
        "line_spacing",
        "valign",
        "insets",
    ];
    pub const ALL: [&str; 15] = [
        "font",
        "size",
        "color",
        "bold",
        "italic",
        "underline",
        "align",
        "space_before",
        "space_after",
        "line_spacing",
        "valign",
        "insets",
        "fit",
        "wrap",
        "columns",
    ];

    pub fn is_empty(&self) -> bool {
        self.origins.is_empty()
    }
}

impl PropertyLayer for TextProperties {
    fn get(&self, key: &str) -> Option<PropertyValue> {
        match key {
            "font" => self.font.clone().map(PropertyValue::String),
            "size" => self.size.map(PropertyValue::Number),
            "color" => self.color.clone().map(PropertyValue::Color),
            "bold" => self.bold.map(PropertyValue::Bool),
            "italic" => self.italic.map(PropertyValue::Bool),
            "underline" => self.underline.map(PropertyValue::Bool),
            "align" => self.align.clone().map(PropertyValue::String),
            "valign" => self.valign.clone().map(PropertyValue::String),
            "space_before" => self.space_before.map(PropertyValue::Number),
            "space_after" => self.space_after.map(PropertyValue::Number),
            "line_spacing" => self.line_spacing.map(PropertyValue::Number),
            "insets" => self.insets.clone().map(PropertyValue::Numbers),
            "fit" => self.fit.clone().map(PropertyValue::String),
            "wrap" => self.wrap.map(PropertyValue::Bool),
            "columns" => self.columns.map(PropertyValue::Integer),
            _ => panic!("unknown TextProperties key: {key}"),
        }
    }

    fn origins(&self) -> &IndexMap<String, Origin> {
        &self.origins
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Level {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bullet: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bullet_color: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub bullet_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub indent: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub hanging: Option<f64>,
    pub properties: TextProperties,
    #[serde(skip)]
    pub origins: IndexMap<String, Origin>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleShape {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<Stroke>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow: Option<Shadow>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub opacity: Option<f64>,
    #[serde(skip)]
    pub origins: IndexMap<String, Origin>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleSheet {
    pub text: TextProperties,
    pub levels: IndexMap<i32, Level>,
    pub shape_text: TextProperties,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape_fill: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape_stroke: Option<Stroke>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape_shadow: Option<Shadow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture_fit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_stroke: Option<Stroke>,
    pub styles: IndexMap<String, TextProperties>,
    pub style_shapes: IndexMap<String, StyleShape>,
    pub style_levels: IndexMap<String, IndexMap<i32, Level>>,
    pub formats: IndexMap<String, NumberFormat>,
    pub chart: ChartProperties,
    pub charts: IndexMap<String, ChartProperties>,
    pub tables: IndexMap<String, TableStyle>,
    #[serde(skip)]
    pub origins: IndexMap<String, Origin>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NumberFormat {
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub scale: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decimals: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub separator: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decimal: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suffix: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub negative: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub negative_style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
}

impl NumberFormat {
    pub fn spell_date(&self, date: NaiveDate) -> String {
        let pattern = self.date.as_deref().unwrap_or("");
        let chars: Vec<char> = pattern.chars().collect();
        let mut text = String::new();
        let mut index = 0usize;
        while index < chars.len() {
            let letter = chars[index];
            let mut run = 1usize;
            while index + run < chars.len() && chars[index + run] == letter {
                run += 1;
            }
            match (letter, run) {
                ('Y', 4) => text.push_str(&format!("{:04}", date.year())),
                ('Y', 2) => text.push_str(&format!("{:02}", date.year().rem_euclid(100))),
                ('M', 4) => text.push_str(&date.format("%B").to_string()),
                ('M', 3) => text.push_str(&date.format("%b").to_string()),
                ('M', 2) => text.push_str(&format!("{:02}", date.month())),
                ('M', 1) => text.push_str(&format!("{}", date.month())),
                ('D', 2) => text.push_str(&format!("{:02}", date.day())),
                ('D', 1) => text.push_str(&format!("{}", date.day())),
                _ => {
                    for _ in 0..run {
                        text.push(letter);
                    }
                }
            }
            index += run;
        }
        text
    }

    pub fn spell(&self, value: f64) -> String {
        let scaled = value * self.scale.unwrap_or(1.0);
        let decimals = self.decimals.unwrap_or(0);
        let factor = 10_f64.powi(decimals);
        let rounded = (scaled.abs() * factor).round() / factor;
        let digits = format!("{:.*}", decimals as usize, rounded);
        let mut split = digits.splitn(2, '.');
        let whole_raw = split.next().unwrap_or("0");
        let frac_part = split.next();

        let separator = self.separator.as_deref().unwrap_or(",");
        let whole = if separator.is_empty() {
            whole_raw.to_string()
        } else {
            grouped(whole_raw, separator)
        };
        let decimal_mark = self.decimal.as_deref().unwrap_or(".");
        let prefix = self.prefix.as_deref().unwrap_or("");
        let suffix = self.suffix.as_deref().unwrap_or("");

        let text = match frac_part {
            Some(frac) => format!("{prefix}{whole}{decimal_mark}{frac}{suffix}"),
            None => format!("{prefix}{whole}{suffix}"),
        };
        if scaled >= 0.0 {
            text
        } else if self.negative.as_deref().unwrap_or("parentheses") == "parentheses" {
            format!("({text})")
        } else {
            format!("-{text}")
        }
    }
}

fn grouped(digits: &str, separator: &str) -> String {
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push_str(separator);
        }
        out.push(ch);
    }
    out
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableStyle {
    pub rows: IndexMap<String, TableFormatting>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub banded: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub indent: Option<f64>,
    #[serde(skip)]
    pub origins: IndexMap<String, Origin>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableFormatting {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_top: Option<Stroke>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_bottom: Option<Stroke>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_left: Option<Stroke>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_right: Option<Stroke>,
    pub properties: TextProperties,
    #[serde(skip)]
    pub origin: Origin,
    #[serde(skip)]
    pub origins: IndexMap<String, Origin>,
}

impl TableFormatting {
    pub const TEXT: [&str; 12] = TextProperties::NAMED;
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableColumn {
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub width: Option<f64>,
    #[serde(flatten)]
    pub formatting: TableFormatting,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableRow {
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub height: Option<f64>,
    #[serde(flatten)]
    pub formatting: TableFormatting,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableCell {
    pub row: i32,
    pub column: i32,
    #[serde(flatten)]
    pub formatting: TableFormatting,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableMerge {
    pub row: i32,
    pub column: i32,
    pub rows: i32,
    pub columns: i32,
    #[serde(skip)]
    pub origin: Origin,
}

impl Default for TableMerge {
    fn default() -> Self {
        Self {
            row: 0,
            column: 0,
            rows: 1,
            columns: 1,
            origin: Origin::default(),
        }
    }
}

impl TableMerge {
    pub fn covers(&self, row: i32, column: i32) -> bool {
        row >= self.row
            && row < self.row + self.rows
            && column >= self.column
            && column < self.column + self.columns
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Table {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    pub data: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
    pub header_rows: i32,
    pub columns: Vec<TableColumn>,
    pub rows: IndexMap<i32, TableRow>,
    pub cells: Vec<TableCell>,
    pub merges: Vec<TableMerge>,
    pub values: Vec<Vec<String>>,
    #[serde(skip)]
    pub exact: Option<Vec<Vec<Option<String>>>>,
    #[serde(skip)]
    pub sources: Option<Vec<Vec<Option<(String, String)>>>>,
    #[serde(skip)]
    pub indents: Option<Vec<i32>>,
    #[serde(skip)]
    pub paragraphs: Vec<Vec<Vec<Paragraph>>>,
    #[serde(skip)]
    pub origin: Origin,
    #[serde(skip)]
    pub origins: IndexMap<String, Origin>,
}

impl Table {
    pub fn column_count(&self) -> usize {
        self.values.first().map(|r| r.len()).unwrap_or(0)
    }

    pub fn source(&self) -> &str {
        self.view.as_deref().unwrap_or(&self.data)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Chart {
    pub id: String,
    #[serde(rename = "type")]
    pub chart_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    pub data: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub book: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns: Option<Vec<String>>,
    pub series_in: String,
    pub properties: ChartProperties,
    pub categories: Vec<String>,
    pub series: Vec<ChartSeries>,
    pub series_options: IndexMap<String, ChartSeriesOptions>,
    pub totals: Vec<String>,
    #[serde(skip)]
    pub origin: Origin,
    #[serde(skip)]
    pub origins: IndexMap<String, Origin>,
}

impl Default for Chart {
    fn default() -> Self {
        Self {
            id: String::new(),
            chart_type: String::new(),
            style: None,
            data: String::new(),
            book: None,
            lines: None,
            columns: None,
            series_in: "rows".to_string(),
            properties: ChartProperties::default(),
            categories: Vec::new(),
            series: Vec::new(),
            series_options: IndexMap::new(),
            totals: Vec::new(),
            origin: Origin::default(),
            origins: IndexMap::new(),
        }
    }
}

impl Chart {
    pub const TYPES: [&str; 12] = [
        "clustered_column",
        "stacked_column",
        "percent_stacked_column",
        "clustered_bar",
        "stacked_bar",
        "percent_stacked_bar",
        "line",
        "stacked_line",
        "percent_stacked_line",
        "pie",
        "doughnut",
        "waterfall",
    ];

    pub fn label_positions(group: &str) -> &'static [&'static str] {
        match group {
            "clustered" => &["center", "inside", "inside_base", "outside"],
            "stacked" => &["center", "inside", "inside_base"],
            "line" => &["above", "below", "left", "right", "center"],
            "pie" => &["center", "inside", "outside"],
            "doughnut" => &[],
            _ => &[],
        }
    }

    pub fn default_label_position(group: &str) -> Option<&'static str> {
        match group {
            "clustered" => Some("outside"),
            "line" => Some("above"),
            "pie" => Some("inside"),
            "doughnut" => None,
            _ => Some("center"),
        }
    }

    pub fn label_positions_for(chart_type: &str) -> &'static [&'static str] {
        Self::label_positions(Self::label_position_group(chart_type))
    }

    pub fn label_position_group(chart_type: &str) -> &'static str {
        let family = Self::family_of(chart_type);
        if chart_type == "doughnut" {
            "doughnut"
        } else if family == "pie" || family == "line" {
            family
        } else if Self::grouping_of(chart_type) == "clustered" {
            "clustered"
        } else {
            "stacked"
        }
    }

    pub fn source(&self) -> String {
        match &self.book {
            None => self.data.clone(),
            Some(book) => format!("book {book}"),
        }
    }

    pub fn family(&self) -> &'static str {
        Self::family_of(&self.chart_type)
    }

    pub fn grouping(&self) -> &'static str {
        Self::grouping_of(&self.chart_type)
    }

    pub fn family_of(chart_type: &str) -> &'static str {
        if chart_type == "pie" || chart_type == "doughnut" {
            "pie"
        } else if chart_type.ends_with("line") {
            "line"
        } else if chart_type.ends_with("bar") {
            "bar"
        } else {
            "column"
        }
    }

    pub fn grouping_of(chart_type: &str) -> &'static str {
        if chart_type.starts_with("percent_stacked") {
            "percent_stacked"
        } else if chart_type.starts_with("stacked") {
            "stacked"
        } else {
            "clustered"
        }
    }

    pub fn bars(&self) -> Vec<Option<(f64, f64)>> {
        let mut bars = Vec::new();
        let mut level = 0.0;
        let values: &[Option<f64>] = self
            .series
            .first()
            .map(|s| s.values.as_slice())
            .unwrap_or(&[]);
        for (point, raw) in values.iter().enumerate() {
            let Some(value) = *raw else {
                bars.push(None);
                continue;
            };
            let total = point < self.categories.len()
                && self.totals.iter().any(|t| t == &self.categories[point]);
            if total {
                bars.push(Some((0.0, value)));
                level = value;
            } else {
                bars.push(Some((level, level + value)));
                level += value;
            }
        }
        bars
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartSeries {
    pub name: String,
    #[serde(with = "crate::json::vec_opt_f64")]
    pub values: Vec<Option<f64>>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartSeriesOptions {
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub series_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub axis: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline: Option<Stroke>,
    pub data_labels: ChartLabels,
    pub markers: ChartMarkers,
    pub points: IndexMap<String, ChartPoint>,
    #[serde(skip)]
    pub origins: IndexMap<String, Origin>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartProperties {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend: Option<String>,
    pub data_labels: ChartLabels,
    pub value_axis: ChartValueAxis,
    pub secondary_axis: ChartValueAxis,
    pub category_axis: ChartCategoryAxis,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series_colors: Option<Vec<Color>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub gap_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub overlap: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub first_slice_angle: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connector_lines: Option<bool>,
    pub markers: ChartMarkers,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_vec_f64")]
    pub plot_insets: Option<Vec<f64>>,
    pub text: ChartText,
    #[serde(skip)]
    pub origins: IndexMap<String, Origin>,
}

impl ChartProperties {
    pub const KEYS: [&str; 38] = [
        "title",
        "legend",
        "data_labels.show",
        "data_labels.format",
        "data_labels.position",
        "data_labels.color",
        "data_labels.bold",
        "value_axis.visible",
        "value_axis.min",
        "value_axis.max",
        "value_axis.step",
        "value_axis.format",
        "value_axis.gridlines",
        "value_axis.reverse",
        "secondary_axis.visible",
        "secondary_axis.min",
        "secondary_axis.max",
        "secondary_axis.step",
        "secondary_axis.format",
        "secondary_axis.reverse",
        "category_axis.visible",
        "category_axis.labels",
        "category_axis.format",
        "category_axis.step",
        "category_axis.stroke.color",
        "category_axis.stroke.width",
        "series_colors",
        "gap_width",
        "overlap",
        "first_slice_angle",
        "connector_lines",
        "markers.shape",
        "markers.size",
        "markers.fill",
        "plot.insets",
        "text.font",
        "text.size",
        "text.color",
    ];

    pub fn levels<'a>(styles: &'a StyleSheet, chart: &'a Chart) -> Vec<&'a ChartProperties> {
        match &chart.style {
            None => vec![&styles.chart, &chart.properties],
            Some(style) => vec![&styles.chart, &styles.charts[style], &chart.properties],
        }
    }
}

impl PropertyLayer for ChartProperties {
    fn get(&self, key: &str) -> Option<PropertyValue> {
        match key {
            "title" => self.title.clone().map(PropertyValue::String),
            "legend" => self.legend.clone().map(PropertyValue::String),
            "data_labels.show" => self.data_labels.show.clone().map(PropertyValue::String),
            "data_labels.format" => self.data_labels.format.clone().map(PropertyValue::String),
            "data_labels.position" => self.data_labels.position.clone().map(PropertyValue::String),
            "data_labels.color" => self.data_labels.color.clone().map(PropertyValue::Color),
            "data_labels.bold" => self.data_labels.bold.map(PropertyValue::Bool),
            "value_axis.visible" => self.value_axis.visible.map(PropertyValue::Bool),
            "value_axis.min" => self.value_axis.min.map(PropertyValue::Number),
            "value_axis.max" => self.value_axis.max.map(PropertyValue::Number),
            "value_axis.step" => self.value_axis.step.map(PropertyValue::Number),
            "value_axis.format" => self.value_axis.format.clone().map(PropertyValue::String),
            "value_axis.gridlines" => self.value_axis.gridlines.map(PropertyValue::Bool),
            "value_axis.reverse" => self.value_axis.reverse.map(PropertyValue::Bool),
            "secondary_axis.visible" => self.secondary_axis.visible.map(PropertyValue::Bool),
            "secondary_axis.min" => self.secondary_axis.min.map(PropertyValue::Number),
            "secondary_axis.max" => self.secondary_axis.max.map(PropertyValue::Number),
            "secondary_axis.step" => self.secondary_axis.step.map(PropertyValue::Number),
            "secondary_axis.format" => self.secondary_axis.format.clone().map(PropertyValue::String),
            "secondary_axis.reverse" => self.secondary_axis.reverse.map(PropertyValue::Bool),
            "category_axis.visible" => self.category_axis.visible.map(PropertyValue::Bool),
            "category_axis.labels" => self.category_axis.labels.map(PropertyValue::Bool),
            "category_axis.format" => self.category_axis.format.clone().map(PropertyValue::String),
            "category_axis.step" => self.category_axis.step.clone().map(PropertyValue::DateStep),
            "category_axis.stroke.color" => self.category_axis.stroke.color.clone().map(PropertyValue::Color),
            "category_axis.stroke.width" => self.category_axis.stroke.width.map(PropertyValue::Number),
            "series_colors" => self.series_colors.clone().map(PropertyValue::Colors),
            "gap_width" => self.gap_width.map(PropertyValue::Number),
            "overlap" => self.overlap.map(PropertyValue::Number),
            "first_slice_angle" => self.first_slice_angle.map(PropertyValue::Number),
            "connector_lines" => self.connector_lines.map(PropertyValue::Bool),
            "markers.shape" => self.markers.shape.clone().map(PropertyValue::String),
            "markers.size" => self.markers.size.map(PropertyValue::Number),
            "markers.fill" => self.markers.fill.clone().map(PropertyValue::Color),
            "plot.insets" => self.plot_insets.clone().map(PropertyValue::Numbers),
            "text.font" => self.text.font.clone().map(PropertyValue::String),
            "text.size" => self.text.size.map(PropertyValue::Number),
            "text.color" => self.text.color.clone().map(PropertyValue::Color),
            _ => panic!("unknown ChartProperties key: {key}"),
        }
    }

    fn origins(&self) -> &IndexMap<String, Origin> {
        &self.origins
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartPoint {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline: Option<Stroke>,
    pub markers: ChartMarkers,
    pub data_labels: ChartLabels,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartLabels {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartMarkers {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<Color>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartValueAxis {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub step: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gridlines: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reverse: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartCategoryAxis {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<DateStep>,
    pub stroke: Stroke,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DateStep {
    pub count: i32,
    pub unit: String,
}

impl fmt::Display for DateStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let unit = if self.count == 1 {
            self.unit.trim_end_matches('s')
        } else {
            self.unit.as_str()
        };
        write!(f, "{} {unit}", self.count)
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartText {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::json::opt_f64")]
    pub size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Paragraph {
    pub level: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    pub runs: Vec<Run>,
    #[serde(skip)]
    pub origin: Origin,
    #[serde(skip)]
    pub line: usize,
    #[serde(skip)]
    pub start: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub styles: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub properties: Option<TextProperties>,
    #[serde(skip)]
    pub origin: Origin,
    #[serde(skip)]
    pub sources: Vec<(usize, usize)>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub slide: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
    #[serde(default, with = "crate::json::vec_f64")]
    pub at: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rev: Option<String>,
    #[serde(default, skip_serializing_if = "crate::json::is_false")]
    pub uncommitted: bool,
    #[serde(default)]
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replies: Option<Vec<Reply>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved: Option<Resolution>,
    #[serde(skip)]
    pub origin: Origin,
}

impl Comment {
    pub fn last_done(&self) -> Option<&str> {
        match &self.replies {
            Some(replies) if !replies.is_empty() => replies.last().unwrap().done.as_deref(),
            _ => self.done.as_deref(),
        }
    }

    pub fn last_skipped(&self) -> Option<&str> {
        match &self.replies {
            Some(replies) if !replies.is_empty() => replies.last().unwrap().skipped.as_deref(),
            _ => self.skipped.as_deref(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rev: Option<String>,
    #[serde(default, skip_serializing_if = "crate::json::is_false")]
    pub uncommitted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "crate::json::is_false")]
    pub revert: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Resolution {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rev: Option<String>,
    #[serde(default, skip_serializing_if = "crate::json::is_false")]
    pub uncommitted: bool,
    pub outcome: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pick {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rev: Option<String>,
    pub variants: Vec<Variant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved: Option<PickResolution>,
    #[serde(skip)]
    pub origin: Origin,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Variant {
    pub slide: String,
    pub intent: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PickResolution {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rev: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shown: Option<Vec<String>>,
    pub chosen: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}
