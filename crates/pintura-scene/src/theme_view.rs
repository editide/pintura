use indexmap::IndexMap;
use pintura_model::{
    Color, ColorMath, Layout, NumberFormat, Origin, Placeholder, Presentation, PropertyLayer,
    PropertyValue, Run, Slide, Stroke, THEME_COLORS, TableFormatting, TableStyle, TextProperties,
    Theme, iso_date, json,
};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

use crate::payload::{PayloadBuilder, RunPayload, SlidePayload, StrokePayload};
use crate::scene::{Resolved, SceneBuilder, SceneItem, SceneParagraph, SceneValue, SlideScene};

/// The theme as the page's theme view shows it: the palette, fonts, styles, layouts, table and chart styles,
/// and formats, each with the file and line that sets it and how many elements on which slides use it.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeViewPayload {
    pub name: String,
    /// The theme's `theme.yaml`, as origins name files.
    pub file: String,
    pub background: String,
    pub colors: Vec<ThemeColorPayload>,
    pub named: Vec<NamedColorPayload>,
    /// Hex values written outside the palette, which a theme changed in PowerPoint won't recolor.
    pub stray: Vec<StrayColorPayload>,
    pub fonts: Vec<FontPayload>,
    /// The base text every style is drawn over.
    pub text: StylePayload,
    pub styles: Vec<StylePayload>,
    pub layouts: Vec<LayoutPayload>,
    pub tables: Vec<TableStylePayload>,
    pub charts: ChartStylesPayload,
    pub formats: Vec<FormatSamplePayload>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OriginPayload {
    pub file: String,
    pub line: usize,
}

/// How many elements use a value, and on which slides, in deck order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsesPayload {
    pub elements: usize,
    pub slides: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShadePayload {
    pub label: String,
    pub hex: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeColorPayload {
    pub name: String,
    pub hex: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<OriginPayload>,
    pub shades: Vec<ShadePayload>,
    pub uses: UsesPayload,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedColorPayload {
    pub name: String,
    pub value: String,
    pub hex: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<OriginPayload>,
    pub uses: UsesPayload,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrayColorPayload {
    pub hex: String,
    pub uses: UsesPayload,
}

/// A theme font and the styles drawn in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FontPayload {
    pub role: String,
    pub family: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<OriginPayload>,
    pub styles: Vec<String>,
}

/// A style's effective text over the theme's base text; `own` lists the keys it sets itself.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StylePayload {
    pub name: String,
    pub font: String,
    pub family: String,
    #[serde(with = "json::f64_or_int")]
    pub size: f64,
    pub color: String,
    pub hex: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub own: Vec<String>,
    /// The values of the keys in `own`, as written.
    pub sets: IndexMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<OriginPayload>,
    pub uses: UsesPayload,
    /// Text the deck draws in the style, for a specimen that shows what the style is for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample: Option<StyleSamplePayload>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleSamplePayload {
    pub text: String,
    pub slide: String,
}

/// A layout drawn with specimen words: `slide` as a slide on it looks, and
/// `stage` with the theme's and layout's files for the mouse to write.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutPayload {
    pub id: String,
    pub name: String,
    pub file: String,
    pub slide: SlidePayload,
    pub stage: SlidePayload,
    pub slides: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableStylePayload {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<OriginPayload>,
    pub rows: Vec<TableRowSamplePayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub banded: Option<String>,
    pub uses: UsesPayload,
}

/// A row style, or `body` for rows without one.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableRowSamplePayload {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    pub text: RunPayload,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_top: Option<StrokePayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_bottom: Option<StrokePayload>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartStylesPayload {
    pub series_colors: Vec<NamedColorPayload>,
    pub text: RunPayload,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<OriginPayload>,
    pub styles: Vec<ChartStylePayload>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartStylePayload {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<OriginPayload>,
    pub uses: UsesPayload,
}

/// A format spelling a sample number, or a sample date for a date format.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatSamplePayload {
    pub name: String,
    pub positive: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub negative: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub negative_hex: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<OriginPayload>,
    pub uses: UsesPayload,
}

const SHADES: [(&str, Option<i32>, Option<i32>); 5] = [
    ("lighter 80", Some(80), None),
    ("lighter 60", Some(60), None),
    ("lighter 40", Some(40), None),
    ("darker 25", None, Some(25)),
    ("darker 50", None, Some(50)),
];

pub struct ThemeView;

impl ThemeView {
    pub fn build<F>(
        presentation: &Presentation,
        mut picture_url: F,
        scenes: Option<&mut HashMap<String, SlideScene>>,
    ) -> ThemeViewPayload
    where
        F: FnMut(&str, Option<&str>) -> String,
    {
        let theme = &presentation.theme;
        let styles = &theme.styles;
        let usage = Usage::count(presentation, scenes);

        let style_payloads: Vec<StylePayload> = styles
            .styles
            .iter()
            .map(|(name, style)| {
                let mut payload = Self::style(name, style, theme, usage.of(&format!("style:{name}")));
                payload.sample = usage.sample(name);
                payload
            })
            .collect();

        let colors = THEME_COLORS
            .iter()
            .map(|&name| {
                let hex = theme.colors.get(name).cloned().unwrap_or_default();
                let shades = SHADES
                    .iter()
                    .map(|&(label, lighter, darker)| ShadePayload {
                        label: label.to_string(),
                        hex: ColorMath::resolve(
                            &Color {
                                theme: Some(name.to_string()),
                                lighter,
                                darker,
                                ..Default::default()
                            },
                            theme,
                        ),
                    })
                    .collect();
                ThemeColorPayload {
                    name: name.to_string(),
                    hex,
                    origin: Self::origin(theme.origins.get(&format!("colors.{name}"))),
                    shades,
                    uses: usage.of(&format!("color:{name}")),
                }
            })
            .collect();

        let named = theme
            .named_colors
            .iter()
            .map(|(name, color)| NamedColorPayload {
                name: name.clone(),
                value: color.to_string(),
                hex: ColorMath::resolve(color, theme),
                origin: Self::origin(theme.origins.get(&format!("named_colors.{name}"))),
                uses: usage.of(&format!("color:{name}")),
            })
            .collect();

        let stray = usage
            .keys("hex:")
            .into_iter()
            .map(|hex| StrayColorPayload {
                uses: usage.of(&format!("hex:{hex}")),
                hex,
            })
            .collect();

        let fonts = theme
            .fonts
            .iter()
            .map(|(role, family)| FontPayload {
                role: role.clone(),
                family: family.clone(),
                origin: Self::origin(theme.origins.get(&format!("fonts.{role}"))),
                styles: style_payloads
                    .iter()
                    .filter(|s| s.font == *role)
                    .map(|s| s.name.clone())
                    .collect(),
            })
            .collect();

        let mut text = Self::style("text", &styles.text, theme, UsesPayload::default());
        text.origin = Self::origin(styles.text.origins.values().min_by_key(|o| o.line));

        let layouts = theme
            .layouts
            .values()
            .map(|layout| Self::layout(presentation, layout, &mut picture_url))
            .collect();

        let tables = styles
            .tables
            .iter()
            .map(|(name, style)| {
                Self::table(name, style, theme, usage.of(&format!("table:{name}")))
            })
            .collect();

        let charts = Self::charts(theme, &usage);

        let formats = styles
            .formats
            .iter()
            .map(|(name, format)| {
                Self::format(name, format, theme, usage.of(&format!("format:{name}")))
            })
            .collect();

        ThemeViewPayload {
            name: theme.name.clone(),
            file: format!("{}/theme.yaml", theme.display),
            background: ColorMath::resolve(&theme.background, theme),
            colors,
            named,
            stray,
            fonts,
            text,
            styles: style_payloads,
            layouts,
            tables,
            charts,
            formats,
        }
    }

    fn origin(origin: Option<&Origin>) -> Option<OriginPayload> {
        origin.map(|o| OriginPayload {
            file: o.file.clone(),
            line: o.line,
        })
    }

    fn style(name: &str, style: &TextProperties, theme: &Theme, uses: UsesPayload) -> StylePayload {
        let layers = [&theme.styles.text, style];
        let get = |key: &str| cascade_value(&layers, key);

        let color = match get("color") {
            Some(PropertyValue::Color(c)) => c,
            _ => Color::theme("dark1"),
        };
        let font = match get("font") {
            Some(PropertyValue::String(f)) => f,
            _ => String::new(),
        };
        let size = match get("size") {
            Some(PropertyValue::Number(n)) => n,
            _ => 0.0,
        };
        let flag = |key: &str| matches!(get(key), Some(PropertyValue::Bool(true)));

        let own: Vec<String> = style.origins.keys().cloned().collect();
        let sets: IndexMap<String, String> = style
            .origins
            .keys()
            .map(|key| (key.clone(), written(style.get(key))))
            .collect();

        StylePayload {
            name: name.to_string(),
            family: PayloadBuilder::family(&font, theme),
            font,
            size,
            color: color.to_string(),
            hex: ColorMath::resolve(&color, theme),
            bold: flag("bold"),
            italic: flag("italic"),
            underline: flag("underline"),
            own,
            sets,
            origin: Self::origin(theme.styles.origins.get(&format!("styles.{name}"))),
            uses,
            sample: None,
        }
    }

    fn layout<F>(presentation: &Presentation, layout: &Layout, mut picture_url: F) -> LayoutPayload
    where
        F: FnMut(&str, Option<&str>) -> String,
    {
        let specimen = Self::specimen(&presentation.theme, layout);
        let scene = SceneBuilder::build(presentation, &specimen)
            .expect("specimen slide has no error");
        let slide_payload = PayloadBuilder::slide(
            presentation,
            &specimen,
            &mut picture_url,
            None,
            None,
            Some(&scene),
        );
        let stage_payload = PayloadBuilder::slide(
            presentation,
            &specimen,
            &mut picture_url,
            Some(layout),
            None,
            Some(&scene),
        );
        let slides = presentation
            .slides
            .iter()
            .filter(|s| s.layout == layout.id)
            .map(|s| s.id.clone())
            .collect();

        LayoutPayload {
            id: layout.id.clone(),
            name: layout.name.clone(),
            file: format!("{}/layouts/{}.yaml", presentation.theme.display, layout.id),
            slide: slide_payload,
            stage: stage_payload,
            slides,
        }
    }

    /// A slide on the layout naming each of its placeholders in its words.
    pub fn specimen(theme: &Theme, layout: &Layout) -> Slide {
        let placeholders = theme
            .placeholder_names(layout)
            .into_iter()
            .map(|name| (name.to_string(), words(name)))
            .collect();
        Slide {
            id: layout.id.clone(),
            layout: layout.id.clone(),
            section: Some("Section".to_string()),
            title: if theme.has_title(layout) {
                Some(words("Title"))
            } else {
                None
            },
            placeholders,
            ..Default::default()
        }
    }

    fn table(name: &str, style: &TableStyle, theme: &Theme, uses: UsesPayload) -> TableStylePayload {
        let row_sample = |row: &str, formatting: Option<&TableFormatting>| -> TableRowSamplePayload {
            let mut layers = vec![&theme.styles.text];
            if let Some(text_style) = formatting.and_then(|f| f.style.as_deref()) {
                layers.push(&theme.styles.styles[text_style]);
            }
            if let Some(fmt) = formatting {
                layers.push(&fmt.properties);
            }
            let get = |key: &str| cascade_value(&layers, key);
            let font = match get("font") {
                Some(PropertyValue::String(f)) => f,
                _ => String::new(),
            };
            let size = match get("size") {
                Some(PropertyValue::Number(n)) => n,
                _ => 0.0,
            };
            let color = match get("color") {
                Some(PropertyValue::Color(c)) => PayloadBuilder::hex(&c, theme),
                _ => None,
            };
            let bold = if matches!(get("bold"), Some(PropertyValue::Bool(true))) {
                Some(true)
            } else {
                None
            };
            let italic = if matches!(get("italic"), Some(PropertyValue::Bool(true))) {
                Some(true)
            } else {
                None
            };
            let text = RunPayload {
                font: Some(PayloadBuilder::family(&font, theme)),
                size: Some(size),
                color,
                bold,
                italic,
                ..Default::default()
            };
            TableRowSamplePayload {
                name: row.to_string(),
                fill: formatting
                    .and_then(|f| f.fill.as_ref())
                    .and_then(|c| PayloadBuilder::hex(c, theme)),
                text,
                border_top: stroke_payload(formatting.and_then(|f| f.border_top.as_ref()), theme),
                border_bottom: stroke_payload(
                    formatting.and_then(|f| f.border_bottom.as_ref()),
                    theme,
                ),
            }
        };

        let mut rows = Vec::new();
        if let Some(header) = style.rows.get("header") {
            rows.push(row_sample("header", Some(header)));
        }
        rows.push(row_sample("body", None));
        for (row_name, formatting) in &style.rows {
            if row_name != "header" {
                rows.push(row_sample(row_name, Some(formatting)));
            }
        }
        TableStylePayload {
            name: name.to_string(),
            origin: Self::origin(theme.styles.origins.get(&format!("tables.{name}"))),
            rows,
            banded: style.banded.as_ref().and_then(|c| PayloadBuilder::hex(c, theme)),
            uses,
        }
    }

    fn charts(theme: &Theme, usage: &Usage) -> ChartStylesPayload {
        let chart = &theme.styles.chart;
        let series_colors = chart
            .series_colors
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .enumerate()
            .map(|(index, color)| NamedColorPayload {
                name: format!("series {}", index + 1),
                value: color.to_string(),
                hex: ColorMath::resolve(color, theme),
                origin: None,
                uses: usage.of(&format!("series:{index}")),
            })
            .collect();
        let text = RunPayload {
            font: chart
                .text
                .font
                .as_deref()
                .map(|f| PayloadBuilder::family(f, theme)),
            size: chart.text.size,
            color: chart
                .text
                .color
                .as_ref()
                .map(|c| ColorMath::resolve(c, theme)),
            ..Default::default()
        };
        let styles = theme
            .styles
            .charts
            .keys()
            .map(|name| ChartStylePayload {
                name: name.clone(),
                origin: Self::origin(theme.styles.origins.get(&format!("charts.{name}"))),
                uses: usage.of(&format!("chart:{name}")),
            })
            .collect();

        ChartStylesPayload {
            series_colors,
            text,
            origin: Self::origin(chart.origins.get("series_colors")),
            styles,
        }
    }

    fn format(
        name: &str,
        format: &NumberFormat,
        theme: &Theme,
        uses: UsesPayload,
    ) -> FormatSamplePayload {
        let origin = Self::origin(theme.styles.origins.get(&format!("formats.{name}")));
        if format.date.is_some() {
            let sample_date = iso_date("2026-03-31").expect("valid constant date");
            return FormatSamplePayload {
                name: name.to_string(),
                positive: format.spell_date(sample_date),
                negative: None,
                negative_hex: None,
                origin,
                uses,
            };
        }
        // The same figure through every format, so formats compare side by side; a percentage reads as a share.
        let scale = format.scale.unwrap_or(1.0);
        let sample = if format.suffix.as_deref() == Some("%") {
            12.3456
        } else {
            1234.5678
        } / scale;
        let negative_color = format
            .negative_style
            .as_deref()
            .and_then(|s| theme.styles.styles[s].color.as_ref());
        FormatSamplePayload {
            name: name.to_string(),
            positive: format.spell(sample),
            negative: Some(format.spell(-sample)),
            negative_hex: negative_color.map(|c| ColorMath::resolve(c, theme)),
            origin,
            uses,
        }
    }
}

fn cascade_value(layers: &[&TextProperties], key: &str) -> Option<PropertyValue> {
    let mut found = None;
    for layer in layers {
        if let Some(value) = layer.get(key) {
            found = Some(value);
        }
    }
    found
}

fn written(value: Option<PropertyValue>) -> String {
    match value {
        None => String::new(),
        Some(PropertyValue::Bool(flag)) => if flag { "true" } else { "false" }.to_string(),
        Some(PropertyValue::Number(n)) => clean_number_string(n),
        Some(PropertyValue::Integer(i)) => i.to_string(),
        Some(PropertyValue::String(s)) => s,
        Some(PropertyValue::Color(c)) => c.to_string(),
        Some(PropertyValue::Numbers(nums)) => nums
            .into_iter()
            .map(clean_number_string)
            .collect::<Vec<_>>()
            .join(", "),
        Some(PropertyValue::Colors(cs)) => cs
            .into_iter()
            .map(|c| c.to_string())
            .collect::<Vec<_>>()
            .join(", "),
        Some(PropertyValue::Strings(ss)) => ss.join(", "),
        Some(PropertyValue::DateStep(ds)) => ds.to_string(),
    }
}

fn clean_number_string(n: f64) -> String {
    let normalized = if n == 0.0 { 0.0 } else { n };
    normalized.to_string()
}

fn words(name: &str) -> Placeholder {
    let spaced = name.replace('_', " ");
    let mut chars = spaced.chars();
    let text = match chars.next() {
        None => String::new(),
        Some(first) => {
            let mut out = String::with_capacity(spaced.len());
            for ch in first.to_uppercase() {
                out.push(ch);
            }
            out.push_str(chars.as_str());
            out
        }
    };
    Placeholder {
        text: Some(vec![Run {
            text,
            ..Default::default()
        }]),
        ..Default::default()
    }
}

fn stroke_payload(stroke: Option<&Stroke>, theme: &Theme) -> Option<StrokePayload> {
    let stroke = stroke?;
    if stroke.none == Some(true) {
        return None;
    }
    let color = stroke.color.as_ref()?;
    let width = stroke.width?;
    Some(StrokePayload {
        color: ColorMath::resolve(color, theme),
        width,
        dash: stroke.dash.clone().unwrap_or_else(|| "solid".to_string()),
    })
}

const SAMPLE_LENGTH: usize = 60;

/// Counts what every slide's scene uses: colors, styles, table and chart styles, and formats, each by
/// the elements that use it and their slides.
struct Usage<'a> {
    uses: HashMap<String, (HashSet<String>, Vec<String>)>,
    samples: HashMap<String, StyleSamplePayload>,
    presentation: &'a Presentation,
    theme: &'a Theme,
    styles_file: String,
}

impl<'a> Usage<'a> {
    fn new(presentation: &'a Presentation) -> Self {
        let theme = &presentation.theme;
        Self {
            uses: HashMap::new(),
            samples: HashMap::new(),
            presentation,
            theme,
            styles_file: format!("{}/styles.yaml", theme.display),
        }
    }

    fn count(
        presentation: &'a Presentation,
        mut scenes: Option<&mut HashMap<String, SlideScene>>,
    ) -> Self {
        let mut usage = Self::new(presentation);
        for slide in presentation.slides.iter().filter(|s| s.error.is_none()) {
            let owned_scene: SlideScene;
            let scene: &SlideScene = if let Some(cache) = scenes.as_deref_mut() {
                if !cache.contains_key(&slide.id) {
                    let Ok(built) = SceneBuilder::build(presentation, slide) else {
                        continue;
                    };
                    cache.insert(slide.id.clone(), built);
                }
                &cache[&slide.id]
            } else {
                let Ok(built) = SceneBuilder::build(presentation, slide) else {
                    continue;
                };
                owned_scene = built;
                &owned_scene
            };
            usage.value(
                &scene.background.value,
                &slide.id,
                &format!("{}/background", slide.id),
            );
            for item in &scene.items {
                usage.item(&slide.id, item);
            }
        }
        usage
    }

    fn of(&self, key: &str) -> UsesPayload {
        match self.uses.get(key) {
            Some((elements, slides)) => UsesPayload {
                elements: elements.len(),
                slides: slides.clone(),
            },
            None => UsesPayload::default(),
        }
    }

    fn sample(&self, style: &str) -> Option<StyleSamplePayload> {
        self.samples.get(style).cloned()
    }

    fn keys(&self, prefix: &str) -> Vec<String> {
        let mut out: Vec<String> = self
            .uses
            .keys()
            .filter_map(|key| key.strip_prefix(prefix).map(|s| s.to_string()))
            .collect();
        out.sort();
        out
    }

    fn add(&mut self, key: String, slide: &str, element: &str) {
        let entry = self
            .uses
            .entry(key)
            .or_insert_with(|| (HashSet::new(), Vec::new()));
        entry.0.insert(element.to_string());
        if !entry.1.iter().any(|s| s == slide) {
            entry.1.push(slide.to_string());
        }
    }

    // A specimen reads best as a short line, so the longest text that fits one wins, or else the shortest.
    fn offer(&mut self, style: &str, text: &str, slide: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let text_len = text.encode_utf16().count();
        if let Some(best) = self.samples.get(style) {
            let best_len = best.text.encode_utf16().count();
            let fits = text_len <= SAMPLE_LENGTH;
            let best_fits = best_len <= SAMPLE_LENGTH;
            let better = if fits != best_fits {
                fits
            } else if fits {
                text_len > best_len
            } else {
                text_len < best_len
            };
            if !better {
                return;
            }
        }
        self.samples.insert(
            style.to_string(),
            StyleSamplePayload {
                text: text.to_string(),
                slide: slide.to_string(),
            },
        );
    }

    fn item(&mut self, slide: &str, item: &SceneItem) {
        let element = format!("{slide}/{}/{}", item.owner, item.id);
        if let Some(name) = item.properties.get("style").and_then(|r| r.value.as_str()) {
            let kind = match item.kind.as_str() {
                "table" => "table",
                "chart" => "chart",
                _ => "style",
            };
            self.add(format!("{kind}:{name}"), slide, &element);
            if kind == "style" {
                if let Some(paragraphs) = &item.paragraphs {
                    for paragraph in paragraphs.iter().filter(|p| p.style.is_none()) {
                        self.offer(name, &paragraph.plain_text(), slide);
                    }
                }
            }
        }
        if let Some(id) = item.element.as_ref().and_then(|e| e.table.as_deref()) {
            if let Some(table_style) = self.presentation.tables[id].style.as_deref() {
                self.add(format!("table:{table_style}"), slide, &element);
            }
        }
        if let Some(chart_style) = item.chart.as_ref().and_then(|c| c.style.as_deref()) {
            self.add(format!("chart:{chart_style}"), slide, &element);
        }
        // Only the colors a chart's series reach count, not the whole cycle.
        let series = match &item.chart {
            None => 0,
            Some(c) if c.family() == "pie" => c.categories.len(),
            Some(c) => c.series.len(),
        };
        for (key, resolved) in &item.properties {
            if key == "series_colors" {
                if let Some(colors) = resolved.value.as_colors() {
                    for (index, color) in colors.iter().take(series).enumerate() {
                        self.add(format!("series:{index}"), slide, &element);
                        self.color_value(color, slide, &element);
                    }
                    self.origin(resolved.origin.as_ref(), slide, &element);
                    continue;
                }
            }
            self.property(key, resolved, slide, &element);
        }
        if let Some(paragraphs) = &item.paragraphs {
            for paragraph in paragraphs {
                self.paragraph(paragraph, slide, &element);
            }
        }
        if let Some(table) = &item.table {
            for cell in &table.cells {
                for (key, resolved) in &cell.properties {
                    self.property(key, resolved, slide, &element);
                }
                for paragraph in &cell.paragraphs {
                    self.paragraph(paragraph, slide, &element);
                }
            }
        }
    }

    fn paragraph(&mut self, paragraph: &SceneParagraph, slide: &str, element: &str) {
        if let Some(style) = &paragraph.style {
            self.add(format!("style:{style}"), slide, element);
            self.offer(style, &paragraph.plain_text(), slide);
        }
        if paragraph.bullet.is_some() {
            if let Some(bullet) = &paragraph.bullet_color {
                self.property("bullet_color", bullet, slide, element);
            }
        }
        for (key, resolved) in &paragraph.properties {
            self.property(key, resolved, slide, element);
        }
        for run in &paragraph.runs {
            if let Some(run_styles) = &run.styles {
                for run_style in run_styles {
                    self.add(format!("style:{run_style}"), slide, element);
                    self.offer(run_style, &run.text, slide);
                }
            }
            for (key, resolved) in &run.properties {
                self.property(key, resolved, slide, element);
            }
        }
    }

    fn property(&mut self, key: &str, resolved: &Resolved, slide: &str, element: &str) {
        if key == "format" || key.ends_with(".format") {
            if let Some(format) = resolved.value.as_str() {
                if self.theme.styles.formats.contains_key(format) {
                    self.add(format!("format:{format}"), slide, element);
                }
            }
        }
        self.value(&resolved.value, slide, element);
        self.origin(resolved.origin.as_ref(), slide, element);
    }

    // A value the styles file sets names the style, table style, or chart style it was set under.
    fn origin(&mut self, origin: Option<&Origin>, slide: &str, element: &str) {
        let Some(origin) = origin else {
            return;
        };
        if origin.file != self.styles_file {
            return;
        }
        let mut parts = origin.path.split('.');
        let Some(first) = parts.next() else {
            return;
        };
        let Some(second) = parts.next() else {
            return;
        };
        let kind = match first {
            "styles" => Some("style"),
            "tables" => Some("table"),
            "charts" => Some("chart"),
            _ => None,
        };
        if let Some(k) = kind {
            self.add(format!("{k}:{second}"), slide, element);
        }
    }

    fn value(&mut self, value: &SceneValue, slide: &str, element: &str) {
        if let Some(color) = value.as_color() {
            self.color_value(color, slide, element);
        }
    }

    fn color_value(&mut self, color: &Color, slide: &str, element: &str) {
        if color.is_none() {
            return;
        }
        if let Some(hex) = &color.hex {
            self.add(format!("hex:{hex}"), slide, element);
            return;
        }
        let mut current = Some(color);
        while let Some(c) = current {
            let name = c
                .theme
                .as_deref()
                .or(c.named.as_deref())
                .unwrap_or("");
            self.add(format!("color:{name}"), slide, element);
            current = c
                .named
                .as_deref()
                .map(|named| &self.theme.named_colors[named]);
        }
    }
}
