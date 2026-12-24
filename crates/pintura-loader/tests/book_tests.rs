mod common;

use common::{DeckFixture, TempFolder, git, git_commit};
use indexmap::IndexMap;
use pintura_loader::{
    BookCell, BookColumn, BookError, BookLine, BookReader, BookRow, BookView, LibretaPage,
    LibretaReader, load_at_revision,
};
use pintura_model::files::{GitTree, Revisions};
use pintura_model::model::NumberFormat;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

struct FakeBooks {
    answer: IndexMap<String, BookLine>,
    appended: Mutex<Vec<BookRow>>,
}

impl FakeBooks {
    fn new() -> Self {
        let mut answer = IndexMap::new();
        answer.insert(
            "historical.segments.connectivity_revenue".to_string(),
            BookLine {
                name: "historical.segments.connectivity_revenue".to_string(),
                label: "Connectivity".to_string(),
                units: Some("millions".to_string()),
                columns: vec!["2024".to_string(), "2025".to_string()],
                exact: vec![Some("7599".to_string()), Some("11387".to_string())],
                display: vec!["7,599".to_string(), "11,387".to_string()],
            },
        );
        answer.insert(
            "historical.segments.ai_revenue".to_string(),
            BookLine {
                name: "historical.segments.ai_revenue".to_string(),
                label: "AI".to_string(),
                units: Some("millions".to_string()),
                columns: vec!["2024".to_string(), "2025".to_string()],
                exact: vec![Some("2620".to_string()), None],
                display: vec!["2,620".to_string(), String::new()],
            },
        );
        answer.insert(
            "historical.segments.connectivity_share".to_string(),
            BookLine {
                name: "historical.segments.connectivity_share".to_string(),
                label: "Connectivity share".to_string(),
                units: Some("percent".to_string()),
                columns: vec!["2024".to_string(), "2025".to_string()],
                exact: vec![Some("0.542".to_string()), Some("0.6098".to_string())],
                display: vec!["54.2%".to_string(), "61.0%".to_string()],
            },
        );
        answer.insert(
            "financing.first_test".to_string(),
            BookLine {
                name: "financing.first_test".to_string(),
                label: "First test".to_string(),
                units: Some("date".to_string()),
                columns: vec!["Disclosed".to_string()],
                exact: vec![Some("2026-12-31".to_string())],
                display: vec!["Dec 31, 2026".to_string()],
            },
        );
        answer.insert(
            "derived.operating_loss".to_string(),
            BookLine {
                name: "derived.operating_loss".to_string(),
                label: "Operating loss".to_string(),
                units: Some("millions".to_string()),
                columns: vec![],
                exact: vec![],
                display: vec![],
            },
        );
        Self {
            answer,
            appended: Mutex::new(Vec::new()),
        }
    }
}

impl BookReader for FakeBooks {
    fn lines(&self, _root: &str) -> Result<IndexMap<String, BookLine>, BookError> {
        Ok(self.answer.clone())
    }

    fn view(&self, _root: &str, id: &str) -> Result<BookView, BookError> {
        let mut rows = vec![
            BookRow {
                name: None,
                label: Some("Revenue".to_string()),
                kind: "header".to_string(),
                style: Some("header".to_string()),
                indent: 0,
                exact: None,
                display: None,
                cells: None,
            },
            BookRow {
                name: Some("historical.segments.connectivity_revenue".to_string()),
                label: Some("Connectivity".to_string()),
                kind: "fact".to_string(),
                style: None,
                indent: 1,
                exact: Some(vec![Some("7599".to_string()), Some("11387".to_string())]),
                display: Some(vec!["7,599".to_string(), "11,387".to_string()]),
                cells: None,
            },
            BookRow {
                name: None,
                label: None,
                kind: "spacer".to_string(),
                style: Some("compact".to_string()),
                indent: 0,
                exact: None,
                display: None,
                cells: None,
            },
            BookRow {
                name: Some("historical.segments.total_revenue".to_string()),
                label: Some("Total".to_string()),
                kind: "formula".to_string(),
                style: Some("total".to_string()),
                indent: 0,
                exact: Some(vec![Some("14015".to_string()), Some("18674".to_string())]),
                display: Some(vec!["14,015".to_string(), "18,674".to_string()]),
                cells: None,
            },
        ];
        rows.extend(self.appended.lock().unwrap().iter().cloned());
        Ok(BookView {
            id: id.to_string(),
            columns: vec![
                BookColumn {
                    name: "2024".to_string(),
                    label: "FY 2024".to_string(),
                },
                BookColumn {
                    name: "2025".to_string(),
                    label: "FY 2025".to_string(),
                },
            ],
            rows,
        })
    }

    fn page(&self, _root: &str) -> Result<String, BookError> {
        Ok("<html></html>".to_string())
    }
}

struct SlowBooks {
    inner: FakeBooks,
    open: AtomicUsize,
    most_open: AtomicUsize,
}

impl SlowBooks {
    fn new() -> Self {
        Self {
            inner: FakeBooks::new(),
            open: AtomicUsize::new(0),
            most_open: AtomicUsize::new(0),
        }
    }

    fn slowly<T>(&self, f: impl FnOnce() -> T) -> T {
        let cur = self.open.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = self.most_open.fetch_max(cur, Ordering::SeqCst);
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.open.load(Ordering::SeqCst) <= 1 && self.most_open.load(Ordering::SeqCst) <= 1 {
            if Instant::now() >= deadline {
                break;
            }
            std::thread::yield_now();
        }
        let _ = self
            .most_open
            .fetch_max(self.open.load(Ordering::SeqCst), Ordering::SeqCst);
        self.open.fetch_sub(1, Ordering::SeqCst);
        f()
    }
}

impl BookReader for SlowBooks {
    fn lines(&self, root: &str) -> Result<IndexMap<String, BookLine>, BookError> {
        self.slowly(|| self.inner.lines(root))
    }

    fn view(&self, root: &str, id: &str) -> Result<BookView, BookError> {
        self.slowly(|| self.inner.view(root, id))
    }

    fn page(&self, root: &str) -> Result<String, BookError> {
        self.inner.page(root)
    }
}

fn deck(slide: &str) -> DeckFixture {
    let mut d = DeckFixture::new();
    d.books = Some(Box::new(FakeBooks::new()));
    d.write("book/book.yaml", "name: Acme");
    d.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nbooks:\n  - id: acme\n    path: ../book\nslides:\n  - two\n",
    );
    d.write("deck/slides/two.yaml", slide);
    d
}

#[cfg(unix)]
fn fake_libreta(folder: &TempFolder, script: &str) -> String {
    folder.write("libreta.sh", script);
    let path = folder.path_to("libreta.sh");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path.to_string_lossy().into_owned()
}

#[test]
fn a_reference_shows_the_cell_as_libreta_displays_it_and_traces_to_the_book() {
    let d = deck(
        "layout: content\ntitle: Connectivity made ${acme::historical.segments.connectivity_revenue[\"2025\"]} in 2025\n",
    );
    let pres = d.load();
    let key = "acme::historical.segments.connectivity_revenue[\"2025\"]";
    let bv = &pres.references[key];
    assert_eq!(bv.text, "11,387");
    assert_eq!(
        bv.origin.to_string(),
        "deck/presentation.yaml:4 acme::historical.segments.connectivity_revenue[\"2025\"]"
    );
}

#[test]
fn a_reference_with_a_format_spells_the_exact_value_in_it() {
    let d = deck(
        "layout: content\ntitle: ${ acme::historical.segments.connectivity_revenue [ \"2025\" ] |billions } in revenue\n",
    );
    let pres = d.load();
    let key = "acme::historical.segments.connectivity_revenue[\"2025\"] | billions";
    assert_eq!(pres.references[key].text, "$11.4B");
}

#[test]
fn a_reference_with_a_date_format_spells_the_date_in_it() {
    let d = deck(
        "layout: content\ntitle: Tested from ${acme::financing.first_test[\"Disclosed\"] | long_date}\n",
    );
    let pres = d.load();
    let key = "acme::financing.first_test[\"Disclosed\"] | long_date";
    assert_eq!(pres.references[key].text, "December 31, 2026");
}

#[test]
fn a_reference_that_does_not_resolve_fails_its_slide() {
    let cases = [
        (
            "${nasa::historical.segments.ai_revenue[\"2025\"]}",
            "unknown book nasa; the presentation's books are acme",
        ),
        (
            "${acme::historical.segments.space_revenue[\"2025\"]}",
            "no line historical.segments.space_revenue in book acme; name it as libreta --lines lists it, from the book's folder",
        ),
        (
            "${acme::historical.segments.ai_revenue[\"2023\"]}",
            "historical.segments.ai_revenue has no column 2023; its columns are 2024 and 2025",
        ),
        (
            "${acme::derived.operating_loss[\"Value\"]}",
            "derived.operating_loss has no column Value, nor any other; a folder of formulas alone names its columns in its view.yaml, as columns: [Value] does",
        ),
        (
            "${acme::historical.segments.ai_revenue[\"2025\"]}",
            "historical.segments.ai_revenue has no value in 2025",
        ),
        (
            "${acme::historical.segments.ai_revenue[\"2024\"] | millions}",
            "unknown format millions; the theme's formats are billions, dollars and long_date",
        ),
        (
            "${acme::historical.segments.connectivity_revenue[\"2025\"] | long_date}",
            "long_date spells dates, and historical.segments.connectivity_revenue in 2025 is 11387, not a date written as YYYY-MM-DD",
        ),
        (
            "${acme::financing.first_test[\"Disclosed\"] | billions}",
            "billions spells numbers, and financing.first_test in Disclosed is 2026-12-31",
        ),
        (
            "${acme::historical.segments.ai_revenue}",
            "${acme::historical.segments.ai_revenue} is not a reference; write ${book::line[\"column\"]}, with | and a format's name before the } to spell it",
        ),
    ];
    for (reference, problem) in cases {
        let d = deck(&format!("layout: content\ntitle: Revenue of {reference}\n"));
        let err = d.error("two");
        assert_eq!(err.problem, problem);
        assert_eq!(err.topic, "books");
    }
}

#[test]
fn a_book_without_book_yaml_stops_the_presentation() {
    let d = deck("layout: content");
    fs::remove_file(d.folder.path_to("book/book.yaml")).unwrap();
    let err = d.error("two");
    assert_eq!(
        err.problem,
        "no book.yaml in ../book; paths are relative to presentation.yaml"
    );
    assert_eq!(err.origin.to_string(), "deck/presentation.yaml:5 books[1].path");
}

#[test]
fn a_chart_takes_a_series_from_each_line_over_the_columns_it_names() {
    let d = deck(
        "layout: content\nelements:\n  - id: chart\n    chart: revenue\n    frame: left\n",
    );
    d.write(
        "deck/charts/revenue.yaml",
        "type: clustered_column\ndata:\n  book: acme\n  columns: [\"2025\", \"2024\"]\n  series:\n    - { line: historical.segments.connectivity_revenue }\n    - { line: historical.segments.ai_revenue, label: Artificial intelligence }\n",
    );
    let pres = d.load();
    let chart = &pres.charts["revenue"];
    assert_eq!(chart.book.as_deref(), Some("acme"));
    assert_eq!(
        chart.lines.as_ref().unwrap(),
        &vec![
            "historical.segments.connectivity_revenue".to_string(),
            "historical.segments.ai_revenue".to_string()
        ]
    );
    assert_eq!(chart.categories, vec!["2025", "2024"]);
    assert_eq!(chart.series[0].name, "Connectivity");
    assert_eq!(chart.series[1].name, "Artificial intelligence");
    assert_eq!(chart.series[0].values, vec![Some(11387.0), Some(7599.0)]);
    assert_eq!(chart.series[1].values, vec![None, Some(2620.0)]);
}

#[test]
fn a_chart_with_series_in_columns_takes_a_series_from_each_column_and_a_category_from_each_line() {
    let d = deck(
        "layout: content\nelements:\n  - id: chart\n    chart: revenue\n    frame: left\n",
    );
    d.write(
        "deck/charts/revenue.yaml",
        "type: pie\nseries_in: columns\ndata:\n  book: acme\n  columns: [\"2024\"]\n  series:\n    - { line: historical.segments.connectivity_revenue }\n    - { line: historical.segments.ai_revenue, label: Artificial intelligence }\n",
    );
    let pres = d.load();
    let chart = &pres.charts["revenue"];
    assert_eq!(chart.categories, vec!["Connectivity", "Artificial intelligence"]);
    assert_eq!(chart.series[0].name, "2024");
    assert_eq!(chart.series[0].values, vec![Some(7599.0), Some(2620.0)]);
}

#[test]
fn a_chart_column_with_a_label_names_its_category_and_still_traces_to_the_book_column() {
    let d = deck(
        "layout: content\nelements:\n  - id: chart\n    chart: revenue\n    frame: left\n",
    );
    d.write(
        "deck/charts/revenue.yaml",
        "type: clustered_column\ndata:\n  book: acme\n  columns: [{ column: \"2024\", label: Prior year }, \"2025\"]\n  series:\n    - { line: historical.segments.ai_revenue }\n",
    );
    let pres = d.load();
    let chart = &pres.charts["revenue"];
    assert_eq!(chart.categories, vec!["Prior year", "2025"]);
    assert_eq!(chart.columns.as_ref().unwrap(), &vec!["2024", "2025"]);
    assert_eq!(chart.series[0].values, vec![Some(2620.0), None]);
}

#[test]
fn a_chart_with_series_in_columns_names_a_series_by_its_columns_label() {
    let d = deck(
        "layout: content\nelements:\n  - id: chart\n    chart: revenue\n    frame: left\n",
    );
    d.write(
        "deck/charts/revenue.yaml",
        "type: pie\nseries_in: columns\ndata:\n  book: acme\n  columns: [{ column: \"2024\", label: Last year }]\n  series:\n    - { line: historical.segments.connectivity_revenue }\n",
    );
    let pres = d.load();
    assert_eq!(pres.charts["revenue"].series[0].name, "Last year");
}

#[test]
fn a_chart_line_the_book_lacks_fails_the_slide_placing_it() {
    let d = deck(
        "layout: content\nelements:\n  - id: chart\n    chart: revenue\n    frame: left\n",
    );
    d.write(
        "deck/charts/revenue.yaml",
        "type: clustered_column\ndata:\n  book: acme\n  series:\n    - { line: historical.segments.space_revenue }\n",
    );
    let err = d.error("two");
    assert!(err
        .problem
        .starts_with("no line historical.segments.space_revenue in book acme"));
    assert_eq!(err.origin.to_string(), "deck/charts/revenue.yaml:5 data.series[1].line");
}

#[test]
fn a_revision_draws_a_chart_line_or_column_its_book_no_longer_has_as_gaps() {
    let d = deck(
        "layout: content\nelements:\n  - id: chart\n    chart: revenue\n    frame: left\n",
    );
    d.write(
        "deck/charts/revenue.yaml",
        "type: clustered_column\ndata:\n  book: acme\n  columns: [\"2024\", H1 2025]\n  series:\n    - { line: historical.segments.connectivity_revenue }\n    - { line: historical.segments.space_revenue }\n",
    );
    git_commit(&d.folder.root, "first", &["deck", "theme", "book"]);

    let committed = load_at_revision(
        &d.folder.path_to("deck"),
        "HEAD",
        Some(&d.folder.root),
        d.books.as_deref(),
    )
    .unwrap();
    assert!(committed.slides[0].error.is_none());
    let chart = &committed.charts["revenue"];
    assert_eq!(chart.categories, vec!["2024", "H1 2025"]);
    assert_eq!(chart.series[0].name, "Connectivity");
    assert_eq!(
        chart.series[1].name,
        "historical.segments.space_revenue"
    );
    assert_eq!(chart.series[0].values, vec![Some(7599.0), None]);
    assert_eq!(chart.series[1].values, vec![None, None]);
    assert!(d
        .error("two")
        .problem
        .starts_with("no line historical.segments.space_revenue in book acme"));
}

#[test]
fn a_table_presents_a_view_with_its_row_roles_as_row_styles() {
    let d = deck(
        "layout: content\nelements:\n  - id: results\n    table: results\n    frame: content\n",
    );
    d.write(
        "deck/tables/results.yaml",
        "data:\n  view: acme::historical/segments\nstyle: plain\ncolumns:\n  - {}\n  - { format: billions }\n",
    );
    let table = &d.load().tables["results"];
    assert_eq!(table.view.as_deref(), Some("acme::historical/segments"));
    assert_eq!(table.header_rows, 1);
    assert_eq!(
        table.values,
        vec![
            vec!["", "FY 2024", "FY 2025"],
            vec!["Revenue", "", ""],
            vec!["Connectivity", "7,599", "11,387"],
            vec!["Total", "14,015", "18,674"],
        ]
    );
    let keys: Vec<i32> = table.rows.keys().copied().collect();
    assert_eq!(keys, vec![2, 4]);
    assert_eq!(table.rows[&2].formatting.style.as_deref(), Some("header"));
    assert_eq!(table.rows[&4].formatting.style.as_deref(), Some("total"));
}

#[test]
fn more_columns_than_a_view_has_names_the_view() {
    let d = deck(
        "layout: content\nelements:\n  - id: results\n    table: results\n    frame: content\n",
    );
    d.write(
        "deck/tables/results.yaml",
        "data:\n  view: acme::historical/segments\ncolumns: [{}, {}, {}, { width: 100 }]\n",
    );
    let err = d.error("two");
    assert_eq!(
        err.problem,
        "columns lists 4 columns, and acme::historical/segments has 3"
    );
}

#[test]
fn a_revision_draws_a_view_column_or_line_its_book_no_longer_has_as_ref() {
    let d = deck(
        "layout: content\nelements:\n  - id: results\n    table: results\n    frame: content\n",
    );
    d.write(
        "deck/tables/results.yaml",
        "data:\n  view: acme::historical/segments\n  columns: [\"2025\", H1 2025]\n  lines: [connectivity_revenue, { line: space_revenue, label: Space }]\nstyle: plain\n",
    );
    git_commit(&d.folder.root, "first", &["deck", "theme", "book"]);
    let committed = load_at_revision(
        &d.folder.path_to("deck"),
        "HEAD",
        Some(&d.folder.root),
        d.books.as_deref(),
    )
    .unwrap();
    assert!(committed.slides[0].error.is_none());
    assert_eq!(
        committed.tables["results"].values,
        vec![
            vec!["", "FY 2025", "H1 2025"],
            vec!["Connectivity", "11,387", "#REF!"],
            vec!["Space", "#REF!", "#REF!"],
        ]
    );
    assert!(d
        .error("two")
        .problem
        .starts_with("view historical/segments has no column H1 2025"));
}

#[test]
fn a_view_row_keeps_its_role_style_when_the_table_sets_its_height_but_not_its_style() {
    let d = deck(
        "layout: content\nelements:\n  - id: results\n    table: results\n    frame: content\n",
    );
    d.write(
        "deck/tables/results.yaml",
        "data:\n  view: acme::historical/segments\nstyle: plain\nrows:\n  4: { height: 30 }\n",
    );
    let table = &d.load().tables["results"];
    assert_eq!(table.rows[&4].formatting.style.as_deref(), Some("total"));
    assert_eq!(table.rows[&4].height, Some(30.0));
}

#[test]
fn a_table_picks_lines_and_columns_from_the_view_in_its_own_order_and_labels() {
    let d = deck(
        "layout: content\nelements:\n  - id: results\n    table: results\n    frame: content\n",
    );
    d.write(
        "deck/tables/results.yaml",
        "data:\n  view: acme::historical/segments\n  lines: [total_revenue, { line: historical.segments.connectivity_revenue, label: Subscriptions }]\n  columns: [FY 2025]\n",
    );
    let table = &d.load().tables["results"];
    assert_eq!(
        table.values,
        vec![
            vec!["", "FY 2025"],
            vec!["Total", "18,674"],
            vec!["Subscriptions", "11,387"],
        ]
    );
    assert_eq!(
        table.sources.as_ref().unwrap()[1][1],
        Some((
            "historical.segments.total_revenue".to_string(),
            "2025".to_string()
        ))
    );
}

#[test]
fn a_table_relabels_its_header_above_the_labels_and_each_column() {
    let d = deck(
        "layout: content\nelements:\n  - id: results\n    table: results\n    frame: content\n",
    );
    d.write(
        "deck/tables/results.yaml",
        "data:\n  view: acme::historical/segments\n  label: Revenue bridge\n  lines: [total_revenue]\n  columns: [{ column: \"2024\", label: Prior }, FY 2025]\n",
    );
    let table = &d.load().tables["results"];
    assert_eq!(
        table.values,
        vec![
            vec!["Revenue bridge", "Prior", "FY 2025"],
            vec!["Total", "14,015", "18,674"],
        ]
    );
    assert_eq!(
        table.sources.as_ref().unwrap()[1][1],
        Some((
            "historical.segments.total_revenue".to_string(),
            "2024".to_string()
        ))
    );
}

#[test]
fn the_views_a_presentations_tables_read_are_asked_for_at_once() {
    let mut d = deck(
        "layout: content\nelements:\n  - { id: first, table: first, frame: content }\n  - { id: second, table: second, frame: content }\n",
    );
    let slow = std::sync::Arc::new(SlowBooks::new());
    d.books = Some(Box::new(std::sync::Arc::clone(&slow)));
    d.write("deck/tables/first.yaml", "data:\n  view: acme::historical/segments\n");
    d.write("deck/tables/second.yaml", "data:\n  view: acme::historical/totals\n");
    d.load();
    assert!(slow.most_open.load(Ordering::SeqCst) > 1);
}

#[test]
fn a_table_picks_a_line_the_view_shows_twice() {
    let fake = std::sync::Arc::new(FakeBooks::new());
    fake.appended.lock().unwrap().push(BookRow {
        name: Some("historical.segments.connectivity_revenue".to_string()),
        label: Some("Plus: connectivity".to_string()),
        kind: "fact".to_string(),
        style: None,
        indent: 0,
        exact: Some(vec![Some("7599".to_string()), Some("11387".to_string())]),
        display: Some(vec!["7,599".to_string(), "11,387".to_string()]),
        cells: None,
    });
    let mut d = deck(
        "layout: content\nelements:\n  - id: results\n    table: results\n    frame: content\n",
    );
    d.books = Some(Box::new(fake));
    d.write(
        "deck/tables/results.yaml",
        "data:\n  view: acme::historical/segments\n  lines: [connectivity_revenue]\n  columns: [FY 2025]\n",
    );
    let table = &d.load().tables["results"];
    assert_eq!(
        table.values,
        vec![vec!["", "FY 2025"], vec!["Connectivity", "11,387"]]
    );
}

#[test]
fn a_number_from_a_comparison_traces_to_the_cell_libreta_names_rather_than_its_row_and_column() {
    let fake = std::sync::Arc::new(FakeBooks::new());
    fake.appended.lock().unwrap().push(BookRow {
        name: Some("amazon".to_string()),
        label: Some("Amazon".to_string()),
        kind: "book".to_string(),
        style: None,
        indent: 0,
        exact: Some(vec![Some("3.3".to_string()), Some("17".to_string())]),
        display: Some(vec!["3.3x".to_string(), "17.0x".to_string()]),
        cells: Some(vec![
            BookCell {
                line: "amazon::spread.ev_to_revenue".to_string(),
                column: "Spread".to_string(),
            },
            BookCell {
                line: "amazon::spread.ev_to_ebitda".to_string(),
                column: "Spread".to_string(),
            },
        ]),
    });
    let mut d = deck(
        "layout: content\nelements:\n  - id: comps\n    table: comps\n    frame: content\n",
    );
    d.books = Some(Box::new(fake));
    d.write(
        "deck/tables/comps.yaml",
        "data:\n  view: acme::historical/segments\n  lines: [amazon]\n",
    );
    let table = &d.load().tables["comps"];
    assert_eq!(
        table.sources.as_ref().unwrap()[1][1],
        Some((
            "amazon::spread.ev_to_revenue".to_string(),
            "Spread".to_string()
        ))
    );
    assert_eq!(
        table.sources.as_ref().unwrap()[1][2],
        Some((
            "amazon::spread.ev_to_ebitda".to_string(),
            "Spread".to_string()
        ))
    );
}

#[test]
fn a_revision_reads_its_books_from_git_at_the_working_trees_paths() {
    let d = deck(
        "layout: content\ntitle: ${acme::historical.segments.connectivity_revenue[\"2025\"]} in revenue\n",
    );
    git_commit(&d.folder.root, "first", &["deck", "theme", "book"]);
    fs::remove_dir_all(d.folder.path_to("book")).unwrap();

    let committed = load_at_revision(
        &d.folder.path_to("deck"),
        "HEAD",
        Some(&d.folder.root),
        d.books.as_deref(),
    )
    .unwrap();
    assert_eq!(
        committed.books["acme"].root,
        d.folder.path_str("book")
    );
    let book_yaml = committed
        .files
        .read_all_text(&std::path::Path::new(&committed.books["acme"].root).join("book.yaml"))
        .unwrap();
    assert_eq!(book_yaml.trim(), "name: Acme");
    let key = "acme::historical.segments.connectivity_revenue[\"2025\"]";
    assert_eq!(committed.references[key].text, "11,387");
}

#[test]
fn a_revision_draws_a_reference_its_book_no_longer_resolves_as_ref() {
    let d = deck(
        "layout: content\ntitle: ${acme::historical.segments.space_revenue[\"2025\"]} in revenue\n",
    );
    git_commit(&d.folder.root, "first", &["deck", "theme", "book"]);
    let committed = load_at_revision(
        &d.folder.path_to("deck"),
        "HEAD",
        Some(&d.folder.root),
        d.books.as_deref(),
    )
    .unwrap();
    assert!(committed.slides[0].error.is_none());
    let key = "acme::historical.segments.space_revenue[\"2025\"]";
    assert_eq!(committed.references[key].text, "#REF!");
    assert!(d
        .error("two")
        .problem
        .starts_with("no line historical.segments.space_revenue in book acme"));
}

#[test]
fn a_books_key_at_a_revision_moves_with_its_files_and_the_formats_above_it_alone() {
    let folder = TempFolder::new();
    folder.write("formats.yaml", "formats: {}");
    folder.write("books/acme/book.yaml", "name: Acme");
    folder.write("notes.md", "Not read by the book");
    git_commit(&folder.root, "init", &[]);
    let key = || {
        let commit = Revisions::commit(&folder.root, "HEAD").unwrap();
        GitTree::open(&folder.root, &commit)
            .unwrap()
            .book_key(&folder.path_to("books/acme"))
            .unwrap()
    };
    let first = key();

    folder.write("notes.md", "Still not read");
    git(&folder.root, &["commit", "-q", "-am", "notes.md"]);
    let after_notes = key();

    folder.write("formats.yaml", "formats: { restated: {} }");
    git(&folder.root, &["commit", "-q", "-am", "formats.yaml"]);
    let after_formats = key();

    folder.write("books/acme/book.yaml", "name: Acme, restated");
    git(&folder.root, &["commit", "-q", "-am", "book.yaml"]);
    let after_book = key();

    assert_eq!(after_notes, first);
    assert_ne!(after_formats, after_notes);
    assert_ne!(after_book, after_formats);
}

#[test]
fn a_revision_quoting_a_book_outside_the_repository_cant_be_compared() {
    let d = deck("layout: content\ntitle: Revenue\n");
    let elsewhere = TempFolder::new();
    elsewhere.write("book/book.yaml", "name: Acme");
    d.write(
        "deck/presentation.yaml",
        &format!(
            "name: Test deck\ntheme: ../theme\nbooks:\n  - id: acme\n    path: {}\nslides:\n  - two\n",
            elsewhere.path_str("book")
        ),
    );
    git_commit(&d.folder.root, "first", &["deck", "theme"]);
    let err = load_at_revision(
        &d.folder.path_to("deck"),
        "HEAD",
        Some(&d.folder.root),
        d.books.as_deref(),
    )
    .unwrap_err();
    assert_eq!(
        err.problem,
        format!(
            "the book at {} is outside the repository, so it can't be read at a revision",
            elsewhere.path_str("book")
        )
    );
}

#[cfg(unix)]
#[test]
fn libreta_is_asked_once_until_a_file_in_the_book_changes() {
    let folder = TempFolder::new();
    folder.write("book/book.yaml", "name: Acme");
    let calls_path = folder.path_str("calls");
    let libreta = fake_libreta(
        &folder,
        &format!(
            "#!/bin/sh\necho call >> '{calls_path}'\necho '[{{\"name\":\"a.b\",\"label\":\"B\",\"columns\":[\"2025\"],\"exact\":[\"1\"],\"display\":[\"1.0\"]}},'\necho '{{\"name\":\"a.c\",\"error\":\"bad\"}}]'\nexit 1\n"
        ),
    );
    let reader = LibretaReader::new(Some(libreta), None, Some(folder.path_to("kept")));

    let first = reader.lines(&folder.path_str("book")).unwrap();
    reader.lines(&folder.path_str("book")).unwrap();
    folder.write("book/book.yaml", "name: Acme, restated");
    reader.lines(&folder.path_str("book")).unwrap();

    let keys: Vec<&str> = first.keys().map(String::as_str).collect();
    assert_eq!(keys, vec!["a.b"]);
    assert_eq!(first["a.b"].display, vec!["1.0"]);
    let calls = fs::read_to_string(folder.path_to("calls")).unwrap();
    assert_eq!(calls.lines().count(), 2);
}

#[cfg(unix)]
#[test]
fn a_books_answers_are_kept_across_readers_until_a_file_in_the_book_changes() {
    let folder = TempFolder::new();
    folder.write("book/book.yaml", "name: Acme");
    let calls_path = folder.path_str("calls");
    let libreta = fake_libreta(
        &folder,
        &format!(
            "#!/bin/sh\necho call >> '{calls_path}'\necho \"[{{\\\"name\\\":\\\"a.b\\\",\\\"label\\\":\\\"$(cat \"$1/book.yaml\")\\\",\\\"columns\\\":[],\\\"exact\\\":[],\\\"display\\\":[]}}]\"\n"
        ),
    );
    let read = || {
        LibretaReader::new(Some(libreta.clone()), None, Some(folder.path_to("kept")))
            .lines(&folder.path_str("book"))
            .unwrap()
    };
    let calls = || fs::read_to_string(folder.path_to("calls")).unwrap().lines().count();

    read();
    let unchanged = read();
    let before_change = calls();
    folder.write("book/book.yaml", "name: Acme, restated");
    let changed = read();
    read();

    assert_eq!(before_change, 1);
    assert_eq!(unchanged["a.b"].label, "name: Acme");
    assert_eq!(changed["a.b"].label, "name: Acme, restated");
    assert_eq!(calls(), 2);
    assert_eq!(fs::read_dir(folder.path_to("kept")).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn a_revisions_answers_are_asked_of_libreta_at_its_commit_once_and_kept_across_readers() {
    let folder = TempFolder::new();
    folder.write("book/book.yaml", "name: Acme");
    git_commit(&folder.root, "first", &["book"]);
    let commit = Revisions::commit(&folder.root, "HEAD").unwrap();
    let calls_path = folder.path_str("calls");
    let libreta = fake_libreta(
        &folder,
        &format!(
            "#!/bin/sh\necho \"$@\" >> '{calls_path}'\necho '[{{\"name\":\"a.b\",\"label\":\"B\",\"columns\":[\"2025\"],\"exact\":[\"1\"],\"display\":[\"1.0\"]}}]'\n"
        ),
    );
    let tree = GitTree::open(&folder.root, &commit).unwrap();

    LibretaReader::new(Some(libreta.clone()), None, Some(folder.path_to("kept")))
        .at(&tree)
        .lines(&folder.path_str("book"))
        .unwrap();
    let again = LibretaReader::new(Some(libreta), None, Some(folder.path_to("kept")))
        .at(&tree)
        .lines(&folder.path_str("book"))
        .unwrap();

    assert_eq!(again["a.b"].display, vec!["1.0"]);
    let lines: Vec<String> = fs::read_to_string(folder.path_to("calls"))
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(
        lines,
        vec![format!("{} --lines --json --at {commit}", folder.path_str("book"))]
    );
}

#[cfg(unix)]
#[test]
fn a_session_reads_each_book_as_it_first_found_it_and_the_next_session_sees_a_change() {
    let folder = TempFolder::new();
    folder.write("book/book.yaml", "name: Acme");
    let calls_path = folder.path_str("calls");
    let libreta = fake_libreta(
        &folder,
        &format!("#!/bin/sh\necho call >> '{calls_path}'\necho '{{\"id\":\"v\",\"columns\":[],\"rows\":[]}}'\n"),
    );
    let reader = LibretaReader::new(Some(libreta), None, Some(folder.path_to("kept")));
    let calls = || fs::read_to_string(folder.path_to("calls")).unwrap().lines().count();

    let session = reader.session();
    session.view(&folder.path_str("book"), "v").unwrap();
    folder.write("book/book.yaml", "name: Acme, restated");
    session.view(&folder.path_str("book"), "v").unwrap();
    let in_session = calls();
    reader.session().view(&folder.path_str("book"), "v").unwrap();

    assert_eq!(in_session, 1);
    assert_eq!(calls(), 2);
}

#[cfg(unix)]
#[test]
fn a_books_page_is_exported_again_only_once_the_book_changes() {
    let folder = TempFolder::new();
    folder.write("book/book.yaml", "name: Acme");
    let calls_path = folder.path_str("calls");
    let libreta = fake_libreta(
        &folder,
        &format!(
            "#!/bin/sh\necho call >> '{calls_path}'\necho \"<html>$(cat \"$1/book.yaml\")</html>\" > \"$3\"\necho wrote\n"
        ),
    );
    let reader = LibretaReader::new(Some(libreta), None, Some(folder.path_to("kept")));
    let calls = || fs::read_to_string(folder.path_to("calls")).unwrap().lines().count();

    reader.page(&folder.path_str("book")).unwrap();
    let unchanged = reader.page(&folder.path_str("book")).unwrap();
    let before_change = calls();
    folder.write("book/book.yaml", "name: Acme, restated");
    let changed = reader.session().page(&folder.path_str("book")).unwrap();

    assert_eq!(before_change, 1);
    assert!(unchanged.contains("name: Acme</html>"));
    assert!(changed.contains("Acme, restated"));
    assert_eq!(calls(), 2);
}

#[cfg(unix)]
#[test]
fn a_presentation_inside_the_book_changes_nothing_libreta_reads_but_formats_above_it_do() {
    let folder = TempFolder::new();
    folder.write("repo/formats.yaml", "formats: {}");
    folder.write("repo/book/book.yaml", "name: Acme");
    folder.write("repo/book/deck/presentation.yaml", "name: Deck");
    folder.write("repo/book/deck/slides/one.yaml", "title: One");
    let calls_path = folder.path_str("calls");
    let libreta = fake_libreta(
        &folder,
        &format!("#!/bin/sh\necho call >> '{calls_path}'\necho '[]'\n"),
    );
    let reader = LibretaReader::new(Some(libreta), None, Some(folder.path_to("kept")));
    let calls = || fs::read_to_string(folder.path_to("calls")).unwrap().lines().count();

    reader.lines(&folder.path_str("repo/book")).unwrap();
    folder.write("repo/book/deck/slides/one.yaml", "title: One, reworded");
    reader.lines(&folder.path_str("repo/book")).unwrap();
    let after_slide = calls();
    folder.write("repo/formats.yaml", "formats: { millions: { decimals: 1 } }");
    reader.lines(&folder.path_str("repo/book")).unwrap();

    assert_eq!(after_slide, 1);
    assert_eq!(calls(), 2);
}

#[cfg(unix)]
#[test]
fn a_libreta_that_answers_garbage_or_hangs_is_a_book_error() {
    let folder = TempFolder::new();
    let other = TempFolder::new();
    folder.write("book/book.yaml", "name: Acme");
    let garbled = LibretaReader::new(
        Some(fake_libreta(&folder, "#!/bin/sh\necho '[not json'")),
        None,
        Some(folder.path_to("kept")),
    );
    let slow = LibretaReader::new(
        Some(fake_libreta(&other, "#!/bin/sh\nsleep 30")),
        Some(Duration::from_secs(1)),
        Some(other.path_to("kept")),
    );

    let unreadable = garbled.lines(&folder.path_str("book")).unwrap_err();
    let late = slow.lines(&folder.path_str("book")).unwrap_err();
    assert!(unreadable
        .to_string()
        .starts_with("Libreta answered with what Pintura can't read"));
    assert_eq!(late.to_string(), "Libreta didn't answer within 1 s");
}

#[cfg(unix)]
#[test]
fn a_view_row_shown_negated_reads_its_exact_values_negated() {
    let folder = TempFolder::new();
    folder.write("book/book.yaml", "name: Acme");
    let libreta = fake_libreta(
        &folder,
        "#!/bin/sh\necho '{\"id\":\"v\",\"columns\":[{\"name\":\"2024\",\"label\":\"2024\"},{\"name\":\"2025\",\"label\":\"2025\"}],\"rows\":['\necho '{\"name\":\"v.cash\",\"label\":\"Less: cash\",\"kind\":\"formula\",\"exact\":[\"78.5\",\"-2\"],'\necho '\"display\":[\"(78.5)\",\"2.0\"],\"contra\":[true,true]},'\necho '{\"name\":\"v.debt\",\"label\":\"Debt\",\"kind\":\"formula\",\"exact\":[\"4\",\"0\"],\"display\":[\"4.0\",\"0.0\"]}]}'\n",
    );
    let reader = LibretaReader::new(Some(libreta), None, Some(folder.path_to("kept")));
    let view = reader.view(&folder.path_str("book"), "v").unwrap();
    assert_eq!(
        view.rows[0].exact,
        Some(vec![Some("-78.5".to_string()), Some("2".to_string())])
    );
    assert_eq!(
        view.rows[1].exact,
        Some(vec![Some("4".to_string()), Some("0".to_string())])
    );
}

#[cfg(unix)]
#[test]
fn a_view_row_keeps_the_cells_libreta_names_for_it() {
    let folder = TempFolder::new();
    folder.write("book/book.yaml", "name: Comps");
    let libreta = fake_libreta(
        &folder,
        "#!/bin/sh\necho '{\"id\":\"comps\",\"columns\":[{\"name\":\"spread.ev\",\"label\":\"EV\"}],\"rows\":['\necho '{\"name\":\"amazon\",\"label\":\"Amazon\",\"kind\":\"book\",\"exact\":[\"2\"],\"display\":[\"2.0\"],'\necho '\"cells\":[{\"line\":\"amazon::spread.ev\",\"column\":\"Spread\"}]},'\necho '{\"name\":\"comps.median\",\"label\":\"Median\",\"kind\":\"scope\",\"exact\":[\"1\"],\"display\":[\"1.0\"]}]}'\n",
    );
    let reader = LibretaReader::new(Some(libreta), None, Some(folder.path_to("kept")));
    let view = reader.view(&folder.path_str("book"), "comps").unwrap();
    assert_eq!(
        view.rows[0].cells,
        Some(vec![BookCell {
            line: "amazon::spread.ev".to_string(),
            column: "Spread".to_string()
        }])
    );
    assert!(view.rows[1].cells.is_none());
}

#[cfg(unix)]
#[test]
fn open_cell_errors_success_and_guards() {
    let folder = TempFolder::new();
    folder.write("book/book.yaml", "name: Comps");

    let fail_reader = LibretaReader::new(
        Some(fake_libreta(&folder, "#!/bin/sh\necho \"Unknown line '$3'.\" >&2\nexit 1\n")),
        None,
        Some(folder.path_to("kept1")),
    );
    let err = fail_reader
        .open(&folder.path_str("book"), "amazon", "2025")
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "Libreta couldn't open amazon in 2025: Unknown line 'amazon'."
    );

    let ok_folder = TempFolder::new();
    ok_folder.write("book/book.yaml", "name: Acme");
    let ok_reader = LibretaReader::new(
        Some(fake_libreta(
            &ok_folder,
            "#!/bin/sh\n[ \"$5 $6\" = \"--no-open --json\" ] || exit 2\necho \"  serving http://localhost:5173\"\necho '{\"url\":\"http://localhost:5173/?view=historical%2Fsegments&line='$3'&column='$4'\",\"pages\":1}'\n",
        )),
        None,
        Some(ok_folder.path_to("kept2")),
    );
    let page = ok_reader
        .open(
            &ok_folder.path_str("book"),
            "historical.segments.ai_revenue",
            "2025",
        )
        .unwrap();
    assert_eq!(
        page,
        LibretaPage {
            url: "http://localhost:5173/?view=historical%2Fsegments&line=historical.segments.ai_revenue&column=2025".to_string(),
            pages: 1
        }
    );

    let old_folder = TempFolder::new();
    old_folder.write("book/book.yaml", "name: Acme");
    let old_reader = LibretaReader::new(
        Some(fake_libreta(
            &old_folder,
            "#!/bin/sh\necho \"Unknown option '--no-open'.\" >&2\necho \"usage:\" >&2\nexit 1\n",
        )),
        None,
        Some(old_folder.path_to("kept3")),
    );
    let old_err = old_reader
        .open(&old_folder.path_str("book"), "amazon", "2025")
        .unwrap_err();
    assert_eq!(
        old_err.to_string(),
        "this Libreta is too old to open a cell in a tab Pintura holds; update it"
    );

    let missing_reader = LibretaReader::new(
        Some(folder.path_str("no-libreta")),
        None,
        Some(folder.path_to("kept4")),
    );
    let missing_err = missing_reader.lines(&folder.path_str("book")).unwrap_err();
    assert!(missing_err
        .to_string()
        .starts_with(&format!("reading a book needs Libreta, and there is no {}", folder.path_str("no-libreta"))));
    assert!(missing_err
        .to_string()
        .contains("curl -fsSL https://raw.githubusercontent.com/editide/libreta/main/install.sh | sh"));

    let guard_err = missing_reader
        .open(&folder.path_str("book"), "--export", "/tmp/elsewhere.html")
        .unwrap_err();
    assert_eq!(
        guard_err.to_string(),
        "--export in /tmp/elsewhere.html isn't a cell Libreta can open"
    );

    let view_guard_err = missing_reader
        .session()
        .view(&folder.path_str("book"), "--export")
        .unwrap_err();
    assert_eq!(
        view_guard_err.to_string(),
        "--export isn't a view Libreta can show"
    );
}

#[test]
fn a_reference_rounds_halves_away_from_zero() {
    for (value, decimals, expected) in [
        (500.5, 0, "£501m"),
        (346.5, 0, "£347m"),
        (-2.5, 0, "(£3m)"),
        (0.125, 2, "£0.13m"),
    ] {
        let format = NumberFormat {
            decimals: Some(decimals),
            prefix: Some("£".to_string()),
            suffix: Some("m".to_string()),
            ..Default::default()
        };
        assert_eq!(format.spell(value), expected);
    }
}

#[cfg(windows)]
#[test]
fn a_missing_libreta_names_how_to_install_it() {
    let folder = TempFolder::new();
    folder.write("book/book.yaml", "name: Acme");
    let missing = folder.path_str("no-libreta");
    let reader = LibretaReader::new(Some(missing.clone()), None, Some(folder.path_to("kept")));

    let error = reader.lines(&folder.path_str("book")).unwrap_err().to_string();

    assert!(error.starts_with(&format!("reading a book needs Libreta, and there is no {missing}")), "{error}");
    assert!(error.contains("irm https://raw.githubusercontent.com/editide/libreta/main/install.ps1 | iex"), "{error}");
}
