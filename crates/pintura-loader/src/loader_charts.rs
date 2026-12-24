use indexmap::IndexMap;
use regex::Regex;
use std::path::Path;
use std::sync::OnceLock;

use pintura_model::csv;
use pintura_model::model::{
    Chart, ChartCategoryAxis, ChartLabels, ChartMarkers, ChartPoint, ChartProperties, ChartSeries,
    ChartSeriesOptions, ChartValueAxis, DateStep, Element, NumberFormat, PropertyLayer,
    PropertyLayers, PropertyValue, iso_date,
};
use pintura_model::yaml::{LoadError, MapNode, Node, Origin, PlainNumber, SourceFile};

use crate::books::BookLine;
use crate::loader::PresentationLoader;

const ALL_LABEL_POSITIONS: [&str; 8] = [
    "center",
    "inside",
    "inside_base",
    "outside",
    "above",
    "below",
    "left",
    "right",
];

impl<'a> PresentationLoader<'a> {
    pub(crate) fn load_chart(&mut self, stem: &str) -> Result<(), LoadError> {
        if self.charts.contains_key(stem) {
            return Ok(());
        }
        let path = self.root.join("charts").join(format!("{stem}.yaml"));
        let doc = self.file(&path).load("charts")?;
        let mut map = doc.as_map()?;
        let mut origins = IndexMap::new();

        let type_node = map.require("type")?;
        let chart_type = type_node.as_string()?;
        if !Chart::TYPES.contains(&chart_type.as_str()) {
            return Err(type_node.error(
                format!(
                    "unknown chart type {chart_type}; the types are {}",
                    Chart::TYPES.join(", ")
                ),
                None,
            ));
        }
        origins.insert("type".to_string(), type_node.origin());

        let mut style: Option<String> = None;
        if let Some(style_node) = map.take("style") {
            let s = style_node.as_string()?;
            if !self.styles.charts.contains_key(&s) {
                return Err(style_node.error(
                    if self.styles.charts.is_empty() {
                        format!("unknown chart style {s}; the theme has none")
                    } else {
                        let names: Vec<&str> =
                            self.styles.charts.keys().map(String::as_str).collect();
                        format!(
                            "unknown chart style {s}; the theme's are {}",
                            names.join(", ")
                        )
                    },
                    None,
                ));
            }
            origins.insert("style".to_string(), style_node.origin());
            style = Some(s);
        }

        let data_node = map.require("data")?;
        let data = if data_node.is_map() {
            String::new()
        } else {
            data_node.as_string()?
        };
        origins.insert("data".to_string(), data_node.origin());

        let mut series_in = "rows".to_string();
        if let Some(series_in_node) = map.take("series_in") {
            series_in = series_in_node.as_choice(&["rows", "columns"])?;
            origins.insert("series_in".to_string(), series_in_node.origin());
        }

        let mut totals = Vec::new();
        if let Some(totals_node) = map.take("totals") {
            for entry in totals_node.as_list()? {
                totals.push(entry.as_string()?);
            }
            origins.insert("totals".to_string(), totals_node.origin());
        }

        let mut series_options = IndexMap::new();
        if let Some(series_node) = map.take("series") {
            for (name, value) in series_node.as_map()?.entries() {
                series_options.insert(name.clone(), self.read_series_options(&value)?);
                origins.insert(format!("series.{name}"), value.origin());
            }
            origins.insert("series".to_string(), series_node.origin());
        }

        let mut properties = ChartProperties::default();
        self.read_chart_properties(&mut map, &mut properties, &self.styles.formats)?;
        map.done()?;

        let (book, lines, book_columns, categories, series) = if data_node.is_map() {
            let (b, l, bc, cats, s) = self.read_chart_lines(&data_node, &series_in)?;
            (Some(b), Some(l), Some(bc), cats, s)
        } else {
            let csv_path =
                pintura_model::files::full_path_from(Path::new(&data), path.parent().unwrap());
            if !self.files.exists(&csv_path) {
                return Err(data_node.error(
                    format!("no CSV at {data}; paths are relative to the file naming them"),
                    None,
                ));
            }
            Self::require_csv(&data_node, &data, &csv_path)?;
            let (cats, s) = Self::read_chart_data(&self.file(&csv_path), &series_in)?;
            (None, None, None, cats, s)
        };

        let chart = Chart {
            id: stem.to_string(),
            chart_type,
            style,
            data,
            book,
            lines,
            columns: book_columns,
            series_in,
            properties,
            categories,
            series,
            series_options,
            totals,
            origin: doc.origin(),
            origins,
        };
        self.validate_chart(&chart, &data_node)?;
        self.charts.insert(stem.to_string(), chart);
        Ok(())
    }

    fn validate_chart(&self, chart: &Chart, data_node: &Node) -> Result<(), LoadError> {
        let levels = ChartProperties::levels(&self.styles, chart);
        let layer_refs: Vec<&dyn PropertyLayer> =
            levels.iter().map(|l| *l as &dyn PropertyLayer).collect();
        let effective = |key: &str| PropertyLayers::cascade(layer_refs.iter().copied(), key);

        if let Some((PropertyValue::String(show), show_origin)) = effective("data_labels.show") {
            if show == "percent" && chart.family() != "pie" {
                return Err(LoadError::new(
                    format!(
                        "show: percent is for pie and doughnut charts; a {} shows value or none",
                        chart.chart_type
                    ),
                    show_origin,
                    "charts",
                ));
            }
        }
        if let Some((PropertyValue::String(position), position_origin)) =
            effective("data_labels.position")
        {
            let group = Chart::label_position_group(&chart.chart_type);
            let allowed = Chart::label_positions(group);
            if !allowed.contains(&position.as_str()) {
                let what = if chart.family() == "line" {
                    "a line chart".to_string()
                } else {
                    format!("a {}", chart.chart_type)
                };
                return Err(LoadError::new(
                    if allowed.is_empty() {
                        format!("{what} places its labels on the ring, so it takes no position")
                    } else {
                        format!(
                            "{what} places labels {}, not {position}",
                            Self::join_choices(allowed)
                        )
                    },
                    position_origin,
                    "charts",
                ));
            }
        }
        if let (
            Some((PropertyValue::Number(min), _)),
            Some((PropertyValue::Number(max), max_origin)),
        ) = (effective("value_axis.min"), effective("value_axis.max"))
        {
            if min >= max {
                return Err(LoadError::new(
                    format!("value_axis.max, {max}, must be more than its min, {min}"),
                    max_origin,
                    "charts",
                ));
            }
        }
        let date_format_origin =
            if let Some((PropertyValue::String(date_format), format_origin)) =
                effective("category_axis.format")
            {
                if let Some(not_date) = chart.categories.iter().find(|c| iso_date(c).is_none()) {
                    return Err(LoadError::new(
                        format!(
                            "{date_format} spells dates, and category {not_date} in {} isn't one written as YYYY-MM-DD",
                            chart.source()
                        ),
                        format_origin,
                        "charts",
                    ));
                }
                Some(format_origin)
            } else {
                if let Some((PropertyValue::DateStep(_), step_origin)) =
                    effective("category_axis.step")
                {
                    return Err(LoadError::new(
                        "a step is for a date axis; give category_axis a date format",
                        step_origin,
                        "charts",
                    ));
                }
                None
            };
        if let (
            Some((PropertyValue::Number(sec_min), _)),
            Some((PropertyValue::Number(sec_max), sec_origin)),
        ) = (
            effective("secondary_axis.min"),
            effective("secondary_axis.max"),
        ) {
            if sec_min >= sec_max {
                return Err(LoadError::new(
                    format!("secondary_axis.max, {sec_max}, must be more than its min, {sec_min}"),
                    sec_origin,
                    "charts",
                ));
            }
        }
        if let Some(chart_marker) = chart
            .properties
            .origins
            .keys()
            .find(|k| k.starts_with("markers."))
        {
            if chart.family() != "line"
                && chart
                    .series_options
                    .values()
                    .all(|opt| opt.series_type.as_deref() != Some("line"))
            {
                return Err(LoadError::new(
                    format!(
                        "markers sit on a line's points, and a {} draws no line; give a series type: line",
                        chart.chart_type
                    ),
                    chart.properties.origins[chart_marker].clone(),
                    "charts",
                ));
            }
        }
        Self::validate_waterfall(chart, data_node, date_format_origin)?;
        Self::validate_series_options(chart)?;
        if chart.chart_type == "pie" && chart.series.len() > 1 {
            return Err(data_node.error(
                format!(
                    "a pie draws one series, and {} has {}; use series_in to turn it, or a doughnut for a ring per series",
                    chart.source(),
                    chart.series.len()
                ),
                None,
            ));
        }
        Ok(())
    }

    fn validate_waterfall(
        chart: &Chart,
        data_node: &Node,
        date_format: Option<Origin>,
    ) -> Result<(), LoadError> {
        if chart.chart_type != "waterfall" {
            if let Some(totals_origin) = chart.origins.get("totals") {
                return Err(LoadError::new(
                    "totals are a waterfall's; a stack's total is a series with type: total",
                    totals_origin.clone(),
                    "charts",
                ));
            }
            return Ok(());
        }
        if chart.series.len() != 1 {
            return Err(data_node.error(
                format!(
                    "a waterfall draws one series, and {} has {}",
                    chart.source(),
                    chart.series.len()
                ),
                None,
            ));
        }
        if let Some(typed) = chart
            .series_options
            .values()
            .find(|opt| opt.series_type.is_some())
        {
            return Err(LoadError::new(
                "a waterfall draws its one series as steps and totals, so it takes no type",
                typed.origins["type"].clone(),
                "charts",
            ));
        }
        if let Some(df_origin) = date_format {
            return Err(LoadError::new(
                "a waterfall's categories are its steps, not a time line, so its axis takes no date format",
                df_origin,
                "charts",
            ));
        }
        if let Some(unknown) = chart
            .totals
            .iter()
            .find(|t| !chart.categories.iter().any(|c| c == *t))
        {
            return Err(LoadError::new(
                format!(
                    "no category {unknown} in {}; its categories are {}",
                    chart.source(),
                    chart.categories.join(", ")
                ),
                chart.origins["totals"].clone(),
                "charts",
            ));
        }
        Ok(())
    }

    fn read_series_options(&self, node: &Node) -> Result<ChartSeriesOptions, LoadError> {
        let mut map = node.as_map()?;
        let mut options = ChartSeriesOptions::default();
        if let Some(t) = map.take("type") {
            options.series_type = Some(t.as_choice(&["line", "total"])?);
            options.origins.insert("type".to_string(), t.origin());
        }
        if let Some(axis) = map.take("axis") {
            options.axis = Some(axis.as_choice(&["secondary"])?);
            options.origins.insert("axis".to_string(), axis.origin());
        }
        if let Some(dash) = map.take("dash") {
            options.dash = Some(dash.as_choice(&["solid", "dash", "dot"])?);
            options.origins.insert("dash".to_string(), dash.origin());
        }
        if let Some(outline) = map.take("outline") {
            options.outline = Some(self.read_stroke(&outline)?);
            options
                .origins
                .insert("outline".to_string(), outline.origin());
        }
        if let Some(labels) = map.take("data_labels") {
            self.read_labels(
                &labels,
                &mut options.data_labels,
                &self.styles.formats,
                &mut |key, val| {
                    options
                        .origins
                        .insert(format!("data_labels.{key}"), val.origin());
                },
            )?;
        }
        if let Some(markers) = map.take("markers") {
            self.read_markers(&markers, &mut options.markers, &mut |key, val| {
                options
                    .origins
                    .insert(format!("markers.{key}"), val.origin());
            })?;
        }
        if let Some(points) = map.take("points") {
            for (category, value) in points.as_map()?.entries() {
                let mut point = value.as_map()?;
                let mut target = ChartPoint::default();
                let prefix = format!("points.{category}.");
                options.origins.insert(prefix.clone(), value.origin());
                if let Some(color) = point.take("color") {
                    target.color = Some(self.read_color(&color, true)?);
                    options
                        .origins
                        .insert(format!("{prefix}color"), color.origin());
                }
                if let Some(point_outline) = point.take("outline") {
                    target.outline = Some(self.read_stroke(&point_outline)?);
                    options
                        .origins
                        .insert(format!("{prefix}outline"), point_outline.origin());
                }
                if let Some(point_markers) = point.take("markers") {
                    self.read_markers(&point_markers, &mut target.markers, &mut |key, n| {
                        options
                            .origins
                            .insert(format!("{prefix}markers.{key}"), n.origin());
                    })?;
                }
                if let Some(point_labels) = point.take("data_labels") {
                    self.read_labels(
                        &point_labels,
                        &mut target.data_labels,
                        &self.styles.formats,
                        &mut |key, n| {
                            options
                                .origins
                                .insert(format!("{prefix}data_labels.{key}"), n.origin());
                        },
                    )?;
                }
                point.done()?;
                if !options
                    .origins
                    .keys()
                    .any(|k| k.starts_with(&prefix) && k != &prefix)
                {
                    return Err(value.error(
                        "a point takes a color, an outline, markers, data_labels, or several",
                        None,
                    ));
                }
                options.points.insert(category, target);
            }
        }
        map.done()?;
        Ok(options)
    }

    fn validate_series_options(chart: &Chart) -> Result<(), LoadError> {
        if !chart.series_options.is_empty() && chart.family() == "pie" {
            return Err(LoadError::new(
                "a pie's series take nothing of their own; series_colors colors its slices",
                chart.origins["series"].clone(),
                "charts",
            ));
        }
        for (name, options) in &chart.series_options {
            let error = |key: &str, problem: String| {
                let origin = options
                    .origins
                    .get(key)
                    .unwrap_or_else(|| &chart.origins[&format!("series.{name}")])
                    .clone();
                LoadError::new(problem, origin, "charts")
            };

            if chart.series.iter().all(|s| s.name != *name) {
                let names: Vec<&str> = chart.series.iter().map(|s| s.name.as_str()).collect();
                return Err(error(
                    "",
                    format!(
                        "no series {name} in {}; its series are {}",
                        chart.source(),
                        names.join(", ")
                    ),
                ));
            }
            if options.series_type.as_deref() == Some("line") {
                let problem = if chart.family() == "line" {
                    Some("a line chart's series are lines already")
                } else if chart.family() == "bar" {
                    Some("a line runs along the categories, which run down a bar chart; make it a column chart")
                } else if chart.grouping() == "percent_stacked" && options.axis.is_none() {
                    Some("a percent stacked chart's value axis shows shares; put the line on axis: secondary")
                } else {
                    None
                };
                if let Some(p) = problem {
                    return Err(error("type", p.to_string()));
                }
            }
            if options.series_type.as_deref() == Some("total") {
                if chart.grouping() != "stacked" || chart.family() == "line" {
                    return Err(error(
                        "type",
                        "a total sits on a stack of columns or bars; make the chart a stacked_column or stacked_bar"
                            .to_string(),
                    ));
                }
                if options.data_labels.position.is_some() {
                    return Err(error(
                        "data_labels.position",
                        "a total's labels sit past the end of its stack, so it takes no position"
                            .to_string(),
                    ));
                }
            }
            let drawn = options
                .series_type
                .as_deref()
                .unwrap_or_else(|| chart.family());
            for (category, point) in &options.points {
                let key = format!("points.{category}.");
                let label_key = |label: &str| {
                    let full = format!("{key}data_labels.{label}");
                    options.origins.contains_key(&full).then_some(full)
                };
                if drawn == "total" {
                    if let Some(unlabelled) = options.origins.keys().find(|orig| {
                        orig.starts_with(&key)
                            && *orig != &key
                            && !orig.starts_with(&format!("{key}data_labels."))
                    }) {
                        return Err(error(
                            unlabelled,
                            format!(
                                "a total's points take only data_labels, and {name} is drawn as a total"
                            ),
                        ));
                    }
                    if let Some(total_pos) = label_key("position") {
                        return Err(error(
                            &total_pos,
                            "a total's labels sit past the end of its stack, so it takes no position"
                                .to_string(),
                        ));
                    }
                }
                if point.data_labels.show.as_deref() == Some("percent") {
                    return Err(error(
                        label_key("show").as_deref().unwrap_or(&key),
                        "show: percent is for pie and doughnut charts; a point shows value or none"
                            .to_string(),
                    ));
                }
                if drawn != "total" {
                    if let Some(point_position) = point.data_labels.position.as_deref() {
                        let group = if drawn == "line" {
                            "line"
                        } else {
                            Chart::label_position_group(&chart.chart_type)
                        };
                        let allowed = Chart::label_positions(group);
                        if !allowed.contains(&point_position) {
                            let msg = if drawn == "line" {
                                format!(
                                    "a line places labels {}, not {point_position}",
                                    Self::join_choices(Chart::label_positions("line"))
                                )
                            } else {
                                format!(
                                    "a {} places labels {}, not {point_position}",
                                    chart.chart_type,
                                    Self::join_choices(allowed)
                                )
                            };
                            return Err(error(label_key("position").as_deref().unwrap_or(&key), msg));
                        }
                    }
                }
                if drawn == "line" && point.color.as_ref().is_some_and(|c| c.is_none()) {
                    return Err(error(
                        &format!("{key}color"),
                        format!("color: none is for a column or bar, and {name} is drawn as a {drawn}"),
                    ));
                }
                if drawn == "line" && point.outline.is_some() {
                    return Err(error(
                        &format!("{key}outline"),
                        format!(
                            "an outline is for a column or bar, and {name} is drawn as a line; a line takes a dash"
                        ),
                    ));
                }
                if drawn != "line" {
                    if let Some(point_marker) = options
                        .origins
                        .keys()
                        .find(|orig| orig.starts_with(&format!("{key}markers.")))
                    {
                        return Err(error(
                            point_marker,
                            format!(
                                "a point's markers sit on a line, and {name} is drawn as a {drawn}"
                            ),
                        ));
                    }
                }
                if !chart.categories.iter().any(|c| c == category) {
                    return Err(error(
                        &key,
                        format!(
                            "no category {category} in {}; its categories are {}",
                            chart.source(),
                            chart.categories.join(", ")
                        ),
                    ));
                }
            }
            if options.axis.is_some() && drawn != "line" {
                return Err(error(
                    "axis",
                    if options.series_type.as_deref() == Some("total") {
                        "a total sits on its stack, so it takes no axis".to_string()
                    } else {
                        format!("only a line takes the secondary axis; give {name} type: line")
                    },
                ));
            }
            if let Some(marker_key) = options.origins.keys().find(|k| k.starts_with("markers.")) {
                if drawn != "line" {
                    return Err(error(
                        marker_key,
                        if drawn == "total" {
                            format!(
                                "markers sit on a line's points, and {name} is a total; a total draws only its labels"
                            )
                        } else {
                            format!(
                                "markers sit on a line's points, and {name} is drawn as {drawn}s; give it type: line"
                            )
                        },
                    ));
                }
            }
            if options.outline.is_some() && (drawn == "line" || drawn == "total") {
                return Err(error(
                    "outline",
                    if drawn == "total" {
                        format!(
                            "an outline is for a column or bar, and {name} is a total; a total draws only its labels"
                        )
                    } else {
                        format!(
                            "an outline is for a column or bar, and {name} is drawn as a line; a line takes a dash"
                        )
                    },
                ));
            }
            if options.dash.is_some() && drawn != "line" {
                return Err(error(
                    "dash",
                    if drawn == "total" {
                        format!(
                            "a dash is for a line, and {name} is a total; a total draws only its labels"
                        )
                    } else {
                        format!(
                            "a dash is for a line, and {name} is drawn as {drawn}s; give it type: line"
                        )
                    },
                ));
            }
            if options.data_labels.show.as_deref() == Some("percent") {
                return Err(error(
                    "data_labels.show",
                    "show: percent is for pie and doughnut charts; a series shows value or none"
                        .to_string(),
                ));
            }
            if let Some(pos) = options.data_labels.position.as_deref() {
                if drawn == "line" && !Chart::label_positions("line").contains(&pos) {
                    return Err(error(
                        "data_labels.position",
                        format!(
                            "a line places labels {}, not {pos}",
                            Self::join_choices(Chart::label_positions("line"))
                        ),
                    ));
                }
                if drawn != "line" {
                    let allowed =
                        Chart::label_positions(Chart::label_position_group(&chart.chart_type));
                    if !allowed.contains(&pos) {
                        return Err(error(
                            "data_labels.position",
                            format!(
                                "a {} places labels {}, not {pos}",
                                chart.chart_type,
                                Self::join_choices(allowed)
                            ),
                        ));
                    }
                }
            }
        }
        if !chart.series.is_empty()
            && chart.series.iter().all(|s| {
                chart
                    .series_options
                    .get(&s.name)
                    .and_then(|o| o.axis.as_ref())
                    .is_some()
            })
        {
            return Err(LoadError::new(
                "every series is on the secondary axis; leave one on the value axis",
                chart.series_options.values().last().unwrap().origins["axis"].clone(),
                "charts",
            ));
        }
        Ok(())
    }

    fn join_choices(choices: &[&str]) -> String {
        if choices.len() == 1 {
            choices[0].to_string()
        } else {
            format!(
                "{}, or {}",
                choices[..choices.len() - 1].join(", "),
                choices[choices.len() - 1]
            )
        }
    }

    fn read_chart_data(
        file: &SourceFile,
        series_in: &str,
    ) -> Result<(Vec<String>, Vec<ChartSeries>), LoadError> {
        let error = |line: usize, problem: &str| {
            LoadError::new(problem, Origin::new(&file.display, line, 1), "charts")
        };
        let text = file.read_text("charts")?;
        let rows = csv::parse(&text, error)?;
        if rows.len() < 2 || rows[0].fields.len() < 2 {
            return Err(error(
                1,
                "a chart's CSV needs a header and a row, and a name column and a value column",
            ));
        }
        let header = &rows[0].fields;
        for row in rows.iter().skip(1) {
            if row.fields.len() != header.len() {
                return Err(error(
                    row.line,
                    &format!(
                        "the row has {} cells and the header {}",
                        row.fields.len(),
                        header.len()
                    ),
                ));
            }
        }

        let names: Vec<String> = rows.iter().skip(1).map(|r| r.fields[0].clone()).collect();
        let columns: Vec<String> = header.iter().skip(1).cloned().collect();
        let mut values = vec![vec![None; columns.len()]; names.len()];
        for r in 0..names.len() {
            for c in 0..columns.len() {
                let cell = &rows[r + 1].fields[c + 1];
                if cell.is_empty() {
                    continue;
                }
                let Some(val) = PlainNumber::try_parse(cell) else {
                    return Err(error(
                        rows[r + 1].line,
                        &format!(
                            "{cell}, for {} in {}, isn't a plain number: write it without separators or symbols, and let a format spell it",
                            names[r], columns[c]
                        ),
                    ));
                };
                values[r][c] = Some(val);
            }
        }

        if series_in == "rows" {
            let series = names
                .into_iter()
                .enumerate()
                .map(|(r, name)| ChartSeries {
                    name,
                    values: values[r].clone(),
                })
                .collect();
            Ok((columns, series))
        } else {
            let series = columns
                .into_iter()
                .enumerate()
                .map(|(c, name)| ChartSeries {
                    name,
                    values: (0..names.len()).map(|r| values[r][c]).collect(),
                })
                .collect();
            Ok((names, series))
        }
    }

    #[allow(clippy::type_complexity)]
    fn read_chart_lines(
        &self,
        node: &Node,
        series_in: &str,
    ) -> Result<
        (
            String,
            Vec<String>,
            Vec<String>,
            Vec<String>,
            Vec<ChartSeries>,
        ),
        LoadError,
    > {
        let mut map = node.with_topic("books").as_map()?;
        let book_node = map.require("book")?;
        let book_id = book_node.as_string()?;
        let book = self
            .find_book(&book_id)
            .ok_or_else(|| book_node.error(self.unknown_book(&book_id), None))?;
        let columns_node = map.take("columns");
        let entries = map.require("series")?.as_list()?;
        map.done()?;

        let lines = match self.book_lines(book) {
            Ok(l) => l,
            Err(problem) => return Err(book_node.error(problem, None)),
        };

        let is_git = self.files.git_tree().is_some();
        let mut picked: Vec<(BookLine, String)> = Vec::new();
        for entry in entries {
            let mut series_map = entry.as_map()?;
            let line_node = series_map.require("line")?;
            let label = match series_map.take("label") {
                Some(n) => Some(n.as_string()?),
                None => None,
            };
            series_map.done()?;
            let line_name = line_node.as_string()?;
            let line = match lines.get(&line_name) {
                Some(l) => l.clone(),
                None => {
                    if !is_git {
                        return Err(line_node.error(
                            format!(
                                "no line {line_name} in book {}; name it as libreta --lines lists it, from the book's folder",
                                book.id
                            ),
                            None,
                        ));
                    }
                    BookLine {
                        name: line_name.clone(),
                        label: line_name,
                        units: None,
                        columns: Vec::new(),
                        exact: Vec::new(),
                        display: Vec::new(),
                    }
                }
            };
            let name = label.unwrap_or_else(|| line.label.clone());
            if picked.iter().any(|(_, other)| other == &name) {
                return Err(
                    entry.error(format!("two series are called {name}; give one a label"), None)
                );
            }
            picked.push((line, name));
        }
        if picked.is_empty() {
            return Err(node.error("a chart from a book needs a line in series", None));
        }

        let mut columns: Vec<(String, String, Node)> = Vec::new();
        if let Some(cols_node) = &columns_node {
            for entry in cols_node.as_list()? {
                let mut col_node = entry.clone();
                let mut label: Option<String> = None;
                if entry.is_map() {
                    let mut col_map = entry.as_map()?;
                    col_node = col_map.require("column")?;
                    label = Some(col_map.require("label")?.as_string()?);
                    col_map.done()?;
                }
                let name = col_node.as_string()?;
                let effective_label = label.unwrap_or_else(|| name.clone());
                if columns
                    .iter()
                    .any(|(_, other_label, _)| other_label == &effective_label)
                {
                    return Err(entry.error(
                        format!("two columns are called {effective_label}; give one a label"),
                        None,
                    ));
                }
                columns.push((name, effective_label, entry));
            }
        } else {
            let first = picked
                .iter()
                .find(|(l, _)| !l.columns.is_empty())
                .map(|(l, _)| l)
                .unwrap_or(&picked[0].0);
            for col_name in &first.columns {
                columns.push((col_name.clone(), col_name.clone(), node.clone()));
            }
        }

        let mut values: Vec<Vec<Option<f64>>> = Vec::with_capacity(picked.len());
        for (line, _) in &picked {
            let mut row = Vec::with_capacity(columns.len());
            for (name, _, col_node) in &columns {
                let col_idx = line.columns.iter().position(|c| c == name);
                if col_idx.is_none() && !is_git {
                    return Err(col_node.error(Self::no_column(line, name), None));
                }
                let val = col_idx
                    .and_then(|idx| line.exact.get(idx))
                    .and_then(|v| v.as_deref())
                    .and_then(PlainNumber::try_parse);
                row.push(val);
            }
            values.push(row);
        }

        let names: Vec<String> = picked.iter().map(|(_, n)| n.clone()).collect();
        let labels: Vec<String> = columns.iter().map(|(_, l, _)| l.clone()).collect();
        let series = if series_in == "columns" {
            labels
                .iter()
                .enumerate()
                .map(|(c, label)| ChartSeries {
                    name: label.clone(),
                    values: values.iter().map(|row| row[c]).collect(),
                })
                .collect()
        } else {
            names
                .iter()
                .enumerate()
                .map(|(r, name)| ChartSeries {
                    name: name.clone(),
                    values: values[r].clone(),
                })
                .collect()
        };

        let line_names = picked.into_iter().map(|(l, _)| l.name).collect();
        let col_names = columns.into_iter().map(|(n, _, _)| n).collect();
        let categories = if series_in == "columns" {
            names
        } else {
            labels
        };
        Ok((book.id.clone(), line_names, col_names, categories, series))
    }

    fn read_labels(
        &self,
        node: &Node,
        target: &mut ChartLabels,
        formats: &IndexMap<String, NumberFormat>,
        set: &mut dyn FnMut(&str, &Node),
    ) -> Result<(), LoadError> {
        let mut labels = node.as_map()?;
        if let Some(show) = labels.take("show") {
            target.show = Some(show.as_choice(&["value", "percent", "none"])?);
            set("show", &show);
        }
        if let Some(format) = labels.take("format") {
            target.format = Some(Self::number_format_name(&format, formats, false)?);
            set("format", &format);
        }
        if let Some(position) = labels.take("position") {
            target.position = Some(position.as_choice(&ALL_LABEL_POSITIONS)?);
            set("position", &position);
        }
        if let Some(color) = labels.take("color") {
            target.color = Some(self.read_color(&color, false)?);
            set("color", &color);
        }
        if let Some(bold) = labels.take("bold") {
            target.bold = Some(bold.as_boolean()?);
            set("bold", &bold);
        }
        labels.done()?;
        Ok(())
    }

    fn read_markers(
        &self,
        node: &Node,
        target: &mut ChartMarkers,
        set: &mut dyn FnMut(&str, &Node),
    ) -> Result<(), LoadError> {
        let mut markers = node.as_map()?;
        if let Some(shape) = markers.take("shape") {
            target.shape = Some(shape.as_choice(&Element::MARKER_SHAPES)?);
            set("shape", &shape);
        }
        if let Some(size) = markers.take("size") {
            let value = size.as_number()?;
            if !(2.0..=72.0).contains(&value) || value != value.floor() {
                return Err(size.error(
                    "a marker's size is a whole number of points, from 2 to 72, as in PowerPoint",
                    None,
                ));
            }
            target.size = Some(value);
            set("size", &size);
        }
        if let Some(fill) = markers.take("fill") {
            target.fill = Some(self.read_color(&fill, false)?);
            set("fill", &fill);
        }
        markers.done()?;
        Ok(())
    }

    fn read_value_axis(
        node: &Node,
        name: &str,
        target: &mut ChartValueAxis,
        formats: &IndexMap<String, NumberFormat>,
        set: &mut dyn FnMut(&str, &Node),
    ) -> Result<(), LoadError> {
        let mut axis = node.as_map()?;
        if let Some(visible) = axis.take("visible") {
            target.visible = Some(visible.as_boolean()?);
            set(&format!("{name}.visible"), &visible);
        }
        if let Some(min) = axis.take("min") {
            target.min = Some(min.as_number()?);
            set(&format!("{name}.min"), &min);
        }
        if let Some(max) = axis.take("max") {
            target.max = Some(max.as_number()?);
            set(&format!("{name}.max"), &max);
        }
        if let Some(step) = axis.take("step") {
            let value = step.as_number()?;
            if value <= 0.0 {
                return Err(step.error(
                    "a value axis's step is the distance between its ticks, more than 0",
                    None,
                ));
            }
            target.step = Some(value);
            set(&format!("{name}.step"), &step);
        }
        if let Some(format_node) = axis.take("format") {
            target.format = Some(Self::number_format_name(&format_node, formats, false)?);
            set(&format!("{name}.format"), &format_node);
        }
        if let Some(gridlines) = axis.take("gridlines") {
            if name != "value_axis" {
                return Err(gridlines.error(
                    "gridlines follow the value axis's ticks; the secondary axis takes none",
                    None,
                ));
            }
            target.gridlines = Some(gridlines.as_boolean()?);
            set(&format!("{name}.gridlines"), &gridlines);
        }
        if let Some(reverse) = axis.take("reverse") {
            target.reverse = Some(reverse.as_boolean()?);
            set(&format!("{name}.reverse"), &reverse);
        }
        axis.done()?;
        Ok(())
    }

    fn number_format_name(
        node: &Node,
        formats: &IndexMap<String, NumberFormat>,
        date: bool,
    ) -> Result<String, LoadError> {
        let name = node.as_string()?;
        let Some(format) = formats.get(&name) else {
            return Err(node.error(
                if formats.is_empty() {
                    format!("unknown format {name}; the theme has none")
                } else {
                    let names: Vec<&str> = formats.keys().map(String::as_str).collect();
                    format!(
                        "unknown format {name}; the theme's formats are {}",
                        names.join(", ")
                    )
                },
                None,
            ));
        };
        if format.date.is_some() != date {
            return Err(node.error(
                if date {
                    format!("{name} spells numbers; a category axis takes a date format")
                } else {
                    format!("{name} spells dates; only a category axis takes a date format")
                },
                None,
            ));
        }
        Ok(name)
    }

    pub(crate) fn read_chart_properties(
        &self,
        map: &mut MapNode,
        target: &mut ChartProperties,
        formats: &IndexMap<String, NumberFormat>,
    ) -> Result<(), LoadError> {
        if let Some(title) = map.take("title") {
            target.title = Some(title.as_string()?);
            target.origins.insert("title".to_string(), title.origin());
        }
        if let Some(legend) = map.take("legend") {
            target.legend =
                Some(legend.as_choice(&["bottom", "top", "left", "right", "none"])?);
            target.origins.insert("legend".to_string(), legend.origin());
        }
        if let Some(labels_node) = map.take("data_labels") {
            let mut labels = ChartLabels::default();
            let mut origins = Vec::new();
            self.read_labels(&labels_node, &mut labels, formats, &mut |key, node| {
                origins.push((format!("data_labels.{key}"), node.origin()));
            })?;
            target.data_labels = labels;
            for (k, o) in origins {
                target.origins.insert(k, o);
            }
        }
        if let Some(value_node) = map.take("value_axis") {
            let mut axis = ChartValueAxis::default();
            let mut origins = Vec::new();
            Self::read_value_axis(&value_node, "value_axis", &mut axis, formats, &mut |key, node| {
                origins.push((key.to_string(), node.origin()));
            })?;
            target.value_axis = axis;
            for (k, o) in origins {
                target.origins.insert(k, o);
            }
        }
        if let Some(secondary_node) = map.take("secondary_axis") {
            let mut axis = ChartValueAxis::default();
            let mut origins = Vec::new();
            Self::read_value_axis(
                &secondary_node,
                "secondary_axis",
                &mut axis,
                formats,
                &mut |key, node| {
                    origins.push((key.to_string(), node.origin()));
                },
            )?;
            target.secondary_axis = axis;
            for (k, o) in origins {
                target.origins.insert(k, o);
            }
        }
        if let Some(category_node) = map.take("category_axis") {
            let mut cat = ChartCategoryAxis::default();
            let mut axis = category_node.as_map()?;
            if let Some(visible) = axis.take("visible") {
                cat.visible = Some(visible.as_boolean()?);
                target
                    .origins
                    .insert("category_axis.visible".to_string(), visible.origin());
            }
            if let Some(labels) = axis.take("labels") {
                cat.labels = Some(labels.as_boolean()?);
                target
                    .origins
                    .insert("category_axis.labels".to_string(), labels.origin());
            }
            if let Some(format) = axis.take("format") {
                cat.format = Some(Self::number_format_name(&format, formats, true)?);
                target
                    .origins
                    .insert("category_axis.format".to_string(), format.origin());
            }
            if let Some(step) = axis.take("step") {
                static STEP_RE: OnceLock<Regex> = OnceLock::new();
                let re = STEP_RE.get_or_init(|| {
                    Regex::new(r"^([1-9][0-9]{0,8}) (day|month|year)s?$").expect("valid regex")
                });
                let step_str = step.as_string()?;
                let Some(caps) = re.captures(&step_str) else {
                    return Err(step.error(
                        "a category axis's step is a time, such as 7 days, 1 month, or 2 years",
                        None,
                    ));
                };
                let count = caps[1].parse::<i32>().map_err(|_| {
                    step.error(
                        "a category axis's step is a time, such as 7 days, 1 month, or 2 years",
                        None,
                    )
                })?;
                cat.step = Some(DateStep {
                    count,
                    unit: format!("{}s", &caps[2]),
                });
                target
                    .origins
                    .insert("category_axis.step".to_string(), step.origin());
            }
            if let Some(stroke_node) = axis.take("stroke") {
                let mut stroke = stroke_node.as_map()?;
                if let Some(color) = stroke.take("color") {
                    cat.stroke.color = Some(self.read_color(&color, false)?);
                    target
                        .origins
                        .insert("category_axis.stroke.color".to_string(), color.origin());
                }
                if let Some(width) = stroke.take("width") {
                    let points = width.as_number()?;
                    if points <= 0.0 {
                        return Err(width.error(
                            "an axis's width is more than 0 points; hide the axis with visible: false",
                            None,
                        ));
                    }
                    cat.stroke.width = Some(points);
                    target
                        .origins
                        .insert("category_axis.stroke.width".to_string(), width.origin());
                }
                stroke.done()?;
            }
            axis.done()?;
            target.category_axis = cat;
        }
        if let Some(colors) = map.take("series_colors") {
            let entries = colors.as_list()?;
            if entries.is_empty() {
                return Err(
                    colors.error("series_colors needs at least one color", Some("colors"))
                );
            }
            let mut list = Vec::with_capacity(entries.len());
            for entry in entries {
                list.push(self.read_color(&entry, true)?);
            }
            target.series_colors = Some(list);
            target
                .origins
                .insert("series_colors".to_string(), colors.origin());
        }
        if let Some(gap) = map.take("gap_width") {
            let val = gap.as_number()?;
            if !(0.0..=500.0).contains(&val) {
                return Err(gap.error("gap_width is a percent of a bar's width, from 0 to 500", None));
            }
            target.gap_width = Some(val);
            target
                .origins
                .insert("gap_width".to_string(), gap.origin());
        }
        if let Some(overlap) = map.take("overlap") {
            let val = overlap.as_number()?;
            if !(-100.0..=100.0).contains(&val) {
                return Err(
                    overlap.error("overlap is a percent of a bar's width, from -100 to 100", None)
                );
            }
            target.overlap = Some(val);
            target
                .origins
                .insert("overlap".to_string(), overlap.origin());
        }
        if let Some(angle) = map.take("first_slice_angle") {
            let val = angle.as_number()?;
            if !(0.0..=360.0).contains(&val) || val != val.floor() {
                return Err(angle.error(
                    "first_slice_angle is whole degrees clockwise from twelve o'clock, from 0 to 360",
                    None,
                ));
            }
            target.first_slice_angle = Some(val);
            target
                .origins
                .insert("first_slice_angle".to_string(), angle.origin());
        }
        if let Some(connectors) = map.take("connector_lines") {
            target.connector_lines = Some(connectors.as_boolean()?);
            target
                .origins
                .insert("connector_lines".to_string(), connectors.origin());
        }
        if let Some(plot_node) = map.take("plot") {
            let mut plot = plot_node.as_map()?;
            if let Some(insets) = plot.take("insets") {
                target.plot_insets =
                    Some(insets.as_numbers(4, "[left, top, right, bottom] in points")?);
                target
                    .origins
                    .insert("plot.insets".to_string(), insets.origin());
            }
            plot.done()?;
        }
        if let Some(markers_node) = map.take("markers") {
            let mut markers = ChartMarkers::default();
            let mut origins = Vec::new();
            self.read_markers(&markers_node, &mut markers, &mut |key, node| {
                origins.push((format!("markers.{key}"), node.origin()));
            })?;
            target.markers = markers;
            for (k, o) in origins {
                target.origins.insert(k, o);
            }
        }
        if let Some(text_node) = map.take("text") {
            let mut text = text_node.as_map()?;
            if let Some(font) = text.take("font") {
                target.text.font = Some(font.as_string()?);
                target.origins.insert("text.font".to_string(), font.origin());
            }
            if let Some(size) = text.take("size") {
                target.text.size = Some(Self::positive(&size)?);
                target.origins.insert("text.size".to_string(), size.origin());
            }
            if let Some(color) = text.take("color") {
                target.text.color = Some(self.read_color(&color, false)?);
                target
                    .origins
                    .insert("text.color".to_string(), color.origin());
            }
            text.done()?;
        }
        Ok(())
    }
}
