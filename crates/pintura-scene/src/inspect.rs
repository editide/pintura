use std::sync::OnceLock;

use indexmap::IndexMap;
use pintura_model::{
    ChartProperties, Color, ColorMath, Origin, Presentation, Slide, TextProperties, Theme,
    TracePayload, json,
};
use regex::Regex;
use serde::Serialize;

use crate::scene::{Resolved, SceneBuilder, SceneItem, SceneParagraph, SceneValue};
use crate::theme_view::ThemeView;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OriginInfo {
    pub file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

impl OriginInfo {
    pub fn from_origin(origin: &Origin) -> Self {
        Self {
            file: origin.file.clone(),
            line: if origin.line > 0 { Some(origin.line) } else { None },
            key: if origin.path.is_empty() {
                None
            } else {
                Some(origin.path.clone())
            },
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayInfo {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colors: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PropertyEntry {
    pub key: String,
    pub value: serde_json::Value,
    pub display: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<OriginInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shown: Option<DisplayInfo>,
    #[serde(skip)]
    pub redundant_display: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParagraphEntry {
    pub number: usize,
    pub text: String,
    pub level: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    pub properties: Vec<PropertyEntry>,
    pub runs: Vec<RunEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunEntry {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub styles: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    pub properties: Vec<PropertyEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<TracePayload>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementDetail {
    pub slide: String,
    pub id: String,
    pub owner: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub origin: String,
    pub properties: Vec<PropertyEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paragraphs: Option<Vec<ParagraphEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cells: Option<Vec<CellEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<OriginInfo>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CellEntry {
    pub row: i32,
    pub column: i32,
    pub rows: i32,
    pub columns: i32,
    pub text: String,
    pub properties: Vec<PropertyEntry>,
    pub paragraphs: Vec<ParagraphEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<TracePayload>,
}

/// The item drawn `index`th on a slide, as the page numbers them; `None` when the slide has
/// no such item or fails to load.
pub fn detail_at(
    presentation: &Presentation,
    slide_id: &str,
    index: usize,
) -> Option<ElementDetail> {
    let slide = presentation.find(slide_id)?;
    if slide.error.is_some() {
        return None;
    }
    let scene = SceneBuilder::build(presentation, slide).ok()?;
    let item = scene.items.get(index)?;
    Some(element_detail(&presentation.theme, slide, item))
}

/// An item on a layout's specimen, as the layout's stage draws it.
pub fn layout_detail_at(
    presentation: &Presentation,
    layout_id: &str,
    index: usize,
) -> Option<ElementDetail> {
    let layout = presentation.theme.layouts.get(layout_id)?;
    let specimen = ThemeView::specimen(&presentation.theme, layout);
    let scene = SceneBuilder::build(presentation, &specimen).ok()?;
    let item = scene.items.get(index)?;
    Some(element_detail(&presentation.theme, &specimen, item))
}

pub fn element_detail(theme: &Theme, slide: &Slide, item: &SceneItem) -> ElementDetail {
    let mut own: Vec<(String, &Resolved)> = item
        .properties
        .iter()
        .map(|(k, v)| (k.clone(), v))
        .collect();
    if let Some(table) = &item.table {
        for (index, width) in table.widths.iter().enumerate() {
            own.push((format!("columns[{}].width", index + 1), width));
        }
    }
    own.sort_by_key(|(key, _)| rank(key));
    let box_props: Vec<PropertyEntry> = own
        .into_iter()
        .map(|(key, value)| property_entry(&key, value, theme))
        .collect();
    let paragraphs = item
        .paragraphs
        .as_deref()
        .map(|p| build_paragraphs(p, &item.properties, theme));
    let cells = item.table.as_ref().map(|table| {
        table
            .cells
            .iter()
            .map(|cell| {
                let cell_text = cell
                    .paragraphs
                    .iter()
                    .map(SceneParagraph::plain_text)
                    .collect::<Vec<_>>()
                    .join(" / ");
                CellEntry {
                    row: cell.row,
                    column: cell.column,
                    rows: cell.rows,
                    columns: cell.columns,
                    text: cell_text,
                    properties: differences(&cell.properties, &item.properties, theme),
                    paragraphs: build_paragraphs(&cell.paragraphs, &cell.properties, theme),
                    trace: cell.trace.clone(),
                }
            })
            .collect()
    });
    ElementDetail {
        slide: slide.id.clone(),
        id: item.id.clone(),
        owner: item.owner.clone(),
        kind: item.kind.clone(),
        role: item.role.clone(),
        origin: item.origin.to_string(),
        properties: box_props,
        paragraphs,
        cells,
        source: Some(OriginInfo::from_origin(&item.origin)),
    }
}

pub fn property_entry(key: &str, resolved: &Resolved, theme: &Theme) -> PropertyEntry {
    let value = scene_value_to_json(&resolved.value);
    let display = display_value(key, &resolved.value, theme);
    let redundant_display = is_redundant_display(key, &resolved.value, &display);
    PropertyEntry {
        key: key.to_string(),
        value,
        display,
        origin: resolved.origin.as_ref().map(|o| o.to_string()),
        source: resolved.origin.as_ref().map(OriginInfo::from_origin),
        shown: shown_info(key, &resolved.value, theme),
        redundant_display,
    }
}

fn build_paragraphs(
    scene: &[SceneParagraph],
    box_props: &IndexMap<String, Resolved>,
    theme: &Theme,
) -> Vec<ParagraphEntry> {
    let mut paragraphs = Vec::with_capacity(scene.len());
    for (index, paragraph) in scene.iter().enumerate() {
        let mut own = Vec::new();
        let has_bullet = paragraph.bullet.is_some();
        for (key, value) in [
            ("bullet", paragraph.bullet.as_ref()),
            (
                "bullet_color",
                if has_bullet {
                    paragraph.bullet_color.as_ref()
                } else {
                    None
                },
            ),
            (
                "bullet_size",
                if has_bullet {
                    paragraph.bullet_size.as_ref()
                } else {
                    None
                },
            ),
            ("indent", paragraph.indent.as_ref()),
            ("hanging", paragraph.hanging.as_ref()),
        ] {
            if let Some(val) = value {
                own.push(property_entry(key, val, theme));
            }
        }
        own.extend(differences(&paragraph.properties, box_props, theme));
        let runs: Vec<RunEntry> = paragraph
            .runs
            .iter()
            .map(|run| RunEntry {
                text: run.text.clone(),
                styles: run.styles.clone(),
                field: run.field.clone(),
                properties: differences(&run.properties, &paragraph.properties, theme),
                trace: pintura_model::Reference::trace(run.field.as_deref()),
            })
            .filter(|run| {
                !run.properties.is_empty() || run.field.is_some() || paragraph.runs.len() > 1
            })
            .collect();
        paragraphs.push(ParagraphEntry {
            number: index + 1,
            text: paragraph.plain_text(),
            level: paragraph.level,
            style: paragraph.style.clone(),
            properties: own,
            runs,
        });
    }
    paragraphs
}

fn differences(
    properties: &IndexMap<String, Resolved>,
    parent: &IndexMap<String, Resolved>,
    theme: &Theme,
) -> Vec<PropertyEntry> {
    let mut diff: Vec<(&String, &Resolved)> = properties
        .iter()
        .filter(|(k, v)| !parent.get(k.as_str()).is_some_and(|inherited| inherited == *v))
        .collect();
    diff.sort_by_key(|(k, _)| rank(k));
    diff.into_iter()
        .map(|(k, v)| property_entry(k, v, theme))
        .collect()
}

fn rank(key: &str) -> isize {
    if let Some(idx) = TextProperties::ALL.iter().position(|&k| k == key) {
        return idx as isize;
    }
    if let Some(idx) = ChartProperties::KEYS.iter().position(|&k| k == key) {
        return (TextProperties::ALL.len() + idx) as isize;
    }
    -1
}

fn scene_value_to_json(value: &SceneValue) -> serde_json::Value {
    match value {
        SceneValue::String(s) => serde_json::Value::String(s.clone()),
        SceneValue::Number(n) => json::to_clean_value(serde_json::json!(n)),
        SceneValue::Integer(i) => serde_json::json!(i),
        SceneValue::Bool(b) => serde_json::Value::Bool(*b),
        SceneValue::Color(c) => serde_json::Value::String(c.to_string()),
        SceneValue::Frame(f) => {
            let rect = json::to_clean_value(serde_json::json!(f.rect));
            match &f.area {
                None => rect,
                Some(area) => {
                    let mut map = serde_json::Map::new();
                    map.insert("area".to_string(), serde_json::Value::String(area.clone()));
                    map.insert("rect".to_string(), rect);
                    serde_json::Value::Object(map)
                }
            }
        }
        SceneValue::Numbers(v) => json::to_clean_value(serde_json::json!(v)),
        SceneValue::Colors(cs) => serde_json::Value::Array(
            cs.iter()
                .map(|c| serde_json::Value::String(c.to_string()))
                .collect(),
        ),
        SceneValue::Strings(ss) => serde_json::json!(ss),
        SceneValue::DateStep(ds) => serde_json::to_value(ds).unwrap_or(serde_json::Value::Null),
    }
}

fn is_redundant_display(key: &str, value: &SceneValue, display: &str) -> bool {
    match value {
        SceneValue::String(text) => display == text,
        SceneValue::Bool(flag) => display == if *flag { "true" } else { "false" },
        SceneValue::Number(n) => display == format_g3(*n),
        SceneValue::Integer(n) => display == n.to_string(),
        SceneValue::Numbers(nums) => display == format_numbers(nums),
        SceneValue::Strings(names) => display == names.join(", "),
        SceneValue::Color(c) => display == c.to_string(),
        SceneValue::Colors(cs) => {
            let joined = cs
                .iter()
                .map(|c| c.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            display == joined
        }
        _ => key == "frame",
    }
}

fn display_value(key: &str, value: &SceneValue, theme: &Theme) -> String {
    match value {
        SceneValue::Color(c) => display_color(c, theme),
        SceneValue::Frame(f) => {
            let prefix = f
                .area
                .as_deref()
                .map(|a| format!("{a} "))
                .unwrap_or_default();
            format!("{prefix}{}", format_numbers(&f.rect))
        }
        SceneValue::Numbers(nums) => format_numbers(nums),
        SceneValue::Colors(colors) => colors
            .iter()
            .map(|c| display_color(c, theme))
            .collect::<Vec<_>>()
            .join(", "),
        SceneValue::Strings(names) => names.join(", "),
        SceneValue::Number(n) => format_g3(*n),
        SceneValue::Integer(n) => n.to_string(),
        SceneValue::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        SceneValue::String(font) if key == "font" => {
            if let Some(family) = theme.fonts.get(font.as_str()) {
                format!("{font} ({family})")
            } else {
                font.clone()
            }
        }
        SceneValue::String(text) => text.clone(),
        SceneValue::DateStep(ds) => ds.to_string(),
    }
}

fn display_color(color: &Color, theme: &Theme) -> String {
    if color.is_none() {
        "none".to_string()
    } else if let Some(hex) = &color.hex {
        hex.clone()
    } else {
        format!("{color} ({})", ColorMath::resolve(color, theme))
    }
}

fn shown_info(key: &str, value: &SceneValue, theme: &Theme) -> Option<DisplayInfo> {
    match value {
        SceneValue::Color(c) if c.is_none() => Some(DisplayInfo {
            text: "None".to_string(),
            colors: None,
            note: None,
        }),
        SceneValue::Color(c) => {
            let hex = c
                .hex
                .clone()
                .unwrap_or_else(|| ColorMath::resolve(c, theme));
            Some(DisplayInfo {
                text: color_label(&c.to_string()),
                colors: Some(vec![hex]),
                note: None,
            })
        }
        SceneValue::Colors(colors) => {
            let mut hexes = Vec::with_capacity(colors.len());
            let mut names = Vec::with_capacity(colors.len());
            for entry in colors {
                if entry.is_none() {
                    names.push("None".to_string());
                } else {
                    hexes.push(
                        entry
                            .hex
                            .clone()
                            .unwrap_or_else(|| ColorMath::resolve(entry, theme)),
                    );
                    names.push(color_label(&entry.to_string()));
                }
            }
            Some(DisplayInfo {
                text: names.join(", "),
                colors: if hexes.is_empty() { None } else { Some(hexes) },
                note: None,
            })
        }
        SceneValue::Frame(frame) if key == "frame" && frame.rect.len() == 4 => Some(DisplayInfo {
            text: format!(
                "{}, {} · {} × {} pt",
                format_g3(frame.rect[0]),
                format_g3(frame.rect[1]),
                format_g3(frame.rect[2]),
                format_g3(frame.rect[3])
            ),
            colors: None,
            note: frame.area.as_deref().map(|a| format!("{} area", words(a))),
        }),
        SceneValue::Numbers(numbers)
            if (key == "insets" || key == "plot.insets") && numbers.len() == 4 =>
        {
            let left = format_g3(numbers[0]);
            let top = format_g3(numbers[1]);
            let right = format_g3(numbers[2]);
            let bottom = format_g3(numbers[3]);
            let text = if left == right && top == bottom {
                if left == top {
                    format!("{left} pt")
                } else {
                    format!("{left} pt sides, {top} pt top and bottom")
                }
            } else {
                format!("Left {left}, top {top}, right {right}, bottom {bottom} pt")
            };
            Some(DisplayInfo {
                text,
                colors: None,
                note: None,
            })
        }
        SceneValue::Numbers(numbers)
            if (key == "from" || key == "to") && numbers.len() == 2 =>
        {
            Some(DisplayInfo {
                text: format!("{}, {} pt", format_g3(numbers[0]), format_g3(numbers[1])),
                colors: None,
                note: None,
            })
        }
        SceneValue::String(font) if key == "font" => {
            theme.fonts.get(font.as_str()).map(|family| DisplayInfo {
                text: family.clone(),
                colors: None,
                note: Some(format!("{} font", words(font))),
            })
        }
        SceneValue::Bool(flag) => Some(DisplayInfo {
            text: if *flag { "Yes" } else { "No" }.to_string(),
            colors: None,
            note: None,
        }),
        _ => None,
    }
}

fn words(text: &str) -> String {
    let spaced = text.replace('_', " ");
    let mut chars = spaced.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => {
            let mut out = String::new();
            for upper in first.to_uppercase() {
                out.push(upper);
            }
            out.push_str(chars.as_str());
            out
        }
    }
}

fn color_label(name: &str) -> String {
    if name.starts_with('#') {
        return name.to_string();
    }
    let (base_name, suffix) = match name.find(' ') {
        Some(idx) => (&name[..idx], &name[idx..]),
        None => (name, ""),
    };
    static DIGIT_RE: OnceLock<Regex> = OnceLock::new();
    let re = DIGIT_RE.get_or_init(|| Regex::new(r"([a-z])(\d)").expect("valid regex"));
    let spaced = base_name.replace('_', " ");
    let label = re.replace_all(&spaced, "$1 $2");
    let mut chars = label.chars();
    let cap = match chars.next() {
        None => String::new(),
        Some(first) => {
            let mut out = String::new();
            for upper in first.to_uppercase() {
                out.push(upper);
            }
            out.push_str(chars.as_str());
            out
        }
    };
    format!("{cap}{suffix}")
}

pub fn format_g3(value: f64) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    let rounded = if value.abs() >= 1e12 {
        value.round_ties_even()
    } else {
        (value * 1000.0).round_ties_even() / 1000.0
    };
    let normalized = if rounded == 0.0 { 0.0 } else { rounded };
    let formatted = format!("{normalized:.3}");
    let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" || trimmed.is_empty() {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

fn format_numbers(numbers: &[f64]) -> String {
    let parts: Vec<String> = numbers.iter().map(|&n| format_g3(n)).collect();
    format!("[{}]", parts.join(", "))
}
