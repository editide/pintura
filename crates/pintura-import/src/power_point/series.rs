//! A chart's series, with the labels, markers, and points of their own.

use std::collections::HashSet;

use pintura_export::node::{Object, items, number, same};
use pintura_export::vocabulary::CHART_MARKER_SHAPES;
use serde_json::{Value, json};

use super::PowerPointMapping;
use super::charts::{ChartRead, Drawn, filter, shows};
use super::values::{dash, mode};
use crate::json::{entries, first, flag, float, get, text};

/// The size a marker has when it states none.
const MARKER_SIZE: f64 = 5.0;

impl PowerPointMapping<'_> {
    /// Each series as the model's JSON, setting the markers most lines share on the chart.
    pub(super) fn series(
        &mut self,
        read: &ChartRead,
        properties: &mut Object,
        chart_labels: &Object,
        point_colors: &[(usize, Value)],
    ) -> Vec<Value> {
        let lines: Vec<&Drawn> = read.drawn.iter().filter(|series| series.line && !series.total).collect();
        if read.family == "line" && !lines.is_empty() {
            let markers: Vec<(Value, f64)> =
                lines.iter().map(|series| (self.markers(read, series).into(), 1.0)).collect();
            properties.extend(entries(&mode(markers)).clone());
        } else if read.family == "line" || !lines.is_empty() {
            properties.insert("markers.shape".to_string(), "none".into());
        }
        let mut named = HashSet::new();
        let mut result = Vec::new();
        for series in &read.drawn {
            let name = series_name(series.read, result.len() + 1, &mut named);
            result.push(self.one_series(read, series, name, properties, chart_labels, point_colors));
        }
        result
    }

    fn one_series(
        &mut self,
        read: &ChartRead,
        series: &Drawn,
        name: String,
        properties: &Object,
        chart_labels: &Object,
        point_colors: &[(usize, Value)],
    ) -> Value {
        let place = read.place.as_str();
        let own = series.read;
        let kind = series.series_type(read.family);
        let line = kind == "line";
        let secondary = flag(own, "uses_secondary_axis") == Some(true);
        if secondary && !line {
            let name = text(own, "name").unwrap_or_default();
            self.find(
                place,
                format!("{name} is on the secondary axis, which only a line takes, and moves to the value axis"),
            );
        }
        let values: Vec<Value> =
            read.categories.iter().map(|category| category.value(own).map_or(Value::Null, number)).collect();
        let mut json = json!({ "name": name, "values": values, "type": kind, "secondary": secondary && line });
        if let Some(dash) = dash(&series.border()["dash_type"]).filter(|_| line) {
            json["dash"] = dash.into();
        }

        let mut labels = self.labels(read, &own["default_data_label"], series.line, series.total);
        let typed = kind != read.family;
        let relabeled = typed || !same(&labels.clone().into(), &chart_labels.clone().into());
        if series.total {
            labels.shift_remove("data_labels.position");
            labels.shift_remove("data_labels.color");
            labels.entry("data_labels.show").or_insert_with(|| "value".into());
        }
        let mut markers = None;
        if line {
            let drawn = self.markers(read, series);
            let chart_markers = filter(properties, "markers.");
            if typed || !same(&drawn.clone().into(), &chart_markers.into()) {
                markers = Some(drawn);
            }
        }

        let mut points = Object::new();
        if line {
            points.extend(self.point_markers(read, series));
        }
        if read.family != "pie" {
            points.extend(self.point_labels(read, series, properties));
        }
        if read.chart_type == "waterfall" {
            points.extend(
                point_colors
                    .iter()
                    .map(|(index, color)| (format!("points.{}.color", read.categories[*index].name), color.clone())),
            );
        } else if matches!(kind, "column" | "bar") {
            points.extend(self.point_colors(read, own));
        }
        let mut outline = Value::Null;
        if matches!(kind, "column" | "bar") {
            outline = self.outline(series.border(), place, false);
            points.extend(self.point_outlines(read, own, &outline));
        }

        // A series with keys of its own carries its labels, and a line its markers, or it would read as having none.
        if relabeled || markers.is_some() || !points.is_empty() || !outline.is_null() {
            json["labels"] = labels.into();
            if line {
                json["markers"] = markers.unwrap_or_else(|| self.markers(read, series)).into();
            }
        }
        if !points.is_empty() {
            json["points"] = points.into();
        }
        if !outline.is_null() {
            json["outline"] = outline;
        }
        json
    }

    fn markers(&mut self, read: &ChartRead, series: &Drawn) -> Object {
        let none = || Object::from_iter([("markers.shape".to_string(), "none".into())]);
        let marker = &series.read["default_marker"];
        let Some(shape) = text(marker, "marker_type").filter(|shape| *shape != "none" && !series.total) else {
            return none();
        };
        if !CHART_MARKER_SHAPES.contains(&shape) {
            let name = text(series.read, "name").unwrap_or_default();
            self.find(&read.place, format!("{name}'s {shape} markers aren't in the format, so its line draws none"));
            return none();
        }
        let mut markers = Object::from_iter([
            ("markers.shape".to_string(), shape.into()),
            ("markers.size".to_string(), number(float(marker, "size").unwrap_or(MARKER_SIZE))),
        ]);
        let line = self.color(&series.border()["color"], &read.place);
        let fill = self.color(&marker["marker_shape_style"]["fill"], &read.place);
        if fill.is_object() && !same(&fill, &line) {
            markers.insert("markers.fill".to_string(), fill);
        }
        markers
    }

    /// A line's markers of its own, as the keys that differ from its series': its color outlines one, and fills it
    /// unless the marker's fill differs.
    fn point_markers(&mut self, read: &ChartRead, series: &Drawn) -> Object {
        let mut points = Object::new();
        let list = items(&series.read["marker_list"]);
        if list.is_empty() {
            return points;
        }
        let shared = self.markers(read, series);
        let line = self.color(&series.border()["color"], &read.place);
        for marker in list {
            let Some(category) = read.category(marker) else {
                continue;
            };
            let mut set = |key: &str, value: Value| points.insert(format!("points.{category}.{key}"), value);
            let color = self.color(&marker["marker_shape_style"]["border_color"], &read.place);
            if color.is_object() && !same(&color, &line) {
                set("color", color.clone());
            }
            if let Some(shape) = text(marker, "marker_type").filter(|shape| *get(&shared, "markers.shape") != *shape) {
                if shape != "none" && !CHART_MARKER_SHAPES.contains(&shape) {
                    let name = text(series.read, "name").unwrap_or_default();
                    self.find(
                        &read.place,
                        format!("{name}'s {shape} marker isn't in the format, so it takes its line's"),
                    );
                    continue;
                }
                set("markers.shape", shape.into());
            }
            let shared_size = get(&shared, "markers.size").as_f64().unwrap_or(MARKER_SIZE);
            if let Some(size) = float(marker, "size").filter(|size| *size != shared_size) {
                set("markers.size", number(size));
            }
            let own_color = if color.is_null() { &line } else { &color };
            let fill = self.color(&marker["marker_shape_style"]["fill"], &read.place);
            if fill.is_object() && !same(&fill, first(&[get(&shared, "markers.fill"), own_color])) {
                set("markers.fill", fill);
            }
        }
        points
    }

    /// A series' points' own labels, as the keys that differ from what they'd take: the series' labels, or the chart's
    /// where the series shows none. A deleted label is shown none.
    fn point_labels(&mut self, read: &ChartRead, series: &Drawn, properties: &Object) -> Object {
        let mut points = Object::new();
        let list = items(&series.read["data_label_list"]);
        if list.is_empty() {
            return points;
        }
        let place = read.place.as_str();
        let label = &series.read["default_data_label"];
        let labeled = shows(label);
        let mut taken =
            if labeled { self.labels(read, label, series.line, false) } else { filter(properties, "data_labels.") };
        taken.shift_remove("data_labels.show");
        taken.entry("data_labels.color").or_insert_with(|| get(properties, "text.color").clone());
        taken.entry("data_labels.bold").or_insert(Value::Bool(false));
        for label in list {
            let Some(category) = read.category(label) else {
                continue;
            };
            let shown = flag(label, "show_value");
            if flag(label, "is_deleted") == Some(true) || (labeled && shown == Some(false)) {
                if labeled {
                    points.insert(format!("points.{category}.data_labels.show"), "none".into());
                }
                continue;
            }
            if !labeled && shown != Some(true) {
                continue;
            }
            let mut own = Object::new();
            let mut set = |key: &str, value: Value| own.insert(format!("data_labels.{key}"), value);
            if !labeled {
                set("show", "value".into());
            }
            if let Some(position) = self.position(read, label, series.line, series.total) {
                set("position", position.into());
            }
            if let Some(format) = self.number_format(&label["number_format"], place) {
                set("format", format.into());
            }
            let style = &label["text_component"]["paragraph_list"][0]["runs"][0]["text_style"];
            let color = self.color(&style["font_color"], place);
            if color.is_object() {
                set("color", color);
            }
            if let Some(bold) = flag(style, "is_bold") {
                set("bold", bold.into());
            }
            let differing = own.into_iter().filter(|(key, value)| !same(value, get(&taken, key)));
            points.extend(differing.map(|(key, value)| (format!("points.{category}.{key}"), value)));
        }
        points
    }

    fn point_colors(&mut self, read: &ChartRead, series: &Value) -> Object {
        let mut points = Object::new();
        let list = items(&series["data_point_list"]);
        if list.is_empty() {
            return points;
        }
        let shared = self.color(&series["default_data_point"]["fill"], &read.place);
        for point in list {
            if let Some(category) = read.category(point) {
                let fill = self.color(&point["fill"], &read.place);
                if fill.is_object() && !same(&fill, &shared) {
                    points.insert(format!("points.{category}.color"), fill);
                }
            }
        }
        points
    }

    fn point_outlines(&mut self, read: &ChartRead, series: &Value, shared: &Value) -> Object {
        let mut points = Object::new();
        for point in items(&series["data_point_list"]) {
            let border = &point["border"];
            let Some(category) = read.category(point).filter(|_| !border.is_null()) else {
                continue;
            };
            let key = format!("points.{category}.outline");
            let own = self.outline(border, &read.place, false);
            if own.is_null() {
                if !shared.is_null() {
                    points.insert(key, "none".into());
                }
            } else if !same(&own, shared) {
                let own = self.outline(border, &read.place, !shared["outline.dash"].is_null());
                points.extend(
                    entries(&own).iter().map(|(name, value)| (name.replacen("outline", &key, 1), value.clone())),
                );
            }
        }
        points
    }
}

/// A series is a column of the chart's CSV, named by its header, so one without a name, or with another's, takes a name
/// of its own.
fn series_name(series: &Value, number: usize, named: &mut HashSet<String>) -> String {
    let name = text(series, "name").unwrap_or_default().trim();
    let mut unique = if name.is_empty() { format!("Series {number}") } else { name.to_string() };
    let mut suffix = 2;
    while !named.insert(unique.clone()) {
        unique = format!("{} {suffix}", if name.is_empty() { "Series" } else { name });
        suffix += 1;
    }
    unique
}
