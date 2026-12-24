use indexmap::IndexMap;
use std::collections::HashMap;
use pintura_model::{
    AxisScale, Chart, ChartProperties, ChartSeriesOptions, Color, DateStep, Element, Frame, Level,
    LoadError, NumberFormat, Origin, Paragraph, Placeholder, PlainNumber, Presentation,
    PropertyLayer, PropertyValue, Run, Shadow, Slide, Stroke, StyleSheet, THEME_COLORS, Table,
    TableFormatting, TableMerge, TableStyle, TextProperties, TracePayload, iso_date, is_svg,
};

#[derive(Debug, Clone, PartialEq)]
pub enum SceneValue {
    String(String),
    Number(f64),
    Integer(i32),
    Bool(bool),
    Color(Color),
    Frame(Frame),
    Numbers(Vec<f64>),
    Colors(Vec<Color>),
    Strings(Vec<String>),
    DateStep(DateStep),
}

impl SceneValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            Self::Integer(i) => Some(*i as f64),
            _ => None,
        }
    }

    pub fn as_i32(&self) -> Option<i32> {
        match self {
            Self::Integer(i) => Some(*i),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_color(&self) -> Option<&Color> {
        match self {
            Self::Color(c) => Some(c),
            _ => None,
        }
    }

    pub fn as_frame(&self) -> Option<&Frame> {
        match self {
            Self::Frame(f) => Some(f),
            _ => None,
        }
    }

    pub fn as_numbers(&self) -> Option<&[f64]> {
        match self {
            Self::Numbers(v) => Some(v.as_slice()),
            _ => None,
        }
    }

    pub fn as_colors(&self) -> Option<&[Color]> {
        match self {
            Self::Colors(v) => Some(v.as_slice()),
            _ => None,
        }
    }

    pub fn as_strings(&self) -> Option<&[String]> {
        match self {
            Self::Strings(v) => Some(v.as_slice()),
            _ => None,
        }
    }

    pub fn as_date_step(&self) -> Option<&DateStep> {
        match self {
            Self::DateStep(d) => Some(d),
            _ => None,
        }
    }
}

impl From<PropertyValue> for SceneValue {
    fn from(value: PropertyValue) -> Self {
        match value {
            PropertyValue::String(s) => Self::String(s),
            PropertyValue::Number(n) => Self::Number(n),
            PropertyValue::Integer(i) => Self::Integer(i),
            PropertyValue::Bool(b) => Self::Bool(b),
            PropertyValue::Color(c) => Self::Color(c),
            PropertyValue::Numbers(v) => Self::Numbers(v),
            PropertyValue::Colors(v) => Self::Colors(v),
            PropertyValue::Strings(v) => Self::Strings(v),
            PropertyValue::DateStep(d) => Self::DateStep(d),
        }
    }
}

impl From<String> for SceneValue {
    fn from(v: String) -> Self {
        Self::String(v)
    }
}

impl From<&str> for SceneValue {
    fn from(v: &str) -> Self {
        Self::String(v.to_string())
    }
}

impl From<f64> for SceneValue {
    fn from(v: f64) -> Self {
        Self::Number(v)
    }
}

impl From<i32> for SceneValue {
    fn from(v: i32) -> Self {
        Self::Integer(v)
    }
}

impl From<bool> for SceneValue {
    fn from(v: bool) -> Self {
        Self::Bool(v)
    }
}

impl From<Color> for SceneValue {
    fn from(v: Color) -> Self {
        Self::Color(v)
    }
}

impl From<Frame> for SceneValue {
    fn from(v: Frame) -> Self {
        Self::Frame(v)
    }
}

impl From<Vec<f64>> for SceneValue {
    fn from(v: Vec<f64>) -> Self {
        Self::Numbers(v)
    }
}

impl From<Vec<Color>> for SceneValue {
    fn from(v: Vec<Color>) -> Self {
        Self::Colors(v)
    }
}

impl From<Vec<String>> for SceneValue {
    fn from(v: Vec<String>) -> Self {
        Self::Strings(v)
    }
}

impl From<DateStep> for SceneValue {
    fn from(v: DateStep) -> Self {
        Self::DateStep(v)
    }
}

/// An effective value and the line that set it. A `None` origin is geometry the engine defines,
/// such as a shape's default direction, or a chart property PowerPoint defaults when the export leaves it out.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub value: SceneValue,
    pub origin: Option<Origin>,
}

impl Resolved {
    pub fn new(value: impl Into<SceneValue>, origin: Option<Origin>) -> Self {
        Self {
            value: value.into(),
            origin,
        }
    }
}

/// A slide as drawn: the background, then the theme's and layout's elements, the title and placeholders,
/// and the slide's own elements, among which its elements list may place the title and placeholders, each with its
/// effective properties.
#[derive(Debug, Clone)]
pub struct SlideScene {
    pub slide: Slide,
    pub background: Resolved,
    pub items: Vec<SceneItem>,
}

#[derive(Debug, Clone)]
pub struct SceneItem {
    pub id: String,
    /// `theme`, `layout`, or `slide`: the level whose file owns the item.
    pub owner: String,
    pub kind: String,
    /// `title` or `placeholder` for text the layout places and the slide writes.
    pub role: Option<String>,
    pub origin: Origin,
    pub properties: IndexMap<String, Resolved>,
    pub paragraphs: Option<Vec<SceneParagraph>>,
    /// The model element behind the item; `None` for the title and placeholders.
    pub element: Option<Element>,
    pub chart: Option<Chart>,
    pub table: Option<SceneTable>,
}

impl SceneItem {
    pub fn frame(&self) -> Option<&Frame> {
        self.properties.get("frame").and_then(|r| r.value.as_frame())
    }

    pub fn from(&self) -> Option<&[f64]> {
        self.properties
            .get("from")
            .and_then(|r| r.value.as_numbers())
    }

    pub fn to(&self) -> Option<&[f64]> {
        self.properties.get("to").and_then(|r| r.value.as_numbers())
    }

    pub fn arc(&self) -> Option<[f64; 2]> {
        if self.kind != "arc" {
            return None;
        }
        let from = self.properties.get("arc.from")?.value.as_f64()?;
        let to = self.properties.get("arc.to")?.value.as_f64()?;
        Some([from, to])
    }

    pub fn rotate(&self) -> f64 {
        self.properties
            .get("rotate")
            .and_then(|r| r.value.as_f64())
            .unwrap_or(0.0)
    }

    pub fn fill(&self) -> Option<&Color> {
        self.properties.get("fill").and_then(|r| r.value.as_color())
    }

    pub fn has_fill(&self) -> bool {
        self.fill().is_some_and(|c| !c.is_none())
    }

    pub fn has_stroke(&self) -> bool {
        self.properties.contains_key("stroke.color") && self.properties.contains_key("stroke.width")
    }

    pub fn valign(&self) -> &str {
        self.properties
            .get("valign")
            .and_then(|r| r.value.as_str())
            .unwrap_or("top")
    }

    pub fn fit(&self) -> &str {
        self.properties
            .get("fit")
            .and_then(|r| r.value.as_str())
            .unwrap_or("none")
    }

    pub fn insets(&self) -> &[f64] {
        self.properties
            .get("insets")
            .and_then(|r| r.value.as_numbers())
            .unwrap_or(&[0.0, 0.0, 0.0, 0.0])
    }

    pub fn wrap(&self) -> bool {
        self.properties
            .get("wrap")
            .and_then(|r| r.value.as_bool())
            .unwrap_or(true)
    }

    pub fn columns(&self) -> i32 {
        self.properties
            .get("columns")
            .and_then(|r| r.value.as_i32())
            .unwrap_or(1)
    }

    /// The effective `data_labels.show` for a series (and optional category point).
    pub fn series_label_show(&self, series: &str, category: Option<&str>) -> Option<&str> {
        if let Some(cat) = category {
            if let Some(point) = self
                .properties
                .get(&format!("series.{series}.points.{cat}.data_labels.show"))
            {
                return point.value.as_str();
            }
        }
        self.properties
            .get(&format!("series.{series}.data_labels.show"))
            .and_then(|r| r.value.as_str())
            .or_else(|| {
                self.properties
                    .get("data_labels.show")
                    .and_then(|r| r.value.as_str())
            })
    }

    /// The effective number format name for a series' (and optional category point's) values,
    /// falling back through the series, chart labels, and optionally its axis.
    pub fn series_label_format(
        &self,
        series: &str,
        category: Option<&str>,
        axis_fallback: bool,
    ) -> Option<&str> {
        let named = |key: &str| self.properties.get(key).and_then(|r| r.value.as_str());
        let format = category
            .and_then(|cat| named(&format!("series.{series}.points.{cat}.data_labels.format")))
            .or_else(|| named(&format!("series.{series}.data_labels.format")))
            .or_else(|| named("data_labels.format"));
        if format.is_some() || !axis_fallback {
            return format;
        }
        let axis = if named(&format!("series.{series}.axis")) == Some("secondary") {
            "secondary_axis"
        } else {
            "value_axis"
        };
        named(&format!("{axis}.format"))
    }
}

/// A table as drawn: each column's width, each row's minimum height, and the cells a merge leaves showing, row by row.
#[derive(Debug, Clone)]
pub struct SceneTable {
    /// A `None` origin is a column without a width, sharing what the others leave of the frame.
    pub widths: Vec<Resolved>,
    pub heights: Vec<Option<Resolved>>,
    pub cells: Vec<SceneCell>,
}

/// A cell, or a merge from its first cell, with its box properties, fill, and borders.
#[derive(Debug, Clone)]
pub struct SceneCell {
    pub row: i32,
    pub column: i32,
    pub rows: i32,
    pub columns: i32,
    /// The book cell a view's number reads.
    pub trace: Option<TracePayload>,
    pub properties: IndexMap<String, Resolved>,
    pub paragraphs: Vec<SceneParagraph>,
}

impl SceneCell {
    pub fn fill(&self) -> Option<&Color> {
        self.properties.get("fill").and_then(|r| r.value.as_color())
    }
}

#[derive(Debug, Clone)]
pub struct SceneParagraph {
    pub level: i32,
    pub bullet: Option<Resolved>,
    pub bullet_color: Option<Resolved>,
    pub bullet_size: Option<Resolved>,
    pub indent: Option<Resolved>,
    /// How far the bullet hangs left of the text: the level's `hanging`, or else from the previous level's
    /// indent to this one's.
    pub hanging: Option<Resolved>,
    pub style: Option<String>,
    /// Whether the paragraph's style sets its alignment, which then beats the box's own.
    pub style_aligns: bool,
    pub origin: Origin,
    pub properties: IndexMap<String, Resolved>,
    pub runs: Vec<SceneRun>,
}

impl SceneParagraph {
    pub fn align(&self) -> &str {
        self.properties
            .get("align")
            .and_then(|r| r.value.as_str())
            .unwrap_or("left")
    }

    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for run in &self.runs {
            out.push_str(&run.text);
        }
        out
    }
}

#[derive(Debug, Clone)]
pub struct SceneRun {
    pub text: String,
    pub field: Option<String>,
    pub link: Option<String>,
    pub styles: Option<Vec<String>>,
    pub origin: Origin,
    pub properties: IndexMap<String, Resolved>,
}

const PARAGRAPH_KEYS: [&str; 10] = [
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
];

/// Computes effective properties by walking the ladder: the theme's bases, the element's style, its
/// one-offs, then paragraph and run styles. Nothing is stored; every call recomputes from the model.
pub struct SceneBuilder;

struct Builder<'a> {
    presentation: &'a Presentation,
    slide: &'a Slide,
    layout: &'a pintura_model::Layout,
    styles: &'a StyleSheet,
}

impl SceneBuilder {
    pub const DEFAULT_MARKER_SIZE: f64 = 5.0;

    pub fn build(presentation: &Presentation, slide: &Slide) -> Result<SlideScene, LoadError> {
        if let Some(err) = &slide.error {
            return Err(err.clone());
        }
        Ok(Builder::new(presentation, slide).build_scene())
    }

    /// A theme or layout element as the layout places it, apart from any slide: `${slide}` reads 0 and
    /// `${section}` reads empty.
    pub fn element(
        presentation: &Presentation,
        layout: &str,
        element: &Element,
        owner: &str,
    ) -> SceneItem {
        let slide = Slide {
            layout: layout.to_string(),
            ..Default::default()
        };
        Builder::new(presentation, &slide).item(element, owner)
    }

    /// The title or a placeholder as the theme and layout define it, with no slide's words.
    pub fn placeholder(
        presentation: &Presentation,
        layout: &str,
        name: &str,
        role: &str,
        chain: &[Option<&Placeholder>],
    ) -> SceneItem {
        let slide = Slide {
            layout: layout.to_string(),
            ..Default::default()
        };
        Builder::new(presentation, &slide).build_placeholder(name, role, chain)
    }

    /// Runs as one string with their fields filled in for `slide`.
    pub fn text(presentation: &Presentation, slide: &Slide, runs: &[Run]) -> String {
        let builder = Builder::new(presentation, slide);
        let mut out = String::new();
        for run in runs {
            match &run.field {
                None => out.push_str(&run.text),
                Some(field) => out.push_str(&builder.field_value(field).0),
            }
        }
        out
    }

    /// The slide's title as plain text with fields filled in, or empty when the slide has none.
    pub fn title(presentation: &Presentation, slide: &Slide) -> String {
        match slide.title.as_ref().and_then(|t| t.text.as_ref()) {
            Some(runs) => Self::text(presentation, slide, runs),
            None => String::new(),
        }
    }
}

impl<'a> Builder<'a> {
    fn new(presentation: &'a Presentation, slide: &'a Slide) -> Self {
        let layout = &presentation.theme.layouts[&slide.layout];
        let styles = &presentation.theme.styles;
        Self {
            presentation,
            slide,
            layout,
            styles,
        }
    }

    fn build_scene(&self) -> SlideScene {
        let theme = &self.presentation.theme;
        let mut items: Vec<SceneItem> = self
            .layout
            .elements
            .iter()
            .filter(|element| !self.slide.hide.contains(&element.id))
            .map(|element| self.item(element, "layout"))
            .collect();

        let mut words = Vec::new();
        if let Some(title) = &self.slide.title {
            words.push(self.build_placeholder(
                "title",
                "title",
                &[theme.title.as_ref(), self.layout.title.as_ref(), Some(title)],
            ));
        }
        for name in theme.placeholder_names(self.layout) {
            if let Some(own) = self.slide.placeholders.get(name) {
                let (theme_level, layout_level) = theme.placeholder_levels(self.layout, name);
                words.push(self.build_placeholder(
                    name,
                    "placeholder",
                    &[theme_level, layout_level, Some(own)],
                ));
            }
        }

        for item in &words {
            if !self.slide.stacked.iter().any(|entry| entry.id == item.id) {
                items.push(item.clone());
            }
        }
        for index in 0..=self.slide.elements.len() {
            for entry in &self.slide.stacked {
                if entry.over == index {
                    let matched = words
                        .iter()
                        .find(|item| item.id == entry.id)
                        .expect("stacked entry id must match a slide placeholder or title");
                    items.push(matched.clone());
                }
            }
            if index < self.slide.elements.len() {
                items.push(self.item(&self.slide.elements[index], "slide"));
            }
        }

        let background = if let Some(bg) = &self.slide.background {
            Resolved::new(bg.clone(), self.slide.background_origin.clone())
        } else if let Some(bg) = &self.layout.background {
            Resolved::new(bg.clone(), self.layout.origins.get("background").cloned())
        } else {
            Resolved::new(
                theme.background.clone(),
                theme.origins.get("background").cloned(),
            )
        };

        SlideScene {
            slide: self.slide.clone(),
            background,
            items,
        }
    }

    fn build_placeholder(
        &self,
        name: &str,
        role: &str,
        chain: &[Option<&Placeholder>],
    ) -> SceneItem {
        let levels: Vec<&Placeholder> = chain.iter().flatten().copied().collect();
        let mut properties = SlotMap::new();
        if let Some(framed) = levels.iter().rev().find(|level| level.frame.is_some()) {
            properties.insert(
                "frame".to_string(),
                Resolved::new(
                    framed.frame.clone().unwrap(),
                    framed.origins.get("frame").cloned(),
                ),
            );
        }
        let styled = levels.iter().rev().find(|level| level.style.is_some()).copied();
        let mut layers: Vec<&TextProperties> = vec![&self.styles.text];
        if let Some(s) = styled {
            let style_name = s.style.as_ref().unwrap();
            properties.insert(
                "style".to_string(),
                Resolved::new(style_name.clone(), s.origins.get("style").cloned()),
            );
            layers.push(&self.styles.styles[style_name]);
        }
        for level in &levels {
            layers.push(&level.properties);
        }
        Self::apply(&mut properties, &layers, &TextProperties::ALL);

        let words = *levels.last().expect("placeholder chain must have at least one level");
        let mut paragraph_properties = SlotMap::new();
        Self::apply(&mut paragraph_properties, &layers, &PARAGRAPH_KEYS);
        let paragraph_props_map = paragraph_properties.into_index_map();
        let runs = words
            .text
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .map(|run| self.run(run, &paragraph_props_map))
            .collect();
        let paragraph = SceneParagraph {
            level: 0,
            bullet: None,
            bullet_color: None,
            bullet_size: None,
            indent: None,
            hanging: None,
            style: None,
            style_aligns: false,
            origin: words.origin.clone(),
            properties: paragraph_props_map,
            runs,
        };

        SceneItem {
            id: name.to_string(),
            owner: "slide".to_string(),
            kind: "text".to_string(),
            role: Some(role.to_string()),
            origin: words.origin.at(if role == "title" {
                "title".to_string()
            } else {
                format!("placeholders.{name}")
            }),
            properties: properties.into_index_map(),
            paragraphs: Some(vec![paragraph]),
            element: None,
            chart: None,
            table: None,
        }
    }

    fn item(&self, element: &Element, owner: &str) -> SceneItem {
        let mut properties = SlotMap::new();
        let set_opt = |props: &mut SlotMap, key: &str, value: Option<SceneValue>| {
            if let Some(val) = value {
                props.insert(
                    key.to_string(),
                    Resolved::new(val, element.origins.get(key).cloned()),
                );
            }
        };

        set_opt(
            &mut properties,
            "frame",
            element.frame.as_ref().map(|f| SceneValue::Frame(f.clone())),
        );
        set_opt(&mut properties, "rotate", element.rotate.map(SceneValue::Number));
        set_opt(
            &mut properties,
            "flip",
            element.flip.as_ref().map(|s| SceneValue::String(s.clone())),
        );
        let look = element
            .style
            .as_deref()
            .and_then(|s| self.styles.style_shapes.get(s));
        if element.opacity.is_none() {
            if let Some(opacity) = look.and_then(|l| l.opacity) {
                properties.insert(
                    "opacity".to_string(),
                    Resolved::new(opacity, look.unwrap().origins.get("opacity").cloned()),
                );
            }
        }
        set_opt(
            &mut properties,
            "opacity",
            element.opacity.map(SceneValue::Number),
        );
        set_opt(
            &mut properties,
            "decorative",
            element.decorative.map(SceneValue::Bool),
        );

        match element.kind.as_str() {
            "shape" => {
                set_opt(
                    &mut properties,
                    "shape",
                    element.shape.as_ref().map(|s| SceneValue::String(s.clone())),
                );
                if let Some(shape) = element.shape.as_deref() {
                    if Element::DIRECTIONAL_SHAPES.contains(&shape) {
                        let resolved = match &element.direction {
                            Some(dir) => Resolved::new(
                                dir.clone(),
                                element.origins.get("direction").cloned(),
                            ),
                            None => Self::default_direction(shape),
                        };
                        properties.insert("direction".to_string(), resolved);
                    }
                }
                if let Some(adjust) = &element.adjust {
                    for (key, value) in adjust {
                        let full = format!("adjust.{key}");
                        properties.insert(
                            full.clone(),
                            Resolved::new(*value, element.origins.get(&full).cloned()),
                        );
                    }
                }
                set_opt(
                    &mut properties,
                    "tail",
                    element.tail.as_ref().map(|v| SceneValue::Numbers(v.clone())),
                );
                let (fallback_fill, fallback_origin) = match look.and_then(|l| l.fill.as_ref()) {
                    Some(fill) => (Some(fill), look.unwrap().origins.get("fill").cloned()),
                    None => (
                        self.styles.shape_fill.as_ref(),
                        self.styles.origins.get("shape.fill").cloned(),
                    ),
                };
                Self::fill(&mut properties, element, fallback_fill, fallback_origin);
                Self::strokes(
                    &mut properties,
                    "stroke",
                    &[
                        self.styles.shape_stroke.as_ref(),
                        look.and_then(|l| l.stroke.as_ref()),
                        element.stroke.as_ref(),
                    ],
                );
                Self::shadows(
                    &mut properties,
                    &[
                        self.styles.shape_shadow.as_ref(),
                        look.and_then(|l| l.shadow.as_ref()),
                        element.shadow.as_ref(),
                    ],
                );
            }
            "text" => {
                Self::fill(
                    &mut properties,
                    element,
                    look.and_then(|l| l.fill.as_ref()),
                    look.and_then(|l| l.origins.get("fill").cloned()),
                );
                Self::strokes(
                    &mut properties,
                    "stroke",
                    &[
                        look.and_then(|l| l.stroke.as_ref()),
                        element.stroke.as_ref(),
                    ],
                );
                Self::shadows(
                    &mut properties,
                    &[
                        look.and_then(|l| l.shadow.as_ref()),
                        element.shadow.as_ref(),
                    ],
                );
            }
            "line" => {
                set_opt(
                    &mut properties,
                    "from",
                    element.from.as_ref().map(|v| SceneValue::Numbers(v.clone())),
                );
                set_opt(
                    &mut properties,
                    "to",
                    element.to.as_ref().map(|v| SceneValue::Numbers(v.clone())),
                );
                set_opt(
                    &mut properties,
                    "start",
                    element.start.as_ref().map(|s| SceneValue::String(s.clone())),
                );
                set_opt(
                    &mut properties,
                    "end",
                    element.end.as_ref().map(|s| SceneValue::String(s.clone())),
                );
                Self::strokes(
                    &mut properties,
                    "stroke",
                    &[self.styles.line_stroke.as_ref(), element.stroke.as_ref()],
                );
            }
            "arc" => {
                let arc = element.arc.as_ref().expect("arc element must have arc angles");
                set_opt(&mut properties, "arc.from", Some(SceneValue::Number(arc[0])));
                set_opt(&mut properties, "arc.to", Some(SceneValue::Number(arc[1])));
                set_opt(
                    &mut properties,
                    "start",
                    element.start.as_ref().map(|s| SceneValue::String(s.clone())),
                );
                set_opt(
                    &mut properties,
                    "end",
                    element.end.as_ref().map(|s| SceneValue::String(s.clone())),
                );
                Self::strokes(
                    &mut properties,
                    "stroke",
                    &[self.styles.line_stroke.as_ref(), element.stroke.as_ref()],
                );
            }
            "picture" => {
                set_opt(
                    &mut properties,
                    "picture",
                    element
                        .picture
                        .as_ref()
                        .map(|s| SceneValue::String(s.clone())),
                );
                let fit = match &element.fit {
                    Some(fit) => Resolved::new(fit.clone(), element.origins.get("fit").cloned()),
                    None => Resolved::new(
                        self.styles
                            .picture_fit
                            .clone()
                            .unwrap_or_else(|| "contain".to_string()),
                        self.styles.origins.get("picture.fit").cloned(),
                    ),
                };
                properties.insert("fit".to_string(), fit);
                set_opt(
                    &mut properties,
                    "crop",
                    element.crop.as_ref().map(|v| SceneValue::Numbers(v.clone())),
                );
                set_opt(
                    &mut properties,
                    "alt",
                    element.alt.as_ref().map(|s| SceneValue::String(s.clone())),
                );
                set_opt(
                    &mut properties,
                    "link",
                    element.link.as_ref().map(|s| SceneValue::String(s.clone())),
                );
                set_opt(
                    &mut properties,
                    "style",
                    element.style.as_ref().map(|s| SceneValue::String(s.clone())),
                );
                if element
                    .picture_path
                    .as_deref()
                    .is_some_and(is_svg)
                {
                    Self::fill(
                        &mut properties,
                        element,
                        look.and_then(|l| l.fill.as_ref()),
                        look.and_then(|l| l.origins.get("fill").cloned()),
                    );
                }
                Self::strokes(
                    &mut properties,
                    "stroke",
                    &[
                        look.and_then(|l| l.stroke.as_ref()),
                        element.stroke.as_ref(),
                    ],
                );
                Self::shadows(
                    &mut properties,
                    &[
                        look.and_then(|l| l.shadow.as_ref()),
                        element.shadow.as_ref(),
                    ],
                );
            }
            "chart" => {
                set_opt(
                    &mut properties,
                    "chart",
                    element.chart.as_ref().map(|s| SceneValue::String(s.clone())),
                );
                let chart = &self.presentation.charts[element.chart.as_ref().unwrap()];
                self.chart_properties(&mut properties, chart);
            }
            "table" => {
                set_opt(
                    &mut properties,
                    "table",
                    element.table.as_ref().map(|s| SceneValue::String(s.clone())),
                );
                let table = &self.presentation.tables[element.table.as_ref().unwrap()];
                self.table_properties(&mut properties, table);
            }
            _ => {}
        }

        let paragraphs = if element.kind == "text" || element.kind == "shape" {
            let box_layers = self.box_layers(element, None);
            if let Some(style) = &element.style {
                set_opt(&mut properties, "style", Some(SceneValue::String(style.clone())));
            }
            Self::apply(&mut properties, &box_layers, &TextProperties::ALL);
            Some(
                element
                    .text
                    .as_deref()
                    .unwrap_or(&[])
                    .iter()
                    .map(|p| self.paragraph_for_element(element, p))
                    .collect(),
            )
        } else {
            None
        };

        let chart = element
            .chart
            .as_ref()
            .map(|c| self.presentation.charts[c].clone());
        let table = element.table.as_ref().map(|t| {
            let frame = properties
                .get("frame")
                .expect("table element must have a frame")
                .value
                .as_frame()
                .expect("table element must have a frame");
            self.build_table(&self.presentation.tables[t], frame)
        });

        SceneItem {
            id: element.id.clone(),
            owner: owner.to_string(),
            kind: element.kind.clone(),
            role: None,
            origin: element.origin.clone(),
            properties: properties.into_index_map(),
            paragraphs,
            element: Some(element.clone()),
            chart,
            table,
        }
    }

    /// The table's own keys, and the base text every cell starts from.
    fn table_properties(&self, properties: &mut SlotMap, table: &Table) {
        for key in ["style", "data", "header_rows"] {
            if let Some(origin) = table.origins.get(key) {
                let value = match key {
                    "style" => SceneValue::String(table.style.clone().unwrap()),
                    "data" => SceneValue::String(table.source().to_string()),
                    _ => SceneValue::Integer(table.header_rows),
                };
                properties.insert(key.to_string(), Resolved::new(value, Some(origin.clone())));
            }
        }
        Self::apply(properties, &[&self.styles.text], &TableFormatting::TEXT);
    }

    fn build_table(&self, table: &Table, frame: &Frame) -> SceneTable {
        let fixed_width: f64 = table.columns.iter().filter_map(|c| c.width).sum();
        let column_count = table.column_count();
        let sized_count = table.columns.iter().filter(|c| c.width.is_some()).count();
        let shared = column_count.saturating_sub(sized_count);
        let share = if shared == 0 {
            0.0
        } else {
            ((frame.rect[2] - fixed_width) / shared as f64).max(0.0)
        };
        let mut widths = Vec::with_capacity(column_count);
        for index in 0..column_count {
            let column = table.columns.get(index);
            if let Some(width) = column.and_then(|c| c.width) {
                widths.push(Resolved::new(
                    width,
                    column.unwrap().formatting.origins.get("width").cloned(),
                ));
            } else {
                widths.push(Resolved::new(share, None));
            }
        }

        let mut heights = Vec::with_capacity(table.values.len());
        for row in 1..=table.values.len() as i32 {
            let own = table.rows.get(&row);
            heights.push(own.and_then(|r| r.height).map(|height| {
                Resolved::new(
                    height,
                    own.unwrap().formatting.origins.get("height").cloned(),
                )
            }));
        }

        let mut cells = Vec::new();
        for row in 1..=table.values.len() as i32 {
            for column in 1..=column_count as i32 {
                let merge = table
                    .merges
                    .iter()
                    .find(|candidate| candidate.covers(row, column));
                if let Some(m) = merge {
                    if (m.row, m.column) != (row, column) {
                        continue;
                    }
                }
                cells.push(self.build_cell(table, row, column, merge));
            }
        }
        SceneTable {
            widths,
            heights,
            cells,
        }
    }

    /// Layers the column, the row's style from the table style, the row, and the cell, then the negative
    /// style when a format spells a negative number. A merge's bottom border is its last row's, and its right border its
    /// last column's.
    fn build_cell(
        &self,
        table: &Table,
        row: i32,
        column: i32,
        merge: Option<&TableMerge>,
    ) -> SceneCell {
        let table_style = table
            .style
            .as_deref()
            .map(|s| &self.styles.tables[s]);
        let own = table.columns.get((column - 1) as usize);
        let row_level = table.rows.get(&row);
        let cell_level = table
            .cells
            .iter()
            .rfind(|cell| cell.row == row && cell.column == column);
        let header = row <= table.header_rows;
        let mut properties = SlotMap::new();

        let row_style = Self::row_style(table, table_style, row);
        let mut styled: Option<&TableFormatting> = None;
        if let Some(rs) = row_style {
            let name = rs.value.as_str().unwrap().to_string();
            properties.insert("row_style".to_string(), rs);
            styled = table_style.and_then(|ts| ts.rows.get(&name));
        }

        // A column formats its values, so a row's style, a header's above all, outranks it.
        let mut layers: Vec<&TextProperties> = vec![&self.styles.text];
        if let Some(column_style) = own.and_then(|o| o.formatting.style.as_ref()) {
            properties.insert(
                "style".to_string(),
                Resolved::new(
                    column_style.clone(),
                    own.unwrap().formatting.origins.get("style").cloned(),
                ),
            );
            layers.push(&self.styles.styles[column_style]);
        }
        if let Some(o) = own {
            layers.push(&o.formatting.properties);
        }
        if let Some(s) = styled {
            layers.push(&s.properties);
        }
        if let Some(r) = row_level {
            layers.push(&r.formatting.properties);
        }
        if let Some(cell_style) = cell_level.and_then(|c| c.formatting.style.as_ref()) {
            properties.insert(
                "style".to_string(),
                Resolved::new(
                    cell_style.clone(),
                    cell_level.unwrap().formatting.origins.get("style").cloned(),
                ),
            );
            layers.push(&self.styles.styles[cell_style]);
        }
        if let Some(c) = cell_level {
            layers.push(&c.formatting.properties);
        }

        // A view's cell spells its exact value in a format, and shows Libreta's display without one.
        let r_idx = (row - 1) as usize;
        let c_idx = (column - 1) as usize;
        let value: &str = table
            .exact
            .as_ref()
            .and_then(|e| e.get(r_idx))
            .and_then(|r| r.get(c_idx))
            .and_then(|v| v.as_deref())
            .unwrap_or(&table.values[r_idx][c_idx]);
        let formatted: Option<&TableFormatting> = if header {
            None
        } else {
            [
                cell_level.map(|c| &c.formatting),
                row_level.map(|r| &r.formatting),
                own.map(|o| &o.formatting),
            ]
            .into_iter()
            .flatten()
            .find(|level| level.format.is_some())
        };
        let mut spelled: Option<String> = None;
        let cell_format: Option<&NumberFormat> =
            formatted.map(|f| &self.styles.formats[f.format.as_ref().unwrap()]);
        if let Some(fmt) = cell_format {
            if fmt.date.is_some() {
                if let Some(date) = iso_date(value) {
                    let f = formatted.unwrap();
                    properties.insert(
                        "format".to_string(),
                        Resolved::new(
                            f.format.clone().unwrap(),
                            f.origins.get("format").cloned(),
                        ),
                    );
                    spelled = Some(fmt.spell_date(date));
                }
            } else if let Some(number) = PlainNumber::try_parse(value) {
                let f = formatted.unwrap();
                properties.insert(
                    "format".to_string(),
                    Resolved::new(
                        f.format.clone().unwrap(),
                        f.origins.get("format").cloned(),
                    ),
                );
                spelled = Some(fmt.spell(number));
                if let Some(negative) = &fmt.negative_style {
                    if number * fmt.scale.unwrap_or(1.0) < 0.0 {
                        layers.push(&self.styles.styles[negative]);
                    }
                }
            }
        }
        Self::apply(&mut properties, &layers, &TableFormatting::TEXT);

        let body = row - table.header_rows;
        let banded = row_style_is_none(&properties)
            && body > 0
            && body % 2 == 0
            && table_style.and_then(|ts| ts.banded.as_ref()).is_some();
        if let Some(style_fill) = styled.and_then(|s| s.fill.as_ref()) {
            properties.insert(
                "fill".to_string(),
                Resolved::new(style_fill.clone(), styled.unwrap().origins.get("fill").cloned()),
            );
        } else if banded {
            let ts = table_style.unwrap();
            properties.insert(
                "fill".to_string(),
                Resolved::new(
                    ts.banded.clone().unwrap(),
                    ts.origins.get("banded").cloned(),
                ),
            );
        }
        for level in [
            row_level.map(|r| &r.formatting),
            cell_level.map(|c| &c.formatting),
        ]
        .into_iter()
        .flatten()
        {
            if let Some(fill) = &level.fill {
                properties.insert(
                    "fill".to_string(),
                    Resolved::new(fill.clone(), level.origins.get("fill").cloned()),
                );
            }
        }

        let last = merge.map(|m| m.row + m.rows - 1).unwrap_or(row);
        let last_styled = Self::row_style(table, table_style, last)
            .and_then(|rs| table_style.and_then(|ts| ts.rows.get(rs.value.as_str()?)));
        let last_row = table.rows.get(&last);
        Self::strokes(
            &mut properties,
            "border_top",
            &[
                styled.and_then(|s| s.border_top.as_ref()),
                row_level.and_then(|r| r.formatting.border_top.as_ref()),
                cell_level.and_then(|c| c.formatting.border_top.as_ref()),
            ],
        );
        Self::strokes(
            &mut properties,
            "border_bottom",
            &[
                last_styled.and_then(|s| s.border_bottom.as_ref()),
                last_row.and_then(|r| r.formatting.border_bottom.as_ref()),
                cell_level.and_then(|c| c.formatting.border_bottom.as_ref()),
            ],
        );
        let right = merge.map(|m| m.column + m.columns - 1).unwrap_or(column);
        let last_column = table.columns.get((right - 1) as usize);
        Self::strokes(
            &mut properties,
            "border_left",
            &[
                own.and_then(|o| o.formatting.border_left.as_ref()),
                cell_level.and_then(|c| c.formatting.border_left.as_ref()),
            ],
        );
        Self::strokes(
            &mut properties,
            "border_right",
            &[
                last_column.and_then(|o| o.formatting.border_right.as_ref()),
                cell_level.and_then(|c| c.formatting.border_right.as_ref()),
            ],
        );

        let paragraphs_owned: Vec<Paragraph>;
        let paragraphs: &[Paragraph] = match spelled {
            Some(text) => {
                paragraphs_owned = vec![Self::spelled(
                    text,
                    table.paragraphs[r_idx][c_idx][0].origin.clone(),
                )];
                &paragraphs_owned
            }
            None => &table.paragraphs[r_idx][c_idx],
        };
        let indent = if column == 1 {
            table
                .indents
                .as_ref()
                .and_then(|indents| indents.get(r_idx).copied())
                .filter(|&steps| steps > 0)
                .and_then(|steps| {
                    table_style.and_then(|ts| ts.indent).map(|step| {
                        Resolved::new(
                            step * steps as f64,
                            table_style.unwrap().origins.get("indent").cloned(),
                        )
                    })
                })
        } else {
            None
        };
        let trace = table.view.as_deref().and_then(|view| {
            let (line, book_column) = table
                .sources
                .as_ref()?
                .get(r_idx)?
                .get(c_idx)?
                .as_ref()?;
            let sep = view.find("::")?;
            Some(TracePayload {
                book: view[..sep].to_string(),
                line: line.clone(),
                column: book_column.clone(),
            })
        });
        let box_style = cell_level
            .and_then(|c| c.formatting.style.as_deref())
            .or_else(|| own.and_then(|o| o.formatting.style.as_deref()));

        SceneCell {
            row,
            column,
            rows: merge.map(|m| m.rows).unwrap_or(1),
            columns: merge.map(|m| m.columns).unwrap_or(1),
            trace,
            properties: properties.into_index_map(),
            paragraphs: paragraphs
                .iter()
                .map(|paragraph| {
                    self.build_paragraph(
                        paragraph,
                        |level| Self::leveled(&layers, level),
                        box_style,
                        indent.clone(),
                    )
                })
                .collect(),
        }
    }

    fn spelled(text: String, origin: Origin) -> Paragraph {
        Paragraph {
            runs: vec![Run {
                text,
                origin: origin.clone(),
                ..Default::default()
            }],
            origin,
            ..Default::default()
        }
    }

    /// The row's own row style, or `header` in a header row when the table style has one.
    fn row_style(
        table: &Table,
        table_style: Option<&TableStyle>,
        row: i32,
    ) -> Option<Resolved> {
        if let Some(own) = table.rows.get(&row) {
            if let Some(name) = &own.formatting.style {
                return Some(Resolved::new(
                    name.clone(),
                    own.formatting.origins.get("style").cloned(),
                ));
            }
        }
        if row <= table.header_rows {
            if let Some(header) = table_style.and_then(|ts| ts.rows.get("header")) {
                return Some(Resolved::new("header", Some(header.origin.clone())));
            }
        }
        None
    }

    /// A cell's layers with a bullet level's properties over the base text.
    fn leveled<'b>(layers: &[&'b TextProperties], level: Option<&'b Level>) -> Vec<&'b TextProperties> {
        match level {
            None => layers.to_vec(),
            Some(lvl) => {
                let mut out = Vec::with_capacity(layers.len() + 1);
                out.push(layers[0]);
                out.push(&lvl.properties);
                out.extend_from_slice(&layers[1..]);
                out
            }
        }
    }

    /// Layers the theme's `chart` base, the chart's style, and the chart. Text nothing sets comes from
    /// the base text; what a chart of this type doesn't draw is left out.
    fn chart_properties(&self, properties: &mut SlotMap, chart: &Chart) {
        properties.insert(
            "type".to_string(),
            Resolved::new(
                chart.chart_type.clone(),
                chart.origins.get("type").cloned(),
            ),
        );
        for key in ["style", "data", "series_in"] {
            if let Some(origin) = chart.origins.get(key) {
                let value = match key {
                    "style" => SceneValue::String(chart.style.clone().unwrap()),
                    "data" => SceneValue::String(chart.source()),
                    _ => SceneValue::String(chart.series_in.clone()),
                };
                properties.insert(key.to_string(), Resolved::new(value, Some(origin.clone())));
            }
        }
        if chart.chart_type == "waterfall" {
            properties.insert(
                "totals".to_string(),
                Resolved::new(chart.totals.clone(), chart.origins.get("totals").cloned()),
            );
        }

        if let Some(font) = &self.styles.text.font {
            properties.insert(
                "text.font".to_string(),
                Resolved::new(font.clone(), self.styles.text.origins.get("font").cloned()),
            );
        }
        if let Some(size) = self.styles.text.size {
            properties.insert(
                "text.size".to_string(),
                Resolved::new(size, self.styles.text.origins.get("size").cloned()),
            );
        }
        if let Some(color) = &self.styles.text.color {
            properties.insert(
                "text.color".to_string(),
                Resolved::new(
                    color.clone(),
                    self.styles.text.origins.get("color").cloned(),
                ),
            );
        }

        for level in ChartProperties::levels(self.styles, chart) {
            for key in ChartProperties::KEYS {
                if let Some(value) = level.get(key) {
                    properties.insert(
                        key.to_string(),
                        Resolved::new(value, level.origins.get(key).cloned()),
                    );
                }
            }
        }

        let family = chart.family();
        let pie = family == "pie";
        let bars = family == "column" || family == "bar";
        if !pie {
            properties.try_add("value_axis.visible", Resolved::new(true, None));
            properties.try_add("category_axis.visible", Resolved::new(true, None));
            properties.try_add("category_axis.labels", Resolved::new(true, None));
        } else {
            let axis_keys = properties.keys_matching(|k| k.contains("axis."));
            for key in axis_keys {
                properties.remove(&key);
            }
        }
        if bars {
            properties.try_add("gap_width", Resolved::new(150.0, None));
            if chart.chart_type == "waterfall" {
                properties.remove("overlap");
            } else if chart.grouping() == "clustered" {
                properties.try_add("overlap", Resolved::new(0.0, None));
            } else {
                properties.insert("overlap".to_string(), Resolved::new(100.0, None));
            }
        } else {
            properties.remove("gap_width");
            properties.remove("overlap");
        }
        if pie {
            properties.try_add("first_slice_angle", Resolved::new(0.0, None));
        } else {
            properties.remove("first_slice_angle");
        }
        if chart.chart_type == "waterfall" {
            properties.try_add("connector_lines", Resolved::new(true, None));
        } else {
            properties.remove("connector_lines");
        }
        properties.try_add(
            "series_colors",
            Resolved::new(
                THEME_COLORS[4..10]
                    .iter()
                    .map(|name| Color::theme(*name))
                    .collect::<Vec<_>>(),
                None,
            ),
        );
        for (name, options) in &chart.series_options {
            Self::series_properties(properties, chart, name, options);
        }
        if chart.series_options.values().any(|o| o.axis.is_some()) {
            properties.try_add("secondary_axis.visible", Resolved::new(true, None));
        } else {
            let sec_keys = properties.keys_matching(|k| k.starts_with("secondary_axis."));
            for key in sec_keys {
                properties.remove(&key);
            }
        }
        if family == "line"
            || chart
                .series_options
                .values()
                .any(|o| o.series_type.as_deref() == Some("line"))
        {
            Self::marker_defaults(properties, "");
        } else {
            let marker_keys = properties.keys_matching(|k| k.starts_with("markers."));
            for key in marker_keys {
                properties.remove(&key);
            }
        }
        if properties
            .get("data_labels.show")
            .and_then(|r| r.value.as_str())
            .is_some_and(|show| show != "none")
        {
            properties.try_add(
                "data_labels.position",
                Resolved::new(Self::default_label_position(chart), None),
            );
        } else {
            properties.remove("data_labels.position");
            properties.remove("data_labels.format");
            properties.remove("data_labels.color");
        }
        for (axis, secondary) in [("value_axis", false), ("secondary_axis", true)] {
            if properties.contains_key(&format!("{axis}.visible")) {
                Self::scale_axis(properties, chart, axis, secondary);
            }
        }
    }

    /// Fills the ends and step of an axis that its files leave out with `AxisScale`'s.
    fn scale_axis(
        properties: &mut SlotMap,
        chart: &Chart,
        axis: &str,
        secondary: bool,
    ) {
        let fixed = |key: &str| -> Option<f64> {
            properties
                .get(&format!("{axis}.{key}"))
                .and_then(|r| r.value.as_f64())
        };
        let scale = AxisScale::of(chart, secondary, fixed("min"), fixed("max"), fixed("step"));
        properties.try_add(&format!("{axis}.min"), Resolved::new(scale.min, None));
        properties.try_add(&format!("{axis}.max"), Resolved::new(scale.max, None));
        properties.try_add(&format!("{axis}.step"), Resolved::new(scale.step, None));
    }

    /// A series' own keys under `series.{name}.`, its labels layered over the chart's. A series drawn
    /// otherwise than the chart's type doesn't take the chart's label position, and a total shows its value without
    /// being asked, past its stack's end and in the text's color, since the chart's label color is for inside the bars.
    fn series_properties(
        properties: &mut SlotMap,
        chart: &Chart,
        name: &str,
        options: &ChartSeriesOptions,
    ) {
        let prefix = format!("series.{name}.");
        let drawn = options.series_type.as_deref().unwrap_or(chart.family());
        if let Some(series_type) = &options.series_type {
            properties.insert(
                format!("{prefix}type"),
                Resolved::new(
                    series_type.clone(),
                    options.origins.get("type").cloned(),
                ),
            );
        }
        if let Some(axis) = &options.axis {
            properties.insert(
                format!("{prefix}axis"),
                Resolved::new(axis.clone(), options.origins.get("axis").cloned()),
            );
        }
        if let Some(dash) = &options.dash {
            properties.insert(
                format!("{prefix}dash"),
                Resolved::new(dash.clone(), options.origins.get("dash").cloned()),
            );
        }
        if let Some(outline) = &options.outline {
            Self::outline(properties, &format!("{prefix}outline"), outline, None);
        }

        let own = &options.data_labels;
        let label_entries: [(&str, Option<SceneValue>); 5] = [
            ("show", own.show.as_ref().map(|s| SceneValue::String(s.clone()))),
            ("format", own.format.as_ref().map(|s| SceneValue::String(s.clone()))),
            ("position", own.position.as_ref().map(|s| SceneValue::String(s.clone()))),
            ("color", own.color.as_ref().map(|c| SceneValue::Color(c.clone()))),
            ("bold", own.bold.map(SceneValue::Bool)),
        ];
        for (key, value) in &label_entries {
            let label_key = format!("data_labels.{key}");
            let inherits = match *key {
                "show" | "color" => drawn != "total",
                "position" => drawn == chart.family(),
                _ => true,
            };
            if let Some(val) = value {
                properties.insert(
                    format!("{prefix}{label_key}"),
                    Resolved::new(val.clone(), options.origins.get(&label_key).cloned()),
                );
            } else if inherits {
                if let Some(inherited) = properties.get(&label_key).cloned() {
                    properties.insert(format!("{prefix}{label_key}"), inherited);
                }
            }
        }
        if drawn == "total" {
            properties.try_add(
                &format!("{prefix}data_labels.show"),
                Resolved::new("value", None),
            );
        }

        // A point's labels layer over its series' as written, so one point shown on a series shown none takes the
        // position and color the series would.
        let label_keys = ["show", "format", "position", "color", "bold"];
        let mut written: IndexMap<&str, Resolved> = IndexMap::new();
        for key in label_keys {
            if let Some(val) = properties.get(&format!("{prefix}data_labels.{key}")) {
                written.insert(key, val.clone());
            }
        }
        let default_position = match drawn {
            "line" => "above",
            "total" => "outside",
            _ => Self::default_label_position(chart),
        };
        Self::label_defaults(properties, &prefix, &label_keys, default_position);

        for (category, point) in &options.points {
            let point_key = format!("points.{category}.");
            let point_entries: [(&str, Option<SceneValue>); 4] = [
                ("color", point.color.as_ref().map(|c| SceneValue::Color(c.clone()))),
                (
                    "markers.shape",
                    point.markers.shape.as_ref().map(|s| SceneValue::String(s.clone())),
                ),
                ("markers.size", point.markers.size.map(SceneValue::Number)),
                (
                    "markers.fill",
                    point.markers.fill.as_ref().map(|c| SceneValue::Color(c.clone())),
                ),
            ];
            for (key, value) in point_entries {
                if let Some(val) = value {
                    let origin_key = format!("{point_key}{key}");
                    properties.insert(
                        format!("{prefix}{origin_key}"),
                        Resolved::new(val, options.origins.get(&origin_key).cloned()),
                    );
                }
            }
            if let Some(point_outline) = &point.outline {
                let over = options.outline.as_ref().map(|_| format!("{prefix}outline"));
                Self::outline(
                    properties,
                    &format!("{prefix}{point_key}outline"),
                    point_outline,
                    over.as_deref(),
                );
            }
            let labels = &point.data_labels;
            let point_labels: [(&str, Option<SceneValue>); 5] = [
                ("show", labels.show.as_ref().map(|s| SceneValue::String(s.clone()))),
                ("format", labels.format.as_ref().map(|s| SceneValue::String(s.clone()))),
                ("position", labels.position.as_ref().map(|s| SceneValue::String(s.clone()))),
                ("color", labels.color.as_ref().map(|c| SceneValue::Color(c.clone()))),
                ("bold", labels.bold.map(SceneValue::Bool)),
            ];
            if point_labels.iter().all(|(_, v)| v.is_none()) {
                continue;
            }
            let label_prefix = format!("{prefix}{point_key}");
            for (key, value) in point_labels {
                let label_key = format!("data_labels.{key}");
                if let Some(val) = value {
                    let origin_key = format!("{point_key}{label_key}");
                    properties.insert(
                        format!("{label_prefix}{label_key}"),
                        Resolved::new(val, options.origins.get(&origin_key).cloned()),
                    );
                } else if let Some(inherited) = written.get(key) {
                    properties.insert(format!("{label_prefix}{label_key}"), inherited.clone());
                }
            }
            properties.try_add(
                &format!("{label_prefix}data_labels.show"),
                Resolved::new("none", None),
            );
            Self::label_defaults(properties, &label_prefix, &label_keys, default_position);
        }

        if drawn != "line" {
            return;
        }
        let markers = &options.markers;
        let marker_entries: [(&str, Option<SceneValue>); 3] = [
            ("shape", markers.shape.as_ref().map(|s| SceneValue::String(s.clone()))),
            ("size", markers.size.map(SceneValue::Number)),
            ("fill", markers.fill.as_ref().map(|c| SceneValue::Color(c.clone()))),
        ];
        for (key, value) in marker_entries {
            let marker_key = format!("markers.{key}");
            if let Some(val) = value {
                properties.insert(
                    format!("{prefix}{marker_key}"),
                    Resolved::new(val, options.origins.get(&marker_key).cloned()),
                );
            } else if let Some(inherited) = properties.get(&marker_key).cloned() {
                properties.insert(format!("{prefix}{marker_key}"), inherited);
            }
        }
        Self::marker_defaults(properties, &prefix);
    }

    /// An outline's keys under `key`, a point's over its series' at `over` key by key. An outline is the
    /// chart's text color and PowerPoint's 0.75 points unless it says otherwise, since the series' own color
    /// would vanish against its fill, and a hollow column has none.
    fn outline(
        properties: &mut SlotMap,
        key: &str,
        outline: &Stroke,
        over: Option<&str>,
    ) {
        if outline.none == Some(true) {
            properties.insert(
                key.to_string(),
                Resolved::new("none", outline.origins.get("none").cloned()),
            );
            return;
        }
        let entries: [(&str, Option<SceneValue>); 3] = [
            ("color", outline.color.as_ref().map(|c| SceneValue::Color(c.clone()))),
            ("width", outline.width.map(SceneValue::Number)),
            ("dash", outline.dash.as_ref().map(|s| SceneValue::String(s.clone()))),
        ];
        for (name, value) in entries {
            if let Some(val) = value {
                properties.insert(
                    format!("{key}.{name}"),
                    Resolved::new(val, outline.origins.get(name).cloned()),
                );
            } else if let Some(over_prefix) = over {
                if let Some(inherited) = properties.get(&format!("{over_prefix}.{name}")).cloned() {
                    properties.insert(format!("{key}.{name}"), inherited);
                }
            }
        }
        if let Some(text_color) = properties.get("text.color").cloned() {
            properties.try_add(&format!("{key}.color"), text_color);
        }
        properties.try_add(&format!("{key}.width"), Resolved::new(0.75, None));
    }

    /// Shown labels take the position their series draws them at unless something places them; hidden ones
    /// keep only `show`.
    fn label_defaults(
        properties: &mut SlotMap,
        prefix: &str,
        keys: &[&str],
        position: &str,
    ) {
        if properties
            .get(&format!("{prefix}data_labels.show"))
            .and_then(|r| r.value.as_str())
            .is_some_and(|show| show != "none")
        {
            properties.try_add(
                &format!("{prefix}data_labels.position"),
                Resolved::new(position, None),
            );
            return;
        }
        for key in keys {
            if *key != "show" {
                properties.remove(&format!("{prefix}data_labels.{key}"));
            }
        }
    }

    /// A line has no markers until something gives them a shape, and then they're PowerPoint's 5 points.
    fn marker_defaults(properties: &mut SlotMap, prefix: &str) {
        properties.try_add(&format!("{prefix}markers.shape"), Resolved::new("none", None));
        if properties
            .get(&format!("{prefix}markers.shape"))
            .and_then(|r| r.value.as_str())
            == Some("none")
        {
            properties.remove(&format!("{prefix}markers.size"));
            properties.remove(&format!("{prefix}markers.fill"));
        } else {
            properties.try_add(
                &format!("{prefix}markers.size"),
                Resolved::new(SceneBuilder::DEFAULT_MARKER_SIZE, None),
            );
        }
    }

    fn default_label_position(chart: &Chart) -> &'static str {
        Chart::default_label_position(Chart::label_position_group(&chart.chart_type))
            .unwrap_or("center")
    }

    /// The text layers of a box: the base, `shape_text` in a shape, the bullet level when there is one,
    /// the box's style, and its one-offs.
    fn box_layers<'b>(
        &'b self,
        element: &'b Element,
        level: Option<&'b Level>,
    ) -> Vec<&'b TextProperties> {
        let mut layers = vec![&self.styles.text];
        if element.kind == "shape" {
            layers.push(&self.styles.shape_text);
        }
        if let Some(lvl) = level {
            layers.push(&lvl.properties);
        }
        if let Some(style) = &element.style {
            layers.push(&self.styles.styles[style]);
        }
        layers.push(&element.properties);
        layers
    }

    fn paragraph_for_element(&self, element: &Element, paragraph: &Paragraph) -> SceneParagraph {
        self.build_paragraph(
            paragraph,
            |level| self.box_layers(element, level),
            element.style.as_deref(),
            None,
        )
    }

    /// `indent` sets an unbulleted paragraph's indent, as a view row's does its label.
    fn build_paragraph<'b, F>(
        &'b self,
        paragraph: &Paragraph,
        box_layers: F,
        box_style: Option<&str>,
        mut indent: Option<Resolved>,
    ) -> SceneParagraph
    where
        F: FnOnce(Option<&'b Level>) -> Vec<&'b TextProperties>,
    {
        let level = if paragraph.level == 0 {
            None
        } else {
            Some(&self.styles.levels[&paragraph.level])
        };
        let mut layers = box_layers(level);
        if let Some(style) = &paragraph.style {
            layers.push(&self.styles.styles[style]);
        }
        let mut properties = SlotMap::new();
        Self::apply(&mut properties, &layers, &PARAGRAPH_KEYS);

        let mut bullet: Option<Resolved> = None;
        let mut bullet_color: Option<Resolved> = None;
        let mut bullet_size: Option<Resolved> = None;
        let mut hanging: Option<Resolved> = indent
            .as_ref()
            .map(|ind| Resolved::new(0.0, ind.origin.clone()));

        if level.is_some() {
            let named = [box_style, paragraph.style.as_deref()];
            let key_lookup = |number: i32,
                              key: &str,
                              extract: fn(&Level) -> Option<SceneValue>|
             -> Option<Resolved> {
                let mut found = None;
                for layer in self.level_layers(number, &named) {
                    if let Some(set) = extract(layer) {
                        found = Some(Resolved::new(set, layer.origins.get(key).cloned()));
                    }
                }
                found
            };

            let character = key_lookup(paragraph.level, "bullet", |layer| {
                layer.bullet.as_ref().map(|b| SceneValue::String(b.clone()))
            });
            bullet = if let Some(number) = paragraph.number {
                Some(Resolved::new(
                    format!("{number}."),
                    Some(paragraph.origin.clone()),
                ))
            } else {
                character.filter(|c| c.value.as_str() != Some("none"))
            };
            bullet_color = key_lookup(paragraph.level, "bullet_color", |layer| {
                layer
                    .bullet_color
                    .as_ref()
                    .map(|c| SceneValue::Color(c.clone()))
            });
            bullet_size = key_lookup(paragraph.level, "bullet_size", |layer| {
                layer.bullet_size.map(SceneValue::Number)
            });
            indent = Some(
                key_lookup(paragraph.level, "indent", |layer| {
                    layer.indent.map(SceneValue::Number)
                })
                .unwrap_or_else(|| Resolved::new(0.0, None)),
            );
            hanging = key_lookup(paragraph.level, "hanging", |layer| {
                layer.hanging.map(SceneValue::Number)
            });
            if hanging.is_none() {
                let previous = if paragraph.level == 1 {
                    0.0
                } else {
                    key_lookup(paragraph.level - 1, "indent", |layer| {
                        layer.indent.map(SceneValue::Number)
                    })
                    .and_then(|r| r.value.as_f64())
                    .unwrap_or(0.0)
                };
                let indent_ref = indent.as_ref().unwrap();
                let current = indent_ref.value.as_f64().unwrap_or(0.0);
                hanging = Some(Resolved::new(
                    (current - previous).max(0.0),
                    indent_ref.origin.clone(),
                ));
            }
        }

        let style_aligns = paragraph
            .style
            .as_deref()
            .and_then(|s| self.styles.styles.get(s))
            .is_some_and(|st| st.align.is_some());
        let props_map = properties.into_index_map();
        let runs = paragraph
            .runs
            .iter()
            .map(|run| self.run(run, &props_map))
            .collect();

        SceneParagraph {
            level: paragraph.level,
            bullet,
            bullet_color,
            bullet_size,
            indent,
            hanging,
            style: paragraph.style.clone(),
            style_aligns,
            origin: paragraph.origin.clone(),
            properties: props_map,
            runs,
        }
    }

    /// The theme's level, then the box's style's, then the paragraph's style's, for the styles that set one.
    fn level_layers(&self, number: i32, named: &[Option<&str>; 2]) -> Vec<&Level> {
        let mut out = vec![&self.styles.levels[&number]];
        for style in named.iter().flatten() {
            if let Some(own) = self
                .styles
                .style_levels
                .get(*style)
                .and_then(|levels| levels.get(&number))
            {
                out.push(own);
            }
        }
        out
    }

    fn run(&self, run: &Run, paragraph: &IndexMap<String, Resolved>) -> SceneRun {
        let mut properties = SlotMap::new();
        for key in TextProperties::CHARACTER {
            if let Some(value) = paragraph.get(key) {
                properties.insert(key.to_string(), value.clone());
            }
        }
        if run.link.is_some() {
            let hyperlink = self
                .presentation
                .theme
                .origins
                .get("colors.hyperlink")
                .cloned();
            properties.insert(
                "color".to_string(),
                Resolved::new(Color::theme("hyperlink"), hyperlink.clone()),
            );
            properties.insert("underline".to_string(), Resolved::new(true, hyperlink));
        }
        if let Some(styles) = &run.styles {
            for style in styles {
                Self::apply(
                    &mut properties,
                    &[&self.styles.styles[style]],
                    &TextProperties::CHARACTER,
                );
            }
        }
        if let Some(run_props) = &run.properties {
            Self::apply(&mut properties, &[run_props], &TextProperties::CHARACTER);
        }
        if run.bold == Some(true) {
            properties.insert(
                "bold".to_string(),
                Resolved::new(true, Some(run.origin.at("**"))),
            );
        }
        if run.italic == Some(true) {
            properties.insert(
                "italic".to_string(),
                Resolved::new(true, Some(run.origin.at("*"))),
            );
        }

        let mut text = run.text.clone();
        let mut origin = run.origin.clone();
        if let Some(field) = &run.field {
            let (resolved_text, field_origin) = self.field_value(field);
            text = resolved_text;
            if let Some(fo) = field_origin {
                origin = fo;
            }
        }

        SceneRun {
            text,
            field: run.field.clone(),
            link: run.link.clone(),
            styles: run.styles.clone(),
            origin,
            properties: properties.into_index_map(),
        }
    }

    fn field_value(&self, name: &str) -> (String, Option<Origin>) {
        match name {
            "slide" => (self.slide.number.to_string(), None),
            "section" => {
                let origin = self
                    .presentation
                    .sections
                    .iter()
                    .find(|section| section.slides.contains(&self.slide.id))
                    .and_then(|section| section.origin.clone())
                    .unwrap_or_else(|| self.presentation.origin.clone());
                (
                    self.slide.section.clone().unwrap_or_default(),
                    Some(origin),
                )
            }
            _ => {
                if let Some(value) = self.presentation.references.get(name) {
                    (value.text.clone(), Some(value.origin.clone()))
                } else {
                    let field = &self.presentation.fields[name];
                    (field.value.clone(), Some(field.origin.clone()))
                }
            }
        }
    }

    fn apply(target: &mut SlotMap, layers: &[&TextProperties], keys: &[&str]) {
        for layer in layers {
            for key in keys {
                if let Some(value) = layer.get(key) {
                    target.insert(
                        (*key).to_string(),
                        Resolved::new(value, layer.origins.get(*key).cloned()),
                    );
                }
            }
        }
    }

    fn fill(
        properties: &mut SlotMap,
        element: &Element,
        fallback: Option<&Color>,
        origin: Option<Origin>,
    ) {
        if let Some(fill) = &element.fill {
            properties.insert(
                "fill".to_string(),
                Resolved::new(fill.clone(), element.origins.get("fill").cloned()),
            );
        } else if let Some(fb) = fallback {
            properties.insert("fill".to_string(), Resolved::new(fb.clone(), origin));
        }
    }

    /// Merges a stroke key by key over the base, so `stroke: { color: accent1 }` keeps the base width.
    fn strokes(properties: &mut SlotMap, key: &str, layers: &[Option<&Stroke>]) {
        for stroke in layers.iter().flatten() {
            if stroke.none == Some(true) {
                properties.remove(&format!("{key}.color"));
                properties.remove(&format!("{key}.width"));
                properties.remove(&format!("{key}.dash"));
                properties.insert(
                    key.to_string(),
                    Resolved::new("none", stroke.origins.get("none").cloned()),
                );
                continue;
            }
            properties.remove(key);
            if let Some(color) = &stroke.color {
                properties.insert(
                    format!("{key}.color"),
                    Resolved::new(color.clone(), stroke.origins.get("color").cloned()),
                );
            }
            if let Some(width) = stroke.width {
                properties.insert(
                    format!("{key}.width"),
                    Resolved::new(width, stroke.origins.get("width").cloned()),
                );
            }
            if let Some(dash) = &stroke.dash {
                properties.insert(
                    format!("{key}.dash"),
                    Resolved::new(dash.clone(), stroke.origins.get("dash").cloned()),
                );
            }
        }
    }

    /// Merges a shadow key by key over the base, as `strokes` does a stroke.
    fn shadows(properties: &mut SlotMap, layers: &[Option<&Shadow>]) {
        for shadow in layers.iter().flatten() {
            if shadow.none == Some(true) {
                let shadow_keys = properties.keys_matching(|k| k.starts_with("shadow."));
                for key in shadow_keys {
                    properties.remove(&key);
                }
                properties.insert(
                    "shadow".to_string(),
                    Resolved::new("none", shadow.origins.get("none").cloned()),
                );
                continue;
            }
            properties.remove("shadow");
            let entries: [(&str, Option<SceneValue>); 5] = [
                ("color", shadow.color.as_ref().map(|c| SceneValue::Color(c.clone()))),
                ("opacity", shadow.opacity.map(SceneValue::Number)),
                ("blur", shadow.blur.map(SceneValue::Number)),
                ("distance", shadow.distance.map(SceneValue::Number)),
                ("angle", shadow.angle.map(SceneValue::Number)),
            ];
            for (key, value) in entries {
                if let Some(val) = value {
                    properties.insert(
                        format!("shadow.{key}"),
                        Resolved::new(val, shadow.origins.get(key).cloned()),
                    );
                }
            }
        }
    }

    fn default_direction(shape: &str) -> Resolved {
        let dir = if shape == "triangle" || shape == "right_triangle" {
            "up"
        } else {
            "right"
        };
        Resolved::new(dir, None)
    }
}

/// Mirrors .NET `Dictionary<string, Resolved>` slot allocation and LIFO `freeList` reuse
/// so properties keep the order the recorded outputs hold, even after `Remove` + `Insert`.
struct SlotMap {
    entries: Vec<Option<(String, Resolved)>>,
    index: HashMap<String, usize>,
    free_list: Vec<usize>,
}

impl SlotMap {
    fn new() -> Self {
        Self {
            entries: Vec::new(),
            index: HashMap::new(),
            free_list: Vec::new(),
        }
    }

    fn insert(&mut self, key: String, value: Resolved) {
        if let Some(&slot) = self.index.get(&key) {
            self.entries[slot] = Some((key, value));
        } else if let Some(slot) = self.free_list.pop() {
            self.entries[slot] = Some((key.clone(), value));
            self.index.insert(key, slot);
        } else {
            let slot = self.entries.len();
            self.entries.push(Some((key.clone(), value)));
            self.index.insert(key, slot);
        }
    }

    fn try_add(&mut self, key: &str, value: Resolved) {
        if !self.index.contains_key(key) {
            self.insert(key.to_string(), value);
        }
    }

    fn remove(&mut self, key: &str) {
        if let Some(slot) = self.index.remove(key) {
            self.entries[slot] = None;
            self.free_list.push(slot);
        }
    }

    fn get(&self, key: &str) -> Option<&Resolved> {
        self.index
            .get(key)
            .and_then(|&slot| self.entries[slot].as_ref().map(|(_, v)| v))
    }

    fn contains_key(&self, key: &str) -> bool {
        self.index.contains_key(key)
    }

    fn keys_matching(&self, pred: impl Fn(&str) -> bool) -> Vec<String> {
        self.entries
            .iter()
            .flatten()
            .filter(|(k, _)| pred(k))
            .map(|(k, _)| k.clone())
            .collect()
    }

    fn into_index_map(self) -> IndexMap<String, Resolved> {
        let mut map = IndexMap::with_capacity(self.index.len());
        for (k, v) in self.entries.into_iter().flatten() {
            map.insert(k, v);
        }
        map
    }
}

fn row_style_is_none(properties: &SlotMap) -> bool {
    !properties.contains_key("row_style")
}
