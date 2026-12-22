mod common;

use common::DeckFixture;

#[test]
fn a_table_reads_every_csv_row_as_a_row_header_included() {
    let deck = DeckFixture::new();
    deck.table(
        "data: results.csv\nheader_rows: 1\n",
        Some("segment,2024,2025\n\"Space, launch\",3796,4086\nAI,2620,-3201"),
    );
    let table = &deck.load().tables["results"];
    assert_eq!(table.values.len(), 3);
    assert_eq!(table.values[0], vec!["segment", "2024", "2025"]);
    assert_eq!(table.values[1][0], "Space, launch");
}

#[test]
fn cells_take_the_text_markup() {
    let deck = DeckFixture::new();
    deck.table(
        "data: results.csv\n",
        Some("segment,note\nSpace,\"**Launch** and [Heavy Lift]{.emphasis}\""),
    );
    let table = &deck.load().tables["results"];
    let runs = &table.paragraphs[1][1][0].runs;
    assert_eq!(runs[0].text, "Launch");
    assert_eq!(runs[0].bold, Some(true));
    assert_eq!(runs[2].text, "Heavy Lift");
    assert_eq!(runs[2].styles.as_deref(), Some(&["emphasis".to_string()][..]));
}

#[test]
fn a_column_has_no_top_or_bottom_border_and_a_row_no_left_or_right() {
    for (yaml, key) in [
        ("columns:\n  - { border_top: { color: dark1, width: 1 } }", "border_top"),
        ("rows:\n  2: { border_left: { color: dark1, width: 1 } }", "border_left"),
    ] {
        let deck = DeckFixture::new();
        deck.table(&format!("data: results.csv\n{yaml}"), None);
        let err = deck.error("table");
        assert!(err.to_string().starts_with(&format!("unknown key {key}")));
    }
}

#[test]
fn text_left_in_a_merged_away_cell_is_an_error() {
    let deck = DeckFixture::new();
    deck.table(
        "data: results.csv\nmerge:\n  - { row: 2, column: 1, columns: 2 }\n",
        None,
    );
    let err = deck.error("table");
    assert_eq!(
        err.to_string(),
        "the merge covers row 2, column 2, which holds 3796; a merge shows its first cell, so leave the rest empty in the CSV in deck/tables/results.yaml:3; see pintura --docs tables"
    );
}

#[test]
fn overlapping_merges_are_an_error() {
    let deck = DeckFixture::new();
    deck.table(
        "data: results.csv\nmerge:\n  - { row: 1, column: 2, rows: 2 }\n  - { row: 2, column: 2, columns: 2 }\n",
        Some("a,b,c\n,,\n,,"),
    );
    assert_eq!(
        deck.error("table").problem,
        "this merge overlaps the one from row 1, column 2"
    );
}

#[test]
fn a_row_past_the_csv_is_an_error() {
    let deck = DeckFixture::new();
    deck.table("data: results.csv\nrows:\n  7: { bold: true }\n", None);
    assert_eq!(
        deck.error("table").problem,
        "row 7 is past the table's 4 rows; rows are numbered from 1, header included"
    );
}

#[test]
fn a_row_style_the_table_style_lacks_lists_the_ones_it_has() {
    let deck = DeckFixture::new();
    deck.table(
        "data: results.csv\nstyle: plain\nrows:\n  4: { style: grand_total }\n",
        None,
    );
    assert_eq!(
        deck.error("table").problem,
        "unknown row style grand_total; table style plain has header and total"
    );
}

#[test]
fn an_unknown_table_style_lists_the_themes() {
    let deck = DeckFixture::new();
    deck.table("data: results.csv\nstyle: financial\n", None);
    assert_eq!(
        deck.error("table").problem,
        "unknown table style financial; the theme's are plain"
    );
}

#[test]
fn listing_the_same_cell_twice_is_an_error() {
    let deck = DeckFixture::new();
    deck.table(
        "data: results.csv\ncells:\n  - { row: 2, column: 2, bold: true }\n  - { row: 2, column: 2, italic: true }\n",
        None,
    );
    assert_eq!(
        deck.error("table").problem,
        "row 2, column 2 is listed more than once in cells"
    );
}

#[test]
fn more_columns_than_the_csv_has_is_an_error() {
    let deck = DeckFixture::new();
    deck.table(
        "data: results.csv\ncolumns: [{}, {}, {}, { width: 100 }]\n",
        None,
    );
    assert_eq!(
        deck.error("table").problem,
        "columns lists 4 columns, and results.csv has 3"
    );
}
