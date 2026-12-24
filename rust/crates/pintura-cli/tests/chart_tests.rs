mod common;

use common::DeckFixture;
use pintura_cli::Checks;
use pintura_model::{DateStep, Origin};
use pintura_scene::{
    ChartPayload, DateAxisPayload, LabelsPayload, MarkersPayload, PayloadBuilder, Resolved, SceneItem, StrokePayload,
};

fn payload(deck: &DeckFixture) -> ChartPayload {
    PayloadBuilder::build(&deck.load(), 1, |path, _| path.to_string(), None)
        .slides
        .remove(0)
        .items
        .unwrap()
        .into_iter()
        .find(|item| item.id == "chart")
        .unwrap()
        .chart
        .unwrap()
}

fn origin<'a>(item: &'a SceneItem, key: &str) -> &'a Origin {
    item.properties[key].origin.as_ref().unwrap()
}

fn stroke(color: &str, width: f64, dash: &str) -> StrokePayload {
    StrokePayload { color: color.to_string(), width, dash: dash.to_string() }
}

fn markers(shape: &str, size: f64, fill: Option<&str>) -> MarkersPayload {
    MarkersPayload { shape: shape.to_string(), size, fill: fill.map(str::to_string) }
}

fn labels(show: &str, position: &str, color: Option<&str>, bold: bool) -> LabelsPayload {
    LabelsPayload {
        show: show.to_string(),
        position: position.to_string(),
        format: None,
        color: color.map(str::to_string),
        bold,
    }
}

fn with_formats(formats: &str) -> String {
    DeckFixture::STYLES.replace("formats:\n", &format!("formats:\n{formats}"))
}

fn consistency(deck: &DeckFixture) -> Vec<String> {
    Checks::consistency(&deck.load()).into_iter().map(|finding| finding.message).collect()
}

#[test]
fn keys_layer_from_the_base_through_the_style_to_the_chart_and_maps_merge_key_by_key() {
    let deck = DeckFixture::new();
    deck.chart("type: stacked_column\nstyle: minimal\ndata: revenue.csv\ndata_labels: { format: billions }");

    let item = deck.item("chart", "chart");

    assert_eq!(item.properties["data_labels.show"].value, "value".into());
    assert_eq!(
        origin(&item, "data_labels.show").to_string(),
        "theme/styles.yaml:37 charts.minimal.data_labels.show"
    );
    assert_eq!(origin(&item, "data_labels.format").file, "deck/charts/revenue.yaml");
    assert_eq!(item.properties["value_axis.visible"].value, false.into());
    assert_eq!(origin(&item, "value_axis.gridlines").line, 31);
    assert_eq!(item.properties["legend"].value, "bottom".into());
}

#[test]
fn chart_text_falls_back_to_the_base_text_and_what_nothing_sets_is_powerpoints_default() {
    let deck = DeckFixture::new();
    deck.chart("type: clustered_column\ndata: revenue.csv\ndata_labels: { show: value }");

    let item = deck.item("chart", "chart");

    assert_eq!(item.properties["text.font"].value, "body".into());
    assert_eq!(origin(&item, "text.font").file, "theme/styles.yaml");
    assert_eq!(item.properties["text.size"].value, 11.0.into());
    assert_eq!(item.properties["data_labels.position"], Resolved::new("outside", None));
    assert_eq!(item.properties["gap_width"], Resolved::new(150.0, None));
    assert_eq!(item.properties["overlap"], Resolved::new(0.0, None));
}

#[test]
fn a_stacked_chart_overlaps_its_series_fully_and_a_pie_has_no_axes() {
    let deck = DeckFixture::new();
    deck.chart("type: stacked_bar\ndata: revenue.csv\noverlap: 20");
    deck.write("deck/charts/share.yaml", "type: pie\ndata: share.csv\nseries_in: columns");
    deck.write("deck/charts/share.csv", "segment,2025\nSpace,4086\nAI,3201");
    deck.write(
        "deck/slides/chart.yaml",
        r#"layout: content
elements:
  - id: chart
    chart: revenue
    frame: left
  - id: share
    chart: share
    frame: [490, 100, 430, 380]
"#,
    );

    let bar = deck.item("chart", "chart");
    let pie = deck.item("chart", "share");

    assert_eq!(bar.properties["overlap"], Resolved::new(100.0, None));
    assert!(!pie.properties.keys().any(|key| key.contains("axis") || key == "gap_width" || key == "overlap"));
    assert_eq!(pie.properties["first_slice_angle"], Resolved::new(0.0, None));
    assert!(!bar.properties.contains_key("first_slice_angle"));
}

#[test]
fn the_payload_carries_hex_colors_the_format_and_the_color_a_negative_takes() {
    let deck = DeckFixture::new();
    deck.chart(
        r##"type: clustered_column
data: revenue.csv
data_labels: { show: value, format: billions, color: light1 }
series_colors: [accent2 lighter 50, "#123456"]
"##,
    );

    let chart = payload(&deck);

    assert_eq!(chart.colors, [Some("#F6BE98".to_string()), Some("#123456".to_string())]);
    let labels = chart.series[0].labels.as_ref().unwrap();
    let format = labels.format.as_ref().unwrap();
    assert_eq!(format.scale, 0.001);
    assert_eq!(format.negative_color.as_deref(), Some("#C00000"));
    assert_eq!(labels.color.as_deref(), Some("#FFFFFF"));
    assert_eq!(chart.text.font, "Arial");
    assert!(chart.value_axis.unwrap().gridlines);
}

#[test]
fn a_date_format_on_the_category_axis_makes_a_time_line_of_iso_dates() {
    let deck = DeckFixture::new();
    deck.write("theme/styles.yaml", &with_formats("  day: { date: \"MMM-D-'YY\" }\n"));
    deck.chart_with_csv(
        r#"type: line
data: revenue.csv
category_axis: { format: day, step: 7 days }
value_axis: { step: 500 }
data_labels: { show: value, bold: true }
"#,
        "index,2026-01-02,2026-01-05\nS&P,100,101.5",
    );

    let chart = payload(&deck);
    let item = deck.item("chart", "chart");

    assert_eq!(
        chart.dates,
        Some(DateAxisPayload {
            pattern: "MMM-D-'YY".to_string(),
            step_count: Some(7),
            step_unit: Some("days".to_string()),
        })
    );
    assert_eq!(chart.value_axis.unwrap().step, 500.0);
    assert!(chart.series[0].labels.as_ref().unwrap().bold);
    assert_eq!(
        item.properties["category_axis.step"].value,
        DateStep { count: 7, unit: "days".to_string() }.into()
    );
}

#[test]
fn a_category_axis_can_hide_its_labels_and_keep_its_line() {
    let deck = DeckFixture::new();
    deck.chart("type: clustered_column\ndata: revenue.csv\ncategory_axis: { labels: false }");

    let chart = payload(&deck);
    let item = deck.item("chart", "chart");

    assert_eq!(chart.category_axis, Some(true));
    assert_eq!(chart.category_labels, Some(false));
    assert_eq!(item.properties["category_axis.labels"].value, false.into());
}

#[test]
fn a_category_axis_line_takes_its_stroke_from_the_chart_base_and_otherwise_shades_the_text() {
    let deck = DeckFixture::new();
    deck.write(
        "theme/styles.yaml",
        &DeckFixture::STYLES.replace(
            "  legend: bottom\n",
            "  legend: bottom\n  category_axis: { stroke: { color: dark1, width: 1.5 } }\n",
        ),
    );
    deck.chart("type: clustered_column\ndata: revenue.csv");
    let plain = DeckFixture::new();
    plain.chart("type: clustered_column\ndata: revenue.csv");

    let chart = payload(&deck);
    let item = deck.item("chart", "chart");
    let shaded = payload(&plain);

    assert_eq!(chart.axis_color, chart.text.color);
    assert_eq!(chart.axis_width, 1.5);
    assert_eq!(origin(&item, "category_axis.stroke.width").file, "theme/styles.yaml");
    assert_ne!(shaded.axis_color, shaded.text.color);
    assert_eq!(shaded.axis_width, 0.75);
}

#[test]
fn a_plots_insets_reach_the_page() {
    let deck = DeckFixture::new();
    deck.chart("type: line\ndata: revenue.csv\nplot: { insets: [0, 20, 0, 0] }");

    assert_eq!(payload(&deck).plot_insets, Some(vec![0.0, 20.0, 0.0, 0.0]));
}

#[test]
fn category_labels_show_by_default_as_in_powerpoint() {
    let deck = DeckFixture::new();
    deck.chart("type: clustered_column\ndata: revenue.csv");

    let item = deck.item("chart", "chart");

    assert_eq!(item.properties["category_axis.labels"], Resolved::new(true, None));
}

#[test]
fn a_series_draws_as_a_line_on_the_secondary_axis_or_as_a_total_with_labels_of_its_own() {
    let deck = DeckFixture::new();
    deck.chart_with_csv(
        r#"type: stacked_column
data: revenue.csv
data_labels: { show: value, position: center, color: light1, bold: true }
secondary_axis: { max: 1 }
series:
  Total: { type: total }
  Margin: { type: line, axis: secondary, data_labels: { format: billions } }
"#,
        "segment,2024,2025\nSpace,3796,4086\nAI,2620,3201\nTotal,6416,7287\nMargin,0.2,0.25",
    );

    let chart = payload(&deck);
    let item = deck.item("chart", "chart");

    let drawn: Vec<(&str, bool)> =
        chart.series.iter().map(|series| (series.series_type.as_str(), series.secondary)).collect();
    assert_eq!(drawn, [("column", false), ("column", false), ("total", false), ("line", true)]);
    assert_eq!(chart.series[0].labels, chart.series[1].labels);
    assert_eq!(chart.series[0].labels.as_ref().unwrap().position, "center");
    assert_eq!(chart.series[2].labels, Some(labels("value", "outside", None, true)));
    let margin = chart.series[3].labels.as_ref().unwrap();
    assert_eq!(margin.position, "above");
    assert_eq!(margin.color.as_deref(), Some("#FFFFFF"));
    assert_eq!(margin.format.as_ref().unwrap().scale, 0.001);
    assert_eq!(chart.secondary_axis.unwrap().max, 1.0);
    assert_eq!(item.properties["series.Total.data_labels.show"].origin, None);
    assert_eq!(origin(&item, "series.Margin.data_labels.color").line, 3);
    assert_eq!(origin(&item, "series.Margin.data_labels.format").line, 7);
}

#[test]
fn a_lines_dash_reaches_the_page_traced_to_its_line() {
    let deck = DeckFixture::new();
    deck.chart("type: clustered_column\ndata: revenue.csv\nseries:\n  AI: { type: line, dash: dash }");

    let chart = payload(&deck);
    let item = deck.item("chart", "chart");

    let dashes: Vec<Option<&str>> = chart.series.iter().map(|series| series.dash.as_deref()).collect();
    assert_eq!(dashes, [None, Some("dash")]);
    assert_eq!(item.properties["series.AI.dash"].value, "dash".into());
    assert_eq!(origin(&item, "series.AI.dash").line, 4);
}

#[test]
fn a_column_series_outline_reaches_the_page_in_the_text_color_unless_it_names_one() {
    let deck = DeckFixture::new();
    deck.chart(
        r#"type: stacked_column
data: revenue.csv
series:
  AI:
    outline: { dash: dash }
  Space:
    outline: { color: accent3, width: 1.5 }
"#,
    );

    let chart = payload(&deck);
    let item = deck.item("chart", "chart");

    assert_eq!(chart.series[0].outline, Some(stroke("#A5A5A5", 1.5, "solid")));
    assert_eq!(chart.series[1].outline, Some(stroke(&chart.text.color, 0.75, "dash")));
    assert_eq!(chart.series[1].outlines, None);
    assert_eq!(origin(&item, "series.AI.outline.dash").line, 5);
    assert_eq!(item.properties["series.AI.outline.width"].origin, None);
}

#[test]
fn a_points_outline_layers_over_its_series_and_a_point_in_none_draws_hollow() {
    let deck = DeckFixture::new();
    deck.chart(
        r#"type: clustered_column
data: revenue.csv
series:
  Space:
    points:
      "2025": { color: none, outline: { color: accent1, dash: dot } }
  AI:
    outline: { color: dark1, dash: dash }
    points:
      "2024": { outline: none }
      "2025": { outline: { width: 2 } }
"#,
    );

    let chart = payload(&deck);
    let item = deck.item("chart", "chart");

    assert_eq!(chart.series[0].colors, Some(vec![None, Some("none".to_string())]));
    assert_eq!(chart.series[0].outline, None);
    assert_eq!(chart.series[0].outlines, Some(vec![None, Some(stroke("#4472C4", 0.75, "dot"))]));
    assert_eq!(chart.series[1].outlines, Some(vec![None, Some(stroke("#000000", 2.0, "dash"))]));
    assert_eq!(item.properties["series.AI.points.2024.outline"].value, "none".into());
    assert_eq!(origin(&item, "series.AI.points.2025.outline.width").line, 11);
}

#[test]
fn the_secondary_axis_stays_off_until_a_line_is_on_it() {
    let deck = DeckFixture::new();
    deck.chart("type: clustered_column\ndata: revenue.csv\nsecondary_axis: { max: 1 }");

    assert_eq!(payload(&deck).secondary_axis, None);
    assert!(!deck.item("chart", "chart").properties.contains_key("secondary_axis.max"));
}

#[test]
fn a_column_or_bar_series_colors_single_points_by_category() {
    let deck = DeckFixture::new();
    deck.chart(
        r##"type: clustered_column
data: revenue.csv
series:
  AI:
    points:
      "2025": { color: "#C00000" }
"##,
    );

    let chart = payload(&deck);
    let item = deck.item("chart", "chart");

    assert_eq!(chart.series[0].colors, None);
    assert_eq!(chart.series[1].colors, Some(vec![None, Some("#C00000".to_string())]));
    assert_eq!(origin(&item, "series.AI.points.2025.color").line, 6);
}

#[test]
fn a_line_takes_the_charts_markers_and_a_series_its_own_over_them() {
    let deck = DeckFixture::new();
    deck.chart(
        r#"type: clustered_column
data: revenue.csv
markers: { shape: circle, size: 7 }
series:
  AI: { type: line, markers: { fill: light1 } }
"#,
    );

    let chart = payload(&deck);
    let item = deck.item("chart", "chart");

    assert_eq!(chart.series[0].markers, None);
    assert_eq!(chart.series[1].markers, Some(markers("circle", 7.0, Some("#FFFFFF"))));
    assert_eq!(origin(&item, "series.AI.markers.shape").line, 3);
    assert_eq!(origin(&item, "series.AI.markers.fill").line, 5);
}

#[test]
fn a_point_takes_data_labels_of_its_own_over_its_series_key_by_key() {
    let deck = DeckFixture::new();
    deck.chart(
        r#"type: clustered_column
data: revenue.csv
data_labels: { show: value, position: inside, color: light1 }
series:
  Space:
    points:
      "2024": { data_labels: { show: none } }
  AI:
    data_labels: { show: none }
    points:
      "2025": { data_labels: { show: value, bold: true } }
"#,
    );

    let chart = payload(&deck);
    let item = deck.item("chart", "chart");

    assert_eq!(chart.series[0].point_labels, Some(vec![Some(LabelsPayload::hidden()), None]));
    assert_eq!(chart.series[1].labels, None);
    assert_eq!(
        chart.series[1].point_labels,
        Some(vec![None, Some(labels("value", "inside", Some("#FFFFFF"), true))])
    );
    assert_eq!(origin(&item, "series.AI.points.2025.data_labels.bold").line, 11);
    assert_eq!(origin(&item, "series.AI.points.2025.data_labels.position").line, 3);
}

#[test]
fn a_point_showing_the_only_label_takes_its_series_default_position() {
    let deck = DeckFixture::new();
    deck.chart(
        r#"type: line
data: revenue.csv
series:
  AI: { points: { "2025": { data_labels: { show: value } } } }
"#,
    );

    let item = deck.item("chart", "chart");

    assert_eq!(
        item.properties["series.AI.points.2025.data_labels.position"],
        Resolved::new("above", None)
    );
}

#[test]
fn a_totals_point_takes_data_labels_alone() {
    let deck = DeckFixture::new();
    deck.chart(
        r#"type: stacked_column
data: revenue.csv
series:
  AI: { type: total, points: { "2024": { data_labels: { show: none } } } }
"#,
    );

    assert_eq!(payload(&deck).series[1].point_labels, Some(vec![Some(LabelsPayload::hidden()), None]));
}

#[test]
fn a_lines_point_takes_markers_of_its_own_over_the_series_and_its_color_outlines_them() {
    let deck = DeckFixture::new();
    deck.chart(
        r##"type: clustered_column
data: revenue.csv
series:
  Space: { type: line, points: { "2024": { markers: { shape: diamond } } } }
  AI:
    type: line
    markers: { shape: circle, size: 7 }
    points:
      "2024": { color: "#C00000" }
      "2025": { color: "#C00000", markers: { shape: square, size: 9, fill: light1 } }
"##,
    );

    let chart = payload(&deck);
    let item = deck.item("chart", "chart");

    assert_eq!(chart.series[0].markers, None);
    assert_eq!(chart.series[0].point_markers, Some(vec![Some(markers("diamond", 5.0, None)), None]));
    assert_eq!(chart.series[1].colors, Some(vec![Some("#C00000".to_string()); 2]));
    assert_eq!(
        chart.series[1].point_markers,
        Some(vec![None, Some(markers("square", 9.0, Some("#FFFFFF")))])
    );
    assert_eq!(origin(&item, "series.AI.points.2025.markers.shape").line, 10);
}

#[test]
fn a_value_axis_can_run_top_down() {
    let deck = DeckFixture::new();
    deck.chart(
        r#"type: clustered_column
data: revenue.csv
value_axis: { reverse: true }
secondary_axis: { reverse: true }
series:
  AI: { type: line, axis: secondary }
"#,
    );

    let chart = payload(&deck);
    let item = deck.item("chart", "chart");

    assert!(chart.value_axis.unwrap().reverse);
    assert!(chart.secondary_axis.unwrap().reverse);
    assert_eq!(origin(&item, "secondary_axis.reverse").line, 4);
}

#[test]
fn a_line_draws_no_markers_until_something_gives_them_a_shape() {
    let deck = DeckFixture::new();
    deck.chart("type: line\ndata: revenue.csv");

    let chart = payload(&deck);
    let item = deck.item("chart", "chart");

    assert!(chart.series.iter().all(|series| series.markers.is_none()));
    assert_eq!(item.properties["markers.shape"], Resolved::new("none", None));
    assert!(!item.properties.contains_key("markers.size"));
}

#[test]
fn a_total_that_isnt_its_stacks_sum_is_a_warning_to_within_the_digit_its_labels_show() {
    let deck = DeckFixture::new();
    deck.write("theme/styles.yaml", &with_formats("  tenths: { decimals: 1 }\n"));
    deck.chart_with_csv(
        r#"type: stacked_column
data: revenue.csv
data_labels: { show: value, format: tenths }
series: { Total: { type: total } }
"#,
        "segment,2023,2024,2025\nSpace,6.04,6,6\nAI,2.4,2.4,2.4\nTotal,8.4,8.5,8.7",
    );

    assert_eq!(
        consistency(&deck),
        ["Total is 8.5 in 2024, where its stack adds up to 8.4, and 1 more like it, in revenue.csv"]
    );
}

#[test]
fn a_totals_point_is_checked_to_its_own_labels_digit_and_not_at_all_where_it_shows_none() {
    let deck = DeckFixture::new();
    deck.write("theme/styles.yaml", &with_formats("  tenths: { decimals: 1 }\n  whole: { decimals: 0 }\n"));
    deck.chart_with_csv(
        r#"type: stacked_column
data: revenue.csv
data_labels: { show: value, format: tenths }
series:
  Total:
    type: total
    points:
      "2024": { data_labels: { format: whole } }
      "2025": { data_labels: { show: none } }
"#,
        "segment,2023,2024,2025\nSpace,6,6,6\nAI,2.4,2.4,2.4\nTotal,8.5,8.6,9",
    );

    assert_eq!(consistency(&deck), ["Total is 8.5 in 2023, where its stack adds up to 8.4, in revenue.csv"]);
}

#[test]
fn a_waterfall_total_off_the_bars_before_it_is_a_warning_and_the_first_is_checked_only_after_steps() {
    let deck = DeckFixture::new();
    deck.chart_with_csv(
        "type: waterfall\ndata: revenue.csv\ntotals: [Revenue, Gross Profit, EBITDA]",
        "step,Revenue,COGS,Gross Profit,Opex,EBITDA\nValue,500,-200,310,-160,140",
    );

    assert_eq!(
        consistency(&deck),
        ["Gross Profit is 310, where the bars before it come to 300, and 1 more like it, in revenue.csv"]
    );
}

#[test]
fn a_waterfall_resolves_its_labels_outside_and_its_connector_lines_on_and_takes_no_overlap() {
    let deck = DeckFixture::new();
    deck.chart_with_csv(
        r#"type: waterfall
data: revenue.csv
totals: [Revenue]
data_labels: { show: value }
overlap: 20
"#,
        "step,Revenue,COGS,Gross Profit,Opex,EBITDA\nValue,500,-200,300,-160,140",
    );

    let item = deck.item("chart", "chart");

    assert_eq!(item.properties["data_labels.position"].value, "outside".into());
    assert_eq!(item.properties["connector_lines"].value, true.into());
    assert_eq!(item.properties["totals"].value, vec!["Revenue".to_string()].into());
    assert!(!item.properties.contains_key("overlap"));
}
