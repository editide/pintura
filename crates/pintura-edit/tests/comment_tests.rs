mod common;

use chrono::{NaiveDate, NaiveDateTime};
use common::DeckFixture;
use pintura_edit::{CommentChange, CommentEditor, CommentList};
use pintura_model::model::Comment;
use pintura_model::slide_selection::SlideSelection;
use pintura_model::yaml::Origin;

fn now() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 10, 7)
        .unwrap()
        .and_hms_opt(14, 3, 0)
        .unwrap()
}

const TWO_COMMENTS: &str = "\
- id: a1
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
    Add the chart from the book.";

const THREAD: &str = "\
- id: a1
  slide: two
  element: title
  at: [12, 8]
  by: Daniel
  date: 2026-10-07 13:00
  text: Say what the results are
  done: Named the 18% growth
  replies:
    - by: Daniel
      date: 2026-10-07 15:00
      text: Shorter
      done: Cut it to six words
    - by: Daniel
      date: 2026-10-07 16:00
      revert: true";

fn draft_comment(slide: &str, element: Option<&str>, at: [f64; 2], text: &str) -> Comment {
    Comment {
        id: String::new(),
        slide: slide.to_string(),
        element: element.map(|s| s.to_string()),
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
fn slides_narrow_the_comments_listed() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/comments.yaml",
        &format!("{TWO_COMMENTS}\n\n- {{ id: c3, slide: one, at: [0, 0], text: Hello }}"),
    );
    let mut first = Vec::new();
    let mut second = Vec::new();

    CommentList::write(
        &deck.load(),
        false,
        &mut first,
        Some(&SlideSelection::parse("1").unwrap()),
        false,
    )
    .unwrap();
    CommentList::write(
        &deck.load(),
        false,
        &mut second,
        Some(&SlideSelection::parse("two").unwrap()),
        false,
    )
    .unwrap();

    let first_str = String::from_utf8(first).unwrap();
    let second_str = String::from_utf8(second).unwrap();
    assert!(first_str.starts_with("c3  one at [0, 0]"));
    assert!(first_str.contains("1 comment on the slides named in deck/comments.yaml: 1 open"));
    assert!(!second_str.contains("c3"));
    assert!(second_str.contains("2 comments on the slides named"));
}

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
    assert_eq!(comments[1].text, "Too empty.\nAdd the chart from the book.");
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
    assert_eq!(err.problem, "unknown key colour");
    assert_eq!(err.origin.to_string(), "deck/comments.yaml:5");
    assert_eq!(err.topic, "comments");
}

#[test]
fn two_comments_with_one_id_fail_to_load() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/comments.yaml",
        "- { id: a1, slide: one, at: [0, 0], text: Hi }\n- { id: a1, slide: two, at: [0, 0], text: Hi }",
    );
    let err = deck.try_load().unwrap_err();
    assert_eq!(err.problem, "comment a1 is written twice");
    assert_eq!(err.origin.line, 2);
}

#[test]
fn a_comment_an_agent_finished_or_passed_on_carries_its_note() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/comments.yaml",
        &format!(
            "{TWO_COMMENTS}\n  done: Named the 18% growth\n\n- {{ id: c3, slide: one, at: [0, 0], text: Add a logo, skipped: The theme has none }}"
        ),
    );
    let comments = deck.load().comments;
    let marks: Vec<(Option<&str>, Option<&str>)> = comments
        .iter()
        .map(|c| (c.done.as_deref(), c.skipped.as_deref()))
        .collect();
    assert_eq!(
        marks,
        vec![
            (None, None),
            (Some("Named the 18% growth"), None),
            (None, Some("The theme has none")),
        ]
    );
}

#[test]
fn a_comment_both_done_and_skipped_fails_to_load() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/comments.yaml",
        "- { id: a1, slide: one, at: [0, 0], text: Hi, done: Yes, skipped: No }",
    );
    let err = deck.try_load().unwrap_err();
    assert_eq!(err.problem, "comment a1 is either done or skipped, not both");
}

#[test]
fn adding_a_comment_writes_it_after_those_on_its_slide_and_earlier_ones_and_answers_with_its_removal() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", TWO_COMMENTS);
    let draft = draft_comment("one", Some("subtitle"), [4.5, 2.0], "Date it");

    let undo = CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            add: Some(draft),
            ..Default::default()
        },
        "Ana",
        now(),
        None,
        None,
    )
    .unwrap();

    let id = undo.remove.as_deref().unwrap();
    let written = deck.read("deck/comments.yaml");
    let expected = format!(
        "- id: {id}\n  slide: one\n  element: subtitle\n  at: [4.5, 2]\n  by: Ana\n  date: 2026-10-07 14:03\n  text: Date it\n\n{TWO_COMMENTS}\n"
    );
    assert_eq!(written, expected);
    assert_eq!(id.len(), 4);
    let slides: Vec<String> = deck.load().comments.into_iter().map(|c| c.slide).collect();
    assert_eq!(slides, vec!["one", "two", "two"]);
}

#[test]
fn adding_a_comment_to_a_presentation_without_any_creates_the_file() {
    let deck = DeckFixture::new();
    let draft = draft_comment("two", None, [100.0, 200.0], "Needs: a chart\nand a source");

    CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            add: Some(draft),
            ..Default::default()
        },
        "Ana",
        now(),
        None,
        None,
    )
    .unwrap();

    let comments = deck.load().comments;
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].text, "Needs: a chart\nand a source");
    assert_eq!(comments[0].element, None);
}

#[test]
fn removing_a_comment_leaves_the_others_as_written_and_answers_with_the_comment_to_add_back() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", TWO_COMMENTS);

    let undo = CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            remove: Some("a1".to_string()),
            ..Default::default()
        },
        "Ana",
        now(),
        None,
        None,
    )
    .unwrap();
    let removed = deck.read("deck/comments.yaml");
    CommentEditor::apply(&deck.load(), &undo, "Ana", now(), None, None).unwrap();

    let b2_start = TWO_COMMENTS.find("- id: b2").unwrap();
    assert_eq!(removed, format!("{}\n", &TWO_COMMENTS[b2_start..]));
    assert_eq!(deck.read("deck/comments.yaml"), format!("{TWO_COMMENTS}\n"));
}

#[test]
fn removing_the_last_comment_deletes_the_file() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/comments.yaml",
        "- { id: a1, slide: one, at: [0, 0], text: Hi }",
    );
    CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            remove: Some("a1".to_string()),
            ..Default::default()
        },
        "Ana",
        now(),
        None,
        None,
    )
    .unwrap();
    assert!(!deck.exists("deck/comments.yaml"));
}

#[test]
fn undoing_removing_a_comment_on_a_gone_slide_puts_it_back() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/comments.yaml",
        "- { id: a1, slide: gone, at: [0, 0], text: Hi }",
    );
    let undo = CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            remove: Some("a1".to_string()),
            ..Default::default()
        },
        "Ana",
        now(),
        None,
        None,
    )
    .unwrap();
    CommentEditor::apply(&deck.load(), &undo, "Ana", now(), None, None).unwrap();

    let comments = deck.load().comments;
    assert_eq!(comments.len(), 1);
    assert_eq!(
        (
            comments[0].id.as_str(),
            comments[0].slide.as_str(),
            comments[0].text.as_str()
        ),
        ("a1", "gone", "Hi")
    );
}

#[test]
fn rewording_a_comment_replaces_its_text_and_answers_with_the_comment_it_was() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", TWO_COMMENTS);

    let undo = CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            id: Some("b2".to_string()),
            text: Some("Fine now".to_string()),
            ..Default::default()
        },
        "Ana",
        now(),
        None,
        None,
    )
    .unwrap();

    let texts: Vec<String> = deck.load().comments.into_iter().map(|c| c.text).collect();
    assert_eq!(texts, vec!["Say what the results are", "Fine now"]);
    let restore = undo.restore.unwrap();
    assert_eq!(restore.id, "b2");
    assert_eq!(restore.text, "Too empty.\nAdd the chart from the book.");
}

#[test]
fn rewording_a_done_comment_reopens_it_and_its_undo_marks_it_done_again() {
    let deck = DeckFixture::new();
    let written = format!("{TWO_COMMENTS}\n  done: Added the margin chart");
    deck.write("deck/comments.yaml", &written);

    let undo = CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            id: Some("b2".to_string()),
            text: Some("Now cite it".to_string()),
            ..Default::default()
        },
        "Ana",
        now(),
        None,
        None,
    )
    .unwrap();
    let reopened = deck.load().comments[1].clone();
    CommentEditor::apply(&deck.load(), &undo, "Ana", now(), None, None).unwrap();

    assert_eq!(reopened.text, "Now cite it");
    assert_eq!(reopened.done, None);
    assert_eq!(deck.read("deck/comments.yaml"), format!("{written}\n"));
}

#[test]
fn a_thread_loads_each_reply_with_its_note_and_waits_on_whatever_its_last_reply_does() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", THREAD);
    let comments = deck.load().comments;
    assert_eq!(comments.len(), 1);
    let comment = &comments[0];
    assert_eq!(comment.done.as_deref(), Some("Named the 18% growth"));
    let replies = comment.replies.as_ref().unwrap();
    assert_eq!(replies.len(), 2);
    assert_eq!(
        (
            replies[0].by.as_deref(),
            replies[0].date.as_deref(),
            replies[0].text.as_deref(),
            replies[0].revert,
            replies[0].done.as_deref()
        ),
        (
            Some("Daniel"),
            Some("2026-10-07 15:00"),
            Some("Shorter"),
            false,
            Some("Cut it to six words")
        )
    );
    assert_eq!(
        (
            replies[1].by.as_deref(),
            replies[1].date.as_deref(),
            replies[1].text.as_deref(),
            replies[1].revert,
            replies[1].done.as_deref()
        ),
        (Some("Daniel"), Some("2026-10-07 16:00"), None, true, None)
    );
    assert_eq!((comment.last_done(), comment.last_skipped()), (None, None));
}

#[test]
fn a_reply_to_what_no_agent_has_marked_fails_to_load_at_its_line() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/comments.yaml",
        "- id: a1\n  slide: two\n  at: [0, 0]\n  text: Hi\n  replies:\n    - text: Also this",
    );
    let err = deck.try_load().unwrap_err();
    assert_eq!(
        err.problem,
        "comment a1 has a reply before an agent marked what it answers"
    );
    assert_eq!(err.origin.line, 6);
}

#[test]
fn a_revert_of_what_an_agent_skipped_fails_to_load() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/comments.yaml",
        "- id: a1\n  slide: two\n  at: [0, 0]\n  text: Hi\n  skipped: No\n  replies:\n    - revert: true",
    );
    let err = deck.try_load().unwrap_err();
    assert_eq!(
        err.problem,
        "comment a1 reverts what an agent skipped rather than did"
    );
}

#[test]
fn replying_to_a_done_comment_adds_the_reviewers_reply_and_its_undo_takes_it_back() {
    let deck = DeckFixture::new();
    let written = format!("{TWO_COMMENTS}\n  done: Added the margin chart");
    deck.write("deck/comments.yaml", &written);

    let undo = CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            reply: Some("b2".to_string()),
            text: Some("Now cite it".to_string()),
            ..Default::default()
        },
        "Ana",
        now(),
        None,
        None,
    )
    .unwrap();
    let replied = deck.read("deck/comments.yaml");
    CommentEditor::apply(&deck.load(), &undo, "Ana", now(), None, None).unwrap();

    let expected = format!(
        "{written}\n  replies:\n    - by: Ana\n      date: 2026-10-07 14:03\n      text: Now cite it\n"
    );
    assert_eq!(replied, expected);
    assert_eq!(deck.read("deck/comments.yaml"), format!("{written}\n"));
}

#[test]
fn reverting_a_done_reply_adds_a_revert_that_needs_no_words() {
    let deck = DeckFixture::new();
    let cut = THREAD.rfind("    - by:").unwrap();
    deck.write("deck/comments.yaml", THREAD[..cut].trim_end());

    CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            reply: Some("a1".to_string()),
            revert: true,
            ..Default::default()
        },
        "Ana",
        now(),
        None,
        None,
    )
    .unwrap();

    let comments = deck.load().comments;
    let revert = comments[0].replies.as_ref().unwrap().last().unwrap();
    assert_eq!(
        (revert.by.as_deref(), revert.text.as_deref(), revert.revert),
        (Some("Ana"), None, true)
    );
}

#[test]
fn replying_to_a_comment_still_waiting_on_an_agent_is_a_conflict() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", THREAD);

    let err = CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            reply: Some("a1".to_string()),
            text: Some("And this".to_string()),
            ..Default::default()
        },
        "Ana",
        now(),
        None,
        None,
    )
    .unwrap_err();
    assert!(err.conflict);
    assert_eq!(
        err.message,
        "comment a1 still waits on an agent; reword it instead"
    );
}

#[test]
fn rewording_a_thread_rewords_its_last_reply() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", THREAD);

    CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            id: Some("a1".to_string()),
            text: Some("Put the old title back".to_string()),
            ..Default::default()
        },
        "Ana",
        now(),
        None,
        None,
    )
    .unwrap();

    let comment = &deck.load().comments[0];
    assert_eq!(comment.text, "Say what the results are");
    let texts: Vec<Option<&str>> = comment
        .replies
        .as_ref()
        .unwrap()
        .iter()
        .map(|r| r.text.as_deref())
        .collect();
    assert_eq!(
        texts,
        vec![Some("Shorter"), Some("Put the old title back")]
    );
}

#[test]
fn resolving_a_thread_and_undoing_it_writes_it_back_as_it_was() {
    let deck = DeckFixture::new();
    let b2_start = TWO_COMMENTS.find("- id: b2").unwrap();
    let written = format!("{THREAD}\n\n{}", &TWO_COMMENTS[b2_start..]);
    deck.write("deck/comments.yaml", &written);

    let undo = CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            remove: Some("a1".to_string()),
            ..Default::default()
        },
        "Ana",
        now(),
        None,
        None,
    )
    .unwrap();
    CommentEditor::apply(&deck.load(), &undo, "Ana", now(), None, None).unwrap();

    assert_eq!(deck.read("deck/comments.yaml"), format!("{written}\n"));
}

#[test]
fn resolving_several_comments_at_once_is_undone_at_once() {
    let deck = DeckFixture::new();
    let written = format!("{TWO_COMMENTS}\n\n- {{ id: c3, slide: two, at: [0, 0], text: Keep }}");
    deck.write("deck/comments.yaml", &written);
    let both = CommentChange {
        many: Some(vec![
            CommentChange {
                remove: Some("a1".to_string()),
                ..Default::default()
            },
            CommentChange {
                remove: Some("b2".to_string()),
                ..Default::default()
            },
        ]),
        ..Default::default()
    };

    let undo = CommentEditor::apply(&deck.load(), &both, "Ana", now(), None, None).unwrap();
    let left: Vec<String> = deck.load().comments.into_iter().map(|c| c.id).collect();
    CommentEditor::apply(&deck.load(), &undo, "Ana", now(), None, None).unwrap();

    assert_eq!(left, vec!["c3"]);
    assert_eq!(deck.read("deck/comments.yaml"), format!("{written}\n"));
}

#[test]
fn resolving_several_comments_when_one_is_gone_resolves_none() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", TWO_COMMENTS);
    let both = CommentChange {
        many: Some(vec![
            CommentChange {
                remove: Some("a1".to_string()),
                ..Default::default()
            },
            CommentChange {
                remove: Some("zz".to_string()),
                ..Default::default()
            },
        ]),
        ..Default::default()
    };

    let err = CommentEditor::apply(&deck.load(), &both, "Ana", now(), None, None).unwrap_err();
    assert!(err.conflict);
    let ids: Vec<String> = deck.load().comments.into_iter().map(|c| c.id).collect();
    assert_eq!(ids, vec!["a1", "b2"]);
}

#[test]
fn changing_a_comment_someone_already_removed_is_a_conflict() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", TWO_COMMENTS);

    let err = CommentEditor::apply(
        &deck.load(),
        &CommentChange {
            id: Some("zz".to_string()),
            text: Some("Hi".to_string()),
            ..Default::default()
        },
        "Ana",
        now(),
        None,
        None,
    )
    .unwrap_err();
    assert!(err.conflict);
    assert_eq!(err.message, "comment zz is gone; someone resolved it");
}

#[test]
fn a_comment_must_be_on_a_slide_of_the_presentation_and_an_element_of_that_slide() {
    let deck = DeckFixture::new();
    let presentation = deck.load();

    let slide_err = CommentEditor::apply(
        &presentation,
        &CommentChange {
            add: Some(draft_comment("three", None, [0.0, 0.0], "Hi")),
            ..Default::default()
        },
        "Ana",
        now(),
        None,
        None,
    )
    .unwrap_err();
    let elem_err = CommentEditor::apply(
        &presentation,
        &CommentChange {
            add: Some(draft_comment("two", Some("chart"), [0.0, 0.0], "Hi")),
            ..Default::default()
        },
        "Ana",
        now(),
        None,
        None,
    )
    .unwrap_err();
    let empty_err = CommentEditor::apply(
        &presentation,
        &CommentChange {
            add: Some(draft_comment("two", None, [0.0, 0.0], "  ")),
            ..Default::default()
        },
        "Ana",
        now(),
        None,
        None,
    )
    .unwrap_err();

    assert_eq!(slide_err.message, "no slide three");
    assert_eq!(elem_err.message, "no element chart on two");
    assert_eq!(empty_err.message, "a comment needs words");
}

#[test]
fn comments_lists_them_in_deck_order_with_the_line_that_writes_what_each_points_at() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/comments.yaml",
        &format!(
            "{TWO_COMMENTS}\n\n- {{ id: c3, slide: one, element: subtitle, at: [0, 0], text: Date it, done: Dated it March 2026 }}\n\
             - {{ id: d4, slide: two, element: page, at: [0, 0], text: Drop the number, skipped: The layout sets it }}"
        ),
    );
    let mut open_only = Vec::new();
    let mut all = Vec::new();

    let exit_open = CommentList::write(&deck.load(), false, &mut open_only, None, false).unwrap();
    let exit_all = CommentList::write(&deck.load(), false, &mut all, None, true).unwrap();

    assert_eq!(exit_open, 0);
    assert_eq!(exit_all, 0);
    let open_str = String::from_utf8(open_only).unwrap();
    let all_str = String::from_utf8(all).unwrap();
    assert_eq!(
        open_str,
        "a1  two/title  deck/slides/two.yaml:2\n\
         \x20   Daniel, 2026-10-07 13:00: Say what the results are\n\n\
         b2  two at [480, 300]  deck/slides/two.yaml:1\n\
         \x20   Daniel, 2026-10-07 13:05: Too empty.\n\
         \x20   Add the chart from the book.\n\n\
         4 comments in deck/comments.yaml: 2 open, 1 done, 1 skipped.\n\
         Act on each open one, then mark it done: with what you changed, or skipped: with why, for the reviewer to resolve; in a thread, mark its last reply.\n"
    );
    assert_eq!(
        all_str,
        "c3  one/subtitle  deck/slides/one.yaml:4  done\n\
         \x20   Date it\n\
         \x20   done: Dated it March 2026\n\n\
         a1  two/title  deck/slides/two.yaml:2\n\
         \x20   Daniel, 2026-10-07 13:00: Say what the results are\n\n\
         b2  two at [480, 300]  deck/slides/two.yaml:1\n\
         \x20   Daniel, 2026-10-07 13:05: Too empty.\n\
         \x20   Add the chart from the book.\n\n\
         d4  two/page  theme/layouts/content.yaml:3  skipped\n\
         \x20   Drop the number\n\
         \x20   skipped: The layout sets it\n\n\
         4 comments in deck/comments.yaml: 2 open, 1 done, 1 skipped.\n\
         Act on each open one, then mark it done: with what you changed, or skipped: with why, for the reviewer to resolve; in a thread, mark its last reply.\n"
    );
}

#[test]
fn comments_omits_the_action_prompt_when_none_are_open() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/comments.yaml",
        "- { id: c3, slide: one, element: subtitle, at: [0, 0], text: Date it, done: Dated it March 2026 }\n\
         - { id: d4, slide: two, element: page, at: [0, 0], text: Drop the number, skipped: The layout sets it }",
    );
    let mut out = Vec::new();
    let exit = CommentList::write(&deck.load(), false, &mut out, None, false).unwrap();
    assert_eq!(exit, 0);
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "2 comments in deck/comments.yaml: 0 open, 1 done, 1 skipped.\n"
    );
}

#[test]
fn comments_lists_a_thread_in_the_order_it_was_written() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", THREAD);
    let mut out = Vec::new();
    CommentList::write(&deck.load(), false, &mut out, None, false).unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(text.starts_with(
        "a1  two/title  deck/slides/two.yaml:2\n\
         \x20   Daniel, 2026-10-07 13:00: Say what the results are\n\
         \x20   done: Named the 18% growth\n\
         \x20   Daniel, 2026-10-07 15:00: Shorter\n\
         \x20   done: Cut it to six words\n\
         \x20   Daniel, 2026-10-07 16:00: revert\n\n\
         1 comment in deck/comments.yaml: 1 open, 0 done, 0 skipped."
    ));
}

#[test]
fn comments_as_json_carry_a_threads_replies_and_file_line() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", THREAD);
    let mut out = Vec::new();
    CommentList::write(&deck.load(), true, &mut out, None, false).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&out).unwrap();
    let replies = &json[0]["replies"];
    assert_eq!(replies[0]["done"], "Cut it to six words");
    assert!(replies[0].get("revert").is_none());
    assert_eq!(replies[1]["revert"], true);
}

#[test]
fn comments_as_json_carry_the_file_and_line_of_what_each_points_at() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/comments.yaml",
        &TWO_COMMENTS.replace("text: Say what", "done: Said it\n  text: Say what"),
    );
    let mut open_only = Vec::new();
    let mut all = Vec::new();
    CommentList::write(&deck.load(), true, &mut open_only, None, false).unwrap();
    CommentList::write(&deck.load(), true, &mut all, None, true).unwrap();

    let open_json: serde_json::Value = serde_json::from_slice(&open_only).unwrap();
    assert_eq!(open_json.as_array().unwrap().len(), 1);
    let all_json: serde_json::Value = serde_json::from_slice(&all).unwrap();
    let first = &all_json[0];
    assert_eq!(first["id"], "a1");
    assert_eq!(first["text"], "Say what the results are");
    assert!(first["file"].as_str().unwrap().ends_with("slides/two.yaml"));
    assert_eq!(first["line"], 2);
    assert_eq!(first["done"], "Said it");
}

#[test]
fn a_presentation_without_comments_says_so() {
    let deck = DeckFixture::new();
    let mut out = Vec::new();
    let exit = CommentList::write(&deck.load(), false, &mut out, None, false).unwrap();
    assert_eq!(exit, 0);
    assert_eq!(String::from_utf8(out).unwrap(), "no comments\n");
}

#[test]
fn the_check_warns_of_a_comment_on_a_slide_or_element_that_no_longer_exists() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/comments.yaml",
        "- { id: a1, slide: gone, at: [0, 0], text: Hi }\n\
         - { id: b2, slide: two, element: chart, at: [0, 0], text: Hi }\n\
         - { id: c3, slide: two, element: title, at: [0, 0], text: Hi }",
    );

    let findings: Vec<String> = pintura_edit::Checks::comments(&deck.load())
        .iter()
        .map(|f| format!("{} {} {}: {f}", f.level, f.kind, f.where_at))
        .collect();

    assert_eq!(
        findings,
        [
            "warning comments gone: comment a1 is on slide gone, which no longer exists; move it to a slide or \
             resolve it in deck/comments.yaml:1; see pintura --docs comments",
            "warning comments two/chart: comment b2 is on element chart, which no longer exists; move it to an \
             element or resolve it in deck/comments.yaml:2; see pintura --docs comments",
        ]
    );
}
