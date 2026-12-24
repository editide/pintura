//! Charts: the type, data, and legend; labels; axes; and colors.

use pintura_export::node::{Object, items, number, same};
use pintura_export::vocabulary::{ACCENTS, dock_to_model, parse_chart_data_key};
use pintura_model::{AxisScale, Chart, ChartSeries, ChartSeriesOptions};
use serde_json::{Value, json};

use super::elements::item;
use super::values::{draws, frame, mode, or, words};
use super::{Ids, Part, PowerPointMapping, take};
use crate::json::{entries, first, flag, float, get, integer, strings, text, whole};

/// A series the chart draws, and whether it is a line, or the unseen one whose labels are a stack's totals.
pub struct Drawn<'e> {
    pub read: &'e Value,
    pub line: bool,
    pub total: bool,
}

impl Drawn<'_> {
    pub fn series_type(&self, family: &'static str) -> &'static str {
        match self {
            Self { total: true, .. } => "total",
            Self { line: true, .. } => "line",
            _ => family,
        }
    }

    pub fn border(&self) -> &Value {
        &self.read["default_data_point"]["border"]
    }
}

pub struct Category<'e> {
    pub index: usize,
    pub name: &'e str,
    values: &'e Object,
}

impl Category<'_> {
    pub fn value(&self, series: &Value) -> Option<f64> {
        let name = text(series, "name")?;
        self.values.iter().find(|(key, _)| parse_chart_data_key(key).is_some_and(|(_, own)| own == name))?.1.as_f64()
    }
}

/// A chart as read, with its series and categories in the order the format draws them.
pub struct ChartRead<'e> {
    pub place: String,
    pub chart_type: String,
    pub family: &'static str,
    pub drawn: Vec<Drawn<'e>>,
    pub categories: Vec<Category<'e>>,
}

impl ChartRead<'_> {
    pub fn category(&self, point: &Value) -> Option<&str> {
        let index = integer(point, "index")?;
        self.categories.iter().find(|category| category.index as i64 == index).map(|category| category.name)
    }
}

pub fn shows(label: &Value) -> bool {
    flag(label, "show_value") == Some(true) || flag(label, "show_percentage") == Some(true)
}

fn is_line(series: &Value) -> bool {
    text(series, "chart_type").is_some_and(|own| own.contains("line"))
}

fn is_unseen(series: &Value) -> bool {
    let point = &series["default_data_point"];
    let line = is_line(series);
    let paint = if line { &point["border"]["color"] } else { first(&[&point["fill"], &point["border"]["color"]]) };
    paint == "transparent" && (!line || text(&series["default_marker"], "marker_type").is_none_or(|own| own == "none"))
}

fn accent(index: usize) -> Value {
    json!({ "theme": ACCENTS[index % ACCENTS.len()] })
}

pub fn filter(properties: &Object, prefix: &str) -> Object {
    properties
        .iter()
        .filter(|(key, _)| key.starts_with(prefix))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

impl PowerPointMapping<'_> {
    pub(super) fn chart(&mut self, element: &Value, slide: &str, ids: &mut Ids, part: &Part) -> Value {
        let id = self.id(element, "chart", ids, part);
        let stem = take(slide, "-", &mut self.chart_stems);
        let read = self.chart_read(element, part);
        let place = read.place.as_str();
        let mut properties = Object::from_iter([
            ("frame".to_string(), frame(element)),
            ("chart".to_string(), stem.as_str().into()),
            ("type".to_string(), read.chart_type.as_str().into()),
            ("data".to_string(), format!("{stem}.csv").into()),
        ]);
        let (value_axis, category_axis) = (&element["primary_value_axis"], &element["primary_category_axis"]);
        let legend = &element["legend"];
        let style =
            first(&[&value_axis["labels_text_style"], &category_axis["labels_text_style"], &legend["text_style"]]);
        let axis_text = self.character(style, place);
        for key in ["font", "size", "color"] {
            let own = or(get(&axis_text, key).clone(), get(&self.text, key).clone());
            properties.insert(format!("text.{key}"), own);
        }
        if legend.is_object() && flag(legend, "is_deleted") != Some(true) {
            self.legend(&mut properties, legend, &read);
        }
        let title = words(&element["title"]["text_component"]);
        if !title.is_empty() {
            properties.insert("title".to_string(), title.into());
        }
        let waterfall = read.chart_type == "waterfall";
        if waterfall {
            let subtotals: Vec<i64> = read
                .drawn
                .first()
                .map(|series| items(&series.read["subtotal_indices"]).iter().filter_map(whole).collect())
                .unwrap_or_default();
            let totals = read.categories.iter().filter(|category| subtotals.contains(&(category.index as i64)));
            properties.insert("totals".to_string(), totals.map(|category| Value::from(category.name)).collect());
            let connected = flag(element, "connector_lines").unwrap_or(true);
            properties.insert("connector_lines".to_string(), connected.into());
        }

        // A series showing labels on only some points shows none of its own, so the chart's come from one that shows
        // them.
        let main: Vec<&Value> = read
            .drawn
            .iter()
            .filter(|series| series.series_type(read.family) == read.family)
            .map(|series| &series.read["default_data_label"])
            .collect();
        let label = main.iter().find(|label| shows(label)).copied().unwrap_or_else(|| first(&main));
        let chart_labels = self.labels(&read, label, false, false);
        properties.extend(chart_labels.clone());
        // Labels take the chart's text color unless they have one of their own.
        if same(get(&properties, "data_labels.color"), get(&properties, "text.color")) {
            properties.shift_remove("data_labels.color");
        }

        if read.family != "pie" {
            self.axis(&mut properties, "value_axis", value_axis, place, true);
            self.category_axis(&mut properties, category_axis, place);
            let secondary = |series: &Drawn| series.line && flag(series.read, "uses_secondary_axis") == Some(true);
            if read.drawn.iter().any(secondary) {
                self.axis(&mut properties, "secondary_axis", &element["secondary_value_axis"], place, false);
            }
        }

        let (colors, point_colors) = if waterfall {
            self.waterfall_colors(&read, &strings(get(&properties, "totals")))
        } else {
            (self.series_colors(&read), Vec::new())
        };
        properties.insert("series_colors".to_string(), colors.into());
        if read.family == "pie" {
            let angle = float(element, "first_slice_angle").unwrap_or(0.0);
            properties.insert("first_slice_angle".to_string(), number(angle));
        }
        if matches!(read.family, "column" | "bar") {
            properties.insert("gap_width".to_string(), number(float(element, "gap_width").unwrap_or(150.0)));
            if !waterfall {
                let clustered = read.chart_type.starts_with("clustered");
                let overlap = if clustered { float(element, "overlap").unwrap_or(0.0) } else { 100.0 };
                properties.insert("overlap".to_string(), number(overlap));
            }
        }
        let series = self.series(&read, &mut properties, &chart_labels, &point_colors);
        properties.insert(
            "categories".to_string(),
            read.categories.iter().map(|category| Value::from(category.name)).collect(),
        );
        properties.insert("series".to_string(), series.into());
        Self::fix_axes(&mut properties, &read.chart_type);
        item(id, "chart", properties, None)
    }

    fn chart_read<'e>(&mut self, element: &'e Value, part: &Part) -> ChartRead<'e> {
        let mut series: Vec<&Value> = items(&element["series_list"]).iter().collect();
        series.sort_by_key(|own| integer(own, "order").or(integer(own, "index")).unwrap_or(0));
        let types: Vec<&str> = series.iter().map(|own| text(own, "chart_type").unwrap_or("clustered_column")).collect();
        let read_type = types.iter().find(|own| !own.contains("line")).or(types.first());
        let read_type = read_type.copied().unwrap_or("clustered_column");
        let (drawn, dropped): (Vec<&Value>, Vec<&Value>) = series.into_iter().partition(|own| {
            text(own, "chart_type") == Some(read_type) || (is_line(own) && read_type.ends_with("column"))
        });
        let mut chart_type = read_type;
        if !Chart::TYPES.contains(&read_type) {
            self.find(part, format!("a {} chart is drawn as clustered columns", read_type.replace('_', " ")));
            chart_type = "clustered_column";
        }
        for own in dropped {
            let kept = chart_type.replace('_', " ");
            let name = text(own, "name").unwrap_or_default();
            let kind = text(own, "chart_type").unwrap_or_default().replace('_', " ");
            let finding = format!("a combination chart keeps its {kept} series and leaves out {name}, a {kind}");
            self.find(part, finding);
        }
        let family = Chart::family_of(chart_type);
        let stacked = matches!(chart_type, "stacked_column" | "stacked_bar");
        let mut drawn: Vec<Drawn> = drawn
            .into_iter()
            .enumerate()
            .map(|(index, own)| Drawn {
                read: own,
                line: is_line(own),
                total: stacked && index > 0 && is_unseen(own) && shows(&own["default_data_label"]),
            })
            .collect();
        let mut categories: Vec<Category> = entries(&element["chart_data"])
            .iter()
            .filter_map(|(key, values)| {
                let (index, name) = parse_chart_data_key(key)?;
                Some(Category { index, name, values: entries(values) })
            })
            .collect();
        categories.sort_by_key(|category| category.index);
        // PowerPoint draws a bar chart's first category at the bottom, and a clustered group's first series too, where
        // the format draws them first from the top. The tools read no reversed axis (c:orientation maxMin), so none is
        // assumed.
        if chart_type == "clustered_bar" {
            drawn.reverse();
        }
        if family == "bar" {
            self.workarounds.add(
                "bar chart order: read tools don't report reversed category axes, so bar categories and clustered \
                 series are reversed on read",
            );
            categories.reverse();
        }
        ChartRead { place: part.to_string(), chart_type: chart_type.to_string(), family, drawn, categories }
    }

    fn legend(&mut self, properties: &mut Object, legend: &Value, read: &ChartRead) {
        let mut dock = text(legend, "dock").unwrap_or("bottom");
        if !matches!(dock, "bottom" | "top" | "left" | "right") {
            let shown = dock.replace('_', " ");
            self.find(&read.place, format!("a legend at {shown} moves to the right, the nearest side the format has"));
            dock = "right";
        }
        properties.insert("legend".to_string(), dock.into());
        let hides_drawn = items(&legend["legend_entry_list"]).iter().any(|entry| {
            let index = integer(entry, "index").and_then(|index| usize::try_from(index).ok());
            let series = index.and_then(|index| read.drawn.get(index));
            flag(entry, "delete") == Some(true) && series.is_some_and(|series| !series.total)
        });
        if hides_drawn {
            self.find(&read.place, "a legend entry PowerPoint hides for a series it draws shows");
        }
    }

    /// Where a label is placed. PowerPoint draws labels at a position their chart can't place them at its default, as
    /// the format does, so the default is written rather than left to a series' position the labels would otherwise
    /// inherit. A total's labels take the format's place for a total whatever their position.
    pub(super) fn position(
        &mut self,
        read: &ChartRead,
        label: &Value,
        line: bool,
        total: bool,
    ) -> Option<&'static str> {
        let position = text(label, "dock").filter(|_| !total).and_then(dock_to_model)?;
        let kind = if line { "line" } else { &read.chart_type };
        if Chart::label_positions_for(kind).contains(&position) {
            return Some(position);
        }
        let shown = kind.replace('_', " ");
        self.find(
            &read.place,
            format!("labels {position} on a {shown} take its default position, as PowerPoint draws them"),
        );
        Chart::default_label_position(Chart::label_position_group(kind))
    }

    pub(super) fn labels(&mut self, read: &ChartRead, label: &Value, line: bool, total: bool) -> Object {
        let mut labels = Object::new();
        if !shows(label) {
            return labels;
        }
        let mut set = |key: &str, value: Value| labels.insert(format!("data_labels.{key}"), value);
        let percent = flag(label, "show_percentage") == Some(true);
        set("show", if percent { "percent" } else { "value" }.into());
        if let Some(format) = self.number_format(&label["number_format"], &read.place) {
            set("format", format.into());
        }
        if let Some(position) = self.position(read, label, line, total) {
            set("position", position.into());
        }
        let style = &label["default_text_style_for_all_runs"];
        let color = self.color(&style["font_color"], &read.place);
        if color.is_object() {
            set("color", color);
        }
        if flag(style, "is_bold") == Some(true) {
            set("bold", true.into());
        }
        labels
    }

    fn axis(&mut self, properties: &mut Object, prefix: &str, axis: &Value, place: &str, gridlines: bool) {
        let mut set = |key: &str, value: Value| properties.insert(format!("{prefix}.{key}"), value);
        // A value axis draws only its labels, so one with no label position is as good as deleted.
        let drawn = axis.is_object() && flag(axis, "is_deleted") != Some(true) && axis["label_position"] != "none";
        set("visible", drawn.into());
        if !axis.is_object() {
            return;
        }
        for (read, auto, key) in
            [("min", "is_min_auto", "min"), ("max", "is_max_auto", "max"), ("units", "is_units_auto", "step")]
        {
            if let Some(value) = float(axis, read).filter(|_| flag(axis, auto) == Some(false)) {
                set(key, number(value));
            }
        }
        if let Some(format) = self.number_format(&axis["number_format"], place) {
            set("format", format.into());
        }
        if gridlines {
            set("gridlines", (!axis["major_gridlines"].is_null()).into());
        }
    }

    fn category_axis(&mut self, properties: &mut Object, axis: &Value, place: &str) {
        let mut set = |key: &str, value: Value| properties.insert(format!("category_axis.{key}"), value);
        set("visible", (flag(axis, "is_deleted") != Some(true)).into());
        if axis["label_position"] == "none" {
            set("labels", false.into());
        }
        let line = &axis["axis_box_shape_style"];
        let color = self.color(&line["border_color"], place);
        if draws(&color) {
            set("stroke.color", color);
        }
        if let Some(width) = float(line, "border_weight").filter(|width| *width > 0.0) {
            set("stroke.width", number(width));
        }
        let Some(base) = text(axis, "base_time_unit") else {
            return;
        };
        let code = text(axis, "number_format");
        let Some(pattern) = Self::date_pattern(code) else {
            let code = code.unwrap_or_default();
            self.find(
                place,
                format!("the date format {code} has no pattern in the format, so the dates show as written"),
            );
            return;
        };
        set("format", self.format_name(json!({ "date": pattern }), "date").into());
        if let Some(units) = float(axis, "units").filter(|_| flag(axis, "is_units_auto") == Some(false)) {
            let unit = text(axis, "major_time_unit").unwrap_or(base).trim_end_matches('s');
            set("step", format!("{units} {unit}{}", if units == 1.0 { "" } else { "s" }).into());
        }
    }

    /// A waterfall's colors, its increases', decreases', and totals', each the one most of its bars have, and
    /// PowerPoint's own where none has one; and the bars colored otherwise, by category.
    fn waterfall_colors(&mut self, read: &ChartRead, totals: &[String]) -> (Vec<Value>, Vec<(usize, Value)>) {
        let first = read.drawn.first().map_or(&Value::Null, |series| series.read);
        let bars: Vec<(usize, usize, Value)> = read
            .categories
            .iter()
            .enumerate()
            .map(|(index, category)| {
                let kind = if totals.iter().any(|total| total == category.name) {
                    2
                } else {
                    usize::from(category.value(first).is_some_and(|value| value < 0.0))
                };
                (index, kind, self.color(point_fill(first, index), &read.place))
            })
            .filter(|(_, _, fill)| fill.is_object())
            .collect();
        let mut colors = Vec::new();
        let mut others = Vec::new();
        for kind in 0..3 {
            let own = || bars.iter().filter(|(_, own, _)| *own == kind);
            let color = or(mode(own().map(|(_, _, fill)| (fill.clone(), 1.0))), accent(kind));
            let differing = own().filter(|(_, _, fill)| !same(fill, &color));
            others.extend(differing.map(|(index, _, fill)| (*index, fill.clone())));
            colors.push(color);
        }
        (colors, others)
    }

    /// The chart's colors in order: a pie's slices', or each series', with the theme's accents where one states none.
    fn series_colors(&mut self, read: &ChartRead) -> Vec<Value> {
        let place = read.place.as_str();
        let first_read = read.drawn.first().map_or(&Value::Null, |series| series.read);
        if read.family == "pie" && !items(&first_read["data_point_list"]).is_empty() {
            return (0..read.categories.len())
                .map(|slice| or(self.color(point_fill(first_read, slice), place), accent(slice)))
                .collect();
        }
        let pointed = |series: &Drawn| {
            !items(&series.read["data_point_list"]).is_empty()
                && !matches!(series.series_type(read.family), "column" | "bar")
        };
        if read.drawn.iter().any(pointed) {
            self.find(place, "colors on single points of a line are left out");
        }
        let last = read.drawn.iter().rposition(|series| !series.total).unwrap_or(0);
        read.drawn
            .iter()
            .take(last + 1)
            .enumerate()
            .map(|(index, series)| {
                let paint = first(&[&series.read["default_data_point"]["fill"], &series.border()["color"]]);
                let color = if series.total { Value::Null } else { self.color(paint, place) };
                or(color, accent(index))
            })
            .collect()
    }

    /// Fixes each axis as PowerPoint draws it, estimating what it leaves automatic, then keeps the fewest of min, max,
    /// and step that Pintura's own scaling draws the same axis from.
    pub fn fix_axes(properties: &mut Object, chart_type: &str) {
        let mut chart = Chart {
            chart_type: chart_type.to_string(),
            categories: strings(get(properties, "categories")),
            totals: strings(get(properties, "totals")),
            ..Chart::default()
        };
        for series in items(get(properties, "series")) {
            let name = text(series, "name").unwrap_or_default().to_string();
            let options = ChartSeriesOptions {
                series_type: text(series, "type").map(str::to_string),
                axis: (flag(series, "secondary") == Some(true)).then(|| "secondary".to_string()),
                ..ChartSeriesOptions::default()
            };
            chart.series_options.insert(name.clone(), options);
            chart
                .series
                .push(ChartSeries { name, values: items(&series["values"]).iter().map(Value::as_f64).collect() });
        }
        for (prefix, secondary) in [("value_axis", false), ("secondary_axis", true)] {
            if !properties.contains_key(&format!("{prefix}.visible")) {
                continue;
            }
            let keys = ["min", "max", "step"].map(|key| format!("{prefix}.{key}"));
            let [min, max, step] = [0, 1, 2].map(|key: usize| get(properties, &keys[key]).as_f64());
            let target = AxisScale::power_point(&chart, secondary, min, max, step);
            let written = [target.min, target.max, target.step];
            let kept = |mask: u32, key: usize| (mask & (1 << key) != 0).then_some(written[key]);
            let mut masks: Vec<u32> = (0..8).collect();
            masks.sort_by_key(|mask| mask.count_ones());
            let draws_target =
                |mask: &u32| AxisScale::of(&chart, secondary, kept(*mask, 0), kept(*mask, 1), kept(*mask, 2)) == target;
            let fewest = masks.into_iter().find(draws_target).unwrap_or(7);
            for (index, key) in keys.into_iter().enumerate() {
                match kept(fewest, index) {
                    Some(value) => properties.insert(key, number(value)),
                    None => properties.shift_remove(&key),
                };
            }
        }
    }
}

/// The fill of a series' point, by its place among the categories.
fn point_fill(series: &Value, index: usize) -> &Value {
    let points = items(&series["data_point_list"]);
    points
        .iter()
        .find(|point| integer(point, "index") == Some(index as i64))
        .map_or(&Value::Null, |point| &point["fill"])
}
