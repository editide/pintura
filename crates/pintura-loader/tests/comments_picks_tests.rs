mod common;

use common::{DeckFixture, git, git_commit};
use pintura_loader::{CommentFile, PickFile};

const TWO_COMMENTS: &str = r#"- id: a1
  slide: two
  element: title
  at: [12, 8]
  by: Daniel
  date: 2026-10-07 13:00
  text: Say what the results are

- id: b2
  slide: two
  at: [480, 300]
  by: Daniel
  date: 2026-10-07 13:05
  text: |-
    Too empty.
    Add the chart from the book.
"#;

#[test]
fn comments_load_in_file_order_with_the_line_each_starts_on() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", TWO_COMMENTS);
    let comments = deck.load().comments;
    let ids: Vec<&str> = comments.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, vec!["a1", "b2"]);
    assert_eq!(comments[0].slide, "two");
    assert_eq!(comments[0].element.as_deref(), Some("title"));
    assert_eq!(comments[0].at, vec![12.0, 8.0]);
    assert_eq!(comments[0].by.as_deref(), Some("Daniel"));
    assert_eq!(comments[0].date.as_deref(), Some("2026-10-07 13:00"));
    assert_eq!(comments[1].element, None);
    assert_eq!(
        comments[1].text,
        "Too empty.\nAdd the chart from the book."
    );
    assert_eq!(comments[1].origin.to_string(), "deck/comments.yaml:9");
}

#[test]
fn a_comment_with_an_unknown_key_fails_to_load_at_its_line() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/comments.yaml",
        "- id: a1\n  slide: two\n  at: [0, 0]\n  text: Hi\n  colour: red",
    );
    let err = deck.try_load().unwrap_err();
    assert_eq!(
        err.to_string(),
        "unknown key colour in deck/comments.yaml:5; see pintura --docs comments"
    );
}

#[test]
fn comment_validation_catches_invalid_threads_and_duplicates() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/comments.yaml",
        "- id: a1\n  slide: two\n  at: [0, 0]\n  text: Hi\n  done: x\n  skipped: y",
    );
    assert!(deck
        .try_load()
        .unwrap_err()
        .problem
        .contains("either done or skipped"));

    deck.write(
        "deck/comments.yaml",
        "- id: a1\n  slide: two\n  at: [0, 0]\n  text: Hi\n  replies:\n    - text: More",
    );
    assert!(deck
        .try_load()
        .unwrap_err()
        .problem
        .contains("reply before an agent marked"));

    deck.write(
        "deck/comments.yaml",
        "- id: a1\n  slide: two\n  at: [0, 0]\n  text: Hi\n  skipped: nope\n  replies:\n    - revert: true",
    );
    assert!(deck
        .try_load()
        .unwrap_err()
        .problem
        .contains("reverts what an agent skipped"));

    deck.write(
        "deck/comments.yaml",
        "- id: a1\n  slide: two\n  at: [0, 0]\n  text: Hi\n- id: a1\n  slide: one\n  at: [0, 0]\n  text: Dup",
    );
    assert_eq!(
        deck.try_load().unwrap_err().problem,
        "comment a1 is written twice"
    );

    deck.write("deck/comments.yaml", "");
    deck.write(
        "deck/comments-resolved.yaml",
        "- id: a1\n  slide: two\n  at: [0, 0]\n  text: Hi\n  resolved:\n    outcome: accepted",
    );
    let resolved =
        CommentFile::load_resolved(&deck.folder.path_to("deck"), &deck.folder.root, None).unwrap();
    assert_eq!(resolved.len(), 1);
    assert_eq!(resolved[0].resolved.as_ref().unwrap().outcome, "accepted");
}

const PICKS: &str = r#"- id: p4kx
  by: Claude
  date: 2026-11-02 10:14
  rev: 3f9a1c2
  variants:
    - slide: two
      intent: Two charts, side by side
    - slide: stacked
      intent: One stacked chart
    - slide: waterfall
      intent: A waterfall
"#;

const LIST: &str = r#"name: Test deck
theme: ../theme
fields:
  footer: Confidential
slides:
  - one
  - section: Results
  - pick: p4kx
"#;

fn offering() -> DeckFixture {
    let deck = DeckFixture::new();
    deck.write("deck/picks.yaml", PICKS);
    deck.write("deck/presentation.yaml", LIST);
    deck.write("deck/slides/stacked.yaml", "layout: content\ntitle: Stacked");
    deck.write(
        "deck/slides/waterfall.yaml",
        "layout: content\ntitle: Waterfall",
    );
    deck
}

#[test]
fn a_pick_draws_its_first_variant_in_its_place_and_keeps_the_others_aside() {
    let deck = offering();
    let pres = deck.load();
    let slide_ids: Vec<&str> = pres.slides.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(slide_ids, vec!["one", "two"]);
    assert_eq!(pres.slides[1].pick.as_deref(), Some("p4kx"));
    let variant_info: Vec<(&str, i32, Option<&str>, Option<&str>)> = pres
        .variants
        .iter()
        .map(|s| (s.id.as_str(), s.number, s.section.as_deref(), s.pick.as_deref()))
        .collect();
    assert_eq!(
        variant_info,
        vec![
            ("stacked", 2, Some("Results"), Some("p4kx")),
            ("waterfall", 2, Some("Results"), Some("p4kx")),
        ]
    );
    let offered_ids: Vec<&str> = pres.offered().iter().map(|s| s.id.as_str()).collect();
    assert_eq!(offered_ids, vec!["one", "two", "stacked", "waterfall"]);
    assert_eq!(pres.sections[1].slides, vec!["two"]);
}

#[test]
fn a_list_that_misplaces_a_pick_fails_to_load() {
    for (entries, problem) in [
        ("  - pick: zzzz", "no open pick zzzz in picks.yaml"),
        (
            "  - pick: p4kx\n  - stacked",
            "slide stacked is both in slides and offered in pick p4kx",
        ),
        (
            "  - stacked\n  - pick: p4kx",
            "slide stacked is both in slides and offered in pick p4kx",
        ),
        ("  - pick: p4kx\n  - pick: p4kx", "pick p4kx is listed twice"),
    ] {
        let deck = offering();
        deck.write(
            "deck/presentation.yaml",
            &format!("name: Test deck\ntheme: ../theme\nfields:\n  footer: x\nslides:\n  - one\n{entries}"),
        );
        let err = deck.try_load().unwrap_err();
        assert_eq!(err.problem, problem);
    }
}

#[test]
fn rejected_slide_loads_eager_resolved_picks_and_detects_changes_since_rejected() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/picks-resolved.yaml",
        "- id: p4kx\n  variants:\n    - slide: two\n      intent: First\n    - slide: alt\n      intent: Second\n  resolved:\n    chosen: none\n    why: Neither worked\n",
    );
    deck.write(
        "deck/slides/two.yaml",
        "rejected: p4kx\nlayout: content\ntitle: Rejected\n",
    );
    git_commit(&deck.folder.root, "initial", &["deck", "theme"]);

    // Update picks-resolved.yaml to carry the initial commit rev
    let commit = String::from_utf8(
        std::process::Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(&deck.folder.root)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_string();

    deck.write(
        "deck/picks-resolved.yaml",
        &format!(
            "- id: p4kx\n  variants:\n    - slide: two\n      intent: First\n    - slide: alt\n      intent: Second\n  resolved:\n    rev: {commit}\n    chosen: none\n    why: Neither worked\n"
        ),
    );
    git(&deck.folder.root, &["add", "deck/picks-resolved.yaml"]);
    git(&deck.folder.root, &["commit", "-q", "-m", "record rev"]);

    // Also strip rejected from slide without changing content -> changed_since_rejected is false
    let pres = deck.load();
    assert_eq!(pres.resolved_picks.len(), 1);
    assert_eq!(
        pres.slides[1].rejected.as_ref().unwrap().pick,
        "p4kx"
    );
    assert_eq!(
        pres.slides[1].rejected.as_ref().unwrap().why.as_deref(),
        Some("Neither worked")
    );
    assert!(!PickFile::changed_since_rejected(&pres, &pres.slides[1]));

    // Now edit slide content -> changed_since_rejected becomes true
    deck.write(
        "deck/slides/two.yaml",
        "rejected: p4kx\nlayout: content\ntitle: Reworked\n",
    );
    let pres2 = deck.load();
    assert!(PickFile::changed_since_rejected(&pres2, &pres2.slides[1]));

    // Also test unmarked directly
    assert_eq!(
        PickFile::unmarked("rejected: p4kx\nlayout: content\n", Some("p4kx")),
        "layout: content\n"
    );
}
