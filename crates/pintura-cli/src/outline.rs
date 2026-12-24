use std::collections::HashMap;
use std::io::Write;
use std::path::Path;

use pintura_model::{Chart, Presentation, Rejection, Slide, SlideSelection};
use pintura_scene::{SceneBuilder, SceneItem, SceneParagraph, SceneTable};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlineSlide {
    pub number: i32,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub elements: Vec<OutlineElement>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pick: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rejected: Option<Rejection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlineElement {
    pub id: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paragraphs: Option<Vec<OutlineParagraph>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chart: Option<OutlineChart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<OutlineTable>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlineTable {
    pub stem: String,
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlineParagraph {
    pub level: i32,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlineChart {
    pub stem: String,
    #[serde(rename = "type")]
    pub chart_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub categories: Vec<String>,
    pub series: Vec<OutlineSeries>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlineSeries {
    pub name: String,
    pub values: Vec<Option<String>>,
}

pub struct Outline;

impl Outline {
    pub fn write(
        presentation: &Presentation,
        json: bool,
        output: &mut dyn Write,
        only: Option<&SlideSelection>,
    ) -> Result<i32, String> {
        let slides: Vec<&Slide> = match only {
            None => presentation.offered(),
            Some(sel) => presentation.named(sel).map_err(|e| e.to_string())?,
        };
        let outline: Vec<OutlineSlide> = slides
            .into_iter()
            .map(|slide| Self::build(presentation, slide))
            .collect();
        let exit = if outline.iter().any(|slide| slide.error.is_some()) {
            1
        } else {
            0
        };
        if json {
            let text = pintura_model::json::to_string(&outline).map_err(|e| e.to_string())?;
            writeln!(output, "{text}").map_err(|e| e.to_string())?;
            return Ok(exit);
        }
        let mut section: Option<String> = None;
        let mut pick: Option<String> = None;
        for slide in &outline {
            if slide.section != section {
                section = slide.section.clone();
                writeln!(output, "   {}", section.as_deref().unwrap_or(""))
                    .map_err(|e| e.to_string())?;
            }
            if let Some(slide_pick) = slide.pick.as_deref() {
                if pick.as_deref() != Some(slide_pick) {
                    writeln!(
                        output,
                        "   pick {slide_pick}, waiting on the reviewer to keep one of:"
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
            pick = slide.pick.clone();
            let rhs = match &slide.error {
                Some(err) => format!("error: {err}"),
                None => slide.title.clone().unwrap_or_default(),
            };
            let line = format!("{:>2} {}  {}", slide.number, slide.id, rhs);
            writeln!(output, "{}", line.trim_end()).map_err(|e| e.to_string())?;
            if let Some(intent) = &slide.intent {
                writeln!(output, "     intent: {intent}").map_err(|e| e.to_string())?;
            }
            if let Some(rejected) = &slide.rejected {
                let why = rejected
                    .why
                    .as_deref()
                    .map(|w| format!(": {w}"))
                    .unwrap_or_default();
                writeln!(output, "     rejected in pick {}{why}", rejected.pick)
                    .map_err(|e| e.to_string())?;
            }
            for element in &slide.elements {
                write_element(element, output).map_err(|e| e.to_string())?;
            }
        }
        Ok(exit)
    }

    pub fn build(presentation: &Presentation, slide: &Slide) -> OutlineSlide {
        let intent = slide.pick.as_deref().and_then(|pick_id| {
            presentation
                .picks
                .iter()
                .find(|p| p.id == pick_id)
                .and_then(|p| p.variants.iter().find(|v| v.slide == slide.id))
                .map(|v| v.intent.clone())
        });
        if let Some(err) = &slide.error {
            return OutlineSlide {
                number: slide.number,
                id: slide.id.clone(),
                section: slide.section.clone(),
                title: None,
                elements: Vec::new(),
                pick: slide.pick.clone(),
                intent,
                rejected: slide.rejected.clone(),
                error: Some(err.to_string()),
            };
        }
        let scene = SceneBuilder::build(presentation, slide)
            .expect("slide without error must build scene");
        let read_items: Vec<&SceneItem> = scene.items.iter().filter(|item| read(item)).collect();
        let elements: Vec<OutlineElement> = reading_order(read_items)
            .into_iter()
            .filter_map(|item| element(presentation, item))
            .collect();
        let title = replace_line_endings(&SceneBuilder::title(presentation, slide), " ");
        OutlineSlide {
            number: slide.number,
            id: slide.id.clone(),
            section: slide.section.clone(),
            title: if title.is_empty() { None } else { Some(title) },
            elements,
            pick: slide.pick.clone(),
            intent,
            rejected: slide.rejected.clone(),
            error: None,
        }
    }
}

fn read(item: &SceneItem) -> bool {
    item.role.as_deref() == Some("placeholder")
        || (item.role.is_none()
            && item.owner == "slide"
            && item.element.as_ref().and_then(|e| e.decorative) != Some(true))
}

fn reading_order<'a>(items: Vec<&'a SceneItem>) -> Vec<&'a SceneItem> {
    struct Framed<'a> {
        item: &'a SceneItem,
        rect: [f64; 4],
    }

    let mut framed: Vec<Framed<'a>> = items
        .into_iter()
        .map(|item| {
            let rect = item
                .frame()
                .map(|f| [f.rect[0], f.rect[1], f.rect[2], f.rect[3]])
                .unwrap_or([0.0, 0.0, 0.0, 0.0]);
            Framed { item, rect }
        })
        .collect();
    framed.sort_by(|a, b| {
        a.rect[1]
            .total_cmp(&b.rect[1])
            .then_with(|| a.rect[0].total_cmp(&b.rect[0]))
    });

    let mut ordered = Vec::with_capacity(framed.len());
    let mut start = 0usize;
    while start < framed.len() {
        let mut bottom = framed[start].rect[1] + framed[start].rect[3];
        let mut end = start + 1;
        while end < framed.len() && framed[end].rect[1] < bottom {
            bottom = bottom.max(framed[end].rect[1] + framed[end].rect[3]);
            end += 1;
        }
        let mut row: Vec<&Framed<'a>> = framed[start..end].iter().collect();
        row.sort_by(|a, b| {
            a.rect[0]
                .total_cmp(&b.rect[0])
                .then_with(|| a.rect[1].total_cmp(&b.rect[1]))
        });
        ordered.extend(row.into_iter().map(|entry| entry.item));
        start = end;
    }
    ordered
}

fn element(presentation: &Presentation, item: &SceneItem) -> Option<OutlineElement> {
    let kind = item.role.clone().unwrap_or_else(|| item.kind.clone());
    if let Some(chart) = &item.chart {
        return Some(OutlineElement {
            id: item.id.clone(),
            kind,
            paragraphs: None,
            chart: Some(build_chart(presentation, item, chart)),
            table: None,
            picture: None,
        });
    }
    if let Some(table) = &item.table {
        let stem = item
            .element
            .as_ref()
            .and_then(|e| e.table.clone())
            .unwrap_or_default();
        return Some(OutlineElement {
            id: item.id.clone(),
            kind,
            paragraphs: None,
            chart: None,
            table: Some(OutlineTable {
                stem,
                rows: table_rows(table),
            }),
            picture: None,
        });
    }
    if let Some(path) = item.element.as_ref().and_then(|e| e.picture.as_deref()) {
        let fallback = Path::new(path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(path);
        let picture = item
            .element
            .as_ref()
            .and_then(|e| e.alt.as_deref())
            .unwrap_or(fallback)
            .to_string();
        return Some(OutlineElement {
            id: item.id.clone(),
            kind,
            paragraphs: None,
            chart: None,
            table: None,
            picture: Some(picture),
        });
    }
    let paragraphs: Vec<OutlineParagraph> = item
        .paragraphs
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|p| OutlineParagraph {
            level: p.level,
            text: replace_line_endings(&p.plain_text(), " "),
        })
        .filter(|p| !p.text.trim().is_empty())
        .collect();
    if paragraphs.is_empty() {
        None
    } else {
        Some(OutlineElement {
            id: item.id.clone(),
            kind,
            paragraphs: Some(paragraphs),
            chart: None,
            table: None,
            picture: None,
        })
    }
}

fn table_rows(table: &SceneTable) -> Vec<Vec<String>> {
    if table.cells.is_empty() {
        return Vec::new();
    }
    let mut first: HashMap<(i32, i32), String> = HashMap::with_capacity(table.cells.len());
    let mut top = i32::MAX;
    let mut left = i32::MAX;
    let mut bottom = i32::MIN;
    let mut right = i32::MIN;
    for cell in &table.cells {
        first.insert((cell.row, cell.column), join_paragraphs(&cell.paragraphs));
        top = top.min(cell.row);
        left = left.min(cell.column);
        bottom = bottom.max(cell.row + cell.rows - 1);
        right = right.max(cell.column + cell.columns - 1);
    }
    (top..=bottom)
        .map(|row| {
            (left..=right)
                .map(|column| first.get(&(row, column)).cloned().unwrap_or_default())
                .collect()
        })
        .collect()
}

fn build_chart(presentation: &Presentation, item: &SceneItem, chart: &Chart) -> OutlineChart {
    let title = item
        .properties
        .get("title")
        .and_then(|r| r.value.as_str())
        .map(str::to_string);
    let spell = |series_name: &str, value: f64| -> String {
        if let Some(name) = item.series_label_format(series_name, None, true) {
            if let Some(format) = presentation.theme.styles.formats.get(name) {
                if format.date.is_none() {
                    return format.spell(value);
                }
            }
        }
        format_g3(value)
    };
    let series = chart
        .series
        .iter()
        .map(|s| OutlineSeries {
            name: s.name.clone(),
            values: s
                .values
                .iter()
                .map(|v| v.map(|number| spell(&s.name, number)))
                .collect(),
        })
        .collect();
    OutlineChart {
        stem: chart.id.clone(),
        chart_type: chart.chart_type.clone(),
        title,
        categories: chart.categories.clone(),
        series,
    }
}

fn join_paragraphs(paragraphs: &[SceneParagraph]) -> String {
    paragraphs
        .iter()
        .map(SceneParagraph::plain_text)
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" / ")
}

fn write_element(element: &OutlineElement, output: &mut dyn Write) -> std::io::Result<()> {
    const INDENT: &str = "     ";
    const NESTED: &str = "       ";
    if let Some(chart) = &element.chart {
        let title = chart
            .title
            .as_deref()
            .map(|t| format!(", titled {t}"))
            .unwrap_or_default();
        writeln!(
            output,
            "{INDENT}{}: chart {}, {}{title}",
            element.id, chart.stem, chart.chart_type
        )?;
        writeln!(output, "{NESTED}categories: {}", chart.categories.join(" | "))?;
        for series in &chart.series {
            let vals: Vec<&str> = series
                .values
                .iter()
                .map(|v| v.as_deref().unwrap_or("–"))
                .collect();
            writeln!(output, "{NESTED}{}: {}", series.name, vals.join(" | "))?;
        }
        return Ok(());
    }
    if let Some(table) = &element.table {
        writeln!(output, "{INDENT}{}: table {}", element.id, table.stem)?;
        for row in &table.rows {
            let line = format!("{NESTED}{}", row.join(" | "));
            writeln!(output, "{}", line.trim_end())?;
        }
        return Ok(());
    }
    if let Some(picture) = &element.picture {
        writeln!(output, "{INDENT}{}: picture {picture}", element.id)?;
        return Ok(());
    }
    let paragraphs = element.paragraphs.as_deref().unwrap_or(&[]);
    if paragraphs.len() == 1 && paragraphs[0].level == 0 {
        writeln!(output, "{INDENT}{}: {}", element.id, paragraphs[0].text)?;
        return Ok(());
    }
    writeln!(output, "{INDENT}{}", element.id)?;
    for paragraph in paragraphs {
        let bullet = if paragraph.level == 0 {
            String::new()
        } else {
            format!("{}- ", " ".repeat(2 * (paragraph.level as usize - 1)))
        };
        writeln!(output, "{NESTED}{bullet}{}", paragraph.text)?;
    }
    Ok(())
}

pub fn replace_line_endings(text: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push_str(replacement);
        } else if matches!(ch, '\n' | '\u{0085}' | '\u{2028}' | '\u{2029}') {
            out.push_str(replacement);
        } else {
            out.push(ch);
        }
    }
    out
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
