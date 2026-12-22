use std::io::Write;
use std::sync::OnceLock;

use indexmap::IndexMap;
use pintura_model::{
    ChartProperties, Color, ColorMath, Origin, Presentation, Slide, SlideSelection, TextProperties,
    TracePayload, json,
};
use pintura_scene::{Resolved, SceneBuilder, SceneItem, SceneParagraph, SceneValue};
use regex::Regex;
use serde::Serialize;

use crate::cli::HeadlessCommand;
use crate::outline::{Outline, format_g3};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideEntry {
    pub number: i32,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pick: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementEntry {
    pub id: String,
    pub owner: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_vec_f64")]
    pub frame: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_vec_f64")]
    pub from: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_vec_f64")]
    pub to: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_vec_f64")]
    pub arc: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    pub origin: String,
}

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
    redundant_display: bool,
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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CliProperty {
    key: String,
    value: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    display: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CliRun {
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    styles: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    field: Option<String>,
    properties: Vec<CliProperty>,
    #[serde(skip_serializing_if = "Option::is_none")]
    trace: Option<TracePayload>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CliParagraph {
    number: usize,
    text: String,
    level: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    style: Option<String>,
    properties: Vec<CliProperty>,
    runs: Vec<CliRun>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CliCell {
    row: i32,
    column: i32,
    rows: i32,
    columns: i32,
    text: String,
    properties: Vec<CliProperty>,
    paragraphs: Vec<CliParagraph>,
    #[serde(skip_serializing_if = "Option::is_none")]
    trace: Option<TracePayload>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CliElement {
    slide: String,
    id: String,
    owner: String,
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<String>,
    origin: String,
    properties: Vec<CliProperty>,
    #[serde(skip_serializing_if = "Option::is_none")]
    paragraphs: Option<Vec<CliParagraph>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cells: Option<Vec<CliCell>>,
}

pub struct HeadlessRunner;

impl HeadlessRunner {
    pub fn run(
        root: &std::path::Path,
        command: HeadlessCommand,
        slide: Option<&str>,
        element: Option<&str>,
        json_out: bool,
        output: &mut dyn Write,
        only: Option<&SlideSelection>,
    ) -> Result<i32, String> {
        let presentation =
            pintura_loader::load_presentation(root, None, None, None).map_err(|e| e.to_string())?;
        Self::run_loaded(&presentation, command, slide, element, json_out, output, only)
    }

    pub fn run_loaded(
        presentation: &Presentation,
        command: HeadlessCommand,
        slide: Option<&str>,
        element: Option<&str>,
        json_out: bool,
        output: &mut dyn Write,
        only: Option<&SlideSelection>,
    ) -> Result<i32, String> {
        match command {
            HeadlessCommand::List => Self::list(presentation, json_out, output),
            HeadlessCommand::Outline => Outline::write(presentation, json_out, output, only),
            HeadlessCommand::Slide => Self::slide(
                presentation,
                slide.expect("slide id required"),
                json_out,
                output,
            ),
            HeadlessCommand::Element => Self::element(
                presentation,
                slide.expect("slide id required"),
                element.expect("element id required"),
                json_out,
                output,
            ),
            _ => Err("not supported in Milestone 1".to_string()),
        }
    }

    pub fn entries(presentation: &Presentation) -> Vec<SlideEntry> {
        presentation
            .offered()
            .into_iter()
            .map(|slide| SlideEntry {
                number: slide.number,
                id: slide.id.clone(),
                layout: if slide.error.is_none() {
                    Some(slide.layout.clone())
                } else {
                    None
                },
                title: if slide.error.is_none() {
                    Some(SceneBuilder::title(presentation, slide))
                } else {
                    None
                },
                section: slide.section.clone(),
                error: slide.error.as_ref().map(|e| e.to_string()),
                pick: slide.pick.clone(),
            })
            .collect()
    }

    fn list(
        presentation: &Presentation,
        json_out: bool,
        output: &mut dyn Write,
    ) -> Result<i32, String> {
        let entries = Self::entries(presentation);
        let failed = entries.iter().any(|e| e.error.is_some());
        let exit = if failed { 1 } else { 0 };
        if json_out {
            let text = json::to_string(&entries).map_err(|e| e.to_string())?;
            writeln!(output, "{text}").map_err(|e| e.to_string())?;
            return Ok(exit);
        }
        let width = entries.iter().map(|e| e.id.chars().count()).max().unwrap_or(0);
        let layout_width = entries
            .iter()
            .map(|e| e.layout.as_deref().map(|l| l.chars().count()).unwrap_or(0))
            .max()
            .unwrap_or(0);
        let mut section: Option<String> = None;
        let mut pick: Option<String> = None;
        for entry in &entries {
            if entry.section != section {
                section = entry.section.clone();
                writeln!(output, "   {}", section.as_deref().unwrap_or(""))
                    .map_err(|e| e.to_string())?;
            }
            if let Some(entry_pick) = entry.pick.as_deref() {
                if pick.as_deref() != Some(entry_pick) {
                    writeln!(
                        output,
                        "   pick {entry_pick}, waiting on the reviewer to keep one of:"
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
            pick = entry.pick.clone();
            let detail = match &entry.error {
                Some(err) => format!("error: {err}"),
                None => {
                    let layout = entry.layout.as_deref().unwrap_or("");
                    let title = entry.title.as_deref().unwrap_or("");
                    format!("{layout:<layout_width$}  {title}")
                        .trim_end()
                        .to_string()
                }
            };
            writeln!(output, "{:>2} {:<width$}  {detail}", entry.number, entry.id)
                .map_err(|e| e.to_string())?;
        }
        Ok(exit)
    }

    fn slide(
        presentation: &Presentation,
        id: &str,
        json_out: bool,
        output: &mut dyn Write,
    ) -> Result<i32, String> {
        let slide = Self::find_slide(presentation, id)?;
        let scene = SceneBuilder::build(presentation, slide).map_err(|e| e.to_string())?;
        let entries: Vec<ElementEntry> = scene.items.iter().map(element_entry).collect();
        if json_out {
            let text = json::to_string(&entries).map_err(|e| e.to_string())?;
            writeln!(output, "{text}").map_err(|e| e.to_string())?;
            return Ok(0);
        }
        let sec = slide
            .section
            .as_deref()
            .map(|s| format!(", in {s}"))
            .unwrap_or_default();
        writeln!(
            output,
            "{}: slide {} on layout {}{sec}",
            slide.id, slide.number, slide.layout
        )
        .map_err(|e| e.to_string())?;
        let id_width = entries
            .iter()
            .map(|e| e.id.chars().count())
            .max()
            .unwrap_or(0);
        let kind_width = entries
            .iter()
            .map(|e| e.kind.chars().count())
            .max()
            .unwrap_or(0);
        for entry in &entries {
            let owner = entry.role.as_deref().unwrap_or(&entry.owner);
            let geometry = if let Some(from) = &entry.from {
                format!(
                    "{} → {}",
                    format_numbers(from),
                    format_numbers(entry.to.as_deref().unwrap_or(&[]))
                )
            } else {
                let area = entry
                    .area
                    .as_deref()
                    .map(|a| format!("{a} "))
                    .unwrap_or_default();
                let frame = entry
                    .frame
                    .as_deref()
                    .map(format_numbers)
                    .unwrap_or_default();
                let arc = entry
                    .arc
                    .as_deref()
                    .and_then(|a| {
                        if a.len() >= 2 {
                            Some(format!(" {}° → {}°", format_g3(a[0]), format_g3(a[1])))
                        } else {
                            None
                        }
                    })
                    .unwrap_or_default();
                format!("{area}{frame}{arc}")
            };
            let text = entry
                .text
                .as_deref()
                .map(|t| format!("  \"{}\"", shorten(t, 48)))
                .unwrap_or_default();
            writeln!(
                output,
                "  {owner:<11} {:<id_width$}  {:<kind_width$}  {geometry}{text}",
                entry.id, entry.kind
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(0)
    }

    fn element(
        presentation: &Presentation,
        slide_id: &str,
        id: &str,
        json_out: bool,
        output: &mut dyn Write,
    ) -> Result<i32, String> {
        let slide = Self::find_slide(presentation, slide_id)?;
        let scene = SceneBuilder::build(presentation, slide).map_err(|e| e.to_string())?;
        let item = scene
            .items
            .iter()
            .find(|candidate| candidate.id == id)
            .ok_or_else(|| {
                let avail: Vec<&str> = scene.items.iter().map(|c| c.id.as_str()).collect();
                format!(
                    "No element '{id}' on slide '{slide_id}'. Available: {}",
                    avail.join(", ")
                )
            })?;
        let detail = Self::detail(&presentation.theme, slide, item);
        if json_out {
            let slim = slim_detail(&detail);
            let text = json::to_string(&slim).map_err(|e| e.to_string())?;
            writeln!(output, "{text}").map_err(|e| e.to_string())?;
            return Ok(0);
        }

        let what = match item.role.as_deref() {
            Some("title") => "the title".to_string(),
            Some("placeholder") => format!("placeholder {}", item.id),
            _ => format!("{} on the {}", item.kind, item.owner),
        };
        writeln!(output, "{}/{}: {what}, {}", slide.id, item.id, item.origin)
            .map_err(|e| e.to_string())?;
        let unset = match item.kind.as_str() {
            "chart" => Some("(PowerPoint's default)"),
            "table" => Some("(an even share of what the other columns leave)"),
            _ => None,
        };
        write_properties(&detail.properties, "  ", output, unset).map_err(|e| e.to_string())?;
        write_paragraphs(detail.paragraphs.as_deref().unwrap_or(&[]), "  ", output)
            .map_err(|e| e.to_string())?;
        for cell in detail.cells.as_deref().unwrap_or(&[]) {
            let mut across = Vec::new();
            if cell.rows > 1 {
                across.push(format!("{} rows", cell.rows));
            }
            if cell.columns > 1 {
                across.push(format!("{} columns", cell.columns));
            }
            let span = if across.is_empty() {
                String::new()
            } else {
                format!(", merged across {}", across.join(" and "))
            };
            writeln!(output).map_err(|e| e.to_string())?;
            writeln!(
                output,
                "  cell {}, {}{span}: \"{}\"",
                cell.row,
                cell.column,
                shorten(&cell.text, 60)
            )
            .map_err(|e| e.to_string())?;
            write_properties(&cell.properties, "    ", output, None).map_err(|e| e.to_string())?;
            let non_trivial: Vec<ParagraphEntry> = cell
                .paragraphs
                .iter()
                .filter(|p| !p.properties.is_empty() || !p.runs.is_empty())
                .cloned()
                .collect();
            write_paragraphs(&non_trivial, "    ", output).map_err(|e| e.to_string())?;
        }
        Ok(0)
    }

    pub fn detail(
        theme: &pintura_model::Theme,
        slide: &Slide,
        item: &SceneItem,
    ) -> ElementDetail {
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
            .map(|(key, value)| Self::property(&key, value, theme))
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

    pub fn property(
        key: &str,
        resolved: &Resolved,
        theme: &pintura_model::Theme,
    ) -> PropertyEntry {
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

    pub fn find_slide<'a>(presentation: &'a Presentation, id: &str) -> Result<&'a Slide, String> {
        let slide = Self::slide_named(presentation, id).ok_or_else(|| {
            let ids: Vec<&str> = presentation.slides.iter().map(|s| s.id.as_str()).collect();
            format!(
                "No slide '{id}'. Available: {}, or 1-{}",
                ids.join(", "),
                presentation.slides.len()
            )
        })?;
        if let Some(err) = &slide.error {
            return Err(err.to_string());
        }
        Ok(slide)
    }

    pub fn slide_named<'a>(presentation: &'a Presentation, id: &str) -> Option<&'a Slide> {
        if let Some(found) = presentation.find(id) {
            return Some(found);
        }
        if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(number) = id.parse::<usize>() {
                if number >= 1 && number <= presentation.slides.len() {
                    return Some(&presentation.slides[number - 1]);
                }
            }
        }
        None
    }
}

fn element_entry(item: &SceneItem) -> ElementEntry {
    let frame = item.frame();
    ElementEntry {
        id: item.id.clone(),
        owner: item.owner.clone(),
        kind: item.kind.clone(),
        role: item.role.clone(),
        frame: frame.map(|f| f.rect.clone()),
        area: frame.and_then(|f| f.area.clone()),
        from: item.from().map(|v| v.to_vec()),
        to: item.to().map(|v| v.to_vec()),
        arc: item.arc().map(|a| vec![a[0], a[1]]),
        text: item.paragraphs.as_deref().map(plain_text),
        origin: item.origin.to_string(),
    }
}

fn build_paragraphs(
    scene: &[SceneParagraph],
    box_props: &IndexMap<String, Resolved>,
    theme: &pintura_model::Theme,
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
                own.push(HeadlessRunner::property(key, val, theme));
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
    theme: &pintura_model::Theme,
) -> Vec<PropertyEntry> {
    let mut diff: Vec<(&String, &Resolved)> = properties
        .iter()
        .filter(|(k, v)| !parent.get(k.as_str()).is_some_and(|inherited| inherited == *v))
        .collect();
    diff.sort_by_key(|(k, _)| rank(k));
    diff.into_iter()
        .map(|(k, v)| HeadlessRunner::property(k, v, theme))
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
        SceneValue::Colors(cs) => {
            serde_json::Value::Array(cs.iter().map(|c| serde_json::Value::String(c.to_string())).collect())
        }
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

fn display_value(key: &str, value: &SceneValue, theme: &pintura_model::Theme) -> String {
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

fn display_color(color: &Color, theme: &pintura_model::Theme) -> String {
    if color.is_none() {
        "none".to_string()
    } else if let Some(hex) = &color.hex {
        hex.clone()
    } else {
        format!("{color} ({})", ColorMath::resolve(color, theme))
    }
}

fn shown_info(key: &str, value: &SceneValue, theme: &pintura_model::Theme) -> Option<DisplayInfo> {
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

fn write_properties(
    properties: &[PropertyEntry],
    indent: &str,
    output: &mut dyn Write,
    unset: Option<&str>,
) -> std::io::Result<()> {
    if properties.is_empty() {
        return Ok(());
    }
    static AUTO_SCALE: OnceLock<Regex> = OnceLock::new();
    let auto_re = AUTO_SCALE
        .get_or_init(|| Regex::new(r"^(value|secondary)_axis\.(min|max|step)$").expect("regex"));
    let key_width = properties
        .iter()
        .map(|p| p.key.chars().count())
        .max()
        .unwrap_or(0)
        .min(32);
    let value_width = properties
        .iter()
        .map(|p| p.display.chars().count())
        .max()
        .unwrap_or(0)
        .min(40);
    for property in properties {
        let origin = property.origin.as_deref().unwrap_or_else(|| {
            if auto_re.is_match(&property.key) {
                "(the automatic scale)"
            } else {
                unset.unwrap_or("(the shape's geometry)")
            }
        });
        writeln!(
            output,
            "{indent}{:<key_width$}  {:<value_width$}  ← {origin}",
            property.key, property.display
        )?;
    }
    Ok(())
}

fn write_paragraphs(
    paragraphs: &[ParagraphEntry],
    indent: &str,
    output: &mut dyn Write,
) -> std::io::Result<()> {
    for paragraph in paragraphs {
        let level = if paragraph.level == 0 {
            String::new()
        } else {
            format!(" level {}", paragraph.level)
        };
        let style = paragraph
            .style
            .as_deref()
            .map(|s| format!(" {{.{s}}}"))
            .unwrap_or_default();
        writeln!(output)?;
        writeln!(
            output,
            "{indent}paragraph {}{level}{style}: \"{}\"",
            paragraph.number,
            shorten(&paragraph.text, 60)
        )?;
        write_properties(&paragraph.properties, &format!("{indent}  "), output, None)?;
        for run in &paragraph.runs {
            let styles = run
                .styles
                .as_ref()
                .map(|list| {
                    format!(
                        " {}",
                        list.iter()
                            .map(|name| format!(".{name}"))
                            .collect::<Vec<_>>()
                            .join(" ")
                    )
                })
                .unwrap_or_default();
            let field = run
                .field
                .as_deref()
                .map(|f| format!(" ${{{f}}}"))
                .unwrap_or_default();
            writeln!(
                output,
                "{indent}  run \"{}\"{styles}{field}",
                shorten(&run.text, 50)
            )?;
            write_properties(&run.properties, &format!("{indent}    "), output, None)?;
        }
    }
    Ok(())
}

fn slim_detail(detail: &ElementDetail) -> CliElement {
    CliElement {
        slide: detail.slide.clone(),
        id: detail.id.clone(),
        owner: detail.owner.clone(),
        kind: detail.kind.clone(),
        role: detail.role.clone(),
        origin: detail.origin.clone(),
        properties: slim_properties(&detail.properties),
        paragraphs: detail
            .paragraphs
            .as_ref()
            .map(|list| list.iter().map(slim_paragraph).collect()),
        cells: detail.cells.as_ref().map(|cells| {
            cells
                .iter()
                .map(|cell| CliCell {
                    row: cell.row,
                    column: cell.column,
                    rows: cell.rows,
                    columns: cell.columns,
                    text: cell.text.clone(),
                    properties: slim_properties(&cell.properties),
                    paragraphs: cell.paragraphs.iter().map(slim_paragraph).collect(),
                    trace: cell.trace.clone(),
                })
                .collect()
        }),
    }
}

fn slim_paragraph(paragraph: &ParagraphEntry) -> CliParagraph {
    CliParagraph {
        number: paragraph.number,
        text: paragraph.text.clone(),
        level: paragraph.level,
        style: paragraph.style.clone(),
        properties: slim_properties(&paragraph.properties),
        runs: paragraph
            .runs
            .iter()
            .map(|run| CliRun {
                text: run.text.clone(),
                styles: run.styles.clone(),
                field: run.field.clone(),
                properties: slim_properties(&run.properties),
                trace: run.trace.clone(),
            })
            .collect(),
    }
}

fn slim_properties(properties: &[PropertyEntry]) -> Vec<CliProperty> {
    properties
        .iter()
        .map(|p| CliProperty {
            key: p.key.clone(),
            value: p.value.clone(),
            display: if p.redundant_display {
                None
            } else {
                Some(p.display.clone())
            },
            origin: p.origin.clone(),
        })
        .collect()
}

fn plain_text(paragraphs: &[SceneParagraph]) -> String {
    paragraphs
        .iter()
        .map(SceneParagraph::plain_text)
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" / ")
}

pub fn shorten(text: &str, length: usize) -> String {
    if text.encode_utf16().count() <= length {
        return text.to_string();
    }
    let limit = length.saturating_sub(1);
    let mut utf16_len = 0usize;
    let mut byte_end = 0usize;
    for ch in text.chars() {
        let w = ch.len_utf16();
        if utf16_len + w > limit {
            break;
        }
        utf16_len += w;
        byte_end += ch.len_utf8();
    }
    format!("{}…", &text[..byte_end])
}

fn format_numbers(numbers: &[f64]) -> String {
    let parts: Vec<String> = numbers.iter().map(|&n| format_g3(n)).collect();
    format!("[{}]", parts.join(", "))
}
