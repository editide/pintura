mod common;

use std::fs;
use std::path::Path;

use common::{DeckFixture, STYLES, git, git_commit};
use pintura_edit::{DeckDiff, PageEdits, SaveStatus, Saves};
use pintura_model::files::Revisions;
use pintura_model::model::Presentation;

fn restyled() -> String {
    STYLES.replace(
        "title: { font: heading, size: 28 }",
        "title: { font: heading, size: 30 }",
    )
}

fn edit(deck: &DeckFixture, relative: &str, content: Option<&str>) {
    let path = deck.path_to(relative);
    let before = fs::read_to_string(&path).ok();
    match content {
        Some(text) => deck.write(relative, text),
        None => {
            if path.exists() {
                fs::remove_file(&path).unwrap();
            }
        }
    }
    PageEdits::wrote(&deck.deck_dir(), &path, before.as_deref());
}

fn status_lines(root: &Path) -> Vec<String> {
    let (_, out, _) = Revisions::run(root, &["status", "--porcelain"]).unwrap();
    out.lines()
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

#[test]
fn versions_are_numbered_from_the_first_and_skip_commits_that_left_the_presentation_alone() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    deck.write("notes.txt", "elsewhere");
    git(&deck.root, &["add", "."]);
    git(&deck.root, &["commit", "-q", "-m", "unrelated"]);
    deck.write("deck/slides/two.yaml", "layout: content\ntitle: Changed");
    git(&deck.root, &["commit", "-q", "-am", "retitled"]);

    let versions = Revisions::versions(&deck.deck_dir(), 50);
    let first = versions[1].commit.clone();
    let described = Revisions::describe(&deck.deck_dir(), &first).unwrap();

    let nums: Vec<i32> = versions.iter().map(|v| v.number).collect();
    assert_eq!(nums, vec![2, 1]);
    assert_eq!(described.number, 1);
}

#[test]
fn an_edit_leaves_the_presentation_unsaved_and_a_comment_does_not() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    let root = deck.deck_dir();
    let clean = Saves::status(&root).unwrap();
    deck.write(
        "deck/comments.yaml",
        "- { id: a1, slide: two, at: [0, 0], text: Hi }",
    );
    let commented = Saves::status(&root).unwrap();
    edit(&deck, "theme/styles.yaml", Some(&format!("{STYLES}\ncaption: {{ size: 9 }}")));
    let edited = Saves::status(&root).unwrap();

    assert_eq!((clean.unsaved, clean.next, clean.edited()), (false, 2, false));
    assert_eq!((commented.unsaved, commented.edited()), (false, false));
    assert_eq!(
        (edited.unsaved, edited.next, edited.shared, edited.slides.len()),
        (true, 2, true, 0)
    );
}

#[test]
fn saving_commits_only_what_the_page_wrote_and_leaves_the_rest_to_whoever_wrote_it() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    let root = deck.deck_dir();
    edit(&deck, "deck/slides/two.yaml", Some("layout: content\ntitle: Changed"));
    deck.write("deck/slides/one.yaml", "layout: cover\ntitle: An agent's");
    deck.write("deck/slides/three.yaml", "layout: content\ntitle: New");
    deck.write("theme/styles.yaml", &restyled());

    let status = Saves::status(&root).unwrap();
    let draft = Saves::draft(&root, None, None).unwrap();
    Saves::save(&root, None, None, None).unwrap();

    assert_eq!((status.unsaved, status.shared), (true, false));
    assert_eq!(status.slides, vec!["two"]);
    assert_eq!(draft, "Reworded slide 2");
    assert_eq!(Revisions::versions(&root, 50)[0].subject, "Reworded slide 2");
    assert_eq!(
        status_lines(&deck.root),
        vec![
            " M deck/slides/one.yaml",
            " M theme/styles.yaml",
            "?? deck/slides/three.yaml",
        ]
    );
    let after = Saves::status(&root).unwrap();
    assert_eq!((after.unsaved, after.edited()), (true, false));
}

#[test]
fn changes_the_page_did_not_write_leave_nothing_to_save() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    let root = deck.deck_dir();
    deck.write("deck/slides/two.yaml", "layout: content\ntitle: An agent's");

    let status = Saves::status(&root).unwrap();
    assert_eq!((status.unsaved, status.edited()), (true, false));
    let err = Saves::save(&root, Some("Mine"), None, None).unwrap_err();
    assert_eq!(err, "there are no changes to save");
}

#[test]
fn an_edit_the_page_puts_back_is_forgotten_so_a_later_change_there_is_not_the_pages() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    let root = deck.deck_dir();
    let slide = deck.read("deck/slides/two.yaml");
    edit(&deck, "deck/slides/two.yaml", Some("layout: content\ntitle: Changed"));
    edit(&deck, "deck/slides/two.yaml", Some(&slide));
    Saves::status(&root).unwrap();

    deck.write("deck/slides/two.yaml", "layout: content\ntitle: An agent's");
    assert!(!Saves::status(&root).unwrap().edited());
}

#[test]
fn saving_names_the_files_the_page_wrote_that_something_else_changed_too() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    let root = deck.deck_dir();
    edit(&deck, "deck/slides/one.yaml", Some("layout: cover\ntitle: Mine"));
    let alone = Saves::mixed(&root, &deck.load(), None).unwrap();
    deck.write(
        "deck/slides/one.yaml",
        "layout: cover\ntitle: Mine\nplaceholders: { subtitle: An agent's }",
    );
    deck.write("deck/slides/two.yaml", "layout: content\ntitle: An agent's");
    edit(
        &deck,
        "deck/slides/two.yaml",
        Some("layout: content\ntitle: Mine over an agent's"),
    );
    edit(&deck, "theme/styles.yaml", Some(&restyled()));

    let mixed = Saves::mixed(&root, &deck.load(), None).unwrap();
    assert_eq!(alone, None);
    assert_eq!(mixed.as_deref(), Some("slides 1 and 2"));
}

#[test]
fn reformatting_yaml_leaves_the_presentation_saved() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    let root = deck.deck_dir();
    let slide = deck.read("deck/slides/two.yaml");
    deck.write(
        "deck/slides/two.yaml",
        &format!("# A note\n{}\n\n", slide.trim_end()),
    );
    let reformatted = Saves::status(&root).unwrap();
    deck.write("deck/slides/two.yaml", "layout: content\ntitle: Changed");
    let edited = Saves::status(&root).unwrap();

    assert!(!reformatted.unsaved);
    assert!(edited.unsaved);
}

#[test]
fn saving_commits_the_presentation_and_its_theme_and_nothing_else_staged_or_not() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    let root = deck.deck_dir();
    edit(&deck, "deck/slides/two.yaml", Some("layout: content\ntitle: Changed"));
    edit(
        &deck,
        "theme/styles.yaml",
        Some(&format!("{STYLES}\ncaption: {{ size: 9 }}")),
    );
    deck.write("notes.txt", "staged elsewhere");
    deck.write("other.txt", "untracked elsewhere");
    git(&deck.root, &["add", "notes.txt"]);

    let saved = Saves::save(&root, Some("Retitled slide 2"), None, None).unwrap();

    assert_eq!(saved.number, 2);
    assert_eq!(saved.subject, "Retitled slide 2");
    assert!(!Saves::status(&root).unwrap().unsaved);
    assert_eq!(Revisions::versions(&root, 50)[0].commit, saved.commit);
    assert_eq!(
        status_lines(&deck.root),
        vec!["A  notes.txt", "?? other.txt"]
    );
}

#[test]
fn a_version_saved_from_the_page_is_marked_as_saved_by_hand_and_an_agents_commit_is_not() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    let root = deck.deck_dir();
    deck.write("deck/slides/one.yaml", "layout: cover\ntitle: An agent's");
    git(
        &deck.root,
        &[
            "commit",
            "-q",
            "-am",
            "Retitle the cover\n\nCo-Authored-By: An agent <agent@example.com>",
        ],
    );
    edit(&deck, "deck/slides/two.yaml", Some("layout: content\ntitle: Changed"));

    let saved = Saves::save(&root, Some("Retitled slide 2"), None, None).unwrap();
    let versions = Revisions::versions(&root, 50);

    assert!(saved.by_hand);
    assert_eq!(saved.subject, "Retitled slide 2");
    let flags: Vec<bool> = versions.iter().map(|v| v.by_hand).collect();
    assert_eq!(flags, vec![true, false, false]);
    assert!(!Revisions::describe(&root, &versions[1].commit).unwrap().by_hand);
}

#[test]
fn saving_commits_the_comments_with_the_presentation() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    let root = deck.deck_dir();
    deck.write(
        "deck/comments.yaml",
        "- { id: a1, slide: two, at: [0, 0], text: Hi, done: Said hi }",
    );
    edit(&deck, "deck/slides/two.yaml", Some("layout: content\ntitle: Hi"));

    Saves::save(&root, Some("Said hi"), None, None).unwrap();
    assert!(status_lines(&deck.root).is_empty());
}

#[test]
fn the_first_save_leaves_new_files_out_unless_they_are_yaml_or_named_by_it() {
    let deck = DeckFixture::new();
    git(&deck.root, &["init", "-q"]);
    let root = deck.deck_dir();
    deck.write("deck/Test deck.pptx", "exported");
    deck.write("deck/screenshot.png", "scratch");
    deck.write("theme/notes.txt", "scratch");
    deck.write(
        "deck/assets/logo.svg",
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"/>",
    );
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - { id: logo, picture: ../assets/logo.svg, frame: [880, 500, 60, 20] }",
    );
    git(&deck.root, &["add", "deck/screenshot.png"]);

    Saves::save(&root, None, None, None).unwrap();
    assert_eq!(
        status_lines(&deck.root),
        vec![
            "A  deck/screenshot.png",
            "?? \"deck/Test deck.pptx\"",
            "?? theme/notes.txt",
        ]
    );
}

#[test]
fn saving_removes_a_deleted_slide() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    let root = deck.deck_dir();
    edit(
        &deck,
        "deck/presentation.yaml",
        Some("name: Test deck\ntheme: ../theme\nslides: [one]"),
    );
    edit(&deck, "deck/slides/two.yaml", None);

    Saves::save(&root, Some("Removed slide 2"), None, None).unwrap();
    assert!(status_lines(&deck.root).is_empty());
}

#[test]
fn saving_some_of_the_pages_edits_leaves_the_rest_unsaved() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    let root = deck.deck_dir();
    edit(&deck, "deck/slides/two.yaml", Some("layout: content\ntitle: Changed"));
    edit(&deck, "deck/slides/one.yaml", Some("layout: cover\ntitle: Half done"));
    edit(&deck, "theme/styles.yaml", Some(&restyled()));

    let parts = Saves::parts(&root, &deck.load()).unwrap();
    let only = vec!["deck/slides/two.yaml".to_string()];
    let draft = Saves::draft(&root, Some(&deck.load()), Some(&only)).unwrap();
    Saves::save(&root, None, Some(&deck.load()), Some(&only)).unwrap();

    let labels: Vec<&str> = parts.iter().map(|p| p.label.as_str()).collect();
    assert_eq!(labels, vec!["Slide 1", "Slide 2", "The theme"]);
    assert_eq!(parts[1].files, vec!["deck/slides/two.yaml"]);
    assert_eq!(draft, "Reworded slide 2");
    assert_eq!(Revisions::versions(&root, 50)[0].subject, "Reworded slide 2");
    assert_eq!(
        status_lines(&deck.root),
        vec![" M deck/slides/one.yaml", " M theme/styles.yaml"]
    );
    assert_eq!(
        Saves::status(&root).unwrap(),
        SaveStatus {
            unsaved: true,
            next: 3,
            slides: vec!["one".to_string()],
            shared: true,
        }
    );
}

#[test]
fn a_deleted_slide_saves_with_presentation_yaml_so_the_version_loads() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    let root = deck.deck_dir();
    edit(&deck, "deck/slides/one.yaml", Some("layout: cover\ntitle: Half done"));
    edit(
        &deck,
        "deck/presentation.yaml",
        Some("name: Test deck\ntheme: ../theme\nslides: [one]"),
    );
    edit(&deck, "deck/slides/two.yaml", None);

    let parts = Saves::parts(&root, &deck.load()).unwrap();
    let only = vec!["deck/slides/two.yaml".to_string()];
    Saves::save(&root, Some("Removed slide 2"), Some(&deck.load()), Some(&only)).unwrap();

    let labels: Vec<&str> = parts.iter().map(|p| p.label.as_str()).collect();
    assert_eq!(labels, vec!["Slide 1", "presentation.yaml, removing slide two"]);
    assert_eq!(status_lines(&deck.root), vec![" M deck/slides/one.yaml"]);
}

#[test]
fn a_resolved_pick_saves_with_presentation_yaml_without_naming_the_theme() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nslides: [one, pick: p4kx]",
    );
    deck.write(
        "deck/picks.yaml",
        "- id: p4kx\n  variants:\n    - slide: two\n    - slide: three",
    );
    deck.write("deck/slides/three.yaml", "layout: content\ntitle: Three");
    git_commit(&deck.root, "first", &[]);
    let root = deck.deck_dir();
    edit(
        &deck,
        "deck/presentation.yaml",
        Some("name: Test deck\ntheme: ../theme\nslides: [one, two]"),
    );
    edit(&deck, "deck/picks.yaml", None);
    edit(
        &deck,
        "deck/picks-resolved.yaml",
        Some(
            "- id: p4kx\n  variants:\n    - slide: two\n    - slide: three\n  resolved:\n    by: Daniel\n    date: 2026-11-02 18:40\n    chosen: two",
        ),
    );
    edit(&deck, "deck/slides/three.yaml", None);
    let mut pr = deck.read("deck/picks-resolved.yaml");
    pr.push_str("\n    why: Says it plainly");
    deck.write("deck/picks-resolved.yaml", &pr);

    let parts = Saves::parts(&root, &deck.load()).unwrap();
    let mixed = Saves::mixed(&root, &deck.load(), None).unwrap();

    let labels: Vec<&str> = parts.iter().map(|p| p.label.as_str()).collect();
    assert_eq!(labels, vec!["presentation.yaml, removing slide three"]);
    assert_eq!(mixed.as_deref(), Some("the picks"));
}

#[test]
fn saving_outside_a_repository_starts_one_in_the_presentation() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: theme\nslides: [one]",
    );
    deck.write("deck/slides/one.yaml", "layout: content\ntitle: Hello");
    for rel in [
        "theme/theme.yaml",
        "theme/styles.yaml",
        "theme/layouts/content.yaml",
        "theme/layouts/cover.yaml",
    ] {
        let content = deck.read(rel);
        deck.write(&format!("deck/{rel}"), &content);
    }
    let root = deck.deck_dir();
    let before = Saves::status(&root).unwrap();

    let saved = Saves::save(&root, None, None, None).unwrap();

    assert_eq!((before.unsaved, before.next, before.edited()), (true, 1, true));
    assert_eq!(saved.number, 1);
    assert_eq!(saved.subject, "First version");
    assert!(root.join(".git").is_dir());
}

#[test]
fn nothing_to_save_is_refused() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    let err = Saves::save(&deck.deck_dir(), Some("Again"), None, None).unwrap_err();
    assert_eq!(err, "there are no changes to save");
}

#[test]
fn a_draft_says_what_happened_to_which_slides() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    edit(
        &deck,
        "deck/presentation.yaml",
        Some("name: Test deck\ntheme: ../theme\nfields:\n  footer: Confidential\nslides:\n  - one\n  - section: Results\n  - two\n  - three"),
    );
    edit(
        &deck,
        "deck/slides/one.yaml",
        Some("layout: cover\ntitle: Hello again\nplaceholders:\n  subtitle: ${footer}"),
    );
    edit(
        &deck,
        "deck/slides/two.yaml",
        Some("layout: content\ntitle: { text: \"Results in ${section}\", frame: [40, 30, 880, 56] }"),
    );
    edit(&deck, "deck/slides/three.yaml", Some("layout: content\ntitle: New"));

    let draft = Saves::draft(&deck.deck_dir(), None, None).unwrap();
    assert_eq!(draft, "Added slide 3, reworded slide 1, and rearranged slide 2");
}

#[test]
fn a_draft_names_slides_sharing_a_change_together_and_a_theme_change_once() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    edit(
        &deck,
        "deck/slides/one.yaml",
        Some("layout: cover\ntitle: Hi\nplaceholders:\n  subtitle: ${footer}"),
    );
    edit(&deck, "deck/slides/two.yaml", Some("layout: content\ntitle: Changed"));
    edit(&deck, "theme/styles.yaml", Some(&restyled()));

    let draft = Saves::draft(&deck.deck_dir(), None, None).unwrap();
    assert_eq!(draft, "Reworded slides 1 and 2, and changed the theme");
}

#[test]
fn the_first_draft_is_the_first_version() {
    let deck = DeckFixture::new();
    assert_eq!(Saves::draft(&deck.deck_dir(), None, None).unwrap(), "First version");
}

#[test]
fn snapshot_tracks_commit_and_changed_slides_leaving_comments_aside() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "First", &[]);
    let (_, head, _) = Revisions::run(&deck.root, &["rev-parse", "--short", "HEAD"]).unwrap();
    let head = head.trim().to_string();

    let clean = Saves::snapshot(&deck.deck_dir()).unwrap();
    deck.write(
        "deck/comments.yaml",
        "- id: b2\n  slide: two\n  at: [480, 300]\n  text: Too empty",
    );
    let commented = Saves::snapshot(&deck.deck_dir()).unwrap();
    deck.write("deck/slides/two.yaml", "layout: content\ntitle: Changed");
    let edited = Saves::snapshot(&deck.deck_dir()).unwrap();
    deck.write(
        "theme/styles.yaml",
        &format!("{STYLES}\ncaption: {{ size: 9 }}"),
    );
    let restyled = Saves::snapshot(&deck.deck_dir()).unwrap();

    assert_eq!(
        (clean.rev.as_str(), clean.uncommitted("one"), clean.uncommitted("two")),
        (head.as_str(), false, false)
    );
    assert_eq!(
        (commented.uncommitted("one"), commented.uncommitted("two")),
        (false, false)
    );
    assert_eq!(
        (edited.rev.as_str(), edited.uncommitted("one"), edited.uncommitted("two")),
        (head.as_str(), false, true)
    );
    assert!(restyled.uncommitted("one"));
    assert!(Saves::status(&deck.deck_dir()).unwrap().unsaved);
}

#[test]
fn outside_a_repository_there_is_no_snapshot() {
    let deck = DeckFixture::new();
    assert!(Saves::snapshot(&deck.deck_dir()).is_none());
}

#[test]
fn a_draft_falls_back_when_the_last_version_does_not_load() {
    let deck = DeckFixture::new();
    deck.write("deck/picks.yaml", "- id: abcd\n  variants:\n    - slide: two");
    git_commit(&deck.root, "first", &[]);
    edit(&deck, "deck/picks.yaml", None);
    edit(&deck, "deck/slides/two.yaml", Some("layout: content\ntitle: Fixed"));
    let current = deck.load();

    let drafted = Saves::save_box(
        &deck.deck_dir(),
        &current,
        None,
        None::<fn(&str) -> Option<(Presentation, DeckDiff)>>,
    )
    .unwrap();
    let saved = Saves::save(&deck.deck_dir(), None, Some(&current), None).unwrap();

    assert_eq!(drafted.message, "Edited the presentation's files");
    let labels: Vec<&str> = drafted.parts.iter().map(|p| p.label.as_str()).collect();
    assert_eq!(labels, ["Slide 2", "The picks"]);
    assert_eq!(saved.number, 2);
    assert_eq!(saved.subject, "Edited the presentation's files");
}
