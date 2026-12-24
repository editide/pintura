mod common;

use common::power_point::{changed, import, map, map_example, reads, write};
use common::{TempFolder, load, repository};
use pintura_export::node::dotnet_json;
use pintura_import::{PowerPointDeck, PowerPointMapping};
use pintura_model::{AxisScale, Chart};
use serde_json::{Map, Value, json};

/// The example's one chart, as read.
fn chart_read(reads: &mut Value) -> &mut Value {
    &mut reads["slides"][3]["read"]["chart_elements"][0]
}

fn third_series(reads: &mut Value) -> &mut Value {
    &mut chart_read(reads)["series_list"][2]
}

fn list(node: &mut Value) -> &mut Vec<Value> {
    node.as_array_mut().expect("a list")
}

/// The example's chart file once imported, with its chart as read changed by `change`, and the import's findings.
fn chart_file(change: impl FnOnce(&mut Value)) -> (String, Vec<String>) {
    let output = TempFolder::new();
    let mut reads = reads("example");
    change(&mut reads);
    let findings = write(&output, &map_example(&output, &reads));
    (output.only("imported/charts", ".yaml"), findings)
}

fn mapped(change: impl FnOnce(&mut Value)) -> PowerPointDeck {
    let mut reads = reads("example");
    change(&mut reads);
    map_example(&TempFolder::new(), &reads)
}

fn first_item<'a>(mapped: &'a PowerPointDeck, slide: usize, kind: &str) -> &'a Value {
    let items = mapped.deck["slides"][slide]["items"].as_array().expect("items");
    items.iter().find(|item| item["kind"] == kind).expect("an item of the kind")
}

fn has(findings: &[String], part: &str) -> bool {
    findings.iter().any(|finding| finding.contains(part))
}

#[track_caller]
fn assert_contains(text: &str, part: &str) {
    assert!(text.contains(part), "no {part:?} in:\n{text}");
}

#[track_caller]
fn assert_lacks(text: &str, part: &str) {
    assert!(!text.contains(part), "{part:?} in:\n{text}");
}

#[test]
fn axis_bounds_come_back_only_where_they_differ_from_the_automatic_scale() {
    let original = load(&repository("presentations/example"));
    let auto = AxisScale::of(&original.charts["revenue-by-segment"], false, None, None, None);
    let imported = |max: f64| {
        chart_file(|reads| {
            let axis = &mut chart_read(reads)["primary_value_axis"];
            axis["min"] = auto.min.into();
            axis["max"] = max.into();
            axis["units"] = auto.step.into();
            for flag in ["is_min_auto", "is_max_auto", "is_units_auto"] {
                axis[flag] = false.into();
            }
        })
        .0
    };

    let same = imported(auto.max);
    let higher = imported(auto.max + auto.step * 2.0);

    assert_lacks(&same, "min:");
    assert_lacks(&same, "max:");
    assert_lacks(&same, "step:");
    assert_contains(&higher, &format!("max: {}", auto.max + auto.step * 2.0));
    assert_contains(&higher, &format!("step: {}", auto.step));
    assert_lacks(&higher, "min:");
}

#[test]
fn a_category_axis_with_no_label_position_comes_back_without_labels() {
    let (chart, _) = chart_file(|reads| chart_read(reads)["primary_category_axis"]["label_position"] = "none".into());

    assert_contains(&chart, "labels: false");
}

#[test]
fn a_category_axis_line_comes_back_as_its_stroke() {
    let (chart, _) = chart_file(|reads| {
        chart_read(reads)["primary_category_axis"]["axis_box_shape_style"] =
            json!({ "border_color": { "scheme": "dk1" }, "border_weight": 1.5 });
    });

    assert_contains(&chart, "stroke: { color: dark1, width: 1.5 }");
}

#[test]
fn a_value_axis_with_no_label_position_comes_back_hidden_keeping_its_scale() {
    let (chart, _) = chart_file(|reads| {
        let axis = &mut chart_read(reads)["primary_value_axis"];
        axis["is_deleted"] = false.into();
        axis["label_position"] = "none".into();
        axis["max"] = 4200.0.into();
        axis["is_max_auto"] = false.into();
    });

    assert_contains(&chart, "value_axis: { visible: false, max: 4200");
}

#[test]
fn a_column_series_and_points_borders_come_back_as_outlines() {
    let (chart, _) = chart_file(|reads| {
        let border = json!({ "color": { "scheme": "dk1" }, "weight": 1, "dash_type": "system_dash" });
        let series = third_series(reads);
        series["default_data_point"] = json!({ "fill": { "scheme": "accent3" }, "border": border });
        series["data_point_list"] = json!([
            { "index": 1, "fill": { "scheme": "accent3" }, "border": { "color": "transparent" } },
            { "index": 2, "fill": "transparent", "border": border }
        ]);
    });

    assert_contains(&chart, "outline: { color: dark1, width: 1, dash: dash }");
    assert_contains(&chart, "2024: { outline: none }");
    assert_contains(&chart, "2025: { color: none }");
}

#[test]
fn a_lines_own_markers_come_back_as_its_points() {
    let (chart, _) = chart_file(|reads| {
        let series = third_series(reads);
        series["chart_type"] = "line".into();
        series["default_data_point"] = json!({ "border": { "color": { "scheme": "accent3" } } });
        series["default_marker"] = json!({ "marker_type": "circle", "size": 5 });
        series["marker_list"] = json!([{
            "index": 2, "marker_type": "square", "size": 9,
            "marker_shape_style": { "border_color": { "scheme": "accent2" }, "fill": { "scheme": "lt1" } }
        }]);
    });

    assert_contains(&chart, "2025: { color: accent2, markers: { shape: square, size: 9, fill: light1 } }");
}

#[test]
fn a_dashed_line_comes_back_dashed() {
    let (chart, _) = chart_file(|reads| {
        let series = third_series(reads);
        series["chart_type"] = "line".into();
        series["default_data_point"] =
            json!({ "border": { "color": { "scheme": "accent3" }, "dash_type": "system_dot" } });
    });

    assert_contains(&chart, "dash: dot");
}

#[test]
fn a_series_own_labels_come_back_as_its_points() {
    let (chart, _) = chart_file(|reads| {
        third_series(reads)["data_label_list"] = json!([
            { "index": 0, "is_deleted": true, "value": "$2,961.0B" },
            { "index": 1, "value": "$2,620.0B" },
            { "index": 2, "dock": "inside_end", "value": "$3,201.0B", "text_component": { "paragraph_list": [{
                "index": 0,
                "runs": [{ "index": 0, "text_style": { "font_color": { "scheme": "accent2" }, "is_bold": true } }]
            }] } }
        ]);
    });

    assert_contains(&chart, "2023: { data_labels: { show: none } }");
    assert_contains(&chart, "2025: { data_labels: { position: inside, color: accent2, bold: true } }");
    assert_lacks(&chart, "2024:");
}

/// Renames the category 2025, moving it to the end of the chart's data.
fn rename_category(reads: &mut Value, name: &str) {
    let data = chart_read(reads)["chart_data"].as_object_mut().expect("the chart's data");
    let values = data.shift_remove("2:2025").expect("the category");
    data.insert(format!("2:{name}"), values);
}

#[test]
fn a_points_labels_come_back_under_a_category_with_dots_in_its_name() {
    let (chart, findings) = chart_file(|reads| {
        rename_category(reads, "GPT-4.1-mini");
        third_series(reads)["data_label_list"] = json!([{ "index": 2, "dock": "inside_end", "value": "$3,201.0B" }]);
    });

    assert!(!has(&findings, "left out"), "{findings:?}");
    assert_contains(&chart, "GPT-4.1-mini: { data_labels: { position: inside } }");
}

#[test]
fn a_points_color_comes_back_under_a_category_named_like_a_points_key() {
    let (chart, findings) = chart_file(|reads| {
        rename_category(reads, "v1.markers.x");
        third_series(reads)["data_point_list"] = json!([{ "index": 2, "fill": { "scheme": "accent1" } }]);
    });

    assert!(!has(&findings, "left out"), "{findings:?}");
    assert_contains(&chart, "v1.markers.x: { color: accent1 }");
}

#[test]
fn an_automatic_axis_is_fixed_where_powerpoint_scales_it_otherwise_than_pintura() {
    let fixed = |chart_type: &str| -> Map<String, Value> {
        let mut properties = json!({
            "type": chart_type, "value_axis.visible": false, "categories": ["Decision"], "series": [
                { "name": "A", "values": [830], "type": "bar" }, { "name": "B", "values": [24.5], "type": "bar" },
                { "name": "C", "values": [66.18], "type": "bar" }
            ]
        });
        let properties = properties.as_object_mut().expect("properties");
        PowerPointMapping::fix_axes(properties, chart_type);
        std::mem::take(properties)
    };

    let lifted = fixed("stacked_bar");
    let zero = fixed("clustered_bar");

    assert_eq!(lifted["value_axis.min"].as_f64(), Some(780.0));
    assert_eq!(lifted["value_axis.max"].as_f64(), Some(940.0));
    assert!(!lifted.contains_key("value_axis.step"));
    for key in ["min", "max", "step"] {
        assert!(!zero.contains_key(&format!("value_axis.{key}")), "{key}");
    }
}

#[test]
fn a_table_reads_its_numbers_as_values_under_formats_that_spell_them_back() {
    let output = TempFolder::new();

    import(&output, "example");

    let yaml = output.read("imported/tables/revenue-rose-54-in-h1.yaml");
    assert_contains(&yaml, "- { width: 160, align: right, format: percent }");
    assert_contains(&yaml, "1: { bold: true, border_bottom: { color: dark1, width: 1 } }");
    assert_lacks(&yaml, "cells:");
    assert_contains(&output.read("imported/tables/revenue-rose-54-in-h1.csv"), "Revenue,Space,1611,1581,-0.02");
    assert_contains(
        &output.read("imported/theme/styles.yaml"),
        "number: { decimals: 0, separator: true, negative: parentheses, negative_style: negative }",
    );
}

#[test]
fn a_rule_between_two_columns_reads_once_as_the_right_border_of_the_cell_left_of_it() {
    let mapped = mapped(|reads| {
        let rule = json!({ "color": { "scheme": "dk1" }, "weight": 0.75, "dash_type": "solid" });
        let row = &mut reads["slides"][4]["read"]["table_elements"][0]["rows"][2];
        row["cells"][1]["borders"] = json!({ "left": rule, "right": rule });
        row["cells"][2]["borders"] = json!({ "left": rule });
    });

    assert!(!has(&mapped.findings, "borders are left out"), "{:?}", mapped.findings);
    let cells = first_item(&mapped, 4, "table")["properties"]["cells"].as_array().expect("cells");
    let properties = |column: i64| {
        &cells.iter().find(|cell| cell["row"] == 3 && cell["column"] == column).expect("a cell")["properties"]
    };
    assert_eq!(properties(2)["border_left.width"].as_f64(), Some(0.75));
    assert_eq!(properties(2)["border_right.width"].as_f64(), Some(0.75));
    assert!(properties(3).get("border_left.width").is_none());
}

#[test]
fn a_table_row_taller_than_its_content_keeps_its_height() {
    // Content height includes the cell's insets, so 1.6pt of slack is a height PowerPoint was given.
    let mapped = mapped(|reads| reads["slides"][4]["read"]["table_elements"][0]["rows"][2]["height"] = 28.0.into());

    let heights = first_item(&mapped, 4, "table")["properties"]["heights"].as_array().expect("heights");
    let heights: Vec<Option<f64>> = heights.iter().map(Value::as_f64).collect();
    assert_eq!(heights, [None, None, Some(28.0), None, None, None, None, None, None]);
}

#[test]
fn series_without_a_name_or_sharing_one_each_take_their_own() {
    let mapped = mapped(|reads| {
        for (index, name) in ["", "", "Series 1"].into_iter().enumerate() {
            chart_read(reads)["series_list"][index]["name"] = name.into();
        }
    });

    let series = first_item(&mapped, 3, "chart")["properties"]["series"].as_array().expect("series");
    let names: Vec<Option<&str>> = series.iter().map(|series| series["name"].as_str()).collect();
    assert_eq!(names, [Some("Series 1"), Some("Series 2"), Some("Series 1 2")]);
}

#[test]
fn a_legend_in_a_corner_moves_to_the_right_with_a_finding() {
    let mapped = mapped(|reads| chart_read(reads)["legend"]["dock"] = "top_right".into());

    assert_eq!(first_item(&mapped, 3, "chart")["properties"]["legend"], "right");
    assert!(has(&mapped.findings, "a legend at top right moves to the right"), "{:?}", mapped.findings);
}

#[test]
fn labels_at_a_position_their_chart_cant_place_take_its_default_with_a_finding() {
    let mapped = mapped(|reads| {
        for series in list(&mut chart_read(reads)["series_list"]) {
            series["default_data_label"]["dock"] = "outside_end".into();
        }
    });

    assert_lacks(&dotnet_json(first_item(&mapped, 3, "chart")), "outside");
    assert!(has(&mapped.findings, "labels outside on a stacked column"), "{:?}", mapped.findings);
}

#[test]
fn a_line_labelled_right_of_its_points_keeps_that_position() {
    let mapped = mapped(|reads| {
        let series = third_series(reads);
        series["chart_type"] = "line".into();
        series["default_data_label"]["dock"] = "right".into();
    });

    assert_contains(&dotnet_json(first_item(&mapped, 3, "chart")), r#""data_labels.position":"right""#);
    assert!(!has(&mapped.findings, "take its default position"), "{:?}", mapped.findings);
}

#[test]
fn a_total_series_labelled_outside_its_stacked_column_takes_no_finding_about_its_position() {
    let mapped = mapped(|reads| {
        let mut total = third_series(reads).clone();
        total["index"] = 3.into();
        total["order"] = 3.into();
        total["name"] = "Total".into();
        total["default_data_point"] = json!({ "fill": "transparent" });
        total["default_data_label"]["dock"] = "outside_end".into();
        let own = total.as_object_mut().expect("a series");
        own.shift_remove("data_label_list");
        own.shift_remove("data_point_list");
        let chart = chart_read(reads);
        list(&mut chart["series_list"]).push(total);
        for (_, values) in chart["chart_data"].as_object_mut().expect("the chart's data") {
            values["3:Total"] = 1.into();
        }
    });

    assert_contains(&dotnet_json(&mapped.deck), r#""total""#);
    assert!(!has(&mapped.findings, "take its default position"), "{:?}", mapped.findings);
}

/// The example's reads with its chart replaced, where it stood, and the presentation they import as.
fn imported_chart(mut chart: Value, chart_type: &str) -> (Chart, PowerPointDeck) {
    let output = TempFolder::new();
    let mut reads = reads("example");
    for key in ["id", "position", "size"] {
        chart[key] = chart_read(&mut reads)[key].clone();
    }
    *chart_read(&mut reads) = chart;
    let mapped = map_example(&output, &reads);
    write(&output, &mapped);
    let presentation = load(&output.path_to("imported"));
    let charts: Vec<&Chart> = presentation.charts.values().filter(|chart| chart.chart_type == chart_type).collect();
    let [chart] = charts[..] else { panic!("{} charts", charts.len()) };
    (chart.clone(), mapped)
}

#[test]
fn a_waterfall_comes_back_with_its_totals_its_connector_lines_and_a_color_for_each_kind_of_bar() {
    let read = json!({
        "chart_data": {
            "0:Revenue": { "0:Value": 500 }, "1:COGS": { "0:Value": -200 }, "2:Gross Profit": { "0:Value": 300 },
            "3:Rebate": { "0:Value": 20 }, "4:Net": { "0:Value": 320 }
        },
        "primary_category_axis": {
            "label_position": "next_to", "major_tick_mark": "none", "minor_tick_mark": "none"
        },
        "primary_value_axis": {
            "is_max_auto": true, "is_min_auto": true, "is_units_auto": true, "label_position": "next_to",
            "major_tick_mark": "none", "minor_tick_mark": "none"
        },
        "series_list": [{
            "index": 0, "chart_type": "waterfall", "name": "Value", "order": 0,
            "default_data_label": { "dock": "outside_end", "show_value": true },
            "data_point_list": [
                { "index": 1, "fill": { "scheme": "accent2" } }, { "index": 3, "fill": { "scheme": "accent5" } }
            ],
            "subtotal_indices": [0, 2, 4]
        }],
        "gap_width": 50, "connector_lines": false
    });

    let (chart, mapped) = imported_chart(read, "waterfall");

    assert!(!has(&mapped.findings, "waterfall"), "{:?}", mapped.findings);
    assert_eq!(chart.totals, ["Revenue", "Gross Profit", "Net"]);
    let bars = [(0.0, 500.0), (500.0, 300.0), (0.0, 300.0), (300.0, 320.0), (0.0, 320.0)];
    assert_eq!(chart.bars(), bars.map(Some));
    assert_eq!(chart.properties.connector_lines, Some(false));
    let colors = chart.properties.series_colors.as_ref().expect("colors");
    let colors: Vec<Option<&str>> = colors.iter().map(|color| color.theme.as_deref()).collect();
    assert_eq!(colors, [Some("accent5"), Some("accent2"), Some("accent3")]);
    assert_eq!(chart.properties.gap_width, Some(50.0));
    assert!(chart.series_options.is_empty());
}

#[test]
fn a_pie_comes_back_with_the_angle_its_first_slice_starts_at() {
    let read = json!({
        "chart_data": { "0:Founder": { "0:Vote": 50.1 }, "1:Class A": { "0:Vote": 49.9 } },
        "series_list": [{ "index": 0, "chart_type": "pie", "name": "Vote", "order": 0 }],
        "first_slice_angle": 180
    });

    let (chart, _) = imported_chart(read, "pie");

    assert_eq!(chart.properties.first_slice_angle, Some(180.0));
}

#[test]
fn a_point_labelled_where_its_chart_cant_place_it_takes_the_charts_default_rather_than_its_series() {
    let (chart, findings) = chart_file(|reads| {
        let series = third_series(reads);
        series["default_data_label"]["dock"] = "inside_end".into();
        series["data_label_list"] = json!([{ "index": 2, "dock": "outside_end", "show_value": true }]);
    });

    assert!(!has(&findings, "left out"), "{findings:?}");
    assert_contains(&chart, "2025: { data_labels: { position: center } }");
}

#[test]
fn a_spelled_number_reads_as_its_value_and_the_format_that_spells_it() {
    let cases = [
        ("(21,162)", -21162.0, r#"{"decimals":0,"separator":true,"negative":"parentheses"}"#),
        ("($21)", -21.0, r#"{"decimals":0,"separator":true,"prefix":"$","negative":"parentheses"}"#),
        ("45.2%", 0.452, r#"{"scale":100,"decimals":1,"separator":true,"suffix":"%","negative":"parentheses"}"#),
        ("-3.5x", -3.5, r#"{"decimals":1,"separator":true,"suffix":"x","negative":"minus"}"#),
    ];
    for (text, value, format) in cases {
        let (read, spelled) = PowerPointMapping::read_number(text).expect("a number");

        assert!((read - value).abs() <= 1e-9, "{text}: {read}");
        assert_eq!(dotnet_json(&spelled), format);
    }
}

#[test]
fn text_that_only_looks_like_a_number_stays_text() {
    for text in ["(6.4)ppts", "N.M.", "Q2 2025", "1Password", "34-50", ""] {
        assert_eq!(PowerPointMapping::read_number(text), None, "{text}");
    }
}

#[test]
fn an_excel_date_code_reads_as_a_date_pattern_unless_it_keeps_a_time_or_a_literal_letter() {
    let cases = [
        (r"mmm\-d\-\'yy", Some("MMM-D-'YY")),
        ("mmmm yyyy", Some("MMMM YYYY")),
        ("dd/mm/yyyy", Some("DD/MM/YYYY")),
        ("h:mm", None),
        (r#""Day "d"#, None),
        ("General", None),
    ];
    for (code, pattern) in cases {
        assert_eq!(PowerPointMapping::date_pattern(Some(code)).as_deref(), pattern, "{code}");
    }
}

#[test]
fn a_list_keeps_its_numbering_and_a_paragraph_its_own_bullet() {
    let output = TempFolder::new();

    import(&output, "example");

    let slide = output.read("imported/slides/connectivity-funds-the-build-out.yaml");
    assert_contains(&slide, "2. R&D of $5.1B, up from $0.2B in 2023");
    assert_contains(
        &output.read("imported/theme/styles.yaml"),
        "levels: { 1: { bullet: –, indent: 36, hanging: 18 } }",
    );
}

fn title_runs(reads: &mut Value) -> &mut Value {
    &mut reads["slides"][0]["read"]["text_elements"][0]["text_component"]["paragraph_list"][0]["runs"]
}

#[test]
fn a_line_break_in_a_title_imports_as_a_newline() {
    let output = TempFolder::new();
    let broken =
        "<a:r><a:rPr /><a:t>Q2 2026</a:t></a:r><a:br><a:rPr /></a:br><a:r><a:rPr /><a:t>Board Update</a:t></a:r>";
    let deck = changed(
        &output,
        &[("ppt/slides/slide2.xml", &|xml| xml.replace("<a:r><a:rPr /><a:t>Q2 2026 Board Update</a:t></a:r>", broken))],
    );
    let mut reads = reads("example");
    // The read tools leave the break out, splitting the paragraph's runs around it.
    let runs = title_runs(&mut reads);
    runs[0]["text"] = "Q2 2026".into();
    list(runs).push(json!({ "text": "Board Update" }));

    let mapped = map(&output, &reads, &deck);

    let items = mapped.deck["slides"][0]["items"].as_array().expect("items");
    let title = items.iter().find(|item| item["id"] == "title").expect("a title");
    let texts: Vec<&Value> = title["paragraphs"]
        .as_array()
        .expect("paragraphs")
        .iter()
        .flat_map(|paragraph| paragraph["runs"].as_array().expect("runs"))
        .map(|run| &run["text"])
        .collect();
    assert_eq!(texts, ["Q2 2026\nBoard Update"]);
    let unwanted = "slide 1: a line break inside a paragraph is kept as a space";
    assert!(!mapped.findings.iter().any(|finding| finding == unwanted));
}

#[test]
fn a_carriage_return_or_line_separator_in_a_title_imports_as_a_newline() {
    let output = TempFolder::new();
    let mut reads = reads("example");
    title_runs(&mut reads)[0]["text"] = "Q2 2026\rBoard\u{2028}Update".into();

    write(&output, &map_example(&output, &reads));

    let slide = output.read("imported/slides/q2-2026-board-update.yaml");
    assert_contains(&slide, "title: |-\n  Q2 2026\n  Board\n  Update\n");
}
