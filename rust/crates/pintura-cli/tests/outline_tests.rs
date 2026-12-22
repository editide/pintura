mod common;

use common::{DeckFixture, repo_root};
use pintura_cli::{CommandLineOptions, HeadlessCommand, HeadlessRunner};
use pintura_model::SlideSelection;

fn outline_text(deck: &DeckFixture, json_out: bool, only: Option<&SlideSelection>) -> String {
    let mut buf = Vec::new();
    HeadlessRunner::run(
        &deck.folder.path_to("deck"),
        HeadlessCommand::Outline,
        None,
        None,
        json_out,
        &mut buf,
        only,
    )
    .unwrap();
    String::from_utf8(buf).unwrap().replace("\r\n", "\n")
}

#[test]
fn outline_prints_each_slides_words_in_reading_order_without_the_layouts() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        r#"layout: content
title: Results in ${section}
elements:
  - id: source
    text: "Source: Acme S-1/A"
    style: caption
    frame: [40, 484, 430, 14]
  - id: right
    text: Space grew 8%
    frame: [490, 100, 430, 60]
  - id: left
    text: |
      {.lead}
      2025 revenue by segment
      - Connectivity: [$11.4B]{.emphasis}
        - Up from $4.1B
    frame: [40, 110, 430, 300]
  - id: watermark
    text: Draft
    frame: [0, 0, 960, 540]
    decorative: true
  - id: rule
    line: { from: [40, 90], to: [920, 90] }
"#,
    );

    let outline = outline_text(&deck, false, None);
    assert_eq!(
        outline,
        concat!(
            " 1 one  Hello\n",
            "     subtitle: Confidential\n",
            "   Results\n",
            " 2 two  Results in Results\n",
            "     left\n",
            "       2025 revenue by segment\n",
            "       - Connectivity: $11.4B\n",
            "         - Up from $4.1B\n",
            "     right: Space grew 8%\n",
            "     source: Source: Acme S-1/A\n",
        )
    );
}

#[test]
fn outline_spells_a_charts_values_as_its_labels_do_and_a_tables_cells_by_row_and_column() {
    let deck = DeckFixture::new();
    deck.chart("type: clustered_column\ndata: revenue.csv\ntitle: Revenue\ndata_labels: { show: value, format: billions }");
    deck.folder.write(
        "deck/tables/results.yaml",
        "data: results.csv\nmerge:\n  - { row: 2, column: 1, rows: 2 }",
    );
    deck.folder.write(
        "deck/tables/results.csv",
        "measure,segment,2025\nRevenue,Space,4.1\n,AI,3.2",
    );
    deck.write(
        "deck/slides/chart.yaml",
        r#"layout: content
title: Space leads
elements:
  - id: chart
    chart: revenue
    frame: left
  - id: results
    table: results
    frame: [490, 100, 430, 200]
"#,
    );

    let outline = outline_text(&deck, false, None);
    assert_eq!(
        outline,
        concat!(
            " 1 chart  Space leads\n",
            "     chart: chart revenue, clustered_column, titled Revenue\n",
            "       categories: 2024 | 2025\n",
            "       Space: $3.8B | $4.1B\n",
            "       AI: $2.6B | ($3.2B)\n",
            "     results: table results\n",
            "       measure | segment | 2025\n",
            "       Revenue | Space | 4.1\n",
            "        | AI | 3.2\n",
        )
    );
}

#[test]
fn outline_spells_a_series_on_the_secondary_axis_in_its_own_format() {
    let root = repo_root()
        .join("src")
        .join("Pintura.Tests")
        .join("fixtures")
        .join("charts");
    let only = SlideSelection::parse("combinations").unwrap();
    let mut buf = Vec::new();
    HeadlessRunner::run(
        &root,
        HeadlessCommand::Outline,
        None,
        None,
        false,
        &mut buf,
        Some(&only),
    )
    .unwrap();
    let text = String::from_utf8(buf).unwrap().replace("\r\n", "\n");
    assert!(text.contains("       Adjusted EBITDA margin: 37% | 38% | 35%\n"));
}

#[test]
fn outline_shows_a_picks_variants_with_their_intents_and_marks_a_rejected_slide() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/picks.yaml",
        "- id: p4kx\n  variants:\n    - { slide: two, intent: Two charts }\n    - { slide: stacked, intent: One }",
    );
    deck.write(
        "deck/picks-resolved.yaml",
        "- id: q7rt\n  variants:\n    - { slide: one, intent: A }\n    - { slide: gone, intent: B }\n  resolved: { by: Daniel, chosen: none, why: Too busy }\n",
    );
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nfields:\n  footer: x\nslides:\n  - one\n  - pick: p4kx",
    );
    deck.write("deck/slides/one.yaml", "rejected: q7rt\nlayout: cover\ntitle: Hello");
    deck.write("deck/slides/stacked.yaml", "layout: content\ntitle: Stacked");

    let outline = outline_text(&deck, false, None);
    assert_eq!(
        outline,
        concat!(
            " 1 one  Hello\n",
            "     rejected in pick q7rt: Too busy\n",
            "   pick p4kx, waiting on the reviewer to keep one of:\n",
            " 2 two  Results in\n",
            "     intent: Two charts\n",
            " 2 stacked  Stacked\n",
            "     intent: One\n",
        )
    );
}

#[test]
fn a_variants_stem_or_its_picks_id_names_the_pick_with_all_its_variants() {
    for name in ["two", "stacked", "p4kx"] {
        let deck = DeckFixture::new();
        deck.write(
            "deck/picks.yaml",
            "- id: p4kx\n  variants:\n    - { slide: two, intent: Two charts }\n    - { slide: stacked, intent: One }",
        );
        deck.write(
            "deck/presentation.yaml",
            "name: Test deck\ntheme: ../theme\nfields:\n  footer: x\nslides:\n  - one\n  - pick: p4kx",
        );
        deck.write("deck/slides/stacked.yaml", "layout: content\ntitle: Stacked");

        let only = SlideSelection::parse(name).unwrap();
        let outline = outline_text(&deck, true, Some(&only));
        let json: serde_json::Value = serde_json::from_str(&outline).unwrap();
        let ids: Vec<&str> = json
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, vec!["two", "stacked"]);
    }
}

#[test]
fn outline_takes_the_slides_it_names_and_answers_in_json() {
    let deck = DeckFixture::new();
    let only = SlideSelection::parse("one").unwrap();
    let outline = outline_text(&deck, true, Some(&only));
    let json: serde_json::Value = serde_json::from_str(&outline).unwrap();
    let slides = json.as_array().unwrap();
    assert_eq!(slides.len(), 1);
    let slide = &slides[0];
    assert_eq!(slide["id"], "one");
    assert_eq!(slide["title"], "Hello");
    let elems = slide["elements"].as_array().unwrap();
    assert_eq!(elems.len(), 1);
    assert_eq!(elems[0]["id"], "subtitle");
    assert_eq!(elems[0]["kind"], "placeholder");
    assert_eq!(elems[0]["paragraphs"][0]["text"], "Confidential");
}

#[test]
fn outline_exits_nonzero_and_says_why_when_a_slide_fails() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/two.yaml", "layout: content\ncolour: red");
    let mut buf = Vec::new();
    let exit = HeadlessRunner::run(
        &deck.folder.path_to("deck"),
        HeadlessCommand::Outline,
        None,
        None,
        false,
        &mut buf,
        None,
    )
    .unwrap();

    assert_eq!(exit, 1);
    let text = String::from_utf8(buf).unwrap();
    assert!(text.contains(" 2 two  error: unknown key colour in "));
}

#[test]
fn outline_takes_slides_and_json() {
    let ok = CommandLineOptions::parse(&["deck", "--outline", "--slides", "2-3", "--json"]).unwrap();
    assert_eq!(ok.command, Some(HeadlessCommand::Outline));
    assert!(ok.json);
    assert!(ok.slides.is_some());

    let err1 = CommandLineOptions::parse(&["deck", "--outline", "--list"]).unwrap_err();
    assert!(err1.0.starts_with("Use only one of"));

    let err2 = CommandLineOptions::parse(&["deck", "--outline", "--diff"]).unwrap_err();
    assert_eq!(err2.0, "--diff combines only with --check and --screenshot.");
}
