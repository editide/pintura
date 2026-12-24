mod common;

use std::process::{Command, Output};

use common::{DeckFixture, TempFolder};
use indexmap::IndexMap;
use pintura_cli::{CommandLineOptions, HeadlessCommand, HeadlessRunner};
use pintura_loader::{BookColumn, BookError, BookLine, BookReader, BookRow, BookView};
use pintura_model::{Color, Presentation, TracePayload, json};
use pintura_scene::{PayloadBuilder, Resolved, SceneBuilder, SceneParagraph, SceneValue, detail_at, property_entry};

/// The lines and the one view the book tests quote.
struct FakeBooks;

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

fn line(name: &str, label: &str, exact: &[Option<&str>], display: &[&str]) -> (String, BookLine) {
    let line = BookLine {
        name: name.to_string(),
        label: label.to_string(),
        units: Some("millions".to_string()),
        columns: strings(&["2024", "2025"]),
        exact: exact.iter().map(|value| value.map(str::to_string)).collect(),
        display: strings(display),
    };
    (name.to_string(), line)
}

fn row(name: Option<&str>, label: Option<&str>, kind: &str, style: Option<&str>, values: Option<[&str; 4]>) -> BookRow {
    BookRow {
        name: name.map(str::to_string),
        label: label.map(str::to_string),
        kind: kind.to_string(),
        style: style.map(str::to_string),
        indent: 0,
        exact: values.map(|v| v[..2].iter().map(|value| Some(value.to_string())).collect()),
        display: values.map(|v| strings(&v[2..])),
        cells: None,
    }
}

impl BookReader for FakeBooks {
    fn lines(&self, _: &str) -> Result<IndexMap<String, BookLine>, BookError> {
        Ok(IndexMap::from([
            line(
                "historical.segments.connectivity_revenue",
                "Connectivity",
                &[Some("7599"), Some("11387")],
                &["7,599", "11,387"],
            ),
            line("historical.segments.ai_revenue", "AI", &[Some("2620"), None], &["2,620", ""]),
        ]))
    }

    fn view(&self, _: &str, id: &str) -> Result<BookView, BookError> {
        let column = |name: &str| BookColumn { name: name.to_string(), label: format!("FY {name}") };
        let connectivity = row(
            Some("historical.segments.connectivity_revenue"),
            Some("Connectivity"),
            "fact",
            None,
            Some(["7599", "11387", "7,599", "11,387"]),
        );
        Ok(BookView {
            id: id.to_string(),
            columns: vec![column("2024"), column("2025")],
            rows: vec![
                row(None, Some("Revenue"), "header", Some("header"), None),
                BookRow { indent: 1, ..connectivity },
                row(None, None, "spacer", Some("compact"), None),
                row(
                    Some("historical.segments.total_revenue"),
                    Some("Total"),
                    "formula",
                    Some("total"),
                    Some(["14015", "18674", "14,015", "18,674"]),
                ),
            ],
        })
    }

    fn page(&self, _: &str) -> Result<String, BookError> {
        Ok("<html></html>".to_string())
    }
}

fn book_deck(slide: &str) -> DeckFixture {
    let deck = DeckFixture::new();
    deck.write("book/book.yaml", "name: Acme\n");
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nbooks:\n  - id: acme\n    path: ../book\nslides:\n  - two\n",
    );
    deck.write("deck/slides/two.yaml", slide);
    deck
}

fn payload(presentation: &Presentation) -> String {
    json::to_string(&PayloadBuilder::build(presentation, 1, |path, _| path.to_string(), None)).unwrap()
}

#[test]
fn a_chart_point_from_a_book_carries_the_cell_the_page_opens_on_a_click() {
    let deck = book_deck("layout: content\nelements:\n  - id: chart\n    chart: revenue\n    frame: left\n");
    deck.write(
        "deck/charts/revenue.yaml",
        r#"type: clustered_column
data:
  book: acme
  columns: ["2025", "2024"]
  series:
    - { line: historical.segments.connectivity_revenue }
    - { line: historical.segments.ai_revenue }
"#,
    );

    let presentation = deck.load_with_books(Some(&FakeBooks));
    let built = PayloadBuilder::build(&presentation, 1, |path, _| path.to_string(), None);

    let items = built.slides[0].items.as_ref().unwrap();
    let chart = items.iter().find(|item| item.id == "chart").unwrap().chart.as_ref().unwrap();
    let trace = |column: &str| TracePayload {
        book: "acme".to_string(),
        line: "historical.segments.ai_revenue".to_string(),
        column: column.to_string(),
    };
    assert_eq!(chart.series[1].traces, Some(vec![trace("2025"), trace("2024")]));
}

#[test]
fn a_view_row_indents_its_label_by_the_table_style_indent_per_step() {
    let deck = book_deck("layout: content\nelements:\n  - id: results\n    table: results\n    frame: content\n");
    deck.write("deck/tables/results.yaml", "data:\n  view: acme::historical/segments\nstyle: plain\n");

    let presentation = deck.load_with_books(Some(&FakeBooks));
    let scene = SceneBuilder::build(&presentation, &presentation.slides[0]).unwrap();

    let table = scene.items.iter().find(|item| item.id == "results").unwrap().table.as_ref().unwrap();
    let label = |row, column| -> &SceneParagraph {
        &table.cells.iter().find(|cell| cell.row == row && cell.column == column).unwrap().paragraphs[0]
    };
    let indent = label(3, 1).indent.as_ref().unwrap();
    assert_eq!(indent.value.as_f64(), Some(12.0));
    assert_eq!(indent.origin.as_ref().unwrap().to_string(), "theme/styles.yaml:49 tables.plain.indent");
    assert_eq!(label(3, 1).hanging.as_ref().unwrap().value.as_f64(), Some(0.0));
    assert!(label(3, 1).bullet.is_none());
    assert!(label(3, 2).indent.is_none());
    assert!(label(2, 1).indent.is_none());
}

#[test]
fn a_linked_number_carries_the_book_cell_the_page_opens_on_a_click() {
    let deck = book_deck(
        r#"layout: content
title: ${acme::historical.segments.connectivity_revenue["2025"] | billions} in revenue
elements:
  - id: results
    table: results
    frame: content
"#,
    );
    deck.write(
        "deck/tables/results.yaml",
        "data:\n  view: acme::historical/segments\n  lines: [total_revenue]\n",
    );

    let json = payload(&deck.load_with_books(Some(&FakeBooks)));

    for trace in [
        r#""trace":{"book":"acme","line":"historical.segments.connectivity_revenue","column":"2025"}"#,
        r#""trace":{"book":"acme","line":"historical.segments.total_revenue","column":"2024"}"#,
    ] {
        assert!(json.contains(trace), "{trace}");
    }
}

/// The loader's own tests cover the values it refuses; these load, so drawing them mustn't fail either.
#[test]
fn a_value_the_engine_cant_use_is_an_error_naming_it_never_a_crash() {
    let numbers = DeckFixture::new();
    numbers.write(
        "deck/tables/results.yaml",
        "data: results.csv\nstyle: plain\ncolumns:\n  - {}\n  - { format: billions }\n",
    );
    numbers.write("deck/tables/results.csv", "segment,2024\nSpace,NaN\nAI,1e22\n");
    numbers.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - id: table\n    table: results\n    frame: left\n",
    );
    let list = DeckFixture::new();
    list.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - id: note\n    text: \"99999999999. Hi\"\n    frame: [40, 100, 200, 40]\n",
    );

    for (deck, item) in [(numbers, "table"), (list, "note")] {
        let presentation = deck.load();

        let json = payload(&presentation);

        assert!(presentation.slides.iter().all(|slide| slide.error.is_none()));
        assert!(json.contains(&format!(r#""id":"{item}""#)), "{item}");
    }
}

#[test]
fn the_inspector_finds_an_item_by_its_place_in_the_drawing_order() {
    let presentation = DeckFixture::new().load();

    let page = detail_at(&presentation, "two", 0).unwrap();
    let missing = detail_at(&presentation, "two", 9);

    assert_eq!(page.id, "page");
    assert_eq!(page.owner, "layout");
    let size = page.properties.iter().find(|property| property.key == "size").unwrap();
    assert_eq!(size.origin.as_deref(), Some("theme/styles.yaml:22 styles.caption.size"));
    assert!(missing.is_none());
}

#[test]
fn the_inspector_formats_color_lists_containing_none_without_failing() {
    let theme = DeckFixture::new().load().theme;
    let mixed = Resolved::new(
        SceneValue::Colors(vec![Color::none(), Color::theme("accent1"), Color::hex("#123456")]),
        None,
    );
    let none = Resolved::new(SceneValue::Colors(vec![Color::none()]), None);

    let entry = property_entry("series_colors", &mixed, &theme);
    let all_none = property_entry("series_colors", &none, &theme);

    assert_eq!(entry.display, "none, accent1 (#4472C4), #123456");
    let shown = entry.shown.unwrap();
    assert_eq!(shown.text, "None, Accent 1, #123456");
    assert_eq!(shown.colors, Some(strings(&["#4472C4", "#123456"])));
    assert_eq!(all_none.display, "none");
    let shown = all_none.shown.unwrap();
    assert_eq!(shown.text, "None");
    assert_eq!(shown.colors, None);
    // `--element` formats its properties with a copy of its own.
    assert_eq!(HeadlessRunner::property("series_colors", &mixed, &theme).display, entry.display);
    assert_eq!(HeadlessRunner::property("series_colors", &none, &theme).display, "none");
}

#[test]
fn a_slide_hides_a_layout_element_by_its_id() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/two.yaml", "layout: content\nhide: [page]\n");
    let presentation = deck.load();

    let scene = SceneBuilder::build(&presentation, &presentation.slides[1]).unwrap();
    deck.write("deck/slides/two.yaml", "layout: content\nhide: [footer]\n");
    let error = deck.error();

    assert!(scene.items.iter().all(|item| item.id != "page"));
    assert_eq!(error.problem, "unknown element footer; layout content draws page");
}

const DONE: &str = "\
- id: a1
  slide: two
  element: title
  at: [12, 8]
  by: Daniel
  date: 2026-10-07 13:00
  text: Say what the results are
  done: Named the 18% growth
";

const OPEN: &str = "\
- id: b2
  slide: two
  at: [480, 300]
  by: Daniel
  date: 2026-10-07 13:05
  text: Too empty
";

fn resolve(deck: &DeckFixture, ids: &str) -> Output {
    let cache = TempFolder::new();
    Command::new(env!("CARGO_BIN_EXE_pintura"))
        .arg(deck.folder.path_to("deck"))
        .args(["--resolve", ids])
        .env("PINTURA_CACHE", &cache.root)
        .output()
        .unwrap()
}

fn comments(deck: &DeckFixture) -> Vec<String> {
    deck.load().comments.iter().map(|comment| comment.id.clone()).collect()
}

#[test]
fn resolve_resolves_the_comments_named_and_says_how_each_ended() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", &format!("{DONE}\n{OPEN}"));

    let resolved = resolve(&deck, "a1");

    assert_eq!(resolved.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&resolved.stdout).trim(),
        "resolved a1 (accepted) into comments-resolved.yaml; 1 comment left"
    );
    assert_eq!(comments(&deck), ["b2"]);
}

#[test]
fn resolve_with_an_id_that_isnt_there_resolves_none() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", DONE);

    let refused = resolve(&deck, "a1,zz");

    assert_eq!(refused.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&refused.stderr).trim(), "comment zz is gone; someone resolved it");
    assert_eq!(comments(&deck), ["a1"]);
}

#[test]
fn the_command_line_resolves_by_id_and_lists_what_was_resolved() {
    let resolve = CommandLineOptions::parse(&["deck", "--resolve", "a1,b2"]).unwrap();
    let list =
        CommandLineOptions::parse(&["deck", "--comments", "--resolved", "--slides", "2", "--last", "5", "--json"])
            .unwrap();
    let all = CommandLineOptions::parse(&["deck", "--comments", "--all"]).unwrap();
    let refused = CommandLineOptions::parse(&["deck", "--check", "--resolved"]).unwrap_err();

    assert_eq!(resolve.command, Some(HeadlessCommand::Resolve));
    assert_eq!(resolve.ids, Some(strings(&["a1", "b2"])));
    assert_eq!(list.command, Some(HeadlessCommand::Comments));
    assert!(list.resolved);
    assert!(list.slides.is_some());
    assert_eq!(list.last, Some(5));
    assert!(list.json);
    assert!(all.all);
    assert_eq!(refused.to_string(), "--resolved requires --comments or --picks.");
}
