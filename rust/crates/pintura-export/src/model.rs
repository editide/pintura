use std::path::Path;

use indexmap::IndexMap;
use pintura_model::{
    Chart, ChartSeries, Color, Element, Layout, Level, NumberFormat, Placeholder, Presentation, PropertyLayer, Slide,
    TextProperties, Theme, relative_path,
};
use pintura_scene::{Resolved, SceneBuilder, SceneItem, SceneParagraph, SceneRun, SceneTable, SceneValue};
use serde::Serialize;

pub type ExportProperties = IndexMap<String, ExportValue>;

/// The presentation as the exporter reads it: the theme and each layout defined once, and each slide with only what it
/// owns. Properties are resolved through the style ladder, but colors and fonts stay theme references. Pictures are
/// paths relative to the presentation folder.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportDeck {
    pub name: String,
    #[serde(with = "pintura_model::json::vec_f64")]
    pub size: Vec<f64>,
    pub theme: ExportTheme,
    pub layouts: Vec<ExportLayout>,
    pub slides: Vec<ExportSlide>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportTheme {
    pub name: String,
    pub colors: IndexMap<String, String>,
    pub fonts: IndexMap<String, String>,
    pub background: ExportColor,
    pub text: ExportProperties,
    pub levels: IndexMap<i32, ExportLevel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<ExportItem>,
    pub placeholders: Vec<ExportItem>,
    pub formats: IndexMap<String, ExportFormat>,
    pub areas: IndexMap<String, ExportRect>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(transparent)]
pub struct ExportRect(#[serde(with = "pintura_model::json::vec_f64")] pub Vec<f64>);

/// A named number format, with its `negative_style` resolved to the color that style sets.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportFormat {
    #[serde(skip_serializing_if = "Option::is_none", with = "pintura_model::json::opt_f64")]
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
    pub negative_color: Option<ExportColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportLevel {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bullet: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bullet_color: Option<ExportColor>,
    #[serde(skip_serializing_if = "Option::is_none", with = "pintura_model::json::opt_f64")]
    pub bullet_size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none", with = "pintura_model::json::opt_f64")]
    pub indent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none", with = "pintura_model::json::opt_f64")]
    pub hanging: Option<f64>,
    pub properties: ExportProperties,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportLayout {
    pub id: String,
    pub name: String,
    /// `None` inherits the theme's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<ExportColor>,
    pub title_removed: bool,
    /// `None` with `title_removed` false inherits the theme's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<ExportItem>,
    pub placeholders: Vec<ExportItem>,
    pub elements: Vec<ExportItem>,
    /// The theme's, with the layout's over them.
    pub areas: IndexMap<String, ExportRect>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportSlide {
    pub id: String,
    pub number: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    pub layout: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<ExportItem>>,
    /// The layout's elements the slide leaves out.
    pub hide: Vec<String>,
    /// `None` inherits the layout's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<ExportColor>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportItem {
    pub id: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub properties: ExportProperties,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paragraphs: Option<Vec<ExportParagraph>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportParagraph {
    pub level: i32,
    /// The paragraph's own style, so an import can name the style it finds again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bullet: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bullet_color: Option<ExportColor>,
    #[serde(skip_serializing_if = "Option::is_none", with = "pintura_model::json::opt_f64")]
    pub bullet_size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none", with = "pintura_model::json::opt_f64")]
    pub indent: Option<f64>,
    #[serde(with = "pintura_model::json::f64_or_int")]
    pub hanging: f64,
    pub properties: ExportProperties,
    pub runs: Vec<ExportRun>,
}

/// A table cell, or a merge from its first cell, numbered from 1, with its fill, borders, and text.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportCell {
    pub row: i32,
    pub column: i32,
    pub rows: i32,
    pub columns: i32,
    pub properties: ExportProperties,
    pub paragraphs: Vec<ExportParagraph>,
}

/// A chart series. One with keys of its own carries its labels and markers resolved, as the chart's `data_labels.` and
/// `markers.` keys; otherwise it takes the chart's.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportSeries {
    pub name: String,
    #[serde(with = "pintura_model::json::vec_opt_f64")]
    pub values: Vec<Option<f64>>,
    /// The chart's family, `line` over columns, or a stack's `total`.
    #[serde(rename = "type")]
    pub series_type: String,
    pub secondary: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<ExportProperties>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub markers: Option<ExportProperties>,
    /// Single points' own colors and outlines, as `points.{category}.color` and `points.{category}.outline.`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub points: Option<ExportProperties>,
    /// A dashed line's `dash` or `dot`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dash: Option<String>,
    /// A column's or bar's resolved `outline.` keys.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline: Option<ExportProperties>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportRun {
    /// Empty in the theme and layouts for the `slide` and `section` fields, which only a slide can fill.
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// The run's span's, so an import can name the styles it finds again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub styles: Option<Vec<String>>,
    pub properties: ExportProperties,
}

/// A theme color, with its step, or a fixed hex. Named colors resolve to what they name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportColor {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hex: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lighter: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub darker: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub none: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ExportFont {
    /// `heading` or `body`.
    Theme(String),
    /// A literal family.
    Family(String),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ExportValue {
    String(String),
    Number(#[serde(with = "pintura_model::json::f64_or_int")] f64),
    Integer(i32),
    Bool(bool),
    Color(ExportColor),
    Colors(Vec<ExportColor>),
    Font(ExportFont),
    Numbers(#[serde(with = "pintura_model::json::vec_f64")] Vec<f64>),
    Heights(#[serde(with = "pintura_model::json::vec_opt_f64")] Vec<Option<f64>>),
    Strings(Vec<String>),
    Series(Vec<ExportSeries>),
    Cells(Vec<ExportCell>),
}

pub struct ExportBuilder<'a> {
    presentation: &'a Presentation,
    theme: &'a Theme,
}

impl<'a> ExportBuilder<'a> {
    pub fn build(presentation: &'a Presentation) -> Result<ExportDeck, String> {
        let builder = Self { presentation, theme: &presentation.theme };
        let theme = builder.theme;
        let any_layout = theme.layouts.keys().next().ok_or("the theme has no layouts to export")?;
        Ok(ExportDeck {
            name: presentation.name.clone(),
            size: presentation.size.clone(),
            theme: builder.export_theme(any_layout),
            layouts: theme.layouts.values().map(|layout| builder.layout(layout)).collect(),
            slides: presentation.slides.iter().map(|slide| builder.slide(slide)).collect(),
        })
    }

    fn export_theme(&self, any_layout: &str) -> ExportTheme {
        let theme = self.theme;
        let styles = &theme.styles;
        ExportTheme {
            name: theme.name.clone(),
            colors: theme.colors.clone(),
            fonts: theme.fonts.clone(),
            background: self.color(&theme.background),
            text: self.text_properties(&styles.text),
            levels: styles.levels.iter().map(|(number, level)| (*number, self.level(level))).collect(),
            title: theme.title.as_ref().map(|title| self.placeholder(any_layout, "title", "title", &[Some(title)])),
            placeholders: theme
                .placeholders
                .iter()
                .map(|(name, placeholder)| self.placeholder(any_layout, name, "placeholder", &[Some(placeholder)]))
                .collect(),
            formats: styles.formats.iter().map(|(name, format)| (name.clone(), self.format(format))).collect(),
            areas: theme.areas.iter().map(|(name, area)| (name.clone(), ExportRect(area.rect.clone()))).collect(),
        }
    }

    fn layout(&self, layout: &Layout) -> ExportLayout {
        let title = match &layout.title {
            Some(own) if !layout.title_removed => {
                Some(self.placeholder(&layout.id, "title", "title", &[self.theme.title.as_ref(), Some(own)]))
            }
            _ => None,
        };
        let placeholders = self
            .theme
            .placeholder_names(layout)
            .into_iter()
            .map(|name| {
                let (theme_level, layout_level) = self.theme.placeholder_levels(layout, name);
                self.placeholder(&layout.id, name, "placeholder", &[theme_level, layout_level])
            })
            .collect();
        ExportLayout {
            id: layout.id.clone(),
            name: layout.name.clone(),
            background: layout.background.as_ref().map(|color| self.color(color)),
            title_removed: layout.title_removed,
            title,
            placeholders,
            elements: layout.elements.iter().map(|element| self.element(&layout.id, element, "layout")).collect(),
            areas: self
                .theme
                .areas_of(layout)
                .into_iter()
                .map(|(name, area, _)| (name.to_string(), ExportRect(area.rect.clone())))
                .collect(),
        }
    }

    fn slide(&self, slide: &Slide) -> ExportSlide {
        let mut export = ExportSlide {
            id: slide.id.clone(),
            number: slide.number,
            section: slide.section.clone(),
            layout: slide.layout.clone(),
            error: None,
            items: None,
            hide: Vec::new(),
            background: None,
        };
        match SceneBuilder::build(self.presentation, slide) {
            Err(error) => export.error = Some(error.to_string()),
            Ok(scene) => {
                export.items = Some(
                    scene.items.iter().filter(|item| item.owner == "slide").map(|item| self.item(item, "slide")).collect(),
                );
                export.hide = slide.hide.clone();
                export.background = slide.background.as_ref().map(|color| self.color(color));
            }
        }
        export
    }

    fn placeholder(&self, layout: &str, name: &str, role: &str, chain: &[Option<&Placeholder>]) -> ExportItem {
        self.item(&SceneBuilder::placeholder(self.presentation, layout, name, role, chain), "layout")
    }

    fn element(&self, layout: &str, element: &Element, owner: &str) -> ExportItem {
        self.item(&SceneBuilder::element(self.presentation, layout, element, owner), owner)
    }

    fn item(&self, item: &SceneItem, owner: &str) -> ExportItem {
        let mut properties = self.properties(&item.properties);
        if let Some(picture) = item.element.as_ref().and_then(|element| element.picture_path.as_deref()) {
            let relative = relative_path(Path::new(&self.presentation.root), Path::new(picture));
            properties.insert("picture".to_string(), ExportValue::String(relative));
        }
        if let Some(chart) = &item.chart {
            let series = chart.series.iter().map(|series| Self::series(chart, series, &properties)).collect();
            properties.retain(|key, _| !key.starts_with("series."));
            properties.insert("categories".to_string(), ExportValue::Strings(chart.categories.clone()));
            properties.insert("series".to_string(), ExportValue::Series(series));
        }
        if let Some(table) = &item.table {
            self.table(table, owner, &mut properties);
        }
        ExportItem {
            id: item.id.clone(),
            kind: item.kind.clone(),
            role: item.role.clone(),
            properties,
            paragraphs: item.paragraphs.as_ref().map(|paragraphs| self.paragraphs(paragraphs, owner)),
        }
    }

    fn table(&self, table: &SceneTable, owner: &str, properties: &mut ExportProperties) {
        let widths = table.widths.iter().filter_map(|width| width.value.as_f64()).collect();
        let heights = table.heights.iter().map(Self::number).collect();
        let cells = table
            .cells
            .iter()
            .map(|cell| ExportCell {
                row: cell.row,
                column: cell.column,
                rows: cell.rows,
                columns: cell.columns,
                properties: self.properties(&cell.properties),
                paragraphs: self.paragraphs(&cell.paragraphs, owner),
            })
            .collect();
        properties.insert("widths".to_string(), ExportValue::Numbers(widths));
        properties.insert("heights".to_string(), ExportValue::Heights(heights));
        properties.insert("cells".to_string(), ExportValue::Cells(cells));
    }

    fn series(chart: &Chart, series: &ChartSeries, properties: &ExportProperties) -> ExportSeries {
        let mut export = ExportSeries {
            name: series.name.clone(),
            values: series.values.clone(),
            series_type: chart.family().to_string(),
            secondary: false,
            labels: None,
            markers: None,
            points: None,
            dash: None,
            outline: None,
        };
        if !chart.series_options.contains_key(&series.name) {
            return export;
        }
        let prefix = format!("series.{}.", series.name);
        let own = |group: &str| -> ExportProperties {
            let start = format!("{prefix}{group}.");
            properties
                .iter()
                .filter(|(key, _)| key.starts_with(&start))
                .map(|(key, value)| (key[prefix.len()..].to_string(), value.clone()))
                .collect()
        };
        let text = |key: &str| match properties.get(&format!("{prefix}{key}")) {
            Some(ExportValue::String(text)) => Some(text.as_str()),
            _ => None,
        };
        if let Some(own_type) = text("type") {
            export.series_type = own_type.to_string();
        }
        export.secondary = text("axis") == Some("secondary");
        export.labels = Some(own("data_labels"));
        export.markers = Some(own("markers"));
        export.points = Some(own("points")).filter(|points| !points.is_empty());
        export.dash = text("dash").filter(|dash| *dash != "solid").map(str::to_string);
        export.outline = Some(own("outline")).filter(|outline| !outline.is_empty());
        export
    }

    fn level(&self, level: &Level) -> ExportLevel {
        ExportLevel {
            bullet: level.bullet.clone(),
            bullet_color: level.bullet_color.as_ref().map(|color| self.color(color)),
            bullet_size: level.bullet_size,
            indent: level.indent,
            hanging: level.hanging,
            properties: self.text_properties(&level.properties),
        }
    }

    fn paragraphs(&self, paragraphs: &[SceneParagraph], owner: &str) -> Vec<ExportParagraph> {
        paragraphs
            .iter()
            .map(|paragraph| {
                let bullet = paragraph.bullet.as_ref();
                ExportParagraph {
                    level: paragraph.level,
                    style: paragraph.style.clone(),
                    bullet: bullet.and_then(|bullet| bullet.value.as_str()).map(str::to_string),
                    bullet_color: bullet
                        .and(paragraph.bullet_color.as_ref())
                        .and_then(|color| color.value.as_color())
                        .map(|color| self.color(color)),
                    bullet_size: bullet.and(paragraph.bullet_size.as_ref()).and_then(|size| size.value.as_f64()),
                    indent: Self::number(&paragraph.indent),
                    hanging: Self::number(&paragraph.hanging).unwrap_or(0.0),
                    properties: self.properties(&paragraph.properties),
                    runs: paragraph.runs.iter().map(|run| self.run(run, owner)).collect(),
                }
            })
            .collect()
    }

    fn run(&self, run: &SceneRun, owner: &str) -> ExportRun {
        let unfilled = owner != "slide" && matches!(run.field.as_deref(), Some("slide" | "section"));
        ExportRun {
            text: if unfilled { String::new() } else { run.text.clone() },
            field: run.field.clone(),
            link: run.link.clone(),
            styles: run.styles.clone(),
            properties: self.properties(&run.properties),
        }
    }

    fn number(resolved: &Option<Resolved>) -> Option<f64> {
        resolved.as_ref().and_then(|resolved| resolved.value.as_f64())
    }

    fn properties(&self, properties: &IndexMap<String, Resolved>) -> ExportProperties {
        properties.iter().map(|(key, resolved)| (key.clone(), self.value(resolved.value.clone(), key))).collect()
    }

    fn text_properties(&self, properties: &TextProperties) -> ExportProperties {
        TextProperties::ALL
            .iter()
            .filter_map(|key| Some((key.to_string(), self.value(properties.get(key)?.into(), key))))
            .collect()
    }

    fn value(&self, value: SceneValue, key: &str) -> ExportValue {
        match value {
            SceneValue::Color(color) => ExportValue::Color(self.color(&color)),
            SceneValue::Colors(colors) => ExportValue::Colors(colors.iter().map(|color| self.color(color)).collect()),
            SceneValue::Frame(frame) => ExportValue::Numbers(frame.rect),
            SceneValue::DateStep(step) => ExportValue::String(step.to_string()),
            SceneValue::String(font) if key == "font" || key.ends_with(".font") => {
                ExportValue::Font(if self.theme.fonts.contains_key(&font) {
                    ExportFont::Theme(font)
                } else {
                    ExportFont::Family(font)
                })
            }
            SceneValue::String(text) => ExportValue::String(text),
            SceneValue::Number(number) => ExportValue::Number(number),
            SceneValue::Integer(number) => ExportValue::Integer(number),
            SceneValue::Bool(flag) => ExportValue::Bool(flag),
            SceneValue::Numbers(numbers) => ExportValue::Numbers(numbers),
            SceneValue::Strings(strings) => ExportValue::Strings(strings),
        }
    }

    fn format(&self, format: &NumberFormat) -> ExportFormat {
        let negative = format.negative_style.as_ref().and_then(|style| self.theme.styles.styles[style].color.as_ref());
        ExportFormat {
            scale: format.scale,
            decimals: format.decimals,
            separator: format.separator.clone(),
            decimal: format.decimal.clone(),
            prefix: format.prefix.clone(),
            suffix: format.suffix.clone(),
            negative: format.negative.clone(),
            negative_color: negative.map(|color| self.color(color)),
            date: format.date.clone(),
        }
    }

    fn color(&self, color: &Color) -> ExportColor {
        match &color.named {
            Some(name) => self.color(&self.theme.named_colors[name]),
            None => ExportColor {
                theme: color.theme.clone(),
                hex: color.hex.clone(),
                lighter: color.lighter,
                darker: color.darker,
                none: color.none,
            },
        }
    }
}
