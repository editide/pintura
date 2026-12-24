mod common;

use std::collections::HashMap;
use std::fs;

use common::{DeckFixture, STYLES, git_commit, git_rename, slide_body};
use indexmap::IndexMap;
use pintura_edit::{ChangeEntry, DeckDiff, DiffCommand, Differ, ItemDiff, SlideDiff};
use pintura_model::slide_selection::SlideSelection;

const BOXES: &str = "\
layout: content
title: Results in ${section}
elements:
  - id: note
    text: Revenue grew
    style: caption
    frame: [40, 100, 200, 22]
  - id: box
    shape: rectangle
    frame: [40, 200, 100, 50]";

fn change(key: &str, before: Option<&str>, after: Option<&str>) -> ChangeEntry {
    ChangeEntry {
        key: key.to_string(),
        before: before.map(String::from),
        after: after.map(String::from),
        before_origin: None,
        after_origin: None,
        cause: None,
        target: None,
    }
}

#[test]
fn slides_narrow_a_diff_against_a_revision_to_the_slides_named() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    deck.write("deck/slides/one.yaml", "layout: cover\ntitle: Changed");
    deck.write("deck/slides/two.yaml", "layout: content\ntitle: Changed too");
    let mut out = Vec::new();

    DiffCommand::run(
        &deck.deck_dir(),
        "HEAD",
        true,
        &mut out,
        Some(&SlideSelection::parse("two").unwrap()),
    )
    .unwrap();

    let json: serde_json::Value = serde_json::from_slice(&out).unwrap();
    let ids: Vec<&str> = json["slides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec!["two"]);
}

#[test]
fn a_removed_paragraph_lists_as_one_line_and_a_run_that_only_rewords_shows_once_as_the_text() {
    let item = ItemDiff {
        id: "cell".to_string(),
        owner: "slide".to_string(),
        kind: "text".to_string(),
        status: "changed".to_string(),
        changes: vec![
            change("text", Some("Revenue: $7.6B\nBacklog: ~$104B"), Some("Revenue, LTM")),
            change(
                "paragraph 1 run 1",
                Some("Revenue: {size=11 bold=false}"),
                Some("Revenue, LTM {size=11 bold=false}"),
            ),
            change("paragraph 2.align", Some("left"), None),
            change("paragraph 2 run 1", Some("Backlog:  {size=11 bold=false}"), None),
            change("paragraph 2 run 2", Some("~$104B {size=11 bold=true}"), None),
        ],
    };
    let diff = DeckDiff {
        slides: vec![SlideDiff {
            id: "summary".to_string(),
            status: "changed".to_string(),
            after: Some(2),
            items: vec![item],
            ..Default::default()
        }],
        causes: Vec::new(),
        renamed: None,
    };
    let mut out = Vec::new();
    DiffCommand::write(&diff, "deck", &mut out).unwrap();
    let text = String::from_utf8(out).unwrap();
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    assert!(lines.contains(&"paragraph 2  removed: Backlog: ~$104B"));
    assert!(!lines.iter().any(|l| l.starts_with("paragraph 1 run 1")));
    assert!(!lines.iter().any(|l| l.starts_with("paragraph 2.align")));
}

#[test]
fn an_unchanged_presentation_has_no_changes() {
    let deck = DeckFixture::new();
    let before = deck.load();
    let diff = Differ::compare(&before, &deck.load(), false, None);
    assert!(diff.slides.is_empty());
    assert!(diff.causes.is_empty());
}

#[test]
fn a_moved_element_names_its_frame_before_and_after_with_the_lines_that_set_them() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/two.yaml", BOXES);
    let before = deck.load();
    deck.write(
        "deck/slides/two.yaml",
        &BOXES.replace("[40, 200, 100, 50]", "[52, 200, 100, 50]"),
    );

    let diff = Differ::compare(&before, &deck.load(), false, None);
    assert_eq!(diff.slides.len(), 1);
    let slide = &diff.slides[0];
    assert_eq!(slide.id, "two");
    assert_eq!(slide.status, "changed");
    assert!(!slide.moved);
    assert_eq!(slide.items.len(), 1);
    let item = &slide.items[0];
    assert_eq!(item.id, "box");
    assert_eq!(item.status, "changed");
    assert_eq!(item.changes.len(), 1);
    assert_eq!(
        item.changes[0],
        ChangeEntry {
            key: "frame".to_string(),
            before: Some("[40, 200, 100, 50]".to_string()),
            after: Some("[52, 200, 100, 50]".to_string()),
            before_origin: Some("deck/slides/two.yaml:10 elements.box.frame".to_string()),
            after_origin: Some("deck/slides/two.yaml:10 elements.box.frame".to_string()),
            cause: None,
            target: None,
        }
    );
    assert!(diff.causes.is_empty());
}

#[test]
fn added_and_removed_elements_are_named_without_their_properties() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/two.yaml", BOXES);
    let before = deck.load();
    deck.write("deck/slides/two.yaml", &BOXES.replace("id: box", "id: square"));

    let diff = Differ::compare(&before, &deck.load(), false, None);
    let items = &diff.slides[0].items;
    let summary: Vec<(&str, &str, &str)> = items
        .iter()
        .map(|i| (i.id.as_str(), i.kind.as_str(), i.status.as_str()))
        .collect();
    assert_eq!(
        summary,
        vec![("square", "shape", "added"), ("box", "shape", "removed")]
    );
    assert!(items.iter().all(|i| i.changes.is_empty()));
}

#[test]
fn reworded_text_shows_the_old_and_new_words() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/two.yaml", BOXES);
    let before = deck.load();
    deck.write(
        "deck/slides/two.yaml",
        &BOXES.replace("Revenue grew", "Revenue fell"),
    );

    let diff = Differ::compare(&before, &deck.load(), false, None);
    let text = &diff.slides[0].items[0].changes[0];
    assert_eq!(text.key, "text");
    assert_eq!(text.before.as_deref(), Some("Revenue grew"));
    assert_eq!(text.after.as_deref(), Some("Revenue fell"));
}

#[test]
fn a_style_change_is_named_once_as_the_cause_of_every_element_it_restyles() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/one.yaml", BOXES);
    deck.write("deck/slides/two.yaml", BOXES);
    let before = deck.load();
    deck.write(
        "theme/styles.yaml",
        &STYLES.replace("caption: { size: 11,", "caption: { size: 12,"),
    );

    let diff = Differ::compare(&before, &deck.load(), false, None);
    assert_eq!(diff.causes.len(), 1);
    let cause = &diff.causes[0];
    assert_eq!(cause.origin, "theme/styles.yaml styles.caption.size");
    assert_eq!(cause.key, "size");
    assert_eq!((cause.before.as_deref(), cause.after.as_deref()), (Some("11"), Some("12")));
    assert_eq!(cause.items, 4);
    assert_eq!(cause.slides, vec!["one", "two"]);
    for slide in &diff.slides {
        for item in &slide.items {
            for change in &item.changes {
                assert_eq!(
                    change.cause.as_deref(),
                    Some("theme/styles.yaml styles.caption.size")
                );
            }
        }
    }
}

#[test]
fn a_value_the_theme_newly_sets_is_the_themes_change() {
    let deck = DeckFixture::new();
    let before = deck.load();
    deck.write(
        "theme/styles.yaml",
        &STYLES.replace("caption: { size: 11,", "caption: { italic: true, size: 11,"),
    );

    let diff = Differ::compare(&before, &deck.load(), false, None);
    assert_eq!(diff.causes.len(), 1);
    let cause = &diff.causes[0];
    assert_eq!(cause.origin, "theme/styles.yaml styles.caption.italic");
    assert_eq!((cause.before.as_deref(), cause.after.as_deref()), (None, Some("true")));
}

#[test]
fn an_override_dropped_from_a_slide_is_the_slides_change_rather_than_the_themes() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        &BOXES.replace("style: caption", "style: caption\n    size: 30"),
    );
    let before = deck.load();
    deck.write("deck/slides/two.yaml", BOXES);

    let diff = Differ::compare(&before, &deck.load(), false, None);
    let size = &diff.slides[0].items[0].changes[0];
    assert_eq!(size.key, "size");
    assert_eq!(size.cause, None);
    assert!(diff.causes.is_empty());
}

#[test]
fn slides_added_and_removed_are_named_and_only_the_one_reordered_counts_as_moved() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/three.yaml", "layout: content\ntitle: Three");
    deck.write("deck/slides/four.yaml", "layout: content\ntitle: Four");
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nslides:\n  - one\n  - two\n  - three",
    );
    let before = deck.load();
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nslides:\n  - four\n  - two\n  - one",
    );

    let diff = Differ::compare(&before, &deck.load(), false, None);
    let summary: Vec<(&str, &str, Option<i32>, Option<i32>, bool)> = diff
        .slides
        .iter()
        .map(|s| (s.id.as_str(), s.status.as_str(), s.before, s.after, s.moved))
        .collect();
    assert_eq!(
        summary,
        vec![
            ("four", "added", None, Some(1), false),
            ("one", "moved", Some(1), Some(3), true),
            ("three", "removed", Some(3), None, false),
        ]
    );
}

#[test]
fn a_slide_number_that_shifts_with_its_slide_is_not_a_change() {
    let deck = DeckFixture::new();
    let before = deck.load();
    deck.write("deck/slides/zero.yaml", "layout: cover\ntitle: Zero");
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nfields:\n  footer: Confidential\nslides:\n  - zero\n  - one\n  - section: Results\n  - two",
    );

    let diff = Differ::compare(&before, &deck.load(), false, None);
    assert_eq!(diff.slides.len(), 1);
    assert_eq!(diff.slides[0].id, "zero");
}

#[test]
fn renaming_a_section_changes_only_the_slides_that_show_its_name() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/three.yaml", "layout: content\ntitle: Detail");
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nslides:\n  - one\n  - section: Results\n  - two\n  - three",
    );
    let before = deck.load();
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nslides:\n  - one\n  - section: Outlook\n  - two\n  - three",
    );

    let diff = Differ::compare(&before, &deck.load(), false, None);
    assert_eq!(diff.slides.len(), 1);
    assert_eq!(diff.slides[0].id, "two");
    assert!(diff.slides[0].changes.is_empty());
    assert_eq!(diff.slides[0].items.len(), 1);
    assert_eq!(diff.slides[0].items[0].id, "title");
}

#[test]
fn changed_chart_data_names_the_series_that_changed() {
    let deck = DeckFixture::new();
    deck.write("deck/charts/revenue.yaml", "type: clustered_column\ndata: revenue.csv");
    deck.write(
        "deck/charts/revenue.csv",
        "segment,2024,2025\nSpace,3796,4086\nAI,2620,-3201",
    );
    deck.write(
        "deck/slides/chart.yaml",
        "layout: content\nelements:\n  - id: chart\n    chart: revenue\n    frame: left",
    );
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nslides:\n  - chart",
    );
    let before = deck.load();
    deck.write(
        "deck/charts/revenue.csv",
        "segment,2024,2025\nSpace,3796,4200\nAI,2620,-3201",
    );

    let diff = Differ::compare(&before, &deck.load(), false, None);
    let series = &diff.slides[0].items[0].changes[0];
    assert_eq!(series.key, "series Space");
    assert_eq!(series.before.as_deref(), Some("3796, 4086"));
    assert_eq!(series.after.as_deref(), Some("3796, 4200"));
}

#[test]
fn the_listing_names_each_slides_own_changes_and_each_theme_change_once() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/two.yaml", BOXES);
    let before = deck.load();
    deck.write(
        "deck/slides/two.yaml",
        &BOXES.replace("[40, 200, 100, 50]", "[52, 200, 100, 50]"),
    );
    deck.write(
        "theme/styles.yaml",
        &STYLES.replace("caption: { size: 11,", "caption: { size: 12,"),
    );
    let mut out = Vec::new();
    DiffCommand::write(
        &Differ::compare(&before, &deck.load(), false, None),
        "HEAD → the working tree",
        &mut out,
    )
    .unwrap();

    assert_eq!(
        String::from_utf8(out).unwrap(),
        "HEAD → the working tree\n\n\
         \x201 one  changed\n\
         \x20   restyled by the theme: 1 element\n\
         \x202 two  changed\n\
         \x20   ~ box\n\
         \x20       frame  [40, 200, 100, 50] → [52, 200, 100, 50]\n\
         \x20   restyled by the theme: 2 elements\n\n\
         theme/styles.yaml styles.caption.size: 11 → 12 on 3 elements across 2 slides\n"
    );
}

#[test]
fn the_listing_shows_a_long_text_by_the_words_that_changed() {
    let deck = DeckFixture::new();
    let long =
        "Revenue grew from $3.9B in 2023 to $11.4B in 2025, led by connectivity subscriptions";
    deck.write("deck/slides/two.yaml", &BOXES.replace("Revenue grew", long));
    let before = deck.load();
    deck.write(
        "deck/slides/two.yaml",
        &BOXES.replace("Revenue grew", &long.replace("$11.4B", "$11.5B")),
    );
    let mut out = Vec::new();
    DiffCommand::write(
        &Differ::compare(&before, &deck.load(), false, None),
        "HEAD → the working tree",
        &mut out,
    )
    .unwrap();
    assert!(
        String::from_utf8(out)
            .unwrap()
            .contains("text  …2023 to $11.4B in 2025,… → …2023 to $11.5B in 2025,…")
    );
}

#[test]
fn a_renamed_slide_diffs_against_the_slide_it_was_rather_than_showing_as_added_and_removed() {
    let deck = DeckFixture::new();
    let before = deck.load();
    let list = deck.read("deck/presentation.yaml");
    deck.write("deck/presentation.yaml", &list.replace("- two", "- results"));
    fs::remove_file(deck.path_to("deck/slides/two.yaml")).unwrap();
    deck.write("deck/slides/results.yaml", "layout: content\ntitle: Retitled");
    let renamed = HashMap::from([("results".to_string(), "two".to_string())]);

    let diff = Differ::compare(&before, &deck.load(), false, Some(&renamed));
    let summary: Vec<(&str, &str, Option<i32>, Option<i32>, bool)> = diff
        .slides
        .iter()
        .map(|s| (s.id.as_str(), s.status.as_str(), s.before, s.after, s.moved))
        .collect();
    assert_eq!(summary, vec![("results", "changed", Some(2), Some(2), false)]);
    assert_eq!(
        diff.renamed,
        Some(IndexMap::from([("results".to_string(), "two".to_string())]))
    );
}

#[test]
fn a_slide_only_renamed_is_no_change_but_is_named_as_renamed() {
    let deck = DeckFixture::new();
    let before = deck.load();
    let list = deck.read("deck/presentation.yaml");
    deck.write("deck/presentation.yaml", &list.replace("- two", "- results"));
    fs::rename(
        deck.path_to("deck/slides/two.yaml"),
        deck.path_to("deck/slides/results.yaml"),
    )
    .unwrap();
    let renamed = HashMap::from([("results".to_string(), "two".to_string())]);

    let diff = Differ::compare(&before, &deck.load(), false, Some(&renamed));
    assert!(diff.slides.is_empty());
    assert_eq!(
        diff.renamed,
        Some(IndexMap::from([("results".to_string(), "two".to_string())]))
    );
}

#[test]
fn a_rename_from_a_slide_still_in_the_deck_pairs_nothing() {
    let deck = DeckFixture::new();
    let before = deck.load();
    let list = deck.read("deck/presentation.yaml");
    deck.write(
        "deck/presentation.yaml",
        &format!("{}\n  - results\n", list.trim_end()),
    );
    deck.write("deck/slides/results.yaml", "layout: content\ntitle: Retitled");
    let renamed = HashMap::from([("results".to_string(), "two".to_string())]);

    let diff = Differ::compare(&before, &deck.load(), false, Some(&renamed));
    let summary: Vec<(&str, &str)> = diff
        .slides
        .iter()
        .map(|s| (s.id.as_str(), s.status.as_str()))
        .collect();
    assert_eq!(summary, vec![("results", "added")]);
    assert_eq!(diff.renamed, None);
}

#[test]
fn the_listing_names_a_renamed_slide_with_the_name_it_had() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/two.yaml", &slide_body("Results"));
    git_commit(&deck.root, "first", &[]);
    git_rename(&deck, "two", "results", Some("Retitled"));
    let mut out = Vec::new();

    DiffCommand::run(&deck.deck_dir(), "HEAD~1", false, &mut out, None).unwrap();
    let text = String::from_utf8(out).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines.contains(&" 2 results (was two)  changed"));
    assert!(!lines.iter().any(|l| l.contains("removed")));
}

#[test]
fn a_kept_variant_diffs_against_the_slide_as_offered_and_the_dropped_ones_show_as_removed() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/picks.yaml",
        "- id: p4kx\n  by: Claude\n  date: 2026-11-02 10:14\n  rev: 3f9a1c2\n  variants:\n    \
         - slide: two\n      intent: Two charts, side by side\n    \
         - slide: stacked\n      intent: One stacked chart\n    \
         - slide: waterfall\n      intent: A waterfall",
    );
    let list = deck.read("deck/presentation.yaml").replace("- two", "- pick: p4kx");
    deck.write("deck/presentation.yaml", &list);
    deck.write("deck/slides/stacked.yaml", "layout: content\ntitle: Stacked");
    deck.write("deck/slides/waterfall.yaml", "layout: content\ntitle: Waterfall");
    let before = deck.load();
    deck.write("deck/presentation.yaml", &list.replace("pick: p4kx", "stacked"));
    for gone in ["deck/picks.yaml", "deck/slides/two.yaml", "deck/slides/waterfall.yaml"] {
        fs::remove_file(deck.path_to(gone)).unwrap();
    }
    deck.write("deck/slides/stacked.yaml", "layout: content\ntitle: Stacked, edited");

    let diff = Differ::compare(&before, &deck.load(), false, None);

    let slides: Vec<(&str, &str, bool)> =
        diff.slides.iter().map(|s| (s.id.as_str(), s.status.as_str(), s.moved)).collect();
    assert_eq!(slides, [("stacked", "changed", false), ("two", "removed", false)]);
}
