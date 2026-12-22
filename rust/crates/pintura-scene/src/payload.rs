use indexmap::IndexMap;
use pintura_model::{
    Chart, ChartSeries, Color, ColorMath, Comment, FileSystem, Layout, NumberFormat, Origin,
    Placeholder, Presentation, Reference, Rejection, Slide, Theme, TracePayload, Variant, json,
    pictures, theme_fonts,
};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::scene::{
    Resolved, SceneBuilder, SceneItem, SceneParagraph, SceneRun, SceneTable, SceneValue,
    SlideScene,
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckPayload {
    pub name: String,
    #[serde(with = "json::vec_f64")]
    pub size: Vec<f64>,
    pub version: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub sections: Vec<SectionPayload>,
    pub slides: Vec<SlidePayload>,
    /// Each placed pick's variants after its first, which `slides` draws in the pick's place.
    pub variants: Vec<SlidePayload>,
    /// The placed picks waiting on the reviewer.
    pub picks: Vec<PickPayload>,
    /// Each resolved pick as last resolved, so a version that still offers it shows what became of it.
    pub resolved: Vec<PickResolvedPayload>,
    pub comments: Vec<Comment>,
    pub fonts: Vec<FontFacePayload>,
}

/// A font file the theme ships, as the page registers it: a CSS family, weight, and style at a URL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FontFacePayload {
    pub family: String,
    pub weight: i32,
    pub style: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionPayload {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub slides: Vec<String>,
}

/// A pick as the page offers it: who offered it, when, and its variants in order, each slide with its intent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickPayload {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    pub variants: Vec<Variant>,
}

/// What a resolved pick kept, or `none`, why, and the order its variants were shown in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickResolvedPayload {
    pub id: String,
    pub chosen: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shown: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlidePayload {
    pub id: String,
    pub number: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    /// The open pick offering the slide as one of its variants.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pick: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rejected: Option<Rejection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<ItemPayload>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guides: Option<Vec<GuidePayload>>,
}

/// An area, or where the layout puts the title or a placeholder, drawn as an overlay.
/// `used` is whether the slide fills it: an element framed by the area, or words for the placeholder.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuidePayload {
    pub kind: String,
    pub name: String,
    pub owner: String,
    #[serde(with = "json::vec_f64")]
    pub rect: Vec<f64>,
    pub used: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemPayload {
    pub id: String,
    pub owner: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_vec_f64")]
    pub frame: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_f64")]
    pub rotate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_f64")]
    pub opacity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<StrokePayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow: Option<ShadowPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_map_f64")]
    pub adjust: Option<IndexMap<String, f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_vec_f64")]
    pub tail: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_vec_f64")]
    pub from: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_vec_f64")]
    pub to: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_vec_f64")]
    pub arc: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_vec_f64")]
    pub crop: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<TextPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chart: Option<ChartPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<TablePayload>,
    pub edit: EditPayload,
}

/// What the mouse may write for an item: each value's key path in the slide's file and its source as drawn,
/// null where the slide leaves the key out, or why it can't, naming the file to edit instead.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditPayload {
    /// The theme's or a layout's file the paths are in, as origins name it; `None` for the slide's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locked: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<SourcePayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<SourcePayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<SourcePayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<SourcePayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_locked: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delete: Option<SourcePayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<SourcePayload>,
    /// The whole stroke, which no outline replaces, and its color and width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<SourcePayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_color: Option<SourcePayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<SourcePayload>,
    /// The text's own alignments, which the title and placeholders take too, and a box's style.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<SourcePayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub valign: Option<SourcePayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<SourcePayload>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourcePayload {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// Column widths and minimum row heights in points, and the cells a merge leaves showing, row by row.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TablePayload {
    #[serde(with = "json::vec_f64")]
    pub widths: Vec<f64>,
    #[serde(with = "json::vec_opt_f64")]
    pub heights: Vec<Option<f64>>,
    pub cells: Vec<CellPayload>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CellPayload {
    pub row: i32,
    pub column: i32,
    pub rows: i32,
    pub columns: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_top: Option<StrokePayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_bottom: Option<StrokePayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_left: Option<StrokePayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_right: Option<StrokePayload>,
    pub text: TextPayload,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<TracePayload>,
}

/// A chart with its data and every property resolved: colors as hex, the font as a family, and formats as
/// their properties. Value axes carry the bounds `AxisScale` resolves.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartPayload {
    #[serde(rename = "type")]
    pub chart_type: String,
    /// `column`, `bar`, `line`, or `pie`.
    pub family: String,
    pub grouping: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend: Option<String>,
    pub categories: Vec<String>,
    pub series: Vec<SeriesPayload>,
    /// Series colors, cycled by series, or by category on a pie; `None` is no fill.
    pub colors: Vec<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_axis: Option<ValueAxisPayload>,
    /// Set when a line is on the secondary axis.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secondary_axis: Option<ValueAxisPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category_axis: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category_labels: Option<bool>,
    /// Set when the categories are dates on a time line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dates: Option<DateAxisPayload>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_f64")]
    pub gap_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_f64")]
    pub overlap: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_f64")]
    pub first_slice_angle: Option<f64>,
    /// A waterfall's categories drawn as totals; its colors are an increase's, a decrease's, and a total's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub totals: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connector_lines: Option<bool>,
    /// `[left, top, right, bottom]` in points.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_vec_f64")]
    pub plot_insets: Option<Vec<f64>>,
    pub text: ChartTextPayload,
    pub grid_color: String,
    pub axis_color: String,
    #[serde(with = "json::f64_or_int")]
    pub axis_width: f64,
    /// The line between slices, in the theme's `light1` as PowerPoint's default chart style draws it.
    pub edge_color: String,
}

mod opt_bars {
    use pintura_model::json::clean_f64_i64;
    use serde::ser::SerializeSeq;
    use serde::{Serialize, Serializer};

    struct BarWrapper<'a>(&'a [f64]);

    impl Serialize for BarWrapper<'_> {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            let mut seq = serializer.serialize_seq(Some(self.0.len()))?;
            for &v in self.0 {
                if let Some(i) = clean_f64_i64(v) {
                    seq.serialize_element(&i)?;
                } else {
                    seq.serialize_element(&v)?;
                }
            }
            seq.end()
        }
    }

    pub fn serialize<S: Serializer>(
        bars: &Option<Vec<Option<Vec<f64>>>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match bars {
            None => serializer.serialize_none(),
            Some(list) => {
                let mut seq = serializer.serialize_seq(Some(list.len()))?;
                for item in list {
                    match item {
                        None => seq.serialize_element(&None::<Vec<f64>>)?,
                        Some(pair) => seq.serialize_element(&BarWrapper(pair))?,
                    }
                }
                seq.end()
            }
        }
    }
}

/// Colors are a point's own color, by category, where the series colors any; on a line they outline its
/// markers. `point_markers` are a line's points' own markers, over the series', by category, and
/// `point_labels` the points' own labels, `None` where a point takes the series'. `dash` is a
/// dashed line's `dash` or `dot`, `None` for a solid one. `outline` outlines a column or bar
/// series, and `outlines`, where any point has its own, is each point's, `None` where it has none. A point
/// color of `none` draws its column hollow.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesPayload {
    pub name: String,
    #[serde(with = "json::vec_opt_f64")]
    pub values: Vec<Option<f64>>,
    #[serde(rename = "type")]
    pub series_type: String,
    pub secondary: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<LabelsPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub markers: Option<MarkersPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub traces: Option<Vec<TracePayload>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colors: Option<Vec<Option<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_markers: Option<Vec<Option<MarkersPayload>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_labels: Option<Vec<Option<LabelsPayload>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline: Option<StrokePayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outlines: Option<Vec<Option<StrokePayload>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spelled_labels: Option<Vec<Option<String>>>,
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "opt_bars::serialize")]
    pub bars: Option<Vec<Option<Vec<f64>>>>,
}

/// A `None` fill is the line's color.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkersPayload {
    pub shape: String,
    #[serde(with = "json::f64_or_int")]
    pub size: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
}

/// A `None` color is the chart's text color. `LabelsPayload::hidden()` is a point's label shown `none` on a series
/// that shows its others.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabelsPayload {
    pub show: String,
    pub position: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<FormatPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    pub bold: bool,
}

impl LabelsPayload {
    pub fn hidden() -> Self {
        Self {
            show: "none".to_string(),
            position: String::new(),
            format: None,
            color: None,
            bold: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValueAxisPayload {
    pub visible: bool,
    #[serde(with = "json::f64_or_int")]
    pub min: f64,
    #[serde(with = "json::f64_or_int")]
    pub max: f64,
    #[serde(with = "json::f64_or_int")]
    pub step: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<FormatPayload>,
    pub gridlines: bool,
    pub reverse: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tick_labels: Option<Vec<String>>,
}

/// A date axis's pattern, and its step between labels; a `None` step is for the page to choose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DateAxisPayload {
    pub pattern: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step_count: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step_unit: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartTextPayload {
    pub font: String,
    #[serde(with = "json::f64_or_int")]
    pub size: f64,
    pub color: String,
}

/// A named format with Libreta's defaults for what it leaves out; `None` where a number shows as written.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatPayload {
    #[serde(with = "json::f64_or_int")]
    pub scale: f64,
    pub decimals: i32,
    pub separator: String,
    pub decimal: String,
    pub prefix: String,
    pub suffix: String,
    pub negative: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub negative_color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrokePayload {
    pub color: String,
    #[serde(with = "json::f64_or_int")]
    pub width: f64,
    pub dash: String,
}

/// A shadow's blur and distance in points, its angle in degrees clockwise from the right, and its
/// opacity from 0 to 100.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShadowPayload {
    pub color: String,
    #[serde(with = "json::f64_or_int")]
    pub opacity: f64,
    #[serde(with = "json::f64_or_int")]
    pub blur: f64,
    #[serde(with = "json::f64_or_int")]
    pub distance: f64,
    #[serde(with = "json::f64_or_int")]
    pub angle: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextPayload {
    #[serde(with = "json::vec_f64")]
    pub insets: Vec<f64>,
    pub valign: String,
    pub fit: String,
    pub wrap: bool,
    pub columns: i32,
    pub paragraphs: Vec<ParagraphPayload>,
}

impl Default for TextPayload {
    fn default() -> Self {
        Self {
            insets: vec![0.0, 0.0, 0.0, 0.0],
            valign: "top".to_string(),
            fit: "none".to_string(),
            wrap: true,
            columns: 1,
            paragraphs: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParagraphPayload {
    pub align: String,
    /// The style that aligns the paragraph, when it is the paragraph's own and so beats the box's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align_style: Option<StyleOriginPayload>,
    #[serde(with = "json::f64_or_int")]
    pub space_before: f64,
    #[serde(with = "json::f64_or_int")]
    pub space_after: f64,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_f64")]
    pub line_spacing: Option<f64>,
    #[serde(with = "json::f64_or_int")]
    pub indent: f64,
    #[serde(with = "json::f64_or_int")]
    pub hanging: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bullet: Option<String>,
    /// The bullet's own color and size, a multiple of the paragraph's, when its level sets them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bullet_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_f64")]
    pub bullet_size: Option<f64>,
    /// The paragraph's own character formatting, which the bullet and an empty paragraph's height take.
    pub mark: RunPayload,
    pub runs: Vec<RunPayload>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleOriginPayload {
    pub style: String,
    pub file: String,
    pub line: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunPayload {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_f64")]
    pub size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field_edit: Option<FieldEditPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<TracePayload>,
}

/// Where a field's value is written in `presentation.yaml`, so typing over it on a slide rewrites it there: a
/// section's name, or a field `fields` defines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldEditPayload {
    pub file: String,
    pub path: String,
    pub source: String,
}

/// Turns scenes into what the page draws: colors as hex, fonts as families, and pictures as URLs the server
/// agrees to serve.
pub struct PayloadBuilder;

impl PayloadBuilder {
    pub fn build<F>(
        presentation: &Presentation,
        version: i64,
        mut picture_url: F,
        mut scenes: Option<&mut HashMap<String, SlideScene>>,
    ) -> DeckPayload
    where
        F: FnMut(&str, Option<&str>) -> String,
    {
        let sections = presentation
            .sections
            .iter()
            .map(|section| SectionPayload {
                name: section.name.clone(),
                slides: section.slides.clone(),
            })
            .collect();

        let mut slides = Vec::with_capacity(presentation.slides.len());
        for slide in &presentation.slides {
            slides.push(Self::slide(
                presentation,
                slide,
                &mut picture_url,
                None,
                scenes.as_deref_mut(),
                None,
            ));
        }

        let mut variants = Vec::with_capacity(presentation.variants.len());
        for slide in &presentation.variants {
            variants.push(Self::slide(
                presentation,
                slide,
                &mut picture_url,
                None,
                scenes.as_deref_mut(),
                None,
            ));
        }

        let picks = presentation
            .picks
            .iter()
            .filter(|pick| {
                presentation
                    .slides
                    .iter()
                    .any(|slide| slide.pick.as_deref() == Some(pick.id.as_str()))
            })
            .map(|pick| PickPayload {
                id: pick.id.clone(),
                by: pick.by.clone(),
                date: pick.date.clone(),
                variants: pick.variants.clone(),
            })
            .collect();

        let mut grouped: IndexMap<&str, &pintura_model::Pick> = IndexMap::new();
        for pick in &presentation.resolved_picks {
            grouped.insert(pick.id.as_str(), pick);
        }
        let resolved = grouped
            .into_values()
            .map(|pick| {
                let res = pick.resolved.as_ref().expect("resolved pick must have resolved");
                PickResolvedPayload {
                    id: pick.id.clone(),
                    chosen: res.chosen.clone(),
                    why: res.why.clone(),
                    shown: res.shown.clone(),
                }
            })
            .collect();

        let fonts = presentation
            .theme
            .faces
            .iter()
            .map(|face| FontFacePayload {
                family: face.family.clone(),
                weight: face.weight,
                style: if face.italic {
                    "italic".to_string()
                } else {
                    "normal".to_string()
                },
                url: picture_url(&face.path, None),
            })
            .collect();

        DeckPayload {
            name: presentation.name.clone(),
            size: presentation.size.clone(),
            version,
            error: None,
            sections,
            slides,
            variants,
            picks,
            resolved,
            comments: presentation.comments.clone(),
            fonts,
        }
    }

    /// The slide as drawn; with `stage`, a layout's specimen on which the mouse writes the
    /// theme's and layout's files instead, its areas drawn as items to move.
    pub fn slide<F>(
        presentation: &Presentation,
        slide: &Slide,
        mut picture_url: F,
        stage: Option<&Layout>,
        scenes: Option<&mut HashMap<String, SlideScene>>,
        built: Option<&SlideScene>,
    ) -> SlidePayload
    where
        F: FnMut(&str, Option<&str>) -> String,
    {
        let owned_scene: SlideScene;
        let scene: &SlideScene = if let Some(b) = built {
            b
        } else if let Some(cache) = scenes {
            if !cache.contains_key(&slide.id) {
                match SceneBuilder::build(presentation, slide) {
                    Ok(built_scene) => {
                        cache.insert(slide.id.clone(), built_scene);
                    }
                    Err(err) => {
                        return SlidePayload {
                            id: slide.id.clone(),
                            number: slide.number,
                            title: None,
                            layout: None,
                            section: slide.section.clone(),
                            pick: slide.pick.clone(),
                            rejected: slide.rejected.clone(),
                            background: None,
                            error: Some(err.to_string()),
                            items: None,
                            guides: None,
                        };
                    }
                }
            }
            &cache[&slide.id]
        } else {
            match SceneBuilder::build(presentation, slide) {
                Ok(built_scene) => {
                    owned_scene = built_scene;
                    &owned_scene
                }
                Err(err) => {
                    return SlidePayload {
                        id: slide.id.clone(),
                        number: slide.number,
                        title: None,
                        layout: None,
                        section: slide.section.clone(),
                        pick: slide.pick.clone(),
                        rejected: slide.rejected.clone(),
                        background: None,
                        error: Some(err.to_string()),
                        items: None,
                        guides: None,
                    };
                }
            }
        };

        let theme = &presentation.theme;
        let title = scene
            .items
            .iter()
            .find(|item| item.role.as_deref() == Some("title"));
        let items = match stage {
            None => scene
                .items
                .iter()
                .map(|item| {
                    let mut payload = Self::item(item, theme, &mut picture_url);
                    payload.edit = Self::edit(slide, item);
                    payload
                })
                .collect(),
            Some(stage_layout) => {
                let mut list: Vec<ItemPayload> = scene
                    .items
                    .iter()
                    .map(|item| {
                        let mut payload = Self::item(item, theme, &mut picture_url);
                        payload.edit = Self::stage_edit(item);
                        payload
                    })
                    .collect();
                list.extend(Self::stage_areas(theme, stage_layout));
                list
            }
        };

        SlidePayload {
            id: slide.id.clone(),
            number: slide.number,
            title: title.and_then(|t| t.paragraphs.as_ref().map(|ps| ps[0].plain_text())),
            layout: Some(slide.layout.clone()),
            section: slide.section.clone(),
            pick: slide.pick.clone(),
            rejected: slide.rejected.clone(),
            background: Self::hex_value(&scene.background.value, theme),
            error: None,
            items: Some(items),
            guides: if stage.is_none() {
                Some(Self::guides(theme, slide))
            } else {
                None
            },
        }
    }

    fn stage_areas(theme: &Theme, layout: &Layout) -> Vec<ItemPayload> {
        theme
            .areas_of(layout)
            .into_iter()
            .map(|(name, area, owner)| ItemPayload {
                id: name.to_string(),
                owner: owner.to_string(),
                kind: "area".to_string(),
                frame: Some(area.rect.clone()),
                edit: EditPayload {
                    file: Some(area.origin.file.clone()),
                    frame: Some(Self::source(&area.origin)),
                    ..Default::default()
                },
                ..Default::default()
            })
            .collect()
    }

    /// What the mouse writes for an item on a layout's specimen: the frame where it's set, whichever of the
    /// theme's or layout's files that is, and an element's fill and outline, or its deletion, in its own file.
    /// The specimen's words are the slides' to write.
    fn stage_edit(item: &SceneItem) -> EditPayload {
        let words = item
            .paragraphs
            .as_ref()
            .map(|_| "the layout's text is each slide's to write".to_string());
        if let Some(element) = &item.element {
            return Self::painted(
                EditPayload {
                    file: Some(element.origin.file.clone()),
                    frame: element.origins.get("frame").map(Self::source),
                    from: element.origins.get("from").map(Self::source),
                    to: element.origins.get("to").map(Self::source),
                    text_locked: words,
                    delete: Some(Self::source(&element.origin)),
                    ..Default::default()
                },
                element,
            );
        }
        if let Some(origin) = item
            .properties
            .get("frame")
            .and_then(|placed| placed.origin.as_ref())
        {
            EditPayload {
                file: Some(origin.file.clone()),
                frame: Some(Self::source(origin)),
                text_locked: words,
                ..Default::default()
            }
        } else {
            EditPayload {
                locked: Some(format!("{} has no frame of its own to move", item.id)),
                text_locked: words,
                ..Default::default()
            }
        }
    }

    fn guides(theme: &Theme, slide: &Slide) -> Vec<GuidePayload> {
        let layout = &theme.layouts[&slide.layout];
        let mut guides = Vec::new();
        let framed: HashSet<&str> = slide
            .elements
            .iter()
            .filter_map(|element| element.frame.as_ref().and_then(|f| f.area.as_deref()))
            .collect();
        for (name, area, owner) in theme.areas_of(layout) {
            guides.push(GuidePayload {
                kind: "area".to_string(),
                name: name.to_string(),
                owner: owner.to_string(),
                rect: area.rect.clone(),
                used: framed.contains(name),
            });
        }

        let mut push_placeholder = |name: &str, used: bool| {
            let (frame, owner) = theme.placeholder_frame(layout, name, None);
            if let Some(f) = frame {
                guides.push(GuidePayload {
                    kind: "placeholder".to_string(),
                    name: name.to_string(),
                    owner: owner.to_string(),
                    rect: f.rect.clone(),
                    used,
                });
            }
        };

        if theme.has_title(layout) {
            push_placeholder("title", slide.title.is_some());
        }
        for name in theme.placeholder_names(layout) {
            push_placeholder(name, slide.placeholders.contains_key(name));
        }
        guides
    }

    fn item<F>(item: &SceneItem, theme: &Theme, mut picture_url: F) -> ItemPayload
    where
        F: FnMut(&str, Option<&str>) -> String,
    {
        let properties = &item.properties;
        let get_str = |key: &str| -> Option<String> {
            properties
                .get(key)
                .and_then(|r| r.value.as_str())
                .map(|s| s.to_string())
        };
        let get_f64 = |key: &str| -> Option<f64> {
            properties.get(key).and_then(|r| r.value.as_f64())
        };
        let get_nums = |key: &str| -> Option<Vec<f64>> {
            properties
                .get(key)
                .and_then(|r| r.value.as_numbers())
                .map(|s| s.to_vec())
        };

        let mut adjust = IndexMap::new();
        for (key, resolved) in properties {
            if let Some(suffix) = key.strip_prefix("adjust.") {
                if let Some(val) = resolved.value.as_f64() {
                    adjust.insert(suffix.to_string(), val);
                }
            }
        }
        let picture = item
            .element
            .as_ref()
            .and_then(|e| e.picture_path.as_deref());
        let fill = properties
            .get("fill")
            .and_then(|painted| Self::hex_value(&painted.value, theme));

        ItemPayload {
            id: item.id.clone(),
            owner: item.owner.clone(),
            kind: item.kind.clone(),
            role: item.role.clone(),
            frame: item.frame().map(|f| f.rect.clone()),
            rotate: get_f64("rotate"),
            flip: get_str("flip"),
            opacity: get_f64("opacity"),
            fill: fill.clone(),
            stroke: Self::stroke(properties, theme, "stroke"),
            shadow: Self::shadow(properties, theme),
            shape: get_str("shape"),
            direction: if item.kind == "shape" {
                get_str("direction")
            } else {
                None
            },
            adjust: if adjust.is_empty() {
                None
            } else {
                Some(adjust)
            },
            tail: get_nums("tail"),
            from: item.from().map(|s| s.to_vec()),
            to: item.to().map(|s| s.to_vec()),
            arc: item.arc().map(|a| a.to_vec()),
            start: get_str("start"),
            end: get_str("end"),
            picture: picture.map(|p| picture_url(p, fill.as_deref())),
            fit: if item.kind == "picture" {
                get_str("fit")
            } else {
                None
            },
            crop: get_nums("crop"),
            alt: get_str("alt"),
            link: get_str("link"),
            text: item
                .paragraphs
                .as_ref()
                .map(|ps| Self::text(&item.properties, ps, theme)),
            chart: item
                .chart
                .as_ref()
                .map(|c| Self::chart(c, properties, theme)),
            table: item.table.as_ref().map(|t| Self::table(t, theme)),
            edit: EditPayload::default(),
        }
    }

    fn edit(slide: &Slide, item: &SceneItem) -> EditPayload {
        if item.owner != "slide" {
            let locked = format!(
                "{} is on the {}; change it in {}",
                item.id, item.owner, item.origin.file
            );
            return EditPayload {
                locked: Some(locked.clone()),
                text_locked: item.paragraphs.as_ref().map(|_| locked),
                ..Default::default()
            };
        }
        let Some(element) = &item.element else {
            let words: &Placeholder = if item.role.as_deref() == Some("title") {
                slide.title.as_ref().unwrap()
            } else {
                &slide.placeholders[&item.id]
            };
            let text = words
                .origins
                .get("text")
                .or_else(|| words.text.as_ref().map(|_| &words.origin));
            let own = |key: &str| -> SourcePayload {
                words
                    .properties
                    .origins
                    .get(key)
                    .map(Self::source)
                    .unwrap_or_else(|| SourcePayload {
                        path: format!("{}.{key}", words.origin.path),
                        source: None,
                    })
            };
            return EditPayload {
                frame: Some(
                    words
                        .origins
                        .get("frame")
                        .map(Self::source)
                        .unwrap_or_else(|| SourcePayload {
                            path: format!("{}.frame", words.origin.path),
                            source: None,
                        }),
                ),
                text: text.map(Self::source),
                align: Some(own("align")),
                valign: Some(own("valign")),
                ..Default::default()
            };
        };

        let mut edit = Self::painted(
            EditPayload {
                frame: element.origins.get("frame").map(Self::source),
                from: element.origins.get("from").map(Self::source),
                to: element.origins.get("to").map(Self::source),
                text: if element.text.is_some() {
                    element.origins.get("text").map(Self::source)
                } else {
                    None
                },
                delete: Some(Self::source(&element.origin)),
                ..Default::default()
            },
            element,
        );
        edit.align = Self::worded(element, &element.properties.origins, "align");
        edit.valign = Self::worded(element, &element.properties.origins, "valign");
        edit.style = Self::worded(element, &element.origins, "style");
        edit
    }

    /// Where a text box's or shape's own value is written, or would be.
    fn worded(
        element: &pintura_model::Element,
        origins: &IndexMap<String, Origin>,
        key: &str,
    ) -> Option<SourcePayload> {
        if element.kind != "text" && element.kind != "shape" {
            return None;
        }
        Some(
            origins
                .get(key)
                .map(Self::source)
                .unwrap_or_else(|| SourcePayload {
                    path: format!("{}.{key}", element.origin.path),
                    source: None,
                }),
        )
    }

    /// Where the element's own fill and stroke are written, or would be: a text box or shape takes both, an
    /// arc or a line only a stroke.
    fn painted(mut edit: EditPayload, element: &pintura_model::Element) -> EditPayload {
        if !matches!(element.kind.as_str(), "text" | "shape" | "line" | "arc") {
            return edit;
        }
        let path = &element.origin.path;
        let own = |origins: &IndexMap<String, Origin>, key: &str, at: &str| -> SourcePayload {
            origins
                .get(key)
                .map(Self::source)
                .unwrap_or_else(|| SourcePayload {
                    path: format!("{path}.{at}"),
                    source: None,
                })
        };
        let empty = IndexMap::new();
        let stroke = element
            .stroke
            .as_ref()
            .map(|s| &s.origins)
            .unwrap_or(&empty);
        edit.fill = if element.kind == "line" || element.kind == "arc" {
            None
        } else {
            Some(own(&element.origins, "fill", "fill"))
        };
        edit.stroke = Some(own(&element.origins, "stroke", "stroke"));
        edit.stroke_color = Some(own(stroke, "color", "stroke.color"));
        edit.stroke_width = Some(own(stroke, "width", "stroke.width"));
        edit
    }

    fn source(origin: &Origin) -> SourcePayload {
        SourcePayload {
            path: origin.path.clone(),
            source: origin.source.clone(),
        }
    }

    fn table(table: &SceneTable, theme: &Theme) -> TablePayload {
        TablePayload {
            widths: table
                .widths
                .iter()
                .map(|w| w.value.as_f64().unwrap())
                .collect(),
            heights: table
                .heights
                .iter()
                .map(|h| h.as_ref().map(|r| r.value.as_f64().unwrap()))
                .collect(),
            cells: table
                .cells
                .iter()
                .map(|cell| CellPayload {
                    row: cell.row,
                    column: cell.column,
                    rows: cell.rows,
                    columns: cell.columns,
                    fill: cell.fill().and_then(|c| Self::hex(c, theme)),
                    border_top: Self::stroke(&cell.properties, theme, "border_top"),
                    border_bottom: Self::stroke(&cell.properties, theme, "border_bottom"),
                    border_left: Self::stroke(&cell.properties, theme, "border_left"),
                    border_right: Self::stroke(&cell.properties, theme, "border_right"),
                    text: Self::text(&cell.properties, &cell.paragraphs, theme),
                    trace: cell.trace.clone(),
                })
                .collect(),
        }
    }

    fn chart(
        chart: &Chart,
        properties: &IndexMap<String, Resolved>,
        theme: &Theme,
    ) -> ChartPayload {
        let value = |key: &str| -> Option<&SceneValue> { properties.get(key).map(|r| &r.value) };
        let text = Self::hex_value(value("text.color").unwrap(), theme).unwrap();

        let labels = |prefix: &str| -> Option<LabelsPayload> {
            let show = value(&format!("{prefix}data_labels.show"))
                .and_then(|v| v.as_str())
                .unwrap_or("none");
            if show == "none" {
                None
            } else {
                Some(LabelsPayload {
                    show: show.to_string(),
                    position: value(&format!("{prefix}data_labels.position"))
                        .and_then(|v| v.as_str())
                        .unwrap()
                        .to_string(),
                    format: Self::format(
                        value(&format!("{prefix}data_labels.format")).and_then(|v| v.as_str()),
                        theme,
                    ),
                    color: value(&format!("{prefix}data_labels.color"))
                        .and_then(|v| Self::hex_value(v, theme)),
                    bold: value(&format!("{prefix}data_labels.bold"))
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                })
            }
        };

        let markers = |prefix: &str| -> Option<MarkersPayload> {
            let shape = value(&format!("{prefix}markers.shape")).and_then(|v| v.as_str())?;
            if shape == "none" {
                return None;
            }
            Some(MarkersPayload {
                shape: shape.to_string(),
                size: value(&format!("{prefix}markers.size"))
                    .and_then(|v| v.as_f64())
                    .unwrap(),
                fill: value(&format!("{prefix}markers.fill"))
                    .and_then(|v| Self::hex_value(v, theme)),
            })
        };

        // A point's own marker keys over its series', or None where it has none and draws the series' marker;
        // shape none drops the series' marker from that point.
        let point_markers = |prefix: &str, category: &str| -> Option<MarkersPayload> {
            let point = format!("{prefix}points.{category}.markers.");
            if !["shape", "size", "fill"]
                .iter()
                .any(|key| properties.contains_key(&format!("{point}{key}")))
            {
                return None;
            }
            let own = |key: &str| -> Option<&SceneValue> {
                value(&format!("{point}{key}")).or_else(|| value(&format!("{prefix}markers.{key}")))
            };
            match own("shape").and_then(|v| v.as_str()) {
                Some(shape) if shape != "none" => Some(MarkersPayload {
                    shape: shape.to_string(),
                    size: own("size")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(SceneBuilder::DEFAULT_MARKER_SIZE),
                    fill: own("fill").and_then(|v| Self::hex_value(v, theme)),
                }),
                _ => Some(MarkersPayload {
                    shape: "none".to_string(),
                    size: 0.0,
                    fill: None,
                }),
            }
        };

        let axis = |name: &str| -> Option<ValueAxisPayload> {
            let visible = value(&format!("{name}.visible")).and_then(|v| v.as_bool())?;
            let min = value(&format!("{name}.min"))
                .and_then(|v| v.as_f64())
                .unwrap();
            let max = value(&format!("{name}.max"))
                .and_then(|v| v.as_f64())
                .unwrap();
            let step = value(&format!("{name}.step"))
                .and_then(|v| v.as_f64())
                .unwrap();
            let format_name = value(&format!("{name}.format")).and_then(|v| v.as_str());
            let format = format_name.and_then(|n| theme.styles.formats.get(n));
            let tick_labels = format.map(|f| Self::spell_ticks(min, max, step, f));
            Some(ValueAxisPayload {
                visible,
                min,
                max,
                step,
                format: Self::format(format_name, theme),
                gridlines: value(&format!("{name}.gridlines"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                reverse: value(&format!("{name}.reverse"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                tick_labels,
            })
        };

        let spell_series_labels =
            |series: &ChartSeries, prefix: &str| -> Option<Vec<Option<String>>> {
                if chart.family() == "pie" {
                    return None;
                }
                let mut spelled = Vec::with_capacity(series.values.len());
                let mut any = false;
                for point in 0..series.values.len() {
                    let Some(raw) = series.values[point] else {
                        spelled.push(None);
                        continue;
                    };
                    let point_prefix = if point < chart.categories.len() {
                        format!("{prefix}points.{}.", chart.categories[point])
                    } else {
                        String::new()
                    };
                    let has_point = !point_prefix.is_empty()
                        && properties.contains_key(&format!("{point_prefix}data_labels.show"));
                    let show = value(&if has_point {
                        format!("{point_prefix}data_labels.show")
                    } else {
                        format!("{prefix}data_labels.show")
                    })
                    .and_then(|v| v.as_str())
                    .unwrap_or("none");
                    if show != "value" {
                        spelled.push(None);
                        continue;
                    }
                    let format_name = value(&if has_point {
                        format!("{point_prefix}data_labels.format")
                    } else {
                        format!("{prefix}data_labels.format")
                    })
                    .and_then(|v| v.as_str());
                    if let Some(fmt) = format_name.and_then(|n| theme.styles.formats.get(n)) {
                        spelled.push(Some(fmt.spell(raw)));
                        any = true;
                    } else {
                        spelled.push(None);
                    }
                }
                if any { Some(spelled) } else { None }
            };

        let waterfall_bars: Option<Vec<Option<Vec<f64>>>> = if chart.chart_type == "waterfall" {
            Some(
                chart
                    .bars()
                    .into_iter()
                    .map(|bar| bar.map(|(from, to)| vec![from, to]))
                    .collect(),
            )
        } else {
            None
        };

        let series = chart
            .series
            .iter()
            .enumerate()
            .map(|(index, series)| {
                let traces = chart.book.as_ref().map(|book| {
                    let lines = chart.lines.as_ref().unwrap();
                    let columns = chart.columns.as_ref().unwrap();
                    if chart.series_in == "columns" {
                        lines
                            .iter()
                            .map(|line| TracePayload {
                                book: book.clone(),
                                line: line.clone(),
                                column: columns[index].clone(),
                            })
                            .collect()
                    } else {
                        columns
                            .iter()
                            .map(|column| TracePayload {
                                book: book.clone(),
                                line: lines[index].clone(),
                                column: column.clone(),
                            })
                            .collect()
                    }
                });
                let bars = if index == 0 {
                    waterfall_bars.clone()
                } else {
                    None
                };
                if !chart.series_options.contains_key(&series.name) {
                    return SeriesPayload {
                        name: series.name.clone(),
                        values: series.values.clone(),
                        series_type: chart.family().to_string(),
                        secondary: false,
                        labels: labels(""),
                        markers: if chart.family() == "line" {
                            markers("")
                        } else {
                            None
                        },
                        traces,
                        colors: None,
                        point_markers: None,
                        point_labels: None,
                        dash: None,
                        outline: None,
                        outlines: None,
                        spelled_labels: spell_series_labels(series, ""),
                        bars,
                    };
                }
                let prefix = format!("series.{}.", series.name);
                let colors: Vec<Option<String>> = chart
                    .categories
                    .iter()
                    .map(|category| {
                        value(&format!("{prefix}points.{category}.color"))
                            .and_then(|v| v.as_color())
                            .and_then(|color| {
                                if color.is_none() {
                                    Some("none".to_string())
                                } else {
                                    Self::hex(color, theme)
                                }
                            })
                    })
                    .collect();
                let outline = Self::stroke(properties, theme, &format!("{prefix}outline"));
                let outlines: Vec<Option<StrokePayload>> = chart
                    .categories
                    .iter()
                    .map(|category| {
                        let point = format!("{prefix}points.{category}.outline");
                        if properties.contains_key(&point) {
                            None
                        } else {
                            Self::stroke(properties, theme, &point).or_else(|| outline.clone())
                        }
                    })
                    .collect();
                let point_outlines = chart.categories.iter().any(|category| {
                    let prefix_point = format!("{prefix}points.{category}.outline");
                    properties.keys().any(|key| key.starts_with(&prefix_point))
                });
                let point_markers_list: Vec<Option<MarkersPayload>> = chart
                    .categories
                    .iter()
                    .map(|category| point_markers(&prefix, category))
                    .collect();
                let point_labels_list: Vec<Option<LabelsPayload>> = chart
                    .categories
                    .iter()
                    .map(|category| {
                        let point = format!("{prefix}points.{category}.");
                        if properties.contains_key(&format!("{point}data_labels.show")) {
                            Some(labels(&point).unwrap_or_else(LabelsPayload::hidden))
                        } else {
                            None
                        }
                    })
                    .collect();

                SeriesPayload {
                    name: series.name.clone(),
                    values: series.values.clone(),
                    series_type: value(&format!("{prefix}type"))
                        .and_then(|v| v.as_str())
                        .unwrap_or(chart.family())
                        .to_string(),
                    secondary: value(&format!("{prefix}axis")).and_then(|v| v.as_str())
                        == Some("secondary"),
                    labels: labels(&prefix),
                    markers: markers(&prefix),
                    traces,
                    colors: if colors.iter().any(|c| c.is_some()) {
                        Some(colors)
                    } else {
                        None
                    },
                    point_markers: if point_markers_list.iter().any(|m| m.is_some()) {
                        Some(point_markers_list)
                    } else {
                        None
                    },
                    point_labels: if point_labels_list.iter().any(|l| l.is_some()) {
                        Some(point_labels_list)
                    } else {
                        None
                    },
                    dash: value(&format!("{prefix}dash"))
                        .and_then(|v| v.as_str())
                        .filter(|&d| d != "solid")
                        .map(|d| d.to_string()),
                    outline,
                    outlines: if point_outlines { Some(outlines) } else { None },
                    spelled_labels: spell_series_labels(series, &prefix),
                    bars,
                }
            })
            .collect();

        let series_colors = value("series_colors")
            .and_then(|v| v.as_colors())
            .unwrap()
            .iter()
            .map(|c| Self::hex(c, theme))
            .collect();

        ChartPayload {
            chart_type: chart.chart_type.clone(),
            family: chart.family().to_string(),
            grouping: chart.grouping().to_string(),
            title: value("title")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            legend: value("legend")
                .and_then(|v| v.as_str())
                .filter(|&l| l != "none")
                .map(|s| s.to_string()),
            categories: chart.categories.clone(),
            series,
            colors: series_colors,
            value_axis: axis("value_axis"),
            secondary_axis: axis("secondary_axis"),
            category_axis: value("category_axis.visible").and_then(|v| v.as_bool()),
            category_labels: value("category_axis.labels").and_then(|v| v.as_bool()),
            dates: value("category_axis.format")
                .and_then(|v| v.as_str())
                .map(|dates| {
                    let step = value("category_axis.step").and_then(|v| v.as_date_step());
                    DateAxisPayload {
                        pattern: theme.styles.formats[dates].date.clone().unwrap(),
                        step_count: step.map(|s| s.count),
                        step_unit: step.map(|s| s.unit.clone()),
                    }
                }),
            gap_width: value("gap_width").and_then(|v| v.as_f64()),
            overlap: value("overlap").and_then(|v| v.as_f64()),
            first_slice_angle: value("first_slice_angle").and_then(|v| v.as_f64()),
            totals: value("totals")
                .and_then(|v| v.as_strings())
                .map(|s| s.to_vec()),
            connector_lines: value("connector_lines").and_then(|v| v.as_bool()),
            plot_insets: value("plot.insets")
                .and_then(|v| v.as_numbers())
                .map(|s| s.to_vec()),
            text: ChartTextPayload {
                font: Self::family(value("text.font").and_then(|v| v.as_str()).unwrap(), theme),
                size: value("text.size").and_then(|v| v.as_f64()).unwrap(),
                color: text.clone(),
            },
            grid_color: ColorMath::luminance(&text, 0.15, 0.85),
            axis_color: value("category_axis.stroke.color")
                .and_then(|v| Self::hex_value(v, theme))
                .unwrap_or_else(|| ColorMath::luminance(&text, 0.25, 0.75)),
            axis_width: value("category_axis.stroke.width")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.75),
            edge_color: theme.colors["light1"].clone(),
        }
    }

    fn spell_ticks(min: f64, max: f64, step: f64, format: &NumberFormat) -> Vec<String> {
        if !((max - min) / step <= 100.0) {
            return vec![format.spell(min), format.spell(max)];
        }
        let mut labels = Vec::new();
        let mut index = 0;
        loop {
            let tick = min + (index as f64) * step;
            if tick > max + step * 1e-9 {
                break;
            }
            labels.push(format.spell(if tick.abs() < step * 1e-9 { 0.0 } else { tick }));
            index += 1;
        }
        labels
    }

    fn format(name: Option<&str>, theme: &Theme) -> Option<FormatPayload> {
        let name = name?;
        let format = &theme.styles.formats[name];
        let negative = format
            .negative_style
            .as_deref()
            .and_then(|s| theme.styles.styles[s].color.as_ref());
        Some(FormatPayload {
            scale: format.scale.unwrap_or(1.0),
            decimals: format.decimals.unwrap_or(0),
            separator: format
                .separator
                .clone()
                .unwrap_or_else(|| ",".to_string()),
            decimal: format.decimal.clone().unwrap_or_else(|| ".".to_string()),
            prefix: format.prefix.clone().unwrap_or_default(),
            suffix: format.suffix.clone().unwrap_or_default(),
            negative: format
                .negative
                .clone()
                .unwrap_or_else(|| "parentheses".to_string()),
            negative_color: negative.and_then(|c| Self::hex(c, theme)),
        })
    }

    fn stroke(
        properties: &IndexMap<String, Resolved>,
        theme: &Theme,
        key: &str,
    ) -> Option<StrokePayload> {
        let color = properties.get(&format!("{key}.color"))?;
        let width = properties.get(&format!("{key}.width"))?;
        let dash = properties
            .get(&format!("{key}.dash"))
            .and_then(|r| r.value.as_str())
            .unwrap_or("solid")
            .to_string();
        Some(StrokePayload {
            color: Self::hex_value(&color.value, theme)?,
            width: width.value.as_f64()?,
            dash,
        })
    }

    /// A shadow with a color, any number it leaves out 0 and its opacity full.
    fn shadow(properties: &IndexMap<String, Resolved>, theme: &Theme) -> Option<ShadowPayload> {
        let color = properties.get("shadow.color")?;
        let number = |key: &str, absent: f64| -> f64 {
            properties
                .get(&format!("shadow.{key}"))
                .and_then(|r| r.value.as_f64())
                .unwrap_or(absent)
        };
        Some(ShadowPayload {
            color: Self::hex_value(&color.value, theme)?,
            opacity: number("opacity", 100.0),
            blur: number("blur", 0.0),
            distance: number("distance", 0.0),
            angle: number("angle", 0.0),
        })
    }

    fn text(
        properties: &IndexMap<String, Resolved>,
        paragraphs: &[SceneParagraph],
        theme: &Theme,
    ) -> TextPayload {
        TextPayload {
            insets: properties
                .get("insets")
                .and_then(|r| r.value.as_numbers())
                .map(|s| s.to_vec())
                .unwrap_or_else(|| vec![0.0, 0.0, 0.0, 0.0]),
            valign: properties
                .get("valign")
                .and_then(|r| r.value.as_str())
                .unwrap_or("top")
                .to_string(),
            fit: properties
                .get("fit")
                .and_then(|r| r.value.as_str())
                .unwrap_or("none")
                .to_string(),
            wrap: properties
                .get("wrap")
                .and_then(|r| r.value.as_bool())
                .unwrap_or(true),
            columns: properties
                .get("columns")
                .and_then(|r| r.value.as_i32())
                .unwrap_or(1),
            paragraphs: paragraphs
                .iter()
                .map(|p| Self::paragraph(p, theme))
                .collect(),
        }
    }

    fn paragraph(paragraph: &SceneParagraph, theme: &Theme) -> ParagraphPayload {
        let properties = &paragraph.properties;
        let number = |key: &str| -> f64 {
            properties
                .get(key)
                .and_then(|r| r.value.as_f64())
                .unwrap_or(0.0)
        };
        let align_style = if paragraph.style_aligns {
            properties
                .get("align")
                .and_then(|align| align.origin.as_ref())
                .map(|origin| StyleOriginPayload {
                    style: paragraph.style.clone().unwrap(),
                    file: origin.file.clone(),
                    line: origin.line,
                })
        } else {
            None
        };
        ParagraphPayload {
            align: paragraph.align().to_string(),
            align_style,
            space_before: number("space_before"),
            space_after: number("space_after"),
            line_spacing: if properties.contains_key("line_spacing") {
                Some(number("line_spacing"))
            } else {
                None
            },
            indent: paragraph
                .indent
                .as_ref()
                .and_then(|r| r.value.as_f64())
                .unwrap_or(0.0),
            hanging: paragraph
                .hanging
                .as_ref()
                .and_then(|r| r.value.as_f64())
                .unwrap_or(0.0),
            bullet: paragraph
                .bullet
                .as_ref()
                .and_then(|r| r.value.as_str())
                .map(|s| s.to_string()),
            bullet_color: if paragraph.bullet.is_none() {
                None
            } else {
                paragraph
                    .bullet_color
                    .as_ref()
                    .and_then(|r| Self::hex_value(&r.value, theme))
            },
            bullet_size: if paragraph.bullet.is_none() {
                None
            } else {
                paragraph
                    .bullet_size
                    .as_ref()
                    .and_then(|r| r.value.as_f64())
            },
            mark: Self::run("", None, properties, theme),
            runs: paragraph
                .runs
                .iter()
                .map(|run| {
                    let mut payload = Self::run(&run.text, run.link.as_deref(), &run.properties, theme);
                    payload.field = run.field.clone();
                    payload.field_edit = Self::field_edit(run);
                    payload.trace = Reference::trace(run.field.as_deref());
                    payload
                })
                .collect(),
        }
    }

    fn field_edit(run: &SceneRun) -> Option<FieldEditPayload> {
        let field = run.field.as_deref()?;
        if field == "slide" || Reference::looks(field) {
            return None;
        }
        let source = run.origin.source.as_ref()?;
        if run.origin.path.is_empty() {
            return None;
        }
        Some(FieldEditPayload {
            file: run.origin.file.clone(),
            path: run.origin.path.clone(),
            source: source.clone(),
        })
    }

    fn run(
        text: &str,
        link: Option<&str>,
        properties: &IndexMap<String, Resolved>,
        theme: &Theme,
    ) -> RunPayload {
        let flag = |key: &str| -> Option<bool> {
            if properties.get(key).and_then(|r| r.value.as_bool()) == Some(true) {
                Some(true)
            } else {
                None
            }
        };
        RunPayload {
            text: text.to_string(),
            font: properties
                .get("font")
                .and_then(|r| r.value.as_str())
                .map(|f| Self::family(f, theme)),
            size: properties.get("size").and_then(|r| r.value.as_f64()),
            color: properties
                .get("color")
                .and_then(|r| Self::hex_value(&r.value, theme)),
            bold: flag("bold"),
            italic: flag("italic"),
            underline: flag("underline"),
            link: link.map(|s| s.to_string()),
            field: None,
            field_edit: None,
            trace: None,
        }
    }

    pub fn family(font: &str, theme: &Theme) -> String {
        theme
            .fonts
            .get(font)
            .cloned()
            .unwrap_or_else(|| font.to_string())
    }

    pub fn hex(color: &Color, theme: &Theme) -> Option<String> {
        if color.is_none() {
            None
        } else {
            Some(ColorMath::resolve(color, theme))
        }
    }

    pub fn hex_value(value: &SceneValue, theme: &Theme) -> Option<String> {
        value.as_color().and_then(|c| Self::hex(c, theme))
    }

    /// A picture's type, or a font's, which the page loads but no slide may place.
    pub fn served_type(path: &str) -> Option<&'static str> {
        let p = Path::new(path);
        pictures::content_type(p).or_else(|| theme_fonts::content_type(p))
    }

    /// Every picture the layouts, the slides and the variants of open picks place, and every font the theme
    /// ships.
    pub fn presentation_media(presentation: &Presentation) -> HashSet<String> {
        presentation
            .theme
            .layouts
            .values()
            .flat_map(|layout| layout.elements.iter())
            .chain(
                presentation
                    .offered()
                    .into_iter()
                    .flat_map(|slide| slide.elements.iter()),
            )
            .filter_map(|element| element.picture_path.clone())
            .chain(presentation.theme.faces.iter().map(|face| face.path.clone()))
            .collect()
    }

    /// A picture's or font's address, naming the revision it's read at when that isn't the working tree.
    pub fn media_url(files: &dyn FileSystem, path: &str, fill: Option<&str>) -> String {
        let stamp = files.stamp(Path::new(path));
        let mut url = format!(
            "api/media?path={}&v={}",
            escape_data_string(path),
            escape_data_string(&stamp)
        );
        if let Some(tree) = files.git_tree() {
            url.push_str(&format!("&at={}", tree.commit));
        }
        match fill {
            None => url,
            Some(hex) => format!("{url}&fill={}", escape_data_string(hex)),
        }
    }
}

fn escape_data_string(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len());
    for &byte in input.as_bytes() {
        if matches!(
            byte,
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~'
        ) {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0F) as usize] as char);
        }
    }
    out
}
