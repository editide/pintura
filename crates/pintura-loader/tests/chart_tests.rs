mod common;

use common::{DeckFixture, STYLES};
use pintura_model::model::{Chart, ChartSeries};

#[test]
fn a_chart_reads_one_series_per_row_and_one_category_per_column() {
    let deck = DeckFixture::new();
    deck.chart("type: clustered_column\ndata: revenue.csv\n", None);
    let chart = &deck.load().charts["revenue"];
    assert_eq!(chart.categories, vec!["2024", "2025"]);
    assert_eq!(chart.series[0].name, "Space");
    assert_eq!(chart.series[1].name, "AI");
    assert_eq!(chart.series[1].values, vec![Some(2620.0), Some(-3201.0)]);
}

#[test]
fn series_in_columns_reads_the_header_as_series_and_the_first_column_as_categories() {
    let deck = DeckFixture::new();
    deck.chart(
        "type: clustered_bar\ndata: revenue.csv\nseries_in: columns\n",
        None,
    );
    let chart = &deck.load().charts["revenue"];
    assert_eq!(chart.categories, vec!["Space", "AI"]);
    assert_eq!(chart.series[0].name, "2024");
    assert_eq!(chart.series[1].name, "2025");
    assert_eq!(chart.series[1].values, vec![Some(4086.0), Some(-3201.0)]);
}

#[test]
fn quoted_fields_keep_their_commas_and_an_empty_cell_is_a_gap() {
    let deck = DeckFixture::new();
    deck.chart(
        "type: line\ndata: revenue.csv\n",
        Some("segment,2024,2025\n\"Space, launch\",3796,\nAI,2620,3201"),
    );
    let chart = &deck.load().charts["revenue"];
    assert_eq!(chart.series[0].name, "Space, launch");
    assert_eq!(chart.series[0].values, vec![Some(3796.0), None]);
}

#[test]
fn a_spelled_out_number_in_the_csv_names_the_line_and_asks_for_a_format() {
    let deck = DeckFixture::new();
    deck.chart(
        "type: clustered_column\ndata: revenue.csv\n",
        Some("segment,2024,2025\nSpace,$3.8B,4086"),
    );
    let err = deck.error("chart");
    assert_eq!(
        err.to_string(),
        "$3.8B, for Space in 2024, isn't a plain number: write it without separators or symbols, and let a format spell it in deck/charts/revenue.csv:2; see pintura --docs charts"
    );
}

#[test]
fn a_row_with_the_wrong_number_of_cells_is_an_error() {
    let deck = DeckFixture::new();
    deck.chart(
        "type: clustered_column\ndata: revenue.csv\n",
        Some("segment,2024,2025\nSpace,3796"),
    );
    let err = deck.error("chart");
    assert_eq!(err.problem, "the row has 2 cells and the header 3");
    assert_eq!(err.origin.line, 2);
}

#[test]
fn an_unknown_chart_style_lists_the_themes() {
    let deck = DeckFixture::new();
    deck.chart("type: clustered_column\nstyle: sparse\ndata: revenue.csv\n", None);
    let err = deck.error("chart");
    assert_eq!(err.problem, "unknown chart style sparse; the theme's are minimal");
    assert_eq!(err.origin.file, "deck/charts/revenue.yaml");
    assert_eq!(err.origin.line, 2);
}

#[test]
fn an_unknown_format_is_an_error_where_it_is_named() {
    let deck = DeckFixture::new();
    deck.chart(
        "type: clustered_column\ndata: revenue.csv\nvalue_axis: { format: millions }\n",
        None,
    );
    let err = deck.error("chart");
    assert_eq!(
        err.problem,
        "unknown format millions; the theme's formats are billions, dollars, long_date"
    );
    assert_eq!(err.topic, "charts");
}

#[test]
fn a_label_position_the_type_lacks_is_an_error_at_the_level_that_set_it() {
    let deck = DeckFixture::new();
    deck.chart(
        "type: line\nstyle: minimal\ndata: revenue.csv\ndata_labels: { position: outside }\n",
        None,
    );
    let err = deck.error("chart");
    assert_eq!(
        err.problem,
        "a line chart places labels above, below, left, right, or center, not outside"
    );
    assert_eq!(err.origin.line, 4);
}

#[test]
fn percent_labels_are_for_pies_and_doughnuts() {
    let deck = DeckFixture::new();
    deck.chart(
        "type: stacked_column\ndata: revenue.csv\ndata_labels: { show: percent }\n",
        None,
    );
    let err = deck.error("chart");
    assert_eq!(
        err.problem,
        "show: percent is for pie and doughnut charts; a stacked_column shows value or none"
    );
}

#[test]
fn a_pie_takes_one_series() {
    let deck = DeckFixture::new();
    deck.chart("type: pie\ndata: revenue.csv\n", None);
    let err = deck.error("chart");
    assert_eq!(
        err.problem,
        "a pie draws one series, and revenue.csv has 2; use series_in to turn it, or a doughnut for a ring per series"
    );
}

#[test]
fn a_category_axis_stroke_takes_only_a_color_and_a_width() {
    let deck = DeckFixture::new();
    deck.chart(
        "type: clustered_column\ndata: revenue.csv\ncategory_axis: { stroke: { dash: dot } }",
        None,
    );
    let err = deck.error("chart");
    assert!(err.to_string().contains("dash"));
}

#[test]
fn a_plot_takes_insets_from_the_chart_and_a_wrong_count_is_an_error() {
    let deck = DeckFixture::new();
    deck.chart(
        "type: line\ndata: revenue.csv\nplot: { insets: [0, 20, 0, 0] }",
        None,
    );
    assert_eq!(
        deck.load().charts["revenue"].properties.plot_insets,
        Some(vec![0.0, 20.0, 0.0, 0.0])
    );

    deck.chart(
        "type: line\ndata: revenue.csv\nplot: { insets: [0, 20] }",
        None,
    );
    let err = deck.error("chart");
    assert!(err
        .to_string()
        .contains("insets must be [left, top, right, bottom] in points"));
}

#[test]
fn a_date_axis_needs_dates_and_a_date_format_spells_only_dates() {
    let deck = DeckFixture::new();
    deck.write(
        "theme/styles.yaml",
        &STYLES.replace("formats:\n", "formats:\n  day: { date: \"MMM-D-'YY\" }\n"),
    );

    deck.chart(
        "type: line\ndata: revenue.csv\ncategory_axis: { format: day }",
        None,
    );
    assert_eq!(
        deck.error("chart").problem,
        "day spells dates, and category 2024 in revenue.csv isn't one written as YYYY-MM-DD"
    );

    deck.chart(
        "type: line\ndata: revenue.csv\nvalue_axis: { format: day }",
        None,
    );
    assert_eq!(
        deck.error("chart").problem,
        "day spells dates; only a category axis takes a date format"
    );

    deck.chart(
        "type: line\ndata: revenue.csv\ncategory_axis: { step: 1 month }",
        None,
    );
    assert_eq!(
        deck.error("chart").problem,
        "a step is for a date axis; give category_axis a date format"
    );
}

#[test]
fn a_series_takes_only_what_its_chart_can_draw() {
    let deck = DeckFixture::new();
    let load_err = |yaml: &str| {
        deck.chart(yaml, None);
        deck.error("chart").problem
    };

    assert_eq!(
        load_err("type: stacked_column\ndata: revenue.csv\nseries: { Energy: { type: total } }"),
        "no series Energy in revenue.csv; its series are Space, AI"
    );
    assert_eq!(
        load_err("type: clustered_bar\ndata: revenue.csv\nseries: { AI: { type: line } }"),
        "a line runs along the categories, which run down a bar chart; make it a column chart"
    );
    assert_eq!(
        load_err("type: clustered_column\ndata: revenue.csv\nseries: { AI: { type: total } }"),
        "a total sits on a stack of columns or bars; make the chart a stacked_column or stacked_bar"
    );
    assert_eq!(
        load_err("type: clustered_column\ndata: revenue.csv\nseries: { AI: { axis: secondary } }"),
        "only a line takes the secondary axis; give AI type: line"
    );
    assert_eq!(
        load_err("type: line\ndata: revenue.csv\nseries: { Space: { axis: secondary }, AI: { axis: secondary } }"),
        "every series is on the secondary axis; leave one on the value axis"
    );
    assert_eq!(
        load_err("type: stacked_column\ndata: revenue.csv\nseries: { AI: { type: total, data_labels: { position: center } } }"),
        "a total's labels sit past the end of its stack, so it takes no position"
    );
    assert_eq!(
        load_err("type: doughnut\ndata: revenue.csv\nseries: { AI: { data_labels: { show: value } } }"),
        "a pie's series take nothing of their own; series_colors colors its slices"
    );
    assert_eq!(
        load_err("type: clustered_column\ndata: revenue.csv\nseries: { AI: { dash: dot } }"),
        "a dash is for a line, and AI is drawn as columns; give it type: line"
    );
    assert_eq!(
        load_err("type: clustered_column\ndata: revenue.csv\nseries: { AI: { type: line, outline: { dash: dot } } }"),
        "an outline is for a column or bar, and AI is drawn as a line; a line takes a dash"
    );
    assert_eq!(
        load_err("type: stacked_column\ndata: revenue.csv\nseries: { AI: { type: total, outline: { dash: dot } } }"),
        "an outline is for a column or bar, and AI is a total; a total draws only its labels"
    );
    assert_eq!(
        load_err("type: line\ndata: revenue.csv\nseries: { AI: { points: { \"2025\": { color: none } } } }"),
        "color: none is for a column or bar, and AI is drawn as a line"
    );
}

#[test]
fn point_and_marker_validation() {
    let deck = DeckFixture::new();
    let load_err = |yaml: &str| {
        deck.chart(yaml, None);
        deck.error("chart").problem
    };

    assert_eq!(
        load_err("type: clustered_column\ndata: revenue.csv\nseries: { AI: { points: { \"2030\": { color: accent1 } } } }"),
        "no category 2030 in revenue.csv; its categories are 2024, 2025"
    );
    assert_eq!(
        load_err("type: clustered_column\ndata: revenue.csv\nseries: { AI: { points: { \"2025\": { markers: { shape: circle } } } } }"),
        "a point's markers sit on a line, and AI is drawn as a column"
    );
    assert_eq!(
        load_err("type: line\ndata: revenue.csv\nseries: { AI: { points: { \"2025\": {} } } }"),
        "a point takes a color, an outline, markers, data_labels, or several"
    );
    assert_eq!(
        load_err("type: stacked_column\ndata: revenue.csv\nseries: { AI: { type: total, points: { \"2025\": { color: accent1 } } } }"),
        "a total's points take only data_labels, and AI is drawn as a total"
    );
    assert_eq!(
        load_err("type: clustered_column\ndata: revenue.csv\nseries: { AI: { type: line, points: { \"2025\": { data_labels: { show: value, position: inside } } } } }"),
        "a line places labels above, below, left, right, or center, not inside"
    );
    assert_eq!(
        load_err("type: clustered_column\ndata: revenue.csv\nseries: { AI: { points: { \"2025\": { data_labels: { show: percent } } } } }"),
        "show: percent is for pie and doughnut charts; a point shows value or none"
    );
    assert_eq!(
        load_err("type: stacked_column\ndata: revenue.csv\nseries: { AI: { type: total, points: { \"2025\": { data_labels: { position: center } } } } }"),
        "a total's labels sit past the end of its stack, so it takes no position"
    );
    assert_eq!(
        load_err("type: clustered_column\ndata: revenue.csv\nmarkers: { shape: circle }"),
        "markers sit on a line's points, and a clustered_column draws no line; give a series type: line"
    );
    assert_eq!(
        load_err("type: clustered_column\ndata: revenue.csv\nseries: { AI: { markers: { shape: circle } } }"),
        "markers sit on a line's points, and AI is drawn as columns; give it type: line"
    );
    assert_eq!(
        load_err("type: stacked_column\ndata: revenue.csv\nseries: { AI: { type: total, markers: { shape: circle } } }"),
        "markers sit on a line's points, and AI is a total; a total draws only its labels"
    );
    assert_eq!(
        load_err("type: line\ndata: revenue.csv\nmarkers: { shape: circle, size: 1 }"),
        "a marker's size is a whole number of points, from 2 to 72, as in PowerPoint"
    );
}

const BRIDGE: &str = "step,Revenue,COGS,Gross Profit,Opex,EBITDA\nValue,500,-200,300,-160,140";

#[test]
fn waterfall_bars_and_validations() {
    let deck = DeckFixture::new();
    deck.chart(
        "type: waterfall\ndata: revenue.csv\ntotals: [Revenue, Gross Profit, EBITDA]\n",
        Some(BRIDGE),
    );
    let chart = &deck.load().charts["revenue"];
    assert_eq!(chart.totals, vec!["Revenue", "Gross Profit", "EBITDA"]);
    assert_eq!(
        chart.bars(),
        vec![
            Some((0.0, 500.0)),
            Some((500.0, 300.0)),
            Some((0.0, 300.0)),
            Some((300.0, 140.0)),
            Some((0.0, 140.0))
        ]
    );

    let unit_chart = Chart {
        chart_type: "waterfall".to_string(),
        categories: vec![
            "Start".to_string(),
            "Up".to_string(),
            "Gap".to_string(),
            "Subtotal".to_string(),
            "Down".to_string(),
        ],
        series: vec![ChartSeries {
            name: "Value".to_string(),
            values: vec![Some(100.0), Some(20.0), None, Some(150.0), Some(-30.0)],
        }],
        totals: vec!["Subtotal".to_string()],
        ..Default::default()
    };
    assert_eq!(
        unit_chart.bars(),
        vec![
            Some((0.0, 100.0)),
            Some((100.0, 120.0)),
            None,
            Some((0.0, 150.0)),
            Some((150.0, 120.0))
        ]
    );

    deck.chart("type: stacked_column\ndata: revenue.csv\ntotals: [\"2025\"]\n", None);
    let err = deck.error("chart");
    assert_eq!(
        err.problem,
        "totals are a waterfall's; a stack's total is a series with type: total"
    );
    assert_eq!(err.origin.line, 3);

    deck.chart(
        "type: waterfall\ndata: revenue.csv\ntotals: [Revenue, Net income]\n",
        Some(BRIDGE),
    );
    assert_eq!(
        deck.error("chart").problem,
        "no category Net income in revenue.csv; its categories are Revenue, COGS, Gross Profit, Opex, EBITDA"
    );

    deck.chart("type: waterfall\ndata: revenue.csv\n", None);
    assert_eq!(
        deck.error("chart").problem,
        "a waterfall draws one series, and revenue.csv has 2"
    );

    deck.chart(
        "type: waterfall\ndata: revenue.csv\nseries: { Value: { type: line } }\n",
        Some(BRIDGE),
    );
    assert_eq!(
        deck.error("chart").problem,
        "a waterfall draws its one series as steps and totals, so it takes no type"
    );

    deck.write(
        "theme/styles.yaml",
        &STYLES.replace("formats:\n", "formats:\n  day: { date: \"MMM-D-'YY\" }\n"),
    );
    deck.chart(
        "type: waterfall\ndata: revenue.csv\ncategory_axis: { format: day }\n",
        Some("step,2026-01-01,2026-02-01\nValue,100,20"),
    );
    assert_eq!(
        deck.error("chart").problem,
        "a waterfall's categories are its steps, not a time line, so its axis takes no date format"
    );
}
