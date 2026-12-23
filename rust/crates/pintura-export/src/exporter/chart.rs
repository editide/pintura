use pintura_edit::ExportGaps;
use serde_json::{Value, json};

use super::Exporter;
use super::shapes::{place, sides};
use super::text::{font, round, solid};
use crate::node::{Object, items, number, same, truthy};
use crate::vocabulary::{chart_data_key, date_to_excel, dock_to_tool};

const RUNS: &str = "default_text_style_for_all_runs";
const LINE_WEIGHT: f64 = 2.25;

/// A date pattern as an Excel code, every character outside its tokens escaped.
fn date_code(pattern: &str) -> String {
    let mut code = String::new();
    let mut rest = pattern;
    while let Some(letter) = rest.chars().next() {
        let length = if matches!(letter, 'Y' | 'M' | 'D') {
            rest.find(|other| other != letter).unwrap_or(rest.len())
        } else {
            letter.len_utf8()
        };
        let (token, after) = rest.split_at(length);
        match date_to_excel(token) {
            Some(excel) => code.push_str(excel),
            None => token.chars().for_each(|letter| code.extend(['\\', letter])),
        }
        rest = after;
    }
    code
}

fn chart_text(properties: &Value) -> Object {
    let mut style = Object::new();
    if truthy(&properties["text.font"]) {
        style.insert("font_family".into(), font(&properties["text.font"]));
    }
    if !properties["text.size"].is_null() {
        style.insert("font_size".into(), properties["text.size"].clone());
    }
    if truthy(&properties["text.color"]) {
        style.insert("font_color".into(), solid(&properties["text.color"]));
    }
    style
}

struct Series<'a> {
    entry: &'a Value,
    values: Vec<&'a Value>,
    /// Its place among the chart's series as written, which picks its color.
    order: usize,
}

impl Series<'_> {
    fn is_total(&self) -> bool {
        self.entry["type"] == "total"
    }
}

/// What every part of one chart reads.
struct Chart<'a> {
    exporter: &'a Exporter<'a>,
    properties: &'a Value,
    kind: &'a str,
    waterfall: bool,
    colors: &'a [Value],
    text: Object,
    categories: Vec<&'a str>,
}

impl Exporter<'_> {
    /// Excel scales by a thousand per trailing comma and by a hundred with %, so other scales have no code.
    pub fn number_format(&self, format: &Value) -> String {
        if let Some(date) = format["date"].as_str().filter(|date| !date.is_empty()) {
            return date_code(date);
        }
        let mut scale = format["scale"].as_f64().unwrap_or(1.0);
        let suffix = format["suffix"].as_str();
        let percent = suffix == Some("%") && (scale - 100.0).abs() < 1e-9;
        if percent {
            scale = 1.0;
        }
        let mut commas = String::new();
        while scale < 1.0 - 1e-9 && commas.len() < 3 {
            scale *= 1000.0;
            commas.push(',');
        }
        let separator = match &format["separator"] {
            Value::Bool(false) => "",
            Value::String(text) => text,
            _ => ",",
        };
        let custom = !matches!(separator, "," | "") || format["decimal"].as_str().is_some_and(|mark| mark != ".");
        self.add_gaps(ExportGaps::format(
            format["scale"].as_f64(),
            suffix,
            truthy(&format["negativeColor"]),
            None,
            custom,
        ));
        let quote = |text: Option<&str>| match text {
            None | Some("") => String::new(),
            Some(text) => format!("\"{}\"", text.replace('"', "")),
        };
        let decimals = format["decimals"].as_f64().unwrap_or(0.0) as usize;
        let fraction = if decimals > 0 { format!(".{}", "0".repeat(decimals)) } else { String::new() };
        let positive = format!(
            "{}{}{fraction}{commas}{}",
            quote(format["prefix"].as_str()),
            if separator.is_empty() { "0" } else { "#,##0" },
            if percent { "%".to_string() } else { quote(suffix) }
        );
        match format["negative"].as_str() {
            None | Some("parentheses") => format!("{positive};({positive})"),
            _ => positive,
        }
    }

    /// The Excel code of a format the theme names.
    fn code(&self, name: &Value) -> Option<String> {
        let name = name.as_str().filter(|name| !name.is_empty())?;
        let format = &self.formats[name];
        if format.is_null() {
            self.add_gaps([ExportGaps::unknown_format(name)]);
            return None;
        }
        Some(self.number_format(format))
    }

    /// What Pintura leaves unset is PowerPoint's default, except the legend, the title, and gridlines, which stay off.
    pub fn chart(&self, item: &Value) -> Value {
        let properties = &item["properties"];
        let kind = properties["type"].as_str().unwrap_or_default();
        // PowerPoint draws a bar chart's first category at the bottom, and a clustered group's first series too. The
        // tools have no reversed category axis (c:orientation maxMin), so the data goes in last first and the embedded
        // sheet is upside down.
        let bar = kind.ends_with("bar");
        let mut categories: Vec<&str> =
            items(&properties["categories"]).iter().map(|category| category.as_str().unwrap_or_default()).collect();
        if bar {
            self.workaround(
                "bar chart order: editide's tools have no reversed category axis (c:orientation maxMin), so bar \
                 categories and clustered series are reversed",
            );
            categories.reverse();
        }
        let mut series: Vec<Series> = items(&properties["series"])
            .iter()
            .enumerate()
            .map(|(order, entry)| {
                let mut values: Vec<&Value> = items(&entry["values"]).iter().collect();
                if bar {
                    values.reverse();
                }
                Series { entry, values, order }
            })
            .collect();
        if kind == "clustered_bar" {
            series.reverse();
        }
        let chart = Chart {
            exporter: self,
            properties,
            kind,
            waterfall: kind == "waterfall",
            colors: items(&properties["series_colors"]),
            text: chart_text(properties),
            categories,
        };
        chart.element(&series, bar)
    }
}

impl Chart<'_> {
    fn is_pie(&self) -> bool {
        matches!(self.kind, "pie" | "doughnut")
    }

    fn element(&self, series: &[Series], bar: bool) -> Value {
        let properties = self.properties;
        let line = self.kind.ends_with("line");
        let mut element = place(sides(&properties["frame"]));
        self.exporter.add_gaps(ExportGaps::plot_insets(!properties["plot.insets"].is_null()));
        element["series_list"] =
            series.iter().enumerate().map(|(index, entry)| self.series(index, entry, line, bar)).collect();
        element["chart_data"] = self.data(series);
        if self.waterfall {
            element["connector_lines"] = json!(truthy(&properties["connector_lines"]));
        }
        self.title(&mut element);
        self.legend(&mut element, series);
        if !self.is_pie() {
            self.axes(&mut element, series);
        }
        if !self.is_pie() && !line {
            for key in ["gap_width", "overlap"] {
                if let Some(amount) = properties[key].as_f64() {
                    element[key] = number(round(amount));
                }
            }
        }
        if let (true, Some(angle)) = (self.is_pie(), properties["first_slice_angle"].as_f64()) {
            element["first_slice_angle"] = number(round(angle));
        }
        if self.kind == "doughnut" {
            element["doughnut_hole_size"] = json!(50);
        }
        element
    }

    fn own_color(&self, series: &Series) -> Value {
        self.color_at(series.order)
    }

    fn color_at(&self, index: usize) -> Value {
        if self.colors.is_empty() { Value::Null } else { solid(&self.colors[index % self.colors.len()]) }
    }

    /// Labels as `lookup` answers their keys, or `None` for none shown.
    fn labels<'v>(&self, series: &Series, lookup: impl Fn(&str) -> &'v Value) -> Option<Value> {
        let show = lookup("show").as_str().filter(|show| matches!(*show, "value" | "percent"))?;
        let mut labels = json!({ (if show == "value" { "show_value" } else { "show_percentage" }): true });
        // A waterfall's labels show a value and nothing else, so the flags that turn the rest off are refused there.
        if !self.waterfall {
            for other in
                ["show_value", "show_percentage", "show_category_name", "show_series_name", "show_legend_key"]
            {
                labels[other] = json!(truthy(&labels[other]));
            }
        }
        let position = if series.is_total() { Some("above") } else { lookup("position").as_str() };
        if let (true, Some(dock)) = (self.kind != "doughnut", position.and_then(dock_to_tool)) {
            labels["dock"] = json!(dock);
        }
        let format = if show == "percent" { Some("0%".to_string()) } else { self.exporter.code(lookup("format")) };
        if let Some(format) = format {
            labels["number_format"] = json!(format);
        }
        let mut runs = self.text.clone();
        if truthy(lookup("color")) {
            runs.insert("font_color".into(), solid(lookup("color")));
        }
        if truthy(lookup("bold")) {
            runs.insert("is_bold".into(), json!(true));
        }
        labels[RUNS] = runs.into();
        Some(labels)
    }

    /// A marker is outlined in its line's color and width, and filled with the line's color unless it names a fill; a
    /// point's own keys go over its series'.
    fn marker(&self, series: &Series, own: &Value, point: Option<&str>) -> Object {
        let lookup = |key: &str| {
            let of_point =
                point.map_or(&Value::Null, |point| &series.entry["points"][format!("points.{point}.markers.{key}")]);
            let whole = if series.entry["markers"].is_null() { self.properties } else { &series.entry["markers"] };
            if of_point.is_null() { &whole[format!("markers.{key}")] } else { of_point }
        };
        let mut marker = Object::new();
        let shape = lookup("shape").as_str().filter(|shape| !series.is_total() && !matches!(*shape, "" | "none"));
        marker.insert("marker_type".into(), json!(shape.unwrap_or("none")));
        if shape.is_none() {
            return marker;
        }
        if !lookup("size").is_null() {
            marker.insert("size".into(), lookup("size").clone());
        }
        let fill = if truthy(lookup("fill")) { solid(lookup("fill")) } else { own.clone() };
        marker.insert(
            "marker_shape_style".into(),
            json!({ "border_weight": LINE_WEIGHT, "border_color": own, "fill": fill }),
        );
        marker
    }

    fn series(&self, index: usize, series: &Series, line: bool, bar: bool) -> Value {
        let entry = series.entry;
        let points = &entry["points"];
        // A total over columns is a line in no color whose labels sit above its points, at the stacks' ends, so the
        // value axis scales to the stacks alone.
        let drawn_as_line = line || entry["type"] == "line" || (series.is_total() && !bar);
        let mut result = json!({
            "index": index,
            "name": entry["name"],
            "chart_type": if drawn_as_line && !line { "line" } else { self.kind },
        });
        if truthy(&entry["secondary"]) {
            result["uses_secondary_axis"] = json!(true);
        }
        if series.is_total() {
            result["default_data_point"] =
                if bar { json!({ "fill": "transparent" }) } else { json!({ "border": { "color": "transparent" } }) };
        } else if self.waterfall {
            self.waterfall_points(&mut result, series);
        } else if self.is_pie() && !self.colors.is_empty() {
            result["data_points"] = (0..self.categories.len())
                .map(|point| json!({ "index": point, "fill": self.color_at(point) }))
                .collect();
        } else if !self.colors.is_empty() {
            let own = self.own_color(series);
            result["default_data_point"] = if drawn_as_line {
                json!({ "border": { "color": own, "weight": LINE_WEIGHT } })
            } else {
                json!({ "fill": own })
            };
        }
        if drawn_as_line && entry["dash"].is_string() {
            result["default_data_point"]["border"]["dash_type"] = entry["dash"].clone();
        }
        if !points.is_null() && !drawn_as_line && !self.waterfall {
            result["data_points"] = self
                .points()
                .map(|(point, category)| (point, &points[format!("points.{category}.color")]))
                .filter(|(_, color)| !color.is_null())
                .map(|(point, color)| json!({ "index": point, "fill": solid(color) }))
                .collect();
        }
        if !drawn_as_line && !series.is_total() {
            self.outlines(&mut result, entry);
        }
        if drawn_as_line {
            self.line_markers(&mut result, series);
        }
        let own_labels = &entry["labels"];
        let whole = if own_labels.is_null() { self.properties } else { own_labels };
        let mut labels = self.labels(series, |key| &whole[format!("data_labels.{key}")]);
        match &mut labels {
            Some(labels) => {
                if series.is_total() && bar {
                    labels["dock"] = json!("inside_base");
                }
                result["default_data_label"] = labels.clone();
            }
            None => result["delete_all_data_labels"] = json!(true),
        }
        let own = self.point_labels(series, labels.as_ref());
        if !own.is_empty() {
            result["data_labels"] = own.into();
        }
        result
    }

    fn points(&self) -> impl Iterator<Item = (usize, &str)> {
        self.categories.iter().copied().enumerate()
    }

    /// Each bar is colored as an increase, a decrease, or a total, unless it has a color of its own.
    fn waterfall_points(&self, result: &mut Value, series: &Series) {
        let totals = items(&self.properties["totals"]);
        let is_total = |category: &str| totals.iter().any(|total| total == category);
        result["subtotal_indices"] =
            self.points().filter(|(_, category)| is_total(category)).map(|(point, _)| point).collect();
        result["data_points"] = self
            .points()
            .map(|(point, category)| {
                let own = &series.entry["points"][format!("points.{category}.color")];
                let value = series.values.get(point).and_then(|value| value.as_f64());
                let kind = if is_total(category) { 2 } else { usize::from(value.is_some_and(|value| value < 0.0)) };
                (point, if own.is_null() { self.color_at(kind) } else { solid(own) })
            })
            .filter(|(_, fill)| !fill.is_null())
            .map(|(point, fill)| json!({ "index": point, "fill": fill }))
            .collect();
    }

    /// A column's or bar's outline as the series' border, and each point's own as its data point's, merged into any fill
    /// the point already has; a point outlined none has a transparent border.
    fn outlines(&self, result: &mut Value, entry: &Value) {
        let border = |outline: &Value, prefix: &str| {
            let mut border = json!({
                "color": solid(&outline[format!("{prefix}color")]),
                "weight": outline[format!("{prefix}width")],
            });
            if let Some(dash) = outline[format!("{prefix}dash")].as_str().filter(|dash| *dash != "solid") {
                border["dash_type"] = json!(dash);
            }
            border
        };
        if !entry["outline"].is_null() {
            result["default_data_point"]["border"] = border(&entry["outline"], "outline.");
        }
        let points = &entry["points"];
        if points.is_null() {
            return;
        }
        let mut list = items(&result["data_points"]).to_vec();
        for (point, category) in self.points() {
            let prefix = format!("points.{category}.outline");
            let border = if points[&prefix] == "none" {
                json!({ "color": "transparent" })
            } else if !points[format!("{prefix}.width")].is_null() {
                border(points, &format!("{prefix}."))
            } else {
                continue;
            };
            match list.iter_mut().find(|own| own["index"] == point) {
                Some(own) => own["border"] = border,
                None => list.push(json!({ "index": point, "border": border })),
            }
        }
        if !list.is_empty() {
            list.sort_by_key(|own| own["index"].as_u64());
            result["data_points"] = list.into();
        }
    }

    fn line_markers(&self, result: &mut Value, series: &Series) {
        let own = self.own_color(series);
        result["default_marker"] = self.marker(series, &own, None).into();
        let Some(points) = series.entry["points"].as_object() else {
            return;
        };
        let mut list = Vec::new();
        for (point, category) in self.points() {
            let prefix = format!("points.{category}.");
            if !points.keys().any(|key| key.starts_with(&prefix)) {
                continue;
            }
            let color = points.get(&format!("{prefix}color")).map_or_else(|| own.clone(), solid);
            let mut marker = Object::new();
            marker.insert("index".into(), json!(point));
            marker.extend(self.marker(series, &color, Some(category)));
            list.push(Value::Object(marker));
        }
        result["marker_list"] = list.into();
    }

    /// Each point's own label as a data label by index, styled in its text component's one run, which keeps it linked to
    /// the value; one shown none on a series that shows the rest shows nothing.
    fn point_labels(&self, series: &Series, shared: Option<&Value>) -> Vec<Value> {
        let points = &series.entry["points"];
        let mut list = Vec::new();
        for (point, category) in self.points() {
            let prefix = format!("points.{category}.data_labels.");
            let lookup = |key: &str| &points[format!("{prefix}{key}")];
            if lookup("show").is_null() {
                continue;
            }
            let Some(own) = self.labels(series, lookup) else {
                if shared.is_some() {
                    self.exporter.workaround(
                        "a point's hidden label: data_labels_to_delete does nothing before the series has labels, which \
                         default_data_label only gives it later in the same call, so it goes as a label showing nothing",
                    );
                    list.push(json!({ "index": point, "show_value": false }));
                }
                continue;
            };
            let mut label = json!({ "index": point, "show_value": true });
            // A total's labels keep the dock its series gives them.
            if !series.is_total() && !own["dock"].is_null() {
                label["dock"] = own["dock"].clone();
            }
            if !own["number_format"].is_null() {
                label["number_format"] = own["number_format"].clone();
            }
            if self.waterfall {
                if !shared.is_some_and(|shared| same(&own[RUNS], &shared[RUNS])) {
                    self.exporter.add_gaps([ExportGaps::WATERFALL_POINT_LABEL.to_string()]);
                }
            } else {
                // A series without labels gives a point's label no style to inherit, so it carries the chart's text whole.
                let mut style = own[RUNS].clone();
                style["is_bold"] = json!(truthy(lookup("bold")));
                label["text_component"] = one_run(json!({ "index": 0, "text_style": style }));
            }
            list.push(label);
        }
        list
    }

    fn data(&self, series: &[Series]) -> Value {
        let mut data = Object::new();
        for (point, category) in self.points() {
            let values: Object = series
                .iter()
                .enumerate()
                .filter_map(|(index, series)| {
                    let value = series.values.get(point).filter(|value| !value.is_null())?;
                    let name = series.entry["name"].as_str().unwrap_or_default();
                    Some((chart_data_key(index, name), (*value).clone()))
                })
                .collect();
            data.insert(chart_data_key(point, category), values.into());
        }
        data.into()
    }

    fn title(&self, element: &mut Value) {
        let Some(title) = self.properties["title"].as_str().filter(|title| !title.is_empty()) else {
            element["remove_chart_title"] = json!(true);
            return;
        };
        let mut style = self.text.clone();
        style.insert("is_bold".into(), json!(true));
        if let Some(size) = self.properties["text.size"].as_f64().filter(|size| *size != 0.0) {
            style.insert("font_size".into(), number(size * 1.2));
        }
        element["chart_title"] = json!({
            "overlay": false,
            "text_component": one_run(json!({ "index": 0, "text": title, "text_style": style })),
        });
    }

    fn legend(&self, element: &mut Value, series: &[Series]) {
        let Some(dock) = self.properties["legend"].as_str().filter(|dock| !matches!(*dock, "" | "none")) else {
            element["remove_chart_legend"] = json!(true);
            return;
        };
        let mut legend = json!({ "dock": dock, "overlay": false, "text_style": self.text });
        // An entry for a series or slice drawn in no color comes off, as the preview leaves it out.
        let uncolored = |index: usize| {
            !self.colors.is_empty() && truthy(&self.colors[index % self.colors.len()]["none"])
        };
        let hidden: Vec<usize> = if self.is_pie() {
            (0..self.categories.len()).filter(|index| uncolored(*index)).collect()
        } else if self.waterfall {
            Vec::new()
        } else {
            (0..series.len()).filter(|index| series[*index].is_total() || uncolored(series[*index].order)).collect()
        };
        if !hidden.is_empty() {
            legend["legend_entries"] =
                hidden.into_iter().map(|index| json!({ "index": index, "delete": true })).collect();
        }
        element["chart_legend"] = legend;
    }

    fn value_axis(&self, name: &str, percent: bool) -> Value {
        let key = |key: &str| &self.properties[format!("{name}.{key}")];
        let mut axis = json!({ "labels_text_style": self.text });
        self.exporter.add_gaps(ExportGaps::reversed_axis(name, truthy(key("reverse"))));
        if *key("visible") == false {
            axis["is_deleted"] = json!(true);
        }
        for (from, to) in [("min", "min"), ("max", "max"), ("step", "units")] {
            if !key(from).is_null() {
                axis[to] = key(from).clone();
            }
        }
        let format = if percent { Some("0%".to_string()) } else { self.exporter.code(key("format")) };
        if let Some(format) = format {
            axis["number_format"] = json!(format);
        }
        if truthy(key("gridlines")) {
            axis["major_gridlines"] = json!({});
        } else {
            axis["remove_major_gridlines"] = json!(true);
        }
        axis
    }

    fn axes(&self, element: &mut Value, series: &[Series]) {
        let key = |key: &str| &self.properties[format!("category_axis.{key}")];
        element["primary_value_axis"] = self.value_axis("value_axis", self.kind.starts_with("percent_stacked"));
        if series.iter().any(|series| truthy(&series.entry["secondary"])) {
            element["secondary_value_axis"] = self.value_axis("secondary_axis", false);
            element["secondary_category_axis"] = json!({ "is_deleted": true });
        }
        let hidden = *key("visible") == false;
        let mut axis = if hidden {
            json!({ "is_deleted": true })
        } else {
            // A waterfall's labels sit at the foot of its plot, with no position to set.
            let position = if *key("labels") == false {
                "none"
            } else if self.waterfall {
                "next_to"
            } else {
                "low"
            };
            json!({ "labels_text_style": self.text, "label_position": position })
        };
        let mut stroke = Object::new();
        if !key("stroke.color").is_null() {
            stroke.insert("border_color".into(), solid(key("stroke.color")));
        }
        if key("stroke.width").is_number() {
            stroke.insert("border_weight".into(), key("stroke.width").clone());
        }
        if !stroke.is_empty() && !hidden {
            axis["axis_box_shape_style"] = stroke.into();
        }
        if key("format").as_str().is_some_and(|format| !format.is_empty()) {
            element["category_axis_type"] = json!("timeline");
            axis["number_format"] = json!(self.exporter.code(key("format")));
            if let Some((count, unit)) = key("step").as_str().and_then(|step| step.split_once(' ')) {
                axis["units"] = count.parse().map_or(Value::Null, number);
                axis["major_time_unit"] = json!(format!("{}s", unit.trim_end_matches('s')));
            }
        }
        element["primary_category_axis"] = axis;
    }
}

fn one_run(run: Value) -> Value {
    json!({ "paragraph_list": [{ "index": 0, "runs": [run] }] })
}
