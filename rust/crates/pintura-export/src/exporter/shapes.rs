use std::path::Path;

use pintura_edit::ExportGaps;
use pintura_model::{Element, pictures};
use serde_json::{Value, json};

use super::Exporter;
use super::svg::picture_fill;
use super::text::{color, solid, text_component, text_layout, text_style};
use crate::node::{Object, items, number, truthy};
use crate::vocabulary::turn;

pub(super) fn sides(frame: &Value) -> [f64; 4] {
    std::array::from_fn(|side| frame[side].as_f64().unwrap_or(0.0))
}

pub(super) fn place(frame: [f64; 4]) -> Value {
    let [left, top, width, height] = frame.map(number);
    json!({ "position": { "left": left, "top": top }, "size": { "width": width, "height": height } })
}

pub(super) fn dash(properties: &Value, key: &str) -> Option<Value> {
    let dash = properties[key].as_str()?;
    (!dash.is_empty() && dash != "solid").then(|| json!(dash))
}

fn border(style: &mut Object, properties: &Value) {
    if properties["stroke"] == "none" {
        style.insert("border_color".into(), json!("transparent"));
        style.insert("border_weight".into(), json!(0));
    }
    if truthy(&properties["stroke.color"]) {
        style.insert("border_color".into(), solid(&properties["stroke.color"]));
        style.insert("border_weight".into(), properties["stroke.width"].clone());
        if let Some(dash) = dash(properties, "stroke.dash") {
            style.insert("border_dash_type".into(), dash);
        }
    }
}

/// A shadow as the shape style's effects; one with no color draws nothing, as in the preview.
fn effects(style: &mut Object, properties: &Value) {
    if !truthy(&properties["shadow.color"]) {
        return;
    }
    let mut shadow = json!({ "color": color(&properties["shadow.color"], &properties["shadow.opacity"]) });
    for key in ["blur", "distance", "angle"] {
        shadow[key] = number(properties[format!("shadow.{key}")].as_f64().unwrap_or(0.0));
    }
    style.insert("effects".into(), json!({ "shadow": shadow }));
}

fn line_style(properties: &Value) -> Object {
    let mut style = Object::new();
    if truthy(&properties["stroke.color"]) {
        style.insert("border_color".into(), solid(&properties["stroke.color"]));
        style.insert("border_weight".into(), properties["stroke.width"].clone());
    }
    if let Some(dash) = dash(properties, "stroke.dash") {
        style.insert("border_dash_type".into(), dash);
    }
    for (key, name) in [("start", "head_arrow"), ("end", "tail_arrow")] {
        if let Some(marker) = properties[key].as_str().filter(|marker| Element::MARKERS.contains(marker)) {
            style.insert(name.into(), json!(marker));
        }
    }
    style
}

/// A line's box runs between its endpoints, and flips say which corner each end sits in.
pub fn line(item: &Value) -> Value {
    let properties = &item["properties"];
    let point = |key: &str, axis: usize| properties[key][axis].as_f64().unwrap_or(0.0);
    let (x1, y1, x2, y2) = (point("from", 0), point("from", 1), point("to", 0), point("to", 1));
    let mut element = place([x1.min(x2), y1.min(y2), (x2 - x1).abs(), (y2 - y1).abs()]);
    if x2 < x1 {
        element["position"]["flip_horizontal"] = json!(true);
    }
    if y2 < y1 {
        element["position"]["flip_vertical"] = json!(true);
    }
    element["shape_type"] = json!("line");
    element["shape_style"] = line_style(properties).into();
    element
}

/// An arc is OOXML's, whose frame is its whole ellipse and whose handles are its angles as turns.
pub fn arc(item: &Value) -> Value {
    let properties = &item["properties"];
    let turns = |key: &str| number(properties[key].as_f64().unwrap_or(0.0) / 360.0);
    let mut element = place(sides(&properties["frame"]));
    element["shape_type"] = json!("arc");
    element["shape_adjustments"] = json!({ "start_angle": turns("arc.from"), "end_angle": turns("arc.to") });
    element["shape_style"] = line_style(properties).into();
    element
}

pub fn contain(frame: [f64; 4], size: Option<[f64; 2]>) -> [f64; 4] {
    let Some([own_width, own_height]) = size else {
        return frame;
    };
    let scale = (frame[2] / own_width).min(frame[3] / own_height);
    let (width, height) = (own_width * scale, own_height * scale);
    [frame[0] + (frame[2] - width) / 2.0, frame[1] + (frame[3] - height) / 2.0, width, height]
}

/// Whether to lock a picture's aspect ratio, which the tools keep by refitting the frame, so only a frame already at the
/// picture's own ratio locks.
pub fn locks_aspect(frame: [f64; 4], size: Option<[f64; 2]>) -> bool {
    size.is_none_or(|size| (frame[2] / frame[3] / (size[0] / size[1]) - 1.0).abs() < 0.01)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Geometry {
    pub shape_type: Option<String>,
    pub rotation: i32,
    pub adjustments: Object,
    pub flip_vertical: bool,
}

fn cell_border(properties: &Value, side: &str) -> Option<Value> {
    let width = &properties[format!("border_{side}.width")];
    let stroke = &properties[format!("border_{side}.color")];
    if !truthy(stroke) || !truthy(width) {
        return None;
    }
    let mut result = json!({ "color": solid(stroke), "weight": width });
    if let Some(dash) = dash(properties, &format!("border_{side}.dash")) {
        result["dash_type"] = dash;
    }
    Some(result)
}

impl Exporter<'_> {
    pub(super) fn shape_style(&self, properties: &Value) -> Object {
        let mut style = Object::new();
        let opacity = &properties["opacity"];
        if truthy(&properties["fill"]) {
            style.insert("fill".into(), color(&properties["fill"], opacity));
        } else {
            self.add_gaps(ExportGaps::opacity_without_fill(false, !opacity.is_null()));
        }
        border(&mut style, properties);
        effects(&mut style, properties);
        style
    }

    /// The tools take adjustments as 0 to 1 across each handle's range, where Pintura writes points.
    pub fn preset(&self, item: &Value) -> Geometry {
        let properties = &item["properties"];
        let [_, _, width, height] = sides(&properties["frame"]);
        let shape = properties["shape"].as_str();
        let direction = properties["direction"].as_str();
        let adjust = |name: &str| properties[format!("adjust.{name}")].as_f64();
        let mut geometry = Geometry {
            shape_type: shape.map(str::to_string),
            rotation: 0,
            adjustments: Object::new(),
            flip_vertical: false,
        };
        // Directional presets point one way; the rest of the turn is a rotation, whose unrotated box swaps the sides.
        let turned = |from: &str| {
            let to = direction.and_then(turn).unwrap_or(0);
            (to - turn(from).unwrap_or(0) + 360) % 360
        };
        let mut handle = |name: &str, points: Option<f64>, most: f64| {
            if let Some(points) = points {
                geometry.adjustments.insert(name.into(), number((points / most).min(1.0)));
            }
        };
        match shape {
            Some("rounded_rectangle") => {
                handle("corner_radius", adjust("corner"), width.min(height) / 2.0);
                geometry.shape_type = Some("round_rectangle".into());
            }
            Some("parallelogram") => handle("slant", adjust("slant"), width),
            Some("trapezoid") => handle("slant", adjust("slant"), width / 2.0),
            Some("triangle") if direction == Some("down") => geometry.flip_vertical = true,
            Some("triangle") if direction != Some("up") => geometry.rotation = turned("up"),
            Some("chevron" | "home_plate") => {
                let rotation = turned("right");
                handle("point_depth", adjust("point"), if rotation % 180 == 0 { width } else { height });
                geometry.rotation = rotation;
            }
            Some("arrow") => {
                let sideways = matches!(direction, Some("left" | "right"));
                handle("head_length", adjust("point"), if sideways { width } else { height });
                geometry.shape_type = direction
                    .filter(|direction| turn(direction).is_some())
                    .map(|direction| format!("{direction}_arrow"));
            }
            Some(shape @ ("brace" | "bracket")) => {
                if direction == Some("left") {
                    geometry.shape_type = Some(format!("left_{shape}"));
                } else {
                    geometry.shape_type = Some(format!("right_{shape}"));
                    geometry.rotation = turned("right");
                }
            }
            // The tools normalize the unbounded tail_x and tail_y handles to ±2147483647, so the tail stays a gap.
            Some("callout") => geometry.shape_type = Some("wedge_rectangle_callout".into()),
            _ => {}
        }
        self.add_gaps(ExportGaps::shape(shape, direction));
        geometry
    }

    pub(super) fn placed(&self, item: &Value) -> Value {
        let properties = &item["properties"];
        let [left, top, width, height] = sides(&properties["frame"]);
        let mut result = place([left, top, width, height]);
        let mut rotation = properties["rotate"].as_f64().unwrap_or(0.0);
        if item["kind"] == "shape" {
            let geometry = self.preset(item);
            result["shape_type"] = json!(geometry.shape_type);
            if !geometry.adjustments.is_empty() {
                result["shape_adjustments"] = geometry.adjustments.into();
            }
            if geometry.rotation % 180 != 0 {
                result["size"] = json!({ "width": number(height), "height": number(width) });
            }
            rotation = (rotation + f64::from(geometry.rotation)) % 360.0;
            if geometry.flip_vertical {
                result["position"]["flip_vertical"] = json!(true);
            }
        }
        let position = &mut result["position"];
        if rotation != 0.0 {
            position["rotation"] = number(rotation);
        }
        let flip = properties["flip"].as_str();
        if matches!(flip, Some("horizontal" | "both")) {
            position["flip_horizontal"] = json!(true);
        }
        if matches!(flip, Some("vertical" | "both")) {
            position["flip_vertical"] = json!(!truthy(&position["flip_vertical"]));
        }
        result
    }

    pub fn picture(&self, item: &Value) -> Result<Value, String> {
        let properties = &item["properties"];
        let fill = picture_fill(properties, &self.deck);
        let (uri, source) = (self.media)(properties["picture"].as_str().unwrap_or_default(), fill.as_deref())?;
        let fit = properties["fit"].as_str();
        let intrinsic = pictures::intrinsic(Path::new(&source), None);
        let mut frame = sides(&properties["frame"]);
        if fit == Some("contain") {
            frame = contain(frame, intrinsic);
        }
        self.add_gaps(ExportGaps::picture(
            fit == Some("cover"),
            truthy(&properties["crop"]),
            truthy(&properties["alt"]),
            truthy(&properties["link"]),
            !properties["opacity"].is_null(),
        ));
        let mut element = place(frame);
        element["uri"] = json!(uri);
        element["lock_aspect_ratio"] = json!(locks_aspect(frame, intrinsic));
        let mut style = Object::new();
        border(&mut style, properties);
        effects(&mut style, properties);
        if !style.is_empty() {
            element["shape_style"] = style.into();
        }
        Ok(element)
    }

    /// A table and its rows' fixes. The tools ignore row sizes and spans on an add, so they come back in a second edit;
    /// cells merged over come out empty. An empty cell has no run to carry a size, so the table's own text is the
    /// default.
    pub fn table(&self, item: &Value) -> (Value, Value) {
        let properties = &item["properties"];
        let widths = items(&properties["widths"]);
        let heights = items(&properties["heights"]);
        let row = |index: usize| {
            let cells: Vec<Value> =
                (0..widths.len()).map(|column| json!({ "index": column, "text": "" })).collect();
            json!({ "index": index, "cells": cells })
        };
        let mut rows: Vec<Value> = (0..heights.len()).map(row).collect();
        let mut fixes: Vec<Value> = heights
            .iter()
            .enumerate()
            .map(|(index, height)| {
                if height.is_null() {
                    json!({ "index": index, "minimize_row_whitespace": true })
                } else {
                    json!({ "index": index, "height": height })
                }
            })
            .collect();
        for cell in items(&properties["cells"]) {
            let whole = |key: &str| cell[key].as_u64().unwrap_or(1) as usize;
            let (row, column) = (whole("row") - 1, whole("column") - 1);
            let mut target = json!({ "index": column, "text_component": text_component(cell, &Value::Null) });
            let mut style = Object::new();
            if truthy(&cell["properties"]["fill"]) {
                style.insert("fill".into(), solid(&cell["properties"]["fill"]));
            }
            let borders: Object = ["top", "bottom", "left", "right"]
                .into_iter()
                .filter_map(|side| Some((side.to_string(), cell_border(&cell["properties"], side)?)))
                .collect();
            if !borders.is_empty() {
                style.insert("borders".into(), borders.into());
            }
            if !style.is_empty() {
                target["style"] = style.into();
            }
            rows[row]["cells"][column] = target;
            let (span_rows, span_columns) = (whole("rows"), whole("columns"));
            if span_rows > 1 || span_columns > 1 {
                let mut span = json!({ "index": column });
                if span_rows > 1 {
                    span["row_span"] = json!(span_rows);
                }
                if span_columns > 1 {
                    span["column_span"] = json!(span_columns);
                }
                match fixes[row]["cells"].as_array_mut() {
                    Some(spans) => spans.push(span),
                    None => fixes[row]["cells"] = json!([span]),
                }
            }
        }
        self.workaround(
            "table rows: heights, minimize_row_whitespace, and spans are ignored on an add, so they take a second edit",
        );
        let columns: Vec<Value> =
            widths.iter().enumerate().map(|(index, width)| json!({ "index": index, "width": width })).collect();
        let element = json!({
            "position": place(sides(&properties["frame"]))["position"],
            "properties": {
                "first_row": properties["header_rows"].as_f64().unwrap_or(0.0) > 0.0,
                "band_row": false,
            },
            "side_effect_handling": "lazy",
            "default_cell_style": {
                "text_style": text_style(properties, &Value::Null),
                "text_layout": text_layout(properties),
                "borders": { "all_borders": { "color": "transparent", "weight": 0 } },
                "fill": "transparent",
            },
            "columns": columns,
            "rows": rows,
        });
        (element, fixes.into())
    }
}
