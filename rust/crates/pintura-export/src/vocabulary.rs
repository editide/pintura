//! The names, enums, and key formats between Pintura's model and editide's PowerPoint tools, each defined once for the
//! exporter and the importer.

use std::collections::BTreeSet;

/// What PowerPoint names the slides before the first section, and so what a presentation's are named.
pub const DEFAULT_SECTION: &str = "Default Section";

/// Notes how export and import work around gaps in editide's tools, so each workaround can be dropped as editide lands
/// its fix. Only debug builds keep them.
#[derive(Debug, Clone, Default)]
pub struct Workarounds {
    notes: BTreeSet<String>,
}

impl Workarounds {
    pub fn add(&mut self, note: &str) {
        if cfg!(debug_assertions) {
            self.notes.insert(note.to_string());
        }
    }

    pub fn extend(&mut self, other: &Workarounds) {
        self.notes.extend(other.notes.iter().cloned());
    }

    pub fn notes(&self) -> Vec<String> {
        self.notes.iter().cloned().collect()
    }
}

/// Model theme color names with the tools' scheme names.
pub const SCHEMES: [(&str, &str); 12] = [
    ("dark1", "dk1"),
    ("light1", "lt1"),
    ("dark2", "dk2"),
    ("light2", "lt2"),
    ("accent1", "accent1"),
    ("accent2", "accent2"),
    ("accent3", "accent3"),
    ("accent4", "accent4"),
    ("accent5", "accent5"),
    ("accent6", "accent6"),
    ("hyperlink", "hlink"),
    ("followed_hyperlink", "fol_hlink"),
];

/// The twelve OOXML theme color slots in order, using `folHlink` as `edit_theme` expects.
pub const THEME_COLOR_SLOTS: [&str; 12] = [
    "dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink",
];

pub const ACCENTS: [&str; 6] = ["accent1", "accent2", "accent3", "accent4", "accent5", "accent6"];

pub const DOCKS: [(&str, &str); 8] = [
    ("center", "center"),
    ("inside", "inside_end"),
    ("inside_base", "inside_base"),
    ("outside", "outside_end"),
    ("above", "above"),
    ("below", "below"),
    ("left", "left"),
    ("right", "right"),
];

pub const DATE_CODES: [(&str, &str); 8] = [
    ("YYYY", "yyyy"),
    ("YY", "yy"),
    ("MMMM", "mmmm"),
    ("MMM", "mmm"),
    ("MM", "mm"),
    ("M", "m"),
    ("DD", "dd"),
    ("D", "d"),
];

pub const CHARACTER_FLAGS: [(&str, &str); 3] =
    [("bold", "is_bold"), ("italic", "is_italic"), ("underline", "is_underlined")];

pub const CHART_MARKER_SHAPES: [&str; 4] = ["circle", "square", "diamond", "triangle"];

fn forward(pairs: &[(&'static str, &'static str)], from: &str) -> Option<&'static str> {
    pairs.iter().find(|(model, _)| *model == from).map(|(_, tool)| *tool)
}

fn backward(pairs: &[(&'static str, &'static str)], from: &str) -> Option<&'static str> {
    pairs.iter().find(|(_, tool)| *tool == from).map(|(model, _)| *model)
}

/// A model theme color name as the tools' scheme name, such as `dark1` as `dk1`.
pub fn scheme_to_tool(model: &str) -> Option<&'static str> {
    forward(&SCHEMES, model)
}

/// A tool scheme name as the model's, taking PowerPoint's aliases too.
pub fn scheme_to_model(tool: &str) -> Option<&'static str> {
    match tool {
        "tx1" => Some("dark1"),
        "bg1" => Some("light1"),
        "tx2" => Some("dark2"),
        "bg2" => Some("light2"),
        "folHlink" => Some("followed_hyperlink"),
        _ => backward(&SCHEMES, tool),
    }
}

pub fn to_theme_color_slot(model: &str) -> &str {
    if model == "followed_hyperlink" { "folHlink" } else { scheme_to_tool(model).unwrap_or(model) }
}

pub fn dock_to_tool(model: &str) -> Option<&'static str> {
    forward(&DOCKS, model)
}

pub fn dock_to_model(tool: &str) -> Option<&'static str> {
    match tool {
        "top" => Some("above"),
        "bottom" => Some("below"),
        _ => backward(&DOCKS, tool),
    }
}

pub fn autofit_to_tool(model: &str) -> Option<&'static str> {
    match model {
        "none" => Some("none"),
        "grow" => Some("resize"),
        "shrink" => Some("shrink"),
        _ => None,
    }
}

pub fn autofit_to_model(tool: &str) -> Option<&'static str> {
    match tool {
        "shrink" => Some("shrink"),
        "resize" => Some("grow"),
        _ => None,
    }
}

pub fn date_to_excel(pattern: &str) -> Option<&'static str> {
    forward(&DATE_CODES, pattern)
}

pub fn date_to_pattern(excel: &str) -> Option<&'static str> {
    backward(&DATE_CODES, excel)
}

/// Degrees clockwise from pointing right.
pub fn turn(direction: &str) -> Option<i32> {
    match direction {
        "right" => Some(0),
        "down" => Some(90),
        "left" => Some(180),
        "up" => Some(270),
        _ => None,
    }
}

/// A tool shape type as the model's shape and, for one whose type says it, its direction.
pub fn shape_to_model(tool: &str) -> Option<(&'static str, Option<&'static str>)> {
    Some(match tool {
        "rectangle" => ("rectangle", None),
        "round_rectangle" => ("rounded_rectangle", None),
        "ellipse" => ("ellipse", None),
        "triangle" => ("triangle", None),
        "right_triangle" => ("right_triangle", None),
        "diamond" => ("diamond", None),
        "parallelogram" => ("parallelogram", None),
        "trapezoid" => ("trapezoid", None),
        "pentagon" => ("pentagon", None),
        "hexagon" => ("hexagon", None),
        "chevron" => ("chevron", None),
        "home_plate" => ("home_plate", None),
        "right_arrow" => ("arrow", Some("right")),
        "left_arrow" => ("arrow", Some("left")),
        "up_arrow" => ("arrow", Some("up")),
        "down_arrow" => ("arrow", Some("down")),
        "left_brace" => ("brace", Some("left")),
        "right_brace" => ("brace", Some("right")),
        "left_bracket" => ("bracket", Some("left")),
        "right_bracket" => ("bracket", Some("right")),
        "wedge_rectangle_callout" => ("callout", None),
        _ => return None,
    })
}

/// Whether a bullet is a number and a period, such as `1.`.
pub fn is_numbered(bullet: &str) -> bool {
    bullet.strip_suffix('.').is_some_and(|digits| !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()))
}

/// A chart category or series key as the tools spell it, `{index}:{name}`.
pub fn chart_data_key(index: usize, name: &str) -> String {
    format!("{index}:{name}")
}

pub fn parse_chart_data_key(key: &str) -> Option<(usize, &str)> {
    let (index, name) = key.split_once(':')?;
    Some((index.parse().ok()?, name))
}
