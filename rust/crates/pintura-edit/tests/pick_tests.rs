mod common;

use std::collections::HashSet;

use chrono::{NaiveDate, NaiveDateTime};
use common::{DeckFixture, git_commit};
use pintura_edit::{
    CommentChange, CommentEditor, ListEntry, Patcher, PickChange, PickEditor, PickList, SlideMove,
    Snapshot,
};
use pintura_loader::PickFile;
use pintura_model::files::Revisions;
use pintura_model::model::{Comment, PickResolution, Rejection};
use pintura_model::yaml::Origin;
use pintura_scene::PayloadBuilder;

fn now() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 11, 2)
        .unwrap()
        .and_hms_opt(18, 40, 0)
        .unwrap()
}

fn seen() -> Snapshot {
    Snapshot {
        rev: "8b21d07".to_string(),
        shared: false,
        slides: HashSet::new(),
    }
}

const PICKS: &str = "\
- id: p4kx
  by: Claude
  date: 2026-11-02 10:14
  rev: 3f9a1c2
  variants:
    - slide: two
      intent: Two charts, side by side
    - slide: stacked
      intent: One stacked chart
    - slide: waterfall
      intent: A waterfall";

const LIST: &str = "\
name: Test deck
theme: ../theme
fields:
  footer: Confidential
slides:
  - one
  - section: Results
  - pick: p4kx";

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

fn draft_comment(slide: &str, at: [f64; 2], text: &str) -> Comment {
    Comment {
        id: String::new(),
        slide: slide.to_string(),
        element: None,
        at: at.to_vec(),
        by: None,
        date: None,
        rev: None,
        uncommitted: false,
        text: text.to_string(),
        done: None,
        skipped: None,
        replies: None,
        resolved: None,
        origin: Origin::new("", 0, 0),
    }
}

#[test]
fn a_pick_draws_its_first_variant_in_its_place_and_keeps_the_others_aside() {
    let deck = offering();
    let pres = deck.load();
    let ids: Vec<&str> = pres.slides.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, vec!["one", "two"]);
    assert_eq!(pres.slides[1].pick.as_deref(), Some("p4kx"));
    let variants: Vec<(&str, i32, Option<&str>, Option<&str>)> = pres
        .variants
        .iter()
        .map(|s| {
            (
                s.id.as_str(),
                s.number,
                s.section.as_deref(),
                s.pick.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        variants,
        vec![
            ("stacked", 2, Some("Results"), Some("p4kx")),
            ("waterfall", 2, Some("Results"), Some("p4kx")),
        ]
    );
    let offered: Vec<&str> = pres.offered().into_iter().map(|s| s.id.as_str()).collect();
    assert_eq!(offered, vec!["one", "two", "stacked", "waterfall"]);
    assert_eq!(pres.sections[1].slides, vec!["two"]);
}

#[test]
fn a_list_that_misplaces_a_pick_fails_to_load() {
    let cases = [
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
    ];
    for (entries, problem) in cases {
        let deck = offering();
        deck.write(
            "deck/presentation.yaml",
            &format!(
                "name: Test deck\ntheme: ../theme\nfields:\n  footer: x\nslides:\n  - one\n{entries}"
            ),
        );
        let err = deck.try_load().unwrap_err();
        assert_eq!(err.problem, problem);
    }
}

#[test]
fn picks_lists_each_open_pick_with_its_place_and_variants() {
    let deck = offering();
    let mut out = Vec::new();
    PickList::write(&deck.load(), false, &mut out).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "p4kx  slide 2  by Claude, 2026-11-02 10:14\n\
         \x20   two        Two charts, side by side\n\
         \x20   stacked    One stacked chart\n\
         \x20   waterfall  A waterfall\n\n\
         1 open pick in deck/picks.yaml, each waiting on the reviewer to keep a variant in the preview.\n"
    );
}

#[test]
fn the_export_names_each_open_pick_it_drew_the_first_variant_of() {
    let deck = offering();
    let warnings = PickEditor::warnings(&deck.load());
    assert_eq!(
        warnings,
        vec![
            "slide 2 is two, the first variant of pick p4kx, which waits on the reviewer to keep one of two, stacked, waterfall"
        ]
    );
}

#[test]
fn a_comment_on_a_later_variant_pins_to_it_in_deck_order() {
    let deck = offering();
    deck.write(
        "deck/comments.yaml",
        "- id: c1\n  slide: two\n  at: [0, 0]\n  text: Hmm",
    );

    CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            add: Some(draft_comment("waterfall", [1.0, 2.0], "Busy")),
            ..Default::default()
        },
        "Daniel",
        now(),
        None,
        None,
    )
    .unwrap();
    CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            add: Some(draft_comment("one", [1.0, 2.0], "Hi")),
            ..Default::default()
        },
        "Daniel",
        now(),
        None,
        None,
    )
    .unwrap();

    let slides: Vec<String> = deck.load().comments.into_iter().map(|c| c.slide).collect();
    assert_eq!(slides, vec!["one", "two", "waterfall"]);
}

#[test]
fn a_pick_moves_in_slides_as_a_slide_does() {
    let list = LIST.replace("pick: p4kx", "pick: p4kx\n  - three");
    let mv = SlideMove {
        slide: "two".to_string(),
        from: Some(ListEntry {
            slide: None,
            section: Some("Results".to_string()),
            pick: None,
        }),
        to: None,
        delete: false,
        pick: Some("p4kx".to_string()),
        restore: None,
        comments: None,
    };

    let (moved, undo) = Patcher::move_slide(&list, &mv).unwrap();
    let undo = undo.unwrap();
    let (back, _) = Patcher::move_slide(&moved, &undo).unwrap();

    assert!(moved.contains("slides:\n  - pick: p4kx\n  - one\n"));
    assert_eq!(
        undo,
        SlideMove {
            slide: "two".to_string(),
            from: None,
            to: Some(ListEntry {
                slide: None,
                section: Some("Results".to_string()),
                pick: None,
            }),
            delete: false,
            pick: Some("p4kx".to_string()),
            restore: None,
            comments: None,
        }
    );
    assert_eq!(back, list);
}

#[test]
fn keeping_a_variant_writes_it_over_the_first_deletes_the_others_and_archives_the_pick() {
    let deck = offering();
    deck.write(
        "deck/comments.yaml",
        "- id: c1\n  slide: two\n  at: [0, 0]\n  text: Hmm\n\n\
         - id: c2\n  slide: stacked\n  at: [0, 0]\n  text: Better\n\n\
         - id: c3\n  slide: waterfall\n  at: [0, 0]\n  text: Too busy",
    );

    let (undo, _) = PickEditor::apply(
        &deck.load(),
        &PickChange {
            pick: Some("p4kx".to_string()),
            keep: Some("stacked".to_string()),
            why: Some("One chart says it".to_string()),
            shown: Some(vec![
                "waterfall".to_string(),
                "two".to_string(),
                "stacked".to_string(),
            ]),
            ..Default::default()
        },
        "Daniel",
        now(),
        Some(&seen()),
        None,
    )
    .unwrap();
    let kept = deck.load();

    let slide_ids: Vec<&str> = kept.slides.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(slide_ids, vec!["one", "two"]);
    assert!(kept.picks.is_empty());
    let comments: Vec<(&str, &str)> = kept
        .comments
        .iter()
        .map(|c| (c.id.as_str(), c.slide.as_str()))
        .collect();
    assert_eq!(comments, vec![("c1", "two"), ("c2", "two"), ("c3", "two")]);
    assert_eq!(
        deck.read("deck/presentation.yaml"),
        format!("{}\n", LIST.replace("pick: p4kx", "two"))
    );
    assert!(!deck.exists("deck/picks.yaml"));
    assert_eq!(
        deck.read("deck/slides/two.yaml"),
        "layout: content\ntitle: Stacked\n"
    );
    assert!(!deck.exists("deck/slides/stacked.yaml"));
    assert!(!deck.exists("deck/slides/waterfall.yaml"));
    assert_eq!(
        deck.read("deck/picks-resolved.yaml"),
        format!(
            "{PICKS}\n  resolved:\n    by: Daniel\n    date: 2026-11-02 18:40\n    rev: 8b21d07\n    shown: {{ A: waterfall, B: two, C: stacked }}\n    chosen: stacked\n    why: One chart says it\n"
        )
    );
    let resolved = PickFile::load_resolved(&deck.deck_dir(), &deck.root, None).unwrap();
    assert_eq!(resolved[0].resolved.as_ref().unwrap().chosen, "stacked");
    assert!(!deck.exists("deck/comments-resolved.yaml"));
    let moved = undo.reopen.unwrap().moved.unwrap();
    assert_eq!(moved.get("stacked"), Some(&vec!["c2".to_string()]));
    assert_eq!(moved.get("waterfall"), Some(&vec!["c3".to_string()]));
}

#[test]
fn the_payload_carries_each_picks_last_resolution_for_a_version_to_show_what_was_kept() {
    let deck = offering();
    PickEditor::apply(
        &deck.load(),
        &PickChange {
            pick: Some("p4kx".to_string()),
            keep: Some("stacked".to_string()),
            why: Some("One chart says it".to_string()),
            shown: Some(vec![
                "waterfall".to_string(),
                "two".to_string(),
                "stacked".to_string(),
            ]),
            ..Default::default()
        },
        "Daniel",
        now(),
        Some(&seen()),
        None,
    )
    .unwrap();

    let payload = PayloadBuilder::build(&deck.load(), 1, |p: &str, _| p.to_string(), None);
    assert_eq!(payload.resolved.len(), 1);
    let r = &payload.resolved[0];
    assert_eq!(r.id, "p4kx");
    assert_eq!(r.chosen, "stacked");
    assert_eq!(r.why.as_deref(), Some("One chart says it"));
    assert_eq!(
        r.shown.as_deref(),
        Some(&["waterfall".to_string(), "two".to_string(), "stacked".to_string()][..])
    );
}

#[test]
fn undoing_a_keep_puts_every_file_back_as_it_was() {
    let deck = offering();
    deck.write(
        "deck/comments.yaml",
        "- id: c1\n  slide: waterfall\n  at: [0, 0]\n  text: Too busy\n\n\
         - id: c2\n  slide: stacked\n  at: [0, 0]\n  text: Better",
    );
    let files = [
        "presentation.yaml",
        "picks.yaml",
        "comments.yaml",
        "slides/two.yaml",
        "slides/stacked.yaml",
        "slides/waterfall.yaml",
    ];
    let before: Vec<String> = files.iter().map(|f| deck.read(&format!("deck/{f}"))).collect();

    let (undo, _) = PickEditor::apply(
        &deck.load(),
        &PickChange {
            pick: Some("p4kx".to_string()),
            keep: Some("stacked".to_string()),
            shown: Some(vec![
                "two".to_string(),
                "waterfall".to_string(),
                "stacked".to_string(),
            ]),
            ..Default::default()
        },
        "Daniel",
        now(),
        Some(&seen()),
        None,
    )
    .unwrap();
    let (redo, _) =
        PickEditor::apply(&deck.load(), &undo, "Daniel", now(), Some(&seen()), None).unwrap();

    let after: Vec<String> = files.iter().map(|f| deck.read(&format!("deck/{f}"))).collect();
    assert_eq!(after, before);
    assert!(!deck.exists("deck/picks-resolved.yaml"));
    assert!(!deck.exists("deck/comments-resolved.yaml"));
    assert_eq!(redo.pick.as_deref(), Some("p4kx"));
    assert_eq!(redo.keep.as_deref(), Some("stacked"));
    assert_eq!(
        redo.shown,
        Some(vec![
            "two".to_string(),
            "waterfall".to_string(),
            "stacked".to_string(),
        ])
    );
}

#[test]
fn an_order_shown_that_isnt_the_picks_variants_is_refused() {
    let deck = offering();
    let err = PickEditor::apply(
        &deck.load(),
        &PickChange {
            pick: Some("p4kx".to_string()),
            keep: Some("two".to_string()),
            shown: Some(vec!["two".to_string(), "stacked".to_string()]),
            ..Default::default()
        },
        "Daniel",
        now(),
        Some(&seen()),
        None,
    )
    .unwrap_err();
    assert_eq!(
        err.message,
        "pick p4kx's variants changed since they were shown"
    );
    assert!(!deck.exists("deck/picks-resolved.yaml"));
}

#[test]
fn keeping_none_keeps_the_first_variant_in_place_and_needs_a_reason() {
    let deck = offering();
    let refused = PickEditor::apply(
        &deck.load(),
        &PickChange {
            pick: Some("p4kx".to_string()),
            keep: None,
            why: Some(" ".to_string()),
            ..Default::default()
        },
        "Daniel",
        now(),
        Some(&seen()),
        None,
    )
    .unwrap_err();
    PickEditor::apply(
        &deck.load(),
        &PickChange {
            pick: Some("p4kx".to_string()),
            keep: None,
            why: Some("None of them shows the gap".to_string()),
            ..Default::default()
        },
        "Daniel",
        now(),
        Some(&seen()),
        None,
    )
    .unwrap();

    assert_eq!(refused.message, "say why none of the variants will do");
    let slide_ids: Vec<String> = deck.load().slides.into_iter().map(|s| s.id).collect();
    assert_eq!(slide_ids, vec!["one", "two"]);
    let resolved = PickFile::load_resolved(&deck.deck_dir(), &deck.root, None).unwrap();
    assert_eq!(
        resolved[0].resolved,
        Some(PickResolution {
            by: Some("Daniel".to_string()),
            date: Some("2026-11-02 18:40".to_string()),
            rev: Some("8b21d07".to_string()),
            shown: None,
            chosen: "none".to_string(),
            why: Some("None of them shows the gap".to_string()),
        })
    );
}

#[test]
fn keeping_none_marks_the_slide_kept_rejected_until_its_redo_deletes_the_mark() {
    let deck = offering();
    let two = deck.read("deck/slides/two.yaml");

    PickEditor::apply(
        &deck.load(),
        &PickChange {
            pick: Some("p4kx".to_string()),
            keep: None,
            why: Some("None of them shows the gap".to_string()),
            ..Default::default()
        },
        "Daniel",
        now(),
        Some(&seen()),
        None,
    )
    .unwrap();
    let rejected = deck.load();

    assert_eq!(
        deck.read("deck/slides/two.yaml"),
        format!("rejected: p4kx\n{two}")
    );
    assert_eq!(
        rejected.slides[1].rejected,
        Some(Rejection {
            pick: "p4kx".to_string(),
            why: Some("None of them shows the gap".to_string()),
        })
    );
    let payload = PayloadBuilder::build(&rejected, 1, |p: &str, _| p.to_string(), None);
    assert_eq!(
        payload.slides[1].rejected,
        Some(Rejection {
            pick: "p4kx".to_string(),
            why: Some("None of them shows the gap".to_string()),
        })
    );
}

#[test]
fn undoing_none_deletes_the_rejected_mark() {
    let deck = offering();
    let two = deck.read("deck/slides/two.yaml");
    let (undo, _) = PickEditor::apply(
        &deck.load(),
        &PickChange {
            pick: Some("p4kx".to_string()),
            keep: None,
            why: Some("No".to_string()),
            ..Default::default()
        },
        "Daniel",
        now(),
        Some(&seen()),
        None,
    )
    .unwrap();
    PickEditor::apply(&deck.load(), &undo, "Daniel", now(), Some(&seen()), None).unwrap();
    assert_eq!(deck.read("deck/slides/two.yaml"), two);
}

#[test]
fn choosing_again_reopens_a_pick_kept_none_of_from_the_commit_it_was_resolved_at() {
    let deck = offering();
    deck.write(
        "deck/comments.yaml",
        "- id: c1\n  slide: waterfall\n  at: [0, 0]\n  text: Too busy",
    );
    git_commit(&deck.root, "offered", &[]);
    let files = [
        "presentation.yaml",
        "picks.yaml",
        "slides/two.yaml",
        "slides/stacked.yaml",
        "slides/waterfall.yaml",
    ];
    let offered: Vec<String> = files.iter().map(|f| deck.read(&format!("deck/{f}"))).collect();
    let (_, head, _) = Revisions::run(&deck.deck_dir(), &["rev-parse", "HEAD"]).unwrap();
    let snap = Snapshot {
        rev: head.trim().to_string(),
        shared: false,
        slides: HashSet::new(),
    };
    PickEditor::apply(
        &deck.load(),
        &PickChange {
            pick: Some("p4kx".to_string()),
            keep: None,
            why: Some("No".to_string()),
            ..Default::default()
        },
        "Daniel",
        now(),
        Some(&snap),
        None,
    )
    .unwrap();

    let (undo, _) = PickEditor::apply(
        &deck.load(),
        &PickChange {
            pick: Some("p4kx".to_string()),
            revisit: true,
            ..Default::default()
        },
        "Daniel",
        now(),
        Some(&snap),
        None,
    )
    .unwrap();

    let after: Vec<String> = files.iter().map(|f| deck.read(&format!("deck/{f}"))).collect();
    assert_eq!(after, offered);
    assert!(!deck.exists("deck/picks-resolved.yaml"));
    let comments = deck.load().comments;
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].slide, "two");
    assert_eq!(undo.pick.as_deref(), Some("p4kx"));
    assert_eq!(undo.keep, None);
    assert_eq!(undo.why.as_deref(), Some("No"));
}

#[test]
fn choosing_again_is_refused_for_a_pick_that_kept_a_variant() {
    let deck = offering();
    PickEditor::apply(
        &deck.load(),
        &PickChange {
            pick: Some("p4kx".to_string()),
            keep: Some("stacked".to_string()),
            ..Default::default()
        },
        "Daniel",
        now(),
        Some(&seen()),
        None,
    )
    .unwrap();
    let err = PickEditor::apply(
        &deck.load(),
        &PickChange {
            pick: Some("p4kx".to_string()),
            revisit: true,
            ..Default::default()
        },
        "Daniel",
        now(),
        Some(&seen()),
        None,
    )
    .unwrap_err();
    assert_eq!(
        err.message,
        "pick p4kx kept stacked, so there's nothing to choose again"
    );
}

#[test]
fn a_rejected_mark_naming_no_pick_resolved_with_none_is_an_error() {
    let cases = [
        (
            "zzzz",
            "rejected names no pick resolved with none in picks-resolved.yaml",
        ),
        (
            "p4kx",
            "rejected names pick p4kx, which kept stacked rather than none",
        ),
    ];
    for (pick, problem) in cases {
        let deck = offering();
        PickEditor::apply(
            &deck.load(),
            &PickChange {
                pick: Some("p4kx".to_string()),
                keep: Some("stacked".to_string()),
                ..Default::default()
            },
            "Daniel",
            now(),
            Some(&seen()),
            None,
        )
        .unwrap();
        deck.write(
            "deck/slides/two.yaml",
            &format!("rejected: {pick}\nlayout: content"),
        );
        let slide = &deck.load().slides[1];
        assert!(slide.error.as_ref().unwrap().to_string().contains(problem));
    }
}

#[test]
fn a_resolution_written_with_shown_as_a_list_fails_to_load() {
    let deck = offering();
    deck.write(
        "deck/picks-resolved.yaml",
        &format!("{PICKS}\n  resolved:\n    shown: [two, stacked, waterfall]\n    chosen: two"),
    );
    let err = PickFile::load_resolved(&deck.deck_dir(), &deck.root, None).unwrap_err();
    assert!(err
        .to_string()
        .contains("write shown as each letter the reviewer saw with its variant, as A: two"));
}

#[test]
fn an_indented_pick_archives_at_the_files_margin_and_reopens_at_its_own() {
    let deck = offering();
    let indented: String = PICKS
        .lines()
        .map(|l| format!("  {l}"))
        .collect::<Vec<_>>()
        .join("\n");
    let other = "  - id: q9zz\n    variants:\n      - { slide: other, intent: Alone }";
    deck.write("deck/picks.yaml", &format!("{indented}\n\n{other}"));
    deck.write("deck/slides/other.yaml", "layout: content");

    let (undo, _) = PickEditor::apply(
        &deck.load(),
        &PickChange {
            pick: Some("p4kx".to_string()),
            keep: Some("two".to_string()),
            ..Default::default()
        },
        "Daniel",
        now(),
        Some(&seen()),
        None,
    )
    .unwrap();
    let archived = deck.read("deck/picks-resolved.yaml");
    PickEditor::apply(&deck.load(), &undo, "Daniel", now(), Some(&seen()), None).unwrap();

    assert!(archived.starts_with("- id: p4kx\n  by: Claude"));
    assert_eq!(
        deck.read("deck/picks.yaml"),
        format!("{indented}\n\n{other}\n")
    );
}

#[test]
fn a_keep_that_fails_midway_writes_nothing() {
    let deck = offering();
    let presentation = deck.load();
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nslides: [one, two]",
    );
    let picks = deck.read("deck/picks.yaml");

    let err = PickEditor::apply(
        &presentation,
        &PickChange {
            pick: Some("p4kx".to_string()),
            keep: Some("two".to_string()),
            ..Default::default()
        },
        "Daniel",
        now(),
        Some(&seen()),
        None,
    );
    assert!(err.is_err());
    assert_eq!(deck.read("deck/picks.yaml"), picks);
    assert!(deck.exists("deck/slides/stacked.yaml"));
    assert!(!deck.exists("deck/picks-resolved.yaml"));
}
