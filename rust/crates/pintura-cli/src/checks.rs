use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

use indexmap::{IndexMap, IndexSet};
use pintura_model::{
    ColorMath, Element, LoadError, NumberFormat, Presentation, PropertyLayer, PropertyValue,
    Revisions, Slide, SlideSelection, TextProperties, Theme, full_path, full_path_from, json,
    svg_paint,
};
use pintura_scene::{SceneBuilder, SceneItem, SlideScene};
use serde::{Deserialize, Serialize};

use crate::export_gaps::ExportGaps;

const OVERFLOW_TOLERANCE: f64 = 0.5;
const MEETS: f64 = 0.5;
const BUILT_IN_MARGIN: f64 = 0.05;
const NEAR_MISS: f64 = 3.0;
const UNEVEN: f64 = 2.0;
const LANE_GAP: f64 = 24.0;
const AXIS_CLEARANCE: f64 = 3.0;
const MINIMUM_CONTRAST: f64 = 1.8;
const AGREEING: usize = 2;
const REPEATED_ON: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub level: String,
    pub kind: String,
    #[serde(rename = "where")]
    pub where_at: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slide: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
}

impl Finding {
    pub fn new(
        level: impl Into<String>,
        kind: impl Into<String>,
        where_at: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            level: level.into(),
            kind: kind.into(),
            where_at: where_at.into(),
            message: message.into(),
            slide: None,
            file: None,
            line: None,
            topic: None,
        }
    }

    pub fn from_load_error(error: &LoadError, where_at: &str) -> Self {
        Self {
            level: "error".to_string(),
            kind: "structure".to_string(),
            where_at: where_at.to_string(),
            message: error.problem.clone(),
            slide: None,
            file: Some(error.origin.file.clone()),
            line: Some(error.origin.line),
            topic: Some(error.topic.clone()),
        }
    }
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.file {
            None => write!(f, "{}", self.message),
            Some(file) => write!(
                f,
                "{} in {}:{}; see pintura --docs {}",
                self.message,
                file,
                self.line.unwrap_or(0),
                self.topic.as_deref().unwrap_or("")
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontSetting {
    pub wsl: bool,
    pub windows_fonts_visible: bool,
}

impl FontSetting {
    pub fn default_setting() -> &'static Self {
        static CACHED: OnceLock<FontSetting> = OnceLock::new();
        CACHED.get_or_init(|| Self::current(&font_folder_files()))
    }

    pub fn current<S: AsRef<str>>(font_files: &[S]) -> Self {
        let wsl = std::env::var_os("WSL_DISTRO_NAME").is_some();
        let windows_fonts_visible = font_files.iter().any(|f| {
            f.as_ref()
                .to_ascii_lowercase()
                .starts_with("/mnt/c/windows/fonts/")
        });
        Self {
            wsl,
            windows_fonts_visible,
        }
    }
}

fn font_folder_files() -> Vec<String> {
    if !cfg!(target_os = "linux") {
        return Vec::new();
    }
    let Ok(output) = Command::new("fc-list")
        .args(["--format", "%{file}\n"])
        .output()
    else {
        return Vec::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Measurement {
    pub fonts: Vec<FontMeasure>,
    pub boxes: Vec<BoxMeasure>,
    pub charts: Option<Vec<ChartMeasure>>,
    pub pictures: Option<Vec<PictureMeasure>>,
    pub contrasts: Option<Vec<ContrastMeasure>>,
}

impl Measurement {
    pub fn empty() -> Self {
        Self::default()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FontMeasure {
    pub family: String,
    pub available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoxMeasure {
    pub slide: String,
    pub id: String,
    pub owner: String,
    pub fit: String,
    pub lines: i32,
    pub paragraphs: Vec<i32>,
    pub overflow: f64,
    pub scale: Option<f64>,
    pub height: Option<f64>,
    pub kind: String,
    pub rows: Option<Vec<f64>>,
    pub ink: Option<Vec<Vec<f64>>>,
    pub tight: Option<f64>,
    pub runts: Option<Vec<Runt>>,
    pub left: Option<f64>,
    pub width: Option<f64>,
}

impl BoxMeasure {
    pub fn new(
        slide: impl Into<String>,
        id: impl Into<String>,
        owner: impl Into<String>,
        fit: impl Into<String>,
        lines: i32,
        paragraphs: Vec<i32>,
        overflow: f64,
        scale: Option<f64>,
        height: Option<f64>,
    ) -> Self {
        Self {
            slide: slide.into(),
            id: id.into(),
            owner: owner.into(),
            fit: fit.into(),
            lines,
            paragraphs,
            overflow,
            scale,
            height,
            kind: "text".to_string(),
            rows: None,
            ink: None,
            tight: None,
            runts: None,
            left: None,
            width: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Runt {
    pub paragraph: usize,
    pub text: String,
    pub row: Option<i32>,
    pub column: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartMeasure {
    pub slide: String,
    pub id: String,
    pub labels: Vec<ChartLabel>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContrastMeasure {
    pub slide: String,
    pub id: String,
    pub owner: String,
    pub text: String,
    pub color: String,
    pub backdrop: String,
    pub size: f64,
    pub bold: bool,
    pub part: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PictureMeasure {
    pub slide: String,
    pub id: String,
    pub owner: String,
    pub drawn: Vec<f64>,
    pub margins: Option<Vec<f64>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartLabel {
    pub text: String,
    pub rect: Vec<f64>,
    pub clipped: bool,
    pub moved: Option<String>,
    pub part: Option<String>,
}

struct Scenes<'a> {
    presentation: &'a Presentation,
    built: HashMap<String, SlideScene>,
}

impl<'a> Scenes<'a> {
    fn new(presentation: &'a Presentation) -> Self {
        Self {
            presentation,
            built: HashMap::new(),
        }
    }

    fn of(&mut self, slide: &Slide) -> &SlideScene {
        if !self.built.contains_key(&slide.id) {
            let scene = SceneBuilder::build(self.presentation, slide)
                .expect("slide without error must build scene");
            self.built.insert(slide.id.clone(), scene);
        }
        &self.built[&slide.id]
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CheckReport {
    errors: usize,
    warnings: usize,
    findings: Vec<Finding>,
}

pub struct CheckRunner;

impl CheckRunner {
    pub fn run(
        root: &Path,
        export: bool,
        only: Option<&SlideSelection>,
        json_out: bool,
        output: &mut dyn Write,
    ) -> Result<i32, String> {
        let presentation = match pintura_loader::load_presentation(root, None, None, None) {
            Ok(p) => p,
            Err(err) => {
                let findings = vec![Finding::from_load_error(&err, "presentation")];
                return report(&findings, json_out, output);
            }
        };
        let findings = Checks::all(
            &presentation,
            &Measurement::empty(),
            FontSetting::default_setting(),
            export,
        );
        let filtered = named(findings, &presentation, only)?;
        report(&filtered, json_out, output)
    }
}

fn named(
    findings: Vec<Finding>,
    presentation: &Presentation,
    only: Option<&SlideSelection>,
) -> Result<Vec<Finding>, String> {
    let Some(sel) = only else {
        return Ok(findings);
    };
    let picked: HashSet<String> = presentation
        .named(sel)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|s| s.id.clone())
        .collect();
    Ok(findings
        .into_iter()
        .filter(|finding| match &finding.slide {
            None => finding.level == "error",
            Some(slide) => picked.contains(slide),
        })
        .collect())
}

fn report(findings: &[Finding], json_out: bool, output: &mut dyn Write) -> Result<i32, String> {
    let errors = findings.iter().filter(|f| f.level == "error").count();
    let warnings = findings.len() - errors;
    if json_out {
        let payload = CheckReport {
            errors,
            warnings,
            findings: findings.to_vec(),
        };
        let text = json::to_string(&payload).map_err(|e| e.to_string())?;
        writeln!(output, "{text}").map_err(|e| e.to_string())?;
    } else {
        write_findings(findings, output).map_err(|e| e.to_string())?;
        if findings.is_empty() {
            writeln!(output, "no findings").map_err(|e| e.to_string())?;
        } else {
            let err_word = if errors == 1 { "error" } else { "errors" };
            let warn_word = if warnings == 1 { "warning" } else { "warnings" };
            writeln!(output, "{errors} {err_word}, {warnings} {warn_word}")
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(if errors > 0 { 1 } else { 0 })
}

fn write_findings(findings: &[Finding], output: &mut dyn Write) -> std::io::Result<()> {
    let width = findings
        .iter()
        .map(|f| f.where_at.chars().count())
        .max()
        .unwrap_or(0);
    for finding in findings {
        writeln!(
            output,
            "{:<8} {:<width$}  {finding}",
            finding.level, finding.where_at
        )?;
    }
    Ok(())
}

pub struct Checks;

impl Checks {
    pub fn since(before: &[Finding], after: &[Finding]) -> (Vec<Finding>, Vec<Finding>) {
        let mut unmatched = before.to_vec();
        let mut remaining = Vec::new();
        for finding in after {
            if let Some(pos) = unmatched.iter().position(|b| b == finding) {
                unmatched.remove(pos);
            } else {
                remaining.push(finding.clone());
            }
        }
        let mut introduced = Vec::new();
        for finding in remaining {
            if let Some(pos) = unmatched.iter().position(|candidate| {
                candidate.level == finding.level
                    && candidate.kind == finding.kind
                    && candidate.where_at == finding.where_at
            }) {
                unmatched.remove(pos);
            } else {
                introduced.push(finding);
            }
        }
        (introduced, unmatched)
    }

    pub fn all(
        presentation: &Presentation,
        measurement: &Measurement,
        fonts: &FontSetting,
        export: bool,
    ) -> Vec<Finding> {
        let mut scenes = Scenes::new(presentation);
        let mut findings = Self::structure_with_scenes(presentation, &mut scenes);
        findings.extend(Self::text(
            measurement,
            fonts,
            presentation.theme.checks.shrink,
        ));
        findings.extend(Self::contrast(measurement));
        findings.extend(Self::geometry_with_scenes(
            presentation,
            Some(measurement),
            &mut scenes,
        ));
        findings.extend(Self::consistency_with_scenes(presentation, &mut scenes));
        findings.extend(Self::comments_with_scenes(presentation, &mut scenes));
        findings.extend(Self::picks(presentation));
        if export {
            findings.extend(Self::export_with_scenes(
                presentation,
                Some(measurement),
                &mut scenes,
            ));
        }
        findings
    }

    pub fn structure(presentation: &Presentation) -> Vec<Finding> {
        let mut scenes = Scenes::new(presentation);
        Self::structure_with_scenes(presentation, &mut scenes)
    }

    pub fn structure_error(error: &LoadError, where_at: &str) -> Finding {
        Finding::from_load_error(error, where_at)
    }

    fn structure_with_scenes(
        presentation: &Presentation,
        scenes: &mut Scenes<'_>,
    ) -> Vec<Finding> {
        let offered = presentation.offered();
        let mut findings = Vec::new();
        for slide in &offered {
            if let Some(err) = &slide.error {
                let mut f = Finding::from_load_error(err, &slide.id);
                f.slide = Some(slide.id.clone());
                findings.push(f);
            }
        }
        for slide in &offered {
            if slide.error.is_none() {
                findings.extend(flattened(presentation, slide, scenes));
            }
        }
        findings.extend(unreferenced(presentation));
        findings
    }

    pub fn comments(presentation: &Presentation) -> Vec<Finding> {
        let mut scenes = Scenes::new(presentation);
        Self::comments_with_scenes(presentation, &mut scenes)
    }

    fn comments_with_scenes(
        presentation: &Presentation,
        scenes: &mut Scenes<'_>,
    ) -> Vec<Finding> {
        let mut findings = untracked(
            presentation,
            "comments",
            &[
                (
                    "comments.yaml",
                    "a thread resolved from it leaves no history",
                ),
                (
                    "comments-resolved.yaml",
                    "the resolved threads in it have no history",
                ),
            ],
        );
        for comment in &presentation.comments {
            let slide = presentation.find(&comment.slide);
            let mut problem: Option<String> = None;
            let mut where_at = comment.slide.clone();
            if slide.is_none() {
                problem = Some(format!(
                    "comment {} is on slide {}, which no longer exists; move it to a slide or resolve it",
                    comment.id, comment.slide
                ));
            } else if let Some(element) = &comment.element {
                let s = slide.unwrap();
                if s.error.is_none()
                    && scenes.of(s).items.iter().all(|item| item.id != *element)
                {
                    where_at = format!("{}/{}", comment.slide, element);
                    problem = Some(format!(
                        "comment {} is on element {}, which no longer exists; move it to an element or resolve it",
                        comment.id, element
                    ));
                }
            }
            if let Some(msg) = problem {
                let mut f = Finding::new("warning", "comments", where_at, msg);
                f.slide = slide.map(|s| s.id.clone());
                f.file = Some(comment.origin.file.clone());
                f.line = Some(comment.origin.line);
                f.topic = Some("comments".to_string());
                findings.push(f);
            }
        }
        findings
    }

    pub fn text(
        measurement: &Measurement,
        fonts: &FontSetting,
        shrink_limit: Option<f64>,
    ) -> Vec<Finding> {
        let mut candidates = Vec::new();
        for box_m in &measurement.boxes {
            if box_m.kind == "table" && box_m.overflow > OVERFLOW_TOLERANCE {
                candidates.push(box_candidate(
                    box_m,
                    "error",
                    "overflow",
                    format!(
                        "its rows grow {{up to }} {}pt past the bottom of its frame",
                        points(box_m.overflow)
                    )
                    .replace("} ", "}"),
                    box_m.overflow,
                ));
            } else if box_m.overflow > OVERFLOW_TOLERANCE {
                let message = if box_m.fit == "shrink" {
                    format!(
                        "text overflows its box by {{up to }}{}pt even shrunk to {}",
                        points(box_m.overflow),
                        percent(box_m.scale.unwrap_or(1.0))
                    )
                } else {
                    let lines_word = if box_m.lines == 1 { "line" } else { "lines" };
                    format!(
                        "text runs past its frame by {{up to }}{}pt, at {} {lines_word}",
                        points(box_m.overflow),
                        box_m.lines
                    )
                };
                candidates.push(box_candidate(
                    box_m,
                    "error",
                    "overflow",
                    message,
                    box_m.overflow,
                ));
            } else if let Some(tight) = box_m.tight.filter(|&t| t > OVERFLOW_TOLERANCE) {
                candidates.push(box_candidate(
                    box_m,
                    "warning",
                    "tight",
                    format!(
                        "text barely fits its frame's width: set 1% wider, as another browser or PowerPoint may, it wraps {{up to }}{}pt past the frame",
                        points(tight)
                    ),
                    tight,
                ));
            } else if let (Some(limit), Some(scale)) = (shrink_limit, box_m.scale) {
                if scale * 100.0 < limit - 0.05 {
                    candidates.push(box_candidate(
                        box_m,
                        "warning",
                        "shrink",
                        format!(
                            "text shrunk to {{as little as }}{}, below the theme's {}%",
                            percent(scale),
                            points(limit)
                        ),
                        -scale,
                    ));
                }
            }
        }
        for box_m in measurement
            .boxes
            .iter()
            .filter(|b| b.runts.as_ref().is_some_and(|r| !r.is_empty()))
        {
            let runts = box_m.runts.as_ref().unwrap();
            let lines: Vec<String> = runts
                .iter()
                .map(|runt| {
                    let word_count = runt
                        .text
                        .split([' ', '\t'])
                        .filter(|s| !s.is_empty())
                        .count();
                    let words = if word_count == 1 {
                        "one word"
                    } else {
                        "two words"
                    };
                    let paragraph = if runt.paragraph == 0 {
                        String::new()
                    } else {
                        format!("paragraph {} of ", runt.paragraph + 1)
                    };
                    let what = match (runt.row, runt.column) {
                        (Some(row), Some(col)) => {
                            format!("{paragraph}the cell at row {row}, column {col}")
                        }
                        _ => {
                            if box_m.paragraphs.len() == 1 {
                                "text".to_string()
                            } else {
                                format!("paragraph {}", runt.paragraph + 1)
                            }
                        }
                    };
                    format!(
                        "{what} wraps onto a last line of {words}, \"{}\"",
                        runt.text
                    )
                })
                .collect();
            candidates.push(box_candidate(
                box_m,
                "warning",
                "runt",
                lines.join("; "),
                runts.len() as f64,
            ));
        }
        let mut findings = collapse(candidates);
        for font in measurement.fonts.iter().filter(|f| !f.available) {
            let mut message =
                "isn't installed or in the theme's fonts/, so the text in it was drawn in a fallback font"
                    .to_string();
            if fonts.wsl && !fonts.windows_fonts_visible {
                message.push_str(
                    "; to use the Windows fonts, add <dir>/mnt/c/Windows/Fonts</dir> inside <fontconfig> in /etc/fonts/local.conf and run fc-cache -f",
                );
            }
            findings.push(Finding::new(
                "warning",
                "text",
                format!("font {}", font.family),
                message,
            ));
        }
        findings
    }

    pub fn contrast(measurement: &Measurement) -> Vec<Finding> {
        let mut filtered: Vec<(&ContrastMeasure, f64)> = measurement
            .contrasts
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .map(|text| (text, ColorMath::contrast(&text.color, &text.backdrop)))
            .filter(|&(_, ratio)| ratio < MINIMUM_CONTRAST - 0.005)
            .collect();
        filtered.sort_by(|a, b| a.1.total_cmp(&b.1));

        let mut groups: IndexMap<(String, String), Vec<(&ContrastMeasure, f64)>> = IndexMap::new();
        for (text, ratio) in filtered {
            groups
                .entry((text.slide.clone(), text.id.clone()))
                .or_default()
                .push((text, ratio));
        }

        let mut candidates = Vec::new();
        for (_, group) in groups {
            let (faintest, ratio) = group[0];
            let what = match faintest.part.as_deref() {
                Some("label") => "data label",
                None => "text",
                Some(_) => "axis label",
            };
            let mut distinct_texts: IndexSet<&str> = IndexSet::new();
            for (item, _) in &group {
                distinct_texts.insert(&item.text);
            }
            let others = if distinct_texts.len() > 1 {
                format!(", and {} more like it", distinct_texts.len() - 1)
            } else {
                String::new()
            };
            let key = if faintest.owner == "slide" {
                format!("contrast/{}/{}", faintest.slide, faintest.id)
            } else {
                format!("contrast/{}/{}", faintest.owner, faintest.id)
            };
            let mut finding = Finding::new(
                "warning",
                "text",
                format!("{}/{}", faintest.slide, faintest.id),
                format!(
                    "its {what} \"{}\", {} on {}, has a contrast of {}:1, below {}:1{others}",
                    snippet(&faintest.text),
                    faintest.color,
                    faintest.backdrop,
                    points(ratio),
                    points(MINIMUM_CONTRAST)
                ),
            );
            finding.slide = Some(faintest.slide.clone());
            candidates.push(Candidate {
                key,
                owner: faintest.owner.clone(),
                finding,
                worst: -ratio,
            });
        }
        collapse(candidates)
    }

    pub fn geometry(
        presentation: &Presentation,
        measurement: Option<&Measurement>,
    ) -> Vec<Finding> {
        let mut scenes = Scenes::new(presentation);
        Self::geometry_with_scenes(presentation, measurement, &mut scenes)
    }

    fn geometry_with_scenes(
        presentation: &Presentation,
        measurement: Option<&Measurement>,
        scenes: &mut Scenes<'_>,
    ) -> Vec<Finding> {
        let mut measured: HashMap<(&str, &str), &BoxMeasure> = HashMap::new();
        if let Some(m) = measurement {
            for box_m in &m.boxes {
                measured
                    .entry((box_m.slide.as_str(), box_m.id.as_str()))
                    .or_insert(box_m);
            }
        }
        let mut pictures: HashMap<(&str, &str), &PictureMeasure> = HashMap::new();
        if let Some(m) = measurement {
            if let Some(pics) = &m.pictures {
                for pic in pics {
                    pictures
                        .entry((pic.slide.as_str(), pic.id.as_str()))
                        .or_insert(pic);
                }
            }
        }

        let mut candidates = Vec::new();
        for slide in presentation
            .offered()
            .into_iter()
            .filter(|s| s.error.is_none())
        {
            let scene = scenes.of(slide);
            let items = place(presentation, slide, scene, &measured, &pictures);
            let areas = areas_of(&presentation.theme, slide, scene);
            let backdrops = find_backdrops(&items);
            candidates.extend(wide_tables(presentation, slide, scene));
            candidates.extend(off_slide(presentation, slide, &items));
            candidates.extend(overlaps(slide, &items, &backdrops));
            candidates.extend(chart_labels(slide, &items, measurement));
            candidates.extend(pushed_labels(slide, &items, measurement));
            candidates.extend(labels_over_axes(slide, &items, measurement));
            candidates.extend(squeezed_axes(slide, &items, measurement));
            candidates.extend(crossings(slide, &items, &backdrops));
            candidates.extend(near_misses(slide, &items, &areas));
            candidates.extend(uneven_rows(slide, &items));
            candidates.extend(margins(slide, scene, &items, &pictures));
        }
        collapse(candidates)
    }

    pub fn consistency(presentation: &Presentation) -> Vec<Finding> {
        let mut scenes = Scenes::new(presentation);
        Self::consistency_with_scenes(presentation, &mut scenes)
    }

    fn consistency_with_scenes(
        presentation: &Presentation,
        scenes: &mut Scenes<'_>,
    ) -> Vec<Finding> {
        let mut findings = Vec::new();
        let slides: Vec<&Slide> = presentation
            .slides
            .iter()
            .filter(|s| s.error.is_none())
            .collect();
        let offered: Vec<&Slide> = presentation
            .offered()
            .into_iter()
            .filter(|s| s.error.is_none())
            .collect();
        for slide in &offered {
            findings.extend(moved(presentation, slide));
        }
        findings.extend(sizes(presentation, &slides, scenes));
        findings.extend(repeated_one_offs(&slides));
        for slide in &offered {
            findings.extend(totals(presentation, slide, scenes));
        }
        findings
    }

    pub fn picks(presentation: &Presentation) -> Vec<Finding> {
        let mut findings = untracked(
            presentation,
            "picks",
            &[
                ("picks.yaml", "a pick resolved from it leaves no record"),
                (
                    "picks-resolved.yaml",
                    "the picks resolved in it have no history",
                ),
            ],
        );
        for pick in &presentation.picks {
            let placed = presentation
                .slides
                .iter()
                .find(|s| s.pick.as_deref() == Some(&pick.id));
            let variants = pick
                .variants
                .iter()
                .map(|v| v.slide.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let (level, problem) = if pick.variants.len() < 2 {
                (
                    "error",
                    format!(
                        "pick {} offers only {variants}; offer two or three variants, or list the slide in slides",
                        pick.id
                    ),
                )
            } else if pick.variants.len() > 3 {
                (
                    "error",
                    format!(
                        "pick {} offers {} variants, {variants}; offer the three most different at most",
                        pick.id,
                        pick.variants.len()
                    ),
                )
            } else if placed.is_none() {
                (
                    "warning",
                    format!(
                        "pick {} isn't in slides; write - pick: {} where its slide goes",
                        pick.id, pick.id
                    ),
                )
            } else {
                (
                    "warning",
                    format!(
                        "pick {} waits on the reviewer to keep one of {variants}; the export draws {}",
                        pick.id, pick.variants[0].slide
                    ),
                )
            };
            let mut f = Finding::new(
                level,
                "picks",
                placed
                    .map(|s| s.id.clone())
                    .unwrap_or_else(|| pick.id.clone()),
                problem,
            );
            f.slide = placed.map(|s| s.id.clone());
            f.file = Some(pick.origin.file.clone());
            f.line = Some(pick.origin.line);
            f.topic = Some("picks".to_string());
            findings.push(f);
        }
        for slide in presentation
            .offered()
            .into_iter()
            .filter(|s| s.rejected.is_some())
        {
            let rejected = slide.rejected.as_ref().unwrap();
            let why = rejected
                .why
                .as_deref()
                .map(|w| format!(": {w}"))
                .unwrap_or_default();
            let message = if pintura_loader::PickFile::changed_since_rejected(presentation, slide)
            {
                format!(
                    "{} has changed since it was rejected in pick {}{why}; if this is the redo, delete rejected: {}",
                    slide.id, rejected.pick, rejected.pick
                )
            } else {
                format!(
                    "{} was rejected in pick {}{why}; redo it, then delete rejected: {}",
                    slide.id, rejected.pick, rejected.pick
                )
            };
            let mut f = Finding::new("warning", "picks", slide.id.clone(), message);
            f.slide = Some(slide.id.clone());
            f.file = Some(slide.origin.file.clone());
            f.line = Some(slide.origin.line);
            f.topic = Some("picks".to_string());
            findings.push(f);
        }
        findings
    }

    pub fn export(
        presentation: &Presentation,
        measurement: Option<&Measurement>,
    ) -> Vec<Finding> {
        let mut scenes = Scenes::new(presentation);
        Self::export_with_scenes(presentation, measurement, &mut scenes)
    }

    fn export_with_scenes(
        presentation: &Presentation,
        measurement: Option<&Measurement>,
        scenes: &mut Scenes<'_>,
    ) -> Vec<Finding> {
        let mut findings = Vec::new();
        let mut candidates = Vec::new();
        for slide in presentation
            .slides
            .iter()
            .filter(|s| s.error.is_none())
        {
            if let Some(layout) = presentation.theme.layouts.get(&slide.layout) {
                for gap in ExportGaps::for_slide(slide, layout) {
                    let mut f = Finding::new("warning", "export", slide.id.clone(), gap);
                    f.slide = Some(slide.id.clone());
                    findings.push(f);
                }
            }
            for item in &scenes.of(slide).items {
                let chart = measurement
                    .and_then(|m| m.charts.as_deref())
                    .and_then(|charts| {
                        charts
                            .iter()
                            .find(|c| c.slide == slide.id && c.id == item.id)
                    });
                let mut unique_gaps: IndexSet<String> = IndexSet::new();
                for gap in ExportGaps::for_item(item, &presentation.theme) {
                    unique_gaps.insert(gap);
                }
                if let Some(c) = chart {
                    for gap in clipped(c) {
                        unique_gaps.insert(gap);
                    }
                }
                for gap in unique_gaps {
                    let key = if item.owner == "slide" {
                        format!("{}/{}/{gap}", slide.id, item.id)
                    } else {
                        format!("{}/{}/{gap}", item.owner, item.id)
                    };
                    let mut f = Finding::new(
                        "warning",
                        "export",
                        format!("{}/{}", slide.id, item.id),
                        gap,
                    );
                    f.slide = Some(slide.id.clone());
                    candidates.push(Candidate {
                        key,
                        owner: item.owner.clone(),
                        finding: f,
                        worst: 0.0,
                    });
                }
            }
        }
        findings.extend(collapse(candidates));
        findings
    }
}

fn flattened(
    presentation: &Presentation,
    slide: &Slide,
    scenes: &mut Scenes<'_>,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    for item in &scenes.of(slide).items {
        if item.owner == "slide"
            && item.kind == "picture"
            && item.fill().is_some_and(|c| !c.is_none())
        {
            if let Some(pic_path) = item.element.as_ref().and_then(|e| e.picture_path.as_deref()) {
                if let Ok(text) = presentation.files.read_all_text(Path::new(pic_path)) {
                    if let Ok(paints) = svg_paint::paints(&text) {
                        if paints > 1 {
                            let mut f = Finding::new(
                                "warning",
                                "structure",
                                format!("{}/{}", slide.id, item.id),
                                format!("fill paints an SVG picture of {paints} colors in one"),
                            );
                            f.slide = Some(slide.id.clone());
                            findings.push(f);
                        }
                    }
                }
            }
        }
    }
    findings
}

fn unreferenced(presentation: &Presentation) -> Vec<Finding> {
    if presentation.root.is_empty() {
        return Vec::new();
    }
    let root = Path::new(&presentation.root);
    let ordered = |folder: &str, pattern: &str| -> Vec<String> {
        let mut list = presentation.files.files(&root.join(folder), pattern);
        list.sort_by(|a, b| {
            let na = Path::new(a)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("");
            let nb = Path::new(b)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("");
            na.cmp(nb)
        });
        list
    };

    let mut used_slides: HashSet<String> = presentation
        .offered()
        .into_iter()
        .map(|s| s.id.clone())
        .collect();
    for pick in &presentation.picks {
        for v in &pick.variants {
            used_slides.insert(v.slide.clone());
        }
    }

    let mut findings = Vec::new();
    for path in ordered("slides", "*.yaml") {
        let p = Path::new(&path);
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let stem = p.file_stem().and_then(|n| n.to_str()).unwrap_or("");
        if !used_slides.contains(stem) {
            let mut f = Finding::new(
                "warning",
                "structure",
                format!("slides/{name}"),
                format!("not in presentation.yaml or picks.yaml; delete it or add {stem} to slides"),
            );
            f.topic = Some("presentations".to_string());
            findings.push(f);
        }
    }

    if presentation
        .offered()
        .iter()
        .any(|slide| slide.error.is_some())
    {
        return findings;
    }

    for path in ordered("charts", "*.yaml") {
        let p = Path::new(&path);
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let stem = p.file_stem().and_then(|n| n.to_str()).unwrap_or("");
        if !presentation.charts.contains_key(stem) {
            let mut f = Finding::new(
                "warning",
                "structure",
                format!("charts/{name}"),
                "no slide, layout, or theme uses this chart; delete it",
            );
            f.topic = Some("charts".to_string());
            findings.push(f);
        }
    }

    for path in ordered("tables", "*.yaml") {
        let p = Path::new(&path);
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let stem = p.file_stem().and_then(|n| n.to_str()).unwrap_or("");
        if !presentation.tables.contains_key(stem) {
            let mut f = Finding::new(
                "warning",
                "structure",
                format!("tables/{name}"),
                "no slide, layout, or theme uses this table; delete it",
            );
            f.topic = Some("tables".to_string());
            findings.push(f);
        }
    }

    let mut used_csvs: HashSet<String> = HashSet::new();
    for chart in presentation.charts.values() {
        if !chart.data.is_empty() {
            let joined = full_path_from(Path::new(&chart.data), &root.join("charts"));
            used_csvs.insert(joined.to_string_lossy().into_owned());
        }
    }
    for table in presentation.tables.values() {
        if !table.data.is_empty() {
            let joined = full_path_from(Path::new(&table.data), &root.join("tables"));
            used_csvs.insert(joined.to_string_lossy().into_owned());
        }
    }

    for folder in ["charts", "tables"] {
        for path in ordered(folder, "*.csv") {
            let full = full_path(Path::new(&path)).to_string_lossy().into_owned();
            if !used_csvs.contains(&full) {
                let name = Path::new(&path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("");
                let mut f = Finding::new(
                    "warning",
                    "structure",
                    format!("{folder}/{name}"),
                    "no chart or table reads this CSV; delete it",
                );
                f.topic = Some(folder.to_string());
                findings.push(f);
            }
        }
    }
    findings
}

fn untracked(
    presentation: &Presentation,
    kind: &str,
    files: &[(&str, &str)],
) -> Vec<Finding> {
    if presentation.files.git_tree().is_some() || presentation.root.is_empty() {
        return Vec::new();
    }
    let root = Path::new(&presentation.root);
    let existing: Vec<(&str, &str)> = files
        .iter()
        .copied()
        .filter(|(name, _)| root.join(name).is_file())
        .collect();
    if existing.is_empty() || !Revisions::inside(root) {
        return Vec::new();
    }
    let mut args = vec!["ls-files", "-z", "--"];
    for (name, _) in &existing {
        args.push(name);
    }
    let Ok((exit, output, _)) = Revisions::run(root, &args) else {
        return Vec::new();
    };
    if exit != 0 {
        return Vec::new();
    }
    let tracked: HashSet<&str> = output.split('\0').filter(|s| !s.is_empty()).collect();
    let mut findings = Vec::new();
    for (name, problem) in existing {
        if !tracked.contains(name) {
            let mut f = Finding::new(
                "warning",
                kind,
                kind,
                format!("{name} isn't in git, so {problem}; commit it with the slides"),
            );
            f.topic = Some(kind.to_string());
            findings.push(f);
        }
    }
    findings
}

fn snippet(text: &str) -> String {
    let count = text.chars().count();
    if count <= 40 {
        text.to_string()
    } else {
        let prefix: String = text.chars().take(39).collect();
        format!("{}…", prefix.trim_end())
    }
}

fn box_candidate(
    box_m: &BoxMeasure,
    level: &str,
    check: &str,
    message: String,
    worst: f64,
) -> Candidate {
    let key = if box_m.owner == "slide" {
        format!("{check}/{}/{}", box_m.slide, box_m.id)
    } else {
        format!("{check}/{}/{}", box_m.owner, box_m.id)
    };
    let mut f = Finding::new(
        level,
        "text",
        format!("{}/{}", box_m.slide, box_m.id),
        message,
    );
    f.slide = Some(box_m.slide.clone());
    Candidate {
        key,
        owner: box_m.owner.clone(),
        finding: f,
        worst,
    }
}

fn clipped(chart: &ChartMeasure) -> Vec<String> {
    let mut clipped: IndexSet<&str> = IndexSet::new();
    for label in &chart.labels {
        if label.clipped {
            clipped.insert(&label.text);
        }
    }
    if clipped.is_empty() {
        return Vec::new();
    }
    let list: Vec<&str> = clipped.into_iter().collect();
    let labels = if list.len() == 1 {
        format!("axis label {}, so it cuts it", list[0])
    } else {
        let prefix = list[..list.len() - 1].join(", ");
        format!(
            "axis labels {prefix} and {}, so it cuts them",
            list[list.len() - 1]
        )
    };
    vec![format!(
        "PowerPoint can't narrow a chart's plot to fit its {labels} off at its edge"
    )]
}

struct Edge {
    name: &'static str,
    vertical: bool,
    at: f64,
    side: &'static str,
}

impl Edge {
    fn matches(&self, other: &Edge) -> bool {
        if self.vertical != other.vertical {
            return false;
        }
        if self.side == "across" || other.side == "across" {
            return matches!(self.side, "across" | "point")
                && matches!(other.side, "across" | "point");
        }
        self.side == other.side || self.side == "point" || other.side == "point"
    }
}

struct Placed {
    id: String,
    name: String,
    owner: String,
    rect: [f64; 4],
    line: Option<[[f64; 2]; 2]>,
    curve: bool,
    path: Option<Vec<[f64; 2]>>,
    ink: Option<Vec<[f64; 4]>>,
    tail: Option<[f64; 2]>,
    hulls: Option<Vec<Vec<(f64, f64)>>>,
    kind: Option<String>,
    rotate: f64,
    grown: bool,
    has_text: bool,
    left_inset: f64,
    sides: Option<HashSet<&'static str>>,
}

impl Placed {
    fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        owner: impl Into<String>,
        rect: [f64; 4],
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            owner: owner.into(),
            rect,
            line: None,
            curve: false,
            path: None,
            ink: None,
            tail: None,
            hulls: None,
            kind: None,
            rotate: 0.0,
            grown: false,
            has_text: false,
            left_inset: 0.0,
            sides: None,
        }
    }

    fn is_line(&self) -> bool {
        self.line.is_some() || self.curve
    }

    fn shows(&self, side: &str) -> bool {
        self.sides
            .as_ref()
            .is_none_or(|sides| sides.contains(side))
    }

    fn has_horizontal_centre(&self) -> bool {
        self.sides
            .as_ref()
            .is_none_or(|sides| !sides.contains("left") && !sides.contains("right"))
    }

    fn rotated(&self) -> bool {
        self.rotate != 0.0
    }

    fn left(&self) -> f64 {
        self.rect[0].min(self.rect[0] + self.rect[2])
    }

    fn top(&self) -> f64 {
        self.rect[1].min(self.rect[1] + self.rect[3])
    }

    fn right(&self) -> f64 {
        self.rect[0].max(self.rect[0] + self.rect[2])
    }

    fn bottom(&self) -> f64 {
        self.rect[1].max(self.rect[1] + self.rect[3])
    }

    fn width(&self) -> f64 {
        self.right() - self.left()
    }

    fn height(&self) -> f64 {
        self.bottom() - self.top()
    }

    fn centred(&self, other: &Placed, vertical: bool) -> bool {
        let centre = if vertical {
            self.left() + self.right()
        } else {
            self.top() + self.bottom()
        };
        let other_centre = if vertical {
            other.left() + other.right()
        } else {
            other.top() + other.bottom()
        };
        (centre - other_centre).abs() / 2.0 <= MEETS
    }

    fn reach(&self) -> (f64, f64, f64, f64) {
        let radians = self.rotate * std::f64::consts::PI / 180.0;
        let half_width = ((self.rect[2] * radians.cos()).abs()
            + (self.rect[3] * radians.sin()).abs())
            / 2.0;
        let half_height = ((self.rect[2] * radians.sin()).abs()
            + (self.rect[3] * radians.cos()).abs())
            / 2.0;
        let x = (self.left() + self.right()) / 2.0;
        let y = (self.top() + self.bottom()) / 2.0;
        let (mut left, mut top, mut right, mut bottom) = (
            x - half_width,
            y - half_height,
            x + half_width,
            y + half_height,
        );
        if let Some([tail_x, tail_y]) = self.tail {
            left = left.min(tail_x);
            top = top.min(tail_y);
            right = right.max(tail_x);
            bottom = bottom.max(tail_y);
        }
        (left, top, right, bottom)
    }

    fn contains(&self, other: &Placed) -> bool {
        other.left() >= self.left() - MEETS
            && other.top() >= self.top() - MEETS
            && other.right() <= self.right() + MEETS
            && other.bottom() <= self.bottom() + MEETS
    }

    fn edges(&self) -> Vec<Edge> {
        if let Some([start, end]) = self.line {
            let x = if start[0] == end[0] {
                "across"
            } else {
                "point"
            };
            let y = if start[1] == end[1] {
                "across"
            } else {
                "point"
            };
            return vec![
                Edge {
                    name: "start",
                    vertical: true,
                    at: start[0],
                    side: x,
                },
                Edge {
                    name: "start",
                    vertical: false,
                    at: start[1],
                    side: y,
                },
                Edge {
                    name: "end",
                    vertical: true,
                    at: end[0],
                    side: x,
                },
                Edge {
                    name: "end",
                    vertical: false,
                    at: end[1],
                    side: y,
                },
            ];
        }
        if self.curve {
            return Vec::new();
        }
        let mut out = Vec::new();
        if self.shows("left") {
            out.push(Edge {
                name: "left edge",
                vertical: true,
                at: self.left(),
                side: "left",
            });
        }
        if self.shows("right") {
            out.push(Edge {
                name: "right edge",
                vertical: true,
                at: self.right(),
                side: "right",
            });
        }
        if self.shows("top") {
            out.push(Edge {
                name: "top edge",
                vertical: false,
                at: self.top(),
                side: "top",
            });
        }
        if !self.grown && self.shows("bottom") {
            out.push(Edge {
                name: "bottom edge",
                vertical: false,
                at: self.bottom(),
                side: "bottom",
            });
        }
        out
    }

    fn report(
        &self,
        slide: &Slide,
        check: &str,
        kind: &str,
        message: String,
        other: Option<&Placed>,
    ) -> Candidate {
        let shared = matches!(self.owner.as_str(), "theme" | "layout")
            && other.is_none_or(|o| matches!(o.owner.as_str(), "theme" | "layout"));
        let owner = if self.owner == "layout" || other.is_some_and(|o| o.owner == "layout") {
            "layout".to_string()
        } else {
            self.owner.clone()
        };
        let key = if shared {
            format!("{check}/{}", self.id)
        } else {
            format!("{check}/{}/{}", slide.id, self.id)
        };
        let mut f = Finding::new("warning", kind, format!("{}/{}", slide.id, self.id), message);
        f.slide = Some(slide.id.clone());
        Candidate {
            key,
            owner,
            finding: f,
            worst: 0.0,
        }
    }
}

fn wide_tables(presentation: &Presentation, slide: &Slide, scene: &SlideScene) -> Vec<Candidate> {
    let mut out = Vec::new();
    for item in scene.items.iter().filter(|i| i.table.is_some()) {
        let table_name = item.element.as_ref().and_then(|e| e.table.as_deref()).unwrap();
        let table = &presentation.tables[table_name];
        let frame = item.frame().unwrap().rect[2];
        let given: f64 = table.columns.iter().filter_map(|c| c.width).sum();
        let sized = table.columns.iter().filter(|c| c.width.is_some()).count();
        let shared = table.column_count().saturating_sub(sized);
        let problem = if given - frame > OVERFLOW_TOLERANCE {
            Some(format!(
                "its columns add up to {}pt, {}pt wider than its {}pt frame",
                points(given),
                points(given - frame),
                points(frame)
            ))
        } else if shared > 0 && frame - given < OVERFLOW_TOLERANCE {
            Some(format!(
                "its columns with a width fill its {}pt frame, leaving nothing for the {shared} without one",
                points(frame)
            ))
        } else {
            None
        };
        if let Some(msg) = problem {
            let mut candidate =
                Placed::new(&item.id, &item.id, &item.owner, [0.0; 4]).report(slide, "wide", "geometry", msg, None);
            candidate.finding.level = "error".to_string();
            out.push(candidate);
        }
    }
    out
}

fn off_slide(presentation: &Presentation, slide: &Slide, items: &[Placed]) -> Vec<Candidate> {
    let (width, height) = (presentation.size[0], presentation.size[1]);
    let mut out = Vec::new();
    for item in items {
        let (left, top, right, bottom) = item.reach();
        let mut sides = Vec::new();
        let mut past = |distance: f64, side: &str| {
            if distance > OVERFLOW_TOLERANCE {
                sides.push(format!("{}pt past the slide's {side} edge", points(distance)));
            }
        };
        past(-left, "left");
        past(-top, "top");
        past(right - width, "right");
        past(bottom - height, "bottom");
        if !sides.is_empty() {
            out.push(item.report(
                slide,
                "off",
                "geometry",
                format!("runs {}", sides.join(" and ")),
                None,
            ));
        }
    }
    out
}

fn find_backdrops(items: &[Placed]) -> HashSet<usize> {
    let mut backdrops = HashSet::new();
    for (index, item) in items.iter().enumerate() {
        if item.kind.as_deref() != Some("shape") || item.has_text || item.rotated() {
            continue;
        }
        if items[index + 1..].iter().any(|front| {
            !front.is_line()
                && !front.rotated()
                && front.sides.is_none()
                && item.contains(front)
                && !front.contains(item)
        }) {
            backdrops.insert(index);
        }
    }
    backdrops
}

fn overlaps(slide: &Slide, items: &[Placed], backdrops: &HashSet<usize>) -> Vec<Candidate> {
    let boxes: Vec<(usize, &Placed)> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| !item.is_line() && !item.rotated())
        .collect();
    let mut out = Vec::new();
    for later in 1..boxes.len() {
        let (top_idx, top) = boxes[later];
        let straddled: Vec<&Placed> = if backdrops.contains(&top_idx) {
            Vec::new()
        } else {
            boxes[..later]
                .iter()
                .filter(|(idx, under)| backdrops.contains(idx) && boxes_overlap(top, under))
                .map(|&(_, under)| under)
                .collect()
        };
        let straddles_backdrops = straddled.len() >= 2
            && adjacent_backdrops(&straddled)
            && top.left()
                >= straddled
                    .iter()
                    .map(|u| u.left())
                    .fold(f64::INFINITY, f64::min)
                    - MEETS
            && top.top()
                >= straddled
                    .iter()
                    .map(|u| u.top())
                    .fold(f64::INFINITY, f64::min)
                    - MEETS
            && top.right()
                <= straddled
                    .iter()
                    .map(|u| u.right())
                    .fold(f64::NEG_INFINITY, f64::max)
                    + MEETS
            && top.bottom()
                <= straddled
                    .iter()
                    .map(|u| u.bottom())
                    .fold(f64::NEG_INFINITY, f64::max)
                    + MEETS;
        for &(under_idx, under) in &boxes[..later] {
            if !boxes_overlap(top, under) {
                continue;
            }
            if straddles_backdrops && backdrops.contains(&under_idx) {
                continue;
            }
            let width = top.right().min(under.right()) - top.left().max(under.left());
            let height = top.bottom().min(under.bottom()) - top.top().max(under.top());
            out.push(top.report(
                slide,
                &format!("overlap/{}", under.id),
                "geometry",
                format!(
                    "overlaps {} by {} × {}pt",
                    under.name,
                    points(width),
                    points(height)
                ),
                Some(under),
            ));
        }
    }
    out
}

fn adjacent_backdrops(panels: &[&Placed]) -> bool {
    if panels.len() < 2 {
        return false;
    }
    let mut visited = HashSet::new();
    visited.insert(0usize);
    let mut queue = VecDeque::new();
    queue.push_back(0usize);
    while let Some(idx) = queue.pop_front() {
        let current = panels[idx];
        for (i, &panel) in panels.iter().enumerate() {
            if !visited.contains(&i) && share_boundary(current, panel) {
                visited.insert(i);
                queue.push_back(i);
            }
        }
    }
    visited.len() == panels.len()
}

fn share_boundary(first: &Placed, second: &Placed) -> bool {
    let horizontal_overlap = first.right().min(second.right()) - first.left().max(second.left());
    let vertical_overlap = first.bottom().min(second.bottom()) - first.top().max(second.top());
    let horizontal_gap = first.left().max(second.left()) - first.right().min(second.right());
    let vertical_gap = first.top().max(second.top()) - first.bottom().min(second.bottom());
    (horizontal_overlap > OVERFLOW_TOLERANCE && vertical_gap <= LANE_GAP)
        || (vertical_overlap > OVERFLOW_TOLERANCE && horizontal_gap <= LANE_GAP)
}

fn boxes_overlap(first: &Placed, second: &Placed) -> bool {
    let width = first.right().min(second.right()) - first.left().max(second.left());
    let height = first.bottom().min(second.bottom()) - first.top().max(second.top());
    if width <= OVERFLOW_TOLERANCE
        || height <= OVERFLOW_TOLERANCE
        || first.contains(second)
        || second.contains(first)
    {
        return false;
    }
    (first.hulls.is_none() && second.hulls.is_none()) || hulls_overlap(first, second)
}

fn hulls_overlap(first: &Placed, second: &Placed) -> bool {
    let first_box;
    let first_hulls: &[Vec<(f64, f64)>] = match &first.hulls {
        Some(h) => h.as_slice(),
        None => {
            first_box = [box_hull(first)];
            &first_box
        }
    };
    let second_box;
    let second_hulls: &[Vec<(f64, f64)>] = match &second.hulls {
        Some(h) => h.as_slice(),
        None => {
            second_box = [box_hull(second)];
            &second_box
        }
    };
    first_hulls
        .iter()
        .any(|a| second_hulls.iter().any(|b| polygons_overlap(a, b)))
}

fn box_hull(item: &Placed) -> Vec<(f64, f64)> {
    vec![
        (item.left(), item.top()),
        (item.right(), item.top()),
        (item.right(), item.bottom()),
        (item.left(), item.bottom()),
    ]
}

fn polygons_overlap(first: &[(f64, f64)], second: &[(f64, f64)]) -> bool {
    if first.len() < 3 || second.len() < 3 {
        return false;
    }
    fn project(polygon: &[(f64, f64)], nx: f64, ny: f64) -> (f64, f64) {
        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;
        for &(x, y) in polygon {
            let p = x * nx + y * ny;
            if p < min {
                min = p;
            }
            if p > max {
                max = p;
            }
        }
        (min, max)
    }
    fn separated(axes: &[(f64, f64)], other: &[(f64, f64)]) -> bool {
        for index in 0..axes.len() {
            let start = axes[index];
            let end = axes[(index + 1) % axes.len()];
            let dx = end.0 - start.0;
            let dy = end.1 - start.1;
            let length = dx.hypot(dy);
            if length == 0.0 {
                continue;
            }
            let (nx, ny) = (-dy / length, dx / length);
            let (min_a, max_a) = project(axes, nx, ny);
            let (min_b, max_b) = project(other, nx, ny);
            if max_a.min(max_b) - min_a.max(min_b) <= OVERFLOW_TOLERANCE {
                return true;
            }
        }
        false
    }
    !separated(first, second) && !separated(second, first)
}

fn crossings(slide: &Slide, items: &[Placed], backdrops: &HashSet<usize>) -> Vec<Candidate> {
    let mut out = Vec::new();
    for line in items.iter().filter(|i| i.path.is_some()) {
        let path = line.path.as_ref().unwrap();
        for (other_idx, other) in items.iter().enumerate() {
            if other.is_line() || other.rotated() || backdrops.contains(&other_idx) {
                continue;
            }
            let inked = other.sides.is_some() && other.ink.is_some();
            if other.kind.as_deref() == Some("shape")
                && !other.has_text
                && on_or_inside(&path[0], other)
                && on_or_inside(path.last().unwrap(), other)
            {
                continue;
            }
            let fallback_rect = [[
                other.left(),
                other.top(),
                other.right() - other.left(),
                other.bottom() - other.top(),
            ]];
            let rects: &[[f64; 4]] = if inked {
                other.ink.as_deref().unwrap()
            } else {
                &fallback_rect
            };
            let inside = |point: &[f64; 2]| -> bool {
                rects.iter().any(|rect| {
                    point[0] > rect[0] + MEETS
                        && point[0] < rect[0] + rect[2] - MEETS
                        && point[1] > rect[1] + MEETS
                        && point[1] < rect[1] + rect[3] - MEETS
                })
            };
            if !inside(&path[0]) && !inside(path.last().unwrap()) && path.iter().any(inside) {
                let suffix = if inked { "'s text" } else { "" };
                out.push(line.report(
                    slide,
                    &format!("through/{}", other.id),
                    "geometry",
                    format!("runs through {}{suffix}", other.name),
                    Some(other),
                ));
            }
        }
    }
    out
}

fn on_or_inside(point: &[f64; 2], box_p: &Placed) -> bool {
    point[0] >= box_p.left() - MEETS
        && point[0] <= box_p.right() + MEETS
        && point[1] >= box_p.top() - MEETS
        && point[1] <= box_p.bottom() + MEETS
}

fn chart_labels(
    slide: &Slide,
    items: &[Placed],
    measurement: Option<&Measurement>,
) -> Vec<Candidate> {
    let Some(m) = measurement else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for chart in m
        .charts
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .filter(|c| c.slide == slide.id)
    {
        for box_m in m
            .boxes
            .iter()
            .filter(|b| b.slide == slide.id && b.ink.is_some())
        {
            let ink = box_m.ink.as_deref().unwrap();
            let mut crossed: IndexSet<&str> = IndexSet::new();
            for label in &chart.labels {
                if ink.iter().any(|line| rects_cross(line, &label.rect)) {
                    crossed.insert(&label.text);
                }
            }
            let item = items.iter().find(|i| i.id == box_m.id);
            let under = items.iter().find(|i| i.id == chart.id);
            if crossed.is_empty() || item.is_none() || under.is_none() {
                continue;
            }
            let list: Vec<&str> = crossed.into_iter().collect();
            let labels = if list.len() == 1 {
                format!("label {}", list[0])
            } else {
                let prefix = list[..list.len() - 1].join(", ");
                format!("labels {prefix} and {}", list[list.len() - 1])
            };
            let under = under.unwrap();
            out.push(item.unwrap().report(
                slide,
                &format!("chart-label/{}", chart.id),
                "geometry",
                format!("its text crosses {}'s {labels}", under.name),
                Some(under),
            ));
        }
    }
    out
}

fn pushed_labels(
    slide: &Slide,
    items: &[Placed],
    measurement: Option<&Measurement>,
) -> Vec<Candidate> {
    let Some(m) = measurement else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for chart in m
        .charts
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .filter(|c| c.slide == slide.id)
    {
        let Some(item) = items.iter().find(|i| i.id == chart.id) else {
            continue;
        };
        let mut by_edge: IndexMap<&str, IndexSet<&str>> = IndexMap::new();
        for label in &chart.labels {
            if let Some(edge) = label.moved.as_deref() {
                by_edge.entry(edge).or_default().insert(&label.text);
            }
        }
        for (edge, pushed_set) in by_edge {
            let pushed: Vec<&str> = pushed_set.into_iter().collect();
            let labels = if pushed.len() == 1 {
                format!("data label {} has", pushed[0])
            } else {
                let prefix = pushed[..pushed.len() - 1].join(", ");
                format!("data labels {prefix} and {} have", pushed[pushed.len() - 1])
            };
            let drawn = if pushed.len() == 1 {
                "it's drawn over its data"
            } else {
                "they're drawn over their data"
            };
            let fix = if matches!(edge, "top" | "right") {
                "raise its value axis's max"
            } else {
                "lower its value axis's min"
            };
            out.push(item.report(
                slide,
                &format!("pushed-label/{edge}"),
                "geometry",
                format!("its {labels} no room past its {edge} edge, so {drawn}; {fix}"),
                None,
            ));
        }
    }
    out
}

fn labels_over_axes(
    slide: &Slide,
    items: &[Placed],
    measurement: Option<&Measurement>,
) -> Vec<Candidate> {
    let Some(m) = measurement else {
        return Vec::new();
    };
    let list_texts = |texts: &[&str]| -> String {
        if texts.len() == 1 {
            texts[0].to_string()
        } else {
            let prefix = texts[..texts.len() - 1].join(", ");
            format!("{prefix} and {}", texts[texts.len() - 1])
        }
    };
    let mut out = Vec::new();
    for chart in m
        .charts
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .filter(|c| c.slide == slide.id)
    {
        let Some(item) = items.iter().find(|i| i.id == chart.id) else {
            continue;
        };
        let axes: Vec<&ChartLabel> = chart
            .labels
            .iter()
            .filter(|l| {
                matches!(
                    l.part.as_deref(),
                    Some("category_axis" | "value_axis" | "secondary_axis")
                )
            })
            .collect();
        let mut crossings_list: Vec<(&ChartLabel, &ChartLabel)> = Vec::new();
        for data in chart
            .labels
            .iter()
            .filter(|l| l.part.as_deref() == Some("label"))
        {
            for &axis in &axes {
                if rects_cross(&data.rect, &axis.rect) {
                    crossings_list.push((data, axis));
                }
            }
        }
        if crossings_list.is_empty() {
            continue;
        }
        let mut data_set: IndexSet<&str> = IndexSet::new();
        let mut axis_set: IndexSet<&str> = IndexSet::new();
        let mut all_categories = true;
        for &(d, a) in &crossings_list {
            data_set.insert(&d.text);
            axis_set.insert(&a.text);
            if a.part.as_deref() != Some("category_axis") {
                all_categories = false;
            }
        }
        let data_vec: Vec<&str> = data_set.into_iter().collect();
        let crossed_vec: Vec<&str> = axis_set.into_iter().collect();
        let kind = if all_categories { "category" } else { "axis" };
        let message = format!(
            "its data {} {} {} its {kind} {} {}",
            if data_vec.len() == 1 { "label" } else { "labels" },
            list_texts(&data_vec),
            if data_vec.len() == 1 { "crosses" } else { "cross" },
            if crossed_vec.len() == 1 { "label" } else { "labels" },
            list_texts(&crossed_vec)
        );
        let full = if all_categories {
            format!("{message}; lower its value axis's min")
        } else {
            message
        };
        out.push(item.report(slide, "label-over-axis", "geometry", full, None));
    }
    out
}

fn squeezed_axes(
    slide: &Slide,
    items: &[Placed],
    measurement: Option<&Measurement>,
) -> Vec<Candidate> {
    let Some(m) = measurement else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for chart in m
        .charts
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .filter(|c| c.slide == slide.id)
    {
        let Some(item) = items.iter().find(|i| i.id == chart.id) else {
            continue;
        };
        let values: Vec<&ChartLabel> = chart
            .labels
            .iter()
            .filter(|l| matches!(l.part.as_deref(), Some("value_axis" | "secondary_axis")))
            .collect();
        let categories: Vec<&ChartLabel> = chart
            .labels
            .iter()
            .filter(|l| l.part.as_deref() == Some("category_axis"))
            .collect();
        let mut squeezed: IndexSet<String> = IndexSet::new();
        for &value in &values {
            for &category in &categories {
                let gap = rect_gap(&value.rect, &category.rect);
                if gap < AXIS_CLEARANCE {
                    let msg = if rects_cross(&value.rect, &category.rect) {
                        format!("{} crosses {}", value.text, category.text)
                    } else {
                        format!("{} {} {}", value.text, apart(gap), category.text)
                    };
                    squeezed.insert(msg);
                }
            }
        }
        for box_m in m.boxes.iter().filter(|b| {
            b.slide == slide.id
                && b.ink.as_ref().is_some_and(|ink| {
                    !ink.iter()
                        .any(|line| chart.labels.iter().any(|l| rects_cross(line, &l.rect)))
                })
        }) {
            let ink = box_m.ink.as_deref().unwrap();
            for label in values.iter().chain(categories.iter()) {
                let nearest = ink
                    .iter()
                    .map(|line| rect_gap(line, &label.rect))
                    .fold(f64::MAX, f64::min);
                if nearest < AXIS_CLEARANCE {
                    let name = items
                        .iter()
                        .find(|other| other.id == box_m.id)
                        .map(|other| other.name.as_str())
                        .unwrap_or(&box_m.id);
                    squeezed.insert(format!("{} {} {name}'s text", label.text, apart(nearest)));
                }
            }
        }
        if !squeezed.is_empty() {
            let joined = squeezed.into_iter().collect::<Vec<_>>().join("; ");
            out.push(item.report(
                slide,
                "squeezed",
                "geometry",
                format!(
                    "its axis labels are squeezed: {joined}; leave {}pt around them",
                    points(AXIS_CLEARANCE)
                ),
                None,
            ));
        }
    }
    out
}

fn apart(gap: f64) -> String {
    if gap < MEETS {
        "touches".to_string()
    } else {
        format!("is {}pt from", points(gap))
    }
}

fn rect_gap(first: &[f64], second: &[f64]) -> f64 {
    [
        second[0] - (first[0] + first[2]),
        first[0] - (second[0] + second[2]),
        second[1] - (first[1] + first[3]),
        first[1] - (second[1] + second[3]),
    ]
    .into_iter()
    .fold(f64::NEG_INFINITY, f64::max)
}

fn rects_cross(first: &[f64], second: &[f64]) -> bool {
    let width = (first[0] + first[2]).min(second[0] + second[2]) - first[0].max(second[0]);
    let height = (first[1] + first[3]).min(second[1] + second[3]) - first[1].max(second[1]);
    width > OVERFLOW_TOLERANCE && height > OVERFLOW_TOLERANCE
}

fn near_misses(slide: &Slide, items: &[Placed], areas: &[Placed]) -> Vec<Candidate> {
    let containers: Vec<Option<usize>> = (0..items.len())
        .map(|i| container(i, items))
        .collect();
    let interior = stack_interior(items, &containers);
    let is_interior = |owner: usize, edge: &Edge| -> bool {
        interior
            .get(&owner)
            .is_some_and(|sides| sides.contains(edge.side))
    };

    let mut out = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if item.rotated() {
            continue;
        }
        let my_container = containers[index];
        let comparable = |other_idx: usize| -> bool {
            let other = &items[other_idx];
            !other.rotated()
                && (containers[other_idx] == my_container
                    || Some(other_idx) == my_container
                    || containers[other_idx] == Some(index))
        };
        let others: Vec<&Placed> = (0..items.len())
            .filter(|&pos| pos != index && comparable(pos))
            .map(|pos| &items[pos])
            .chain(areas.iter())
            .collect();

        let mut before: Vec<(Option<usize>, &Placed)> =
            areas.iter().map(|a| (None, a)).collect();
        for pos in 0..index {
            if comparable(pos) {
                before.push((Some(pos), &items[pos]));
            }
        }

        let mut misses = Vec::new();
        for edge in item.edges() {
            if is_interior(index, &edge) {
                continue;
            }
            if others
                .iter()
                .flat_map(|other| other.edges())
                .any(|other| edge.matches(&other) && (other.at - edge.at).abs() <= MEETS)
            {
                continue;
            }
            let nearest = before
                .iter()
                .flat_map(|&(owner_idx, owner)| {
                    owner
                        .edges()
                        .into_iter()
                        .filter(move |candidate| {
                            owner_idx.is_none_or(|idx| !is_interior(idx, candidate))
                        })
                        .map(move |candidate| (owner, candidate))
                })
                .filter(|(owner, candidate)| {
                    edge.matches(candidate)
                        && (candidate.at - edge.at).abs() <= NEAR_MISS
                        && !item.centred(owner, edge.vertical)
                })
                .min_by(|a, b| {
                    (a.1.at - edge.at)
                        .abs()
                        .total_cmp(&(b.1.at - edge.at).abs())
                });
            if let Some((other, near)) = nearest {
                let axis = if edge.vertical { "x" } else { "y" };
                misses.push(format!(
                    "{} at {axis} {} is {}pt from {}'s {} at {axis} {}",
                    edge.name,
                    points(edge.at),
                    points((near.at - edge.at).abs()),
                    other.name,
                    near.name,
                    points(near.at)
                ));
            }
        }
        if !misses.is_empty() {
            out.push(item.report(slide, "near", "geometry", misses.join("; "), None));
        }
    }
    out
}

fn stack_interior(
    items: &[Placed],
    containers: &[Option<usize>],
) -> HashMap<usize, HashSet<&'static str>> {
    let mut interior: HashMap<usize, HashSet<&'static str>> = HashMap::new();
    let boxes: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| !item.is_line() && !item.rotated())
        .map(|(i, _)| i)
        .collect();

    let mut add = |idx: usize, side: &'static str| {
        interior.entry(idx).or_default().insert(side);
    };

    let mut scan = |vertical: bool| {
        let cross = |item: &Placed| if vertical { item.left() } else { item.top() };
        let along = |item: &Placed| if vertical { item.top() } else { item.left() };
        let first_side = if vertical { "top" } else { "left" };
        let second_side = if vertical { "bottom" } else { "right" };
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for &idx in &boxes {
            let item = &items[idx];
            if let Some(group) = groups.iter_mut().find(|group| {
                group.iter().all(|&other_idx| {
                    let other = &items[other_idx];
                    containers[other_idx] == containers[idx]
                        && (cross(other) - cross(item)).abs() <= MEETS
                        && (other.width() - item.width()).abs() <= MEETS
                        && (other.height() - item.height()).abs() <= MEETS
                })
            }) {
                group.push(idx);
            } else {
                groups.push(vec![idx]);
            }
        }
        for mut group in groups.into_iter().filter(|g| g.len() >= 3) {
            group.sort_by(|&a, &b| along(&items[a]).total_cmp(&along(&items[b])));
            let mut start = 0usize;
            while start + 2 < group.len() {
                let mut min_step = along(&items[group[start + 1]]) - along(&items[group[start]]);
                let mut max_step = min_step;
                if min_step <= MEETS {
                    start += 1;
                    continue;
                }
                let mut end = start + 1;
                while end + 1 < group.len() {
                    let step = along(&items[group[end + 1]]) - along(&items[group[end]]);
                    if step <= MEETS || max_step.max(step) - min_step.min(step) > MEETS {
                        break;
                    }
                    min_step = min_step.min(step);
                    max_step = max_step.max(step);
                    end += 1;
                }
                if end - start >= 2 {
                    for member in start..=end {
                        if member > start {
                            add(group[member], first_side);
                        }
                        if member < end {
                            add(group[member], second_side);
                        }
                    }
                    start = end;
                } else {
                    start += 1;
                }
            }
        }
    };
    scan(true);
    scan(false);
    interior
}

fn uneven_rows(slide: &Slide, items: &[Placed]) -> Vec<Candidate> {
    let containers: Vec<Option<usize>> = (0..items.len())
        .map(|i| container(i, items))
        .collect();
    let spaced: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| !item.is_line() && !item.rotated() && item.sides.is_none())
        .map(|(i, _)| i)
        .collect();

    let mut by_box: IndexMap<usize, Vec<usize>> = IndexMap::new();
    for idx in spaced {
        if let Some(box_idx) = containers[idx] {
            if items[box_idx].kind.as_deref() == Some("shape") {
                by_box.entry(box_idx).or_default().push(idx);
            }
        }
    }

    let mut out = Vec::new();
    for (box_idx, inside) in by_box {
        let box_item = &items[box_idx];
        let outside: Vec<usize> = items
            .iter()
            .enumerate()
            .filter(|&(i, other)| {
                !other.is_line()
                    && !other.rotated()
                    && i != box_idx
                    && !box_item.contains(other)
                    && !other.contains(box_item)
            })
            .map(|(i, _)| i)
            .collect();
        let siblings: Vec<usize> = items
            .iter()
            .enumerate()
            .filter(|&(i, other)| {
                !other.is_line() && !other.rotated() && containers[i] == Some(box_idx)
            })
            .map(|(i, _)| i)
            .collect();

        for row in group_rows(&inside, items).into_iter().filter(|r| r.len() >= 3) {
            let gaps: Vec<f64> = row
                .windows(2)
                .map(|w| items[w[1]].left() - items[w[0]].right())
                .collect();
            if gaps.iter().any(|&gap| gap < -MEETS) {
                continue;
            }
            if follows_external_columns(&row, &outside, items) {
                continue;
            }
            let prefix_names: Vec<&str> = row[..row.len() - 1]
                .iter()
                .map(|&i| items[i].name.as_str())
                .collect();
            let names = format!(
                "{} and {}",
                prefix_names.join(", "),
                items[*row.last().unwrap()].name
            );
            let mut problems = Vec::new();
            let max_gap = gaps.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let min_gap = gaps.iter().copied().fold(f64::INFINITY, f64::min);
            let equal_gaps = max_gap - min_gap <= UNEVEN;
            if !equal_gaps {
                let prefix_gaps: Vec<String> =
                    gaps[..gaps.len() - 1].iter().map(|&g| points(g)).collect();
                problems.push(format!(
                    "gaps of {} and {}pt",
                    prefix_gaps.join(", "),
                    points(*gaps.last().unwrap())
                ));
            }
            let centre = (box_item.left() + box_item.right()) / 2.0;
            let middle = row.len() / 2;
            let (what, at) = if row.len() % 2 == 1 {
                let m = &items[row[middle]];
                (m.name.clone(), (m.left() + m.right()) / 2.0)
            } else {
                let left_item = &items[row[middle - 1]];
                let right_item = &items[row[middle]];
                (
                    format!("the gap between {} and {}", left_item.name, right_item.name),
                    (left_item.right() + right_item.left()) / 2.0,
                )
            };
            let left_aligned = (items[row[0]].left() - (box_item.left() + box_item.left_inset))
                .abs()
                <= MEETS
                || siblings.iter().any(|&s| {
                    !row.contains(&s)
                        && items[s].shows("left")
                        && (items[row[0]].left() - items[s].left()).abs() <= MEETS
                });
            let beside_text = shares_band_with_text(&row, box_item, items);
            if (at - centre).abs() > UNEVEN && !(equal_gaps && (left_aligned || beside_text)) {
                let side = if at > centre { "right" } else { "left" };
                problems.push(format!(
                    "{what} sits {}pt {side} of the box's centre line",
                    points((at - centre).abs())
                ));
            }
            if !problems.is_empty() {
                out.push(box_item.report(
                    slide,
                    &format!("uneven/{}", items[row[0]].id),
                    "geometry",
                    format!("its row of {names} is uneven: {}", problems.join("; ")),
                    None,
                ));
            }
        }
    }
    out
}

fn follows_external_columns(row: &[usize], outside: &[usize], items: &[Placed]) -> bool {
    let mut owner: HashMap<usize, usize> = HashMap::new();
    let mut matched = 0usize;

    fn match_item(
        index: usize,
        seen: &mut HashSet<usize>,
        row: &[usize],
        outside: &[usize],
        items: &[Placed],
        owner: &mut HashMap<usize, usize>,
    ) -> bool {
        let item = &items[row[index]];
        let item_centre = (item.left() + item.right()) / 2.0;
        for &other_idx in outside {
            if !seen.insert(other_idx) {
                continue;
            }
            let other = &items[other_idx];
            let aligns = (other.shows("left") && (item.left() - other.left()).abs() <= MEETS)
                || (other.has_horizontal_centre()
                    && (item_centre - (other.left() + other.right()) / 2.0).abs() <= MEETS);
            if aligns {
                let current = owner.get(&other_idx).copied();
                if current.is_none_or(|c| match_item(c, seen, row, outside, items, owner)) {
                    owner.insert(other_idx, index);
                    return true;
                }
            }
        }
        false
    }

    for index in 0..row.len() {
        let mut seen = HashSet::new();
        if match_item(index, &mut seen, row, outside, items, &mut owner) {
            matched += 1;
            if matched >= 2 {
                return true;
            }
        }
    }
    false
}

fn shares_band_with_text(row: &[usize], box_item: &Placed, items: &[Placed]) -> bool {
    let Some(ink) = box_item.ink.as_deref() else {
        return false;
    };
    let row_top = row
        .iter()
        .map(|&i| items[i].top())
        .fold(f64::INFINITY, f64::min);
    let row_bottom = row
        .iter()
        .map(|&i| items[i].bottom())
        .fold(f64::NEG_INFINITY, f64::max);
    let row_middle = (row_top + row_bottom) / 2.0;
    let row_left = items[row[0]].left();
    let row_right = items[*row.last().unwrap()].right();
    ink.iter().any(|line| {
        let line_top = line[1];
        let line_bottom = line[1] + line[3];
        let line_middle = (line_top + line_bottom) / 2.0;
        let same_band = (line_middle >= row_top && line_middle <= row_bottom)
            || (row_middle >= line_top && row_middle <= line_bottom);
        let extends_beside = line[0] + line[2] > row_right + MEETS || line[0] < row_left - MEETS;
        same_band && extends_beside
    })
}

fn group_rows(indices: &[usize], items: &[Placed]) -> Vec<Vec<usize>> {
    let mut sorted = indices.to_vec();
    sorted.sort_by(|&a, &b| {
        let ma = (items[a].top() + items[a].bottom()) / 2.0;
        let mb = (items[b].top() + items[b].bottom()) / 2.0;
        ma.total_cmp(&mb)
    });
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for idx in sorted {
        let item = &items[idx];
        let middle = (item.top() + item.bottom()) / 2.0;
        if let Some(row) = rows.iter_mut().find(|row| {
            row.iter().all(|&other_idx| {
                let other = &items[other_idx];
                middle >= other.top()
                    && middle <= other.bottom()
                    && (other.top() + other.bottom()) / 2.0 >= item.top()
                    && (other.top() + other.bottom()) / 2.0 <= item.bottom()
            })
        }) {
            row.push(idx);
        } else {
            rows.push(vec![idx]);
        }
    }
    for row in &mut rows {
        row.sort_by(|&a, &b| items[a].left().total_cmp(&items[b].left()));
    }
    rows
}

fn margins(
    slide: &Slide,
    scene: &SlideScene,
    items: &[Placed],
    pictures: &HashMap<(&str, &str), &PictureMeasure>,
) -> Vec<Candidate> {
    let mut out = Vec::new();
    for item in scene
        .items
        .iter()
        .filter(|i| i.kind == "picture" && !i.properties.contains_key("fill"))
    {
        let Some(pic) = pictures.get(&(slide.id.as_str(), item.id.as_str())) else {
            continue;
        };
        let Some(margins_arr) = pic.margins.as_deref() else {
            continue;
        };
        if margins_arr.len() != 4 {
            continue;
        }
        let Some(placed) = items.iter().find(|p| p.id == item.id) else {
            continue;
        };
        let (left, top, right, bottom) = (
            margins_arr[0],
            margins_arr[1],
            margins_arr[2],
            margins_arr[3],
        );
        let sides = |dimension: &str, list: [(f64, &str); 2]| -> Vec<String> {
            list.into_iter()
                .filter(|&(margin, _)| margin > BUILT_IN_MARGIN)
                .enumerate()
                .map(|(index, (margin, side))| {
                    let pct = (margin * 100.0).round_ties_even() as i64;
                    let dim = if index == 0 {
                        format!(" of its {dimension}")
                    } else {
                        String::new()
                    };
                    format!("{pct}%{dim} {side}")
                })
                .collect()
        };
        let mut parts = sides("width", [(left, "on the left"), (right, "on the right")]);
        parts.extend(sides(
            "height",
            [(top, "at the top"), (bottom, "at the bottom")],
        ));
        if !parts.is_empty() {
            let sides_text = if parts.len() == 1 {
                parts[0].clone()
            } else {
                let prefix = parts[..parts.len() - 1].join(", ");
                format!("{prefix} and {}", parts[parts.len() - 1])
            };
            let file = item
                .properties
                .get("picture")
                .and_then(|r| r.value.as_str())
                .unwrap_or("");
            out.push(placed.report(
                slide,
                &format!("margins/{file}"),
                "geometry",
                format!(
                    "{file} has empty margins built in, {sides_text}, so its frame doesn't meet what it draws; trim the file"
                ),
                None,
            ));
        }
    }
    out
}

fn container(item_idx: usize, items: &[Placed]) -> Option<usize> {
    let item = &items[item_idx];
    items
        .iter()
        .enumerate()
        .filter(|&(idx, other)| {
            idx != item_idx
                && !other.is_line()
                && !other.rotated()
                && other.contains(item)
                && !item.contains(other)
        })
        .min_by(|(_, a), (_, b)| {
            let area_a = (a.right() - a.left()) * (a.bottom() - a.top());
            let area_b = (b.right() - b.left()) * (b.bottom() - b.top());
            area_a.total_cmp(&area_b)
        })
        .map(|(idx, _)| idx)
}

fn place(
    presentation: &Presentation,
    slide: &Slide,
    scene: &SlideScene,
    measured: &HashMap<(&str, &str), &BoxMeasure>,
    pictures: &HashMap<(&str, &str), &PictureMeasure>,
) -> Vec<Placed> {
    let layout = &presentation.theme.layouts[&slide.layout];
    let mut placed = Vec::new();
    for item in scene
        .items
        .iter()
        .filter(|i| i.element.as_ref().and_then(|e| e.decorative) != Some(true))
    {
        let owner = match item.role.as_deref() {
            None => item.owner.clone(),
            Some("title") => presentation
                .theme
                .placeholder_frame(layout, "title", slide.title.as_ref())
                .1
                .to_string(),
            Some(_) => presentation
                .theme
                .placeholder_frame(layout, &item.id, slide.placeholders.get(&item.id))
                .1
                .to_string(),
        };
        let name = if item.role.as_deref() == Some("title") {
            "the title".to_string()
        } else {
            item.id.clone()
        };
        if let Some(start) = item.from() {
            let end = item.to().unwrap();
            let steps = (end[0] - start[0])
                .hypot(end[1] - start[1])
                .ceil()
                .max(2.0) as usize;
            let path: Vec<[f64; 2]> = (0..=steps)
                .map(|step| {
                    let s = step as f64 / steps as f64;
                    [
                        start[0] + (end[0] - start[0]) * s,
                        start[1] + (end[1] - start[1]) * s,
                    ]
                })
                .collect();
            let mut p = Placed::new(
                &item.id,
                name,
                owner,
                [start[0], start[1], end[0] - start[0], end[1] - start[1]],
            );
            p.line = Some([[start[0], start[1]], [end[0], end[1]]]);
            p.path = Some(path);
            placed.push(p);
            continue;
        }
        let Some(frame) = item.frame() else {
            continue;
        };
        if let Some(arc) = item.arc() {
            let path = arc_points(&frame.rect, arc[0], arc[1]);
            let left = path.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
            let top = path.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
            let max_x = path.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
            let max_y = path.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
            let mut p = Placed::new(
                &item.id,
                name,
                owner,
                [left, top, max_x - left, max_y - top],
            );
            p.curve = true;
            p.path = Some(path);
            placed.push(p);
            continue;
        }
        let drawn = pictures
            .get(&(slide.id.as_str(), item.id.as_str()))
            .map(|pic| pic.drawn.as_slice())
            .unwrap_or(&frame.rect);
        let mut rect = [drawn[0], drawn[1], drawn[2], drawn[3]];
        let box_m = measured.get(&(slide.id.as_str(), item.id.as_str()));
        if let Some(bm) = box_m {
            if let Some(grown) = bm.height {
                rect[3] = grown;
                if let (Some(left), Some(width)) = (bm.left, bm.width) {
                    rect[0] = left;
                    rect[2] = width;
                }
            }
        }
        let mut p = Placed::new(&item.id, name, owner, rect);
        p.kind = Some(item.kind.clone());
        p.rotate = item.rotate() % 360.0;
        p.grown = box_m.and_then(|b| b.height).is_some();
        p.has_text = item
            .paragraphs
            .as_deref()
            .is_some_and(|ps| ps.iter().any(|para| !para.plain_text().trim().is_empty()));
        p.left_inset = item.insets()[0];
        p.sides = anchored_sides(item);
        p.ink = box_m.and_then(|b| b.ink.as_ref()).map(|ink| {
            ink.iter()
                .map(|r| [r[0], r[1], r[2], r[3]])
                .collect()
        });
        p.tail = item
            .properties
            .get("tail")
            .and_then(|r| r.value.as_numbers())
            .filter(|v| v.len() >= 2)
            .map(|v| [v[0], v[1]]);
        p.hulls = shape_hulls(item, &rect);
        placed.push(p);
    }
    placed
}

fn shape_hulls(item: &SceneItem, rect: &[f64; 4]) -> Option<Vec<Vec<(f64, f64)>>> {
    if item.kind != "shape" {
        return None;
    }
    let shape = item.properties.get("shape").and_then(|r| r.value.as_str())?;
    if matches!(shape, "rectangle" | "callout" | "brace" | "bracket") {
        return None;
    }
    let left = rect[0].min(rect[0] + rect[2]);
    let top = rect[1].min(rect[1] + rect[3]);
    let width = rect[2].abs();
    let height = rect[3].abs();
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let adjust = |key: &str| -> Option<f64> {
        item.properties
            .get(&format!("adjust.{key}"))
            .and_then(|r| r.value.as_f64())
    };
    let shorter = width.min(height);
    let local: Vec<Vec<(f64, f64)>> = match shape {
        "rounded_rectangle" => rounded_rectangle_hull(
            width,
            height,
            adjust("corner")
                .unwrap_or(shorter * 0.16667)
                .clamp(0.0, shorter / 2.0),
        )?,
        "ellipse" => vec![ellipse_hull(width, height)],
        "diamond" => vec![vec![
            (width / 2.0, 0.0),
            (width, height / 2.0),
            (width / 2.0, height),
            (0.0, height / 2.0),
        ]],
        "parallelogram" => parallelogram_hull(
            width,
            height,
            adjust("slant")
                .unwrap_or(shorter * 0.25)
                .clamp(0.0, width),
        )?,
        "trapezoid" => trapezoid_hull(
            width,
            height,
            adjust("slant")
                .unwrap_or(shorter * 0.25)
                .clamp(0.0, width / 2.0),
        )?,
        "pentagon" => vec![vec![
            (width / 2.0, 0.0),
            (width, height * 0.38197),
            (width * 0.80902, height),
            (width * 0.19098, height),
            (0.0, height * 0.38197),
        ]],
        "hexagon" => hexagon_hull(width, height, (shorter * 0.25).clamp(0.0, width / 2.0)),
        _ => {
            let default_dir = if matches!(shape, "triangle" | "right_triangle") {
                "up"
            } else {
                "right"
            };
            let direction = item
                .properties
                .get("direction")
                .and_then(|r| r.value.as_str())
                .unwrap_or(default_dir);
            directional_hulls(shape, width, height, direction, &adjust)?
        }
    };
    let flip = item.properties.get("flip").and_then(|r| r.value.as_str());
    Some(
        local
            .into_iter()
            .map(|polygon| {
                polygon
                    .into_iter()
                    .map(|(px, py)| {
                        let (x, y) = match flip {
                            Some("horizontal") => (width - px, py),
                            Some("vertical") => (px, height - py),
                            _ => (px, py),
                        };
                        (left + x, top + y)
                    })
                    .collect()
            })
            .collect(),
    )
}

fn rounded_rectangle_hull(width: f64, height: f64, radius: f64) -> Option<Vec<Vec<(f64, f64)>>> {
    if radius <= 0.0 {
        return None;
    }
    const STEPS: usize = 4;
    let mut points = Vec::with_capacity(STEPS * 4 + 4);
    let mut corner = |p0: (f64, f64), p1: (f64, f64), p2: (f64, f64)| {
        for step in 0..=STEPS {
            let t = step as f64 / STEPS as f64;
            let u = 1.0 - t;
            points.push((
                u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0,
                u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1,
            ));
        }
    };
    corner((width - radius, 0.0), (width, 0.0), (width, radius));
    corner(
        (width, height - radius),
        (width, height),
        (width - radius, height),
    );
    corner((radius, height), (0.0, height), (0.0, height - radius));
    corner((0.0, radius), (0.0, 0.0), (radius, 0.0));
    Some(vec![points])
}

fn ellipse_hull(width: f64, height: f64) -> Vec<(f64, f64)> {
    const SEGMENTS: usize = 48;
    let (rx, ry) = (width / 2.0, height / 2.0);
    (0..SEGMENTS)
        .map(|step| {
            let angle = 2.0 * std::f64::consts::PI * step as f64 / SEGMENTS as f64;
            (rx + rx * angle.cos(), ry + ry * angle.sin())
        })
        .collect()
}

fn parallelogram_hull(width: f64, height: f64, slant: f64) -> Option<Vec<Vec<(f64, f64)>>> {
    if slant <= 0.0 {
        None
    } else {
        Some(vec![vec![
            (slant, 0.0),
            (width, 0.0),
            (width - slant, height),
            (0.0, height),
        ]])
    }
}

fn trapezoid_hull(width: f64, height: f64, slant: f64) -> Option<Vec<Vec<(f64, f64)>>> {
    if slant <= 0.0 {
        None
    } else {
        Some(vec![vec![
            (0.0, height),
            (slant, 0.0),
            (width - slant, 0.0),
            (width, height),
        ]])
    }
}

fn hexagon_hull(width: f64, height: f64, inset: f64) -> Vec<Vec<(f64, f64)>> {
    vec![vec![
        (inset, 0.0),
        (width - inset, 0.0),
        (width, height / 2.0),
        (width - inset, height),
        (inset, height),
        (0.0, height / 2.0),
    ]]
}

fn directional_hulls<F: Fn(&str) -> Option<f64>>(
    shape: &str,
    width: f64,
    height: f64,
    direction: &str,
    adjust: &F,
) -> Option<Vec<Vec<(f64, f64)>>> {
    let along = matches!(direction, "right" | "left");
    let (length, thickness) = if along {
        (width, height)
    } else {
        (height, width)
    };
    let shorter = length.min(thickness);
    let parts: Vec<Vec<(f64, f64)>> = match shape {
        "triangle" => vec![vec![(0.0, 0.0), (length, thickness / 2.0), (0.0, thickness)]],
        "right_triangle" => vec![vec![(length, 0.0), (0.0, 0.0), (0.0, thickness)]],
        "chevron" => {
            let point = adjust("point")
                .unwrap_or(shorter * 0.5)
                .clamp(0.0, length);
            if point >= length {
                Vec::new()
            } else {
                vec![
                    vec![
                        (0.0, 0.0),
                        (length - point, 0.0),
                        (length, thickness / 2.0),
                        (point, thickness / 2.0),
                    ],
                    vec![
                        (point, thickness / 2.0),
                        (length, thickness / 2.0),
                        (length - point, thickness),
                        (0.0, thickness),
                    ],
                ]
            }
        }
        "home_plate" => {
            let point = adjust("point")
                .unwrap_or(shorter * 0.5)
                .clamp(0.0, length);
            vec![vec![
                (0.0, 0.0),
                (length - point, 0.0),
                (length, thickness / 2.0),
                (length - point, thickness),
                (0.0, thickness),
            ]]
        }
        "arrow" => {
            let point = adjust("point")
                .unwrap_or(shorter * 0.5)
                .clamp(0.0, length);
            let top = thickness / 4.0;
            let bottom = thickness * 3.0 / 4.0;
            let mut list = Vec::new();
            if length - point > 0.0 {
                list.push(vec![
                    (0.0, top),
                    (length - point, top),
                    (length - point, bottom),
                    (0.0, bottom),
                ]);
            }
            if point > 0.0 {
                list.push(vec![
                    (length - point, 0.0),
                    (length, thickness / 2.0),
                    (length - point, thickness),
                ]);
            }
            list
        }
        _ => return None,
    };
    Some(
        parts
            .into_iter()
            .map(|polygon| {
                polygon
                    .into_iter()
                    .map(|(u, v)| match direction {
                        "left" => (width - u, v),
                        "down" => (v, u),
                        "up" => (v, height - u),
                        _ => (u, v),
                    })
                    .collect()
            })
            .collect(),
    )
}

fn arc_points(frame: &[f64], from: f64, to: f64) -> Vec<[f64; 2]> {
    let (a, b) = (frame[2] / 2.0, frame[3] / 2.0);
    let sweep = ((to - from) % 360.0 + 360.0) % 360.0;
    (0..=360)
        .map(|step| {
            let angle = (from + sweep * step as f64 / 360.0) * std::f64::consts::PI / 180.0;
            let radius =
                a * b / ((b * angle.cos()).powi(2) + (a * angle.sin()).powi(2)).sqrt();
            [
                frame[0] + a + radius * angle.cos(),
                frame[1] + b + radius * angle.sin(),
            ]
        })
        .collect()
}

fn anchored_sides(item: &SceneItem) -> Option<HashSet<&'static str>> {
    let paragraphs = item.paragraphs.as_deref()?;
    if item.kind == "table" || item.has_fill() || item.has_stroke() {
        return None;
    }
    let mut sides = HashSet::new();
    for paragraph in paragraphs {
        match paragraph.align() {
            "center" => {}
            "justify" => {
                sides.insert("left");
                sides.insert("right");
            }
            "left" => {
                sides.insert("left");
            }
            "right" => {
                sides.insert("right");
            }
            _ => {}
        }
    }
    match item.valign() {
        "middle" => {}
        "top" => {
            sides.insert("top");
        }
        "bottom" => {
            sides.insert("bottom");
        }
        _ => {}
    }
    Some(sides)
}

fn areas_of(theme: &Theme, slide: &Slide, scene: &SlideScene) -> Vec<Placed> {
    let layout = &theme.layouts[&slide.layout];
    let used: HashSet<&str> = scene
        .items
        .iter()
        .filter_map(|item| item.frame().and_then(|f| f.area.as_deref()))
        .collect();
    theme
        .areas_of(layout)
        .into_iter()
        .filter(|(name, _, owner)| *owner == "layout" || used.contains(name))
        .map(|(name, area, _)| {
            Placed::new(
                name,
                format!("the {name} area"),
                "area",
                [area.rect[0], area.rect[1], area.rect[2], area.rect[3]],
            )
        })
        .collect()
}

fn totals(
    presentation: &Presentation,
    slide: &Slide,
    scenes: &mut Scenes<'_>,
) -> Vec<Finding> {
    let scene = scenes.of(slide);
    let mut findings = Vec::new();
    for item in scene.items.iter().filter(|i| i.chart.is_some()) {
        let chart = item.chart.as_ref().unwrap();
        if chart.chart_type == "waterfall" {
            if let Some(finding) = waterfall_totals(presentation, slide, item) {
                findings.push(finding);
            }
        }
        for total in chart.series.iter().filter(|series| {
            chart
                .series_options
                .get(&series.name)
                .and_then(|o| o.series_type.as_deref())
                == Some("total")
        }) {
            let stack: Vec<_> = chart
                .series
                .iter()
                .filter(|series| {
                    chart
                        .series_options
                        .get(&series.name)
                        .and_then(|o| o.series_type.as_deref())
                        .is_none()
                })
                .collect();
            let mut off: Vec<(&str, f64, f64)> = Vec::new();
            for point in 0..chart.categories.len() {
                if item.series_label_show(&total.name, Some(&chart.categories[point]))
                    == Some("none")
                {
                    continue;
                }
                let format: Option<&NumberFormat> = item
                    .series_label_format(&total.name, Some(&chart.categories[point]), false)
                    .map(|name| &presentation.theme.styles.formats[name]);
                let tolerance = match format {
                    None => 1e-9,
                    Some(fmt) => {
                        0.5 * 10f64.powi(-fmt.decimals.unwrap_or(0)) / fmt.scale.unwrap_or(1.0)
                    }
                };
                let sum: f64 = stack
                    .iter()
                    .map(|s| s.values[point].unwrap_or(0.0))
                    .sum();
                if let Some(value) = total.values[point] {
                    if (value - sum).abs() > tolerance + 1e-9 {
                        off.push((&chart.categories[point], value, sum));
                    }
                }
            }
            if off.is_empty() {
                continue;
            }
            let (category, first, stacked) = off[0];
            let more = if off.len() > 1 {
                format!(", and {} more like it", off.len() - 1)
            } else {
                String::new()
            };
            let mut f = Finding::new(
                "warning",
                "consistency",
                format!("{}/{}", slide.id, item.id),
                format!(
                    "{} is {} in {category}, where its stack adds up to {}{more}, in {}",
                    total.name,
                    plain(first),
                    plain(stacked),
                    chart.source()
                ),
            );
            f.slide = Some(slide.id.clone());
            findings.push(f);
        }
    }
    findings
}

fn waterfall_totals(
    presentation: &Presentation,
    slide: &Slide,
    item: &SceneItem,
) -> Option<Finding> {
    let chart = item.chart.as_ref().unwrap();
    let series = &chart.series[0];
    let mut off: Vec<(&str, f64, f64)> = Vec::new();
    let mut level = 0.0;
    let mut stepped = false;
    for point in 0..series.values.len() {
        let Some(value) = series.values[point] else {
            continue;
        };
        let category = &chart.categories[point];
        if !chart.totals.contains(category) {
            level += value;
            stepped = true;
            continue;
        }
        let format: Option<&NumberFormat> = item
            .series_label_format(&series.name, Some(category), false)
            .map(|name| &presentation.theme.styles.formats[name]);
        let tolerance = match format {
            None => 1e-9,
            Some(fmt) => 0.5 * 10f64.powi(-fmt.decimals.unwrap_or(0)) / fmt.scale.unwrap_or(1.0),
        };
        if stepped && (value - level).abs() > tolerance + 1e-9 {
            off.push((category, value, level));
        }
        level = value;
        stepped = false;
    }
    if off.is_empty() {
        return None;
    }
    let (first, written, reached) = off[0];
    let more = if off.len() > 1 {
        format!(", and {} more like it", off.len() - 1)
    } else {
        String::new()
    };
    let mut f = Finding::new(
        "warning",
        "consistency",
        format!("{}/{}", slide.id, item.id),
        format!(
            "{first} is {}, where the bars before it come to {}{more}, in {}",
            plain(written),
            plain(reached),
            chart.source()
        ),
    );
    f.slide = Some(slide.id.clone());
    Some(f)
}

fn moved(presentation: &Presentation, slide: &Slide) -> Vec<Finding> {
    let theme = &presentation.theme;
    let layout = &theme.layouts[&slide.layout];
    let mut placed = vec![("title", "the title", slide.title.as_ref())];
    for (key, value) in &slide.placeholders {
        placed.push((key.as_str(), key.as_str(), Some(value)));
    }
    let mut findings = Vec::new();
    for (id, name, own) in placed {
        let (inherited, _) = theme.placeholder_frame(layout, id, None);
        let (Some(own_frame), Some(inherited_frame)) =
            (own.and_then(|o| o.frame.as_ref()), inherited)
        else {
            continue;
        };
        if own_frame.rect == inherited_frame.rect {
            continue;
        }
        let mut f = Finding::new(
            "warning",
            "consistency",
            format!("{}/{id}", slide.id),
            format!(
                "{name} sits at {}, not at {} where layout {} puts it",
                numbers(&own_frame.rect),
                numbers(&inherited_frame.rect),
                slide.layout
            ),
        );
        f.slide = Some(slide.id.clone());
        findings.push(f);
    }
    findings
}

fn sizes(
    presentation: &Presentation,
    slides: &[&Slide],
    scenes: &mut Scenes<'_>,
) -> Vec<Finding> {
    struct Sized {
        kind: String,
        label: String,
        slide: String,
        id: String,
        size: f64,
    }
    let mut seen = Vec::new();
    for &slide in slides {
        let layout = presentation.theme.layouts.get(&slide.layout);
        for item in scenes
            .of(slide)
            .items
            .iter()
            .filter(|i| i.owner == "slide")
        {
            for paragraph in item.paragraphs.as_deref().unwrap_or(&[]) {
                let Some(size) = paragraph.properties.get("size") else {
                    continue;
                };
                if paragraph.runs.is_empty() {
                    continue;
                }
                let style = item
                    .properties
                    .get("style")
                    .and_then(|r| r.value.as_str());
                let layout_level = if item.role.as_deref() == Some("title") {
                    layout.and_then(|l| l.title.as_ref())
                } else {
                    layout.and_then(|l| l.placeholders.get(&item.id))
                };
                let sized_by = layout_level
                    .filter(|ll| {
                        size.origin
                            .as_ref()
                            .is_some_and(|o| o.file == ll.origin.file)
                    })
                    .map(|_| slide.layout.as_str());
                let (kind, label) = match item.role.as_deref() {
                    Some("title") => (
                        format!(
                            "title/{}/{}",
                            style.unwrap_or(""),
                            sized_by.unwrap_or("")
                        ),
                        "the title".to_string(),
                    ),
                    Some("placeholder") => (
                        format!(
                            "placeholder/{}/{}/{}",
                            item.id,
                            style.unwrap_or(""),
                            sized_by.unwrap_or("")
                        ),
                        item.id.clone(),
                    ),
                    _ => (
                        format!(
                            "{}/{}/{}/{}",
                            item.kind,
                            style.unwrap_or(""),
                            paragraph.level,
                            paragraph.style.as_deref().unwrap_or("")
                        ),
                        format!(
                            "{} text{}",
                            paragraph.style.as_deref().or(style).unwrap_or("body"),
                            if paragraph.level > 0 {
                                format!(" at level {}", paragraph.level)
                            } else {
                                String::new()
                            }
                        ),
                    ),
                };
                seen.push(Sized {
                    kind,
                    label,
                    slide: slide.id.clone(),
                    id: item.id.clone(),
                    size: size.value.as_f64().unwrap(),
                });
            }
        }
    }

    let mut groups: IndexMap<String, Vec<Sized>> = IndexMap::new();
    for entry in seen {
        groups.entry(entry.kind.clone()).or_default().push(entry);
    }

    let mut reported: HashSet<(String, String)> = HashSet::new();
    let mut findings = Vec::new();
    for (_, group) in groups {
        let mut slides_by_size: IndexMap<u64, (f64, IndexSet<String>)> = IndexMap::new();
        for entry in &group {
            let bits = if entry.size == 0.0 {
                0.0_f64.to_bits()
            } else {
                entry.size.to_bits()
            };
            slides_by_size
                .entry(bits)
                .or_insert_with(|| (entry.size, IndexSet::new()))
                .1
                .insert(entry.slide.clone());
        }
        let mut best = slides_by_size.iter().next().unwrap();
        for candidate in slides_by_size.iter().skip(1) {
            if candidate.1.1.len() > best.1.1.len() {
                best = candidate;
            }
        }
        let (&usual_bits, &(usual, ref agreeing)) = best;
        let _ = usual_bits;
        for entry in &group {
            if entry.size == usual {
                continue;
            }
            let bits = if entry.size == 0.0 {
                0.0_f64.to_bits()
            } else {
                entry.size.to_bits()
            };
            let alone = slides_by_size[&bits].1.len() == 1;
            let others = agreeing.iter().filter(|id| *id != &entry.slide).count();
            if !alone || others < AGREEING || !reported.insert((entry.slide.clone(), entry.id.clone())) {
                continue;
            }
            let mut f = Finding::new(
                "warning",
                "consistency",
                format!("{}/{}", entry.slide, entry.id),
                format!(
                    "{} at {}pt, where {others} other slides have it at {}pt",
                    entry.label,
                    points(entry.size),
                    points(usual)
                ),
            );
            f.slide = Some(entry.slide.clone());
            findings.push(f);
        }
    }
    findings
}

fn repeated_one_offs(slides: &[&Slide]) -> Vec<Finding> {
    struct OneOff {
        formatting: String,
        style: Option<String>,
        slide: String,
        id: String,
    }
    let mut seen: Vec<OneOff> = Vec::new();
    let mut add = |properties: &TextProperties,
                   keys: &[&str],
                   slide: &Slide,
                   id: &str,
                   box_el: Option<&Element>| {
        let text: Vec<&str> = keys
            .iter()
            .copied()
            .filter(|k| properties.origins().contains_key(*k))
            .collect();
        let box_set: Vec<String> = box_el.map(box_one_offs).unwrap_or_default();
        if box_set.is_empty() && text.iter().all(|&k| k == "align" || k == "valign") {
            return;
        }
        let mut set: Vec<String> = text
            .iter()
            .map(|&k| format!("{k}: {}", display_prop(&properties.get(k).unwrap())))
            .collect();
        set.extend(box_set);
        seen.push(OneOff {
            formatting: set.join(", "),
            style: box_el.and_then(|b| b.style.clone()),
            slide: slide.id.clone(),
            id: id.to_string(),
        });
    };

    for &slide in slides {
        if let Some(title) = &slide.title {
            add(&title.properties, &TextProperties::STYLE, slide, "title", None);
        }
        for (name, placeholder) in &slide.placeholders {
            add(
                &placeholder.properties,
                &TextProperties::STYLE,
                slide,
                name,
                None,
            );
        }
        for element in &slide.elements {
            let box_el = if matches!(element.kind.as_str(), "text" | "shape") {
                Some(element)
            } else {
                None
            };
            add(
                &element.properties,
                &TextProperties::NAMED,
                slide,
                &element.id,
                box_el,
            );
            for paragraph in element.text.as_deref().unwrap_or(&[]) {
                for run in &paragraph.runs {
                    if let Some(props) = &run.properties {
                        add(props, &TextProperties::CHARACTER, slide, &element.id, None);
                    }
                }
            }
        }
    }

    let mut groups: IndexMap<(String, Option<String>), Vec<OneOff>> = IndexMap::new();
    for entry in seen {
        groups
            .entry((entry.formatting.clone(), entry.style.clone()))
            .or_default()
            .push(entry);
    }

    let mut findings = Vec::new();
    for ((formatting, _), group) in groups {
        let mut on: IndexSet<&str> = IndexSet::new();
        let mut elements: IndexSet<(&str, &str)> = IndexSet::new();
        for entry in &group {
            on.insert(&entry.slide);
            elements.insert((&entry.slide, &entry.id));
        }
        if on.len() < REPEATED_ON && elements.len() < REPEATED_ON {
            continue;
        }
        let first = &group[0];
        let on_vec: Vec<&str> = on.into_iter().collect();
        let elem_vec: Vec<(&str, &str)> = elements.into_iter().collect();
        let where_text = if on_vec.len() >= REPEATED_ON {
            format!("{} slides, {}", on_vec.len(), on_vec.join(", "))
        } else if on_vec.len() == 1 {
            let names: Vec<String> = elem_vec.iter().map(|&(_, id)| id.to_string()).collect();
            format!(
                "{} elements of {} ({})",
                elem_vec.len(),
                first.slide,
                listed(&names)
            )
        } else {
            let names: Vec<String> = elem_vec
                .iter()
                .map(|&(s, id)| format!("{s}/{id}"))
                .collect();
            format!("{} elements ({})", elem_vec.len(), listed(&names))
        };
        let mut f = Finding::new(
            "warning",
            "consistency",
            format!("{}/{}", first.slide, first.id),
            format!(
                "the same one-off formatting ({formatting}) is on {where_text}; name a style for it in styles.yaml"
            ),
        );
        f.slide = Some(first.slide.clone());
        findings.push(f);
    }
    findings
}

fn listed(names: &[String]) -> String {
    if names.len() <= 5 {
        names.join(", ")
    } else {
        format!("{}, and {} more", names[..3].join(", "), names.len() - 3)
    }
}

fn box_one_offs(element: &Element) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(fill) = &element.fill {
        out.push(format!("fill: {fill}"));
    }
    if let Some(stroke) = &element.stroke {
        if stroke.none == Some(true) {
            out.push("stroke: none".to_string());
        }
        if let Some(color) = &stroke.color {
            out.push(format!("stroke.color: {color}"));
        }
        if let Some(width) = stroke.width {
            out.push(format!("stroke.width: {}", points(width)));
        }
        if let Some(dash) = &stroke.dash {
            out.push(format!("stroke.dash: {dash}"));
        }
    }
    if let Some(shadow) = &element.shadow {
        if shadow.none == Some(true) {
            out.push("shadow: none".to_string());
        }
        if let Some(color) = &shadow.color {
            out.push(format!("shadow.color: {color}"));
        }
        if let Some(opacity) = shadow.opacity {
            out.push(format!("shadow.opacity: {}", points(opacity)));
        }
        if let Some(blur) = shadow.blur {
            out.push(format!("shadow.blur: {}", points(blur)));
        }
        if let Some(distance) = shadow.distance {
            out.push(format!("shadow.distance: {}", points(distance)));
        }
        if let Some(angle) = shadow.angle {
            out.push(format!("shadow.angle: {}", points(angle)));
        }
    }
    if let Some(opacity) = element.opacity {
        out.push(format!("opacity: {}", points(opacity)));
    }
    out
}

struct Candidate {
    key: String,
    owner: String,
    finding: Finding,
    worst: f64,
}

fn collapse(candidates: Vec<Candidate>) -> Vec<Finding> {
    let mut groups: IndexMap<String, Vec<Candidate>> = IndexMap::new();
    for candidate in candidates {
        groups
            .entry(candidate.key.clone())
            .or_default()
            .push(candidate);
    }
    let mut findings = Vec::new();
    for (_, group) in groups {
        let first = &group[0];
        let mut worst = &group[0];
        for candidate in &group[1..] {
            if candidate.worst > worst.worst {
                worst = candidate;
            }
        }
        let mut distinct_slides: HashSet<Option<&str>> = HashSet::new();
        for c in &group {
            distinct_slides.insert(c.finding.slide.as_deref());
        }
        let count = distinct_slides.len();
        let mut message = optional(&worst.finding.message, count > 1);
        if count > 1 {
            message.push_str(&format!(", on {count} slides from the {}", first.owner));
        }
        let mut f = first.finding.clone();
        f.message = message;
        findings.push(f);
    }
    findings
}

fn optional(message: &str, keep: bool) -> String {
    let Some(open) = message.find('{') else {
        return message.to_string();
    };
    let Some(rel_close) = message[open..].find('}') else {
        return message.to_string();
    };
    let close = open + rel_close;
    let middle = if keep {
        &message[open + 1..close]
    } else {
        ""
    };
    format!("{}{middle}{}", &message[..open], &message[close + 1..])
}

pub fn plain(number: f64) -> String {
    if !number.is_finite() {
        return number.to_string();
    }
    if number.abs() >= 1e15 {
        return number.to_string();
    }
    let mut whole = number.trunc();
    let mut frac = (number.fract() * 1e9).round_ties_even();
    if frac.abs() >= 1_000_000_000.0 {
        whole += frac.signum();
        frac = 0.0;
    }
    let whole_i = whole as i64;
    let frac_u = frac.abs() as u64;
    if whole_i == 0 && frac_u == 0 {
        return "0".to_string();
    }
    let sign = if number < 0.0 { "-" } else { "" };
    let abs_whole = whole_i.unsigned_abs();
    if frac_u == 0 {
        format!("{sign}{abs_whole}")
    } else {
        let frac_str = format!("{frac_u:09}");
        let trimmed = frac_str.trim_end_matches('0');
        format!("{sign}{abs_whole}.{trimmed}")
    }
}

fn display_prop(value: &PropertyValue) -> String {
    match value {
        PropertyValue::Number(n) => points(*n),
        PropertyValue::Integer(i) => i.to_string(),
        PropertyValue::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        PropertyValue::Numbers(nums) => numbers(nums),
        PropertyValue::Color(c) => c.to_string(),
        PropertyValue::String(s) => s.clone(),
        PropertyValue::Colors(cs) => cs.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(", "),
        PropertyValue::Strings(ss) => ss.join(", "),
        PropertyValue::DateStep(ds) => ds.to_string(),
    }
}

fn points(value: f64) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    let rounded = if value.abs() >= 1e12 {
        value.round_ties_even()
    } else {
        (value * 10.0).round_ties_even() / 10.0
    };
    let normalized = if rounded == 0.0 { 0.0 } else { rounded };
    let s = format!("{normalized:.1}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" || trimmed.is_empty() {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

fn percent(scale: f64) -> String {
    let pct = (scale * 100.0).round_ties_even();
    let normalized = if pct == 0.0 { 0.0 } else { pct };
    format!("{}%", normalized as i64)
}

fn numbers(nums: &[f64]) -> String {
    let parts: Vec<String> = nums.iter().map(|&n| points(n)).collect();
    format!("[{}]", parts.join(", "))
}
