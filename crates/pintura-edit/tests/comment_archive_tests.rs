mod common;

use std::collections::HashSet;

use chrono::{Duration, NaiveDate, NaiveDateTime};
use common::{DeckFixture, git, git_commit};
use pintura_edit::{Checks, CommentChange, CommentEditor, CommentList, Saves, Snapshot};
use pintura_loader::CommentFile;
use pintura_model::model::{Comment, Resolution};
use pintura_model::slide_selection::SlideSelection;
use pintura_model::yaml::Origin;

fn now() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 10, 7)
        .unwrap()
        .and_hms_opt(17, 30, 0)
        .unwrap()
}

fn seen() -> Snapshot {
    Snapshot {
        rev: "abc1234".to_string(),
        shared: false,
        slides: HashSet::new(),
    }
}

const DONE: &str = "\
- id: a1
  slide: two
  element: title
  at: [12, 8]
  by: Daniel
  date: 2026-10-07 13:00
  text: Say what the results are
  done: Named the 18% growth";

const OPEN: &str = "\
- id: b2
  slide: two
  at: [480, 300]
  by: Daniel
  date: 2026-10-07 13:05
  text: Too empty";

fn resolved(deck: &DeckFixture) -> Vec<Comment> {
    CommentFile::load_resolved(&deck.deck_dir(), &deck.root, None).unwrap()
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
fn resolving_a_comment_moves_it_to_the_archive_and_its_undo_reopens_it_as_it_was() {
    let deck = DeckFixture::new();
    let written = format!("{DONE}\n\n{OPEN}");
    deck.write("deck/comments.yaml", &written);

    let undo = CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            resolve: Some("a1".to_string()),
            ..Default::default()
        },
        "Ana",
        now(),
        Some(&seen()),
        None,
    )
    .unwrap();
    let left: Vec<String> = deck.load().comments.into_iter().map(|c| c.id).collect();
    let archived = deck.read("deck/comments-resolved.yaml");
    CommentEditor::apply(&deck.load(), &undo, "Ana", now(), Some(&seen()), None).unwrap();

    assert_eq!(left, vec!["b2"]);
    assert_eq!(
        archived,
        format!("{DONE}\n  resolved: {{ by: Ana, date: 2026-10-07 17:30, rev: abc1234, outcome: accepted }}\n")
    );
    assert_eq!(undo.reopen.as_deref(), Some("a1"));
    assert_eq!(undo.before.as_deref(), Some("b2"));
    assert_eq!(deck.read("deck/comments.yaml"), format!("{written}\n"));
    assert!(!deck.exists("deck/comments-resolved.yaml"));
}

#[test]
fn resolving_records_how_the_thread_ended() {
    let cases = [
        ("done: Did it", "accepted"),
        (
            "done: Did it\nreplies:\n  - { by: Daniel, text: Shorter, done: Cut it }",
            "partly",
        ),
        (
            "done: Did it\nreplies:\n  - { by: Daniel, revert: true, done: Put it back }",
            "reverted",
        ),
        (
            "done: Did it\nreplies:\n  - { by: Daniel, text: Shorter, done: Cut it }\n  - { by: Daniel, revert: true }",
            "reverted",
        ),
        ("skipped: No data", "skipped"),
        (
            "skipped: No data\nreplies:\n  - { by: Daniel, text: It's in the book, done: Added it }",
            "partly",
        ),
        ("", "withdrawn"),
        (
            "done: Did it\nreplies:\n  - { by: Daniel, text: Shorter }",
            "withdrawn",
        ),
    ];

    for (thread, outcome) in cases {
        let deck = DeckFixture::new();
        let marks = if thread.is_empty() {
            String::new()
        } else {
            format!(
                "\n{}",
                thread
                    .lines()
                    .map(|l| format!("  {l}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        };
        deck.write(
            "deck/comments.yaml",
            &format!("- id: a1\n  slide: two\n  at: [0, 0]\n  text: Do it{marks}\n"),
        );
        CommentEditor::apply(
            &deck.load(),
            &CommentChange {
                resolve: Some("a1".to_string()),
                ..Default::default()
            },
            "Ana",
            now(),
            Some(&seen()),
            None,
        )
        .unwrap();
        assert_eq!(
            resolved(&deck)[0].resolved.as_ref().unwrap().outcome,
            outcome,
            "thread:\n{thread}"
        );
    }
}

#[test]
fn resolving_adds_after_what_was_resolved_before_and_notes_changes_not_yet_committed() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", &format!("{DONE}\n\n{OPEN}"));

    CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            resolve: Some("b2".to_string()),
            ..Default::default()
        },
        "Ana",
        now(),
        Some(&seen()),
        None,
    )
    .unwrap();
    CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            resolve: Some("a1".to_string()),
            ..Default::default()
        },
        "Ana",
        now() + Duration::minutes(5),
        Some(&Snapshot {
            rev: "def5678".to_string(),
            shared: true,
            slides: HashSet::new(),
        }),
        None,
    )
    .unwrap();

    assert!(!deck.exists("deck/comments.yaml"));
    let archived = resolved(&deck);
    let ids: Vec<&str> = archived.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, vec!["b2", "a1"]);
    assert_eq!(
        archived[1].resolved,
        Some(Resolution {
            by: Some("Ana".to_string()),
            date: Some("2026-10-07 17:35".to_string()),
            rev: Some("def5678".to_string()),
            uncommitted: true,
            outcome: "accepted".to_string(),
        })
    );
    assert!(deck.read("deck/comments-resolved.yaml").contains(
        "resolved: { by: Ana, date: 2026-10-07 17:35, rev: def5678, uncommitted: true, outcome: accepted }"
    ));
}

#[test]
fn resolving_several_at_once_is_undone_at_once() {
    let deck = DeckFixture::new();
    let written = format!("{DONE}\n\n{OPEN}");
    deck.write("deck/comments.yaml", &written);
    let both = CommentChange {
        many: Some(vec![
            CommentChange {
                resolve: Some("a1".to_string()),
                ..Default::default()
            },
            CommentChange {
                resolve: Some("b2".to_string()),
                ..Default::default()
            },
        ]),
        ..Default::default()
    };

    let undo = CommentEditor::apply(&deck.load(), &both, "Ana", now(), Some(&seen()), None)
        .unwrap();
    let archived = resolved(&deck).len();
    CommentEditor::apply(&deck.load(), &undo, "Ana", now(), Some(&seen()), None).unwrap();

    assert_eq!(archived, 2);
    assert_eq!(deck.read("deck/comments.yaml"), format!("{written}\n"));
    assert!(!deck.exists("deck/comments-resolved.yaml"));
}

#[test]
fn resolving_a_comment_someone_already_resolved_is_a_conflict() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", OPEN);

    let err = CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            resolve: Some("a1".to_string()),
            ..Default::default()
        },
        "Ana",
        now(),
        Some(&seen()),
        None,
    )
    .unwrap_err();
    assert!(err.conflict);
    assert_eq!(err.message, "comment a1 is gone; someone resolved it");
}

#[test]
fn a_new_comment_and_a_reply_record_the_version_the_reviewer_saw() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", DONE);

    CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            add: Some(draft_comment("two", [1.0, 2.0], "Hi")),
            ..Default::default()
        },
        "Ana",
        now(),
        Some(&Snapshot {
            rev: "abc1234".to_string(),
            shared: false,
            slides: HashSet::from(["two".to_string()]),
        }),
        None,
    )
    .unwrap();
    CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            reply: Some("a1".to_string()),
            text: Some("Shorter".to_string()),
            ..Default::default()
        },
        "Ana",
        now(),
        Some(&Snapshot {
            rev: "abc1234".to_string(),
            shared: false,
            slides: HashSet::from(["one".to_string()]),
        }),
        None,
    )
    .unwrap();

    let comments = deck.load().comments;
    assert_eq!(comments[1].rev.as_deref(), Some("abc1234"));
    assert!(comments[1].uncommitted);
    let reply = &comments[0].replies.as_ref().unwrap()[0];
    assert_eq!(reply.rev.as_deref(), Some("abc1234"));
    assert!(!reply.uncommitted);
    assert!(deck
        .read("deck/comments.yaml")
        .contains("  date: 2026-10-07 17:30\n  rev: abc1234\n  uncommitted: true\n  text: Hi"));
}

#[test]
fn a_new_comment_outside_a_repository_records_no_version() {
    let deck = DeckFixture::new();
    CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            add: Some(draft_comment("two", [1.0, 2.0], "Hi")),
            ..Default::default()
        },
        "Ana",
        now(),
        None,
        None,
    )
    .unwrap();
    assert!(!deck.read("deck/comments.yaml").contains("rev:"));
}

#[test]
fn a_new_comment_takes_an_id_no_resolved_comment_had() {
    let deck = DeckFixture::new();
    let many: String = (0..400)
        .map(|i| {
            format!(
                "- id: x{i:03}\n  slide: two\n  at: [0, 0]\n  text: Old\n  resolved: {{ outcome: accepted }}"
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    deck.write("deck/comments-resolved.yaml", &many);

    CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            add: Some(draft_comment("two", [1.0, 2.0], "Hi")),
            ..Default::default()
        },
        "Ana",
        now(),
        None,
        None,
    )
    .unwrap();

    let id = deck.load().comments[0].id.clone();
    assert!(!resolved(&deck).iter().any(|c| c.id == id));
}

#[test]
fn a_live_comment_carrying_a_resolution_fails_to_load() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/comments.yaml",
        &format!("{DONE}\n  resolved: {{ outcome: accepted }}"),
    );
    let err = deck.try_load().unwrap_err();
    assert!(err.to_string().contains("resolved"));
}

#[test]
fn comments_resolved_lists_the_archive_in_the_order_it_was_resolved_with_each_outcome() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", &format!("{DONE}\n\n{OPEN}"));
    CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            resolve: Some("b2".to_string()),
            ..Default::default()
        },
        "Ana",
        now(),
        Some(&seen()),
        None,
    )
    .unwrap();
    CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            resolve: Some("a1".to_string()),
            ..Default::default()
        },
        "Ana",
        now(),
        Some(&seen()),
        None,
    )
    .unwrap();

    let mut out = Vec::new();
    let exit =
        CommentList::write_resolved(&deck.deck_dir(), false, &mut out, None, None)
            .unwrap();
    assert_eq!(exit, 0);
    let text = String::from_utf8(out).unwrap();
    assert!(text.starts_with("b2  two at [480, 300]  withdrawn by Ana, 2026-10-07 17:30 at abc1234\n"));
    assert!(text.contains(
        "a1  two/title  accepted by Ana, 2026-10-07 17:30 at abc1234\n    Daniel, 2026-10-07 13:00: Say what the results are\n    done: Named the 18% growth\n"
    ));
    assert!(text.ends_with("2 resolved comments: 1 accepted, 1 withdrawn.\n"));
}

#[test]
fn comments_resolved_without_an_archive_says_so() {
    let deck = DeckFixture::new();
    let mut out = Vec::new();
    CommentList::write_resolved(&deck.deck_dir(), false, &mut out, None, None).unwrap();
    assert_eq!(String::from_utf8(out).unwrap().trim(), "no resolved comments");
}

#[test]
fn comments_resolved_filters_by_slides_including_deleted_stems_and_by_last() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/comments-resolved.yaml",
        "- id: a1\n  slide: one\n  at: [0, 0]\n  text: First\n  done: Did first\n  resolved: { by: Ana, date: 2026-10-07 17:00, outcome: accepted }\n\n\
         - id: b2\n  slide: two\n  at: [0, 0]\n  text: Second\n  resolved: { by: Ana, date: 2026-10-07 17:10, outcome: withdrawn }\n\n\
         - id: c3\n  slide: deleted-slide\n  at: [0, 0]\n  text: Third\n  resolved: { by: Ana, date: 2026-10-07 17:20, outcome: removed }\n\n\
         - id: d4\n  slide: two\n  at: [0, 0]\n  text: Fourth\n  done: Did fourth\n  resolved: { by: Ana, date: 2026-10-07 17:30, outcome: accepted }\n",
    );

    let mut by_slide = Vec::new();
    let mut by_deleted = Vec::new();
    let mut last_two = Vec::new();
    let mut slide_and_last = Vec::new();

    CommentList::write_resolved(
        &deck.deck_dir(),
        false,
        &mut by_slide,
        Some(&SlideSelection::parse("2").unwrap()),
        None,
    )
    .unwrap();
    CommentList::write_resolved(
        &deck.deck_dir(),
        false,
        &mut by_deleted,
        Some(&SlideSelection::parse("deleted-slide").unwrap()),
        None,
    )
    .unwrap();
    CommentList::write_resolved(&deck.deck_dir(), false, &mut last_two, None, Some(2))
        .unwrap();
    CommentList::write_resolved(
        &deck.deck_dir(),
        true,
        &mut slide_and_last,
        Some(&SlideSelection::parse("two").unwrap()),
        Some(1),
    )
    .unwrap();

    let by_slide = String::from_utf8(by_slide).unwrap();
    assert!(by_slide.contains("b2  two"));
    assert!(by_slide.contains("d4  two"));
    assert!(!by_slide.contains("a1"));
    assert!(by_slide.contains("2 resolved comments on the slides named: 1 accepted, 1 withdrawn."));

    let by_deleted = String::from_utf8(by_deleted).unwrap();
    assert!(by_deleted.contains("c3  deleted-slide"));
    assert!(by_deleted.contains("1 resolved comment on the slides named: 1 removed."));

    let last_two = String::from_utf8(last_two).unwrap();
    assert!(!last_two.contains("a1"));
    assert!(!last_two.contains("b2"));
    assert!(last_two.contains("c3  deleted-slide"));
    assert!(last_two.contains("d4  two"));
    assert!(
        last_two.contains("showing last 2 of 4 resolved comments: 2 accepted, 1 withdrawn, 1 removed.")
    );

    let json: serde_json::Value = serde_json::from_slice(&slide_and_last).unwrap();
    assert_eq!(json.as_array().unwrap().len(), 1);
    assert_eq!(json[0]["id"], "d4");
}

#[test]
fn resolved_on_named_slides_lists_the_archive_of_a_deck_that_fails_to_load() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/presentation.yaml",
        "name: Broken\ntheme: ../missing\nslides: [one, two]",
    );
    deck.write(
        "deck/comments-resolved.yaml",
        "- id: a1\n  slide: two\n  at: [0, 0]\n  text: First\n  resolved: { by: Ana, date: 2026-10-07 17:00, outcome: withdrawn }\n",
    );
    let mut out = Vec::new();
    CommentList::write_resolved(
        &deck.deck_dir(),
        false,
        &mut out,
        Some(&SlideSelection::parse("two").unwrap()),
        None,
    )
    .unwrap();
    assert!(String::from_utf8(out).unwrap().contains("a1  two"));
}

#[test]
fn the_check_warns_when_comments_go_uncommitted_in_a_repository() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", OPEN);
    deck.write(
        "deck/comments-resolved.yaml",
        &format!("{DONE}\n  resolved: {{ outcome: accepted }}"),
    );
    git_commit(&deck.root, "First", &["deck/presentation.yaml", "deck/slides", "theme"]);

    let untracked = Checks::comments(&deck.load());
    git(&deck.root, &["add", "deck/comments.yaml", "deck/comments-resolved.yaml"]);
    let tracked = Checks::comments(&deck.load());

    let messages: Vec<&str> = untracked.iter().map(|f| f.message.as_str()).collect();
    assert_eq!(
        messages,
        [
            "comments.yaml isn't in git, so a thread resolved from it leaves no history; commit it with the slides",
            "comments-resolved.yaml isn't in git, so the resolved threads in it have no history; commit it with the slides",
        ]
    );
    assert_eq!(tracked, []);
}

#[test]
fn the_check_says_nothing_of_comments_outside_a_repository() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", OPEN);

    assert_eq!(Checks::comments(&deck.load()), []);
}

#[test]
fn changing_only_the_archive_leaves_nothing_to_save() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "First", &[]);

    deck.write(
        "deck/comments-resolved.yaml",
        &format!("{DONE}\n  resolved: {{ outcome: accepted }}"),
    );

    assert!(!Saves::status(&deck.deck_dir()).unwrap().unsaved);
    let snapshot = Saves::snapshot(&deck.deck_dir()).unwrap();
    assert!(!snapshot.uncommitted("one") && !snapshot.uncommitted("two"));
}
