use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Measurement {
    pub fonts: Vec<FontMeasure>,
    pub boxes: Vec<BoxMeasure>,
    #[serde(default)]
    pub charts: Option<Vec<ChartMeasure>>,
    #[serde(default)]
    pub pictures: Option<Vec<PictureMeasure>>,
    #[serde(default)]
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

fn default_kind() -> String {
    "text".to_string()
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
    #[serde(default)]
    pub scale: Option<f64>,
    #[serde(default)]
    pub height: Option<f64>,
    #[serde(default = "default_kind")]
    pub kind: String,
    #[serde(default)]
    pub rows: Option<Vec<f64>>,
    #[serde(default)]
    pub ink: Option<Vec<Vec<f64>>>,
    #[serde(default)]
    pub tight: Option<f64>,
    #[serde(default)]
    pub runts: Option<Vec<Runt>>,
    #[serde(default)]
    pub left: Option<f64>,
    #[serde(default)]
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
    #[serde(default)]
    pub row: Option<i32>,
    #[serde(default)]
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
    #[serde(default)]
    pub part: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PictureMeasure {
    pub slide: String,
    pub id: String,
    pub owner: String,
    pub drawn: Vec<f64>,
    #[serde(default)]
    pub margins: Option<Vec<f64>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartLabel {
    pub text: String,
    pub rect: Vec<f64>,
    #[serde(default)]
    pub clipped: bool,
    #[serde(default)]
    pub moved: Option<String>,
    #[serde(default)]
    pub part: Option<String>,
}
