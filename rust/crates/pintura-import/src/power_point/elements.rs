//! Elements: text boxes, shapes, lines, arcs, and pictures.

use std::sync::LazyLock;

use pintura_export::node::{Object, items, number};
use pintura_export::vocabulary::shape_to_model;
use pintura_model::Element;
use regex::Regex;
use serde_json::{Value, json};

use super::text::Paragraph;
use super::values::{Layers, draws, frame, kebab, merge};
use super::{Ids, Part, PowerPointMapping, take};
use crate::json::{entries, flag, float, integer, numbers, round, text};

const KINDS: [&str; 9] = [
    "text_elements",
    "shape_elements",
    "chart_elements",
    "table_elements",
    "picture_elements",
    "group_elements",
    "connector_elements",
    "smart_art_elements",
    "media_elements",
];

/// A read's elements, back to front, each with its `kind`, with those a slide shows from its layout left out and groups
/// flattened, as a presentation has none. The tools read a group's children in slide coordinates and in the slide's
/// stacking order, so each stands on its own.
pub fn ordered(read: &Value) -> Vec<Value> {
    let mut found = Vec::new();
    collect(read, false, &mut found);
    let depth = |element: &Value| float(&element["position"], "z_index").unwrap_or(0.0);
    found.sort_by(|left, right| depth(left).total_cmp(&depth(right)));
    found
}

fn collect(source: &Value, grouped: bool, found: &mut Vec<Value>) {
    for kind in KINDS {
        for element in items(&source[kind]).iter().filter(|element| element["lock_source"].is_null()) {
            let own = text(element, "kind").unwrap_or(kind);
            if own == "group_elements" {
                collect(element, true, found);
                continue;
            }
            let mut element = element.clone();
            element["kind"] = own.into();
            if grouped {
                element["grouped"] = true.into();
            }
            found.push(element);
        }
    }
}

pub fn item(id: String, kind: &str, properties: Object, paragraphs: Option<Value>) -> Value {
    let mut item = json!({ "id": id, "kind": kind, "properties": properties });
    if let Some(paragraphs) = paragraphs {
        item["paragraphs"] = paragraphs;
    }
    item
}

impl PowerPointMapping<'_> {
    /// One element as the model's item, or none when it has nothing to draw. `stem` names a slide's chart and table
    /// files.
    pub(super) fn element(
        &mut self,
        element: &Value,
        read: &Value,
        layers: &Layers,
        ids: &mut Ids,
        part: &Part,
        stem: Option<&str>,
    ) -> Option<Value> {
        // The tools fold none of a group's children into the slide's defaults, so each carries its own in full.
        let grouped = flag(element, "grouped") == Some(true);
        if grouped {
            self.workarounds.add("grouped elements: read tools don't fold group children into slide defaults");
        }
        let bare = Layers::default();
        let (read, layers) = if grouped { (&Value::Null, &bare) } else { (read, layers) };
        match text(element, "kind").unwrap_or_default() {
            "text_elements" => self.text_element(element, read, layers, ids, part),
            "shape_elements" => Some(self.shape_element(element, read, layers, ids, part)),
            "chart_elements" => Some(self.chart(element, stem.unwrap_or("chart"), ids, part)),
            "table_elements" => Some(self.table(element, stem.unwrap_or("table"), ids, part)),
            "picture_elements" => self.picture(element, read, ids, part),
            kind => {
                let kind = kind.replace("_elements", "").replace('_', " ");
                self.find(part, format!("{kind} is out of scope and left out"));
                None
            }
        }
    }

    /// An element's id: the name it has in the package, unless PowerPoint made it up, or its kind and count.
    pub(super) fn id(&mut self, element: &Value, kind: &str, ids: &mut Ids, part: &Part) -> String {
        static DEFAULT_NAME: LazyLock<Regex> = LazyLock::new(|| {
            let names = "Title|Subtitle|Text ?Box|Rectangle|Rounded Rectangle|Oval|Ellipse|Picture|Graphic|Image|Chart|\
                Table|Content Placeholder|Text Placeholder|Picture Placeholder|Straight Connector|\
                Straight Arrow Connector|Elbow Connector|Connector|Freeform|Group|Line|Isosceles Triangle|\
                Right Triangle|Right Arrow|Left Arrow|Up Arrow|Down Arrow|Arrow|Chevron|Pentagon|Hexagon|Diamond|\
                Parallelogram|Trapezoid|Right Brace|Left Brace|Right Bracket|Left Bracket|Callout|\
                Rectangular Callout|Speech Bubble|Shape|Slide Number Placeholder|Footer Placeholder|\
                Date Placeholder|Google Shape;.*";
            Regex::new(&format!(r"(?i)^({names})\s*\d*$")).expect("valid regex")
        });
        let named = self.package.name(part, integer(element, "id")).filter(|name| !DEFAULT_NAME.is_match(name));
        match named.and_then(|name| kebab(&name)) {
            Some(id) => take(&id, "-", &mut ids.taken),
            None => ids.next(kind),
        }
    }

    fn text_element(
        &mut self,
        element: &Value,
        read: &Value,
        layers: &Layers,
        ids: &mut Ids,
        part: &Part,
    ) -> Option<Value> {
        let place = part.to_string();
        let shape = text(element, "shape_type").unwrap_or("rectangle");
        let paragraphs = self.expand_element(element, &layers.over(element), part, false);
        let style = merge(&[&read["text_element_shape_style"], &element["shape_style"]]);
        if shape != "rectangle" || self.has_outline(&style, &place) {
            return Some(self.shape(element, shape, &style, &paragraphs, read, ids, part));
        }
        if paragraphs.is_empty() {
            return None;
        }
        let mut properties = Object::from_iter([("frame".to_string(), frame(element))]);
        rotation(element, &mut properties);
        self.effects(&style, &mut properties, &place);
        self.box_text(&mut properties, &paragraphs, &text_layout(read, element), element);
        let id = self.id(element, "text", ids, part);
        let paragraphs = self.paragraphs(&paragraphs, &place);
        Some(item(id, "text", properties, Some(paragraphs)))
    }

    fn has_outline(&mut self, style: &Value, place: &str) -> bool {
        if draws(&self.fill(style, place)) {
            return true;
        }
        is_drawn_stroke(&self.stroke(style, place))
    }

    fn shape_element(&mut self, element: &Value, read: &Value, layers: &Layers, ids: &mut Ids, part: &Part) -> Value {
        let shape = text(element, "shape_type").or(text(read, "default_shape_type")).unwrap_or("rectangle");
        let style = merge(&[&read["shape_element_shape_style"], &element["shape_style"]]);
        match shape {
            "line" | "straight_connector1" => self.line(element, &style, ids, part),
            "arc" => self.arc(element, &style, ids, part),
            _ => {
                let paragraphs = self.expand_element(element, &layers.over(element), part, false);
                self.shape(element, shape, &style, &paragraphs, read, ids, part)
            }
        }
    }

    fn line(&mut self, element: &Value, style: &Value, ids: &mut Ids, part: &Part) -> Value {
        let position = &element["position"];
        let ends = |start: &str, length: &str, flip: &str| {
            let start = float(position, start).unwrap_or(0.0);
            let end = start + float(&element["size"], length).unwrap_or(0.0);
            if flag(position, flip) == Some(true) { (end, start) } else { (start, end) }
        };
        let (left, right) = ends("left", "width", "flip_horizontal");
        let (top, bottom) = ends("top", "height", "flip_vertical");
        let mut properties = Object::from_iter([
            ("from".to_string(), numbers(&[round(left), round(top)])),
            ("to".to_string(), numbers(&[round(right), round(bottom)])),
        ]);
        self.stroked(&mut properties, style, &part.to_string());
        item(self.id(element, "line", ids, part), "line", properties, None)
    }

    // OOXML's arc, unrotated and unflipped, is Pintura's: the tools give its angles as turns clockwise from the right.
    fn arc(&mut self, element: &Value, style: &Value, ids: &mut Ids, part: &Part) -> Value {
        let angle = |handle: &str, fallback: f64| {
            let turns = float(&element["shape_adjustments"], handle).unwrap_or(fallback);
            number(round((turns % 1.0 + 1.0) % 1.0 * 360.0) % 360.0)
        };
        let mut properties = Object::from_iter([
            ("frame".to_string(), frame(element)),
            ("arc.from".to_string(), angle("start_angle", 0.75)),
            ("arc.to".to_string(), angle("end_angle", 0.0)),
        ]);
        let position = &element["position"];
        let flipped = ["flip_horizontal", "flip_vertical"].iter().any(|key| flag(position, key) == Some(true));
        if flipped || float(position, "rotation").is_some_and(|rotation| rotation != 0.0) {
            self.find(part, "an arc's rotation and flips aren't imported, so it may sweep elsewhere");
        }
        self.stroked(&mut properties, style, &part.to_string());
        item(self.id(element, "arc", ids, part), "arc", properties, None)
    }

    fn stroked(&mut self, properties: &mut Object, style: &Value, place: &str) {
        for (read, key) in [("head_arrow", "start"), ("tail_arrow", "end")] {
            let Some(head) = text(style, read).filter(|head| *head != "none") else {
                continue;
            };
            if Element::MARKERS.contains(&head) {
                properties.insert(key.to_string(), head.into());
            } else {
                self.find(place, format!("a line's {head} arrowhead has no match in the format and is left out"));
            }
        }
        let stroke = self.stroke(style, place);
        let stroke = if stroke.is_null() { json!({ "stroke": "none" }) } else { stroke };
        properties.extend(entries(&stroke).clone());
    }

    #[allow(clippy::too_many_arguments)]
    fn shape(
        &mut self,
        element: &Value,
        shape: &str,
        style: &Value,
        paragraphs: &[Paragraph],
        read: &Value,
        ids: &mut Ids,
        part: &Part,
    ) -> Value {
        let place = part.to_string();
        let mut properties = Object::from_iter([("frame".to_string(), frame(element))]);
        let (mapped, direction) = shape_to_model(shape).unwrap_or_else(|| {
            let shape = shape.replace('_', " ");
            self.find(&place, format!("a {shape} is drawn as a rectangle, which the format has in its place"));
            ("rectangle", None)
        });
        properties.insert("shape".to_string(), mapped.into());
        if let Some(direction) = direction {
            properties.insert("direction".to_string(), direction.into());
        }
        self.adjust(element, mapped, direction, &mut properties, &place);
        let fill = self.fill(style, &place);
        if fill.is_object() {
            properties.insert("fill".to_string(), fill);
            if let Some(alpha) = float(&style["fill"], "alpha").filter(|alpha| *alpha < 99.5) {
                properties.insert("opacity".to_string(), number(round(alpha)));
            }
        }
        properties.extend(entries(&self.stroke(style, &place)).clone());
        self.effects(style, &mut properties, &place);
        rotation(element, &mut properties);
        self.box_text(&mut properties, paragraphs, &text_layout(read, element), element);
        let id = self.id(element, "shape", ids, part);
        let paragraphs = (!paragraphs.is_empty()).then(|| self.paragraphs(paragraphs, &place));
        item(id, "shape", properties, paragraphs)
    }

    /// Sets a shape's handles. The tools' adjustments run 0 to 1 across each handle's range, where the format writes
    /// points, and a shape left at the format's default states none.
    fn adjust(&mut self, element: &Value, shape: &str, direction: Option<&str>, properties: &mut Object, place: &str) {
        let adjustments = &element["shape_adjustments"];
        let width = float(&element["size"], "width").unwrap_or(0.0);
        let height = float(&element["size"], "height").unwrap_or(0.0);
        let shorter = width.min(height);
        let handle = |key: &str| float(adjustments, key);
        let mut state = |key: &str, value: f64, default: f64| {
            if (value - shorter * default).abs() > 0.5 {
                properties.insert(format!("adjust.{key}"), number(value.round_ties_even()));
            }
        };
        match shape {
            "rounded_rectangle" => {
                if let Some(corner) = handle("corner_radius") {
                    state("corner", round(corner * shorter / 2.0), 0.16667);
                }
            }
            "parallelogram" | "trapezoid" => {
                if let Some(slant) = handle("slant") {
                    let range = if shape == "parallelogram" { width } else { width / 2.0 };
                    state("slant", round(slant * range), 0.25);
                }
            }
            "chevron" | "home_plate" => {
                if let Some(depth) = handle("point_depth") {
                    state("point", depth * width, 0.5);
                }
            }
            "arrow" => {
                if let Some(length) = handle("head_length") {
                    let along = if matches!(direction, Some("left" | "right")) { width } else { height };
                    state("point", length * along, 0.5);
                }
            }
            "callout" => {
                let at = |side: usize| frame(element)[side].as_f64().unwrap_or(0.0);
                let x = at(0) + width / 2.0 + handle("tail_x").unwrap_or(-0.2) * width;
                let y = at(1) + height / 2.0 + handle("tail_y").unwrap_or(0.63) * height;
                properties.insert("tail".to_string(), numbers(&[round(x), round(y)]));
                // The tools normalize the tail's handles, so they may not aim where PowerPoint draws it.
                self.find(place, "a callout's tail may not point where PowerPoint draws it");
            }
            _ => {}
        }
    }

    /// A shape style's outer shadow as the model's dotted keys, its other effects having no match in the format.
    fn effects(&mut self, style: &Value, properties: &mut Object, place: &str) {
        let effects = &style["effects"];
        for (effect, _) in entries(effects).iter().filter(|(key, value)| *key != "shadow" && !value.is_null()) {
            let effect = effect.replace('_', " ");
            self.find(place, format!("a {effect} has no match in the format and is left out"));
        }
        let shadow = &effects["shadow"];
        if !shadow.is_object() {
            return;
        }
        if flag(shadow, "inner") == Some(true) {
            self.find(place, "an inner shadow has no match in the format and is left out");
            return;
        }
        let color = self.color(&shadow["color"], place);
        if !draws(&color) {
            return;
        }
        properties.insert("shadow.color".to_string(), color);
        if let Some(alpha) = float(&shadow["color"], "alpha").filter(|alpha| *alpha < 99.5) {
            properties.insert("shadow.opacity".to_string(), number(round(alpha)));
        }
        for key in ["blur", "distance", "angle"] {
            let value = float(shadow, key).unwrap_or(0.0);
            if value.abs() > 0.005 {
                let value = if key == "angle" { (value % 360.0 + 360.0) % 360.0 } else { value };
                properties.insert(format!("shadow.{key}"), number(round(value)));
            }
        }
    }

    fn picture(&mut self, element: &Value, read: &Value, ids: &mut Ids, part: &Part) -> Option<Value> {
        let place = part.to_string();
        let id = self.id(element, "picture", ids, part);
        let stem = (!id.starts_with("picture-")).then_some(id.as_str());
        let Some(file) = self.package.picture(part, integer(element, "id"), stem) else {
            self.find(place, "a picture is left out, since its image isn't in the package where its id points");
            return None;
        };
        let mut properties = Object::from_iter([
            ("frame".to_string(), frame(element)),
            ("picture".to_string(), file.into()),
            ("fit".to_string(), "stretch".into()),
        ]);
        let style = merge(&[&read["picture_element_shape_style"], &element["shape_style"]]);
        let stroke = self.stroke(&style, &place);
        if is_drawn_stroke(&stroke) {
            properties.extend(entries(&stroke).clone());
        }
        self.effects(&style, &mut properties, &place);
        rotation(element, &mut properties);
        Some(item(id, "picture", properties, None))
    }
}

/// Whether a mapped stroke is there and isn't `stroke: none`.
pub fn is_drawn_stroke(stroke: &Value) -> bool {
    stroke.is_object() && stroke["stroke"].is_null()
}

pub fn text_layout(read: &Value, element: &Value) -> Value {
    merge(&[&read["default_text_layout"], &element["text_component"]["text_layout"]])
}

fn rotation(element: &Value, properties: &mut Object) {
    let position = &element["position"];
    let mut rotation = float(position, "rotation").unwrap_or(0.0);
    let horizontal = flag(position, "flip_horizontal") == Some(true);
    let vertical = flag(position, "flip_vertical") == Some(true);
    if horizontal && vertical {
        rotation = (rotation + 180.0) % 360.0;
    } else if horizontal || vertical {
        properties.insert("flip".to_string(), if horizontal { "horizontal" } else { "vertical" }.into());
    }
    if rotation.abs() > 0.005 {
        properties.insert("rotate".to_string(), number(round(rotation)));
    }
}
