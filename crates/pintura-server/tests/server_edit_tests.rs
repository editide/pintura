mod common;

use std::collections::BTreeSet;

#[cfg(unix)]
use common::RestorePermissions;
use common::{DeckFixture, Served, TWO_COMMENTS, git_commit};
use pintura_loader::CommentFile;
use serde_json::{Value, json};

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

/// Each archived comment's id and how it ended.
fn archive(deck: &DeckFixture) -> Vec<String> {
    CommentFile::load_resolved(&deck.deck_dir(), &deck.root, None)
        .unwrap()
        .iter()
        .map(|c| format!("{} {}", c.id, c.resolved.as_ref().unwrap().outcome))
        .collect()
}

#[tokio::test]
async fn an_edit_patches_the_slide_file_once_and_a_second_from_the_same_drawing_is_a_conflict() {
    let deck = DeckFixture::new();
    let served = Served::start(&deck).await;
    let edit = json!({
        "slide": "one",
        "edits": [{ "path": "title.frame", "source": null, "numbers": [60.0, 180.0, 840.0, 90.0] }]
    });

    let first = served.post_json("/api/edit", &edit).await;
    let second = served.post_json("/api/edit", &edit).await;

    assert_eq!(first.status, 200);
    assert_eq!(second.status, 409);
    assert!(
        deck.read("deck/slides/one.yaml")
            .contains("title: { text: Hello, frame: [60, 180, 840, 90] }")
    );
    let d = served.store.deck();
    let title = d.slides[0]
        .items
        .as_ref()
        .unwrap()
        .iter()
        .find(|item| item.id == "title")
        .unwrap();
    assert_eq!(title.frame.as_deref(), Some(&[60.0, 180.0, 840.0, 90.0][..]));
}

#[tokio::test]
async fn an_edit_answers_with_its_undo_which_writes_the_file_back_as_it_was() {
    let deck = DeckFixture::new();
    let served = Served::start(&deck).await;
    let before = deck.read("deck/slides/one.yaml");
    let edit = json!({
        "slide": "one",
        "edits": [{ "path": "title.frame", "source": null, "numbers": [60.0, 180.0, 840.0, 90.0] }]
    });
    let moved = served.post_json("/api/edit", &edit).await;
    assert_eq!(moved.status, 200);
    let undo = moved.json()["undo"].clone();

    let undone = served
        .post_json("/api/edit", &json!({ "slide": "one", "edits": undo }))
        .await;

    assert_eq!(undone.status, 200);
    assert_eq!(deck.read("deck/slides/one.yaml"), before);
}

#[tokio::test]
async fn deleting_an_element_answers_with_the_undo_that_writes_it_back() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/one.yaml",
        "layout: cover\ntitle: Hello\nelements:\n  - id: note\n    text: A note\n    frame: [40, 400, 300, 40]\n  - id: box\n    shape: rectangle\n    frame: [400, 400, 100, 40]\n",
    );
    let served = Served::start(&deck).await;
    let before = deck.read("deck/slides/one.yaml");
    let d = served.store.deck();
    let item = d.slides[0]
        .items
        .as_ref()
        .unwrap()
        .iter()
        .find(|candidate| candidate.id == "note")
        .unwrap();
    let del = item.edit.delete.as_ref().unwrap();
    let edit = json!({
        "slide": "one",
        "edits": [{ "path": del.path, "source": del.source, "delete": true }]
    });

    let deleted = served.post_json("/api/edit", &edit).await;
    assert_eq!(deleted.status, 200);
    let undo = deleted.json()["undo"].clone();
    let gone = served
        .store
        .deck()
        .slides[0]
        .items
        .as_ref()
        .unwrap()
        .iter()
        .all(|candidate| candidate.id != item.id);
    let undone = served
        .post_json("/api/edit", &json!({ "slide": "one", "edits": undo }))
        .await;

    assert!(gone);
    assert_eq!(undone.status, 200);
    assert_eq!(deck.read("deck/slides/one.yaml"), before);
}

#[tokio::test]
async fn moving_a_slide_reorders_the_deck_and_answers_with_the_move_that_undoes_it() {
    let deck = DeckFixture::new();
    let served = Served::start(&deck).await;
    let before = deck.read("deck/presentation.yaml");
    let move_req = json!({
        "slide": "two",
        "from": { "section": "Results" },
        "to": null
    });

    let moved = served.post_json("/api/move", &move_req).await;
    assert_eq!(moved.status, 200);
    let undo = moved.json()["undo"].clone();
    let order: Vec<String> = served
        .store
        .deck()
        .slides
        .iter()
        .map(|s| s.id.clone())
        .collect();
    let undone = served.post_json("/api/move", &undo).await;

    assert_eq!(order, vec!["two", "one"]);
    assert_eq!(undone.status, 200);
    assert_eq!(deck.read("deck/presentation.yaml"), before);
}

#[tokio::test]
async fn deleting_a_slide_removes_its_file_line_and_comments_and_the_undo_restores_them() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/comments.yaml",
        &format!("{TWO_COMMENTS}\n\n- {{ id: c3, slide: one, at: [0, 0], text: Keep }}"),
    );
    let served = Served::start(&deck).await;
    let list = deck.read("deck/presentation.yaml");
    let slide = deck.read("deck/slides/two.yaml");
    let delete = json!({
        "slide": "two",
        "from": { "section": "Results" },
        "to": null,
        "delete": true
    });

    let deleted = served.post_json("/api/move", &delete).await;
    assert_eq!(deleted.status, 200);
    let undo = deleted.json()["undo"].clone();
    let order: Vec<String> = served
        .store
        .deck()
        .slides
        .iter()
        .map(|s| s.id.clone())
        .collect();
    let gone = !deck.exists("deck/slides/two.yaml");
    let left: Vec<String> = deck
        .load()
        .comments
        .iter()
        .map(|c| c.id.clone())
        .collect();
    let undone = served.post_json("/api/move", &undo).await;

    assert_eq!(order, vec!["one"]);
    assert!(gone);
    assert_eq!(left, vec!["c3"]);
    assert_eq!(undone.status, 200);
    assert_eq!(deck.read("deck/presentation.yaml"), list);
    assert_eq!(deck.read("deck/slides/two.yaml"), slide);
    let restored: BTreeSet<String> = deck
        .load()
        .comments
        .iter()
        .map(|c| format!("{} {}", c.id, c.text))
        .collect();
    let expected: BTreeSet<String> = [
        "a1 Say what the results are".to_string(),
        "b2 Too empty.\nAdd the chart from the book.".to_string(),
        "c3 Keep".to_string(),
    ]
    .into_iter()
    .collect();
    assert_eq!(restored, expected);
}

#[cfg(unix)]
#[tokio::test]
async fn a_delete_that_fails_partway_leaves_the_slide_its_line_and_its_comments_as_they_were() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", TWO_COMMENTS);
    let served = Served::start(&deck).await;
    let list = deck.read("deck/presentation.yaml");
    let comments = deck.read("deck/comments.yaml");
    let delete = json!({
        "slide": "two",
        "from": { "section": "Results" },
        "to": null,
        "delete": true
    });

    let response = {
        let _held = RestorePermissions::undeletable(&deck.path_to("deck/slides/two.yaml"));
        served.post_json("/api/move", &delete).await
    };

    assert!(!response.is_success());
    assert!(deck.exists("deck/slides/two.yaml"));
    assert_eq!(deck.read("deck/presentation.yaml"), list);
    assert_eq!(deck.read("deck/comments.yaml"), comments);
}

#[tokio::test]
async fn reverting_an_element_writes_it_as_the_revision_had_it_and_answers_with_the_undo() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/one.yaml",
        "layout: cover\ntitle: Hello\nelements:\n  - id: note\n    text: A note\n    frame: [40, 400, 300, 40]\n",
    );
    let committed = deck.read("deck/slides/one.yaml");
    git_commit(&deck.root);
    let edited = committed
        .replace("text: A note", "text: A longer note")
        .replace("title: Hello", "title: Hi");
    deck.write("deck/slides/one.yaml", &edited);
    let served = Served::start(&deck).await;
    let revert = json!({
        "base": "HEAD",
        "slide": "one",
        "id": "note",
        "owner": "slide"
    });

    let reverted = served.post_json("/api/revert", &revert).await;
    assert_eq!(reverted.status, 200);
    let written = deck.read("deck/slides/one.yaml");
    let undo = reverted.json()["undo"].clone();
    let undone = served
        .post_json("/api/edit", &json!({ "slide": "one", "edits": undo }))
        .await;

    assert_eq!(written, committed.replace("title: Hello", "title: Hi"));
    assert_eq!(undone.status, 200);
    assert_eq!(deck.read("deck/slides/one.yaml"), edited);
}

#[tokio::test]
async fn reverting_a_slide_writes_its_file_as_the_revision_had_it_and_answers_with_the_undo() {
    let deck = DeckFixture::new();
    let committed = deck.read("deck/slides/two.yaml");
    git_commit(&deck.root);
    let edited = "layout: cover\ntitle: Changed\n";
    deck.write("deck/slides/two.yaml", edited);
    let served = Served::start(&deck).await;
    let revert = json!({ "base": "HEAD", "slide": "two" });

    let reverted = served.post_json("/api/revert", &revert).await;
    assert_eq!(reverted.status, 200);
    let written = deck.read("deck/slides/two.yaml");
    let undo = reverted.json()["undo"].clone();
    let undone = served
        .post_json("/api/edit", &json!({ "slide": "two", "edits": undo }))
        .await;

    assert_eq!(written, committed);
    assert_eq!(undone.status, 200);
    assert_eq!(deck.read("deck/slides/two.yaml"), edited);
}

#[tokio::test]
async fn reverting_an_element_a_layout_owns_is_refused() {
    let deck = DeckFixture::new();
    git_commit(&deck.root);
    let served = Served::start(&deck).await;
    let revert = json!({
        "base": "HEAD",
        "slide": "two",
        "id": "page",
        "owner": "layout"
    });

    let response = served.post_json("/api/revert", &revert).await;

    assert_eq!(response.status, 422);
}

#[tokio::test]
async fn moving_a_layouts_area_writes_the_layout_file() {
    let deck = DeckFixture::new();
    let served = Served::start(&deck).await;
    let theme = served.store.theme().unwrap();
    let file = theme
        .layouts
        .iter()
        .find(|l| l.id == "cover")
        .unwrap()
        .file
        .clone();
    let edit = json!({
        "edits": [{
            "file": file,
            "path": "areas.left",
            "source": "[60, 340, 400, 100]",
            "numbers": [80.0, 340.0, 400.0, 120.0]
        }]
    });

    let response = served.post_json("/api/edit", &edit).await;

    assert_eq!(response.status, 200);
    assert!(
        deck.read("theme/layouts/cover.yaml")
            .contains("left: [80, 340, 400, 120]")
    );
}

#[tokio::test]
async fn edits_to_theme_yaml_and_a_layout_in_one_request_write_both_and_undo_as_one() {
    let deck = DeckFixture::new();
    let served = Served::start(&deck).await;
    let theme_view = served.store.theme().unwrap();
    let layout = theme_view
        .layouts
        .iter()
        .find(|l| l.id == "cover")
        .unwrap()
        .file
        .clone();
    let theme = layout.replace("layouts/cover.yaml", "theme.yaml");
    let theme_before = deck.read("theme/theme.yaml");
    let layout_before = deck.read("theme/layouts/cover.yaml");
    let edit = json!({
        "edits": [
            {
                "file": theme,
                "path": "areas.content",
                "source": "[40, 100, 880, 380]",
                "numbers": [50.0, 100.0, 880.0, 380.0]
            },
            {
                "file": layout,
                "path": "areas.left",
                "source": "[60, 340, 400, 100]",
                "numbers": [70.0, 340.0, 400.0, 100.0]
            }
        ]
    });

    let moved = served.post_json("/api/edit", &edit).await;
    assert_eq!(moved.status, 200);
    let theme_moved = deck.read("theme/theme.yaml");
    let layout_moved = deck.read("theme/layouts/cover.yaml");
    let undo = moved.json()["undo"].clone();
    let undone = served
        .post_json("/api/edit", &json!({ "edits": undo }))
        .await;

    assert!(theme_moved.contains("content: [50, 100, 880, 380]"));
    assert!(layout_moved.contains("left: [70, 340, 400, 100]"));
    assert_eq!(undone.status, 200);
    assert_eq!(deck.read("theme/theme.yaml"), theme_before);
    assert_eq!(deck.read("theme/layouts/cover.yaml"), layout_before);
}

#[tokio::test]
async fn deleting_an_element_on_a_layouts_stage_removes_it_from_the_layout_and_undo_writes_it_back()
{
    let deck = DeckFixture::new();
    let served = Served::start(&deck).await;
    let theme_view = served.store.theme().unwrap();
    let page = theme_view
        .layouts
        .iter()
        .find(|l| l.id == "content")
        .unwrap()
        .stage
        .items
        .as_ref()
        .unwrap()
        .iter()
        .find(|item| item.id == "page")
        .unwrap()
        .clone();
    let page_edit = &page.edit;
    let del = page_edit.delete.as_ref().unwrap();
    let before = deck.read("theme/layouts/content.yaml");
    let edit = json!({
        "edits": [{
            "file": page_edit.file,
            "path": del.path,
            "source": del.source,
            "delete": true
        }]
    });

    let deleted = served.post_json("/api/edit", &edit).await;
    assert_eq!(deleted.status, 200);
    let after = deck.read("theme/layouts/content.yaml");
    let undo = deleted.json()["undo"].clone();
    let undone = served
        .post_json("/api/edit", &json!({ "edits": undo }))
        .await;

    assert!(!after.contains("page"));
    assert_eq!(undone.status, 200);
    assert_eq!(deck.read("theme/layouts/content.yaml"), before);
}

#[tokio::test]
async fn an_edit_that_conflicts_in_one_file_leaves_the_requests_other_files_unwritten() {
    let deck = DeckFixture::new();
    let served = Served::start(&deck).await;
    let theme_view = served.store.theme().unwrap();
    let layout = theme_view
        .layouts
        .iter()
        .find(|l| l.id == "cover")
        .unwrap()
        .file
        .clone();
    let theme = layout.replace("layouts/cover.yaml", "theme.yaml");
    let theme_before = deck.read("theme/theme.yaml");
    let edit = json!({
        "edits": [
            {
                "file": theme,
                "path": "areas.content",
                "source": "[40, 100, 880, 380]",
                "numbers": [50.0, 100.0, 880.0, 380.0]
            },
            {
                "file": layout,
                "path": "areas.left",
                "source": "[1, 2, 3, 4]",
                "numbers": [70.0, 340.0, 400.0, 100.0]
            }
        ]
    });

    let response = served.post_json("/api/edit", &edit).await;

    assert_eq!(response.status, 409);
    assert_eq!(deck.read("theme/theme.yaml"), theme_before);
}

#[tokio::test]
async fn deleting_elements_together_answers_with_one_undo_that_writes_them_back_in_order() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/one.yaml",
        "layout: cover\nelements:\n  - id: note\n    text: A note\n    frame: [40, 400, 300, 40]\n\n  - id: box\n    shape: rectangle\n    frame: [400, 400, 100, 40]\n\n  - id: last\n    shape: rectangle\n    frame: [600, 400, 100, 40]\n",
    );
    let served = Served::start(&deck).await;
    let before = deck.read("deck/slides/one.yaml");
    let d = served.store.deck();
    let edits: Vec<Value> = d.slides[0]
        .items
        .as_ref()
        .unwrap()
        .iter()
        .filter(|item| item.id == "note" || item.id == "box")
        .map(|item| {
            let del = item.edit.delete.as_ref().unwrap();
            json!({ "path": del.path, "source": del.source, "delete": true })
        })
        .collect();
    let deleted = served
        .post_json("/api/edit", &json!({ "slide": "one", "edits": edits }))
        .await;
    assert_eq!(deleted.status, 200);
    let undo = deleted.json()["undo"].clone();

    let undone = served
        .post_json("/api/edit", &json!({ "slide": "one", "edits": undo }))
        .await;

    assert_eq!(undone.status, 200);
    assert_eq!(deck.read("deck/slides/one.yaml"), before);
}

#[tokio::test]
async fn a_fill_picked_for_a_slide_element_is_written_on_it() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/one.yaml",
        "layout: cover\nelements:\n  - id: box\n    shape: rectangle\n    frame: [400, 400, 100, 40]\n",
    );
    let served = Served::start(&deck).await;
    let edit = json!({
        "slide": "one",
        "edits": [{ "path": "elements.box.fill", "source": null, "value": "accent2 lighter 40" }]
    });

    let response = served.post_json("/api/edit", &edit).await;

    assert_eq!(response.status, 200);
    assert!(
        deck.read("deck/slides/one.yaml")
            .contains("    fill: accent2 lighter 40")
    );
}

#[tokio::test]
async fn a_style_and_alignments_picked_for_a_text_box_are_written_on_it() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/one.yaml",
        "layout: cover\nelements:\n  - id: note\n    text: Hello\n    frame: [400, 400, 100, 40]\n",
    );
    let served = Served::start(&deck).await;
    let edit = json!({
        "slide": "one",
        "edits": [
            { "path": "elements.note.style", "source": null, "value": "callout" },
            { "path": "elements.note.align", "source": null, "value": "center" },
            { "path": "elements.note.valign", "source": null, "value": "middle" }
        ]
    });

    let response = served.post_json("/api/edit", &edit).await;

    assert_eq!(response.status, 200);
    assert!(deck.read("deck/slides/one.yaml").contains(
        "    frame: [400, 400, 100, 40]\n    style: callout\n    align: center\n    valign: middle\n"
    ));
}

#[tokio::test]
async fn a_style_or_alignment_the_theme_and_format_dont_name_is_refused() {
    let cases = [
        ("elements.note.style", "headline"),
        ("elements.note.align", "middle"),
        ("elements.note.valign", "center"),
        ("title.style", "lead"),
    ];

    for (path, value) in cases {
        let deck = DeckFixture::new();
        deck.write(
            "deck/slides/one.yaml",
            "layout: cover\ntitle: Hello\nelements:\n  - id: note\n    text: Hello\n    frame: [400, 400, 100, 40]\n",
        );
        let before = deck.read("deck/slides/one.yaml");
        let served = Served::start(&deck).await;
        let edit = json!({
            "slide": "one",
            "edits": [{ "path": path, "source": null, "value": value }]
        });

        let response = served.post_json("/api/edit", &edit).await;

        assert_eq!(response.status, 400, "case ({path}, {value})");
        assert_eq!(deck.read("deck/slides/one.yaml"), before);
    }
}

#[tokio::test]
async fn an_edit_to_a_file_outside_the_themes_layouts_is_refused() {
    let deck = DeckFixture::new();
    let served = Served::start(&deck).await;
    let file = served
        .store
        .theme()
        .unwrap()
        .layouts
        .iter()
        .find(|l| l.id == "cover")
        .unwrap()
        .file
        .replace("layouts/cover", "styles");
    let edit = json!({
        "edits": [{
            "file": file,
            "path": "shape.fill",
            "source": "light2",
            "value": "accent1"
        }]
    });

    let response = served.post_json("/api/edit", &edit).await;

    assert_eq!(response.status, 404);
    assert!(
        deck.read("theme/styles.yaml")
            .contains("shape: { fill: light2")
    );
}

#[tokio::test]
async fn typing_over_a_sections_name_on_a_slide_renames_the_section_and_undo_names_it_back() {
    let deck = DeckFixture::new();
    let served = Served::start(&deck).await;
    let before = deck.read("deck/presentation.yaml");
    let d = served.store.deck();
    let section = d
        .slides
        .iter()
        .find(|s| s.id == "two")
        .unwrap()
        .items
        .as_ref()
        .unwrap()
        .iter()
        .find(|item| item.id == "title")
        .unwrap()
        .text
        .as_ref()
        .unwrap()
        .paragraphs[0]
        .runs
        .iter()
        .find(|run| run.field.as_deref() == Some("section"))
        .unwrap()
        .field_edit
        .as_ref()
        .unwrap();
    let edit = json!({
        "slide": "two",
        "edits": [{
            "file": section.file,
            "path": section.path,
            "source": section.source,
            "value": "Outlook"
        }]
    });

    let renamed = served.post_json("/api/edit", &edit).await;
    assert_eq!(renamed.status, 200);
    let after = deck.read("deck/presentation.yaml");
    let title = served
        .store
        .deck()
        .slides
        .iter()
        .find(|s| s.id == "two")
        .unwrap()
        .title
        .clone()
        .unwrap();
    let undo = renamed.json()["undo"].clone();
    let undone = served
        .post_json("/api/edit", &json!({ "slide": "two", "edits": undo }))
        .await;

    assert_eq!(after, before.replace("section: Results", "section: Outlook"));
    assert_eq!(title, "Results in Outlook");
    assert_eq!(undone.status, 200);
    assert_eq!(deck.read("deck/presentation.yaml"), before);
}

#[tokio::test]
async fn an_edit_to_presentation_yaml_beyond_its_fields_and_section_names_is_refused() {
    let cases = [
        ("name", "Test deck"),
        ("theme", "../theme"),
        ("slides[1]", "one"),
    ];

    for (path, source) in cases {
        let deck = DeckFixture::new();
        let served = Served::start(&deck).await;
        let before = deck.read("deck/presentation.yaml");
        let d = served.store.deck();
        let file = d
            .slides
            .iter()
            .find(|s| s.id == "one")
            .unwrap()
            .items
            .as_ref()
            .unwrap()
            .iter()
            .find(|item| item.id == "subtitle")
            .unwrap()
            .text
            .as_ref()
            .unwrap()
            .paragraphs[0]
            .runs[0]
            .field_edit
            .as_ref()
            .unwrap()
            .file
            .clone();
        let edit = json!({
            "slide": "one",
            "edits": [{ "file": file, "path": path, "source": source, "value": "other" }]
        });

        let response = served.post_json("/api/edit", &edit).await;

        assert_eq!(response.status, 400, "case ({path}, {source})");
        assert_eq!(deck.read("deck/presentation.yaml"), before);
    }
}

#[tokio::test]
async fn an_edit_to_a_key_the_mouse_never_writes_is_refused() {
    let deck = DeckFixture::new();
    let served = Served::start(&deck).await;
    let edit = json!({
        "slide": "one",
        "edits": [{ "path": "layout", "source": "cover", "numbers": [1.0] }]
    });

    let response = served.post_json("/api/edit", &edit).await;

    assert_eq!(response.status, 400);
    assert!(deck.read("deck/slides/one.yaml").contains("layout: cover"));
}

#[tokio::test]
async fn the_page_adds_a_comment_and_its_undo_removes_it() {
    let deck = DeckFixture::new();
    let served = Served::start(&deck).await;
    let add = json!({ "add": { "slide": "two", "element": "title", "at": [10, 5], "text": "Hi" } });

    let added = served.post_json("/api/comments", &add).await;
    let undo = added.json()["undo"].clone();
    let shown = served.get_json("/api/presentation").await["comments"][0].clone();
    let undone = served.post_json("/api/comments", &undo).await;

    assert_eq!(added.status, 200);
    assert_eq!(shown["text"], "Hi");
    assert!(shown["id"].is_string());
    assert_eq!(shown["id"], undo["remove"]);
    assert_eq!(undone.status, 200);
    assert!(!deck.exists("deck/comments.yaml"));
    assert!(served.store.deck().comments.is_empty());
}

#[tokio::test]
async fn the_page_resolves_a_comment_into_the_archive_and_its_undo_reopens_it() {
    let deck = DeckFixture::new();
    deck.write("deck/comments.yaml", DONE);
    let served = Served::start(&deck).await;

    let resolved = served.post_json("/api/comments", &json!({ "resolve": "a1" })).await;
    let undo = resolved.json()["undo"].clone();
    let archived = archive(&deck);
    let reopened = served.post_json("/api/comments", &undo).await;

    assert_eq!(resolved.status, 200);
    assert_eq!(archived, ["a1 accepted"]);
    assert_eq!(undo["reopen"], "a1");
    assert_eq!(reopened.status, 200);
    assert_eq!(deck.read("deck/comments.yaml"), format!("{DONE}\n"));
    let left: Vec<String> = served.store.deck().comments.iter().map(|c| c.id.clone()).collect();
    assert_eq!(left, ["a1"]);
}

#[tokio::test]
async fn deleting_a_slide_archives_its_comments_and_the_undo_reopens_them() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/comments.yaml",
        &format!("{DONE}\n\n{OPEN}\n\n- {{ id: c3, slide: one, at: [0, 0], text: Keep }}"),
    );
    let served = Served::start(&deck).await;
    let delete = json!({ "slide": "two", "from": { "section": "Results" }, "to": null, "delete": true });

    let deleted = served.post_json("/api/move", &delete).await;
    let undo = deleted.json()["undo"].clone();
    let archived = archive(&deck);
    let undone = served.post_json("/api/move", &undo).await;

    assert_eq!(deleted.status, 200);
    assert_eq!(archived, ["a1 removed", "b2 removed"]);
    assert_eq!(undone.status, 200);
    let restored: BTreeSet<String> = deck.load().comments.iter().map(|c| c.id.clone()).collect();
    assert_eq!(restored, BTreeSet::from(["a1", "b2", "c3"].map(String::from)));
    assert!(!deck.exists("deck/comments-resolved.yaml"));
}

#[tokio::test]
async fn the_preview_keeps_a_variant_and_its_undo_reopens_the_pick() {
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
    let served = Served::start(&deck).await;
    let delete = json!({ "slide": "two", "pick": "p4kx", "from": { "section": "Results" }, "delete": true });

    let deleted = served.post_json("/api/move", &delete).await;
    let offered = served.store.deck();
    let kept = served.post_json("/api/picks", &json!({ "pick": "p4kx", "keep": "waterfall" })).await;
    let order: Vec<String> = served.store.deck().slides.iter().map(|s| s.id.clone()).collect();
    let undo = kept.json()["undo"].clone();
    let reopened = served.post_json("/api/picks", &undo).await;

    assert_eq!(deleted.status, 400);
    let slides: Vec<(&str, Option<&str>)> =
        offered.slides.iter().map(|s| (s.id.as_str(), s.pick.as_deref())).collect();
    assert_eq!(slides, [("one", None), ("two", Some("p4kx"))]);
    let variants: Vec<&str> = offered.variants.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(variants, ["stacked", "waterfall"]);
    assert_eq!(offered.picks.len(), 1);
    assert_eq!(offered.picks[0].variants.len(), 3);
    assert_eq!(kept.status, 200);
    assert_eq!(order, ["one", "two"]);
    assert_eq!(reopened.status, 200);
    assert_eq!(deck.read("deck/presentation.yaml"), list);
    assert_eq!(served.store.deck().picks.len(), 1);
}
