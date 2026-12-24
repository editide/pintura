use std::collections::HashSet;

use indexmap::IndexSet;
use pintura_model::{Element, Layout, Slide, Theme};
use pintura_scene::SceneItem;

pub struct ExportGaps;

impl ExportGaps {
    pub const WATERFALL_POINT_LABEL: &str = "a waterfall point's label in a color or boldness of its own exports in its series', as editide can't yet style one waterfall label";
    pub const SLIDE_NUMBER_ON_SLIDE: &str = "${slide} in a slide's own text exports as plain text, or not at all when it is the only text";

    pub fn picture(
        cover: bool,
        crop: bool,
        alt: bool,
        link: bool,
        opacity: bool,
    ) -> Vec<String> {
        let mut gaps = Vec::new();
        if cover {
            gaps.push("fit: cover needs a crop, which isn't exported".to_string());
        }
        if crop {
            gaps.push("picture crop isn't exported".to_string());
        }
        if alt {
            gaps.push("picture alt text isn't exported".to_string());
        }
        if link {
            gaps.push("picture links aren't exported".to_string());
        }
        if opacity {
            gaps.push("picture opacity isn't exported".to_string());
        }
        gaps
    }

    pub fn shape(shape: Option<&str>, direction: Option<&str>) -> Vec<String> {
        let mut gaps = Vec::new();
        if shape == Some("right_triangle") && direction != Some("up") {
            gaps.push(format!(
                "a right triangle facing {} exports facing right, as PowerPoint has no such shape and a turn moves its right angle",
                direction.unwrap_or("")
            ));
        } else if matches!(shape, Some("brace" | "bracket")) {
            gaps.push(format!(
                "a {} exports with PowerPoint's curl rather than a quarter of its thickness",
                shape.unwrap()
            ));
        } else if shape == Some("callout") {
            gaps.push("a callout's tail isn't exported, so it points elsewhere".to_string());
        } else if shape.is_none_or(|s| !Element::SHAPES.contains(&s)) {
            gaps.push(format!("a {} shape isn't exported", shape.unwrap_or("")));
        }
        gaps
    }

    pub fn opacity_without_fill(has_fill: bool, has_opacity: bool) -> Vec<String> {
        if !has_fill && has_opacity {
            vec!["opacity on an element with no fill isn't exported".to_string()]
        } else {
            Vec::new()
        }
    }

    pub fn text_columns(columns: f64) -> Vec<String> {
        if columns > 1.0 {
            vec!["text columns aren't exported".to_string()]
        } else {
            Vec::new()
        }
    }

    pub fn plot_insets(has_insets: bool) -> Vec<String> {
        if has_insets {
            vec![
                "a chart's plot insets aren't exported, so PowerPoint places its plot itself"
                    .to_string(),
            ]
        } else {
            Vec::new()
        }
    }

    pub fn reversed_axis(axis_name: &str, reversed: bool) -> Vec<String> {
        if reversed {
            let label = if axis_name == "value_axis" {
                "value"
            } else {
                "secondary"
            };
            vec![format!(
                "a reversed {label} axis isn't exported, so it runs bottom up in PowerPoint"
            )]
        } else {
            Vec::new()
        }
    }

    pub fn format(
        scale: Option<f64>,
        suffix: Option<&str>,
        has_negative_color: bool,
        date: Option<&str>,
        has_custom_separator: bool,
    ) -> Vec<String> {
        if date.is_some_and(|d| !d.is_empty()) {
            return Vec::new();
        }
        let mut gaps = Vec::new();
        let mut remaining = scale.unwrap_or(1.0);
        if suffix == Some("%") && (remaining - 100.0).abs() < 1e-9 {
            remaining = 1.0;
        }
        let mut commas = 0;
        while remaining < 1.0 - 1e-9 && commas < 3 {
            remaining *= 1000.0;
            commas += 1;
        }
        if (remaining - 1.0).abs() > 1e-9 {
            let scale_str = scale.map(|s| s.to_string()).unwrap_or_default();
            gaps.push(format!(
                "a chart's format scale of {scale_str} isn't exported, as PowerPoint scales only by thousands, or by a hundred as a percent"
            ));
        }
        if has_negative_color {
            gaps.push(
                "a chart's negative_style isn't exported, as PowerPoint colors negatives only from a fixed palette"
                    .to_string(),
            );
        }
        if has_custom_separator {
            gaps.push(
                "a chart's custom number separator isn't fixed in PowerPoint, which renders separators in the viewer's locale"
                    .to_string(),
            );
        }
        gaps
    }

    pub fn unknown_format(name: &str) -> String {
        format!("a chart's format {name} isn't in the theme, so its numbers export unformatted")
    }

    pub fn hidden_layout_element(slide_id: &str, element_id: &str) -> String {
        format!(
            "slide {slide_id} hides {element_id}, which PowerPoint shows, as a slide can't leave out one of its layout's shapes"
        )
    }

    pub fn for_item(item: &SceneItem, theme: &Theme) -> Vec<String> {
        let mut gaps = Vec::new();
        let element = item.element.as_ref();
        let has_opacity = item.properties.contains_key("opacity");
        let has_fill = item.has_fill();

        match item.kind.as_str() {
            "picture" => {
                let cover = item
                    .properties
                    .get("fit")
                    .and_then(|r| r.value.as_str())
                    == Some("cover");
                gaps.extend(Self::picture(
                    cover,
                    element.and_then(|e| e.crop.as_ref()).is_some(),
                    element.and_then(|e| e.alt.as_ref()).is_some(),
                    element.and_then(|e| e.link.as_ref()).is_some(),
                    element.and_then(|e| e.opacity).is_some() || has_opacity,
                ));
            }
            "shape" => {
                let shape = item
                    .properties
                    .get("shape")
                    .and_then(|r| r.value.as_str())
                    .or_else(|| element.and_then(|e| e.shape.as_deref()));
                let direction = item
                    .properties
                    .get("direction")
                    .and_then(|r| r.value.as_str())
                    .or_else(|| element.and_then(|e| e.direction.as_deref()));
                gaps.extend(Self::shape(shape, direction));
                gaps.extend(Self::opacity_without_fill(has_fill, has_opacity));
            }
            "text" => {
                gaps.extend(Self::opacity_without_fill(has_fill, has_opacity));
            }
            "chart" => {
                gaps.extend(Self::plot_insets(item.properties.contains_key("plot.insets")));
                for axis in ["value_axis", "secondary_axis"] {
                    let reversed = item
                        .properties
                        .get(&format!("{axis}.reverse"))
                        .and_then(|r| r.value.as_bool())
                        == Some(true);
                    gaps.extend(Self::reversed_axis(axis, reversed));
                }
                gaps.extend(chart_formats(item, theme));
                if item
                    .chart
                    .as_ref()
                    .is_some_and(|c| c.chart_type == "waterfall")
                    && waterfall_point_label_styled(item)
                {
                    gaps.push(Self::WATERFALL_POINT_LABEL.to_string());
                }
            }
            _ => {}
        }

        if let Some(count) = item
            .properties
            .get("columns")
            .and_then(|r| r.value.as_f64())
        {
            gaps.extend(Self::text_columns(count));
        }

        let slide_number = item
            .paragraphs
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .any(|p| p.runs.iter().any(|r| r.field.as_deref() == Some("slide")));
        if slide_number && item.owner == "slide" && item.role.is_none() {
            gaps.push(Self::SLIDE_NUMBER_ON_SLIDE.to_string());
        }
        gaps
    }

    pub fn for_slide(slide: &Slide, layout: &Layout) -> Vec<String> {
        let mut gaps = Vec::new();
        for id in &slide.hide {
            if let Some(target) = layout.elements.iter().find(|e| e.id == *id) {
                if !is_page_number(target) {
                    gaps.push(Self::hidden_layout_element(&slide.id, id));
                }
            }
        }
        gaps
    }
}

fn is_page_number(element: &Element) -> bool {
    if element.kind != "text" {
        return false;
    }
    let Some(paragraphs) = element.text.as_deref() else {
        return false;
    };
    paragraphs.len() == 1
        && paragraphs[0].runs.len() == 1
        && paragraphs[0].runs[0].field.as_deref() == Some("slide")
}

fn chart_formats(item: &SceneItem, theme: &Theme) -> Vec<String> {
    let percent_stacked = item
        .chart
        .as_ref()
        .is_some_and(|c| c.chart_type.starts_with("percent_stacked"));
    let mut seen: HashSet<String> = HashSet::new();
    let mut gaps = Vec::new();
    for (key, resolved) in &item.properties {
        let format_key = (key == "value_axis.format" && !percent_stacked)
            || key == "secondary_axis.format"
            || ((key == "data_labels.format" || key.ends_with(".data_labels.format"))
                && item
                    .properties
                    .get(&format!("{}show", &key[..key.len() - "format".len()]))
                    .and_then(|r| r.value.as_str())
                    == Some("value"));
        if !format_key {
            continue;
        }
        let Some(name) = resolved.value.as_str() else {
            continue;
        };
        if name.is_empty() || !seen.insert(name.to_string()) {
            continue;
        }
        let Some(format) = theme.styles.formats.get(name) else {
            gaps.push(ExportGaps::unknown_format(name));
            continue;
        };
        let has_negative_color = format
            .negative_style
            .as_deref()
            .and_then(|s| theme.styles.styles.get(s))
            .is_some_and(|s| s.color.is_some());
        let has_custom_separator = format
            .separator
            .as_deref()
            .is_some_and(|s| s != "," && !s.is_empty())
            || format.decimal.as_deref().is_some_and(|d| d != ".");
        gaps.extend(ExportGaps::format(
            format.scale,
            format.suffix.as_deref(),
            has_negative_color,
            format.date.as_deref(),
            has_custom_separator,
        ));
    }
    gaps
}

fn waterfall_point_label_styled(item: &SceneItem) -> bool {
    let mut points: IndexSet<String> = IndexSet::new();
    for key in item.properties.keys() {
        if let Some(at) = key.find(".data_labels.") {
            if at > 0 && key.contains(".points.") {
                points.insert(key[..=at].to_string());
            }
        }
    }
    for point_prefix in points {
        let point_show = item
            .properties
            .get(&format!("{point_prefix}data_labels.show"))
            .and_then(|r| r.value.as_str());
        if !matches!(point_show, Some("value" | "percent")) {
            continue;
        }
        let split = point_prefix
            .find(".points.")
            .expect("prefix contains .points.");
        let series_prefix = &point_prefix[..=split];
        let series_show = item
            .properties
            .get(&format!("{series_prefix}data_labels.show"))
            .and_then(|r| r.value.as_str())
            .or_else(|| {
                item.properties
                    .get("data_labels.show")
                    .and_then(|r| r.value.as_str())
            });
        if !matches!(series_show, Some("value" | "percent")) {
            return true;
        }
        let point_color = item
            .properties
            .get(&format!("{point_prefix}data_labels.color"))
            .map(|r| &r.value);
        let series_color = item
            .properties
            .get(&format!("{series_prefix}data_labels.color"))
            .or_else(|| item.properties.get("data_labels.color"))
            .map(|r| &r.value);
        let point_bold = item
            .properties
            .get(&format!("{point_prefix}data_labels.bold"))
            .and_then(|r| r.value.as_bool())
            == Some(true);
        let series_bold = item
            .properties
            .get(&format!("{series_prefix}data_labels.bold"))
            .or_else(|| item.properties.get("data_labels.bold"))
            .and_then(|r| r.value.as_bool())
            == Some(true);
        if point_color != series_color || point_bold != series_bold {
            return true;
        }
    }
    false
}
