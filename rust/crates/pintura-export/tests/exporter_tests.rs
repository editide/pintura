mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{BlandTools, DeckFixture, options};
use pintura_export::exporter::{
    arc, bullet, color, contain, font, line, locks_aspect, master_styles, picture_fill, placeholder_fill, svg_sizes,
    text_style,
};
use pintura_export::node::{Object, same};
use pintura_export::{Exporter, Tools, package};
use serde_json::{Value, json};

struct NoTools;

impl Tools for NoTools {
    fn call(&self, tool: &str, _: Object) -> Result<Value, String> {
        panic!("no tools in a unit test, asked for {tool}");
    }
}

fn new_exporter() -> Exporter<'static> {
    let media = |relative: &str, _: Option<&str>| Ok((relative.to_string(), PathBuf::from(relative)));
    Exporter::new(&NoTools, Box::new(media), Path::new(""))
}

fn parse(json: &str) -> Value {
    serde_json::from_str(json).unwrap()
}

fn should_match(actual: &Value, expected: &str) {
    assert!(same(actual, &parse(expected)), "{actual}\nis not\n{expected}");
}

fn names(chart: &Value) -> Vec<&str> {
    chart["series_list"].as_array().unwrap().iter().map(|entry| entry["name"].as_str().unwrap()).collect()
}

#[test]
fn a_lighter_theme_color_is_luminance_modulated_and_offset_and_stays_a_scheme_color() {
    let result = color(&parse(r##"{ "theme": "accent1", "lighter": 80 }"##), &Value::Null);


    should_match(&result, r##"{ "scheme": "accent1", "luminance_mod": 20, "luminance_off": 80 }"##);
}

#[test]
fn opacity_becomes_the_fill_colors_alpha_and_none_is_transparent() {
    let faded = color(&parse(r##"{ "theme": "light1" }"##), &json!(15));
    let none = color(&parse(r##"{ "none": true }"##), &Value::Null);


    should_match(&faded, r##"{ "scheme": "lt1", "alpha": 15 }"##);
    should_match(&none, "\"transparent\"");
}

#[test]
fn theme_fonts_become_links_to_the_theme_and_other_families_stay_literal() {
    let fonts = 
    [
      font(&parse(r##"{ "theme": "heading" }"##)),
      font(&parse(r##"{ "theme": "body" }"##)),
      font(&parse(r##"{ "family": "Futura" }"##))
    ];


    should_match(&Value::from(fonts.to_vec()), r##"["+mj-lt", "+mn-lt", "Futura"]"##);
}

#[test]
fn against_a_base_only_what_differs_is_written_and_a_flag_the_base_sets_is_turned_off() {
        let baseline = parse(r##"{ "font": { "theme": "heading" }, "size": 40, "bold": true }"##);
    let own = parse(r##"{ "font": { "theme": "heading" }, "size": 30 }"##);

    let style = Value::from(text_style(&own, &baseline));


    should_match(&style, r##"{ "font_size": 30, "is_bold": false }"##);
}

#[test]
fn a_bullet_keeps_its_own_color_and_size_as_a_percent_of_the_text() {
    let result = bullet(&parse(r##"{ "bullet": "+", "bulletColor": { "theme": "accent6" }, "bulletSize": 1.5 }"##));


    should_match(&result, r##"{ "type": "character", "character": "+", "color": { "scheme": "accent6" }, "font_size": 150,
  "font_size_is_percentage": true }"##);
}

#[test]
fn a_bullet_without_a_size_states_the_texts_so_it_cannot_take_the_paragraph_befores() {
    let result = bullet(&parse(r##"{ "bullet": "–" }"##));


    should_match(&result, r##"{ "type": "character", "character": "–", "font_size": 100, "font_size_is_percentage": true }"##);
}

#[test]
fn a_level_hangs_by_its_step_in_from_the_one_before_unless_it_sets_its_own_hanging() {
        let theme = parse(r##"{
  "text": {}, "title": { "paragraphs": [{ "properties": {} }] },
  "levels": {
    "1": { "bullet": "•", "indent": 20, "properties": {} },
    "2": { "bullet": "none", "indent": 50, "hanging": 22, "properties": {} }
  }
}"##);

    let body = master_styles(&theme)["body"].clone();


    should_match(&body[1]["paragraph_style"]["indent"], "-20");
    should_match(&body[2]["paragraph_style"]["indent"], "-22");
    should_match(&body[2]["bullet"], r##"{ "type": "none" }"##);
}

#[test]
fn a_corner_radius_in_points_becomes_a_proportion_of_the_largest_radius_the_box_allows() {
        let item = parse(r##"{ "properties": { "frame": [0, 0, 200, 72], "shape": "rounded_rectangle", "adjust.corner": 6 } }"##);

    let result = new_exporter().preset(&item);


    assert_eq!(result.shape_type.as_deref(), Some("round_rectangle"));
    assert!((result.adjustments["corner_radius"].as_f64().unwrap() - 0.167).abs() <= 0.001);
}

#[test]
fn a_slant_in_points_becomes_a_proportion_of_the_largest_slant_the_box_allows() {
    for (shape, handle) in [("parallelogram", 0.25), ("trapezoid", 0.5)] {
        let item = json!({ "properties": { "frame": [0, 0, 200, 100], "shape": shape, "adjust.slant": 50 } });

        let result = new_exporter().preset(&item);

        assert_eq!(result.shape_type.as_deref(), Some(shape));
        assert!((result.adjustments["slant"].as_f64().unwrap() - handle).abs() <= 0.001);
    }
}

#[test]
fn a_downward_chevron_is_the_right_pointing_preset_turned_a_quarter_measured_along_its_height() {
        let item = parse(r##"{ "properties": { "frame": [0, 0, 40, 100], "shape": "chevron", "direction": "down", "adjust.point": 25 } }"##);

    let result = new_exporter().preset(&item);


    assert_eq!(result.rotation, 90);
    should_match(&result.adjustments["point_depth"], "0.25");
}

#[test]
fn a_line_drawn_up_and_to_the_left_keeps_its_box_between_the_endpoints_and_flips_both_ways() {
        let item = parse(r##"{ "properties": { "from": [100, 80], "to": [40, 20], "end": "triangle", "stroke.color": { "theme": "dark1" },
  "stroke.width": 1 } }"##);

    let result = line(&item);


    should_match(&result["position"], r##"{ "left": 40, "top": 20, "flip_horizontal": true, "flip_vertical": true }"##);
    should_match(&result["size"], r##"{ "width": 60, "height": 60 }"##);
    should_match(&result["shape_style"]["tail_arrow"], "\"triangle\"");
}

#[test]
fn an_arc_exports_as_powerpoints_arc_in_its_frame_with_its_angles_as_turns_and_its_arrowheads() {
        let item = parse(r##"{ "properties": { "frame": [100, 100, 300, 300], "arc.from": 270, "arc.to": 45, "end": "triangle",
  "stroke.color": { "theme": "dark1" }, "stroke.width": 1.5 } }"##);

    let result = arc(&item);


    should_match(&result["shape_type"], "\"arc\"");
    should_match(&result["position"], r##"{ "left": 100, "top": 100 }"##);
    should_match(&result["size"], r##"{ "width": 300, "height": 300 }"##);
    should_match(&result["shape_adjustments"], r##"{ "start_angle": 0.75, "end_angle": 0.125 }"##);
    should_match(&result["shape_style"]["tail_arrow"], "\"triangle\"");
    should_match(&result["shape_style"]["border_weight"], "1.5");
}

#[test]
fn a_contained_picture_is_centered_in_its_frame_at_its_own_aspect_ratio() {
    let frame = contain([0.0, 0.0, 100.0, 100.0], Some([200.0, 100.0]));

    assert_eq!(frame, [0.0, 25.0, 100.0, 50.0]);
}

/// A picture item of a file holding `bytes`, with `properties` of its own.
fn picture_item(folder: &DeckFixture, name: &str, bytes: &[u8], properties: Value) -> Value {
    let file = folder.path_to(name);
    fs::write(&file, bytes).unwrap();
    let mut item = json!({ "kind": "picture", "properties": properties });
    item["properties"]["picture"] = json!(file);
    item
}

#[test]
fn a_contained_jpeg_is_exported_at_its_own_aspect_ratio() {
    let folder = DeckFixture::new();
    let jpeg = [
        0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 11, 8, 0, 100, 0, 200, 1, 1, 0x11, 0,
    ];
    let item = picture_item(&folder, "photo.jpg", &jpeg, json!({ "frame": [0, 0, 100, 100], "fit": "contain" }));

    let picture = new_exporter().picture(&item).unwrap();

    should_match(&picture["position"], r##"{ "left": 0, "top": 25 }"##);
    should_match(&picture["size"], r##"{ "width": 100, "height": 50 }"##);
    assert_eq!(picture["lock_aspect_ratio"], true);
}

#[test]
fn a_pictures_stroke_goes_as_its_border() {
    let folder = DeckFixture::new();
    let item = picture_item(
        &folder,
        "shot.png",
        b"not read",
        json!({ "frame": [0, 0, 100, 50], "fit": "stretch", "stroke.color": { "theme": "accent2" },
            "stroke.width": 0.5, "stroke.dash": "dot" }),
    );
    let exporter = new_exporter();

    let picture = exporter.picture(&item).unwrap();

    should_match(
        &picture["shape_style"],
        r##"{ "border_color": { "scheme": "accent2" }, "border_weight": 0.5, "border_dash_type": "dot" }"##,
    );
    assert!(exporter.gaps().is_empty());
}

#[test]
fn a_pictures_link_is_a_gap() {
    let folder = DeckFixture::new();
    let item = picture_item(
        &folder,
        "shot.png",
        b"not read",
        json!({ "frame": [0, 0, 100, 50], "fit": "stretch", "link": "https://example.com" }),
    );
    let exporter = new_exporter();

    exporter.picture(&item).unwrap();

    assert_eq!(exporter.gaps(), ["picture links aren't exported"]);
}

#[test]
fn a_shadow_goes_as_the_shape_styles_effects_its_opacity_as_the_colors_alpha() {
    let folder = DeckFixture::new();
    let item = picture_item(
        &folder,
        "shot.png",
        b"not read",
        json!({ "frame": [0, 0, 100, 50], "fit": "stretch", "shadow.color": { "theme": "dark1" },
            "shadow.opacity": 40, "shadow.distance": 3 }),
    );

    let picture = new_exporter().picture(&item).unwrap();

    should_match(
        &picture["shape_style"],
        r##"{ "effects": { "shadow": { "color": { "scheme": "dk1", "alpha": 40 }, "blur": 0, "distance": 3,
            "angle": 0 } } }"##,
    );
}

#[test]
fn a_picture_locks_its_aspect_ratio_only_when_its_frame_keeps_it() {
    assert!(locks_aspect([0.0, 0.0, 101.3, 10.37], Some([342.0, 35.0])));
    assert!(!locks_aspect([0.0, 0.0, 110.0, 10.37], Some([342.0, 35.0])));
}

#[test]
fn a_format_scaled_by_a_thousandth_becomes_a_trailing_comma_with_its_prefix_and_suffix_quoted() {
    let code = new_exporter().number_format(&parse(r##"{ "scale": 0.001, "decimals": 1, "prefix": "$", "suffix": "B", "negative": "parentheses" }"##));


    assert_eq!(code, "\"$\"#,##0.0,\"B\";(\"$\"#,##0.0,\"B\")");
}

#[test]
fn a_percent_format_lets_excels_own_percent_do_the_scaling() {
    let code = new_exporter().number_format(&parse(r##"{ "scale": 100, "decimals": 0, "suffix": "%", "negative": "minus" }"##));


    assert_eq!(code, "#,##0%");
}

#[test]
fn a_custom_separator_exports_as_locale_placeholders_and_reports_a_gap() {
        let exporter = new_exporter();

    let code = exporter.number_format(&parse(r##"{ "decimals": 2, "separator": ".", "decimal": ",", "suffix": " €", "negative": "minus" }"##));


    assert_eq!(code, "#,##0.00\" €\"");
    assert!(exporter.gaps().iter().any(|gap| gap.contains("custom number separator")));
}

#[test]
fn a_stacked_chart_becomes_one_series_per_row_with_its_color_and_the_unset_legend_is_removed() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 430, 380], "type": "stacked_column", "categories": ["2024", "2025"],
  "series": [{ "name": "Space", "values": [3796, null] }], "series_colors": [{ "theme": "accent1" }],
  "gap_width": 80, "value_axis.visible": false } }"##);

    let result = new_exporter().chart(&item);


    should_match(&result["series_list"], r##"[{ "index": 0, "name": "Space", "chart_type": "stacked_column",
  "default_data_point": { "fill": { "scheme": "accent1" } }, "delete_all_data_labels": true }]"##);
    should_match(&result["chart_data"], r##"{ "0:2024": { "0:Space": 3796 }, "1:2025": {} }"##);
    should_match(&result["primary_value_axis"]["is_deleted"], "true");
    should_match(&result["remove_chart_legend"], "true");
    should_match(&result["gap_width"], "80");
}

#[test]
fn a_pie_sends_the_angle_its_first_slice_starts_at() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 430, 380], "type": "pie", "categories": ["Founder", "Class A"],
  "series": [{ "name": "Vote", "values": [50.1, 49.9] }], "series_colors": [{ "theme": "accent1" }],
  "first_slice_angle": 180 } }"##);

    let result = new_exporter().chart(&item);


    should_match(&result["first_slice_angle"], "180");
}

#[test]
fn a_stacked_bar_chart_sends_its_categories_last_first_so_powerpoint_draws_the_first_on_top() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 430, 380], "type": "stacked_bar", "categories": ["2024", "2025"],
  "series": [{ "name": "Space", "values": [3796, 4086] }, { "name": "AI", "values": [2620, 3201] }] } }"##);

    let result = new_exporter().chart(&item);


    assert_eq!(names(&result), ["Space", "AI"]);
    should_match(&result["chart_data"], r##"{ "0:2025": { "0:Space": 4086, "1:AI": 3201 }, "1:2024": { "0:Space": 3796, "1:AI": 2620 } }"##);
}

#[test]
fn a_clustered_bar_chart_also_sends_its_series_last_first_keeping_each_series_color() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 430, 380], "type": "clustered_bar", "categories": ["Operating"],
  "series": [{ "name": "2024", "values": [5776] }, { "name": "2025", "values": [6785] }],
  "series_colors": [{ "theme": "accent1" }, { "theme": "accent2" }] } }"##);

    let result = new_exporter().chart(&item);


    let series: Value = result["series_list"].as_array().unwrap().iter()
        .map(|entry| json!([entry["index"], entry["name"], entry["default_data_point"]["fill"]])).collect();
    should_match(&series, r##"[[0, "2025", { "scheme": "accent2" }], [1, "2024", { "scheme": "accent1" }]]"##);
    should_match(&result["chart_data"], r##"{ "0:Operating": { "0:2025": 6785, "1:2024": 5776 } }"##);
}

#[test]
fn an_outline_goes_as_a_border_on_the_series_and_on_each_point_with_its_own() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 430, 380], "type": "clustered_column", "categories": ["2024", "2025"],
  "series": [{ "name": "Option", "values": [3796, 4086],
    "outline": { "outline.color": { "theme": "dark1" }, "outline.width": 0.75, "outline.dash": "dash" },
    "points": { "points.2024.outline": "none", "points.2025.color": { "none": true },
      "points.2025.outline.color": { "theme": "dark1" }, "points.2025.outline.width": 2,
      "points.2025.outline.dash": "dash" } },
    { "name": "AI", "values": [2620, 1237], "points": { "points.2025.outline.color": { "theme": "dark1" },
      "points.2025.outline.width": 1 } }],
  "series_colors": [{ "theme": "accent1" }, { "theme": "accent2" }] } }"##);

    let series = new_exporter().chart(&item)["series_list"].clone();


    should_match(&series[0]["default_data_point"], r##"{ "fill": { "scheme": "accent1" }, "border": { "color": { "scheme": "dk1" }, "weight": 0.75,
  "dash_type": "dash" } }"##);
    should_match(&series[0]["data_points"], r##"[{ "index": 0, "border": { "color": "transparent" } },
  { "index": 1, "fill": "transparent", "border": { "color": { "scheme": "dk1" }, "weight": 2,
    "dash_type": "dash" } }]"##);
    should_match(&series[1]["data_points"], r##"[{ "index": 1, "border": { "color": { "scheme": "dk1" }, "weight": 1 } }]"##);
}

#[test]
fn a_points_own_color_goes_as_a_data_point_at_its_category_as_sent() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 430, 380], "type": "clustered_bar", "categories": ["2024", "2025", "2026"],
  "series": [{ "name": "Space", "values": [3796, 4086, 4400],
    "points": { "points.2024.color": { "theme": "accent3" } } }],
  "series_colors": [{ "theme": "accent1" }] } }"##);

    let result = new_exporter().chart(&item);


    let series = &result["series_list"][0];
    should_match(&series["default_data_point"], r##"{ "fill": { "scheme": "accent1" } }"##);
    should_match(&series["data_points"], r##"[{ "index": 2, "fill": { "scheme": "accent3" } }]"##);
}

#[test]
fn a_date_axis_goes_as_a_timeline_with_its_pattern_as_its_number_format_and_a_fixed_step_as_its_units() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 430, 380], "type": "line", "categories": ["2026-01-02", "2026-01-05"],
  "series": [{ "name": "S&P", "values": [100, 101.5] }], "category_axis.format": "day",
  "category_axis.step": "7 days", "value_axis.step": 5, "data_labels.show": "value",
  "data_labels.bold": true } }"##);
    let mut exporter = new_exporter();
    exporter.formats = parse(r##"{ "day": { "date": "MMM-D-'YY" } }"##);

    let result = exporter.chart(&item);


    should_match(&result["category_axis_type"], "\"timeline\"");
    should_match(&result["primary_category_axis"], r##"{ "labels_text_style": {}, "label_position": "low", "number_format": "mmm\\-d\\-\\'yy", "units": 7,
  "major_time_unit": "days" }"##);
    should_match(&result["primary_value_axis"]["units"], "5");
    assert!(result["primary_value_axis"].get("is_units_auto").is_none());
    should_match(&result["series_list"][0]["default_data_label"]["default_text_style_for_all_runs"]["is_bold"],
      "true");
}

#[test]
fn a_lines_points_go_as_markers_of_their_own_over_the_series_and_leave_its_line_alone() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 430, 380], "type": "line", "categories": ["2024", "2025"],
  "series": [{ "name": "S", "values": [1, 4], "markers": { "markers.shape": "circle", "markers.size": 5 },
    "points": { "points.2024.color": { "theme": "accent3" }, "points.2025.markers.shape": "square",
      "points.2025.markers.fill": { "theme": "light1" } } }],
  "series_colors": [{ "theme": "accent1" }] } }"##);

    let result = new_exporter().chart(&item);


    let series = &result["series_list"][0];
    assert!(series["data_points"].is_null());
    should_match(&series["marker_list"], r##"[{ "index": 0, "marker_type": "circle", "size": 5, "marker_shape_style": { "border_weight": 2.25,
    "border_color": { "scheme": "accent3" }, "fill": { "scheme": "accent3" } } },
  { "index": 1, "marker_type": "square", "size": 5, "marker_shape_style": { "border_weight": 2.25,
    "border_color": { "scheme": "accent1" }, "fill": { "scheme": "lt1" } } }]"##);
}

#[test]
fn a_points_own_labels_go_as_data_labels_by_index_and_a_hidden_one_shows_nothing() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 430, 380], "type": "clustered_column", "categories": ["2023", "2024", "2025"],
  "series": [{ "name": "S", "values": [1, 2, 4],
    "labels": { "data_labels.show": "value", "data_labels.position": "center",
      "data_labels.color": { "theme": "light1" } },
    "points": { "points.2023.data_labels.show": "none", "points.2025.data_labels.show": "value",
      "points.2025.data_labels.position": "outside", "points.2025.data_labels.color": { "theme": "accent3" },
      "points.2025.data_labels.bold": true } }],
  "text.color": { "theme": "dark1" } } }"##);

    let result = new_exporter().chart(&item);


    let series = &result["series_list"][0];
    should_match(&series["data_labels"], r##"[{ "index": 0, "show_value": false },
  { "index": 2, "show_value": true, "dock": "outside_end", "text_component": { "paragraph_list": [{ "index": 0,
    "runs": [{ "index": 0, "text_style": { "font_color": { "scheme": "accent3" }, "is_bold": true } }] }] } }]"##);
}

#[test]
fn a_points_label_on_a_series_without_labels_shows_alone_in_the_charts_text() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 430, 380], "type": "line", "categories": ["2024", "2025"],
  "series": [{ "name": "S", "values": [1, 4], "labels": { "data_labels.show": "none" },
    "points": { "points.2025.data_labels.show": "value", "points.2025.data_labels.position": "above" } }],
  "text.font": { "theme": "body" }, "text.size": 10, "text.color": { "theme": "dark1" } } }"##);

    let result = new_exporter().chart(&item);


    let series = &result["series_list"][0];
    should_match(&series["delete_all_data_labels"], "true");
    should_match(&series["data_labels"], r##"[{ "index": 1, "show_value": true, "dock": "above", "text_component": { "paragraph_list": [{ "index": 0,
    "runs": [{ "index": 0, "text_style": { "font_family": "+mn-lt", "font_size": 10,
      "font_color": { "scheme": "dk1" }, "is_bold": false } }] }] } }]"##);
}

#[test]
fn a_reversed_value_axis_is_a_gap() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 430, 380], "type": "clustered_column", "categories": ["2024"],
  "series": [{ "name": "S", "values": [4] }], "value_axis.reverse": true } }"##);
    let exporter = new_exporter();

    exporter.chart(&item);


    assert!(exporter.gaps().contains(&"a reversed value axis isn't exported, so it runs bottom up in PowerPoint".to_string()));
}

#[test]
fn a_category_axis_without_labels_keeps_its_line_and_drops_its_labels() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 430, 380], "type": "clustered_column", "categories": ["2024"],
  "series": [{ "name": "S", "values": [4] }], "category_axis.labels": false } }"##);

    let result = new_exporter().chart(&item);


    should_match(&result["primary_category_axis"], r##"{ "labels_text_style": {}, "label_position": "none" }"##);
}

#[test]
fn a_category_axis_stroke_goes_as_the_axis_line() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 430, 380], "type": "clustered_column", "categories": ["2024"],
  "series": [{ "name": "S", "values": [4] }], "category_axis.stroke.color": { "theme": "dark1" },
  "category_axis.stroke.width": 1.5 } }"##);

    let result = new_exporter().chart(&item);


    should_match(&result["primary_category_axis"]["axis_box_shape_style"],
      r##"{ "border_color": { "scheme": "dk1" }, "border_weight": 1.5 }"##);
}

#[test]
fn a_series_drawn_in_no_color_loses_its_legend_entry() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 430, 380], "type": "stacked_column", "categories": ["2024"],
  "series": [{ "name": "Americas", "values": [4] }, { "name": "Total", "values": [4] }], "legend": "bottom",
  "series_colors": [{ "theme": "accent1" }, { "none": true }] } }"##);

    let result = new_exporter().chart(&item);


    should_match(&result["chart_legend"]["legend_entries"], r##"[{ "index": 1, "delete": true }]"##);
}

#[test]
fn a_lines_markers_are_outlined_in_its_color_and_filled_with_it_unless_they_name_a_fill() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 430, 380], "type": "line", "categories": ["2024"],
  "series": [
    { "name": "Space", "values": [4], "type": "line", "secondary": false },
    { "name": "AI", "values": [3], "type": "line", "secondary": false, "labels": {},
      "markers": { "markers.shape": "circle", "markers.size": 7, "markers.fill": { "theme": "light1" } } }
  ],
  "series_colors": [{ "theme": "accent1" }, { "theme": "accent2" }], "markers.shape": "square",
  "markers.size": 5 } }"##);

    let series = new_exporter().chart(&item)["series_list"].clone();


    should_match(&series[0]["default_marker"], r##"{ "marker_type": "square", "size": 5, "marker_shape_style": { "border_weight": 2.25,
  "border_color": { "scheme": "accent1" }, "fill": { "scheme": "accent1" } } }"##);
    should_match(&series[1]["default_marker"], r##"{ "marker_type": "circle", "size": 7, "marker_shape_style": { "border_weight": 2.25,
  "border_color": { "scheme": "accent2" }, "fill": { "scheme": "lt1" } } }"##);
}

#[test]
fn a_dashed_line_is_dashed_in_its_color() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 430, 380], "type": "line", "categories": ["2024"],
  "series": [{ "name": "Target", "values": [4], "type": "line", "secondary": false, "dash": "dot" }],
  "series_colors": [{ "theme": "accent1" }] } }"##);

    let series = new_exporter().chart(&item)["series_list"].clone();


    should_match(&series[0]["default_data_point"], r##"{ "border": { "color": { "scheme": "accent1" }, "weight": 2.25, "dash_type": "dot" } }"##);
}

#[test]
fn a_lines_labels_left_or_right_of_its_points_dock_there() {
    for position in ["left", "right"] {
        let item = json!({ "properties": { "frame": [40, 100, 430, 380], "type": "line", "categories": ["2024"],
            "series": [{ "name": "Close", "values": [4], "type": "line", "secondary": false,
                "labels": { "data_labels.show": "value", "data_labels.position": position } }],
            "series_colors": [{ "theme": "accent1" }] } });

        let result = new_exporter().chart(&item);

        assert_eq!(result["series_list"][0]["default_data_label"]["dock"], position);
    }
}

#[test]
fn a_line_over_columns_goes_on_the_secondary_axis_and_a_total_as_a_line_in_no_color_labelled_above() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 430, 380], "type": "stacked_column", "categories": ["2024"],
  "series": [
    { "name": "Americas", "values": [4], "type": "column", "secondary": false },
    { "name": "Total", "values": [4], "type": "total", "secondary": false,
      "labels": { "data_labels.show": "value", "data_labels.position": "outside", "data_labels.bold": true } },
    { "name": "Margin", "values": [0.2], "type": "line", "secondary": true,
      "labels": { "data_labels.show": "none" } }
  ],
  "legend": "bottom",
  "series_colors": [{ "theme": "accent1" }, { "theme": "accent2" }, { "theme": "accent3" }],
  "data_labels.show": "value", "data_labels.color": { "theme": "light1" }, "secondary_axis.visible": true,
  "secondary_axis.max": 1, "secondary_axis.format": "percent" } }"##);
    let mut exporter = new_exporter();
    exporter.formats = parse(r##"{ "percent": { "scale": 100, "suffix": "%" } }"##);

    let result = exporter.chart(&item);


    let series = &result["series_list"];
    should_match(&series[0]["chart_type"], "\"stacked_column\"");
    should_match(&series[0]["default_data_label"]["default_text_style_for_all_runs"],
      r##"{ "font_color": { "scheme": "lt1" } }"##);
    should_match(&series[1]["chart_type"], "\"line\"");
    should_match(&series[1]["default_data_point"], r##"{ "border": { "color": "transparent" } }"##);
    should_match(&series[1]["default_marker"], r##"{ "marker_type": "none" }"##);
    should_match(&series[1]["default_data_label"]["dock"], "\"above\"");
    should_match(&series[1]["default_data_label"]["default_text_style_for_all_runs"], r##"{ "is_bold": true }"##);
    should_match(&series[2]["chart_type"], "\"line\"");
    should_match(&series[2]["uses_secondary_axis"], "true");
    should_match(&series[2]["delete_all_data_labels"], "true");
    should_match(&series[2]["default_data_point"], r##"{ "border": { "color": { "scheme": "accent3" }, "weight": 2.25 } }"##);
    should_match(&result["secondary_value_axis"]["max"], "1");
    should_match(&result["secondary_value_axis"]["number_format"], "\"#,##0%;(#,##0%)\"");
    should_match(&result["secondary_category_axis"], r##"{ "is_deleted": true }"##);
    should_match(&result["chart_legend"]["legend_entries"], r##"[{ "index": 1, "delete": true }]"##);
    assert!(exporter.gaps().is_empty());
}

#[test]
fn a_waterfall_goes_as_one_series_with_its_totals_as_subtotals_and_each_bar_colored_by_its_kind() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 430, 380], "type": "waterfall",
  "categories": ["Revenue", "COGS", "Gross Profit", "Rebate"], "totals": ["Revenue", "Gross Profit"],
  "series": [{ "name": "Value", "values": [500, -200, 300, 20], "type": "column", "secondary": false,
    "points": { "points.Rebate.color": { "theme": "accent6" } } }],
  "series_colors": [{ "theme": "accent1" }, { "theme": "accent2" }, { "theme": "accent3" }],
  "data_labels.show": "value", "data_labels.position": "outside", "legend": "bottom", "gap_width": 50,
  "connector_lines": false, "category_axis.visible": true, "category_axis.labels": true } }"##);
    let exporter = new_exporter();

    let result = exporter.chart(&item);


    should_match(&result["series_list"], r##"[{ "index": 0, "name": "Value", "chart_type": "waterfall", "subtotal_indices": [0, 2],
  "data_points": [{ "index": 0, "fill": { "scheme": "accent3" } },
    { "index": 1, "fill": { "scheme": "accent2" } }, { "index": 2, "fill": { "scheme": "accent3" } },
    { "index": 3, "fill": { "scheme": "accent6" } }],
  "default_data_label": { "show_value": true, "dock": "outside_end", "default_text_style_for_all_runs": {} } }]"##);
    should_match(&result["connector_lines"], "false");
    should_match(&result["gap_width"], "50");
    should_match(&result["primary_category_axis"]["label_position"], "\"next_to\"");
    should_match(&result["chart_legend"], r##"{ "dock": "bottom", "overlay": false, "text_style": {} }"##);
    assert!(exporter.gaps().is_empty());
}

#[test]
fn a_waterfall_points_own_label_goes_by_index_without_its_style_which_is_a_gap() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 430, 380], "type": "waterfall", "categories": ["Start", "End"],
  "totals": ["Start", "End"],
  "series": [{ "name": "Value", "values": [500, 500], "type": "column", "secondary": false,
    "labels": { "data_labels.show": "value", "data_labels.position": "inside" },
    "points": { "points.End.data_labels.show": "value", "points.End.data_labels.position": "outside",
      "points.End.data_labels.bold": true } }],
  "data_labels.show": "value", "data_labels.position": "inside" } }"##);
    let exporter = new_exporter();

    let result = exporter.chart(&item);


    should_match(&result["series_list"][0]["data_labels"], r##"[{ "index": 1, "show_value": true, "dock": "outside_end" }]"##);
    assert_eq!(
        exporter.gaps(),
        ["a waterfall point's label in a color or boldness of its own exports in its series', as editide can't yet style \
          one waterfall label"]
    );
}

#[test]
fn an_empty_cell_keeps_its_paragraphs_size_in_an_empty_run_so_its_row_is_as_tall_as_the_preview_draws() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 400, 300], "size": 14, "widths": [200], "heights": [null],
  "cells": [{ "row": 1, "column": 1, "rows": 1, "columns": 1, "properties": {},
    "paragraphs": [{ "level": 0, "properties": { "size": 13, "bold": true }, "runs": [] }] }] } }"##);

    let (element, _) = new_exporter().table(&item);


    let runs = &element["rows"][0]["cells"][0]["text_component"]["paragraph_list"][0]["runs"];
    should_match(&runs[0]["text"], "\"\"");
    should_match(&runs[0]["text_style"]["font_size"], "13");
    should_match(&runs[0]["text_style"]["is_bold"], "true");
}

#[test]
fn a_tables_row_sizes_and_merges_wait_for_the_second_edit_and_its_cells_carry_their_own_borders() {
        let cell = |row: i32, column: i32, rows: i32, properties: Value| {
        json!({ "row": row, "column": column, "rows": rows, "columns": 1, "properties": properties,
            "paragraphs": [{ "level": 0, "properties": {},
                "runs": [{ "text": format!("{row}.{column}"), "properties": {} }] }] })
    };
    let bordered = json!({ "border_bottom.color": { "theme": "dark1" }, "border_bottom.width": 2 });
    let item = json!({ "properties": { "frame": [40, 100, 400, 300], "header_rows": 1, "widths": [200, 200],
        "heights": [null, null, 30], "cells": [cell(1, 1, 1, json!({})), cell(1, 2, 1, json!({})),
            cell(2, 1, 2, bordered), cell(2, 2, 1, json!({})), cell(3, 2, 1, json!({}))] } });

    let (element, fix) = new_exporter().table(&item);

    assert_eq!(element["rows"].as_array().unwrap().len(), 3);
    should_match(&element["rows"][1]["cells"][0]["style"]["borders"]["bottom"],
      r##"{ "color": { "scheme": "dk1" }, "weight": 2 }"##);
    should_match(&element["rows"][2]["cells"][0]["text"], "\"\"");
    should_match(&fix, r##"[{ "index": 0, "minimize_row_whitespace": true },
  { "index": 1, "minimize_row_whitespace": true, "cells": [{ "index": 0, "row_span": 2 }] },
  { "index": 2, "height": 30 }]"##);
}

#[test]
fn a_cells_left_and_right_borders_go_on_its_cell() {
        let item = parse(r##"{ "properties": { "frame": [40, 100, 400, 300], "widths": [200], "heights": [null],
  "cells": [{ "row": 1, "column": 1, "rows": 1, "columns": 1,
    "properties": { "border_left.color": { "theme": "dark1" }, "border_left.width": 1,
      "border_right.color": { "theme": "dark1" }, "border_right.width": 0.75, "border_right.dash": "dot" },
    "paragraphs": [] }] } }"##);

    let (element, _) = new_exporter().table(&item);


    should_match(&element["rows"][0]["cells"][0]["style"]["borders"], r##"{ "left": { "color": { "scheme": "dk1" }, "weight": 1 },
  "right": { "color": { "scheme": "dk1" }, "weight": 0.75, "dash_type": "dot" } }"##);
}

#[test]
fn a_placeholder_a_slide_moves_off_its_layout_frame_is_moved_there() {
        let layout = parse(r##"{ "properties": { "frame": [74.18, 392, 760, 100] }, "paragraphs": [{}] }"##);
    let slide = parse(r##"{ "properties": { "frame": [81, 392, 760, 90] }, "paragraphs": [] }"##);

    let fill = placeholder_fill(&json!(2), &slide, &layout);


    should_match(&fill, r##"{ "id": 2, "text_component": { "paragraph_list": [] },
  "position": { "left": 81, "top": 392 }, "size": { "width": 760, "height": 90 } }"##);
}

#[test]
fn a_placeholder_on_its_layout_frame_is_left_where_the_layout_puts_it() {
        let layout = parse(r##"{ "properties": { "frame": [74.18, 392, 760, 100] }, "paragraphs": [{}] }"##);
    let slide = parse(r##"{ "properties": { "frame": [74.18, 392, 760, 100] }, "paragraphs": [] }"##);

    let fill = placeholder_fill(&json!(2), &slide, &layout);


    should_match(&fill, r##"{ "id": 2, "text_component": { "paragraph_list": [] } }"##);
}

#[test]
fn a_deck_takes_the_presentation_size_and_keeps_the_rest_of_its_package() {
    let fixture = DeckFixture::new();
    let deck = fixture.path_to("deck.pptx");
    let blank = include_bytes!("../../../../src/Pintura/Resources/blank.pptx");
    fs::write(&deck, blank).unwrap();
    let before = common::entries(&deck);

    package::resize(&deck, [1088.0, 612.0]).unwrap();

    let after = common::entries(&deck);
    let xml = String::from_utf8(after["ppt/presentation.xml"].clone()).unwrap();
    assert!(xml.contains(r#"<p:sldSz cx="13817600" cy="7772400"/>"#), "{xml}");
    assert!(xml.contains(r#"<p:notesSz cx="6858000" cy="9144000"/>"#), "{xml}");
    assert_eq!(before.keys().collect::<Vec<_>>(), after.keys().collect::<Vec<_>>());
    assert!(before.iter().all(|(name, bytes)| name == "ppt/presentation.xml" || after[name] == *bytes));
}

#[test]
fn a_title_drawn_over_an_element_moves_up_the_slides_order_with_the_elements_around_it() {
    let fixture = DeckFixture::new();
    fixture.write(
        "deck/slides/one.yaml",
        r#"
layout: cover
title: Hello
placeholders:
  subtitle: ${footer}
elements:
  - id: band
    shape: rectangle
    frame: [0, 0, 960, 540]
  - title
  - id: note
    text: On top
    frame: [60, 400, 400, 40]
"#,
    );
    let tools = BlandTools {
        slide_read: Some(json!({ "text_elements": [
            { "id": 2, "is_placeholder": true, "placeholder": { "role": "title" },
                "position": { "left": 60, "top": 190 } },
            { "id": 3, "is_placeholder": true, "placeholder": { "role": "body" },
                "position": { "left": 60, "top": 290 } }
        ] })),
        ..Default::default()
    };

    Exporter::write(&fixture.load(), &fixture.path_to("out/deck.pptx"), &tools, &options()).unwrap();

    let edits = tools.inputs("edit_slide");
    let edit = &edits.iter().find(|input| !input["slide"]["shape_elements_to_add"].is_null()).unwrap()["slide"];
    assert_eq!(edit["shape_elements_to_add"][0]["position"]["z_index"], 1);
    assert_eq!(edit["text_elements_to_add"][0]["position"]["z_index"], 3);
    let fill = |id: i32| edit["text_elements"].as_array().unwrap().iter().find(|fill| fill["id"] == id).unwrap();
    assert_eq!(fill(2)["position"]["z_index"], 2);
    assert!(fill(3)["position"].is_null());
}

#[test]
fn an_exported_deck_is_titled_by_the_presentation_and_names_no_author_or_add_in() {
    let fixture = DeckFixture::new();
    fixture.write(
        "deck/presentation.yaml",
        "name: Profit & loss\ntheme: ../theme\nfields:\n  footer: Confidential\nslides:\n  - one\n",
    );
    let output = fixture.path_to("out/deck.pptx");
    let before = chrono::Utc::now().timestamp() - 1;

    Exporter::write(&fixture.load(), &output, &BlandTools::default(), &options()).unwrap();

    let entries = common::entries(&output);
    let core = String::from_utf8(entries["docProps/core.xml"].clone()).unwrap();
    assert!(core.contains("<dc:title>Profit &amp; loss</dc:title>"), "{core}");
    assert_eq!(core.matches("<dc:title").count(), 1);
    assert!(!core.contains("creator") && !core.contains("lastModifiedBy"), "{core}");
    for name in ["created", "modified"] {
        let start = format!(r#"<dcterms:{name} xsi:type="dcterms:W3CDTF">"#);
        let (_, rest) = core.split_once(&start).unwrap_or_else(|| panic!("no {name} in {core}"));
        let date = chrono::DateTime::parse_from_rfc3339(rest.split_once('<').unwrap().0).unwrap();
        assert!(date.timestamp() > before);
    }
    assert!(!entries.keys().any(|name| name.contains("webextension")));
}

#[test]
fn a_deck_exported_again_keeps_when_it_was_created_and_drops_who_saved_it() {
    let fixture = DeckFixture::new();
    let deck = fixture.path_to("deck.pptx");
    common::write_package(&deck, "docProps/core.xml", r#"<?xml version="1.0"?><cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:t="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>Old</dc:title><dc:creator>Someone</dc:creator><cp:lastModifiedBy>Someone</cp:lastModifiedBy><cp:revision>3</cp:revision><t:created xsi:type="t:W3CDTF">2020-01-02T03:04:05Z</t:created></cp:coreProperties>"#);

    package::describe(&deck, "New").unwrap();

    let core = String::from_utf8(common::entries(&deck)["docProps/core.xml"].clone()).unwrap();
    assert!(!core.contains("Old") && !core.contains("Someone"), "{core}");
    assert!(core.contains("<cp:revision>3</cp:revision>"), "{core}");
    assert!(core.contains(">2020-01-02T03:04:05Z</dcterms:created>"), "{core}");
    assert!(core.contains(r#"<dcterms:created xmlns:dcterms="http://purl.org/dc/terms/""#), "{core}");
}

#[test]
fn an_svg_is_drawn_at_its_own_proportions_at_four_pixels_a_point_of_its_largest_use() {
    let folder = DeckFixture::new();
    folder.write("media/logo.svg", r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 24"></svg>"#);
    folder.write("media/photo.png", "not drawn");
    let picture = |file: &str, frame: [i32; 4]| {
        json!({ "kind": "picture", "properties": { "picture": file, "frame": frame } })
    };
    let deck = json!({
        "layouts": [{ "items": [picture("media/logo.svg", [0, 0, 64, 24])] }],
        "slides": [{ "items": [picture("media/logo.svg", [0, 0, 128, 48]),
            picture("media/photo.png", [0, 0, 100, 100])] }],
    });

    let sizes = svg_sizes(&deck, &folder.root);

    assert_eq!(sizes.into_iter().collect::<Vec<_>>(), [(folder.path_to("media/logo.svg"), (512, 192))]);
}

#[test]
fn an_svg_stretched_into_a_frame_is_drawn_to_cover_it_and_never_beyond_4096_pixels() {
    let folder = DeckFixture::new();
    folder.write("logo.svg", r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="24"></svg>"#);
    let size = |frame: [i32; 4]| {
        let deck = json!({ "slides": [{ "items": [
            { "kind": "picture", "properties": { "picture": "logo.svg", "frame": frame } }] }] });
        svg_sizes(&deck, &folder.root)[0]
    };

    assert_eq!(size([0, 0, 64, 64]), (683, 256));
    assert_eq!(size([0, 0, 6400, 2400]), (4096, 1536));
}

#[test]
fn a_fresh_export_starts_from_a_blank_deck_of_one_layout_and_lists_its_layouts_once() {
    let fixture = DeckFixture::new();
    let output = fixture.path_to("out/deck.pptx");
    let tools = BlandTools::default();

    Exporter::write(&fixture.load(), &output, &tools, &options()).unwrap();

    let layouts = |name: &&String| name.starts_with("ppt/slideLayouts/slideLayout");
    assert_eq!(common::entries(&output).keys().filter(layouts).count(), 1);
    assert_eq!(tools.count("list_slide_layouts"), 1);
    assert_eq!(tools.count("list_slides"), 0);
    assert_eq!(tools.count("delete_layout"), 1);
}

#[test]
fn leftover_runs_and_table_rows_are_fixed_in_one_read_and_one_edit_after_the_add() {
    let fixture = DeckFixture::new();
    fixture.write(
        "deck/slides/two.yaml",
        r#"
layout: content
elements:
  - id: note
    text: "**Bold** then plain\n\nOne run"
    frame: [60, 100, 400, 80]
  - id: grid
    table: grid
    frame: [60, 300, 400, 80]
"#,
    );
    fixture.write("deck/tables/grid.yaml", "data: grid.csv");
    fixture.write("deck/tables/grid.csv", "a,b\nc,d");
    let tools = BlandTools {
        slide_read: Some(json!({
            "text_elements": [{ "id": 8, "position": { "left": 60, "top": 100, "z_index": 0 } }],
            "table_elements": [{ "id": 9, "position": { "left": 60, "top": 300, "z_index": 1 } }],
        })),
        ..Default::default()
    };

    Exporter::write(&fixture.load(), &fixture.path_to("out/deck.pptx"), &tools, &options()).unwrap();

    // The slide is read to place its placeholders, edited to add its elements, then read and edited once to fix them.
    let calls = tools.calls();
    let last = calls.iter().rposition(|call| call == "add_slide").unwrap();
    let after: Vec<&String> = calls[last + 1..].iter().take_while(|call| *call != "delete_slides").collect();
    assert_eq!(after, ["read_slide", "edit_slide", "read_slide", "edit_slide"]);
    let edits = tools.inputs("edit_slide");
    let fix = &edits.last().unwrap()["slide"];
    assert_eq!(fix["text_elements"][0]["id"], 8);
    assert_eq!(fix["table_elements"][0]["id"], 9);
}

#[test]
fn a_slides_own_background_is_set_on_its_slide() {
    let fixture = DeckFixture::new();
    fixture.write("deck/slides/two.yaml", "layout: content\nbackground: \"#091024\"");
    let tools = BlandTools::default();

    Exporter::write(&fixture.load(), &fixture.path_to("out/deck.pptx"), &tools, &options()).unwrap();

    let edits = tools.inputs("edit_slide");
    let edits: Vec<&Value> = edits.iter().filter(|input| !input["slide_index"].is_null()).collect();
    assert_eq!(edits.len(), 2);
    assert!(edits[0]["slide"]["background"].is_null());
    should_match(&edits[1]["slide"]["background"], r##"{ "color": { "rgb": "#091024" } }"##);
}

#[test]
fn the_export_draws_a_filled_svg_in_its_color_resolved_against_the_theme() {
    let deck = json!({ "theme": { "colors": { "accent1": "#4472C4" } } });

    let fills = [
        json!({ "fill": { "theme": "accent1", "lighter": 40 } }),
        json!({ "fill": { "hex": "#C00000" } }),
        json!({}),
    ]
    .map(|properties| picture_fill(&properties, &deck));

    assert_eq!(fills, [Some("#8FAADC".to_string()), Some("#C00000".to_string()), None]);
}
