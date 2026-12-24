mod common;

use std::collections::HashSet;
use std::fs;

use chrono::{NaiveDate, NaiveDateTime};
use common::{DeckFixture, git_commit};
use pintura_edit::{
    Checks, CommentChange, CommentEditor, FontSetting, ListEntry, PageEdits, Patcher, PickChange, PickEditor,
    PickList, Saves, SlideMove, Snapshot,
};
use pintura_loader::PickFile;
use pintura_model::files::Revisions;
use pintura_model::model::{Comment, PickResolution, Rejection};
use pintura_model::yaml::Origin;
use pintura_scene::{Measurement, PayloadBuilder};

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

#[test]
fn the_checks_warn_of_an_open_pick_and_reach_its_later_variants() {
    let deck = offering();
    fs::remove_file(deck.path_to("deck/slides/waterfall.yaml")).unwrap();
    deck.write(
        "deck/slides/stacked.yaml",
        "layout: content\ntitle: { text: Stacked, frame: [40, 30, 880, 56] }",
    );
    let fonts = FontSetting { wsl: false, windows_fonts_visible: false };

    let findings = Checks::all(&deck.load(), &Measurement::default(), &fonts, false);

    let found: Vec<(&str, &str, &str)> =
        findings.iter().map(|f| (f.level.as_str(), f.kind.as_str(), f.where_at.as_str())).collect();
    assert_eq!(
        found,
        [
            ("error", "structure", "waterfall"),
            ("warning", "consistency", "stacked/title"),
            ("warning", "picks", "two"),
        ]
    );
    assert_eq!(
        findings[2].to_string(),
        "pick p4kx waits on the reviewer to keep one of two, stacked, waterfall; the export draws two in \
         deck/picks.yaml:1; see pintura --docs picks"
    );
}

#[test]
fn a_pick_of_one_variant_or_more_than_three_is_an_error() {
    for (slides, problem) in [
        ("two", "pick p4kx offers only two; offer two or three variants, or list the slide in slides"),
        (
            "two,stacked,waterfall,four",
            "pick p4kx offers 4 variants, two, stacked, waterfall, four; offer the three most different at most",
        ),
    ] {
        let deck = offering();
        deck.write("deck/slides/four.yaml", "layout: content");
        let variants: Vec<String> =
            slides.split(',').map(|slide| format!("    - {{ slide: {slide}, intent: It }}")).collect();
        deck.write("deck/picks.yaml", &format!("- id: p4kx\n  variants:\n{}", variants.join("\n")));

        let findings = Checks::picks(&deck.load());

        assert_eq!(findings.len(), 1);
        assert_eq!((findings[0].level.as_str(), findings[0].message.as_str()), ("error", problem));
    }
}

#[test]
fn a_draft_says_a_pick_was_resolved_rather_than_its_variants_added_and_removed() {
    for keep in [Some("waterfall"), None] {
        let deck = offering();
        git_commit(&deck.root, "offered", &[]);
        let change = PickChange {
            pick: Some("p4kx".to_string()),
            keep: keep.map(str::to_string),
            why: Some("Says it best".to_string()),
            ..Default::default()
        };
        let (_, wrote) = PickEditor::apply(&deck.load(), &change, "Daniel", now(), Some(&seen()), None).unwrap();
        for (path, before) in &wrote {
            PageEdits::wrote(&deck.deck_dir(), path, before.as_deref());
        }

        let drafted = Saves::draft(&deck.deck_dir(), None, None).unwrap();
        let parts = Saves::parts(&deck.deck_dir(), &deck.load()).unwrap();

        assert_eq!(drafted, "Resolved the pick on slide 2", "{keep:?}");
        assert!(parts.iter().all(|part| part.label != "The theme"), "{parts:?}");
        assert!(
            parts.iter().any(|part| {
                ["deck/picks.yaml", "deck/presentation.yaml"].iter().all(|file| part.files.iter().any(|f| f == file))
            }),
            "{parts:?}"
        );
    }
}

#[test]
fn the_check_on_a_rejected_slide_says_whether_it_changed_since_the_commit_it_was_rejected_at() {
    for (edited, message) in [
        (false, "two was rejected in pick p4kx: No; redo it, then delete rejected: p4kx"),
        (
            true,
            "two has changed since it was rejected in pick p4kx: No; if this is the redo, delete rejected: p4kx",
        ),
    ] {
        let deck = offering();
        git_commit(&deck.root, "offered", &[]);
        let (_, head, _) = Revisions::run(&deck.root, &["rev-parse", "HEAD"]).unwrap();
        let seen = Snapshot { rev: head.trim().to_string(), shared: false, slides: HashSet::new() };
        let change =
            PickChange { pick: Some("p4kx".to_string()), why: Some("No".to_string()), ..Default::default() };
        PickEditor::apply(&deck.load(), &change, "Daniel", now(), Some(&seen), None).unwrap();
        git_commit(&deck.root, "rejected", &[]);
        if edited {
            let slide = deck.read("deck/slides/two.yaml");
            deck.write("deck/slides/two.yaml", &format!("{slide}hide: [page]\n"));
        }

        let findings = Checks::picks(&deck.load());

        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].message, message);
    }
}
