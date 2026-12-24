mod common;

use common::DeckFixture;
use pintura_cli::{BoxMeasure, Checks, FontSetting, HeadlessRunner, Measurement};
use pintura_model::Color;
use pintura_scene::{PayloadBuilder, SceneCell, SceneItem, SceneValue, StrokePayload};

fn cell(item: &SceneItem, row: i32, column: i32) -> &SceneCell {
    item.table.as_ref().unwrap().cells.iter().find(|cell| cell.row == row && cell.column == column).unwrap()
}

fn text(cell: &SceneCell) -> String {
    cell.paragraphs.iter().map(|paragraph| paragraph.plain_text()).collect::<Vec<_>>().join("\n")
}

fn value<'a>(cell: &'a SceneCell, key: &str) -> &'a SceneValue {
    &cell.properties[key].value
}

#[test]
fn columns_without_a_width_share_what_the_others_leave_of_the_frame() {
    let deck = DeckFixture::new();
    deck.table("data: results.csv\ncolumns:\n  - { width: 280 }");

    let table = deck.item("table", "results").table.unwrap();

    let widths: Vec<f64> = table.widths.iter().map(|width| width.value.as_f64().unwrap()).collect();
    assert_eq!(widths, [280.0, 300.0, 300.0]);
    assert_eq!(
        table.widths[0].origin.as_ref().unwrap().to_string(),
        "deck/tables/results.yaml:3 columns[1].width"
    );
    assert_eq!(table.widths[1].origin, None);
}

#[test]
fn formatting_layers_from_the_table_style_through_columns_rows_and_cells() {
    let deck = DeckFixture::new();
    deck.table(
        r#"data: results.csv
style: plain
header_rows: 1
columns:
  - { color: muted }
  - { align: right }
  - { align: right }
rows:
  4: { style: total, italic: true }
cells:
  - { row: 1, column: 2, align: center, style: emphasis }
"#,
    );

    let item = deck.item("table", "results");

    let header = cell(&item, 1, 2);
    assert_eq!(
        cell(&item, 1, 3).properties["bold"].origin.as_ref().unwrap().to_string(),
        "theme/styles.yaml:46 tables.plain.header.bold"
    );
    assert_eq!(value(header, "color"), &Color::theme("accent1").into());
    assert_eq!(value(header, "align"), &"center".into());
    assert_eq!(value(header, "fill"), &Color::theme("light2").into());
    assert_eq!(value(cell(&item, 1, 3), "align"), &"right".into());
    assert_eq!(value(cell(&item, 2, 1), "color"), &Color::named("muted").into());
    let total = cell(&item, 4, 1);
    assert_eq!(value(total, "row_style"), &"total".into());
    assert_eq!(total.properties["italic"].origin.as_ref().unwrap().file, "deck/tables/results.yaml");
    assert_eq!(value(total, "border_bottom.width"), &2.0.into());
    assert!(!total.properties.contains_key("fill"));
}

#[test]
fn a_row_style_outranks_a_column_so_a_header_keeps_its_look_over_a_column_styled_for_its_values() {
    let deck = DeckFixture::new();
    deck.table(
        r#"data: results.csv
style: plain
header_rows: 1
columns:
  - { bold: false }
  - { style: caption, align: right }
rows:
  4: { style: total }
"#,
    );

    let item = deck.item("table", "results");

    assert_eq!(value(cell(&item, 1, 1), "bold"), &true.into());
    assert_eq!(value(cell(&item, 1, 2), "align"), &"right".into());
    assert_eq!(value(cell(&item, 2, 1), "bold"), &false.into());
    assert_eq!(value(cell(&item, 2, 2), "color"), &Color::named("muted").into());
    assert_eq!(value(cell(&item, 4, 1), "bold"), &true.into());
}

#[test]
fn banding_fills_every_second_body_row_without_a_row_style() {
    let deck = DeckFixture::new();
    deck.table_with_csv(
        "data: results.csv\nstyle: plain\nheader_rows: 1\nrows:\n  5: { style: total }",
        "segment,2025\nSpace,1\nAI,2\nOther,3\nTotal,4\nMore,5",
    );

    let item = deck.item("table", "results");

    let fills: Vec<String> = (2..=6)
        .map(|row| cell(&item, row, 1).fill().map_or("-".to_string(), |fill| fill.to_string()))
        .collect();
    assert_eq!(fills, ["-", "light2 lighter 50", "-", "-", "-"]);
}

#[test]
fn a_number_is_spelled_by_its_format_and_a_negative_takes_the_formats_style() {
    let deck = DeckFixture::new();
    deck.table_with_csv(
        r#"data: results.csv
header_rows: 1
columns:
  - {}
  - { format: billions }
  - { format: billions }
rows:
  4: { format: dollars }
cells:
  - { row: 2, column: 3, format: dollars }
"#,
        "segment,2024,2025\nSpace,3796,4086\nAI,2620,-3201\nTotal,6416,-885\nNote,n/a,",
    );

    let item = deck.item("table", "results");

    assert_eq!(text(cell(&item, 1, 2)), "2024");
    assert_eq!(text(cell(&item, 2, 2)), "$3.8B");
    assert_eq!(text(cell(&item, 2, 3)), "4,086");
    assert_eq!(text(cell(&item, 3, 3)), "($3.2B)");
    assert_eq!(value(cell(&item, 3, 3), "color"), &Color::hex("#C00000").into());
    assert_eq!(value(cell(&item, 3, 2), "color"), &Color::theme("dark1").into());
    assert_eq!(text(cell(&item, 4, 3)), "(885)");
    assert_eq!(text(cell(&item, 5, 2)), "n/a");
    assert_eq!(text(cell(&item, 5, 3)), "");
}

#[test]
fn cells_take_the_text_markup() {
    let deck = DeckFixture::new();
    deck.table_with_csv("data: results.csv", "segment,note\nSpace,\"**Launch** and [Heavy Lift]{.emphasis}\"");

    let item = deck.item("table", "results");

    let runs = &cell(&item, 2, 2).paragraphs[0].runs;
    assert_eq!(runs[0].properties["bold"].value, true.into());
    assert_eq!(runs[2].properties["color"].value, Color::theme("accent1").into());
}

#[test]
fn a_merged_cell_shows_its_first_cells_text_and_takes_the_last_rows_bottom_border() {
    let deck = DeckFixture::new();
    deck.table_with_csv(
        r#"data: results.csv
style: plain
rows:
  3: { style: total }
merge:
  - { row: 2, column: 1, rows: 2 }
"#,
        "segment,2025\nRevenue,1\n,2",
    );

    let item = deck.item("table", "results");

    let rows: Vec<i32> =
        item.table.as_ref().unwrap().cells.iter().filter(|cell| cell.column == 1).map(|cell| cell.row).collect();
    assert_eq!(rows, [1, 2]);
    let merged = cell(&item, 2, 1);
    assert_eq!((merged.rows, merged.columns), (2, 1));
    assert_eq!(text(merged), "Revenue");
    assert!(!merged.properties.contains_key("bold"));
    assert_eq!(value(merged, "border_bottom.width"), &2.0.into());
}

#[test]
fn a_cells_left_and_right_borders_merge_key_by_key_over_its_columns() {
    let deck = DeckFixture::new();
    deck.table(
        r#"data: results.csv
columns:
  - { border_right: { color: dark1, width: 0.75 } }
  - { border_left: { color: dark1, width: 1 }, border_right: { color: dark1, width: 1, dash: dot } }
cells:
  - { row: 2, column: 1, border_right: { width: 2 } }
  - { row: 2, column: 2, border_left: none }
"#,
    );

    let item = deck.item("table", "results");

    let plain = cell(&item, 1, 1);
    assert_eq!(value(plain, "border_right.width"), &0.75.into());
    assert_eq!(
        plain.properties["border_right.width"].origin.as_ref().unwrap().to_string(),
        "deck/tables/results.yaml:3 columns[1].border_right.width"
    );
    assert!(!plain.properties.contains_key("border_left.color"));
    assert_eq!(value(cell(&item, 1, 2), "border_right.dash"), &"dot".into());
    let widened = cell(&item, 2, 1);
    assert_eq!(value(widened, "border_right.width"), &2.0.into());
    assert_eq!(value(widened, "border_right.color"), &Color::theme("dark1").into());
    let cleared = cell(&item, 2, 2);
    assert_eq!(value(cleared, "border_left"), &"none".into());
    assert!(!cleared.properties.contains_key("border_left.width"));
    assert_eq!(value(cleared, "border_right.width"), &1.0.into());
}

#[test]
fn a_merge_takes_its_first_columns_left_border_and_its_last_columns_right_border() {
    let deck = DeckFixture::new();
    deck.table_with_csv(
        r#"data: results.csv
columns:
  - { border_left: { color: dark1, width: 1 }, border_right: { color: dark1, width: 1 } }
  - { border_left: { color: dark1, width: 2 }, border_right: { color: dark1, width: 2 } }
merge:
  - { row: 1, column: 1, columns: 2 }
"#,
        "segment,\nSpace,1",
    );

    let item = deck.item("table", "results");

    let merged = cell(&item, 1, 1);
    assert_eq!(value(merged, "border_left.width"), &1.0.into());
    assert_eq!(value(merged, "border_right.width"), &2.0.into());
}

#[test]
fn a_cells_top_and_bottom_borders_merge_key_by_key_over_its_rows() {
    let deck = DeckFixture::new();
    deck.table(
        r#"data: results.csv
style: plain
header_rows: 1
rows:
  4: { style: total }
cells:
  - { row: 1, column: 1, border_bottom: none }
  - { row: 2, column: 2, border_bottom: { color: dark1, width: 0.75 } }
  - { row: 4, column: 3, border_top: { width: 3 } }
"#,
    );

    let item = deck.item("table", "results");

    assert_eq!(value(cell(&item, 1, 1), "border_bottom"), &"none".into());
    assert_eq!(value(cell(&item, 1, 2), "border_bottom.width"), &1.0.into());
    assert_eq!(value(cell(&item, 2, 2), "border_bottom.width"), &0.75.into());
    assert!(!cell(&item, 2, 3).properties.contains_key("border_bottom.width"));
    let total = cell(&item, 4, 3);
    assert_eq!(value(total, "border_top.width"), &3.0.into());
    assert_eq!(value(total, "border_top.color"), &Color::theme("dark1").into());
    assert_eq!(value(cell(&item, 4, 2), "border_top.width"), &1.0.into());
}

#[test]
fn columns_wider_than_the_frame_are_an_error_in_check() {
    let deck = DeckFixture::new();
    deck.table("data: results.csv\ncolumns:\n  - { width: 400 }\n  - { width: 300 }\n  - { width: 200 }");

    let findings = Checks::geometry(&deck.load(), None);

    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!((findings[0].level.as_str(), findings[0].where_at.as_str()), ("error", "table/results"));
    assert_eq!(findings[0].message, "its columns add up to 900pt, 20pt wider than its 880pt frame");
}

#[test]
fn rows_growing_past_the_frame_are_an_error() {
    let mut grown = BoxMeasure::new("results", "table", "slide", "none", 12, vec![1, 1], 42.5, None, Some(422.5));
    grown.kind = "table".to_string();
    let measurement = Measurement { boxes: vec![grown], ..Default::default() };

    let findings = Checks::text(&measurement, &FontSetting { wsl: false, windows_fonts_visible: false }, None);

    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].level, "error");
    assert_eq!(findings[0].message, "its rows grow 42.5pt past the bottom of its frame");
}

#[test]
fn the_payload_carries_widths_and_cells_with_hex_colors() {
    let deck = DeckFixture::new();
    deck.table_with_csv(
        r#"data: results.csv
style: plain
header_rows: 1
rows:
  2: { height: 40 }
merge:
  - { row: 1, column: 2, columns: 2 }
"#,
        "segment,Year,\nSpace,3796,4086",
    );

    let table = PayloadBuilder::build(&deck.load(), 1, |path, _| path.to_string(), None)
        .slides
        .remove(0)
        .items
        .unwrap()
        .into_iter()
        .find(|item| item.id == "results")
        .unwrap()
        .table
        .unwrap();

    assert_eq!(table.widths, [880.0 / 3.0; 3]);
    assert_eq!(table.heights, [None, Some(40.0)]);
    let header = &table.cells[1];
    assert_eq!((header.row, header.column, header.columns), (1, 2, 2));
    assert_eq!(header.fill.as_deref(), Some("#E7E6E6"));
    assert_eq!(
        header.border_bottom,
        Some(StrokePayload { color: "#000000".to_string(), width: 1.0, dash: "solid".to_string() })
    );
    assert_eq!(header.text.paragraphs[0].runs[0].bold, Some(true));
    assert_eq!(table.cells.len(), 5);
}

#[test]
fn the_inspector_lists_each_cell_with_what_differs_from_the_base_text() {
    let deck = DeckFixture::new();
    deck.table("data: results.csv\nstyle: plain\nheader_rows: 1");
    let presentation = deck.load();

    let detail =
        HeadlessRunner::detail(&presentation.theme, &presentation.slides[0], &deck.item("table", "results"));

    assert!(detail.properties.iter().any(|property| property.key == "size"));
    let cells = detail.cells.unwrap();
    assert_eq!(cells[0].text, "segment");
    let keys: Vec<&str> = cells[0].properties.iter().map(|property| property.key.as_str()).collect();
    assert_eq!(keys, ["row_style", "fill", "border_bottom.color", "border_bottom.width", "bold"]);
    assert!(cells[3].properties.is_empty());
}

#[test]
fn a_date_format_spells_a_cells_iso_date() {
    let deck = DeckFixture::new();
    deck.write(
        "theme/styles.yaml",
        &DeckFixture::STYLES.replace("formats:\n", "formats:\n  month: { date: MMMM YYYY }\n"),
    );
    deck.table_with_csv(
        "data: results.csv\nheader_rows: 1\ncolumns:\n  - {}\n  - { format: month }",
        "company,renewal\nSnowflake,2025-06-30\nDatadog,Q2 2025",
    );

    let item = deck.item("table", "results");

    assert_eq!(text(cell(&item, 2, 2)), "June 2025");
    assert_eq!(text(cell(&item, 3, 2)), "Q2 2025");
}
